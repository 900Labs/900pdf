//! Visible text extraction with conservative column and table recognition.
use pdfium_render::prelude::{PdfPageTextRenderMode, PdfRect};

mod columns;
mod positioned;
mod table;

use std::ops::Range;

use positioned::{Glyph, PositionedPage};

use super::{display::DisplayedPage, invalid_geometry, pictures::Picture};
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
    position: Option<VerticalSpan>,
}

pub(super) enum Block {
    Paragraph(Paragraph),
    Table(Vec<Vec<String>>),
    Picture(Picture),
}

#[derive(Clone, Copy)]
struct VerticalSpan {
    top: f32,
    bottom: f32,
}

impl VerticalSpan {
    fn union(self, other: Self) -> Self {
        Self {
            top: self.top.min(other.top),
            bottom: self.bottom.max(other.bottom),
        }
    }
}

struct LocatedBlock {
    block: Block,
    position: Option<VerticalSpan>,
}

struct PictureSlot {
    before: usize,
    display_y: [f64; 2],
}

pub(super) struct Layout {
    blocks: Vec<Block>,
    picture_slots: Vec<PictureSlot>,
    excluded_hidden_text: bool,
}

impl Layout {
    pub(super) fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    pub(super) fn excluded_hidden_text(&self) -> bool {
        self.excluded_hidden_text
    }

    pub(super) fn picture_gaps(&self) -> Vec<[f64; 2]> {
        self.picture_slots
            .iter()
            .map(|slot| slot.display_y)
            .collect()
    }

    pub(super) fn with_pictures(self, pictures: Vec<Picture>) -> Vec<Block> {
        if pictures.is_empty() {
            return self.blocks;
        }
        let mut placements = pictures
            .into_iter()
            .filter_map(|picture| {
                let [left, bottom, right, top] = picture.bounds;
                if !picture.bounds.into_iter().all(f64::is_finite) || left >= right || bottom >= top
                {
                    return None;
                }
                let slot = self
                    .picture_slots
                    .iter()
                    .find(|slot| bottom >= slot.display_y[0] && top <= slot.display_y[1])?;
                Some((slot.before, picture))
            })
            .collect::<Vec<_>>();
        placements.sort_by(|(slot_a, a), (slot_b, b)| {
            slot_a
                .cmp(slot_b)
                .then_with(|| b.bounds[3].total_cmp(&a.bounds[3]))
        });
        // A shared vertical band would require choosing between side-by-side
        // figures. Preserve the existing reading order by omitting both.
        let isolated = placements
            .iter()
            .enumerate()
            .map(|(index, (_, picture))| {
                let [_, bottom, _, top] = picture.bounds;
                !placements
                    .iter()
                    .enumerate()
                    .any(|(other_index, (_, other))| {
                        index != other_index && bottom < other.bounds[3] && other.bounds[1] < top
                    })
            })
            .collect::<Vec<_>>();

        let mut blocks = self.blocks.into_iter();
        let mut included = Vec::new();
        let mut next = 0;
        for ((before, picture), isolated) in placements.into_iter().zip(isolated) {
            if isolated {
                included.extend(blocks.by_ref().take(before - next));
                included.push(Block::Picture(picture));
                next = before;
            }
        }
        included.extend(blocks);
        included
    }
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
    include_hidden_text: bool,
) -> AppResult<Layout> {
    let (lines, positioned, size, omitted) = handle.with_document(move |document| {
        let page = document.pages().get(index)?;
        let geometry = PageGeometry::from_page(&page)?;
        let displayed = DisplayedPage::from_geometry(source.crop, source.rotation, geometry)?;
        let visible = displayed.raw_crop();
        let size = displayed.displayed_size();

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
        let mut excluded_hidden_text = false;
        let mut positioned = (displayed.allows_positioning() && count <= positioned::MAX_GLYPHS)
            .then(PositionedPage::default);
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
            let generated = item.is_generated()?;
            let eligible = |mode| {
                eligible_mode(
                    mode,
                    include_hidden_text,
                    || Ok(item.fill_color()?.alpha()),
                    || Ok(item.stroke_color()?.alpha()),
                )
            };
            if ch.is_whitespace() {
                // Literal spaces may have no ink box. Their origin must be
                // inside the crop, while generated separators have no origin.
                if generated
                    || (item
                        .origin()
                        .ok()
                        .is_some_and(|(x, y)| origin_in_crop([x.value, y.value], visible))
                        && eligible(item.render_mode()?)?)
                {
                    lines.whitespace(ch);
                    if let Some(positioned) = &mut positioned {
                        positioned.whitespace(ch);
                    }
                }
                continue;
            }
            if ch.is_control() || matches!(ch, '\u{fffe}' | '\u{ffff}') || generated {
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
            if !eligible(mode)? {
                excluded_hidden_text |= mode == PdfPageTextRenderMode::Invisible;
                lines.skip_glyph();
                if let Some(positioned) = &mut positioned {
                    positioned.skip_glyph();
                }
                continue;
            }
            if positioned.is_some() && positioned::bidi_control(ch) {
                positioned = None;
            }
            let axes = item.matrix().ok().map(|matrix| {
                [
                    displayed.raw_to_display_vector([matrix.a(), matrix.b()]),
                    displayed.raw_to_display_vector([matrix.c(), matrix.d()]),
                ]
            });
            let font_size = axes
                .and_then(|[_, up]| displayed_font_size(item.unscaled_font_size().value, up))
                .unwrap_or_else(|| item.scaled_font_size().value);
            let (origin, angle) = (item.origin().ok(), item.angle_radians().ok());
            let baseline = origin.zip(angle).and_then(|((x, y), angle)| {
                let [x, y] = displayed.point_from_raw(x.value, y.value);
                Baseline::new(x, y, displayed.angle_from_raw(angle))
            });
            let bounds = displayed.bounds_from_raw(bounds_as_edges(bounds));
            let position = VerticalSpan {
                top: size[1] - bounds[3],
                bottom: size[1] - bounds[1],
            };
            lines.glyph(ch, font_size, baseline, Some(position));
            if let Some(candidate) = &mut positioned {
                let glyph = baseline
                    .filter(|_| mode != PdfPageTextRenderMode::Invisible)
                    .filter(|_| axes.is_some_and(upright_text_axes))
                    .and_then(|baseline| Glyph::new(ch, bounds, font_size, baseline, size[1]));
                if !glyph.is_some_and(|glyph| candidate.glyph(glyph)) {
                    positioned = None;
                }
            }
        }
        Ok((lines.finish(), positioned, size, excluded_hidden_text))
    })?;

    let positioned = positioned.and_then(PositionedPage::rows);
    let geometric = positioned
        .as_ref()
        .and_then(|page| geometric_layout(&page.rows, &page.source_order, size[0]));
    let (located, picture_flow) = geometric.unwrap_or_else(|| {
        // Keep the filtered fallback text in its original reading order.
        // Accept picture placement only if the positioned rows confirm it.
        let picture_flow = positioned.as_ref().is_some_and(|page| {
            page.rows.len() == lines.len()
                && page
                    .rows
                    .iter()
                    .zip(&lines)
                    .zip(&page.source_order)
                    .enumerate()
                    .all(|(index, ((row, line), order))| {
                        *order == Some(index)
                            && matches!(row.runs.as_slice(), [run] if run.text == line.text)
                    })
        });
        (paragraph_blocks(lines).collect(), picture_flow)
    });
    let picture_slots = if picture_flow {
        find_picture_slots(&located, size[1])
    } else {
        Vec::new()
    };
    Ok(Layout {
        blocks: located.into_iter().map(|item| item.block).collect(),
        picture_slots,
        excluded_hidden_text: omitted,
    })
}

fn find_picture_slots(blocks: &[LocatedBlock], display_height: f32) -> Vec<PictureSlot> {
    if blocks.is_empty() {
        return Vec::new();
    }
    const TEXT_CLEARANCE: f64 = 2.;
    let height = f64::from(display_height);
    let mut slots = Vec::new();
    let mut previous_bottom = 0.;
    let mut gap_start = 0.;
    let mut add_gap = |before, start, end| {
        if start < end {
            slots.push(PictureSlot {
                before,
                display_y: [height - end, height - start],
            });
        }
    };
    for (index, item) in blocks.iter().enumerate() {
        let Some(position) = item.position else {
            return Vec::new();
        };
        let (top, bottom) = (f64::from(position.top), f64::from(position.bottom));
        if !top.is_finite()
            || !bottom.is_finite()
            || top < previous_bottom
            || top >= bottom
            || bottom > height
        {
            return Vec::new();
        }
        add_gap(index, gap_start, top - TEXT_CLEARANCE);
        previous_bottom = bottom;
        gap_start = bottom + TEXT_CLEARANCE;
    }
    add_gap(blocks.len(), gap_start, height);
    slots
}

fn geometric_layout(
    rows: &[Row],
    source_order: &[Option<usize>],
    page_width: f32,
) -> Option<(Vec<LocatedBlock>, bool)> {
    let tables = table::detect(rows, page_width);
    if tables.is_empty() {
        return Some((
            columns::order(rows, page_width)?
                .into_iter()
                .flat_map(paragraph_blocks)
                .collect(),
            false,
        ));
    }

    let mut blocks = Vec::new();
    let mut next_row = 0;
    let mut picture_flow = true;
    for TableMatch { range, cells } in tables {
        picture_flow &= append_paragraph_rows(
            rows,
            source_order,
            next_row..range.start,
            page_width,
            &mut blocks,
        )?;
        let position = rows
            .get(range.clone())?
            .iter()
            .map(|row| VerticalSpan {
                top: row.top,
                bottom: row.bottom,
            })
            .reduce(VerticalSpan::union)?;
        blocks.push(LocatedBlock {
            block: Block::Table(cells),
            position: Some(position),
        });
        next_row = range.end;
    }
    picture_flow &= append_paragraph_rows(
        rows,
        source_order,
        next_row..rows.len(),
        page_width,
        &mut blocks,
    )?;
    Some((blocks, picture_flow))
}

/// A flow starts a fresh paragraph, even when it shares baselines with its neighbors.
fn append_paragraph_rows(
    rows: &[Row],
    source_order: &[Option<usize>],
    range: Range<usize>,
    page_width: f32,
    blocks: &mut Vec<LocatedBlock>,
) -> Option<bool> {
    let segment = rows.get(range.clone())?;
    if let Some(flows) = columns::order(segment, page_width) {
        blocks.extend(flows.into_iter().flat_map(paragraph_blocks));
        return Some(false);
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
    Some(true)
}

fn paragraph_blocks(lines: Vec<Line>) -> impl Iterator<Item = LocatedBlock> {
    paragraphs(lines).into_iter().map(|paragraph| LocatedBlock {
        position: paragraph.position,
        block: Block::Paragraph(paragraph),
    })
}

fn row_line(row: &Row) -> Line {
    run_line(row, &row.runs[0])
}

fn run_line(row: &Row, run: &Run) -> Line {
    Line {
        text: run.text.clone(),
        size: run.size,
        baseline: Baseline::new(0., row.baseline, 0.),
        position: Some(VerticalSpan {
            top: row.top,
            bottom: row.bottom,
        }),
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

fn displayed_font_size(size: f32, [x, y]: [f32; 2]) -> Option<f32> {
    // PDFium's scaled font helper uses the raw matrix's d component. A
    // quarter-turn moves the vertical scale onto the other raw axis.
    let scaled = size * x.hypot(y);
    (scaled.is_finite() && scaled > 0.).then_some(scaled)
}

fn upright_text_axes([right, up]: [[f32; 2]; 2]) -> bool {
    let [a, b] = right.map(f64::from);
    let [c, d] = up.map(f64::from);
    let (width, height) = (a.hypot(b), c.hypot(d));
    // A horizontal baseline can still have letters mirrored vertically or
    // skewed away from the displayed vertical axis.
    a / width >= 0.999 && d / height >= 0.999 && (a * d - b * c) / (width * height) >= 0.999
}

fn origin_in_crop([x, y]: [f32; 2], [left, bottom, right, top]: [f32; 4]) -> bool {
    x.is_finite() && y.is_finite() && (left..=right).contains(&x) && (bottom..=top).contains(&y)
}

fn bounds_as_edges(bounds: PdfRect) -> [f32; 4] {
    [
        bounds.left().value,
        bounds.bottom().value,
        bounds.right().value,
        bounds.top().value,
    ]
}

fn eligible_mode(
    mode: PdfPageTextRenderMode,
    include_hidden_text: bool,
    fill_alpha: impl FnOnce() -> AppResult<u8>,
    stroke_alpha: impl FnOnce() -> AppResult<u8>,
) -> AppResult<bool> {
    use PdfPageTextRenderMode::*;

    Ok(match mode {
        Invisible => include_hidden_text,
        Unknown | InvisibleClipping => false,
        FilledUnstroked | FilledUnstrokedClipping => fill_alpha()? > 0,
        StrokedUnfilled | StrokedUnfilledClipping => stroke_alpha()? > 0,
        FilledThenStroked | FilledThenStrokedClipping => fill_alpha()? > 0 || stroke_alpha()? > 0,
    })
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
    position: Option<VerticalSpan>,
    gap_before: bool,
}

#[derive(Default)]
struct PageLines {
    complete: Vec<Line>,
    current: String,
    pending_whitespace: String,
    sizes: Vec<f32>,
    baseline: Option<Baseline>,
    position: Option<VerticalSpan>,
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

    fn glyph(
        &mut self,
        ch: char,
        size: f32,
        baseline: Option<Baseline>,
        position: Option<VerticalSpan>,
    ) {
        self.last_was_cr = false;
        if self.skipped_glyph {
            // Avoid joining visible words across omitted glyphs.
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
        if let Some(position) = position {
            self.position = Some(
                self.position
                    .map_or(position, |previous| previous.union(position)),
            );
        }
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
                position: self.position,
                gap_before: self.gap_before,
            });
            self.gap_before = false;
        }
        self.sizes.clear();
        self.baseline = None;
        self.position = None;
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
            paragraph.position = paragraph
                .position
                .zip(line.position)
                .map(|(a, b)| a.union(b));
        } else {
            paragraphs.push(Paragraph {
                text: line.text,
                heading,
                position: line.position,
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
    fn layout_requires_upright_unmirrored_displayed_axes() {
        assert!(upright_text_axes([[0.5, 0.], [0., 2.]]));
        for axes in [
            [[1., 0.], [0., -1.]],  // mirrored above or below the baseline
            [[-1., 0.], [0., -1.]], // upside down
            [[0., 1.], [-1., 0.]],  // sideways
            [[1., 0.], [0.2, 1.]],  // skewed
            [[1., 0.], [0., 0.]],   // collapsed
            [[1., 0.], [0., f32::INFINITY]],
        ] {
            assert!(!upright_text_axes(axes));
        }
    }

    #[test]
    fn displayed_font_size_uses_the_vertical_axis_length() {
        assert_eq!(displayed_font_size(14., [0., 1.5]), Some(21.));
        assert_eq!(displayed_font_size(14., [1.5, 0.]), Some(21.));
        assert_eq!(displayed_font_size(14., [0., 0.]), None);
        assert_eq!(displayed_font_size(14., [f32::NAN, 1.]), None);
    }

    #[test]
    fn literal_whitespace_uses_a_finite_origin_inside_the_crop() {
        let crop = [10., 20., 100., 110.];
        assert!(origin_in_crop([50., 70.], crop));
        assert!(origin_in_crop([10., 20.], crop));
        for origin in [
            [9.99, 70.],
            [100.01, 70.],
            [50., 19.99],
            [50., 110.01],
            [f32::NAN, 70.],
            [50., f32::INFINITY],
        ] {
            assert!(!origin_in_crop(origin, crop));
        }
    }

    #[test]
    fn opt_in_only_allows_invisible_text_and_preserves_paint_exclusions() {
        use PdfPageTextRenderMode::*;

        for include in [false, true] {
            let unread = || panic!("unpainted text has no paint to inspect");
            assert_eq!(
                eligible_mode(Invisible, include, unread, unread).unwrap(),
                include
            );
            for mode in [Unknown, InvisibleClipping] {
                assert!(!eligible_mode(mode, include, unread, unread).unwrap());
            }
            for mode in [FilledUnstroked, FilledUnstrokedClipping] {
                assert!(!eligible_mode(mode, include, || Ok(0), unread).unwrap());
                assert!(eligible_mode(mode, include, || Ok(255), unread).unwrap());
            }
            assert!(!eligible_mode(StrokedUnfilled, include, unread, || Ok(0)).unwrap());
            assert!(eligible_mode(FilledThenStroked, include, || Ok(0), || Ok(255)).unwrap());
        }
    }

    #[test]
    fn fallback_preserves_visible_word_separation_and_omits_hidden_marker() {
        use PdfPageTextRenderMode::*;

        for include in [false, true] {
            let mut lines = PageLines::default();
            for (text, mode) in [
                ("Left", FilledUnstroked),
                (" marker ", Invisible),
                ("right", FilledUnstroked),
            ] {
                if !eligible_mode(mode, include, || Ok(255), || Ok(255)).unwrap() {
                    lines.skip_glyph();
                    continue;
                }
                for ch in text.chars() {
                    if ch.is_whitespace() {
                        lines.whitespace(ch);
                    } else {
                        lines.glyph(ch, 12., None, None);
                    }
                }
            }
            let blocks = paragraph_blocks(lines.finish()).collect::<Vec<_>>();
            let [LocatedBlock {
                block: Block::Paragraph(paragraph),
                ..
            }] = blocks.as_slice()
            else {
                panic!("expected one fallback paragraph")
            };
            assert_eq!(
                paragraph.text,
                if include {
                    "Left marker right"
                } else {
                    "Left right"
                }
            );
        }
    }

    #[test]
    fn keeps_spacing_and_logical_order_without_reusing_hidden_glyphs() {
        let mut lines = PageLines::default();
        lines.whitespace(' ');
        lines.glyph('Å', 14., None, None);
        lines.whitespace(' ');
        lines.whitespace(' ');
        lines.glyph('ä', 14., None, None);
        lines.skip_glyph();
        lines.glyph('ö', 14., None, None);
        lines.whitespace('\r');
        lines.whitespace('\n');
        lines.glyph('é', 14., None, None);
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
            position: None,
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
    fn pictures_follow_vertical_gaps_and_keep_paragraphs_and_tables_whole() {
        let blocks = vec![
            LocatedBlock {
                block: Block::Paragraph(Paragraph {
                    text: "Two lines\nOne paragraph".into(),
                    heading: false,
                    position: None,
                }),
                position: Some(VerticalSpan {
                    top: 30.,
                    bottom: 60.,
                }),
            },
            LocatedBlock {
                block: Block::Table(vec![vec!["Cell".into()]]),
                position: Some(VerticalSpan {
                    top: 110.,
                    bottom: 130.,
                }),
            },
        ];
        let display_height = 200.;
        let layout = Layout {
            picture_slots: find_picture_slots(&blocks, display_height),
            blocks: blocks.into_iter().map(|item| item.block).collect(),
            excluded_hidden_text: false,
        };
        assert_eq!(
            layout.picture_gaps(),
            [[172., 200.], [92., 138.], [0., 68.]]
        );
        let picture = |left, bottom, top| Picture {
            bounds: [left, bottom, left + 10., top],
            width: 10,
            height: 10,
            png: Vec::new(),
        };
        let merged = layout.with_pictures(vec![
            // Same vertical band, horizontal separation.
            picture(5., 12., 32.),
            picture(50., 20., 40.),
            // Two independent pictures share the gap above the table.
            picture(5., 95., 110.),
            picture(5., 120., 135.),
            // A figure would split the existing multi-line paragraph.
            picture(5., 145., 160.),
            // A figure intrudes into the required clearance near that paragraph.
            picture(5., 130., 139.),
            picture(5., 180., 195.),
        ]);
        assert!(matches!(&merged[0], Block::Picture(pic) if pic.bounds[1] == 180.));
        assert!(
            matches!(&merged[1], Block::Paragraph(text) if text.text == "Two lines\nOne paragraph")
        );
        assert!(matches!(&merged[2], Block::Picture(pic) if pic.bounds[1] == 120.));
        assert!(matches!(&merged[3], Block::Picture(pic) if pic.bounds[1] == 95.));
        assert!(matches!(&merged[4], Block::Table(rows) if rows[0] == ["Cell"]));
        assert_eq!(merged.len(), 5);
    }

    #[test]
    fn pictures_require_ordered_nonempty_text_block_positions() {
        let text_block = |top, bottom| LocatedBlock {
            block: Block::Paragraph(Paragraph {
                text: "Text".into(),
                heading: false,
                position: None,
            }),
            position: Some(VerticalSpan { top, bottom }),
        };
        let display_height = 200.;
        assert!(find_picture_slots(&[], display_height).is_empty());
        assert!(find_picture_slots(
            &[text_block(60., 80.), text_block(18., 31.)],
            display_height
        )
        .is_empty());
        assert!(find_picture_slots(
            &[text_block(25., 41.), text_block(40., 65.)],
            display_height
        )
        .is_empty());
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
        let (blocks, _) = geometric_layout(&rows, &source_order, 500.).unwrap();
        assert_eq!(blocks.len(), 2);
        let Block::Table(cells) = &blocks[0].block else {
            panic!("expected an editable table")
        };
        assert_eq!(cells[2], ["West", "Red", "Medium"]);
        let Block::Paragraph(tail) = &blocks[1].block else {
            panic!("expected a prose paragraph")
        };
        assert_eq!(tail.text, "Later  prose");

        rows[3].runs.push(run("side note", 300.));
        assert!(geometric_layout(&rows, &[None, None, None, None], 500.).is_none());
    }
}
