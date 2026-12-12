//! Centralized error handling for the 900PDF application.
//!
//! This module defines [`AppError`], a unified error type that covers all failure
//! modes that can occur in the application — from PDF engine failures to database
//! I/O errors. All Tauri command functions return `AppResult<T>`, which is a type
//! alias for `Result<T, AppError>`.
//!
//! Because Tauri's IPC layer requires errors to be serializable, [`AppError`]
//! implements [`serde::Serialize`] so that error details can be transported across
//! the IPC boundary and surfaced to the TypeScript frontend.
//!
//! # Design Decisions
//!
//! - Each variant carries a human-readable message (`String`) that can be shown
//!   directly in the UI or logged without further processing.
//! - Foreign error types (rusqlite, std::io, pdfium) are converted via `From`
//!   implementations so that `?` propagation works naturally throughout the codebase.
//! - The `Serialize` impl encodes the error as `{ "kind": "...", "message": "..." }`
//!   so the frontend can branch on `kind` for typed error handling.

use serde::Serialize;
use std::fmt;

// ─────────────────────────────────────────────────────────────────────────────
// Primary error type
// ─────────────────────────────────────────────────────────────────────────────

/// The primary error type for the 900PDF application.
///
/// Every public function that can fail returns `AppResult<T>`, which is
/// `Result<T, AppError>`. Each variant corresponds to a distinct failure domain,
/// making it easy to decide at the call-site how a specific error should be
/// handled or surfaced to the user.
///
/// # Variants at a Glance
///
/// | Variant        | Typical Cause |
/// |----------------|---------------|
/// | `PdfEngine`    | libpdfium failure (corrupt file, wrong password, render error) |
/// | `Database`     | rusqlite query or migration failure |
/// | `FileSystem`   | `std::io` failure (file not found, permission denied, disk full) |
/// | `InvalidInput` | Caller-provided data failed validation |
/// | `NotFound`     | A requested resource (document, annotation, …) does not exist |
/// | `Unauthorized` | Password-protected PDF opened without a valid password |
///
/// # Serialization Format
///
/// When serialized by Tauri's IPC, the error appears as:
///
/// ```json
/// { "kind": "PdfEngine", "message": "Failed to render page 3: …" }
/// ```
#[derive(Debug, Clone)]
pub enum AppError {
    /// An error originating from the pdfium-render PDF engine layer.
    ///
    /// This covers rendering failures, corrupt documents, form-field access errors,
    /// and any other condition reported by the underlying libpdfium library.
    PdfEngine(String),

    /// An error from the SQLite storage layer (rusqlite).
    ///
    /// Covers query failures, schema migration issues, constraint violations,
    /// and connection errors.
    Database(String),

    /// An I/O error from the file system.
    ///
    /// Covers missing files, permission errors, disk-full conditions, and any
    /// other `std::io::Error`.
    FileSystem(String),

    /// The caller provided data that failed validation.
    ///
    /// For example: an empty query string, an out-of-range page index, or a
    /// rotation value that is not a multiple of 90.
    InvalidInput(String),

    /// A requested resource was not found.
    ///
    /// For example: a `doc_id` that has not been loaded into the in-memory store,
    /// an annotation ID that does not exist in the database, or a bookmark that
    /// was already deleted.
    NotFound(String),

    /// The PDF is password-protected and the supplied password is incorrect or
    /// missing.
    Unauthorized(String),
}

// ─────────────────────────────────────────────────────────────────────────────
// Display
// ─────────────────────────────────────────────────────────────────────────────

impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AppError::PdfEngine(msg) => write!(f, "PDF engine error: {}", msg),
            AppError::Database(msg) => write!(f, "Database error: {}", msg),
            AppError::FileSystem(msg) => write!(f, "File system error: {}", msg),
            AppError::InvalidInput(msg) => write!(f, "Invalid input: {}", msg),
            AppError::NotFound(msg) => write!(f, "Not found: {}", msg),
            AppError::Unauthorized(msg) => write!(f, "Unauthorized: {}", msg),
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// std::error::Error
// ─────────────────────────────────────────────────────────────────────────────

impl std::error::Error for AppError {}

// ─────────────────────────────────────────────────────────────────────────────
// Serde serialization for Tauri IPC
// ─────────────────────────────────────────────────────────────────────────────

/// Serializes an [`AppError`] as `{ "kind": "...", "message": "..." }`.
///
/// The `kind` field matches the variant name (e.g. `"PdfEngine"`) so that the
/// TypeScript frontend can use it for typed error handling without depending on
/// the exact message text.
impl Serialize for AppError {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;

        let (kind, message) = match self {
            AppError::PdfEngine(m) => ("PdfEngine", m.as_str()),
            AppError::Database(m) => ("Database", m.as_str()),
            AppError::FileSystem(m) => ("FileSystem", m.as_str()),
            AppError::InvalidInput(m) => ("InvalidInput", m.as_str()),
            AppError::NotFound(m) => ("NotFound", m.as_str()),
            AppError::Unauthorized(m) => ("Unauthorized", m.as_str()),
        };

        let mut s = serializer.serialize_struct("AppError", 2)?;
        s.serialize_field("kind", kind)?;
        s.serialize_field("message", message)?;
        s.end()
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// From conversions for foreign error types
// ─────────────────────────────────────────────────────────────────────────────

/// Converts a [`rusqlite::Error`] into an [`AppError::Database`].
///
/// This allows `rusqlite` operations to be propagated with `?` throughout the
/// storage layer without manual wrapping.
impl From<rusqlite::Error> for AppError {
    fn from(err: rusqlite::Error) -> Self {
        AppError::Database(err.to_string())
    }
}

/// Converts a [`std::io::Error`] into an [`AppError::FileSystem`].
///
/// This allows standard I/O operations (file reads, writes, path manipulation)
/// to be propagated with `?` throughout the codebase.
impl From<std::io::Error> for AppError {
    fn from(err: std::io::Error) -> Self {
        AppError::FileSystem(err.to_string())
    }
}

/// Converts a [`pdfium_render::prelude::PdfiumError`] into an [`AppError::PdfEngine`].
///
/// All pdfium-render operations return `Result<T, PdfiumError>`. This conversion
/// allows those results to be propagated with `?` in the PDF engine layer.
impl From<pdfium_render::prelude::PdfiumError> for AppError {
    fn from(err: pdfium_render::prelude::PdfiumError) -> Self {
        // Check for password-related errors first, as they deserve their own variant
        // so the frontend can prompt for a password rather than showing a generic error.
        let message = format!("{:?}", err);
        if message.to_lowercase().contains("password")
            || message.to_lowercase().contains("unauthorized")
            || message.to_lowercase().contains("incorrect_password")
        {
            AppError::Unauthorized(format!(
                "This PDF is password-protected. Please provide the correct password. ({})",
                message
            ))
        } else {
            AppError::PdfEngine(message)
        }
    }
}

/// Converts a [`serde_json::Error`] into an [`AppError::InvalidInput`].
///
/// Used in annotation import/export where JSON parsing can fail on malformed input.
impl From<serde_json::Error> for AppError {
    fn from(err: serde_json::Error) -> Self {
        AppError::InvalidInput(format!("JSON serialization error: {}", err))
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Type alias
// ─────────────────────────────────────────────────────────────────────────────

/// A convenient type alias for `Result<T, AppError>` used throughout the crate.
///
/// Import this in any module that needs to return a fallible result:
///
/// ```ignore
/// use crate::utils::error::AppResult;
///
/// fn frobnicate() -> AppResult<u32> {
///     Ok(42)
/// }
/// ```
pub type AppResult<T> = Result<T, AppError>;

// ─────────────────────────────────────────────────────────────────────────────
// Helper macros
// ─────────────────────────────────────────────────────────────────────────────

/// Creates an [`AppError::NotFound`] with a formatted message.
///
/// # Example
///
/// ```ignore
/// return Err(not_found!("Document with ID '{}' is not loaded", doc_id));
/// ```
#[macro_export]
macro_rules! not_found {
    ($($arg:tt)*) => {
        $crate::utils::error::AppError::NotFound(format!($($arg)*))
    };
}

/// Creates an [`AppError::InvalidInput`] with a formatted message.
///
/// # Example
///
/// ```ignore
/// return Err(invalid_input!("DPI must be between 72 and 600, got {}", dpi));
/// ```
#[macro_export]
macro_rules! invalid_input {
    ($($arg:tt)*) => {
        $crate::utils::error::AppError::InvalidInput(format!($($arg)*))
    };
}

/// Creates an [`AppError::PdfEngine`] with a formatted message.
///
/// # Example
///
/// ```ignore
/// return Err(pdf_error!("Page {} is out of range (document has {} pages)", idx, count));
/// ```
#[macro_export]
macro_rules! pdf_error {
    ($($arg:tt)*) => {
        $crate::utils::error::AppError::PdfEngine(format!($($arg)*))
    };
}

#[cfg(test)]
mod tests {
    use super::AppError;
    use serde_json::json;

    #[test]
    fn serializes_error_kind_and_message_for_ipc() {
        let value = serde_json::to_value(AppError::InvalidInput("bad page".to_string()))
            .expect("AppError should serialize");

        assert_eq!(
            value,
            json!({
                "kind": "InvalidInput",
                "message": "bad page"
            })
        );
    }

    #[test]
    fn displays_errors_with_domain_prefix() {
        let message = AppError::NotFound("missing document".to_string()).to_string();

        assert_eq!(message, "Not found: missing document");
    }
}
