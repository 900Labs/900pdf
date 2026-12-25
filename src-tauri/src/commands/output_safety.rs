//! Shared checks and staging for file-producing operations.
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::MutexGuard;

use crate::commands::file::lock_document_file_operation;
use crate::commands::path_validation::validate_output_parent;
use crate::utils::error::{AppError, AppResult};
use crate::AppState;

/// Compare existing filesystem objects, including symbolic and hard links.
pub(crate) fn same_file(a: &Path, b: &Path) -> AppResult<bool> {
    if a == b {
        return Ok(true);
    }
    match (a.try_exists(), b.try_exists()) {
        (Ok(true), Ok(true)) => same_file::is_same_file(a, b).map_err(Into::into),
        (Err(error), _) | (_, Err(error)) => Err(error.into()),
        _ => Ok(false),
    }
}

/// Reject aliases to any input and duplicate output names.
pub(crate) fn check_outputs(outputs: &[PathBuf], inputs: &[PathBuf]) -> AppResult<()> {
    let normalized = outputs
        .iter()
        .map(|path| normalize_output(path))
        .collect::<AppResult<Vec<_>>>()?;
    let mut names = HashSet::new();
    let mut identities = HashSet::new();
    for input in inputs {
        if let Ok(path) = normalize_output(input) {
            names.insert(path);
        }
        if input.try_exists()? {
            identities.insert(same_file::Handle::from_path(input)?);
        }
    }
    for output in &normalized {
        let duplicate_name = !names.insert(output.clone());
        let duplicate_identity =
            output.try_exists()? && !identities.insert(same_file::Handle::from_path(output)?);
        if duplicate_name || duplicate_identity {
            return Err(AppError::InvalidInput(format!(
                "Output '{}' conflicts with an input or another output; choose a different path",
                output.display()
            )));
        }
    }
    Ok(())
}

fn normalize_output(path: &Path) -> AppResult<PathBuf> {
    let path = validate_output_parent(&path.to_string_lossy())?;
    if path.is_absolute() {
        Ok(path)
    } else {
        Ok(std::env::current_dir()?.join(path))
    }
}

/// Hold across a complete GUI operation; internal batch helpers must not re-lock.
pub(crate) struct OutputGuard {
    _lock: MutexGuard<'static, ()>,
    outputs: Vec<PathBuf>,
}

impl OutputGuard {
    pub(crate) fn output(&self, index: usize) -> &Path {
        &self.outputs[index]
    }
    pub(crate) fn output_str(&self, index: usize) -> AppResult<&str> {
        self.output(index).to_str().ok_or_else(|| {
            AppError::InvalidInput("Resolved output path is not representable as text".into())
        })
    }
}

/// Bind an existing leaf symlink to its target once, before checking and writing.
pub(crate) fn resolve_output(path: &Path) -> AppResult<PathBuf> {
    let path = normalize_output(path)?;
    match std::fs::symlink_metadata(&path) {
        Ok(_) => Ok(std::fs::canonicalize(path)?),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(path),
        Err(error) => Err(error.into()),
    }
}

pub(crate) fn guard_outputs(
    state: Option<&AppState>,
    outputs: &[PathBuf],
    inputs: &[PathBuf],
) -> AppResult<OutputGuard> {
    guard_outputs_with_lock(state, outputs, inputs, lock_document_file_operation()?)
}

pub(super) fn guard_outputs_with_lock(
    state: Option<&AppState>,
    outputs: &[PathBuf],
    inputs: &[PathBuf],
    guard: MutexGuard<'static, ()>,
) -> AppResult<OutputGuard> {
    let outputs = outputs
        .iter()
        .map(|path| resolve_output(path))
        .collect::<AppResult<Vec<_>>>()?;
    check_outputs(&outputs, inputs)?;
    if let Some(state) = state {
        check_open_outputs(state, &outputs)?;
    }
    Ok(OutputGuard {
        _lock: guard,
        outputs,
    })
}

/// Called only while the caller owns the document file-operation guard.
pub(crate) fn check_open_outputs(state: &AppState, outputs: &[PathBuf]) -> AppResult<()> {
    let open = state
        .open_documents
        .lock()
        .map_err(|_| AppError::PdfEngine("open_documents mutex was poisoned".into()))?;
    let mut names = HashSet::new();
    let mut identities = HashSet::new();
    for handle in open.values() {
        let path = Path::new(&handle.path);
        if let Ok(name) = normalize_output(path) {
            names.insert(name);
        }
        if path.try_exists()? {
            identities.insert(same_file::Handle::from_path(path)?);
        }
    }
    for output in outputs {
        let same_name = names.contains(&normalize_output(output)?);
        let same_identity =
            output.try_exists()? && identities.contains(&same_file::Handle::from_path(output)?);
        if same_name || same_identity {
            return Err(AppError::InvalidInput(format!(
                "Cannot overwrite an open PDF '{}'; choose a different output",
                output.display()
            )));
        }
    }
    Ok(())
}

/// Publish without replacing a preexisting file, retaining the stage for rollback.
pub(crate) fn publish_no_clobber(stage: &Path, output: &Path) -> AppResult<bool> {
    match std::fs::hard_link(stage, output) {
        Ok(()) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Err(error.into()),
        Err(_) => {
            rename_no_replace(stage, output)?;
            Ok(false)
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn rename_no_replace(stage: &Path, output: &Path) -> std::io::Result<()> {
    use std::{ffi::CString, os::unix::ffi::OsStrExt};
    let from = CString::new(stage.as_os_str().as_bytes()).map_err(|_| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "Invalid staging path")
    })?;
    let to = CString::new(output.as_os_str().as_bytes()).map_err(|_| {
        std::io::Error::new(std::io::ErrorKind::InvalidInput, "Invalid output path")
    })?;
    #[cfg(target_os = "linux")]
    let result = {
        extern "C" {
            fn renameat2(
                oldfd: i32,
                old: *const std::ffi::c_char,
                newfd: i32,
                new: *const std::ffi::c_char,
                flags: u32,
            ) -> i32;
        }
        unsafe { renameat2(-100, from.as_ptr(), -100, to.as_ptr(), 1) }
    };
    #[cfg(target_os = "macos")]
    let result = {
        extern "C" {
            fn renamex_np(
                old: *const std::ffi::c_char,
                new: *const std::ffi::c_char,
                flags: u32,
            ) -> i32;
        }
        unsafe { renamex_np(from.as_ptr(), to.as_ptr(), 4) }
    };
    if result == 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

#[cfg(target_os = "windows")]
fn rename_no_replace(stage: &Path, output: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    extern "system" {
        fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
    }
    let from: Vec<u16> = stage.as_os_str().encode_wide().chain(Some(0)).collect();
    let to: Vec<u16> = output.as_os_str().encode_wide().chain(Some(0)).collect();
    if unsafe { MoveFileExW(from.as_ptr(), to.as_ptr(), 0) } != 0 {
        Ok(())
    } else {
        Err(std::io::Error::last_os_error())
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", target_os = "windows")))]
fn rename_no_replace(_stage: &Path, _output: &Path) -> std::io::Result<()> {
    Err(std::io::Error::new(
        std::io::ErrorKind::Unsupported,
        "Atomic no-replace is not supported on this platform",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aliases_and_normalized_missing_outputs_are_rejected() {
        let dir = std::env::temp_dir().join(format!("900pdf-output-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let input = dir.join("input.pdf");
        let alias = dir.join("alias.pdf");
        std::fs::write(&input, b"input").unwrap();
        std::fs::hard_link(&input, &alias).unwrap();
        assert!(check_outputs(std::slice::from_ref(&alias), std::slice::from_ref(&input)).is_err());
        #[cfg(unix)]
        {
            let link = dir.join("link.pdf");
            std::os::unix::fs::symlink(&input, &link).unwrap();
            assert!(check_outputs(&[link], std::slice::from_ref(&input)).is_err());
        }
        assert!(check_outputs(&[dir.join("future"), dir.join(".").join("future")], &[]).is_err());
        assert_eq!(std::fs::read(&input).unwrap(), b"input");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn native_no_replace_rename_never_overwrites_a_destination() {
        let dir = std::env::temp_dir().join(format!("900pdf-output-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let stage = dir.join("stage");
        let output = dir.join("output");
        std::fs::write(&stage, b"new").unwrap();
        std::fs::write(&output, b"old").unwrap();
        assert!(rename_no_replace(&stage, &output).is_err());
        assert_eq!(std::fs::read(&output).unwrap(), b"old");
        std::fs::remove_file(&output).unwrap();
        rename_no_replace(&stage, &output).unwrap();
        assert_eq!(std::fs::read(&output).unwrap(), b"new");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn resolves_bare_relative_output_to_absolute_current_directory() {
        let name = format!("900pdf-missing-{}.pdf", uuid::Uuid::new_v4());
        let output = resolve_output(Path::new(&name)).unwrap();
        assert!(output.is_absolute());
        assert_eq!(output, std::env::current_dir().unwrap().join(name));
    }

    #[cfg(unix)]
    #[test]
    fn pinned_target_is_not_redirected_by_retargeted_symlink() {
        use std::os::unix::fs::symlink;
        let dir = std::env::temp_dir().join(format!("900pdf-pin-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir(&dir).unwrap();
        let original = dir.join("original");
        let other = dir.join("other");
        let link = dir.join("link");
        std::fs::write(&original, b"old").unwrap();
        std::fs::write(&other, b"other").unwrap();
        symlink(&original, &link).unwrap();
        let guard = guard_outputs(None, std::slice::from_ref(&link), &[]).unwrap();
        std::fs::remove_file(&link).unwrap();
        symlink(&other, &link).unwrap();
        crate::commands::file::stage_pdf_replacement(guard.output(0), |path| {
            std::fs::write(path, b"new")?;
            Ok(())
        })
        .unwrap();
        assert_eq!(std::fs::read(&original).unwrap(), b"new");
        assert_eq!(std::fs::read(&other).unwrap(), b"other");
        drop(guard);

        std::fs::remove_file(&link).unwrap();
        symlink(&original, &link).unwrap();
        let guard = guard_outputs(None, &[link], &[]).unwrap();
        std::fs::remove_file(&original).unwrap();
        symlink(&other, &original).unwrap();
        assert!(
            crate::commands::file::stage_pdf_replacement(guard.output(0), |path| {
                std::fs::write(path, b"unexpected")?;
                Ok(())
            })
            .is_err()
        );
        assert_eq!(std::fs::read(&other).unwrap(), b"other");
        drop(guard);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
