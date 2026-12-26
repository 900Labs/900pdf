//! Embed a selected local TrueType font. Font data stays inside this export.
//! Each shaped line has a separate character map, sharing the full font program.
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use lopdf::{
    content::Operation, dictionary, Dictionary, Document, Object, ObjectId, Stream, StringFormat,
};
use rustybuzz::ttf_parser::{name_id, GlyphId, Tag};
use rustybuzz::{BufferClusterLevel, Direction, Face, GlyphBuffer, UnicodeBuffer};
use unicode_script::{Script, UnicodeScript};

use super::{
    direct_color_to_rgb, fmt, set_page_resource_reference, DirectEditBounds, DirectEditTextStyle,
    LopdfSource, DIRECT_EDIT_MAX_TEXT_BYTES,
};
use crate::commands::policy::enforce_resolved_path_allowed;
use crate::utils::error::{AppError, AppResult};

const MAX_FONT_BYTES: u64 = 16 * 1024 * 1024;
const MAX_EMBEDDED_BYTES: u64 = 2 * MAX_FONT_BYTES;

fn invalid_font() -> AppError {
    AppError::InvalidInput(
        "Choose a static TrueType font with supported outlines and a valid PostScript name.".into(),
    )
}

fn invalid_text() -> AppError {
    AppError::InvalidInput("This font cannot render the selected text. Choose a font that includes all the characters.".into())
}

fn invalid_run() -> AppError {
    AppError::InvalidInput(
        "Use separate text boxes for different writing systems or directions.".into(),
    )
}

pub(super) fn validate_line(text: &str, size: f64) -> AppResult<()> {
    if text.chars().any(|c| c.is_control() || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}')) {
        return Err(AppError::InvalidInput("Enter a single line without control characters or direction overrides.".into()));
    }
    if !(6.0..=240.0).contains(&size) {
        return Err(AppError::InvalidInput(
            "Use a font size from 6 to 240 points.".into(),
        ));
    }

    // One shaping run per line. A shared linear run also works for the basic
    // left-to-right European scripts. Complex scripts need their own shaping.
    let mut scripts = text
        .chars()
        .map(|c| c.script())
        .filter(|s| !matches!(s, Script::Common | Script::Inherited));
    if let Some(first) = scripts.next() {
        let simple = |s| matches!(s, Script::Latin | Script::Greek | Script::Cyrillic);
        if scripts.any(|s| s != first && !(simple(s) && simple(first))) {
            return Err(invalid_run());
        }
    }
    Ok(())
}

fn validate_replacement_line(text: &str, size: f64) -> AppResult<()> {
    if text.trim().is_empty() || text.len() > DIRECT_EDIT_MAX_TEXT_BYTES {
        return Err(AppError::InvalidInput(
            "Enter a nonblank replacement within the text length limit.".into(),
        ));
    }
    validate_line(text, size)?;
    let mut script = None;
    let mut after_letter = false;
    for character in text.chars() {
        let current = character.script();
        match current {
            Script::Latin | Script::Greek | Script::Cyrillic => {
                if script.is_some_and(|script| script != current) {
                    return Err(replacement_script_error());
                }
                script = Some(current);
                after_letter = true;
            }
            Script::Inherited if after_letter && matches!(character, '\u{0300}'..='\u{036f}') => {}
            Script::Common if replacement_neutral(character) => after_letter = false,
            _ => return Err(replacement_script_error()),
        }
    }
    Ok(())
}

fn replacement_neutral(character: char) -> bool {
    matches!(character,
        ' '..='~' | '\u{00a0}'..='\u{00ac}' | '\u{00ae}'..='\u{00bf}' | '×' | '÷' |
        '\u{2009}' | '\u{202f}' | '\u{2010}'..='\u{2015}' | '\u{2018}'..='\u{201f}' |
        '†' | '‡' | '•' | '…' | '‰' | '‹' | '›' | '€' | '−'
    )
}

fn replacement_script_error() -> AppError {
    AppError::InvalidInput(
        "Use a single Latin, Greek or Cyrillic writing system for an embedded-font replacement."
            .into(),
    )
}

pub(super) struct FontSet<'a> {
    app_dir: Option<&'a Path>,
    fonts: BTreeMap<PathBuf, EmbeddedFont>,
    total: u64,
}

impl<'a> FontSet<'a> {
    pub(super) fn new(source: LopdfSource<'a>) -> Self {
        Self {
            app_dir: match source {
                LopdfSource::Direct(_, state) => Some(&state.app_data_dir),
                _ => None,
            },
            fonts: BTreeMap::new(),
            total: 0,
        }
    }

    pub(super) fn load(&mut self, document: &mut Document, path: &str) -> AppResult<&EmbeddedFont> {
        let app_dir = self.app_dir.ok_or_else(invalid_font)?;
        let canonical = fs::canonicalize(path).map_err(|_| invalid_font())?;
        enforce_resolved_path_allowed(app_dir, &canonical, "font")?;
        if !canonical
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("ttf"))
            || !canonical.is_file()
        {
            return Err(invalid_font());
        }
        let entry = self.fonts.entry(canonical);
        if let std::collections::btree_map::Entry::Occupied(value) = entry {
            return Ok(value.into_mut());
        }
        let file = fs::File::open(entry.key())?;
        let limit = MAX_FONT_BYTES.min(MAX_EMBEDDED_BYTES - self.total);
        let too_large =
            || AppError::InvalidInput("Use fonts of at most 16 MiB each and 32 MiB total.".into());
        if file.metadata()?.len() > limit {
            return Err(too_large());
        }
        let mut bytes = Vec::new();
        if file.take(limit + 1).read_to_end(&mut bytes)? as u64 > limit {
            return Err(too_large());
        }
        self.total += bytes.len() as u64;
        let font = EmbeddedFont::create(document, bytes)?;
        Ok(entry.or_insert(font))
    }

    pub(super) fn enforce_current_policy(&self) -> AppResult<()> {
        for path in self.fonts.keys() {
            enforce_resolved_path_allowed(self.app_dir.ok_or_else(invalid_font)?, path, "font")?;
        }
        Ok(())
    }
}

pub(super) struct EmbeddedFont {
    data: Vec<u8>,
    descriptor: ObjectId,
    name: String,
}

fn embedding_permitted(flags: u16) -> bool {
    // OS/2 fsType permits installable (0) or editable (8) embedding.
    // Whole-font embedding also satisfies the no-subsetting bit.
    matches!(flags & !0x0100, 0 | 8)
}

fn add_stream(document: &mut Document, dict: Dictionary, data: Vec<u8>) -> ObjectId {
    let mut stream = Stream::new(dict, data);
    stream.compress().ok();
    document.add_object(stream)
}

impl EmbeddedFont {
    fn create(document: &mut Document, data: Vec<u8>) -> AppResult<Self> {
        if !data.starts_with(&[0, 1, 0, 0]) {
            return Err(invalid_font());
        }
        let face = Face::from_slice(&data, 0).ok_or_else(invalid_font)?;
        let tables = face.tables();
        if tables.glyf.is_none()
            || tables.cmap.is_none()
            || tables.hmtx.is_none()
            || tables.os2.is_none()
            || face.is_variable()
            || tables.colr.is_some()
            || tables.svg.is_some()
            || tables.sbix.is_some()
        {
            return Err(invalid_font());
        }
        let os2 = face
            .raw_face()
            .table(Tag::from_bytes(b"OS/2"))
            .ok_or_else(invalid_font)?;
        let fs_type = os2.get(8..10).ok_or_else(invalid_font)?;
        if !embedding_permitted(u16::from_be_bytes([fs_type[0], fs_type[1]])) {
            return Err(AppError::InvalidInput(
                "This font does not permit editable outline embedding. Choose another font.".into(),
            ));
        }
        let name = face
            .names()
            .into_iter()
            .filter(|entry| entry.name_id == name_id::POST_SCRIPT_NAME)
            .filter_map(|entry| entry.to_string())
            .find(|name| {
                !name.is_empty()
                    && name.len() <= 63
                    && name
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || b"-_.".contains(&c))
            })
            .ok_or_else(invalid_font)?;
        let units = |v: i16| (v as f64 * 1000.0 / face.units_per_em() as f64).round() as i64;
        let bbox = face.global_bounding_box();
        let file = add_stream(
            document,
            dictionary! {"Length1" => data.len() as i64},
            data.clone(),
        );
        let flags =
            4 | if face.is_monospaced() { 1 } else { 0 } | if face.is_italic() { 64 } else { 0 };
        let descriptor = document.add_object(dictionary! {
            "Type" => "FontDescriptor",
            "FontName" => name.as_str(),
            "FontFile2" => file,
            "Flags" => flags,
            "FontBBox" => vec![units(bbox.x_min).into(), units(bbox.y_min).into(), units(bbox.x_max).into(), units(bbox.y_max).into()],
            "Ascent" => units(face.ascender()),
            "Descent" => units(face.descender()),
            "CapHeight" => units(face.capital_height().unwrap_or(face.ascender())),
            "ItalicAngle" => face.italic_angle(),
            "StemV" => if face.is_bold(){120}else{80},
        });
        Ok(Self {
            data,
            descriptor,
            name,
        })
    }

    pub(super) fn draw(
        &self,
        document: &mut Document,
        page: ObjectId,
        text: &str,
        bounds: &DirectEditBounds,
        style: &DirectEditTextStyle,
    ) -> AppResult<String> {
        let face = Face::from_slice(&self.data, 0).ok_or_else(invalid_font)?;
        let mut buffer = UnicodeBuffer::new();
        buffer.push_str(text);
        buffer.set_cluster_level(BufferClusterLevel::MonotoneCharacters);
        buffer.guess_segment_properties();
        if buffer.direction() == Direction::RightToLeft && text.chars().any(char::is_numeric) {
            return Err(invalid_run());
        }
        let shaped = rustybuzz::shape(&face, &[], buffer);
        let line = Line::new(&face, &shaped, text, false)?;
        let scale = style.font_size / face.units_per_em() as f64;
        let space_x = bounds.width - (line.right - line.left) * scale;
        let space_y = bounds.height - (line.top - line.bottom) * scale;
        if space_x < 0.0 || space_y < 0.0 {
            return Err(AppError::InvalidInput(
                "The text does not fit. Enlarge the text box or reduce the font size.".into(),
            ));
        }
        let left = bounds.x + space_x.min(4.0) - line.left * scale;
        let baseline = bounds.y + space_y * 0.5 - line.bottom * scale;
        let resource = self.attach_line_font(document, page, line.encoding)?;
        let (r, g, b) = direct_color_to_rgb(&style.color).ok_or_else(invalid_text)?;
        // ActualText preserves the logical sequence of ligatures and RTL runs.
        // Set the text matrix per glyph to retain shaping offsets and kerning.
        let mut commands = format!(
            "q\n{} {} {} rg\n/Span << /ActualText <FEFF{}> >> BDC\nBT\n/{} {} Tf\n0 Tr\n100 Tz\n0 Ts\n",
            fmt(r), fmt(g), fmt(b), utf16_hex(text), resource, fmt(style.font_size)
        );
        for (index, (x, y)) in line.positions.into_iter().enumerate() {
            writeln!(
                commands,
                "1 0 0 1 {} {} Tm <{:04X}> Tj",
                fmt(left + x * scale),
                fmt(baseline + y * scale),
                index + 1
            )
            .unwrap();
        }
        commands.push_str("ET\nEMC\nQ\n");
        Ok(commands)
    }

    pub(super) fn shape_replacement(&self, text: &str, size: f64) -> AppResult<ReplacementRun> {
        validate_replacement_line(text, size)?;
        let face = Face::from_slice(&self.data, 0).ok_or_else(invalid_font)?;
        let tables = face.tables();
        if tables.bdat.is_some() || tables.cbdt.is_some() || tables.ebdt.is_some() {
            return Err(invalid_font());
        }
        let mut buffer = UnicodeBuffer::new();
        buffer.push_str(text);
        buffer.set_cluster_level(BufferClusterLevel::MonotoneGraphemes);
        buffer.set_direction(Direction::LeftToRight);
        buffer.guess_segment_properties();
        let shaped = rustybuzz::shape(&face, &[], buffer);
        Ok(ReplacementRun {
            line: Line::new(&face, &shaped, text, true)?,
            size,
            scale: size / f64::from(face.units_per_em()),
        })
    }

    pub(super) fn replacement_operations(
        &self,
        document: &mut Document,
        page: ObjectId,
        replacement: ReplacementRun,
        matrix: [f64; 6],
    ) -> AppResult<Vec<Operation>> {
        let [a, b, c, d, _, _] = matrix.map(|value| value as f32);
        if matrix.iter().any(|&value| !(value as f32).is_finite())
            || f64::from(a) * f64::from(d) <= f64::from(b) * f64::from(c)
        {
            return Err(invalid_replacement_position());
        }
        let positioned = replacement.positioned_operations(matrix)?;
        let resource = self.attach_line_font(document, page, replacement.line.encoding)?;
        // The surrounding PDF still provides the original fill color. Limit
        // changes to the replacement's isolated, explicitly reset text state.
        let mut operations = vec![
            Operation::new("q", vec![]),
            Operation::new(
                "BDC",
                vec!["Span".into(), Object::Dictionary(Dictionary::new())],
            ),
            Operation::new("BT", vec![]),
            Operation::new(
                "Tf",
                vec![resource.into(), Object::Real(replacement.size as f32)],
            ),
            Operation::new("Tr", vec![0.into()]),
            Operation::new("Tz", vec![100.into()]),
            Operation::new("Ts", vec![0.into()]),
            Operation::new("Tc", vec![0.into()]),
            Operation::new("Tw", vec![0.into()]),
            Operation::new("TL", vec![0.into()]),
        ];
        operations.extend(positioned);
        operations.extend(["ET", "EMC", "Q"].map(|operator| Operation::new(operator, vec![])));
        Ok(operations)
    }

    fn attach_line_font(
        &self,
        document: &mut Document,
        page: ObjectId,
        encoding: GlyphEncoding,
    ) -> AppResult<String> {
        let gid_map = add_stream(document, Dictionary::new(), encoding.gids);
        let unicode = add_stream(
            document,
            Dictionary::new(),
            to_unicode(&encoding.mappings).into_bytes(),
        );
        let cid = document.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "CIDFontType2", "BaseFont" => self.name.as_str(),
            "FontDescriptor" => self.descriptor,
            "CIDToGIDMap" => gid_map,
            "CIDSystemInfo" => dictionary! {
                "Registry" => Object::string_literal("Adobe"),
                "Ordering" => Object::string_literal("Identity"),
                "Supplement" => 0,
            },
            "W" => vec![1.into(), Object::Array(encoding.widths)],
        });
        let font = document.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type0", "BaseFont" => self.name.as_str(),
            "Encoding" => "Identity-H", "DescendantFonts" => vec![Object::Reference(cid)],
            "ToUnicode" => unicode,
        });
        set_page_resource_reference(document, page, b"Font", "EmbeddedText", font)
    }
}

fn invalid_replacement_position() -> AppError {
    AppError::InvalidInput("The replacement could not preserve the original text position.".into())
}

fn glyph_matrix([a, b, c, d, e, f]: [f64; 6], x: f64, y: f64) -> AppResult<Vec<Object>> {
    let values = [a, b, c, d, e + a * x + c * y, f + b * x + d * y].map(|value| value as f32);
    if values.iter().any(|value| !value.is_finite()) {
        return Err(invalid_replacement_position());
    }
    Ok(values.into_iter().map(Object::Real).collect())
}

pub(super) struct ReplacementRun {
    line: Line,
    size: f64,
    scale: f64,
}

impl ReplacementRun {
    pub(super) fn positioned_bounds(&self, x: f64, y: f64) -> [f64; 4] {
        // The serialized glyph origins are PDF real operands. Include the
        // actual rounding displacement when checking ink against the crop.
        let roundoff = |position: f64| f64::from(position as f32) - position;
        let [mut left, mut bottom, mut right, mut top] = [0.0_f64; 4];
        for &(glyph_x, glyph_y) in &self.line.positions {
            let dx = roundoff(x + glyph_x * self.scale);
            let dy = roundoff(y + glyph_y * self.scale);
            left = left.min(dx);
            bottom = bottom.min(dy);
            right = right.max(dx);
            top = top.max(dy);
        }
        [
            x + self.line.left * self.scale + left,
            y + self.line.bottom * self.scale + bottom,
            x + self.line.right * self.scale + right,
            y + self.line.top * self.scale + top,
        ]
    }

    fn positioned_operations(&self, matrix: [f64; 6]) -> AppResult<Vec<Operation>> {
        let mut operations = Vec::new();
        let mut mappings = self.line.encoding.mappings.iter().peekable();
        while let Some((cid, text)) = mappings.next() {
            let first = usize::from(*cid) - 1;
            let end = mappings
                .peek()
                .map_or(self.line.positions.len(), |(cid, _)| usize::from(*cid) - 1);
            // ToUnicode gives PDF viewers distinct searchable glyph geometry.
            // Use ActualText only for a cluster whose text spans several glyphs.
            let multi_glyph = end - first > 1;
            if multi_glyph {
                let actual = [0xfeff]
                    .into_iter()
                    .chain(text.encode_utf16())
                    .flat_map(u16::to_be_bytes)
                    .collect();
                operations.push(Operation::new(
                    "BDC",
                    vec![
                        "Span".into(),
                        Object::Dictionary(dictionary! { "ActualText" => Object::String(actual, StringFormat::Hexadecimal) }),
                    ],
                ));
            }
            for index in first..end {
                let (x, y) = self.line.positions[index];
                operations.push(Operation::new(
                    "Tm",
                    glyph_matrix(matrix, x * self.scale, y * self.scale)?,
                ));
                operations.push(Operation::new(
                    "Tj",
                    vec![Object::String(
                        ((index + 1) as u16).to_be_bytes().to_vec(),
                        StringFormat::Hexadecimal,
                    )],
                ));
            }
            if multi_glyph {
                operations.push(Operation::new("EMC", vec![]));
            }
        }
        Ok(operations)
    }
}

#[derive(Default)]
struct Line {
    left: f64,
    right: f64,
    top: f64,
    bottom: f64,
    positions: Vec<(f64, f64)>,
    encoding: GlyphEncoding,
}

#[derive(Default)]
struct GlyphEncoding {
    widths: Vec<Object>,
    gids: Vec<u8>,
    mappings: Vec<(u16, String)>,
}

impl Line {
    fn new(
        face: &Face<'_>,
        shaped: &GlyphBuffer,
        text: &str,
        require_outlines: bool,
    ) -> AppResult<Self> {
        let infos = shaped.glyph_infos();
        if infos.is_empty() || infos.len() > u16::MAX as usize {
            return Err(invalid_text());
        }
        let clusters: BTreeSet<_> = infos.iter().map(|g| g.cluster as usize).collect();
        if clusters.first() != Some(&0) {
            return Err(invalid_text());
        }
        let mut line = Self {
            // Reserve CID 0 for .notdef. Number glyph occurrences, not glyph IDs:
            // a single outline can represent multiple different Unicode strings.
            encoding: GlyphEncoding {
                gids: vec![0, 0],
                ..Default::default()
            },
            ..Default::default()
        };
        let mut pen = 0.0;
        let mut previous = None;
        let mut whitespace = false;
        for (index, (info, pos)) in infos.iter().zip(shaped.glyph_positions()).enumerate() {
            let glyph = GlyphId(info.glyph_id as u16);
            if glyph.0 == 0
                || glyph.0 >= face.number_of_glyphs()
                || pos.y_advance != 0
                || (require_outlines && pos.x_advance < 0)
            {
                return Err(invalid_text());
            }
            let start = info.cluster as usize;
            if previous != Some(start) {
                let end = clusters
                    .range(start + 1..)
                    .next()
                    .copied()
                    .unwrap_or(text.len());
                let cluster = text.get(start..end).ok_or_else(invalid_text)?;
                if cluster.encode_utf16().count() > 255 {
                    return Err(invalid_text());
                }
                whitespace = cluster.chars().all(char::is_whitespace);
                line.encoding
                    .mappings
                    .push(((index + 1) as u16, cluster.to_owned()));
                previous = Some(start);
            }
            let x = pen + f64::from(pos.x_offset);
            let y = f64::from(pos.y_offset);
            if let Some(bbox) = face.glyph_bounding_box(glyph) {
                if require_outlines
                    && !whitespace
                    && (bbox.x_min >= bbox.x_max || bbox.y_min >= bbox.y_max)
                {
                    return Err(invalid_text());
                }
                line.left = line.left.min(x + f64::from(bbox.x_min));
                line.right = line.right.max(x + f64::from(bbox.x_max));
                line.top = line.top.max(y + f64::from(bbox.y_max));
                line.bottom = line.bottom.min(y + f64::from(bbox.y_min));
            } else if require_outlines && !whitespace {
                return Err(invalid_text());
            }
            line.positions.push((x, y));
            let width = face.glyph_hor_advance(glyph).ok_or_else(invalid_font)?;
            line.encoding.widths.push(Object::Real(
                f32::from(width) * 1000.0 / face.units_per_em() as f32,
            ));
            line.encoding.gids.extend_from_slice(&glyph.0.to_be_bytes());
            pen += f64::from(pos.x_advance);
        }
        line.right = line.right.max(pen);
        if line.top <= line.bottom || line.left >= line.right {
            return Err(invalid_text());
        }
        Ok(line)
    }
}

fn utf16_hex(value: &str) -> String {
    let mut hex = String::new();
    for unit in value.encode_utf16() {
        write!(hex, "{unit:04X}").unwrap();
    }
    hex
}

fn to_unicode(mappings: &[(u16, String)]) -> String {
    let mut map = String::from("/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n");
    for block in mappings.chunks(100) {
        writeln!(map, "{} beginbfchar", block.len()).unwrap();
        for (cid, unicode) in block {
            writeln!(map, "<{cid:04X}> <{}>", utf16_hex(unicode)).unwrap();
        }
        map.push_str("endbfchar\n");
    }
    map.push_str("endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n");
    map
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::policy::{ADMIN_POLICY_FILE_NAME, ADMIN_POLICY_VERSION};

    #[test]
    fn only_installable_and_editable_outlines_may_be_embedded_in_full() {
        for permitted in [0, 8, 0x100, 0x108] {
            assert!(embedding_permitted(permitted));
        }
        // Restricted, preview only, bitmap only, contradictory and unknown flags.
        for forbidden in [2, 4, 0x200, 0x208, 0x0a, 0x0c, 0x8000] {
            assert!(!embedding_permitted(forbidden));
        }
        assert!(EmbeddedFont::create(&mut Document::new(), b"ttcf".to_vec()).is_err());
    }

    #[test]
    fn text_boxes_accept_a_single_shaping_run_only() {
        for supported in ["Ångström Ωμέγα Привет", "বাংলা", "አማርኛ", "مرحبا", "e\u{301}"]
        {
            validate_line(supported, 12.0).unwrap();
        }
        for unsupported in ["a\nb", "a\u{2028}b", "a\u{202e}b", "abc مرحبا", "a বাংলা"]
        {
            assert!(validate_line(unsupported, 12.0).is_err());
        }
        for size in [0.0, 5.99, f64::NAN, 241.0] {
            assert!(validate_line("Ω", size).is_err());
        }
    }

    #[test]
    fn replacements_accept_one_european_script_or_neutral_text() {
        for supported in [
            "ÅÄÖ café ü",
            "e\u{301}",
            "Ωμέγα",
            "Привет",
            "123.45 €",
            "— ‘…’ !?",
        ] {
            validate_replacement_line(supported, 6.0).unwrap();
            validate_replacement_line(supported, 240.0).unwrap();
        }
        for unsupported in [
            "",
            " \u{00a0}",
            "a\nb",
            "abc\u{202e}",
            "Café Ωμέγα",
            "Café Привет",
            "مرحبا",
            "বাংলা",
            "東京",
            "🙂",
            "\u{0301}a",
            "a \u{0301}b",
            "foo\u{00ad}bar",
        ] {
            assert!(
                validate_replacement_line(unsupported, 12.0).is_err(),
                "{unsupported:?}"
            );
        }
        for invalid_size in [5.99, f64::NAN, 240.01, f64::INFINITY] {
            assert!(validate_replacement_line("Café", invalid_size).is_err());
        }
        let oversized = "é".repeat(DIRECT_EDIT_MAX_TEXT_BYTES / 2 + 1);
        assert!(validate_replacement_line(&oversized, 12.0).is_err());
    }

    #[test]
    fn replacement_operations_keep_affine_baseline_isolate_state_and_copy_font_resources() {
        let mut document = Document::new();
        let descriptor = document.add_object(dictionary! { "Type" => "FontDescriptor" });
        let original_font = document.add_object(dictionary! { "Type" => "Font" });
        let resources = document
            .add_object(dictionary! { "Font" => dictionary! { "EmbeddedText" => original_font } });
        let parent = document.add_object(dictionary! { "Resources" => resources });
        let page = document.add_object(dictionary! { "Parent" => parent });
        let font = EmbeddedFont {
            data: vec![],
            descriptor,
            name: "SyntheticFont".into(),
        };
        let replacement = ReplacementRun {
            line: Line {
                left: -2.,
                bottom: -3.,
                right: 12.,
                top: 9.,
                positions: vec![(0., 0.), (6., 1.)],
                encoding: GlyphEncoding {
                    gids: vec![0, 0, 0, 1, 0, 2],
                    widths: vec![500.into(), 500.into()],
                    mappings: vec![(1, "Å".into()), (2, "y".into())],
                },
            },
            size: 12.,
            scale: 0.5,
        };
        assert_eq!(
            replacement.positioned_bounds(72.25, 30.75),
            [71.25, 29.25, 78.25, 35.25],
        );
        assert_eq!(
            replacement.positioned_bounds(8_388_608.25, 8_388_608.25),
            [8_388_607., 8_388_606.5, 8_388_614.25, 8_388_613.],
        );
        let matrix = [2., 0.5, -0.5, 1.5, 72.25, 30.75];
        let operations = font
            .replacement_operations(&mut document, page, replacement, matrix)
            .unwrap();
        let operators = operations
            .iter()
            .map(|op| op.operator.as_str())
            .collect::<Vec<_>>();
        assert_eq!(
            operators,
            [
                "q", "BDC", "BT", "Tf", "Tr", "Tz", "Ts", "Tc", "Tw", "TL", "Tm", "Tj", "Tm", "Tj",
                "ET", "EMC", "Q"
            ]
        );
        assert!(operations[1].operands[1].as_dict().unwrap().is_empty());
        assert_eq!(
            operations[3].operands,
            vec!["EmbeddedText_1".into(), Object::Real(12.)]
        );
        assert_eq!(
            operations[10].operands,
            matrix
                .into_iter()
                .map(|n| Object::Real(n as f32))
                .collect::<Vec<_>>()
        );
        assert_eq!(
            operations[12].operands,
            [2., 0.5, -0.5, 1.5, 78., 33.].map(Object::Real)
        );
        assert!(glyph_matrix(matrix, f64::MAX, 0.).is_err());

        let original = document
            .get_dictionary(resources)
            .unwrap()
            .get(b"Font")
            .unwrap()
            .as_dict()
            .unwrap();
        assert_eq!(original.len(), 1);
        let output = document
            .get_dictionary(page)
            .unwrap()
            .get(b"Resources")
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"Font")
            .unwrap()
            .as_dict()
            .unwrap();
        assert_eq!(output.len(), 2);
        assert_eq!(
            output.get(b"EmbeddedText").unwrap().as_reference().unwrap(),
            original_font
        );
    }

    #[test]
    fn only_a_multi_glyph_cluster_has_local_actual_text() {
        let run = ReplacementRun {
            line: Line {
                positions: vec![(0., 0.), (6., 0.), (4., 7.), (12., 0.)],
                encoding: GlyphEncoding {
                    mappings: vec![(1, "Å".into()), (2, "f\u{308}".into()), (4, "y".into())],
                    ..Default::default()
                },
                ..Default::default()
            },
            size: 12.,
            scale: 0.5,
        };
        let operations = run
            .positioned_operations([1., 0., 0., 1., 25., 30.])
            .unwrap();
        assert_eq!(
            operations
                .iter()
                .map(|op| op.operator.as_str())
                .collect::<Vec<_>>(),
            ["Tm", "Tj", "BDC", "Tm", "Tj", "Tm", "Tj", "EMC", "Tm", "Tj"],
        );
        let properties = operations[2].operands[1].as_dict().unwrap();
        assert_eq!(
            properties.get(b"ActualText").unwrap().as_str().unwrap(),
            b"\xfe\xff\x00f\x03\x08",
        );
    }

    #[test]
    fn unicode_maps_preserve_ligatures_supplementary_characters_and_block_sizes() {
        let mut mappings = vec![(1, "ffi".into()), (2, "\u{1D11E}".into())];
        mappings.extend((3..=101).map(|id| (id, "ä".into())));
        let map = to_unicode(&mappings);
        assert!(map.contains("<0001> <006600660069>"));
        assert!(map.contains("<0002> <D834DD1E>"));
        assert!(map.contains("100 beginbfchar"));
        assert!(map.contains("\n1 beginbfchar\n<0065> <00E4>"));
    }

    #[test]
    fn managed_locations_are_rechecked_before_loading_or_publishing_cached_fonts() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let app = root.join("app");
        fs::create_dir_all(&app).unwrap();
        let outside = root.join("blocked.ttf");
        fs::write(&outside, b"fixture").unwrap();
        let mut set = FontSet {
            app_dir: Some(&app),
            fonts: BTreeMap::new(),
            total: 0,
        };
        set.fonts.insert(
            fs::canonicalize(&outside).unwrap(),
            EmbeddedFont {
                data: vec![],
                descriptor: (1, 0),
                name: "CachedTestFont".into(),
            },
        );
        set.enforce_current_policy().unwrap();
        let policy = serde_json::json!({
            "version": ADMIN_POLICY_VERSION, "networkDisabled": true,
            "allowedPaths": { "mode": "appDataOnly", "paths": [], "locked": true }
        });
        fs::write(app.join(ADMIN_POLICY_FILE_NAME), policy.to_string()).unwrap();
        assert!(set.enforce_current_policy().is_err());
        let mut document = Document::new();
        let result = set.load(&mut document, outside.to_str().unwrap());
        assert!(
            matches!(result, Err(AppError::InvalidInput(message)) if message.contains("Admin policy blocks"))
        );
        assert!(document.objects.is_empty());
        fs::remove_dir_all(root).unwrap();
    }
}
