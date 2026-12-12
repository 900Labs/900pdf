//! Application settings persistence as a key-value store.
//!
//! Settings are stored in the `settings` table of the SQLite database (see
//! [`super::db`]).  Each row maps a string key to a string value.  All
//! values are stored as UTF-8 text; it is the caller's responsibility to parse
//! numeric or boolean values.
//!
//! # Default Settings
//!
//! The following keys are seeded during schema migration and are always present
//! (they are created with `INSERT OR IGNORE`, so user customizations survive
//! application upgrades):
//!
//! | Key                | Default      | Description |
//! |--------------------|--------------|-------------|
//! | `theme`            | `system`     | UI color scheme: `light`, `dark`, or `system` |
//! | `default_zoom_mode`| `fit-width`  | Initial zoom mode: `fit-width`, `fit-page`, or `custom` |
//! | `default_zoom_level`| `1.0`       | Custom zoom multiplier |
//! | `sidebar_visible`  | `true`       | Whether the sidebar is shown on startup |
//! | `language`         | `en`         | UI language code (IETF BCP 47) |
//! | `recent_files_max` | `20`         | Maximum number of entries in the recent files list |
//!
//! # Usage Pattern
//!
//! ```ignore
//! use crate::storage::{db::Database, settings};
//!
//! // Read a single setting with a fallback default.
//! let theme = settings::get_setting(&db, "theme")?
//!     .unwrap_or_else(|| "system".to_string());
//!
//! // Write a setting.
//! settings::set_setting(&db, "theme", "dark")?;
//!
//! // Read all settings at once (e.g., for the settings screen).
//! let all = settings::get_all_settings(&db)?;
//! ```

use std::collections::HashMap;

use rusqlite::params;

use crate::storage::db::Database;
use crate::utils::error::{AppError, AppResult};

// ─────────────────────────────────────────────────────────────────────────────
// Well-known key constants
// ─────────────────────────────────────────────────────────────────────────────

/// Settings key for the color theme (`"light"`, `"dark"`, or `"system"`).
pub const SETTING_THEME: &str = "theme";

/// Legacy settings key from the pre-split zoom preference.
///
/// New IPC callers use [`SETTING_DEFAULT_ZOOM_MODE`] and
/// [`SETTING_DEFAULT_ZOOM_LEVEL`]. Keep this constant so older databases can be
/// read/migrated deliberately instead of treating the string as arbitrary input.
pub const SETTING_DEFAULT_ZOOM: &str = "default_zoom";

/// Settings key for the default zoom mode (`"fit-width"`, `"fit-page"`, `"custom"`).
pub const SETTING_DEFAULT_ZOOM_MODE: &str = "default_zoom_mode";

/// Settings key for the default custom zoom level (`"1.0"` = 100%).
pub const SETTING_DEFAULT_ZOOM_LEVEL: &str = "default_zoom_level";

/// Settings key controlling whether the sidebar is visible on startup
/// (`"true"` or `"false"`).
pub const SETTING_SIDEBAR_VISIBLE: &str = "sidebar_visible";

/// Settings key for the sidebar width in pixels.
pub const SETTING_SIDEBAR_WIDTH: &str = "sidebar_width";

/// Settings key for the UI display language (IETF BCP 47 tag, e.g. `"en"`, `"fr"`).
pub const SETTING_LANGUAGE: &str = "language";

/// Settings key for the maximum number of entries kept in the recent files list.
/// Stored as a decimal integer string.
pub const SETTING_RECENT_FILES_MAX: &str = "recent_files_max";

/// Settings key for viewer scroll mode (`"continuous"` or `"single-page"`).
pub const SETTING_SCROLL_MODE: &str = "scroll_mode";

/// Settings key controlling page number overlays (`"true"` or `"false"`).
pub const SETTING_SHOW_PAGE_NUMBERS: &str = "show_page_numbers";

/// Settings key controlling smooth scrolling (`"true"` or `"false"`).
pub const SETTING_SMOOTH_SCROLL: &str = "smooth_scroll";

/// Settings key controlling high-quality rendering (`"true"` or `"false"`).
pub const SETTING_HIGH_QUALITY_RENDER: &str = "high_quality_render";

/// Public settings keys accepted through the Tauri IPC settings commands.
pub const SUPPORTED_SETTING_KEYS: &[&str] = &[
    SETTING_THEME,
    SETTING_LANGUAGE,
    SETTING_DEFAULT_ZOOM_MODE,
    SETTING_DEFAULT_ZOOM_LEVEL,
    SETTING_SIDEBAR_VISIBLE,
    SETTING_SIDEBAR_WIDTH,
    SETTING_RECENT_FILES_MAX,
    SETTING_SCROLL_MODE,
    SETTING_SHOW_PAGE_NUMBERS,
    SETTING_SMOOTH_SCROLL,
    SETTING_HIGH_QUALITY_RENDER,
];

/// Factory defaults for public settings.
pub const DEFAULT_SETTING_VALUES: &[(&str, &str)] = &[
    (SETTING_THEME, "system"),
    (SETTING_LANGUAGE, "en"),
    (SETTING_DEFAULT_ZOOM_MODE, "fit-width"),
    (SETTING_DEFAULT_ZOOM_LEVEL, "1.0"),
    (SETTING_SIDEBAR_VISIBLE, "true"),
    (SETTING_SIDEBAR_WIDTH, "260"),
    (SETTING_RECENT_FILES_MAX, "20"),
    (SETTING_SCROLL_MODE, "continuous"),
    (SETTING_SHOW_PAGE_NUMBERS, "true"),
    (SETTING_SMOOTH_SCROLL, "true"),
    (SETTING_HIGH_QUALITY_RENDER, "false"),
];

const THEME_VALUES: &[&str] = &["light", "dark", "system"];
const LOCALE_VALUES: &[&str] = &["en", "fr", "es", "ar", "sw", "hi"];
const DEFAULT_ZOOM_MODE_VALUES: &[&str] = &["fit-width", "fit-page", "custom"];
const SCROLL_MODE_VALUES: &[&str] = &["continuous", "single-page"];
const BOOLEAN_VALUES: &[&str] = &["true", "false"];

/// Returns whether `key` is a public setting key accepted through IPC.
pub fn is_supported_setting_key(key: &str) -> bool {
    SUPPORTED_SETTING_KEYS.contains(&key)
}

/// Validates that `key` is a public setting key accepted through IPC.
pub fn validate_setting_key(key: &str) -> AppResult<&str> {
    if is_supported_setting_key(key) {
        Ok(key)
    } else {
        Err(AppError::InvalidInput(format!(
            "Unsupported setting key '{}'",
            key
        )))
    }
}

fn validate_one_of(key: &str, value: &str, allowed: &[&str]) -> AppResult<()> {
    if allowed.contains(&value) {
        Ok(())
    } else {
        Err(AppError::InvalidInput(format!(
            "Unsupported value '{}' for setting key '{}'",
            value, key
        )))
    }
}

fn validate_finite_number_range(key: &str, value: &str, min: f64, max: f64) -> AppResult<()> {
    let parsed = value.parse::<f64>().map_err(|_| {
        AppError::InvalidInput(format!(
            "Setting key '{}' requires a finite numeric value",
            key
        ))
    })?;

    if parsed.is_finite() && parsed >= min && parsed <= max {
        Ok(())
    } else {
        Err(AppError::InvalidInput(format!(
            "Setting key '{}' value must be between {} and {}",
            key, min, max
        )))
    }
}

fn validate_integer_range(key: &str, value: &str, min: i64, max: i64) -> AppResult<()> {
    let parsed = value.parse::<i64>().map_err(|_| {
        AppError::InvalidInput(format!("Setting key '{}' requires an integer value", key))
    })?;

    if parsed >= min && parsed <= max {
        Ok(())
    } else {
        Err(AppError::InvalidInput(format!(
            "Setting key '{}' value must be between {} and {}",
            key, min, max
        )))
    }
}

fn validate_min_integer(key: &str, value: &str, min: i64) -> AppResult<()> {
    let parsed = value.parse::<i64>().map_err(|_| {
        AppError::InvalidInput(format!("Setting key '{}' requires an integer value", key))
    })?;

    if parsed >= min {
        Ok(())
    } else {
        Err(AppError::InvalidInput(format!(
            "Setting key '{}' value must be at least {}",
            key, min
        )))
    }
}

/// Validates that `value` is accepted for the public setting `key`.
pub fn validate_setting_value(key: &str, value: &str) -> AppResult<()> {
    validate_setting_key(key)?;

    match key {
        SETTING_THEME => validate_one_of(key, value, THEME_VALUES),
        SETTING_LANGUAGE => validate_one_of(key, value, LOCALE_VALUES),
        SETTING_DEFAULT_ZOOM_MODE => validate_one_of(key, value, DEFAULT_ZOOM_MODE_VALUES),
        SETTING_DEFAULT_ZOOM_LEVEL => validate_finite_number_range(key, value, 0.1, 10.0),
        SETTING_SIDEBAR_VISIBLE
        | SETTING_SHOW_PAGE_NUMBERS
        | SETTING_SMOOTH_SCROLL
        | SETTING_HIGH_QUALITY_RENDER => validate_one_of(key, value, BOOLEAN_VALUES),
        SETTING_SIDEBAR_WIDTH => validate_integer_range(key, value, 180, 480),
        SETTING_RECENT_FILES_MAX => validate_min_integer(key, value, 1),
        SETTING_SCROLL_MODE => validate_one_of(key, value, SCROLL_MODE_VALUES),
        _ => Err(AppError::InvalidInput(format!(
            "Unsupported setting key '{}'",
            key
        ))),
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Public API
// ─────────────────────────────────────────────────────────────────────────────

/// Reads a single setting value by its key.
///
/// # Parameters
///
/// - `db`  — A reference to the open database.
/// - `key` — The setting key to look up.
///
/// # Returns
///
/// - `Ok(Some(value))` — The key exists; returns its value string.
/// - `Ok(None)`        — The key does not exist.
/// - `Err(_)`          — A database error occurred.
///
/// # Errors
///
/// Returns [`AppError::Database`] on query failure.
pub fn get_setting(db: &Database, key: &str) -> AppResult<Option<String>> {
    let result: Option<String> = db
        .conn
        .query_row(
            "SELECT value FROM settings WHERE key = ?1",
            params![key],
            |row| row.get(0),
        )
        .ok();

    Ok(result)
}

/// Writes (or updates) a setting value.
///
/// Uses `INSERT OR REPLACE` semantics: if the key already exists, its value is
/// overwritten.
///
/// # Parameters
///
/// - `db`    — A reference to the open database.
/// - `key`   — The setting key.
/// - `value` — The new value to store.
///
/// # Errors
///
/// Returns [`AppError::Database`] on failure.
pub fn set_setting(db: &Database, key: &str, value: &str) -> AppResult<()> {
    db.conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2) ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;

    log::debug!("Setting '{}' = '{}'", key, value);
    Ok(())
}

/// Reads all settings as a `HashMap<String, String>`.
///
/// Useful for the settings page, which needs to display every key-value pair.
///
/// # Parameters
///
/// - `db` — A reference to the open database.
///
/// # Returns
///
/// A `HashMap` where each entry is one row from the `settings` table.
///
/// # Errors
///
/// Returns [`AppError::Database`] on query failure.
pub fn get_all_settings(db: &Database) -> AppResult<HashMap<String, String>> {
    let mut stmt = db
        .conn
        .prepare("SELECT key, value FROM settings ORDER BY key ASC")?;

    let pairs: HashMap<String, String> = stmt
        .query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })?
        .filter_map(|r| r.ok())
        .filter(|(key, _)| is_supported_setting_key(key))
        .collect();

    Ok(pairs)
}

/// Reads a boolean setting, falling back to a default if the key is absent
/// or the stored value is not a recognized boolean string.
///
/// Recognized truthy values: `"true"`, `"yes"`, `"on"`, `"1"`.
/// All other values (including `"false"`, `"no"`, `"0"`) map to `false`.
///
/// # Parameters
///
/// - `db`      — A reference to the open database.
/// - `key`     — The setting key.
/// - `default` — Value to return if the key is missing.
///
/// # Errors
///
/// Returns [`AppError::Database`] on query failure.
pub fn get_bool_setting(db: &Database, key: &str, default: bool) -> AppResult<bool> {
    let value = get_setting(db, key)?;
    Ok(match value {
        None => default,
        Some(v) => matches!(v.to_lowercase().as_str(), "true" | "yes" | "on" | "1"),
    })
}

/// Reads an integer setting, falling back to a default if the key is absent
/// or the stored value cannot be parsed as an integer.
///
/// # Parameters
///
/// - `db`      — A reference to the open database.
/// - `key`     — The setting key.
/// - `default` — Value to return if the key is missing or non-numeric.
///
/// # Errors
///
/// Returns [`AppError::Database`] on query failure.
pub fn get_int_setting(db: &Database, key: &str, default: i64) -> AppResult<i64> {
    let value = get_setting(db, key)?;
    Ok(match value {
        None => default,
        Some(v) => v.trim().parse::<i64>().unwrap_or(default),
    })
}

/// Deletes a setting by key.
///
/// Deleting a default setting means it will no longer exist in the database.
/// Callers should use [`get_setting`] with their own application-level default
/// rather than re-seeding after deletion.
///
/// # Parameters
///
/// - `db`  — A reference to the open database.
/// - `key` — The setting key to delete.
///
/// # Errors
///
/// - [`AppError::NotFound`] — The key does not exist.
/// - [`AppError::Database`] — The DELETE failed.
pub fn delete_setting(db: &Database, key: &str) -> AppResult<()> {
    let rows_changed = db
        .conn
        .execute("DELETE FROM settings WHERE key = ?1", params![key])?;

    if rows_changed == 0 {
        return Err(AppError::NotFound(format!(
            "Setting key '{}' does not exist",
            key
        )));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        is_supported_setting_key, validate_setting_key, validate_setting_value,
        DEFAULT_SETTING_VALUES, SETTING_DEFAULT_ZOOM, SETTING_DEFAULT_ZOOM_LEVEL,
        SETTING_DEFAULT_ZOOM_MODE, SETTING_HIGH_QUALITY_RENDER, SETTING_LANGUAGE,
        SETTING_RECENT_FILES_MAX, SETTING_SCROLL_MODE, SETTING_SHOW_PAGE_NUMBERS,
        SETTING_SIDEBAR_VISIBLE, SETTING_SIDEBAR_WIDTH, SETTING_SMOOTH_SCROLL, SETTING_THEME,
        SUPPORTED_SETTING_KEYS,
    };
    use crate::utils::error::AppError;

    #[test]
    fn supported_setting_keys_match_public_frontend_contract() {
        assert_eq!(
            SUPPORTED_SETTING_KEYS,
            &[
                SETTING_THEME,
                SETTING_LANGUAGE,
                SETTING_DEFAULT_ZOOM_MODE,
                SETTING_DEFAULT_ZOOM_LEVEL,
                SETTING_SIDEBAR_VISIBLE,
                SETTING_SIDEBAR_WIDTH,
                SETTING_RECENT_FILES_MAX,
                SETTING_SCROLL_MODE,
                SETTING_SHOW_PAGE_NUMBERS,
                SETTING_SMOOTH_SCROLL,
                SETTING_HIGH_QUALITY_RENDER,
            ]
        );
        assert!(!is_supported_setting_key(SETTING_DEFAULT_ZOOM));
    }

    #[test]
    fn validate_setting_key_rejects_unknown_keys() {
        assert_eq!(validate_setting_key(SETTING_THEME).unwrap(), SETTING_THEME);

        let err = validate_setting_key("unsupported_key").expect_err("unknown key should fail");
        match err {
            AppError::InvalidInput(message) => {
                assert!(message.contains("Unsupported setting key"));
                assert!(message.contains("unsupported_key"));
            }
            other => panic!("unexpected error variant: {other:?}"),
        }
    }

    #[test]
    fn reset_defaults_only_use_supported_public_keys() {
        for (key, _) in DEFAULT_SETTING_VALUES {
            assert!(is_supported_setting_key(key), "{key} should be supported");
        }
    }

    #[test]
    fn validate_setting_value_accepts_supported_values() {
        for (key, value) in DEFAULT_SETTING_VALUES {
            validate_setting_value(key, value)
                .unwrap_or_else(|error| panic!("{key}={value} should be valid: {error:?}"));
        }

        assert!(validate_setting_value(SETTING_THEME, "dark").is_ok());
        assert!(validate_setting_value(SETTING_LANGUAGE, "sw").is_ok());
        assert!(validate_setting_value(SETTING_DEFAULT_ZOOM_LEVEL, "2.5").is_ok());
        assert!(validate_setting_value(SETTING_SIDEBAR_WIDTH, "480").is_ok());
        assert!(validate_setting_value(SETTING_RECENT_FILES_MAX, "1").is_ok());
        assert!(validate_setting_value(SETTING_SCROLL_MODE, "single-page").is_ok());
    }

    #[test]
    fn validate_setting_value_rejects_invalid_values() {
        for (key, value) in [
            (SETTING_THEME, "blue"),
            (SETTING_LANGUAGE, "sv-SE"),
            (SETTING_DEFAULT_ZOOM_MODE, "page-width"),
            (SETTING_DEFAULT_ZOOM_LEVEL, "0.05"),
            (SETTING_SIDEBAR_VISIBLE, "yes"),
            (SETTING_SIDEBAR_WIDTH, "120"),
            (SETTING_RECENT_FILES_MAX, "0"),
            (SETTING_SCROLL_MODE, "paged"),
            (SETTING_SHOW_PAGE_NUMBERS, "1"),
            (SETTING_SMOOTH_SCROLL, "no"),
            (SETTING_HIGH_QUALITY_RENDER, "TRUE"),
        ] {
            let err = match validate_setting_value(key, value) {
                Ok(()) => panic!("{key}={value} should be rejected"),
                Err(err) => err,
            };
            match err {
                AppError::InvalidInput(message) => {
                    assert!(message.contains(key));
                }
                other => panic!("unexpected error variant: {other:?}"),
            }
        }
    }
}
