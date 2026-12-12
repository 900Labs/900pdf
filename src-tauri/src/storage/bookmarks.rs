//! Bookmark persistence in the SQLite database.
//!
//! Bookmarks are user-created markers that save a page position within a specific
//! document so the user can quickly navigate back to it.  Unlike the document
//! outline (which is read from the PDF file itself), these bookmarks are stored
//! in the local SQLite database and are private to the user.
//!
//! # Schema
//!
//! The `bookmarks` table schema is defined in [`super::db`]:
//!
//! ```sql
//! CREATE TABLE bookmarks (
//!     id          TEXT    PRIMARY KEY,
//!     doc_id      TEXT    NOT NULL,
//!     page_index  INTEGER NOT NULL,
//!     label       TEXT    NOT NULL DEFAULT '',
//!     created_at  TEXT    NOT NULL
//! );
//! UNIQUE INDEX (doc_id, page_index)  -- one bookmark per page per document
//! ```
//!
//! # One Bookmark Per Page
//!
//! A unique constraint is enforced on `(doc_id, page_index)` so that the user
//! cannot accidentally bookmark the same page twice.  If a page is bookmarked
//! again, the existing bookmark's label is updated.

use chrono::Utc;
use rusqlite::params;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use crate::storage::db::Database;
use crate::utils::error::{AppError, AppResult};

// ─────────────────────────────────────────────────────────────────────────────
// Data types
// ─────────────────────────────────────────────────────────────────────────────

/// A single user-created page bookmark.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Bookmark {
    /// Stable UUID string identifying this bookmark.
    pub id: String,

    /// The document UUID string this bookmark belongs to.
    pub doc_id: String,

    /// Zero-based index of the bookmarked page.
    pub page_index: u32,

    /// Optional user-provided label for this bookmark (e.g., "Chapter 3 start").
    /// Empty string when no label was provided.
    pub label: String,

    /// ISO 8601 creation timestamp (UTC).
    pub created_at: String,
}

// ─────────────────────────────────────────────────────────────────────────────
// Public API
// ─────────────────────────────────────────────────────────────────────────────

/// Adds a new bookmark for the given document and page, or updates the label
/// if a bookmark for that page already exists.
///
/// # Parameters
///
/// - `db`         — A reference to the open database.
/// - `doc_id`     — The document UUID string.
/// - `page_index` — Zero-based page index to bookmark.
/// - `label`      — Human-readable label for the bookmark (may be empty).
///
/// # Returns
///
/// The created or updated [`Bookmark`].
///
/// # Errors
///
/// Returns [`AppError::Database`] on SQL failure.
pub fn add_bookmark(
    db: &Database,
    doc_id: &str,
    page_index: u32,
    label: &str,
) -> AppResult<Bookmark> {
    let now = Utc::now().to_rfc3339();

    // Use INSERT OR REPLACE to handle the case where a bookmark for this page
    // already exists — we just update its label and refresh the timestamp.
    // Note: because `id` is the primary key, an UPSERT on (doc_id, page_index)
    // would change the row's `id`.  We keep it simple: delete + insert.
    let existing_id: Option<String> = db
        .conn
        .query_row(
            "SELECT id FROM bookmarks WHERE doc_id = ?1 AND page_index = ?2",
            params![doc_id, page_index],
            |row| row.get(0),
        )
        .ok();

    let bookmark_id = existing_id.unwrap_or_else(|| Uuid::new_v4().to_string());

    db.conn.execute(
        r#"
        INSERT INTO bookmarks (id, doc_id, page_index, label, created_at)
        VALUES (?1, ?2, ?3, ?4, ?5)
        ON CONFLICT(doc_id, page_index) DO UPDATE SET
            label      = excluded.label,
            created_at = excluded.created_at
        "#,
        params![bookmark_id, doc_id, page_index, label, now],
    )?;

    log::debug!(
        "Added bookmark for page {} of doc {} (label='{}')",
        page_index,
        doc_id,
        label
    );

    Ok(Bookmark {
        id: bookmark_id,
        doc_id: doc_id.to_string(),
        page_index,
        label: label.to_string(),
        created_at: now,
    })
}

/// Returns all bookmarks for a given document, ordered by page index ascending.
///
/// # Parameters
///
/// - `db`     — A reference to the open database.
/// - `doc_id` — The document UUID string.
///
/// # Returns
///
/// A vector of [`Bookmark`] values, possibly empty if no bookmarks exist.
///
/// # Errors
///
/// Returns [`AppError::Database`] on query failure.
pub fn get_bookmarks(db: &Database, doc_id: &str) -> AppResult<Vec<Bookmark>> {
    let mut stmt = db.conn.prepare(
        r#"
        SELECT id, doc_id, page_index, label, created_at
        FROM bookmarks
        WHERE doc_id = ?1
        ORDER BY page_index ASC
        "#,
    )?;

    let bookmarks = stmt
        .query_map(params![doc_id], |row| {
            Ok(Bookmark {
                id: row.get(0)?,
                doc_id: row.get(1)?,
                page_index: row.get::<_, u32>(2)?,
                label: row.get(3)?,
                created_at: row.get(4)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()?;

    Ok(bookmarks)
}

/// Deletes a bookmark by its UUID.
///
/// # Parameters
///
/// - `db`          — A reference to the open database.
/// - `bookmark_id` — The UUID string of the bookmark to delete.
///
/// # Errors
///
/// - [`AppError::NotFound`] — No bookmark with the given ID exists.
/// - [`AppError::Database`] — The DELETE failed.
pub fn delete_bookmark(db: &Database, doc_id: &str, bookmark_id: &str) -> AppResult<()> {
    let rows_changed = db.conn.execute(
        "DELETE FROM bookmarks WHERE id = ?1 AND doc_id = ?2",
        params![bookmark_id, doc_id],
    )?;

    if rows_changed == 0 {
        return Err(AppError::NotFound(format!(
            "Bookmark '{}' does not exist for document '{}'",
            bookmark_id, doc_id
        )));
    }

    log::debug!("Deleted bookmark {} for doc {}", bookmark_id, doc_id);
    Ok(())
}

/// Checks whether the given page is bookmarked for a document.
///
/// # Parameters
///
/// - `db`         — A reference to the open database.
/// - `doc_id`     — The document UUID string.
/// - `page_index` — Zero-based page index to check.
///
/// # Returns
///
/// `true` if the page is bookmarked, `false` otherwise.
///
/// # Errors
///
/// Returns [`AppError::Database`] on query failure.
pub fn is_page_bookmarked(db: &Database, doc_id: &str, page_index: u32) -> AppResult<bool> {
    let count: i64 = db.conn.query_row(
        "SELECT COUNT(*) FROM bookmarks WHERE doc_id = ?1 AND page_index = ?2",
        params![doc_id, page_index],
        |row| row.get(0),
    )?;

    Ok(count > 0)
}

/// Removes all bookmarks associated with a document.
///
/// Called when the user explicitly clears all bookmarks for a document, or as
/// part of cleanup when a document is permanently removed from recent files.
///
/// # Parameters
///
/// - `db`     — A reference to the open database.
/// - `doc_id` — The document UUID string.
///
/// # Returns
///
/// The number of bookmarks that were deleted.
///
/// # Errors
///
/// Returns [`AppError::Database`] on failure.
pub fn clear_bookmarks_for_document(db: &Database, doc_id: &str) -> AppResult<usize> {
    let rows_changed = db
        .conn
        .execute("DELETE FROM bookmarks WHERE doc_id = ?1", params![doc_id])?;

    log::debug!("Cleared {} bookmarks for doc {}", rows_changed, doc_id);

    Ok(rows_changed)
}
