// Prevents an additional console window from appearing on Windows in release mode.
// This attribute must appear on the very first line of main.rs.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

//! 900PDF — Tauri v2 application entry point.
//!
//! This file is the Rust binary entry point.  It:
//!
//! 1. Sets up `env_logger` for structured console logging.
//! 2. Initializes the [`pdf_engine::renderer::PdfEngine`] (loads libpdfium).
//! 3. Opens (or creates) the SQLite database via [`storage::db::Database`].
//! 4. Constructs the shared [`AppState`] and registers it with Tauri.
//! 5. Registers all Tauri command handlers.
//! 6. Registers a file-drop event handler so PDFs can be opened by dragging
//!    them onto the window.
//! 7. Boots the Tauri event loop.
//!
//! # Library crate split
//!
//! Tauri v2 recommends splitting the application into a binary crate (`main.rs`)
//! and a library crate (`lib.rs`).  All business logic lives in the library
//! (`ninehundredpdf_lib`) so it can be unit-tested without starting a full Tauri
//! application.  This file is kept thin — it only wires together the components
//! defined in the library.
//!
//! # Logging
//!
//! Log level is controlled by the `RUST_LOG` environment variable.  In
//! development builds the default level is `debug`; in release builds it is
//! `info`.  Examples:
//!
//! ```sh
//! RUST_LOG=900pdf=debug,pdfium_render=warn ./900PDF
//! RUST_LOG=trace ./900PDF   # verbose — includes pdfium internals
//! ```

// Re-export the library crate's public API.  All modules live in lib.rs / the
// library crate target; main.rs is just the thin binary glue layer.
use ninehundredpdf_lib::{commands::batch::try_run_cli, run};

fn main() {
    let args: Vec<_> = std::env::args_os().collect();
    if args.get(1).is_some_and(|arg| arg == "batch") {
        let Some(args) = args
            .into_iter()
            .map(|arg| arg.into_string().ok())
            .collect::<Option<Vec<_>>>()
        else {
            eprintln!("Batch arguments must be valid Unicode");
            std::process::exit(2);
        };
        if let Some(exit_code) = try_run_cli(args) {
            std::process::exit(exit_code);
        }
    }

    run();
}
