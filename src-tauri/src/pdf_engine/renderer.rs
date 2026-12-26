//! PDF page rendering via the `pdfium-render` crate.
//!
//! This module provides the core rendering engine for 900PDF. It wraps the
//! `pdfium-render` library, which in turn wraps Google's open-source `libpdfium`
//! C library (the same engine used inside Chromium).
//!
//! # Architecture
//!
//! [`PdfEngine::open_document`] returns a [`DocumentHandle`]. The handle
//! keeps the native document alive and carries the session UUID used by
//! commands and the open-document map.
//!
//! The worker thread initializes PDFium, owns all native documents and their
//! binding, and runs native calls and destructors. Engines and document handles
//! share ownership of the worker. Commands exchange owned data with it.
//!
//! # Image Encoding
//!
//! Rendered pages are returned as base64-encoded PNG byte strings. The frontend
//! can place them directly in an `<img src="data:image/png;base64,…">` element.
//!
//! For thumbnails, the image is first downscaled to `max_width` while preserving
//! the aspect ratio, then encoded as PNG. This keeps the data payload small for
//! sidebar previews.

use std::fs::File;
use std::io::{Read, Seek};
use std::path::Path;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, OnceLock};

use image::{DynamicImage, ImageFormat};
use pdfium_render::prelude::*;
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::utils::base64::encode_standard;
use crate::utils::error::{AppError, AppResult};

mod worker;
use worker::{PdfiumSource, PdfiumWorker};

// ─────────────────────────────────────────────────────────────────────────────
// DocumentHandle
// ─────────────────────────────────────────────────────────────────────────────

/// A handle to an open PDF document.
///
/// Each session owns a lease on the worker's native document. An in-flight
/// command can keep that lease after the tab closes or the app state is dropped.
pub struct DocumentHandle {
    /// Identity of this open session, surfaced to the frontend as `doc_id`.
    pub id: Uuid,

    /// Stable content-derived key used for SQLite records and on-disk checks.
    pub content_id: Uuid,

    /// Absolute path to the source PDF file on disk.
    pub path: String,

    native: Arc<NativeDocument>,
    /// Signature protection of the saved bytes that match this content ID.
    pub(crate) saved_signature_protection: Option<bool>,
    /// Pins the original stream even if an external process renames its path.
    pub(crate) saved_source_file: Option<Arc<SavedSourceFile>>,
    /// Standard /ModDate from the verified bytes of this revision, if parsed.
    pub(crate) standard_modification_date: OnceLock<Option<String>>,
    /// Shared across session rekeys; newer interactive searches supersede older ones.
    pub interactive_search_generation: Arc<AtomicU64>,
}

struct NativeDocument {
    id: Uuid,
    worker: Arc<PdfiumWorker>,
}

pub(crate) struct SavedSourceFile {
    pub(crate) identity: same_file::Handle,
    pub(crate) content_id: Uuid,
}

impl Drop for NativeDocument {
    fn drop(&mut self) {
        self.worker.close(self.id);
    }
}

impl DocumentHandle {
    /// Run one native operation on the worker. Operations return owned data and
    /// must not acquire application state locks from inside the worker.
    pub(crate) fn with_document<R: Send + 'static>(
        &self,
        operation: impl FnOnce(&mut PdfDocument<'_>) -> AppResult<R> + Send + 'static,
    ) -> AppResult<R> {
        self.native.worker.with_document(self.native.id, operation)
    }

    pub fn page_count(&self) -> AppResult<u32> {
        self.with_document(|doc| Ok(doc.pages().len() as u32))
    }

    pub(crate) fn rekey(&self, id: Uuid, content_id: Uuid) -> Self {
        Self {
            id,
            content_id,
            path: self.path.clone(),
            native: Arc::clone(&self.native),
            saved_signature_protection: self.saved_signature_protection,
            saved_source_file: self.saved_source_file.clone(),
            standard_modification_date: OnceLock::new(),
            interactive_search_generation: Arc::clone(&self.interactive_search_generation),
        }
    }
}

/// Computes the stable document UUID used by storage.
///
/// The UUID is derived from the first 128 bits of the file's SHA-256 digest,
/// with RFC 4122 variant bits and the UUIDv8 version nibble applied. This keeps
/// IDs stable across file moves while avoiding path-derived identity.
pub fn document_id_from_file(path: &Path) -> AppResult<Uuid> {
    let mut file = open_source_file(path)?;
    digest_source_file(&mut file, path)
}

pub(crate) fn document_id_from_bytes(bytes: &[u8]) -> Uuid {
    content_uuid(&Sha256::digest(bytes))
}

fn open_source_file(path: &Path) -> AppResult<File> {
    File::open(path).map_err(|e| {
        AppError::FileSystem(format!(
            "Failed to open '{}' for document identity hashing: {}",
            path.display(),
            e
        ))
    })
}

pub(crate) fn digest_source_file(file: &mut File, path: &Path) -> AppResult<Uuid> {
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 8192];
    loop {
        let bytes_read = file.read(&mut buffer).map_err(|e| {
            AppError::FileSystem(format!(
                "Failed to read '{}' for document identity hashing: {}",
                path.display(),
                e
            ))
        })?;
        if bytes_read == 0 {
            break;
        }
        hasher.update(&buffer[..bytes_read]);
    }

    Ok(content_uuid(&hasher.finalize()))
}

pub(crate) fn content_uuid(digest: &[u8]) -> Uuid {
    let mut bytes = [0_u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    bytes[6] = (bytes[6] & 0x0f) | 0x80;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    Uuid::from_bytes(bytes)
}

impl std::fmt::Debug for DocumentHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DocumentHandle")
            .field("id", &self.id)
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// PdfEngine
// ─────────────────────────────────────────────────────────────────────────────

/// The core PDF rendering engine.
///
/// `PdfEngine` shares the PDFium worker with every opened document and exposes
/// methods for opening documents, rendering pages, and inspecting them.
///
/// # Initialization
///
/// Use [`PdfEngine::new`] to create an instance.  The function searches for the
/// pdfium shared library in the following order:
///
/// 1. The directory containing the application executable.
/// 2. `LD_LIBRARY_PATH` / `PATH` (platform-dependent dynamic linker search).
///
/// If pdfium is not found, the application should terminate because rendering
/// is a core feature with no fallback.
#[derive(Clone)]
pub struct PdfEngine {
    worker: Arc<PdfiumWorker>,
}

pub(crate) struct SourceInspector {
    pub(crate) file: fn(&mut File) -> AppResult<(Uuid, bool)>,
    pub(crate) bytes: fn(&[u8]) -> bool,
}

impl PdfEngine {
    /// Initializes the pdfium engine by loading the shared library.
    ///
    /// # Errors
    ///
    /// Returns [`AppError::PdfEngine`] if the pdfium shared library cannot be
    /// located or loaded.
    ///
    /// # Panics
    ///
    /// Does not panic.  All errors are returned as `AppResult`.
    pub fn new() -> AppResult<Self> {
        Ok(Self {
            worker: PdfiumWorker::shared()?,
        })
    }

    // ─── Document management ──────────────────────────────────────────────────

    /// Opens a PDF document from the file system.
    ///
    /// # Parameters
    ///
    /// - `path`     — Absolute path to the PDF file.
    /// - `password` — Optional owner/user password for encrypted documents.
    ///   Pass `None` for unprotected files.
    ///
    /// # Returns
    ///
    /// A [`DocumentHandle`] that must be stored by the caller for all subsequent
    /// operations on this document.
    ///
    /// # Errors
    ///
    /// - [`AppError::FileSystem`]   — The file does not exist or is not readable.
    /// - [`AppError::Unauthorized`] — The document requires a password that was
    ///   not provided or was incorrect.
    /// - [`AppError::PdfEngine`]    — The file is corrupt or is not a valid PDF.
    pub fn open_document(&self, path: &str, password: Option<&str>) -> AppResult<DocumentHandle> {
        self.open_document_with_inspection(path, password, None)
    }

    pub(crate) fn open_document_with_inspection(
        &self,
        path: &str,
        password: Option<&str>,
        inspector: Option<SourceInspector>,
    ) -> AppResult<DocumentHandle> {
        // Verify the file exists before asking pdfium to open it, so we can
        // return a more informative FileSystem error instead of a generic
        // pdfium error.
        let file_path = Path::new(path);
        if !file_path.exists() {
            return Err(AppError::FileSystem(format!("File not found: {}", path)));
        }
        if !file_path.is_file() {
            return Err(AppError::FileSystem(format!(
                "Path is not a regular file: {}",
                path
            )));
        }
        if password.is_some_and(|password| password.contains('\0')) {
            return Err(AppError::InvalidInput(
                "PDF password contains a null character".into(),
            ));
        }
        // Hash and load the same opened file. A rename while waiting for the
        // worker must not associate the old file's identity with new content.
        let mut file = open_source_file(file_path)?;
        let (document_id, source, saved_signature_protection, saved_source_file) =
            if let Some(password) = password {
                // In pdfium-render 0.8 the streaming API ties a supplied password
                // to the document lifetime. The owned-byte API needs it only to open.
                let mut bytes = Vec::new();
                file.read_to_end(&mut bytes)?;
                let protection = inspector.map(|inspect| (inspect.bytes)(&bytes));
                (
                    document_id_from_bytes(&bytes),
                    PdfiumSource::PasswordProtected(bytes, password.to_owned()),
                    protection,
                    None,
                )
            } else {
                let (document_id, protection) = match inspector {
                    Some(inspect) => {
                        let (id, protect) = (inspect.file)(&mut file)?;
                        (id, Some(protect))
                    }
                    None => (digest_source_file(&mut file, file_path)?, None),
                };
                file.rewind()?;
                let saved_source_file = if protection.is_some() {
                    Some(Arc::new(SavedSourceFile {
                        identity: same_file::Handle::from_file(file.try_clone()?)?,
                        content_id: document_id,
                    }))
                } else {
                    None
                };
                (
                    document_id,
                    PdfiumSource::File(file),
                    protection,
                    saved_source_file,
                )
            };

        log::debug!("Opening PDF document: {}", path);

        let native_id = self.worker.open(source)?;
        let handle = DocumentHandle {
            // A closed tab's pending commands must never resolve to a later
            // open of the same bytes. Only the storage key follows the file.
            id: native_id,
            content_id: document_id,
            path: path.to_owned(),
            saved_signature_protection,
            saved_source_file,
            standard_modification_date: OnceLock::new(),
            native: Arc::new(NativeDocument {
                id: native_id,
                worker: Arc::clone(&self.worker),
            }),
            interactive_search_generation: Arc::new(AtomicU64::new(0)),
        };
        log::info!("Opened document '{}' — assigned id {}", path, handle.id);

        Ok(handle)
    }

    // ─── Page metadata ────────────────────────────────────────────────────────

    /// Returns the number of pages in the document.
    ///
    /// # Parameters
    ///
    /// - `handle` — An open document handle.
    ///
    /// # Returns
    ///
    /// The total page count as a `u32`.
    ///
    /// # Errors
    ///
    /// Returns [`AppError::PdfEngine`] if the worker has stopped.
    pub fn get_page_count(&self, handle: &DocumentHandle) -> AppResult<u32> {
        handle.page_count()
    }

    /// Returns the dimensions (width × height) of a specific page in PDF points.
    ///
    /// PDF points are defined as 1/72 of an inch. To convert to pixels at a
    /// given DPI: `pixels = points * (dpi / 72)`.
    ///
    /// # Parameters
    ///
    /// - `handle`     — An open document handle.
    /// - `page_index` — Zero-based page index.
    ///
    /// # Returns
    ///
    /// A tuple `(width_pts, height_pts)`.
    ///
    /// # Errors
    ///
    /// - [`AppError::InvalidInput`] — `page_index` is out of range.
    /// - [`AppError::PdfEngine`]    — Low-level pdfium error.
    pub fn get_page_dimensions(
        &self,
        handle: &DocumentHandle,
        page_index: u32,
    ) -> AppResult<(f32, f32)> {
        handle.with_document(move |doc| {
            let page_count = doc.pages().len() as u32;
            if page_index >= page_count {
                return Err(AppError::InvalidInput(format!(
                    "Page index {} is out of range (document has {} pages)",
                    page_index, page_count
                )));
            }

            let page = doc.pages().get(page_index as u16).map_err(AppError::from)?;

            let width = page.width().value;
            let height = page.height().value;

            Ok((width, height))
        })
    }

    // ─── Rendering ────────────────────────────────────────────────────────────

    /// Renders a single PDF page to a PNG image, returned as base64-encoded bytes.
    ///
    /// The image dimensions are determined by the page's natural size in PDF
    /// points scaled by the requested DPI (`pixels = points * dpi / 72`).
    ///
    /// # Parameters
    ///
    /// - `handle`     — An open document handle.
    /// - `page_index` — Zero-based page index.
    /// - `dpi`        — Render resolution in dots per inch.  Common values:
    ///   72 (screen), 150 (standard), 300 (print), 600 (high-res).
    ///   Clamped to the range `[72, 600]`.
    ///
    /// # Returns
    ///
    /// A base64-encoded PNG string that can be used directly as an `<img>` src.
    ///
    /// # Errors
    ///
    /// - [`AppError::InvalidInput`] — `page_index` is out of range, or `dpi` is
    ///   outside the allowed range.
    /// - [`AppError::PdfEngine`]    — The page could not be rendered.
    pub fn render_page(
        &self,
        handle: &DocumentHandle,
        page_index: u32,
        dpi: f32,
    ) -> AppResult<Vec<u8>> {
        // Clamp DPI to a sensible range to prevent accidental out-of-memory.
        let dpi = dpi.clamp(72.0, 600.0);

        let dynamic_image = handle.with_document(move |doc| {
            let page_count = doc.pages().len() as u32;
            if page_index >= page_count {
                return Err(AppError::InvalidInput(format!(
                    "Page index {} is out of range (document has {} pages)",
                    page_index, page_count
                )));
            }

            let page = doc.pages().get(page_index as u16).map_err(AppError::from)?;

            // Calculate pixel dimensions from PDF points at the requested DPI.
            let scale = dpi / 72.0;
            let width_px = (page.width().value * scale).round() as u32;
            let height_px = (page.height().value * scale).round() as u32;

            log::debug!(
                "Rendering page {} at {}×{}px (dpi={})",
                page_index,
                width_px,
                height_px,
                dpi
            );

            // Render the page to an RGBA bitmap using pdfium.
            let bitmap = page
                .render_with_config(
                    &PdfRenderConfig::new()
                        .set_target_width(width_px as i32)
                        .set_target_height(height_px as i32)
                        .rotate_if_landscape(PdfPageRenderRotation::None, false),
                )
                .map_err(AppError::from)?;

            // Convert the pdfium bitmap to an image::DynamicImage for PNG encoding.
            Ok(bitmap.as_image())
        })?;

        encode_image_to_base64_png(dynamic_image)
    }

    /// Renders a thumbnail for a PDF page, constrained to `max_width` pixels.
    ///
    /// The aspect ratio is preserved; the height is calculated from the page
    /// dimensions proportionally. Thumbnails are suitable for sidebar previews.
    ///
    /// # Parameters
    ///
    /// - `handle`     — An open document handle.
    /// - `page_index` — Zero-based page index.
    /// - `max_width`  — Maximum width in pixels.  Clamped to `[32, 1024]`.
    /// - `omit_form_data` — Render page artwork and non-widget annotations without form appearances.
    ///
    /// # Returns
    ///
    /// A base64-encoded PNG string.
    ///
    /// # Errors
    ///
    /// - [`AppError::InvalidInput`] — `page_index` is out of range.
    /// - [`AppError::PdfEngine`]    — Rendering failed.
    pub fn render_thumbnail(
        &self,
        handle: &DocumentHandle,
        page_index: u32,
        max_width: u32,
        omit_form_data: bool,
    ) -> AppResult<Vec<u8>> {
        // Clamp max_width to a sensible range.
        let max_width = max_width.clamp(32, 1024);

        let dynamic_image = handle.with_document(move |doc| {
            let page_count = doc.pages().len() as u32;
            if page_index >= page_count {
                return Err(AppError::InvalidInput(format!(
                    "Page index {} is out of range (document has {} pages)",
                    page_index, page_count
                )));
            }

            let page = doc.pages().get(page_index as u16).map_err(AppError::from)?;

            let page_width = page.width().value;
            let page_height = page.height().value;

            // Calculate proportional height so the aspect ratio is preserved.
            let aspect_ratio = page_height / page_width;
            let thumb_width = max_width;
            let thumb_height = (max_width as f32 * aspect_ratio).round() as u32;

            log::trace!(
                "Rendering thumbnail for page {} at {}×{}px",
                page_index,
                thumb_width,
                thumb_height
            );

            let bitmap = page
                .render_with_config(
                    &PdfRenderConfig::new()
                        .set_target_width(thumb_width as i32)
                        .set_target_height(thumb_height as i32)
                        .render_form_data(!omit_form_data),
                )
                .map_err(AppError::from)?;

            Ok(bitmap.as_image())
        })?;
        encode_image_to_base64_png(dynamic_image)
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Private helpers
// ─────────────────────────────────────────────────────────────────────────────

/// Encodes a [`DynamicImage`] to a PNG byte vector, then base64-encodes the result.
///
/// # Returns
///
/// Base64-encoded PNG bytes as a `Vec<u8>`.  The caller is typically expected to
/// convert this to a `String` using `String::from_utf8`.
///
/// # Errors
///
/// Returns [`AppError::PdfEngine`] if PNG encoding fails (should be extremely rare).
fn encode_image_to_base64_png(image: DynamicImage) -> AppResult<Vec<u8>> {
    // Encode the image to an in-memory PNG byte buffer.
    let mut png_bytes: Vec<u8> = Vec::new();
    image
        .write_to(&mut std::io::Cursor::new(&mut png_bytes), ImageFormat::Png)
        .map_err(|e| AppError::PdfEngine(format!("Failed to encode page as PNG: {}", e)))?;

    // Base64-encode the PNG bytes so they can be transferred over Tauri IPC
    // (which uses JSON, and JSON cannot carry raw binary).
    let base64_str = encode_standard(&png_bytes);
    Ok(base64_str.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::document_id_from_file;
    use std::fs;
    use std::path::PathBuf;

    fn temp_hash_path(label: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "900pdf-stable-doc-id-{}-{}",
            label,
            uuid::Uuid::new_v4()
        ))
    }

    #[test]
    fn document_id_from_file_is_content_stable_across_paths() {
        let first = temp_hash_path("first.pdf");
        let second = temp_hash_path("second.pdf");
        fs::write(&first, b"%PDF-1.7\nsame content\n").expect("test file should be writable");
        fs::write(&second, b"%PDF-1.7\nsame content\n").expect("test file should be writable");

        let first_id = document_id_from_file(&first).expect("first id should hash");
        let second_id = document_id_from_file(&second).expect("second id should hash");

        assert_eq!(first_id, second_id);

        fs::remove_file(first).expect("first test file should be removable");
        fs::remove_file(second).expect("second test file should be removable");
    }

    #[test]
    fn document_id_from_file_changes_when_content_changes() {
        let first = temp_hash_path("first.pdf");
        let second = temp_hash_path("second.pdf");
        fs::write(&first, b"%PDF-1.7\nfirst\n").expect("test file should be writable");
        fs::write(&second, b"%PDF-1.7\nsecond\n").expect("test file should be writable");

        let first_id = document_id_from_file(&first).expect("first id should hash");
        let second_id = document_id_from_file(&second).expect("second id should hash");

        assert_ne!(first_id, second_id);

        fs::remove_file(first).expect("first test file should be removable");
        fs::remove_file(second).expect("second test file should be removable");
    }
}
