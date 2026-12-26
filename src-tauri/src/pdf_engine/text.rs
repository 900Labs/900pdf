//! Text extraction and full-text search for PDF documents.
//!
//! This module provides two classes of functionality:
//!
//! 1. **Text extraction** — reading all human-readable text from one or all
//!    pages of a PDF document. Useful for copy-to-clipboard, "extract as .txt",
//!    and indexing.
//!
//! 2. **Text search** — finding a query string anywhere in the document and
//!    returning bounding-box information for each match, enabling the frontend
//!    to draw highlighted overlays on the canvas.
//!
//! # Bounding Boxes & Coordinate System
//!
//! Overlay coordinates use the **bottom-left** corner of the visible, rotated
//! page (y increases upward). HTML canvas and CSS use the **top-left** (y
//! increases downward), so the frontend flips the y axis and applies its zoom.
//!
//! # Limitations
//!
//! Text extraction quality depends on how the PDF was created:
//!
//! - PDFs with embedded text (created by Word, LaTeX, etc.) → excellent results.
//! - Scanned PDFs (image-only) → no text is extracted; OCR is out of scope for
//!   this module and should be handled by an external tool.
//! - PDFs with encrypted/obfuscated text → partial or no results.

use pdfium_render::prelude::*;
use serde::{Deserialize, Serialize};

use crate::pdf_engine::geometry::PageGeometry;
use crate::pdf_engine::renderer::DocumentHandle;
use crate::utils::error::{AppError, AppResult};

// ─────────────────────────────────────────────────────────────────────────────
// Data types
// ─────────────────────────────────────────────────────────────────────────────

/// The bounding rectangle of a single text match within a PDF page.
///
/// All coordinates are in **PDF points** with the origin at the **bottom-left**
/// of the visible, rotated page.
///
/// To convert to CSS/canvas coordinates for rendering overlays, use:
///
/// ```text
/// canvas_x = pdf_x * scale
/// canvas_y = (page_height_pts - pdf_y - height_pts) * scale
/// ```
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TextBounds {
    /// X coordinate of the left edge, in PDF points.
    pub x: f32,
    /// Y coordinate of the bottom edge, in PDF points (origin = bottom-left).
    pub y: f32,
    /// Width of the bounding box in PDF points.
    pub width: f32,
    /// Height of the bounding box in PDF points.
    pub height: f32,
}

impl TextBounds {
    pub(crate) fn into_display(self, geometry: &PageGeometry) -> Option<Self> {
        let rect = geometry.display_rect(PdfRect::new_from_values(
            self.y,
            self.x,
            self.y + self.height,
            self.x + self.width,
        ))?;
        Some(Self::from_rect(rect))
    }

    fn from_rect(rect: PdfRect) -> Self {
        Self {
            x: rect.left().value,
            y: rect.bottom().value,
            width: rect.width().value,
            height: rect.height().value,
        }
    }
}

/// A single search result within a document.
///
/// One `SearchResult` is emitted per **page** that contains at least one match
/// for the query string. The `bounds` vector contains the bounding box of every
/// individual match occurrence on that page.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SearchResult {
    /// Zero-based index of the page that contains this match.
    pub page_index: u32,

    /// The matched text (may include surrounding context in future versions).
    pub text: String,

    /// All bounding rectangles for match occurrences on this page.
    /// There is one entry per distinct occurrence.
    pub bounds: Vec<TextBounds>,
}

/// A selectable text run within one PDF page.
///
/// Coordinates are in points from the bottom-left of the visible, rotated page.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageTextSpan {
    /// Text content represented by this span.
    pub text: String,
    /// Bounding rectangle for the span.
    pub bounds: TextBounds,
}

/// Selectable text layer for one PDF page.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageTextLayer {
    /// Zero-based page index.
    pub page_index: u32,
    /// Intrinsic clockwise page rotation in degrees.
    pub rotation: u16,
    /// Text spans in reading order.
    pub spans: Vec<PageTextSpan>,
}

// ─────────────────────────────────────────────────────────────────────────────
// Text extraction
// ─────────────────────────────────────────────────────────────────────────────

/// Extracts all selectable text from a single PDF page.
///
/// The text is extracted in reading order as determined by the pdfium engine.
/// Whitespace and line breaks are preserved where possible.
///
/// # Parameters
///
/// - `handle`     — An open document handle produced by [`super::renderer::PdfEngine::open_document`].
/// - `page_index` — Zero-based index of the page to extract text from.
///
/// # Returns
///
/// The extracted text as a `String`. Returns an empty string if the page
/// contains no selectable text (e.g., a scanned image page).
///
/// # Errors
///
/// - [`AppError::InvalidInput`] — `page_index` is out of range.
/// - [`AppError::PdfEngine`]    — A pdfium-level error occurred.
pub fn extract_text(handle: &DocumentHandle, page_index: u32) -> AppResult<String> {
    let text = handle.with_document(move |doc| {
        let page_count = doc.pages().len() as u32;
        if page_index >= page_count {
            return Err(AppError::InvalidInput(format!(
                "Page index {} is out of range (document has {} pages)",
                page_index, page_count
            )));
        }

        let page = doc.pages().get(page_index as u16).map_err(AppError::from)?;

        // Extract text using the pdfium text page API.
        extract_text_from_page(&page)
    })?;

    log::debug!(
        "Extracted {} chars from page {} of {}",
        text.len(),
        page_index,
        handle.path
    );

    Ok(text)
}

/// Extracts selectable text with bounding boxes from a single PDF page.
pub fn extract_text_layer(handle: &DocumentHandle, page_index: u32) -> AppResult<PageTextLayer> {
    let (geometry, spans) = extract_raw_text_layer(handle, page_index)?;
    let spans = spans
        .into_iter()
        .filter_map(|(character, bounds)| {
            let bounds = bounds.into_display(&geometry)?;
            Some(PageTextSpan {
                text: character.to_string(),
                bounds,
            })
        })
        .collect();
    Ok(PageTextLayer {
        page_index,
        rotation: geometry.rotation,
        spans,
    })
}

/// Keep the original text sequence available to redaction matching. Clipping
/// glyphs before a pattern match can change the string being searched.
pub(crate) fn extract_raw_text_layer(
    handle: &DocumentHandle,
    page_index: u32,
) -> AppResult<(PageGeometry, Vec<(char, TextBounds)>)> {
    handle.with_document(move |doc| {
        let page_count = doc.pages().len() as u32;
        if page_index >= page_count {
            return Err(AppError::InvalidInput(format!(
                "Page index {} is out of range (document has {} pages)",
                page_index, page_count
            )));
        }

        let page = doc.pages().get(page_index as u16).map_err(AppError::from)?;
        let geometry = PageGeometry::from_page(&page)?;
        let spans = collect_char_bounds(&page)
            .into_iter()
            .filter(|(character, bounds)| {
                !character.is_control() && bounds.width > 0.0 && bounds.height > 0.0
            })
            .collect();

        Ok((geometry, spans))
    })
}

/// Extracts all selectable text from every page of the document.
///
/// Pages are concatenated in order, separated by two newlines (`\n\n`) to
/// visually distinguish page boundaries in the output.
///
/// # Parameters
///
/// - `handle` — An open document handle.
///
/// # Returns
///
/// The full document text as a `String`.
///
/// # Errors
///
/// Returns [`AppError::PdfEngine`] if extraction fails for any page.
pub fn extract_all_text(handle: &DocumentHandle) -> AppResult<String> {
    let page_count = handle.page_count()?;
    let mut all_text = String::with_capacity(page_count as usize * 2048);

    for page_index in 0..page_count {
        let page_text = handle.with_document(move |doc| {
            let page = doc.pages().get(page_index as u16).map_err(AppError::from)?;
            extract_text_from_page(&page)
        })?;

        if !page_text.is_empty() {
            if !all_text.is_empty() {
                // Separate pages with a double newline.
                all_text.push_str("\n\n");
            }
            all_text.push_str(&page_text);
        }
    }

    log::info!(
        "Extracted {} total chars from {} pages of {}",
        all_text.len(),
        page_count,
        handle.path
    );

    Ok(all_text)
}

// ─────────────────────────────────────────────────────────────────────────────
// Text search
// ─────────────────────────────────────────────────────────────────────────────

/// Searches for a query string across all pages of a document.
///
/// Returns one [`SearchResult`] per page that contains at least one match.
/// The results are ordered by page number (ascending).
///
/// # Parameters
///
/// - `handle`         — An open document handle.
/// - `query`          — The text string to search for. Must not be empty.
/// - `case_sensitive` — If `false`, the comparison is performed in a
///   case-insensitive manner using Unicode simple case-folding.
///
/// # Returns
///
/// A `Vec<SearchResult>`. Empty if no matches are found.
///
/// # Errors
///
/// - [`AppError::InvalidInput`] — `query` is empty.
/// - [`AppError::PdfEngine`]    — A pdfium-level error occurred.
pub fn search_text(
    handle: &DocumentHandle,
    query: &str,
    case_sensitive: bool,
) -> AppResult<Vec<SearchResult>> {
    search_text_until(handle, query, case_sensitive, || false)
}

/// Interactive callers may stop a superseded scan at page boundaries.
pub(crate) fn search_text_until(
    handle: &DocumentHandle,
    query: &str,
    case_sensitive: bool,
    cancelled: impl Fn() -> bool + Send + Sync + 'static,
) -> AppResult<Vec<SearchResult>> {
    if query.is_empty() {
        return Err(AppError::InvalidInput(
            "Search query must not be empty".to_string(),
        ));
    }

    let page_count = handle.page_count()?;
    let query_lower = query.to_lowercase();
    let search_str = if case_sensitive { query } else { &query_lower };
    let query_chars: std::sync::Arc<[char]> = search_str.chars().collect();
    let result_text: std::sync::Arc<str> = std::sync::Arc::from(query);
    let cancelled = std::sync::Arc::new(cancelled);

    let results = scan_pages_until(page_count, &*cancelled, |page_index| {
        // Queue one page at a time so other documents can render between pages.
        let cancelled = std::sync::Arc::clone(&cancelled);
        let query_chars = std::sync::Arc::clone(&query_chars);
        let result_text = std::sync::Arc::clone(&result_text);
        handle.with_document(move |doc| {
            if cancelled() {
                return Ok(None);
            }
            let page = doc.pages().get(page_index as u16).map_err(AppError::from)?;
            let text_page = match page.text() {
                Ok(page) => page,
                Err(_) => return Ok(None),
            };
            let chars = text_page.chars();
            let source: Vec<char> = chars
                .iter()
                .map(|c| c.unicode_char().unwrap_or(' '))
                .collect();
            let matches = find_match_indices(&source, &query_chars, case_sensitive);
            if matches.is_empty() {
                return Ok(None);
            }
            let geometry = PageGeometry::from_page(&page)?;
            let mut match_bounds = Vec::new();
            for indices in matches {
                let mut selected = Vec::new();
                for index in indices {
                    if let Ok(rect) = chars.get(index).and_then(|c| c.tight_bounds()) {
                        selected.push((source[index], TextBounds::from_rect(rect)));
                    }
                }
                if !selected.is_empty() {
                    let bounds =
                        compute_match_bounds(&selected, &(0..selected.len()).collect::<Vec<_>>());
                    match_bounds.extend(bounds.into_display(&geometry));
                }
            }
            if !match_bounds.is_empty() {
                Ok(Some(SearchResult {
                    page_index,
                    text: result_text.to_string(),
                    bounds: match_bounds,
                }))
            } else {
                Ok(None)
            }
        })
    })?;

    log::debug!(
        "Search for '{}' (case_sensitive={}) found {} page(s) with matches in {}",
        query,
        case_sensitive,
        results.len(),
        handle.path
    );

    Ok(results)
}

/// Check before each page and discard partial output on cancellation.
fn scan_pages_until<T>(
    count: u32,
    cancelled: &impl Fn() -> bool,
    mut page: impl FnMut(u32) -> AppResult<Option<T>>,
) -> AppResult<Vec<T>> {
    let mut results = Vec::new();
    for index in 0..count {
        if cancelled() {
            return Ok(Vec::new());
        }
        if let Some(result) = page(index)? {
            results.push(result);
        }
    }
    if cancelled() {
        return Ok(Vec::new());
    }
    Ok(results)
}

// ─────────────────────────────────────────────────────────────────────────────
// Private helpers
// ─────────────────────────────────────────────────────────────────────────────

/// Extracts text from a single pdfium page object.
///
/// Returns an empty string if the page has no text layer.
fn extract_text_from_page(page: &PdfPage<'_>) -> AppResult<String> {
    // Attempt to get the text page; some pages (pure image pages) will not
    // have a text layer at all.
    let text_page = match page.text() {
        Ok(tp) => tp,
        Err(_) => return Ok(String::new()),
    };

    // PDFium expects the query in unrotated PDF coordinates. A zero-origin
    // rectangle can omit visible text or include words beyond an offset crop.
    let geometry = PageGeometry::from_page(page)?;
    let visible = PdfRect::new_from_values(0., 0., 1., 1.).transform(geometry.image_matrix);
    Ok(text_page.inside_rect(visible))
}

/// Collects all characters from a pdfium page together with their bounding boxes.
///
/// Returns a vector of `(char, TextBounds)` pairs in reading order.
fn collect_char_bounds(page: &PdfPage<'_>) -> Vec<(char, TextBounds)> {
    let text_page = match page.text() {
        Ok(tp) => tp,
        Err(_) => return Vec::new(),
    };

    let char_count = text_page.chars().len();
    let mut result: Vec<(char, TextBounds)> = Vec::with_capacity(char_count);

    for char_obj in text_page.chars().iter() {
        let c = char_obj.unicode_char().unwrap_or(' ');
        let bounds_result = char_obj.tight_bounds();
        if let Ok(rect) = bounds_result {
            result.push((c, TextBounds::from_rect(rect)));
        }
    }

    result
}

/// Finds all non-overlapping occurrences of `query_chars` within `char_bounds`.
///
/// A length-preserving index map is built so that Unicode case-expansion (e.g.
/// `'ß'` -> `"ss"`, `'İ'` -> `"i\u{307}"`) never desynchronizes the comparison
/// space from the original character slots. Each comparable char remembers the
/// original index it came from, so bounding boxes are always resolved against
/// real characters and never sliced out of bounds.
#[cfg(test)]
fn find_matches_in_bounds(
    char_bounds: &[(char, TextBounds)],
    query_chars: &[char],
    case_sensitive: bool,
) -> Vec<TextBounds> {
    let chars: Vec<char> = char_bounds.iter().map(|(c, _)| *c).collect();
    find_match_indices(&chars, query_chars, case_sensitive)
        .iter()
        .map(|indices| compute_match_bounds(char_bounds, indices))
        .collect()
}

/// Resolve Unicode-expanded matches to original glyph indices before requesting boxes.
fn find_match_indices(
    chars: &[char],
    query_chars: &[char],
    case_sensitive: bool,
) -> Vec<Vec<usize>> {
    if query_chars.is_empty() {
        return Vec::new();
    }
    let mut comparable = Vec::new();
    let mut origin = Vec::new();
    for (index, c) in chars.iter().enumerate() {
        if case_sensitive {
            comparable.push(*c);
            origin.push(index);
        } else {
            for lower in c.to_lowercase() {
                comparable.push(lower);
                origin.push(index);
            }
        }
    }
    let mut matches = Vec::new();
    let mut start = 0;
    while start + query_chars.len() <= comparable.len() {
        if comparable[start..start + query_chars.len()] == *query_chars {
            let mut indices = origin[start..start + query_chars.len()].to_vec();
            indices.dedup();
            matches.push(indices);
            start += query_chars.len();
        } else {
            start += 1;
        }
    }
    matches
}

/// Computes a single bounding box that covers the characters referenced by
/// `origin_indices` (indices into `char_bounds`).
///
/// Duplicates are removed before taking the union of the individual character
/// bounding boxes, so a single original char expanded into several comparable
/// chars contributes its box exactly once.
fn compute_match_bounds(
    char_bounds: &[(char, TextBounds)],
    origin_indices: &[usize],
) -> TextBounds {
    let mut indices: Vec<usize> = origin_indices.to_vec();
    indices.sort_unstable();
    indices.dedup();

    // Use the first character's bounds as the seed, then expand.
    let first = &char_bounds[indices[0]].1;
    let mut min_x = first.x;
    let mut min_y = first.y;
    let mut max_x = first.x + first.width;
    let mut max_y = first.y + first.height;

    for &oi in indices.iter().skip(1) {
        let bounds = &char_bounds[oi].1;
        min_x = min_x.min(bounds.x);
        min_y = min_y.min(bounds.y);
        max_x = max_x.max(bounds.x + bounds.width);
        max_y = max_y.max(bounds.y + bounds.height);
    }

    TextBounds {
        x: min_x,
        y: min_y,
        width: (max_x - min_x).max(0.0),
        height: (max_y - min_y).max(0.0),
    }
}

#[cfg(test)]
mod tests {
    use super::{find_match_indices, find_matches_in_bounds, scan_pages_until, TextBounds};

    fn bounds(x: f32, y: f32, width: f32, height: f32) -> TextBounds {
        TextBounds {
            x,
            y,
            width,
            height,
        }
    }

    /// Builds synthetic `(char, TextBounds)` pairs where each character occupies a
    /// 10x10 box laid out left-to-right starting at x = index * 10.
    fn chars(s: &str) -> Vec<(char, TextBounds)> {
        s.chars()
            .enumerate()
            .map(|(i, c)| (c, bounds(i as f32 * 10.0, 0.0, 10.0, 10.0)))
            .collect()
    }

    fn approx_eq(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    #[test]
    fn superseded_scan_stops_before_remaining_pages_and_discards_partial_results() {
        use std::cell::Cell;
        let generation = Cell::new(1);
        let visited = Cell::new(0);
        let result = scan_pages_until(100, &|| generation.get() != 1, |index| {
            visited.set(visited.get() + 1);
            if index == 2 {
                generation.set(2);
            }
            Ok(Some(index))
        })
        .unwrap();
        assert_eq!(visited.get(), 3);
        assert!(result.is_empty());
        // A separate document or noninteractive caller has an independent token.
        let other = scan_pages_until(4, &|| false, |index| Ok(Some(index))).unwrap();
        assert_eq!(other, vec![0, 1, 2, 3]);
    }

    #[test]
    fn match_indices_request_glyph_bounds_only_for_matches() {
        let chars: Vec<char> = format!("{}needle{}", "x".repeat(5000), "y".repeat(5000))
            .chars()
            .collect();
        let matches = find_match_indices(&chars, &"needle".chars().collect::<Vec<_>>(), true);
        assert_eq!(matches, vec![vec![5000, 5001, 5002, 5003, 5004, 5005]]);
        assert!(find_match_indices(&chars, &['z'], true).is_empty());
    }

    #[test]
    fn ascii_case_insensitive_match_returns_single_bounds() {
        let cb = chars("Hi");
        let q: Vec<char> = "hi".chars().collect();
        let matches = find_matches_in_bounds(&cb, &q, false);
        assert_eq!(matches.len(), 1);
        let m = &matches[0];
        assert!(approx_eq(m.x, 0.0));
        assert!(approx_eq(m.width, 20.0));
        assert!(approx_eq(m.height, 10.0));
    }

    #[test]
    fn german_sharp_s_search_does_not_panic() {
        // Rust's `char::to_lowercase` performs simple case-folding, so 'ß' maps
        // to itself (one char); the "ss" expansion is uppercase-only and does
        // not occur here. The page-text path that historically overran bounds
        // therefore must not panic and must report sane counts.
        let cb = chars("ß");

        let q_ss: Vec<char> = "ss".chars().collect();
        assert!(find_matches_in_bounds(&cb, &q_ss, false).is_empty());

        let q_eszett: Vec<char> = "ß".chars().collect();
        let matches = find_matches_in_bounds(&cb, &q_eszett, false);
        assert_eq!(matches.len(), 1);
        assert!(approx_eq(matches[0].width, 10.0));
    }

    #[test]
    fn dotted_capital_i_expands_without_panic() {
        // U+0130 'İ' lowercases to "i\u{307}" (two chars). Searching the full
        // expansion must map back to the single original character.
        let cb = chars("İ");
        let q: Vec<char> = "i\u{307}".chars().collect();
        let matches = find_matches_in_bounds(&cb, &q, false);
        assert_eq!(matches.len(), 1);
        let m = &matches[0];
        assert!(approx_eq(m.width, 10.0));
    }

    #[test]
    fn match_bounds_are_finite_and_sane() {
        let cb = chars("Hello");
        let q: Vec<char> = "hello".chars().collect();
        let matches = find_matches_in_bounds(&cb, &q, false);
        assert_eq!(matches.len(), 1);
        let m = &matches[0];
        assert!(m.x.is_finite());
        assert!(m.y.is_finite());
        assert!(m.width.is_finite() && m.width > 0.0);
        assert!(m.height.is_finite() && m.height > 0.0);
        assert!(approx_eq(m.width, 50.0));
    }
}
