//! Annotation persistence in the SQLite database.
//!
//! This module maps between the [`Annotation`] domain type used throughout the
//! application and the `annotations` table in the SQLite schema defined in
//! [`super::db`].
//!
//! # Data Model
//!
//! Each annotation belongs to a specific document (`doc_id`) and page
//! (`page_index`).  The `doc_id` is the content-hash (SHA-256) document
//! identity assigned when a document is opened (see
//! [`crate::pdf_engine::renderer::document_id_from_file`]).  Because the id is
//! derived from the file bytes, any edit that rewrites the file produces a new
//! `doc_id`; in-place page-edit commands migrate annotations to the new id via
//! [`crate::storage::migrate_doc_identity`] so they survive edits.
//!
//! # Serialization
//!
//! The bounding box (x, y, width, height) is stored as four separate `REAL`
//! columns for efficient `WHERE` filtering. The `annotation_type` and `color`
//! are stored as text. All timestamps are ISO 8601 strings (UTC).
//!
//! # JSON Export
//!
//! [`get_annotations_for_export`] serializes the full annotation set for a
//! document to a compact JSON string, suitable for sharing or backup.

use std::collections::HashSet;
use std::sync::OnceLock;

use chrono::Utc;
use regex::Regex;
use rusqlite::{params, Connection};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::storage::db::Database;
use crate::utils::error::{AppError, AppResult};

// ─────────────────────────────────────────────────────────────────────────────
// Data types
// ─────────────────────────────────────────────────────────────────────────────

/// Categorizes the visual style and semantic purpose of an annotation.
///
/// Each variant corresponds to a rendering mode on the frontend canvas.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub enum AnnotationType {
    /// Yellow (or custom-color) text highlight.
    Highlight,
    /// Underline drawn beneath the selected text.
    Underline,
    /// Strikethrough line drawn through the selected text.
    Strikethrough,
    /// Free-form ink drawing (polyline).
    FreehandDraw,
    /// A sticky-note style text comment anchored to a position on the page.
    TextNote,
    /// Rectangular shape annotation.
    Rectangle,
    /// Elliptical/circular shape annotation.
    Circle,
    /// Arrow annotation pointing toward a location of interest.
    Arrow,
    /// A rubber-stamp mark (e.g., "APPROVED", "DRAFT", custom image).
    Stamp,
    /// A redaction mark that can be burned into an irreversible exported copy.
    Redaction,
}

impl AnnotationType {
    /// Converts the variant to its canonical string representation for database storage.
    pub fn as_str(&self) -> &'static str {
        match self {
            AnnotationType::Highlight => "Highlight",
            AnnotationType::Underline => "Underline",
            AnnotationType::Strikethrough => "Strikethrough",
            AnnotationType::FreehandDraw => "FreehandDraw",
            AnnotationType::TextNote => "TextNote",
            AnnotationType::Rectangle => "Rectangle",
            AnnotationType::Circle => "Circle",
            AnnotationType::Arrow => "Arrow",
            AnnotationType::Stamp => "Stamp",
            AnnotationType::Redaction => "Redaction",
        }
    }

    /// Parses a string returned from the database back into an `AnnotationType`.
    ///
    /// Returns `None` if the string does not match any known variant.
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "Highlight" => Some(Self::Highlight),
            "Underline" => Some(Self::Underline),
            "Strikethrough" => Some(Self::Strikethrough),
            "FreehandDraw" => Some(Self::FreehandDraw),
            "TextNote" => Some(Self::TextNote),
            "Rectangle" => Some(Self::Rectangle),
            "Circle" => Some(Self::Circle),
            "Arrow" => Some(Self::Arrow),
            "Stamp" => Some(Self::Stamp),
            "Redaction" => Some(Self::Redaction),
            _ => None,
        }
    }
}

/// Review status for an annotation or comment thread.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AnnotationStatus {
    #[default]
    Open,
    Resolved,
    Accepted,
    Rejected,
}

impl AnnotationStatus {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Resolved => "resolved",
            Self::Accepted => "accepted",
            Self::Rejected => "rejected",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "open" | "Open" => Some(Self::Open),
            "resolved" | "Resolved" => Some(Self::Resolved),
            "accepted" | "Accepted" => Some(Self::Accepted),
            "rejected" | "Rejected" => Some(Self::Rejected),
            _ => None,
        }
    }
}

/// Bounding box for an annotation in PDF-space coordinates.
///
/// The coordinate system matches the PDF specification (origin at bottom-left,
/// y increases upward).
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnotationBounds {
    /// X coordinate of the left edge in PDF points.
    pub x: f32,
    /// Y coordinate of the bottom edge in PDF points.
    pub y: f32,
    /// Width in PDF points.
    pub width: f32,
    /// Height in PDF points.
    pub height: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnotationReply {
    pub id: String,
    #[serde(alias = "annotation_id")]
    pub annotation_id: String,
    pub author: String,
    pub content: String,
    #[serde(alias = "created_at")]
    pub created_at: String,
}

/// A point in crop-relative PDF display coordinates.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StrokePoint {
    pub x: f32,
    pub y: f32,
}

pub fn validate_stroke(
    stroke: &Option<Vec<StrokePoint>>,
    bounds: &AnnotationBounds,
) -> AppResult<()> {
    if ![bounds.x, bounds.y, bounds.width, bounds.height]
        .iter()
        .all(|v| v.is_finite() && v.abs() <= 1_000_000.0)
        || bounds.width < 0.0
        || bounds.height < 0.0
    {
        return Err(AppError::InvalidInput("Invalid annotation bounds".into()));
    }
    if let Some(points) = stroke {
        if points.len() < 2
            || points.len() > 10_000
            || points.iter().any(|p| {
                !p.x.is_finite()
                    || !p.y.is_finite()
                    || p.x.abs() > 1_000_000.0
                    || p.y.abs() > 1_000_000.0
                    || p.x < bounds.x - 0.01
                    || p.x > bounds.x + bounds.width + 0.01
                    || p.y < bounds.y - 0.01
                    || p.y > bounds.y + bounds.height + 0.01
            })
        {
            return Err(AppError::InvalidInput("Invalid freehand stroke".into()));
        }
    }
    Ok(())
}

/// A complete annotation record as stored in the database.
///
/// This is the canonical type exchanged between the Tauri command layer and the
/// TypeScript frontend via IPC.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Annotation {
    /// Stable UUID string identifying this annotation.
    pub id: String,
    /// The `doc_id` of the document this annotation belongs to.
    #[serde(alias = "doc_id")]
    pub doc_id: String,
    /// Zero-based page index this annotation is placed on.
    #[serde(alias = "page_index")]
    pub page_index: u32,
    /// The visual/semantic category of this annotation.
    #[serde(alias = "annotation_type")]
    pub annotation_type: AnnotationType,
    /// Review workflow status.
    #[serde(default)]
    pub status: AnnotationStatus,
    /// CSS hex color string, e.g. `"#FFFF00"` for yellow.
    pub color: String,
    /// Optional text content (used for TextNote and as the stamp label).
    pub content: Option<String>,
    /// Bounding rectangle in PDF-space coordinates.
    pub bounds: AnnotationBounds,
    #[serde(default)]
    pub stroke: Option<Vec<StrokePoint>>,
    /// Threaded replies attached to this annotation.
    #[serde(default)]
    pub replies: Vec<AnnotationReply>,
    /// ISO 8601 creation timestamp (UTC).
    #[serde(alias = "created_at")]
    pub created_at: String,
    /// ISO 8601 last-updated timestamp (UTC).
    #[serde(alias = "updated_at")]
    pub updated_at: String,
}

/// Deserialized input from the frontend when creating a new annotation.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnotationInput {
    /// Zero-based page index where the annotation should be placed.
    #[serde(alias = "page_index")]
    pub page_index: u32,
    /// The annotation category.
    #[serde(alias = "annotation_type")]
    pub annotation_type: AnnotationType,
    /// Initial review status. Defaults to open.
    pub status: Option<AnnotationStatus>,
    /// CSS hex color string.  Defaults to `"#FFFF00"` if not provided.
    pub color: Option<String>,
    /// Optional text content.
    pub content: Option<String>,
    /// Bounding rectangle.
    pub bounds: AnnotationBounds,
    #[serde(default)]
    pub stroke: Option<Vec<StrokePoint>>,
}

/// Partial update for an existing annotation.  Only `Some` fields are applied.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnotationUpdate {
    /// New status, if changing.
    pub status: Option<AnnotationStatus>,
    /// New color, if changing.
    pub color: Option<String>,
    /// Omitted keeps the current text. Explicit null clears it during undo.
    #[serde(
        default,
        deserialize_with = "deserialize_content_update",
        skip_serializing_if = "Option::is_none"
    )]
    pub content: Option<Option<String>>,
    /// New bounding rectangle, if changing.
    pub bounds: Option<AnnotationBounds>,
    #[serde(default)]
    pub stroke: Option<Vec<StrokePoint>>,
}

fn deserialize_content_update<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Option<String>>, D::Error> {
    Option::<String>::deserialize(deserializer).map(Some)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnotationReplyInput {
    pub author: Option<String>,
    pub content: String,
}

// ─────────────────────────────────────────────────────────────────────────────
// Public API
// ─────────────────────────────────────────────────────────────────────────────

/// Inserts a new annotation into the database.
///
/// # Parameters
///
/// - `db`         — A reference to the open database.
/// - `annotation` — The annotation to persist.
///
/// # Errors
///
/// Returns [`AppError::Database`] if the INSERT fails (e.g., primary-key conflict).
pub fn save_annotation(db: &Database, annotation: &Annotation) -> AppResult<()> {
    validate_color(&annotation.color)?;
    validate_stroke(&annotation.stroke, &annotation.bounds)?;
    db.conn.execute(
        r#"
        INSERT INTO annotations
            (id, doc_id, page_index, annotation_type, status, color, content,
             bounds_x, bounds_y, bounds_width, bounds_height,
             created_at, updated_at, stroke)
        VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
        "#,
        params![
            annotation.id,
            annotation.doc_id,
            annotation.page_index,
            annotation.annotation_type.as_str(),
            annotation.status.as_str(),
            annotation.color,
            annotation.content,
            annotation.bounds.x,
            annotation.bounds.y,
            annotation.bounds.width,
            annotation.bounds.height,
            annotation.created_at,
            annotation.updated_at,
            annotation
                .stroke
                .as_ref()
                .map(serde_json::to_string)
                .transpose()?,
        ],
    )?;

    for reply in &annotation.replies {
        save_annotation_reply(db, &annotation.id, reply)?;
    }

    log::debug!(
        "Saved annotation {} on page {} of doc {}",
        annotation.id,
        annotation.page_index,
        annotation.doc_id
    );

    Ok(())
}

/// Retrieves all annotations for a given document, optionally filtered by page.
///
/// # Parameters
///
/// - `db`         — A reference to the open database.
/// - `doc_id`     — The document UUID string.
/// - `page_index` — If `Some(n)`, only annotations on page `n` are returned.
///   If `None`, all pages are returned.
///
/// # Returns
///
/// A vector of [`Annotation`] values ordered by `page_index ASC, created_at ASC`.
///
/// # Errors
///
/// Returns [`AppError::Database`] on query failure.
pub fn get_annotations(
    db: &Database,
    doc_id: &str,
    page_index: Option<u32>,
) -> AppResult<Vec<Annotation>> {
    let mut annotations = match page_index {
        Some(page) => {
            let mut stmt = db.conn.prepare(
                r#"
                SELECT id, doc_id, page_index, annotation_type, status, color, content,
                       bounds_x, bounds_y, bounds_width, bounds_height,
                       created_at, updated_at, stroke
                FROM annotations
                WHERE doc_id = ?1 AND page_index = ?2
                ORDER BY created_at ASC
                "#,
            )?;
            let rows = stmt.query_map(params![doc_id, page], row_to_annotation)?;
            rows.collect::<Result<Vec<_>, _>>()?
        }
        None => {
            let mut stmt = db.conn.prepare(
                r#"
                SELECT id, doc_id, page_index, annotation_type, status, color, content,
                       bounds_x, bounds_y, bounds_width, bounds_height,
                       created_at, updated_at, stroke
                FROM annotations
                WHERE doc_id = ?1
                ORDER BY page_index ASC, created_at ASC
                "#,
            )?;
            let rows = stmt.query_map(params![doc_id], row_to_annotation)?;
            rows.collect::<Result<Vec<_>, _>>()?
        }
    };

    for annotation in &mut annotations {
        annotation.replies = get_annotation_replies(db, &annotation.id)?;
    }

    Ok(annotations)
}

/// Local IDs embedded in this exact PDF snapshot. They are retained after a
/// local annotation is deleted so reopening the snapshot cannot resurrect it.
pub(crate) fn get_embedded_annotation_ids(
    db: &Database,
    doc_id: &str,
) -> AppResult<HashSet<String>> {
    let mut statement = db
        .conn
        .prepare("SELECT annotation_id FROM embedded_annotation_ids WHERE doc_id = ?1")?;
    let ids = statement
        .query_map([doc_id], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    Ok(ids)
}

/// Replace the ownership set after saving a new in-place snapshot. The caller
/// includes this update in the same transaction as the file identity change.
pub(crate) fn replace_embedded_annotation_ids<'a>(
    connection: &Connection,
    doc_id: &str,
    annotation_ids: impl IntoIterator<Item = &'a str>,
) -> AppResult<()> {
    connection.execute(
        "DELETE FROM embedded_annotation_ids WHERE doc_id = ?1",
        [doc_id],
    )?;
    let mut statement = connection
        .prepare("INSERT INTO embedded_annotation_ids (doc_id, annotation_id) VALUES (?1, ?2)")?;
    for annotation_id in annotation_ids {
        statement.execute(params![doc_id, annotation_id])?;
    }
    Ok(())
}

pub(crate) fn transfer_embedded_annotation_ids(
    db: &Database,
    old_doc_id: &str,
    new_doc_id: &str,
    keep_source: bool,
) -> AppResult<()> {
    db.conn.execute(
        "INSERT OR IGNORE INTO embedded_annotation_ids (doc_id, annotation_id)
         SELECT ?1, annotation_id FROM embedded_annotation_ids WHERE doc_id = ?2",
        params![new_doc_id, old_doc_id],
    )?;
    if !keep_source {
        db.conn.execute(
            "DELETE FROM embedded_annotation_ids WHERE doc_id = ?1",
            [old_doc_id],
        )?;
    }
    Ok(())
}

pub fn get_annotations_filtered(
    db: &Database,
    doc_id: &str,
    page_index: Option<u32>,
    annotation_type: Option<AnnotationType>,
    status: Option<AnnotationStatus>,
) -> AppResult<Vec<Annotation>> {
    let annotations = get_annotations(db, doc_id, page_index)?;
    Ok(annotations
        .into_iter()
        .filter(|annotation| {
            annotation_type
                .as_ref()
                .map(|expected| annotation.annotation_type == *expected)
                .unwrap_or(true)
        })
        .filter(|annotation| {
            status
                .as_ref()
                .map(|expected| annotation.status == *expected)
                .unwrap_or(true)
        })
        .collect())
}

/// Updates an existing annotation's mutable fields.
///
/// The `id`, `doc_id`, `page_index`, `annotation_type`, and `created_at` fields
/// are immutable and cannot be changed through this function.
///
/// # Parameters
///
/// - `db`         — A reference to the open database.
/// - `annotation` — The annotation with updated fields.  The `id` must match
///   an existing row.
///
/// # Errors
///
/// - [`AppError::NotFound`]  — No annotation with the given `id` exists.
/// - [`AppError::Database`]  — The UPDATE failed.
pub fn update_annotation(db: &Database, annotation: &Annotation) -> AppResult<()> {
    validate_color(&annotation.color)?;
    validate_stroke(&annotation.stroke, &annotation.bounds)?;
    let now = Utc::now().to_rfc3339();

    let rows_changed = db.conn.execute(
        r#"
        UPDATE annotations
        SET status       = ?1,
            color        = ?2,
            content      = ?3,
            bounds_x     = ?4,
            bounds_y     = ?5,
            bounds_width = ?6,
            bounds_height= ?7,
            updated_at   = ?8,
            stroke       = ?10
        WHERE id = ?9
        "#,
        params![
            annotation.status.as_str(),
            annotation.color,
            annotation.content,
            annotation.bounds.x,
            annotation.bounds.y,
            annotation.bounds.width,
            annotation.bounds.height,
            now,
            annotation.id,
            annotation
                .stroke
                .as_ref()
                .map(serde_json::to_string)
                .transpose()?,
        ],
    )?;

    if rows_changed == 0 {
        return Err(AppError::NotFound(format!(
            "Annotation '{}' does not exist",
            annotation.id
        )));
    }

    log::debug!("Updated annotation {}", annotation.id);
    Ok(())
}

/// Deletes an annotation from the database.
///
/// # Parameters
///
/// - `db`            — A reference to the open database.
/// - `annotation_id` — The UUID string of the annotation to delete.
///
/// # Errors
///
/// - [`AppError::NotFound`] — No annotation with the given ID exists.
/// - [`AppError::Database`] — The DELETE failed.
pub fn delete_annotation(db: &Database, annotation_id: &str) -> AppResult<()> {
    let rows_changed = db.conn.execute(
        "DELETE FROM annotations WHERE id = ?1",
        params![annotation_id],
    )?;

    if rows_changed == 0 {
        return Err(AppError::NotFound(format!(
            "Annotation '{}' does not exist",
            annotation_id
        )));
    }

    log::debug!("Deleted annotation {}", annotation_id);
    Ok(())
}

/// Returns all annotations for a document serialized as a JSON string.
///
/// This is used by the export command to produce a portable annotation backup
/// that can be re-imported into another 900PDF session.
///
/// # Parameters
///
/// - `db`     — A reference to the open database.
/// - `doc_id` — The document UUID string.
///
/// # Returns
///
/// A JSON array string containing all annotation objects for the document.
///
/// # Errors
///
/// Returns [`AppError::Database`] or [`AppError::InvalidInput`] on failure.
pub fn get_annotations_for_export(db: &Database, doc_id: &str) -> AppResult<String> {
    let annotations = get_annotations(db, doc_id, None)?;
    let json = serde_json::to_string_pretty(&annotations)?;
    Ok(json)
}

pub fn add_annotation_reply(
    db: &Database,
    annotation_id: &str,
    input: AnnotationReplyInput,
) -> AppResult<AnnotationReply> {
    let content = input.content.trim();
    if content.is_empty() {
        return Err(AppError::InvalidInput(
            "Annotation reply content must not be empty".to_string(),
        ));
    }

    let reply = AnnotationReply {
        id: Uuid::new_v4().to_string(),
        annotation_id: annotation_id.to_string(),
        author: input
            .author
            .map(|author| author.trim().to_string())
            .filter(|author| !author.is_empty())
            .unwrap_or_else(|| "Reviewer".to_string()),
        content: content.to_string(),
        created_at: Utc::now().to_rfc3339(),
    };

    save_annotation_reply(db, annotation_id, &reply)?;
    Ok(reply)
}

/// Creates a new [`Annotation`] from user input, persists it, and returns it.
///
/// The new annotation is assigned a fresh UUID and timestamped at the current
/// UTC time.
///
/// # Parameters
///
/// - `db`     — A reference to the open database.
/// - `doc_id` — The document UUID string this annotation belongs to.
/// - `input`  — The user-provided annotation fields.
///
/// # Returns
///
/// The fully populated [`Annotation`] that was persisted.
///
/// # Errors
///
/// Returns [`AppError::Database`] if the INSERT fails.
pub fn create_annotation(
    db: &Database,
    doc_id: &str,
    input: AnnotationInput,
) -> AppResult<Annotation> {
    let now = Utc::now().to_rfc3339();
    let annotation = Annotation {
        id: Uuid::new_v4().to_string(),
        doc_id: doc_id.to_string(),
        page_index: input.page_index,
        annotation_type: input.annotation_type,
        status: input.status.unwrap_or_default(),
        color: input.color.unwrap_or_else(|| "#FFFF00".to_string()),
        content: input.content,
        bounds: input.bounds,
        stroke: input.stroke,
        replies: Vec::new(),
        created_at: now.clone(),
        updated_at: now,
    };

    save_annotation(db, &annotation)?;
    Ok(annotation)
}

// ─────────────────────────────────────────────────────────────────────────────
// Private helpers
// ─────────────────────────────────────────────────────────────────────────────

/// Converts a rusqlite `Row` into an [`Annotation`].
///
/// Column order must match the SELECT in [`get_annotations`].
fn row_to_annotation(row: &rusqlite::Row<'_>) -> rusqlite::Result<Annotation> {
    let annotation_type_str: String = row.get(3)?;
    let annotation_type =
        AnnotationType::parse(&annotation_type_str).unwrap_or(AnnotationType::Highlight); // Fallback for future/unknown types.
    let status_str: String = row.get(4)?;
    let status = AnnotationStatus::parse(&status_str).unwrap_or_default();

    Ok(Annotation {
        id: row.get(0)?,
        doc_id: row.get(1)?,
        page_index: row.get::<_, u32>(2)?,
        annotation_type,
        status,
        color: row.get(5)?,
        content: row.get(6)?,
        bounds: AnnotationBounds {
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
}

fn save_annotation_reply(
    db: &Database,
    annotation_id: &str,
    reply: &AnnotationReply,
) -> AppResult<()> {
    db.conn.execute(
        r#"
        INSERT INTO annotation_replies
            (id, annotation_id, author, content, created_at)
        VALUES (?1, ?2, ?3, ?4, ?5)
        "#,
        params![
            reply.id,
            annotation_id,
            reply.author,
            reply.content,
            reply.created_at,
        ],
    )?;
    Ok(())
}

fn get_annotation_replies(db: &Database, annotation_id: &str) -> AppResult<Vec<AnnotationReply>> {
    let mut stmt = db.conn.prepare(
        r#"
        SELECT id, annotation_id, author, content, created_at
        FROM annotation_replies
        WHERE annotation_id = ?1
        ORDER BY created_at ASC
        "#,
    )?;
    let rows = stmt.query_map(params![annotation_id], |row| {
        Ok(AnnotationReply {
            id: row.get(0)?,
            annotation_id: row.get(1)?,
            author: row.get(2)?,
            content: row.get(3)?,
            created_at: row.get(4)?,
        })
    })?;
    Ok(rows.collect::<Result<Vec<_>, _>>()?)
}

/// Validates that an annotation color is a 6-digit CSS hex string (e.g. `"#FFFF00"`).
///
/// Used on create, update, and import paths to keep persisted colors well-formed.
///
/// # Errors
///
/// Returns [`AppError::InvalidInput`] if the color does not match `^#[0-9A-Fa-f]{6}$`.
pub fn validate_color(color: &str) -> AppResult<()> {
    static HEX_COLOR: OnceLock<Regex> = OnceLock::new();
    let regex = HEX_COLOR
        .get_or_init(|| Regex::new(r"^#[0-9A-Fa-f]{6}$").expect("hex color regex should compile"));
    if !regex.is_match(color) {
        return Err(AppError::InvalidInput(format!(
            "Annotation color must be a 6-digit hex string like '#FFFF00', got '{}'",
            color
        )));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusqlite::Connection;

    fn in_memory_db() -> Database {
        let mut db = Database {
            conn: Connection::open_in_memory().expect("in-memory db should open"),
        };
        db.run_migrations().expect("migrations should run");
        db
    }

    fn sample_input(color: Option<String>) -> AnnotationInput {
        AnnotationInput {
            stroke: None,
            page_index: 0,
            annotation_type: AnnotationType::Highlight,
            status: None,
            color,
            content: None,
            bounds: AnnotationBounds {
                x: 1.0,
                y: 2.0,
                width: 3.0,
                height: 4.0,
            },
        }
    }

    #[test]
    fn stroke_roundtrips_storage_and_json_and_rejects_bad_geometry() {
        let db = in_memory_db();
        let mut input = sample_input(None);
        input.annotation_type = AnnotationType::FreehandDraw;
        input.bounds = AnnotationBounds {
            x: 1.,
            y: 2.,
            width: 3.,
            height: 4.,
        };
        input.stroke = Some(vec![
            StrokePoint { x: 1., y: 2. },
            StrokePoint { x: 4., y: 6. },
            StrokePoint { x: 1., y: 2. },
        ]);
        let created = create_annotation(&db, "doc", input).unwrap();
        let loaded = get_annotations(&db, "doc", None).unwrap();
        assert_eq!(loaded[0].stroke.as_ref().unwrap().len(), 3);
        let json = get_annotations_for_export(&db, "doc").unwrap();
        let restored: Vec<Annotation> = serde_json::from_str(&json).unwrap();
        assert_eq!(restored[0].stroke.as_ref().unwrap()[1].x, 4.);
        let mut invalid = created.clone();
        invalid.stroke.as_mut().unwrap()[1].x = f32::NAN;
        assert!(update_annotation(&db, &invalid).is_err());
        let legacy = json.replace("\"stroke\"", "\"oldStroke\"");
        let legacy: Vec<Annotation> = serde_json::from_str(&legacy).unwrap();
        assert!(legacy[0].stroke.is_none());
    }

    #[test]
    fn embedded_annotation_ownership_survives_delete_and_reopen() {
        let directory = std::env::temp_dir().join(format!("900pdf-owned-notes-{}", Uuid::new_v4()));
        let database = Database::new(&directory).unwrap();
        let document_id = "saved-document";
        let annotation = create_annotation(&database, document_id, sample_input(None)).unwrap();
        replace_embedded_annotation_ids(&database.conn, document_id, [annotation.id.as_str()])
            .unwrap();
        delete_annotation(&database, &annotation.id).unwrap();
        drop(database);

        let reopened = Database::new(&directory).unwrap();
        assert!(get_annotations(&reopened, document_id, None)
            .unwrap()
            .is_empty());
        assert_eq!(
            get_embedded_annotation_ids(&reopened, document_id).unwrap(),
            HashSet::from([annotation.id]),
        );
        assert!(get_embedded_annotation_ids(&reopened, "other-document")
            .unwrap()
            .is_empty());
        drop(reopened);
        std::fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn validate_color_rejects_malformed_colors() {
        assert!(validate_color("red;background:x").is_err());
        assert!(validate_color("#fff").is_err());
        assert!(validate_color("#GGGGGG").is_err());
        assert!(validate_color("FFFF00").is_err());
        assert!(validate_color("#1234567").is_err());
        assert!(validate_color("").is_err());
    }

    #[test]
    fn validate_color_accepts_six_digit_hex() {
        assert!(validate_color("#FFFF00").is_ok());
        assert!(validate_color("#aBcDeF").is_ok());
        assert!(validate_color("#000000").is_ok());
    }

    #[test]
    fn create_annotation_rejects_invalid_color() {
        let db = in_memory_db();
        let err = create_annotation(&db, "doc-1", sample_input(Some("#fff".to_string())))
            .expect_err("invalid color should be rejected");
        assert!(matches!(err, AppError::InvalidInput(_)));
    }

    #[test]
    fn create_annotation_accepts_valid_color_and_defaults_when_absent() {
        let db = in_memory_db();
        let created = create_annotation(&db, "doc-1", sample_input(Some("#aBcDeF".to_string())))
            .expect("valid color should save");
        assert_eq!(created.color, "#aBcDeF");

        let defaulted = create_annotation(&db, "doc-1", sample_input(None))
            .expect("missing color should default");
        assert_eq!(defaulted.color, "#FFFF00");
    }

    #[test]
    fn save_annotation_rejects_invalid_color_on_import_path() {
        let db = in_memory_db();
        let mut annotation = Annotation {
            stroke: None,
            id: Uuid::new_v4().to_string(),
            doc_id: "doc-1".to_string(),
            page_index: 0,
            annotation_type: AnnotationType::Highlight,
            status: AnnotationStatus::Open,
            color: "red;background:x".to_string(),
            content: None,
            bounds: AnnotationBounds {
                x: 1.0,
                y: 2.0,
                width: 3.0,
                height: 4.0,
            },
            replies: Vec::new(),
            created_at: "2026-08-03T00:00:00Z".to_string(),
            updated_at: "2026-08-03T00:00:00Z".to_string(),
        };

        let err = save_annotation(&db, &annotation).expect_err("bad import color rejected");
        assert!(matches!(err, AppError::InvalidInput(_)));

        annotation.color = "#123456".to_string();
        save_annotation(&db, &annotation).expect("valid color should persist");
    }

    #[test]
    fn update_annotation_rejects_invalid_color() {
        let db = in_memory_db();
        let created = create_annotation(&db, "doc-1", sample_input(Some("#aBcDeF".to_string())))
            .expect("seed annotation");
        let mut updated = created;
        updated.color = "#GGGGGG".to_string();
        let err = update_annotation(&db, &updated).expect_err("bad update color rejected");
        assert!(matches!(err, AppError::InvalidInput(_)));
    }
}
