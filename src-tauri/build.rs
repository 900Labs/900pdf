use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    // tauri::generate_context validates `frontendDist` during compilation.
    // Ensure the configured path exists so `cargo check` works before
    // a frontend production build has been run.
    let frontend_dist = ensure_frontend_dist_exists();
    emit_rerun_directives(&frontend_dist);

    // Direct Cargo builds do not run Tauri CLI hooks, but the configured
    // resource directory must exist for tauri-build on a clean checkout.
    fs::create_dir_all("resources/pdfium-bundle")
        .expect("Failed to create PDFium bundle staging directory");
    tauri_build::build()
}

fn ensure_frontend_dist_exists() -> PathBuf {
    let manifest_dir = match std::env::var("CARGO_MANIFEST_DIR") {
        Ok(dir) => dir,
        Err(_) => return PathBuf::from("../build"),
    };

    let frontend_dist = PathBuf::from(manifest_dir).join("../build");
    if frontend_dist.exists() {
        return frontend_dist;
    }

    if fs::create_dir_all(&frontend_dist).is_err() {
        return frontend_dist;
    }

    let placeholder_index = frontend_dist.join("index.html");
    if placeholder_index.exists() {
        return frontend_dist;
    }

    let _ = fs::write(
        &placeholder_index,
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>900PDF</title></head><body></body></html>",
    );

    frontend_dist
}

fn emit_rerun_directives(frontend_dist: &Path) {
    println!("cargo:rerun-if-changed=tauri.conf.json");
    println!("cargo:rerun-if-changed=build.rs");

    if frontend_dist.exists() {
        emit_rerun_for_path(frontend_dist);
    }
}

fn emit_rerun_for_path(path: &Path) {
    println!("cargo:rerun-if-changed={}", path.display());

    let Ok(metadata) = fs::metadata(path) else {
        return;
    };

    if !metadata.is_dir() {
        return;
    }

    let Ok(entries) = fs::read_dir(path) else {
        return;
    };

    for entry in entries.flatten() {
        emit_rerun_for_path(&entry.path());
    }
}
