//! Tauri commands for exporting PDF content to external formats.
//!
//! This module provides lightweight, local export and conversion commands:
//!
//! - [`export_page_as_image`] — Renders a single page and writes it to an image
//!   file on disk (PNG, JPEG or TIFF).
//! - [`export_text`]          — Extracts all text from a document and writes it
//!   to a plain-text `.txt` file.
//! - [`export_pages_as_image_batch`] — Renders selected or all pages as a stable
//!   PNG/JPEG/TIFF file set in a caller-selected directory.
//! - [`export_tables_to_csv`] — Extracts conservative delimiter-based table
//!   candidates from selectable text into CSV.
//! - [`preview_pdf_tables`], [`save_reviewed_tables`] and [`save_reviewed_workbook`]
//!   — Review offline table extraction and save a verified CSV or workbook.
//! - [`convert_images_to_pdf`] and [`convert_text_file_to_pdf`] — Build simple
//!   local PDFs from image or text-like sources.
//! - [`optimize_pdf_lossless`] — Rewrites a PDF with object pruning and stream
//!   compression, returning before/after byte counts.
//!
//! # Design Principles
//!
//! - All export operations write to caller-specified paths (via the OS file-save
//!   dialog in the frontend).
//! - The original PDF is never modified.
//! - Best-effort conversions return explicit counts/warnings and do not claim
//!   high-fidelity Office reconstruction.
//!
//! # Supported Image Formats
//!
//! The `format` parameter of [`export_page_as_image`] accepts:
//!
//! - `"png"`  — Lossless PNG (default, recommended for archival).
//! - `"jpeg"` / `"jpg"` — Lossy JPEG.
//! - `"tiff"` / `"tif"` — Lossless TIFF, one file per page.
//!
//! JPEG is useful when file size matters more than pixel-perfect fidelity (e.g.,
//! sharing a single page via messaging apps with strict size limits).

use std::borrow::Cow;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use image::{DynamicImage, ImageFormat};
use lopdf::content::{Content, Operation};
use lopdf::{
    dictionary, Dictionary, Document as LopdfDocument, Encoding, Object as LopdfObject, Stream,
    StringFormat,
};
use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::commands::file::{get_open_document, PendingOutput, StagedOutput};
use crate::commands::ocr::{validate_docx_ocr_language, SearchablePdfJob};
use crate::commands::output_safety::{
    check_open_outputs, check_outputs, guard_outputs, publish_no_clobber,
};
use crate::commands::path_validation::{
    validate_image_source_path, validate_output_directory, validate_output_parent,
    validate_text_like_source_path,
};
use crate::commands::pdf_write::{
    load_open_unencrypted_pdf_with_size, load_unencrypted_pdf_for_write, ExportSource,
};
use crate::pdf_engine::{DocumentHandle, PdfEngine};
use crate::utils::base64::decode_standard;
use crate::utils::error::{AppError, AppResult};
use crate::AppState;

mod docx;
mod review;
mod text_layer;

pub use review::{
    preview_pdf_tables, save_reviewed_tables, save_reviewed_workbook, TableReviewOptions,
    TableReviewPreview, TableReviewRow,
};

const DEFAULT_IMAGE_BATCH_PREFIX: &str = "page";
const MAX_BATCH_EXPORT_PAGES: usize = 1_000;
const MAX_IMPORT_FILES: usize = 250;
const LETTER_WIDTH_PT: f64 = 612.0;
const LETTER_HEIGHT_PT: f64 = 792.0;
const PDF_MARGIN_PT: f64 = 54.0;
const TEXT_FONT_SIZE: f64 = 11.0;
const TEXT_LINE_HEIGHT: f64 = 14.0;
const COURIER_ADVANCE_EM: f64 = 0.6;
const TEXT_WRAP_CHARS: usize =
    ((LETTER_WIDTH_PT - PDF_MARGIN_PT * 2.0) / (TEXT_FONT_SIZE * COURIER_ADVANCE_EM)) as usize;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ImageBatchExportResult {
    pub output_dir: String,
    pub files: Vec<String>,
    pub page_count: u32,
    pub format: String,
    pub dpi: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TableCsvExportResult {
    pub output_path: String,
    pub page_count: u32,
    pub table_count: u32,
    pub row_count: u32,
    pub best_effort: bool,
    pub heuristic: String,
    pub pages_without_tables: Vec<u32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfFileConversionResult {
    pub output_path: String,
    pub page_count: u32,
    pub source_count: u32,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfOptimizationResult {
    pub output_path: String,
    pub quality: String,
    pub before_bytes: u64,
    pub after_bytes: u64,
    pub bytes_saved: i64,
    pub supported: bool,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocxExportResult {
    pub output_path: Option<String>,
    pub supported: bool,
    pub reason: String,
    pub page_count: u32,
    pub pages_without_text: u32,
    pub picture_count: u32,
    pub ocr_page_count: u32,
}

#[derive(Debug, Clone)]
struct TableCandidate {
    page_index: u32,
    table_index: u32,
    row_index: u32,
    columns: Vec<String>,
}

#[derive(Debug)]
struct PdfImagePage {
    width: u32,
    height: u32,
    rgb: Vec<u8>,
}

// ─────────────────────────────────────────────────────────────────────────────
// Commands
// ─────────────────────────────────────────────────────────────────────────────

/// Renders a single PDF page and saves it as a PNG, JPEG or TIFF image file.
///
/// # Parameters
///
/// - `state`       — Shared application state (injected by Tauri).
/// - `doc_id`      — UUID string identifying the open document.
/// - `page_index`  — Zero-based index of the page to render.
/// - `format`      — Output format: `"png"`, `"jpeg"` / `"jpg"`, or `"tiff"` / `"tif"`.
///                   Case-insensitive.
/// - `dpi`         — Render resolution in dots per inch (clamped to `[72, 600]`).
/// - `output_path` — Absolute path where the image file will be written.
///
/// # Returns
///
/// The `output_path` string on success.
///
/// # Errors
///
/// - [`AppError::NotFound`]     — `doc_id` is not currently open.
/// - [`AppError::InvalidInput`] — `page_index` is out of range, format is unknown,
///                                  or DPI is outside the valid range.
/// - [`AppError::FileSystem`]   — Output directory does not exist or is not writable.
/// - [`AppError::PdfEngine`]    — Rendering failed.
#[tauri::command]
pub fn export_page_as_image(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    page_index: u32,
    format: String,
    dpi: f32,
    output_path: String,
) -> AppResult<String> {
    // ── Input validation ──────────────────────────────────────────────────────
    let (image_format, normalized_format, _) = normalize_image_export_format(&format)?;
    validate_output_parent(&output_path)?;

    let guard = guard_outputs(Some(&state), &[PathBuf::from(&output_path)], &[])?;
    let handle = get_open_document(&state, &doc_id)?;

    let engine = &state.engine;

    let pending = PendingOutput::capture(guard.output(0))?;
    let source = ExportSource::check(Some(&state), &handle)?;
    let staged = stage_page_image(
        engine,
        &handle,
        page_index,
        dpi,
        image_format,
        &normalized_format,
        pending,
    )?;
    source.install(staged)?;

    log::info!(
        "export_page_as_image: doc={} page={} format={} dpi={} → '{}'",
        doc_id,
        page_index,
        normalized_format,
        dpi,
        output_path
    );

    Ok(output_path)
}

/// Renders selected or all pages to a deterministic PNG/JPEG/TIFF batch.
#[tauri::command]
pub fn export_pages_as_image_batch(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    page_indices: Option<Vec<u32>>,
    format: String,
    dpi: f32,
    output_dir: String,
    file_prefix: Option<String>,
) -> AppResult<ImageBatchExportResult> {
    let _guard = guard_outputs(Some(&state), &[], &[])?;
    let handle = get_open_document(&state, &doc_id)?;
    let engine = &state.engine;
    export_pages_as_image_batch_for_handle(
        engine,
        &handle,
        page_indices.as_deref(),
        &format,
        dpi,
        &output_dir,
        file_prefix.as_deref(),
        Some(&state),
    )
}

// Mirrors the public command while optionally checking GUI-owned open files.
#[allow(clippy::too_many_arguments)]
pub(crate) fn export_pages_as_image_batch_for_handle(
    engine: &PdfEngine,
    handle: &DocumentHandle,
    page_indices: Option<&[u32]>,
    format: &str,
    dpi: f32,
    output_dir: &str,
    file_prefix: Option<&str>,
    state: Option<&AppState>,
) -> AppResult<ImageBatchExportResult> {
    let (image_format, normalized_format, extension) = normalize_image_export_format(format)?;
    let output_dir_path = validate_output_directory(output_dir)?;
    let page_count = document_page_count(handle)?;
    let pages = resolve_page_indices(page_count, page_indices)?;
    if pages.len() > MAX_BATCH_EXPORT_PAGES {
        return Err(AppError::InvalidInput(format!(
            "Image batch export cannot exceed {} pages",
            MAX_BATCH_EXPORT_PAGES
        )));
    }

    let prefix = sanitize_batch_prefix(file_prefix);
    let pad_width = page_count.to_string().len().max(3);

    let outputs = pages
        .iter()
        .map(|page_index| {
            let file_name = format!(
                "{}_page_{:0width$}.{}",
                prefix,
                page_index + 1,
                extension,
                width = pad_width
            );
            output_dir_path.join(file_name)
        })
        .collect::<Vec<_>>();
    check_outputs(&outputs, &[PathBuf::from(&handle.path)])?;
    if let Some(state) = state {
        check_open_outputs(state, &outputs)?;
    }
    for output in &outputs {
        match output.symlink_metadata() {
            Ok(_) => {
                return Err(AppError::InvalidInput(format!(
                    "Image output already exists: '{}'",
                    output.display()
                )))
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    let source = ExportSource::check(state, handle)?;
    let staging = ExportStaging::new(&output_dir_path, "images")?;
    let mut staged = Vec::with_capacity(pages.len());
    for (index, page_index) in pages.into_iter().enumerate() {
        let stage = staging.0.join(format!("page-{index}.{extension}"));
        stage_page_image(
            engine,
            handle,
            page_index,
            dpi,
            image_format,
            &normalized_format,
            PendingOutput::capture(&stage)?,
        )?
        .install(|| Ok(()))?;
        let identity = same_file::Handle::from_path(&stage)?;
        let fingerprint = crate::pdf_engine::renderer::document_id_from_file(&stage)?;
        staged.push((stage, identity, fingerprint));
    }
    source.publish(|| publish_image_parts(&staged, &outputs, publish_no_clobber))?;
    let files = outputs
        .iter()
        .map(|path| path_to_string(path))
        .collect::<Vec<_>>();

    Ok(ImageBatchExportResult {
        output_dir: output_dir.to_string(),
        page_count: files.len() as u32,
        files,
        format: normalized_format,
        dpi,
    })
}

fn publish_image_parts(
    staged: &[(PathBuf, same_file::Handle, uuid::Uuid)],
    outputs: &[PathBuf],
    publish: impl Fn(&Path, &Path) -> AppResult<bool>,
) -> AppResult<()> {
    let mut published: Vec<(PathBuf, &same_file::Handle, uuid::Uuid)> = Vec::new();
    for ((stage, identity, fingerprint), output) in staged.iter().zip(outputs) {
        if let Err(error) = publish(stage, output) {
            let mut rollback_failures = Vec::new();
            for (path, previous_identity, previous_fingerprint) in published.into_iter().rev() {
                if same_file::Handle::from_path(&path).ok().as_ref() == Some(previous_identity)
                    && crate::pdf_engine::renderer::document_id_from_file(&path).ok()
                        == Some(previous_fingerprint)
                {
                    if let Err(remove_error) = fs::remove_file(&path) {
                        rollback_failures.push(format!("{}: {remove_error}", path.display()));
                    }
                } else {
                    rollback_failures
                        .push(format!("{}: changed externally; preserved", path.display()));
                }
            }
            if !rollback_failures.is_empty() {
                return Err(AppError::FileSystem(format!(
                    "{error}; could not remove published image files: {}",
                    rollback_failures.join(", ")
                )));
            }
            return Err(error);
        }
        published.push((output.clone(), identity, *fingerprint));
    }
    Ok(())
}

struct ExportStaging(PathBuf);
impl ExportStaging {
    fn new(parent: &Path, label: &str) -> AppResult<Self> {
        #[cfg(unix)]
        let builder = {
            use std::os::unix::fs::DirBuilderExt;
            let mut private = fs::DirBuilder::new();
            private.mode(0o700);
            private
        };
        #[cfg(not(unix))]
        let builder = fs::DirBuilder::new();
        for _ in 0..10 {
            let path = parent.join(format!(".900pdf-{label}-{}", uuid::Uuid::new_v4()));
            match builder.create(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error.into()),
            }
        }
        Err(AppError::FileSystem(
            "Could not create export staging directory".into(),
        ))
    }
}
impl Drop for ExportStaging {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Extracts all text from a document and writes it to a plain-text file.
///
/// Pages are separated by `\f` (form feed / page break) characters, which are
/// the standard separator in multi-page plain-text exports and are recognized
/// by most text editors.
///
/// # Parameters
///
/// - `state`       — Shared application state.
/// - `doc_id`      — UUID string identifying the open document.
/// - `output_path` — Absolute path for the output `.txt` file.
///
/// # Returns
///
/// The `output_path` string on success.
///
/// # Errors
///
/// - [`AppError::NotFound`]   — `doc_id` is not currently open.
/// - [`AppError::FileSystem`] — Output directory does not exist or is not writable.
/// - [`AppError::PdfEngine`]  — Text extraction failed.
pub fn export_text(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    output_path: String,
) -> AppResult<String> {
    export_text_with_options(state, doc_id, output_path, false)
}

pub fn export_text_with_options(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    output_path: String,
    include_hidden_text: bool,
) -> AppResult<String> {
    export_text_as_format_with_options(
        state,
        doc_id,
        "txt".into(),
        output_path,
        include_hidden_text,
    )
}

/// Write eligible selectable text in a lightweight document format.
pub fn export_text_as_format(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    format: String,
    output_path: String,
) -> AppResult<String> {
    export_text_as_format_with_options(state, doc_id, format, output_path, false)
}

pub fn export_text_as_format_with_options(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    format: String,
    output_path: String,
    include_hidden_text: bool,
) -> AppResult<String> {
    let guard = guard_outputs(Some(&state), &[PathBuf::from(&output_path)], &[])?;
    let handle = get_open_document(&state, &doc_id)?;
    export_text_as_format_for_handle(
        Some(&state),
        &handle,
        &format,
        guard.output_str(0)?,
        include_hidden_text,
    )?;
    Ok(output_path)
}

pub(crate) fn export_text_as_format_for_handle(
    state: Option<&AppState>,
    handle: &DocumentHandle,
    format: &str,
    output_path: &str,
    include_hidden_text: bool,
) -> AppResult<String> {
    validate_output_parent(output_path)?;
    let pending = PendingOutput::capture(Path::new(output_path))?;

    let source = ExportSource::check(state, handle)?;
    let full_text = text_layer::extract_all(handle, include_hidden_text)?;
    let normalized_format = format.to_lowercase();
    let output = match normalized_format.as_str() {
        "txt" => full_text,
        "rtf" => format_as_rtf(&full_text),
        "html" => format_as_html(&full_text),
        "xml" => format_as_xml(&full_text),
        other => {
            return Err(AppError::InvalidInput(format!(
                "Unsupported text export format '{}'. Use txt, rtf, html, or xml.",
                other
            )))
        }
    };

    check_outputs(
        &[PathBuf::from(output_path)],
        &[PathBuf::from(&handle.path)],
    )?;
    let staged = pending.stage(|path| {
        fs::write(path, output.as_bytes())?;
        Ok(())
    })?;
    source.install(staged)?;

    log::info!(
        "export_text_as_format: doc={} format={} → '{}' ({} chars)",
        handle.id,
        normalized_format,
        output_path,
        output.len()
    );

    Ok(output_path.to_string())
}

/// Writes best-effort aligned and delimited tables from selectable text to CSV.
pub fn export_tables_to_csv(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    page_indices: Option<Vec<u32>>,
    output_path: String,
) -> AppResult<TableCsvExportResult> {
    export_tables_to_csv_with_options(state, doc_id, page_indices, output_path, false)
}

pub fn export_tables_to_csv_with_options(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    page_indices: Option<Vec<u32>>,
    output_path: String,
    include_hidden_text: bool,
) -> AppResult<TableCsvExportResult> {
    let guard = guard_outputs(Some(&state), &[PathBuf::from(&output_path)], &[])?;
    let handle = get_open_document(&state, &doc_id)?;
    let mut result = export_tables_to_csv_for_handle(
        Some(&state),
        &handle,
        page_indices.as_deref(),
        guard.output_str(0)?,
        include_hidden_text,
    )?;
    result.output_path = output_path;
    Ok(result)
}

pub(crate) fn export_tables_to_csv_for_handle(
    state: Option<&AppState>,
    handle: &DocumentHandle,
    page_indices: Option<&[u32]>,
    output_path: &str,
    include_hidden_text: bool,
) -> AppResult<TableCsvExportResult> {
    validate_output_parent(output_path)?;
    let pending = PendingOutput::capture(Path::new(output_path))?;

    let source = ExportSource::check(state, handle)?;
    let page_count = document_page_count(handle)?;
    let selected_pages = resolve_page_indices(page_count, page_indices)?;
    let candidates = extract_table_candidates(handle, &selected_pages, include_hidden_text)?;
    let csv = table_candidates_to_csv(&candidates.rows);
    check_outputs(
        &[PathBuf::from(output_path)],
        &[PathBuf::from(&handle.path)],
    )?;
    let staged = pending.stage(|path| {
        fs::write(path, &csv)?;
        Ok(())
    })?;
    source.install(staged)?;

    Ok(TableCsvExportResult {
        output_path: output_path.to_string(),
        page_count: selected_pages.len() as u32,
        table_count: candidates.table_count,
        row_count: candidates.rows.len() as u32,
        best_effort: true,
        heuristic: "Detects clearly aligned rows and rows separated by pipes, tabs, or repeated spaces. Review detected rows and pages with no detected table.".into(),
        pages_without_tables: candidates.pages_without_tables,
    })
}

/// Converts PNG/JPEG images to a simple local PDF, one image per page.
#[tauri::command]
pub fn convert_images_to_pdf(
    state: tauri::State<'_, AppState>,
    input_paths: Vec<String>,
    output_path: String,
) -> AppResult<PdfFileConversionResult> {
    validate_output_parent(&output_path)?;
    if input_paths.is_empty() {
        return Err(AppError::InvalidInput(
            "At least one image file is required".to_string(),
        ));
    }
    if input_paths.len() > MAX_IMPORT_FILES {
        return Err(AppError::InvalidInput(format!(
            "Image to PDF conversion cannot exceed {} input files",
            MAX_IMPORT_FILES
        )));
    }
    let inputs = input_paths.iter().map(PathBuf::from).collect::<Vec<_>>();
    let guard = guard_outputs(Some(&state), &[PathBuf::from(&output_path)], &inputs)?;
    let pending = PendingOutput::capture(guard.output(0))?;

    let mut pages = Vec::with_capacity(input_paths.len());
    for input_path in &input_paths {
        let image_path = validate_image_source_path(input_path)?;
        let image = decode_image_source(&image_path)?;
        pages.push(image_to_pdf_page(image)?);
    }

    pending.write(|path| save_image_pages_as_pdf(&pages, path))?;
    Ok(PdfFileConversionResult {
        output_path,
        page_count: pages.len() as u32,
        source_count: input_paths.len() as u32,
        warnings: Vec::new(),
    })
}

/// Converts a plain text, Markdown, or HTML file into a simple text PDF.
#[tauri::command]
pub fn convert_text_file_to_pdf(
    state: tauri::State<'_, AppState>,
    input_path: String,
    input_format: String,
    output_path: String,
) -> AppResult<PdfFileConversionResult> {
    validate_output_parent(&output_path)?;
    let source_path = validate_text_like_source_path(&input_path)?;
    let guard = guard_outputs(
        Some(&state),
        &[PathBuf::from(&output_path)],
        std::slice::from_ref(&source_path),
    )?;
    let normalized_format = normalize_text_input_format(&input_format, &source_path)?;
    let pending = PendingOutput::capture(guard.output(0))?;
    let raw = fs::read_to_string(&source_path).map_err(|error| {
        if error.kind() == std::io::ErrorKind::InvalidData {
            return AppError::InvalidInput(
                "Text conversion requires UTF-8. Save the source as UTF-8 and try again.".into(),
            );
        }
        AppError::FileSystem(format!(
            "Failed to read text conversion source '{}': {}",
            input_path, error
        ))
    })?;
    let raw = raw.strip_prefix('\u{FEFF}').unwrap_or(&raw);
    let text = match normalized_format.as_str() {
        "html" => Cow::Owned(strip_html_to_text(raw)?),
        "markdown" => Cow::Owned(strip_markdown_to_text(raw)?),
        _ => Cow::Borrowed(raw),
    };
    let lines = encode_text_pdf_lines(&text)?;
    let page_count = pending.write(|path| save_text_pages_as_pdf(&lines, path))?;
    let mut warnings = Vec::new();
    if normalized_format == "html" || normalized_format == "markdown" {
        warnings.push(format!(
            "{normalized_format} input was converted as stripped plain text; CSS, images, links, and layout are not rendered."
        ));
    }

    Ok(PdfFileConversionResult {
        output_path,
        page_count: page_count as u32,
        source_count: 1,
        warnings,
    })
}

/// Rewrites the open PDF with lossless object pruning and stream compression.
#[tauri::command]
pub fn optimize_pdf_lossless(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    output_path: String,
) -> AppResult<PdfOptimizationResult> {
    let guard = guard_outputs(Some(&state), &[PathBuf::from(&output_path)], &[])?;
    let handle = get_open_document(&state, &doc_id)?;
    check_outputs(
        &[guard.output(0).to_path_buf()],
        &[PathBuf::from(&handle.path)],
    )?;
    let pending = PendingOutput::capture(guard.output(0))?;
    let (document, before_bytes) = load_open_unencrypted_pdf_with_size(&handle)?;
    write_optimized_pdf(document, before_bytes, pending, output_path)
}

pub(crate) fn optimize_pdf_lossless_file(
    input_path: &str,
    output_path: &str,
) -> AppResult<PdfOptimizationResult> {
    let source_path = crate::commands::path_validation::validate_pdf_source_path(input_path)?;
    validate_output_parent(output_path)?;
    check_outputs(
        &[PathBuf::from(output_path)],
        std::slice::from_ref(&source_path),
    )?;
    let pending = PendingOutput::capture(Path::new(output_path))?;

    let before_bytes = fs::metadata(&source_path)
        .map_err(|e| {
            AppError::FileSystem(format!(
                "Failed to read source PDF metadata '{}': {}",
                input_path, e
            ))
        })?
        .len();

    let document = load_unencrypted_pdf_for_write(&source_path)?;
    write_optimized_pdf(document, before_bytes, pending, output_path.to_owned())
}

fn write_optimized_pdf(
    mut document: LopdfDocument,
    before_bytes: u64,
    pending: PendingOutput<'_>,
    output_path: String,
) -> AppResult<PdfOptimizationResult> {
    let destination = pending.path();
    document.renumber_objects();
    let _ = document.prune_objects();
    document.compress();
    pending.write(|path| {
        document.save(path).map_err(|e| {
            AppError::FileSystem(format!(
                "Failed to save optimized PDF to '{}': {:?}",
                output_path, e
            ))
        })?;
        Ok(())
    })?;

    let after_bytes = fs::metadata(destination)
        .map_err(|e| {
            AppError::FileSystem(format!(
                "Failed to read optimized PDF metadata '{}': {}",
                output_path, e
            ))
        })?
        .len();

    Ok(PdfOptimizationResult {
        output_path,
        quality: "lossless".to_string(),
        before_bytes,
        after_bytes,
        bytes_saved: before_bytes as i64 - after_bytes as i64,
        supported: true,
        warnings: vec![
            "Lossless optimization does not downsample images or change visual quality."
                .to_string(),
        ],
    })
}

/// Save visible selectable text in a new editable DOCX.
pub fn export_pdf_to_docx(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    output_path: String,
) -> AppResult<DocxExportResult> {
    export_pdf_to_docx_with_options(state, doc_id, output_path, false)
}

/// Save an editable DOCX with optional inclusion of the existing hidden text layer.
pub fn export_pdf_to_docx_with_options(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    output_path: String,
    include_hidden_text: bool,
) -> AppResult<DocxExportResult> {
    docx::export(&state, &doc_id, output_path, include_hidden_text, None)
}

/// Save an editable DOCX, using offline OCR only on pages without a text layer.
pub fn export_pdf_to_docx_with_ocr(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    output_path: String,
    include_hidden_text: bool,
    ocr_language: String,
    job: &SearchablePdfJob<'_>,
) -> AppResult<DocxExportResult> {
    export_pdf_to_docx_with_recognition(
        state,
        doc_id,
        output_path,
        include_hidden_text,
        ocr_language,
        job,
        false,
    )
}

/// Save an editable DOCX with offline recognition of scans, including mixed pages.
pub fn export_pdf_to_docx_with_mixed_ocr(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    output_path: String,
    include_hidden_text: bool,
    ocr_language: String,
    job: &SearchablePdfJob<'_>,
) -> AppResult<DocxExportResult> {
    export_pdf_to_docx_with_recognition(
        state,
        doc_id,
        output_path,
        include_hidden_text,
        ocr_language,
        job,
        true,
    )
}

fn export_pdf_to_docx_with_recognition(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    output_path: String,
    include_hidden_text: bool,
    ocr_language: String,
    job: &SearchablePdfJob<'_>,
    recognize_mixed_pages: bool,
) -> AppResult<DocxExportResult> {
    let result = (|| {
        job.check()?;
        validate_docx_ocr_language(&ocr_language)?;
        docx::export(
            &state,
            &doc_id,
            output_path,
            include_hidden_text,
            Some(docx::OcrRequest {
                language: &ocr_language,
                job,
                recognize_mixed_pages,
            }),
        )
    })();
    if job.finish() {
        return Err(AppError::InvalidInput("Word export canceled.".into()));
    }
    result
}

fn docx_ocr_options(
    language: Option<String>,
    job_id: Option<String>,
    recognize_mixed_pages: Option<bool>,
) -> AppResult<Option<(String, String)>> {
    match (language, job_id) {
        (None, None) if recognize_mixed_pages.is_none() => Ok(None),
        (Some(language), Some(job_id)) => {
            validate_docx_ocr_language(&language)?;
            validate_ocr_job_id(&job_id)?;
            Ok(Some((language, job_id)))
        }
        _ => Err(AppError::InvalidInput(
            "Word OCR requires an OCR language and a job ID.".into(),
        )),
    }
}

fn validate_ocr_job_id(job_id: &str) -> AppResult<()> {
    if !uuid::Uuid::parse_str(job_id)
        .is_ok_and(|id| id.hyphenated().to_string().eq_ignore_ascii_case(job_id))
    {
        return Err(AppError::InvalidInput("OCR job ID must be a UUID.".into()));
    }
    Ok(())
}

pub(crate) mod ipc {
    use tauri::ipc::{InvokeBody, Request};
    use tauri::{Manager, State};

    use super::review::{save_reviewed_tables_as, ReviewFormat};

    use super::{
        AppResult, AppState, DocxExportResult, TableCsvExportResult, TableReviewOptions,
        TableReviewPreview,
    };
    use crate::commands::ocr::new_searchable_pdf_event_job;

    #[tauri::command(async)]
    pub(crate) fn export_text(
        state: State<'_, AppState>,
        doc_id: String,
        output_path: String,
        include_hidden_text: Option<bool>,
    ) -> AppResult<String> {
        super::export_text_with_options(
            state,
            doc_id,
            output_path,
            include_hidden_text.unwrap_or_default(),
        )
    }

    #[tauri::command(async)]
    pub(crate) fn export_text_as_format(
        state: State<'_, AppState>,
        doc_id: String,
        format: String,
        output_path: String,
        include_hidden_text: Option<bool>,
    ) -> AppResult<String> {
        super::export_text_as_format_with_options(
            state,
            doc_id,
            format,
            output_path,
            include_hidden_text.unwrap_or_default(),
        )
    }

    #[tauri::command(async)]
    pub(crate) fn export_tables_to_csv(
        state: State<'_, AppState>,
        doc_id: String,
        page_indices: Option<Vec<u32>>,
        output_path: String,
        include_hidden_text: Option<bool>,
    ) -> AppResult<TableCsvExportResult> {
        super::export_tables_to_csv_with_options(
            state,
            doc_id,
            page_indices,
            output_path,
            include_hidden_text.unwrap_or_default(),
        )
    }

    #[tauri::command]
    pub(crate) async fn preview_pdf_tables(
        app: tauri::AppHandle,
        doc_id: String,
        job_id: String,
        ocr_language: Option<String>,
        recognize_mixed_pages: Option<bool>,
        include_hidden_text: Option<bool>,
    ) -> AppResult<TableReviewPreview> {
        super::validate_ocr_job_id(&job_id)?;
        tauri::async_runtime::spawn_blocking(move || {
            let job = new_searchable_pdf_event_job(&app, &job_id)?;
            let options = TableReviewOptions {
                ocr_language: ocr_language.as_deref(),
                recognize_mixed_pages,
                include_hidden_text: include_hidden_text.unwrap_or_default(),
            };
            super::preview_pdf_tables(app.state(), doc_id, options, &job)
        })
        .await
        .map_err(|_| super::AppError::PdfEngine("Table review worker stopped.".into()))?
    }

    #[tauri::command]
    #[allow(clippy::too_many_arguments)] // A flat IPC contract shares the preview options.
    pub(crate) async fn save_reviewed_tables(
        app: tauri::AppHandle,
        doc_id: String,
        job_id: String,
        ocr_language: Option<String>,
        recognize_mixed_pages: Option<bool>,
        include_hidden_text: Option<bool>,
        output_path: String,
        expected: TableReviewPreview,
        request: Request<'_>,
    ) -> AppResult<()> {
        let format = review_output_format(request.body())?;
        super::validate_ocr_job_id(&job_id)?;
        tauri::async_runtime::spawn_blocking(move || {
            let job = new_searchable_pdf_event_job(&app, &job_id)?;
            let options = TableReviewOptions {
                ocr_language: ocr_language.as_deref(),
                recognize_mixed_pages,
                include_hidden_text: include_hidden_text.unwrap_or_default(),
            };
            save_reviewed_tables_as(
                app.state(),
                doc_id,
                output_path,
                &expected,
                options,
                &job,
                format,
            )
        })
        .await
        .map_err(|_| super::AppError::PdfEngine("Table review worker stopped.".into()))?
    }

    fn review_output_format(body: &InvokeBody) -> AppResult<ReviewFormat> {
        // Option<String> would conflate an explicit null with an omitted field.
        let format = match body {
            InvokeBody::Json(serde_json::Value::Object(args)) => args
                .get("format")
                .map_or(Some("csv"), serde_json::Value::as_str),
            _ => None,
        };
        match format {
            Some("csv") => Ok(ReviewFormat::Csv),
            Some("xlsx") => Ok(ReviewFormat::Xlsx),
            _ => Err(super::AppError::InvalidInput(
                "Table export format must be csv or xlsx.".into(),
            )),
        }
    }

    #[cfg(test)]
    #[test]
    fn validates_optional_table_export_format() {
        use serde_json::json;

        for (body, expected) in [
            (json!({}), ReviewFormat::Csv),
            (json!({"format": "csv"}), ReviewFormat::Csv),
            (json!({"format": "xlsx"}), ReviewFormat::Xlsx),
        ] {
            assert_eq!(
                review_output_format(&InvokeBody::Json(body)).unwrap(),
                expected
            );
        }
        for value in [
            json!(null),
            json!("pdf"),
            json!("XLSX"),
            json!(1),
            json!([]),
        ] {
            assert!(review_output_format(&InvokeBody::Json(json!({"format": value}))).is_err());
        }
    }

    #[tauri::command]
    pub(crate) async fn export_pdf_to_docx(
        app: tauri::AppHandle,
        doc_id: String,
        output_path: String,
        include_hidden_text: Option<bool>,
        ocr_language: Option<String>,
        job_id: Option<String>,
        recognize_mixed_pages: Option<bool>,
    ) -> AppResult<DocxExportResult> {
        let ocr = super::docx_ocr_options(ocr_language, job_id, recognize_mixed_pages)?;
        tauri::async_runtime::spawn_blocking(move || {
            let include_hidden_text = include_hidden_text.unwrap_or_default();
            if let Some((language, job_id)) = ocr {
                let job = new_searchable_pdf_event_job(&app, &job_id)?;
                super::export_pdf_to_docx_with_recognition(
                    app.state(),
                    doc_id,
                    output_path,
                    include_hidden_text,
                    language,
                    &job,
                    recognize_mixed_pages.unwrap_or_default(),
                )
            } else {
                super::export_pdf_to_docx_with_options(
                    app.state(),
                    doc_id,
                    output_path,
                    include_hidden_text,
                )
            }
        })
        .await
        .map_err(|_| super::AppError::PdfEngine("Word export worker stopped.".into()))?
    }
}

fn format_as_rtf(text: &str) -> String {
    let escaped = text
        .replace('\\', "\\\\")
        .replace('{', "\\{")
        .replace('}', "\\}")
        .replace('\n', "\\par\n");
    format!("{{\\rtf1\\ansi\n{}\\par\n}}", escaped)
}

fn format_as_html(text: &str) -> String {
    format!(
        "<!doctype html>\n<html><head><meta charset=\"utf-8\"><title>PDF text export</title></head><body><pre>{}</pre></body></html>\n",
        escape_markup(text)
    )
}

fn format_as_xml(text: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<document><text>{}</text></document>\n",
        escape_markup(text)
    )
}

fn escape_markup(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn normalize_image_export_format(format: &str) -> AppResult<(ImageFormat, String, &'static str)> {
    match format.to_lowercase().as_str() {
        "png" => Ok((ImageFormat::Png, "png".to_string(), "png")),
        "jpeg" | "jpg" => Ok((ImageFormat::Jpeg, "jpeg".to_string(), "jpg")),
        "tiff" | "tif" => Ok((ImageFormat::Tiff, "tiff".to_string(), "tiff")),
        other => Err(AppError::InvalidInput(format!(
            "Unsupported image format '{}'. Use 'png', 'jpeg' or 'tiff'.",
            other
        ))),
    }
}

fn stage_page_image<'a>(
    engine: &PdfEngine,
    handle: &DocumentHandle,
    page_index: u32,
    dpi: f32,
    image_format: ImageFormat,
    format_label: &str,
    pending: PendingOutput<'a>,
) -> AppResult<StagedOutput<'a>> {
    let output_path = pending.path();
    let base64_bytes = engine.render_page(handle, page_index, dpi)?;
    let base64_str = String::from_utf8(base64_bytes)
        .map_err(|_| AppError::PdfEngine("Rendered page is not valid UTF-8 base64".to_string()))?;
    let png_bytes = decode_standard(&base64_str)
        .map_err(|e| AppError::PdfEngine(format!("Failed to decode base64 PNG: {}", e)))?;
    let image = image::load_from_memory_with_format(&png_bytes, ImageFormat::Png)
        .map_err(|e| AppError::PdfEngine(format!("Failed to decode rendered PNG: {}", e)))?;

    check_outputs(&[output_path.to_path_buf()], &[PathBuf::from(&handle.path)])?;
    pending.stage(|stage| {
        let file = fs::File::create(stage).map_err(|e| {
            AppError::FileSystem(format!(
                "Failed to create output file '{}': {}",
                output_path.display(),
                e
            ))
        })?;

        let mut writer = std::io::BufWriter::new(file);
        image.write_to(&mut writer, image_format).map_err(|e| {
            AppError::FileSystem(format!(
                "Failed to write {} image to '{}': {}",
                format_label,
                output_path.display(),
                e
            ))
        })?;
        writer.flush()?;
        Ok(())
    })
}

fn document_page_count(handle: &DocumentHandle) -> AppResult<u32> {
    handle.page_count()
}

fn resolve_page_indices(page_count: u32, page_indices: Option<&[u32]>) -> AppResult<Vec<u32>> {
    if page_count == 0 {
        return Err(AppError::InvalidInput(
            "Document does not contain any pages".to_string(),
        ));
    }

    match page_indices {
        Some(indices) => {
            if indices.is_empty() {
                return Err(AppError::InvalidInput(
                    "At least one page must be selected".to_string(),
                ));
            }
            let mut selected = std::collections::BTreeSet::new();
            for &page_index in indices {
                if page_index >= page_count {
                    return Err(AppError::InvalidInput(format!(
                        "Page index {} is out of range for {} pages",
                        page_index, page_count
                    )));
                }
                selected.insert(page_index);
            }
            Ok(selected.into_iter().collect())
        }
        None => Ok((0..page_count).collect()),
    }
}

fn sanitize_batch_prefix(prefix: Option<&str>) -> String {
    let sanitized: String = prefix
        .unwrap_or(DEFAULT_IMAGE_BATCH_PREFIX)
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
                ch
            } else if ch.is_whitespace() {
                '_'
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = sanitized.trim_matches(['_', '-']).to_string();
    if trimmed.is_empty() {
        DEFAULT_IMAGE_BATCH_PREFIX.to_string()
    } else {
        trimmed
    }
}

fn path_to_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[derive(Default)]
struct TableCandidates {
    rows: Vec<TableCandidate>,
    table_count: u32,
    pages_without_tables: Vec<u32>,
}

fn extract_table_candidates(
    handle: &DocumentHandle,
    selected_pages: &[u32],
    include_hidden_text: bool,
) -> AppResult<TableCandidates> {
    let mut candidates = TableCandidates::default();
    let mut has_text = false;
    let mut excluded_hidden_text = false;

    for &page_index in selected_pages {
        let page = docx::extract_csv_tables(handle, page_index, include_hidden_text)?;
        has_text |= page.has_text;
        excluded_hidden_text |= page.excluded_hidden_text;
        if page.tables.is_empty() {
            candidates.pages_without_tables.push(page_index + 1);
        } else {
            candidates.table_count += page.tables.len() as u32;
            append_csv_rows(&mut candidates.rows, page_index, page.tables);
        }
    }

    if !has_text {
        return Err(AppError::InvalidInput(
            text_layer::no_text_reason(excluded_hidden_text).into(),
        ));
    }
    Ok(candidates)
}

fn append_csv_rows(
    output: &mut Vec<TableCandidate>,
    page_index: u32,
    tables: Vec<Vec<Vec<String>>>,
) {
    for (table_offset, rows) in tables.into_iter().enumerate() {
        for (row_offset, columns) in rows.into_iter().enumerate() {
            output.push(TableCandidate {
                page_index,
                table_index: table_offset as u32 + 1,
                row_index: row_offset as u32 + 1,
                columns,
            });
        }
    }
}

fn parse_table_row(line: &str) -> Option<Vec<String>> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }

    let columns = if trimmed.contains('|') {
        trimmed
            .trim_matches('|')
            .split('|')
            .map(|column| column.trim().to_string())
            .collect::<Vec<_>>()
    } else if trimmed.contains('\t') {
        trimmed
            .split('\t')
            .map(|column| column.trim().to_string())
            .collect::<Vec<_>>()
    } else {
        split_repeated_space_columns(trimmed)
    };

    let non_empty = columns.iter().filter(|column| !column.is_empty()).count();
    (columns.len() >= 2 && non_empty >= 2).then_some(columns)
}

fn split_repeated_space_columns(line: &str) -> Vec<String> {
    let mut columns = Vec::new();
    let mut current = String::new();
    let mut spaces = 0_usize;

    for ch in line.chars() {
        if ch == ' ' {
            spaces += 1;
            continue;
        }

        if spaces >= 2 {
            let value = current.trim();
            if !value.is_empty() {
                columns.push(value.to_string());
            }
            current.clear();
        } else {
            for _ in 0..spaces {
                current.push(' ');
            }
        }
        spaces = 0;
        current.push(ch);
    }

    if spaces < 2 {
        for _ in 0..spaces {
            current.push(' ');
        }
    }
    let value = current.trim();
    if !value.is_empty() {
        columns.push(value.to_string());
    }

    columns
}

fn table_candidates_to_csv(tables: &[TableCandidate]) -> String {
    let max_columns = tables
        .iter()
        .map(|row| row.columns.len())
        .max()
        .unwrap_or(0);
    let mut lines = Vec::new();
    let mut header = vec!["page".to_string(), "table".to_string(), "row".to_string()];
    for column_index in 0..max_columns {
        header.push(format!("column_{}", column_index + 1));
    }
    lines.push(header.join(","));

    for row in tables {
        let mut fields = vec![
            (row.page_index + 1).to_string(),
            row.table_index.to_string(),
            row.row_index.to_string(),
        ];
        for column_index in 0..max_columns {
            fields.push(
                row.columns
                    .get(column_index)
                    .map(|value| csv_field(value))
                    .unwrap_or_default(),
            );
        }
        lines.push(fields.join(","));
    }

    format!("{}\n", lines.join("\n"))
}

fn csv_field(value: &str) -> String {
    if value.contains(',') || value.contains('"') || value.contains('\n') || value.contains('\r') {
        format!("\"{}\"", value.replace('"', "\"\""))
    } else {
        value.to_string()
    }
}

// Image export codecs must not silently expand the input formats for signatures
// or direct edits. Both can receive raw bytes without a filename.
pub(super) fn decode_overlay_image(bytes: &[u8], label: &str) -> AppResult<DynamicImage> {
    let format = match image::guess_format(bytes) {
        Ok(format @ (ImageFormat::Png | ImageFormat::Jpeg)) => format,
        _ => {
            return Err(AppError::InvalidInput(format!(
                "{label} image must be PNG or JPEG"
            )))
        }
    };
    image::load_from_memory_with_format(bytes, format)
        .map_err(|e| AppError::InvalidInput(format!("{label} image could not be decoded: {e}")))
}

fn decode_image_source(path: &Path) -> AppResult<DynamicImage> {
    let bytes = fs::read(path).map_err(|e| {
        AppError::FileSystem(format!("Failed to read image '{}': {}", path.display(), e))
    })?;
    let format = image_format_from_extension(path)?;
    image::load_from_memory_with_format(&bytes, format).map_err(|e| {
        AppError::InvalidInput(format!(
            "Image '{}' could not be decoded as PNG/JPEG: {}",
            path.display(),
            e
        ))
    })
}

fn image_format_from_extension(path: &Path) -> AppResult<ImageFormat> {
    match path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("")
        .to_lowercase()
        .as_str()
    {
        "png" => Ok(ImageFormat::Png),
        "jpg" | "jpeg" => Ok(ImageFormat::Jpeg),
        extension => Err(AppError::InvalidInput(format!(
            "Unsupported image extension '{}'",
            extension
        ))),
    }
}

fn image_to_pdf_page(image: DynamicImage) -> AppResult<PdfImagePage> {
    let rgba = image.to_rgba8();
    let (width, height) = rgba.dimensions();
    if width == 0 || height == 0 {
        return Err(AppError::InvalidInput(
            "Image must have positive dimensions".to_string(),
        ));
    }

    let mut rgb = Vec::with_capacity((width * height * 3) as usize);
    for pixel in rgba.pixels() {
        let alpha = pixel[3] as u16;
        for channel in [pixel[0], pixel[1], pixel[2]] {
            let blended = (u16::from(channel) * alpha + 255 * (255 - alpha) + 127) / 255;
            rgb.push(blended as u8);
        }
    }

    Ok(PdfImagePage { width, height, rgb })
}

fn save_image_pages_as_pdf(pages: &[PdfImagePage], output_path: &Path) -> AppResult<()> {
    if pages.is_empty() {
        return Err(AppError::InvalidInput(
            "At least one PDF page is required".to_string(),
        ));
    }

    let mut document = LopdfDocument::with_version("1.5");
    let pages_id = document.new_object_id();
    let mut kids = Vec::with_capacity(pages.len());

    for page in pages {
        let mut image_stream = Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Image",
                "Width" => page.width as i64,
                "Height" => page.height as i64,
                "ColorSpace" => "DeviceRGB",
                "BitsPerComponent" => 8,
            },
            page.rgb.clone(),
        );
        image_stream
            .compress()
            .map_err(|e| map_lopdf_error("Failed to compress image stream", e))?;
        let image_id = document.add_object(image_stream);

        let (draw_width, draw_height, draw_x, draw_y) =
            fit_image_in_letter_page(page.width, page.height);
        let content = format!(
            "q\n{} 0 0 {} {} {} cm\n/Im1 Do\nQ\n",
            fmt_pdf(draw_width),
            fmt_pdf(draw_height),
            fmt_pdf(draw_x),
            fmt_pdf(draw_y)
        );
        let content_id = document.add_object(Stream::new(Dictionary::new(), content.into_bytes()));
        let page_id = document.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "MediaBox" => pdf_box_object([0.0, 0.0, LETTER_WIDTH_PT, LETTER_HEIGHT_PT]),
            "CropBox" => pdf_box_object([0.0, 0.0, LETTER_WIDTH_PT, LETTER_HEIGHT_PT]),
            "Resources" => dictionary! {
                "XObject" => dictionary! {
                    "Im1" => LopdfObject::Reference(image_id),
                },
            },
            "Contents" => content_id,
        });
        kids.push(LopdfObject::Reference(page_id));
    }

    write_pdf_page_tree(document, pages_id, kids, output_path)
}

fn fit_image_in_letter_page(width: u32, height: u32) -> (f64, f64, f64, f64) {
    let max_width = LETTER_WIDTH_PT - PDF_MARGIN_PT * 2.0;
    let max_height = LETTER_HEIGHT_PT - PDF_MARGIN_PT * 2.0;
    let image_aspect = f64::from(width) / f64::from(height);
    let box_aspect = max_width / max_height;
    let (draw_width, draw_height) = if image_aspect > box_aspect {
        (max_width, max_width / image_aspect)
    } else {
        (max_height * image_aspect, max_height)
    };
    let draw_x = (LETTER_WIDTH_PT - draw_width) / 2.0;
    let draw_y = (LETTER_HEIGHT_PT - draw_height) / 2.0;
    (draw_width, draw_height, draw_x, draw_y)
}

fn normalize_text_input_format(format: &str, source_path: &Path) -> AppResult<String> {
    let requested = if format.trim().is_empty() {
        source_path
            .extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or("")
            .to_lowercase()
    } else {
        format.trim().to_lowercase()
    };

    match requested.as_str() {
        "txt" | "text" => Ok("txt".to_string()),
        "md" | "markdown" => Ok("markdown".to_string()),
        "html" | "htm" => Ok("html".to_string()),
        other => Err(AppError::InvalidInput(format!(
            "Unsupported text-to-PDF input format '{}'. Use txt, markdown, or html.",
            other
        ))),
    }
}

fn strip_html_to_text(html: &str) -> AppResult<String> {
    let without_script = Regex::new("(?is)<(script|style)[^>]*>.*?</(script|style)>")
        .map_err(|e| AppError::PdfEngine(format!("Failed to compile HTML stripper: {e}")))?
        .replace_all(html, "");
    let with_breaks = Regex::new("(?i)</?(p|div|br|li|tr|h[1-6])[^>]*>")
        .map_err(|e| AppError::PdfEngine(format!("Failed to compile HTML block stripper: {e}")))?
        .replace_all(&without_script, "\n");
    let without_tags = Regex::new("(?is)<[^>]+>")
        .map_err(|e| AppError::PdfEngine(format!("Failed to compile HTML tag stripper: {e}")))?
        .replace_all(&with_breaks, "");
    decode_html_entities(&without_tags)
}

fn strip_markdown_to_text(markdown: &str) -> AppResult<String> {
    let link_regex = Regex::new(r"\[([^\]]+)\]\([^)]+\)")
        .map_err(|e| AppError::PdfEngine(format!("Failed to compile Markdown stripper: {e}")))?;
    let mut output = String::new();
    for line in markdown.lines() {
        let mut value = line.trim_start_matches([' ', '\t']).to_string();
        if value.starts_with("```") {
            continue;
        }
        value = value
            .trim_start_matches('#')
            .trim_start_matches('>')
            .trim_start_matches([' ', '\t'])
            .to_string();
        for marker in ["- ", "* ", "+ "] {
            if value.starts_with(marker) {
                value = value[marker.len()..].to_string();
                break;
            }
        }
        let linked = link_regex.replace_all(&value, "$1");
        output.push_str(&linked.replace(['`', '*', '_'], ""));
        output.push('\n');
    }
    Ok(output)
}

fn decode_html_entities(value: &str) -> AppResult<String> {
    // Numeric references can omit their semicolon. Keep requiring it for named references
    // so literal ampersands, including those in query strings, stay intact.
    let entity_regex = Regex::new(r"&(?:[A-Za-z][A-Za-z0-9]*;|#(?:[0-9]+|[xX][0-9a-fA-F]+);?)")
        .map_err(|error| {
            AppError::PdfEngine(format!("Failed to compile HTML entity decoder: {error}"))
        })?;
    let mut decoded = String::new();
    let mut end = 0;
    for entity in entity_regex.find_iter(value) {
        decoded.push_str(&value[end..entity.start()]);
        let contents = entity.as_str()[1..].trim_end_matches(';');
        let character = if let Some(digits) = contents.strip_prefix('#') {
            let code = if let Some(hex) = digits.strip_prefix(['x', 'X']) {
                u32::from_str_radix(hex, 16)
            } else {
                digits.parse()
            };
            code.ok().and_then(char::from_u32).ok_or_else(|| {
                AppError::InvalidInput(
                    "The HTML contains an invalid numeric character reference.".into(),
                )
            })?
        } else {
            named_html_entity(contents).ok_or_else(|| {
                AppError::InvalidInput(format!(
                    "Simple PDF conversion cannot render the HTML character reference {}. Use a PDF export tool with an HTML renderer.",
                    entity.as_str()
                ))
            })?
        };
        decoded.push(character);
        end = entity.end();
    }
    decoded.push_str(&value[end..]);
    Ok(decoded)
}

fn named_html_entity(name: &str) -> Option<char> {
    // Decode the single-character HTML names that the WinAnsi font can display.
    Some(match name {
        "Tab" => '\t',
        "NewLine" => '\n',
        "excl" => '!',
        "QUOT" | "quot" => '"',
        "num" => '#',
        "dollar" => '$',
        "percnt" => '%',
        "AMP" | "amp" => '&',
        "apos" => '\'',
        "lpar" => '(',
        "rpar" => ')',
        "ast" | "midast" => '*',
        "plus" => '+',
        "comma" => ',',
        "period" => '.',
        "sol" => '/',
        "colon" => ':',
        "semi" => ';',
        "LT" | "lt" => '<',
        "equals" => '=',
        "GT" | "gt" => '>',
        "quest" => '?',
        "commat" => '@',
        "lbrack" | "lsqb" => '[',
        "bsol" => '\\',
        "rbrack" | "rsqb" => ']',
        "Hat" => '^',
        "UnderBar" | "lowbar" => '_',
        "DiacriticalGrave" | "grave" => '`',
        "lbrace" | "lcub" => '{',
        "VerticalLine" | "verbar" | "vert" => '|',
        "rbrace" | "rcub" => '}',
        // The stripped-HTML format treats nonbreaking spaces as word spacing.
        "NonBreakingSpace" | "nbsp" => ' ',
        "iexcl" => '¡',
        "cent" => '¢',
        "pound" => '£',
        "curren" => '¤',
        "yen" => '¥',
        "brvbar" => '¦',
        "sect" => '§',
        "Dot" | "DoubleDot" | "die" | "uml" => '¨',
        "COPY" | "copy" => '©',
        "ordf" => 'ª',
        "laquo" => '«',
        "not" => '¬',
        "REG" | "circledR" | "reg" => '®',
        "macr" | "strns" => '¯',
        "deg" => '°',
        "PlusMinus" | "plusmn" | "pm" => '±',
        "sup2" => '²',
        "sup3" => '³',
        "DiacriticalAcute" | "acute" => '´',
        "micro" => 'µ',
        "para" => '¶',
        "CenterDot" | "centerdot" | "middot" => '·',
        "Cedilla" | "cedil" => '¸',
        "sup1" => '¹',
        "ordm" => 'º',
        "raquo" => '»',
        "frac14" => '¼',
        "frac12" | "half" => '½',
        "frac34" => '¾',
        "iquest" => '¿',
        "Agrave" => 'À',
        "Aacute" => 'Á',
        "Acirc" => 'Â',
        "Atilde" => 'Ã',
        "Auml" => 'Ä',
        "Aring" | "angst" => 'Å',
        "AElig" => 'Æ',
        "Ccedil" => 'Ç',
        "Egrave" => 'È',
        "Eacute" => 'É',
        "Ecirc" => 'Ê',
        "Euml" => 'Ë',
        "Igrave" => 'Ì',
        "Iacute" => 'Í',
        "Icirc" => 'Î',
        "Iuml" => 'Ï',
        "ETH" => 'Ð',
        "Ntilde" => 'Ñ',
        "Ograve" => 'Ò',
        "Oacute" => 'Ó',
        "Ocirc" => 'Ô',
        "Otilde" => 'Õ',
        "Ouml" => 'Ö',
        "times" => '×',
        "Oslash" => 'Ø',
        "Ugrave" => 'Ù',
        "Uacute" => 'Ú',
        "Ucirc" => 'Û',
        "Uuml" => 'Ü',
        "Yacute" => 'Ý',
        "THORN" => 'Þ',
        "szlig" => 'ß',
        "agrave" => 'à',
        "aacute" => 'á',
        "acirc" => 'â',
        "atilde" => 'ã',
        "auml" => 'ä',
        "aring" => 'å',
        "aelig" => 'æ',
        "ccedil" => 'ç',
        "egrave" => 'è',
        "eacute" => 'é',
        "ecirc" => 'ê',
        "euml" => 'ë',
        "igrave" => 'ì',
        "iacute" => 'í',
        "icirc" => 'î',
        "iuml" => 'ï',
        "eth" => 'ð',
        "ntilde" => 'ñ',
        "ograve" => 'ò',
        "oacute" => 'ó',
        "ocirc" => 'ô',
        "otilde" => 'õ',
        "ouml" => 'ö',
        "div" | "divide" => '÷',
        "oslash" => 'ø',
        "ugrave" => 'ù',
        "uacute" => 'ú',
        "ucirc" => 'û',
        "uuml" => 'ü',
        "yacute" => 'ý',
        "thorn" => 'þ',
        "yuml" => 'ÿ',
        "OElig" => 'Œ',
        "oelig" => 'œ',
        "Scaron" => 'Š',
        "scaron" => 'š',
        "Yuml" => 'Ÿ',
        "Zcaron" => 'Ž',
        "zcaron" => 'ž',
        "fnof" => 'ƒ',
        "circ" => 'ˆ',
        "DiacriticalTilde" | "tilde" => '˜',
        "ndash" => '–',
        "mdash" => '—',
        "OpenCurlyQuote" | "lsquo" => '‘',
        "CloseCurlyQuote" | "rsquo" | "rsquor" => '’',
        "lsquor" | "sbquo" => '‚',
        "OpenCurlyDoubleQuote" | "ldquo" => '“',
        "CloseCurlyDoubleQuote" | "rdquo" | "rdquor" => '”',
        "bdquo" | "ldquor" => '„',
        "dagger" => '†',
        "Dagger" | "ddagger" => '‡',
        "bull" | "bullet" => '•',
        "hellip" | "mldr" => '…',
        "permil" => '‰',
        "lsaquo" => '‹',
        "rsaquo" => '›',
        "euro" => '€',
        "TRADE" | "trade" => '™',
        _ => return None,
    })
}

fn save_text_pages_as_pdf(lines: &[Vec<u8>], output_path: &Path) -> AppResult<usize> {
    let lines_per_page =
        ((LETTER_HEIGHT_PT - PDF_MARGIN_PT * 2.0) / TEXT_LINE_HEIGHT).floor() as usize;
    let lines_per_page = lines_per_page.max(1);

    let mut document = LopdfDocument::with_version("1.5");
    let pages_id = document.new_object_id();
    let font_id = document.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Courier",
        "Encoding" => "WinAnsiEncoding",
    });
    let resources_id = document.add_object(dictionary! {
        "Font" => dictionary! {
            "F1" => font_id,
        },
    });
    let mut kids = Vec::new();

    for chunk in lines.chunks(lines_per_page) {
        let mut operations = vec![
            Operation::new("BT", vec![]),
            Operation::new("Tf", vec!["F1".into(), real(TEXT_FONT_SIZE)]),
            Operation::new("TL", vec![real(TEXT_LINE_HEIGHT)]),
            Operation::new(
                "Td",
                vec![
                    real(PDF_MARGIN_PT),
                    real(LETTER_HEIGHT_PT - PDF_MARGIN_PT - TEXT_FONT_SIZE),
                ],
            ),
        ];
        for line in chunk {
            if !line.is_empty() {
                operations.push(Operation::new(
                    "Tj",
                    vec![LopdfObject::String(line.clone(), StringFormat::Hexadecimal)],
                ));
            }
            operations.push(Operation::new("T*", vec![]));
        }
        operations.push(Operation::new("ET", vec![]));

        let content = Content { operations };
        let encoded = content
            .encode()
            .map_err(|e| map_lopdf_error("Failed to encode text PDF content", e))?;
        let content_id = document.add_object(Stream::new(Dictionary::new(), encoded));
        let page_id = document.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => pages_id,
            "Contents" => content_id,
        });
        kids.push(LopdfObject::Reference(page_id));
    }

    let page_count = kids.len();
    let pages = dictionary! {
        "Type" => "Pages",
        "Kids" => kids,
        "Count" => page_count as i64,
        "Resources" => resources_id,
        "MediaBox" => pdf_box_object([0.0, 0.0, LETTER_WIDTH_PT, LETTER_HEIGHT_PT]),
    };
    document.set_object(pages_id, pages);
    let catalog_id = document.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    document.trailer.set("Root", catalog_id);
    document.compress();
    document.save(output_path).map_err(|e| {
        AppError::FileSystem(format!(
            "Failed to save text PDF to '{}': {:?}",
            output_path.display(),
            e
        ))
    })?;
    Ok(page_count)
}

fn wrap_text_lines(text: &str, max_chars: usize) -> Vec<String> {
    let normalized = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut lines = Vec::new();
    for paragraph in normalized.lines() {
        let paragraph = paragraph.replace('\t', "    ");
        let mut remaining = paragraph.trim_matches(' ');
        if remaining.is_empty() {
            lines.push(String::new());
            continue;
        }

        while let Some((split_byte, _)) = remaining.char_indices().nth(max_chars) {
            let split_at = remaining[..split_byte]
                .rfind(' ')
                .filter(|index| *index > 0)
                .unwrap_or(split_byte);
            lines.push(remaining[..split_at].trim_end_matches(' ').to_string());
            remaining = remaining[split_at..].trim_start_matches(' ');
        }
        lines.push(remaining.to_string());
    }
    lines
}

fn encode_text_pdf_lines(text: &str) -> AppResult<Vec<Vec<u8>>> {
    let encoding = Encoding::SimpleEncoding(b"WinAnsiEncoding");
    let mut lines = wrap_text_lines(text, TEXT_WRAP_CHARS);
    if lines.is_empty() {
        lines.push(String::new());
    }

    lines
        .into_iter()
        .map(|line| {
            let mut encoded = Vec::with_capacity(line.len());
            for character in line.chars() {
                match character {
                    ' '..='~' => encoded.push(character as u8),
                    // WinAnsi repeats the bullet glyph at several unused code points.
                    '•' => encoded.push(0x95),
                    _ => {
                        let before = encoded.len();
                        let mut utf8 = [0; 4];
                        encoding.write_to_bytes(character.encode_utf8(&mut utf8), &mut encoded);
                        if encoded.len() == before {
                            return Err(AppError::InvalidInput(format!(
                                "Simple PDF conversion cannot render character U+{:04X}. Use a PDF export tool with a font that supports your text.",
                                u32::from(character)
                            )));
                        }
                    }
                }
            }
            Ok(encoded)
        })
        .collect()
}

fn write_pdf_page_tree(
    mut document: LopdfDocument,
    pages_id: (u32, u16),
    kids: Vec<LopdfObject>,
    output_path: &Path,
) -> AppResult<()> {
    let page_count = kids.len();
    document.set_object(
        pages_id,
        dictionary! {
            "Type" => "Pages",
            "Kids" => kids,
            "Count" => page_count as i64,
            "MediaBox" => pdf_box_object([0.0, 0.0, LETTER_WIDTH_PT, LETTER_HEIGHT_PT]),
        },
    );
    let catalog_id = document.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => pages_id,
    });
    document.trailer.set("Root", catalog_id);
    document.renumber_objects();
    document.adjust_zero_pages();
    document.prune_objects();
    document.compress();
    document.save(output_path).map_err(|e| {
        AppError::FileSystem(format!(
            "Failed to save PDF to '{}': {:?}",
            output_path.display(),
            e
        ))
    })?;
    Ok(())
}

fn pdf_box_object(values: [f64; 4]) -> LopdfObject {
    LopdfObject::Array(
        values
            .into_iter()
            .map(|value| LopdfObject::Real(value as f32))
            .collect(),
    )
}

fn real(value: f64) -> LopdfObject {
    LopdfObject::Real(value as f32)
}

fn fmt_pdf(value: f64) -> String {
    let formatted = format!("{value:.3}");
    formatted
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_string()
}

fn map_lopdf_error(context: &str, error: lopdf::Error) -> AppError {
    AppError::PdfEngine(format!("{context}: {error:?}"))
}

#[cfg(test)]
mod tests {
    use super::{
        append_csv_rows, csv_field, encode_text_pdf_lines, normalize_text_input_format,
        parse_table_row, sanitize_batch_prefix, strip_html_to_text, strip_markdown_to_text,
        table_candidates_to_csv, wrap_text_lines, DEFAULT_IMAGE_BATCH_PREFIX, TEXT_WRAP_CHARS,
    };
    use std::path::Path;

    #[test]
    fn word_ocr_requires_an_explicit_language_and_uuid_pair() {
        use super::docx_ocr_options;

        const JOB: &str = "dbe29943-e83b-4183-be58-451b55c219fa";
        assert!(docx_ocr_options(None, None, None).unwrap().is_none());
        assert!(docx_ocr_options(None, None, Some(false)).is_err());
        assert!(docx_ocr_options(None, None, Some(true)).is_err());
        for mixed in [None, Some(false), Some(true)] {
            assert_eq!(
                docx_ocr_options(Some("swe+eng".into()), Some(JOB.into()), mixed).unwrap(),
                Some(("swe+eng".into(), JOB.into()))
            );
            assert!(docx_ocr_options(Some("eng".into()), None, mixed).is_err());
            assert!(docx_ocr_options(None, Some(JOB.into()), mixed).is_err());
            assert!(docx_ocr_options(Some("eng".into()), Some("invalid".into()), mixed).is_err());
            assert!(docx_ocr_options(Some("eng++swe".into()), Some(JOB.into()), mixed).is_err());
        }
    }

    #[test]
    fn overlay_inputs_stay_png_and_jpeg_when_tiff_export_is_enabled() {
        use image::{DynamicImage, ImageFormat};

        let pixel = DynamicImage::new_rgb8(1, 1);
        for format in [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::Tiff] {
            let mut output = std::io::Cursor::new(Vec::new());
            pixel.write_to(&mut output, format).unwrap();
            let decoded = super::decode_overlay_image(output.get_ref(), "Overlay");
            if format == ImageFormat::Tiff {
                assert!(decoded.unwrap_err().to_string().contains("PNG or JPEG"));
            } else {
                assert_eq!(decoded.unwrap().width(), 1);
            }
        }
    }

    #[test]
    fn image_publication_preserves_externally_changed_output_on_later_failure() {
        use crate::utils::error::AppError;
        let dir = std::env::temp_dir().join(format!("900pdf-images-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let outputs = vec![dir.join("one.png"), dir.join("two.png")];
        let staged = (0..2)
            .map(|index| {
                let path = dir.join(format!("stage-{index}"));
                std::fs::write(&path, format!("page-{index}")).unwrap();
                let identity = same_file::Handle::from_path(&path).unwrap();
                let fingerprint =
                    crate::pdf_engine::renderer::document_id_from_file(&path).unwrap();
                (path, identity, fingerprint)
            })
            .collect::<Vec<_>>();
        let calls = std::cell::Cell::new(0);
        let error = super::publish_image_parts(&staged, &outputs, |source, output| {
            let index = calls.get();
            calls.set(index + 1);
            if index == 0 {
                std::fs::hard_link(source, output)?;
                Ok(true)
            } else {
                std::fs::write(&outputs[0], b"changed externally")?;
                Err(AppError::FileSystem("injected failure".into()))
            }
        })
        .unwrap_err();
        assert!(error.to_string().contains("changed externally; preserved"));
        assert_eq!(std::fs::read(&outputs[0]).unwrap(), b"changed externally");
        assert!(!outputs[1].exists());
        drop(staged);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn detects_pipe_tab_and_repeated_space_table_rows() {
        assert_eq!(
            parse_table_row("Name | Qty | Price").expect("pipe row"),
            vec!["Name", "Qty", "Price"]
        );
        assert_eq!(
            parse_table_row("Rice\t2\t10").expect("tab row"),
            vec!["Rice", "2", "10"]
        );
        assert_eq!(
            parse_table_row("Rice  2  10").expect("space row"),
            vec!["Rice", "2", "10"]
        );
        assert!(parse_table_row("ordinary sentence").is_none());
    }

    #[test]
    fn exports_table_candidates_with_stable_csv_headers() {
        let mut rows = Vec::new();
        append_csv_rows(
            &mut rows,
            0,
            vec![vec![
                vec!["Name".into(), "Qty".into()],
                vec!["Rice".into(), "2".into()],
            ]],
        );
        append_csv_rows(
            &mut rows,
            1,
            vec![vec![
                vec!["A".into(), "B".into()],
                vec!["C".into(), "D".into()],
            ]],
        );
        let csv = table_candidates_to_csv(&rows);
        assert!(csv.starts_with("page,table,row,column_1,column_2"));
        assert!(csv.contains("1,1,1,Name,Qty"));
        assert!(csv.contains("2,1,2,C,D"));
    }

    #[test]
    fn quotes_csv_fields_only_when_needed() {
        assert_eq!(csv_field("plain"), "plain");
        assert_eq!(csv_field("a,b"), "\"a,b\"");
        assert_eq!(csv_field("a \"quote\""), "\"a \"\"quote\"\"\"");
    }

    #[test]
    fn sanitizes_batch_prefixes() {
        assert_eq!(sanitize_batch_prefix(Some("Report 2026")), "Report_2026");
        assert_eq!(
            sanitize_batch_prefix(Some("  ***  ")),
            DEFAULT_IMAGE_BATCH_PREFIX
        );
        assert_eq!(sanitize_batch_prefix(None), DEFAULT_IMAGE_BATCH_PREFIX);
    }

    #[test]
    fn strips_simple_html_and_markdown_to_text() {
        let html = strip_html_to_text("<h1>Title</h1><script>x</script><p>A&nbsp;&amp;&nbsp;B</p>")
            .expect("HTML stripping should work");
        assert!(html.contains("Title"));
        assert!(html.contains("A & B"));
        assert!(!html.contains("script"));

        let markdown = strip_markdown_to_text("# Title\n- [Guide](https://example.test)\n`code`")
            .expect("Markdown stripping should work");
        assert!(markdown.contains("Title"));
        assert!(markdown.contains("Guide"));
        assert!(markdown.contains("code"));
    }

    #[test]
    fn wraps_text_without_splitting_multibyte_boundaries() {
        let wrapped = wrap_text_lines("alpha beta gamma", 8);
        assert_eq!(wrapped, vec!["alpha", "beta", "gamma"]);
        let unicode_wrapped = wrap_text_lines("åååååååååå", 4);
        assert_eq!(unicode_wrapped.len(), 3);
    }

    #[test]
    fn encodes_every_character_and_wraps_within_the_font_width() {
        let input = "Æ".repeat(TEXT_WRAP_CHARS + 1);
        let lines = encode_text_pdf_lines(&input).unwrap();
        assert_eq!(lines, vec![vec![0xC6; TEXT_WRAP_CHARS], vec![0xC6]]);
        assert_eq!(
            encode_text_pdf_lines("Åsa, café — € •").unwrap(),
            vec![b"\xC5sa, caf\xE9 \x97 \x80 \x95".to_vec()]
        );
    }

    #[test]
    fn rejects_unsupported_characters_including_unicode_whitespace() {
        for (input, code) in [
            ("محمد", "U+0645"),
            ("東京", "U+6771"),
            (" 📄", "U+1F4C4"),
            ("\u{2003}", "U+2003"),
            ("\0", "U+0000"),
        ] {
            let error = encode_text_pdf_lines(input).unwrap_err();
            assert!(
                matches!(error, crate::utils::error::AppError::InvalidInput(message)
                if message.contains(code))
            );
        }
    }

    #[test]
    fn decodes_html_named_and_numeric_entities_once_before_font_validation() {
        let decoded = strip_html_to_text(
            "<p>&#197;sa caf&eacute; &#xE9; &mdash; &euro; AT&T &amp;eacute; &amp;#26481;</p>",
        )
        .unwrap();
        assert_eq!(decoded.trim(), "Åsa café é — € AT&T &eacute; &#26481;");
        assert!(encode_text_pdf_lines(&decoded).is_ok());
        let unsupported = strip_html_to_text("<p>&#x6771;</p>").unwrap();
        assert!(encode_text_pdf_lines(&unsupported).is_err());
    }

    #[test]
    fn decodes_html_numeric_references_without_semicolons_and_keeps_literal_ampersands() {
        let decoded = strip_html_to_text(
            "<p>&#197sa caf&#233 &#xE9 &#XE9. AT&T https://example.test/?a=1&copy=2#part &amp;#26481</p>",
        )
        .unwrap();
        assert_eq!(
            decoded.trim(),
            "Åsa café é é. AT&T https://example.test/?a=1&copy=2#part &#26481"
        );
        assert!(encode_text_pdf_lines(&decoded).is_ok());
    }

    #[test]
    fn rejects_invalid_and_unsupported_html_numeric_references_without_semicolons() {
        for entity in ["&#xD800", "&#1114112", "&#99999999999999999999"] {
            let error = strip_html_to_text(&format!("<p>{entity}</p>")).unwrap_err();
            assert!(
                matches!(error, crate::utils::error::AppError::InvalidInput(message)
                if message.contains("invalid numeric character reference"))
            );
        }
        for entity in ["&#26481", "&#x6771"] {
            let decoded = strip_html_to_text(&format!("<p>{entity}</p>")).unwrap();
            let error = encode_text_pdf_lines(&decoded).unwrap_err();
            assert!(
                matches!(error, crate::utils::error::AppError::InvalidInput(message)
                if message.contains("U+6771"))
            );
        }
    }

    #[test]
    fn rejects_complete_unknown_or_unsupported_html_entities() {
        for entity in ["&alpha;", "&lrm;", "&unknown900;"] {
            let error = strip_html_to_text(&format!("<p>Some text {entity}</p>")).unwrap_err();
            assert!(
                matches!(error, crate::utils::error::AppError::InvalidInput(message)
                    if message.contains(entity) && message.contains("HTML renderer"))
            );
        }
    }

    #[test]
    fn normalizes_text_input_format_from_argument_or_extension() {
        assert_eq!(
            normalize_text_input_format("markdown", Path::new("x.txt")).expect("markdown"),
            "markdown"
        );
        assert_eq!(
            normalize_text_input_format("", Path::new("x.htm")).expect("html extension"),
            "html"
        );
        assert!(normalize_text_input_format("docx", Path::new("x.docx")).is_err());
    }
}
