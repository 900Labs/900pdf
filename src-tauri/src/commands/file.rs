//! Tauri commands for file-level operations.
//!
//! This module exposes the Tauri IPC commands that the TypeScript frontend calls
//! to open, close, and manage PDF files.  It bridges the frontend user actions
//! to the PDF engine and storage layers.
//!
//! # Commands
//!
//! | Command              | Frontend Action |
//! |----------------------|-----------------|
//! | [`open_file`]        | User opens a PDF (via dialog or file drop) |
//! | [`close_document`]   | User closes the active document tab |
//! | [`save_file`]        | User saves an edited/annotated document to a new path |
//! | [`get_outline`]      | Sidebar loads document table-of-contents entries |
//! | [`get_recent_files`] | Home screen loads the recent files list |
//!
//! # State Access Pattern
//!
//! Every command receives `state: tauri::State<'_, AppState>`.  The pattern for
//! acquiring sub-state is:
//!
//! ```ignore
//! let engine = &state.engine;
//! let db     = state.db.lock().map_err(|_| AppError::Database("…".into()))?;
//! ```
//!
//! The locks are held for the minimum duration necessary to avoid contention.

use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::io::{Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use rusqlite::params;
use serde::{Deserialize, Serialize};

use crate::commands::output_safety::{publish_no_clobber, resolve_output, same_file};
use crate::commands::path_validation::validate_pdf_source_path;
use crate::commands::pdf_write::load_unencrypted_pdf_for_write;
use crate::commands::policy::enforce_resolved_path_allowed;
use crate::commands::signed_source;
use crate::pdf_engine::renderer::{digest_source_file, SourceInspector};
use crate::pdf_engine::{metadata, DocumentHandle, PdfEngine};
use crate::storage::settings;
use crate::utils::error::{AppError, AppResult};
use crate::AppState;

// ─────────────────────────────────────────────────────────────────────────────
// Data types sent across the IPC boundary
// ─────────────────────────────────────────────────────────────────────────────

/// Information about a document returned to the frontend after a successful open.
///
/// This is the primary "handshake" struct: the frontend stores `doc_id` and
/// uses it in all subsequent commands that reference this document.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentInfo {
    /// The stable UUID string for this open document session.
    /// Must be passed back in all render, annotation, edit, and search commands.
    pub doc_id: String,

    /// Total number of pages.
    pub page_count: u32,

    /// Document title from the information dictionary, or the file name stem
    /// if the title metadata is absent.
    pub title: String,

    /// Document author from the information dictionary, or an empty string.
    pub author: String,

    /// The file name (basename with extension) of the opened PDF.
    pub file_name: String,

    /// File size in bytes.
    pub file_size: u64,

    /// `true` if the document contains interactive AcroForm fields.
    pub has_forms: bool,

    /// Indicates saved digital signatures that may be affected by a rewrite.
    pub has_digital_signatures: bool,

    /// `true` if the document is password-protected.
    pub is_encrypted: bool,

    /// PDF version string, e.g. `"1.7"`.
    pub pdf_version: String,
}

/// A single entry in the recent files list.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecentFile {
    /// Absolute path to the PDF file.
    pub path: String,

    /// Display title (from metadata or file name).
    pub title: String,

    /// ISO 8601 timestamp of when this file was last opened.
    pub last_opened: String,

    /// Cached page count at the time the file was last opened.
    pub page_count: u32,
}

// ─────────────────────────────────────────────────────────────────────────────
// Commands
// ─────────────────────────────────────────────────────────────────────────────

// Opening reads the file before registering its handle. Keep guarded file writers
// out of that interval so a tab cannot register the previous bytes after replacement.
static DOCUMENT_FILE_OPERATION_LOCK: Mutex<()> = Mutex::new(());

pub(super) fn lock_document_file_operation() -> AppResult<std::sync::MutexGuard<'static, ()>> {
    DOCUMENT_FILE_OPERATION_LOCK
        .lock()
        .map_err(|_| AppError::FileSystem("Document file operation mutex was poisoned".into()))
}

pub(super) fn lock_document_file_operation_cancelable(
    check: impl Fn() -> AppResult<()>,
) -> AppResult<std::sync::MutexGuard<'static, ()>> {
    lock_file_operation_cancelable(&DOCUMENT_FILE_OPERATION_LOCK, check)
}

pub(super) fn lock_file_operation_cancelable(
    lock: &'static Mutex<()>,
    check: impl Fn() -> AppResult<()>,
) -> AppResult<std::sync::MutexGuard<'static, ()>> {
    loop {
        check()?;
        match lock.try_lock() {
            Ok(guard) => return Ok(guard),
            Err(std::sync::TryLockError::WouldBlock) => {
                std::thread::sleep(std::time::Duration::from_millis(25));
            }
            Err(std::sync::TryLockError::Poisoned(_)) => {
                return Err(AppError::FileSystem(
                    "Document file operation mutex was poisoned".into(),
                ));
            }
        }
    }
}

/// Opens a PDF file and registers it in the application state.
///
/// This command:
/// 1. Validates that the file exists and has a `.pdf` extension.
/// 2. Calls the PDF engine to open and optionally decrypt the document.
/// 3. Reads the document metadata (title, author, page count, etc.).
/// 4. Stores the open [`crate::pdf_engine::renderer::DocumentHandle`] in
///    `AppState::open_documents`.
/// 5. Adds the file to the recent files list in the database.
/// 6. Returns [`DocumentInfo`] so the frontend can initialize its viewer state.
///
/// # Parameters
///
/// - `state`    — Shared application state (injected by Tauri).
/// - `path`     — Absolute path to the PDF file to open.
/// - `password` — Optional password for encrypted PDFs.
///
/// # Returns
///
/// A [`DocumentInfo`] containing the `doc_id` and document properties.
///
/// # Errors
///
/// - [`AppError::FileSystem`]   — File not found or not readable.
/// - [`AppError::Unauthorized`] — Wrong or missing password.
/// - [`AppError::PdfEngine`]    — Corrupt or unsupported PDF.
/// - [`AppError::InvalidInput`] — Path does not have a `.pdf` extension.
#[tauri::command]
pub fn open_file(
    state: tauri::State<'_, AppState>,
    path: String,
    password: Option<String>,
) -> AppResult<DocumentInfo> {
    // ── Input validation ──────────────────────────────────────────────────────
    let file_path = validate_pdf_source_path(&path)?;
    enforce_resolved_path_allowed(&state.app_data_dir, &file_path, "open")?;
    let resolved_path = file_path
        .to_str()
        .ok_or_else(|| AppError::InvalidInput("Invalid PDF path".into()))?;

    let file_name = file_path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("unknown.pdf")
        .to_string();

    log::info!("open_file command: path={}", path);
    let file_guard = lock_document_file_operation()?;

    // ── Open the document ─────────────────────────────────────────────────────
    let handle = open_inspected_source(&state.engine, resolved_path, password.as_deref())?;

    // Hide only the annotations owned by this local database from the PDFium
    // view: the sidebar renders those records separately. Foreign PDF notes
    // remain in the PDFium document and are preserved in saved copies.
    let owned_ids = {
        let db = state
            .db
            .lock()
            .map_err(|_| AppError::Database("Database mutex was poisoned".to_string()))?;
        crate::storage::annotations::get_embedded_annotation_ids(
            &db,
            &handle.content_id.to_string(),
        )?
    };
    if !owned_ids.is_empty() {
        handle.with_document(move |document| {
            crate::commands::annotation_export::remove_owned_annotations_from_view(
                document, &owned_ids,
            )
        })?;
    }

    // ── Read metadata while we still have a direct reference ─────────────────
    let doc_meta = metadata::get_metadata(&handle)?;

    let page_count = doc_meta.page_count;
    let title = doc_meta
        .title
        .clone()
        .filter(|t| !t.trim().is_empty())
        .unwrap_or_else(|| {
            // Fall back to the file stem (name without extension).
            file_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("Untitled")
                .to_string()
        });
    let author = doc_meta.author.clone().unwrap_or_default();
    let file_size = doc_meta.file_size_bytes;
    let has_forms = doc_meta.has_forms;
    let has_digital_signatures = handle.saved_signature_protection.unwrap_or(false);
    let is_encrypted = doc_meta.is_encrypted;
    let pdf_version = doc_meta.pdf_version.clone();

    // ── Store the handle in the open-documents map ────────────────────────────
    let doc_id = {
        let mut open_docs = state
            .open_documents
            .lock()
            .map_err(|_| AppError::PdfEngine("open_documents mutex was poisoned".to_string()))?;
        if let Some(existing) = open_docs
            .values()
            .find(|existing| existing.path == handle.path)
        {
            if existing.content_id != handle.content_id {
                return Err(AppError::InvalidInput(
                    "This PDF changed on disk; close the open tab before reopening it".into(),
                ));
            }
            existing.id.to_string()
        } else {
            let doc_id = handle.id.to_string();
            open_docs.insert(handle.id, Arc::new(handle));
            doc_id
        }
    };
    drop(file_guard);

    // ── Record in recent files ────────────────────────────────────────────────
    {
        let db = state
            .db
            .lock()
            .map_err(|_| AppError::Database("Database mutex was poisoned".to_string()))?;
        let now = chrono::Utc::now().to_rfc3339();

        // Honour the configurable recent_files_max setting.
        let max_recent =
            settings::get_int_setting(&db, settings::SETTING_RECENT_FILES_MAX, 20)? as i64;

        // Upsert this file into recent_files.
        db.conn.execute(
            r#"
            INSERT INTO recent_files (path, title, last_opened, page_count)
            VALUES (?1, ?2, ?3, ?4)
            ON CONFLICT(path) DO UPDATE SET
                title       = excluded.title,
                last_opened = excluded.last_opened,
                page_count  = excluded.page_count
            "#,
            params![path, title, now, page_count],
        )?;

        // Prune oldest entries beyond the limit.
        db.conn.execute(
            r#"
            DELETE FROM recent_files
            WHERE path NOT IN (
                SELECT path FROM recent_files
                ORDER BY last_opened DESC
                LIMIT ?1
            )
            "#,
            params![max_recent],
        )?;
    }

    log::info!(
        "Opened document: doc_id={}, pages={}, title='{}'",
        doc_id,
        page_count,
        title
    );

    Ok(DocumentInfo {
        doc_id,
        page_count,
        title,
        author,
        file_name,
        file_size,
        has_forms,
        has_digital_signatures,
        is_encrypted,
        pdf_version,
    })
}

/// Closes an open document and releases its memory.
///
/// After this command returns, the `doc_id` is no longer valid.  Any subsequent
/// command referencing it will return [`AppError::NotFound`].
///
/// # Parameters
///
/// - `state`  — Shared application state.
/// - `doc_id` — The document UUID string returned by [`open_file`].
///
/// # Errors
///
/// - [`AppError::NotFound`] — The `doc_id` is not in the open-documents map.
#[tauri::command]
pub fn close_document(state: tauri::State<'_, AppState>, doc_id: String) -> AppResult<()> {
    let uuid = parse_doc_id(&doc_id)?;

    let mut open_docs = state
        .open_documents
        .lock()
        .map_err(|_| AppError::PdfEngine("open_documents mutex was poisoned".to_string()))?;

    let handle = open_docs
        .remove(&uuid)
        .ok_or_else(|| AppError::NotFound(format!("No open document with id '{}'", doc_id)))?;
    drop(open_docs);
    handle
        .interactive_search_generation
        .fetch_add(1, std::sync::atomic::Ordering::SeqCst);

    log::info!("Closed document: doc_id={}", doc_id);
    Ok(())
}

/// Saves the current state of an open document to a new file path.
///
/// A clean signed PDF is copied byte for byte to a separate destination.
/// Use `save_file_with_options` for acknowledged edits to a signed copy.
///
/// # Parameters
///
/// - `state`       — Shared application state.
/// - `doc_id`      — The document UUID string.
/// - `output_path` — Absolute destination path.  The parent directory must exist.
///
/// # Errors
///
/// - [`AppError::NotFound`]  — `doc_id` is not loaded.
/// - [`AppError::FileSystem`] — Output directory does not exist or is not writable.
/// - [`AppError::PdfEngine`]  — pdfium could not serialize the document.
pub fn save_file(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    output_path: String,
) -> AppResult<String> {
    save_file_with_options(state, doc_id, output_path, false)
}

pub fn save_file_with_options(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    output_path: String,
    acknowledge_signature_invalidation: bool,
) -> AppResult<String> {
    let _file_guard = lock_document_file_operation()?;
    // Resolve existing symlinks before replacement so saving through an alias
    // updates the intended file rather than replacing the link itself.
    let output = resolve_output(Path::new(&output_path))?;
    enforce_resolved_path_allowed(&state.app_data_dir, &output, "save")?;
    let handle = get_open_document(&state, &doc_id)?;
    let source_path = Path::new(&handle.path);
    enforce_resolved_path_allowed(&state.app_data_dir, source_path, "save source")?;
    let in_place = source_path == output;
    if !in_place {
        require_separate_save_path(&handle, &output)?;
    }
    let destination = ExistingDestination::capture(&output)?;
    let source_signed = if in_place {
        require_source_identity(destination.as_ref(), handle.content_id)?;
        // The captured destination is also the source. It already rejects a
        // signed PDF and binds the inspection to the current file's digest.
        false
    } else {
        match handle.saved_signature_protection {
            Some(protect) => protect,
            None => signed_source::check_saved_source(&handle)?,
        }
    };
    let recover_open_snapshot = handle.saved_signature_protection == Some(false);
    if !in_place {
        verify_save_source(&handle, recover_open_snapshot)?;
    }

    let staging = SaveStagingFile::new(&output)?;
    let staged_path = staging.path.clone();
    let (source_encrypted, page_count) = handle.with_document(move |doc| {
        let source_encrypted = metadata::is_protected(doc);
        if !source_encrypted && !source_signed {
            doc.save_to_file(&staged_path).map_err(|e| {
                AppError::FileSystem(format!(
                    "Failed to save document to '{}': {:?}",
                    output_path, e
                ))
            })?;
        }
        Ok((source_encrypted, doc.pages().len() as usize))
    })?;

    // The source is still open in PDFium. Never truncate the destination until
    // a complete copy has been written and all output processing has succeeded.
    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Database("Database mutex was poisoned".to_string()))?;
    let content_id = handle.content_id.to_string();
    let annotations = crate::storage::annotations::get_annotations(&db, &content_id, None)?;
    let owned_ids = crate::storage::annotations::get_embedded_annotation_ids(&db, &content_id)?;
    let has_annotation_edits = !annotations.is_empty() || !owned_ids.is_empty();
    if source_encrypted && has_annotation_edits {
        return Err(AppError::InvalidInput(
            "Saving local annotations into an encrypted PDF is not supported".to_string(),
        ));
    }
    if source_encrypted || source_signed && !has_annotation_edits {
        stage_exact_copy(source_path, &staging.path, handle.content_id)?;
    } else if source_signed {
        signed_source::require_rewrite_permission(true, true, acknowledge_signature_invalidation)?;
        let staged_path = staging.path.clone();
        handle.with_document(move |doc| {
            doc.save_to_file(&staged_path).map_err(|_| {
                AppError::FileSystem("Could not stage an edited copy of the signed PDF.".into())
            })
        })?;
    }
    if has_annotation_edits {
        let mut saved = load_unencrypted_pdf_for_write(&staging.path)?;
        crate::commands::annotation_export::embed_local_annotations(
            &mut saved,
            &annotations,
            &owned_ids,
        )?;
        saved.save(&staging.path).map_err(|error| {
            AppError::FileSystem(format!("Could not write annotated PDF: {error}"))
        })?;
    }

    OpenOptions::new()
        .write(true)
        .open(&staging.path)?
        .sync_all()?;
    let saved_content_id = if in_place {
        crate::pdf_engine::renderer::document_id_from_file(&staging.path)?
    } else {
        handle.content_id
    };

    // Hold the session and database locks while changing identity.  The SQLite
    // transaction rolls back if the output cannot be replaced.
    let mut open_docs = state
        .open_documents
        .lock()
        .map_err(|_| AppError::PdfEngine("open_documents mutex was poisoned".to_string()))?;
    if !open_docs
        .get(&handle.id)
        .is_some_and(|open| Arc::ptr_eq(open, &handle))
    {
        return Err(AppError::NotFound(
            "Document was closed while saving".to_string(),
        ));
    }
    for other in open_docs
        .values()
        .filter(|open| !Arc::ptr_eq(open, &handle))
    {
        let collides = if in_place {
            Path::new(&other.path) == output
        } else {
            same_file(Path::new(&other.path), &output)?
        };
        if collides {
            return Err(AppError::InvalidInput(
                "Cannot overwrite another open document".to_string(),
            ));
        }
    }
    let content_changed = saved_content_id != handle.content_id;
    if content_changed
        && open_docs
            .values()
            .any(|open| open.content_id == saved_content_id)
    {
        return Err(AppError::InvalidInput(
            "Saved document matches another open document".to_string(),
        ));
    }
    let transaction =
        if in_place && (content_changed || !owned_ids.is_empty() || !annotations.is_empty()) {
            Some(db.conn.unchecked_transaction()?)
        } else {
            None
        };
    if content_changed {
        if has_local_document_data(&db.conn, &saved_content_id.to_string())? {
            return Err(AppError::InvalidInput(
                "Saved document matches another document with local annotations or bookmarks"
                    .to_string(),
            ));
        }
        let page_map: Vec<Option<usize>> = (0..page_count).map(Some).collect();
        transfer_document_metadata(&db, &open_docs, &handle, saved_content_id, &page_map)?;
    }
    if let Some(transaction) = transaction.as_ref() {
        crate::storage::annotations::replace_embedded_annotation_ids(
            transaction,
            &saved_content_id.to_string(),
            annotations.iter().map(|annotation| annotation.id.as_str()),
        )?;
    }
    // If SQLite cannot commit after replacement, restore the original from a
    // sibling backup. Keep the existing file when the filesystem supports links.
    let mut backup =
        if transaction.is_some() || (cfg!(target_os = "windows") && destination.is_some()) {
            Some(SaveBackup::new(&output)?)
        } else {
            None
        };
    if in_place {
        // Check the backup too: it records the file actually selected for
        // replacement, so a change between initial validation and backup fails.
        if let Some(path) = backup.as_ref().and_then(SaveBackup::path_before_install) {
            ensure_source_unchanged(path, handle.content_id)?;
        }
    }
    install_staged_file(&staging.path, &output, destination, backup.as_mut(), || {
        enforce_resolved_path_allowed(&state.app_data_dir, &output, "save")?;
        if !in_place {
            require_separate_save_path(&handle, &output)?;
            enforce_resolved_path_allowed(&state.app_data_dir, source_path, "save source")?;
            verify_save_source(&handle, recover_open_snapshot && !source_encrypted)?;
        }
        Ok(())
    })?;
    if let Some(transaction) = transaction {
        if let Err(error) = transaction.commit() {
            let backup = backup
                .as_mut()
                .expect("backup exists for identity transaction");
            if let Err(restore_error) = backup.restore(&output, saved_content_id) {
                return Err(AppError::Database(format!(
                    "Failed to commit saved document identity: {error}; restoring the original failed: {restore_error}. Original retained at '{}'",
                    backup.path.display()
                )));
            }
            return Err(AppError::Database(format!(
                "Failed to commit saved document identity; original restored: {error}"
            )));
        }
    }
    let new_session_id = if content_changed {
        let new_id = uuid::Uuid::new_v4();
        let replacement = handle.rekey(new_id, saved_content_id);
        open_docs.remove(&handle.id);
        open_docs.insert(new_id, Arc::new(replacement));
        new_id
    } else {
        handle.id
    };

    log::info!("Saved document {} to '{}'", doc_id, output.display());
    Ok(new_session_id.to_string())
}

pub(crate) mod ipc {
    use tauri::State;

    use crate::utils::error::AppResult;
    use crate::AppState;

    #[tauri::command]
    pub(crate) fn save_file(
        state: State<'_, AppState>,
        doc_id: String,
        output_path: String,
        acknowledge_signature_invalidation: Option<bool>,
    ) -> AppResult<String> {
        super::save_file_with_options(
            state,
            doc_id,
            output_path,
            acknowledge_signature_invalidation.unwrap_or_default(),
        )
    }
}

fn require_separate_save_path(source: &DocumentHandle, output: &Path) -> AppResult<()> {
    let aliases_original = match source.saved_source_file.as_ref() {
        Some(opened) => path_names_file(output, &opened.identity)?,
        None => false,
    };
    if aliases_original || same_file(Path::new(&source.path), output)? {
        return Err(AppError::InvalidInput(
            "The destination is another link to the source PDF; choose a different output".into(),
        ));
    }
    Ok(())
}

fn verify_save_source(source: &DocumentHandle, recover_open_snapshot: bool) -> AppResult<()> {
    let path = Path::new(&source.path);
    if let Some(opened) = source
        .saved_source_file
        .as_ref()
        .filter(|_| recover_open_snapshot)
    {
        if !path_names_file(path, &opened.identity)? {
            // After an external rename, PDFium still owns the original file.
            // Check that exact stream on its worker, where seeking a duplicated
            // descriptor cannot interfere with another PDFium call.
            let opened = Arc::clone(opened);
            return source.with_document(move |_| {
                let mut file = opened.identity.as_file().try_clone()?;
                let position = file.stream_position()?;
                file.rewind()?;
                let observed = digest_source_file(&mut file, Path::new("open PDF"));
                file.seek(SeekFrom::Start(position))?;
                if observed? != opened.content_id {
                    return Err(AppError::FileSystem(
                        "The original open PDF stream changed. Reopen it before saving.".into(),
                    ));
                }
                Ok(())
            });
        }
    }
    ensure_source_unchanged(path, source.content_id)
}

fn path_names_file(path: &Path, identity: &same_file::Handle) -> AppResult<bool> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_file() => Ok(&same_file::Handle::from_path(path)? == identity),
        Ok(_) => Err(AppError::FileSystem(
            "The selected PDF path changed while saving.".into(),
        )),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.into()),
    }
}

/// Pin the resolved destination before extracting, rendering or editing pages.
/// The write consumes this snapshot so another save must take a fresh one.
pub(crate) struct PendingOutput<'a> {
    path: &'a Path,
    destination: Option<ExistingDestination>,
}

impl<'a> PendingOutput<'a> {
    pub(crate) fn capture(path: &'a Path) -> AppResult<Self> {
        Ok(Self {
            path,
            destination: ExistingDestination::capture(path)?,
        })
    }

    pub(crate) fn path(&self) -> &'a Path {
        self.path
    }

    pub(crate) fn write<T>(self, write: impl FnOnce(&Path) -> AppResult<T>) -> AppResult<T> {
        stage_pdf_replacement_with_backup(self.path, self.destination, None, write)
    }

    /// Prepare a complete same-volume copy before taking the final file-operation lock.
    pub(crate) fn stage(
        self,
        write: impl FnOnce(&Path) -> AppResult<()>,
    ) -> AppResult<StagedOutput<'a>> {
        let (staging, ()) = synchronized_pdf_stage(self.path, write)?;
        Ok(StagedOutput {
            pending: self,
            staging,
        })
    }
}

pub(crate) struct StagedOutput<'a> {
    pending: PendingOutput<'a>,
    staging: SaveStagingFile,
}

impl StagedOutput<'_> {
    pub(crate) fn install(self, before_install: impl FnOnce() -> AppResult<()>) -> AppResult<()> {
        install_staged_file(
            &self.staging.path,
            self.pending.path,
            self.pending.destination,
            None,
            before_install,
        )
    }
}

#[cfg(test)]
pub(crate) fn stage_pdf_replacement<T>(
    output: &Path,
    write_pdf: impl FnOnce(&Path) -> AppResult<T>,
) -> AppResult<T> {
    PendingOutput::capture(output)?.write(write_pdf)
}

fn stage_pdf_replacement_with_backup<T>(
    output: &Path,
    destination: Option<ExistingDestination>,
    backup: Option<&mut SaveBackup>,
    write_pdf: impl FnOnce(&Path) -> AppResult<T>,
) -> AppResult<T> {
    let (staging, result) = synchronized_pdf_stage(output, write_pdf)?;
    install_staged_file(&staging.path, output, destination, backup, || Ok(()))?;
    Ok(result)
}

fn synchronized_pdf_stage<T>(
    output: &Path,
    write_pdf: impl FnOnce(&Path) -> AppResult<T>,
) -> AppResult<(SaveStagingFile, T)> {
    let staging = SaveStagingFile::new(output)?;
    let result = write_pdf(&staging.path)?;
    OpenOptions::new()
        .write(true)
        .open(&staging.path)?
        .sync_all()?;
    Ok((staging, result))
}

pub(crate) fn replace_reordered_document(
    state: &AppState,
    previous: &Arc<DocumentHandle>,
    output: &Path,
    index_map: &[Option<usize>],
    write_pdf: impl FnOnce(&Path) -> AppResult<()>,
) -> AppResult<DocumentInfo> {
    let output_path = output
        .to_str()
        .ok_or_else(|| AppError::InvalidInput("Invalid PDF path".into()))?;
    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Database("Database mutex was poisoned".into()))?;
    let mut open = state
        .open_documents
        .lock()
        .map_err(|_| AppError::PdfEngine("open_documents mutex was poisoned".into()))?;
    if !open
        .get(&previous.id)
        .is_some_and(|handle| Arc::ptr_eq(handle, previous))
    {
        return Err(AppError::NotFound(
            "Document changed while reordering".into(),
        ));
    }
    if open
        .values()
        .any(|other| other.id != previous.id && Path::new(&other.path) == output)
    {
        return Err(AppError::InvalidInput(
            "Cannot overwrite another open document".into(),
        ));
    }

    let destination = ExistingDestination::capture(output)?;
    require_source_identity(destination.as_ref(), previous.content_id)?;
    let mut backup = SaveBackup::new(output)?;
    let backup_path = backup.path_before_install().map(Path::to_path_buf);
    let previous_id = previous.content_id.to_string();
    let owned_ids = crate::storage::annotations::get_embedded_annotation_ids(&db, &previous_id)?;
    let transaction = db.conn.unchecked_transaction()?;
    let staged_id = stage_pdf_replacement_with_backup(
        output,
        destination,
        Some(&mut backup),
        |staging| {
            write_pdf(staging)?;
            let staged_id = crate::pdf_engine::renderer::document_id_from_file(staging)?;
            let doc_id = staged_id.to_string();
            if staged_id != previous.content_id
                && (open.values().any(|handle| handle.content_id == staged_id)
                    || has_local_document_data(&db.conn, &doc_id)?)
            {
                return Err(AppError::InvalidInput(
                    "Reordered PDF matches another open document or a document with local annotations or bookmarks".into(),
                ));
            }

            transfer_document_metadata(&db, &open, previous, staged_id, index_map)?;
            if let Some(path) = backup_path.as_deref() {
                ensure_source_unchanged(path, previous.content_id)?;
            }
            Ok(staged_id)
        },
    )?;

    // ReplaceFileW opens the staged replacement exclusively. Open it for PDFium
    // only after it has moved into place, with the original file still recoverable.
    let reopened = (|| {
        let mut replacement =
            open_inspected_source(&state.engine, output_path, None).map_err(|error| {
                AppError::PdfEngine(format!("Could not reopen the reordered PDF: {error}"))
            })?;
        if replacement.content_id != staged_id {
            return Err(AppError::FileSystem(
                "The installed PDF changed while reopening the reordered document".into(),
            ));
        }
        let doc_meta = metadata::get_metadata(&replacement)?;
        if !owned_ids.is_empty() {
            replacement.with_document(move |document| {
                crate::commands::annotation_export::remove_owned_annotations_from_view(
                    document, &owned_ids,
                )
            })?;
        }
        replacement.path = previous.path.clone();
        if staged_id == previous.content_id {
            replacement.id = previous.id;
        }
        let file_name = output
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("unknown.pdf");
        let title = doc_meta
            .title
            .filter(|title| !title.trim().is_empty())
            .unwrap_or_else(|| {
                output
                    .file_stem()
                    .and_then(|name| name.to_str())
                    .unwrap_or("Untitled")
                    .to_owned()
            });
        let info = DocumentInfo {
            doc_id: replacement.id.to_string(),
            page_count: doc_meta.page_count,
            title,
            author: doc_meta.author.unwrap_or_default(),
            file_name: file_name.to_owned(),
            file_size: doc_meta.file_size_bytes,
            has_forms: doc_meta.has_forms,
            has_digital_signatures: replacement.saved_signature_protection.unwrap_or(false),
            is_encrypted: doc_meta.is_encrypted,
            pdf_version: doc_meta.pdf_version,
        };
        transaction.commit()?;
        Ok((Arc::new(replacement), info))
    })();

    let (replacement, info) = match reopened {
        Ok(result) => result,
        Err(error) => {
            if let Err(restore_error) = backup.restore(output, staged_id) {
                return Err(AppError::FileSystem(format!(
                    "Could not finish in-place reorder: {error}; original retained at '{}' after restore failed: {restore_error}",
                    backup.path.display()
                )));
            }
            return Err(AppError::FileSystem(format!(
                "Could not finish in-place reorder; original restored: {error}"
            )));
        }
    };
    open.remove(&previous.id);
    open.insert(replacement.id, replacement);
    Ok(info)
}

fn has_local_document_data(db: &rusqlite::Connection, doc_id: &str) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT EXISTS(SELECT 1 FROM annotations WHERE doc_id = ?1)
             OR EXISTS(SELECT 1 FROM bookmarks WHERE doc_id = ?1)
             OR EXISTS(SELECT 1 FROM embedded_annotation_ids WHERE doc_id = ?1)",
        [doc_id],
        |row| row.get(0),
    )
}

fn transfer_document_metadata(
    db: &crate::storage::Database,
    open: &HashMap<uuid::Uuid, Arc<DocumentHandle>>,
    source: &DocumentHandle,
    new_content: uuid::Uuid,
    index_map: &[Option<usize>],
) -> AppResult<()> {
    let keep_source = open
        .values()
        .any(|handle| handle.id != source.id && handle.content_id == source.content_id);
    let previous = source.content_id.to_string();
    if keep_source {
        crate::storage::fork_doc_identity(db, &previous, &new_content.to_string(), index_map)
    } else {
        crate::storage::migrate_doc_identity(db, &previous, &new_content.to_string(), index_map)
    }
}

fn open_inspected_source(
    engine: &PdfEngine,
    path: &str,
    password: Option<&str>,
) -> AppResult<DocumentHandle> {
    engine.open_document_with_inspection(
        path,
        password,
        Some(SourceInspector {
            file: signed_source::inspect_file,
            bytes: signed_source::inspect_bytes,
        }),
    )
}

fn stage_exact_copy(source_path: &Path, staged_path: &Path, expected: uuid::Uuid) -> AppResult<()> {
    // Keep signatures, encryption and saved permissions intact by copying
    // the verified source bytes without serializing it through PDFium.
    if !fs::symlink_metadata(source_path)?.is_file() {
        return Err(AppError::FileSystem(
            "The source PDF changed on disk".into(),
        ));
    }
    let mut source = fs::File::open(source_path)?;
    if digest_source_file(&mut source, source_path)? != expected {
        return Err(AppError::FileSystem(
            "The source PDF changed on disk".into(),
        ));
    }
    source.rewind()?;
    let mut stage = OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(staged_path)?;
    std::io::copy(&mut source, &mut stage)?;
    drop(stage);
    if crate::pdf_engine::renderer::document_id_from_file(staged_path)? != expected {
        return Err(AppError::FileSystem(
            "The exact copy differs from the open PDF".into(),
        ));
    }
    Ok(())
}

fn require_source_identity(
    destination: Option<&ExistingDestination>,
    expected: uuid::Uuid,
) -> AppResult<()> {
    if destination.map(|file| file.content_id) != Some(expected) {
        return Err(AppError::FileSystem(
            "The open PDF was changed or removed outside 900PDF; save to a different path or reopen it".into(),
        ));
    }
    Ok(())
}

pub(super) fn ensure_source_unchanged(path: &Path, expected: uuid::Uuid) -> AppResult<()> {
    let changed = || {
        AppError::FileSystem(
            "The open PDF changed on disk or was removed. Reopen it before saving.".into(),
        )
    };
    if !path
        .symlink_metadata()
        .is_ok_and(|metadata| metadata.is_file())
    {
        return Err(changed());
    }
    let current =
        crate::pdf_engine::renderer::document_id_from_file(path).map_err(|_| changed())?;
    if current != expected {
        return Err(changed());
    }
    Ok(())
}

fn resolved_destination_metadata(output: &Path) -> AppResult<Option<fs::Metadata>> {
    match fs::symlink_metadata(output) {
        Ok(metadata) if metadata.is_file() => Ok(Some(metadata)),
        Ok(_) => Err(AppError::FileSystem(format!(
            "Destination must be a regular file: {}",
            output.display()
        ))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

struct ExistingDestination {
    identity: same_file::Handle,
    metadata: fs::Metadata,
    content_id: uuid::Uuid,
}

impl ExistingDestination {
    fn capture(output: &Path) -> AppResult<Option<Self>> {
        let Some(metadata) = resolved_destination_metadata(output)? else {
            return Ok(None);
        };
        if metadata.permissions().readonly() {
            return Err(AppError::FileSystem(format!(
                "Destination is not a writable file: {}",
                output.display()
            )));
        }
        // Renaming in a writable directory can bypass a read-only file or ACL.
        // Keep the opened file so its identity cannot be recycled during staging.
        let mut file = OpenOptions::new().read(true).write(true).open(output)?;
        let metadata = file.metadata()?;
        let (content_id, signed) = signed_source::inspect_file(&mut file)?;
        if signed {
            return Err(AppError::InvalidInput(
                "The destination may contain digital signatures. Choose a different output.".into(),
            ));
        }
        let identity = same_file::Handle::from_file(file)?;
        Ok(Some(Self {
            identity,
            metadata,
            content_id,
        }))
    }

    fn verify(&self, output: &Path) -> AppResult<()> {
        if let Some(current) = resolved_destination_metadata(output)? {
            if self.identity == same_file::Handle::from_path(output)?
                && self.metadata.len() == current.len()
                && self.metadata.modified()? == current.modified()?
                && self.metadata.permissions() == current.permissions()
            {
                return Ok(());
            }
        }
        Err(AppError::FileSystem(format!(
            "Destination changed while saving '{}'; choose a different output or retry",
            output.display()
        )))
    }
}

fn install_staged_file(
    staging: &Path,
    output: &Path,
    destination: Option<ExistingDestination>,
    backup: Option<&mut SaveBackup>,
    before_install: impl FnOnce() -> AppResult<()>,
) -> AppResult<()> {
    let Some(mut destination) = destination else {
        resolved_destination_metadata(output)?;
        before_install()?;
        publish_no_clobber(staging, output)?;
        return Ok(());
    };
    destination.verify(output)?;
    // The staged PDF is already flushed. On Windows, defer setting
    // read-only attributes until cancellation can no longer abort the install.
    #[cfg(not(target_os = "windows"))]
    preserve_destination_metadata(output, staging, destination.metadata.permissions())?;
    before_install()?;
    // Length and modification time can both survive a same-size edit. Hash
    // the pinned file again, then check the path still points to this file.
    let original = destination.identity.as_file_mut();
    original.rewind()?;
    if digest_source_file(original, output)? != destination.content_id {
        return Err(AppError::FileSystem(format!(
            "Destination changed while saving '{}'; choose a different output or retry",
            output.display()
        )));
    }
    destination.verify(output)?;
    #[cfg(target_os = "windows")]
    let mut automatic_backup = backup
        .is_none()
        .then(|| SaveBackup::new(output))
        .transpose()?;
    #[cfg(target_os = "windows")]
    let backup = backup.or(automatic_backup.as_mut());
    #[cfg(target_os = "windows")]
    {
        preserve_destination_metadata(output, staging, destination.metadata.permissions())?;
        destination.verify(output)?;
    }
    drop(destination);
    let Err(error) = replace_saved_file(staging, output, backup.as_deref()) else {
        return Ok(());
    };
    // ReplaceFileW can fail after moving the original to its backup name.
    #[cfg(target_os = "windows")]
    if let Some(backup) = backup.filter(|backup| backup.path.is_file()) {
        if publish_no_clobber(&backup.path, output).is_ok() {
            return Err(AppError::FileSystem(format!(
                "Failed to replace '{}'; original restored: {error}",
                output.display()
            )));
        }
        backup.keep = true;
        return Err(AppError::FileSystem(format!(
            "Failed to replace '{}': {error}. Original retained at '{}'",
            output.display(),
            backup.path.display()
        )));
    }
    Err(AppError::FileSystem(format!(
        "Failed to replace '{}': {error}",
        output.display()
    )))
}

#[cfg(target_os = "windows")]
fn replace_saved_file(
    staging: &Path,
    output: &Path,
    backup: Option<&SaveBackup>,
) -> std::io::Result<()> {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn ReplaceFileW(
            replaced: *const u16,
            replacement: *const u16,
            backup: *const u16,
            flags: u32,
            exclude: *mut c_void,
            reserved: *mut c_void,
        ) -> i32;
    }
    let replaced: Vec<u16> = output.as_os_str().encode_wide().chain(Some(0)).collect();
    let replacement: Vec<u16> = staging.as_os_str().encode_wide().chain(Some(0)).collect();
    let backup_path: Option<Vec<u16>> =
        backup
            .filter(|backup| backup.directory.is_some())
            .map(|backup| {
                backup
                    .path
                    .as_os_str()
                    .encode_wide()
                    .chain(Some(0))
                    .collect()
            });
    let backup_ptr = backup_path
        .as_ref()
        .map_or(std::ptr::null(), |path| path.as_ptr());
    // No IGNORE_* flags: fail if security metadata cannot be merged.
    let result = unsafe {
        ReplaceFileW(
            replaced.as_ptr(),
            replacement.as_ptr(),
            backup_ptr,
            0,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
        )
    };
    if result == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

#[cfg(not(target_os = "windows"))]
fn replace_saved_file(
    staging: &Path,
    output: &Path,
    _backup: Option<&SaveBackup>,
) -> std::io::Result<()> {
    fs::rename(staging, output)
}

#[cfg(target_os = "macos")]
fn preserve_destination_metadata(
    source: &Path,
    destination: &Path,
    permissions: fs::Permissions,
) -> AppResult<()> {
    use std::ffi::CString;
    use std::os::raw::{c_char, c_int, c_uint, c_void};
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::MetadataExt;
    extern "C" {
        fn copyfile(
            from: *const c_char,
            to: *const c_char,
            state: *mut c_void,
            flags: c_uint,
        ) -> c_int;
    }
    let from = CString::new(source.as_os_str().as_bytes())
        .map_err(|_| AppError::InvalidInput("Invalid source path".into()))?;
    let to = CString::new(destination.as_os_str().as_bytes())
        .map_err(|_| AppError::InvalidInput("Invalid destination path".into()))?;
    // COPYFILE_METADATA copies security, ownership, stat and extended attrs,
    // but leaves the already-written PDF contents untouched.
    let result = unsafe { copyfile(from.as_ptr(), to.as_ptr(), std::ptr::null_mut(), 7) };
    if result != 0 {
        return Err(std::io::Error::last_os_error().into());
    }
    fs::set_permissions(destination, permissions)?;
    let original = fs::metadata(source)?;
    let staged = fs::metadata(destination)?;
    if original.uid() != staged.uid() || original.gid() != staged.gid() {
        return Err(AppError::FileSystem(
            "Cannot preserve destination ownership".into(),
        ));
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn preserve_destination_metadata(
    source: &Path,
    destination: &Path,
    permissions: fs::Permissions,
) -> AppResult<()> {
    use std::collections::BTreeMap;
    use std::ffi::CString;
    use std::os::raw::{c_char, c_void};
    use std::os::unix::ffi::OsStrExt;
    use std::os::unix::fs::MetadataExt;
    extern "C" {
        fn listxattr(path: *const c_char, list: *mut c_char, size: usize) -> isize;
        fn getxattr(
            path: *const c_char,
            name: *const c_char,
            value: *mut c_void,
            size: usize,
        ) -> isize;
        fn setxattr(
            path: *const c_char,
            name: *const c_char,
            value: *const c_void,
            size: usize,
            flags: i32,
        ) -> i32;
        fn removexattr(path: *const c_char, name: *const c_char) -> i32;
    }
    fn attributes(path: &CString) -> AppResult<BTreeMap<Vec<u8>, Vec<u8>>> {
        const MAX_ATTRIBUTE_BYTES: usize = 16 * 1024 * 1024;
        let size = unsafe { listxattr(path.as_ptr(), std::ptr::null_mut(), 0) };
        if size < 0 {
            return Err(std::io::Error::last_os_error().into());
        }
        if size as usize > MAX_ATTRIBUTE_BYTES {
            return Err(AppError::FileSystem(
                "Extended attribute list is too large to preserve".into(),
            ));
        }
        let mut names = vec![0_u8; size as usize];
        if size > 0 {
            let actual =
                unsafe { listxattr(path.as_ptr(), names.as_mut_ptr().cast(), names.len()) };
            if actual < 0 {
                return Err(std::io::Error::last_os_error().into());
            }
            names.truncate(actual as usize);
        }
        let mut result = BTreeMap::new();
        for bytes in names
            .split(|byte| *byte == 0)
            .filter(|name| !name.is_empty())
        {
            let name = CString::new(bytes)
                .map_err(|_| AppError::FileSystem("Invalid extended attribute name".into()))?;
            let size = unsafe { getxattr(path.as_ptr(), name.as_ptr(), std::ptr::null_mut(), 0) };
            if size < 0 {
                return Err(std::io::Error::last_os_error().into());
            }
            if size as usize > MAX_ATTRIBUTE_BYTES {
                return Err(AppError::FileSystem(
                    "Extended attribute is too large to preserve".into(),
                ));
            }
            let mut value = vec![0_u8; size as usize];
            if size > 0 {
                let actual = unsafe {
                    getxattr(
                        path.as_ptr(),
                        name.as_ptr(),
                        value.as_mut_ptr().cast(),
                        value.len(),
                    )
                };
                if actual < 0 {
                    return Err(std::io::Error::last_os_error().into());
                }
                value.truncate(actual as usize);
            }
            result.insert(bytes.to_vec(), value);
        }
        Ok(result)
    }

    let from = CString::new(source.as_os_str().as_bytes())
        .map_err(|_| AppError::InvalidInput("Invalid source path".into()))?;
    let to = CString::new(destination.as_os_str().as_bytes())
        .map_err(|_| AppError::InvalidInput("Invalid destination path".into()))?;
    let original = fs::metadata(source)?;
    let staged = fs::metadata(destination)?;
    if original.uid() != staged.uid() || original.gid() != staged.gid() {
        return Err(AppError::FileSystem(
            "Cannot preserve destination ownership".into(),
        ));
    }
    let source_attrs = attributes(&from)?;
    fs::set_permissions(destination, permissions)?;
    let destination_attrs = attributes(&to)?;
    for name in destination_attrs
        .keys()
        .filter(|name| !source_attrs.contains_key(*name))
    {
        let name = CString::new(name.as_slice())
            .map_err(|_| AppError::FileSystem("Invalid extended attribute name".into()))?;
        if unsafe { removexattr(to.as_ptr(), name.as_ptr()) } != 0 {
            return Err(std::io::Error::last_os_error().into());
        }
    }
    // POSIX ACLs live in system.posix_acl_access. Apply attributes after chmod,
    // because chmod may otherwise change the ACL mask.
    for (name, value) in &source_attrs {
        if destination_attrs.get(name) == Some(value) {
            continue;
        }
        let name = CString::new(name.as_slice())
            .map_err(|_| AppError::FileSystem("Invalid extended attribute name".into()))?;
        if unsafe {
            setxattr(
                to.as_ptr(),
                name.as_ptr(),
                value.as_ptr().cast(),
                value.len(),
                0,
            )
        } != 0
        {
            return Err(std::io::Error::last_os_error().into());
        }
    }
    let staged = fs::metadata(destination)?;
    let original_after_copy = fs::metadata(source)?;
    if staged.mode() & 0o7777 != original.mode() & 0o7777
        || original_after_copy.mode() & 0o7777 != original.mode() & 0o7777
        || original_after_copy.uid() != original.uid()
        || original_after_copy.gid() != original.gid()
        || attributes(&to)? != source_attrs
        || attributes(&from)? != source_attrs
    {
        return Err(AppError::FileSystem(
            "Cannot verify preserved destination permissions and extended attributes".into(),
        ));
    }
    Ok(())
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
fn preserve_destination_metadata(
    _source: &Path,
    destination: &Path,
    permissions: fs::Permissions,
) -> AppResult<()> {
    fs::set_permissions(destination, permissions)?;
    Ok(())
}

/// A uniquely-created sibling keeps rename on the same filesystem and cleans up
/// incomplete output on every error path.
struct SaveStagingFile {
    path: PathBuf,
}

impl SaveStagingFile {
    fn new(output: &Path) -> AppResult<Self> {
        let parent = output
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        for _ in 0..10 {
            let path = parent.join(format!(".900pdf-save-{}.tmp", uuid::Uuid::new_v4()));
            let mut options = OpenOptions::new();
            options.write(true).create_new(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            match options.open(&path) {
                Ok(_) => return Ok(Self { path }),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => {
                    return Err(AppError::FileSystem(format!(
                        "Failed to create a temporary save file in '{}': {}",
                        parent.display(),
                        error
                    )))
                }
            }
        }
        Err(AppError::FileSystem(
            "Could not create a unique temporary save file".to_string(),
        ))
    }
}

impl Drop for SaveStagingFile {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.path);
    }
}

struct SaveBackup {
    path: PathBuf,
    keep: bool,
    #[cfg(target_os = "windows")]
    directory: Option<PathBuf>,
}

impl SaveBackup {
    fn new(source: &Path) -> AppResult<Self> {
        Self::new_with_link(source, |source, backup| fs::hard_link(source, backup))
    }

    fn new_with_link(
        source: &Path,
        mut hard_link: impl FnMut(&Path, &Path) -> std::io::Result<()>,
    ) -> AppResult<Self> {
        let parent = source.parent().unwrap_or_else(|| Path::new("."));
        for _ in 0..10 {
            let path = parent.join(format!(".900pdf-backup-{}.tmp", uuid::Uuid::new_v4()));
            match hard_link(source, &path) {
                Ok(()) => {
                    return Ok(Self {
                        path,
                        keep: false,
                        #[cfg(target_os = "windows")]
                        directory: None,
                    });
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(error) => {
                    #[cfg(target_os = "windows")]
                    {
                        // Reserve a fresh name on the same volume. ReplaceFileW
                        // moves the actual original here with its metadata intact.
                        match fs::create_dir(&path) {
                            Ok(()) => {
                                return Ok(Self {
                                    path: path.join("original.pdf"),
                                    keep: false,
                                    directory: Some(path),
                                });
                            }
                            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                                continue;
                            }
                            Err(directory_error) => {
                                return Err(AppError::FileSystem(format!(
                                    "Cannot reserve a backup for the original: {error}; {directory_error}"
                                )));
                            }
                        }
                    }
                    #[cfg(not(target_os = "windows"))]
                    let _ = error;
                    #[cfg(not(target_os = "windows"))]
                    {
                        let mut options = OpenOptions::new();
                        options.write(true).create_new(true);
                        #[cfg(unix)]
                        {
                            use std::os::unix::fs::OpenOptionsExt;
                            options.mode(0o600);
                        }
                        let mut destination = match options.open(&path) {
                            Ok(file) => file,
                            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
                                continue
                            }
                            Err(error) => return Err(error.into()),
                        };
                        let backup = Self { path, keep: false };
                        std::io::copy(&mut fs::File::open(source)?, &mut destination)?;
                        destination.sync_all()?;
                        preserve_destination_metadata(
                            source,
                            &backup.path,
                            fs::metadata(source)?.permissions(),
                        )?;
                        return Ok(backup);
                    }
                }
            }
        }
        Err(AppError::FileSystem(
            "Could not create a unique save backup".to_string(),
        ))
    }

    fn path_before_install(&self) -> Option<&Path> {
        #[cfg(target_os = "windows")]
        if self.directory.is_some() {
            return None;
        }
        Some(&self.path)
    }

    fn restore(&mut self, output: &Path, installed_id: uuid::Uuid) -> std::io::Result<()> {
        // Restore only while the destination still contains the bytes we installed.
        // A missing file, symlink or unreadable file also leaves recovery to the caller.
        let unchanged = fs::symlink_metadata(output).is_ok_and(|metadata| metadata.is_file())
            && crate::pdf_engine::renderer::document_id_from_file(output)
                .is_ok_and(|current| current == installed_id);
        let result = if unchanged {
            // The original may still be open in PDFium. Rename it without
            // opening it exclusively, including on Windows.
            fs::rename(&self.path, output)
        } else {
            Err(std::io::Error::other(
                "The installed destination changed or could not be verified",
            ))
        };
        if result.is_err() {
            self.keep = true;
        }
        result
    }
}

impl Drop for SaveBackup {
    fn drop(&mut self) {
        if !self.keep {
            let _ = fs::remove_file(&self.path);
            #[cfg(target_os = "windows")]
            if let Some(directory) = &self.directory {
                let _ = fs::remove_dir(directory);
            }
        }
    }
}

/// Returns the document outline (bookmarks / table of contents) for an open PDF.
///
/// # Parameters
///
/// - `state`  — Shared application state.
/// - `doc_id` — The document UUID string returned by [`open_file`].
///
/// # Returns
///
/// A list of outline entries. The list may be empty when the PDF has no outline.
///
/// # Errors
///
/// - [`AppError::NotFound`]     — The document is not open.
/// - [`AppError::InvalidInput`] — `doc_id` is not valid UUID format.
/// - [`AppError::PdfEngine`]    — Failed to read outline from the document.
#[tauri::command]
pub fn get_outline(
    state: tauri::State<'_, AppState>,
    doc_id: String,
) -> AppResult<Vec<metadata::OutlineEntry>> {
    let handle = get_open_document(&state, &doc_id)?;

    metadata::get_outline(&handle)
}

/// Returns the recent files list, ordered by most recently opened first.
///
/// # Parameters
///
/// - `state` — Shared application state.
///
/// # Returns
///
/// A vector of [`RecentFile`] entries (may be empty if no files have been opened).
///
/// # Errors
///
/// Returns [`AppError::Database`] on query failure.
#[tauri::command]
pub fn get_recent_files(state: tauri::State<'_, AppState>) -> AppResult<Vec<RecentFile>> {
    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Database("Database mutex was poisoned".to_string()))?;

    let max_recent = settings::get_int_setting(&db, settings::SETTING_RECENT_FILES_MAX, 20)?;

    let mut stmt = db.conn.prepare(
        r#"
        SELECT path, title, last_opened, page_count
        FROM recent_files
        ORDER BY last_opened DESC
        LIMIT ?1
        "#,
    )?;

    let files = stmt
        .query_map(params![max_recent], |row| {
            Ok(RecentFile {
                path: row.get(0)?,
                title: row.get(1)?,
                last_opened: row.get(2)?,
                page_count: row.get::<_, u32>(3)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    // Filter out files that no longer exist on disk, so the home screen
    // doesn't display stale entries.
    let valid_files: Vec<RecentFile> = files
        .into_iter()
        .filter(|f| validate_pdf_source_path(&f.path).is_ok())
        .collect();

    Ok(valid_files)
}

// ─────────────────────────────────────────────────────────────────────────────
// Private helpers
// ─────────────────────────────────────────────────────────────────────────────

/// Parses a `doc_id` string into a `uuid::Uuid`.
///
/// Returns [`AppError::InvalidInput`] if the string is not a valid UUID.
pub(crate) fn parse_doc_id(doc_id: &str) -> AppResult<uuid::Uuid> {
    uuid::Uuid::parse_str(doc_id).map_err(|_| {
        AppError::InvalidInput(format!(
            "'{}' is not a valid document ID (expected UUID format)",
            doc_id
        ))
    })
}

pub(crate) fn get_open_document(
    state: &tauri::State<'_, AppState>,
    doc_id: &str,
) -> AppResult<Arc<crate::pdf_engine::DocumentHandle>> {
    let uuid = parse_doc_id(doc_id)?;

    let open_docs = state
        .open_documents
        .lock()
        .map_err(|_| AppError::PdfEngine("open_documents mutex was poisoned".to_string()))?;

    open_docs
        .get(&uuid)
        .cloned()
        .ok_or_else(|| AppError::NotFound(format!("No open document with id '{}'", doc_id)))
}

/// Resolve the SQLite key while holding the database lock, so a save cannot
/// move the records between the lookup and the caller's storage operation.
pub(crate) fn get_open_document_content_id(
    state: &tauri::State<'_, AppState>,
    doc_id: &str,
) -> AppResult<String> {
    Ok(get_open_document(state, doc_id)?.content_id.to_string())
}

#[cfg(test)]
mod tests {
    use super::{
        install_staged_file, parse_doc_id, stage_pdf_replacement, ExistingDestination, SaveBackup,
        SaveStagingFile,
    };
    use crate::pdf_engine::renderer::document_id_from_file;
    use crate::utils::error::AppError;
    use std::fs;

    #[cfg(unix)]
    #[test]
    fn stage_rejects_a_symlink_added_at_the_resolved_destination() {
        use super::resolve_output;
        use std::os::unix::fs::symlink;

        let directory =
            std::env::temp_dir().join(format!("900pdf-output-leaf-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&directory).unwrap();
        let output = resolve_output(&directory.join("output.pdf")).unwrap();
        let other = directory.join("other.pdf");
        fs::write(&other, b"other").unwrap();

        let error = stage_pdf_replacement(&output, |stage| {
            fs::write(stage, b"new")?;
            symlink(&other, &output)?;
            Ok(())
        })
        .unwrap_err();

        assert!(error
            .to_string()
            .contains("Destination must be a regular file"));
        assert_eq!(fs::read(&other).unwrap(), b"other");
        assert_eq!(fs::read_link(&output).unwrap(), other);
        assert_eq!(fs::read_dir(&directory).unwrap().count(), 2);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn stage_preserves_a_regular_file_created_at_a_new_destination() {
        let directory =
            std::env::temp_dir().join(format!("900pdf-new-output-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&directory).unwrap();
        let output = directory.join("document.pdf");

        let pending = super::PendingOutput::capture(&output).unwrap();
        fs::write(&output, b"external").unwrap();
        let result = pending.write(|stage| {
            fs::write(stage, b"staged")?;
            Ok(())
        });

        assert!(result.is_err());
        assert_eq!(fs::read(&output).unwrap(), b"external");
        assert_eq!(fs::read_dir(&directory).unwrap().count(), 1);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn stage_removes_the_pdf_when_the_final_install_check_rejects_it() {
        let directory =
            std::env::temp_dir().join(format!("900pdf-install-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&directory).unwrap();
        let output = directory.join("document.pdf");

        for existing in [false, true] {
            if existing {
                fs::write(&output, b"existing").unwrap();
            }
            let result = super::PendingOutput::capture(&output)
                .unwrap()
                .stage(|stage| fs::write(stage, b"complete staged PDF").map_err(Into::into))
                .unwrap()
                .install(|| Err(AppError::FileSystem("Canceled before install".into())));
            assert!(result
                .unwrap_err()
                .to_string()
                .contains("Canceled before install"));
            if existing {
                assert_eq!(fs::read(&output).unwrap(), b"existing");
            } else {
                assert!(!output.exists());
            }
            assert_eq!(
                fs::read_dir(&directory).unwrap().count(),
                usize::from(existing)
            );
        }
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn stage_preserves_existing_destinations_changed_while_writing() {
        let directory =
            std::env::temp_dir().join(format!("900pdf-changed-output-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&directory).unwrap();
        let output = directory.join("document.pdf");
        let replacement = directory.join("external.pdf");
        fs::write(&output, b"original").unwrap();
        fs::write(&replacement, b"external").unwrap();

        let replaced = stage_pdf_replacement(&output, |stage| {
            fs::write(stage, b"staged")?;
            fs::rename(&replacement, &output)?;
            Ok(())
        });
        assert!(replaced
            .unwrap_err()
            .to_string()
            .contains("Destination changed"));
        assert_eq!(fs::read(&output).unwrap(), b"external");

        let edited = stage_pdf_replacement(&output, |stage| {
            fs::write(stage, b"staged")?;
            fs::write(&output, b"external edit")?;
            Ok(())
        });
        assert!(edited
            .unwrap_err()
            .to_string()
            .contains("Destination changed"));
        assert_eq!(fs::read(&output).unwrap(), b"external edit");

        let modified = fs::metadata(&output).unwrap().modified().unwrap();
        let same_size = stage_pdf_replacement(&output, |stage| {
            fs::write(stage, b"staged")?;
            fs::write(&output, b"external data")?;
            fs::File::options()
                .write(true)
                .open(&output)?
                .set_modified(modified)?;
            Ok(())
        });
        assert!(same_size
            .unwrap_err()
            .to_string()
            .contains("Destination changed"));
        assert_eq!(fs::read(&output).unwrap(), b"external data");

        let changed_during_final_check = super::PendingOutput::capture(&output)
            .unwrap()
            .stage(|stage| fs::write(stage, b"staged").map_err(Into::into))
            .unwrap()
            .install(|| {
                fs::write(&output, b"external edit")?;
                fs::File::options()
                    .write(true)
                    .open(&output)?
                    .set_modified(modified)?;
                Ok(())
            });
        assert!(changed_during_final_check
            .unwrap_err()
            .to_string()
            .contains("Destination changed"));
        assert_eq!(fs::read(&output).unwrap(), b"external edit");

        stage_pdf_replacement(&output, |stage| {
            fs::write(stage, b"staged")?;
            Ok(())
        })
        .unwrap();
        assert_eq!(fs::read(&output).unwrap(), b"staged");
        assert_eq!(fs::read_dir(&directory).unwrap().count(), 1);
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn rollback_keeps_a_changed_destination_and_preserves_the_original_backup() {
        let directory =
            std::env::temp_dir().join(format!("900pdf-rollback-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&directory).unwrap();
        let output = directory.join("document.pdf");
        fs::write(&output, b"original").unwrap();
        let mut backup = SaveBackup::new(&output).unwrap();
        let staged = SaveStagingFile::new(&output).unwrap();
        fs::write(&staged.path, b"installed").unwrap();
        let installed_id = document_id_from_file(&staged.path).unwrap();
        let destination = ExistingDestination::capture(&output).unwrap();
        install_staged_file(
            &staged.path,
            &output,
            destination,
            Some(&mut backup),
            || Ok(()),
        )
        .unwrap();
        let external = SaveStagingFile::new(&output).unwrap();
        fs::write(&external.path, b"external edit").unwrap();
        fs::rename(&external.path, &output).unwrap();

        assert!(backup.restore(&output, installed_id).is_err());
        assert_eq!(fs::read(&output).unwrap(), b"external edit");
        let recovery_path = backup.path.clone();
        drop(backup);
        assert_eq!(fs::read(recovery_path).unwrap(), b"original");
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn replacement_backs_up_original_when_hard_links_are_unavailable() {
        let directory =
            std::env::temp_dir().join(format!("900pdf-no-hard-links-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&directory).unwrap();
        let output = directory.join("document.pdf");
        fs::write(&output, b"original").unwrap();
        #[cfg(target_os = "windows")]
        let original_modified = fs::metadata(&output).unwrap().modified().unwrap();
        let mut backup = SaveBackup::new_with_link(&output, |_, _| {
            Err(std::io::Error::from_raw_os_error(1)) // ERROR_INVALID_FUNCTION
        })
        .unwrap();
        #[cfg(target_os = "windows")]
        let backup_directory = {
            assert!(!backup.path.exists());
            backup.directory.clone().unwrap()
        };
        #[cfg(not(target_os = "windows"))]
        assert_eq!(fs::read(&backup.path).unwrap(), b"original");
        let staged = SaveStagingFile::new(&output).unwrap();
        fs::write(&staged.path, b"replacement").unwrap();
        let staged_id = document_id_from_file(&staged.path).unwrap();

        let destination = ExistingDestination::capture(&output).unwrap();
        install_staged_file(
            &staged.path,
            &output,
            destination,
            Some(&mut backup),
            || Ok(()),
        )
        .unwrap();
        assert_eq!(fs::read(&output).unwrap(), b"replacement");
        assert_eq!(fs::read(&backup.path).unwrap(), b"original");
        #[cfg(target_os = "windows")]
        assert_eq!(
            fs::metadata(&backup.path).unwrap().modified().unwrap(),
            original_modified
        );
        backup.restore(&output, staged_id).unwrap();
        assert_eq!(fs::read(&output).unwrap(), b"original");
        drop(backup);
        #[cfg(target_os = "windows")]
        assert!(!backup_directory.exists());
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn deleted_embedded_annotation_still_occupies_document_identity() {
        let dir = std::env::temp_dir().join(format!("900pdf-identity-{}", uuid::Uuid::new_v4()));
        let db = crate::storage::Database::new(&dir).unwrap();
        crate::storage::annotations::replace_embedded_annotation_ids(&db.conn, "first", ["note"])
            .unwrap();
        assert!(super::has_local_document_data(&db.conn, "first").unwrap());
        assert!(!super::has_local_document_data(&db.conn, "other").unwrap());
        drop(db);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn linux_save_metadata_preserves_user_attribute_and_posix_acl() {
        use super::preserve_destination_metadata;
        use std::ffi::CString;
        use std::os::raw::{c_char, c_void};
        use std::os::unix::ffi::OsStrExt;
        use std::os::unix::fs::PermissionsExt;
        extern "C" {
            fn setxattr(
                path: *const c_char,
                name: *const c_char,
                value: *const c_void,
                size: usize,
                flags: i32,
            ) -> i32;
            fn getxattr(
                path: *const c_char,
                name: *const c_char,
                value: *mut c_void,
                size: usize,
            ) -> isize;
        }
        let dir = std::env::temp_dir().join(format!("900pdf-metadata-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let source = dir.join("source.pdf");
        let staged = dir.join("staged.pdf");
        std::fs::write(&source, b"original").unwrap();
        std::fs::write(&staged, b"replacement").unwrap();
        std::fs::set_permissions(&source, std::fs::Permissions::from_mode(0o640)).unwrap();
        let path = CString::new(source.as_os_str().as_bytes()).unwrap();
        let user_name = CString::new("user.900pdf-test").unwrap();
        let user_value = b"preserve me";
        assert_eq!(
            unsafe {
                setxattr(
                    path.as_ptr(),
                    user_name.as_ptr(),
                    user_value.as_ptr().cast(),
                    user_value.len(),
                    0,
                )
            },
            0
        );
        // Linux POSIX ACL v2: owner, named user, owning group, mask, other.
        let mut acl = 2_u32.to_le_bytes().to_vec();
        for (tag, mode, id) in [
            (1_u16, 6_u16, u32::MAX),
            (2, 4, 12345),
            (4, 4, u32::MAX),
            (16, 4, u32::MAX),
            (32, 0, u32::MAX),
        ] {
            acl.extend(tag.to_le_bytes());
            acl.extend(mode.to_le_bytes());
            acl.extend(id.to_le_bytes());
        }
        let acl_name = CString::new("system.posix_acl_access").unwrap();
        assert_eq!(
            unsafe {
                setxattr(
                    path.as_ptr(),
                    acl_name.as_ptr(),
                    acl.as_ptr().cast(),
                    acl.len(),
                    0,
                )
            },
            0
        );
        let permissions = std::fs::metadata(&source).unwrap().permissions();
        preserve_destination_metadata(&source, &staged, permissions)
            .expect("ACL and xattrs should be preserved");
        let staged_path = CString::new(staged.as_os_str().as_bytes()).unwrap();
        for (name, expected) in [
            (user_name, user_value.as_slice()),
            (acl_name, acl.as_slice()),
        ] {
            let mut actual = vec![0_u8; expected.len()];
            let len = unsafe {
                getxattr(
                    staged_path.as_ptr(),
                    name.as_ptr(),
                    actual.as_mut_ptr().cast(),
                    actual.len(),
                )
            };
            assert_eq!(len, expected.len() as isize);
            assert_eq!(actual, expected);
        }
        assert_eq!(std::fs::read(&staged).unwrap(), b"replacement");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn parse_doc_id_accepts_valid_uuid() {
        let id = "550e8400-e29b-41d4-a716-446655440000";
        let parsed = parse_doc_id(id).expect("valid UUID should parse");
        assert_eq!(parsed.to_string(), id);
    }

    #[test]
    fn parse_doc_id_rejects_invalid_uuid() {
        let err = parse_doc_id("not-a-uuid").expect_err("invalid UUID should fail");
        match err {
            AppError::InvalidInput(message) => {
                assert!(message.contains("not-a-uuid"));
                assert!(message.contains("valid document ID"));
            }
            other => panic!("unexpected error variant: {other:?}"),
        }
    }
}
