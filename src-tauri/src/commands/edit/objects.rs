//! Conservative editing of independent PDF painting operations. Inspection
//! and writing parse the same revision and expose IDs only for supported runs.

mod geometry;
mod placement;

pub(in crate::commands) use geometry::PageSpace;
pub(super) use placement::map_insertion_content;
use std::collections::{BTreeMap, HashSet};
use std::ops::Range;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use pdfium_render::prelude::PdfRect;

use super::fonts::{EmbeddedFont, FontSet};
use super::{
    include_path_point, lock_page_edit_destination, matrix_operands, open_document_with_page_count,
    pdf_name_string, pdf_number, point_operands, publish_staged_direct_copy, rect_operands,
    resolve_page_resources, stage_direct_copy, validate_direct_edit_output_path,
    validate_page_indices, DirectEditBounds as Bounds, DirectObjectEdit, DirectPageObject,
    DirectPageObjectKind as Kind, DirectTextEditResult, LopdfSource, DIRECT_EDIT_MAX_ITEMS,
    DIRECT_EDIT_MAX_PAGE_CONTENT_BYTES, DIRECT_EDIT_MAX_TEXT_BYTES,
};
use crate::commands::policy::{enforce_path_allowed, enforce_resolved_path_allowed};
use crate::pdf_engine::DocumentHandle;
use crate::utils::error::{AppError, AppResult};
use crate::AppState;

static EDIT_LOCK: Mutex<()> = Mutex::new(());

#[derive(Clone, Copy)]
pub(super) enum Edit<'a> {
    Transform(&'a str, &'a Bounds),
    Delete(&'a str),
    Replace {
        search: &'a str,
        replacement: &'a str,
        selection: Option<&'a Bounds>,
        font_path: Option<&'a str>,
    },
}

type ResolvedEdits<'a> = BTreeMap<usize, Edit<'a>>;

pub(super) struct Page {
    pub operations: Vec<Operation>,
    pub hits: BTreeMap<usize, Hit>,
    space: PageSpace,
    streams: Vec<(ObjectId, Range<usize>)>,
}

pub(super) struct Hit {
    pub object: DirectPageObject,
    raw_bounds: Bounds,
    placement: Option<MatrixPlacement>,
    first: usize,
    courier: bool,
    font_origin: Option<FontOrigin>,
}

#[derive(Clone, Copy)]
struct FontOrigin {
    matrix: [f64; 6],
    size: f64,
}

struct TextRun {
    placement: MatrixPlacement,
    courier: bool,
    font_origin: Option<FontOrigin>,
}

#[derive(Clone, Copy)]
struct MatrixPlacement {
    matrix: [f64; 6],
    axes: [f64; 4],
    local_size: [f64; 2],
}

impl MatrixPlacement {
    fn new(matrix: [f64; 6], local_size: [f64; 2], space: PageSpace) -> Option<Self> {
        if !matrix.into_iter().all(f64::is_finite) {
            return None;
        }
        let [a, b, c, d, _, _] = matrix;
        let axes = if b == 0. && c == 0. && a > 0. && d > 0. {
            [1., 0., 0., 1.]
        } else {
            let [ux, uy, vx, vy, _, _] = space.display_to_raw_matrix();
            let horizontal = a * ux + b * uy;
            let vertical = c * vx + d * vy;
            if horizontal <= 0.
                || vertical <= 0.
                || [a, b, c, d]
                    != [
                        ux * horizontal,
                        uy * horizontal,
                        vx * vertical,
                        vy * vertical,
                    ]
            {
                return None;
            }
            [ux, uy, vx, vy]
        };
        Some(Self {
            matrix,
            axes,
            local_size,
        })
    }

    fn bounds(self) -> Bounds {
        matrix_bounds(self.matrix, self.local_size)
    }

    fn resize(self, bounds: &Bounds, space: PageSpace) -> AppResult<[f64; 6]> {
        let [ux, uy, vx, vy] = self.axes;
        let [width, height] = self.local_size;
        let [left, bottom, right, top] = space.raw_crop();
        let x = if ux < 0. || vx < 0. {
            bounds.x + bounds.width
        } else {
            bounds.x
        };
        let y = if uy < 0. || vy < 0. {
            bounds.y + bounds.height
        } else {
            bounds.y
        };
        let x = f64::from(x as f32);
        let y = f64::from(y as f32);
        let fit_axis = |x_dir, y_dir, local_extent| {
            let (extent, available) = if x_dir > 0. {
                (bounds.width, right - x)
            } else if x_dir < 0. {
                (bounds.width, x - left)
            } else if y_dir > 0. {
                (bounds.height, top - y)
            } else {
                (bounds.height, y - bottom)
            };
            fitted_scale(extent / local_extent, local_extent, available)
        };
        let sx = fit_axis(ux, uy, width);
        let sy = fit_axis(vx, vy, height);
        let matrix = [ux * sx, uy * sx, vx * sy, vy * sy, x, y];
        if !space.fits_raw(&matrix_bounds(matrix, self.local_size)) {
            return Err(AppError::InvalidInput(
                "The object must fit inside the visible page.".into(),
            ));
        }
        Ok(matrix)
    }
}

pub(super) fn matrix_bounds([a, b, c, d, x, y]: [f64; 6], [width, height]: [f64; 2]) -> Bounds {
    let (a, b, c, d) = (a * width, b * width, c * height, d * height);
    Bounds {
        x: x + a.min(0.) + c.min(0.),
        y: y + b.min(0.) + d.min(0.),
        width: a.abs() + c.abs(),
        height: b.abs() + d.abs(),
    }
}

fn unsupported() -> AppError {
    AppError::InvalidInput(
        "This page uses a content structure that cannot be edited safely.".into(),
    )
}

const AMBIGUOUS_TEXT: &str = "Choose one exact, unique text run in a supported standard font.";

fn not_found() -> DirectTextEditResult {
    DirectTextEditResult {
        output_path: None,
        supported: false,
        reason: AMBIGUOUS_TEXT.into(),
    }
}

pub(super) fn write_copy(
    state: &tauri::State<'_, AppState>,
    doc_id: &str,
    page_index: u32,
    edit: Edit<'_>,
    output_path: String,
) -> AppResult<DirectTextEditResult> {
    let _edit = lock_edits()?;
    let (guard, destination) = lock_page_edit_destination(state, doc_id, &output_path)?;
    let (handle, count) = open_document_with_page_count(state, doc_id)?;
    validate_page_indices(&[page_index], count, "direct object edit")?;
    validate_direct_edit_output_path(&handle.path, &destination)?;
    enforce_path_allowed(&state.app_data_dir, &handle.path, "direct edit source")?;
    enforce_resolved_path_allowed(&state.app_data_dir, &destination, "direct edit output")?;
    drop(guard);

    let source = LopdfSource::Direct(&handle, state);
    let mut document = source.load_for_write()?;
    let mut fonts = FontSet::new(source);
    let pages = document.get_pages();
    let (id, page) = read_editable_page(&document, &pages, count, page_index, handle.content_id)?;
    if let Edit::Replace { search, .. } = edit {
        // PDFium can see text in forms and composite runs that aren't editable.
        if !printable(search)
            || !unique_text(
                &visible_page_text(&handle, page_index, page.space.raw_crop())?,
                search,
            )
        {
            return Ok(not_found());
        }
    }
    if !page.apply(&mut document, id, edit, &mut fonts)? {
        return Ok(not_found());
    }
    finish_copy(
        state,
        doc_id,
        source,
        &fonts,
        output_path,
        &destination,
        document,
    )
}

pub(super) fn write_batch(
    state: &tauri::State<'_, AppState>,
    doc_id: &str,
    edits: &[DirectObjectEdit],
    output_path: String,
) -> AppResult<DirectTextEditResult> {
    let grouped = group_edits(edits)?;
    let _edit = lock_edits()?;
    let (guard, destination) = lock_page_edit_destination(state, doc_id, &output_path)?;
    let (handle, count) = open_document_with_page_count(state, doc_id)?;
    validate_direct_edit_output_path(&handle.path, &destination)?;
    enforce_path_allowed(&state.app_data_dir, &handle.path, "direct edit source")?;
    enforce_resolved_path_allowed(&state.app_data_dir, &destination, "direct edit output")?;
    drop(guard);

    let source = LopdfSource::Direct(&handle, state);
    let mut document = source.load_for_write()?;
    let mut fonts = FontSet::new(source);
    let pages = document.get_pages();
    for (page_index, requests) in grouped {
        validate_page_indices(&[page_index], count, "direct object edit")?;
        let (id, page) =
            read_editable_page(&document, &pages, count, page_index, handle.content_id)?;
        let visible_text = requests
            .iter()
            .any(|request| matches!(request, DirectObjectEdit::Replace { .. }))
            .then(|| visible_page_text(&handle, page_index, page.space.raw_crop()))
            .transpose()?;
        let Some(resolved) = page.resolve_batch(&requests, visible_text.as_deref())? else {
            return Ok(DirectTextEditResult {
                reason: format!("{AMBIGUOUS_TEXT} Check page {}.", page_index + 1),
                ..not_found()
            });
        };
        page.apply_resolved(&mut document, id, &resolved, &mut fonts)?;
    }
    document.prune_objects();
    finish_copy(
        state,
        doc_id,
        source,
        &fonts,
        output_path,
        &destination,
        document,
    )
}

fn lock_edits() -> AppResult<MutexGuard<'static, ()>> {
    // Limit simultaneous shaping/embedding without blocking document opens.
    EDIT_LOCK
        .lock()
        .map_err(|_| AppError::PdfEngine("Could not start the direct object edit.".into()))
}

fn finish_copy(
    state: &tauri::State<'_, AppState>,
    doc_id: &str,
    source: LopdfSource<'_>,
    fonts: &FontSet<'_>,
    output_path: String,
    destination: &Path,
    mut document: Document,
) -> AppResult<DirectTextEditResult> {
    let staging = stage_direct_copy(&mut document, destination)?;
    drop(document);

    let (_guard, resolved) = lock_page_edit_destination(state, doc_id, &output_path)?;
    if resolved != destination {
        return Err(AppError::FileSystem(
            "The destination changed during editing. Choose a new PDF path and try again.".into(),
        ));
    }
    validate_direct_edit_output_path(source.path(), destination)?;
    fonts.enforce_current_policy()?;
    publish_staged_direct_copy(staging, source, destination)?;
    Ok(saved_copy(output_path))
}

fn visible_page_text(handle: &DocumentHandle, index: u32, page_box: [f64; 4]) -> AppResult<String> {
    let [left, bottom, right, top] = page_box.map(|value| value as f32);
    let index = u16::try_from(index).map_err(|_| unsupported())?;
    // PDFium's default text query uses a zero-origin rectangle. The source
    // crop may have an offset, including when a duplicate sits inside a form.
    handle.with_document(move |document| {
        let page = document.pages().get(index)?;
        let text = page.text()?;
        Ok(text.inside_rect(PdfRect::new_from_values(bottom, left, top, right)))
    })
}

fn group_edits(edits: &[DirectObjectEdit]) -> AppResult<BTreeMap<u32, Vec<&DirectObjectEdit>>> {
    if edits.is_empty() || edits.len() > DIRECT_EDIT_MAX_ITEMS {
        return Err(AppError::InvalidInput(format!(
            "Choose between 1 and {DIRECT_EDIT_MAX_ITEMS} objects to edit."
        )));
    }
    let mut ids = HashSet::new();
    let mut grouped = BTreeMap::<_, Vec<_>>::new();
    for request in edits {
        let (page_index, object_id) = request.target();
        if !ids.insert(object_id) {
            return Err(AppError::InvalidInput(
                "Each object can have only one pending edit.".into(),
            ));
        }
        grouped.entry(page_index).or_default().push(request);
    }
    Ok(grouped)
}

fn read_editable_page(
    document: &Document,
    pages: &BTreeMap<u32, ObjectId>,
    count: u32,
    page_index: u32,
    revision: uuid::Uuid,
) -> AppResult<(ObjectId, Page)> {
    let page_number = page_index + 1;
    let id = *pages.get(&page_number).ok_or_else(unsupported)?;
    if pages.len() != count as usize
        || pages.values().filter(|&&other| other == id).take(2).count() != 1
    {
        return Err(unsupported());
    }
    let space = PageSpace::for_page(document, id)?;
    let page = read(document, id, page_index, space, revision)?;
    Ok((id, page))
}

fn saved_copy(output_path: String) -> DirectTextEditResult {
    DirectTextEditResult {
        output_path: Some(output_path),
        supported: true,
        reason: "Saved the edited PDF copy.".into(),
    }
}

fn unique_text(visible: &str, search: &str) -> bool {
    visible.matches(search).take(2).count() == 1
}

pub(super) fn read(
    document: &Document,
    id: ObjectId,
    index: u32,
    space: PageSpace,
    revision: uuid::Uuid,
) -> AppResult<Page> {
    let page = document.get_dictionary(id).map_err(|_| unsupported())?;
    let mut parsed = Page {
        operations: vec![],
        hits: BTreeMap::new(),
        space,
        streams: vec![],
    };
    if !page.has(b"Contents") {
        return Ok(parsed);
    }
    let contents = page
        .get_deref(b"Contents", document)
        .map_err(|_| unsupported())?;
    let ids = document.get_page_contents(id);
    match contents {
        Object::Array(array) if array.len() == ids.len() => {}
        Object::Stream(_) if ids.len() == 1 => {}
        _ => return Err(unsupported()),
    }
    let resources = resolve_page_resources(document, id)?;
    let mut safe = !crate::commands::pdf_write::has_pdf_encryption(document);
    let mut isolated = Vec::new();
    let mut pending_clip = false;
    let mut remaining = DIRECT_EDIT_MAX_PAGE_CONTENT_BYTES;
    for stream_id in ids {
        let stream = document
            .get_object(stream_id)
            .and_then(Object::as_stream)
            .map_err(|_| unsupported())?;
        let bytes = stream
            .get_plain_content_with_limit(remaining)
            .map_err(|_| unsupported())?;
        remaining -= bytes.len();
        let content = Content::decode_strict(&bytes).map_err(|_| unsupported())?;
        let start = parsed.operations.len();
        // Added content brackets the source with q and n Q. Older copies
        // used Q n. Restore editability at either balanced boundary.
        let ops = &content.operations;
        if stream.dict.has(b"F") {
            return Err(unsupported());
        }
        if matches!(ops.as_slice(), [op] if op.operator == "q") {
            isolated.push(safe);
        } else if matches!(ops.as_slice(), [first, second]
            if matches!((first.operator.as_str(), second.operator.as_str()), ("n", "Q") | ("Q", "n")))
        {
            // A legacy Q n can apply an unfinished clip after restoring
            // the enclosing graphics state. Its later objects stay read-only.
            let outer_safe = isolated.pop().ok_or_else(unsupported)?;
            safe = outer_safe && !(pending_clip && ops[0].operator == "Q");
        } else {
            if !isolated.is_empty() && !balanced(ops) {
                return Err(unsupported());
            }
            if safe {
                if let Some(hits) = scan(document, &resources, ops, index, space) {
                    for (offset, mut hit) in hits {
                        let end = start + offset;
                        hit.first += start;
                        hit.object.object_id = Some(format!("{revision}-{index}-{end}"));
                        parsed.hits.insert(end, hit);
                    }
                } else {
                    // A clip or transform can affect every following stream.
                    safe = false;
                }
            }
        }
        for op in ops {
            match op.operator.as_str() {
                "W" | "W*" => pending_clip = true,
                "n" | "S" | "s" | "f" | "F" | "f*" | "B" | "B*" | "b" | "b*" => {
                    pending_clip = false
                }
                _ => {}
            }
        }
        parsed.operations.extend(content.operations);
        parsed
            .streams
            .push((stream_id, start..parsed.operations.len()));
    }
    if !isolated.is_empty() {
        return Err(unsupported());
    }
    Ok(parsed)
}

fn balanced(ops: &[Operation]) -> bool {
    let mut depth = 0i32;
    let mut text = false;
    for op in ops {
        match op.operator.as_str() {
            "q" => depth += 1,
            "Q" if depth > 0 => depth -= 1,
            "BT" if !text => text = true,
            "ET" if text => text = false,
            "BT" | "ET" | "Q" => return false,
            _ => {}
        }
    }
    depth == 0 && !text
}

fn resource<'a>(
    document: &'a Document,
    resources: &'a Dictionary,
    group: &[u8],
    name: &[u8],
) -> Option<&'a Object> {
    resources
        .get_deref(group, document)
        .ok()?
        .as_dict()
        .ok()?
        .get_deref(name, document)
        .ok()
}

// Accept a small grammar. No external transformation matrices, clipping,
// compound painting paths or state leaking out of an unbalanced q/Q pair.
fn scan(
    doc: &Document,
    resources: &Dictionary,
    ops: &[Operation],
    page_index: u32,
    space: PageSpace,
) -> Option<Vec<(usize, Hit)>> {
    let mut hits = vec![];
    let mut depth = 0usize;
    let mut i = 0;
    while i < ops.len() {
        let mut object = DirectPageObject {
            kind: Kind::Shape,
            object_id: None,
            page_index,
            bounds: None,
            label: None,
            font_name: None,
            font_size: None,
            color: None,
            target: None,
        };
        let mut courier = false;
        let mut font_origin = None;
        let mut placement = None;
        let first = i;
        let raw_bounds = match ops[i].operator.as_str() {
            "cm" if i > 0
                && ops[i - 1].operator == "q"
                && ops.get(i + 1)?.operator == "Do"
                && ops.get(i + 2)?.operator == "Q" =>
            {
                let matrix = matrix_operands(&ops[i].operands)?;
                i += 1;
                let name = ops[i].operands.first()?.as_name().ok()?;
                let Some(image) = MatrixPlacement::new(matrix, [1., 1.], space) else {
                    i += 1;
                    continue;
                };
                if resource(doc, resources, b"XObject", name)?
                    .as_stream()
                    .ok()?
                    .dict
                    .get(b"Subtype")
                    .ok()?
                    .as_name()
                    .ok()?
                    != b"Image"
                {
                    i += 1;
                    continue;
                }
                object.kind = Kind::Image;
                object.label = Some(String::from_utf8_lossy(name).into_owned());
                placement = Some(image);
                image.bounds()
            }
            "BDC"
                if i > 0
                    && (ops[i - 1].operator == "q"
                        || (i >= 2
                            && ops[i - 2].operator == "q"
                            && ops[i - 1].operator == "rg")) =>
            {
                // App-generated shaped runs are read-only. Their graphics
                // state is isolated so neighbouring objects remain editable.
                i = tagged_text_end(ops, i)? + 1;
                continue;
            }
            "BT" => {
                let end = i + ops[i..].iter().position(|op| op.operator == "ET")?;
                let run = &ops[i + 1..end];
                // Text spacing, scaling or rendering mode can persist across BT/ET.
                if run.iter().any(|op| {
                    !matches!(
                        op.operator.as_str(),
                        "Tf" | "Tm" | "Td" | "Tj" | "TJ" | "T*" | "TL" | "rg" | "RG" | "g"
                    )
                }) {
                    return None;
                }
                i = end;
                let Some(run) = text_run(doc, resources, run, &mut object, space) else {
                    i += 1;
                    continue;
                };
                courier = run.courier;
                font_origin = run.font_origin;
                placement = Some(run.placement);
                // The selected operation is Tj. BT and ET remain balanced.
                i -= 1;
                run.placement.bounds()
            }
            "re" => {
                let [x, y, right, top] = rect_operands(&ops[i].operands)?;
                i += 1;
                object.label = Some("Rectangle".into());
                Bounds {
                    x,
                    y,
                    width: right - x,
                    height: top - y,
                }
            }
            "m" => {
                let mut envelope = None;
                let mut points = 0;
                while matches!(ops.get(i)?.operator.as_str(), "m" | "l" | "c") {
                    let op = &ops[i];
                    if op.operands.len() != if op.operator == "c" { 6 } else { 2 } {
                        return None;
                    }
                    for point in op.operands.as_chunks::<2>().0 {
                        let (x, y) = point_operands(point)?;
                        include_path_point(&mut envelope, x, y);
                        points += 1;
                    }
                    i += 1;
                }
                let [x, y, right, top] = envelope?;
                object.label = Some(if points == 2 { "Line" } else { "Path" }.into());
                Bounds {
                    x,
                    y,
                    width: right - x,
                    height: top - y,
                }
            }
            op => {
                match op {
                    "q" => depth += 1,
                    "Q" => depth = depth.checked_sub(1)?,
                    "rg" | "RG" | "g" | "G" | "k" | "K" | "w" | "J" | "j" | "M" | "d" | "Do"
                    | "n" => {}
                    _ => return None,
                }
                i += 1;
                continue;
            }
        };
        if object.kind == Kind::Shape
            && !matches!(
                ops.get(i)?.operator.as_str(),
                "S" | "B" | "b" | "f" | "F" | "f*" | "B*" | "b*"
            )
        {
            return None;
        }
        let text = object.kind == Kind::Text;
        let display_bounds = space
            .fits_raw(&raw_bounds)
            .then(|| space.bounds_to_display(&raw_bounds))
            .and_then(Result::ok);
        if let Some(display_bounds) = display_bounds {
            object.bounds = Some(display_bounds);
            hits.push((
                i,
                Hit {
                    object,
                    raw_bounds,
                    placement,
                    first,
                    courier,
                    font_origin,
                },
            ));
        }
        i += if text { 2 } else { 1 };
    }
    (depth == 0).then_some(hits)
}

fn tagged_text_end(ops: &[Operation], start: usize) -> Option<usize> {
    let properties = span_properties(&ops[start])?;
    let scoped_text = properties.is_empty();
    if (!scoped_text && !has_actual_text(properties)) || ops.get(start + 1)?.operator != "BT" {
        return None;
    }

    let mut cluster = false;
    for (index, op) in ops.iter().enumerate().skip(start + 2) {
        match op.operator.as_str() {
            "Tf" | "Tm" | "Tj" | "Tr" | "Tz" | "Ts" | "Tc" | "Tw" | "TL" => {}
            "TJ" if scoped_text
                && !cluster
                && matches!(op.operands.as_slice(), [Object::Array(_)]) => {}
            "BDC"
                if scoped_text && !cluster && span_properties(op).is_some_and(has_actual_text) =>
            {
                cluster = true;
            }
            "EMC" if cluster => cluster = false,
            "ET" if !cluster => {
                return (ops.get(index + 1)?.operator == "EMC"
                    && ops.get(index + 2)?.operator == "Q")
                    .then_some(index + 1);
            }
            _ => return None,
        }
    }
    None
}

fn span_properties(op: &Operation) -> Option<&Dictionary> {
    let [tag, properties] = op.operands.as_slice() else {
        return None;
    };
    (tag.as_name().ok()? == b"Span").then_some(properties.as_dict().ok()?)
}

fn has_actual_text(properties: &Dictionary) -> bool {
    properties
        .get(b"ActualText")
        .ok()
        .and_then(|text| text.as_str().ok())
        .is_some_and(|text| text.starts_with(&[0xFE, 0xFF]))
}

fn printable(text: &str) -> bool {
    !text.trim().is_empty()
        && text.len() <= DIRECT_EDIT_MAX_TEXT_BYTES
        && text.bytes().all(|b| (32..=126).contains(&b))
}

fn text_run(
    doc: &Document,
    resources: &Dictionary,
    run: &[Operation],
    object: &mut DirectPageObject,
    space: PageSpace,
) -> Option<TextRun> {
    let [font, position, show] = run else {
        return None;
    };
    if font.operator != "Tf" || show.operator != "Tj" || show.operands.len() != 1 {
        return None;
    }
    let [name, size] = font.operands.as_slice() else {
        return None;
    };
    let font_dict = resource(doc, resources, b"Font", name.as_name().ok()?)?
        .as_dict()
        .ok()?;
    let courier = match font_dict.get(b"BaseFont").ok()?.as_name().ok()? {
        b"Helvetica" => false,
        b"Courier" => true,
        _ => return None,
    };
    if font_dict.get(b"Subtype").ok()?.as_name().ok()? != b"Type1"
        || [b"Widths".as_slice(), b"FontDescriptor", b"ToUnicode"]
            .iter()
            .any(|key| font_dict.has(key))
        || (font_dict.has(b"Encoding")
            && !matches!(
                font_dict.get(b"Encoding").ok()?.as_name().ok()?,
                b"WinAnsiEncoding" | b"StandardEncoding"
            ))
    {
        return None;
    }
    let size = pdf_number(size)?;
    let matrix = match position.operator.as_str() {
        "Tm" => matrix_operands(&position.operands)?,
        "Td" if position.operands.len() == 2 => {
            let (x, y) = point_operands(&position.operands)?;
            [1., 0., 0., 1., x, y]
        }
        _ => return None,
    };
    let text = std::str::from_utf8(show.operands[0].as_str().ok()?).ok()?;
    if !printable(text) || size <= 0. {
        return None;
    }
    let placement = MatrixPlacement::new(matrix, [text_width(text, courier) * size, size], space)?;
    let [a, b, c, d, x, y] = matrix;
    object.kind = Kind::Text;
    object.label = Some(text.into());
    object.font_name = pdf_name_string(name);
    object.font_size = Some(size * (c.abs() + d.abs()));
    Some(TextRun {
        placement,
        courier,
        font_origin: ([a, b, c, d] == placement.axes
            && f64::from(x as f32) == x
            && f64::from(y as f32) == y)
            .then_some(FontOrigin { matrix, size }),
    })
}

// Advance widths for printable ASCII in the two supported standard PDF fonts.
pub(super) fn text_width(text: &str, courier: bool) -> f64 {
    if !text.bytes().all(|b| (32..=126).contains(&b)) {
        return f64::INFINITY;
    }
    if courier {
        return text.len() as f64 * 0.6;
    }
    const HELVETICA: [u16; 95] = [
        278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556,
        556, 556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722,
        722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722,
        667, 944, 667, 667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556,
        556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500,
        500, 334, 260, 334, 584,
    ];
    text.bytes()
        .map(|b| f64::from(HELVETICA[usize::from(b - 32)]))
        .sum::<f64>()
        / 1000.
}

impl Page {
    fn apply(
        self,
        doc: &mut Document,
        id: ObjectId,
        edit: Edit<'_>,
        fonts: &mut FontSet<'_>,
    ) -> AppResult<bool> {
        let Some(end) = self.resolve(edit)? else {
            return Ok(false);
        };
        self.apply_resolved(doc, id, &BTreeMap::from([(end, edit)]), fonts)?;
        doc.prune_objects();
        Ok(true)
    }

    fn index_for_id(&self, key: &str) -> AppResult<usize> {
        key.rsplit_once('-')
            .and_then(|(_, index)| index.parse::<usize>().ok())
            .filter(|index| {
                self.hits
                    .get(index)
                    .is_some_and(|hit| hit.object.object_id.as_deref() == Some(key))
            })
            .ok_or_else(|| {
                AppError::InvalidInput(
                    "Select an editable object from the current page and revision.".into(),
                )
            })
    }

    fn resolve(&self, edit: Edit<'_>) -> AppResult<Option<usize>> {
        match edit {
            Edit::Transform(key, _) | Edit::Delete(key) => self.index_for_id(key).map(Some),
            Edit::Replace {
                search,
                replacement,
                selection,
                font_path,
            } => {
                if !printable(search) || (font_path.is_none() && !printable(replacement)) {
                    return Err(AppError::InvalidInput(
                        "Choose non-blank, single-line printable ASCII text.".into(),
                    ));
                }
                if font_path.is_some()
                    && (replacement.trim().is_empty()
                        || replacement.len() > DIRECT_EDIT_MAX_TEXT_BYTES)
                {
                    return Err(AppError::InvalidInput(
                        format!("Enter a non-blank replacement of at most {DIRECT_EDIT_MAX_TEXT_BYTES} UTF-8 bytes."),
                    ));
                }
                let mut matching = self.operations.iter().enumerate().filter(|(_, op)| {
                    op.operator == "Tj"
                        && op.operands.first().and_then(|value| value.as_str().ok())
                            == Some(search.as_bytes())
                });
                let Some((index, _)) = matching.next() else {
                    return Ok(None);
                };
                let Some(hit) = self.hits.get(&index) else {
                    return Ok(None);
                };
                if matching.next().is_some()
                    || hit.object.kind != Kind::Text
                    || (font_path.is_some() && hit.font_origin.is_none())
                {
                    return Ok(None);
                }
                if let Some(selected) = selection {
                    let actual = hit.object.bounds.as_ref().ok_or_else(unsupported)?;
                    if !self.space.fits_display(selected)
                        || [
                            actual.x - selected.x,
                            actual.y - selected.y,
                            actual.width - selected.width,
                            actual.height - selected.height,
                        ]
                        .iter()
                        .any(|difference| difference.abs() > 0.001)
                    {
                        return Ok(None);
                    }
                }
                Ok(Some(index))
            }
        }
    }

    fn resolve_batch<'a>(
        &self,
        requests: &[&'a DirectObjectEdit],
        visible_text: Option<&str>,
    ) -> AppResult<Option<ResolvedEdits<'a>>> {
        let mut edits = BTreeMap::new();
        for request in requests {
            let (_, key) = request.target();
            let index = self.index_for_id(key)?;
            let edit = match request {
                DirectObjectEdit::Transform { bounds, .. } => Edit::Transform(key, bounds),
                DirectObjectEdit::Delete { .. } => Edit::Delete(key),
                DirectObjectEdit::Replace {
                    search_text,
                    replacement_text,
                    font_path,
                    ..
                } => {
                    let edit = Edit::Replace {
                        search: search_text,
                        replacement: replacement_text,
                        selection: None,
                        font_path: font_path.as_deref(),
                    };
                    // PDFium also sees form and composite text the parser does not expose
                    // as editable objects. Both views must identify a unique source run.
                    if self.resolve(edit)? != Some(index)
                        || !visible_text.is_some_and(|text| unique_text(text, search_text))
                    {
                        return Ok(None);
                    }
                    edit
                }
            };
            edits.insert(index, edit);
        }
        Ok(Some(edits))
    }

    fn apply_resolved(
        mut self,
        doc: &mut Document,
        id: ObjectId,
        edits: &ResolvedEdits<'_>,
        fonts: &mut FontSet<'_>,
    ) -> AppResult<()> {
        let mut operations = self.operations.into_iter();
        for (stream, range) in &mut self.streams {
            let stream_operations = operations.by_ref().take(range.len());
            let changes = edits.range(range.clone());
            if changes.clone().next().is_none() {
                stream_operations.for_each(drop);
                continue;
            }
            let mut stream_operations = stream_operations.collect::<Vec<_>>();
            // Every index refers to the original page. A deletion can shift
            // later operations, so handle this stream from the end back.
            for (&end, &edit) in changes.rev() {
                let hit = self.hits.get(&end).ok_or_else(unsupported)?;
                if let Edit::Replace {
                    replacement,
                    font_path: Some(path),
                    ..
                } = edit
                {
                    let origin = hit.font_origin.ok_or_else(unsupported)?;
                    let font = fonts.load(doc, path)?;
                    let ops = font_replacement(
                        doc,
                        id,
                        font,
                        replacement,
                        origin,
                        self.space.raw_crop(),
                    )?;
                    let show = end - range.start;
                    insert_font_replacement(&mut stream_operations, show, ops);
                } else {
                    apply_operation(
                        &mut stream_operations,
                        hit.first - range.start,
                        end - range.start,
                        hit,
                        self.space,
                        edit,
                    )?;
                }
            }
            let mut bytes = Content {
                operations: stream_operations,
            }
            .encode()
            .map_err(|_| unsupported())?;
            bytes.push(b'\n');
            let mut replacement = Stream::new(Dictionary::new(), bytes);
            replacement.compress().map_err(|_| unsupported())?;
            *stream = doc.add_object(replacement);
        }

        // Copy the modified streams and the page's Contents array, as another
        // page may reference either one or an image resource itself.
        let contents = self
            .streams
            .into_iter()
            .map(|(id, _)| Object::Reference(id))
            .collect::<Vec<_>>();
        doc.get_dictionary_mut(id)
            .map_err(|_| unsupported())?
            .set("Contents", contents);
        Ok(())
    }
}

fn font_replacement(
    doc: &mut Document,
    page: ObjectId,
    font: &EmbeddedFont,
    text: &str,
    origin: FontOrigin,
    crop: [f64; 4],
) -> AppResult<Vec<Operation>> {
    let FontOrigin { matrix, size } = origin;
    let replacement = font.shape_replacement(text, size)?;
    let [left, bottom, right, top] = replacement.positioned_bounds(matrix);
    let [crop_left, crop_bottom, crop_right, crop_top] = crop;
    if !(left >= crop_left && bottom >= crop_bottom && right <= crop_right && top <= crop_top) {
        return Err(AppError::InvalidInput(
            "The replacement would extend beyond the visible page at the original font size."
                .into(),
        ));
    }
    font.replacement_operations(doc, page, replacement, matrix)
}

fn insert_font_replacement(
    operations: &mut Vec<Operation>,
    show: usize,
    replacement: Vec<Operation>,
) {
    // Retain the original BT/Tf/position/ET to keep the font and text
    // state inherited by later runs. Put the isolated drawing after ET.
    let end_text = operations[show + 1].clone();
    operations.splice(
        show..=show + 1,
        std::iter::once(end_text).chain(replacement),
    );
}

fn apply_operation(
    operations: &mut Vec<Operation>,
    first: usize,
    last: usize,
    hit: &Hit,
    space: PageSpace,
    edit: Edit<'_>,
) -> AppResult<()> {
    let old = &hit.raw_bounds;
    match edit {
        Edit::Delete(_) => {
            // Keep the text state transitions for subsequent text objects.
            let start = if hit.object.kind == Kind::Text {
                last
            } else {
                first
            };
            operations.drain(start..=last);
        }
        Edit::Replace { replacement, .. } => {
            let mut placement = hit.placement.ok_or_else(unsupported)?;
            let size = placement.local_size[1];
            placement.local_size[0] = text_width(replacement, hit.courier) * size;
            if !space.fits_raw(&placement.bounds()) {
                return Err(AppError::InvalidInput(
                    "The replacement would extend beyond the page.".into(),
                ));
            }
            operations[last].operands[0] = Object::string_literal(replacement);
        }
        Edit::Transform(_, bounds) => {
            if let Some(placement) = hit.placement {
                let new = space.bounds_to_raw(bounds)?;
                let matrix = placement.resize(&new, space)?.map(Object::from).to_vec();
                match hit.object.kind {
                    Kind::Image => operations[first] = Operation::new("cm", matrix),
                    Kind::Text => operations[first + 2] = Operation::new("Tm", matrix),
                    _ => return Err(unsupported()),
                }
            } else if hit.object.kind == Kind::Shape {
                let new = space.bounds_to_editable_raw(bounds)?;
                if operations[first].operator == "re" {
                    operations[first].operands = [new.x, new.y, new.width, new.height]
                        .map(Object::from)
                        .to_vec();
                } else {
                    let (sx, sy) = (new.width / old.width, new.height / old.height);
                    for operation in &mut operations[first..last] {
                        for point in operation.operands.as_chunks_mut::<2>().0 {
                            let (x, y) = point_operands(point).ok_or_else(unsupported)?;
                            point[0] = Object::from(new.x + (x - old.x) * sx);
                            point[1] = Object::from(new.y + (y - old.y) * sy);
                        }
                    }
                }
            } else {
                return Err(unsupported());
            }
        }
    }
    Ok(())
}

fn fitted_scale(scale: f64, base_extent: f64, available: f64) -> f64 {
    let nearest = f64::from(scale as f32);
    if base_extent * nearest <= available {
        return nearest;
    }
    // The requested bounds already fit. Round a matrix operand inward only
    // when its serialized value would put the object beyond the crop.
    let limit = (available / base_extent) as f32;
    if base_extent * f64::from(limit) > available {
        f64::from(limit.next_down())
    } else {
        f64::from(limit)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{append_direct_content, DirectEditAddition};
    use super::*;
    use lopdf::dictionary;
    use serde_json::json;

    fn fixture(content: &[u8]) -> (Document, ObjectId, ObjectId) {
        let mut doc = Document::new();
        let data = doc.add_object(Stream::new(Dictionary::new(), content.to_vec()));
        let contents = doc.add_object(vec![Object::Reference(data)]);
        let parent = doc.new_object_id();
        let page = dictionary! {"Type" => "Page", "Parent" => parent, "Contents" => contents};
        let first = doc.add_object(page.clone());
        let second = doc.add_object(page);
        doc.objects.insert(parent, Object::Dictionary(dictionary!{
            "Type"=>"Pages","Kids"=>vec![first.into(),second.into()],"Count"=>2,
            "MediaBox"=>vec![0.into(),0.into(),300.into(),250.into()],
            "Resources"=>dictionary!{"Font"=>dictionary!{"F1"=>dictionary!{"Type"=>"Font","Subtype"=>"Type1","BaseFont"=>"Helvetica"}}}
        }));
        let root = doc.add_object(dictionary! {"Type"=>"Catalog","Pages"=>parent});
        doc.trailer.set("Root", root);
        (doc, first, second)
    }

    fn reopen(mut doc: Document) -> Document {
        let mut bytes = vec![];
        doc.save_to(&mut bytes).unwrap();
        Document::load_mem(&bytes).unwrap()
    }

    fn inspect(doc: &Document, id: ObjectId) -> Page {
        read(
            doc,
            id,
            0,
            PageSpace::for_page(doc, id).unwrap(),
            uuid::Uuid::new_v4(),
        )
        .unwrap()
    }

    fn unused_fonts() -> FontSet<'static> {
        FontSet::new(LopdfSource::Path("fixture.pdf"))
    }

    fn plain_replacement<'a>(search: &'a str, replacement: &'a str) -> Edit<'a> {
        Edit::Replace {
            search,
            replacement,
            selection: None,
            font_path: None,
        }
    }

    #[test]
    fn addition_ipc_accepts_camel_case_and_round_trips_legacy_field_aliases() {
        let bounds = json!({"x":1.0,"y":2.0,"width":20.0,"height":10.0});
        for value in [
            json!({"kind":"textBox","pageIndex":1,"bounds":bounds,"text":"Sample","style":{"fontSize":12.0,"color":"#000000"}}),
            json!({"kind":"image","pageIndex":1,"bounds":bounds,"imageData":null,"imagePath":"sample.png","altText":"Sample"}),
            json!({"kind":"shape","pageIndex":1,"bounds":bounds,"strokeColor":"#112233","fillColor":null,"lineWidth":1.0,"shape":"rectangle"}),
            json!({"kind":"link","pageIndex":1,"bounds":bounds,"url":"https://example.org"}),
        ] {
            let item: DirectEditAddition = serde_json::from_value(value.clone()).unwrap();
            let encoded = serde_json::to_value(item).unwrap();
            assert_eq!(encoded["pageIndex"], 1);
            assert!(encoded.get("page_index").is_none());
            let mut legacy = value;
            for (camel, snake) in [
                ("pageIndex", "page_index"),
                ("strokeColor", "stroke_color"),
                ("lineWidth", "line_width"),
                ("imageData", "image_data"),
                ("altText", "alt_text"),
                ("imagePath", "image_path"),
                ("fillColor", "fill_color"),
            ] {
                if let Some(value) = legacy.as_object_mut().unwrap().remove(camel) {
                    legacy[snake] = value;
                }
            }
            let item: DirectEditAddition = serde_json::from_value(legacy).unwrap();
            assert_eq!(serde_json::to_value(item).unwrap(), encoded);
        }
    }

    #[test]
    fn object_batch_ipc_uses_strict_camel_case_action_variants() {
        let target = json!({"pageIndex":1,"objectId":"sample"});
        let cases = [
            json!({"action":"transform","bounds":{"x":1.0,"y":2.0,"width":20.0,"height":10.0}}),
            json!({"action":"delete"}),
            json!({"action":"replace","searchText":"First","replacementText":"Next"}),
            json!({"action":"replace","searchText":"First","replacementText":"Étage","fontPath":"font.ttf"}),
        ];
        for mut request in cases {
            request
                .as_object_mut()
                .unwrap()
                .extend(target.as_object().unwrap().clone());
            let edit: DirectObjectEdit = serde_json::from_value(request.clone()).unwrap();
            assert_eq!(edit.target(), (1, "sample"));
            assert_eq!(serde_json::to_value(edit).unwrap(), request);
        }
        assert!(serde_json::from_value::<DirectObjectEdit>(
            json!({"action":"delete","pageIndex":1,"objectId":"sample","bounds":null})
        )
        .is_err());
    }

    #[test]
    fn batch_text_replacements_resolve_against_original_page_and_selected_ids() {
        let original = b"BT /F1 14 Tf 10 20 Td (First) Tj ET BT /F1 14 Tf 10 50 Td (Second) Tj ET";
        let (mut doc, id, other) = fixture(original);
        let page = inspect(&doc, id);
        let edit = |position, search: &str, replacement: &str| DirectObjectEdit::Replace {
            page_index: 0,
            object_id: page
                .hits
                .values()
                .nth(position)
                .unwrap()
                .object
                .object_id
                .clone()
                .unwrap(),
            search_text: search.into(),
            replacement_text: replacement.into(),
            font_path: None,
        };
        assert!(page
            .resolve_batch(&[&edit(0, "Second", "Next")], Some("First Second"))
            .unwrap()
            .is_none());
        assert!(page
            .resolve_batch(&[&edit(0, "First", "Next")], Some("First Second First"))
            .unwrap()
            .is_none());

        let first = edit(0, "First", "Second");
        let second = edit(1, "Second", "First");
        let resolved = page
            .resolve_batch(&[&first, &second], Some("First Second"))
            .unwrap()
            .unwrap();
        page.apply_resolved(&mut doc, id, &resolved, &mut unused_fonts())
            .unwrap();
        let doc = reopen(doc);
        assert_eq!(doc.get_page_content(other).trim_ascii(), original);
        let updated = inspect(&doc, id);
        let labels = updated
            .hits
            .values()
            .map(|hit| hit.object.label.as_deref().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(labels, ["Second", "First"]);
    }

    #[test]
    fn additions_after_a_transformed_original_can_be_resized_and_deleted_after_reopen() {
        let original = b"2 0 0 2 0 0 cm 7 8 9 10 re f";
        let (mut doc, id, other) = fixture(original);
        append_direct_content(&mut doc, id, b"q 0 0 1 rg 20 24 30 40 re f Q\n".to_vec()).unwrap();
        let mut doc = reopen(doc);
        append_direct_content(&mut doc, id, b"q 0 0 0 rg Q\n".to_vec()).unwrap();
        let mut doc = reopen(doc);
        let page = inspect(&doc, id);
        assert_eq!(page.hits.len(), 1);
        let key = page
            .hits
            .values()
            .next()
            .unwrap()
            .object
            .object_id
            .clone()
            .unwrap();
        let target = Bounds {
            x: 75.,
            y: 100.,
            width: 70.,
            height: 42.,
        };
        assert!(page
            .apply(
                &mut doc,
                id,
                Edit::Transform(&key, &target),
                &mut unused_fonts()
            )
            .unwrap());
        let mut doc = reopen(doc);
        let page = inspect(&doc, id);
        let hit = &page.hits.values().next().unwrap().object;
        assert_eq!(hit.bounds.as_ref().unwrap().x, 75.);
        assert_eq!(hit.bounds.as_ref().unwrap().height, 42.);
        let key = hit.object_id.clone().unwrap();
        assert!(page
            .apply(&mut doc, id, Edit::Delete(&key), &mut unused_fonts())
            .unwrap());
        let doc = reopen(doc);
        assert!(inspect(&doc, id).hits.is_empty());
        assert_eq!(doc.get_page_content(other).trim_ascii(), original);
        assert!(doc
            .get_page_content(id)
            .windows(original.len())
            .any(|window| window == original));
    }

    #[test]
    fn shared_stream_and_indirect_contents_array_stay_unchanged_on_the_other_page() {
        let original = b"BT /F1 14 Tf 10 20 Td (First) Tj ET";
        let (mut doc, id, other) = fixture(original);
        let page = inspect(&doc, id);
        assert!(page
            .apply(
                &mut doc,
                id,
                plain_replacement("First", "Next"),
                &mut unused_fonts()
            )
            .unwrap());
        let doc = reopen(doc);
        assert_eq!(doc.get_page_content(other).trim_ascii(), original);
        let page = inspect(&doc, id);
        assert_eq!(
            page.hits.values().next().unwrap().object.label.as_deref(),
            Some("Next")
        );
    }

    #[test]
    fn ambiguous_and_complex_text_remain_unchanged() {
        for original in [
            "BT /F1 12 Tf 12 20 Td (Same) Tj ET BT /F1 12 Tf 12 40 Td (Same) Tj ET",
            "BT /F1 12 Tf 12 20 Td [(Same)] TJ ET",
            "BT /F1 12 Tf 12 20 Td (Same) Tj (run) Tj ET",
            "BT /F1 12 Tf 0 1 -1 0 12 20 Tm (Same) Tj ET",
            "BT /F1 12 Tf 3 Tr 12 20 Td (Same) Tj ET",
        ] {
            let (mut doc, id, _) = fixture(original.as_bytes());
            let page = inspect(&doc, id);
            assert!(!page
                .apply(
                    &mut doc,
                    id,
                    plain_replacement("Same", "Next"),
                    &mut unused_fonts()
                )
                .unwrap());
            assert_eq!(doc.get_page_content(id).trim_ascii(), original.as_bytes());
        }
    }
    #[test]
    fn font_replacement_targets_only_unique_unscaled_standard_font_runs() {
        for (transform, supported) in [
            ("12 20 Td", true),
            ("1 0 0 1 12 20 Tm", true),
            ("1.5 0 0 1 12 20 Tm", false),
            ("1 0.1 0 1 12 20 Tm", false),
        ] {
            let original = format!("BT /F1 14 Tf {transform} (Source) Tj ET");
            let (doc, id, _) = fixture(original.as_bytes());
            let page = inspect(&doc, id);
            let edit = Edit::Replace {
                search: "Source",
                replacement: "Étage",
                selection: None,
                font_path: Some("selected.ttf"),
            };
            assert_eq!(page.resolve(edit).unwrap().is_some(), supported);
            assert!(page.resolve(plain_replacement("Source", "Étage")).is_err());
        }
    }

    #[test]
    fn isolated_replacement_preserves_following_text_state_and_editable_objects() {
        const ORIGINAL: &[u8] = b"1 0 0 rg BT /F1 14 Tf 10 20 Td (First) Tj ET BT 10 50 Td (Inherits) Tj ET BT /F1 13 Tf 10 70 Td (Neighbor) Tj ET";
        let (doc, id, _) = fixture(ORIGINAL);
        let mut operations = inspect(&doc, id).operations;
        let original = operations.clone();
        let replacement = Content::decode_strict(
            b"q /Span << >> BDC BT /EmbeddedText 14 Tf 0 Tr 100 Tz 0 Ts 0 Tc 0 Tw 0 TL \
                1 0 0 1 10 20 Tm <0001> Tj /Span << /ActualText <FEFF00650301> >> BDC \
                1 0 0 1 17 20 Tm <0002> Tj 1 0 0 1 18 20 Tm <0003> Tj EMC ET EMC Q",
        )
        .unwrap()
        .operations;
        let original_show = 4;
        let replacement_end = original_show + 1 + replacement.len();
        insert_font_replacement(&mut operations, original_show, replacement.clone());
        let encode = |ops: &[Operation]| {
            Content {
                operations: ops.to_vec(),
            }
            .encode()
            .unwrap()
        };
        assert_eq!(
            encode(&operations[..original_show]),
            encode(&original[..original_show])
        );
        assert_eq!(operations[original_show].operator, "ET");
        assert_eq!(
            encode(&operations[original_show + 1..replacement_end]),
            encode(&replacement)
        );
        assert_eq!(
            encode(&operations[replacement_end..]),
            encode(&original[original_show + 2..])
        );
        let resources = resolve_page_resources(&doc, id).unwrap();
        let hits = scan(
            &doc,
            &resources,
            &operations,
            0,
            PageSpace::for_page(&doc, id).unwrap(),
        )
        .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].1.object.label.as_deref(), Some("Neighbor"));
    }
    #[test]
    fn rotated_text_resize_at_crop_edge_rounds_matrix_inward() {
        let original = b"BT /F1 12 Tf 60 70 Td (Hello) Tj ET";
        let (mut doc, id, other) = fixture(original);
        let page_dict = doc.get_dictionary_mut(id).unwrap();
        page_dict.set("Rotate", 90);
        page_dict.set(
            "CropBox",
            vec![40.into(), 30.into(), 270.into(), 220.into()],
        );
        let page = inspect(&doc, id);
        let hit = page.hits.values().next().unwrap();
        let key = hit.object.object_id.clone().unwrap();
        let target = Bounds {
            x: 166.,
            y: 0.,
            width: 24.,
            height: 90.,
        };
        let beyond = Bounds {
            y: -0.001,
            ..target.clone()
        };
        let invalid = inspect(&doc, id);
        let invalid_key = invalid
            .hits
            .values()
            .next()
            .unwrap()
            .object
            .object_id
            .clone()
            .unwrap();
        assert!(invalid
            .apply(
                &mut doc,
                id,
                Edit::Transform(&invalid_key, &beyond),
                &mut unused_fonts()
            )
            .is_err());
        assert_eq!(doc.get_page_content(id).trim_ascii(), original);
        let unclamped_scale = f64::from((target.height / hit.raw_bounds.width) as f32);
        assert!(hit.raw_bounds.width * unclamped_scale > target.height);
        assert!(page
            .apply(
                &mut doc,
                id,
                Edit::Transform(&key, &target),
                &mut unused_fonts()
            )
            .unwrap());

        let doc = reopen(doc);
        let page = inspect(&doc, id);
        let hit = page.hits.values().next().unwrap();
        assert_eq!(hit.raw_bounds.x, 180.);
        assert!(hit.raw_bounds.x + hit.raw_bounds.width <= 270.);
        assert!((hit.raw_bounds.width - 90.).abs() < 0.0001);
        let displayed = hit.object.bounds.as_ref().unwrap();
        assert_eq!((displayed.x, displayed.width), (166., 24.));
        assert!((0. ..0.0001).contains(&displayed.y));
        assert_eq!(doc.get_page_content(other).trim_ascii(), original);
    }
    #[test]
    fn reopening_upright_text_accepts_its_page_basis_and_rejects_other_turns() {
        let original = b"BT /F1 14 Tf 0 1 -1 0 250 65 Tm (Upright) Tj ET BT /F1 14 Tf 0 -1 1 0 150 140 Tm (Other turn) Tj ET";
        let (mut doc, id, _) = fixture(original);
        let page_dict = doc.get_dictionary_mut(id).unwrap();
        page_dict.set("Rotate", 90);
        page_dict.set(
            "CropBox",
            vec![40.into(), 30.into(), 270.into(), 220.into()],
        );
        let page = inspect(&doc, id);
        assert_eq!(page.hits.len(), 1);
        let hit = page.hits.values().next().unwrap();
        assert_eq!(hit.object.label.as_deref(), Some("Upright"));
        let original_matrix = hit.font_origin.unwrap().matrix;
        assert_eq!(original_matrix, [0., 1., -1., 0., 250., 65.]);

        let key = hit.object.object_id.clone().unwrap();
        let bounds = Bounds {
            x: 80.,
            y: 45.,
            width: 50.,
            height: 16.,
        };
        assert!(page
            .apply(
                &mut doc,
                id,
                Edit::Transform(&key, &bounds),
                &mut unused_fonts()
            )
            .unwrap());
        let doc = reopen(doc);
        let page = inspect(&doc, id);
        let hit = page.hits.values().next().unwrap();
        let [a, b, c, d, x, y] = hit.placement.unwrap().matrix;
        assert_eq!([a, d, x, y], [0., 0., 225., 110.]);
        assert!(b > 0. && c < 0.);
        let reopened = hit.object.bounds.as_ref().unwrap();
        for difference in [
            reopened.x - bounds.x,
            reopened.y - bounds.y,
            reopened.width - bounds.width,
            reopened.height - bounds.height,
        ] {
            assert!(difference.abs() < 0.0001);
        }
    }
    #[test]
    fn only_a_clip_cleared_inside_its_scope_leaves_later_objects_editable() {
        for (original, ending, editable) in [
            (b"0 0 15 15 re W n".as_slice(), b"Q n".as_slice(), true),
            (b"0 0 15 15 re W".as_slice(), b"Q n".as_slice(), false),
            (b"0 0 15 15 re W".as_slice(), b"n Q".as_slice(), true),
        ] {
            let (mut doc, id, _) = fixture(b"");
            let contents = [b"q".as_slice(), original, ending, b"80 90 14 12 re f"]
                .into_iter()
                .map(|bytes| {
                    Object::Reference(
                        doc.add_object(Stream::new(Dictionary::new(), bytes.to_vec())),
                    )
                })
                .collect::<Vec<_>>();
            doc.get_dictionary_mut(id)
                .unwrap()
                .set("Contents", contents);
            assert_eq!(inspect(&doc, id).hits.len(), usize::from(editable));
        }
    }
}
