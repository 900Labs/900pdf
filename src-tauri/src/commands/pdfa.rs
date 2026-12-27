//! Offline PDF/A-2b checking and validated raster copies.
mod selection;
mod text;
mod validator;
mod verify;
mod visible;
mod writer;

use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use lopdf::{Dictionary, Document, Object, ObjectId};
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::commands::annotation_export::{inherited_entry, page_rotation, visible_page_box};
use crate::commands::file::{get_open_document, lock_document_file_operation};
use crate::commands::ocr::pdfa::{validate_pdfa_language, PdfaOcr};
use crate::commands::output_safety::{guard_outputs, publish_no_clobber, OutputGuard};
use crate::commands::pdf_write::{
    guard_against_pending_redactions, has_pdf_encryption, reject_pending_redactions,
};
use crate::commands::policy::{
    enforce_ocr_allowed, enforce_path_allowed, enforce_resolved_path_allowed,
};
use crate::pdf_engine::{metadata, renderer::document_id_from_bytes, DocumentHandle};
use crate::utils::error::{AppError, AppResult};
use crate::AppState;

const MAX_PDF_BYTES: u64 = 128 * 1024 * 1024;
const MAX_PAGES: u32 = 256;
const MAX_PRESERVED_GLYPHS: usize = 96_000;
const MAX_PRESERVED_TEXT_BYTES: usize = 512 * 1024;
const MAX_PAGE_TREE_DEPTH: usize = 64;
const MAX_STRUCTURE_DEPTH: usize = 128;
const MAX_STRUCTURE_ITEMS: usize = 262_144;
static PDFA_LOCK: Mutex<()> = Mutex::new(());
type Fingerprint = [u8; 32];

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfaResult {
    pub status: String,
    pub findings: Vec<String>,
    pub output_path: Option<String>,
    pub page_count: u32,
}

pub(super) enum Validation {
    Compliant,
    NonCompliant(Vec<String>),
    Unavailable,
    Failed,
}

impl PdfaResult {
    fn new(status: &str, page_count: u32) -> Self {
        Self {
            status: status.into(),
            findings: Vec::new(),
            output_path: None,
            page_count,
        }
    }

    fn checked(validation: Validation, page_count: u32) -> Self {
        match validation {
            Validation::Compliant => Self::new("compliant", page_count),
            Validation::NonCompliant(findings) => Self {
                findings,
                ..Self::new("nonCompliant", page_count)
            },
            Validation::Unavailable => Self::new("unavailable", page_count),
            Validation::Failed => Self::new("failed", page_count),
        }
    }
}

pub fn check_pdfa(state: tauri::State<'_, AppState>, doc_id: String) -> AppResult<PdfaResult> {
    let _job = PDFA_LOCK
        .lock()
        .map_err(|_| AppError::PdfEngine("Could not start PDF/A validation.".into()))?;
    let handle = get_open_document(&state, &doc_id).map_err(|_| source_changed())?;
    let Source {
        bytes,
        page_count,
        original,
        ..
    } = load_source(&state, &handle)?;
    if !validator::available(&state.app_data_dir) {
        return Ok(PdfaResult::new("unavailable", page_count));
    }
    let staging = PrivateStage::for_app(&state)?;
    let snapshot = staging.path.join("original.pdf");
    let mut file = create_private_pdf(&snapshot)?;
    file.write_all(&bytes)
        .and_then(|_| file.sync_all())
        .map_err(|_| staging_error())?;
    drop(file);
    drop(bytes);
    let validation = validator::check(&snapshot, &state.app_data_dir);
    let intact = fingerprint(&snapshot) == Some(original);
    let _guard = lock_document_file_operation()?;
    recheck_source_revision(&state, &doc_id, &handle, original)?;
    reject_pending_redactions(&state, &handle, None)?;
    Ok(PdfaResult::checked(
        if intact {
            validation
        } else {
            Validation::Failed
        },
        page_count,
    ))
}

pub fn export_pdfa(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    output_path: String,
) -> AppResult<PdfaResult> {
    export_pdfa_with_options(state, doc_id, output_path, false)
}

pub fn export_pdfa_with_options(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    output_path: String,
    searchable: bool,
) -> AppResult<PdfaResult> {
    export_pdfa_with_language(state, doc_id, output_path, searchable, None)
}

/// Save a PDF/A copy. A searchable copy uses English when no language is selected.
pub fn export_pdfa_with_language(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    output_path: String,
    searchable: bool,
    language: Option<String>,
) -> AppResult<PdfaResult> {
    export_pdfa_in_mode(
        state,
        doc_id,
        output_path,
        ExportMode::from_flags(searchable, false, language)?,
    )
}

pub fn export_pdfa_preserving_text(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    output_path: String,
) -> AppResult<PdfaResult> {
    export_pdfa_in_mode(state, doc_id, output_path, ExportMode::Preserve)
}

enum ExportMode {
    Raster,
    Recognize(Option<String>),
    Preserve,
}

impl ExportMode {
    fn from_flags(
        searchable: bool,
        preserve_text: bool,
        language: Option<String>,
    ) -> AppResult<Self> {
        match (searchable, preserve_text, language) {
            (true, true, _) => Err(AppError::InvalidInput(
                "Choose either OCR or original visible text for this PDF/A copy.".into(),
            )),
            (true, false, language) => {
                validate_pdfa_language(language.as_deref())?;
                Ok(Self::Recognize(language))
            }
            (false, _, Some(_)) => Err(AppError::InvalidInput(
                "Choose a language only when using OCR for the PDF/A copy.".into(),
            )),
            (false, false, None) => Ok(Self::Raster),
            (false, true, None) => Ok(Self::Preserve),
        }
    }
}

fn export_pdfa_in_mode(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    output_path: String,
    mode: ExportMode,
) -> AppResult<PdfaResult> {
    let searchable = matches!(&mode, ExportMode::Recognize(_));
    let preserve = matches!(&mode, ExportMode::Preserve);
    let unavailable_status = if preserve {
        "preserveUnavailable"
    } else {
        "unsupported"
    };
    let requested = PathBuf::from(&output_path);
    if !requested
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
    {
        return Err(AppError::InvalidInput(
            "Choose a new .pdf file for the PDF/A copy.".into(),
        ));
    }
    let _job = PDFA_LOCK
        .lock()
        .map_err(|_| AppError::PdfEngine("Could not start PDF/A export.".into()))?;
    let handle = get_open_document(&state, &doc_id).map_err(|_| source_changed())?;
    let source_path = Path::new(&handle.path);
    let guard = guard_destination(&state, &requested, source_path)?;
    let destination = guard.output(0).to_owned();
    require_new_destination(&destination)?;
    enforce_destination_policy(&state, &destination)?;
    if searchable {
        enforce_ocr_allowed(&state.app_data_dir)?;
    }
    drop(guard);

    let Source {
        page_count,
        document,
        original: source_revision,
        ..
    } = load_source(&state, &handle)?;
    if !simple_document(&document, page_count) {
        return Ok(PdfaResult::new(unavailable_status, page_count));
    }
    let preserved = if preserve {
        let Some(pages) = preserve_source(&document, &handle) else {
            return Ok(PdfaResult::new(unavailable_status, page_count));
        };
        let Ok(font) = selection::Font::new(&pages) else {
            return Ok(PdfaResult::new(unavailable_status, page_count));
        };
        Some((pages, font))
    } else {
        None
    };
    drop(document);
    if !validator::available(&state.app_data_dir) {
        return Ok(PdfaResult::new("unavailable", page_count));
    }
    let recognition;
    let layer = if let Some((pages, font)) = &preserved {
        writer::LayerSource::Preserved { pages, font }
    } else if let ExportMode::Recognize(language) = &mode {
        let Some(engine) = PdfaOcr::prepare(&state.app_data_dir, language.as_deref())? else {
            return Ok(PdfaResult::new("ocrUnavailable", page_count));
        };
        recognition = engine;
        writer::LayerSource::Ocr(&recognition)
    } else {
        writer::LayerSource::Raster
    };

    let parent = destination.parent().ok_or_else(destination_error)?;
    let staging = PrivateStage::new(parent)?;
    let staged_pdf = staging.path.join("archive.pdf");
    drop(create_private_pdf(&staged_pdf)?);
    match writer::write(&handle, page_count, &staged_pdf, layer) {
        Ok(false) if searchable => return Ok(PdfaResult::new("noText", page_count)),
        Ok(false) if preserve => return Ok(PdfaResult::new(unavailable_status, page_count)),
        Ok(_) => {}
        Err(AppError::InvalidInput(_)) => {
            return Ok(PdfaResult::new(unavailable_status, page_count));
        }
        Err(_) => return Ok(PdfaResult::new("failed", page_count)),
    }
    OpenOptions::new()
        .write(true)
        .open(&staged_pdf)
        .and_then(|file| file.sync_all())
        .map_err(|_| staging_error())?;

    // Validate a byte-for-byte copy without exposing the destination directory
    // to the validator. Pin the completed output's identity until publication.
    let validation_stage = PrivateStage::for_app(&state)?;
    let validation_pdf = validation_stage.path.join("candidate.pdf");
    let (identity, original) = copy_for_validation(&staged_pdf, &validation_pdf)?;
    if preserved
        .is_some_and(|(pages, _)| !verify::selection_matches(&state.engine, &validation_pdf, pages))
    {
        return Ok(PdfaResult::new(unavailable_status, page_count));
    }
    let validation = validator::check(&validation_pdf, &state.app_data_dir);
    if fingerprint(&validation_pdf) != Some(original) {
        return Ok(PdfaResult::new("failed", page_count));
    }
    if !matches!(validation, Validation::Compliant) {
        return Ok(PdfaResult::checked(validation, page_count));
    }

    let guard = guard_destination(&state, &requested, source_path)?;
    if guard.output(0) != destination {
        return Err(destination_error());
    }
    require_new_destination(&destination)?;
    enforce_destination_policy(&state, &destination)?;
    if same_file::Handle::from_path(&staged_pdf).ok().as_ref() != Some(&identity)
        || fingerprint(&staged_pdf) != Some(original)
    {
        return Ok(PdfaResult::new("failed", page_count));
    }
    drop(identity);
    recheck_source_revision(&state, &doc_id, &handle, source_revision)?;
    if searchable {
        enforce_ocr_allowed(&state.app_data_dir)?;
    }
    let _local_annotations = guard_against_pending_redactions(&state.db, handle.content_id)?;
    publish_no_clobber(&staged_pdf, &destination).map_err(|_| destination_error())?;
    Ok(PdfaResult {
        output_path: Some(output_path),
        ..PdfaResult::new("compliant", page_count)
    })
}

fn preserve_source(
    document: &Document,
    handle: &DocumentHandle,
) -> Option<Vec<visible::VisiblePage>> {
    let mut pages = Vec::new();
    let mut glyphs_left = MAX_PRESERVED_GLYPHS;
    let mut text_left = MAX_PRESERVED_TEXT_BYTES;
    for (index, id) in document.page_iter().enumerate() {
        let page =
            visible::verified_lines(document, id, handle, u16::try_from(index).ok()?).ok()?;
        let glyphs: usize = page.lines.iter().map(|line| line.glyphs.len()).sum();
        glyphs_left = glyphs_left.checked_sub(glyphs)?;
        text_left = text_left.checked_sub(page.copy_text.len())?;
        pages.push(page);
    }
    (glyphs_left < MAX_PRESERVED_GLYPHS).then_some(pages)
}

// Tauri's IPC entry points take blocking rendering, disk I/O, and child process
// waits off the async executor while keeping the direct Rust APIs testable.
pub(crate) mod ipc {
    use super::{AppError, AppResult, ExportMode, PdfaResult};
    use tauri::Manager;

    #[tauri::command]
    pub(crate) async fn check_pdfa(app: tauri::AppHandle, doc_id: String) -> AppResult<PdfaResult> {
        tauri::async_runtime::spawn_blocking(move || super::check_pdfa(app.state(), doc_id))
            .await
            .map_err(|_| AppError::PdfEngine("The PDF/A worker stopped.".into()))?
    }

    #[tauri::command]
    pub(crate) async fn export_pdfa(
        app: tauri::AppHandle,
        doc_id: String,
        output_path: String,
        searchable: Option<bool>,
        preserve_text: Option<bool>,
        language: Option<String>,
    ) -> AppResult<PdfaResult> {
        let mode = ExportMode::from_flags(
            searchable.unwrap_or_default(),
            preserve_text.unwrap_or_default(),
            language,
        )?;
        tauri::async_runtime::spawn_blocking(move || {
            super::export_pdfa_in_mode(app.state(), doc_id, output_path, mode)
        })
        .await
        .map_err(|_| AppError::PdfEngine("The PDF/A worker stopped.".into()))?
    }
}

struct Source {
    bytes: Vec<u8>,
    document: Document,
    page_count: u32,
    original: Fingerprint,
}

fn load_source(state: &AppState, handle: &DocumentHandle) -> AppResult<Source> {
    enforce_source_policy(state, handle)?;
    let (page_count, encrypted) =
        handle.with_document(|doc| Ok((doc.pages().len() as u32, metadata::is_protected(doc))))?;
    if encrypted {
        return Err(encrypted_error());
    }
    if page_count > MAX_PAGES {
        return Err(size_error());
    }
    let path = Path::new(&handle.path);
    let metadata = path.symlink_metadata().map_err(|_| source_changed())?;
    if !metadata.is_file() {
        return Err(source_changed());
    }
    if metadata.len() > MAX_PDF_BYTES {
        return Err(size_error());
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    File::open(path)
        .map_err(|_| source_changed())?
        .take(MAX_PDF_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| source_changed())?;
    if bytes.len() as u64 > MAX_PDF_BYTES {
        return Err(size_error());
    }
    if document_id_from_bytes(&bytes) != handle.content_id {
        return Err(source_changed());
    }
    let document = Document::load_mem(&bytes)
        .map_err(|_| AppError::PdfEngine("Could not read the saved PDF structure.".into()))?;
    if has_pdf_encryption(&document) || document.trailer.has(b"Encrypt") {
        return Err(encrypted_error());
    }
    reject_pending_redactions(state, handle, Some(&document))?;
    let original = Sha256::digest(&bytes).into();
    Ok(Source {
        bytes,
        document,
        page_count,
        original,
    })
}

fn source_changed() -> AppError {
    AppError::FileSystem(
        "The source PDF changed on disk or was closed. Reopen it before using PDF/A tools.".into(),
    )
}

fn encrypted_error() -> AppError {
    AppError::InvalidInput("PDF/A tools require an unencrypted source PDF.".into())
}

fn size_error() -> AppError {
    AppError::InvalidInput("PDF/A tools support PDFs of up to 128 MiB and 256 pages.".into())
}

fn recheck_source_revision(
    state: &tauri::State<'_, AppState>,
    doc_id: &str,
    handle: &DocumentHandle,
    original: Fingerprint,
) -> AppResult<()> {
    enforce_source_policy(state, handle)?;
    if fingerprint(Path::new(&handle.path)) != Some(original)
        || get_open_document(state, doc_id)
            .ok()
            .is_none_or(|current| current.content_id != handle.content_id)
    {
        return Err(source_changed());
    }
    Ok(())
}

fn require_new_destination(destination: &Path) -> AppResult<()> {
    match destination.symlink_metadata() {
        Ok(_) => Err(AppError::InvalidInput(
            "The PDF/A destination already exists. Choose a new PDF.".into(),
        )),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(_) => Err(destination_error()),
    }
}

fn guard_destination(state: &AppState, requested: &Path, source: &Path) -> AppResult<OutputGuard> {
    guard_outputs(
        Some(state),
        &[requested.to_path_buf()],
        &[source.to_path_buf()],
    )
    .map_err(|_| destination_error())
}

fn destination_error() -> AppError {
    AppError::FileSystem(
        "Could not use that destination for a separate PDF/A copy. Choose a new PDF path.".into(),
    )
}

fn enforce_source_policy(state: &AppState, handle: &DocumentHandle) -> AppResult<()> {
    enforce_path_allowed(&state.app_data_dir, &handle.path, "PDF/A source").map_err(|_| {
        AppError::InvalidInput("Admin policy blocks PDF/A access to the source.".into())
    })
}

fn enforce_destination_policy(state: &AppState, destination: &Path) -> AppResult<()> {
    enforce_resolved_path_allowed(&state.app_data_dir, destination, "PDF/A output").map_err(|_| {
        AppError::InvalidInput("Admin policy blocks PDF/A access to the destination.".into())
    })
}

struct PrivateStage {
    path: PathBuf,
}

impl PrivateStage {
    fn new(parent: &Path) -> AppResult<Self> {
        let path = parent.join(format!(".900pdf-pdfa-{}", uuid::Uuid::new_v4()));
        let mut builder = fs::DirBuilder::new();
        builder.recursive(false);
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&path).map_err(|_| staging_error())?;
        Ok(Self { path })
    }

    fn for_app(state: &AppState) -> AppResult<Self> {
        let parent = state
            .app_data_dir
            .canonicalize()
            .map_err(|_| staging_error())?;
        Self::new(&parent)
    }
}

impl Drop for PrivateStage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn staging_error() -> AppError {
    AppError::FileSystem("Could not prepare a private PDF/A working file.".into())
}

fn create_private_pdf(path: &Path) -> AppResult<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path).map_err(|_| staging_error())
}

fn fingerprint(path: &Path) -> Option<Fingerprint> {
    path.symlink_metadata()
        .ok()
        .filter(|metadata| metadata.is_file() && (1..=MAX_PDF_BYTES).contains(&metadata.len()))?;
    bounded_digest(File::open(path).ok()?, MAX_PDF_BYTES)
}

fn bounded_digest(reader: impl Read, limit: u64) -> Option<Fingerprint> {
    let mut digest = Sha256::new();
    let size = io::copy(&mut reader.take(limit + 1), &mut digest).ok()?;
    (1..=limit)
        .contains(&size)
        .then(|| digest.finalize().into())
}

fn copy_for_validation(
    staged: &Path,
    snapshot: &Path,
) -> AppResult<(same_file::Handle, Fingerprint)> {
    if !staged
        .symlink_metadata()
        .is_ok_and(|metadata| metadata.is_file())
    {
        return Err(staging_error());
    }
    let file = File::open(staged).map_err(|_| staging_error())?;
    let identity = same_file::Handle::from_file(file).map_err(|_| staging_error())?;
    let mut output = create_private_pdf(snapshot)?;
    let size = io::copy(&mut identity.as_file().take(MAX_PDF_BYTES + 1), &mut output)
        .map_err(|_| staging_error())?;
    if !(1..=MAX_PDF_BYTES).contains(&size) {
        return Err(size_error());
    }
    output.sync_all().map_err(|_| staging_error())?;
    drop(output);
    let original = fingerprint(snapshot).ok_or_else(staging_error)?;
    Ok((identity, original))
}

fn simple_document(document: &Document, page_count: u32) -> bool {
    if page_count == 0 {
        return false;
    }
    let Ok(catalog) = document.catalog() else {
        return false;
    };
    if !catalog
        .get(b"Type")
        .and_then(Object::as_name)
        .is_ok_and(|kind| kind == b"Catalog")
    {
        return false;
    }
    let Ok(pages) = catalog.get(b"Pages").and_then(Object::as_reference) else {
        return false;
    };
    let mut seen = HashSet::new();
    if page_tree_count(document, pages, None, &mut seen, 0) != Some(page_count) {
        return false;
    }
    let mut remaining = MAX_STRUCTURE_ITEMS;
    document
        .objects
        .values()
        .all(|object| simple_object(document, object, &mut remaining, 0))
}

fn page_tree_count(
    document: &Document,
    id: ObjectId,
    parent: Option<ObjectId>,
    seen: &mut HashSet<ObjectId>,
    depth: usize,
) -> Option<u32> {
    if depth > MAX_PAGE_TREE_DEPTH || seen.len() >= 4 * MAX_PAGES as usize || !seen.insert(id) {
        return None;
    }
    let node = document.get_dictionary(id).ok()?;
    // The raster writer uses the renderer's dimensions in ordinary PDF
    // points. Reject explicit alternative scales rather than change page size.
    if node.has(b"UserUnit")
        && !node
            .get_deref(b"UserUnit", document)
            .and_then(Object::as_float)
            .is_ok_and(|scale| scale == 1.)
    {
        return None;
    }
    if let Some(parent) = parent {
        if node.get(b"Parent").ok()?.as_reference().ok()? != parent {
            return None;
        }
    } else if node.has(b"Parent") {
        return None;
    }
    match node.get(b"Type").ok()?.as_name().ok()? {
        b"Pages" if !node.has(b"Contents") => {
            let expected =
                u32::try_from(node.get_deref(b"Count", document).ok()?.as_i64().ok()?).ok()?;
            if expected > MAX_PAGES {
                return None;
            }
            let count = node
                .get_deref(b"Kids", document)
                .ok()?
                .as_array()
                .ok()?
                .iter()
                .try_fold(0u32, |count, child| {
                    let child = child.as_reference().ok()?;
                    let next = count.checked_add(page_tree_count(
                        document,
                        child,
                        Some(id),
                        seen,
                        depth + 1,
                    )?)?;
                    (next <= MAX_PAGES).then_some(next)
                })?;
            (count == expected).then_some(count)
        }
        b"Page" if parent.is_some() && !node.has(b"Kids") && !node.has(b"Count") => {
            let (media_box, _) = inherited_entry(document, id, b"MediaBox").ok()?;
            media_box?;
            visible_page_box(document, id).ok()?;
            page_rotation(document, id).ok()?;
            if node.has(b"Contents") {
                match node.get_deref(b"Contents", document).ok()? {
                    Object::Stream(_) => {}
                    Object::Array(streams)
                        if streams.iter().all(|stream| {
                            stream
                                .as_reference()
                                .ok()
                                .and_then(|id| document.get_object(id).ok())
                                .is_some_and(|object| object.as_stream().is_ok())
                        }) => {}
                    _ => return None,
                }
            }
            Some(1)
        }
        _ => None,
    }
}

fn simple_object(
    document: &Document,
    object: &Object,
    remaining: &mut usize,
    depth: usize,
) -> bool {
    if depth > MAX_STRUCTURE_DEPTH || *remaining == 0 {
        return false;
    }
    *remaining -= 1;
    match object {
        Object::Dictionary(dictionary) => simple_dictionary(document, dictionary, remaining, depth),
        Object::Stream(stream) => {
            !stream.dict.has(b"F") && simple_dictionary(document, &stream.dict, remaining, depth)
        }
        Object::Array(items) => items
            .iter()
            .all(|item| simple_object(document, item, remaining, depth + 1)),
        Object::Reference(id) => document.objects.contains_key(id),
        _ => true,
    }
}

fn simple_dictionary(
    document: &Document,
    dictionary: &Dictionary,
    remaining: &mut usize,
    depth: usize,
) -> bool {
    const BLOCKED_KEYS: &[&[u8]] = &[
        b"AcroForm",
        b"XFA",
        b"FT",
        b"ByteRange",
        b"SigFlags",
        b"Perms",
        b"DSS",
        b"VRI",
        b"AF",
        b"AFRelationship",
        b"EF",
        b"EmbeddedFiles",
        b"Collection",
        b"OpenAction",
        b"AA",
        b"JS",
        b"JavaScript",
        b"RichMedia",
        b"RichMediaSettings",
        b"3DD",
        b"Launch",
        b"NeedsRendering",
        b"OCProperties",
        b"OC",
        b"AlternatePresentations",
    ];
    if BLOCKED_KEYS.iter().any(|key| dictionary.has(key)) {
        return false;
    }
    if dictionary.has(b"Annots") {
        match dictionary.get_deref(b"Annots", document) {
            Ok(Object::Null) => {}
            Ok(Object::Array(items)) if items.is_empty() => {}
            _ => return false,
        }
    }
    let name = |key: &[u8]| {
        dictionary
            .get_deref(key, document)
            .ok()
            .and_then(|value| value.as_name().ok())
    };
    if matches!(
        name(b"Type"),
        Some(
            b"Sig"
                | b"SigRef"
                | b"DocTimeStamp"
                | b"EmbeddedFile"
                | b"Filespec"
                | b"Annot"
                | b"Action"
                | b"OCG"
                | b"OCMD"
        )
    ) || matches!(
        name(b"Subtype"),
        Some(
            b"Widget"
                | b"Redact"
                | b"FileAttachment"
                | b"MediaClip"
                | b"RichMedia"
                | b"Movie"
                | b"Sound"
                | b"3D"
        )
    ) || matches!(
        name(b"S"),
        Some(
            b"JavaScript"
                | b"Launch"
                | b"URI"
                | b"GoToR"
                | b"GoToE"
                | b"SubmitForm"
                | b"ResetForm"
                | b"ImportData"
                | b"Named"
                | b"Rendition"
                | b"RichMediaExecute"
                | b"Thread"
                | b"Hide"
                | b"SetOCGState"
                | b"Movie"
                | b"Sound"
        )
    ) {
        return false;
    }
    dictionary
        .iter()
        .all(|(_, value)| simple_object(document, value, remaining, depth + 1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::dictionary;

    fn blank_source() -> (Document, ObjectId, ObjectId) {
        let mut document = Document::new();
        let pages = document.new_object_id();
        let page = document.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages,
            "MediaBox" => vec![0.into(), 0.into(), 100.into(), 200.into()]
        });
        document.objects.insert(
            pages,
            Object::Dictionary(dictionary! {
                "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1
            }),
        );
        let catalog = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        document.trailer.set("Root", catalog);
        (document, page, pages)
    }

    #[test]
    fn pdfa_text_modes_require_an_explicit_unambiguous_choice() {
        assert!(matches!(
            ExportMode::from_flags(false, false, None),
            Ok(ExportMode::Raster)
        ));
        assert!(matches!(
            ExportMode::from_flags(true, false, None),
            Ok(ExportMode::Recognize(None))
        ));
        assert!(matches!(
            ExportMode::from_flags(false, true, None),
            Ok(ExportMode::Preserve)
        ));
        assert!(matches!(
            ExportMode::from_flags(true, true, None),
            Err(AppError::InvalidInput(_))
        ));
    }

    #[test]
    fn pdfa_languages_apply_only_to_searchable_copies() {
        assert!(matches!(
            ExportMode::from_flags(true, false, Some("swe+eng".into())),
            Ok(ExportMode::Recognize(Some(language))) if language == "swe+eng"
        ));
        for (searchable, preserve) in [(false, false), (false, true), (true, true)] {
            assert!(matches!(
                ExportMode::from_flags(searchable, preserve, Some("swe".into())),
                Err(AppError::InvalidInput(_))
            ));
        }
        for invalid in ["", "swe++eng", "../swe", "eng+ENG", "OsD+eng"] {
            assert!(matches!(
                ExportMode::from_flags(true, false, Some(invalid.into())),
                Err(AppError::InvalidInput(_))
            ));
        }
    }

    #[test]
    fn simple_subset_excludes_document_features_lost_or_unsafe_when_rasterized() {
        let (source, page, _) = blank_source();
        assert!(simple_document(&source, 1));
        let features: [(&str, Object); 4] = [
            (
                "Annots",
                vec![Object::Dictionary(dictionary! {"Subtype" => "Link"})].into(),
            ),
            ("OpenAction", dictionary! { "S" => "JavaScript" }.into()),
            ("Metadata", dictionary! { "Type" => "EmbeddedFile" }.into()),
            (
                "Resources",
                dictionary! { "Font" => dictionary! { "Faux" => dictionary! { "Type" => "Sig" } } }
                    .into(),
            ),
        ];
        for (key, value) in features {
            let mut document = source.clone();
            document.get_dictionary_mut(page).unwrap().set(key, value);
            assert!(!simple_document(&document, 1), "{key}");
        }
    }

    #[test]
    fn simple_subset_requires_unique_pages_and_valid_crops() {
        let (mut document, page, pages) = blank_source();
        document.get_dictionary_mut(pages).unwrap().set(
            "Kids",
            vec![Object::Reference(page), Object::Reference(page)],
        );
        document.get_dictionary_mut(pages).unwrap().set("Count", 2);
        assert!(!simple_document(&document, 2));

        let (mut document, page, _) = blank_source();
        document
            .get_dictionary_mut(page)
            .unwrap()
            .set("CropBox", vec![0.into(), 0.into(), 0.into(), 0.into()]);
        assert!(!simple_document(&document, 1));
    }
    #[test]
    fn fingerprint_refuses_a_reader_that_exceeds_the_byte_limit() {
        assert_eq!(
            bounded_digest(&b"test"[..], 4),
            Some(Sha256::digest(b"test").into())
        );
        assert_eq!(bounded_digest(&b"test extra"[..], 4), None);
        assert_eq!(bounded_digest(&b""[..], 4), None);
    }

    #[test]
    fn simple_subset_requires_ordinary_pdf_points() {
        let (mut document, page, _) = blank_source();
        document
            .get_dictionary_mut(page)
            .unwrap()
            .set("UserUnit", 1);
        assert!(simple_document(&document, 1));
        for value in [Object::Integer(2), Object::Real(0.5), Object::Null] {
            document
                .get_dictionary_mut(page)
                .unwrap()
                .set("UserUnit", value);
            assert!(!simple_document(&document, 1));
        }
    }
}
