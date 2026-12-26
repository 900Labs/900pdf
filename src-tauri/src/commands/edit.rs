//! Tauri commands for PDF document editing operations.
//!
//! This module provides non-destructive editing operations: merging multiple PDFs
//! into one, splitting a PDF into segments, removing pages, rotating pages, and
//! reordering pages.  All operations produce a **new** output file rather than
//! modifying the original, which preserves the source document.
//!
//! # Architecture
//!
//! Because PDFium's document-editing APIs can hang during page import/mutation
//! workflows, these commands rewrite the PDF object graph with `lopdf` while
//! preserving vector content and selectable text.
//!
//! # Output Files
//!
//! Commands write to the paths provided by the caller (chosen via a file-save
//! dialog in the frontend).  The output directories must already exist.
//!
//! # Error Handling
//!
//! Input validation (empty lists, out-of-range indices, non-existent paths) is
//! performed before editing operations so that partial output is never
//! written to disk.

use std::collections::BTreeSet;
use std::fs::{self, OpenOptions};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use image::DynamicImage;
use lopdf::content::Content;
use lopdf::{
    dictionary, Dictionary, Document as LopdfDocument, Object as LopdfObject,
    ObjectId as LopdfObjectId, Stream,
};
use serde::{Deserialize, Serialize};

use crate::commands::annotation_export::{page_rotation, visible_page_box};
use crate::commands::file::{
    ensure_source_unchanged, get_open_document, lock_document_file_operation,
    replace_reordered_document, DocumentInfo, PendingOutput,
};
use crate::commands::output_safety::{
    check_open_outputs, check_outputs, publish_no_clobber, resolve_output, same_file,
};
use crate::commands::path_validation::{
    validate_image_source_path, validate_output_directory, validate_pdf_source_path,
};
use crate::commands::pdf_write::{
    load_open_pdf, load_open_unencrypted_pdf_for_write, load_unencrypted_pdf_for_write,
};
use crate::commands::signed_source;
use crate::pdf_engine::renderer::document_id_from_file;
use crate::pdf_engine::DocumentHandle;
use crate::utils::base64::decode_standard;
use crate::utils::error::{AppError, AppResult};
use crate::AppState;

mod fonts;
mod objects;
mod page_document;
pub(super) use objects::PageSpace;
use page_document::PageDocument;

// ─────────────────────────────────────────────────────────────────────────────
// Data types
// ─────────────────────────────────────────────────────────────────────────────

/// An inclusive page range used to describe a segment when splitting a PDF.
///
/// Both `start` and `end` are zero-based page indices.  The range is inclusive:
/// a range of `{ start: 0, end: 0 }` means "only the first page".
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PageRange {
    /// Zero-based index of the first page in the range (inclusive).
    pub start: u32,
    /// Zero-based index of the last page in the range (inclusive).
    pub end: u32,
}

/// Insets measured from the displayed page edges in points.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct CropMargins {
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
    pub left: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectEditBounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectEditTextStyle {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub font_path: Option<String>,
    pub font_size: f64,
    pub color: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum DirectEditShapeKind {
    Rectangle,
    Ellipse,
    Line,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum DirectEditAddition {
    TextBox {
        #[serde(alias = "page_index")]
        page_index: u32,
        bounds: DirectEditBounds,
        text: String,
        style: DirectEditTextStyle,
    },
    Image {
        #[serde(alias = "page_index")]
        page_index: u32,
        bounds: DirectEditBounds,
        #[serde(alias = "image_data")]
        image_data: Option<String>,
        #[serde(alias = "image_path")]
        image_path: Option<String>,
        #[serde(alias = "alt_text")]
        alt_text: Option<String>,
    },
    Shape {
        #[serde(alias = "page_index")]
        page_index: u32,
        bounds: DirectEditBounds,
        shape: DirectEditShapeKind,
        #[serde(alias = "stroke_color")]
        stroke_color: String,
        #[serde(alias = "fill_color")]
        fill_color: Option<String>,
        #[serde(alias = "line_width")]
        line_width: f64,
    },
    Link {
        #[serde(alias = "page_index")]
        page_index: u32,
        bounds: DirectEditBounds,
        url: String,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectEditLinkDeletion {
    pub page_index: u32,
    pub bounds: DirectEditBounds,
    pub url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectEditResult {
    pub output_path: String,
    pub added_content_object_count: u32,
    pub added_link_annotation_count: u32,
    pub deleted_link_annotation_count: u32,
    pub unsupported_deletion_count: u32,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectTextEditResult {
    pub output_path: Option<String>,
    pub supported: bool,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(
    tag = "action",
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum DirectObjectEdit {
    Transform {
        page_index: u32,
        object_id: String,
        bounds: DirectEditBounds,
    },
    Delete {
        page_index: u32,
        object_id: String,
    },
    Replace {
        page_index: u32,
        object_id: String,
        search_text: String,
        replacement_text: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        font_path: Option<String>,
    },
}

impl DirectObjectEdit {
    fn target(&self) -> (u32, &str) {
        match self {
            Self::Transform {
                page_index,
                object_id,
                ..
            }
            | Self::Delete {
                page_index,
                object_id,
            }
            | Self::Replace {
                page_index,
                object_id,
                ..
            } => (*page_index, object_id),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum DirectPageObjectKind {
    Text,
    Image,
    Shape,
    Link,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectPageObject {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub object_id: Option<String>,
    pub kind: DirectPageObjectKind,
    pub page_index: u32,
    pub bounds: Option<DirectEditBounds>,
    pub label: Option<String>,
    pub font_name: Option<String>,
    pub font_size: Option<f64>,
    pub color: Option<String>,
    pub target: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectPageObjectInspection {
    pub page_index: u32,
    pub page_width: f64,
    pub page_height: f64,
    pub objects: Vec<DirectPageObject>,
    pub warnings: Vec<String>,
}

impl PageRange {
    /// Returns `true` if the range is valid (`start <= end`).
    pub fn is_valid(&self) -> bool {
        self.start <= self.end
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Commands
// ─────────────────────────────────────────────────────────────────────────────

/// Merges multiple PDF files into a single output PDF.
///
/// Pages are appended in the order the source `paths` are provided.  All pages
/// from each source document are included.
///
/// # Parameters
///
/// - `state`       — Shared application state (injected by Tauri).
/// - `paths`       — Ordered list of absolute paths to the input PDF files.
///                   Must contain at least two entries.
/// - `output_path` — Absolute path for the merged output PDF.  The parent
///                   directory must already exist.
///
/// # Returns
///
/// The `output_path` string on success (mirrors it for frontend convenience).
///
/// # Errors
///
/// - [`AppError::InvalidInput`] — Fewer than two source paths, or a source path
///                                  does not have a `.pdf` extension.
/// - [`AppError::FileSystem`]   — A source file does not exist, or the output
///                                  directory does not exist.
/// - [`AppError::PdfEngine`]    — A PDF parser/writer error during merge.
#[tauri::command]
pub fn merge_pdfs(
    state: tauri::State<'_, AppState>,
    paths: Vec<String>,
    output_path: String,
) -> AppResult<String> {
    let _file_guard = lock_document_file_operation()?;
    let destination = resolve_output(Path::new(&output_path))?;
    check_open_outputs(&state, std::slice::from_ref(&destination))?;
    merge_pdfs_to_path(&paths, &destination)?;
    Ok(output_path)
}

pub(crate) fn merge_pdfs_to_path(paths: &[String], output_path: &Path) -> AppResult<()> {
    // ── Input validation ──────────────────────────────────────────────────────
    if paths.len() < 2 {
        return Err(AppError::InvalidInput(
            "merge_pdfs requires at least two source files".to_string(),
        ));
    }

    let inputs = validate_merge_request(paths, output_path)?;

    log::info!(
        "merge_pdfs: merging {} files → '{}'",
        paths.len(),
        output_path.display()
    );

    // ── Merge via PDF object graph rewrite ────────────────────────────────────
    let selections = inputs
        .iter()
        .map(|path| {
            let path = path
                .to_str()
                .ok_or_else(|| AppError::InvalidInput("Invalid merge input path".into()))?;
            Ok(LopdfPageSelection {
                source: LopdfSource::Path(path),
                pages: None,
            })
        })
        .collect::<AppResult<Vec<_>>>()?;
    save_lopdf_page_selection(&selections, output_path)?;

    log::info!("merge_pdfs: complete → '{}'", output_path.display());
    Ok(())
}

/// Splits a PDF into multiple output files, one per specified page range.
///
/// # Parameters
///
/// - `state`      — Shared application state.
/// - `path`       — Absolute path to the source PDF file.
/// - `ranges`     — List of page ranges to extract.  Each range produces one
///                   output file named `<base>_part_N.pdf` in `output_dir`.
/// - `output_dir` — Absolute path to the directory where output files are written.
///
/// # Returns
///
/// A vector of output file paths, one per range (in the same order as `ranges`).
///
/// # Errors
///
/// - [`AppError::InvalidInput`] — An empty `ranges` list, or a range where
///                                  `start > end`, or a page index out of bounds.
/// - [`AppError::FileSystem`]   — Source not found or output directory missing.
/// - [`AppError::PdfEngine`]    — A PDF parser/writer error.
#[tauri::command]
pub fn split_pdf(
    state: tauri::State<'_, AppState>,
    path: String,
    ranges: Vec<PageRange>,
    output_dir: String,
) -> AppResult<Vec<String>> {
    let _file_guard = lock_document_file_operation()?;
    split_pdf_to_dir(Some(&state), &path, &ranges, &output_dir)
}

// GUI callers hold the file-operation guard before entering the batch engine.
// A standalone CLI command protects publication with atomic no-replace.
pub(crate) fn split_pdf_to_dir(
    state: Option<&AppState>,
    path: &str,
    ranges: &[PageRange],
    output_dir: &str,
) -> AppResult<Vec<String>> {
    if ranges.is_empty() {
        return Err(AppError::InvalidInput(
            "split_pdf requires at least one page range".to_string(),
        ));
    }

    let (source, out_dir) = validate_split_request(path, ranges, output_dir)?;
    let source_path = source.to_str().ok_or_else(|| {
        AppError::InvalidInput("Split source path is not representable as text".into())
    })?;
    let stem = source
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("split");
    let outputs = (1..=ranges.len())
        .map(|part| out_dir.join(format!("{stem}_part_{part}.pdf")))
        .collect::<Vec<_>>();
    let output_paths = outputs
        .iter()
        .map(|output| {
            output.to_str().map(str::to_owned).ok_or_else(|| {
                AppError::InvalidInput("Split output path is not representable as text".into())
            })
        })
        .collect::<AppResult<Vec<_>>>()?;
    if let Some(state) = state {
        check_open_outputs(state, &outputs)?;
    }
    let total_pages = lopdf_page_count(source_path)?;
    for (index, range) in ranges.iter().enumerate() {
        if range.end >= total_pages {
            return Err(AppError::InvalidInput(format!(
                "Range {} end page {} is out of range (document has {} pages)",
                index + 1,
                range.end,
                total_pages
            )));
        }
    }
    // Numbered names are unique. Reject every existing entry, including aliases
    // to the source and broken symbolic links.
    for output in &outputs {
        match fs::symlink_metadata(output) {
            Ok(_) => {
                return Err(AppError::InvalidInput(format!(
                    "Split output already exists: '{}'",
                    output.display()
                )));
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }

    let staging = PdfOutputStaging::new(&out_dir)?;
    let mut staged_paths = Vec::with_capacity(ranges.len());
    for (index, (range, output)) in ranges.iter().zip(&outputs).enumerate() {
        let staged = staging.0.join(format!("part-{index}.pdf"));
        let (mut document, _) = prepare_lopdf_page_selection(&[LopdfPageSelection {
            source: LopdfSource::Path(source_path),
            pages: Some(((range.start + 1)..=(range.end + 1)).collect()),
        }])?
        .into_pdf()?;
        stage_new_pdf(&mut document, &staged, output)?;
        staged_paths.push(staged);
    }
    publish_split_parts(&staged_paths, &outputs, publish_no_clobber)?;
    Ok(output_paths)
}

fn stage_new_pdf(document: &mut LopdfDocument, staged: &Path, output: &Path) -> AppResult<()> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    drop(options.open(staged)?);
    write_lopdf_document(document, staged, output)?;
    OpenOptions::new().write(true).open(staged)?.sync_all()?;
    Ok(())
}

struct PdfOutputStaging(PathBuf);

impl PdfOutputStaging {
    fn new(output_dir: &Path) -> AppResult<Self> {
        let path = output_dir.join(format!(".900pdf-parts-{}", uuid::Uuid::new_v4()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            fs::DirBuilder::new().mode(0o700).create(&path)?;
        }
        #[cfg(not(unix))]
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
}

impl Drop for PdfOutputStaging {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct PublishedSplitPart {
    renamed_file: Option<same_file::Handle>,
    content_id: uuid::Uuid,
}

fn publish_split_parts(
    staged_paths: &[PathBuf],
    outputs: &[PathBuf],
    publish: impl Fn(&Path, &Path) -> AppResult<bool>,
) -> AppResult<()> {
    let mut published = Vec::with_capacity(staged_paths.len());
    for (staged, output) in staged_paths.iter().zip(outputs) {
        let result: AppResult<_> = (|| {
            let identity = same_file::Handle::from_path(staged)?;
            // Hard-link publication leaves the staged path as an identity witness.
            // A no-replace rename consumes that path, so keep its open handle.
            let content_id = document_id_from_file(staged)?;
            Ok(PublishedSplitPart {
                renamed_file: (!publish(staged, output)?).then_some(identity),
                content_id,
            })
        })();
        match result {
            Ok(part) => published.push(part),
            Err(failure) => {
                let mut rollback_failures = Vec::new();
                for ((staged, output), part) in staged_paths.iter().zip(outputs).zip(&published) {
                    if let Err(error) = remove_own_split_output(staged, output, part) {
                        rollback_failures.push(format!("'{}': {error}", output.display()));
                    }
                }
                let message = format!(
                    "Could not publish split part '{}': {failure}",
                    output.display()
                );
                return if rollback_failures.is_empty() {
                    Err(AppError::FileSystem(message))
                } else {
                    Err(AppError::FileSystem(format!(
                        "{message}. Could not clean up published split parts: {}",
                        rollback_failures.join(", ")
                    )))
                };
            }
        }
    }
    Ok(())
}

fn remove_own_split_output(
    staged: &Path,
    output: &Path,
    part: &PublishedSplitPart,
) -> AppResult<()> {
    match fs::symlink_metadata(output) {
        Ok(metadata) if !metadata.is_file() => return Ok(()),
        Ok(_) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    }
    let ours = match &part.renamed_file {
        Some(handle) => same_file::Handle::from_path(output)? == *handle,
        None => same_file(staged, output)?,
    };
    if ours && document_id_from_file(output)? == part.content_id {
        fs::remove_file(output)?;
    }
    Ok(())
}

/// Deletes specified pages from a document and writes the result to a new file.
///
/// The original file is not modified.
///
/// # Parameters
///
/// - `state`        — Shared application state.
/// - `doc_id`       — UUID string of the open document to operate on.
/// - `page_indices` — Zero-based indices of the pages to delete.  May be
///                     provided in any order; duplicates are ignored.
/// - `output_path`  — Path for the output PDF.
///
/// # Errors
///
/// - [`AppError::NotFound`]     — `doc_id` is not loaded.
/// - [`AppError::InvalidInput`] — A page index is out of range, or `page_indices`
///                                  is empty, or deleting all pages was requested.
/// - [`AppError::FileSystem`]   — Output directory does not exist.
/// - [`AppError::PdfEngine`]    — pdfium error.
#[tauri::command]
pub fn delete_pages(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    page_indices: Vec<u32>,
    output_path: String,
) -> AppResult<()> {
    if page_indices.is_empty() {
        return Err(AppError::InvalidInput(
            "delete_pages requires at least one page index".to_string(),
        ));
    }

    let (_file_guard, destination) = lock_page_edit_destination(&state, &doc_id, &output_path)?;

    let handle = get_open_document(&state, &doc_id)?;

    let total_pages = handle.page_count()?;

    // Validate indices and ensure we're not deleting all pages.
    let mut unique_indices: Vec<u32> = page_indices.clone();
    unique_indices.sort_unstable();
    unique_indices.dedup();

    if unique_indices.len() as u32 >= total_pages {
        return Err(AppError::InvalidInput(
            "Cannot delete all pages from a document".to_string(),
        ));
    }

    for &idx in &unique_indices {
        if idx >= total_pages {
            return Err(AppError::InvalidInput(format!(
                "Page index {} is out of range (document has {} pages)",
                idx, total_pages
            )));
        }
    }

    let selected_pages = (0..total_pages)
        .filter(|page_index| unique_indices.binary_search(page_index).is_err())
        .map(|page_index| page_index + 1)
        .collect::<Vec<_>>();
    save_lopdf_page_selection(
        &[LopdfPageSelection {
            source: LopdfSource::Open(&handle),
            pages: Some(selected_pages),
        }],
        &destination,
    )?;

    log::info!(
        "delete_pages: removed {} pages from doc={} → '{}'",
        unique_indices.len(),
        doc_id,
        output_path
    );

    Ok(())
}

/// Rotates specified pages of a document and writes the result to a new file.
///
/// # Parameters
///
/// - `state`        — Shared application state.
/// - `doc_id`       — UUID string of the open document.
/// - `page_indices` — Zero-based indices of the pages to rotate.
/// - `degrees`      — Rotation in degrees.  Must be `90`, `180`, or `270`
///                     (positive = clockwise, negative not supported).
/// - `output_path`  — Path for the output PDF.
///
/// # Errors
///
/// - [`AppError::InvalidInput`] — `degrees` is not 90/180/270, or a page index
///                                  is out of range.
/// - [`AppError::NotFound`]     — `doc_id` is not loaded.
/// - [`AppError::FileSystem`]   — Output directory does not exist.
/// - [`AppError::PdfEngine`]    — pdfium error.
#[tauri::command]
pub fn rotate_pages(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    page_indices: Vec<u32>,
    degrees: i32,
    output_path: String,
) -> AppResult<()> {
    let quarter_turns: u8 = match degrees {
        90 => 1,
        180 => 2,
        270 => 3,
        _ => {
            return Err(AppError::InvalidInput(format!(
                "Rotation must be 90, 180, or 270 degrees, got {}",
                degrees
            )))
        }
    };

    if page_indices.is_empty() {
        return Err(AppError::InvalidInput(
            "rotate_pages requires at least one page index".to_string(),
        ));
    }

    let (_file_guard, destination) = lock_page_edit_destination(&state, &doc_id, &output_path)?;

    let handle = get_open_document(&state, &doc_id)?;

    let total_pages = handle.page_count()?;

    for &idx in &page_indices {
        if idx >= total_pages {
            return Err(AppError::InvalidInput(format!(
                "Page index {} is out of range (document has {} pages)",
                idx, total_pages
            )));
        }
    }

    rotate_lopdf_pages(
        LopdfSource::Open(&handle),
        &page_indices,
        (quarter_turns as i64) * 90,
        &destination,
    )?;

    log::info!(
        "rotate_pages: {} page(s) rotated {}° in doc={} → '{}'",
        page_indices.len(),
        degrees,
        doc_id,
        output_path
    );

    Ok(())
}

/// Reorders an unsigned original or saves a reordered copy of a signed PDF.
///
/// `new_order` must be a permutation of `[0, page_count)` with no duplicates
/// or missing indices.
///
/// # Parameters
///
/// - `state`       — Shared application state.
/// - `doc_id`      — UUID string of the open document.
/// - `new_order`   — New page order as a list of zero-based page indices from
///   the original document. For example, `[2, 0, 1]` moves the third page
///   to the front.
/// - `output_path` — Path for the reordered output PDF.
///
/// # Errors
///
/// - [`AppError::InvalidInput`] — `new_order` is not a valid permutation.
/// - [`AppError::NotFound`]     — `doc_id` is not loaded.
/// - [`AppError::FileSystem`]   — Output directory does not exist.
/// - [`AppError::PdfEngine`]    — pdfium error.
pub fn reorder_pages(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    new_order: Vec<u32>,
    output_path: String,
) -> AppResult<Option<DocumentInfo>> {
    reorder_pages_with_options(state, doc_id, new_order, output_path, false)
}

pub fn reorder_pages_with_options(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    new_order: Vec<u32>,
    output_path: String,
    acknowledge_signature_invalidation: bool,
) -> AppResult<Option<DocumentInfo>> {
    let _file_guard = lock_document_file_operation()?;
    let output_file = resolve_output(Path::new(&output_path))?;

    let handle = get_open_document(&state, &doc_id)?;

    let total_pages = handle.page_count()?;

    // Validate that new_order is a proper permutation.
    if new_order.len() as u32 != total_pages {
        return Err(AppError::InvalidInput(format!(
            "new_order has {} elements but document has {} pages",
            new_order.len(),
            total_pages
        )));
    }

    let mut seen = vec![false; total_pages as usize];
    for &idx in &new_order {
        if idx >= total_pages {
            return Err(AppError::InvalidInput(format!(
                "Page index {} in new_order is out of range (document has {} pages)",
                idx, total_pages
            )));
        }
        if seen[idx as usize] {
            return Err(AppError::InvalidInput(format!(
                "Duplicate page index {} in new_order",
                idx
            )));
        }
        seen[idx as usize] = true;
    }

    let source_path = Path::new(&handle.path);
    let signed = signed_source::check_saved_source(&handle)?;
    require_reorder_permission(
        source_path,
        &output_file,
        signed,
        acknowledge_signature_invalidation,
    )?;

    let pending = if source_path == output_file {
        None
    } else {
        check_open_outputs(&state, std::slice::from_ref(&output_file))?;
        Some(PendingOutput::capture(&output_file)?)
    };

    let mut reordered = PageDocument::new();
    let source = reordered.add_source(LopdfSource::Open(&handle))?;
    for &page_index in &new_order {
        reordered.push_page(source, page_index + 1)?;
    }
    let (mut document, _) = reordered.into_pdf()?;
    let write = |staging: &Path| write_lopdf_document(&mut document, staging, &output_file);
    let updated = if let Some(pending) = pending {
        pending.stage(write)?.install(|| {
            require_current_reorder_source(source_path, handle.content_id)?;
            require_reorder_permission(
                source_path,
                &output_file,
                signed,
                acknowledge_signature_invalidation,
            )
        })?;
        None
    } else {
        let index_map: Vec<Option<usize>> =
            new_order.iter().map(|idx| Some(*idx as usize)).collect();
        Some(replace_reordered_document(
            &state,
            &handle,
            &output_file,
            &index_map,
            write,
        )?)
    };

    log::info!(
        "reorder_pages: doc={} reordered {} pages → '{}'",
        doc_id,
        total_pages,
        output_path
    );

    Ok(updated)
}

#[tauri::command]
pub fn extract_pages(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    page_indices: Vec<u32>,
    output_path: String,
) -> AppResult<()> {
    if page_indices.is_empty() {
        return Err(AppError::InvalidInput(
            "extract_pages requires at least one page index".to_string(),
        ));
    }

    let (_file_guard, destination) = lock_page_edit_destination(&state, &doc_id, &output_path)?;
    let (handle, total_pages) = open_document_with_page_count(&state, &doc_id)?;
    validate_page_indices(&page_indices, total_pages, "extract_pages")?;

    let selected_pages = page_indices
        .iter()
        .map(|page_index| page_index + 1)
        .collect::<Vec<_>>();
    save_lopdf_page_selection(
        &[LopdfPageSelection {
            source: LopdfSource::Open(&handle),
            pages: Some(selected_pages),
        }],
        &destination,
    )?;

    log::info!(
        "extract_pages: extracted {} page(s) from doc={} → '{}'",
        page_indices.len(),
        doc_id,
        output_path
    );

    Ok(())
}

#[tauri::command]
pub fn duplicate_pages(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    page_indices: Vec<u32>,
    output_path: String,
) -> AppResult<()> {
    if page_indices.is_empty() {
        return Err(AppError::InvalidInput(
            "duplicate_pages requires at least one page index".to_string(),
        ));
    }

    let (_file_guard, destination) = lock_page_edit_destination(&state, &doc_id, &output_path)?;
    let (handle, total_pages) = open_document_with_page_count(&state, &doc_id)?;
    validate_page_indices(&page_indices, total_pages, "duplicate_pages")?;

    let selected = page_indices.iter().copied().collect::<BTreeSet<_>>();
    let mut output_pages = Vec::with_capacity(total_pages as usize + selected.len());
    for page_index in 0..total_pages {
        output_pages.push(page_index + 1);
        if selected.contains(&page_index) {
            output_pages.push(page_index + 1);
        }
    }

    save_lopdf_page_selection(
        &[LopdfPageSelection {
            source: LopdfSource::Open(&handle),
            pages: Some(output_pages),
        }],
        &destination,
    )?;

    log::info!(
        "duplicate_pages: duplicated {} page(s) in doc={} → '{}'",
        selected.len(),
        doc_id,
        output_path
    );

    Ok(())
}

#[tauri::command]
pub fn insert_blank_pages(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    after_page_index: Option<u32>,
    count: u32,
    width: Option<f64>,
    height: Option<f64>,
    output_path: String,
) -> AppResult<()> {
    if count == 0 || count > 100 {
        return Err(AppError::InvalidInput(
            "insert_blank_pages count must be between 1 and 100".to_string(),
        ));
    }

    let (_file_guard, destination) = lock_page_edit_destination(&state, &doc_id, &output_path)?;
    let (handle, total_pages) = open_document_with_page_count(&state, &doc_id)?;
    if let Some(index) = after_page_index {
        validate_page_indices(&[index], total_pages, "insert_blank_pages")?;
    }

    let pending = PendingOutput::capture(&destination)?;
    let mut output = PageDocument::new();
    let source = output.add_source(LopdfSource::Open(&handle))?;
    let (blank_width, blank_height) = resolve_blank_page_size(
        output.source_document(source),
        &handle.path,
        after_page_index,
        width,
        height,
    )?;

    if after_page_index.is_none() {
        push_blank_pages(&mut output, count, blank_width, blank_height);
    }

    for page_index in 0..total_pages {
        output.push_page(source, page_index + 1)?;
        if after_page_index == Some(page_index) {
            push_blank_pages(&mut output, count, blank_width, blank_height);
        }
    }

    output.save(pending)?;

    log::info!(
        "insert_blank_pages: inserted {} blank page(s) into doc={} → '{}'",
        count,
        doc_id,
        output_path
    );

    Ok(())
}

#[tauri::command]
pub fn insert_pdf_pages(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    source_path: String,
    source_page_indices: Option<Vec<u32>>,
    after_page_index: Option<u32>,
    output_path: String,
) -> AppResult<()> {
    let (_file_guard, destination) = lock_page_edit_destination(&state, &doc_id, &output_path)?;
    let import_source = validate_pdf_source_path(&source_path)?;
    check_outputs(
        std::slice::from_ref(&destination),
        std::slice::from_ref(&import_source),
    )?;
    let import_source = import_source.to_string_lossy().to_string();
    let (target, target_total_pages) = open_document_with_page_count(&state, &doc_id)?;

    if let Some(index) = after_page_index {
        validate_page_indices(&[index], target_total_pages, "insert_pdf_pages")?;
    }

    let pending = PendingOutput::capture(&destination)?;
    let mut output = PageDocument::new();
    let target_index = output.add_source(LopdfSource::Open(&target))?;
    let import_index = output.load_source(LopdfSource::Path(&import_source))?;
    let import_page_numbers = resolve_source_page_numbers(
        output.source_page_count(import_index),
        source_page_indices.as_deref(),
        "insert_pdf_pages",
    )?;

    if after_page_index.is_none() {
        push_existing_pages(&mut output, import_index, &import_page_numbers)?;
    }

    for page_index in 0..target_total_pages {
        output.push_page(target_index, page_index + 1)?;
        if after_page_index == Some(page_index) {
            push_existing_pages(&mut output, import_index, &import_page_numbers)?;
        }
    }

    output.save(pending)?;

    log::info!(
        "insert_pdf_pages: inserted {} imported page(s) into doc={} → '{}'",
        import_page_numbers.len(),
        doc_id,
        output_path
    );

    Ok(())
}

#[tauri::command]
pub fn replace_pages_from_pdf(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    target_page_indices: Vec<u32>,
    source_path: String,
    source_page_indices: Option<Vec<u32>>,
    output_path: String,
) -> AppResult<()> {
    if target_page_indices.is_empty() {
        return Err(AppError::InvalidInput(
            "replace_pages_from_pdf requires at least one target page index".to_string(),
        ));
    }

    let (_file_guard, destination) = lock_page_edit_destination(&state, &doc_id, &output_path)?;
    let import_source = validate_pdf_source_path(&source_path)?;
    check_outputs(
        std::slice::from_ref(&destination),
        std::slice::from_ref(&import_source),
    )?;
    let import_source = import_source.to_string_lossy().to_string();
    let (target, target_total_pages) = open_document_with_page_count(&state, &doc_id)?;
    validate_page_indices(
        &target_page_indices,
        target_total_pages,
        "replace_pages_from_pdf",
    )?;
    validate_contiguous_page_indices(&target_page_indices, "replace_pages_from_pdf")?;

    let pending = PendingOutput::capture(&destination)?;
    let mut output = PageDocument::new();
    let target_index = output.add_source(LopdfSource::Open(&target))?;
    let import_index = output.load_source(LopdfSource::Path(&import_source))?;
    let import_page_numbers = resolve_source_page_numbers(
        output.source_page_count(import_index),
        source_page_indices.as_deref(),
        "replace_pages_from_pdf",
    )?;
    let selected = target_page_indices.iter().copied().collect::<BTreeSet<_>>();
    let insertion_index = *selected
        .iter()
        .next()
        .ok_or_else(|| AppError::InvalidInput("No target pages selected".to_string()))?;
    for page_index in 0..target_total_pages {
        if page_index == insertion_index {
            push_existing_pages(&mut output, import_index, &import_page_numbers)?;
        }
        if !selected.contains(&page_index) {
            output.push_page(target_index, page_index + 1)?;
        }
    }

    output.save(pending)?;

    log::info!(
        "replace_pages_from_pdf: replaced {} page(s) in doc={} with {} imported page(s) → '{}'",
        selected.len(),
        doc_id,
        import_page_numbers.len(),
        output_path
    );

    Ok(())
}

#[tauri::command]
pub fn crop_pages(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    page_indices: Vec<u32>,
    margins: CropMargins,
    output_path: String,
) -> AppResult<()> {
    if page_indices.is_empty() {
        return Err(AppError::InvalidInput(
            "crop_pages requires at least one page index".to_string(),
        ));
    }

    validate_crop_margins(&margins)?;
    let (_file_guard, destination) = lock_page_edit_destination(&state, &doc_id, &output_path)?;
    let (handle, total_pages) = open_document_with_page_count(&state, &doc_id)?;
    validate_page_indices(&page_indices, total_pages, "crop_pages")?;
    let pending = PendingOutput::capture(&destination)?;

    let mut document = load_open_unencrypted_pdf_for_write(&handle)?;
    let pages = document.get_pages();
    let selected = page_indices.iter().copied().collect::<BTreeSet<_>>();

    for page_index in selected {
        let page_number = page_index + 1;
        let page_id = pages.get(&page_number).copied().ok_or_else(|| {
            AppError::InvalidInput(format!(
                "Page index {} is out of range for '{}'",
                page_index, handle.path
            ))
        })?;
        let visible = visible_page_box(&document, page_id)?;
        let rotation = page_rotation(&document, page_id)?;
        let cropped = apply_crop_margins(visible, rotation, &margins)?;
        let page_dictionary = document
            .get_object_mut(page_id)
            .and_then(|object| object.as_dict_mut())
            .map_err(|e| map_lopdf_error("Failed to read page dictionary for crop", e))?;
        page_dictionary.set(
            "CropBox",
            cropped
                .into_iter()
                .map(LopdfObject::Real)
                .collect::<Vec<_>>(),
        );
    }

    save_lopdf_document(&mut document, pending)?;

    log::info!(
        "crop_pages: cropped {} page(s) in doc={} → '{}'",
        page_indices.len(),
        doc_id,
        output_path
    );

    Ok(())
}

#[tauri::command(async)]
pub fn apply_direct_content_edits(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    additions: Vec<DirectEditAddition>,
    link_deletions: Vec<DirectEditLinkDeletion>,
    output_path: String,
) -> AppResult<DirectEditResult> {
    let (_file_guard, destination) = lock_page_edit_destination(&state, &doc_id, &output_path)?;
    let (handle, page_count) = open_document_with_page_count(&state, &doc_id)?;
    crate::commands::policy::enforce_resolved_path_allowed(
        &state.app_data_dir,
        &destination,
        "direct edit output",
    )?;
    let mut result = apply_direct_content_edits_to_copy(
        LopdfSource::Direct(&handle, &state),
        page_count,
        &additions,
        &link_deletions,
        &destination,
    )?;
    result.output_path = output_path;
    Ok(result)
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum DirectPageObjectAction {
    Transform,
    Delete,
}

#[tauri::command(async)]
pub fn edit_direct_page_object(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    page_index: u32,
    object_id: String,
    action: DirectPageObjectAction,
    bounds: Option<DirectEditBounds>,
    output_path: String,
) -> AppResult<DirectTextEditResult> {
    let edit = match (action, bounds.as_ref()) {
        (DirectPageObjectAction::Transform, Some(bounds)) => {
            objects::Edit::Transform(&object_id, bounds)
        }
        (DirectPageObjectAction::Delete, None) => objects::Edit::Delete(&object_id),
        _ => {
            return Err(AppError::InvalidInput(
                "Choose new bounds for a transform or omit them for deletion.".into(),
            ))
        }
    };
    objects::write_copy(&state, &doc_id, page_index, edit, output_path)
}

#[tauri::command(async)]
pub fn apply_direct_object_edits(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    edits: Vec<DirectObjectEdit>,
    output_path: String,
) -> AppResult<DirectTextEditResult> {
    objects::write_batch(&state, &doc_id, &edits, output_path)
}

pub fn replace_direct_text(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    page_index: u32,
    bounds: Option<DirectEditBounds>,
    search_text: String,
    replacement_text: String,
    output_path: String,
) -> AppResult<DirectTextEditResult> {
    replace_direct_text_with_font(
        state,
        doc_id,
        page_index,
        bounds,
        search_text,
        replacement_text,
        output_path,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn replace_direct_text_with_font(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    page_index: u32,
    bounds: Option<DirectEditBounds>,
    search_text: String,
    replacement_text: String,
    output_path: String,
    font_path: Option<String>,
) -> AppResult<DirectTextEditResult> {
    objects::write_copy(
        &state,
        &doc_id,
        page_index,
        objects::Edit::Replace {
            search: &search_text,
            replacement: &replacement_text,
            selection: bounds.as_ref(),
            font_path: font_path.as_deref(),
        },
        output_path,
    )
}

pub(crate) mod ipc {
    use super::{AppResult, AppState, DirectEditBounds, DirectTextEditResult, DocumentInfo};

    #[tauri::command]
    pub(crate) fn reorder_pages(
        state: tauri::State<'_, AppState>,
        doc_id: String,
        new_order: Vec<u32>,
        output_path: String,
        acknowledge_signature_invalidation: Option<bool>,
    ) -> AppResult<Option<DocumentInfo>> {
        super::reorder_pages_with_options(
            state,
            doc_id,
            new_order,
            output_path,
            acknowledge_signature_invalidation.unwrap_or(false),
        )
    }

    #[allow(clippy::too_many_arguments)]
    #[tauri::command(async)]
    pub(crate) fn replace_direct_text(
        state: tauri::State<'_, AppState>,
        doc_id: String,
        page_index: u32,
        bounds: Option<DirectEditBounds>,
        search_text: String,
        replacement_text: String,
        output_path: String,
        font_path: Option<String>,
    ) -> AppResult<DirectTextEditResult> {
        super::replace_direct_text_with_font(
            state,
            doc_id,
            page_index,
            bounds,
            search_text,
            replacement_text,
            output_path,
            font_path,
        )
    }
}

#[tauri::command(async)]
pub fn inspect_direct_page_objects(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    page_index: u32,
) -> AppResult<DirectPageObjectInspection> {
    let (handle, page_count) = open_document_with_page_count(&state, &doc_id)?;
    validate_page_indices(&[page_index], page_count, "inspect_direct_page_objects")?;
    inspect_lopdf_page_objects(load_open_pdf(&handle)?, handle.content_id, page_index)
}

// ─────────────────────────────────────────────────────────────────────────────
// Private helpers
// ─────────────────────────────────────────────────────────────────────────────

const DIRECT_EDIT_FONT_RESOURCE_BASE: &str = "F900PDFDirect";
const DIRECT_EDIT_MAX_ITEMS: usize = 512;
const DIRECT_EDIT_MAX_TEXT_BYTES: usize = 8_192;
const DIRECT_EDIT_MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;
const DIRECT_EDIT_MAX_PAGE_CONTENT_BYTES: usize = 8 * 1024 * 1024;
const DIRECT_EDIT_BOUNDS_TOLERANCE: f64 = 0.5;

#[derive(Clone, Copy)]
enum LopdfSource<'a> {
    Path(&'a str),
    Open(&'a DocumentHandle),
    Direct(&'a DocumentHandle, &'a AppState),
}

impl<'a> LopdfSource<'a> {
    fn path(self) -> &'a str {
        match self {
            Self::Path(path) => path,
            Self::Open(handle) | Self::Direct(handle, _) => &handle.path,
        }
    }

    fn load_for_write(self) -> AppResult<LopdfDocument> {
        match self {
            Self::Path(path) => load_unencrypted_pdf_for_write(path),
            Self::Open(handle) => load_open_unencrypted_pdf_for_write(handle),
            Self::Direct(handle, state) => {
                let document = load_open_unencrypted_pdf_for_write(handle)?;
                crate::commands::pdf_write::reject_pending_redactions(
                    state,
                    handle,
                    Some(&document),
                )?;
                Ok(document)
            }
        }
    }
}

struct LopdfPageSelection<'a> {
    source: LopdfSource<'a>,
    pages: Option<Vec<u32>>,
}

fn lopdf_page_count(path: &str) -> AppResult<u32> {
    let doc = load_unencrypted_pdf_for_write(path)?;
    Ok(doc.get_pages().len() as u32)
}

fn open_document_with_page_count(
    state: &tauri::State<'_, AppState>,
    doc_id: &str,
) -> AppResult<(Arc<DocumentHandle>, u32)> {
    let handle = get_open_document(state, doc_id)?;
    let total_pages = handle.page_count()?;
    Ok((handle, total_pages))
}

fn require_reorder_permission(
    source_path: &Path,
    output_path: &Path,
    signed: bool,
    acknowledged: bool,
) -> AppResult<()> {
    let preserves_original = !same_file(source_path, output_path)?;
    signed_source::require_rewrite_permission(signed, preserves_original, acknowledged)
}

fn require_current_reorder_source(source_path: &Path, content_id: uuid::Uuid) -> AppResult<()> {
    let source_changed = || {
        AppError::FileSystem(
            "The open PDF changed or was removed. Close and reopen it before continuing.".into(),
        )
    };
    if !fs::symlink_metadata(source_path).is_ok_and(|metadata| metadata.is_file()) {
        return Err(source_changed());
    }
    ensure_source_unchanged(source_path, content_id).map_err(|_| source_changed())
}

fn lock_page_edit_destination(
    state: &tauri::State<'_, AppState>,
    doc_id: &str,
    output_path: &str,
) -> AppResult<(std::sync::MutexGuard<'static, ()>, PathBuf)> {
    let file_guard = lock_document_file_operation()?;
    let output = resolve_output(Path::new(output_path))?;
    let source = get_open_document(state, doc_id)?;
    if same_file(Path::new(&source.path), &output)? {
        return Err(AppError::InvalidInput(
            "This page edit requires a separate output PDF; choose a different destination".into(),
        ));
    }
    check_open_outputs(state, std::slice::from_ref(&output))?;
    Ok((file_guard, output))
}

fn save_lopdf_page_selection(
    selections: &[LopdfPageSelection<'_>],
    output_path: &Path,
) -> AppResult<usize> {
    let pending = PendingOutput::capture(output_path)?;
    prepare_lopdf_page_selection(selections)?.save(pending)
}

fn prepare_lopdf_page_selection(selections: &[LopdfPageSelection<'_>]) -> AppResult<PageDocument> {
    let mut output = PageDocument::new();
    for selection in selections {
        let source = output.add_source(selection.source)?;
        match &selection.pages {
            Some(page_numbers) => {
                for &page_number in page_numbers {
                    output.push_page(source, page_number)?;
                }
            }
            None => {
                for page_number in 1..=output.source_page_count(source) {
                    output.push_page(source, page_number)?;
                }
            }
        }
    }

    Ok(output)
}

fn save_lopdf_document(document: &mut LopdfDocument, pending: PendingOutput<'_>) -> AppResult<()> {
    let output_path = pending.path();
    pending.write(|staging| write_lopdf_document(document, staging, output_path))
}

fn write_lopdf_document(
    document: &mut LopdfDocument,
    staging: &Path,
    output_path: &Path,
) -> AppResult<()> {
    document.save(staging).map(|_| ()).map_err(|error| {
        AppError::FileSystem(format!(
            "Failed to save edited document to '{}': {error}",
            output_path.display()
        ))
    })
}

fn validate_page_indices(page_indices: &[u32], total_pages: u32, operation: &str) -> AppResult<()> {
    for &idx in page_indices {
        if idx >= total_pages {
            return Err(AppError::InvalidInput(format!(
                "{} page index {} is out of range (document has {} pages)",
                operation, idx, total_pages
            )));
        }
    }

    Ok(())
}

fn validate_contiguous_page_indices(page_indices: &[u32], operation: &str) -> AppResult<()> {
    let mut sorted = page_indices.to_vec();
    sorted.sort_unstable();
    sorted.dedup();

    if sorted.len() != page_indices.len() {
        return Err(AppError::InvalidInput(format!(
            "{} target page indices must not contain duplicates",
            operation
        )));
    }

    if sorted.windows(2).any(|window| window[1] != window[0] + 1) {
        return Err(AppError::InvalidInput(format!(
            "{} requires one contiguous target page range",
            operation
        )));
    }

    Ok(())
}

fn resolve_source_page_numbers(
    total_pages: u32,
    source_page_indices: Option<&[u32]>,
    operation: &str,
) -> AppResult<Vec<u32>> {
    let indices = match source_page_indices {
        Some(indices) if !indices.is_empty() => {
            validate_page_indices(indices, total_pages, operation)?;
            indices.to_vec()
        }
        _ => (0..total_pages).collect(),
    };

    Ok(indices
        .into_iter()
        .map(|page_index| page_index + 1)
        .collect())
}

fn push_existing_pages(
    output: &mut PageDocument,
    source: usize,
    page_numbers: &[u32],
) -> AppResult<()> {
    for &page_number in page_numbers {
        output.push_page(source, page_number)?;
    }
    Ok(())
}

fn push_blank_pages(output: &mut PageDocument, count: u32, width: f64, height: f64) {
    for _ in 0..count {
        output.push_blank_page(width, height);
    }
}

fn resolve_blank_page_size(
    document: &LopdfDocument,
    source_path: &str,
    after_page_index: Option<u32>,
    width: Option<f64>,
    height: Option<f64>,
) -> AppResult<(f64, f64)> {
    match (width, height) {
        (Some(width), Some(height)) => {
            validate_page_size(width, height)?;
            Ok((width, height))
        }
        (None, None) => {
            let pages = document.get_pages();
            let page_number = after_page_index.unwrap_or(0) + 1;
            let page_id = pages.get(&page_number).copied().ok_or_else(|| {
                AppError::InvalidInput(format!(
                    "Page index {} is out of range for '{}'",
                    page_number - 1,
                    source_path
                ))
            })?;
            let page_box = resolve_page_box(document, page_id, b"MediaBox")
                .or_else(|| resolve_page_box(document, page_id, b"CropBox"))
                .ok_or_else(|| {
                    AppError::PdfEngine("Failed to resolve source page size".to_string())
                })?;
            let resolved_width = page_box[2] - page_box[0];
            let resolved_height = page_box[3] - page_box[1];
            validate_page_size(resolved_width, resolved_height)?;
            Ok((resolved_width, resolved_height))
        }
        _ => Err(AppError::InvalidInput(
            "Blank page width and height must be provided together".to_string(),
        )),
    }
}

fn validate_page_size(width: f64, height: f64) -> AppResult<()> {
    if !width.is_finite() || !height.is_finite() || width < 36.0 || height < 36.0 {
        return Err(AppError::InvalidInput(
            "Blank page size must be finite and at least 36 points in each dimension".to_string(),
        ));
    }

    Ok(())
}

fn validate_crop_margins(margins: &CropMargins) -> AppResult<()> {
    for (label, value) in [
        ("top", margins.top),
        ("right", margins.right),
        ("bottom", margins.bottom),
        ("left", margins.left),
    ] {
        if !value.is_finite() || value < 0.0 {
            return Err(AppError::InvalidInput(format!(
                "Crop margin '{}' must be a non-negative finite number",
                label
            )));
        }
    }

    Ok(())
}

fn apply_crop_margins(
    page_box: [f32; 4],
    rotation: i64,
    margins: &CropMargins,
) -> AppResult<[f32; 4]> {
    validate_crop_margins(margins)?;

    // Margins name displayed edges. Map them to PDF user space before insetting.
    let CropMargins {
        left,
        bottom,
        right,
        top,
    } = *margins;
    let [left, bottom, right, top] = match rotation {
        90 => [top, left, bottom, right],
        180 => [right, top, left, bottom],
        270 => [bottom, right, top, left],
        _ => [left, bottom, right, top],
    };
    let [x_min, y_min, x_max, y_max] = page_box.map(f64::from);
    let cropped =
        [x_min + left, y_min + bottom, x_max - right, y_max - top].map(|value| value as f32);

    if !cropped.into_iter().all(f32::is_finite)
        || cropped[2] <= cropped[0]
        || cropped[3] <= cropped[1]
    {
        return Err(AppError::InvalidInput(
            "Crop margins remove the entire page area".to_string(),
        ));
    }

    Ok(cropped)
}

fn resolve_page_box(
    document: &LopdfDocument,
    page_id: LopdfObjectId,
    box_name: &[u8],
) -> Option<[f64; 4]> {
    let mut current_id = page_id;

    for _ in 0..16 {
        let dictionary = document.get_object(current_id).ok()?.as_dict().ok()?;
        if let Ok(object) = dictionary.get(box_name) {
            if let Some(page_box) = pdf_box_from_object(object) {
                return Some(page_box);
            }
        }

        current_id = match dictionary.get(b"Parent").ok()? {
            LopdfObject::Reference(parent_id) => *parent_id,
            _ => return None,
        };
    }

    None
}

fn pdf_box_from_object(object: &LopdfObject) -> Option<[f64; 4]> {
    let values = object.as_array().ok()?;
    if values.len() != 4 {
        return None;
    }

    Some([
        pdf_number(&values[0])?,
        pdf_number(&values[1])?,
        pdf_number(&values[2])?,
        pdf_number(&values[3])?,
    ])
}

fn pdf_number(object: &LopdfObject) -> Option<f64> {
    match object {
        LopdfObject::Integer(value) => Some(*value as f64),
        LopdfObject::Real(value) => Some(*value as f64),
        _ => None,
    }
}

fn pdf_box_object(values: [f64; 4]) -> LopdfObject {
    LopdfObject::Array(
        values
            .into_iter()
            .map(|value| LopdfObject::Real(value as f32))
            .collect(),
    )
}

fn apply_direct_content_edits_to_copy(
    source: LopdfSource<'_>,
    page_count: u32,
    additions: &[DirectEditAddition],
    link_deletions: &[DirectEditLinkDeletion],
    output_path: &Path,
) -> AppResult<DirectEditResult> {
    if additions.is_empty() && link_deletions.is_empty() {
        return Err(AppError::InvalidInput(
            "apply_direct_content_edits requires at least one addition or link deletion"
                .to_string(),
        ));
    }
    if additions.len() + link_deletions.len() > DIRECT_EDIT_MAX_ITEMS {
        return Err(AppError::InvalidInput(format!(
            "Direct edit request cannot contain more than {} items",
            DIRECT_EDIT_MAX_ITEMS
        )));
    }

    let source_path = source.path();
    validate_direct_edit_output_path(source_path, output_path)?;
    validate_direct_edit_request(page_count, additions, link_deletions)?;

    let mut document = source.load_for_write()?;
    let pages = document.get_pages();
    if pages.len() != page_count as usize
        || pages.values().collect::<BTreeSet<_>>().len() != pages.len()
    {
        return Err(AppError::InvalidInput(
            "The document has ambiguous page references.".into(),
        ));
    }
    let mut embedded_fonts = fonts::FontSet::new(source);
    let font_id = document.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => "Helvetica",
        "Encoding" => "WinAnsiEncoding",
    });

    let mut image_counter = 0_u32;
    let mut added_content_object_count = 0_u32;
    let mut added_link_annotation_count = 0_u32;
    let mut deleted_link_annotation_count = 0_u32;

    let edited_pages = additions
        .iter()
        .map(addition_page_index)
        .chain(link_deletions.iter().map(|deletion| deletion.page_index))
        .collect::<BTreeSet<_>>();
    for page_index in edited_pages {
        let page_number = page_index + 1;
        let page_id = pages.get(&page_number).copied().ok_or_else(|| {
            AppError::PdfEngine(format!("Failed to resolve page {}", page_number))
        })?;
        let space = objects::PageSpace::for_page(&document, page_id)?;
        let additions = additions
            .iter()
            .filter(|addition| addition_page_index(addition) == page_index);
        let deletions = link_deletions
            .iter()
            .filter(|deletion| deletion.page_index == page_index);

        let mut content = String::new();
        let mut links = Vec::new();
        for addition in additions {
            validate_direct_bounds_within_page(
                addition_bounds(addition),
                space,
                "direct edit addition",
            )?;
            let commands = match addition {
                DirectEditAddition::TextBox {
                    bounds,
                    text,
                    style,
                    ..
                } => match &style.font_path {
                    Some(path) => embedded_fonts.load(&mut document, path)?.draw(
                        &mut document,
                        page_id,
                        text,
                        bounds,
                        style,
                    )?,
                    None => {
                        draw_direct_text_box(&mut document, page_id, font_id, text, bounds, style)?
                    }
                },
                DirectEditAddition::Image {
                    bounds,
                    image_data,
                    image_path,
                    ..
                } => draw_direct_image(
                    &mut document,
                    page_id,
                    &mut image_counter,
                    image_data.as_deref(),
                    image_path.as_deref(),
                    bounds,
                )?,
                DirectEditAddition::Shape {
                    bounds,
                    shape,
                    stroke_color,
                    fill_color,
                    line_width,
                    ..
                } => draw_direct_shape(
                    shape,
                    bounds,
                    stroke_color,
                    fill_color.as_deref(),
                    *line_width,
                )?,
                DirectEditAddition::Link { bounds, url, .. } => {
                    links.push((direct_link_rect(space, bounds)?, url));
                    continue;
                }
            };
            content.push_str(&commands);
            added_content_object_count += 1;
        }
        if !content.is_empty() {
            let raw_content = objects::map_insertion_content(space, content.as_bytes())?;
            append_direct_content(&mut document, page_id, raw_content)?;
        }
        deleted_link_annotation_count +=
            delete_matching_link_annotations(&mut document, page_id, space, deletions)?;
        for (rect, url) in links {
            add_link_annotation(&mut document, page_id, rect, url)?;
            added_link_annotation_count += 1;
        }
    }

    document.compress();
    publish_direct_copy(&mut document, source, output_path)?;

    Ok(DirectEditResult {
        output_path: output_path.to_string_lossy().into_owned(),
        added_content_object_count,
        added_link_annotation_count,
        deleted_link_annotation_count,
        unsupported_deletion_count: 0,
        warnings: Vec::new(),
    })
}

fn publish_direct_copy(
    document: &mut LopdfDocument,
    source: LopdfSource<'_>,
    output: &Path,
) -> AppResult<()> {
    let staging = stage_direct_copy(document, output)?;
    publish_staged_direct_copy(staging, source, output)
}

fn stage_direct_copy(document: &mut LopdfDocument, output: &Path) -> AppResult<PdfOutputStaging> {
    let staging = PdfOutputStaging::new(output.parent().unwrap_or_else(|| Path::new(".")))?;
    stage_new_pdf(document, &staging.0.join("direct-edit.pdf"), output)?;
    Ok(staging)
}

fn publish_staged_direct_copy(
    staging: PdfOutputStaging,
    source: LopdfSource<'_>,
    output: &Path,
) -> AppResult<()> {
    if let LopdfSource::Direct(handle, state) = source {
        if document_id_from_file(Path::new(&handle.path)).ok() != Some(handle.content_id)
            || !state
                .open_documents
                .lock()
                .map_err(|_| AppError::PdfEngine("Could not verify the open document.".into()))?
                .get(&handle.id)
                .is_some_and(|open| open.content_id == handle.content_id)
        {
            return Err(AppError::FileSystem(
                "The source PDF changed on disk or was closed. Reopen it before editing.".into(),
            ));
        }
        crate::commands::pdf_write::reject_pending_redactions(state, handle, None)?;
        crate::commands::policy::enforce_path_allowed(
            &state.app_data_dir,
            &handle.path,
            "direct edit source",
        )?;
        crate::commands::policy::enforce_resolved_path_allowed(
            &state.app_data_dir,
            output,
            "direct edit output",
        )?;
    }
    publish_no_clobber(&staging.0.join("direct-edit.pdf"), output).map(|_| ())
}

fn validate_direct_edit_output_path(source_path: &str, output_path: &Path) -> AppResult<()> {
    if !output_path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
    {
        return Err(AppError::InvalidInput(
            "Choose a new .pdf file for the edited copy.".into(),
        ));
    }
    if same_file(Path::new(source_path), output_path)? {
        return Err(AppError::InvalidInput(
            "Direct content edits must be saved to a separate output PDF".to_string(),
        ));
    }
    match fs::symlink_metadata(output_path) {
        Ok(_) => Err(AppError::InvalidInput(
            "Direct content edit output must not already exist; choose a new PDF path".to_string(),
        )),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

fn validate_direct_edit_request(
    page_count: u32,
    additions: &[DirectEditAddition],
    link_deletions: &[DirectEditLinkDeletion],
) -> AppResult<()> {
    for addition in additions {
        validate_page_indices(
            &[addition_page_index(addition)],
            page_count,
            "direct edit addition",
        )?;
        validate_direct_bounds(addition_bounds(addition), "direct edit addition")?;
        match addition {
            DirectEditAddition::TextBox { text, style, .. } => {
                if text.trim().is_empty() {
                    return Err(AppError::InvalidInput(
                        "Direct edit text boxes require text".to_string(),
                    ));
                }
                validate_direct_text_length(text, "direct edit text")?;
                if style.font_path.is_none() {
                    validate_direct_text_encoding(text, "direct edit text")?;
                } else {
                    fonts::validate_line(text, style.font_size)?;
                }
                validate_direct_positive_size(style.font_size, "direct edit font size")?;
                validate_direct_color(&style.color, "direct edit text color")?;
            }
            DirectEditAddition::Image {
                image_data,
                image_path,
                ..
            } => {
                let has_image_data = image_data
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .is_some();
                let has_image_path = image_path
                    .as_deref()
                    .map(str::trim)
                    .filter(|value| !value.is_empty())
                    .is_some();
                if !has_image_data && !has_image_path {
                    return Err(AppError::InvalidInput(
                        "Direct edit image additions require image data or an image path"
                            .to_string(),
                    ));
                }
                if let Some(image_path) = image_path
                    .as_deref()
                    .filter(|value| !value.trim().is_empty())
                {
                    validate_image_source_path(image_path)?;
                }
            }
            DirectEditAddition::Shape {
                stroke_color,
                fill_color,
                line_width,
                ..
            } => {
                validate_direct_color(stroke_color, "direct edit stroke color")?;
                if let Some(fill_color) = fill_color {
                    validate_direct_color(fill_color, "direct edit fill color")?;
                }
                validate_direct_line_width(*line_width)?;
            }
            DirectEditAddition::Link { url, .. } => validate_direct_url(url)?,
        }
    }

    for deletion in link_deletions {
        validate_page_indices(
            &[deletion.page_index],
            page_count,
            "direct edit link deletion",
        )?;
        validate_direct_bounds(&deletion.bounds, "direct edit link deletion")?;
        if let Some(url) = &deletion.url {
            validate_direct_url(url)?;
        }
    }

    Ok(())
}

fn addition_page_index(addition: &DirectEditAddition) -> u32 {
    match addition {
        DirectEditAddition::TextBox { page_index, .. }
        | DirectEditAddition::Image { page_index, .. }
        | DirectEditAddition::Shape { page_index, .. }
        | DirectEditAddition::Link { page_index, .. } => *page_index,
    }
}

fn addition_bounds(addition: &DirectEditAddition) -> &DirectEditBounds {
    match addition {
        DirectEditAddition::TextBox { bounds, .. }
        | DirectEditAddition::Image { bounds, .. }
        | DirectEditAddition::Shape { bounds, .. }
        | DirectEditAddition::Link { bounds, .. } => bounds,
    }
}

fn validate_direct_bounds(bounds: &DirectEditBounds, label: &str) -> AppResult<()> {
    for (field, value) in [
        ("x", bounds.x),
        ("y", bounds.y),
        ("width", bounds.width),
        ("height", bounds.height),
    ] {
        if !value.is_finite() {
            return Err(AppError::InvalidInput(format!(
                "{} bound '{}' must be finite",
                label, field
            )));
        }
    }
    if bounds.width <= 0.0 || bounds.height <= 0.0 {
        return Err(AppError::InvalidInput(format!(
            "{} bounds must have positive width and height",
            label
        )));
    }
    Ok(())
}

fn validate_direct_bounds_within_page(
    bounds: &DirectEditBounds,
    space: objects::PageSpace,
    label: &str,
) -> AppResult<()> {
    if !space.fits_display(bounds) {
        let (width, height) = space.displayed_size();
        return Err(AppError::InvalidInput(format!(
            "{} bounds must fit within page size {} x {}",
            label,
            fmt(width),
            fmt(height)
        )));
    }
    Ok(())
}

fn validate_direct_text_length(value: &str, label: &str) -> AppResult<()> {
    if value.len() > DIRECT_EDIT_MAX_TEXT_BYTES {
        return Err(AppError::InvalidInput(format!(
            "{} cannot exceed {} bytes",
            label, DIRECT_EDIT_MAX_TEXT_BYTES
        )));
    }
    Ok(())
}

fn validate_direct_text_encoding(value: &str, label: &str) -> AppResult<()> {
    if !value.is_ascii() {
        return Err(AppError::InvalidInput(format!(
            "{} currently supports ASCII text only; Unicode text boxes require an embedded font path",
            label
        )));
    }
    Ok(())
}

fn validate_direct_positive_size(value: f64, label: &str) -> AppResult<()> {
    if !value.is_finite() || value <= 0.0 || value > 240.0 {
        return Err(AppError::InvalidInput(format!(
            "{} must be finite and between 0 and 240",
            label
        )));
    }
    Ok(())
}

fn validate_direct_line_width(value: f64) -> AppResult<()> {
    if !value.is_finite() || value <= 0.0 || value > 72.0 {
        return Err(AppError::InvalidInput(
            "Direct edit line width must be finite and between 0 and 72".to_string(),
        ));
    }
    Ok(())
}

fn validate_direct_color(value: &str, label: &str) -> AppResult<()> {
    if direct_color_to_rgb(value).is_none() {
        return Err(AppError::InvalidInput(format!(
            "{} must be a 6-digit hex color",
            label
        )));
    }
    Ok(())
}

fn validate_direct_url(value: &str) -> AppResult<()> {
    let trimmed = value.trim();
    if trimmed.len() > 2048
        || !(trimmed.starts_with("https://")
            || trimmed.starts_with("http://")
            || trimmed.starts_with("mailto:"))
    {
        return Err(AppError::InvalidInput(
            "Direct edit links must use http, https, or mailto URLs".to_string(),
        ));
    }
    Ok(())
}

/// Draw application-generated overlays in visible bottom-left page coordinates.
pub(super) fn append_displayed_overlay(
    document: &mut LopdfDocument,
    page_id: LopdfObjectId,
    space: PageSpace,
    content: &[u8],
) -> AppResult<()> {
    if content.is_empty() {
        return Ok(());
    }
    let mut state = ContentState::default();
    state
        .observe(content)
        .and_then(|()| state.require_closed())
        .map_err(|_| {
            AppError::PdfEngine("Could not isolate generated PDF overlay content.".into())
        })?;

    let [a, b, c, d, x, y] = space.display_to_raw_matrix().map(|value| value as f32);
    let mut overlay = format!("q\n{a} {b} {c} {d} {x} {y} cm\n").into_bytes();
    overlay.extend_from_slice(content);
    overlay.extend_from_slice(b"\nn\nQ\n");
    append_direct_content(document, page_id, overlay)
}

/// A page's streams execute as one program. Finish the source path while
/// its saved graphics state is active before drawing in page coordinates.
fn append_direct_content(
    document: &mut LopdfDocument,
    page_id: LopdfObjectId,
    content: Vec<u8>,
) -> AppResult<()> {
    let invalid = || AppError::InvalidInput("Cannot preserve the original page contents.".into());
    let page = document.get_dictionary(page_id).map_err(|_| invalid())?;
    let original = document.get_page_contents(page_id);
    if page.has(b"Contents") {
        match page
            .get_deref(b"Contents", document)
            .map_err(|_| invalid())?
        {
            LopdfObject::Array(array) if array.len() == original.len() => {}
            LopdfObject::Stream(_) if original.len() == 1 => {}
            LopdfObject::Null if original.is_empty() => {}
            _ => return Err(invalid()),
        }
    }
    validate_original_content_state(document, &original)?;
    let stream = |document: &mut LopdfDocument, bytes| {
        LopdfObject::Reference(document.add_object(Stream::new(Dictionary::new(), bytes)))
    };
    let mut contents = Vec::new();
    if !original.is_empty() {
        contents.push(stream(document, b"q\n".to_vec()));
        contents.extend(original.into_iter().map(LopdfObject::Reference));
        contents.push(stream(document, b"\nn\nQ\n".to_vec()));
    }
    contents.push(stream(document, content));
    document
        .get_dictionary_mut(page_id)
        .map_err(|_| invalid())?
        .set("Contents", contents);
    Ok(())
}

fn validate_original_content_state(
    document: &LopdfDocument,
    streams: &[LopdfObjectId],
) -> AppResult<()> {
    let mut state = ContentState::default();
    let mut joined = Vec::new();
    let mut check_concat = false;
    let line_break = |ch| matches!(ch, b'\r' | b'\n');
    for &id in streams {
        let stream = document
            .get_object(id)
            .and_then(LopdfObject::as_stream)
            .map_err(|_| original_content_error())?;
        if stream.dict.has(b"F") {
            return Err(original_content_error());
        }
        let bytes = stream
            .get_plain_content_with_limit(DIRECT_EDIT_MAX_PAGE_CONTENT_BYTES - joined.len())
            .map_err(|_| original_content_error())?;
        state.observe(&bytes)?;
        if let (Some(&last), Some(&first)) = (joined.last(), bytes.first()) {
            check_concat |= !line_break(last) && !line_break(first);
        }
        joined.extend_from_slice(&bytes);
    }
    state.require_closed()?;

    // Reject a token or comment across a seam if exact concatenation would
    // leave open state that per-stream parsing would miss.
    if check_concat {
        let mut concatenated = ContentState::default();
        concatenated.observe(&joined)?;
        concatenated.require_closed()?;
    }
    Ok(())
}

#[derive(Default)]
struct ContentState {
    saved_graphics: usize,
    marked_content: usize,
    text: bool,
}

impl ContentState {
    fn observe(&mut self, bytes: &[u8]) -> AppResult<()> {
        let content = Content::decode_strict(bytes).map_err(|_| original_content_error())?;
        for op in content.operations {
            let operands = op.operands.as_slice();
            match (op.operator.as_str(), operands) {
                ("q", []) if !self.text => self.saved_graphics += 1,
                ("Q", []) if !self.text => {
                    self.saved_graphics = self
                        .saved_graphics
                        .checked_sub(1)
                        .ok_or_else(original_content_error)?
                }
                ("BT", []) if !self.text => self.text = true,
                ("ET", []) if self.text => self.text = false,
                ("BMC", [LopdfObject::Name(_)])
                | (
                    "BDC",
                    [LopdfObject::Name(_), LopdfObject::Dictionary(_) | LopdfObject::Name(_)],
                ) => {
                    self.marked_content += 1;
                }
                ("EMC", []) => {
                    self.marked_content = self
                        .marked_content
                        .checked_sub(1)
                        .ok_or_else(original_content_error)?
                }
                ("q" | "Q" | "BT" | "ET" | "BMC" | "BDC" | "EMC", _) => {
                    return Err(original_content_error())
                }
                _ => {}
            }
        }
        Ok(())
    }

    fn require_closed(self) -> AppResult<()> {
        // q/Q restores graphics state only. The original source must also
        // close text and marked content before the new drawing stream starts.
        if self.saved_graphics == 0 && self.marked_content == 0 && !self.text {
            Ok(())
        } else {
            Err(original_content_error())
        }
    }
}

fn original_content_error() -> AppError {
    AppError::InvalidInput("Cannot preserve the original page contents.".into())
}

fn draw_direct_text_box(
    document: &mut LopdfDocument,
    page_id: LopdfObjectId,
    font_id: LopdfObjectId,
    text: &str,
    bounds: &DirectEditBounds,
    style: &DirectEditTextStyle,
) -> AppResult<String> {
    // Preserve legacy line-break flattening and measure the actual printed
    // characters before escaping PDF string delimiters.
    let text = text.replace(['\r', '\n'], " ");
    if !text.bytes().all(|c| (32..=126).contains(&c)) {
        return Err(AppError::InvalidInput(
            "Use printable ASCII or select a TrueType font for Unicode text.".into(),
        ));
    }
    let font_size = style.font_size.clamp(6.0, 240.0);
    let padding = (font_size * 0.08).max(4.0);
    let width = objects::text_width(&text, false) * font_size;
    if width + 2.0 * padding > bounds.width || font_size > bounds.height {
        return Err(AppError::InvalidInput(
            "The text does not fit. Enlarge the text box or reduce the font size.".into(),
        ));
    }
    let font_name = set_page_resource_reference(
        document,
        page_id,
        b"Font",
        DIRECT_EDIT_FONT_RESOURCE_BASE,
        font_id,
    )?;
    let color = direct_color_to_rgb(&style.color).unwrap_or((0.0, 0.0, 0.0));
    let x = bounds.x + padding;
    // Leave room beneath the baseline for Helvetica descenders.
    let y = bounds.y + (bounds.height - font_size) / 2.0 + font_size * 0.225;
    Ok(format!(
        "q\n{} {} {} rg\nBT\n/{} {} Tf\n1 0 0 1 {} {} Tm\n({}) Tj\nET\nQ\n",
        fmt(color.0),
        fmt(color.1),
        fmt(color.2),
        font_name,
        fmt(font_size),
        fmt(x),
        fmt(y),
        escape_pdf_text(&text)
    ))
}

fn draw_direct_shape(
    shape: &DirectEditShapeKind,
    bounds: &DirectEditBounds,
    stroke_color: &str,
    fill_color: Option<&str>,
    line_width: f64,
) -> AppResult<String> {
    let stroke = direct_color_to_rgb(stroke_color).unwrap_or((0.0, 0.0, 0.0));
    let fill = fill_color.and_then(direct_color_to_rgb);
    let mut content = String::from("q\n");

    if let Some(fill) = fill {
        content.push_str(&format!(
            "{} {} {} rg\n",
            fmt(fill.0),
            fmt(fill.1),
            fmt(fill.2)
        ));
    }
    content.push_str(&format!(
        "{} {} {} RG\n{} w\n",
        fmt(stroke.0),
        fmt(stroke.1),
        fmt(stroke.2),
        fmt(line_width)
    ));

    match shape {
        DirectEditShapeKind::Rectangle => {
            content.push_str(&format!(
                "{} {} {} {} re\n{}\n",
                fmt(bounds.x),
                fmt(bounds.y),
                fmt(bounds.width),
                fmt(bounds.height),
                if fill.is_some() { "B" } else { "S" }
            ));
        }
        DirectEditShapeKind::Ellipse => {
            content.push_str(&ellipse_path(bounds));
            content.push_str(if fill.is_some() { "B\n" } else { "S\n" });
        }
        DirectEditShapeKind::Line => {
            content.push_str(&format!(
                "{} {} m\n{} {} l\nS\n",
                fmt(bounds.x),
                fmt(bounds.y),
                fmt(bounds.x + bounds.width),
                fmt(bounds.y + bounds.height)
            ));
        }
    }

    content.push_str("Q\n");
    Ok(content)
}

fn ellipse_path(bounds: &DirectEditBounds) -> String {
    let k = 0.552_284_749_8;
    let cx = bounds.x + bounds.width / 2.0;
    let cy = bounds.y + bounds.height / 2.0;
    let rx = bounds.width / 2.0;
    let ry = bounds.height / 2.0;
    format!(
        "{} {} m\n{} {} {} {} {} {} c\n{} {} {} {} {} {} c\n{} {} {} {} {} {} c\n{} {} {} {} {} {} c\n",
        fmt(cx + rx),
        fmt(cy),
        fmt(cx + rx),
        fmt(cy + k * ry),
        fmt(cx + k * rx),
        fmt(cy + ry),
        fmt(cx),
        fmt(cy + ry),
        fmt(cx - k * rx),
        fmt(cy + ry),
        fmt(cx - rx),
        fmt(cy + k * ry),
        fmt(cx - rx),
        fmt(cy),
        fmt(cx - rx),
        fmt(cy - k * ry),
        fmt(cx - k * rx),
        fmt(cy - ry),
        fmt(cx),
        fmt(cy - ry),
        fmt(cx + k * rx),
        fmt(cy - ry),
        fmt(cx + rx),
        fmt(cy - k * ry),
        fmt(cx + rx),
        fmt(cy)
    )
}

fn draw_direct_image(
    document: &mut LopdfDocument,
    page_id: LopdfObjectId,
    image_counter: &mut u32,
    image_data: Option<&str>,
    image_path: Option<&str>,
    bounds: &DirectEditBounds,
) -> AppResult<String> {
    let image_bytes = load_direct_image_bytes(image_data, image_path)?;
    if image_bytes.len() > DIRECT_EDIT_MAX_IMAGE_BYTES {
        return Err(AppError::InvalidInput(format!(
            "Direct edit image cannot exceed {} bytes",
            DIRECT_EDIT_MAX_IMAGE_BYTES
        )));
    }
    let image = super::export::decode_overlay_image(&image_bytes, "Direct edit")?;
    let (width, height, rgb, alpha) = direct_image_to_rgb_and_alpha(image);
    if width == 0 || height == 0 {
        return Err(AppError::InvalidInput(
            "Direct edit image must have positive dimensions".to_string(),
        ));
    }

    let mut image_dictionary = dictionary! {
        "Type" => "XObject",
        "Subtype" => "Image",
        "Width" => width as i64,
        "Height" => height as i64,
        "ColorSpace" => "DeviceRGB",
        "BitsPerComponent" => 8,
    };
    if let Some(alpha) = alpha {
        let mask_id = document.add_object(Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Image",
                "Width" => width as i64,
                "Height" => height as i64,
                "ColorSpace" => "DeviceGray",
                "BitsPerComponent" => 8,
            },
            alpha,
        ));
        image_dictionary.set("SMask", LopdfObject::Reference(mask_id));
    }

    let image_id = document.add_object(Stream::new(image_dictionary, rgb));
    *image_counter += 1;
    let resource_name = set_page_resource_reference(
        document,
        page_id,
        b"XObject",
        &format!("Im900PDFDirect{}", image_counter),
        image_id,
    )?;
    let (draw_width, draw_height, draw_x, draw_y) =
        fit_direct_image_in_bounds(width, height, bounds);

    Ok(format!(
        "q\n{} 0 0 {} {} {} cm\n/{} Do\nQ\n",
        fmt(draw_width),
        fmt(draw_height),
        fmt(draw_x),
        fmt(draw_y),
        resource_name
    ))
}

fn decode_direct_image_data(value: &str) -> AppResult<Vec<u8>> {
    let base64_part = value
        .split_once(',')
        .map(|(_, payload)| payload)
        .unwrap_or(value)
        .trim();
    decode_standard(base64_part)
        .map_err(|e| AppError::InvalidInput(format!("Invalid base64 image data: {e}")))
}

fn load_direct_image_bytes(
    image_data: Option<&str>,
    image_path: Option<&str>,
) -> AppResult<Vec<u8>> {
    if let Some(value) = image_data.map(str::trim).filter(|value| !value.is_empty()) {
        return decode_direct_image_data(value);
    }

    let Some(path) = image_path.map(str::trim).filter(|value| !value.is_empty()) else {
        return Err(AppError::InvalidInput(
            "Direct edit image additions require image data or an image path".to_string(),
        ));
    };
    let image_path = validate_image_source_path(path)?;
    std::fs::read(&image_path).map_err(|e| {
        AppError::FileSystem(format!(
            "Failed to read direct edit image '{}': {}",
            image_path.display(),
            e
        ))
    })
}

fn direct_image_to_rgb_and_alpha(image: DynamicImage) -> (u32, u32, Vec<u8>, Option<Vec<u8>>) {
    let rgba = image.to_rgba8();
    let (width, height) = rgba.dimensions();
    let mut rgb = Vec::with_capacity((width * height * 3) as usize);
    let mut alpha = Vec::with_capacity((width * height) as usize);
    let mut has_alpha = false;
    for pixel in rgba.pixels() {
        rgb.extend_from_slice(&[pixel[0], pixel[1], pixel[2]]);
        alpha.push(pixel[3]);
        if pixel[3] < 255 {
            has_alpha = true;
        }
    }
    (width, height, rgb, has_alpha.then_some(alpha))
}

fn fit_direct_image_in_bounds(
    width: u32,
    height: u32,
    bounds: &DirectEditBounds,
) -> (f64, f64, f64, f64) {
    let image_aspect = f64::from(width) / f64::from(height);
    let bounds_aspect = bounds.width / bounds.height;
    let (draw_width, draw_height) = if image_aspect > bounds_aspect {
        (bounds.width, bounds.width / image_aspect)
    } else {
        (bounds.height * image_aspect, bounds.height)
    };
    let draw_x = bounds.x + (bounds.width - draw_width) / 2.0;
    let draw_y = bounds.y + (bounds.height - draw_height) / 2.0;
    (draw_width, draw_height, draw_x, draw_y)
}

fn add_link_annotation(
    document: &mut LopdfDocument,
    page_id: LopdfObjectId,
    rect: [f64; 4],
    url: &str,
) -> AppResult<()> {
    let annotation_id = document.add_object(dictionary! {
        "Type" => "Annot",
        "Subtype" => "Link",
        "Rect" => pdf_box_object(rect),
        "Border" => vec![0.into(), 0.into(), 0.into()],
        "A" => dictionary! {
            "S" => "URI",
            "URI" => LopdfObject::string_literal(url.trim()),
        },
    });

    let mut annotations = page_annotations(document, page_id)?;
    annotations.push(LopdfObject::Reference(annotation_id));
    set_page_annotations(document, page_id, annotations)
}

fn delete_matching_link_annotations<'a>(
    document: &mut LopdfDocument,
    page_id: LopdfObjectId,
    space: objects::PageSpace,
    deletions: impl Iterator<Item = &'a DirectEditLinkDeletion>,
) -> AppResult<u32> {
    let deletion_specs = deletions
        .map(|deletion| {
            validate_direct_bounds_within_page(
                &deletion.bounds,
                space,
                "direct edit link deletion",
            )?;
            Ok((
                direct_link_rect(space, &deletion.bounds)?,
                deletion.url.as_deref(),
            ))
        })
        .collect::<AppResult<Vec<_>>>()?;
    if deletion_specs.is_empty() {
        return Ok(0);
    }
    let existing = page_annotations(document, page_id)?;
    if existing.is_empty() {
        return Ok(0);
    }

    let mut deleted = 0_u32;
    let mut retained = Vec::<LopdfObject>::with_capacity(existing.len());

    for annotation_ref in existing {
        let should_delete = deletion_specs.iter().any(|&(rect, url)| {
            annotation_matches_link_deletion(document, &annotation_ref, rect, url)
        });
        if should_delete {
            deleted += 1;
        } else {
            retained.push(annotation_ref);
        }
    }

    set_page_annotations(document, page_id, retained)?;
    Ok(deleted)
}

fn page_annotations(
    document: &LopdfDocument,
    page_id: LopdfObjectId,
) -> AppResult<Vec<LopdfObject>> {
    let page = document
        .get_object(page_id)
        .and_then(LopdfObject::as_dict)
        .map_err(|e| map_lopdf_error("Failed to read page annotations", e))?;
    match page.get(b"Annots") {
        Ok(LopdfObject::Array(items)) => Ok(items.clone()),
        Ok(LopdfObject::Reference(id)) => document
            .get_object(*id)
            .and_then(LopdfObject::as_array)
            .cloned()
            .map_err(|e| map_lopdf_error("Failed to read referenced page annotations", e)),
        Ok(_) | Err(_) => Ok(Vec::new()),
    }
}

fn set_page_annotations(
    document: &mut LopdfDocument,
    page_id: LopdfObjectId,
    annotations: Vec<LopdfObject>,
) -> AppResult<()> {
    let page = document
        .get_object_mut(page_id)
        .and_then(LopdfObject::as_dict_mut)
        .map_err(|e| map_lopdf_error("Failed to update page annotations", e))?;
    if annotations.is_empty() {
        page.remove(b"Annots");
    } else {
        page.set("Annots", LopdfObject::Array(annotations));
    }
    Ok(())
}

fn annotation_matches_link_deletion(
    document: &LopdfDocument,
    annotation_ref: &LopdfObject,
    target_rect: [f64; 4],
    url: Option<&str>,
) -> bool {
    let Some(annotation) = annotation_dictionary(document, annotation_ref) else {
        return false;
    };

    if annotation.get(b"Subtype").ok().and_then(|object| {
        object
            .as_name()
            .ok()
            .and_then(|bytes| std::str::from_utf8(bytes).ok())
    }) != Some("Link")
    {
        return false;
    }

    if !link_annotation_rect(document, annotation)
        .is_some_and(|rect| rectangles_match(rect, target_rect))
    {
        return false;
    }

    url.is_none_or(|url| {
        annotation_link_url(annotation).is_some_and(|existing| existing == url.trim())
    })
}

fn link_annotation_rect(document: &LopdfDocument, annotation: &Dictionary) -> Option<[f64; 4]> {
    let [x0, y0, x1, y1] = pdf_box_from_object(annotation.get_deref(b"Rect", document).ok()?)?;
    [x0, y0, x1, y1].into_iter().all(f64::is_finite).then_some([
        x0.min(x1),
        y0.min(y1),
        x0.max(x1),
        y0.max(y1),
    ])
}

fn annotation_link_url(annotation: &Dictionary) -> Option<String> {
    let action = annotation.get(b"A").ok()?.as_dict().ok()?;
    let value = action.get(b"URI").ok()?;
    if let Ok(bytes) = value.as_str() {
        return std::str::from_utf8(bytes).ok().map(ToOwned::to_owned);
    }
    value
        .as_name()
        .ok()
        .and_then(|bytes| std::str::from_utf8(bytes).ok())
        .map(ToOwned::to_owned)
}

fn rectangles_match(left: [f64; 4], right: [f64; 4]) -> bool {
    left.iter()
        .zip(right.iter())
        .all(|(left, right)| (left - right).abs() <= DIRECT_EDIT_BOUNDS_TOLERANCE)
}

fn direct_link_rect(space: objects::PageSpace, bounds: &DirectEditBounds) -> AppResult<[f64; 4]> {
    let bounds = space.bounds_to_raw(bounds)?;
    Ok([
        bounds.x,
        bounds.y,
        bounds.x + bounds.width,
        bounds.y + bounds.height,
    ])
}

fn inspect_lopdf_page_objects(
    document: LopdfDocument,
    revision: uuid::Uuid,
    page_index: u32,
) -> AppResult<DirectPageObjectInspection> {
    let page_number = page_index + 1;
    let pages = document.get_pages();
    let page_id = pages.get(&page_number).copied().ok_or_else(|| {
        AppError::InvalidInput(format!("Page index {page_index} is out of range"))
    })?;
    let space = objects::PageSpace::for_page(&document, page_id)?;
    let (page_width, page_height) = space.displayed_size();
    let mut warnings = Vec::new();

    let mut objects =
        match inspect_content_stream_objects(&document, page_id, page_index, space, revision) {
            Ok(objects) => objects,
            Err(error) => {
                warnings.push(format!(
                    "Some page content could not be inspected: {}",
                    error_message(&error)
                ));
                Vec::new()
            }
        };
    objects.extend(inspect_link_annotation_objects(
        &document, page_id, page_index, space,
    )?);

    if pages.values().filter(|&&id| id == page_id).take(2).count() != 1 {
        for object in &mut objects {
            object.object_id = None;
        }
        warnings.push(
            "Objects on this page are read-only because the PDF repeats its page reference.".into(),
        );
    }
    if objects.is_empty() {
        warnings.push(
            "No inspectable text, image, shape, or link objects were found on this page."
                .to_string(),
        );
    }

    Ok(DirectPageObjectInspection {
        page_index,
        page_width,
        page_height,
        objects,
        warnings,
    })
}

fn inspect_content_stream_objects(
    document: &LopdfDocument,
    page_id: LopdfObjectId,
    page_index: u32,
    space: objects::PageSpace,
    revision: uuid::Uuid,
) -> AppResult<Vec<DirectPageObject>> {
    let mut content = objects::read(document, page_id, page_index, space, revision)?;
    let mut objects = Vec::new();
    let mut fill_color: Option<String> = None;
    let mut stroke_color: Option<String> = None;
    let mut font_name: Option<String> = None;
    let mut font_size: Option<f64> = None;
    let mut text_origin: Option<(f64, f64)> = None;
    let mut current_matrix: Option<[f64; 6]> = None;
    let mut path_bounds: Option<[f64; 4]> = None;

    for (index, operation) in content.operations.into_iter().enumerate() {
        if let Some(hit) = content.hits.remove(&index) {
            let mut object = hit.object;
            match object.kind {
                DirectPageObjectKind::Shape => {
                    path_bounds = None;
                    object.color = stroke_color.clone().or_else(|| fill_color.clone());
                }
                DirectPageObjectKind::Text => object.color = fill_color.clone(),
                _ => {}
            }
            objects.push(object);
            continue;
        }
        match operation.operator.as_str() {
            "rg" => fill_color = rgb_operands_to_hex(&operation.operands),
            "RG" => stroke_color = rgb_operands_to_hex(&operation.operands),
            "Tf" => {
                font_name = operation.operands.first().and_then(pdf_name_string);
                font_size = operation.operands.get(1).and_then(pdf_number);
            }
            "Tm" => {
                if let Some(matrix) = matrix_operands(&operation.operands) {
                    text_origin = Some((matrix[4], matrix[5]));
                }
            }
            "Tj" => {
                if let (Some((x, y)), Some(text), Some(size)) = (
                    text_origin,
                    operation.operands.first().and_then(pdf_object_text),
                    font_size,
                ) {
                    let width = (text.chars().count() as f64 * size * 0.55).max(size * 0.5);
                    objects.push(DirectPageObject {
                        object_id: None,
                        kind: DirectPageObjectKind::Text,
                        page_index,
                        bounds: space
                            .bounds_to_display(&DirectEditBounds {
                                x,
                                y,
                                width,
                                height: size,
                            })
                            .ok(),
                        label: Some(text),
                        font_name: font_name.clone(),
                        font_size: Some(size),
                        color: fill_color.clone(),
                        target: None,
                    });
                }
            }
            "cm" => {
                current_matrix = matrix_operands(&operation.operands);
            }
            "Do" => {
                if let (Some(matrix), Some(resource_name)) = (
                    current_matrix,
                    operation.operands.first().and_then(pdf_name_string),
                ) {
                    objects.push(DirectPageObject {
                        object_id: None,
                        kind: DirectPageObjectKind::Image,
                        page_index,
                        bounds: space
                            .bounds_to_display(&objects::matrix_bounds(matrix, [1., 1.]))
                            .ok(),
                        label: Some(resource_name),
                        font_name: None,
                        font_size: None,
                        color: None,
                        target: None,
                    });
                }
            }
            "re" => {
                if let Some(bounds) = rect_operands(&operation.operands) {
                    path_bounds = Some(bounds);
                }
            }
            "m" | "l" => {
                if let Some((x, y)) = point_operands(&operation.operands) {
                    include_path_point(&mut path_bounds, x, y);
                }
            }
            "c" => {
                for chunk in operation.operands.chunks(2) {
                    if let Some((x, y)) = point_operands(chunk) {
                        include_path_point(&mut path_bounds, x, y);
                    }
                }
            }
            "S" | "B" | "b" | "f" | "F" | "f*" => {
                if let Some(bounds) = path_bounds.take() {
                    objects.push(DirectPageObject {
                        object_id: None,
                        kind: DirectPageObjectKind::Shape,
                        page_index,
                        bounds: space
                            .bounds_to_display(&DirectEditBounds {
                                x: bounds[0],
                                y: bounds[1],
                                width: (bounds[2] - bounds[0]).abs(),
                                height: (bounds[3] - bounds[1]).abs(),
                            })
                            .ok(),
                        label: Some(
                            match operation.operator.as_str() {
                                "S" => "stroked path",
                                "B" | "b" => "filled and stroked path",
                                _ => "filled path",
                            }
                            .to_string(),
                        ),
                        font_name: None,
                        font_size: None,
                        color: stroke_color.clone().or_else(|| fill_color.clone()),
                        target: None,
                    });
                }
            }
            "Q" => current_matrix = None,
            _ => {}
        }
    }

    Ok(objects)
}

fn inspect_link_annotation_objects(
    document: &LopdfDocument,
    page_id: LopdfObjectId,
    page_index: u32,
    space: objects::PageSpace,
) -> AppResult<Vec<DirectPageObject>> {
    let mut objects = Vec::new();
    for annotation_ref in page_annotations(document, page_id)? {
        let Some(annotation) = annotation_dictionary(document, &annotation_ref) else {
            continue;
        };
        if annotation.get(b"Subtype").ok().and_then(|object| {
            object
                .as_name()
                .ok()
                .and_then(|bytes| std::str::from_utf8(bytes).ok())
        }) != Some("Link")
        {
            continue;
        }
        let bounds = link_annotation_rect(document, annotation).and_then(|[x0, y0, x1, y1]| {
            space
                .bounds_to_display(&DirectEditBounds {
                    x: x0,
                    y: y0,
                    width: x1 - x0,
                    height: y1 - y0,
                })
                .ok()
        });
        objects.push(DirectPageObject {
            object_id: None,
            kind: DirectPageObjectKind::Link,
            page_index,
            bounds,
            label: Some("link annotation".to_string()),
            font_name: None,
            font_size: None,
            color: None,
            target: annotation_link_url(annotation),
        });
    }
    Ok(objects)
}

fn annotation_dictionary<'a>(
    document: &'a LopdfDocument,
    annotation_ref: &'a LopdfObject,
) -> Option<&'a Dictionary> {
    match annotation_ref {
        LopdfObject::Reference(id) => document.get_dictionary(*id).ok(),
        LopdfObject::Dictionary(dictionary) => Some(dictionary),
        _ => None,
    }
}

fn matrix_operands(operands: &[LopdfObject]) -> Option<[f64; 6]> {
    if operands.len() != 6 {
        return None;
    }
    Some([
        pdf_number(&operands[0])?,
        pdf_number(&operands[1])?,
        pdf_number(&operands[2])?,
        pdf_number(&operands[3])?,
        pdf_number(&operands[4])?,
        pdf_number(&operands[5])?,
    ])
}

fn rect_operands(operands: &[LopdfObject]) -> Option<[f64; 4]> {
    if operands.len() != 4 {
        return None;
    }
    let x = pdf_number(&operands[0])?;
    let y = pdf_number(&operands[1])?;
    let width = pdf_number(&operands[2])?;
    let height = pdf_number(&operands[3])?;
    Some([x, y, x + width, y + height])
}

fn point_operands(operands: &[LopdfObject]) -> Option<(f64, f64)> {
    if operands.len() < 2 {
        return None;
    }
    Some((pdf_number(&operands[0])?, pdf_number(&operands[1])?))
}

fn include_path_point(bounds: &mut Option<[f64; 4]>, x: f64, y: f64) {
    match bounds {
        Some(values) => {
            values[0] = values[0].min(x);
            values[1] = values[1].min(y);
            values[2] = values[2].max(x);
            values[3] = values[3].max(y);
        }
        None => *bounds = Some([x, y, x, y]),
    }
}

fn rgb_operands_to_hex(operands: &[LopdfObject]) -> Option<String> {
    if operands.len() != 3 {
        return None;
    }
    Some(rgb_to_hex(
        pdf_number(&operands[0])?,
        pdf_number(&operands[1])?,
        pdf_number(&operands[2])?,
    ))
}

fn rgb_to_hex(red: f64, green: f64, blue: f64) -> String {
    fn channel(value: f64) -> u8 {
        (value.clamp(0.0, 1.0) * 255.0).round() as u8
    }
    format!(
        "#{:02x}{:02x}{:02x}",
        channel(red),
        channel(green),
        channel(blue)
    )
}

fn pdf_name_string(object: &LopdfObject) -> Option<String> {
    object
        .as_name()
        .ok()
        .and_then(|bytes| std::str::from_utf8(bytes).ok())
        .map(ToOwned::to_owned)
}

fn pdf_object_text(object: &LopdfObject) -> Option<String> {
    object
        .as_str()
        .ok()
        .and_then(|bytes| std::str::from_utf8(bytes).ok())
        .filter(|text| !text.chars().any(char::is_control))
        .map(ToOwned::to_owned)
}

fn error_message(error: &AppError) -> String {
    match error {
        AppError::InvalidInput(message)
        | AppError::FileSystem(message)
        | AppError::PdfEngine(message)
        | AppError::Database(message)
        | AppError::NotFound(message)
        | AppError::Unauthorized(message) => message.clone(),
    }
}

fn set_page_resource_reference(
    document: &mut LopdfDocument,
    page_id: LopdfObjectId,
    resource_kind: &[u8],
    resource_name: &str,
    object_id: LopdfObjectId,
) -> AppResult<String> {
    let resources = resolve_page_resources(document, page_id)?;
    register_page_resource(
        document,
        page_id,
        resources,
        resource_kind,
        resource_name,
        object_id,
    )
}

pub(super) fn set_overlay_page_resource_reference(
    document: &mut LopdfDocument,
    page_id: LopdfObjectId,
    resource_kind: &[u8],
    resource_name: &str,
    object_id: LopdfObjectId,
) -> AppResult<String> {
    let (entry, crossed_null) = inherited_page_resources(document, page_id)?;
    // Some readers treat a null entry as masking the inherited resources.
    // Materializing them could change the source art in a flattened copy.
    if crossed_null && entry.is_some_and(|resources| !resources.is_empty()) {
        return Err(AppError::PdfEngine(
            "Ambiguous PDF page resources from a null entry and inherited resources.".into(),
        ));
    }
    let resources = entry.cloned().unwrap_or_default();
    register_page_resource(
        document,
        page_id,
        resources,
        resource_kind,
        resource_name,
        object_id,
    )
}

fn register_page_resource(
    document: &mut LopdfDocument,
    page_id: LopdfObjectId,
    mut resources: Dictionary,
    resource_kind: &[u8],
    resource_name: &str,
    object_id: LopdfObjectId,
) -> AppResult<String> {
    let mut group = if resources.has(resource_kind) {
        let group = resources
            .get_deref(resource_kind, document)
            .map_err(|e| map_lopdf_error("Unresolved PDF resource group", e))?;
        match group {
            LopdfObject::Null => Dictionary::new(),
            _ => group
                .as_dict()
                .cloned()
                .map_err(|e| map_lopdf_error("Invalid PDF resource group", e))?,
        }
    } else {
        Dictionary::new()
    };
    let assigned_name = available_resource_name(&group, resource_name, object_id);
    group.set(assigned_name.as_str(), LopdfObject::Reference(object_id));
    resources.set(resource_kind.to_vec(), LopdfObject::Dictionary(group));

    let page_dictionary = document
        .get_object_mut(page_id)
        .and_then(LopdfObject::as_dict_mut)
        .map_err(|e| map_lopdf_error("Failed to update page resources", e))?;
    page_dictionary.set("Resources", LopdfObject::Dictionary(resources));
    Ok(assigned_name)
}

fn available_resource_name(
    group: &Dictionary,
    preferred_name: &str,
    object_id: LopdfObjectId,
) -> String {
    if resource_name_can_be_used(group, preferred_name, object_id) {
        return preferred_name.to_string();
    }

    for suffix in 1..=group.len() + 1 {
        let candidate = format!("{preferred_name}_{suffix}");
        if resource_name_can_be_used(group, &candidate, object_id) {
            return candidate;
        }
    }

    unreachable!("more distinct names than entries in this resource group")
}

fn resource_name_can_be_used(
    group: &Dictionary,
    resource_name: &str,
    object_id: LopdfObjectId,
) -> bool {
    match group.get(resource_name.as_bytes()) {
        Ok(LopdfObject::Reference(existing_id)) => *existing_id == object_id,
        Ok(_) => false,
        Err(_) => true,
    }
}

fn resolve_page_resources(
    document: &LopdfDocument,
    page_id: LopdfObjectId,
) -> AppResult<Dictionary> {
    let (entry, _) = inherited_page_resources(document, page_id)?;
    Ok(entry.cloned().unwrap_or_default())
}

fn inherited_page_resources(
    document: &LopdfDocument,
    page_id: LopdfObjectId,
) -> AppResult<(Option<&Dictionary>, bool)> {
    let (entry, crossed_null) =
        crate::commands::annotation_export::inherited_entry(document, page_id, b"Resources")?;
    let entry = entry
        .map(|resources| {
            resources
                .as_dict()
                .map_err(|e| map_lopdf_error("Invalid inherited page resources", e))
        })
        .transpose()?;
    Ok((entry, crossed_null))
}

fn direct_color_to_rgb(value: &str) -> Option<(f64, f64, f64)> {
    let hex = value.trim().strip_prefix('#').unwrap_or(value.trim());
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let red = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let green = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let blue = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some((
        f64::from(red) / 255.0,
        f64::from(green) / 255.0,
        f64::from(blue) / 255.0,
    ))
}

fn escape_pdf_text(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('(', "\\(")
        .replace(')', "\\)")
}

fn fmt(value: f64) -> String {
    if value.is_finite() {
        format!("{value:.3}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string()
    } else {
        "0".to_string()
    }
}

fn rotate_lopdf_pages(
    source: LopdfSource<'_>,
    page_indices: &[u32],
    degrees: i64,
    output_path: &Path,
) -> AppResult<()> {
    let pending = PendingOutput::capture(output_path)?;
    let mut document = source.load_for_write()?;
    let pages = document.get_pages();

    for page_index in page_indices {
        let page_number = page_index + 1;
        let page_id = pages.get(&page_number).copied().ok_or_else(|| {
            AppError::InvalidInput(format!(
                "Page index {} is out of range for '{}'",
                page_index,
                source.path()
            ))
        })?;
        let current_rotation = page_rotation(&document, page_id)?;
        let next_rotation = (current_rotation + degrees).rem_euclid(360);
        let page_dictionary = document
            .get_object_mut(page_id)
            .and_then(|object| object.as_dict_mut())
            .map_err(|e| map_lopdf_error("Failed to read page dictionary for rotation", e))?;
        // An explicit zero overrides any rotation inherited from the page tree.
        page_dictionary.set("Rotate", next_rotation);
    }

    save_lopdf_document(&mut document, pending)
}

fn map_lopdf_error(context: &str, error: lopdf::Error) -> AppError {
    AppError::PdfEngine(format!("{context}: {error:?}"))
}

fn validate_merge_request(paths: &[String], output_path: &Path) -> AppResult<Vec<PathBuf>> {
    let inputs = paths
        .iter()
        .map(|path| validate_pdf_source_path(path))
        .collect::<AppResult<Vec<_>>>()?;
    check_outputs(&[output_path.to_path_buf()], &inputs)?;
    Ok(inputs)
}

fn validate_split_request(
    path: &str,
    ranges: &[PageRange],
    output_dir: &str,
) -> AppResult<(std::path::PathBuf, std::path::PathBuf)> {
    let source_path = validate_pdf_source_path(path)?;
    let out_dir = validate_output_directory(output_dir)?;

    for (i, range) in ranges.iter().enumerate() {
        if !range.is_valid() {
            return Err(AppError::InvalidInput(format!(
                "Range {} is invalid: start ({}) > end ({})",
                i, range.start, range.end
            )));
        }
    }

    Ok((source_path, out_dir))
}

#[cfg(test)]
mod tests {
    use super::{
        annotation_link_url, apply_crop_margins, apply_direct_content_edits_to_copy,
        document_id_from_file, inspect_lopdf_page_objects, require_current_reorder_source,
        require_reorder_permission, validate_contiguous_page_indices, validate_crop_margins,
        validate_merge_request, validate_split_request, CropMargins, DirectEditAddition,
        DirectEditBounds, DirectEditLinkDeletion, DirectEditShapeKind, DirectEditTextStyle,
        DirectPageObjectKind, LopdfSource, PageRange, PendingOutput,
    };
    use crate::utils::error::AppError;
    use lopdf::{dictionary, Document as LopdfDocument, Object as LopdfObject, Stream};
    use std::fs;
    use std::path::PathBuf;

    #[test]
    fn split_collision_rolls_back_only_unmodified_published_parts() {
        for (rename, edited) in [(false, false), (true, false), (false, true), (true, true)] {
            let directory = temp_path("split");
            fs::create_dir(&directory).unwrap();
            let staging = super::PdfOutputStaging::new(&directory).unwrap();
            let staged = [staging.0.join("one.pdf"), staging.0.join("two.pdf")];
            let outputs = [directory.join("one.pdf"), directory.join("two.pdf")];
            fs::write(&staged[0], b"first output").unwrap();
            fs::write(&staged[1], b"second output").unwrap();

            let result = super::publish_split_parts(&staged, &outputs, |source, output| {
                if output == outputs[0] && rename {
                    fs::rename(source, output)?;
                    return Ok(false);
                }
                if output == outputs[1] {
                    if edited {
                        fs::write(&outputs[0], b"external change to the same file")?;
                    }
                    fs::write(output, b"other writer won this file")?;
                }
                super::publish_no_clobber(source, output)
            });

            assert!(result.is_err());
            if edited {
                assert_eq!(
                    fs::read(&outputs[0]).unwrap(),
                    b"external change to the same file"
                );
            } else {
                assert!(!outputs[0].exists());
            }
            assert_eq!(
                fs::read(&outputs[1]).unwrap(),
                b"other writer won this file"
            );
            drop(staging);
            fs::remove_dir_all(directory).unwrap();
        }
    }

    #[cfg(unix)]
    #[test]
    fn staged_page_edit_uses_resolved_target_if_requested_symlink_changes() {
        let directory = temp_path("pin");
        fs::create_dir(&directory).unwrap();
        let target = directory.join("closed.pdf");
        let protected = directory.join("source.pdf");
        let alias = directory.join("output.pdf");
        fs::write(&target, b"old target bytes").unwrap();
        fs::write(&protected, b"source bytes").unwrap();
        std::os::unix::fs::symlink(&target, &alias).unwrap();
        let destination = super::resolve_output(&alias).unwrap();

        crate::commands::file::stage_pdf_replacement(&destination, |staging| {
            fs::remove_file(&alias)?;
            std::os::unix::fs::symlink(&protected, &alias)?;
            fs::write(staging, b"written to the validated target")?;
            Ok(())
        })
        .unwrap();

        assert_eq!(
            fs::read(&target).unwrap(),
            b"written to the validated target"
        );
        assert_eq!(fs::read(&protected).unwrap(), b"source bytes");
        assert_eq!(fs::read_link(&alias).unwrap(), protected);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn staged_page_edit_keeps_existing_pdf_after_partial_write() {
        let output = temp_path("pdf");
        let original = include_bytes!("../../../tests/fixtures/native-smoke.pdf");
        fs::write(&output, original).expect("existing PDF should be writable");
        let mut staging_path = None;
        let result: Result<(), AppError> =
            crate::commands::file::stage_pdf_replacement(&output, |staging| {
                staging_path = Some(staging.to_owned());
                fs::write(staging, b"%PDF-1.7\ntruncated test output")?;
                Err(AppError::FileSystem("simulated write failure".into()))
            });
        let saved = fs::read(&output).expect("existing PDF should be readable");
        fs::remove_file(output).unwrap();
        assert_eq!(saved, original);
        assert!(!staging_path.expect("writer should have run").exists());
        assert!(
            matches!(result, Err(AppError::FileSystem(message)) if message == "simulated write failure")
        );
    }

    #[test]
    fn signed_reorder_requires_acknowledgement_and_rejects_source_aliases() {
        let directory = temp_path("directory");
        fs::create_dir(&directory).unwrap();
        let source = directory.join("source.pdf");
        let copy = directory.join("copy.pdf");
        fs::write(&source, b"synthetic signed source").unwrap();

        assert!(require_reorder_permission(&source, &source, false, false).is_ok());
        assert!(require_reorder_permission(&source, &source, true, true).is_err());
        assert!(require_reorder_permission(&source, &copy, true, false).is_err());
        assert!(require_reorder_permission(&source, &copy, true, true).is_ok());

        let hard_link = directory.join("hard-link.pdf");
        fs::hard_link(&source, &hard_link).unwrap();
        assert!(require_reorder_permission(&source, &hard_link, true, true).is_err());
        #[cfg(unix)]
        {
            let soft_link = directory.join("soft-link.pdf");
            std::os::unix::fs::symlink(&source, &soft_link).unwrap();
            assert!(require_reorder_permission(&source, &soft_link, true, true).is_err());
        }
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn reordered_copy_does_not_publish_when_source_changes_during_staging() {
        let source = temp_path("pdf");
        let output = temp_path("pdf");
        fs::write(&source, b"synthetic original").unwrap();
        let content_id = document_id_from_file(&source).unwrap();

        let staged = PendingOutput::capture(&output)
            .unwrap()
            .stage(|path| {
                fs::write(path, b"reordered pages")?;
                fs::write(&source, b"synthetic modified")?;
                Ok(())
            })
            .unwrap();

        assert!(staged
            .install(|| require_current_reorder_source(&source, content_id))
            .is_err());
        assert!(!output.exists());
        assert_eq!(fs::read(&source).unwrap(), b"synthetic modified");
        fs::remove_file(source).unwrap();
    }

    fn temp_path(extension: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "900pdf-edit-validation-{}.{}",
            uuid::Uuid::new_v4(),
            extension
        ))
    }

    fn write_blank_pdf(path: &PathBuf) {
        let mut document = LopdfDocument::with_version("1.5");
        let pages_id = document.add_object(dictionary! {
            "Type" => "Pages",
            "Kids" => Vec::<LopdfObject>::new(),
            "Count" => 0,
        });
        let content_id = document.add_object(Stream::new(dictionary! {}, Vec::new()));
        let page_id = document.add_object(dictionary! {
            "Type" => "Page",
            "Parent" => LopdfObject::Reference(pages_id),
            "MediaBox" => vec![0.into(), 0.into(), 300.into(), 300.into()],
            "Resources" => dictionary! {},
            "Contents" => LopdfObject::Reference(content_id),
        });
        let pages = document
            .get_object_mut(pages_id)
            .and_then(LopdfObject::as_dict_mut)
            .expect("pages dictionary should exist");
        pages.set("Kids", vec![LopdfObject::Reference(page_id)]);
        pages.set("Count", 1);
        let catalog_id = document.add_object(dictionary! {
            "Type" => "Catalog",
            "Pages" => LopdfObject::Reference(pages_id),
        });
        document.trailer.set("Root", catalog_id);
        document.save(path).expect("blank test PDF should save");
    }

    fn write_test_png(path: &PathBuf) {
        use image::{ImageBuffer, ImageFormat, Rgba};

        let image: ImageBuffer<Rgba<u8>, Vec<u8>> =
            ImageBuffer::from_pixel(1, 1, Rgba([20, 120, 220, 192]));
        image::DynamicImage::ImageRgba8(image)
            .save_with_format(path, ImageFormat::Png)
            .expect("direct edit test image should save as PNG");
    }

    #[test]
    fn validate_merge_request_rejects_non_pdf_source_before_pdfium_load() {
        let first = temp_path("pdf");
        let second = temp_path("txt");
        let output = temp_path("pdf");
        fs::write(&first, b"%PDF-1.7\n").expect("test PDF path should be writable");
        fs::write(&second, b"not a pdf").expect("test text path should be writable");

        let err = validate_merge_request(
            &[
                first.to_string_lossy().to_string(),
                second.to_string_lossy().to_string(),
            ],
            &output,
        )
        .expect_err("non-PDF merge source should fail validation");

        match err {
            AppError::InvalidInput(message) => assert!(message.contains("Expected a .pdf file")),
            other => panic!("unexpected error variant: {other:?}"),
        }

        fs::remove_file(first).expect("test PDF path should be removable");
        fs::remove_file(second).expect("test text path should be removable");
    }

    #[test]
    fn validate_split_request_rejects_non_pdf_source_before_pdfium_load() {
        let source = temp_path("txt");
        fs::write(&source, b"not a pdf").expect("test text path should be writable");
        let output_dir = std::env::temp_dir();

        let err = validate_split_request(
            source.to_str().unwrap(),
            &[PageRange { start: 0, end: 0 }],
            output_dir.to_str().unwrap(),
        )
        .expect_err("non-PDF split source should fail validation");

        match err {
            AppError::InvalidInput(message) => assert!(message.contains("Expected a .pdf file")),
            other => panic!("unexpected error variant: {other:?}"),
        }

        fs::remove_file(source).expect("test text path should be removable");
    }

    #[test]
    fn validate_split_request_rejects_invalid_range_before_pdfium_load() {
        let source = temp_path("pdf");
        fs::write(&source, b"%PDF-1.7\n").expect("test PDF path should be writable");
        let output_dir = std::env::temp_dir();

        let err = validate_split_request(
            source.to_str().unwrap(),
            &[PageRange { start: 3, end: 1 }],
            output_dir.to_str().unwrap(),
        )
        .expect_err("invalid split range should fail validation");

        match err {
            AppError::InvalidInput(message) => assert!(message.contains("Range 0 is invalid")),
            other => panic!("unexpected error variant: {other:?}"),
        }

        fs::remove_file(source).expect("test PDF path should be removable");
    }

    #[test]
    fn validate_crop_margins_rejects_negative_values() {
        let err = validate_crop_margins(&CropMargins {
            top: 0.0,
            right: -1.0,
            bottom: 0.0,
            left: 0.0,
        })
        .expect_err("negative margins should fail validation");

        match err {
            AppError::InvalidInput(message) => assert!(message.contains("right")),
            other => panic!("unexpected error variant: {other:?}"),
        }
    }

    #[test]
    fn validate_contiguous_page_indices_rejects_gapped_replacements() {
        let err = validate_contiguous_page_indices(&[1, 3], "replace_pages_from_pdf")
            .expect_err("non-contiguous target pages should fail validation");

        match err {
            AppError::InvalidInput(message) => assert!(message.contains("contiguous")),
            other => panic!("unexpected error variant: {other:?}"),
        }
    }

    #[test]
    fn apply_crop_margins_rejects_impossible_crop() {
        let err = apply_crop_margins(
            [0.0, 0.0, 100.0, 100.0],
            0,
            &CropMargins {
                top: 40.0,
                right: 60.0,
                bottom: 70.0,
                left: 50.0,
            },
        )
        .expect_err("crop that removes the page should fail");

        match err {
            AppError::InvalidInput(message) => assert!(message.contains("entire page")),
            other => panic!("unexpected error variant: {other:?}"),
        }
    }

    #[test]
    fn apply_crop_margins_rejects_a_crop_that_collapses_at_pdf_precision() {
        let err = apply_crop_margins(
            [16_777_218., 0., 16_777_220., 100.],
            0,
            &CropMargins {
                top: 0.,
                right: 0.8,
                bottom: 0.,
                left: 1.1,
            },
        )
        .unwrap_err();
        assert!(matches!(err, AppError::InvalidInput(message) if message.contains("entire page")));
    }

    #[test]
    fn standard_text_fits_its_box_and_uses_winansi_punctuation() {
        let source = temp_path("pdf");
        let output = temp_path("pdf");
        write_blank_pdf(&source);
        let write = |text: &str, x, width, height| {
            apply_direct_content_edits_to_copy(
                LopdfSource::Path(source.to_str().unwrap()),
                1,
                &[DirectEditAddition::TextBox {
                    page_index: 0,
                    bounds: DirectEditBounds {
                        x,
                        y: 0.0,
                        width,
                        height,
                    },
                    text: text.into(),
                    style: DirectEditTextStyle {
                        font_path: None,
                        font_size: 14.0,
                        color: "#111111".into(),
                    },
                }],
                &[],
                &output,
            )
        };
        for result in [
            write("W", 299.0, 1.0, 20.0),
            write("W", 280.0, 20.0, 20.0),
            write("descender", 0.0, 200.0, 12.0),
            write("bad\tcontrol", 0.0, 200.0, 20.0),
        ] {
            assert!(matches!(result, Err(AppError::InvalidInput(_))));
            assert!(!output.exists());
        }
        write("It's\n`ok`", 0.0, 100.0, 20.0).unwrap();
        let document = LopdfDocument::load(&output).unwrap();
        let page = document.get_pages()[&1];
        let content = String::from_utf8(document.get_page_content(page)).unwrap();
        assert!(content.contains("(It's `ok`) Tj"));
        let resources = super::resolve_page_resources(&document, page).unwrap();
        let font = resources
            .get(b"Font")
            .unwrap()
            .as_dict()
            .unwrap()
            .get_deref(b"F900PDFDirect", &document)
            .unwrap()
            .as_dict()
            .unwrap();
        assert_eq!(
            font.get(b"Encoding").unwrap().as_name().unwrap(),
            b"WinAnsiEncoding"
        );
        fs::remove_file(source).unwrap();
        fs::remove_file(output).unwrap();
    }

    #[test]
    fn direct_additions_isolate_inherited_transforms_and_preserve_shared_streams() {
        let mut document = LopdfDocument::new();
        let data = b"2 0 0 2 45 45 cm\n0 0 20 20 re W n";
        let stream = document.add_object(Stream::new(dictionary! {}, data.to_vec()));
        let content = document.add_object(vec![LopdfObject::Reference(stream)]);
        let page = document.add_object(dictionary! {"Contents" => content});
        let shared = document.add_object(dictionary! {"Contents" => content});
        super::append_direct_content(&mut document, page, b"q\nQ\n".to_vec()).unwrap();
        let ids = document.get_page_contents(page);
        assert_eq!(ids.len(), 4);
        assert_eq!(ids[1], stream);
        assert_eq!(document.get_page_contents(shared), vec![stream]);
        let raw = |id| {
            document
                .get_object(id)
                .unwrap()
                .as_stream()
                .unwrap()
                .content
                .as_slice()
        };
        assert_eq!(raw(ids[0]), b"q\n");
        assert_eq!(raw(ids[1]), data);
        assert_eq!(raw(ids[2]), b"\nn\nQ\n");
        assert_eq!(raw(ids[3]), b"q\nQ\n");
        let broken = document.add_object(dictionary! {"Contents" => vec![LopdfObject::Null]});
        assert!(super::append_direct_content(&mut document, broken, vec![]).is_err());
    }

    #[test]
    fn displayed_overlays_scope_one_rotation_and_leave_shared_source_streams_intact() {
        const ORIGINAL: &[u8] = b"2 0 0 2 3 4 cm\n0 0 15 15 re W";
        const OVERLAY: &[u8] = b"q 0 1 0 rg 10 20 24 18 re f Q\n";
        for (rotation, matrix) in [
            (0, [1., 0., 0., 1., 20., 30.]),
            (90, [0., 1., -1., 0., 270., 30.]),
            (180, [-1., 0., 0., -1., 270., 240.]),
            (270, [0., -1., 1., 0., 20., 240.]),
        ] {
            let mut document = LopdfDocument::new();
            let pages = document.new_object_id();
            let stream = document.add_object(Stream::new(dictionary! {}, ORIGINAL.to_vec()));
            let shared_list = document.add_object(vec![LopdfObject::Reference(stream)]);
            let page = document.add_object(
                dictionary! { "Type" => "Page", "Parent" => pages, "Contents" => shared_list },
            );
            let sibling = document.add_object(
                dictionary! { "Type" => "Page", "Parent" => pages, "Contents" => shared_list },
            );
            document.set_object(pages, dictionary! {
                "Type" => "Pages", "Kids" => vec![LopdfObject::Reference(page), LopdfObject::Reference(sibling)], "Count" => 2,
                "MediaBox" => vec![0.into(), 0.into(), 300.into(), 300.into()],
                "CropBox" => vec![20.into(), 30.into(), 270.into(), 240.into()], "Rotate" => rotation,
            });
            let catalog =
                document.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
            document.trailer.set("Root", catalog);
            let space = super::PageSpace::for_page(&document, page).unwrap();

            let original_size = document.objects.len();
            super::append_displayed_overlay(&mut document, page, space, b"").unwrap();
            assert!(super::append_displayed_overlay(&mut document, page, space, b"Q").is_err());
            assert_eq!(document.objects.len(), original_size);
            assert_eq!(document.get_page_contents(page), [stream]);

            super::append_displayed_overlay(&mut document, page, space, OVERLAY).unwrap();
            let ids = document.get_page_contents(page);
            assert_eq!(ids.len(), 4);
            assert_eq!(ids[1], stream);
            assert_eq!(document.get_page_contents(sibling), [stream]);
            let raw = |id| {
                document
                    .get_object(id)
                    .unwrap()
                    .as_stream()
                    .unwrap()
                    .content
                    .as_slice()
            };
            assert_eq!(raw(ids[0]), b"q\n");
            assert_eq!(raw(stream), ORIGINAL);
            assert_eq!(raw(ids[2]), b"\nn\nQ\n");
            let content = super::Content::decode_strict(raw(ids[3])).unwrap();
            let operations = content.operations;
            assert_eq!(
                operations
                    .iter()
                    .map(|op| op.operator.as_str())
                    .collect::<Vec<_>>(),
                ["q", "cm", "q", "rg", "re", "f", "Q", "n", "Q"]
            );
            assert_eq!(
                super::matrix_operands(&operations[1].operands),
                Some(matrix)
            );
            assert_eq!(
                super::rect_operands(&operations[4].operands),
                Some([10., 20., 34., 38.])
            );
        }
    }

    #[test]
    fn direct_additions_preserve_deep_inherited_resources_and_reject_broken_groups() {
        use lopdf::{dictionary, Document, Object};
        let mut document = Document::new();
        let original = document.add_object(dictionary! { "Type" => "Font" });
        let new_font = document.add_object(dictionary! { "Type" => "Font" });
        let fonts = document.add_object(dictionary! { "Original" => original });
        let resources =
            document.add_object(dictionary! { "Font" => fonts, "XObject" => dictionary!{} });
        let mut parent = document.add_object(dictionary! { "Resources" => resources });
        for _ in 0..24 {
            parent = document.add_object(dictionary! { "Parent" => parent });
        }
        let page =
            document.add_object(dictionary! { "Parent" => parent, "Resources" => Object::Null });
        let name =
            super::set_page_resource_reference(&mut document, page, b"Font", "Original", new_font)
                .unwrap();
        let updated = super::resolve_page_resources(&document, page).unwrap();
        assert!(updated.has(b"XObject"));
        let group = updated.get(b"Font").unwrap().as_dict().unwrap();
        assert_eq!(
            group.get(b"Original").unwrap().as_reference().unwrap(),
            original
        );
        assert_eq!(
            group.get(name.as_bytes()).unwrap().as_reference().unwrap(),
            new_font
        );
        assert_eq!(document.get_dictionary(fonts).unwrap().len(), 1);
        let invalid = document.add_object(
            dictionary! { "Resources" => dictionary!{ "Font" => Object::Reference((99_999, 0)) } },
        );
        assert!(super::set_page_resource_reference(
            &mut document,
            invalid,
            b"Font",
            "New",
            new_font
        )
        .is_err());
    }

    #[test]
    fn resource_copy_refuses_a_null_that_could_mask_inherited_source_art() {
        let mut document = LopdfDocument::new();
        let old_font =
            document.add_object(dictionary! { "Type" => "Font", "BaseFont" => "Courier" });
        let new_font =
            document.add_object(dictionary! { "Type" => "Font", "BaseFont" => "Helvetica" });
        let resources =
            document.add_object(dictionary! { "Font" => dictionary! { "Existing" => old_font } });
        let parent = document.add_object(dictionary! { "Resources" => resources });
        let page = document
            .add_object(dictionary! { "Parent" => parent, "Resources" => LopdfObject::Null });
        let result = super::set_overlay_page_resource_reference(
            &mut document,
            page,
            b"Font",
            "Overlay",
            new_font,
        );
        assert!(
            matches!(result, Err(AppError::PdfEngine(message)) if message.contains("Ambiguous PDF page resources"))
        );
        assert_eq!(
            document
                .get_dictionary(page)
                .unwrap()
                .get(b"Resources")
                .unwrap(),
            &LopdfObject::Null
        );
        assert_eq!(
            document
                .get_dictionary(resources)
                .unwrap()
                .get(b"Font")
                .unwrap()
                .as_dict()
                .unwrap()
                .len(),
            1
        );

        let page_without_ancestor =
            document.add_object(dictionary! { "Resources" => LopdfObject::Null });
        assert_eq!(
            super::set_overlay_page_resource_reference(
                &mut document,
                page_without_ancestor,
                b"Font",
                "Overlay",
                new_font
            )
            .unwrap(),
            "Overlay"
        );
    }

    #[test]
    fn direct_edits_persist_text_image_shape_and_link_objects() {
        let source = temp_path("pdf");
        let output = temp_path("pdf");
        let image = temp_path("png");
        write_blank_pdf(&source);
        write_test_png(&image);

        let result = apply_direct_content_edits_to_copy(
            LopdfSource::Path(source.to_str().unwrap()),
            1,
            &[
                DirectEditAddition::TextBox {
                    page_index: 0,
                    bounds: DirectEditBounds {
                        x: 40.0,
                        y: 40.0,
                        width: 180.0,
                        height: 32.0,
                    },
                    text: "Sprint 8 text".to_string(),
                    style: DirectEditTextStyle {
                        font_path: None,
                        font_size: 14.0,
                        color: "#111111".to_string(),
                    },
                },
                DirectEditAddition::Image {
                    page_index: 0,
                    bounds: DirectEditBounds {
                        x: 40.0,
                        y: 90.0,
                        width: 32.0,
                        height: 32.0,
                    },
                    image_data: None,
                    image_path: Some(image.to_string_lossy().into_owned()),
                    alt_text: Some("pixel".to_string()),
                },
                DirectEditAddition::Shape {
                    page_index: 0,
                    bounds: DirectEditBounds {
                        x: 90.0,
                        y: 90.0,
                        width: 80.0,
                        height: 40.0,
                    },
                    shape: DirectEditShapeKind::Rectangle,
                    stroke_color: "#1d4ed8".to_string(),
                    fill_color: Some("#dbeafe".to_string()),
                    line_width: 2.0,
                },
                DirectEditAddition::Link {
                    page_index: 0,
                    bounds: DirectEditBounds {
                        x: 40.0,
                        y: 150.0,
                        width: 120.0,
                        height: 24.0,
                    },
                    url: "https://example.com".to_string(),
                },
            ],
            &[],
            &output,
        )
        .expect("direct edits should persist");

        assert_eq!(result.added_content_object_count, 3);
        assert_eq!(result.added_link_annotation_count, 1);

        let document = LopdfDocument::load(&output).expect("output PDF should load");
        let page_id = *document
            .get_pages()
            .get(&1)
            .expect("output should keep first page");
        let content = document.get_page_content(page_id);
        let content = String::from_utf8_lossy(&content);
        assert!(content.contains("Sprint 8 text"));
        assert!(content.contains(" re"));
        assert!(content.contains(" Do"));

        let page = document
            .get_dictionary(page_id)
            .expect("page dictionary should be readable");
        let resources = page
            .get(b"Resources")
            .and_then(LopdfObject::as_dict)
            .expect("page resources should be readable");
        let xobjects = resources
            .get(b"XObject")
            .and_then(LopdfObject::as_dict)
            .expect("image XObject resource should be stored on the page");
        assert_eq!(xobjects.len(), 1);
        let annotations = page
            .get(b"Annots")
            .and_then(LopdfObject::as_array)
            .expect("link annotation should be stored on the page");
        assert_eq!(annotations.len(), 1);
        let annotation_id = annotations[0]
            .as_reference()
            .expect("link annotation should be indirect");
        let annotation = document
            .get_dictionary(annotation_id)
            .expect("link annotation dictionary should be readable");
        assert_eq!(
            annotation
                .get(b"Subtype")
                .and_then(LopdfObject::as_name)
                .expect("link annotation subtype should be readable"),
            b"Link"
        );
        assert_eq!(
            annotation_link_url(annotation).expect("link URI should be a literal string"),
            "https://example.com"
        );

        let inspection = inspect_lopdf_page_objects(document, uuid::Uuid::nil(), 0)
            .expect("direct objects should be inspectable");
        assert!(inspection.objects.iter().any(|object| {
            object.kind == DirectPageObjectKind::Text
                && object.label.as_deref() == Some("Sprint 8 text")
                && object.font_name.as_deref() == Some("F900PDFDirect")
        }));
        assert!(inspection
            .objects
            .iter()
            .any(|object| object.kind == DirectPageObjectKind::Image));
        assert!(inspection
            .objects
            .iter()
            .any(|object| object.kind == DirectPageObjectKind::Shape));
        assert!(inspection.objects.iter().any(|object| {
            object.kind == DirectPageObjectKind::Link
                && object.target.as_deref() == Some("https://example.com")
        }));

        fs::remove_file(source).expect("source test PDF should be removable");
        fs::remove_file(output).expect("output test PDF should be removable");
        fs::remove_file(image).expect("test image should be removable");
    }

    #[test]
    fn direct_edits_delete_matching_link_annotations_by_bounds_and_url() {
        let source = temp_path("pdf");
        let with_link = temp_path("pdf");
        let without_link = temp_path("pdf");
        write_blank_pdf(&source);

        let bounds = DirectEditBounds {
            x: 40.0,
            y: 150.0,
            width: 120.0,
            height: 24.0,
        };
        apply_direct_content_edits_to_copy(
            LopdfSource::Path(source.to_str().unwrap()),
            1,
            &[DirectEditAddition::Link {
                page_index: 0,
                bounds: bounds.clone(),
                url: "https://example.com".to_string(),
            }],
            &[],
            &with_link,
        )
        .expect("link should be added");

        let result = apply_direct_content_edits_to_copy(
            LopdfSource::Path(with_link.to_str().unwrap()),
            1,
            &[],
            &[DirectEditLinkDeletion {
                page_index: 0,
                bounds,
                url: Some("https://example.com".to_string()),
            }],
            &without_link,
        )
        .expect("matching link should be removed");

        assert_eq!(result.deleted_link_annotation_count, 1);
        let document = LopdfDocument::load(&without_link).expect("output PDF should load");
        let page_id = *document
            .get_pages()
            .get(&1)
            .expect("output should keep first page");
        let page = document
            .get_dictionary(page_id)
            .expect("page dictionary should be readable");
        assert!(page.get(b"Annots").is_err());

        fs::remove_file(source).expect("source test PDF should be removable");
        fs::remove_file(with_link).expect("linked test PDF should be removable");
        fs::remove_file(without_link).expect("unlinked test PDF should be removable");
    }

    #[test]
    fn direct_edits_reject_overwriting_source_pdf() {
        let source = temp_path("pdf");
        write_blank_pdf(&source);

        let err = apply_direct_content_edits_to_copy(
            LopdfSource::Path(source.to_str().unwrap()),
            1,
            &[DirectEditAddition::TextBox {
                page_index: 0,
                bounds: DirectEditBounds {
                    x: 40.0,
                    y: 40.0,
                    width: 180.0,
                    height: 32.0,
                },
                text: "No overwrite".to_string(),
                style: DirectEditTextStyle {
                    font_path: None,
                    font_size: 14.0,
                    color: "#111111".to_string(),
                },
            }],
            &[],
            &source,
        )
        .expect_err("direct edits should reject source overwrite");

        match err {
            AppError::InvalidInput(message) => assert!(message.contains("separate output PDF")),
            other => panic!("unexpected error variant: {other:?}"),
        }

        fs::remove_file(source).expect("source test PDF should be removable");
    }

    #[test]
    fn direct_edits_reject_existing_unrelated_output_pdf() {
        let source = temp_path("pdf");
        let output = temp_path("pdf");
        write_blank_pdf(&source);
        write_blank_pdf(&output);

        let err = apply_direct_content_edits_to_copy(
            LopdfSource::Path(source.to_str().unwrap()),
            1,
            &[DirectEditAddition::TextBox {
                page_index: 0,
                bounds: DirectEditBounds {
                    x: 40.0,
                    y: 40.0,
                    width: 180.0,
                    height: 32.0,
                },
                text: "No clobber".to_string(),
                style: DirectEditTextStyle {
                    font_path: None,
                    font_size: 14.0,
                    color: "#111111".to_string(),
                },
            }],
            &[],
            &output,
        )
        .expect_err("direct edits should reject existing output files");

        match err {
            AppError::InvalidInput(message) => {
                assert!(message.contains("must not already exist"));
            }
            other => panic!("unexpected error variant: {other:?}"),
        }

        fs::remove_file(source).expect("source test PDF should be removable");
        fs::remove_file(output).expect("output test PDF should be removable");
    }

    #[test]
    fn direct_edits_add_and_delete_links_on_a_rotated_cropped_page() {
        let source = temp_path("pdf");
        let added = temp_path("pdf");
        let deleted = temp_path("pdf");
        write_blank_pdf(&source);
        let mut document = LopdfDocument::load(&source).unwrap();
        let page_id = document.get_pages()[&1];
        let page = document.get_dictionary_mut(page_id).unwrap();
        page.set("Rotate", 90);
        page.set(
            "CropBox",
            vec![20.into(), 30.into(), 270.into(), 240.into()],
        );
        document.save(&source).unwrap();
        let bounds = DirectEditBounds {
            x: 40.,
            y: 40.,
            width: 120.,
            height: 24.,
        };
        let urls = ["https://example.com/first", "https://example.com/second"];
        let additions = urls.map(|url| DirectEditAddition::Link {
            page_index: 0,
            bounds: bounds.clone(),
            url: url.into(),
        });
        let result = apply_direct_content_edits_to_copy(
            LopdfSource::Path(source.to_str().unwrap()),
            1,
            &additions,
            &[],
            &added,
        )
        .unwrap();
        assert_eq!(result.added_link_annotation_count, 2);

        let document = LopdfDocument::load(&added).unwrap();
        let page_id = document.get_pages()[&1];
        let annotations = super::page_annotations(&document, page_id).unwrap();
        for annotation in &annotations {
            let annotation = super::annotation_dictionary(&document, annotation).unwrap();
            assert_eq!(
                super::link_annotation_rect(&document, annotation),
                Some([206., 70., 230., 190.])
            );
        }

        let result = apply_direct_content_edits_to_copy(
            LopdfSource::Path(added.to_str().unwrap()),
            1,
            &[],
            &[DirectEditLinkDeletion {
                page_index: 0,
                bounds,
                url: Some(urls[0].into()),
            }],
            &deleted,
        )
        .unwrap();
        assert_eq!(result.deleted_link_annotation_count, 1);
        let document = LopdfDocument::load(&deleted).unwrap();
        let inspection = inspect_lopdf_page_objects(document, uuid::Uuid::nil(), 0).unwrap();
        assert_eq!(
            (inspection.page_width, inspection.page_height),
            (210., 250.)
        );
        assert_eq!(inspection.objects.len(), 1);
        assert_eq!(inspection.objects[0].target.as_deref(), Some(urls[1]));
        let bounds = inspection.objects[0].bounds.as_ref().unwrap();
        assert_eq!(
            (bounds.x, bounds.y, bounds.width, bounds.height),
            (40., 40., 120., 24.)
        );

        for path in [source, added, deleted] {
            fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn insertions_require_balanced_original_content_across_streams() {
        let source = temp_path("pdf");
        let output = temp_path("pdf");
        for (pieces, balanced) in [
            (
                &[b"2 0 0 2 0 0 cm q 15 15 10 10 re f".as_slice()][..],
                false,
            ),
            (
                &[b"Q 2 0 0 2 0 0 cm 15 15 10 10 re f".as_slice()][..],
                false,
            ),
            (&[b"BT 1 0 0 1 10 20 Tm".as_slice()][..], false),
            (
                &[b"/Span << /ActualText <FEFF0041> >> BDC".as_slice()][..],
                false,
            ),
            (
                &[b"q /Span BMC BT\n".as_slice(), b"ET EMC Q".as_slice()][..],
                true,
            ),
            (
                &[b"q % trailing comment".as_slice(), b"Q".as_slice()][..],
                false,
            ),
        ] {
            write_blank_pdf(&source);
            let mut document = LopdfDocument::load(&source).unwrap();
            let page_id = document.get_pages()[&1];
            let contents = pieces
                .iter()
                .map(|bytes| {
                    LopdfObject::Reference(
                        document.add_object(Stream::new(dictionary! {}, bytes.to_vec())),
                    )
                })
                .collect::<Vec<_>>();
            let page = document.get_dictionary_mut(page_id).unwrap();
            page.set("Rotate", 90);
            page.set("Contents", contents);
            document.save(&source).unwrap();
            let original = fs::read(&source).unwrap();

            let result = apply_direct_content_edits_to_copy(
                LopdfSource::Path(source.to_str().unwrap()),
                1,
                &[DirectEditAddition::Shape {
                    page_index: 0,
                    bounds: DirectEditBounds {
                        x: 25.,
                        y: 30.,
                        width: 15.,
                        height: 15.,
                    },
                    shape: DirectEditShapeKind::Rectangle,
                    stroke_color: "#000000".into(),
                    fill_color: Some("#008800".into()),
                    line_width: 1.,
                }],
                &[],
                &output,
            );
            if balanced {
                assert_eq!(result.unwrap().added_content_object_count, 1);
                fs::remove_file(&output).unwrap();
            } else {
                assert!(
                    matches!(result, Err(AppError::InvalidInput(message)) if message.contains("original page contents"))
                );
                assert!(!output.exists());
            }
            assert_eq!(fs::read(&source).unwrap(), original);
        }
        fs::remove_file(source).unwrap();
    }

    #[test]
    fn insertion_completes_pending_clip_inside_the_original_graphics_scope() {
        let source = temp_path("pdf");
        write_blank_pdf(&source);
        let mut document = LopdfDocument::load(&source).unwrap();
        let page_id = document.get_pages()[&1];
        let pending_clip =
            document.add_object(Stream::new(dictionary! {}, b"0 0 15 15 re W".to_vec()));
        document
            .get_dictionary_mut(page_id)
            .unwrap()
            .set("Contents", pending_clip);
        super::append_direct_content(
            &mut document,
            page_id,
            b"q 0 1 0 rg 80 90 14 12 re f Q\n".to_vec(),
        )
        .unwrap();
        let streams = document.get_page_contents(page_id);
        assert_eq!(streams.len(), 4);
        assert_eq!(streams[1], pending_clip);
        let original_end = document
            .get_object(streams[2])
            .unwrap()
            .as_stream()
            .unwrap();
        assert_eq!(original_end.content, b"\nn\nQ\n");
        fs::remove_file(source).unwrap();
    }

    #[test]
    fn direct_edits_require_a_font_for_non_ascii_text_boxes() {
        let source = temp_path("pdf");
        let output = temp_path("pdf");
        write_blank_pdf(&source);

        let err = apply_direct_content_edits_to_copy(
            LopdfSource::Path(source.to_str().unwrap()),
            1,
            &[DirectEditAddition::TextBox {
                page_index: 0,
                bounds: DirectEditBounds {
                    x: 40.0,
                    y: 40.0,
                    width: 180.0,
                    height: 32.0,
                },
                text: "Résumé".to_string(),
                style: DirectEditTextStyle {
                    font_path: None,
                    font_size: 14.0,
                    color: "#111111".to_string(),
                },
            }],
            &[],
            &output,
        )
        .expect_err("non-ASCII direct text needs a selected font");

        match err {
            AppError::InvalidInput(message) => {
                assert!(message.contains("ASCII text only"));
            }
            other => panic!("unexpected error variant: {other:?}"),
        }

        fs::remove_file(source).expect("source test PDF should be removable");
    }
}
