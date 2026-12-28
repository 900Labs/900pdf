//! 900PDF — library crate.
//!
//! This crate contains all application logic, split from the thin binary
//! entry point in `main.rs`.  The split allows unit-testing of command
//! handlers and storage logic without spinning up a full Tauri application.
//!
//! # Module Hierarchy
//!
//! ```text
//! ninehundredpdf_lib
//! ├── pdf_engine/          — PDF rendering, text, forms, metadata (wraps pdfium-render)
//! │   ├── renderer.rs      — PdfEngine, DocumentHandle, page rendering
//! │   ├── text.rs          — Text extraction and full-text search
//! │   ├── forms.rs         — AcroForm field read/write and flatten
//! │   └── metadata.rs      — Information dictionary and outline tree
//! ├── commands/            — #[tauri::command] handlers (IPC boundary)
//! │   ├── file.rs          — open_file, close_document, save_file, recent_files
//! │   ├── render.rs        — render_page, render_thumbnail, get_page_dimensions
//! │   ├── annotate.rs      — CRUD for user annotations + export/import
//! │   ├── edit.rs          — merge, split, delete, rotate, reorder pages
//! │   ├── search.rs        — search_document, extract_page_text
//! │   └── export.rs        — export_page_as_image, export_text
//! │   └── bookmarks.rs     — user bookmark CRUD for sidebar navigation
//! ├── storage/             — SQLite persistence (rusqlite)
//! │   ├── db.rs            — Database struct, connection setup, migrations
//! │   ├── annotations.rs   — Annotation CRUD
//! │   ├── bookmarks.rs     — Bookmark CRUD
//! │   └── settings.rs      — Key-value settings store
//! └── utils/               — Cross-cutting helpers
//!     └── error.rs         — AppError enum, AppResult type alias
//! ```
//!
//! # AppState
//!
//! The central state structure that is managed by Tauri and injected into every
//! command handler is defined here as [`AppState`].  It is constructed in
//! [`run`] and passed to `tauri::Builder::manage`.
//!
//! # Thread Safety
//!
//! All shared mutable state is wrapped in `std::sync::Mutex`:
//!
//! - `engine` — The pdfium binding is not `Send`; the mutex serializes access.
//! - `open_documents` — The open-document map is mutated on open and close.
//! - `db` — SQLite connection is `!Send`; the mutex ensures single-threaded use.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use tauri::{Emitter, Listener, Manager};

pub mod commands;
mod desktop_close;
mod desktop_open;
pub mod pdf_engine;
pub mod storage;
pub mod utils;

// ─────────────────────────────────────────────────────────────────────────────
// AppState
// ─────────────────────────────────────────────────────────────────────────────

/// Shared application state managed by Tauri and injected into every command.
///
/// Use `state: tauri::State<'_, AppState>` as the first parameter of any
/// `#[tauri::command]` to gain access to the engine, database, and
/// open-document map.
///
/// Commands share the document map and database across the Tauri runtime. The
/// PDF engine sends native work to its own thread.
///
/// # Locking Order
///
/// To avoid deadlocks, always acquire locks in this order when multiple locks
/// are needed in the same code path:
///
/// 1. Document file-operation lock, when needed
/// 2. `db`
/// 3. `open_documents`
///
/// In practice, most command handlers need only one or two of these locks and
/// should release each as soon as the operation completes.
pub struct AppState {
    /// The shared PDFium worker client.
    pub engine: pdf_engine::PdfEngine,

    /// Map from document UUID to its open [`pdf_engine::DocumentHandle`].
    ///
    /// Entries are inserted by `open_file` and removed by `close_document`.
    /// Commands clone the `Arc` so the map lock can be released before
    /// delegating to the worker or database.
    pub open_documents: Arc<Mutex<HashMap<uuid::Uuid, Arc<pdf_engine::DocumentHandle>>>>,

    /// SQLite database connection.
    ///
    /// Locked for the duration of any database read or write.
    pub db: Arc<Mutex<storage::Database>>,

    /// Application data directory used for lightweight user assets.
    pub app_data_dir: PathBuf,
}

// ─────────────────────────────────────────────────────────────────────────────
// Application entry point
// ─────────────────────────────────────────────────────────────────────────────

/// Initializes all application components and starts the Tauri event loop.
///
/// This function is called from `main.rs` and performs the following steps:
///
/// 1. Initialises `env_logger` for structured log output.
/// 2. Creates the Tauri application builder.
/// 3. Sets up the `setup` hook to:
///    a. Determine the app data directory.
///    b. Open the SQLite database and run migrations.
///    c. Initialize the pdfium engine.
///    d. Register `AppState` as managed state.
/// 4. Registers all `#[tauri::command]` handlers.
/// 5. Handles file-drop events.
/// 6. Runs the Tauri event loop (blocks until the window is closed).
///
/// # Panics
///
/// This function panics (with an informative message) if:
/// - `env_logger` cannot be initialized.
/// - The pdfium library cannot be loaded.
/// - The SQLite database cannot be opened or migrated.
///
/// These are fatal startup errors that cannot be recovered from; panicking is
/// the correct behavior.
pub fn run() {
    // ── Logging ───────────────────────────────────────────────────────────────
    // Use RUST_LOG env var.  Default: debug in dev builds, info in release.
    let default_log_level = if cfg!(debug_assertions) {
        "debug"
    } else {
        "info"
    };

    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or(default_log_level))
        .init();

    log::info!(
        "900PDF v{} starting ({})",
        env!("CARGO_PKG_VERSION"),
        if cfg!(debug_assertions) {
            "debug"
        } else {
            "release"
        }
    );

    // ── Tauri application ─────────────────────────────────────────────────────
    let open_queue = desktop_open::DesktopOpenQueue::default();
    open_queue.enqueue(desktop_open::positional_paths(std::env::args_os()));
    let builder = tauri::Builder::default();
    #[cfg(target_os = "macos")]
    let builder = builder
        .menu(desktop_close::menu)
        .on_menu_event(desktop_close::handle_menu);
    let app = builder
        .manage(open_queue)
        .manage(desktop_close::DesktopCloseGuard::default())
        .on_page_load(|webview, payload| {
            if webview.label() == "main"
                && matches!(payload.event(), tauri::webview::PageLoadEvent::Started)
            {
                desktop_close::reset_guard(webview.app_handle());
            }
        })
        // Register native dialog support.
        .plugin(tauri_plugin_dialog::init())
        // Setup hook: runs once before the first window is shown.
        .setup(|app| {
            // ── Determine the application data directory ──────────────────────
            let app_data_dir = app
                .path()
                .app_data_dir()
                .expect("Failed to resolve app data directory — Tauri path API unavailable");

            log::info!("App data directory: {}", app_data_dir.display());

            // ── Initialize SQLite database ────────────────────────────────────
            let db = storage::Database::new(&app_data_dir)
                .expect("Failed to initialize SQLite database");

            log::info!("SQLite database initialized");

            // ── Initialize the PDF engine (load libpdfium) ────────────────────
            let engine = pdf_engine::PdfEngine::new()
                .expect("Failed to initialize pdfium — ensure libpdfium is installed");

            log::info!("pdfium engine initialized");

            // ── Build AppState and register it with Tauri ─────────────────────
            let state = AppState {
                engine,
                open_documents: Arc::new(Mutex::new(HashMap::new())),
                db: Arc::new(Mutex::new(db)),
                app_data_dir: app_data_dir.clone(),
            };

            app.manage(state);
            desktop_close::install(app);
            #[cfg(target_os = "macos")]
            {
                // Dock Quit goes through AppKit even when no window is focused.
                // Reply to AppKit after the renderer resolves the close request.
                let handle = app.handle().clone();
                if !tao::platform::macos::set_termination_guard(move || {
                    desktop_close::request_close(&handle)
                }) {
                    return Err("macOS termination guard already registered".into());
                }
            }

            log::info!("AppState registered with Tauri");

            let handle = app.handle().clone();
            app.listen("desktop-open-drain", move |_| {
                let paths = handle.state::<desktop_open::DesktopOpenQueue>().drain();
                if !paths.is_empty() {
                    let _ = handle.emit("desktop-open-paths", paths);
                }
            });

            Ok(())
        })
        // ── Register all command handlers ─────────────────────────────────────
        .invoke_handler(tauri::generate_handler![
            // File operations
            commands::file::open_file,
            commands::file::close_document,
            commands::file::ipc::save_file,
            commands::file::get_outline,
            commands::file::get_recent_files,
            // Rendering
            commands::render::render_page,
            commands::render::render_thumbnail,
            commands::render::get_page_dimensions,
            // Accessibility, compliance, and navigation inspection
            commands::accessibility::inspect_pdf_accessibility,
            commands::accessibility::inspect_pdf_tag_tree,
            commands::accessibility::inspect_page_boxes,
            commands::accessibility::measure_pdf_geometry,
            // Annotations
            commands::annotate::create_annotation,
            commands::annotate::create_annotations,
            commands::annotate::update_annotation,
            commands::annotate::delete_annotation,
            commands::annotate::delete_annotations,
            commands::annotate::get_annotations,
            commands::annotate::get_review_comments,
            commands::annotate::add_annotation_reply,
            commands::annotate::export_annotations,
            commands::annotate::export_annotations_to_file,
            commands::annotate::import_annotations,
            commands::annotate::import_annotations_from_file,
            commands::annotate::export_review_package,
            commands::annotate::export_review_package_to_file,
            commands::annotate::export_annotation_summary_csv,
            commands::annotate::import_review_package,
            commands::annotate::import_review_package_from_file,
            // PDF editing
            commands::edit::merge_pdfs,
            commands::edit::split_pdf,
            commands::edit::delete_pages,
            commands::edit::rotate_pages,
            commands::edit::ipc::reorder_pages,
            commands::edit::extract_pages,
            commands::edit::duplicate_pages,
            commands::edit::insert_blank_pages,
            commands::edit::insert_pdf_pages,
            commands::edit::replace_pages_from_pdf,
            commands::edit::crop_pages,
            commands::edit::apply_direct_content_edits,
            commands::edit::apply_direct_object_edits,
            commands::edit::ipc::replace_direct_text,
            commands::edit::edit_direct_page_object,
            commands::edit::inspect_direct_page_objects,
            // Compare
            commands::compare::compare_pdfs,
            // Forms
            commands::forms::get_form_fields,
            commands::forms::save_filled_form,
            // Local signing and flattening
            commands::signatures::flatten_pdf,
            commands::signature_check::ipc::inspect_pdf_signatures,
            // Text search
            commands::search::ipc::search_document,
            commands::search::extract_page_text,
            commands::search::extract_page_text_layer,
            // Optional OCR
            commands::ocr::inspect_ocr_availability,
            commands::ocr::analyze_ocr_pages,
            commands::ocr::ocr_page_text,
            commands::ocr::export_ocr_text,
            commands::ocr::ipc::export_ocr_searchable_pdf,
            commands::ocr::cancel_ocr_searchable_pdf,
            // Protect workflows
            commands::protect::apply_redactions,
            commands::protect::search_redaction_targets,
            commands::protect::inspect_document_metadata,
            commands::protect::update_document_metadata,
            commands::protect::scrub_document_metadata,
            commands::protect::password_protect_pdf,
            commands::protect::remove_pdf_password,
            commands::protect::change_pdf_password,
            // Export
            commands::export::export_page_as_image,
            commands::export::export_pages_as_image_batch,
            commands::export::ipc::export_text,
            commands::export::ipc::export_text_as_format,
            commands::export::ipc::export_tables_to_csv,
            commands::export::ipc::preview_pdf_tables,
            commands::export::ipc::save_reviewed_tables,
            commands::export::convert_images_to_pdf,
            commands::export::convert_text_file_to_pdf,
            commands::export::optimize_pdf_lossless,
            commands::export::ipc::export_pdf_to_docx,
            commands::pdfa::ipc::check_pdfa,
            commands::pdfa::ipc::export_pdfa,
            // Batch queue and CLI-equivalent workflows
            commands::batch::ipc::run_batch_job,
            commands::batch::run_batch_plan,
            // Settings
            commands::settings::get_api_contract_manifest,
            commands::settings::get_all_settings,
            commands::settings::get_setting,
            commands::settings::save_setting,
            commands::settings::reset_settings,
            // Admin policy and plugin manifest inspection
            commands::policy::get_admin_policy_status,
            commands::policy::inspect_plugin_runtime,
            // User bookmarks
            commands::bookmarks::add_bookmark,
            commands::bookmarks::get_bookmarks,
            commands::bookmarks::delete_bookmark,
        ])
        .build(tauri::generate_context!())
        .unwrap_or_else(|error| panic!("Error while building 900PDF application: {error:#}"));
    app.run(|handle, event| {
        if let tauri::RunEvent::WindowEvent {
            label,
            event: tauri::WindowEvent::CloseRequested { api, .. },
            ..
        } = &event
        {
            if label == "main" && desktop_close::request_close(handle) {
                api.prevent_close();
            }
        }
        #[cfg(target_os = "macos")]
        if let tauri::RunEvent::Opened { urls } = event {
            let paths = desktop_open::file_urls(urls);
            if handle
                .state::<desktop_open::DesktopOpenQueue>()
                .enqueue(paths)
            {
                let _ = handle.emit("desktop-open-available", ());
            }
        }
    });
}
