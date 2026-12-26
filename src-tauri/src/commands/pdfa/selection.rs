//! Encode the verified visible text as an invisible, position-matched layer.
use std::io::Write;

use super::visible::{win_ansi_char, VisibleGlyph, VisibleLine, VisiblePage};
use super::writer::PdfWriter;
use super::MAX_PRESERVED_GLYPHS;
use crate::utils::error::{AppError, AppResult};

const UNITS_PER_EM: f64 = 1000.;
const MAX_METRIC: f64 = 4000.;
const POSITION_TOLERANCE: f64 = 0.02;
const METRIC_TOLERANCE: f64 = 0.1;
const TJ_PRECISION: f64 = 0.001;
const FONT_NAME: &str = "ArchiveSelection";

#[derive(Clone, Copy)]
struct Metric {
    width: f64,
    bounds: [f64; 4],
}

/// Each character has original numeric metrics derived from the verified
/// source placement. The generated Type 3 glyphs paint nothing and carry no
/// source font program, artwork, or metadata.
pub(super) struct Font {
    glyphs: [Option<Metric>; 256],
}

impl Font {
    pub(super) fn new(pages: &[VisiblePage]) -> AppResult<Self> {
        let mut font = Self {
            glyphs: [None; 256],
        };
        let mut budget = MAX_PRESERVED_GLYPHS;
        let mut has_text = false;
        for page in pages {
            for line in &page.lines {
                budget = budget.checked_sub(line.glyphs.len()).ok_or_else(invalid)?;
                let glyphs = checked_line(line, page.width, page.height)?;
                for glyph in glyphs {
                    let metric = measure(glyph, line.font_size)?;
                    let saved = font.glyphs[usize::from(glyph.code)].get_or_insert(metric);
                    if !saved.matches(metric, line.font_size) {
                        return Err(invalid());
                    }
                    has_text = true;
                }
            }
        }
        has_text.then_some(font).ok_or_else(invalid)
    }

    pub(super) fn build(
        &self,
        lines: &[VisibleLine],
        width: f32,
        height: f32,
    ) -> AppResult<Vec<u8>> {
        if lines.is_empty() {
            return Ok(Vec::new());
        }
        let mut content = Vec::new();
        content.write_all(b"q\nBT\n3 Tr\n")?;
        for line in lines {
            let glyphs = checked_line(line, width, height)?;
            let origin = &glyphs[0];
            let size = line.font_size;
            writeln!(
                content,
                "/SEL {size:.6} Tf\n1 0 0 1 {:.6} {:.6} Tm\n[<",
                origin.x, origin.baseline
            )?;
            let mut cursor = origin.x;
            for glyph in glyphs {
                let metric = self.glyphs[usize::from(glyph.code)].ok_or_else(invalid)?;
                let adjustment = (cursor - glyph.x) / size * UNITS_PER_EM;
                if adjustment.abs() >= TJ_PRECISION {
                    write!(content, "> {adjustment:.6} <")?;
                    cursor = glyph.x;
                }
                write!(content, "{:02X}", glyph.code)?;
                cursor += metric.width / UNITS_PER_EM * size;
            }
            content.write_all(b">] TJ\n")?;
        }
        content.write_all(b"ET\nQ\n")?;
        Ok(content)
    }

    pub(super) fn write(&self, pdf: &mut PdfWriter<impl Write>, id: u32) -> AppResult<()> {
        let used: Vec<_> = (u8::MIN..=u8::MAX)
            .filter_map(|code| self.glyphs[usize::from(code)].map(|metric| (code, metric)))
            .collect();
        let &(first, first_metric) = used.first().ok_or_else(invalid)?;
        let &(last, _) = used.last().ok_or_else(invalid)?;
        let [left, bottom, right, top] =
            used.iter().fold(first_metric.bounds, |acc, (_, metric)| {
                let [left, bottom, right, top] = metric.bounds;
                [
                    acc[0].min(left),
                    acc[1].min(bottom),
                    acc[2].max(right),
                    acc[3].max(top),
                ]
            });
        let (cmap, notdef) = (id + 1, id + 2);
        let mut dictionary = Vec::new();
        write!(
            dictionary,
            "<< /Type /Font /Subtype /Type3 /Name /{FONT_NAME} \
             /FontBBox [{left:.6} {bottom:.6} {right:.6} {top:.6}] \
             /FontMatrix [0.001 0 0 0.001 0 0] /FirstChar {first} /LastChar {last} /Widths ["
        )?;
        for code in first..=last {
            let width = self.glyphs[usize::from(code)].map_or(0.0, |metric| metric.width);
            write!(dictionary, "{width:.6} ")?;
        }
        write!(dictionary, "] /CharProcs << /.notdef {notdef} 0 R ")?;
        for (index, (code, _)) in used.iter().enumerate() {
            let glyph_id = notdef + 1 + index as u32;
            write!(dictionary, "/g{code:02X} {glyph_id} 0 R ")?;
        }
        dictionary.write_all(b">> /Encoding << /Type /Encoding /Differences [")?;
        for (code, _) in &used {
            write!(dictionary, "{code} /g{code:02X} ")?;
        }
        write!(dictionary, "] >> /Resources << >> /ToUnicode {cmap} 0 R >>")?;
        let dictionary = std::str::from_utf8(&dictionary).map_err(|_| invalid())?;
        pdf.object(format_args!("{dictionary}"))?;
        pdf.stream(format_args!(""), &unicode_cmap(&used)?)?;
        pdf.stream(format_args!(""), b"0 0 d0\n")?;
        for (_, metric) in used {
            let [left, bottom, right, top] = metric.bounds;
            let program = format!(
                "{:.6} 0 {left:.6} {bottom:.6} {right:.6} {top:.6} d1\n",
                metric.width
            );
            pdf.stream(format_args!(""), program.as_bytes())?;
        }
        Ok(())
    }
}

impl Metric {
    fn matches(self, other: Self, size: f64) -> bool {
        let delta = (self.width - other.width).abs();
        self.bounds
            .into_iter()
            .zip(other.bounds)
            .map(|(old, new)| (old - new).abs())
            .fold(delta, f64::max)
            * size
            / UNITS_PER_EM
            <= METRIC_TOLERANCE
    }
}

fn measure(glyph: &VisibleGlyph, size: f64) -> AppResult<Metric> {
    let [left, bottom, right, top] = glyph.bounds;
    let scale = UNITS_PER_EM / size;
    let width = (glyph.advance * scale).round();
    let bounds = if glyph.code == b' ' {
        // The proof uses the loose space box to establish its layout. Keep
        // the synthetic space at the baseline so it cannot enlarge a search hit.
        [0., 0., width, 1.]
    } else {
        [
            (left - glyph.x) * scale,
            (bottom - glyph.baseline) * scale,
            (right - glyph.x) * scale,
            (top - glyph.baseline) * scale,
        ]
    };
    if !(0. ..=MAX_METRIC).contains(&width)
        || width == 0.
        || !bounds.iter().all(|metric| metric.abs() <= MAX_METRIC)
    {
        return Err(invalid());
    }
    Ok(Metric { width, bounds })
}

fn checked_line(line: &VisibleLine, width: f32, height: f32) -> AppResult<&[VisibleGlyph]> {
    let glyphs = line.glyphs.as_slice();
    let first = glyphs.first().ok_or_else(invalid)?;
    let (width, height) = (f64::from(width), f64::from(height));
    if !(1. ..=1024.).contains(&line.font_size)
        || !width.is_finite()
        || !height.is_finite()
        || width <= 0.
        || height <= 0.
        || !contains(line.bounds, width, height)
    {
        return Err(invalid());
    }
    let mut chars = line.text.chars();
    let mut last_x = None;
    for glyph in glyphs {
        let character = win_ansi_char(glyph.code).ok_or_else(invalid)?;
        if chars.next() != Some(character)
            || !(0. ..=width).contains(&glyph.x)
            || !(0. ..=height).contains(&glyph.baseline)
            || (glyph.baseline - first.baseline).abs() > POSITION_TOLERANCE
            || last_x.is_some_and(|x| glyph.x <= x)
            || !contains(glyph.bounds, width, height)
        {
            return Err(invalid());
        }
        last_x = Some(glyph.x);
    }
    if chars.next().is_some() {
        return Err(invalid());
    }
    Ok(glyphs)
}

fn contains([left, bottom, right, top]: [f64; 4], width: f64, height: f64) -> bool {
    (-POSITION_TOLERANCE..=width + POSITION_TOLERANCE).contains(&left)
        && (-POSITION_TOLERANCE..=height + POSITION_TOLERANCE).contains(&bottom)
        && (left..=width + POSITION_TOLERANCE).contains(&right)
        && (bottom..=height + POSITION_TOLERANCE).contains(&top)
}

fn unicode_cmap(used: &[(u8, Metric)]) -> AppResult<Vec<u8>> {
    let mut cmap = Vec::new();
    writeln!(
        cmap,
        "/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n\
         /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
         /CMapName /{FONT_NAME}-UCS def\n/CMapType 2 def\n\
         1 begincodespacerange\n<00> <FF>\nendcodespacerange"
    )?;
    for chunk in used.chunks(100) {
        writeln!(cmap, "{} beginbfchar", chunk.len())?;
        for (code, _) in chunk {
            let character = u32::from(win_ansi_char(*code).ok_or_else(invalid)?);
            writeln!(cmap, "<{code:02X}> <{character:04X}>")?;
        }
        cmap.write_all(b"endbfchar\n")?;
    }
    cmap.write_all(b"endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n")?;
    Ok(cmap)
}

fn invalid() -> AppError {
    AppError::InvalidInput(
        "The visible text could not be preserved with its original placement.".into(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::{content::Content, Object};

    fn glyph(code: u8, x: f64, advance: f64) -> VisibleGlyph {
        VisibleGlyph {
            code,
            x,
            baseline: 25.,
            advance,
            bounds: [x + 0.5, 24., x + advance - 0.5, 32.],
        }
    }

    fn page() -> VisiblePage {
        VisiblePage {
            lines: vec![VisibleLine {
                text: "É A".into(),
                bounds: [16., 21., 38., 33.],
                font_size: 10.,
                glyphs: vec![
                    glyph(0xC9, 17., 6.),
                    glyph(b' ', 23., 3.),
                    glyph(b'A', 28., 6.),
                ],
            }],
            copy_text: "É A".into(),
            width: 100.,
            height: 100.,
        }
    }

    #[test]
    fn encodes_verified_codes_with_an_invisible_positioned_text_run() {
        let pages = [page()];
        let font = Font::new(&pages).unwrap();
        let data = font.build(&pages[0].lines, 100., 100.).unwrap();
        let operations = Content::decode_strict(&data).unwrap().operations;
        assert_eq!(
            operations
                .iter()
                .map(|op| op.operator.as_str())
                .collect::<Vec<_>>(),
            ["q", "BT", "Tr", "Tf", "Tm", "TJ", "ET", "Q"]
        );
        assert_eq!(operations[2].operands, [Object::Integer(3)]);
        let items = operations[5].operands[0].as_array().unwrap();
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].as_str().unwrap(), [0xC9, b' ']);
        assert_eq!(items[1].as_float().unwrap(), -200.);
        assert_eq!(items[2].as_str().unwrap(), b"A");

        let space = font.glyphs[usize::from(b' ')].unwrap();
        assert_eq!(space.bounds, [0., 0., 300., 1.]);
        let cmap = unicode_cmap(&[
            (b' ', space),
            (b'A', font.glyphs[usize::from(b'A')].unwrap()),
            (0xC9, font.glyphs[0xC9].unwrap()),
        ])
        .unwrap();
        let cmap = std::str::from_utf8(&cmap).unwrap();
        assert!(cmap.contains("3 beginbfchar\n<20> <0020>\n<41> <0041>\n<C9> <00C9>\n"));
        assert!(font.build(&[], 100., 100.).unwrap().is_empty());
    }

    #[test]
    fn declines_mismatched_character_geometry_and_unstable_metrics() {
        let mut bad = page();
        bad.lines[0].text = "E A".into();
        assert!(Font::new(&[bad]).is_err());

        let mut bad = page();
        bad.lines[0].glyphs[0].bounds[0] = f64::NAN;
        assert!(Font::new(&[bad]).is_err());

        let mut bad = page();
        bad.lines[0].glyphs[0].bounds[3] = 100.5;
        assert!(Font::new(&[bad]).is_err());

        let mut bad = page();
        bad.lines[0].glyphs[0].bounds[3] += 1.;
        assert!(Font::new(&[page(), bad]).is_err());
    }
}
