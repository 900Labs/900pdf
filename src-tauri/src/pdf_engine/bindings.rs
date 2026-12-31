use std::env;
use std::path::{Path, PathBuf};

use pdfium_render::prelude::*;

use crate::utils::error::{AppError, AppResult};

const PDFIUM_LIBRARY_PATH_ENV_VARS: [&str; 2] =
    ["NINEHUNDREDPDF_PDFIUM_PATH", "PDFIUM_LIBRARY_PATH"];
const PDFIUM_LIBRARY_DIR_ENV_VARS: [&str; 1] = ["PDFIUM_DYNAMIC_LIB_PATH"];

pub fn new_pdfium() -> AppResult<Pdfium> {
    let library_name = PathBuf::from(Pdfium::pdfium_platform_library_name());
    let mut attempted_locations = Vec::new();

    for candidate in candidate_library_paths(&library_name) {
        if !candidate.is_file() {
            continue;
        }

        match Pdfium::bind_to_library(&candidate) {
            Ok(bindings) => {
                log::info!("pdfium library loaded from {}", candidate.display());
                return Ok(Pdfium::new(bindings));
            }
            Err(error) => {
                attempted_locations.push(format!("{} ({error:?})", candidate.display()));
            }
        }
    }

    match Pdfium::bind_to_system_library() {
        Ok(bindings) => {
            log::info!("pdfium library loaded from the system search path");
            Ok(Pdfium::new(bindings))
        }
        Err(error) => {
            attempted_locations.push(format!("system library search ({error:?})"));

            Err(AppError::PdfEngine(format!(
                "Failed to load pdfium library. Tried: {}",
                attempted_locations.join(" | ")
            )))
        }
    }
}

fn candidate_library_paths(library_name: &Path) -> Vec<PathBuf> {
    let mut candidates = Vec::new();

    for env_var in PDFIUM_LIBRARY_PATH_ENV_VARS {
        if let Some(path) = env::var_os(env_var) {
            push_unique_path(&mut candidates, PathBuf::from(path));
        }
    }

    for env_var in PDFIUM_LIBRARY_DIR_ENV_VARS {
        if let Some(path) = env::var_os(env_var) {
            push_unique_path(&mut candidates, PathBuf::from(path).join(library_name));
        }
    }

    #[cfg(target_os = "linux")]
    if let Some(resource_dir) = linux_bundle_resource_dir() {
        push_unique_path(
            &mut candidates,
            resource_dir
                .join(platform_resource_subdir())
                .join(library_name),
        );
        // Keep support for older bundles with the library directly under pdfium/.
        push_unique_path(
            &mut candidates,
            resource_dir.join("pdfium").join(library_name),
        );
    }

    if let Ok(current_exe) = env::current_exe() {
        if let Some(exe_dir) = current_exe.parent() {
            push_unique_path(
                &mut candidates,
                exe_dir.join(platform_resource_subdir()).join(library_name),
            );
            push_unique_path(&mut candidates, exe_dir.join(library_name));
            push_unique_path(&mut candidates, exe_dir.join("pdfium").join(library_name));

            #[cfg(target_os = "macos")]
            if let Some(contents_dir) = exe_dir.parent() {
                let resources_dir = contents_dir.join("Resources");
                push_unique_path(
                    &mut candidates,
                    resources_dir
                        .join(platform_resource_subdir())
                        .join(library_name),
                );
                push_unique_path(&mut candidates, resources_dir.join(library_name));
                push_unique_path(
                    &mut candidates,
                    resources_dir.join("pdfium").join(library_name),
                );
                push_unique_path(
                    &mut candidates,
                    contents_dir.join("Frameworks").join(library_name),
                );
            }
        }
    }

    // A packaged app must never embed or load libraries from its build checkout.
    #[cfg(debug_assertions)]
    {
        let resources_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("resources");
        push_unique_path(
            &mut candidates,
            resources_dir
                .join(platform_resource_subdir())
                .join(library_name),
        );
        push_unique_path(&mut candidates, resources_dir.join(library_name));
        push_unique_path(
            &mut candidates,
            resources_dir.join("pdfium").join(library_name),
        );
    }

    candidates
}

#[cfg(target_os = "linux")]
fn linux_bundle_resource_dir() -> Option<PathBuf> {
    // The batch CLI runs without a Tauri AppHandle. Use the same resolver as
    // AppHandle::path().resource_dir() and the name Tauri reads from the config.
    let config: tauri::utils::config::Config =
        serde_json::from_str(include_str!("../../tauri.conf.json")).ok()?;
    let package_info = tauri::PackageInfo {
        name: config
            .product_name
            .unwrap_or_else(|| env!("CARGO_PKG_NAME").to_owned()),
        version: env!("CARGO_PKG_VERSION").parse().ok()?,
        authors: env!("CARGO_PKG_AUTHORS"),
        description: env!("CARGO_PKG_DESCRIPTION"),
        crate_name: env!("CARGO_PKG_NAME"),
    };
    tauri::utils::platform::resource_dir(&package_info, &tauri::Env::default()).ok()
}

fn push_unique_path(paths: &mut Vec<PathBuf>, path: PathBuf) {
    if !paths.iter().any(|existing| existing == &path) {
        paths.push(path);
    }
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn platform_resource_subdir() -> &'static str {
    "pdfium/macos-aarch64"
}

#[cfg(all(target_os = "macos", target_arch = "x86_64"))]
fn platform_resource_subdir() -> &'static str {
    "pdfium/macos-x86_64"
}

#[cfg(all(target_os = "windows", target_arch = "x86_64"))]
fn platform_resource_subdir() -> &'static str {
    "pdfium/windows-x86_64"
}

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
fn platform_resource_subdir() -> &'static str {
    "pdfium/linux-x86_64"
}

#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
fn platform_resource_subdir() -> &'static str {
    "pdfium/linux-arm64"
}

#[cfg(not(any(
    all(target_os = "macos", target_arch = "aarch64"),
    all(target_os = "macos", target_arch = "x86_64"),
    all(target_os = "windows", target_arch = "x86_64"),
    all(target_os = "linux", target_arch = "x86_64"),
    all(target_os = "linux", target_arch = "aarch64")
)))]
fn platform_resource_subdir() -> &'static str {
    "pdfium"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_debug_builds_search_the_source_tree() {
        let name = Path::new("renderer-probe");
        let resources = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap()).join("resources");
        let candidates = candidate_library_paths(name);
        for directory in [
            resources.join(platform_resource_subdir()),
            resources.join("pdfium"),
            resources,
        ] {
            assert_eq!(
                candidates.contains(&directory.join(name)),
                cfg!(debug_assertions)
            );
        }
    }
}
