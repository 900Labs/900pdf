//! PDF metadata and outline extraction helpers.

use pdfium_render::prelude::*;
use serde::{Deserialize, Serialize};

use crate::pdf_engine::renderer::DocumentHandle;
use crate::utils::error::AppResult;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DocumentMetadata {
    pub title: Option<String>,
    pub author: Option<String>,
    pub subject: Option<String>,
    pub creator: Option<String>,
    pub producer: Option<String>,
    pub creation_date: Option<String>,
    pub modification_date: Option<String>,
    pub page_count: u32,
    pub file_size_bytes: u64,
    pub is_encrypted: bool,
    pub has_forms: bool,
    pub pdf_version: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutlineEntry {
    pub title: String,
    pub page_index: Option<u32>,
    pub level: u32,
    pub children: Vec<OutlineEntry>,
}

/// The current bindings name only revisions 2 through 4. A modern encrypted
/// document can open normally but still report an unknown security revision.
pub(crate) fn is_protected(doc: &PdfDocument<'_>) -> bool {
    !matches!(
        doc.permissions().security_handler_revision(),
        Ok(PdfSecurityHandlerRevision::Unprotected)
    )
}

pub fn get_metadata(handle: &DocumentHandle) -> AppResult<DocumentMetadata> {
    let file_size_bytes = std::fs::metadata(&handle.path)
        .map(|m| m.len())
        .unwrap_or(0);
    handle.with_document(move |doc| {
        let metadata = doc.metadata();
        let get_tag =
            |tag: PdfDocumentMetadataTagType| metadata.get(tag).map(|v| v.value().to_string());

        let page_count = doc.pages().len() as u32;

        let is_encrypted = is_protected(doc);

        Ok(DocumentMetadata {
            title: get_tag(PdfDocumentMetadataTagType::Title),
            author: get_tag(PdfDocumentMetadataTagType::Author),
            subject: get_tag(PdfDocumentMetadataTagType::Subject),
            creator: get_tag(PdfDocumentMetadataTagType::Creator),
            producer: get_tag(PdfDocumentMetadataTagType::Producer),
            creation_date: get_tag(PdfDocumentMetadataTagType::CreationDate)
                .map(|d| adobe_date_to_iso8601(&d)),
            modification_date: get_tag(PdfDocumentMetadataTagType::ModificationDate)
                .map(|d| adobe_date_to_iso8601(&d)),
            page_count,
            file_size_bytes,
            is_encrypted,
            has_forms: doc.form().is_some(),
            pdf_version: format!("{:?}", doc.version()),
        })
    })
}

pub fn get_outline(handle: &DocumentHandle) -> AppResult<Vec<OutlineEntry>> {
    handle.with_document(|doc| {
        let entries = doc
            .bookmarks()
            .iter()
            .map(|bookmark| OutlineEntry {
                title: bookmark.title().unwrap_or_default(),
                page_index: bookmark
                    .destination()
                    .and_then(|dest| dest.page_index().ok())
                    .map(|idx| idx as u32),
                level: 0,
                children: Vec::new(),
            })
            .collect();

        Ok(entries)
    })
}

/// pdfium-render 0.8.37 queries "ModificationDate" instead of the standard "ModDate".
/// Extract just the date from a revision we already parsed, without retaining its bytes.
pub(crate) fn standard_modification_date(document: &lopdf::Document) -> Option<String> {
    let info = document.get_dict_in_dict(&document.trailer, b"Info").ok()?;
    let value = info.get_deref(b"ModDate", document).ok()?;
    // PDF date strings are short. Avoid decoding an arbitrary amount of metadata.
    if value.as_str().ok()?.len() > 128 {
        return None;
    }
    let date = lopdf::decode_text_string(value).ok()?;
    Some(adobe_date_to_iso8601(&date))
}

fn adobe_date_to_iso8601(date_str: &str) -> String {
    let s = date_str.strip_prefix("D:").unwrap_or(date_str);
    if !s.is_ascii() {
        return date_str.to_string();
    }
    if s.len() < 8 {
        return date_str.to_string();
    }

    let year = &s[0..4];
    let month = &s[4..6];
    let day = &s[6..8];

    if s.len() < 14 {
        return format!("{}-{}-{}", year, month, day);
    }

    let hour = &s[8..10];
    let min = &s[10..12];
    let sec = &s[12..14];

    let tz = if s.len() >= 15 {
        let tz_char = &s[14..15];
        if tz_char == "Z" {
            "Z".to_string()
        } else if (tz_char == "+" || tz_char == "-") && s.len() >= 20 {
            let tz_h = &s[15..17];
            let tz_m = s.get(18..20).unwrap_or("00");
            format!("{}{}:{}", tz_char, tz_h, tz_m)
        } else {
            "Z".to_string()
        }
    } else {
        "Z".to_string()
    };

    format!("{}-{}-{}T{}:{}:{}{}", year, month, day, hour, min, sec, tz)
}

#[cfg(test)]
mod tests {
    use super::adobe_date_to_iso8601;

    #[test]
    fn normalizes_adobe_date_with_utc_marker() {
        let input = "D:20260305112233Z";
        let output = adobe_date_to_iso8601(input);
        assert_eq!(output, "2026-03-05T11:22:33Z");
    }

    #[test]
    fn normalizes_adobe_date_with_offset() {
        let input = "D:20260305112233+01'30'";
        let output = adobe_date_to_iso8601(input);
        assert_eq!(output, "2026-03-05T11:22:33+01:30");
    }

    #[test]
    fn normalizes_adobe_date_without_time() {
        let input = "D:20260305";
        let output = adobe_date_to_iso8601(input);
        assert_eq!(output, "2026-03-05");
    }

    #[test]
    fn leaves_short_or_invalid_strings_unchanged() {
        let input = "bad";
        let output = adobe_date_to_iso8601(input);
        assert_eq!(output, input);
    }

    #[test]
    fn leaves_multibyte_strings_unchanged() {
        // Multibyte UTF-8 in an Adobe date would land fixed byte offsets on
        // non-char-boundaries. It must be returned unchanged instead of panicking.
        let input = "D:€2026€";
        let output = adobe_date_to_iso8601(input);
        assert_eq!(output, input);
    }
}
