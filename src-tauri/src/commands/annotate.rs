//! Tauri commands for annotation CRUD (Create, Read, Update, Delete).
//!
//! Annotations are user-created marks on PDF pages: highlights, underlines,
//! shapes, freehand drawings, and text notes.  They are stored in the local
//! SQLite database and overlaid on the rendered page canvas by the frontend.
//!
//! # Data Flow
//!
//! ```text
//!  Frontend canvas
//!      │  (user draws / taps)
//!      ▼
//!  create_annotation(doc_id, AnnotationInput)
//!      │
//!      ▼
//!  storage::annotations::create_annotation(db, doc_id, input)
//!      │
//!      ▼
//!  SQLite INSERT ──► frontend receives Annotation { id, … }
//! ```
//!
//! The frontend stores the returned `id` so it can later call
//! `update_annotation` or `delete_annotation` without a round-trip to the
//! database.
//!
//! # Export / Import
//!
//! [`export_annotations`] produces a self-contained JSON array that can be
//! saved alongside the PDF or sent to another device.  [`import_annotations`]
//! re-creates the annotations from that JSON, assigning fresh UUIDs to avoid
//! collisions with locally-created annotations.

use serde_json;
use std::fs;

use crate::commands::file::{get_open_document, get_open_document_content_id, PendingOutput};
use crate::commands::output_safety::guard_outputs;
use crate::commands::path_validation::{validate_json_output_path, validate_json_source_path};
use crate::storage::annotations::{
    self, Annotation, AnnotationInput, AnnotationReply, AnnotationReplyInput, AnnotationStatus,
    AnnotationType, AnnotationUpdate,
};
use crate::storage::db::Database;
use crate::utils::error::{AppError, AppResult};
use crate::AppState;

const REVIEW_PACKAGE_FORMAT: &str = "900pdf.review-package";
const REVIEW_PACKAGE_VERSION: u32 = 1;

#[derive(Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReviewPackage {
    pub format: String,
    pub version: u32,
    pub exported_at: String,
    pub annotations: Vec<Annotation>,
    pub unsupported_formats: Vec<String>,
}

// ─────────────────────────────────────────────────────────────────────────────
// Commands
// ─────────────────────────────────────────────────────────────────────────────

/// Creates a new annotation on a PDF page and persists it to the database.
///
/// # Parameters
///
/// - `state`      — Shared application state (injected by Tauri).
/// - `doc_id`     — UUID string identifying the open document this annotation
///                   belongs to.
/// - `annotation` — The annotation fields provided by the user interface.
///
/// # Returns
///
/// The newly created [`Annotation`] including its assigned `id`, `created_at`,
/// and `updated_at` timestamps.
///
/// # Errors
///
/// - [`AppError::InvalidInput`] — The `doc_id` is not a valid UUID.
/// - [`AppError::Database`]     — The INSERT failed.
#[tauri::command]
pub fn create_annotation(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    annotation: AnnotationInput,
) -> AppResult<Annotation> {
    let _ = get_open_document(&state, &doc_id)?;

    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Database("Database mutex was poisoned".to_string()))?;
    let content_id = get_open_document_content_id(&state, &doc_id)?;
    let mut created = annotations::create_annotation(&db, &content_id, annotation)?;
    created.doc_id = doc_id;

    log::debug!(
        "create_annotation: id={} doc={} page={}",
        created.id,
        created.doc_id,
        created.page_index
    );

    Ok(created)
}

/// Creates annotations for the open document in a single transaction.
#[tauri::command]
pub fn create_annotations(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    annotations: Vec<AnnotationInput>,
) -> AppResult<Vec<Annotation>> {
    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Database("Database mutex was poisoned".to_string()))?;
    let content_id = get_open_document_content_id(&state, &doc_id)?;
    let transaction = db.conn.unchecked_transaction()?;
    let mut created = Vec::with_capacity(annotations.len());
    for input in annotations {
        let mut annotation = annotations::create_annotation(&db, &content_id, input)?;
        annotation.doc_id.clone_from(&doc_id);
        created.push(annotation);
    }
    transaction.commit()?;
    Ok(created)
}

/// Updates the mutable fields of an existing annotation.
///
/// Only the fields present in [`AnnotationUpdate`] are changed.  Fields set to
/// `None` in `updates` are left unchanged.
///
/// # Parameters
///
/// - `state`         — Shared application state.
/// - `annotation_id` — The UUID string of the annotation to update.
/// - `updates`       — The fields to change.
///
/// # Returns
///
/// The updated [`Annotation`] with a refreshed `updated_at` timestamp.
///
/// # Errors
///
/// - [`AppError::NotFound`] — No annotation with the given `annotation_id` exists.
/// - [`AppError::Database`] — The UPDATE failed.
#[tauri::command]
pub fn update_annotation(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    annotation_id: String,
    updates: AnnotationUpdate,
) -> AppResult<Annotation> {
    let _ = get_open_document(&state, &doc_id)?;

    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Database("Database mutex was poisoned".to_string()))?;
    let content_id = get_open_document_content_id(&state, &doc_id)?;

    // Fetch the existing record first so we can apply the partial update.
    let mut existing = get_annotation_by_id(&db, &annotation_id)?;
    require_annotation_document_scope(&existing, &content_id, &annotation_id)?;

    // Apply only the provided fields.
    if let Some(status) = updates.status {
        existing.status = status;
    }
    if let Some(color) = updates.color {
        existing.color = color;
    }
    if let Some(content) = updates.content {
        existing.content = content;
    }
    if let Some(stroke) = updates.stroke {
        existing.stroke = Some(stroke);
    }
    if let Some(bounds) = updates.bounds {
        existing.bounds = bounds;
    }

    // Persist the updated record.
    annotations::update_annotation(&db, &existing)?;

    // Re-fetch to get the server-side `updated_at` timestamp.
    let mut refreshed = get_annotation_by_id(&db, &annotation_id)?;
    refreshed.doc_id = doc_id;

    log::debug!("update_annotation: id={}", annotation_id);

    Ok(refreshed)
}

/// Deletes an annotation permanently from the database.
///
/// This operation is irreversible.
///
/// # Parameters
///
/// - `state`         — Shared application state.
/// - `annotation_id` — The UUID string of the annotation to delete.
///
/// # Errors
///
/// - [`AppError::NotFound`] — No annotation with the given ID exists.
/// - [`AppError::Database`] — The DELETE failed.
#[tauri::command]
pub fn delete_annotation(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    annotation_id: String,
) -> AppResult<()> {
    let _ = get_open_document(&state, &doc_id)?;

    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Database("Database mutex was poisoned".to_string()))?;
    let content_id = get_open_document_content_id(&state, &doc_id)?;

    delete_annotation_for_document(&db, &content_id, &annotation_id)?;

    log::debug!("delete_annotation: id={}", annotation_id);
    Ok(())
}

/// Deletes annotations for the open document in a single transaction.
#[tauri::command]
pub fn delete_annotations(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    annotation_ids: Vec<String>,
) -> AppResult<()> {
    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Database("Database mutex was poisoned".to_string()))?;
    let content_id = get_open_document_content_id(&state, &doc_id)?;
    let transaction = db.conn.unchecked_transaction()?;
    for annotation_id in annotation_ids {
        delete_annotation_for_document(&db, &content_id, &annotation_id)?;
    }
    transaction.commit()?;
    Ok(())
}

/// Returns all annotations for a document, optionally filtered to a single page.
///
/// # Parameters
///
/// - `state`      — Shared application state.
/// - `doc_id`     — UUID string identifying the document.
/// - `page_index` — If `Some(n)`, returns only annotations on page `n`.
///                   If `None`, returns annotations for all pages.
///
/// # Returns
///
/// A vector of [`Annotation`] values ordered by page number, then creation time.
///
/// # Errors
///
/// Returns [`AppError::Database`] on query failure.
#[tauri::command]
pub fn get_annotations(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    page_index: Option<u32>,
) -> AppResult<Vec<Annotation>> {
    let _ = get_open_document(&state, &doc_id)?;

    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Database("Database mutex was poisoned".to_string()))?;
    let content_id = get_open_document_content_id(&state, &doc_id)?;
    let mut result = annotations::get_annotations(&db, &content_id, page_index)?;
    for annotation in &mut result {
        annotation.doc_id.clone_from(&doc_id);
    }

    log::trace!(
        "get_annotations: doc={} page={:?} → {} results",
        doc_id,
        page_index,
        result.len()
    );

    Ok(result)
}

#[tauri::command]
pub fn get_review_comments(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    page_index: Option<u32>,
    annotation_type: Option<AnnotationType>,
    status: Option<AnnotationStatus>,
) -> AppResult<Vec<Annotation>> {
    let _ = get_open_document(&state, &doc_id)?;

    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Database("Database mutex was poisoned".to_string()))?;
    let content_id = get_open_document_content_id(&state, &doc_id)?;
    let mut result = annotations::get_annotations_filtered(
        &db,
        &content_id,
        page_index,
        annotation_type,
        status,
    )?;
    for annotation in &mut result {
        annotation.doc_id.clone_from(&doc_id);
    }
    Ok(result)
}

#[tauri::command]
pub fn add_annotation_reply(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    annotation_id: String,
    reply: AnnotationReplyInput,
) -> AppResult<Annotation> {
    let _ = get_open_document(&state, &doc_id)?;

    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Database("Database mutex was poisoned".to_string()))?;
    let content_id = get_open_document_content_id(&state, &doc_id)?;

    let existing = get_annotation_by_id(&db, &annotation_id)?;
    require_annotation_document_scope(&existing, &content_id, &annotation_id)?;
    annotations::add_annotation_reply(&db, &annotation_id, reply)?;

    let mut refreshed = get_annotation_by_id(&db, &annotation_id)?;
    refreshed.doc_id = doc_id;
    Ok(refreshed)
}

/// Exports all annotations for a document as a JSON string.
///
/// The exported JSON is an array of annotation objects that can be re-imported
/// with [`import_annotations`].  This format is stable across application
/// versions (new fields are added as optional properties).
///
/// # Parameters
///
/// - `state`  — Shared application state.
/// - `doc_id` — UUID string identifying the document.
///
/// # Returns
///
/// A pretty-printed JSON string.
///
/// # Errors
///
/// Returns [`AppError::Database`] or [`AppError::InvalidInput`] on failure.
#[tauri::command]
pub fn export_annotations(state: tauri::State<'_, AppState>, doc_id: String) -> AppResult<String> {
    export_annotations_json(&state, &doc_id)
}

/// Exports all annotations for a document to a JSON file.
///
/// This is the file-backed companion to [`export_annotations`]. It keeps the
/// JSON format identical while letting the frontend write to an explicit path
/// selected by the user.
///
/// # Parameters
///
/// - `state`       — Shared application state.
/// - `doc_id`      — UUID string identifying the document.
/// - `output_path` — Destination `.json` path selected by the user.
///
/// # Returns
///
/// The path that was written.
///
/// # Errors
///
/// Returns [`AppError::Database`], [`AppError::InvalidInput`], or
/// [`AppError::FileSystem`] on failure.
#[tauri::command]
pub fn export_annotations_to_file(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    output_path: String,
) -> AppResult<String> {
    let output = validate_json_output_path(&output_path)?;
    let guard = guard_outputs(Some(&state), &[output], &[])?;
    let pending = PendingOutput::capture(guard.output(0))?;
    let json = export_annotations_json(&state, &doc_id)?;
    pending.write(|path| Ok(fs::write(path, &json)?))?;

    log::info!(
        "export_annotations_to_file: doc={} path={} ({} bytes)",
        doc_id,
        output_path,
        json.len()
    );

    Ok(output_path)
}

fn export_annotations_json(state: &tauri::State<'_, AppState>, doc_id: &str) -> AppResult<String> {
    let _ = get_open_document(state, doc_id)?;

    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Database("Database mutex was poisoned".to_string()))?;
    let content_id = get_open_document_content_id(state, doc_id)?;
    let json = annotations::get_annotations_for_export(&db, &content_id)?;

    log::info!("export_annotations: doc={} ({} bytes)", doc_id, json.len());

    Ok(json)
}

/// Imports annotations from a JSON string into the database for the given document.
///
/// Each annotation in the JSON array is imported with a **fresh UUID** so that
/// imported annotations do not collide with locally-created ones.  The
/// `doc_id` in the JSON is replaced with the supplied `doc_id` argument.
///
/// # Parameters
///
/// - `state`  — Shared application state.
/// - `doc_id` — UUID string of the target document.
/// - `json`   — A JSON array string produced by [`export_annotations`].
///
/// # Returns
///
/// The list of newly created [`Annotation`] values with their assigned IDs.
///
/// # Errors
///
/// - [`AppError::InvalidInput`] — `json` is not a valid annotations array.
/// - [`AppError::Database`]     — A database INSERT failed.
#[tauri::command]
pub fn import_annotations(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    json: String,
) -> AppResult<Vec<Annotation>> {
    import_annotations_json(&state, &doc_id, &json)
}

/// Imports annotations from a JSON file into the database for the given document.
///
/// The file must contain the same JSON array produced by
/// [`export_annotations_to_file`] or [`export_annotations`].
///
/// # Parameters
///
/// - `state`      — Shared application state.
/// - `doc_id`     — UUID string of the target document.
/// - `input_path` — Source `.json` path selected by the user.
///
/// # Returns
///
/// The list of newly created [`Annotation`] values with their assigned IDs.
///
/// # Errors
///
/// Returns [`AppError::FileSystem`], [`AppError::InvalidInput`], or
/// [`AppError::Database`] on failure.
#[tauri::command]
pub fn import_annotations_from_file(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    input_path: String,
) -> AppResult<Vec<Annotation>> {
    let input_file = validate_json_source_path(&input_path)?;
    let json = fs::read_to_string(input_file).map_err(|e| {
        AppError::FileSystem(format!(
            "Failed to read annotation import '{}': {}",
            input_path, e
        ))
    })?;

    let created = import_annotations_json(&state, &doc_id, &json)?;

    log::info!(
        "import_annotations_from_file: doc={} path={} imported {} annotations",
        doc_id,
        input_path,
        created.len()
    );

    Ok(created)
}

#[tauri::command]
pub fn export_review_package(
    state: tauri::State<'_, AppState>,
    doc_id: String,
) -> AppResult<String> {
    let package = build_review_package(&state, &doc_id)?;
    Ok(serde_json::to_string_pretty(&package)?)
}

#[tauri::command]
pub fn export_review_package_to_file(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    output_path: String,
) -> AppResult<String> {
    let output = validate_json_output_path(&output_path)?;
    let guard = guard_outputs(Some(&state), &[output], &[])?;
    let pending = PendingOutput::capture(guard.output(0))?;
    let json = export_review_package(state, doc_id)?;
    pending.write(|path| Ok(fs::write(path, &json)?))?;

    Ok(output_path)
}

/// Export all local annotations and their replies as a spreadsheet summary.
/// Keep this separate from the JSON formats used to restore annotations.
#[tauri::command]
pub fn export_annotation_summary_csv(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    output_path: String,
) -> AppResult<String> {
    let output = std::path::PathBuf::from(&output_path);
    let guard = guard_outputs(Some(&state), std::slice::from_ref(&output), &[])?;
    let target = guard.output(0);
    for path in [output.as_path(), target] {
        if !path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("csv"))
        {
            return Err(AppError::InvalidInput(
                "Choose a .csv file for the annotation summary".into(),
            ));
        }
    }
    crate::commands::policy::enforce_resolved_path_allowed(
        &state.app_data_dir,
        target,
        "annotation summary export",
    )?;
    let pending = PendingOutput::capture(target)?;
    let annotations = build_review_package(&state, &doc_id)?.annotations;
    pending.write(|path| {
        let writer = std::io::BufWriter::new(fs::File::create(path)?);
        write_annotation_summary(writer, &annotations)?;
        Ok(())
    })?;
    Ok(output_path)
}

fn summary_cell(value: &str) -> String {
    // CSV quoting alone does not stop spreadsheets evaluating formulas.
    let first =
        value.trim_start_matches(|c: char| c.is_whitespace() || c.is_control() || c == '\u{feff}');
    let prefix = if first.starts_with(['=', '+', '-', '@', '＝', '＋', '－', '＠'])
        || value.starts_with(['\t', '\n', '\r'])
    {
        "'"
    } else {
        ""
    };
    format!("\"{prefix}{}\"", value.replace('"', "\"\""))
}

fn write_annotation_summary(
    mut writer: impl std::io::Write,
    annotations: &[Annotation],
) -> std::io::Result<()> {
    writer.write_all(b"page,thread,type,status,entry,author,comment,created_at\r\n")?;
    for (index, annotation) in annotations.iter().enumerate() {
        // Link rows by their position in this report, never by database IDs.
        let thread = format!(
            "{},{},{},{}",
            u64::from(annotation.page_index) + 1,
            index + 1,
            annotation.annotation_type.as_str(),
            annotation.status.as_str()
        );
        write!(
            writer,
            "{thread},annotation,,{},{}\r\n",
            summary_cell(annotation.content.as_deref().unwrap_or_default()),
            summary_cell(&annotation.created_at)
        )?;
        for reply in &annotation.replies {
            write!(
                writer,
                "{thread},reply,{},{},{}\r\n",
                summary_cell(&reply.author),
                summary_cell(&reply.content),
                summary_cell(&reply.created_at)
            )?;
        }
    }
    writer.flush()
}

#[tauri::command]
pub fn import_review_package(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    json: String,
) -> AppResult<Vec<Annotation>> {
    import_review_package_json(&state, &doc_id, &json)
}

#[tauri::command]
pub fn import_review_package_from_file(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    input_path: String,
) -> AppResult<Vec<Annotation>> {
    let input_file = validate_json_source_path(&input_path)?;
    let json = fs::read_to_string(input_file).map_err(|e| {
        AppError::FileSystem(format!(
            "Failed to read review package '{}': {}",
            input_path, e
        ))
    })?;

    import_review_package_json(&state, &doc_id, &json)
}

fn import_annotations_json(
    state: &tauri::State<'_, AppState>,
    doc_id: &str,
    json: &str,
) -> AppResult<Vec<Annotation>> {
    let _ = get_open_document(state, doc_id)?;

    // Parse the imported JSON into a Vec of annotations.
    let imported: Vec<Annotation> = serde_json::from_str(json)
        .map_err(|e| AppError::InvalidInput(format!("Invalid annotations JSON: {}", e)))?;

    // Validate colors up-front so a single bad annotation rejects the whole
    // import before any row is persisted.
    for ann in &imported {
        annotations::validate_color(&ann.color)?;
        annotations::validate_stroke(&ann.stroke, &ann.bounds)?;
    }

    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Database("Database mutex was poisoned".to_string()))?;
    let content_id = get_open_document_content_id(state, doc_id)?;

    let now = chrono::Utc::now().to_rfc3339();
    let mut created: Vec<Annotation> = Vec::with_capacity(imported.len());

    // Restoring an annotation and its replies must succeed or fail together.
    let transaction = db.conn.unchecked_transaction()?;
    for mut ann in imported {
        // Assign a fresh UUID and update the doc_id and timestamps.
        let original_id = ann.id.clone();
        ann.id = uuid::Uuid::new_v4().to_string();
        ann.doc_id.clone_from(&content_id);
        ann.created_at = now.clone();
        ann.updated_at = now.clone();
        ann.replies = remap_imported_replies(original_id, ann.id.clone(), ann.replies);

        annotations::save_annotation(&db, &ann)?;
        ann.doc_id = doc_id.to_string();
        created.push(ann);
    }
    transaction.commit()?;

    log::info!(
        "import_annotations: doc={} imported {} annotations",
        doc_id,
        created.len()
    );

    Ok(created)
}

fn build_review_package(
    state: &tauri::State<'_, AppState>,
    doc_id: &str,
) -> AppResult<ReviewPackage> {
    let _ = get_open_document(state, doc_id)?;

    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Database("Database mutex was poisoned".to_string()))?;
    let content_id = get_open_document_content_id(state, doc_id)?;

    Ok(ReviewPackage {
        format: REVIEW_PACKAGE_FORMAT.to_string(),
        version: REVIEW_PACKAGE_VERSION,
        exported_at: chrono::Utc::now().to_rfc3339(),
        annotations: annotations::get_annotations(&db, &content_id, None)?,
        unsupported_formats: vec![
            "XFDF".to_string(),
            "FDF".to_string(),
            "PDF embedded comment round-trip".to_string(),
        ],
    })
}

fn import_review_package_json(
    state: &tauri::State<'_, AppState>,
    doc_id: &str,
    json: &str,
) -> AppResult<Vec<Annotation>> {
    let package: ReviewPackage = serde_json::from_str(json)
        .map_err(|e| AppError::InvalidInput(format!("Invalid review package JSON: {}", e)))?;

    if package.format != REVIEW_PACKAGE_FORMAT || package.version != REVIEW_PACKAGE_VERSION {
        return Err(AppError::InvalidInput(format!(
            "Unsupported review package format '{}' version {}",
            package.format, package.version
        )));
    }

    let annotations_json = serde_json::to_string(&package.annotations)?;
    import_annotations_json(state, doc_id, &annotations_json)
}

fn remap_imported_replies(
    _original_annotation_id: String,
    new_annotation_id: String,
    replies: Vec<AnnotationReply>,
) -> Vec<AnnotationReply> {
    let now = chrono::Utc::now().to_rfc3339();
    replies
        .into_iter()
        .map(|mut reply| {
            reply.id = uuid::Uuid::new_v4().to_string();
            reply.annotation_id = new_annotation_id.clone();
            if reply.created_at.trim().is_empty() {
                reply.created_at = now.clone();
            }
            reply
        })
        .collect()
}

// ─────────────────────────────────────────────────────────────────────────────
// Private helpers
// ─────────────────────────────────────────────────────────────────────────────

/// Fetches a single annotation by its ID.
///
/// Returns [`AppError::NotFound`] if the annotation does not exist.
fn get_annotation_by_id(db: &Database, annotation_id: &str) -> AppResult<Annotation> {
    use rusqlite::params;

    // We need to fetch a single row; re-use the existing get_annotations helper
    // is not practical here because it filters by doc_id+page, not by ID.
    // Use a targeted query instead.
    let mut stmt = db.conn.prepare(
        r#"
        SELECT id, doc_id, page_index, annotation_type, status, color, content,
               bounds_x, bounds_y, bounds_width, bounds_height,
               created_at, updated_at, stroke
        FROM annotations
        WHERE id = ?1
        "#,
    )?;

    let annotation = stmt
        .query_row(params![annotation_id], |row| {
            let type_str: String = row.get(3)?;
            let annotation_type = crate::storage::annotations::AnnotationType::parse(&type_str)
                .unwrap_or(crate::storage::annotations::AnnotationType::Highlight);
            let status_str: String = row.get(4)?;
            let status = crate::storage::annotations::AnnotationStatus::parse(&status_str)
                .unwrap_or_default();
            Ok(Annotation {
                id: row.get(0)?,
                doc_id: row.get(1)?,
                page_index: row.get::<_, u32>(2)?,
                annotation_type,
                status,
                color: row.get(5)?,
                content: row.get(6)?,
                bounds: crate::storage::annotations::AnnotationBounds {
                    x: row.get(7)?,
                    y: row.get(8)?,
                    width: row.get(9)?,
                    height: row.get(10)?,
                },
                stroke: row
                    .get::<_, Option<String>>(13)?
                    .map(|s| {
                        serde_json::from_str(&s).map_err(|e| {
                            rusqlite::Error::FromSqlConversionFailure(
                                13,
                                rusqlite::types::Type::Text,
                                Box::new(e),
                            )
                        })
                    })
                    .transpose()?,
                replies: Vec::new(),
                created_at: row.get(11)?,
                updated_at: row.get(12)?,
            })
        })
        .map_err(|_| {
            AppError::NotFound(format!("Annotation '{}' does not exist", annotation_id))
        })?;

    let mut annotation = annotation;
    annotation.replies = annotations::get_annotations_filtered(
        db,
        &annotation.doc_id,
        Some(annotation.page_index),
        Some(annotation.annotation_type.clone()),
        Some(annotation.status.clone()),
    )?
    .into_iter()
    .find(|candidate| candidate.id == annotation.id)
    .map(|candidate| candidate.replies)
    .unwrap_or_default();

    Ok(annotation)
}

fn require_annotation_document_scope(
    annotation: &Annotation,
    doc_id: &str,
    annotation_id: &str,
) -> AppResult<()> {
    if annotation.doc_id != doc_id {
        return Err(AppError::NotFound(format!(
            "Annotation '{}' does not belong to document '{}'",
            annotation_id, doc_id
        )));
    }

    Ok(())
}

fn delete_annotation_for_document(
    db: &Database,
    content_id: &str,
    annotation_id: &str,
) -> AppResult<()> {
    let existing = get_annotation_by_id(db, annotation_id)?;
    require_annotation_document_scope(&existing, content_id, annotation_id)?;
    annotations::delete_annotation(db, annotation_id)
}

#[cfg(test)]
mod tests {
    use super::require_annotation_document_scope;
    use crate::storage::annotations::{
        Annotation, AnnotationBounds, AnnotationStatus, AnnotationType,
    };
    use crate::utils::error::AppError;

    fn annotation_for_doc(doc_id: &str) -> Annotation {
        Annotation {
            stroke: None,
            id: "annotation-1".to_string(),
            doc_id: doc_id.to_string(),
            page_index: 0,
            annotation_type: AnnotationType::Highlight,
            status: AnnotationStatus::Open,
            color: "#FFFF00".to_string(),
            content: Some("note".to_string()),
            bounds: AnnotationBounds {
                x: 1.0,
                y: 2.0,
                width: 3.0,
                height: 4.0,
            },
            replies: Vec::new(),
            created_at: "2026-05-11T00:00:00Z".to_string(),
            updated_at: "2026-05-11T00:00:00Z".to_string(),
        }
    }

    #[test]
    fn annotation_summary_keeps_threads_and_escapes_spreadsheet_text() {
        let mut note = annotation_for_doc("private-doc-id");
        note.page_index = 2;
        note.annotation_type = AnnotationType::TextNote;
        note.content = Some("Åsa, \"東京\"\r\nمرحبا".into());
        note.replies.push(super::AnnotationReply {
            id: "private-reply-id".into(),
            annotation_id: note.id.clone(),
            author: "@Reviewer".into(),
            content: "  =1+1".into(),
            created_at: "2026-05-12T00:00:00Z".into(),
        });
        let mut highlight = annotation_for_doc("private-doc-id");
        highlight.page_index = 3;
        highlight.content = None;
        highlight.status = AnnotationStatus::Resolved;
        let mut csv = Vec::new();
        super::write_annotation_summary(&mut csv, &[note, highlight]).unwrap();
        assert_eq!(String::from_utf8(csv).unwrap(), concat!(
            "page,thread,type,status,entry,author,comment,created_at\r\n",
            "3,1,TextNote,open,annotation,,\"Åsa, \"\"東京\"\"\r\nمرحبا\",\"2026-05-11T00:00:00Z\"\r\n",
            "3,1,TextNote,open,reply,\"'@Reviewer\",\"'  =1+1\",\"2026-05-12T00:00:00Z\"\r\n",
            "4,2,Highlight,resolved,annotation,,\"\",\"2026-05-11T00:00:00Z\"\r\n",
        ));
        for cell in ["+1", "-1", "\u{feff}＝1", "\tvalue", "\rcomment", "\n@name"] {
            assert!(super::summary_cell(cell).starts_with("\"'"));
        }
    }

    #[test]
    fn require_annotation_document_scope_accepts_matching_document() {
        let annotation = annotation_for_doc("doc-1");

        assert!(require_annotation_document_scope(&annotation, "doc-1", &annotation.id).is_ok());
    }

    #[test]
    fn require_annotation_document_scope_rejects_cross_document_annotation() {
        let annotation = annotation_for_doc("doc-1");
        let err = require_annotation_document_scope(&annotation, "doc-2", &annotation.id)
            .expect_err("cross-document annotation should not be visible");

        match err {
            AppError::NotFound(message) => {
                assert!(message.contains("annotation-1"));
                assert!(message.contains("doc-2"));
            }
            other => panic!("unexpected error variant: {other:?}"),
        }
    }
}
