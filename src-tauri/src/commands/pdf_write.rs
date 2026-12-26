use std::fs;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use lopdf::{Document, Object};
use uuid::Uuid;

use crate::pdf_engine::{renderer::document_id_from_bytes, DocumentHandle};
use crate::storage::Database;
use crate::utils::error::{AppError, AppResult};
use crate::AppState;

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

pub(super) fn read_open_pdf_bytes(handle: &DocumentHandle) -> AppResult<Vec<u8>> {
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
    Ok(bytes)
}

fn load_open_pdf_with_size(handle: &DocumentHandle) -> AppResult<(Document, u64)> {
    let path = Path::new(&handle.path);
    let bytes = read_open_pdf_bytes(handle)?;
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

fn pending_redactions() -> AppError {
    AppError::InvalidInput(
        "Apply pending redactions and reopen the redacted PDF before creating a copy.".into(),
    )
}

/// Local marks can change while a copy is being prepared. Check them again
/// before publishing, even if the PDF annotations were checked on import.
pub(super) fn reject_pending_redactions(
    state: &AppState,
    handle: &DocumentHandle,
    document: Option<&Document>,
) -> AppResult<()> {
    if let Some(pdf) = document {
        for page in pdf.page_iter() {
            if has_redaction(pdf, page).map_err(|_| {
                AppError::PdfEngine("Could not check the PDF for pending redactions.".into())
            })? {
                return Err(pending_redactions());
            }
        }
    }
    drop(guard_against_pending_redactions(
        &state.db,
        handle.content_id,
    )?);
    Ok(())
}

/// Hold only over final publication so a local redaction cannot be added
/// after the last check and before the copy becomes visible.
pub(super) fn guard_against_pending_redactions(
    database: &Mutex<Database>,
    content_id: Uuid,
) -> AppResult<MutexGuard<'_, Database>> {
    let db = database
        .lock()
        .map_err(|_| AppError::Database("Database mutex was poisoned".into()))?;
    let pending: bool = db.conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM annotations WHERE doc_id = ?1 AND annotation_type = 'Redaction')",
        [content_id.to_string()],
        |row| row.get(0),
    )?;
    if pending {
        return Err(pending_redactions());
    }
    Ok(db)
}

fn has_redaction(document: &Document, page: lopdf::ObjectId) -> lopdf::Result<bool> {
    let page = document.get_dictionary(page)?;
    if !page.has(b"Annots") {
        return Ok(false);
    }
    let annotations = page.get_deref(b"Annots", document)?;
    if matches!(annotations, Object::Null) {
        return Ok(false);
    }
    for annotation in annotations.as_array()? {
        let (_, object) = document.dereference(annotation)?;
        if object
            .as_dict()?
            .get_deref(b"Subtype", document)?
            .as_name()?
            == b"Redact"
        {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::dictionary;

    #[test]
    fn final_copy_guard_detects_late_redactions_and_excludes_annotation_writes() {
        let database = Mutex::new(Database::in_memory().unwrap());
        let content_id = Uuid::new_v4();
        let initial = guard_against_pending_redactions(&database, content_id).unwrap();
        assert!(database.try_lock().is_err());
        drop(initial);

        let annotation_db = database.lock().unwrap();
        annotation_db.conn.execute(
            "INSERT INTO annotations (id, doc_id, page_index, annotation_type, bounds_x, bounds_y, bounds_width, bounds_height, created_at, updated_at) VALUES ('late-mark', ?1, 0, 'Redaction', 1, 1, 10, 10, 'synthetic', 'synthetic')",
            [content_id.to_string()],
        ).unwrap();
        drop(annotation_db);

        assert!(matches!(
            guard_against_pending_redactions(&database, content_id),
            Err(AppError::InvalidInput(_))
        ));
        assert!(guard_against_pending_redactions(&database, Uuid::new_v4()).is_ok());
    }

    #[test]
    fn detects_unapplied_pdf_marks_in_indirect_annotation_arrays() {
        let mut document = Document::new();
        let mark = document.add_object(dictionary! { "Subtype" => "Redact" });
        let annots = document.add_object(vec![Object::Reference(mark)]);
        let page = document.add_object(dictionary! { "Annots" => annots });
        assert!(has_redaction(&document, page).unwrap());
        document
            .get_dictionary_mut(mark)
            .unwrap()
            .set("Subtype", "Text");
        assert!(!has_redaction(&document, page).unwrap());
    }
}
