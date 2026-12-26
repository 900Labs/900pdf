//! Inspect signatures in an open PDF's saved bytes using an optional offline verifier.
mod revisions;
mod runner;

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;
use std::sync::Mutex;

use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::commands::file::{get_open_document, lock_document_file_operation};
use crate::commands::policy::enforce_path_allowed;
use crate::pdf_engine::{metadata, renderer::document_id_from_bytes, DocumentHandle};
use crate::utils::error::{AppError, AppResult};
use crate::AppState;

const MAX_PDF_BYTES: u64 = 128 * 1024 * 1024;
const MAX_SIGNATURES: usize = 8;
static SIGNATURE_CHECK_LOCK: Mutex<()> = Mutex::new(());

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SignatureCheckResult {
    pub status: SignatureCheckStatus,
    pub signatures: Vec<SignatureFinding>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SignatureCheckStatus {
    Unsigned,
    Unsupported,
    Unavailable,
    Failed,
    Checked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SignatureFinding {
    pub integrity: SignatureIntegrity,
    pub coverage: SignatureCoverage,
    pub certificate: CertificateStatus,
    pub trust: SignatureTrust,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SignatureIntegrity {
    Valid,
    Invalid,
    Unsupported,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SignatureCoverage {
    EntireFile,
    EarlierRevision,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum CertificateStatus {
    Current,
    Expired,
    NotYetValid,
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum SignatureTrust {
    Pinned,
    Untrusted,
    NotChecked,
}

impl SignatureCheckResult {
    fn status(status: SignatureCheckStatus) -> Self {
        Self {
            status,
            signatures: Vec::new(),
        }
    }
}

pub fn inspect_pdf_signatures(
    state: tauri::State<'_, AppState>,
    doc_id: String,
) -> AppResult<SignatureCheckResult> {
    let _job = SIGNATURE_CHECK_LOCK
        .lock()
        .map_err(|_| AppError::PdfEngine("Could not start the signature check.".into()))?;
    let handle = get_open_document(&state, &doc_id).map_err(|_| source_changed())?;
    check_source_policy(&state, &handle)?;
    let bytes = load_source(&handle)?;
    let original = Sha256::digest(&bytes);
    let result = match handle.with_document(|doc| Ok(metadata::is_protected(doc))) {
        Ok(false) => inspect_bytes(&state.app_data_dir, bytes),
        Ok(true) => SignatureCheckResult::status(SignatureCheckStatus::Unsupported),
        Err(_) => SignatureCheckResult::status(SignatureCheckStatus::Failed),
    };

    let _file_operation = lock_document_file_operation()?;
    check_source_policy(&state, &handle)?;
    let current = get_open_document(&state, &doc_id).map_err(|_| source_changed())?;
    if current.content_id != handle.content_id
        || current.path != handle.path
        || fingerprint(Path::new(&handle.path)) != Some(original.into())
    {
        return Err(source_changed());
    }
    Ok(result)
}

fn inspect_bytes(app_data_dir: &Path, bytes: Vec<u8>) -> SignatureCheckResult {
    let revisions = match revisions::inspect(&bytes) {
        Ok(revisions::Inspection::Unsigned) => {
            return SignatureCheckResult::status(SignatureCheckStatus::Unsigned)
        }
        Ok(revisions::Inspection::Unsupported) => {
            return SignatureCheckResult::status(SignatureCheckStatus::Unsupported)
        }
        Ok(revisions::Inspection::Signed(revisions)) => revisions,
        Err(_) => return SignatureCheckResult::status(SignatureCheckStatus::Failed),
    };
    let inputs: Vec<_> = revisions
        .iter()
        .map(|revision| runner::Input {
            first_length: revision.first_length,
            second_offset: revision.second_offset,
            second_length: revision.second_length,
            cms: &revision.cms,
        })
        .collect();
    let findings = match runner::verify(app_data_dir, bytes, &inputs) {
        Ok(findings) => findings,
        Err(runner::Error::Unavailable) => {
            return SignatureCheckResult::status(SignatureCheckStatus::Unavailable)
        }
        Err(runner::Error::Failed) => {
            return SignatureCheckResult::status(SignatureCheckStatus::Failed)
        }
    };

    SignatureCheckResult {
        status: SignatureCheckStatus::Checked,
        signatures: findings
            .into_iter()
            .zip(revisions)
            .map(|(finding, revision)| SignatureFinding {
                integrity: finding.integrity,
                coverage: if revision.entire_file {
                    SignatureCoverage::EntireFile
                } else {
                    SignatureCoverage::EarlierRevision
                },
                certificate: finding.certificate,
                trust: finding.trust,
            })
            .collect(),
    }
}

fn check_source_policy(state: &AppState, handle: &DocumentHandle) -> AppResult<()> {
    enforce_path_allowed(&state.app_data_dir, &handle.path, "PDF signature check").map_err(|_| {
        AppError::InvalidInput(
            "Admin policy blocks access to this PDF for signature checks.".into(),
        )
    })
}

fn load_source(handle: &DocumentHandle) -> AppResult<Vec<u8>> {
    let path = Path::new(&handle.path);
    let info = path.symlink_metadata().map_err(|_| source_changed())?;
    if !info.is_file() {
        return Err(source_changed());
    }
    if info.len() > MAX_PDF_BYTES {
        return Err(size_error());
    }
    let file = File::open(path).map_err(|_| source_changed())?;
    if !file
        .metadata()
        .is_ok_and(|opened| opened.is_file() && opened.len() == info.len())
    {
        return Err(source_changed());
    }
    let mut bytes = Vec::with_capacity(info.len() as usize);
    file.take(MAX_PDF_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| source_changed())?;
    if bytes.len() as u64 > MAX_PDF_BYTES {
        return Err(size_error());
    }
    if document_id_from_bytes(&bytes) != handle.content_id {
        return Err(source_changed());
    }
    Ok(bytes)
}

fn fingerprint(path: &Path) -> Option<[u8; 32]> {
    if !fs::symlink_metadata(path)
        .is_ok_and(|info| info.is_file() && (1..=MAX_PDF_BYTES).contains(&info.len()))
    {
        return None;
    }
    let file = File::open(path).ok()?;
    if !file
        .metadata()
        .is_ok_and(|info| info.is_file() && (1..=MAX_PDF_BYTES).contains(&info.len()))
    {
        return None;
    }
    let mut digest = Sha256::new();
    let size = io::copy(&mut file.take(MAX_PDF_BYTES + 1), &mut digest).ok()?;
    (1..=MAX_PDF_BYTES)
        .contains(&size)
        .then(|| digest.finalize().into())
}

fn source_changed() -> AppError {
    AppError::InvalidInput(
        "The saved PDF changed or closed. Reopen it before checking signatures.".into(),
    )
}

fn size_error() -> AppError {
    AppError::InvalidInput("Signature checks support saved PDFs of up to 128 MiB.".into())
}

pub(crate) mod ipc {
    use tauri::Manager;

    use super::{AppError, AppResult, SignatureCheckResult};

    #[tauri::command]
    pub(crate) async fn inspect_pdf_signatures(
        app: tauri::AppHandle,
        doc_id: String,
    ) -> AppResult<SignatureCheckResult> {
        tauri::async_runtime::spawn_blocking(move || {
            super::inspect_pdf_signatures(app.state(), doc_id)
        })
        .await
        .map_err(|_| AppError::PdfEngine("The signature check worker stopped.".into()))?
    }
}
