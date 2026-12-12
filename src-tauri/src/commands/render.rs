//! Tauri commands for PDF page rendering.
//!
//! This module exposes three commands to the TypeScript frontend:
//!
//! - [`render_page`]         — Render a full page at the requested DPI.
//! - [`render_thumbnail`]    — Render a small preview constrained to `max_width`.
//! - [`get_page_dimensions`] — Return the page's natural width/height in PDF points.
//!
//! # Why Base64?
//!
//! Tauri's IPC layer serializes command return values as JSON.  Raw binary
//! (PNG byte arrays) cannot be represented directly in JSON, so rendered pages
//! are base64-encoded before being returned.  The frontend can embed the result
//! directly in an `<img>` tag:
//!
//! ```html
//! <img src={`data:image/png;base64,${renderResult.data}`} />
//! ```
//!
//! # Performance Notes
//!
//! - Native rendering runs on the PDFium worker. PNG encoding runs on the caller.
//! - DPI values outside `[72, 600]` are clamped by the engine layer.
//! - For large documents, call `render_thumbnail` for sidebar previews and
//!   `render_page` only for the visible viewport page(s).

use serde::{Deserialize, Serialize};

use crate::commands::file::get_open_document;
use crate::utils::error::{AppError, AppResult};
use crate::AppState;

// ─────────────────────────────────────────────────────────────────────────────
// Response types
// ─────────────────────────────────────────────────────────────────────────────

/// The result of rendering a PDF page.
///
/// `data` is a base64-encoded PNG string.  `width` and `height` are the pixel
/// dimensions of the rendered image, derived from the page's natural size
/// at the requested DPI.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageRender {
    /// Base64-encoded PNG image data.
    ///
    /// Use as: `data:image/png;base64,{data}` in HTML.
    pub data: String,

    /// Pixel width of the rendered image.
    pub width: u32,

    /// Pixel height of the rendered image.
    pub height: u32,
}

/// The natural dimensions of a PDF page, measured in PDF points (1/72 inch).
///
/// Convert to pixels: `pixels = points * (dpi / 72)`.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageDimensions {
    /// Page width in PDF points.
    pub width: f32,
    /// Page height in PDF points.
    pub height: f32,
}

// ─────────────────────────────────────────────────────────────────────────────
// Commands
// ─────────────────────────────────────────────────────────────────────────────

/// Renders a single PDF page to a base64-encoded PNG image.
///
/// The image dimensions are `(page_width_pts * dpi / 72) × (page_height_pts * dpi / 72)`.
///
/// # Parameters
///
/// - `state`      — Shared application state (injected by Tauri).
/// - `doc_id`     — UUID string identifying the open document.
/// - `page_index` — Zero-based page index to render.
/// - `dpi`        — Render resolution.  Typical values: 96 (screen), 150, 300.
///                   Clamped to `[72, 600]` by the engine layer.
///
/// # Returns
///
/// A [`PageRender`] containing the base64 PNG data and pixel dimensions.
///
/// # Errors
///
/// - [`AppError::NotFound`]     — `doc_id` is not currently open.
/// - [`AppError::InvalidInput`] — `page_index` is out of range.
/// - [`AppError::PdfEngine`]    — Rendering failed.
#[tauri::command]
pub fn render_page(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    page_index: u32,
    dpi: f32,
) -> AppResult<PageRender> {
    let render_dpi = dpi.clamp(72.0, 600.0);
    let handle = get_open_document(&state, &doc_id)?;

    let engine = &state.engine;

    // Include the page's dimensions in the IPC response.
    let (width_pts, height_pts) = engine.get_page_dimensions(&handle, page_index)?;

    // Render the page to a base64 PNG.
    let base64_bytes = engine.render_page(&handle, page_index, render_dpi)?;
    let data = String::from_utf8(base64_bytes)
        .map_err(|_| AppError::PdfEngine("Rendered page is not valid UTF-8 base64".to_string()))?;

    // Calculate pixel dimensions for the response.
    let (width, height) = calculate_render_pixel_dimensions(width_pts, height_pts, render_dpi);

    log::debug!(
        "render_page: doc={} page={} dpi={} → {}×{}px",
        doc_id,
        page_index,
        render_dpi,
        width,
        height
    );

    Ok(PageRender {
        data,
        width,
        height,
    })
}

/// Renders a thumbnail for a single PDF page.
///
/// Thumbnails are downscaled to `max_width` pixels while preserving the aspect
/// ratio.  They are suitable for sidebar page-strip previews.
///
/// # Parameters
///
/// - `state`      — Shared application state.
/// - `doc_id`     — UUID string identifying the open document.
/// - `page_index` — Zero-based page index.
/// - `max_width`  — Maximum thumbnail width in pixels (clamped to `[32, 1024]`).
/// - `omit_form_data` — Omit widget appearances when true. Defaults to false.
///
/// # Returns
///
/// A base64-encoded PNG string.
///
/// # Errors
///
/// - [`AppError::NotFound`]     — `doc_id` is not currently open.
/// - [`AppError::InvalidInput`] — `page_index` is out of range.
/// - [`AppError::PdfEngine`]    — Rendering failed.
#[tauri::command]
pub fn render_thumbnail(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    page_index: u32,
    max_width: u32,
    omit_form_data: Option<bool>,
) -> AppResult<String> {
    let handle = get_open_document(&state, &doc_id)?;

    let engine = &state.engine;

    let base64_bytes = engine.render_thumbnail(
        &handle,
        page_index,
        max_width,
        omit_form_data.unwrap_or(false),
    )?;
    let data = String::from_utf8(base64_bytes)
        .map_err(|_| AppError::PdfEngine("Thumbnail is not valid UTF-8 base64".to_string()))?;

    log::trace!(
        "render_thumbnail: doc={} page={} max_width={}",
        doc_id,
        page_index,
        max_width
    );

    Ok(data)
}

/// Returns the natural dimensions of a PDF page in PDF points.
///
/// These dimensions are the canonical size before any zoom factor is applied.
/// Use them to calculate canvas dimensions or to convert annotation bounds.
///
/// # Parameters
///
/// - `state`      — Shared application state.
/// - `doc_id`     — UUID string identifying the open document.
/// - `page_index` — Zero-based page index.
///
/// # Returns
///
/// A [`PageDimensions`] with the page's width and height in PDF points.
///
/// # Errors
///
/// - [`AppError::NotFound`]     — `doc_id` is not currently open.
/// - [`AppError::InvalidInput`] — `page_index` is out of range.
/// - [`AppError::PdfEngine`]    — pdfium returned an error.
#[tauri::command]
pub fn get_page_dimensions(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    page_index: u32,
) -> AppResult<PageDimensions> {
    let handle = get_open_document(&state, &doc_id)?;

    let engine = &state.engine;

    let (width, height) = engine.get_page_dimensions(&handle, page_index)?;

    Ok(PageDimensions { width, height })
}

fn calculate_render_pixel_dimensions(width_pts: f32, height_pts: f32, dpi: f32) -> (u32, u32) {
    let scale = dpi / 72.0;
    (
        (width_pts * scale).round() as u32,
        (height_pts * scale).round() as u32,
    )
}

#[cfg(test)]
mod tests {
    use super::calculate_render_pixel_dimensions;

    #[test]
    fn calculate_render_pixel_dimensions_scales_pdf_points_to_pixels() {
        assert_eq!(
            calculate_render_pixel_dimensions(612.0, 792.0, 144.0),
            (1224, 1584)
        );
    }

    #[test]
    fn calculate_render_pixel_dimensions_rounds_fractional_pixels() {
        assert_eq!(
            calculate_render_pixel_dimensions(100.0, 50.0, 96.0),
            (133, 67)
        );
    }
}
