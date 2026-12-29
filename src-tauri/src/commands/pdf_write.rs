use std::fs;
use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use lopdf::{Document, Object};
use uuid::Uuid;

use super::file::{ensure_source_unchanged, StagedOutput};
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

/// Quick exports read the open PDFium view, including password-unlocked files.
/// Standalone batch jobs have no desktop database and check the PDF itself.
pub(super) struct ExportSource<'a> {
    database: Option<&'a Mutex<Database>>,
    path: &'a Path,
    content_id: Uuid,
}

impl<'a> ExportSource<'a> {
    pub(super) fn check(
        state: Option<&'a AppState>,
        handle: &'a DocumentHandle,
    ) -> AppResult<Self> {
        let source = Self {
            database: state.map(|state| state.db.as_ref()),
            path: Path::new(&handle.path),
            content_id: handle.content_id,
        };
        ensure_source_unchanged(source.path, source.content_id)?;
        if let Some(state) = state {
            let has_owned_annotations: bool = {
                let db = guard_against_pending_redactions(&state.db, source.content_id)?;
                db.conn.query_row(
                    "SELECT EXISTS(SELECT 1 FROM embedded_annotation_ids WHERE doc_id = ?1)",
                    [source.content_id.to_string()],
                    |row| row.get(0),
                )?
            };
            // The desktop view suppresses owned annotations, even after deleting
            // a local mark. In that case inspect the actual saved revision.
            if has_owned_annotations {
                let saved = load_open_pdf(handle)?;
                reject_pending_redactions(state, handle, Some(&saved))?;
                return Ok(source);
            }
        }
        // Check every page, even when exporting a selection. Indexed access
        // propagates failures that an iterator could mistake for its end.
        handle.with_document(|document| {
            for index in document.pages().as_range() {
                let page = document.pages().get(index)?;
                let annotations = page.annotations();
                for annotation in annotations.as_range() {
                    if annotations
                        .get(annotation)?
                        .as_redacted_annotation()
                        .is_some()
                    {
                        return Err(pending_redactions());
                    }
                }
            }
            Ok(())
        })?;
        Ok(source)
    }

    pub(super) fn install(self, staged: StagedOutput<'_>) -> AppResult<()> {
        self.publish(|| staged.install(|| Ok(())))
    }

    pub(super) fn publish(self, install: impl FnOnce() -> AppResult<()>) -> AppResult<()> {
        ensure_source_unchanged(self.path, self.content_id)?;
        let _local_annotations = self
            .database
            .map(|db| guard_against_pending_redactions(db, self.content_id))
            .transpose()?;
        install()
    }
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
    Ok(!embedded_redactions(document, page)?.is_empty())
}

/// Read the saved marks, including indirect annotation arrays and subtypes.
pub(super) fn embedded_redactions(
    document: &Document,
    page: lopdf::ObjectId,
) -> lopdf::Result<Vec<&lopdf::Dictionary>> {
    let page = document.get_dictionary(page)?;
    let mut marks = Vec::new();
    if !page.has(b"Annots") {
        return Ok(marks);
    }
    let annotations = page.get_deref(b"Annots", document)?;
    if matches!(annotations, Object::Null) {
        return Ok(marks);
    }
    for annotation in annotations.as_array()? {
        let (_, object) = document.dereference(annotation)?;
        let dictionary = object.as_dict()?;
        if dictionary.get_deref(b"Subtype", document)?.as_name()? == b"Redact" {
            marks.push(dictionary);
        }
    }
    Ok(marks)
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

        insert_late_mark(&database, content_id);

        assert!(matches!(
            guard_against_pending_redactions(&database, content_id),
            Err(AppError::InvalidInput(_))
        ));
        assert!(guard_against_pending_redactions(&database, Uuid::new_v4()).is_ok());
    }

    fn insert_late_mark(database: &Mutex<Database>, content_id: Uuid) {
        let annotation_db = database.lock().unwrap();
        annotation_db.conn.execute(
            "INSERT INTO annotations (id, doc_id, page_index, annotation_type, bounds_x, bounds_y, bounds_width, bounds_height, created_at, updated_at) VALUES ('late-mark', ?1, 0, 'Redaction', 1, 1, 10, 10, 'synthetic', 'synthetic')",
            [content_id.to_string()],
        ).unwrap();
    }

    #[test]
    fn quick_exports_recheck_after_staging_and_hold_the_lock_through_publication() {
        use crate::commands::file::PendingOutput;

        let dir = std::env::temp_dir().join(format!("900pdf-quick-export-{}", Uuid::new_v4()));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("source.pdf");
        let output = dir.join("result.txt");
        fs::write(&path, b"source").unwrap();
        fs::write(&output, b"previous").unwrap();
        let database = Mutex::new(Database::in_memory().unwrap());
        let content_id = document_id_from_bytes(b"source");
        let source = || ExportSource {
            database: Some(&database),
            path: &path,
            content_id,
        };
        let stage = || {
            PendingOutput::capture(&output)
                .unwrap()
                .stage(|file| {
                    fs::write(file, b"staged")?;
                    Ok(())
                })
                .unwrap()
        };

        source()
            .publish(|| {
                assert!(database.try_lock().is_err());
                Ok(())
            })
            .unwrap();
        let staged = stage();
        fs::write(&path, b"revised").unwrap();
        assert!(matches!(
            source().install(staged),
            Err(AppError::FileSystem(_))
        ));
        assert_eq!(fs::read(&output).unwrap(), b"previous");

        fs::write(&path, b"source").unwrap();
        let staged = stage();
        insert_late_mark(&database, content_id);
        assert!(matches!(
            source().install(staged),
            Err(AppError::InvalidInput(_))
        ));
        assert_eq!(fs::read(&output).unwrap(), b"previous");
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 2);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn detects_unapplied_pdf_marks_in_indirect_annotation_arrays() {
        let mut document = Document::new();
        let subtype = document.add_object(Object::Name(b"Redact".to_vec()));
        let mark = document.add_object(dictionary! { "Subtype" => subtype });
        let note = document.add_object(dictionary! { "Subtype" => "Text" });
        let annots = document.add_object(vec![Object::Reference(note), Object::Reference(mark)]);
        let page = document.add_object(dictionary! { "Annots" => annots });
        assert_eq!(
            embedded_redactions(&document, page).unwrap(),
            [document.get_dictionary(mark).unwrap()]
        );
        document
            .get_dictionary_mut(mark)
            .unwrap()
            .set("Subtype", "Text");
        assert!(!has_redaction(&document, page).unwrap());
    }
}
