use std::fs;
use std::path::Path;

use lopdf::Document;

use crate::pdf_engine::{renderer::document_id_from_bytes, DocumentHandle};
use crate::utils::error::{AppError, AppResult};

pub(super) fn load_unencrypted_pdf_for_write(path: impl AsRef<Path>) -> AppResult<Document> {
    let path = path.as_ref();
    let document = Document::load(path).map_err(|error| {
        AppError::PdfEngine(format!("Failed to load PDF '{}': {error}", path.display()))
    })?;
    require_unencrypted(document, path)
}

pub(super) fn load_open_pdf(handle: &DocumentHandle) -> AppResult<Document> {
    load_open_pdf_with_size(handle).map(|(document, _)| document)
}

fn load_open_pdf_with_size(handle: &DocumentHandle) -> AppResult<(Document, u64)> {
    let path = Path::new(&handle.path);
    let changed = || {
        AppError::FileSystem(format!(
            "The open PDF '{}' changed on disk or was removed. Close and reopen it before continuing.",
            path.display()
        ))
    };
    if !fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_file()) {
        return Err(changed());
    }
    // lopdf needs the PDF in memory. Verify the same bytes it will parse so a
    // replacement or in-place write cannot change the input after verification.
    let bytes = fs::read(path).map_err(|_| changed())?;
    if document_id_from_bytes(&bytes) != handle.content_id {
        return Err(changed());
    }
    let document = Document::load_mem(&bytes).map_err(|error| {
        AppError::PdfEngine(format!("Failed to load PDF '{}': {error}", path.display()))
    })?;
    // The usual forms read can populate this without adding a parse to document open.
    if !has_pdf_encryption(&document) && !document.trailer.has(b"Encrypt") {
        handle
            .standard_modification_date
            .get_or_init(|| crate::pdf_engine::metadata::standard_modification_date(&document));
    }
    Ok((document, bytes.len() as u64))
}

pub(super) fn load_open_unencrypted_pdf_for_write(handle: &DocumentHandle) -> AppResult<Document> {
    load_open_unencrypted_pdf_with_size(handle).map(|(document, _)| document)
}

pub(super) fn load_open_unencrypted_pdf_with_size(
    handle: &DocumentHandle,
) -> AppResult<(Document, u64)> {
    let (document, size) = load_open_pdf_with_size(handle)?;
    let document = require_unencrypted(document, Path::new(&handle.path))?;
    Ok((document, size))
}

fn require_unencrypted(document: Document, path: &Path) -> AppResult<Document> {
    // lopdf can open an empty-user-password PDF by decrypting it immediately.
    // Keep that case and malformed encryption references out of rewriting code.
    if has_pdf_encryption(&document) || document.trailer.has(b"Encrypt") {
        return Err(AppError::InvalidInput(format!(
            "This operation does not support encrypted PDFs ('{}')",
            path.display()
        )));
    }
    Ok(document)
}

pub(super) fn has_pdf_encryption(document: &Document) -> bool {
    document.is_encrypted() || document.was_encrypted()
}
