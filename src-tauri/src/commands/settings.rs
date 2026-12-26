//! Tauri commands for application settings.
//!
//! These commands expose the SQLite-backed key-value settings store to the
//! frontend so user preferences can be loaded and updated via IPC.

use std::collections::HashMap;

use crate::storage::settings;
use crate::utils::error::{AppError, AppResult};
use crate::AppState;

const API_COMMAND_CONTRACT_VERSION: u32 = 10;
const API_PDF_CONTRACT_VERSION: u32 = 11;
const API_RUNTIME_PROTOCOL_VERSION: u32 = 1;

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ApiContractManifest {
    pub command_contract_version: u32,
    pub pdf_contract_version: u32,
    pub runtime_protocol_version: u32,
}

/// Returns backend API contract metadata used for frontend wire compatibility checks.
#[tauri::command]
pub fn get_api_contract_manifest() -> ApiContractManifest {
    ApiContractManifest {
        command_contract_version: API_COMMAND_CONTRACT_VERSION,
        pdf_contract_version: API_PDF_CONTRACT_VERSION,
        runtime_protocol_version: API_RUNTIME_PROTOCOL_VERSION,
    }
}

/// Returns all settings as a key-value map.
#[tauri::command]
pub fn get_all_settings(state: tauri::State<'_, AppState>) -> AppResult<HashMap<String, String>> {
    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Database("Database mutex was poisoned".to_string()))?;

    settings::get_all_settings(&db)
}

/// Returns a single setting value by key, or `None` if the key is not present.
#[tauri::command]
pub fn get_setting(state: tauri::State<'_, AppState>, key: String) -> AppResult<Option<String>> {
    let key = settings::validate_setting_key(&key)?;
    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Database("Database mutex was poisoned".to_string()))?;

    settings::get_setting(&db, key)
}

/// Saves or updates a single setting.
#[tauri::command]
pub fn save_setting(
    state: tauri::State<'_, AppState>,
    key: String,
    value: String,
) -> AppResult<()> {
    let key = settings::validate_setting_key(&key)?;
    settings::validate_setting_value(key, &value)?;
    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Database("Database mutex was poisoned".to_string()))?;

    settings::set_setting(&db, key, &value)
}

/// Resets settings to factory defaults.
#[tauri::command]
pub fn reset_settings(state: tauri::State<'_, AppState>) -> AppResult<()> {
    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Database("Database mutex was poisoned".to_string()))?;

    db.conn.execute("DELETE FROM settings", [])?;

    for (key, value) in settings::DEFAULT_SETTING_VALUES {
        settings::set_setting(&db, key, value)?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifest_advertises_the_unicode_replacement_contract() {
        let manifest = serde_json::to_value(get_api_contract_manifest()).unwrap();
        assert_eq!(
            manifest,
            serde_json::json!({
                "commandContractVersion": 10,
                "pdfContractVersion": 11,
                "runtimeProtocolVersion": 1,
            })
        );
    }
}
