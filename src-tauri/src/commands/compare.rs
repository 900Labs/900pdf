//! Offline PDF comparison commands.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::commands::path_validation::validate_pdf_source_path;
use crate::pdf_engine::text;
use crate::utils::error::AppResult;
use crate::AppState;

const DEFAULT_COMPARE_DPI: f32 = 96.0;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfComparePageSummary {
    pub page_index: u32,
    pub left_image_hash: Option<String>,
    pub right_image_hash: Option<String>,
    pub image_equal: bool,
    pub left_text_hash: Option<String>,
    pub right_text_hash: Option<String>,
    pub text_equal: bool,
    pub left_text_chars: usize,
    pub right_text_chars: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfCompareSummary {
    pub left_path: String,
    pub right_path: String,
    pub left_page_count: u32,
    pub right_page_count: u32,
    pub compared_pages: u32,
    pub page_count_equal: bool,
    pub image_equal_pages: u32,
    pub text_equal_pages: u32,
    pub different_pages: Vec<u32>,
    pub pages: Vec<PdfComparePageSummary>,
}

#[tauri::command]
pub fn compare_pdfs(
    state: tauri::State<'_, AppState>,
    left_path: String,
    right_path: String,
    dpi: Option<f32>,
) -> AppResult<PdfCompareSummary> {
    validate_pdf_source_path(&left_path)?;
    validate_pdf_source_path(&right_path)?;

    let render_dpi = dpi.unwrap_or(DEFAULT_COMPARE_DPI).clamp(72.0, 200.0);
    let engine = &state.engine;

    let left = engine.open_document(&left_path, None)?;
    let right = engine.open_document(&right_path, None)?;
    let left_page_count = engine.get_page_count(&left)?;
    let right_page_count = engine.get_page_count(&right)?;
    let compared_pages = left_page_count.min(right_page_count);
    let mut pages = Vec::with_capacity(compared_pages as usize);
    let mut different_pages = Vec::new();
    let mut image_equal_pages = 0;
    let mut text_equal_pages = 0;

    for page_index in 0..compared_pages {
        let left_image_hash = hash_bytes(&engine.render_page(&left, page_index, render_dpi)?);
        let right_image_hash = hash_bytes(&engine.render_page(&right, page_index, render_dpi)?);
        let image_equal = left_image_hash == right_image_hash;

        let left_text = normalize_text(&text::extract_text(&left, page_index)?);
        let right_text = normalize_text(&text::extract_text(&right, page_index)?);
        let left_text_hash = hash_bytes(left_text.as_bytes());
        let right_text_hash = hash_bytes(right_text.as_bytes());
        let text_equal = left_text_hash == right_text_hash;

        if image_equal {
            image_equal_pages += 1;
        }
        if text_equal {
            text_equal_pages += 1;
        }
        if !image_equal || !text_equal {
            different_pages.push(page_index);
        }

        pages.push(PdfComparePageSummary {
            page_index,
            left_image_hash: Some(left_image_hash),
            right_image_hash: Some(right_image_hash),
            image_equal,
            left_text_hash: Some(left_text_hash),
            right_text_hash: Some(right_text_hash),
            text_equal,
            left_text_chars: left_text.chars().count(),
            right_text_chars: right_text.chars().count(),
        });
    }

    for page_index in compared_pages..left_page_count.max(right_page_count) {
        different_pages.push(page_index);
        pages.push(PdfComparePageSummary {
            page_index,
            left_image_hash: None,
            right_image_hash: None,
            image_equal: false,
            left_text_hash: None,
            right_text_hash: None,
            text_equal: false,
            left_text_chars: 0,
            right_text_chars: 0,
        });
    }

    Ok(PdfCompareSummary {
        left_path,
        right_path,
        left_page_count,
        right_page_count,
        compared_pages,
        page_count_equal: left_page_count == right_page_count,
        image_equal_pages,
        text_equal_pages,
        different_pages,
        pages,
    })
}

fn hash_bytes(bytes: &[u8]) -> String {
    let digest = Sha256::digest(bytes);
    digest.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn normalize_text(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::{hash_bytes, normalize_text};

    #[test]
    fn normalize_text_collapses_pdf_extraction_whitespace() {
        assert_eq!(
            normalize_text("Hello\n\n  world\tagain"),
            "Hello world again"
        );
    }

    #[test]
    fn hash_bytes_is_deterministic_sha256_hex() {
        assert_eq!(
            hash_bytes(b"900pdf"),
            "50a635ccd6231689cb8a2ed8c3a934dd9fda4217703381c4247cb9c68ddb7d6e"
        );
    }
}
