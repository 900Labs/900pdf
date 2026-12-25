//! Searchable copies retain the original pages. Only the recognition input is rasterized.
use std::fs::{self, File};
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use lopdf::Document;

use super::{
    get_open_document, inspect_tesseract, layer, raster, resolve_page_indices, run_tesseract,
    searchable_job::cancellation_error, text, AppError, AppResult, AppState, OcrOptions,
    OcrScratch, OcrSearchablePdfResult, PendingOutput, RecognitionEngine, SearchablePdfJob,
};
use crate::commands::file::{
    lock_document_file_operation_cancelable, lock_file_operation_cancelable,
};
use crate::commands::output_safety::{guard_outputs, guard_outputs_with_lock, OutputGuard};
use crate::commands::pdf_write::{load_open_unencrypted_pdf_for_write, reject_pending_redactions};
use crate::commands::policy::{
    enforce_ocr_allowed, enforce_path_allowed, enforce_resolved_path_allowed,
};
use crate::pdf_engine::{geometry::PageGeometry, renderer::document_id_from_file, DocumentHandle};

static SEARCHABLE_EXPORT_LOCK: Mutex<()> = Mutex::new(());

fn no_output(supported: bool, reason: impl Into<String>) -> OcrSearchablePdfResult {
    OcrSearchablePdfResult {
        output_path: None,
        supported,
        reason: reason.into(),
        canceled: false,
    }
}

pub(super) fn export(
    state: &tauri::State<'_, AppState>,
    doc_id: &str,
    page_indices: Option<&[u32]>,
    options: &OcrOptions,
    output_path: Option<String>,
    job: Option<&SearchablePdfJob<'_>>,
) -> AppResult<OcrSearchablePdfResult> {
    if matches!(options.page_segmentation_mode, Some(0 | 2)) {
        return Err(AppError::InvalidInput(
            "Choose a page segmentation mode that recognizes text.".into(),
        ));
    }
    // Keep scan memory bounded when several exports arrive together, without
    // holding up PDF opens while Tesseract processes these pages.
    let _recognition_slot =
        lock_file_operation_cancelable(&SEARCHABLE_EXPORT_LOCK, || check_job(job))?;
    let outputs = output_path.iter().map(PathBuf::from).collect::<Vec<_>>();
    let guard = guard_export_outputs(state, &outputs, &[], job)?;
    let handle = get_open_document(state, doc_id)?;
    let selected = resolve_page_indices(&handle, page_indices)?;
    let target = if let Some(path) = outputs.first() {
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
        Some(target.to_path_buf())
    } else {
        None
    };
    let pending = target.as_deref().map(PendingOutput::capture).transpose()?;
    drop(guard);

    let total = selected.len() as u32;
    if let Some(job) = job {
        job.progress(0, total)?;
    }
    let inspection = inspect_tesseract(&state.app_data_dir, job);
    check_job(job)?;
    let availability = inspection.availability;
    let Some(engine) = inspection.engine.filter(|_| availability.supported) else {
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

    let recognition = engine.prepare(
        &state.app_data_dir,
        &options.language,
        options.page_segmentation_mode,
        job,
    )?;
    check_job(job)?;
    let mut document = load_open_unencrypted_pdf_for_write(&handle)?;
    check_job(job)?;
    let pages = document.page_iter().collect::<Vec<_>>();
    if pages.len() != handle.page_count()? as usize {
        return Err(AppError::PdfEngine(
            "Could not match PDF pages to the scan.".into(),
        ));
    }
    reject_pending_redactions(state, &handle, Some(&document))?;

    let mut added = 0;
    let mut skipped = 0;
    let mut font = None;
    for (completed, index) in selected.into_iter().enumerate() {
        check_job(job)?;
        if !text::extract_text(&handle, index)?.trim().is_empty() {
            skipped += 1;
        } else {
            let (geometry, recognized) = recognize(
                &handle,
                &state.app_data_dir,
                index,
                options,
                &recognition,
                job,
            )?;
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
        if let Some(job) = job {
            job.progress(completed as u32 + 1, total)?;
        }
    }
    if added == 0 {
        return Ok(no_output(true, format!("No new text recognized. Skipped {skipped} pages with selectable text. No copy was written.")));
    }

    let target = pending.path();
    let staged = pending.stage(|stage| {
        check_job(job)?;
        if let Some(job) = job {
            let mut writer = BufWriter::new(CancelableWriter {
                file: File::create(stage)?,
                job,
            });
            document.save_to(&mut writer)?;
            writer.flush()?;
        } else {
            document.save(stage)?;
        }
        check_job(job)
    })?;
    drop(document);
    let source = PathBuf::from(&handle.path);
    let guard = guard_export_outputs(state, &outputs, std::slice::from_ref(&source), job)?;
    if guard.output(0) != target {
        return Err(AppError::FileSystem(
            "The destination changed during OCR. Choose a destination and try again.".into(),
        ));
    }
    ensure_source_unchanged(state, doc_id, &handle, &source)?;
    staged.install(|| {
        check_job(job)?;
        check_for_export(state, &handle, target)?;
        job.map_or(Ok(()), SearchablePdfJob::begin_publication)
    })?;
    Ok(OcrSearchablePdfResult {
        output_path,
        supported: true,
        reason: format!(
            "Added searchable text to {added} pages. Skipped {skipped} pages with existing text."
        ),
        canceled: false,
    })
}

fn guard_export_outputs(
    state: &AppState,
    outputs: &[PathBuf],
    inputs: &[PathBuf],
    job: Option<&SearchablePdfJob<'_>>,
) -> AppResult<OutputGuard> {
    if let Some(job) = job {
        let lock = lock_document_file_operation_cancelable(|| job.check())?;
        guard_outputs_with_lock(Some(state), outputs, inputs, lock)
    } else {
        guard_outputs(Some(state), outputs, inputs)
    }
}

fn ensure_source_unchanged(
    state: &tauri::State<'_, AppState>,
    doc_id: &str,
    handle: &DocumentHandle,
    source: &Path,
) -> AppResult<()> {
    if document_id_from_file(source).ok() != Some(handle.content_id)
        || get_open_document(state, doc_id)?.content_id != handle.content_id
    {
        return Err(AppError::FileSystem(
            "The source PDF changed during OCR. Reopen it and try again.".into(),
        ));
    }
    Ok(())
}

fn check_job(job: Option<&SearchablePdfJob<'_>>) -> AppResult<()> {
    job.map_or(Ok(()), SearchablePdfJob::check)
}

struct CancelableWriter<'a> {
    file: File,
    job: &'a SearchablePdfJob<'a>,
}

impl Write for CancelableWriter<'_> {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        if self.job.canceled() {
            return Err(cancellation_error());
        }
        self.file.write(data)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.file.flush()
    }
}

fn check_for_export(state: &AppState, handle: &DocumentHandle, target: &Path) -> AppResult<()> {
    enforce_ocr_allowed(&state.app_data_dir)?;
    enforce_path_allowed(&state.app_data_dir, &handle.path, "OCR source")?;
    enforce_resolved_path_allowed(&state.app_data_dir, target, "OCR searchable PDF output")?;
    reject_pending_redactions(state, handle, None)
}

fn recognize(
    handle: &DocumentHandle,
    app_data_dir: &Path,
    index: u32,
    options: &OcrOptions,
    recognition: &RecognitionEngine<'_>,
    job: Option<&SearchablePdfJob<'_>>,
) -> AppResult<(PageGeometry, Document)> {
    let dpi = options.dpi;
    check_job(job)?;
    let scratch = OcrScratch::new(app_data_dir)?;
    let png = scratch.0.join("page.png");
    let geometry = raster::render_searchable_page(handle, index, dpi, &png)?;
    let output = scratch.0.join("layer");
    run_tesseract(
        recognition,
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
        job,
    )?;
    check_job(job)?;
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
