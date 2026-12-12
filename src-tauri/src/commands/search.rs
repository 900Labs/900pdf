//! Tauri commands for full-text search and text extraction.
//!
//! This module exposes two commands to the TypeScript frontend:
//!
//! - [`search_document`]  — Search for a query string across all pages and
//!   return bounding-box coordinates for each match.
//! - [`extract_page_text`] — Extract the plain text from a single page.
//!
//! # Search Workflow
//!
//! ```text
//!  User types query in the search bar
//!       │
//!       ▼
//!  search_document(doc_id, query, case_sensitive)
//!       │
//!       ▼
//!  pdf_engine::text::search_text(...)
//!       │ returns Vec<SearchResult>
//!       ▼
//!  Frontend maps SearchResult.bounds → canvas overlay rectangles
//! ```
//!
//! # Performance Notes
//!
//! Text search scans every page sequentially.  For large documents (500+ pages)
//! this may take several hundred milliseconds.  The frontend should invoke this
//! command from a debounced input handler and display a loading indicator.
//!
//! Text extraction is page-scoped and fast even for large documents.

use crate::commands::file::get_open_document;
use crate::pdf_engine::text::{self, SearchResult};
use crate::utils::error::{AppError, AppResult};
use crate::AppState;

fn validate_search_query(query: &str) -> AppResult<&str> {
    if query.trim().is_empty() {
        return Err(AppError::InvalidInput(
            "Search query must not be empty".to_string(),
        ));
    }

    Ok(query)
}

// ─────────────────────────────────────────────────────────────────────────────
// Commands
// ─────────────────────────────────────────────────────────────────────────────

/// Searches for a text query across all pages of a document.
///
/// Returns one [`SearchResult`] per page that contains at least one match.
/// Each result includes the bounding rectangles of all match occurrences on
/// that page, enabling the frontend to draw highlight overlays.
///
/// # Parameters
///
/// - `state`          — Shared application state (injected by Tauri).
/// - `doc_id`         — UUID string identifying the open document.
/// - `query`          — The text string to search for.  Must not be empty.
/// - `case_sensitive` — If `false`, comparison ignores Unicode case differences.
///
/// # Returns
///
/// A `Vec<SearchResult>` ordered by page number ascending.  Empty if no matches
/// are found.
///
/// # Errors
///
/// - [`AppError::NotFound`]     — `doc_id` is not currently open.
/// - [`AppError::InvalidInput`] — `query` is empty.
/// - [`AppError::PdfEngine`]    — A pdfium error occurred during text extraction.
pub fn search_document(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    query: String,
    case_sensitive: bool,
) -> AppResult<Vec<SearchResult>> {
    let query = validate_search_query(&query)?;

    let handle = get_open_document(&state, &doc_id)?;

    let results = text::search_text(&handle, query, case_sensitive)?;

    log::info!(
        "search_document: doc={} query='{}' case_sensitive={} → {} page(s) with matches",
        doc_id,
        query,
        case_sensitive,
        results.len()
    );

    Ok(results)
}

fn accept_interactive_sequence(generation: &std::sync::atomic::AtomicU64, sequence: u64) -> bool {
    sequence > generation.fetch_max(sequence, std::sync::atomic::Ordering::SeqCst)
}

/// IPC runs the blocking PDF scan on the blocking pool rather than the GUI or
/// async executor thread. Only interactive IPC searches supersede one another;
/// direct search helpers used by batch operations remain independent.
pub mod ipc {
    use super::*;
    use std::sync::atomic::Ordering;

    #[tauri::command]
    pub async fn search_document(
        state: tauri::State<'_, AppState>,
        doc_id: String,
        query: String,
        case_sensitive: bool,
        request_sequence: Option<u64>,
    ) -> AppResult<Vec<SearchResult>> {
        let handle = get_open_document(&state, &doc_id)?;
        let generation = if let Some(sequence) = request_sequence {
            if !accept_interactive_sequence(&handle.interactive_search_generation, sequence) {
                return Ok(Vec::new());
            }
            if query.trim().is_empty() {
                return Ok(Vec::new());
            }
            Some(sequence)
        } else {
            validate_search_query(&query)?;
            None
        };
        let current_generation = std::sync::Arc::clone(&handle.interactive_search_generation);
        tauri::async_runtime::spawn_blocking(move || {
            text::search_text_until(&handle, &query, case_sensitive, move || {
                generation.is_some_and(|generation| {
                    current_generation.load(Ordering::SeqCst) != generation
                })
            })
        })
        .await
        .map_err(|error| AppError::PdfEngine(format!("Search worker failed: {error}")))?
    }
}

/// Extracts the selectable text from a single PDF page.
///
/// This command is primarily used to enable "copy page text to clipboard"
/// functionality in the frontend.  For a full-document text export, use the
/// [`crate::commands::export::export_text`] command instead.
///
/// # Parameters
///
/// - `state`      — Shared application state.
/// - `doc_id`     — UUID string identifying the open document.
/// - `page_index` — Zero-based index of the page to extract.
///
/// # Returns
///
/// The page's selectable text as a `String`.  Returns an empty string if the
/// page contains no selectable text (e.g., a scanned image page with no OCR).
///
/// # Errors
///
/// - [`AppError::NotFound`]     — `doc_id` is not currently open.
/// - [`AppError::InvalidInput`] — `page_index` is out of range.
/// - [`AppError::PdfEngine`]    — pdfium text extraction failed.
#[tauri::command]
pub fn extract_page_text(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    page_index: u32,
) -> AppResult<String> {
    let handle = get_open_document(&state, &doc_id)?;

    let page_text = text::extract_text(&handle, page_index)?;

    log::debug!(
        "extract_page_text: doc={} page={} → {} chars",
        doc_id,
        page_index,
        page_text.len()
    );

    Ok(page_text)
}

/// Extracts selectable text spans and their page-space bounds from one PDF page.
#[tauri::command]
pub fn extract_page_text_layer(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    page_index: u32,
) -> AppResult<text::PageTextLayer> {
    let handle = get_open_document(&state, &doc_id)?;
    text::extract_text_layer(&handle, page_index)
}

#[cfg(test)]
mod tests {
    use super::{accept_interactive_sequence, validate_search_query};
    use crate::utils::error::AppError;

    #[test]
    fn delayed_older_search_cannot_supersede_newer_or_cancellation() {
        use std::sync::atomic::AtomicU64;
        let document = AtomicU64::new(0);
        let other_document = AtomicU64::new(0);
        assert!(accept_interactive_sequence(&document, 20));
        assert!(!accept_interactive_sequence(&document, 19));
        assert!(accept_interactive_sequence(&document, 21)); // cancellation
        assert!(!accept_interactive_sequence(&document, 20));
        assert!(accept_interactive_sequence(&other_document, 19));
    }

    #[test]
    fn validate_search_query_accepts_non_empty_query() {
        assert_eq!(validate_search_query("contract").unwrap(), "contract");
    }

    #[test]
    fn validate_search_query_rejects_blank_query() {
        let err = validate_search_query("  \n\t  ").expect_err("blank queries must fail");

        match err {
            AppError::InvalidInput(message) => {
                assert!(message.contains("Search query must not be empty"));
            }
            other => panic!("unexpected error variant: {other:?}"),
        }
    }
}
