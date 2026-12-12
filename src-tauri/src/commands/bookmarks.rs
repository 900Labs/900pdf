//! Tauri commands for user bookmark CRUD operations.
//!
//! These commands expose the SQLite-backed bookmark store to the frontend
//! sidebar so users can save and revisit important pages.

use crate::commands::file::{get_open_document, get_open_document_content_id};
use crate::storage::bookmarks::{self, Bookmark};
use crate::utils::error::{AppError, AppResult};
use crate::AppState;

/// Adds or updates a bookmark for a page in an open document.
///
/// If the page is already bookmarked, its label is updated.
#[tauri::command]
pub fn add_bookmark(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    page_index: u32,
    label: Option<String>,
) -> AppResult<Bookmark> {
    let handle = get_open_document(&state, &doc_id)?;

    // Validate page bounds against the currently open document.
    {
        let total_pages = handle.page_count()?;
        if page_index >= total_pages {
            return Err(AppError::InvalidInput(format!(
                "Page index {} is out of range (document has {} pages)",
                page_index, total_pages
            )));
        }
    }

    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Database("Database mutex was poisoned".to_string()))?;
    // Revalidate after taking the database lock: an in-place save may have
    // rekeyed this session while the command was waiting for the lock.
    let content_id = get_open_document_content_id(&state, &doc_id)?;

    let normalized_label = label
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(ToOwned::to_owned)
        .unwrap_or_else(|| format!("Page {}", page_index + 1));

    let mut bookmark = bookmarks::add_bookmark(&db, &content_id, page_index, &normalized_label)?;
    bookmark.doc_id = doc_id;
    Ok(bookmark)
}

/// Returns all user bookmarks for a document, ordered by page.
#[tauri::command]
pub fn get_bookmarks(
    state: tauri::State<'_, AppState>,
    doc_id: String,
) -> AppResult<Vec<Bookmark>> {
    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Database("Database mutex was poisoned".to_string()))?;
    // Revalidate after taking the database lock: an in-place save may have
    // rekeyed this session while the command was waiting for the lock.
    let content_id = get_open_document_content_id(&state, &doc_id)?;
    let mut result = bookmarks::get_bookmarks(&db, &content_id)?;
    for bookmark in &mut result {
        bookmark.doc_id.clone_from(&doc_id);
    }
    Ok(result)
}

/// Deletes a single bookmark by UUID.
#[tauri::command]
pub fn delete_bookmark(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    bookmark_id: String,
) -> AppResult<()> {
    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Database("Database mutex was poisoned".to_string()))?;
    // Revalidate after taking the database lock: an in-place save may have
    // rekeyed this session while the command was waiting for the lock.
    let content_id = get_open_document_content_id(&state, &doc_id)?;

    bookmarks::delete_bookmark(&db, &content_id, &bookmark_id)
}
