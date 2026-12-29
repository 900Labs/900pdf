//! Offline OCR backed by packaged Tesseract or a source build's system engine.

mod docx;
mod engine;
mod layer;
pub(crate) mod pdfa;
mod raster;
mod searchable;
mod searchable_job;

use std::collections::HashSet;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::commands::file::{get_open_document, PendingOutput};
use crate::commands::path_validation::validate_output_parent;
use crate::commands::pdf_write::ExportSource;
use crate::commands::policy::{
    enforce_ocr_allowed, enforce_path_allowed, enforce_resolved_path_allowed,
};
use crate::pdf_engine::text;
use crate::utils::base64::decode_standard;
use crate::utils::error::{AppError, AppResult};
use crate::AppState;

pub(crate) use docx::{
    prepare_docx_ocr, validate_docx_ocr_language, DocxOcr, DocxOcrLine, DocxOcrPage, DocxOcrWord,
};
use engine::{subprocess_path, RecognitionEngine, TesseractEngine};
pub use searchable_job::SearchablePdfJob;

const DEFAULT_MIN_TEXT_CHARS: u32 = 12;
const DEFAULT_OCR_DPI: f32 = 200.0;
const MIN_OCR_DPI: f32 = 100.0;
const MAX_OCR_DPI: f32 = 300.0;
const MAX_LANGUAGE_LEN: usize = 96;
const OCR_TIMEOUT_SECONDS: u64 = 25;
const INSPECTION_TIMEOUT_SECONDS: u64 = 4;
const MAX_TEXT_LAYER_BYTES: u64 = 8 * 1024 * 1024;
// Recognition results go to files. These streams only carry discovery and diagnostics.
const MAX_OCR_STREAM_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrAvailability {
    pub engine: String,
    pub supported: bool,
    pub path: Option<String>,
    pub version: Option<String>,
    pub languages: Vec<String>,
    pub reason: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum OcrPageClassification {
    Text,
    NearZeroText,
    ImageOnly,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrPageAnalysis {
    pub page_index: u32,
    pub text_char_count: u32,
    pub text_word_count: u32,
    pub classification: OcrPageClassification,
    pub needs_ocr: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrAnalysisResult {
    pub page_count: u32,
    pub min_text_chars: u32,
    pub scanned_page_count: u32,
    pub pages: Vec<OcrPageAnalysis>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct OcrWordBox {
    pub text: String,
    pub left: u32,
    pub top: u32,
    pub width: u32,
    pub height: u32,
    pub confidence: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrPageTextResult {
    pub page_index: u32,
    pub text: String,
    pub words: Vec<OcrWordBox>,
    pub mean_confidence: Option<f32>,
    pub language: String,
    pub page_segmentation_mode: Option<u8>,
    pub dpi: f32,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrTextExportResult {
    pub output_path: String,
    pub page_count: u32,
    pub total_char_count: u32,
    pub language: String,
    pub page_segmentation_mode: Option<u8>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OcrSearchablePdfResult {
    pub output_path: Option<String>,
    pub supported: bool,
    pub reason: String,
    pub canceled: bool,
}

#[derive(Default)]
pub struct SearchablePdfOptions<'a> {
    /// Recognize selected pages after masking their existing selectable text.
    pub mixed_pages: bool,
    pub job: Option<&'a SearchablePdfJob<'a>>,
}

pub(crate) struct OcrTextExportOptions<'a> {
    pub page_indices: Option<&'a [u32]>,
    pub language: Option<&'a str>,
    pub page_segmentation_mode: Option<u8>,
    pub dpi: Option<f32>,
    pub output_path: &'a str,
    pub destination: &'a Path,
}

#[derive(Debug, Clone)]
struct OcrOptions {
    language: String,
    page_segmentation_mode: Option<u8>,
    dpi: f32,
}

#[derive(Debug)]
struct TesseractInspection {
    engine: Option<TesseractEngine>,
    availability: OcrAvailability,
}

#[tauri::command(async)]
pub fn inspect_ocr_availability(state: tauri::State<'_, AppState>) -> AppResult<OcrAvailability> {
    if let Err(error) = enforce_ocr_allowed(&state.app_data_dir) {
        return Ok(OcrAvailability {
            engine: "tesseract".to_string(),
            supported: false,
            path: None,
            version: None,
            languages: Vec::new(),
            reason: Some(error.to_string()),
        });
    }

    Ok(inspect_tesseract(&state.app_data_dir, None).availability)
}

#[tauri::command]
pub fn analyze_ocr_pages(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    min_text_chars: Option<u32>,
) -> AppResult<OcrAnalysisResult> {
    enforce_ocr_allowed(&state.app_data_dir)?;
    let threshold = validate_min_text_chars(min_text_chars)?;
    let handle = get_open_document(&state, &doc_id)?;
    let page_count = page_count(&handle)?;
    let mut pages = Vec::with_capacity(page_count as usize);

    for page_index in 0..page_count {
        let page_text = text::extract_text(&handle, page_index)?;
        let text_char_count = page_text
            .chars()
            .filter(|character| !character.is_whitespace())
            .count() as u32;
        let text_word_count = page_text.split_whitespace().count() as u32;
        let classification = classify_page_text(text_char_count, threshold);
        pages.push(OcrPageAnalysis {
            page_index,
            text_char_count,
            text_word_count,
            needs_ocr: classification != OcrPageClassification::Text,
            classification,
        });
    }

    let scanned_page_count = pages.iter().filter(|page| page.needs_ocr).count() as u32;

    Ok(OcrAnalysisResult {
        page_count,
        min_text_chars: threshold,
        scanned_page_count,
        pages,
    })
}

#[tauri::command]
pub fn ocr_page_text(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    page_index: u32,
    language: Option<String>,
    page_segmentation_mode: Option<u8>,
    dpi: Option<f32>,
) -> AppResult<OcrPageTextResult> {
    enforce_ocr_allowed(&state.app_data_dir)?;
    let options = validate_ocr_options(language.as_deref(), page_segmentation_mode, dpi)?;
    let handle = get_open_document(&state, &doc_id)?;
    enforce_path_allowed(&state.app_data_dir, &handle.path, "OCR source")?;
    validate_page_index(&handle, page_index)?;
    let tesseract = require_tesseract(&state.app_data_dir)?;
    let recognition = tesseract.prepare(
        &state.app_data_dir,
        &options.language,
        options.page_segmentation_mode,
        None,
    )?;
    let engine = &state.engine;

    ocr_page_with_tesseract(
        engine,
        &state.app_data_dir,
        &handle,
        page_index,
        &options,
        &recognition,
    )
}

#[tauri::command]
pub fn export_ocr_text(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    page_indices: Option<Vec<u32>>,
    language: Option<String>,
    page_segmentation_mode: Option<u8>,
    dpi: Option<f32>,
    output_path: String,
) -> AppResult<OcrTextExportResult> {
    enforce_ocr_allowed(&state.app_data_dir)?;
    let guard = crate::commands::output_safety::guard_outputs(
        Some(&state),
        &[PathBuf::from(&output_path)],
        &[],
    )?;
    enforce_resolved_path_allowed(&state.app_data_dir, guard.output(0), "OCR export output")?;
    let handle = get_open_document(&state, &doc_id)?;
    let engine = &state.engine;

    export_ocr_text_for_handle(
        Some(&state),
        engine,
        &state.app_data_dir,
        &handle,
        OcrTextExportOptions {
            page_indices: page_indices.as_deref(),
            language: language.as_deref(),
            page_segmentation_mode,
            dpi,
            output_path: &output_path,
            destination: guard.output(0),
        },
    )
}

pub(crate) fn export_ocr_text_for_handle(
    state: Option<&AppState>,
    engine: &crate::pdf_engine::PdfEngine,
    app_data_dir: &Path,
    handle: &crate::pdf_engine::DocumentHandle,
    export_options: OcrTextExportOptions<'_>,
) -> AppResult<OcrTextExportResult> {
    validate_output_parent(export_options.output_path)?;
    crate::commands::output_safety::check_outputs(
        &[export_options.destination.to_path_buf()],
        &[PathBuf::from(&handle.path)],
    )?;
    enforce_ocr_allowed(app_data_dir)?;
    enforce_path_allowed(app_data_dir, &handle.path, "OCR source")?;
    enforce_resolved_path_allowed(
        app_data_dir,
        export_options.destination,
        "OCR export output",
    )?;

    let options = validate_ocr_options(
        export_options.language,
        export_options.page_segmentation_mode,
        export_options.dpi,
    )?;
    let pending = PendingOutput::capture(export_options.destination)?;
    let source = ExportSource::check(state, handle)?;
    let tesseract = require_tesseract(app_data_dir)?;
    let recognition = tesseract.prepare(
        app_data_dir,
        &options.language,
        options.page_segmentation_mode,
        None,
    )?;
    let resolved_pages = resolve_page_indices(handle, export_options.page_indices)?;

    let mut output = String::new();
    let mut total_char_count = 0_u32;
    for page_index in &resolved_pages {
        let result = ocr_page_with_tesseract(
            engine,
            app_data_dir,
            handle,
            *page_index,
            &options,
            &recognition,
        )?;
        if !output.is_empty() {
            output.push_str("\n\n");
        }
        output.push_str(&format!("Page {}\n", page_index + 1));
        output.push_str(result.text.trim_end());
        total_char_count = total_char_count.saturating_add(result.text.chars().count() as u32);
    }

    let staged = pending.stage(|path| {
        fs::write(path, &output).map_err(|error| {
            AppError::FileSystem(format!(
                "Failed to write OCR text export '{}': {}",
                export_options.output_path, error
            ))
        })?;
        Ok(())
    })?;

    source.install(staged)?;

    Ok(OcrTextExportResult {
        output_path: export_options.output_path.to_string(),
        page_count: resolved_pages.len() as u32,
        total_char_count,
        language: options.language,
        page_segmentation_mode: options.page_segmentation_mode,
    })
}

pub fn export_ocr_searchable_pdf(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    page_indices: Option<Vec<u32>>,
    language: Option<String>,
    page_segmentation_mode: Option<u8>,
    output_path: Option<String>,
) -> AppResult<OcrSearchablePdfResult> {
    export_ocr_searchable_pdf_with_options(
        state,
        doc_id,
        page_indices,
        language,
        page_segmentation_mode,
        output_path,
        SearchablePdfOptions::default(),
    )
}

pub fn export_ocr_searchable_pdf_with_job(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    page_indices: Option<Vec<u32>>,
    language: Option<String>,
    page_segmentation_mode: Option<u8>,
    output_path: Option<String>,
    job: &SearchablePdfJob<'_>,
) -> AppResult<OcrSearchablePdfResult> {
    export_ocr_searchable_pdf_with_options(
        state,
        doc_id,
        page_indices,
        language,
        page_segmentation_mode,
        output_path,
        SearchablePdfOptions {
            job: Some(job),
            ..SearchablePdfOptions::default()
        },
    )
}

pub fn export_ocr_searchable_pdf_with_options(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    page_indices: Option<Vec<u32>>,
    language: Option<String>,
    page_segmentation_mode: Option<u8>,
    output_path: Option<String>,
    export_options: SearchablePdfOptions<'_>,
) -> AppResult<OcrSearchablePdfResult> {
    let job = export_options.job;
    let result = (|| {
        if let Some(job) = job {
            job.check()?;
        }
        enforce_ocr_allowed(&state.app_data_dir)?;
        let options = validate_ocr_options(language.as_deref(), page_segmentation_mode, None)?;
        searchable::export(
            &state,
            &doc_id,
            page_indices.as_deref(),
            &options,
            output_path,
            export_options,
        )
    })();
    if job.is_some_and(SearchablePdfJob::finish) {
        return Ok(OcrSearchablePdfResult {
            output_path: None,
            supported: true,
            reason: "Searchable PDF export canceled.".into(),
            canceled: true,
        });
    }
    result
}

#[tauri::command]
pub fn cancel_ocr_searchable_pdf(job_id: String) -> bool {
    searchable_job::cancel(&job_id)
}

pub(crate) fn new_searchable_pdf_event_job<'a>(
    app: &'a tauri::AppHandle,
    job_id: &'a str,
) -> AppResult<SearchablePdfJob<'a>> {
    use tauri::Emitter;

    #[derive(Serialize, Clone)]
    #[serde(rename_all = "camelCase")]
    struct SearchablePdfProgress<'a> {
        job_id: &'a str,
        completed_pages: u32,
        total_pages: u32,
    }

    SearchablePdfJob::new(job_id, move |completed_pages, total_pages| {
        let _ = app.emit(
            "ocr-searchable-pdf-progress",
            SearchablePdfProgress {
                job_id,
                completed_pages,
                total_pages,
            },
        );
    })
}

pub(crate) mod ipc {
    use tauri::Manager;

    use super::*;

    #[tauri::command]
    #[allow(clippy::too_many_arguments)]
    pub(crate) async fn export_ocr_searchable_pdf(
        app: tauri::AppHandle,
        doc_id: String,
        page_indices: Option<Vec<u32>>,
        language: Option<String>,
        page_segmentation_mode: Option<u8>,
        output_path: Option<String>,
        job_id: Option<String>,
        mixed_pages: Option<bool>,
    ) -> AppResult<OcrSearchablePdfResult> {
        tauri::async_runtime::spawn_blocking(move || {
            let job = job_id
                .as_deref()
                .map(|job_id| new_searchable_pdf_event_job(&app, job_id))
                .transpose()?;
            export_ocr_searchable_pdf_with_options(
                app.state(),
                doc_id,
                page_indices,
                language,
                page_segmentation_mode,
                output_path,
                SearchablePdfOptions {
                    mixed_pages: mixed_pages.unwrap_or_default(),
                    job: job.as_ref(),
                },
            )
        })
        .await
        .map_err(|_| AppError::PdfEngine("Searchable PDF export worker stopped.".into()))?
    }
}

fn inspect_tesseract(
    app_data_dir: &Path,
    job: Option<&SearchablePdfJob<'_>>,
) -> TesseractInspection {
    let engine = match TesseractEngine::discover() {
        Ok(Some(engine)) => engine,
        Ok(None) => return unavailable_tesseract(
            "Tesseract OCR was not found. Source builds require an installed Tesseract engine and language data.".into(),
        ),
        Err(error) => return unavailable_tesseract(error.to_string()),
    };
    let version = inspect_tesseract_version(&engine, job);
    let mut languages = inspect_tesseract_languages(&engine, job);
    let (supported, reason) = tesseract_support_state(&version, &languages);
    if let Ok(languages) = &mut languages {
        engine.add_optional_languages(app_data_dir, languages);
    }

    TesseractInspection {
        availability: OcrAvailability {
            engine: "tesseract".to_string(),
            supported,
            path: Some(engine.executable.to_string_lossy().into_owned()),
            version,
            languages: languages.unwrap_or_default(),
            reason,
        },
        engine: Some(engine),
    }
}

fn prepare_selected_recognition(
    app_data_dir: &Path,
    language: &str,
    inspection: TesseractInspection,
    job: Option<&SearchablePdfJob<'_>>,
) -> AppResult<Option<RecognitionEngine>> {
    job.map_or(Ok(()), SearchablePdfJob::check)?;
    let availability = inspection.availability;
    let Some(engine) = inspection.engine.filter(|_| availability.supported) else {
        return Ok(None);
    };
    if !language
        .split('+')
        .all(|selected| availability.languages.iter().any(|model| model == selected))
    {
        return Ok(None);
    }
    let prepared = engine.prepare(app_data_dir, language, None, job);
    job.map_or(Ok(()), SearchablePdfJob::check)?;
    let Ok(recognition) = prepared else {
        return Ok(None);
    };
    let mut command = recognition.command();
    command
        .env("OMP_THREAD_LIMIT", "1")
        .arg("-l")
        .arg(language)
        .arg("--print-parameters");
    // Listing checks presence only. Initialize the exact selected models without
    // a page and refuse partial model loading, which can exit successfully.
    let probe = run_command_with_timeout(command, ocr_timeout(), job);
    job.map_or(Ok(()), SearchablePdfJob::check)?;
    Ok(probe
        .ok()
        .filter(|probe| {
            model_probe_initialized(probe.status.success(), &probe.stdout, &probe.stderr)
        })
        .map(|_| recognition))
}

fn model_probe_initialized(success: bool, stdout: &[u8], stderr: &[u8]) -> bool {
    check_recognition(success, stderr).is_ok()
        && stdout
            .split(|&byte| byte == b'\n')
            .any(|line| line.trim_ascii_end() == b"Tesseract parameters:")
}

fn unavailable_tesseract(reason: String) -> TesseractInspection {
    TesseractInspection {
        engine: None,
        availability: OcrAvailability {
            engine: "tesseract".into(),
            supported: false,
            path: None,
            version: None,
            languages: Vec::new(),
            reason: Some(reason),
        },
    }
}

pub(super) fn cli_batch_app_data_dir() -> AppResult<PathBuf> {
    engine::cli_batch_app_data_dir()
}

fn tesseract_support_state(
    version: &Option<String>,
    languages: &Result<Vec<String>, String>,
) -> (bool, Option<String>) {
    match (version, languages.as_ref()) {
        (Some(_), Ok(languages)) if !languages.is_empty() => (true, None),
        (Some(_), Ok(_)) => (
            false,
            Some(
                "Tesseract was found, but no OCR languages were reported. Install tessdata language files to enable offline OCR."
                    .to_string(),
            ),
        ),
        (Some(_), Err(error)) => (
            false,
            Some(format!(
                "Tesseract was found, but available languages could not be listed. Install or repair tessdata to enable offline OCR: {error}"
            )),
        ),
        (None, _) => (
            false,
            Some(
                "The Tesseract version check did not complete successfully."
                    .to_string(),
            ),
        ),
    }
}

fn require_tesseract(app_data_dir: &Path) -> AppResult<TesseractEngine> {
    let inspection = inspect_tesseract(app_data_dir, None);
    if let Some(engine) = inspection
        .engine
        .filter(|_| inspection.availability.supported)
    {
        return Ok(engine);
    }

    Err(AppError::PdfEngine(format!(
        "OCR engine unavailable: {}",
        inspection
            .availability
            .reason
            .as_deref()
            .unwrap_or("Tesseract OCR is not available.")
    )))
}

fn inspect_tesseract_version(
    engine: &TesseractEngine,
    job: Option<&SearchablePdfJob<'_>>,
) -> Option<String> {
    let mut command = engine.command();
    command.arg("--version");
    let output = run_command_with_timeout(command, inspection_timeout(), job).ok()?;
    if !output.status.success() {
        return None;
    }

    command_output_text(&output)
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .map(ToOwned::to_owned)
}

fn inspect_tesseract_languages(
    engine: &TesseractEngine,
    job: Option<&SearchablePdfJob<'_>>,
) -> Result<Vec<String>, String> {
    let mut command = engine.command();
    command.arg("--list-langs");
    let output = run_command_with_timeout(command, inspection_timeout(), job)
        .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(format!(
            "Language listing exited with status {}",
            output.status
        ));
    }

    let languages = command_output_text(&output)
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .filter(|line| {
            !line
                .to_ascii_lowercase()
                .starts_with("list of available languages")
        })
        .map(ToOwned::to_owned)
        .collect();

    Ok(languages)
}

// Keep each page and all Tesseract side files together. The directory
// belongs to this invocation and is removed on success, error or timeout.
struct OcrScratch(PathBuf);

impl OcrScratch {
    fn new(app_data_dir: &Path) -> AppResult<Self> {
        let root = app_data_dir.join("ocr");
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.recursive(true).create(&root)?;
        let path = root.join(uuid::Uuid::new_v4().to_string());
        builder.recursive(false).create(&path)?;
        Ok(Self(path))
    }
}

impl Drop for OcrScratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn ocr_page_with_tesseract(
    engine: &crate::pdf_engine::PdfEngine,
    app_data_dir: &Path,
    handle: &crate::pdf_engine::DocumentHandle,
    page_index: u32,
    options: &OcrOptions,
    recognition: &RecognitionEngine,
) -> AppResult<OcrPageTextResult> {
    let scratch = OcrScratch::new(app_data_dir)?;
    let image_path = scratch.0.join("page.png");
    render_page_to_temp_png(engine, &image_path, handle, page_index, options.dpi)?;
    let text_result = run_tesseract_text(recognition, &image_path, options);
    let tsv_result = run_tesseract_tsv(recognition, &image_path, options);

    let text = text_result?;
    let mut warnings = Vec::new();
    let words = match tsv_result {
        Ok(tsv) => parse_tesseract_tsv(&tsv),
        Err(error) => {
            warnings.push(format!("Tesseract TSV output was unavailable: {error}"));
            Vec::new()
        }
    };
    let mean_confidence = mean_word_confidence(&words);

    Ok(OcrPageTextResult {
        page_index,
        text,
        words,
        mean_confidence,
        language: options.language.clone(),
        page_segmentation_mode: options.page_segmentation_mode,
        dpi: options.dpi,
        warnings,
    })
}

fn render_page_to_temp_png(
    engine: &crate::pdf_engine::PdfEngine,
    image_path: &Path,
    handle: &crate::pdf_engine::DocumentHandle,
    page_index: u32,
    dpi: f32,
) -> AppResult<()> {
    let base64_bytes = engine.render_page(handle, page_index, dpi)?;

    let base64_text = String::from_utf8(base64_bytes).map_err(|_| {
        AppError::PdfEngine("Rendered OCR page is not valid UTF-8 base64".to_string())
    })?;
    let png_bytes = decode_standard(&base64_text)
        .map_err(|error| AppError::PdfEngine(format!("Failed to decode OCR page PNG: {error}")))?;

    fs::write(image_path, png_bytes)?;
    Ok(())
}

fn run_tesseract_text(
    recognition: &RecognitionEngine,
    image_path: &Path,
    options: &OcrOptions,
) -> AppResult<String> {
    run_tesseract_to_file(recognition, image_path, options, &[], "text", "txt")
}

fn run_tesseract_tsv(
    recognition: &RecognitionEngine,
    image_path: &Path,
    options: &OcrOptions,
) -> AppResult<String> {
    run_tesseract_to_file(
        recognition,
        image_path,
        options,
        &["-c", "tessedit_create_tsv=1"],
        "tsv",
        "tsv",
    )
}

fn run_tesseract_to_file(
    recognition: &RecognitionEngine,
    image_path: &Path,
    options: &OcrOptions,
    config: &[&str],
    suffix: &str,
    extension: &str,
) -> AppResult<String> {
    let output_base = tesseract_output_base(image_path, suffix);
    let output_path = output_base.with_extension(extension);
    let _ = fs::remove_file(&output_path);

    let output = run_tesseract(
        recognition.command(),
        image_path,
        &output_base,
        options,
        config,
        None,
    );
    if output.is_err() {
        let _ = fs::remove_file(&output_path);
    }
    output?;

    let text = fs::read_to_string(&output_path).map_err(|error| {
        AppError::FileSystem(format!(
            "Failed to read Tesseract output '{}': {}",
            output_path.display(),
            error
        ))
    });
    let _ = fs::remove_file(&output_path);
    text
}

fn tesseract_output_base(image_path: &Path, suffix: &str) -> PathBuf {
    let stem = image_path
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("ocr-page");
    image_path.with_file_name(format!("{stem}-{suffix}"))
}

fn run_tesseract_text_layer(
    command: Command,
    image_path: &Path,
    output_base: &Path,
    options: &OcrOptions,
    job: Option<&SearchablePdfJob<'_>>,
) -> AppResult<lopdf::Document> {
    run_tesseract(
        command,
        image_path,
        output_base,
        options,
        &[
            "--dpi",
            &options.dpi.round().to_string(),
            "-c",
            "textonly_pdf=1",
            "-c",
            "tessedit_create_pdf=1",
        ],
        job,
    )?;
    job.map_or(Ok(()), SearchablePdfJob::check)?;
    read_tesseract_text_layer(&output_base.with_extension("pdf"))
}

fn read_tesseract_text_layer(path: &Path) -> AppResult<lopdf::Document> {
    let unusable_layer = || {
        AppError::PdfEngine(
            "Tesseract did not produce a usable text-only PDF. Check its PDF support and tessdata."
                .into(),
        )
    };
    let metadata = fs::symlink_metadata(path).map_err(|_| unusable_layer())?;
    if !metadata.is_file() || metadata.len() > MAX_TEXT_LAYER_BYTES {
        return Err(unusable_layer());
    }
    let mut bytes = Vec::new();
    fs::File::open(path)
        .and_then(|file| file.take(MAX_TEXT_LAYER_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|_| unusable_layer())?;
    if bytes.len() as u64 > MAX_TEXT_LAYER_BYTES {
        return Err(unusable_layer());
    }
    lopdf::Document::load_mem(&bytes).map_err(layer::pdf_error)
}

fn run_tesseract(
    command: Command,
    image_path: &Path,
    output_base: &Path,
    options: &OcrOptions,
    config: &[&str],
    job: Option<&SearchablePdfJob<'_>>,
) -> AppResult<()> {
    let output = run_tesseract_output(command, image_path, output_base, options, config, job)?;
    check_recognition(output.status.success(), &output.stderr)
}

fn run_tesseract_output(
    mut command: Command,
    image_path: &Path,
    output_base: &Path,
    options: &OcrOptions,
    config: &[&str],
    job: Option<&SearchablePdfJob<'_>>,
) -> AppResult<Output> {
    command
        .arg(subprocess_path(image_path).as_ref())
        .arg(subprocess_path(output_base).as_ref());
    command.arg("-l").arg(&options.language);
    if let Some(psm) = options.page_segmentation_mode {
        command.arg("--psm").arg(psm.to_string());
    }
    command.args(config);

    let output = run_command_with_timeout(command, ocr_timeout(), job);
    job.map_or(Ok(()), SearchablePdfJob::check)?;
    output.map_err(|error| AppError::PdfEngine(format!("Failed to run Tesseract OCR: {error}")))
}

fn recognition_language_failed(stderr: &[u8]) -> bool {
    let detail = String::from_utf8_lossy(stderr);
    detail.contains("Failed loading language") || detail.contains("Error opening data file")
}

// A multi-language invocation can exit successfully after silently falling
// back to just one model. Never publish partial results or raw engine output.
fn check_recognition(success: bool, stderr: &[u8]) -> AppResult<()> {
    if recognition_language_failed(stderr) {
        return Err(AppError::PdfEngine(
            "Tesseract could not load every selected language. Check the installed language files."
                .into(),
        ));
    }
    if !success {
        return Err(AppError::PdfEngine(
            "Tesseract OCR failed. Check the selected language files and OCR settings.".into(),
        ));
    }
    Ok(())
}

// Read each stream only when data is ready. A launcher can exit while a
// descendant still holds its output handles, so waiting for EOF is unsafe.
#[cfg(unix)]
type OutputReader = std::os::unix::net::UnixStream;
#[cfg(windows)]
type OutputReader = io::PipeReader;

fn output_pipe() -> io::Result<(OutputReader, Stdio)> {
    #[cfg(unix)]
    {
        // A private socket pair lets only the parent end be nonblocking.
        let (reader, writer) = OutputReader::pair()?;
        reader.set_nonblocking(true)?;
        Ok((reader, std::os::fd::OwnedFd::from(writer).into()))
    }
    #[cfg(windows)]
    {
        let (reader, writer) = io::pipe()?;
        Ok((reader, writer.into()))
    }
}

#[cfg(windows)]
fn available_bytes(reader: &OutputReader) -> io::Result<usize> {
    use std::{ffi::c_void, os::windows::io::AsRawHandle, ptr::null_mut};

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn PeekNamedPipe(
            pipe: *mut c_void,
            buffer: *mut c_void,
            size: u32,
            read: *mut u32,
            available: *mut u32,
            remaining: *mut u32,
        ) -> i32;
    }
    let mut available = 0;
    // SAFETY: reader owns this live pipe handle, available is a writable DWORD,
    // and all optional buffers are null. There is no competing reader.
    let ok = unsafe {
        PeekNamedPipe(
            reader.as_raw_handle(),
            null_mut(),
            0,
            null_mut(),
            &mut available,
            null_mut(),
        )
    };
    if ok == 0 {
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::BrokenPipe {
            return Err(error);
        }
        return Ok(0);
    }
    Ok(available as usize)
}

fn read_output_chunk(reader: &mut OutputReader, output: &mut Vec<u8>) -> io::Result<bool> {
    let mut chunk = [0; 16 * 1024];
    #[cfg(windows)]
    let capacity = available_bytes(reader)?.min(chunk.len());
    #[cfg(unix)]
    let capacity = chunk.len();
    if capacity == 0 {
        return Ok(false);
    }
    let count = match reader.read(&mut chunk[..capacity]) {
        Ok(0) => return Ok(false),
        Ok(count) => count,
        Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(false),
        Err(error) if error.kind() == io::ErrorKind::Interrupted => return Ok(true),
        Err(error) => return Err(error),
    };
    if output.len() + count > MAX_OCR_STREAM_BYTES {
        // Discarding the tail could hide a failed language load.
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "OCR output limit exceeded.",
        ));
    }
    output.extend_from_slice(&chunk[..count]);
    Ok(true)
}

fn run_command_with_timeout(
    mut command: Command,
    timeout: Duration,
    job: Option<&SearchablePdfJob<'_>>,
) -> io::Result<Output> {
    let canceled = || job.is_some_and(SearchablePdfJob::canceled);
    if canceled() {
        return Err(searchable_job::cancellation_error());
    }
    let (mut out, stdout) = output_pipe()?;
    let (mut err, stderr) = output_pipe()?;
    let mut child = command.stdout(stdout).stderr(stderr).spawn()?;
    drop(command);
    let started_at = Instant::now();
    let result = (|| {
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        loop {
            if canceled() {
                return Err(searchable_job::cancellation_error());
            }
            if started_at.elapsed() >= timeout {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    format!("process exceeded {} seconds", timeout.as_secs()),
                ));
            }
            // Check exit before draining so the final writes cannot race us.
            // A single chunk per stream keeps timeouts and cancellation live.
            let status = child.try_wait()?;
            let read_out = read_output_chunk(&mut out, &mut stdout)?;
            let read_err = read_output_chunk(&mut err, &mut stderr)?;
            if !read_out && !read_err {
                if let Some(status) = status {
                    return Ok(Output {
                        status,
                        stdout,
                        stderr,
                    });
                }
                thread::sleep(Duration::from_millis(5));
            }
        }
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result
}

fn command_output_text(output: &Output) -> String {
    let stdout = String::from_utf8_lossy(&output.stdout);
    if stdout.trim().is_empty() {
        String::from_utf8_lossy(&output.stderr).into_owned()
    } else {
        stdout.into_owned()
    }
}

fn validate_ocr_options(
    language: Option<&str>,
    page_segmentation_mode: Option<u8>,
    dpi: Option<f32>,
) -> AppResult<OcrOptions> {
    Ok(OcrOptions {
        language: validate_ocr_language(language)?,
        page_segmentation_mode: validate_page_segmentation_mode(page_segmentation_mode)?,
        dpi: validate_ocr_dpi(dpi)?,
    })
}

fn validate_ocr_language(language: Option<&str>) -> AppResult<String> {
    let Some(language) = language else {
        return Ok("eng".to_string());
    };
    let language = language.trim();
    if language.is_empty() {
        return Err(AppError::InvalidInput(
            "OCR language must not be empty; omit it to use eng.".to_string(),
        ));
    }
    if language.len() > MAX_LANGUAGE_LEN {
        return Err(AppError::InvalidInput(format!(
            "OCR language must be at most {} characters.",
            MAX_LANGUAGE_LEN
        )));
    }

    for segment in language.split('+') {
        if !is_ocr_language_code(segment) {
            return Err(AppError::InvalidInput(
                "OCR language must contain Tesseract language codes such as eng or eng+swe."
                    .to_string(),
            ));
        }
    }

    Ok(language.to_string())
}

fn validate_recognition_languages(language: Option<&str>, destination: &str) -> AppResult<String> {
    let language = validate_ocr_language(language)?;
    let mut codes = HashSet::new();
    for code in language.split('+') {
        if code.eq_ignore_ascii_case("osd") {
            return Err(AppError::InvalidInput(format!(
                "Choose recognition languages for {destination} OCR. The osd model only detects orientation and script."
            )));
        }
        if !codes.insert(code.to_ascii_lowercase()) {
            return Err(AppError::InvalidInput(format!(
                "Choose each {destination} OCR language only once."
            )));
        }
    }
    Ok(language)
}

fn is_ocr_language_code(code: &str) -> bool {
    !code.is_empty()
        && code.len() <= MAX_LANGUAGE_LEN
        && code
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

fn validate_page_segmentation_mode(psm: Option<u8>) -> AppResult<Option<u8>> {
    if let Some(psm) = psm {
        if psm > 13 {
            return Err(AppError::InvalidInput(
                "OCR page segmentation mode must be between 0 and 13.".to_string(),
            ));
        }
    }
    Ok(psm)
}

fn validate_ocr_dpi(dpi: Option<f32>) -> AppResult<f32> {
    let dpi = dpi.unwrap_or(DEFAULT_OCR_DPI);
    if !dpi.is_finite() || !(MIN_OCR_DPI..=MAX_OCR_DPI).contains(&dpi) {
        return Err(AppError::InvalidInput(format!(
            "OCR DPI must be between {} and {}.",
            MIN_OCR_DPI, MAX_OCR_DPI
        )));
    }
    Ok(dpi)
}

fn validate_min_text_chars(min_text_chars: Option<u32>) -> AppResult<u32> {
    let min_text_chars = min_text_chars.unwrap_or(DEFAULT_MIN_TEXT_CHARS);
    if min_text_chars > 10_000 {
        return Err(AppError::InvalidInput(
            "OCR analysis text threshold must be 10,000 characters or less.".to_string(),
        ));
    }
    Ok(min_text_chars)
}

fn classify_page_text(text_char_count: u32, min_text_chars: u32) -> OcrPageClassification {
    if text_char_count == 0 {
        OcrPageClassification::ImageOnly
    } else if text_char_count <= min_text_chars {
        OcrPageClassification::NearZeroText
    } else {
        OcrPageClassification::Text
    }
}

fn validate_page_index(
    handle: &crate::pdf_engine::DocumentHandle,
    page_index: u32,
) -> AppResult<()> {
    let page_count = page_count(handle)?;
    if page_index >= page_count {
        return Err(AppError::InvalidInput(format!(
            "Page index {} is out of range (document has {} pages)",
            page_index, page_count
        )));
    }
    Ok(())
}

fn resolve_page_indices(
    handle: &crate::pdf_engine::DocumentHandle,
    requested: Option<&[u32]>,
) -> AppResult<Vec<u32>> {
    let page_count = page_count(handle)?;
    let requested = match requested {
        Some([]) => {
            return Err(AppError::InvalidInput(
                "OCR export requires at least one page.".to_string(),
            ))
        }
        Some(indices) => indices.to_vec(),
        None => (0..page_count).collect(),
    };

    let mut seen = vec![false; page_count as usize];
    let mut resolved = Vec::with_capacity(requested.len());
    for page_index in requested {
        if page_index >= page_count {
            return Err(AppError::InvalidInput(format!(
                "Page index {} is out of range (document has {} pages)",
                page_index, page_count
            )));
        }
        if !seen[page_index as usize] {
            seen[page_index as usize] = true;
            resolved.push(page_index);
        }
    }

    Ok(resolved)
}

fn page_count(handle: &crate::pdf_engine::DocumentHandle) -> AppResult<u32> {
    handle.page_count()
}

fn parse_tesseract_tsv(tsv: &str) -> Vec<OcrWordBox> {
    let mut lines = tsv.lines();
    let Some(header) = lines.next() else {
        return Vec::new();
    };
    let headers = header.split('\t').collect::<Vec<_>>();
    let index_of = |name: &str| headers.iter().position(|header| *header == name);

    let Some(level_index) = index_of("level") else {
        return Vec::new();
    };
    let Some(left_index) = index_of("left") else {
        return Vec::new();
    };
    let Some(top_index) = index_of("top") else {
        return Vec::new();
    };
    let Some(width_index) = index_of("width") else {
        return Vec::new();
    };
    let Some(height_index) = index_of("height") else {
        return Vec::new();
    };
    let Some(conf_index) = index_of("conf") else {
        return Vec::new();
    };
    let Some(text_index) = index_of("text") else {
        return Vec::new();
    };

    lines
        .filter_map(|line| {
            let columns = line.split('\t').collect::<Vec<_>>();
            if columns.len() <= text_index || columns.get(level_index)? != &"5" {
                return None;
            }
            let text = columns.get(text_index)?.trim();
            if text.is_empty() {
                return None;
            }
            let width = parse_tsv_u32(columns.get(width_index)?)?;
            let height = parse_tsv_u32(columns.get(height_index)?)?;
            if width == 0 || height == 0 {
                return None;
            }
            Some(OcrWordBox {
                text: text.to_string(),
                left: parse_tsv_u32(columns.get(left_index)?)?,
                top: parse_tsv_u32(columns.get(top_index)?)?,
                width,
                height,
                confidence: parse_tsv_confidence(columns.get(conf_index)?),
            })
        })
        .collect()
}

fn parse_tsv_u32(value: &str) -> Option<u32> {
    value.trim().parse::<i64>().ok().and_then(|number| {
        if number >= 0 {
            Some(number as u32)
        } else {
            None
        }
    })
}

fn parse_tsv_confidence(value: &str) -> Option<f32> {
    let confidence = value.trim().parse::<f32>().ok()?;
    if confidence >= 0.0 && confidence.is_finite() {
        Some(confidence)
    } else {
        None
    }
}

fn mean_word_confidence(words: &[OcrWordBox]) -> Option<f32> {
    let mut total = 0.0_f32;
    let mut count = 0_u32;
    for confidence in words.iter().filter_map(|word| word.confidence) {
        total += confidence;
        count += 1;
    }
    if count == 0 {
        None
    } else {
        Some(total / count as f32)
    }
}

fn ocr_timeout() -> Duration {
    Duration::from_secs(OCR_TIMEOUT_SECONDS)
}

fn inspection_timeout() -> Duration {
    Duration::from_secs(INSPECTION_TIMEOUT_SECONDS)
}

#[cfg(test)]
mod tests {
    use super::{
        classify_page_text, mean_word_confidence, parse_tesseract_tsv, tesseract_support_state,
        validate_ocr_dpi, validate_ocr_language, validate_page_segmentation_mode,
        OcrPageClassification,
    };

    #[test]
    fn validate_ocr_language_accepts_tesseract_language_codes() {
        assert_eq!(validate_ocr_language(None).unwrap(), "eng");
        assert_eq!(validate_ocr_language(Some("eng+swe")).unwrap(), "eng+swe");
        assert_eq!(
            validate_ocr_language(Some("script-Latin")).unwrap(),
            "script-Latin"
        );
    }

    #[test]
    fn validate_ocr_language_rejects_shell_like_or_empty_values() {
        assert!(validate_ocr_language(Some("")).is_err());
        assert!(validate_ocr_language(Some("eng;rm")).is_err());
        assert!(validate_ocr_language(Some("eng/../../data")).is_err());
    }

    #[test]
    fn validate_page_segmentation_mode_rejects_out_of_range_values() {
        assert_eq!(validate_page_segmentation_mode(None).unwrap(), None);
        assert_eq!(validate_page_segmentation_mode(Some(0)).unwrap(), Some(0));
        assert_eq!(validate_page_segmentation_mode(Some(13)).unwrap(), Some(13));
        assert!(validate_page_segmentation_mode(Some(14)).is_err());
    }

    #[test]
    fn validate_ocr_dpi_keeps_rendering_bounded() {
        assert_eq!(validate_ocr_dpi(None).unwrap(), 200.0);
        assert_eq!(validate_ocr_dpi(Some(150.0)).unwrap(), 150.0);
        assert!(validate_ocr_dpi(Some(99.0)).is_err());
        assert!(validate_ocr_dpi(Some(301.0)).is_err());
        assert!(validate_ocr_dpi(Some(f32::NAN)).is_err());
    }

    #[test]
    fn classify_page_text_marks_zero_and_near_zero_pages_as_needing_ocr() {
        assert_eq!(classify_page_text(0, 12), OcrPageClassification::ImageOnly);
        assert_eq!(
            classify_page_text(4, 12),
            OcrPageClassification::NearZeroText
        );
        assert_eq!(classify_page_text(40, 12), OcrPageClassification::Text);
    }

    #[test]
    fn parse_tesseract_tsv_extracts_word_boxes_and_confidence() {
        let tsv = "\
level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext
1\t1\t0\t0\t0\t0\t0\t0\t100\t40\t-1\t
5\t1\t1\t1\t1\t1\t10\t12\t30\t9\t92.4\tHello
5\t1\t1\t1\t1\t2\t45\t12\t42\t9\t88\tworld
5\t1\t1\t1\t1\t3\t90\t12\t0\t9\t75\tignored
";

        let words = parse_tesseract_tsv(tsv);

        assert_eq!(words.len(), 2);
        assert_eq!(words[0].text, "Hello");
        assert_eq!(words[0].left, 10);
        assert_eq!(words[0].confidence, Some(92.4));
        assert_eq!(words[1].text, "world");
        assert_eq!(mean_word_confidence(&words).unwrap().round(), 90.0);
    }

    #[test]
    fn tesseract_support_requires_listed_languages() {
        let version = Some("tesseract 5.5.0".to_string());

        assert_eq!(
            tesseract_support_state(&version, &Ok(vec!["eng".to_string()])),
            (true, None)
        );

        let empty_languages = tesseract_support_state(&version, &Ok(Vec::new()));
        assert!(!empty_languages.0);
        assert!(empty_languages
            .1
            .as_deref()
            .unwrap_or_default()
            .contains("no OCR languages"));

        let failed_languages =
            tesseract_support_state(&version, &Err("Error opening data file".to_string()));
        assert!(!failed_languages.0);
        assert!(failed_languages
            .1
            .as_deref()
            .unwrap_or_default()
            .contains("tessdata"));
    }

    #[test]
    fn rejects_partial_language_loading_even_on_success_and_keeps_stderr_private() {
        let detail = b"Failed loading language 'missing_model'\n";
        let error = super::check_recognition(true, detail)
            .unwrap_err()
            .to_string();
        assert!(error.contains("language"));
        assert!(!error.contains("missing_model"));
        assert!(super::check_recognition(false, b"other failure").is_err());
        assert!(super::check_recognition(true, b"Estimating resolution as 200").is_ok());
    }

    #[test]
    fn drains_both_ocr_streams_and_rejects_excess_output() {
        use std::{io::Write, process::Command, thread, time::Duration};

        const MODE: &str = "NINEHUNDREDPDF_TEST_OCR_STREAMS";
        const SIZE: usize = 256 * 1024;
        // Run this same test as a standalone output producer on every desktop.
        if let Ok(mode) = std::env::var(MODE) {
            match mode.as_str() {
                "both" => {
                    let writer = thread::spawn(|| {
                        std::io::stdout().write_all(&vec![b'~'; SIZE]).unwrap();
                    });
                    let mut stderr = std::io::stderr().lock();
                    stderr.write_all(&vec![b'@'; SIZE]).unwrap();
                    stderr.write_all(b"Failed loading language").unwrap();
                    writer.join().unwrap();
                }
                "overflow" => {
                    let _ =
                        std::io::stderr().write_all(&vec![b'@'; super::MAX_OCR_STREAM_BYTES + 1]);
                }
                "stall" => thread::sleep(Duration::from_secs(5)),
                _ => panic!("Unknown OCR test mode"),
            }
            return;
        }
        let run = |mode: &str, timeout| {
            let mut command = Command::new(std::env::current_exe().unwrap());
            command.env(MODE, mode).args([
                "--exact",
                "commands::ocr::tests::drains_both_ocr_streams_and_rejects_excess_output",
                "--nocapture",
            ]);
            super::run_command_with_timeout(command, timeout, None)
        };
        let output = run("both", Duration::from_secs(10)).unwrap();
        assert!(output.status.success());
        assert_eq!(output.stdout.iter().filter(|&&b| b == b'~').count(), SIZE);
        assert_eq!(output.stderr.iter().filter(|&&b| b == b'@').count(), SIZE);
        assert!(super::check_recognition(true, &output.stderr).is_err());
        let error = run("overflow", Duration::from_secs(10)).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::InvalidData);
        assert_eq!(error.to_string(), "OCR output limit exceeded.");
        let error = run("stall", Duration::from_millis(100)).unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::TimedOut);
    }

    #[test]
    fn idle_inherited_writer_does_not_block_ocr_reads() {
        use std::{sync::mpsc, thread, time::Duration};

        let (mut reader, writer) = super::output_pipe().unwrap();
        let (done, receiver) = mpsc::channel();
        // Hold the writer open like a grandchild, with a fallback close so a
        // regression fails this test instead of hanging the entire suite.
        let release = thread::spawn(move || {
            let result = receiver.recv_timeout(Duration::from_secs(2));
            drop(writer);
            result
        });
        assert!(!super::read_output_chunk(&mut reader, &mut Vec::new()).unwrap());
        let _ = done.send(());
        release.join().unwrap().unwrap();
    }

    #[test]
    fn scratch_is_private_and_removes_unexpected_outputs_on_drop() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let scratch = super::OcrScratch::new(&root).unwrap();
        let path = scratch.0.clone();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                std::fs::metadata(&path).unwrap().permissions().mode() & 0o777,
                0o700
            );
        }
        std::fs::write(path.join("page.png"), b"fixture").unwrap();
        std::fs::write(path.join("layer.txt"), b"unexpected side file").unwrap();
        drop(scratch);
        assert!(!path.exists());
        std::fs::remove_dir(root.join("ocr")).unwrap();
        std::fs::remove_dir(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn canceled_ocr_kills_and_reaps_the_running_child() {
        use super::{cancel_ocr_searchable_pdf, run_command_with_timeout, SearchablePdfJob};
        use std::{
            fs,
            process::Command,
            thread,
            time::{Duration, Instant},
        };

        let ready = std::env::temp_dir().join(format!("900pdf-ocr-child-{}", uuid::Uuid::new_v4()));
        let job_id = uuid::Uuid::new_v4().to_string();
        let job = SearchablePdfJob::new(&job_id, |_, _| {}).unwrap();
        let ready_for_cancel = ready.clone();
        let cancel = thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(5);
            while !ready_for_cancel.exists() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(10));
            }
            assert!(ready_for_cancel.exists());
            assert!(cancel_ocr_searchable_pdf(job_id));
        });

        let mut command = Command::new("/bin/sh");
        command.args(["-c", r#"printf '%s\n' "$$" > "$1"; exec sleep 15"#, "sh"]);
        command.arg(&ready);
        let error =
            run_command_with_timeout(command, Duration::from_secs(10), Some(&job)).unwrap_err();
        cancel.join().unwrap();
        assert_eq!(error.to_string(), "Searchable PDF export canceled.");
        let pid = fs::read_to_string(&ready).unwrap();
        fs::remove_file(ready).unwrap();
        assert!(!Command::new("/bin/kill")
            .args(["-0", pid.trim()])
            .stderr(std::process::Stdio::null())
            .status()
            .unwrap()
            .success());
    }

    #[cfg(unix)]
    #[test]
    fn run_tesseract_file_output_reads_and_removes_fake_outputs() {
        use super::{
            run_tesseract_text, run_tesseract_tsv, tesseract_output_base, OcrOptions,
            TesseractEngine,
        };
        use std::fs;
        use std::os::unix::fs::PermissionsExt;

        let temp_dir =
            std::env::temp_dir().join(format!("900pdf-ocr-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&temp_dir).expect("temp dir should be writable");
        let executable = temp_dir.join("tesseract");
        let image_path = temp_dir.join("page.png");
        fs::write(&image_path, b"fake image").expect("fake image should be writable");
        fs::write(
            &executable,
            r#"#!/bin/sh
last=""
for arg in "$@"; do
  last="$arg"
done
if [ "$last" = "tessedit_create_tsv=1" ]; then
  printf 'level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n5\t1\t1\t1\t1\t1\t2\t3\t4\t5\t91\tFake\n' > "$2.tsv"
else
  printf 'Fake OCR text\n' > "$2.txt"
fi
"#,
        )
        .expect("fake tesseract should be writable");
        let mut permissions = fs::metadata(&executable)
            .expect("fake executable metadata should load")
            .permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(&executable, permissions).expect("fake executable should be chmodded");

        let options = OcrOptions {
            language: "eng".to_string(),
            page_segmentation_mode: Some(6),
            dpi: 200.0,
        };

        let engine = TesseractEngine::system(executable);
        let recognition = engine.prepare(&temp_dir, "eng", Some(6), None).unwrap();
        let text = run_tesseract_text(&recognition, &image_path, &options)
            .expect("fake text OCR should succeed");
        let tsv = run_tesseract_tsv(&recognition, &image_path, &options)
            .expect("fake TSV OCR should succeed");

        assert_eq!(text, "Fake OCR text\n");
        assert!(tsv.contains("Fake"));
        assert!(!tesseract_output_base(&image_path, "text")
            .with_extension("txt")
            .exists());
        assert!(!tesseract_output_base(&image_path, "tsv")
            .with_extension("tsv")
            .exists());

        let _ = fs::remove_dir_all(temp_dir);
    }
}
