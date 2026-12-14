//! Searchable copies retain the original pages. Only the recognition input is rasterized.
use std::fs;
use std::path::{Path, PathBuf};

use lopdf::{Document, Object};
use pdfium_render::prelude::PdfRenderConfig;

use super::{
    get_open_document, inspect_tesseract, layer, resolve_page_indices, run_tesseract, text,
    AppError, AppResult, AppState, OcrOptions, OcrScratch, OcrSearchablePdfResult, PendingOutput,
};
use crate::commands::output_safety::guard_outputs;
use crate::commands::pdf_write::load_open_unencrypted_pdf_for_write;
use crate::commands::policy::{
    enforce_ocr_allowed, enforce_path_allowed, enforce_resolved_path_allowed,
};
use crate::pdf_engine::{geometry::PageGeometry, renderer::document_id_from_file, DocumentHandle};

fn no_output(supported: bool, reason: impl Into<String>) -> OcrSearchablePdfResult {
    OcrSearchablePdfResult {
        output_path: None,
        supported,
        reason: reason.into(),
    }
}

pub(super) fn export(
    state: &tauri::State<'_, AppState>,
    doc_id: &str,
    page_indices: Option<&[u32]>,
    options: &OcrOptions,
    output_path: Option<String>,
) -> AppResult<OcrSearchablePdfResult> {
    if matches!(options.page_segmentation_mode, Some(0 | 2)) {
        return Err(AppError::InvalidInput(
            "Choose a page segmentation mode that recognizes text.".into(),
        ));
    }
    let outputs = output_path.iter().map(PathBuf::from).collect::<Vec<_>>();
    let guard = guard_outputs(Some(state), &outputs, &[])?;
    let handle = get_open_document(state, doc_id)?;
    let selected = resolve_page_indices(&handle, page_indices)?;
    let pending = if let Some(path) = outputs.first() {
        let target = guard.output(0);
        if [path.as_path(), target].iter().any(|p| {
            !p.extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
        }) {
            return Err(AppError::InvalidInput(
                "Choose a .pdf file for the searchable copy.".into(),
            ));
        }
        check_for_export(state, &handle, target)?;
        Some(PendingOutput::capture(target)?)
    } else {
        None
    };

    let inspection = inspect_tesseract();
    let availability = inspection.availability;
    let Some(executable) = inspection.executable.filter(|_| availability.supported) else {
        return Ok(no_output(
            false,
            availability
                .reason
                .unwrap_or_else(|| "Tesseract OCR is unavailable.".into()),
        ));
    };
    if let Some(missing) = options
        .language
        .split('+')
        .find(|code| *code == "osd" || !availability.languages.iter().any(|lang| lang == code))
    {
        return Ok(no_output(
            false,
            format!(
                "OCR language '{missing}' is unavailable. Choose installed recognition languages."
            ),
        ));
    }
    let Some(pending) = pending else {
        return Ok(no_output(
            true,
            "Choose a destination for the searchable PDF copy.",
        ));
    };

    let mut document = load_open_unencrypted_pdf_for_write(&handle)?;
    let pages = document.page_iter().collect::<Vec<_>>();
    if pages.len() != handle.page_count()? as usize {
        return Err(AppError::PdfEngine(
            "Could not match PDF pages to the scan.".into(),
        ));
    }
    for &page in &pages {
        if has_redaction(&document, page).map_err(layer::pdf_error)? {
            return Err(pending_redactions());
        }
    }

    let mut added = 0;
    let mut skipped = 0;
    let mut font = None;
    for index in selected {
        if !text::extract_text(&handle, index)?.trim().is_empty() {
            skipped += 1;
            continue;
        }
        let (geometry, recognized) =
            recognize(&handle, &state.app_data_dir, index, options, &executable)?;
        if layer::insert(
            &mut document,
            pages[index as usize],
            geometry.image_matrix,
            recognized,
            &mut font,
        )
        .map_err(layer::pdf_error)?
        {
            added += 1;
        }
    }
    if added == 0 {
        return Ok(no_output(true, format!("No new text recognized. Skipped {skipped} pages with selectable text. No copy was written.")));
    }

    let target = pending.path();
    pending.write(|stage| {
        document.save(stage)?;
        if document_id_from_file(Path::new(&handle.path)).ok() != Some(handle.content_id)
            || get_open_document(state, doc_id)?.content_id != handle.content_id
        {
            return Err(AppError::FileSystem(
                "The source PDF changed during OCR. Reopen it and try again.".into(),
            ));
        }
        check_for_export(state, &handle, target)
    })?;
    Ok(OcrSearchablePdfResult {
        output_path,
        supported: true,
        reason: format!(
            "Added searchable text to {added} pages. Skipped {skipped} pages with existing text."
        ),
    })
}

fn pending_redactions() -> AppError {
    AppError::InvalidInput(
        "Apply pending redactions and reopen the redacted PDF before creating a searchable copy."
            .into(),
    )
}

fn check_for_export(state: &AppState, handle: &DocumentHandle, target: &Path) -> AppResult<()> {
    enforce_ocr_allowed(&state.app_data_dir)?;
    enforce_path_allowed(&state.app_data_dir, &handle.path, "OCR source")?;
    enforce_resolved_path_allowed(&state.app_data_dir, target, "OCR searchable PDF output")?;
    let db = state
        .db
        .lock()
        .map_err(|_| AppError::Database("Database mutex was poisoned".into()))?;
    let pending: bool = db.conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM annotations WHERE doc_id = ?1 AND annotation_type = 'Redaction')",
        [handle.content_id.to_string()],
        |row| row.get(0),
    )?;
    if pending {
        return Err(pending_redactions());
    }
    Ok(())
}

fn has_redaction(document: &Document, page: lopdf::ObjectId) -> lopdf::Result<bool> {
    let page = document.get_dictionary(page)?;
    if !page.has(b"Annots") {
        return Ok(false);
    }
    let annotations = page.get_deref(b"Annots", document)?;
    if matches!(annotations, Object::Null) {
        return Ok(false);
    }
    for annotation in annotations.as_array()? {
        let (_, object) = document.dereference(annotation)?;
        if object
            .as_dict()?
            .get_deref(b"Subtype", document)?
            .as_name()?
            == b"Redact"
        {
            return Ok(true);
        }
    }
    Ok(false)
}

fn recognize(
    handle: &DocumentHandle,
    app_data_dir: &Path,
    index: u32,
    options: &OcrOptions,
    executable: &Path,
) -> AppResult<(PageGeometry, Document)> {
    let dpi = options.dpi;
    let (geometry, image) = handle.with_document(move |document| {
        let page = document.pages().get(index as u16)?;
        let geometry = PageGeometry::from_page(&page)?;
        let (width, height) = render_size(geometry.width, geometry.height, dpi)?;
        let config = PdfRenderConfig::new()
            .set_target_size(width, height)
            .render_annotations(false)
            .render_form_data(false)
            .use_grayscale_rendering(true);
        let bitmap = page.render_with_config(&config)?;
        Ok((geometry, bitmap.as_image()))
    })?;

    let scratch = OcrScratch::new(app_data_dir)?;
    let png = scratch.0.join("page.png");
    image.into_luma8().save(&png).map_err(|error| {
        AppError::FileSystem(format!("Failed to prepare page for OCR: {error}"))
    })?;
    let output = scratch.0.join("layer");
    run_tesseract(
        executable,
        &png,
        &output,
        options,
        &[
            "--dpi",
            &dpi.round().to_string(),
            "-c",
            "textonly_pdf=1",
            "-c",
            "tessedit_create_pdf=1",
        ],
    )?;
    let pdf = output.with_extension("pdf");
    if !fs::metadata(&pdf).is_ok_and(|info| info.len() <= 8 * 1024 * 1024) {
        return Err(AppError::PdfEngine(
            "Tesseract did not produce a usable text-only PDF. Check its PDF support and tessdata."
                .into(),
        ));
    }
    let layer = Document::load(pdf).map_err(layer::pdf_error)?;
    Ok((geometry, layer))
}

fn render_size(width: f32, height: f32, dpi: f32) -> AppResult<(i32, i32)> {
    let [w, h] = [width, height].map(|points| (points * dpi / 72.).round() as i32);
    if w <= 0 || h <= 0 || w > 16_384 || h > 16_384 || i64::from(w) * i64::from(h) > 16_000_000 {
        return Err(AppError::InvalidInput(
            "Page dimensions exceed the OCR rendering limit.".into(),
        ));
    }
    Ok((w, h))
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::dictionary;

    #[test]
    fn bounds_both_pixel_count_and_long_edges_before_rendering() {
        assert_eq!(render_size(612., 792., 200.).unwrap(), (1700, 2200));
        assert!(render_size(1800., 1800., 200.).is_err());
        assert!(render_size(6000., 50., 200.).is_err());
        assert!(render_size(50., f32::NAN, 200.).is_err());
    }

    #[test]
    fn detects_unapplied_pdf_marks_in_indirect_annotation_arrays() {
        let mut document = Document::new();
        let mark = document.add_object(dictionary! { "Subtype" => "Redact" });
        let annots = document.add_object(vec![Object::Reference(mark)]);
        let page = document.add_object(dictionary! { "Annots" => annots });
        assert!(has_redaction(&document, page).unwrap());
        document
            .get_dictionary_mut(mark)
            .unwrap()
            .set("Subtype", "Text");
        assert!(!has_redaction(&document, page).unwrap());
    }
}
