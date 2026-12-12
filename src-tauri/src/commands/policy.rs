//! Admin policy and plugin manifest inspection commands.
//!
//! Sprint 12 keeps this surface deliberately conservative: policies and plugin
//! manifests are read from local disk only, plugin runtime execution is disabled
//! by default, and discovery never evaluates plugin JavaScript.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::utils::error::{AppError, AppResult};
use crate::AppState;

pub const ADMIN_POLICY_FILE_NAME: &str = "admin-policy.json";
pub const PLUGINS_DIR_NAME: &str = "plugins";
pub const PLUGIN_MANIFEST_FILE_NAME: &str = "manifest.json";
pub const ADMIN_POLICY_VERSION: u32 = 1;

const SUPPORTED_PLUGIN_CAPABILITIES: &[&str] = &[
    "document.read",
    "document.write",
    "annotations.read",
    "annotations.write",
    "ui.toolbar",
    "ui.sidebar",
    "ui.menu",
    "storage.read",
    "storage.write",
    "export",
];

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AllowedPathsPolicy {
    pub mode: String,
    pub paths: Vec<String>,
    pub locked: bool,
}

impl Default for AllowedPathsPolicy {
    fn default() -> Self {
        Self {
            mode: "appDataOnly".to_string(),
            paths: Vec::new(),
            locked: true,
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OcrAvailabilityPolicy {
    pub enabled: bool,
    pub locked: bool,
}

impl Default for OcrAvailabilityPolicy {
    fn default() -> Self {
        Self {
            enabled: false,
            locked: true,
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SigningPolicy {
    pub require_signed_releases: bool,
    pub require_signed_plugins: bool,
    pub allow_unsigned_plugins: bool,
    pub locked: bool,
}

impl Default for SigningPolicy {
    fn default() -> Self {
        Self {
            require_signed_releases: true,
            require_signed_plugins: true,
            allow_unsigned_plugins: false,
            locked: true,
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct UpdatePolicy {
    pub mode: String,
    pub automatic_checks: bool,
    pub locked: bool,
}

impl Default for UpdatePolicy {
    fn default() -> Self {
        Self {
            mode: "manualOnly".to_string(),
            automatic_checks: false,
            locked: true,
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PluginPolicy {
    pub runtime_enabled: bool,
    pub execution_allowed: bool,
    pub allowed_plugin_ids: Vec<String>,
    pub allowed_capabilities: Vec<String>,
    pub locked: bool,
}

impl Default for PluginPolicy {
    fn default() -> Self {
        Self {
            runtime_enabled: false,
            execution_allowed: false,
            allowed_plugin_ids: Vec::new(),
            allowed_capabilities: Vec::new(),
            locked: true,
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AdminPolicy {
    #[serde(default = "default_policy_version")]
    pub version: u32,
    #[serde(default)]
    pub managed: bool,
    #[serde(default = "default_network_disabled")]
    pub network_disabled: bool,
    #[serde(default)]
    pub allowed_paths: AllowedPathsPolicy,
    #[serde(default)]
    pub ocr_availability: OcrAvailabilityPolicy,
    #[serde(default)]
    pub signing_policy: SigningPolicy,
    #[serde(default)]
    pub update_policy: UpdatePolicy,
    #[serde(default)]
    pub plugin_policy: PluginPolicy,
}

impl Default for AdminPolicy {
    fn default() -> Self {
        Self {
            version: ADMIN_POLICY_VERSION,
            managed: false,
            network_disabled: true,
            allowed_paths: AllowedPathsPolicy::default(),
            ocr_availability: OcrAvailabilityPolicy::default(),
            signing_policy: SigningPolicy::default(),
            update_policy: UpdatePolicy::default(),
            plugin_policy: PluginPolicy::default(),
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AdminPolicyStatus {
    pub source: String,
    pub path: String,
    pub effective_policy: AdminPolicy,
}

#[derive(Debug, Clone, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct PluginManifestFile {
    id: String,
    name: String,
    version: String,
    description: String,
    author: String,
    license: String,
    #[serde(rename = "900pdf_api_version")]
    ninehundredpdf_api_version: String,
    #[serde(rename = "min_900pdf_version")]
    min_900pdf_version: String,
    main: String,
    #[serde(default)]
    capabilities: Vec<String>,
}

#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PluginManifestSummary {
    pub id: String,
    pub name: String,
    pub version: String,
    pub description: String,
    pub author: String,
    pub license: String,
    pub ninehundredpdf_api_version: String,
    pub min_900pdf_version: String,
    pub main: String,
    pub capabilities: Vec<String>,
}

#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PluginRuntimeEntry {
    pub directory_name: String,
    pub manifest_path: String,
    pub status: String,
    pub explicitly_allowed: bool,
    pub will_execute: bool,
    pub reason: String,
    pub manifest: Option<PluginManifestSummary>,
}

#[derive(Debug, Clone, serde::Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PluginRuntimeInspection {
    pub plugins_dir: String,
    pub runtime_enabled: bool,
    pub execution_allowed: bool,
    pub supported_capabilities: Vec<String>,
    pub entries: Vec<PluginRuntimeEntry>,
}

fn default_policy_version() -> u32 {
    ADMIN_POLICY_VERSION
}

fn default_network_disabled() -> bool {
    true
}

fn policy_path(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join(ADMIN_POLICY_FILE_NAME)
}

fn plugins_dir(app_data_dir: &Path) -> PathBuf {
    app_data_dir.join(PLUGINS_DIR_NAME)
}

fn canonicalize_existing_or_parent(path: &Path) -> AppResult<PathBuf> {
    if path.exists() {
        return fs::canonicalize(path).map_err(|error| {
            AppError::FileSystem(format!(
                "Failed to resolve policy path '{}': {}",
                path.display(),
                error
            ))
        });
    }

    let parent = path.parent().ok_or_else(|| {
        AppError::InvalidInput(format!(
            "Policy path '{}' must have a parent directory",
            path.display()
        ))
    })?;
    let parent = if parent.as_os_str().is_empty() {
        Path::new(".")
    } else {
        parent
    };
    let canonical_parent = fs::canonicalize(parent).map_err(|error| {
        AppError::FileSystem(format!(
            "Failed to resolve policy path parent '{}': {}",
            parent.display(),
            error
        ))
    })?;

    Ok(match path.file_name() {
        Some(file_name) => canonical_parent.join(file_name),
        None => canonical_parent,
    })
}

fn allowed_policy_roots(app_data_dir: &Path, policy: &AdminPolicy) -> AppResult<Vec<PathBuf>> {
    let mut roots = Vec::new();
    roots.push(canonicalize_existing_or_parent(app_data_dir)?);

    if policy.allowed_paths.mode == "explicitAllowlist" {
        for path in &policy.allowed_paths.paths {
            roots.push(canonicalize_existing_or_parent(Path::new(path))?);
        }
    }

    Ok(roots)
}

pub(crate) fn enforce_path_allowed(
    app_data_dir: &Path,
    path: &str,
    purpose: &str,
) -> AppResult<()> {
    check_path_allowed(app_data_dir, purpose, || {
        canonicalize_existing_or_parent(Path::new(path))
    })
}

/// Apply the policy to the exact path the caller resolved for use.
pub(crate) fn enforce_resolved_path_allowed(
    app_data_dir: &Path,
    path: &Path,
    purpose: &str,
) -> AppResult<()> {
    check_path_allowed(app_data_dir, purpose, || Ok(path.to_path_buf()))
}

fn check_path_allowed(
    app_data_dir: &Path,
    purpose: &str,
    resolve_candidate: impl FnOnce() -> AppResult<PathBuf>,
) -> AppResult<()> {
    let status = load_admin_policy_from_dir(app_data_dir)?;
    let policy = status.effective_policy;
    if !policy.managed {
        return Ok(());
    }

    let candidate = resolve_candidate()?;
    let roots = allowed_policy_roots(app_data_dir, &policy)?;
    if roots.iter().any(|root| candidate.starts_with(root)) {
        return Ok(());
    }

    Err(AppError::InvalidInput(format!(
        "Admin policy blocks {} path '{}'; it is outside the allowed path set",
        purpose,
        candidate.display()
    )))
}

pub(crate) fn enforce_ocr_allowed(app_data_dir: &Path) -> AppResult<()> {
    let status = load_admin_policy_from_dir(app_data_dir)?;
    let policy = status.effective_policy;
    if policy.managed && !policy.ocr_availability.enabled {
        return Err(AppError::InvalidInput(
            "OCR is disabled by admin policy".to_string(),
        ));
    }

    Ok(())
}

fn validate_policy(policy: &AdminPolicy) -> AppResult<()> {
    if policy.version != ADMIN_POLICY_VERSION {
        return Err(AppError::InvalidInput(format!(
            "Unsupported admin policy version '{}'",
            policy.version
        )));
    }

    if policy.allowed_paths.mode != "appDataOnly"
        && policy.allowed_paths.mode != "explicitAllowlist"
    {
        return Err(AppError::InvalidInput(format!(
            "Unsupported allowed paths policy mode '{}'",
            policy.allowed_paths.mode
        )));
    }

    if !policy.network_disabled {
        return Err(AppError::InvalidInput(
            "Admin policy cannot enable network access".to_string(),
        ));
    }

    if !policy.signing_policy.require_signed_releases
        || !policy.signing_policy.require_signed_plugins
        || policy.signing_policy.allow_unsigned_plugins
    {
        return Err(AppError::InvalidInput(
            "Admin policy cannot weaken release or plugin signing defaults".to_string(),
        ));
    }

    if policy.update_policy.mode != "manualOnly" && policy.update_policy.mode != "disabled" {
        return Err(AppError::InvalidInput(format!(
            "Unsupported update policy mode '{}'",
            policy.update_policy.mode
        )));
    }

    if policy.update_policy.automatic_checks || policy.update_policy.mode == "automatic" {
        return Err(AppError::InvalidInput(
            "Admin policy cannot enable automatic update checks".to_string(),
        ));
    }

    if policy.plugin_policy.execution_allowed && !policy.plugin_policy.runtime_enabled {
        return Err(AppError::InvalidInput(
            "Plugin execution requires plugin runtime to be enabled".to_string(),
        ));
    }

    for capability in &policy.plugin_policy.allowed_capabilities {
        if !SUPPORTED_PLUGIN_CAPABILITIES.contains(&capability.as_str()) {
            return Err(AppError::InvalidInput(format!(
                "Unsupported plugin policy capability '{}'",
                capability
            )));
        }
    }

    Ok(())
}

pub fn load_admin_policy_from_dir(app_data_dir: &Path) -> AppResult<AdminPolicyStatus> {
    let path = policy_path(app_data_dir);

    if !path.exists() {
        let policy = AdminPolicy::default();
        return Ok(AdminPolicyStatus {
            source: "builtInLockedDefaults".to_string(),
            path: path.to_string_lossy().into_owned(),
            effective_policy: policy,
        });
    }

    let raw = fs::read_to_string(&path)?;
    let mut policy: AdminPolicy = serde_json::from_str(&raw)?;
    policy.managed = true;
    validate_policy(&policy)?;

    Ok(AdminPolicyStatus {
        source: "localPolicyFile".to_string(),
        path: path.to_string_lossy().into_owned(),
        effective_policy: policy,
    })
}

fn validate_non_empty_field(field: &str, value: &str) -> AppResult<()> {
    if value.trim().is_empty() {
        Err(AppError::InvalidInput(format!(
            "Plugin manifest field '{}' cannot be empty",
            field
        )))
    } else {
        Ok(())
    }
}

fn validate_plugin_id(id: &str) -> AppResult<()> {
    validate_non_empty_field("id", id)?;

    let valid_chars = id
        .chars()
        .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '.' || ch == '-');
    if valid_chars && id.contains('.') && !id.starts_with('.') && !id.ends_with('.') {
        Ok(())
    } else {
        Err(AppError::InvalidInput(format!(
            "Plugin id '{}' must be a reverse-domain identifier",
            id
        )))
    }
}

fn validate_relative_manifest_path(field: &str, value: &str) -> AppResult<()> {
    validate_non_empty_field(field, value)?;

    let path = Path::new(value);
    if path.is_absolute() || value.split('/').any(|part| part == "..") {
        return Err(AppError::InvalidInput(format!(
            "Plugin manifest field '{}' must be a relative path inside the plugin directory",
            field
        )));
    }

    Ok(())
}

fn validate_plugin_capabilities(capabilities: &[String]) -> AppResult<()> {
    if capabilities.is_empty() {
        return Err(AppError::InvalidInput(
            "Plugin manifest must request at least one supported capability".to_string(),
        ));
    }

    for capability in capabilities {
        if !SUPPORTED_PLUGIN_CAPABILITIES.contains(&capability.as_str()) {
            return Err(AppError::InvalidInput(format!(
                "Unsupported plugin capability '{}'",
                capability
            )));
        }
    }

    Ok(())
}

fn validate_plugin_manifest(manifest: PluginManifestFile) -> AppResult<PluginManifestSummary> {
    validate_plugin_id(&manifest.id)?;
    validate_non_empty_field("name", &manifest.name)?;
    validate_non_empty_field("version", &manifest.version)?;
    validate_non_empty_field("description", &manifest.description)?;
    validate_non_empty_field("author", &manifest.author)?;
    validate_non_empty_field("license", &manifest.license)?;
    validate_non_empty_field("900pdf_api_version", &manifest.ninehundredpdf_api_version)?;
    validate_non_empty_field("min_900pdf_version", &manifest.min_900pdf_version)?;
    validate_relative_manifest_path("main", &manifest.main)?;
    validate_plugin_capabilities(&manifest.capabilities)?;

    Ok(PluginManifestSummary {
        id: manifest.id,
        name: manifest.name,
        version: manifest.version,
        description: manifest.description,
        author: manifest.author,
        license: manifest.license,
        ninehundredpdf_api_version: manifest.ninehundredpdf_api_version,
        min_900pdf_version: manifest.min_900pdf_version,
        main: manifest.main,
        capabilities: manifest.capabilities,
    })
}

fn load_plugin_manifest(manifest_path: &Path) -> AppResult<PluginManifestSummary> {
    let raw = fs::read_to_string(manifest_path)?;
    let manifest: PluginManifestFile = serde_json::from_str(&raw)?;
    validate_plugin_manifest(manifest)
}

fn policy_allows_manifest(
    policy: &AdminPolicy,
    manifest: &PluginManifestSummary,
) -> (String, bool, String) {
    if !policy.plugin_policy.runtime_enabled {
        return (
            "blockedByRuntime".to_string(),
            false,
            "Plugin runtime is disabled by policy defaults".to_string(),
        );
    }

    if !policy
        .plugin_policy
        .allowed_plugin_ids
        .iter()
        .any(|allowed| allowed == &manifest.id)
    {
        return (
            "blockedByPolicy".to_string(),
            false,
            format!(
                "Plugin '{}' is not in the allowed plugin id list",
                manifest.id
            ),
        );
    }

    let allowed_capabilities: BTreeSet<&str> = policy
        .plugin_policy
        .allowed_capabilities
        .iter()
        .map(String::as_str)
        .collect();
    let denied: Vec<&str> = manifest
        .capabilities
        .iter()
        .map(String::as_str)
        .filter(|capability| !allowed_capabilities.contains(capability))
        .collect();

    if !denied.is_empty() {
        return (
            "blockedByPolicy".to_string(),
            false,
            format!(
                "Plugin requested capabilities outside policy: {}",
                denied.join(", ")
            ),
        );
    }

    if !policy.plugin_policy.execution_allowed {
        return (
            "blockedByPolicy".to_string(),
            false,
            "Plugin execution is not explicitly allowed by policy".to_string(),
        );
    }

    (
        "validatedManifestBlocked".to_string(),
        false,
        "Plugin manifest is allowlisted, but signed-plugin verification and runtime execution are not implemented in this proof of concept"
            .to_string(),
    )
}

fn inspect_plugin_entry(
    policy: &AdminPolicy,
    directory_name: String,
    manifest_path: PathBuf,
) -> PluginRuntimeEntry {
    match load_plugin_manifest(&manifest_path) {
        Ok(manifest) => {
            let (status, explicitly_allowed, reason) = policy_allows_manifest(policy, &manifest);

            PluginRuntimeEntry {
                directory_name,
                manifest_path: manifest_path.to_string_lossy().into_owned(),
                status,
                explicitly_allowed,
                will_execute: false,
                reason,
                manifest: Some(manifest),
            }
        }
        Err(error) => PluginRuntimeEntry {
            directory_name,
            manifest_path: manifest_path.to_string_lossy().into_owned(),
            status: "invalidManifest".to_string(),
            explicitly_allowed: false,
            will_execute: false,
            reason: error.to_string(),
            manifest: None,
        },
    }
}

pub fn inspect_plugin_runtime_from_dir(app_data_dir: &Path) -> AppResult<PluginRuntimeInspection> {
    let policy_status = load_admin_policy_from_dir(app_data_dir)?;
    let policy = policy_status.effective_policy;
    let plugins_dir = plugins_dir(app_data_dir);
    let mut entries = Vec::new();

    if plugins_dir.exists() {
        for entry in fs::read_dir(&plugins_dir)? {
            let entry = entry?;
            let file_type = entry.file_type()?;
            if !file_type.is_dir() {
                continue;
            }

            let directory_name = entry.file_name().to_string_lossy().into_owned();
            let manifest_path = entry.path().join(PLUGIN_MANIFEST_FILE_NAME);
            if manifest_path.exists() {
                entries.push(inspect_plugin_entry(&policy, directory_name, manifest_path));
            }
        }
    }

    entries.sort_by(|left, right| left.directory_name.cmp(&right.directory_name));

    Ok(PluginRuntimeInspection {
        plugins_dir: plugins_dir.to_string_lossy().into_owned(),
        runtime_enabled: policy.plugin_policy.runtime_enabled,
        execution_allowed: policy.plugin_policy.execution_allowed,
        supported_capabilities: SUPPORTED_PLUGIN_CAPABILITIES
            .iter()
            .map(|capability| capability.to_string())
            .collect(),
        entries,
    })
}

/// Returns the effective local admin policy.
#[tauri::command]
pub fn get_admin_policy_status(state: tauri::State<'_, AppState>) -> AppResult<AdminPolicyStatus> {
    load_admin_policy_from_dir(&state.app_data_dir)
}

/// Discovers local plugin manifests and reports whether policy would allow them.
#[tauri::command]
pub fn inspect_plugin_runtime(
    state: tauri::State<'_, AppState>,
) -> AppResult<PluginRuntimeInspection> {
    inspect_plugin_runtime_from_dir(&state.app_data_dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempPolicyDir {
        path: PathBuf,
    }

    impl TempPolicyDir {
        fn new() -> Self {
            let suffix = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("system clock before epoch")
                .as_nanos();
            let path = std::env::temp_dir().join(format!("900pdf-policy-test-{suffix}"));
            fs::create_dir_all(&path).expect("create temp policy dir");
            Self { path }
        }
    }

    impl Drop for TempPolicyDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn write_valid_manifest(root: &Path, plugin_dir: &str, plugin_id: &str) {
        let dir = root.join(PLUGINS_DIR_NAME).join(plugin_dir);
        fs::create_dir_all(&dir).expect("create plugin dir");
        fs::write(
            dir.join(PLUGIN_MANIFEST_FILE_NAME),
            format!(
                r#"{{
  "id": "{plugin_id}",
  "name": "Policy Test Plugin",
  "version": "1.0.0",
  "description": "Exercises policy-gated plugin discovery.",
  "author": "900 Labs",
  "license": "Apache-2.0",
  "900pdf_api_version": "1",
  "min_900pdf_version": "1.0.0",
  "main": "index.js",
  "capabilities": ["document.read", "ui.sidebar"],
  "contributes": {{}}
}}"#
            ),
        )
        .expect("write plugin manifest");
    }

    #[test]
    fn missing_policy_uses_locked_local_defaults() {
        let temp = TempPolicyDir::new();
        let status = load_admin_policy_from_dir(&temp.path).expect("load default policy");

        assert_eq!(status.source, "builtInLockedDefaults");
        assert!(status.effective_policy.network_disabled);
        assert!(!status.effective_policy.plugin_policy.runtime_enabled);
        assert!(!status.effective_policy.plugin_policy.execution_allowed);
        assert!(!status.effective_policy.update_policy.automatic_checks);
    }

    #[test]
    fn policy_file_cannot_enable_network_or_automatic_update_checks() {
        let temp = TempPolicyDir::new();
        fs::write(
            temp.path.join(ADMIN_POLICY_FILE_NAME),
            r#"{
  "version": 1,
  "networkDisabled": false,
  "updatePolicy": { "mode": "automatic", "automaticChecks": true, "locked": true }
}"#,
        )
        .expect("write invalid policy");

        let error = load_admin_policy_from_dir(&temp.path).expect_err("policy should be rejected");
        assert!(error.to_string().contains("network access"));
    }

    #[test]
    fn policy_file_rejects_unknown_modes_and_plugin_capabilities() {
        let temp = TempPolicyDir::new();
        fs::write(
            temp.path.join(ADMIN_POLICY_FILE_NAME),
            r#"{
  "version": 1,
  "networkDisabled": true,
  "allowedPaths": { "mode": "everywhere", "paths": [], "locked": true },
  "pluginPolicy": {
    "runtimeEnabled": true,
    "executionAllowed": true,
    "allowedPluginIds": ["com.example.policy-test"],
    "allowedCapabilities": ["network"],
    "locked": true
  }
}"#,
        )
        .expect("write invalid policy");

        let error = load_admin_policy_from_dir(&temp.path).expect_err("policy should be rejected");
        assert!(error.to_string().contains("allowed paths policy mode"));
    }

    #[test]
    fn managed_policy_rejects_disallowed_paths_and_allows_allowlisted_roots() {
        let temp = TempPolicyDir::new();
        let documents = TempPolicyDir::new();
        // A backslash exercises JSON escaping even on hosts that use '/' as a separator.
        let allowed_root = documents.path.join(r"allowed\documents");
        let blocked_root = documents.path.join("blocked");
        fs::create_dir_all(&allowed_root).expect("create allowed root");
        fs::create_dir_all(&blocked_root).expect("create blocked root");
        let allowed_file = allowed_root.join("source.pdf");
        let blocked_file = blocked_root.join("source.pdf");
        fs::write(&allowed_file, b"%PDF-1.7\n").expect("write allowed file");
        fs::write(&blocked_file, b"%PDF-1.7\n").expect("write blocked file");
        let policy = serde_json::json!({
            "version": ADMIN_POLICY_VERSION,
            "networkDisabled": true,
            "allowedPaths": { "mode": "explicitAllowlist", "paths": [allowed_root], "locked": true }
        });
        fs::write(temp.path.join(ADMIN_POLICY_FILE_NAME), policy.to_string())
            .expect("write policy");

        enforce_path_allowed(&temp.path, allowed_file.to_str().unwrap(), "open")
            .expect("outside path explicitly allowed by the policy");
        let error = enforce_path_allowed(&temp.path, blocked_file.to_str().unwrap(), "open")
            .expect_err("blocked path should be rejected");
        assert!(error.to_string().contains("outside the allowed path set"));

        let allowed_output = fs::canonicalize(&allowed_root).unwrap().join("output.pdf");
        let blocked_output = fs::canonicalize(&blocked_root).unwrap().join("output.pdf");
        enforce_resolved_path_allowed(&temp.path, &allowed_output, "save")
            .expect("new output in the allowed directory should pass");
        let error = enforce_resolved_path_allowed(&temp.path, &blocked_output, "save")
            .expect_err("new output in the blocked directory should fail");
        assert!(error.to_string().contains("outside the allowed path set"));
    }

    #[test]
    fn managed_policy_blocks_ocr_when_disabled() {
        let temp = TempPolicyDir::new();
        fs::write(
            temp.path.join(ADMIN_POLICY_FILE_NAME),
            r#"{
  "version": 1,
  "networkDisabled": true,
  "ocrAvailability": { "enabled": false, "locked": true }
}"#,
        )
        .expect("write policy");

        let error = enforce_ocr_allowed(&temp.path).expect_err("OCR should be blocked");
        assert!(error
            .to_string()
            .contains("OCR is disabled by admin policy"));
    }

    #[test]
    fn plugin_runtime_blocks_manifest_by_default() {
        let temp = TempPolicyDir::new();
        write_valid_manifest(&temp.path, "test-plugin", "com.example.policy-test");

        let inspection =
            inspect_plugin_runtime_from_dir(&temp.path).expect("inspect plugin runtime");

        assert!(!inspection.runtime_enabled);
        assert_eq!(inspection.entries.len(), 1);
        assert_eq!(inspection.entries[0].status, "blockedByRuntime");
        assert!(!inspection.entries[0].explicitly_allowed);
        assert!(!inspection.entries[0].will_execute);
    }

    #[test]
    fn explicit_policy_validates_manifest_but_blocks_without_signature_verification() {
        let temp = TempPolicyDir::new();
        write_valid_manifest(&temp.path, "test-plugin", "com.example.policy-test");
        fs::write(
            temp.path.join(ADMIN_POLICY_FILE_NAME),
            r#"{
  "version": 1,
  "networkDisabled": true,
  "pluginPolicy": {
    "runtimeEnabled": true,
    "executionAllowed": true,
    "allowedPluginIds": ["com.example.policy-test"],
    "allowedCapabilities": ["document.read", "ui.sidebar"],
    "locked": true
  }
}"#,
        )
        .expect("write policy");

        let inspection =
            inspect_plugin_runtime_from_dir(&temp.path).expect("inspect plugin runtime");

        assert!(inspection.runtime_enabled);
        assert!(inspection.execution_allowed);
        assert_eq!(inspection.entries[0].status, "validatedManifestBlocked");
        assert!(!inspection.entries[0].explicitly_allowed);
        assert!(!inspection.entries[0].will_execute);
        assert!(inspection.entries[0]
            .reason
            .contains("signed-plugin verification"));
    }
}
