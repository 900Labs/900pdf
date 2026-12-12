//! The PDF engine layer for 900PDF.
//!
//! This module is the primary interface between the Tauri command layer and the
//! underlying `pdfium-render` / `libpdfium` library.  It is organized into four
//! sub-modules, each focused on a distinct aspect of PDF handling:
//!
//! | Sub-module  | Responsibility |
//! |-------------|----------------|
//! | [`renderer`] | Opening documents, rendering pages to PNG, generating thumbnails |
//! | [`text`]     | Extracting selectable text, full-text search with bounding boxes |
//! | [`metadata`] | Reading the information dictionary and the outline tree |
//!
//! # Usage
//!
//! All operations require an open [`renderer::DocumentHandle`], which is
//! produced by [`renderer::PdfEngine::open_document`] and stored in
//! `AppState::open_documents`.
//!
//! ```rust,no_run
//! use ninehundredpdf_lib::pdf_engine::renderer::PdfEngine;
//! use ninehundredpdf_lib::pdf_engine::{text, metadata};
//!
//! let engine = PdfEngine::new().unwrap();
//! let handle = engine.open_document("/path/to/file.pdf", None).unwrap();
//!
//! let page_text = text::extract_text(&handle, 0).unwrap();
//! let meta      = metadata::get_metadata(&handle).unwrap();
//! ```

pub(crate) mod bindings;
pub(crate) mod geometry;
pub mod metadata;
pub mod renderer;
pub mod text;

// Re-export the most commonly used types so callers don't need to dig into
// sub-modules for routine operations.

pub use metadata::{DocumentMetadata, OutlineEntry};
pub use renderer::{DocumentHandle, PdfEngine};
pub use text::{PageTextLayer, PageTextSpan, SearchResult, TextBounds};
