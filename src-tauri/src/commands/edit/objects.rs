//! Conservative editing of independent PDF painting operations. Inspection
//! and writing parse the same revision and expose IDs only for supported runs.
use std::collections::BTreeMap;
use std::ops::Range;

use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};

use super::{
    direct_bounds_in_page_space, include_path_point, local_bounds_from_page_space,
    lock_page_edit_destination, matrix_operands, open_document_with_page_count,
    page_box_for_direct_edit, page_rotation, pdf_name_string, pdf_number, point_operands,
    publish_direct_copy, rect_operands, resolve_page_resources, validate_direct_bounds,
    validate_direct_edit_output_path, validate_direct_edit_unrotated_page, validate_page_indices,
    DirectEditBounds as Bounds, DirectPageObject, DirectPageObjectKind as Kind,
    DirectTextEditResult, LopdfSource, DIRECT_EDIT_MAX_TEXT_BYTES,
};
use crate::utils::error::{AppError, AppResult};
use crate::AppState;

pub(super) enum Edit<'a> {
    Transform(&'a str, &'a Bounds),
    Delete(&'a str),
    Replace(&'a str, &'a str, Option<&'a Bounds>),
}

pub(super) struct Page {
    pub operations: Vec<Operation>,
    pub hits: BTreeMap<usize, Hit>,
    streams: Vec<(ObjectId, Range<usize>)>,
}

pub(super) struct Hit {
    pub object: DirectPageObject,
    first: usize,
    courier: bool,
}

fn unsupported() -> AppError {
    AppError::InvalidInput(
        "This page uses a content structure that cannot be edited safely.".into(),
    )
}

fn not_found() -> DirectTextEditResult {
    DirectTextEditResult {
        output_path: None,
        supported: false,
        reason: "Choose one exact, unique text run in a supported standard font.".into(),
    }
}

pub(super) fn write_copy(
    state: &tauri::State<'_, AppState>,
    doc_id: &str,
    page_index: u32,
    edit: Edit<'_>,
    output_path: String,
) -> AppResult<DirectTextEditResult> {
    let (_guard, destination) = lock_page_edit_destination(state, doc_id, &output_path)?;
    let (handle, count) = open_document_with_page_count(state, doc_id)?;
    validate_page_indices(&[page_index], count, "direct object edit")?;
    validate_direct_edit_output_path(&handle.path, &destination)?;
    crate::commands::policy::enforce_resolved_path_allowed(
        &state.app_data_dir,
        &destination,
        "direct edit output",
    )?;
    let source = LopdfSource::Direct(&handle, state);
    let mut document = source.load_for_write()?;
    let pages = document.get_pages();
    let id = *pages.get(&(page_index + 1)).ok_or_else(unsupported)?;
    if pages.len() != count as usize || pages.values().filter(|&&other| other == id).count() != 1 {
        return Err(unsupported());
    }
    validate_direct_edit_unrotated_page(&document, id, page_index + 1)?;
    let page_box = page_box_for_direct_edit(&document, id, page_index + 1)?;
    let page = read(&document, id, page_index, page_box, handle.content_id)?;
    if let Edit::Replace(search, _, _) = edit {
        // Also count text exposed through a form or a composite text run.
        // An identical visible run elsewhere would make the request ambiguous.
        if !printable(search)
            || crate::pdf_engine::text::extract_text(&handle, page_index)?
                .matches(search)
                .count()
                != 1
        {
            return Ok(not_found());
        }
    }
    if !page.apply(&mut document, id, page_box, edit)? {
        return Ok(not_found());
    }
    publish_direct_copy(&mut document, source, &destination)?;
    Ok(DirectTextEditResult {
        output_path: Some(output_path),
        supported: true,
        reason: "Saved the edited PDF copy.".into(),
    })
}

pub(super) fn read(
    document: &Document,
    id: ObjectId,
    index: u32,
    page_box: [f64; 4],
    revision: uuid::Uuid,
) -> AppResult<Page> {
    let page = document.get_dictionary(id).map_err(|_| unsupported())?;
    let mut parsed = Page {
        operations: vec![],
        hits: BTreeMap::new(),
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
    let mut safe = page_rotation(document, id)? == 0
        && !crate::commands::pdf_write::has_pdf_encryption(document);
    let mut isolated = Vec::new();
    let mut remaining = 8 * 1024 * 1024;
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
        // The addition writer brackets original streams with q and Q n.
        // Restore editability only at a balanced graphics-state boundary.
        let ops = &content.operations;
        if stream.dict.has(b"F") {
            return Err(unsupported());
        }
        if matches!(ops.as_slice(), [op] if op.operator == "q") {
            isolated.push(safe);
        } else if matches!(ops.as_slice(), [restore, clear] if restore.operator == "Q" && clear.operator == "n")
        {
            safe = isolated.pop().ok_or_else(unsupported)?;
        } else {
            if !isolated.is_empty() && !balanced(ops) {
                return Err(unsupported());
            }
            if safe {
                if let Some(hits) = scan(document, &resources, ops, index, page_box) {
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

fn fits(bounds: &Bounds, page_box: [f64; 4]) -> bool {
    let left = page_box[0] + bounds.x;
    let bottom = page_box[1] + bounds.y;
    validate_direct_bounds(bounds, "object").is_ok()
        && (left + bounds.width) as f32 > left as f32
        && (bottom + bounds.height) as f32 > bottom as f32
        && bounds.x >= 0.
        && bounds.y >= 0.
        && bounds.x + bounds.width <= page_box[2] - page_box[0]
        && bounds.y + bounds.height <= page_box[3] - page_box[1]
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
    page_box: [f64; 4],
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
        let first = i;
        let bounds = match ops[i].operator.as_str() {
            "cm" if i > 0
                && ops[i - 1].operator == "q"
                && ops.get(i + 1)?.operator == "Do"
                && ops.get(i + 2)?.operator == "Q" =>
            {
                let [width, b, c, height, x, y] = matrix_operands(&ops[i].operands)?;
                i += 1;
                let name = ops[i].operands.first()?.as_name().ok()?;
                if b != 0.
                    || c != 0.
                    || width <= 0.
                    || height <= 0.
                    || resource(doc, resources, b"XObject", name)?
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
                Bounds {
                    x,
                    y,
                    width,
                    height,
                }
            }
            "BDC" if i >= 2 && ops[i - 2].operator == "q" && ops[i - 1].operator == "rg" => {
                // A shaped text box is one tagged read-only run. Leave it
                // intact while editing its independently drawn neighbours.
                let end = i + ops[i..].iter().position(|op| op.operator == "EMC")?;
                if ops.get(end + 1)?.operator != "Q"
                    || !ops[i + 1..end].iter().all(|op| {
                        matches!(
                            op.operator.as_str(),
                            "BT" | "ET" | "Tf" | "Tm" | "Tj" | "Tr" | "Tz" | "Ts"
                        )
                    })
                {
                    return None;
                }
                i = end + 1;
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
                let Some((bounds, monospace)) = text_run(doc, resources, run, &mut object) else {
                    i += 1;
                    continue;
                };
                courier = monospace;
                // The selected operation is Tj. BT and ET remain balanced.
                i -= 1;
                bounds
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
        let bounds = local_bounds_from_page_space(bounds, page_box);
        let text = object.kind == Kind::Text;
        if fits(&bounds, page_box) {
            object.bounds = Some(bounds);
            hits.push((
                i,
                Hit {
                    object,
                    first,
                    courier,
                },
            ));
        }
        i += if text { 2 } else { 1 };
    }
    (depth == 0).then_some(hits)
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
) -> Option<(Bounds, bool)> {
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
    let (x, y, a, d) = match position.operator.as_str() {
        "Tm" => {
            let [a, b, c, d, x, y] = matrix_operands(&position.operands)?;
            if b != 0. || c != 0. || a <= 0. || d <= 0. {
                return None;
            }
            (x, y, a, d)
        }
        "Td" if position.operands.len() == 2 => {
            let (x, y) = point_operands(&position.operands)?;
            (x, y, 1., 1.)
        }
        _ => return None,
    };
    let text = std::str::from_utf8(show.operands[0].as_str().ok()?).ok()?;
    if !printable(text) || size <= 0. {
        return None;
    }
    object.kind = Kind::Text;
    object.label = Some(text.into());
    object.font_name = pdf_name_string(name);
    object.font_size = Some(size * d);
    Some((
        Bounds {
            x,
            y,
            width: text_width(text, courier) * size * a,
            height: size * d,
        },
        courier,
    ))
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
        mut self,
        doc: &mut Document,
        id: ObjectId,
        page_box: [f64; 4],
        edit: Edit<'_>,
    ) -> AppResult<bool> {
        let (end, hit) = match edit {
            Edit::Transform(key, _) | Edit::Delete(key) => self
                .hits
                .iter()
                .find(|(_, hit)| hit.object.object_id.as_deref() == Some(key))
                .ok_or_else(|| {
                    AppError::InvalidInput(
                        "Select an editable object from the current page and revision.".into(),
                    )
                })?,
            Edit::Replace(search, replacement, selection) => {
                if !printable(search) || !printable(replacement) {
                    return Err(AppError::InvalidInput(
                        "Choose non-blank, single-line printable ASCII text.".into(),
                    ));
                }
                let mut matching = self.operations.iter().enumerate().filter(|(_, op)| {
                    op.operator == "Tj"
                        && op.operands.first().and_then(|value| value.as_str().ok())
                            == Some(search.as_bytes())
                });
                let Some((index, _)) = matching.next() else {
                    return Ok(false);
                };
                let Some((end, hit)) = self.hits.get_key_value(&index) else {
                    return Ok(false);
                };
                if matching.next().is_some() || hit.object.kind != Kind::Text {
                    return Ok(false);
                }
                if let Some(selected) = selection {
                    let actual = hit.object.bounds.as_ref().ok_or_else(unsupported)?;
                    if !fits(selected, page_box)
                        || [
                            actual.x - selected.x,
                            actual.y - selected.y,
                            actual.width - selected.width,
                            actual.height - selected.height,
                        ]
                        .iter()
                        .any(|difference| difference.abs() > 0.001)
                    {
                        return Ok(false);
                    }
                }
                (end, hit)
            }
        };
        let (part, (_, range)) = self
            .streams
            .iter()
            .enumerate()
            .find(|(_, (_, range))| range.contains(end))
            .ok_or_else(unsupported)?;
        let mut operations = self.operations.drain(range.clone()).collect::<Vec<_>>();
        let first = hit.first - range.start;
        let last = *end - range.start;
        let old = hit.object.bounds.as_ref().ok_or_else(unsupported)?;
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
            Edit::Replace(search, replacement, _) => {
                let width = old.width * text_width(replacement, hit.courier)
                    / text_width(search, hit.courier);
                if !fits(
                    &Bounds {
                        width,
                        ..old.clone()
                    },
                    page_box,
                ) {
                    return Err(AppError::InvalidInput(
                        "The replacement would extend beyond the page.".into(),
                    ));
                }
                operations[last].operands[0] = Object::string_literal(replacement);
            }
            Edit::Transform(_, bounds) => {
                if !fits(bounds, page_box) {
                    return Err(AppError::InvalidInput(
                        "The object must fit inside the visible page.".into(),
                    ));
                }
                let old = direct_bounds_in_page_space(old, page_box);
                let new = direct_bounds_in_page_space(bounds, page_box);
                let (sx, sy) = (new.width / old.width, new.height / old.height);
                let matrix = |name, width, height| {
                    Operation::new(
                        name,
                        [width, 0., 0., height, new.x, new.y]
                            .map(Object::from)
                            .to_vec(),
                    )
                };
                match hit.object.kind {
                    Kind::Image => operations[first] = matrix("cm", new.width, new.height),
                    Kind::Text => {
                        let position = &mut operations[first + 2];
                        let previous =
                            matrix_operands(&position.operands).unwrap_or([1., 0., 0., 1., 0., 0.]);
                        *position = matrix("Tm", previous[0] * sx, previous[3] * sy);
                    }
                    Kind::Shape if operations[first].operator == "re" => {
                        operations[first].operands = [new.x, new.y, new.width, new.height]
                            .map(Object::from)
                            .to_vec();
                    }
                    Kind::Shape => {
                        for operation in &mut operations[first..last] {
                            for point in operation.operands.as_chunks_mut::<2>().0 {
                                let (x, y) = point_operands(point).ok_or_else(unsupported)?;
                                point[0] = Object::from(new.x + (x - old.x) * sx);
                                point[1] = Object::from(new.y + (y - old.y) * sy);
                            }
                        }
                    }
                    Kind::Link => return Err(unsupported()),
                }
            }
        }

        // Copy only the edited stream and the page's Contents array. Another
        // page may reference either one, including an image resource itself.
        let mut bytes = Content { operations }.encode().map_err(|_| unsupported())?;
        bytes.push(b'\n');
        let mut stream = Stream::new(Dictionary::new(), bytes);
        stream.compress().map_err(|_| unsupported())?;
        self.streams[part].0 = doc.add_object(stream);
        let contents = self
            .streams
            .into_iter()
            .map(|(id, _)| Object::Reference(id))
            .collect::<Vec<_>>();
        doc.get_dictionary_mut(id)
            .map_err(|_| unsupported())?
            .set("Contents", contents);
        doc.prune_objects();
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::super::{append_direct_content, DirectEditAddition};
    use super::*;
    use lopdf::dictionary;
    use serde_json::json;

    const BOX: [f64; 4] = [0., 0., 300., 250.];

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
        read(doc, id, 0, BOX, uuid::Uuid::new_v4()).unwrap()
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
            .apply(&mut doc, id, BOX, Edit::Transform(&key, &target))
            .unwrap());
        let mut doc = reopen(doc);
        let page = inspect(&doc, id);
        let hit = &page.hits.values().next().unwrap().object;
        assert_eq!(hit.bounds.as_ref().unwrap().x, 75.);
        assert_eq!(hit.bounds.as_ref().unwrap().height, 42.);
        let key = hit.object_id.clone().unwrap();
        assert!(page.apply(&mut doc, id, BOX, Edit::Delete(&key)).unwrap());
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
            .apply(&mut doc, id, BOX, Edit::Replace("First", "Next", None))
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
                .apply(&mut doc, id, BOX, Edit::Replace("Same", "Next", None))
                .unwrap());
            assert_eq!(doc.get_page_content(id).trim_ascii(), original.as_bytes());
        }
    }
}
