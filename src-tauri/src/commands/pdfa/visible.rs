//! Prove which literal source glyphs are visible before building a PDF/A layer.
use lopdf::{content::Content, Dictionary, Document, Object, ObjectId, Stream};
use pdfium_render::prelude::{
    PdfPage, PdfPageObjectCommon, PdfPageObjectType, PdfPageObjectsCommon, PdfPageTextChar,
    PdfPageTextRenderMode, PdfRect,
};

use crate::commands::{
    annotation_export::{inherited_entry, page_rotation, visible_page_box},
    edit::PageSpace,
};
use crate::pdf_engine::DocumentHandle;
use crate::utils::error::{AppError, AppResult};

mod rotation;
use rotation::{upright_axes, Rotation};

const MAX_PAGE_CONTENT: usize = 256 * 1024;
const MAX_STREAMS: usize = 32;
const MAX_OPERATORS: usize = 4_096;
const MAX_LINES: usize = 256;
const MAX_GLYPHS: usize = 4_096;
const MAX_RASTER_CHECK_PIXELS: usize = 8_000_000;
const MAX_PAGE_COORDINATE: f64 = 16_384.;
const GEOMETRY_TOLERANCE: f64 = 1. / 64.;
const CROP_MARGIN: f64 = 0.5;
const LINE_GAP: f64 = 0.5;

type Bounds = [f64; 4];

pub(super) struct VisiblePage {
    pub(super) lines: Vec<VisibleLine>,
    pub(super) copy_text: String,
    pub(super) width: f32,
    pub(super) height: f32,
}

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub(super) enum StandardFont {
    Helvetica,
    Courier,
    TimesRoman,
    HelveticaBold,
    TimesBold,
}

/// Coordinates are points in the new visible page, from its bottom-left corner.
pub(super) struct VisibleLine {
    pub(super) text: String,
    pub(super) bounds: Bounds,
    pub(super) font: StandardFont,
    pub(super) font_size: f64,
    pub(super) glyphs: Vec<VisibleGlyph>,
}

pub(super) struct VisibleGlyph {
    pub(super) code: u8,
    pub(super) x: f64,
    pub(super) baseline: f64,
    pub(super) advance: f64,
    pub(super) bounds: Bounds,
}

struct SourcePage {
    crop: Bounds,
    rotation: u16,
    lines: Vec<SourceLine>,
}

struct SourceLine {
    bytes: Vec<u8>,
    origin: [f64; 2],
    font: StandardFont,
    font_size: f64,
}

#[derive(Default)]
struct TextState {
    font: Option<(StandardFont, f64)>,
    origin: Option<[f64; 2]>,
    leading: f64,
    shown_at_origin: bool,
}

pub(super) fn verified_lines(
    source: &Document,
    page_id: ObjectId,
    handle: &DocumentHandle,
    page_index: u16,
) -> AppResult<VisiblePage> {
    let source = source_page(source, page_id).ok_or_else(unsupported)?;
    handle.with_document(move |document| {
        let page = document
            .pages()
            .get(page_index)
            .map_err(|_| unsupported())?;
        let rotation =
            Rotation::checked(&page, source.crop, source.rotation).map_err(|_| unsupported())?;
        verify_page(&page, &rotation, source).ok_or_else(unsupported)
    })
}

fn source_page(document: &Document, id: ObjectId) -> Option<SourcePage> {
    let catalog = document.catalog().ok()?;
    if [b"AcroForm".as_slice(), b"OCProperties"]
        .into_iter()
        .any(|key| catalog.has(key))
    {
        return None;
    }
    let page = document.get_dictionary(id).ok()?;
    if page.has(b"Group") || page.has(b"OC") || page.has(b"Annots") {
        return None;
    }
    PageSpace::for_page(document, id).ok()?;
    let rotation = u16::try_from(page_rotation(document, id).ok()?).ok()?;
    let crop = visible_page_box(document, id).ok()?.map(f64::from);
    if !crop
        .into_iter()
        .all(|coordinate| coordinate.abs() <= MAX_PAGE_COORDINATE)
    {
        return None;
    }
    let (resources, crossed_null) = inherited_entry(document, id, b"Resources").ok()?;
    if crossed_null {
        return None;
    }
    let fonts = if let Some(resources) = resources {
        let resources = resources.as_dict().ok()?;
        if resources
            .iter()
            .any(|(key, _)| !matches!(key.as_slice(), b"Font" | b"ProcSet"))
        {
            return None;
        }
        if resources.has(b"Font") {
            Some(
                resources
                    .get_deref(b"Font", document)
                    .ok()?
                    .as_dict()
                    .ok()?,
            )
        } else {
            None
        }
    } else {
        None
    };
    let content = read_contents(document, page)?;
    let lines = parse_text(document, fonts, &content, rotation)?;
    Some(SourcePage {
        crop,
        rotation,
        lines,
    })
}

fn read_contents(document: &Document, page: &Dictionary) -> Option<Vec<u8>> {
    if !page.has(b"Contents") {
        return Some(Vec::new());
    }
    let stored = page.get(b"Contents").ok()?;
    let streams = match document.dereference(stored).ok()?.1 {
        Object::Stream(_) => std::slice::from_ref(stored),
        Object::Array(streams) if streams.len() <= MAX_STREAMS => streams,
        _ => return None,
    };
    let mut budget = MAX_PAGE_CONTENT;
    let mut content = Vec::new();
    for stream in streams {
        let stream = document.dereference(stream).ok()?.1.as_stream().ok()?;
        let deflated = page_content_encoding(stream)?;
        budget = budget.checked_sub(stream.content.len())?;
        if !content.is_empty() && !content.ends_with(b"\n") && !content.ends_with(b"\r") {
            // Avoid renderer-dependent operator or comment parsing at seams.
            return None;
        }
        if deflated {
            let decoded = stream.decompressed_content_with_limit(budget).ok()?;
            budget = budget.checked_sub(decoded.len())?;
            content.extend_from_slice(&decoded);
        } else {
            content.extend_from_slice(&stream.content);
        }
    }
    Some(content)
}

fn page_content_encoding(stream: &Stream) -> Option<bool> {
    if stream.dict.has(b"F") || stream.dict.has(b"DecodeParms") {
        return None;
    }
    if !stream.dict.has(b"Filter") {
        return Some(false);
    }
    let filter = stream.dict.get(b"Filter").ok()?;
    let filter = match filter {
        Object::Array(filters) if filters.len() == 1 => &filters[0],
        other => other,
    };
    (filter.as_name().ok()? == b"FlateDecode").then_some(true)
}

fn standard_win_ansi_font(font: &Dictionary) -> Option<StandardFont> {
    if font.get(b"Type").ok()?.as_name().ok()? != b"Font"
        || font.get(b"Subtype").ok()?.as_name().ok()? != b"Type1"
        || font.get(b"Encoding").ok()?.as_name().ok()? != b"WinAnsiEncoding"
        || !font.iter().all(|(key, _)| {
            matches!(
                key.as_slice(),
                b"Type" | b"Subtype" | b"BaseFont" | b"Encoding" | b"Name"
            )
        })
    {
        return None;
    }
    match font.get(b"BaseFont").ok()?.as_name().ok()? {
        b"Helvetica" => Some(StandardFont::Helvetica),
        b"Courier" => Some(StandardFont::Courier),
        b"Times-Roman" => Some(StandardFont::TimesRoman),
        b"Helvetica-Bold" => Some(StandardFont::HelveticaBold),
        b"Times-Bold" => Some(StandardFont::TimesBold),
        _ => None,
    }
}

fn parse_text(
    document: &Document,
    fonts: Option<&Dictionary>,
    content: &[u8],
    rotation: u16,
) -> Option<Vec<SourceLine>> {
    let axes = upright_axes(rotation)?;
    let [_, _, up_x, up_y] = axes;
    let displayed_baseline = |[x, y]: [f64; 2]| up_x * x + up_y * y;
    let operations = Content::decode_strict(content).ok()?.operations;
    if operations.len() > MAX_OPERATORS {
        return None;
    }
    let mut depth = 0;
    let mut state = None;
    let mut glyphs = 0;
    let mut has_regular_body = false;
    let mut lines: Vec<SourceLine> = Vec::new();
    for operation in operations {
        let args = operation.operands.as_slice();
        let op = operation.operator.as_str();
        match (state.as_mut(), op) {
            (None, "q") if args.is_empty() && depth < 32 => depth += 1,
            (None, "Q") if args.is_empty() && depth > 0 => depth -= 1,
            (None, "BT") if args.is_empty() => state = Some(TextState::default()),
            (Some(_), "ET") if args.is_empty() => state = None,
            (_, "g") if dark_components(args, 1) => {}
            (_, "rg") if dark_components(args, 3) => {}
            (Some(current), "Tf") => {
                let [Object::Name(name), size] = args else {
                    return None;
                };
                let font = fonts?.get_deref(name, document).ok()?.as_dict().ok()?;
                let size = number(size)?;
                if !(8. ..=120.).contains(&size) {
                    return None;
                }
                current.font = Some((standard_win_ansi_font(font)?, size));
            }
            (Some(current), "Tm") => {
                let [a, b, c, d, x, y] = numbers(args)?;
                if [a, b, c, d] != axes {
                    return None;
                }
                current.reposition([x, y]);
            }
            (Some(current), "Td" | "TD") => {
                let [dx, dy] = numbers(args)?;
                if op == "TD" {
                    current.leading = -dy;
                }
                current.translate(dx, dy, axes)?;
            }
            (Some(current), "TL") => current.leading = numbers::<1>(args)?[0],
            (Some(current), "T*") if args.is_empty() && current.leading > 0. => {
                current.translate(0., -current.leading, axes)?;
            }
            (Some(_), "Tr" | "Tc" | "Tw" | "Ts") if numbers(args) == Some([0.]) => {}
            (Some(_), "Tz") if numbers(args) == Some([100.]) => {}
            (Some(current), "Tj") => {
                let [Object::String(bytes, _)] = args else {
                    return None;
                };
                glyphs += bytes.len();
                if lines.len() == MAX_LINES
                    || glyphs > MAX_GLYPHS
                    || current.shown_at_origin
                    || !valid_literal(bytes)
                {
                    return None;
                }
                let origin = current.origin?;
                if lines.last().is_some_and(|previous| {
                    displayed_baseline(origin) + GEOMETRY_TOLERANCE
                        >= displayed_baseline(previous.origin)
                }) {
                    return None;
                }
                let (font, font_size) = current.font?;
                let bold = matches!(font, StandardFont::HelveticaBold | StandardFont::TimesBold);
                if bold && has_regular_body {
                    return None;
                }
                has_regular_body |= !bold;
                lines.push(SourceLine {
                    bytes: bytes.clone(),
                    origin,
                    font,
                    font_size,
                });
                current.shown_at_origin = true;
            }
            _ => return None,
        }
    }
    // Bold lines qualify only as a standalone heading block above a regular
    // body on the same page. Blank and regular-only pages remain eligible.
    (state.is_none() && depth == 0 && (lines.is_empty() || has_regular_body)).then_some(lines)
}

impl TextState {
    fn reposition(&mut self, origin: [f64; 2]) {
        self.origin = Some(origin);
        self.shown_at_origin = false;
    }

    fn translate(&mut self, dx: f64, dy: f64, axes: [f64; 4]) -> Option<()> {
        let [x, y] = match self.origin {
            Some(origin) => origin,
            None if axes == [1., 0., 0., 1.] => [0., 0.],
            // Td does not establish a rotated basis. Require an initial Tm.
            None => return None,
        };
        let [a, b, c, d] = axes;
        let origin = [x + a * dx + c * dy, y + b * dx + d * dy];
        if !origin
            .into_iter()
            .all(|coordinate| coordinate.abs() <= MAX_PAGE_COORDINATE)
        {
            return None;
        }
        self.reposition(origin);
        Some(())
    }
}

fn number(object: &Object) -> Option<f64> {
    let value = match object {
        Object::Real(value) => f64::from(*value),
        Object::Integer(value) => *value as f64,
        _ => return None,
    };
    (value.abs() <= MAX_PAGE_COORDINATE).then_some(value)
}

fn numbers<const N: usize>(objects: &[Object]) -> Option<[f64; N]> {
    if objects.len() != N {
        return None;
    }
    let mut result = [0.; N];
    for (number_out, object) in result.iter_mut().zip(objects) {
        *number_out = number(object)?;
    }
    Some(result)
}

fn dark_components(objects: &[Object], count: usize) -> bool {
    objects.len() == count
        && objects.iter().all(|component| {
            number(component).is_some_and(|component| (0. ..=0.25).contains(&component))
        })
}

pub(super) fn win_ansi_char(code: u8) -> Option<char> {
    // Exclude NBSP, soft hyphen and spare/fallback slots: they cannot prove
    // literal visible text. The renderer must still agree with each mapping.
    Some(match code {
        0x20..=0x7e | 0xa1..=0xac | 0xae..=0xff => char::from(code),
        0x80 => '€',
        0x82 => '‚',
        0x83 => 'ƒ',
        0x84 => '„',
        0x85 => '…',
        0x86 => '†',
        0x87 => '‡',
        0x88 => 'ˆ',
        0x89 => '‰',
        0x8a => 'Š',
        0x8b => '‹',
        0x8c => 'Œ',
        0x8e => 'Ž',
        0x91 => '‘',
        0x92 => '’',
        0x93 => '“',
        0x94 => '”',
        0x95 => '•',
        0x96 => '–',
        0x97 => '—',
        0x98 => '˜',
        0x99 => '™',
        0x9a => 'š',
        0x9b => '›',
        0x9c => 'œ',
        0x9e => 'ž',
        0x9f => 'Ÿ',
        _ => return None,
    })
}

fn valid_literal(bytes: &[u8]) -> bool {
    let (Some(first), Some(last)) = (bytes.first(), bytes.last()) else {
        return false;
    };
    *first != b' ' && *last != b' ' && bytes.iter().all(|&code| win_ansi_char(code).is_some())
}

fn verify_page(page: &PdfPage<'_>, rotation: &Rotation, source: SourcePage) -> Option<VisiblePage> {
    let SourcePage {
        crop,
        rotation: degrees,
        lines: source,
    } = source;
    if !page.annotations().is_empty() {
        return None;
    }
    let objects = page.objects();
    if objects.len() != source.len() {
        return None;
    }
    for index in 0..objects.len() {
        let object = objects.get(index).ok()?;
        if object.object_type() != PdfPageObjectType::Text || object.has_transparency() {
            return None;
        }
    }
    let text = page.text().ok()?;
    let characters = text.chars();
    if characters.len() > MAX_GLYPHS + 2 * MAX_LINES {
        return None;
    }
    let line_ends: Vec<_> = source
        .iter()
        .take(source.len().saturating_sub(1))
        .scan(0, |total, line| {
            *total += line.bytes.len();
            Some(*total)
        })
        .collect();
    let mut literal_glyphs = Vec::new();
    for index in 0..characters.len() {
        let glyph = characters.get(index).ok()?;
        if glyph.is_generated().ok()? {
            if !matches!(glyph.unicode_char()?, '\r' | '\n')
                || (degrees != 0 && line_ends.binary_search(&literal_glyphs.len()).is_err())
            {
                return None;
            }
        } else {
            literal_glyphs.push(glyph);
        }
    }
    let mut actual = literal_glyphs.iter();
    let mut lines: Vec<VisibleLine> = Vec::with_capacity(source.len());
    for expected in source {
        let line = visible_line(expected, &mut actual, crop, rotation)?;
        if let Some(previous) = lines.last() {
            if line.bounds[3] + LINE_GAP > previous.bounds[1] {
                return None;
            }
        }
        lines.push(line);
    }
    if actual.next().is_some() {
        return None;
    }
    let [left, bottom, right, top] = crop.map(|edge| edge as f32);
    let copy_text = text.inside_rect(PdfRect::new_from_values(bottom, left, top, right));
    let required = lines
        .iter()
        .map(|line| line.text.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    let copy_text = verified_copy_text(copy_text, &required, degrees)?;
    let [width, height] = rotation.size();
    Some(VisiblePage {
        lines,
        copy_text,
        width,
        height,
    })
}

fn verified_copy_text(native: String, required: &str, rotation: u16) -> Option<String> {
    if rotation == 0 {
        return (native.replace("\r\n", "\n") == required).then_some(native);
    }

    // PDFium's bounded copy can omit CR/LF on quarter-turned raw text.
    // Permit omission only between proved displayed lines. Literal spaces
    // and all other characters must match exactly.
    let mut remaining = native.as_str();
    let mut lines = required.split('\n').peekable();
    while let Some(line) = lines.next() {
        remaining = remaining.strip_prefix(line)?;
        if lines.peek().is_some() {
            remaining = remaining
                .strip_prefix("\r\n")
                .or_else(|| remaining.strip_prefix('\n'))
                .unwrap_or(remaining);
        }
    }
    remaining.is_empty().then(|| required.replace('\n', "\r\n"))
}

fn substantially_equal(a: f64, b: f64) -> bool {
    (a - b).abs() <= GEOMETRY_TOLERANCE
}

fn visible_line<'a, 'page: 'a>(
    expected: SourceLine,
    actual: &mut impl Iterator<Item = &'a PdfPageTextChar<'page>>,
    crop: Bounds,
    rotation: &Rotation,
) -> Option<VisibleLine> {
    let renderer = rotation.raw_crop();
    let expected_origin = rotation.point(expected.origin);
    let mut glyphs: Vec<VisibleGlyph> = Vec::with_capacity(expected.bytes.len());
    let mut text = String::new();
    let mut bounds = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for code in expected.bytes {
        let glyph = actual.next()?;
        let character = win_ansi_char(code)?;
        let matrix = glyph.matrix().ok()?;
        if glyph.unicode_char()? != character
            || glyph.render_mode().ok()? != PdfPageTextRenderMode::FilledUnstroked
            || !rotation
                .admits_matrix([matrix.a(), matrix.b(), matrix.c(), matrix.d()].map(f64::from))
            || !substantially_equal(
                f64::from(glyph.unscaled_font_size().value),
                expected.font_size,
            )
        {
            return None;
        }
        let color = glyph.fill_color().ok()?;
        if color.alpha() != 255
            || [color.red(), color.green(), color.blue()]
                .into_iter()
                .any(|channel| channel > 65)
        {
            return None;
        }
        let (raw_x, raw_y) = glyph.origin().ok()?;
        let [x, baseline] = rotation.point([f64::from(raw_x.value), f64::from(raw_y.value)]);
        if !x.is_finite() || !substantially_equal(baseline, expected_origin[1]) {
            return None;
        }
        let loose = glyph.loose_bounds().ok()?;
        let rect = if character == ' ' {
            loose
        } else {
            glyph.tight_bounds().ok()?
        };
        let raw_bounds = rect_edges(rect);
        if !within_crop(raw_bounds, crop) || !within_crop(raw_bounds, renderer) {
            return None;
        }
        if let Some(previous) = glyphs.last_mut() {
            let distance = x - previous.x;
            if !(GEOMETRY_TOLERANCE..=expected.font_size * 1.25).contains(&distance) {
                return None;
            }
            previous.advance = distance;
        } else if !substantially_equal(x, expected_origin[0]) {
            return None;
        }
        let advance = rotation.rect(rect_edges(loose))?[2] - x;
        if !(GEOMETRY_TOLERANCE..=expected.font_size * 1.25).contains(&advance) {
            return None;
        }
        let glyph_bounds = rotation.rect(raw_bounds)?;
        if character != ' ' {
            bounds = [
                bounds[0].min(glyph_bounds[0]),
                bounds[1].min(glyph_bounds[1]),
                bounds[2].max(glyph_bounds[2]),
                bounds[3].max(glyph_bounds[3]),
            ];
        }
        text.push(character);
        glyphs.push(VisibleGlyph {
            code,
            x,
            baseline,
            advance,
            bounds: glyph_bounds,
        });
    }
    Some(VisibleLine {
        text,
        bounds,
        font: expected.font,
        font_size: expected.font_size,
        glyphs,
    })
}

fn rect_edges(rect: PdfRect) -> Bounds {
    [
        rect.left().value,
        rect.bottom().value,
        rect.right().value,
        rect.top().value,
    ]
    .map(f64::from)
}

fn within_crop([left, bottom, right, top]: Bounds, crop: Bounds) -> bool {
    left < right
        && bottom < top
        && left >= crop[0] + CROP_MARGIN
        && bottom >= crop[1] + CROP_MARGIN
        && right <= crop[2] - CROP_MARGIN
        && top <= crop[3] - CROP_MARGIN
}

pub(super) fn verify_raster(
    lines: &[VisibleLine],
    width_points: f32,
    height_points: f32,
    rgb: &[u8],
    width: u32,
    height: u32,
) -> AppResult<()> {
    let width = width as usize;
    let height = height as usize;
    if width == 0
        || height == 0
        || width
            .checked_mul(height)
            .and_then(|pixels| pixels.checked_mul(3))
            != Some(rgb.len())
        || ![width_points, height_points]
            .into_iter()
            .all(|points| points.is_finite() && points > 0.)
    {
        return Err(unsupported());
    }
    let sx = width as f64 / f64::from(width_points);
    let sy = height as f64 / f64::from(height_points);
    let mut remaining = MAX_RASTER_CHECK_PIXELS;
    for glyph in lines
        .iter()
        .flat_map(|line| &line.glyphs)
        .filter(|glyph| glyph.code != b' ')
    {
        let [left, bottom, right, top] = glyph.bounds;
        let x0 = (left * sx).floor() as usize;
        let x1 = (right * sx).ceil() as usize;
        let y0 = (height as f64 - top * sy).floor() as usize;
        let y1 = (height as f64 - bottom * sy).ceil() as usize;
        if x1 <= x0 || y1 <= y0 || x1 > width || y1 > height {
            return Err(unsupported());
        }
        remaining = remaining
            .checked_sub((x1 - x0) * (y1 - y0))
            .ok_or_else(unsupported)?;
        let has_dark_ink = (y0..y1).any(|y| {
            let row = y * width;
            rgb[3 * (row + x0)..3 * (row + x1)]
                .as_chunks::<3>()
                .0
                .iter()
                .any(|pixel| pixel.iter().all(|&channel| channel <= 160))
        });
        if !has_dark_ink {
            return Err(unsupported());
        }
    }
    Ok(())
}

fn unsupported() -> AppError {
    AppError::InvalidInput(
        "Could not prove that the original text is visible and selectable on every page.".into(),
    )
}

#[cfg(test)]
mod tests {
    use lopdf::dictionary;

    use super::*;

    fn font(base_font: &str) -> Dictionary {
        dictionary! {
            "Type" => "Font", "BaseFont" => base_font, "Subtype" => "Type1", "Encoding" => "WinAnsiEncoding",
        }
    }

    fn fonts() -> Dictionary {
        dictionary! { "F0" => font("Helvetica") }
    }

    fn text_ops(content: &[u8]) -> Option<Vec<SourceLine>> {
        parse_text(&Document::new(), Some(&fonts()), content, 0)
    }

    const EXAMPLE: &[u8] = b"q 0.1 g BT /F0 16 Tf 1 0 0 1 60.5 265 Tm (R\\351sum\\351 ID 12) Tj 0 -21 TD (Total 1,234.50) Tj T* (Caf\\351) Tj ET Q\n";

    #[test]
    fn accepts_literal_winansi_and_horizontal_positioning() {
        let lines = text_ops(EXAMPLE).unwrap();
        let texts: Vec<String> = lines
            .iter()
            .map(|line| {
                line.bytes
                    .iter()
                    .copied()
                    .map(|code| win_ansi_char(code).unwrap())
                    .collect()
            })
            .collect();
        assert_eq!(texts, ["Résumé ID 12", "Total 1,234.50", "Café"]);
        assert_eq!(lines[0].origin, [60.5, 265.]);
        assert_eq!(lines[1].origin, [60.5, 244.]);
        assert_eq!(lines[2].origin, [60.5, 223.]);
        assert_eq!(lines[0].font_size, 16.);
        for code in [0x00, 0x7f, 0x81, 0x8d, 0x8f, 0x90, 0x9d, 0xa0, 0xad] {
            assert_eq!(win_ansi_char(code), None);
        }
        assert_eq!(win_ansi_char(0xc5), Some('Å'));
        assert_eq!(win_ansi_char(0x80), Some('€'));
        assert_eq!(win_ansi_char(0x97), Some('—'));
        assert!(!valid_literal(b" leading"));
        assert!(!valid_literal(b"trailing "));
    }

    #[test]
    fn refuses_hidden_nonhorizontal_and_untrusted_mixed_paint() {
        for operation in [
            b"/Alpha gs".as_slice(),
            b"0 0 20 80 re W n",
            b"1 g",
            b"0.5 0 0 rg",
            b"/Photo Do",
            b"0 0 20 80 re f",
            b"/OC /Hidden BDC EMC",
            b"2 0 0 2 0 0 cm",
            b"q",
        ] {
            assert!(text_ops(&[operation, b"\n", EXAMPLE].concat()).is_none());
        }
        for program in [
            b"BT /F0 12 Tf 12 50 Td 3 Tr (Hidden) Tj ET".as_slice(),
            b"BT /F0 12 Tf 12 50 Td 1 Tc (Tracking) Tj ET",
            b"BT /F0 12 Tf 0 1 -1 0 12 50 Tm (Rotated) Tj ET",
            b"BT /F0 12 Tf 1 0 0 1 12 50 Tm (Literal) Tj (Position unknown) Tj ET",
            b"BT /F0 12 Tf 1 0 0 1 12 50 Tm [(Position adjusted) 50] TJ ET",
        ] {
            assert!(text_ops(program).is_none());
        }
    }

    #[test]
    fn quarter_turns_require_upright_matrices_and_move_in_text_space() {
        let pdf = Document::new();
        let fonts = fonts();
        for (rotation, matrix, next, last) in [
            (0, "1 0 0 1", [96., 99.], [96., 78.]),
            (90, "0 1 -1 0", [121., 116.], [142., 116.]),
            (180, "-1 0 0 -1", [104., 141.], [104., 162.]),
            (270, "0 -1 1 0", [79., 124.], [58., 124.]),
        ] {
            let program = format!(
                "BT /F0 16 Tf {matrix} 100 120 Tm (Title) Tj -4 -21 TD (Total 1,234.50) Tj T* (End) Tj ET"
            );
            let lines = parse_text(&pdf, Some(&fonts), program.as_bytes(), rotation).unwrap();
            assert_eq!(lines[0].origin, [100., 120.]);
            assert_eq!(lines[1].origin, next);
            assert_eq!(lines[2].origin, last);
            assert!(parse_text(
                &pdf,
                Some(&fonts),
                program.as_bytes(),
                (rotation + 90) % 360
            )
            .is_none());
        }
        let no_basis = b"BT /F0 16 Tf 100 120 Td (Sideways) Tj ET";
        assert!(parse_text(&pdf, Some(&fonts), no_basis, 90).is_none());
        let upside_down = b"BT /F0 16 Tf 0 -1 1 0 100 120 Tm (Inverted) Tj ET";
        assert!(parse_text(&pdf, Some(&fonts), upside_down, 90).is_none());
        let backwards = b"BT /F0 16 Tf 0 1 -1 0 100 120 Tm (Title) Tj 0 21 Td (Previous) Tj ET";
        assert!(parse_text(&pdf, Some(&fonts), backwards, 90).is_none());
    }

    #[test]
    fn rotated_copy_allows_omitted_breaks_only_between_complete_lines() {
        let expected = "Résumé ID 12\nTotal 1,234.50\nCafé";
        let canonical = "Résumé ID 12\r\nTotal 1,234.50\r\nCafé";
        for rotation in [90, 180, 270] {
            for native in [
                canonical,
                "Résumé ID 12\r\nTotal 1,234.50Café",
                "Résumé ID 12Total 1,234.50\nCafé",
            ] {
                assert_eq!(
                    verified_copy_text(native.into(), expected, rotation).as_deref(),
                    Some(canonical)
                );
            }
            for native in [
                "Résumé ID\r\n 12Total 1,234.50Café",
                "Résumé ID  12Total 1,234.50Café",
                "Résumé ID 12Total1,234.50Café",
                "Résumé ID 12Total 1,234.50 Cafe",
                "Résumé ID 12\r\n\r\nTotal 1,234.50Café",
            ] {
                assert!(verified_copy_text(native.into(), expected, rotation).is_none());
            }
        }
        assert!(verified_copy_text("Résumé ID 12Total 1,234.50Café".into(), expected, 0).is_none());
        assert_eq!(
            verified_copy_text(canonical.into(), expected, 0).as_deref(),
            Some(canonical)
        );
    }

    #[test]
    fn tracks_exact_regular_standard_fonts_across_lines() {
        let fonts = dictionary! {
            "F0" => font("Helvetica"),
            "F1" => font("Courier"),
            "F2" => font("Times-Roman"),
        };
        let program = b"BT /F1 14 Tf 50 265 Td (R\\351sum\\351 1,234.50) Tj 0 -21 Td /F2 12 Tf (R\\351sum\\351 1,234.50) Tj 0 -20 Td /F0 16 Tf (R\\351sum\\351 1,234.50) Tj ET";
        let lines = parse_text(&Document::new(), Some(&fonts), program, 0).unwrap();
        assert_eq!(lines.len(), 3);
        assert_eq!(
            (lines[0].font, lines[0].font_size),
            (StandardFont::Courier, 14.)
        );
        assert_eq!(
            (lines[1].font, lines[1].font_size),
            (StandardFont::TimesRoman, 12.)
        );
        assert_eq!(
            (lines[2].font, lines[2].font_size),
            (StandardFont::Helvetica, 16.)
        );
        for line in &lines {
            assert_eq!(line.bytes.as_slice(), b"R\xe9sum\xe9 1,234.50");
        }
    }

    #[test]
    fn accepts_whole_leading_bold_lines_above_regular_text_at_each_rotation() {
        let pdf = Document::new();
        let fonts = dictionary! {
            "F0" => font("Helvetica"),
            "FH" => font("Helvetica-Bold"),
            "FT" => font("Times-Bold"),
        };
        for (rotation, matrix) in [
            (0, "1 0 0 1"),
            (90, "0 1 -1 0"),
            (180, "-1 0 0 -1"),
            (270, "0 -1 1 0"),
        ] {
            let program = format!(
                "BT /FH 20 Tf {matrix} 150 150 Tm (Heading A) Tj 0 -27 Td /FT 18 Tf (Heading B) Tj 0 -22 Td /F0 12 Tf (Body) Tj ET"
            );
            let lines = parse_text(&pdf, Some(&fonts), program.as_bytes(), rotation).unwrap();
            assert_eq!(lines.len(), 3);
            assert_eq!(
                (lines[0].font, lines[0].font_size),
                (StandardFont::HelveticaBold, 20.)
            );
            assert_eq!(
                (lines[1].font, lines[1].font_size),
                (StandardFont::TimesBold, 18.)
            );
            assert_eq!(
                (lines[2].font, lines[2].font_size),
                (StandardFont::Helvetica, 12.)
            );
        }
    }

    #[test]
    fn refuses_bold_only_pages_bold_body_and_mixed_heading_runs() {
        let pdf = Document::new();
        let fonts = dictionary! {
            "F0" => font("Helvetica"),
            "FH" => font("Helvetica-Bold"),
            "FT" => font("Times-Bold"),
        };
        for program in [
            b"BT /FH 20 Tf 40 170 Td (Only a heading) Tj ET".as_slice(),
            b"BT /FT 20 Tf 40 170 Td (Heading) Tj 0 -25 Td (Also bold) Tj ET",
            b"BT /F0 12 Tf 40 170 Td (Regular) Tj 0 -25 Td /FT 20 Tf (Late bold line) Tj ET",
            b"BT /FH 20 Tf 40 170 Td (Heading) Tj 0 -25 Td /F0 12 Tf (Regular) Tj 0 -25 Td /FT 20 Tf (Late bold line) Tj ET",
            b"BT /FH 18 Tf 40 170 Td (Mixed) Tj /F0 18 Tf (Run) Tj 0 -25 Td (Regular) Tj ET",
            b"BT /FH 18 Tf 40 170 Td (Mixed) Tj /FT 18 Tf 1 0 0 1 150 170 Tm (Run) Tj 0 -25 Td /F0 12 Tf (Regular) Tj ET",
            b"BT /FH 18 Tf 40 170 Td 3 Tr (Hidden) Tj 0 -25 Td /F0 12 Tf 0 Tr (Regular) Tj ET",
            b"q 0 0 100 200 re W n BT /FH 18 Tf 40 170 Td (Clipped heading) Tj 0 -25 Td /F0 12 Tf (Regular) Tj ET Q",
        ] {
            assert!(parse_text(&pdf, Some(&fonts), program, 0).is_none());
        }
    }

    #[test]
    fn refuses_multiple_font_runs_on_the_same_baseline() {
        let fonts = dictionary! { "F0" => font("Courier"), "F1" => font("Times-Roman") };
        let program =
            b"BT /F0 14 Tf 50 265 Td (Total) Tj /F1 14 Tf 1 0 0 1 260 265 Tm (1,234.50) Tj ET";
        assert!(parse_text(&Document::new(), Some(&fonts), program, 0).is_none());
    }

    #[test]
    fn refuses_lookalikes_styled_faces_and_nonstandard_type1_dictionaries() {
        for name in [
            "CourierNew",
            "Courier-Bold",
            "Courier-Oblique",
            "TimesRoman",
            "TimesNewRoman",
            "Times-Italic",
            "Times-BoldItalic",
            "Helvetica-Oblique",
            "Helvetica-BoldOblique",
            "Arial-Bold",
            "HelveticaBold",
            "ABCDEF+Helvetica-Bold",
            "ABCDEF+Times-Bold",
            "ABCDEF+Times-Roman",
        ] {
            assert!(standard_win_ansi_font(&font(name)).is_none());
        }
        for name in [
            "Helvetica",
            "Courier",
            "Times-Roman",
            "Helvetica-Bold",
            "Times-Bold",
        ] {
            for key in [
                "ToUnicode",
                "FontDescriptor",
                "FirstChar",
                "LastChar",
                "Widths",
                "CharProcs",
            ] {
                let mut font = font(name);
                font.set(key, Object::Reference((20, 0)));
                assert!(standard_win_ansi_font(&font).is_none());
            }
            for encoding in ["StandardEncoding", "MacRomanEncoding"] {
                let mut font = font(name);
                font.set("Encoding", encoding);
                assert!(standard_win_ansi_font(&font).is_none());
            }
            let mut font = font(name);
            font.remove(b"Encoding");
            assert!(standard_win_ansi_font(&font).is_none());
            font.set("Encoding", dictionary! { "BaseEncoding" => "WinAnsiEncoding", "Differences" => vec![65.into(), Object::Name(b"B".to_vec())] });
            assert!(standard_win_ansi_font(&font).is_none());
            font.set("Encoding", "WinAnsiEncoding");
            font.set("Subtype", "TrueType");
            assert!(standard_win_ansi_font(&font).is_none());
        }
    }

    #[test]
    fn supports_inherited_crop_and_plain_flate_and_rejects_bad_box_or_predictor() {
        let mut pdf = Document::new();
        let root = pdf.new_object_id();
        let catalog = pdf.add_object(dictionary! { "Type" => "Catalog", "Pages" => root });
        pdf.trailer.set("Root", catalog);
        let mut program = EXAMPLE.to_vec();
        program.extend_from_slice(&[b' '; 2048]);
        let mut stream = Stream::new(Dictionary::new(), program);
        stream.compress().unwrap();
        let content = pdf.add_object(stream);
        let page = pdf
            .add_object(dictionary! { "Type" => "Page", "Contents" => content, "Parent" => root });
        pdf.objects.insert(
            root,
            dictionary! {
                "Type" => "Pages", "Kids" => vec![Object::Reference(page)], "Count" => 1,
                "MediaBox" => vec![0.into(), 0.into(), 500.into(), 340.into()],
                "CropBox" => vec![35.into(), 30.into(), 465.into(), 310.into()],
                "Resources" => dictionary! { "Font" => fonts() },
            }
            .into(),
        );
        let source = source_page(&pdf, page).unwrap();
        assert_eq!(source.crop, [35., 30., 465., 310.]);
        assert_eq!(source.rotation, 0);
        assert_eq!(source.lines.len(), 3);
        pdf.get_dictionary_mut(page)
            .unwrap()
            .set("CropBox", Object::Null);
        assert!(source_page(&pdf, page).is_none());
        pdf.get_dictionary_mut(page).unwrap().remove(b"CropBox");
        let Object::Stream(stream) = pdf.get_object_mut(content).unwrap() else {
            panic!("expected stream")
        };
        stream.dict.set(
            "DecodeParms",
            dictionary! { "Predictor" => 12, "Columns" => i32::MAX },
        );
        assert!(source_page(&pdf, page).is_none());
    }

    #[test]
    fn requires_dark_composited_ink_in_each_literal_glyph_and_a_full_crop_margin() {
        let glyph = |code, bounds: Bounds| VisibleGlyph {
            code,
            x: bounds[0],
            baseline: bounds[1],
            advance: 2.,
            bounds,
        };
        let line = VisibleLine {
            text: "A B".into(),
            font: StandardFont::Helvetica,
            font_size: 12.,
            bounds: [1., 1., 8., 3.],
            glyphs: vec![
                glyph(b'A', [1., 1., 3., 3.]),
                glyph(b' ', [3., 1., 6., 3.]),
                glyph(b'B', [6., 1., 8., 3.]),
            ],
        };
        let mut rgb = vec![255; 10 * 10 * 3];
        let paint = |rgb: &mut [u8], x: usize, y: usize, value| {
            rgb[3 * (y * 10 + x)..3 * (y * 10 + x + 1)].fill(value)
        };
        paint(&mut rgb, 2, 8, 25);
        paint(&mut rgb, 4, 8, 25);
        assert!(verify_raster(std::slice::from_ref(&line), 10., 10., &rgb, 10, 10).is_err());
        paint(&mut rgb, 7, 8, 200);
        assert!(verify_raster(std::slice::from_ref(&line), 10., 10., &rgb, 10, 10).is_err());
        paint(&mut rgb, 7, 8, 25);
        assert!(verify_raster(&[line], 10., 10., &rgb, 10, 10).is_ok());
        assert!(!within_crop([0.49, 1., 5., 8.], [0., 0., 10., 10.]));
        assert!(within_crop([0.51, 1., 5., 8.], [0., 0., 10., 10.]));
    }
}
