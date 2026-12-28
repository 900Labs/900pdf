//! Visible text extraction with conservative column and table recognition.
#[cfg(test)]
use pdfium_render::prelude::PdfPageTextRenderMode;
use pdfium_render::prelude::{
    PdfPage, PdfPageObject, PdfPageObjectCommon, PdfPageObjectsCommon, PdfPageTextChar, PdfRect,
};

mod columns;
mod csv;
pub(in crate::commands::export) use csv::extract_csv_tables;
pub(super) use csv::extract_review_tables;
mod positioned;
mod scan;
pub(super) use scan::ScanTable;
mod table;

use std::ops::Range;

use positioned::{Glyph, PositionedPage};
use scan::ScanItem;

use super::{display::DisplayedPage, pictures::Picture};
use crate::commands::export::text_layer::{
    bounds_as_edges, filter_glyph, LayerGlyph, MAX_PAGE_CHARACTERS,
};
#[cfg(test)]
use crate::commands::export::text_layer::{eligible_mode, inside_crop, origin_in_crop};
use crate::commands::ocr::{DocxOcrLine, DocxOcrPage};
use crate::pdf_engine::{geometry::PageGeometry, DocumentHandle};
use crate::utils::error::{AppError, AppResult};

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
    blocks: Vec<LocatedBlock>,
    ocr_input: OcrInput,
    picture_slots: Vec<PictureSlot>,
    picture_flow: bool,
    height: f32,
    excluded_hidden_text: bool,
}

#[derive(Clone, Copy)]
pub(super) enum OcrInput {
    TextLayer,
    Scan,
    Mixed,
    AmbiguousCrop,
}

impl Layout {
    pub(super) fn ocr_input(&self) -> AppResult<OcrInput> {
        match self.ocr_input {
            OcrInput::AmbiguousCrop => Err(super::invalid_geometry()),
            input => Ok(input),
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.blocks.is_empty()
    }

    pub(super) fn excluded_hidden_text(&self) -> bool {
        self.excluded_hidden_text
    }

    pub(super) fn merge_ocr_page(&mut self, page: DocxOcrPage, mixed: bool) -> bool {
        let DocxOcrPage {
            lines,
            paragraphs,
            width,
        } = page;
        let mut tables = scan::detect(&lines, width);
        if mixed {
            tables.retain(|table| self.table_fits(table));
        } else if tables.is_empty() || !plain_text_matches(&paragraphs, &lines) {
            // Preserve the plain-text renderer's output for uncertain pages,
            // including differences in line breaks or spacing.
            let recognized = !paragraphs.is_empty();
            self.blocks
                .extend(paragraphs.into_iter().map(|text| LocatedBlock {
                    block: Block::Paragraph(Paragraph {
                        text,
                        heading: false,
                        position: None,
                    }),
                    position: None,
                }));
            return recognized;
        }

        let recognized = !lines.is_empty();
        self.merge_ocr(scan::items(lines, tables));
        recognized
    }

    pub(super) fn preview_ocr_tables(&self, page: DocxOcrPage, mixed: bool) -> Vec<ScanTable> {
        if !mixed && !plain_text_matches(&page.paragraphs, &page.lines) {
            return Vec::new();
        }
        let mut tables = scan::detect_preview(&page.lines, page.width);
        if mixed {
            tables.retain(|table| self.table_fits(table));
        }
        tables
    }

    fn table_fits(&self, table: &ScanTable) -> bool {
        // A scan table cannot safely claim a vertical region through
        // existing text or through a block with uncertain placement.
        self.blocks.iter().all(|block| {
            block.position.is_some_and(|span| {
                span.bottom <= table.position.top || span.top >= table.position.bottom
            })
        })
    }

    /// Place OCR blocks between native blocks without breaking a native table
    /// or changing the reading order of overlapping columns.
    fn merge_ocr(&mut self, items: Vec<ScanItem>) {
        if items.is_empty() {
            return;
        }

        let mut spans = self
            .blocks
            .iter()
            .filter_map(|block| block.position)
            .collect::<Vec<_>>();
        spans.sort_by(|a, b| a.top.total_cmp(&b.top));
        if spans.len() == self.blocks.len()
            && spans.windows(2).all(|pair| pair[0].bottom <= pair[1].top)
        {
            let top = |block: &LocatedBlock| block.position.map_or(f32::INFINITY, |span| span.top);
            self.blocks.sort_by(|a, b| top(a).total_cmp(&top(b)));
        }

        // Prefix maxima preserve native reading order even for complex layouts.
        let mut preceding = f32::NEG_INFINITY;
        let anchors = self
            .blocks
            .iter()
            .map(|block| {
                let center = block
                    .position
                    .map_or(preceding, |span| (span.top + span.bottom) * 0.5);
                preceding = preceding.max(center);
                preceding
            })
            .collect::<Vec<_>>();
        let mut slots = (0..=self.blocks.len())
            .map(|_| Vec::new())
            .collect::<Vec<_>>();
        let mut previous_slot = 0;
        let mut previous_paragraph = None;
        for item in items {
            let span = item.position();
            let center = (span.top + span.bottom) * 0.5;
            // A later OCR column can start higher on the page. Once a line
            // passes a native block, retain the engine's remaining order.
            let index = anchors
                .partition_point(|anchor| *anchor <= center)
                .max(previous_slot);
            let slot: &mut Vec<LocatedBlock> = &mut slots[index];
            match item {
                ScanItem::Line(line) => {
                    let previous = slot
                        .last_mut()
                        .filter(|_| previous_paragraph == Some((index, line.paragraph)));
                    if let Some(LocatedBlock {
                        block: Block::Paragraph(paragraph),
                        position,
                    }) = previous
                    {
                        paragraph.text.push('\n');
                        paragraph.text.push_str(&line.text);
                        *position = position.map(|previous| previous.union(span));
                        paragraph.position = *position;
                    } else {
                        slot.push(LocatedBlock {
                            block: Block::Paragraph(Paragraph {
                                text: line.text,
                                heading: false,
                                position: Some(span),
                            }),
                            position: Some(span),
                        });
                    }
                    previous_paragraph = Some((index, line.paragraph));
                }
                ScanItem::Table(table) => {
                    slot.push(LocatedBlock {
                        block: Block::Table(table.cells),
                        position: Some(span),
                    });
                    previous_paragraph = None;
                }
            }
            previous_slot = index;
        }
        let mut native = std::mem::take(&mut self.blocks).into_iter();
        for blocks in slots {
            self.blocks.extend(blocks);
            self.blocks.extend(native.next());
        }
        if self.picture_flow {
            self.picture_slots = find_picture_slots(&self.blocks, self.height);
        }
    }

    pub(super) fn picture_gaps(&self) -> Vec<[f64; 2]> {
        self.picture_slots
            .iter()
            .map(|slot| slot.display_y)
            .collect()
    }

    pub(super) fn with_pictures(self, pictures: Vec<Picture>) -> Vec<Block> {
        let mut blocks = self.blocks.into_iter().map(|item| item.block);
        if pictures.is_empty() {
            return blocks.collect();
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

fn plain_text_matches(paragraphs: &[String], lines: &[DocxOcrLine]) -> bool {
    paragraphs
        .iter()
        .flat_map(|text| text.split_whitespace())
        .eq(lines.iter().flat_map(|line| line.text.split_whitespace()))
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
    recognize_mixed_pages: bool,
) -> AppResult<Layout> {
    let (lines, positioned, size, omitted, ocr_input) = handle.with_document(move |document| {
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
        // Filtered-out text still belongs to the existing layer. In mixed
        // mode the raster mask covers that layer regardless of consent.
        let ocr_input = if count > 0 && !(recognize_mixed_pages && has_raster_art(&page, visible)) {
            OcrInput::TextLayer
        } else if page.boundaries().bounding().is_ok_and(|bounds| {
            displayed.allows_full_page_ocr(source.crop, bounds_as_edges(bounds.bounds))
        }) {
            if count > 0 {
                OcrInput::Mixed
            } else {
                OcrInput::Scan
            }
        } else {
            OcrInput::AmbiguousCrop
        };
        let mut lines = PageLines::default();
        let mut excluded_hidden_text = false;
        let mut positioned = (displayed.allows_positioning() && count <= positioned::MAX_GLYPHS)
            .then(PositionedPage::default);
        let chars = text.chars();
        for index in 0..chars.len() {
            let item = chars.get(index)?;
            let (ch, bounds, hidden) = match filter_glyph(&item, visible, include_hidden_text)? {
                LayerGlyph::Text { ch, bounds, hidden } => (ch, bounds, hidden),
                LayerGlyph::Separator(ch) => {
                    lines.whitespace(ch);
                    if let Some(positioned) = &mut positioned {
                        positioned.whitespace(ch);
                    }
                    continue;
                }
                LayerGlyph::Omitted { hidden } => {
                    excluded_hidden_text |= hidden;
                    lines.skip_glyph();
                    if let Some(positioned) = &mut positioned {
                        positioned.skip_glyph();
                    }
                    continue;
                }
                LayerGlyph::IgnoredSpace => continue,
            };
            if positioned.is_some() && positioned::bidi_control(ch) {
                positioned = None;
            }
            let projected = project_glyph(&item, &displayed, bounds_as_edges(bounds));
            let ProjectedGlyph {
                bounds,
                font_size,
                baseline,
                ..
            } = projected;
            let position = VerticalSpan {
                top: size[1] - bounds[3],
                bottom: size[1] - bounds[1],
            };
            lines.glyph(ch, font_size, baseline, Some(position));
            if let Some(candidate) = &mut positioned {
                if hidden
                    || !projected
                        .upright(ch, size[1])
                        .is_some_and(|glyph| candidate.glyph(glyph))
                {
                    positioned = None;
                }
            }
        }
        Ok((
            lines.finish(),
            positioned,
            size,
            excluded_hidden_text,
            ocr_input,
        ))
    })?;

    let positioned = positioned.and_then(|candidate| candidate.rows(false));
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
        blocks: located,
        ocr_input,
        picture_slots,
        picture_flow,
        height: size[1],
        excluded_hidden_text: omitted,
    })
}

/// Consider only image-bearing pages for mixed recognition. Check bounds at
/// the page level; PDFium retains form children in their own coordinates.
fn has_raster_art(page: &PdfPage<'_>, crop: [f32; 4]) -> bool {
    let [left, bottom, right, top] = crop;
    let visible = PdfRect::new_from_values(bottom, left, top, right);
    let mut budget = 32_768;
    for object in page.objects().iter() {
        if budget == 0 {
            break;
        }
        budget -= 1;
        if (object.as_image_object().is_some() || object.as_x_object_form_object().is_some())
            && object
                .bounds()
                .is_ok_and(|bounds| bounds.to_rect().does_overlap(&visible))
            && has_image(&object, &mut budget, 16)
        {
            return true;
        }
    }
    false
}

fn has_image(object: &PdfPageObject<'_>, budget: &mut usize, depth: usize) -> bool {
    if object.as_image_object().is_some() {
        return true;
    }
    if depth == 0 {
        return false;
    }
    let Some(form) = object.as_x_object_form_object() else {
        return false;
    };
    for index in 0..form.len() {
        if *budget == 0 {
            break;
        }
        *budget -= 1;
        if form
            .get(index)
            .is_ok_and(|child| has_image(&child, budget, depth - 1))
        {
            return true;
        }
    }
    false
}

struct ProjectedGlyph {
    axes: Option<[[f32; 2]; 2]>,
    bounds: [f32; 4],
    font_size: f32,
    baseline: Option<Baseline>,
}

impl ProjectedGlyph {
    fn upright(&self, ch: char, height: f32) -> Option<Glyph> {
        self.baseline
            .filter(|_| self.axes.is_some_and(upright_text_axes))
            .and_then(|baseline| Glyph::new(ch, self.bounds, self.font_size, baseline, height))
    }
}

fn project_glyph(
    item: &PdfPageTextChar<'_>,
    displayed: &DisplayedPage,
    raw_bounds: [f32; 4],
) -> ProjectedGlyph {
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
    ProjectedGlyph {
        axes,
        font_size,
        baseline,
        bounds: displayed.bounds_from_raw(raw_bounds),
    }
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
    use crate::commands::ocr::DocxOcrLine;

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
    fn image_only_ocr_preserves_original_paragraph_spacing_without_a_table() {
        let mut layout = Layout {
            blocks: Vec::new(),
            ocr_input: OcrInput::Scan,
            picture_slots: Vec::new(),
            picture_flow: false,
            height: 200.,
            excluded_hidden_text: false,
        };
        let prose = "First  scanned line\nSecond scanned line";
        let page = DocxOcrPage {
            paragraphs: vec![prose.into(), "After a break".into()],
            lines: vec![DocxOcrLine {
                text: "First scanned line".into(),
                top: 10.,
                bottom: 20.,
                paragraph: [1, 1],
                words: Vec::new(),
            }],
            width: 300.,
        };
        assert!(layout.merge_ocr_page(page, false));
        let blocks = layout.with_pictures(Vec::new());
        assert!(matches!(
            blocks.as_slice(),
            [Block::Paragraph(first), Block::Paragraph(second)]
                if first.text == prose && second.text == "After a break"
        ));
    }

    #[test]
    fn inserts_recognized_lines_around_native_blocks_and_updates_picture_gaps() {
        let native = |text: &str, top, heading| {
            let position = Some(VerticalSpan {
                top,
                bottom: top + 12.,
            });
            LocatedBlock {
                block: Block::Paragraph(Paragraph {
                    text: text.into(),
                    heading,
                    position,
                }),
                position,
            }
        };
        let mut layout = Layout {
            blocks: vec![native("Footer", 180., false), native("Heading", 10., true)],
            ocr_input: OcrInput::Mixed,
            picture_slots: Vec::new(),
            picture_flow: true,
            height: 200.,
            excluded_hidden_text: false,
        };
        let line = |text: &str, top| DocxOcrLine {
            text: text.into(),
            top,
            bottom: (top + 9.).min(199.),
            paragraph: [1, 1],
            words: Vec::new(),
        };
        layout.merge_ocr(
            [
                line("First scanned line", 65.),
                line("Second scanned line", 85.),
                line("After the footer", 193.),
            ]
            .into_iter()
            .map(ScanItem::Line)
            .collect(),
        );
        assert_eq!(
            layout.picture_gaps(),
            [[192., 200.], [137., 176.], [22., 104.]]
        );
        let blocks = layout.with_pictures(Vec::new());
        let paragraphs = blocks
            .iter()
            .map(|block| {
                let Block::Paragraph(paragraph) = block else {
                    panic!("expected paragraph")
                };
                (paragraph.text.as_str(), paragraph.heading)
            })
            .collect::<Vec<_>>();
        assert_eq!(
            paragraphs,
            [
                ("Heading", true),
                ("First scanned line\nSecond scanned line", false),
                ("Footer", false),
                ("After the footer", false),
            ]
        );
    }

    #[test]
    fn keeps_ocr_column_order_when_a_later_column_starts_above_a_native_block() {
        let mut layout = Layout {
            blocks: vec![LocatedBlock {
                block: Block::Table(vec![vec!["Native table".into()]]),
                position: Some(VerticalSpan {
                    top: 60.,
                    bottom: 72.,
                }),
            }],
            ocr_input: OcrInput::Mixed,
            picture_slots: Vec::new(),
            picture_flow: false,
            height: 200.,
            excluded_hidden_text: false,
        };
        let line = |text: &str, top, block| DocxOcrLine {
            text: text.into(),
            top,
            bottom: top + 8.,
            paragraph: [block, 1],
            words: Vec::new(),
        };
        layout.merge_ocr(
            [
                line("First column start", 30., 1),
                line("First column end", 90., 1),
                line("Second column start", 25., 2),
                line("Second column end", 95., 2),
            ]
            .into_iter()
            .map(ScanItem::Line)
            .collect(),
        );
        let blocks = layout.with_pictures(Vec::new());
        let [Block::Paragraph(first), Block::Table(rows), Block::Paragraph(second), Block::Paragraph(third)] =
            blocks.as_slice()
        else {
            panic!("expected OCR paragraphs around a native table")
        };
        assert_eq!(first.text, "First column start");
        assert_eq!(rows[0][0], "Native table");
        assert_eq!(second.text, "First column end");
        assert_eq!(third.text, "Second column start\nSecond column end");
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
            ocr_input: OcrInput::TextLayer,
            picture_slots: find_picture_slots(&blocks, display_height),
            picture_flow: true,
            height: display_height,
            blocks,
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
