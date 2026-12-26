//! Tauri command modules for the 900PDF application.
//!
//! This module aggregates all `#[tauri::command]` functions organized by their
//! functional domain.  Every function in these sub-modules is registered with
//! Tauri's `.invoke_handler` in [`crate::main`] and callable from TypeScript
//! via `invoke(commandName, args)`.
//!
//! # Command Registry
//!
//! | Module        | Commands |
//! |---------------|----------|
//! | [`file`]      | `open_file`, `close_document`, `save_file`, `get_outline`, `get_recent_files` |
//! | [`render`]    | `render_page`, `render_thumbnail`, `get_page_dimensions` |
//! | [`annotate`]  | `create_annotation`, `update_annotation`, `delete_annotation`, `get_annotations`, `get_review_comments`, `add_annotation_reply`, `export_annotations`, `export_annotations_to_file`, `import_annotations`, `import_annotations_from_file`, review package import/export |
//! | [`edit`]      | `merge_pdfs`, `split_pdf`, `delete_pages`, `rotate_pages`, `reorder_pages` |
//! | [`search`]    | `search_document`, `extract_page_text` |
//! | [`export`]    | `export_page_as_image`, `export_pages_as_image_batch`, `export_text`, `export_text_as_format`, `export_tables_to_csv`, `convert_images_to_pdf`, `convert_text_file_to_pdf`, `optimize_pdf_lossless`, `export_pdf_to_docx` |
//! | [`pdfa`]      | `check_pdfa`, `export_pdfa` |
//! | [`signature_check`] | `inspect_pdf_signatures` |
//! | [`signatures`]| `flatten_pdf` |
//! | [`settings`]  | `get_api_contract_manifest`, `get_all_settings`, `get_setting`, `save_setting`, `reset_settings` |
//! | [`policy`]    | `get_admin_policy_status`, `inspect_plugin_runtime` |
//! | [`bookmarks`] | `add_bookmark`, `get_bookmarks`, `delete_bookmark` |
//!
//! # TypeScript Invocation Pattern
//!
//! ```typescript
//! import { invoke } from '@tauri-apps/api/core';
//!
//! const info = await invoke<DocumentInfo>('open_file', {
//!   path: '/home/user/document.pdf',
//!   password: null,
//! });
//! ```
//!
//! # Error Handling on the Frontend
//!
//! When a command returns an `Err(AppError)`, Tauri surfaces it as a rejected
//! `Promise` with the serialized error object `{ kind: string, message: string }`.
//! The frontend should catch this and display an appropriate message to the user.

pub mod accessibility;
pub mod annotate;
pub(crate) mod annotation_export;
pub mod batch;
pub mod bookmarks;
pub mod compare;
pub mod edit;
pub mod export;
pub mod file;
pub mod forms;
pub mod ocr;
pub(crate) mod output_safety;
pub(crate) mod path_validation;
mod pdf_write;
pub mod pdfa;
pub mod policy;
pub mod protect;
pub mod render;
pub mod search;
pub mod settings;
pub mod signature_check;
pub mod signatures;
mod signed_source;
