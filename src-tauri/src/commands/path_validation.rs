//! Shared path validation for command-boundary file arguments.
//!
//! Command handlers should validate caller-provided paths before handing them to
//! Pdfium or the filesystem writer. Keeping these checks in one module prevents
//! PDF edit, export, and annotation backup commands from drifting apart.
//!
//! All validators resolve the real on-disk location with [`std::fs::canonicalize`]
//! (resolving symlinks, relative components, and `..` segments) unconditionally,
//! and return the canonical path so callers operate on the resolved real path.
//! [`crate::commands::policy::enforce_path_allowed`] remains available as an
//! additional optional layer when an admin allowlist policy is present.

use std::fs;
use std::path::{Path, PathBuf};

use crate::utils::error::{AppError, AppResult};

pub(crate) fn validate_pdf_source_path(path: &str) -> AppResult<PathBuf> {
    let file_path = validate_existing_file_path(path, "source file")?;
    validate_extension(&file_path, path, "pdf", "Expected a .pdf file")?;
    Ok(file_path)
}

pub(crate) fn validate_json_source_path(path: &str) -> AppResult<PathBuf> {
    let file_path = validate_existing_file_path(path, "annotation import file")?;
    validate_extension(
        &file_path,
        path,
        "json",
        "Expected an annotation .json file",
    )?;
    Ok(file_path)
}

pub(crate) fn validate_image_source_path(path: &str) -> AppResult<PathBuf> {
    let file_path = validate_existing_file_path(path, "image source file")?;
    validate_extension_in(
        &file_path,
        path,
        &["png", "jpg", "jpeg"],
        "Expected a .png, .jpg, or .jpeg image file",
    )?;
    Ok(file_path)
}

pub(crate) fn validate_text_like_source_path(path: &str) -> AppResult<PathBuf> {
    let file_path = validate_existing_file_path(path, "text conversion source file")?;
    validate_extension_in(
        &file_path,
        path,
        &["txt", "md", "markdown", "html", "htm"],
        "Expected a .txt, .md, .markdown, .html, or .htm text-like file",
    )?;
    Ok(file_path)
}

pub(crate) fn validate_json_output_path(path: &str) -> AppResult<PathBuf> {
    let output_path = validate_output_parent(path)?;
    validate_extension(
        &output_path,
        path,
        "json",
        "Expected an annotation .json file",
    )?;
    Ok(output_path)
}

pub(crate) fn validate_output_parent(path: &str) -> AppResult<PathBuf> {
    let output_path = Path::new(path);
    let parent = output_path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty());

    let canonical = match parent {
        Some(parent) => {
            let canonical_parent = fs::canonicalize(parent).map_err(|_| {
                AppError::FileSystem(format!(
                    "Output directory does not exist: {}",
                    parent.display()
                ))
            })?;
            match output_path.file_name() {
                Some(file_name) => canonical_parent.join(file_name),
                None => canonical_parent,
            }
        }
        None => PathBuf::from(path),
    };

    Ok(canonical)
}

pub(crate) fn validate_output_directory(path: &str) -> AppResult<PathBuf> {
    let canonical = fs::canonicalize(Path::new(path))
        .map_err(|_| AppError::FileSystem(format!("Output directory does not exist: {}", path)))?;
    if !canonical.is_dir() {
        return Err(AppError::FileSystem(format!(
            "Output directory does not exist: {}",
            path
        )));
    }
    Ok(canonical)
}

fn validate_existing_file_path(path: &str, label: &str) -> AppResult<PathBuf> {
    let file_path = fs::canonicalize(path)
        .map_err(|_| AppError::FileSystem(format!("File not found: {}", path)))?;

    if !file_path.is_file() {
        return Err(AppError::InvalidInput(format!(
            "Expected {} to be a file: {}",
            label, path
        )));
    }

    Ok(file_path)
}

fn validate_extension(
    file_path: &Path,
    display_path: &str,
    expected_extension: &str,
    message: &str,
) -> AppResult<()> {
    let extension = file_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    if extension != expected_extension {
        return Err(AppError::InvalidInput(format!(
            "{}, got extension '{}': {}",
            message, extension, display_path
        )));
    }

    Ok(())
}

fn validate_extension_in(
    file_path: &Path,
    display_path: &str,
    expected_extensions: &[&str],
    message: &str,
) -> AppResult<()> {
    let extension = file_path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_lowercase();

    if !expected_extensions
        .iter()
        .any(|expected_extension| extension == *expected_extension)
    {
        return Err(AppError::InvalidInput(format!(
            "{}, got extension '{}': {}",
            message, extension, display_path
        )));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        validate_json_output_path, validate_json_source_path, validate_output_directory,
        validate_output_parent, validate_pdf_source_path,
    };
    use crate::utils::error::AppError;
    use std::fs;
    use std::path::PathBuf;

    fn temp_path(extension: &str) -> PathBuf {
        std::env::temp_dir().join(format!(
            "900pdf-path-validation-{}.{}",
            uuid::Uuid::new_v4(),
            extension
        ))
    }

    #[test]
    fn validate_pdf_source_path_accepts_existing_pdf_case_insensitively() {
        let path = temp_path("PDF");
        fs::write(&path, b"%PDF-1.7\n").expect("test PDF path should be writable");

        let validated = validate_pdf_source_path(path.to_str().unwrap())
            .expect("existing .PDF file should pass validation");

        assert_eq!(validated, fs::canonicalize(&path).unwrap());
        assert!(validated.is_file());
        fs::remove_file(path).expect("test file should be removable");
    }

    #[test]
    fn validate_pdf_source_path_rejects_missing_file() {
        let path = temp_path("pdf");
        let err = validate_pdf_source_path(path.to_str().unwrap())
            .expect_err("missing PDF path should fail");

        match err {
            AppError::FileSystem(message) => assert!(message.contains("File not found")),
            other => panic!("unexpected error variant: {other:?}"),
        }
    }

    #[test]
    fn validate_pdf_source_path_rejects_non_pdf_extension() {
        let path = temp_path("txt");
        fs::write(&path, b"not a pdf").expect("test non-PDF path should be writable");

        let err = validate_pdf_source_path(path.to_str().unwrap())
            .expect_err("non-PDF extension should fail validation");

        match err {
            AppError::InvalidInput(message) => {
                assert!(message.contains("Expected a .pdf file"));
                assert!(message.contains("txt"));
            }
            other => panic!("unexpected error variant: {other:?}"),
        }

        fs::remove_file(path).expect("test file should be removable");
    }

    #[test]
    fn validate_json_paths_enforce_json_extension() {
        let input = temp_path("json");
        let output = temp_path("JSON");
        fs::write(&input, b"[]").expect("test JSON path should be writable");

        assert!(validate_json_source_path(input.to_str().unwrap()).is_ok());
        assert!(validate_json_output_path(output.to_str().unwrap()).is_ok());

        let wrong_extension = temp_path("txt");
        fs::write(&wrong_extension, b"[]").expect("test text path should be writable");
        let err = validate_json_source_path(wrong_extension.to_str().unwrap())
            .expect_err("non-JSON import path should fail validation");

        match err {
            AppError::InvalidInput(message) => {
                assert!(message.contains("Expected an annotation .json file"));
                assert!(message.contains("txt"));
            }
            other => panic!("unexpected error variant: {other:?}"),
        }

        fs::remove_file(input).expect("test JSON path should be removable");
        fs::remove_file(wrong_extension).expect("test text path should be removable");
    }

    #[test]
    fn validate_output_parent_rejects_missing_directory() {
        let path = std::env::temp_dir()
            .join(format!("missing-{}", uuid::Uuid::new_v4()))
            .join("out.pdf");

        let err = validate_output_parent(path.to_str().unwrap())
            .expect_err("missing output directory should fail");

        match err {
            AppError::FileSystem(message) => {
                assert!(message.contains("Output directory does not exist"));
            }
            other => panic!("unexpected error variant: {other:?}"),
        }
    }

    #[cfg(unix)]
    #[test]
    fn validate_pdf_source_path_resolves_symlink_to_pdf_target() {
        use std::os::unix::fs::symlink;

        let target = temp_path("pdf");
        fs::write(&target, b"%PDF-1.7\n").expect("target PDF should be writable");
        let link = temp_path("pdf");
        symlink(&target, &link).expect("symlink should be created");

        let validated = validate_pdf_source_path(link.to_str().unwrap())
            .expect("symlink to a PDF should validate");
        assert_eq!(validated, fs::canonicalize(&target).unwrap());

        fs::remove_file(link).expect("symlink should be removable");
        fs::remove_file(target).expect("target PDF should be removable");
    }

    #[cfg(unix)]
    #[test]
    fn validate_pdf_source_path_rejects_symlink_to_non_pdf_or_missing_target() {
        use std::os::unix::fs::symlink;

        // Symlink whose target is a non-PDF file.
        let txt_target = temp_path("txt");
        fs::write(&txt_target, b"not a pdf").expect("non-PDF target should be writable");
        let pdf_link = temp_path("pdf");
        symlink(&txt_target, &pdf_link).expect("symlink should be created");
        let err = validate_pdf_source_path(pdf_link.to_str().unwrap())
            .expect_err("symlink to non-PDF should be rejected");
        assert!(matches!(err, AppError::InvalidInput(_)));
        fs::remove_file(pdf_link).expect("symlink should be removable");
        fs::remove_file(txt_target).expect("non-PDF target should be removable");

        // Symlink whose target is missing.
        let dangling_target = temp_path("pdf");
        let dangling_link = temp_path("pdf");
        symlink(&dangling_target, &dangling_link).expect("dangling symlink should be created");
        let err = validate_pdf_source_path(dangling_link.to_str().unwrap())
            .expect_err("dangling symlink should be rejected");
        assert!(matches!(err, AppError::FileSystem(_)));
        fs::remove_file(dangling_link).expect("dangling symlink should be removable");
    }

    #[test]
    fn validate_output_directory_canonicalizes_existing_dir() {
        let dir = std::env::temp_dir().join(format!("900pdf-outdir-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&dir).expect("output dir should be creatable");

        let validated = validate_output_directory(dir.to_str().unwrap())
            .expect("existing directory should validate");
        assert_eq!(validated, fs::canonicalize(&dir).unwrap());
        assert!(validated.is_dir());

        fs::remove_dir_all(&dir).expect("output dir should be removable");
    }
}
