//! Tauri commands for redaction, metadata, and document security workflows.
//!
//! Redaction export is intentionally irreversible: pages with redaction marks
//! are rasterized, redaction rectangles are burned into the bitmap, and the
//! original page content/resources are replaced before saving a new PDF.

mod passwords;

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use image::{DynamicImage, GenericImage, ImageFormat, Rgba};
use lopdf::{
    dictionary, encode_utf16_be, text_string, Dictionary, Document as LopdfDocument,
    Object as LopdfObject, ObjectId as LopdfObjectId, Stream, StringFormat,
};
use pdfium_render::prelude::{PdfMatrix, PdfRect};
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};

use crate::commands::file::{get_open_document, PendingOutput};
use crate::commands::output_safety::{guard_outputs, same_file};
use crate::commands::pdf_write::{
    embedded_redactions, load_open_pdf, load_open_unencrypted_pdf_for_write,
};
use crate::pdf_engine::geometry::PageGeometry;
use crate::pdf_engine::renderer::document_id_from_file;
use crate::pdf_engine::{metadata, text};
use crate::utils::base64::decode_standard;
use crate::utils::error::{AppError, AppResult};
use crate::AppState;

const REDACTION_RENDER_DPI: f32 = 180.0;
const MAX_REDACTION_MARKS: usize = 2_000;
const MAX_CUSTOM_PATTERN_BYTES: usize = 256;
const MAX_METADATA_VALUE_BYTES: usize = 2_048;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RedactionBounds {
    /// Points from the bottom-left of the visible, intrinsically rotated page.
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RedactionMark {
    pub page_index: u32,
    pub bounds: RedactionBounds,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyRedactionsResult {
    pub output_path: String,
    pub page_count: u32,
    pub redacted_page_count: u32,
    pub redaction_count: u32,
    pub rasterized_page_count: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RedactionSearchKind {
    ExactText,
    Email,
    PhoneLike,
    CustomRegex,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RedactionSearchHit {
    pub page_index: u32,
    pub text: String,
    pub bounds: RedactionBounds,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct MetadataUpdates {
    pub title: Option<String>,
    pub author: Option<String>,
    pub subject: Option<String>,
    pub creator: Option<String>,
    pub producer: Option<String>,
    pub creation_date: Option<String>,
    pub modification_date: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MetadataWriteResult {
    pub output_path: String,
    pub scrubbed: bool,
    pub removed_object_count: u32,
}

#[derive(Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PasswordProtectionOptions {
    pub user_password: Option<String>,
    pub owner_password: Option<String>,
    pub allow_printing: bool,
    pub allow_copying: bool,
    pub allow_modification: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SecurityOperationResult {
    pub output_path: String,
    pub supported: bool,
}

#[tauri::command]
pub fn apply_redactions(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    marks: Vec<RedactionMark>,
    output_path: String,
) -> AppResult<ApplyRedactionsResult> {
    let output_paths = [PathBuf::from(&output_path)];
    let guard = guard_outputs(Some(&state), &output_paths, &[])?;
    let handle = get_open_document(&state, &doc_id)?;
    let engine = &state.engine;
    apply_redactions_for_handle(engine, &handle, &marks, &output_path, guard.output(0))
}

pub(crate) fn apply_redactions_for_handle(
    engine: &crate::pdf_engine::PdfEngine,
    handle: &crate::pdf_engine::DocumentHandle,
    marks: &[RedactionMark],
    output_path: &str,
    destination: &Path,
) -> AppResult<ApplyRedactionsResult> {
    let source_path = Path::new(&handle.path);
    check_copy_destination(source_path, destination)?;
    validate_redaction_marks(marks)?;
    let pending = PendingOutput::capture(destination)?;

    let page_count = engine.get_page_count(handle)?;
    validate_redaction_pages(page_count, marks)?;

    let mut document = load_open_unencrypted_pdf_for_write(handle)?;
    prepare_redaction_document(&mut document)?;
    let pages = document.get_pages();
    if pages.len() != page_count as usize {
        return Err(AppError::PdfEngine(
            "The PDF page tree does not match the open document".into(),
        ));
    }

    let marks_by_page = marks_by_page(marks);
    // A rasterized page loses its entire annotation array. Check the saved
    // PDF before replacing any page, including marks hidden by local edits.
    let mut marked_pages = Vec::with_capacity(marks_by_page.len());
    for (&page_number, &page_id) in &pages {
        let page_index = page_number - 1;
        let embedded = embedded_redactions(&document, page_id)
            .map_err(|_| uncovered_redaction(page_number))?;
        let Some(page_marks) = marks_by_page.get(&page_index) else {
            if !embedded.is_empty() {
                return Err(uncovered_redaction(page_number));
            }
            continue;
        };
        let geometry = handle
            .with_document(move |document| PageGeometry::for_page_index(document, page_index))?;
        validate_redaction_geometry(geometry, page_marks)?;
        for annotation in embedded {
            let rect = embedded_redaction_rect(&document, annotation)
                .and_then(|rect| geometry.display_rect(rect))
                .ok_or_else(|| uncovered_redaction(page_number))?;
            if !page_marks
                .iter()
                .any(|mark| covers_redaction(&mark.bounds, rect))
            {
                return Err(uncovered_redaction(page_number));
            }
        }
        marked_pages.push((page_index, page_id, geometry, page_marks));
    }
    let replaced_payloads =
        prepare_redaction_page_resources(&mut document, &pages, &marks_by_page)?;
    for (page_index, page_id, geometry, page_marks) in marked_pages {
        let rendered = engine.render_page(handle, page_index, REDACTION_RENDER_DPI)?;
        let mut image = decode_rendered_png(rendered)?;
        burn_redaction_rects(&mut image, geometry.width, geometry.height, page_marks);
        replace_page_with_image(&mut document, page_id, geometry.image_matrix, image)?;
    }

    scrub_document_metadata_objects(&mut document);
    let reachable = validate_redaction_object_graph(&document)?;
    if !replaced_payloads.is_disjoint(&reachable) {
        return Err(AppError::InvalidInput(
            "Applying redactions is unsupported when original page content or artwork is shared with another retained page or object".into(),
        ));
    }
    document.objects.retain(|id, _| reachable.contains(id));
    document.compress();
    pending.write(|staging| {
        document.save(staging).map_err(|e| {
            AppError::FileSystem(format!(
                "Failed to save redacted document to '{}': {e:?}",
                output_path,
            ))
        })?;
        ensure_redaction_source_unchanged(source_path, handle.content_id)?;
        check_copy_destination(source_path, destination)
    })?;

    Ok(ApplyRedactionsResult {
        output_path: output_path.to_string(),
        page_count,
        redacted_page_count: marks_by_page.len() as u32,
        redaction_count: marks.len() as u32,
        rasterized_page_count: marks_by_page.len() as u32,
    })
}

fn prepare_redaction_document(document: &mut LopdfDocument) -> AppResult<()> {
    let catalog = document
        .catalog_mut()
        .map_err(|error| map_lopdf_error("Failed to inspect redaction source", error))?;
    // Both trees can retain page text or field values after page content has been replaced.
    // Reject the whole file rather than dropping unrelated fields or accessibility data.
    if catalog.has(b"AcroForm") || catalog.has(b"StructTreeRoot") {
        return Err(AppError::InvalidInput(
            "Applying redactions to PDFs with interactive forms or accessibility tags is unsupported".into(),
        ));
    }

    // Bookmark titles can repeat marked content. Pruning before saving removes
    // the detached outline without removing named destinations used elsewhere.
    catalog.remove(b"Outlines");
    if catalog.get(b"PageMode").and_then(LopdfObject::as_name).ok() == Some(b"UseOutlines") {
        catalog.remove(b"PageMode");
    }
    validate_redaction_object_graph(document).map(|_| ())
}

fn validate_redaction_object_graph(document: &LopdfDocument) -> AppResult<HashSet<LopdfObjectId>> {
    // Associated files can appear anywhere in the reachable PDF graph, including
    // name trees, page or annotation dictionaries, and stream dictionaries.
    let roots = document.trailer.iter().map(|(_, value)| value);
    visit_pdf_objects(document, roots, |object| {
        let dictionary = match object {
            LopdfObject::Dictionary(dictionary) => dictionary,
            LopdfObject::Stream(stream) => {
                // A stream can refer to an external file via /F.
                if stream.dict.has(b"F") {
                    return Err(attachment_redaction_error());
                }
                &stream.dict
            }
            _ => return Ok(()),
        };
        let value = |key: &[u8]| dictionary.get_deref(key, document).ok();
        let name = |key: &[u8]| value(key).and_then(|object| object.as_name().ok());
        let nested = |key: &[u8]| value(key).and_then(|object| object.as_dict().ok());
        // Resource dictionaries can use the same names for fonts and artwork.
        // Recognize the standard array and dictionary shapes as well as object types.
        let contains_file_tree = [b"EmbeddedFiles".as_slice(), b"AlternatePresentations"]
            .into_iter()
            .any(|key| nested(key).is_some_and(|tree| tree.has(b"Names") || tree.has(b"Kids")));
        let contains_associated_files = [b"AF".as_slice(), b"MCAF"]
            .into_iter()
            .any(|key| matches!(value(key), Some(LopdfObject::Array(_))));
        let contains_file_streams = [b"EF".as_slice(), b"RF"].into_iter().any(|key| {
            nested(key).is_some_and(|entries| {
                [b"F".as_slice(), b"UF", b"DOS", b"Mac", b"Unix"]
                    .into_iter()
                    .any(|platform| entries.has(platform))
            })
        });
        if contains_file_tree
            || contains_associated_files
            || contains_file_streams
            || matches!(name(b"Type"), Some(b"EmbeddedFile" | b"Filespec"))
            || matches!(name(b"Subtype"), Some(b"FileAttachment" | b"RichMedia"))
            || name(b"S") == Some(b"GoToE")
        {
            return Err(attachment_redaction_error());
        }
        // A nonstandard link must not retain an outline item after detaching the tree.
        if name(b"Type") == Some(b"Outlines")
            || (matches!(value(b"Title"), Some(LopdfObject::String(_, _)))
                && dictionary.has(b"Parent"))
        {
            return Err(AppError::InvalidInput(
                "Applying redactions is unsupported when outline entries have other references"
                    .into(),
            ));
        }
        Ok(())
    })
}

fn visit_pdf_objects<'a>(
    document: &'a LopdfDocument,
    roots: impl IntoIterator<Item = &'a LopdfObject>,
    mut inspect: impl FnMut(&'a LopdfObject) -> AppResult<()>,
) -> AppResult<HashSet<LopdfObjectId>> {
    let mut pending: Vec<_> = roots.into_iter().collect();
    let mut visited = HashSet::new();
    while let Some(object) = pending.pop() {
        inspect(object)?;
        match object {
            LopdfObject::Reference(id) => {
                if visited.insert(*id) {
                    if let Some(target) = document.objects.get(id) {
                        pending.push(target);
                    }
                }
            }
            LopdfObject::Array(values) => pending.extend(values),
            LopdfObject::Dictionary(dictionary) => {
                pending.extend(dictionary.iter().map(|(_, value)| value));
            }
            LopdfObject::Stream(stream) => {
                pending.extend(stream.dict.iter().map(|(_, value)| value));
            }
            _ => {}
        }
    }
    Ok(visited)
}

fn prepare_redaction_page_resources(
    document: &mut LopdfDocument,
    pages: &BTreeMap<u32, LopdfObjectId>,
    marks: &BTreeMap<u32, Vec<&RedactionMark>>,
) -> AppResult<HashSet<LopdfObjectId>> {
    let mut marked_content = HashSet::new();
    let mut marked_resource_owners = HashSet::new();
    let mut marked_resources = Vec::new();
    let mut inherited_by_unmarked_page = Vec::new();
    for (&page_number, &page_id) in pages {
        let marked = marks.contains_key(&(page_number - 1));
        let resources = effective_page_resources(document, page_id)?;
        if marked {
            marked_content.extend(document.get_page_contents(page_id));
            let page = document
                .get_dictionary(page_id)
                .map_err(|error| map_lopdf_error("Failed to inspect redacted page", error))?;
            if let Ok(thumbnail) = page.get(b"Thumb").and_then(LopdfObject::as_reference) {
                marked_content.insert(thumbnail);
            }
            if let Ok(annotations) = page
                .get_deref(b"Annots", document)
                .and_then(LopdfObject::as_array)
            {
                for annotation in annotations {
                    let (id, value) = document.dereference(annotation).map_err(|error| {
                        map_lopdf_error("Failed to inspect redacted page annotations", error)
                    })?;
                    marked_content.extend(id);
                    if let Ok(appearance) =
                        value.as_dict().and_then(|dictionary| dictionary.get(b"AP"))
                    {
                        marked_resources.push(appearance);
                    }
                }
            }
            if let Some((owner, value)) = resources {
                if marked_resource_owners.insert(owner) {
                    marked_resources.push(value);
                }
            }
        } else if let Some((owner, _)) = resources {
            if owner != page_id {
                inherited_by_unmarked_page.push((page_id, owner));
            }
        }
    }
    let mut glyph_programs = Vec::new();
    let mut shading_functions = Vec::new();
    let resource_ids = visit_pdf_objects(document, marked_resources, |object| {
        let dictionary = match object {
            LopdfObject::Dictionary(dictionary) => dictionary,
            LopdfObject::Stream(stream) => &stream.dict,
            _ => return Ok(()),
        };
        // A shading can contain its sample data in a separate function stream.
        // Collect those references even when the shading dictionary is inline.
        if is_shading(dictionary, document) {
            shading_functions.extend(dictionary.get(b"Function").ok());
        }
        // Type 3 glyphs are drawn with PDF content operators. Their streams
        // usually have no subtype, unlike other artwork found in resources.
        if dictionary
            .get_deref(b"Subtype", document)
            .and_then(LopdfObject::as_name)
            .ok()
            == Some(b"Type3")
        {
            glyph_programs.extend(dictionary.get(b"CharProcs").ok());
        }
        Ok(())
    })?;
    marked_content.extend(visit_pdf_objects(document, shading_functions, |_| Ok(()))?);
    let glyph_ids = visit_pdf_objects(document, glyph_programs, |_| Ok(()))?;
    marked_content.extend(
        glyph_ids
            .into_iter()
            .filter(|id| matches!(document.objects.get(id), Some(LopdfObject::Stream(_)))),
    );
    for id in resource_ids {
        let is_artwork = match document.objects.get(&id) {
            Some(LopdfObject::Dictionary(dictionary)) => is_shading(dictionary, document),
            Some(LopdfObject::Stream(stream)) => {
                let subtype = stream
                    .dict
                    .get_deref(b"Subtype", document)
                    .and_then(LopdfObject::as_name)
                    .ok();
                matches!(subtype, Some(b"Image" | b"Form" | b"PS"))
                    || stream.dict.has(b"PatternType")
                    || is_shading(&stream.dict, document)
            }
            _ => false,
        };
        if is_artwork {
            marked_content.insert(id);
        }
    }

    // Keep resources on unmarked leaves, then remove the tree's inherited
    // references so a resource used only by a replaced page can be discarded.
    let mut materialized = BTreeMap::new();
    for (page_id, owner) in inherited_by_unmarked_page {
        let copied = match materialized.entry(owner) {
            std::collections::btree_map::Entry::Occupied(entry) => entry.into_mut(),
            std::collections::btree_map::Entry::Vacant(entry) => {
                let resources = document
                    .get_dictionary(owner)
                    .and_then(|dictionary| dictionary.get(b"Resources"))
                    .map_err(|error| {
                        map_lopdf_error("Failed to retain inherited page resources", error)
                    })?
                    .clone();
                let reference = match resources {
                    LopdfObject::Reference(id) => id,
                    other => document.add_object(other),
                };
                entry.insert(LopdfObject::Reference(reference))
            }
        };
        document
            .get_dictionary_mut(page_id)
            .map_err(|error| map_lopdf_error("Failed to retain unmarked page resources", error))?
            .set("Resources", copied.clone());
    }
    for object in document.objects.values_mut() {
        if let LopdfObject::Dictionary(dictionary) = object {
            if dictionary.get(b"Type").and_then(LopdfObject::as_name).ok() == Some(b"Pages") {
                dictionary.remove(b"Resources");
            }
        }
    }
    Ok(marked_content)
}

fn is_shading(dictionary: &Dictionary, document: &LopdfDocument) -> bool {
    matches!(
        dictionary
            .get_deref(b"ShadingType", document)
            .and_then(LopdfObject::as_i64),
        Ok(1..=7)
    )
}

fn effective_page_resources(
    document: &LopdfDocument,
    page_id: LopdfObjectId,
) -> AppResult<Option<(LopdfObjectId, &LopdfObject)>> {
    let mut current = page_id;
    let mut visited = HashSet::new();
    loop {
        if !visited.insert(current) {
            return Err(AppError::PdfEngine("Cycle in redaction page tree".into()));
        }
        let dictionary = document.get_dictionary(current).map_err(|error| {
            map_lopdf_error("Failed to inspect inherited page resources", error)
        })?;
        if let Ok(resources) = dictionary.get(b"Resources") {
            let (_, resolved) = document
                .dereference(resources)
                .map_err(|error| map_lopdf_error("Failed to resolve page resources", error))?;
            if !matches!(resolved, LopdfObject::Null) {
                return Ok(Some((current, resources)));
            }
        }
        match dictionary
            .get(b"Parent")
            .and_then(LopdfObject::as_reference)
        {
            Ok(parent) => current = parent,
            Err(_) => return Ok(None),
        }
    }
}

fn attachment_redaction_error() -> AppError {
    AppError::InvalidInput(
        "Applying redactions to PDFs with attachments, associated files, or alternate presentations is unsupported".into(),
    )
}

#[tauri::command]
pub fn search_redaction_targets(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    kind: RedactionSearchKind,
    pattern: String,
    case_sensitive: bool,
) -> AppResult<Vec<RedactionSearchHit>> {
    validate_redaction_search_pattern(&kind, &pattern)?;
    let handle = get_open_document(&state, &doc_id)?;
    let mut hits = Vec::new();

    if matches!(kind, RedactionSearchKind::ExactText) {
        for result in text::search_text(&handle, &pattern, case_sensitive)? {
            hits.extend(result.bounds.into_iter().map(|bounds| RedactionSearchHit {
                page_index: result.page_index,
                text: result.text.clone(),
                bounds: text_bounds_to_redaction_bounds(bounds),
            }));
        }
        return Ok(hits);
    }

    let regex = redaction_regex(kind, &pattern, case_sensitive)?;
    let page_count = handle.page_count()?;
    for page_index in 0..page_count {
        let (geometry, spans) = text::extract_raw_text_layer(&handle, page_index)?;
        let page_text: String = spans.iter().map(|(character, _)| *character).collect();
        for match_result in regex.find_iter(&page_text) {
            if let Some(bounds) =
                bounds_for_byte_range(&page_text, &spans, match_result.start(), match_result.end())
                    .and_then(|bounds| bounds.into_display(&geometry))
            {
                hits.push(RedactionSearchHit {
                    page_index,
                    text: match_result.as_str().to_string(),
                    bounds: text_bounds_to_redaction_bounds(bounds),
                });
            }
        }
    }
    Ok(hits)
}

#[tauri::command]
pub fn inspect_document_metadata(
    state: tauri::State<'_, AppState>,
    doc_id: String,
) -> AppResult<metadata::DocumentMetadata> {
    let handle = get_open_document(&state, &doc_id)?;
    let mut result = metadata::get_metadata(&handle)?;
    if !result.is_encrypted {
        if handle.standard_modification_date.get().is_none() {
            // Explicit inspection may precede form loading. Keep PDFium's metadata
            // if the revision changed or the secondary reader cannot parse it.
            let _ = load_open_pdf(&handle);
        }
        if let Some(Some(date)) = handle.standard_modification_date.get() {
            result.modification_date = Some(date.clone());
        }
    }
    Ok(result)
}

#[tauri::command]
pub fn update_document_metadata(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    updates: MetadataUpdates,
    output_path: String,
) -> AppResult<MetadataWriteResult> {
    validate_metadata_updates(&updates)?;
    let output_paths = [PathBuf::from(&output_path)];
    let guard = guard_outputs(Some(&state), &output_paths, &[])?;
    let handle = get_open_document(&state, &doc_id)?;
    let source = Path::new(&handle.path);
    let destination = guard.output(0);
    let pending = PendingOutput::capture(destination)?;
    let mut document = load_open_unencrypted_pdf_for_write(&handle)?;
    write_info_dictionary(&mut document, &updates)?;
    document.compress();
    write_protected_copy(&mut document, &output_path, source, pending)?;

    Ok(MetadataWriteResult {
        output_path,
        scrubbed: false,
        removed_object_count: 0,
    })
}

#[tauri::command]
pub fn scrub_document_metadata(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    output_path: String,
) -> AppResult<MetadataWriteResult> {
    let output_paths = [PathBuf::from(&output_path)];
    let guard = guard_outputs(Some(&state), &output_paths, &[])?;
    let handle = get_open_document(&state, &doc_id)?;
    let source = Path::new(&handle.path);
    let destination = guard.output(0);
    let pending = PendingOutput::capture(destination)?;
    let mut document = load_open_unencrypted_pdf_for_write(&handle)?;
    scrub_document_metadata_objects(&mut document);
    let removed = document.prune_objects().len();
    document.compress();
    write_protected_copy(&mut document, &output_path, source, pending)?;

    Ok(MetadataWriteResult {
        output_path,
        scrubbed: true,
        removed_object_count: removed as u32,
    })
}

fn write_protected_copy(
    document: &mut LopdfDocument,
    output_path: &str,
    source: &Path,
    pending: PendingOutput<'_>,
) -> AppResult<()> {
    let destination = pending.path();
    pending.write(|staging| {
        document.save(staging).map_err(|e| {
            AppError::FileSystem(format!("Failed to save PDF to '{output_path}': {e:?}"))
        })?;
        check_copy_destination(source, destination)
    })
}

fn check_copy_destination(source: &Path, destination: &Path) -> AppResult<()> {
    if same_file(source, destination)? {
        return Err(AppError::InvalidInput(
            "The destination points to the source PDF; choose a different output".into(),
        ));
    }
    Ok(())
}

#[tauri::command(async)]
pub fn password_protect_pdf(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    options: PasswordProtectionOptions,
    output_path: String,
) -> AppResult<SecurityOperationResult> {
    passwords::write_copy(
        &state,
        &doc_id,
        passwords::Action::Protect(&options),
        output_path,
    )
}

#[tauri::command(async)]
pub fn remove_pdf_password(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    owner_password: Option<String>,
    output_path: String,
) -> AppResult<SecurityOperationResult> {
    passwords::write_copy(
        &state,
        &doc_id,
        passwords::Action::Remove(owner_password.as_deref()),
        output_path,
    )
}

#[tauri::command(async)]
pub fn change_pdf_password(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    current_owner_password: Option<String>,
    options: PasswordProtectionOptions,
    output_path: String,
) -> AppResult<SecurityOperationResult> {
    passwords::write_copy(
        &state,
        &doc_id,
        passwords::Action::Change(current_owner_password.as_deref(), &options),
        output_path,
    )
}

fn validate_redaction_marks(marks: &[RedactionMark]) -> AppResult<()> {
    if marks.is_empty() {
        return Err(AppError::InvalidInput(
            "At least one redaction mark is required".to_string(),
        ));
    }
    if marks.len() > MAX_REDACTION_MARKS {
        return Err(AppError::InvalidInput(format!(
            "Redaction export cannot contain more than {} marks",
            MAX_REDACTION_MARKS
        )));
    }
    for mark in marks {
        validate_bounds(&mark.bounds)?;
    }
    Ok(())
}

fn validate_redaction_pages(page_count: u32, marks: &[RedactionMark]) -> AppResult<()> {
    for mark in marks {
        if mark.page_index >= page_count {
            return Err(AppError::InvalidInput(format!(
                "Redaction page index {} is out of range (document has {} pages)",
                mark.page_index, page_count
            )));
        }
    }
    Ok(())
}

fn validate_bounds(bounds: &RedactionBounds) -> AppResult<()> {
    for (field, value) in [
        ("x", bounds.x),
        ("y", bounds.y),
        ("width", bounds.width),
        ("height", bounds.height),
    ] {
        if !value.is_finite() {
            return Err(AppError::InvalidInput(format!(
                "Redaction bound '{}' must be finite",
                field
            )));
        }
    }
    if bounds.width <= 0.0 || bounds.height <= 0.0 {
        return Err(AppError::InvalidInput(
            "Redaction bounds must have positive width and height".to_string(),
        ));
    }
    Ok(())
}

fn uncovered_redaction(page: u32) -> AppError {
    AppError::InvalidInput(format!(
        "Cannot verify coverage of every embedded redaction on page {page}. Cover each saved mark completely before applying redactions."
    ))
}

fn embedded_redaction_rect(document: &LopdfDocument, annotation: &Dictionary) -> Option<PdfRect> {
    let coordinate = |value: &LopdfObject| {
        let number = document.dereference(value).ok()?.1.as_float().ok()?;
        number.is_finite().then_some(number)
    };
    let rect = annotation
        .get_deref(b"Rect", document)
        .ok()?
        .as_array()
        .ok()?;
    let [x0, y0, x1, y1] = rect.as_slice() else {
        return None;
    };
    let (left, bottom, right, top) = (
        coordinate(x0)?,
        coordinate(y0)?,
        coordinate(x1)?,
        coordinate(y1)?,
    );
    if right <= left || top <= bottom {
        return None;
    }
    // A text redaction may specify multiple quadrilaterals. Only rely on
    // its bounding rectangle when it actually contains all of them.
    if annotation.has(b"QuadPoints") {
        let points = annotation
            .get_deref(b"QuadPoints", document)
            .ok()?
            .as_array()
            .ok()?;
        if points.is_empty() || !points.len().is_multiple_of(8) {
            return None;
        }
        for pair in points.chunks_exact(2) {
            if !(left..=right).contains(&coordinate(&pair[0])?)
                || !(bottom..=top).contains(&coordinate(&pair[1])?)
            {
                return None;
            }
        }
    }
    Some(PdfRect::new_from_values(bottom, left, top, right))
}

fn covers_redaction(bounds: &RedactionBounds, rect: PdfRect) -> bool {
    // Allow roundoff from saving and projecting PDF coordinates. This is
    // well inside the one-pixel fringe burned at 180 DPI (0.4 points).
    const ROUNDING: f64 = 0.01;
    let (x, y) = (f64::from(bounds.x), f64::from(bounds.y));
    x <= f64::from(rect.left().value) + ROUNDING
        && y <= f64::from(rect.bottom().value) + ROUNDING
        && x + f64::from(bounds.width) >= f64::from(rect.right().value) - ROUNDING
        && y + f64::from(bounds.height) >= f64::from(rect.top().value) - ROUNDING
}

fn validate_redaction_geometry(geometry: PageGeometry, marks: &[&RedactionMark]) -> AppResult<()> {
    for mark in marks {
        let right = f64::from(mark.bounds.x) + f64::from(mark.bounds.width);
        let top = f64::from(mark.bounds.y) + f64::from(mark.bounds.height);
        let overlaps_page = right > 0.0
            && top > 0.0
            && mark.bounds.x < geometry.width
            && mark.bounds.y < geometry.height;
        if !overlaps_page {
            return Err(AppError::InvalidInput(format!(
                "Redaction bounds must overlap page {} ({:.2} x {:.2} points)",
                mark.page_index + 1,
                geometry.width,
                geometry.height,
            )));
        }
    }
    Ok(())
}

fn validate_redaction_search_pattern(kind: &RedactionSearchKind, pattern: &str) -> AppResult<()> {
    if matches!(
        kind,
        RedactionSearchKind::Email | RedactionSearchKind::PhoneLike
    ) {
        return Ok(());
    }
    if pattern.trim().is_empty() {
        return Err(AppError::InvalidInput(
            "Redaction search pattern must not be empty".to_string(),
        ));
    }
    if pattern.len() > MAX_CUSTOM_PATTERN_BYTES {
        return Err(AppError::InvalidInput(format!(
            "Redaction search pattern cannot exceed {} bytes",
            MAX_CUSTOM_PATTERN_BYTES
        )));
    }
    Ok(())
}

fn redaction_regex(
    kind: RedactionSearchKind,
    pattern: &str,
    case_sensitive: bool,
) -> AppResult<Regex> {
    let source = match kind {
        RedactionSearchKind::Email => r"\b[A-Z0-9._%+-]+@[A-Z0-9.-]+\.[A-Z]{2,}\b".to_string(),
        RedactionSearchKind::PhoneLike => r"(?x)\b(?:\+?\d[\d\s().-]{6,}\d)\b".to_string(),
        RedactionSearchKind::CustomRegex => pattern.to_string(),
        RedactionSearchKind::ExactText => regex::escape(pattern),
    };
    RegexBuilder::new(&source)
        .case_insensitive(!case_sensitive || matches!(kind, RedactionSearchKind::Email))
        .size_limit(256 * 1024)
        .build()
        .map_err(|e| AppError::InvalidInput(format!("Invalid redaction regex: {e}")))
}

fn bounds_for_byte_range(
    page_text: &str,
    spans: &[(char, text::TextBounds)],
    start_byte: usize,
    end_byte: usize,
) -> Option<text::TextBounds> {
    if start_byte >= end_byte || end_byte > page_text.len() {
        return None;
    }
    let start = page_text[..start_byte].chars().count();
    let end = page_text[..end_byte].chars().count();
    bounds_for_span_range(spans, start, end)
}

fn bounds_for_span_range(
    spans: &[(char, text::TextBounds)],
    start: usize,
    end: usize,
) -> Option<text::TextBounds> {
    let slice = spans.get(start..end)?;
    let (_, first) = slice.first()?;
    let mut min_x = first.x;
    let mut min_y = first.y;
    let mut max_x = first.x + first.width;
    let mut max_y = first.y + first.height;
    for (_, bounds) in slice.iter().skip(1) {
        min_x = min_x.min(bounds.x);
        min_y = min_y.min(bounds.y);
        max_x = max_x.max(bounds.x + bounds.width);
        max_y = max_y.max(bounds.y + bounds.height);
    }
    Some(text::TextBounds {
        x: min_x,
        y: min_y,
        width: (max_x - min_x).max(0.0),
        height: (max_y - min_y).max(0.0),
    })
}

fn text_bounds_to_redaction_bounds(bounds: text::TextBounds) -> RedactionBounds {
    RedactionBounds {
        x: bounds.x,
        y: bounds.y,
        width: bounds.width,
        height: bounds.height,
    }
}

fn marks_by_page(marks: &[RedactionMark]) -> BTreeMap<u32, Vec<&RedactionMark>> {
    let mut by_page = BTreeMap::<u32, Vec<&RedactionMark>>::new();
    for mark in marks {
        by_page.entry(mark.page_index).or_default().push(mark);
    }
    by_page
}

fn decode_rendered_png(rendered: Vec<u8>) -> AppResult<DynamicImage> {
    let base64_str = String::from_utf8(rendered)
        .map_err(|_| AppError::PdfEngine("Rendered page is not valid UTF-8 base64".to_string()))?;
    let png_bytes = decode_standard(&base64_str)
        .map_err(|e| AppError::PdfEngine(format!("Failed to decode rendered PNG: {e}")))?;
    image::load_from_memory_with_format(&png_bytes, ImageFormat::Png)
        .map_err(|e| AppError::PdfEngine(format!("Failed to decode rendered PNG image: {e}")))
}

fn burn_redaction_rects(
    image: &mut DynamicImage,
    page_width: f32,
    page_height: f32,
    marks: &[&RedactionMark],
) {
    let width = image.width();
    let height = image.height();
    let page_width = f64::from(page_width);
    let page_height = f64::from(page_height);
    let x_scale = f64::from(width) / page_width;
    let y_scale = f64::from(height) / page_height;
    for mark in marks {
        let left = f64::from(mark.bounds.x);
        let right = left + f64::from(mark.bounds.width);
        let bottom = f64::from(mark.bounds.y);
        let top = bottom + f64::from(mark.bounds.height);

        // Cover rounding and the antialias fringe surrounding tight search glyph bounds.
        let x0 = ((left * x_scale).floor() - 1.0).clamp(0.0, f64::from(width)) as u32;
        let x1 = ((right * x_scale).ceil() + 1.0).clamp(0.0, f64::from(width)) as u32;
        let y0 =
            (((page_height - top) * y_scale).floor() - 1.0).clamp(0.0, f64::from(height)) as u32;
        let y1 =
            (((page_height - bottom) * y_scale).ceil() + 1.0).clamp(0.0, f64::from(height)) as u32;
        for y in y0..y1 {
            for x in x0..x1 {
                image.put_pixel(x, y, Rgba([0, 0, 0, 255]));
            }
        }
    }
}

fn replace_page_with_image(
    document: &mut LopdfDocument,
    page_id: LopdfObjectId,
    image_matrix: PdfMatrix,
    image: DynamicImage,
) -> AppResult<()> {
    let (width, height, rgb) = image_to_pdf_rgb(image);
    let mut image_stream = Stream::new(
        dictionary! {
            "Type" => "XObject",
            "Subtype" => "Image",
            "Width" => width as i64,
            "Height" => height as i64,
            "ColorSpace" => "DeviceRGB",
            "BitsPerComponent" => 8,
        },
        rgb,
    );
    image_stream
        .compress()
        .map_err(|e| map_lopdf_error("Failed to compress redacted page image", e))?;
    let image_id = document.add_object(image_stream);
    let content = redacted_image_content(image_matrix);
    let content_id = document.add_object(Stream::new(Dictionary::new(), content.into_bytes()));

    let page_dictionary = document
        .get_object_mut(page_id)
        .and_then(LopdfObject::as_dict_mut)
        .map_err(|e| map_lopdf_error("Failed to update redacted page", e))?;
    page_dictionary.set("Contents", LopdfObject::Reference(content_id));
    page_dictionary.set(
        "Resources",
        LopdfObject::Dictionary(dictionary! {
            "XObject" => dictionary! {
                "ImRedacted900PDF" => LopdfObject::Reference(image_id),
            },
            "ProcSet" => vec![
                LopdfObject::Name(b"PDF".to_vec()),
                LopdfObject::Name(b"ImageC".to_vec()),
            ],
        }),
    );
    page_dictionary.remove(b"Annots");
    page_dictionary.remove(b"Thumb");
    page_dictionary.remove(b"AA");
    page_dictionary.remove(b"Metadata");
    page_dictionary.remove(b"PieceInfo");
    page_dictionary.remove(b"LastModified");
    Ok(())
}

fn redacted_image_content(matrix: PdfMatrix) -> String {
    let operands = [
        matrix.a(),
        matrix.b(),
        matrix.c(),
        matrix.d(),
        matrix.e(),
        matrix.f(),
    ]
    .map(|value| fmt(f64::from(value)))
    .join(" ");
    format!("q\n{operands} cm\n/ImRedacted900PDF Do\nQ\n")
}

fn image_to_pdf_rgb(image: DynamicImage) -> (u32, u32, Vec<u8>) {
    let rgb = image.to_rgb8();
    let (width, height) = rgb.dimensions();
    (width, height, rgb.into_raw())
}

fn ensure_redaction_source_unchanged(path: &Path, expected: uuid::Uuid) -> AppResult<()> {
    if document_id_from_file(path).ok() != Some(expected) {
        return Err(AppError::FileSystem(
            "The original PDF changed on disk; reopen it and review the marks before applying redactions".into(),
        ));
    }
    Ok(())
}

fn validate_metadata_updates(updates: &MetadataUpdates) -> AppResult<()> {
    for (label, value) in [
        ("title", updates.title.as_deref()),
        ("author", updates.author.as_deref()),
        ("subject", updates.subject.as_deref()),
        ("creator", updates.creator.as_deref()),
        ("producer", updates.producer.as_deref()),
        ("creation date", updates.creation_date.as_deref()),
        ("modification date", updates.modification_date.as_deref()),
    ] {
        if let Some(value) = value {
            if value.len() > MAX_METADATA_VALUE_BYTES {
                return Err(AppError::InvalidInput(format!(
                    "Metadata {} cannot exceed {} bytes",
                    label, MAX_METADATA_VALUE_BYTES
                )));
            }
            if let Some(character) = value.chars().find(|character| {
                character.is_control() && !matches!(character, '\t' | '\r' | '\n')
            }) {
                return Err(AppError::InvalidInput(format!(
                    "Metadata {label} contains unsupported control character U+{:04X}. Remove it and try again.",
                    u32::from(character)
                )));
            }
        }
    }
    Ok(())
}

fn write_info_dictionary(document: &mut LopdfDocument, updates: &MetadataUpdates) -> AppResult<()> {
    let mut info = match document.trailer.get(b"Info") {
        Ok(LopdfObject::Reference(id)) => document
            .get_object(*id)
            .ok()
            .and_then(|object| object.as_dict().ok())
            .cloned()
            .unwrap_or_default(),
        Ok(LopdfObject::Dictionary(dictionary)) => dictionary.clone(),
        _ => Dictionary::new(),
    };

    set_metadata_string(&mut info, "Title", updates.title.as_deref());
    set_metadata_string(&mut info, "Author", updates.author.as_deref());
    set_metadata_string(&mut info, "Subject", updates.subject.as_deref());
    set_metadata_string(&mut info, "Creator", updates.creator.as_deref());
    set_metadata_string(&mut info, "Producer", updates.producer.as_deref());
    set_metadata_string(&mut info, "CreationDate", updates.creation_date.as_deref());
    set_metadata_string(&mut info, "ModDate", updates.modification_date.as_deref());

    let info_id = match document.trailer.get(b"Info") {
        Ok(LopdfObject::Reference(id)) => *id,
        _ => document.new_object_id(),
    };
    document
        .objects
        .insert(info_id, LopdfObject::Dictionary(info));
    document
        .trailer
        .set("Info", LopdfObject::Reference(info_id));
    Ok(())
}

fn set_metadata_string(dictionary: &mut Dictionary, key: &str, value: Option<&str>) {
    match value {
        Some(value) if !value.trim().is_empty() => {
            let encoded = if value
                .bytes()
                .any(|byte| matches!(byte, b'\t' | b'\r' | b'\n'))
            {
                // lopdf's ASCII fast path does not encode these as PDF text.
                let mut bytes = Vec::new();
                encode_utf16_be(value, &mut bytes);
                LopdfObject::String(bytes, StringFormat::Hexadecimal)
            } else {
                text_string(value)
            };
            dictionary.set(key, encoded);
        }
        Some(_) => {
            dictionary.remove(key.as_bytes());
        }
        None => {}
    }
}

fn scrub_document_metadata_objects(document: &mut LopdfDocument) {
    document.trailer.remove(b"Info");
    if let Ok(catalog) = document.catalog_mut() {
        catalog.remove(b"Metadata");
        catalog.remove(b"PieceInfo");
        catalog.remove(b"OutputIntents");
        catalog.remove(b"MarkInfo");
        catalog.remove(b"Perms");
        catalog.remove(b"SpiderInfo");
        catalog.remove(b"ViewerPreferences");
        catalog.remove(b"AF");
        scrub_embedded_files(catalog);
    }

    for object in document.objects.values_mut() {
        if let LopdfObject::Dictionary(dictionary) = object {
            dictionary.remove(b"Metadata");
            dictionary.remove(b"PieceInfo");
            dictionary.remove(b"LastModified");
            dictionary.remove(b"AA");
        }
        if let LopdfObject::Stream(stream) = object {
            stream.dict.remove(b"Metadata");
            stream.dict.remove(b"PieceInfo");
            stream.dict.remove(b"LastModified");
        }
    }
}

fn scrub_embedded_files(catalog: &mut Dictionary) {
    let Ok(names) = catalog.get_mut(b"Names") else {
        return;
    };
    if let LopdfObject::Dictionary(dictionary) = names {
        dictionary.remove(b"EmbeddedFiles");
        if dictionary.is_empty() {
            catalog.remove(b"Names");
        }
    }
}

fn map_lopdf_error(context: &str, error: lopdf::Error) -> AppError {
    AppError::PdfEngine(format!("{context}: {:?}", error))
}

fn fmt(value: f64) -> String {
    let rounded = (value * 1000.0).round() / 1000.0;
    if rounded.fract().abs() < f64::EPSILON {
        format!("{rounded:.0}")
    } else {
        format!("{rounded:.3}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::GenericImageView;

    #[test]
    fn metadata_update_encodes_pdf_text_and_preserves_omitted_values() {
        let mut document = LopdfDocument::with_version("1.7");
        let info_id = document.add_object(dictionary! {
            "Author" => LopdfObject::string_literal(b"caf\xe9".to_vec()),
            "Subject" => LopdfObject::string_literal("previous subject"),
        });
        document.trailer.set("Info", info_id);
        write_info_dictionary(
            &mut document,
            &MetadataUpdates {
                title: Some("Åsa 東京 📄".into()),
                subject: Some(" ".into()),
                ..Default::default()
            },
        )
        .unwrap();

        let info = document.get_dictionary(info_id).unwrap();
        let title = info.get(b"Title").unwrap();
        assert!(title.as_str().unwrap().starts_with(b"\xFE\xFF"));
        assert_eq!(lopdf::decode_text_string(title).unwrap(), "Åsa 東京 📄");
        let author = info.get(b"Author").unwrap();
        assert_eq!(author.as_str().unwrap(), b"caf\xe9");
        assert_eq!(lopdf::decode_text_string(author).unwrap(), "café");
        assert!(!info.has(b"Subject"));
    }

    #[test]
    fn metadata_encodes_layout_whitespace_and_keeps_printable_dates() {
        let mut info = Dictionary::new();
        let subject = "Line 1\r\nLine 2\twith a tab";
        set_metadata_string(&mut info, "Subject", Some(subject));
        set_metadata_string(&mut info, "ModDate", Some("D:20261212010101Z"));

        let stored_subject = info.get(b"Subject").unwrap();
        assert!(stored_subject.as_str().unwrap().starts_with(b"\xFE\xFF"));
        assert_eq!(lopdf::decode_text_string(stored_subject).unwrap(), subject);
        assert_eq!(
            info.get(b"ModDate").unwrap().as_str().unwrap(),
            b"D:20261212010101Z"
        );
    }

    #[test]
    fn metadata_rejects_non_layout_control_characters() {
        for (character, code) in [('\0', "U+0000"), ('\u{18}', "U+0018"), ('\u{1B}', "U+001B")] {
            let updates = MetadataUpdates {
                title: Some(format!("Title{character}with a control")),
                ..Default::default()
            };
            let error = validate_metadata_updates(&updates).unwrap_err();
            assert!(matches!(error, AppError::InvalidInput(message)
                    if message.contains("title") && message.contains(code)));
        }
    }

    #[test]
    fn validates_blank_redaction_pattern() {
        let err =
            validate_redaction_search_pattern(&RedactionSearchKind::ExactText, " ").unwrap_err();
        assert!(matches!(err, AppError::InvalidInput(_)));
    }

    #[test]
    fn embedded_redaction_requires_a_valid_rectangle_covering_all_quad_points() {
        let mut document = LopdfDocument::new();
        let top = document.add_object(20);
        let rect = document.add_object(vec![
            1.into(),
            2.into(),
            11.into(),
            LopdfObject::Reference(top),
        ]);
        let mut mark = dictionary! { "Rect" => rect };
        assert!(embedded_redaction_rect(&document, &mark).is_some());
        let points =
            |xs: &[i64]| LopdfObject::Array(xs.iter().copied().map(LopdfObject::Integer).collect());
        mark.set("QuadPoints", points(&[1, 20, 11, 20, 1, 2, 11, 2]));
        assert!(embedded_redaction_rect(&document, &mark).is_some());
        mark.set("QuadPoints", points(&[1, 20, 11, 20, 1, 2, 12, 2]));
        assert!(embedded_redaction_rect(&document, &mark).is_none());
        mark.set("QuadPoints", points(&[1, 20]));
        assert!(embedded_redaction_rect(&document, &mark).is_none());
        mark.remove(b"QuadPoints");
        mark.set("Rect", points(&[1, 2, 1, 20]));
        assert!(embedded_redaction_rect(&document, &mark).is_none());
        mark.remove(b"Rect");
        assert!(embedded_redaction_rect(&document, &mark).is_none());
    }

    #[test]
    fn burns_rectangles_using_pdf_coordinates() {
        let mut image = DynamicImage::new_rgba8(100, 100);
        burn_redaction_rects(
            &mut image,
            100.0,
            100.0,
            &[&RedactionMark {
                page_index: 0,
                bounds: RedactionBounds {
                    x: 10.0,
                    y: 10.0,
                    width: 20.0,
                    height: 30.0,
                },
            }],
        );
        assert_eq!(image.get_pixel(15, 65), Rgba([0, 0, 0, 255]));
        assert_ne!(image.get_pixel(5, 95), Rgba([0, 0, 0, 255]));
    }

    #[test]
    fn places_replacement_image_at_non_zero_page_box_origin() {
        let content = redacted_image_content(PdfMatrix::new(612.0, 0.0, 0.0, 792.0, 50.0, 25.0));
        assert!(content.contains("612 0 0 792 50 25 cm"));
    }
}
