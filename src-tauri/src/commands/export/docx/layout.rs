//! Visible text extraction with conservative column and table recognition.
use pdfium_render::prelude::{PdfPageTextChar, PdfPageTextRenderMode, PdfRect};

mod columns;
mod positioned;
mod table;

use std::ops::Range;

use positioned::{Glyph, PositionedPage};

use super::invalid_geometry;
use crate::pdf_engine::{geometry::PageGeometry, DocumentHandle};
use crate::utils::error::{AppError, AppResult};

const MAX_PAGE_CHARACTERS: i32 = 200_000;
pub(super) const MAX_TABLE_ROWS: usize = 128;
pub(super) const MAX_TABLE_COLUMNS: usize = 12;

#[derive(Clone, Copy)]
pub(super) struct SourcePage {
    pub crop: [f32; 4],
    pub rotation: u16,
}

pub(super) struct Paragraph {
    pub text: String,
    pub heading: bool,
}

pub(super) enum Block {
    Paragraph(Paragraph),
    Table(Vec<Vec<String>>),
}

struct Run {
    text: String,
    left: f32,
    right: f32,
    size: f32,
}

struct Row {
    runs: Vec<Run>,
    top: f32,
    bottom: f32,
    baseline: f32,
}

struct TableMatch {
    range: Range<usize>,
    cells: Vec<Vec<String>>,
}

pub(super) fn extract(
    handle: &DocumentHandle,
    index: u16,
    source: SourcePage,
) -> AppResult<Vec<Block>> {
    let (lines, positioned, page_width) = handle.with_document(move |document| {
        let page = document.pages().get(index)?;
        let geometry = PageGeometry::from_page(&page)?;
        if source.rotation != geometry.rotation {
            return Err(invalid_geometry());
        }
        let renderer_box =
            PdfRect::new_from_values(0., 0., 1., 1.).transform(geometry.image_matrix);
        let [left, bottom, right, top] = source.crop;
        let visible = [
            left.max(renderer_box.left().value),
            bottom.max(renderer_box.bottom().value),
            right.min(renderer_box.right().value),
            top.min(renderer_box.top().value),
        ];
        if visible[0] >= visible[2] || visible[1] >= visible[3] {
            return Err(invalid_geometry());
        }

        let text = page.text()?;
        let count = text.len();
        if count < 0 {
            return Err(AppError::PdfEngine(
                "Could not read the PDF text page.".into(),
            ));
        }
        if count > MAX_PAGE_CHARACTERS {
            return Err(AppError::InvalidInput(
                "A PDF page contains too much text for editable DOCX export.".into(),
            ));
        }
        let mut lines = PageLines::default();
        let mut positioned =
            (source.rotation == 0 && count <= positioned::MAX_GLYPHS).then(PositionedPage::default);
        let chars = text.chars();
        for index in 0..chars.len() {
            let item = chars.get(index)?;
            let Some(ch) = item.unicode_char() else {
                lines.skip_glyph();
                if let Some(positioned) = &mut positioned {
                    positioned.skip_glyph();
                }
                continue;
            };
            if ch.is_whitespace() {
                lines.whitespace(ch);
                if let Some(positioned) = &mut positioned {
                    positioned.whitespace(ch);
                }
                continue;
            }
            if positioned.is_some() && positioned::bidi_control(ch) {
                positioned = None;
            }
            if ch.is_control() || matches!(ch, '\u{fffe}' | '\u{ffff}') || item.is_generated()? {
                lines.skip_glyph();
                if let Some(positioned) = &mut positioned {
                    positioned.skip_glyph();
                }
                continue;
            }
            let bounds = item.tight_bounds().map_err(|_| invalid_geometry())?;
            let mode = if inside_crop(bounds, visible)? {
                item.render_mode()?
            } else {
                PdfPageTextRenderMode::Unknown
            };
            if !eligible_mode(&item, mode)? {
                lines.skip_glyph();
                if let Some(positioned) = &mut positioned {
                    positioned.skip_glyph();
                }
                continue;
            }
            let size = item.scaled_font_size().value;
            let (origin, angle) = (item.origin().ok(), item.angle_radians().ok());
            let baseline = origin
                .zip(angle)
                .and_then(|((x, y), angle)| Baseline::new(x.value, y.value, angle));
            lines.glyph(ch, size, baseline);
            if let Some(candidate) = &mut positioned {
                let glyph = baseline
                    .filter(|_| mode != PdfPageTextRenderMode::Invisible)
                    .and_then(|baseline| {
                        Glyph::new(ch, bounds_as_edges(bounds), size, baseline, visible)
                    });
                if !glyph.is_some_and(|glyph| candidate.glyph(glyph)) {
                    positioned = None;
                }
            }
        }
        Ok((lines, positioned, visible[2] - visible[0]))
    })?;

    if let Some(layout) = positioned
        .and_then(PositionedPage::rows)
        .and_then(|page| geometric_layout(&page.rows, &page.source_order, page_width))
    {
        return Ok(layout);
    }
    Ok(paragraphs(lines.finish())
        .into_iter()
        .map(Block::Paragraph)
        .collect())
}

fn geometric_layout(
    rows: &[Row],
    source_order: &[Option<usize>],
    page_width: f32,
) -> Option<Vec<Block>> {
    let tables = table::detect(rows, page_width);
    if tables.is_empty() {
        return Some(
            columns::order(rows, page_width)?
                .into_iter()
                .flat_map(paragraph_blocks)
                .collect(),
        );
    }

    let mut blocks = Vec::new();
    let mut next_row = 0;
    for TableMatch { range, cells } in tables {
        append_paragraph_rows(
            rows,
            source_order,
            next_row..range.start,
            page_width,
            &mut blocks,
        )?;
        blocks.push(Block::Table(cells));
        next_row = range.end;
    }
    append_paragraph_rows(
        rows,
        source_order,
        next_row..rows.len(),
        page_width,
        &mut blocks,
    )?;
    Some(blocks)
}

/// A flow starts a fresh paragraph, even when it shares baselines with its neighbors.
fn append_paragraph_rows(
    rows: &[Row],
    source_order: &[Option<usize>],
    range: Range<usize>,
    page_width: f32,
    blocks: &mut Vec<Block>,
) -> Option<()> {
    let segment = rows.get(range.clone())?;
    if let Some(flows) = columns::order(segment, page_width) {
        blocks.extend(flows.into_iter().flat_map(paragraph_blocks));
        return Some(());
    }

    // Converting another region to a table must not reorder ambiguous prose.
    // If its runs disagree with PDFium's line order, use the page fallback.
    let mut prior = None;
    for &ordinal in source_order.get(range)? {
        let ordinal = ordinal?;
        if prior.is_some_and(|previous| ordinal != previous + 1) {
            return None;
        }
        prior = Some(ordinal);
    }
    blocks.extend(paragraph_blocks(segment.iter().map(row_line).collect()));
    Some(())
}

fn paragraph_blocks(lines: Vec<Line>) -> impl Iterator<Item = Block> {
    paragraphs(lines).into_iter().map(Block::Paragraph)
}

fn row_line(row: &Row) -> Line {
    run_line(row, &row.runs[0])
}

fn run_line(row: &Row, run: &Run) -> Line {
    Line {
        text: run.text.clone(),
        size: run.size,
        baseline: Baseline::new(0., row.baseline, 0.),
        gap_before: false,
    }
}

fn inside_crop(bounds: PdfRect, visible: [f32; 4]) -> AppResult<bool> {
    let [left, bottom, right, top] = bounds_as_edges(bounds);
    if ![left, bottom, right, top].into_iter().all(f32::is_finite) || left > right || bottom > top {
        return Err(invalid_geometry());
    }
    Ok(left < right
        && bottom < top
        && left >= visible[0]
        && bottom >= visible[1]
        && right <= visible[2]
        && top <= visible[3])
}

fn bounds_as_edges(bounds: PdfRect) -> [f32; 4] {
    [
        bounds.left().value,
        bounds.bottom().value,
        bounds.right().value,
        bounds.top().value,
    ]
}

fn eligible_mode(item: &PdfPageTextChar<'_>, mode: PdfPageTextRenderMode) -> AppResult<bool> {
    use PdfPageTextRenderMode::*;

    let eligible = match mode {
        // Invisible selectable OCR is useful when it is on a visible part of a page.
        Invisible => true,
        Unknown | InvisibleClipping => false,
        FilledUnstroked | FilledUnstrokedClipping => item.fill_color()?.alpha() > 0,
        StrokedUnfilled | StrokedUnfilledClipping => item.stroke_color()?.alpha() > 0,
        FilledThenStroked | FilledThenStrokedClipping => {
            item.fill_color()?.alpha() > 0 || item.stroke_color()?.alpha() > 0
        }
    };
    Ok(eligible)
}

#[derive(Clone, Copy)]
struct Baseline {
    x: f32,
    y: f32,
    angle: f32,
}

impl Baseline {
    fn new(x: f32, y: f32, angle: f32) -> Option<Self> {
        [x, y, angle]
            .into_iter()
            .all(f32::is_finite)
            .then_some(Self { x, y, angle })
    }

    fn distance(self, next: Self) -> Option<f32> {
        if (self.angle - next.angle).cos() < 0.95 {
            return None;
        }
        let (sin, cos) = self.angle.sin_cos();
        Some(((next.y - self.y) * cos - (next.x - self.x) * sin).abs())
    }
}

struct Line {
    text: String,
    size: f32,
    baseline: Option<Baseline>,
    gap_before: bool,
}

#[derive(Default)]
struct PageLines {
    complete: Vec<Line>,
    current: String,
    pending_whitespace: String,
    sizes: Vec<f32>,
    baseline: Option<Baseline>,
    gap_before: bool,
    skipped_glyph: bool,
    last_was_cr: bool,
}

impl PageLines {
    fn whitespace(&mut self, ch: char) {
        match ch {
            '\r' => self.end_line(),
            '\n' if self.last_was_cr => {}
            '\n' | '\u{2028}' | '\u{2029}' => self.end_line(),
            '\t' => self.pending_whitespace.push('\t'),
            ch if !ch.is_control() => self.pending_whitespace.push(ch),
            _ => {}
        }
        self.last_was_cr = ch == '\r';
    }

    fn skip_glyph(&mut self) {
        self.skipped_glyph = true;
        self.last_was_cr = false;
        self.pending_whitespace.clear();
    }

    fn glyph(&mut self, ch: char, size: f32, baseline: Option<Baseline>) {
        self.last_was_cr = false;
        if self.skipped_glyph {
            // Avoid joining text across clipped content. The skipped text is
            // never used to reconstruct spacing or paragraph structure.
            if !self.current.is_empty() {
                self.current.push(' ');
            }
        } else {
            self.current.push_str(&self.pending_whitespace);
        }
        self.skipped_glyph = false;
        self.pending_whitespace.clear();
        self.current.push(ch);
        if size.is_finite() && size > 0. {
            self.sizes.push(size);
        }
        self.baseline = self.baseline.or(baseline);
    }

    fn end_line(&mut self) {
        self.pending_whitespace.clear();
        if self.current.is_empty() {
            if !self.skipped_glyph && !self.complete.is_empty() {
                self.gap_before = true;
            }
        } else {
            self.complete.push(Line {
                text: std::mem::take(&mut self.current),
                size: lower_median(&mut self.sizes).unwrap_or(12.),
                baseline: self.baseline,
                gap_before: self.gap_before,
            });
            self.gap_before = false;
        }
        self.sizes.clear();
        self.baseline = None;
        self.skipped_glyph = false;
    }

    fn finish(mut self) -> Vec<Line> {
        self.end_line();
        self.complete
    }
}

fn lower_median(numbers: &mut [f32]) -> Option<f32> {
    let middle = numbers.len().checked_sub(1)? / 2;
    let (_, value, _) = numbers.select_nth_unstable_by(middle, f32::total_cmp);
    Some(*value)
}

fn paragraphs(lines: Vec<Line>) -> Vec<Paragraph> {
    let mut sizes = lines.iter().map(|line| line.size).collect::<Vec<_>>();
    let body_size = if sizes.len() > 1 {
        lower_median(&mut sizes).unwrap_or(12.)
    } else {
        12.
    };
    let mut paragraphs: Vec<Paragraph> = Vec::new();
    let mut prior = None::<(Option<Baseline>, f32)>;
    for line in lines {
        let heading = line.size >= 16. && line.size >= body_size * 1.25;
        let separate = prior.is_some_and(|(baseline, size)| {
            baseline.zip(line.baseline).is_some_and(|(a, b)| {
                a.distance(b)
                    .is_none_or(|distance| distance > size.max(line.size) * 1.65)
            })
        });
        if let Some(paragraph) = paragraphs
            .last_mut()
            .filter(|previous| !previous.heading && !heading && !line.gap_before && !separate)
        {
            paragraph.text.push('\n');
            paragraph.text.push_str(&line.text);
        } else {
            paragraphs.push(Paragraph {
                text: line.text,
                heading,
            });
        }
        prior = Some((line.baseline, line.size));
    }
    paragraphs
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crop_includes_only_ink_wholly_inside_the_intersection() {
        let crop = [10., 20., 100., 110.];
        assert!(inside_crop(PdfRect::new_from_values(20., 10., 35., 30.), crop).unwrap());
        assert!(!inside_crop(PdfRect::new_from_values(21., 9.99, 35., 20.), crop).unwrap());
        assert!(!inside_crop(PdfRect::new_from_values(21., 10., 111., 20.), crop).unwrap());
    }

    #[test]
    fn keeps_spacing_and_logical_order_without_reusing_hidden_glyphs() {
        let mut lines = PageLines::default();
        lines.whitespace(' ');
        lines.glyph('Å', 14., None);
        lines.whitespace(' ');
        lines.whitespace(' ');
        lines.glyph('ä', 14., None);
        lines.skip_glyph();
        lines.glyph('ö', 14., None);
        lines.whitespace('\r');
        lines.whitespace('\n');
        lines.glyph('é', 14., None);
        let paragraphs = paragraphs(lines.finish());
        assert_eq!(paragraphs.len(), 1);
        assert_eq!(paragraphs[0].text, " Å  ä ö\né");
    }

    #[test]
    fn larger_title_and_baseline_gap_start_separate_paragraphs() {
        let line = |text: &str, size, y| Line {
            text: text.into(),
            size,
            baseline: Baseline::new(0., y, 0.),
            gap_before: false,
        };
        let paragraphs = paragraphs(vec![
            line("Title", 22., 105.),
            line("First line", 12., 85.),
            line("Continuation", 12., 70.),
            line("New paragraph", 12., 40.),
        ]);
        assert!(paragraphs[0].heading);
        assert_eq!(paragraphs[1].text, "First line\nContinuation");
        assert_eq!(paragraphs[2].text, "New paragraph");
    }
    #[test]
    fn ambiguous_prose_next_to_a_table_uses_the_original_page_fallback() {
        let run = |text: &str, left| Run {
            text: text.into(),
            left,
            right: left + 40.,
            size: 12.,
        };
        let row = |runs, top| Row {
            runs,
            top,
            bottom: top + 9.,
            baseline: top + 8.,
        };
        let mut rows = vec![
            row(
                vec![run("North", 40.), run("Blue", 160.), run("Large", 280.)],
                10.,
            ),
            row(
                vec![run("South", 40.), run("Green", 160.), run("Small", 280.)],
                29.,
            ),
            row(
                vec![run("West", 40.), run("Red", 160.), run("Medium", 280.)],
                48.,
            ),
            row(vec![run("Later  prose", 40.)], 100.),
        ];
        let source_order = [None, None, None, Some(9)];
        let blocks = geometric_layout(&rows, &source_order, 500.).unwrap();
        assert_eq!(blocks.len(), 2);
        let Block::Table(cells) = &blocks[0] else {
            panic!("expected an editable table")
        };
        assert_eq!(cells[2], ["West", "Red", "Medium"]);
        let Block::Paragraph(tail) = &blocks[1] else {
            panic!("expected a prose paragraph")
        };
        assert_eq!(tail.text, "Later  prose");

        rows[3].runs.push(run("side note", 300.));
        assert!(geometric_layout(&rows, &[None, None, None, None], 500.).is_none());
    }
}
