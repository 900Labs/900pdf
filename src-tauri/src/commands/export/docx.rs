//! Export selectable PDF text, simple tables, and isolated pictures to Word.
pub(super) mod display;
mod layout;
pub(super) use layout::extract_csv_tables;
mod package;
mod pictures;

use std::collections::HashSet;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use lopdf::Document;
use sha2::{Digest, Sha256};

use super::text_layer::{invalid_geometry, no_text_reason};
use super::{DocxExportResult, ExportStaging};
use crate::commands::annotation_export::{page_rotation, visible_page_box};
use crate::commands::file::{
    get_open_document, lock_document_file_operation_cancelable, lock_file_operation_cancelable,
};
use crate::commands::ocr::{prepare_docx_ocr, SearchablePdfJob};
use crate::commands::output_safety::{
    guard_outputs, guard_outputs_with_lock, publish_no_clobber, OutputGuard,
};
use crate::commands::pdf_write::{
    guard_against_pending_redactions, has_pdf_encryption, reject_pending_redactions,
};
use crate::commands::policy::{
    enforce_ocr_allowed, enforce_path_allowed, enforce_resolved_path_allowed,
};
use crate::pdf_engine::{
    metadata,
    renderer::{content_uuid, document_id_from_bytes},
    DocumentHandle,
};
use crate::utils::error::{AppError, AppResult};
use crate::AppState;

use layout::{Block, OcrInput, SourcePage};
use package::{DocxPackage, ParagraphStyle};
use pictures::{CandidatePage, PictureBudget, PreparationBudget};

static DOCX_EXPORT_LOCK: Mutex<()> = Mutex::new(());
const MAX_SOURCE_BYTES: u64 = 256 * 1024 * 1024;
const MAX_PAGES: u32 = 1_000;
const MAX_TEXT_BYTES: usize = 16 * 1024 * 1024;
const MAX_PARAGRAPHS: usize = 100_000;

#[derive(Clone, Copy)]
pub(super) struct OcrRequest<'a> {
    pub(super) language: &'a str,
    pub(super) job: &'a SearchablePdfJob<'a>,
    pub(super) recognize_mixed_pages: bool,
}

pub(super) fn export(
    state: &tauri::State<'_, AppState>,
    doc_id: &str,
    output_path: String,
    include_hidden_text: bool,
    ocr: Option<OcrRequest<'_>>,
) -> AppResult<DocxExportResult> {
    let job = ocr.map(|request| request.job);
    if job.is_some() {
        enforce_ocr_allowed(&state.app_data_dir)?;
    }
    let requested = PathBuf::from(&output_path);
    if !requested
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("docx"))
    {
        return Err(AppError::InvalidInput(
            "Choose a new .docx file for the export.".into(),
        ));
    }
    let _export_lock = if let Some(job) = job {
        lock_file_operation_cancelable(&DOCX_EXPORT_LOCK, || job.check())?
    } else {
        DOCX_EXPORT_LOCK
            .lock()
            .map_err(|_| AppError::PdfEngine("Could not start DOCX export.".into()))?
    };
    let handle = get_open_document(state, doc_id)?;
    let source = PathBuf::from(&handle.path);
    let guard = guard_export_output(state, &requested, &source, job)?;
    let destination = guard.output(0).to_owned();
    require_new_destination(&destination)?;
    check_paths(state, &handle, &destination)?;
    drop(guard);

    let (page_count, protected) =
        handle.with_document(|doc| Ok((doc.pages().len() as u32, metadata::is_protected(doc))))?;
    if protected {
        return Err(encrypted());
    }
    if page_count > MAX_PAGES {
        return Err(AppError::InvalidInput(format!(
            "DOCX export supports PDFs of up to {MAX_PAGES} pages."
        )));
    }
    let pages = source_pages(state, &handle, page_count, job)?;
    let recognize_mixed_pages = ocr.is_some_and(|request| request.recognize_mixed_pages);
    let recognition = ocr
        .map(|request| {
            request.job.progress(0, page_count)?;
            prepare_docx_ocr(state, request.language, request.job)
                .map(|engine| (engine, request.job))
        })
        .transpose()?;
    check_job(job)?;

    let directory = destination.parent().ok_or_else(|| {
        AppError::InvalidInput("Choose a destination for the DOCX export.".into())
    })?;
    let staging = ExportStaging::new(directory, "docx")?;
    let staged = staging.0.join("content.docx");
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let file = options.open(&staged)?;
    let mut package = DocxPackage::new(file)?;
    let mut pages_without_text = 0;
    let mut excluded_hidden_text = false;
    let mut picture_count = 0;
    let mut ocr_page_count = 0;
    let mut picture_budget = PictureBudget::default();
    let mut budget = TextBudget {
        bytes: MAX_TEXT_BYTES,
        paragraphs: MAX_PARAGRAPHS,
    };
    for (index, (page, candidates)) in pages.into_iter().enumerate() {
        check_job(job)?;
        if index != 0 {
            package.write_page_break()?;
        }
        let mut layout = layout::extract(
            &handle,
            index as u16,
            page,
            include_hidden_text,
            recognize_mixed_pages,
        )?;
        excluded_hidden_text |= layout.excluded_hidden_text();
        let recognized = if let Some((engine, job)) = &recognition {
            match layout.ocr_input()? {
                OcrInput::Scan => {
                    let paragraphs = engine.recognize_page(&handle, index as u32, job)?;
                    write_ocr_paragraphs(&mut package, &mut budget, paragraphs)?
                }
                OcrInput::Mixed => {
                    let lines = engine.recognize_mixed_page(&handle, index as u32, job)?;
                    let recognized = !lines.is_empty();
                    layout.merge_ocr(lines);
                    recognized
                }
                _ => false,
            }
        } else {
            false
        };
        if recognized {
            ocr_page_count += 1;
        }
        if layout.is_empty() {
            if !recognized {
                pages_without_text += 1;
                package.write_paragraph("", ParagraphStyle::Body)?;
            }
        } else {
            let pictures = candidates.map_or_else(Vec::new, |candidates| {
                pictures::extract(
                    &handle,
                    index as u16,
                    candidates,
                    &mut picture_budget,
                    &layout.picture_gaps(),
                )
            });
            for block in layout.with_pictures(pictures) {
                check_job(job)?;
                budget.record(&block)?;
                match block {
                    Block::Paragraph(paragraph) => package.write_paragraph(
                        &paragraph.text,
                        if paragraph.heading {
                            ParagraphStyle::Heading
                        } else {
                            ParagraphStyle::Body
                        },
                    )?,
                    Block::Table(rows) => package.write_table(&rows)?,
                    Block::Picture(picture) => {
                        let [left, bottom, right, top] = picture.bounds;
                        package.write_picture(
                            picture.png,
                            picture.width,
                            picture.height,
                            right - left,
                            top - bottom,
                        )?;
                        picture_count += 1;
                    }
                }
            }
        }
        if let Some(job) = job {
            job.progress(index as u32 + 1, page_count)?;
        }
    }
    if pages_without_text == page_count {
        return Ok(DocxExportResult {
            output_path: None,
            supported: false,
            reason: no_text_reason(excluded_hidden_text).into(),
            page_count,
            pages_without_text,
            picture_count: 0,
            ocr_page_count: 0,
        });
    }
    check_job(job)?;
    package.finish()?;
    OpenOptions::new().write(true).open(&staged)?.sync_all()?;

    let guard = guard_export_output(state, &requested, &source, job)?;
    if guard.output(0) != destination {
        return Err(AppError::FileSystem(
            "The DOCX destination changed during export.".into(),
        ));
    }
    require_new_destination(&destination)?;
    if source_id(&source, job)? != handle.content_id
        || get_open_document(state, doc_id)
            .ok()
            .is_none_or(|current| current.content_id != handle.content_id)
    {
        return Err(source_changed());
    }
    check_paths(state, &handle, &destination)?;
    if job.is_some() {
        enforce_ocr_allowed(&state.app_data_dir)?;
    }
    let _local_annotations = guard_against_pending_redactions(&state.db, handle.content_id)?;
    if let Some(job) = job {
        job.begin_publication()?;
    }
    publish_no_clobber(&staged, &destination)?;

    Ok(DocxExportResult {
        output_path: Some(output_path),
        supported: true,
        reason: "Saved the editable DOCX copy.".into(),
        page_count,
        pages_without_text,
        picture_count,
        ocr_page_count,
    })
}

fn check_job(job: Option<&SearchablePdfJob<'_>>) -> AppResult<()> {
    job.map_or(Ok(()), SearchablePdfJob::check)
}

fn guard_export_output(
    state: &AppState,
    requested: &Path,
    source: &Path,
    job: Option<&SearchablePdfJob<'_>>,
) -> AppResult<OutputGuard> {
    let outputs = [requested.to_path_buf()];
    let inputs = [source.to_path_buf()];
    if let Some(job) = job {
        let lock = lock_document_file_operation_cancelable(|| job.check())?;
        guard_outputs_with_lock(Some(state), &outputs, &inputs, lock)
    } else {
        guard_outputs(Some(state), &outputs, &inputs)
    }
}

fn write_ocr_paragraphs(
    package: &mut DocxPackage<File>,
    budget: &mut TextBudget,
    paragraphs: Vec<String>,
) -> AppResult<bool> {
    let mut has_text = false;
    for text in paragraphs {
        if !text.trim().is_empty() {
            budget.record_counts(text.len(), 1)?;
            package.write_paragraph(&text, ParagraphStyle::Body)?;
            has_text = true;
        }
    }
    Ok(has_text)
}

struct TextBudget {
    bytes: usize,
    paragraphs: usize,
}

impl TextBudget {
    fn record(&mut self, block: &Block) -> AppResult<()> {
        let (bytes, paragraphs) = match block {
            Block::Paragraph(paragraph) => (paragraph.text.len(), 1),
            Block::Table(rows) => (
                rows.iter().flatten().map(String::len).sum(),
                rows.iter().map(Vec::len).sum(),
            ),
            Block::Picture(_) => return Ok(()),
        };
        self.record_counts(bytes, paragraphs)
    }

    fn record_counts(&mut self, bytes: usize, paragraphs: usize) -> AppResult<()> {
        if bytes > self.bytes || paragraphs > self.paragraphs {
            return Err(AppError::InvalidInput("This PDF contains too much text for one editable DOCX. Split it into smaller PDFs and try again.".into()));
        }
        self.bytes -= bytes;
        self.paragraphs -= paragraphs;
        Ok(())
    }
}

fn source_pages(
    state: &AppState,
    handle: &DocumentHandle,
    page_count: u32,
    job: Option<&SearchablePdfJob<'_>>,
) -> AppResult<Vec<(SourcePage, Option<CandidatePage>)>> {
    check_job(job)?;
    let path = Path::new(&handle.path);
    let metadata = fs::symlink_metadata(path).map_err(|_| source_changed())?;
    if !metadata.is_file() {
        return Err(source_changed());
    }
    if metadata.len() > MAX_SOURCE_BYTES {
        return Err(source_size_error());
    }
    let mut bytes = Vec::with_capacity(metadata.len() as usize);
    File::open(path)
        .map_err(|_| source_changed())?
        .take(MAX_SOURCE_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| source_changed())?;
    check_job(job)?;
    if bytes.len() as u64 > MAX_SOURCE_BYTES {
        return Err(source_size_error());
    }
    if document_id_from_bytes(&bytes) != handle.content_id {
        return Err(source_changed());
    }
    let document = Document::load_mem(&bytes).map_err(|_| {
        AppError::PdfEngine("Could not read the PDF structure for DOCX export.".into())
    })?;
    drop(bytes);
    check_job(job)?;
    if has_pdf_encryption(&document) || document.trailer.has(b"Encrypt") {
        return Err(encrypted());
    }
    reject_pending_redactions(state, handle, Some(&document))?;
    let ids = document.get_pages();
    if ids.len() != page_count as usize
        || ids.values().copied().collect::<HashSet<_>>().len() != ids.len()
    {
        return Err(AppError::PdfEngine(
            "Could not match the visible pages to the source PDF.".into(),
        ));
    }
    let mut preparation_budget = PreparationBudget::default();
    ids.into_values()
        .map(|id| {
            check_job(job)?;
            let crop = visible_page_box(&document, id).map_err(|_| invalid_geometry())?;
            let rotation = page_rotation(&document, id).map_err(|_| invalid_geometry())? as u16;
            let candidates =
                CandidatePage::prepare(&document, id, crop, rotation, &mut preparation_budget);
            Ok((SourcePage { crop, rotation }, candidates))
        })
        .collect()
}

fn source_id(path: &Path, job: Option<&SearchablePdfJob<'_>>) -> AppResult<uuid::Uuid> {
    if !path
        .symlink_metadata()
        .map_err(|_| source_changed())?
        .is_file()
    {
        return Err(source_changed());
    }
    let mut file = File::open(path).map_err(|_| source_changed())?;
    let metadata = file.metadata().map_err(|_| source_changed())?;
    if !metadata.is_file() || metadata.len() > MAX_SOURCE_BYTES {
        return Err(source_changed());
    }
    let mut digest = Sha256::new();
    let mut buffer = [0; 64 * 1024];
    let mut remaining = MAX_SOURCE_BYTES;
    loop {
        check_job(job)?;
        let count = file.read(&mut buffer).map_err(|_| source_changed())?;
        if count == 0 {
            break;
        }
        remaining = remaining
            .checked_sub(count as u64)
            .ok_or_else(source_changed)?;
        digest.update(&buffer[..count]);
    }
    Ok(content_uuid(&digest.finalize()))
}

fn require_new_destination(destination: &Path) -> AppResult<()> {
    match destination.symlink_metadata() {
        Ok(_) => Err(AppError::InvalidInput(
            "The DOCX destination already exists. Choose a new file.".into(),
        )),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(_) => Err(AppError::FileSystem(
            "Could not check the DOCX destination.".into(),
        )),
    }
}

fn check_paths(state: &AppState, handle: &DocumentHandle, destination: &Path) -> AppResult<()> {
    enforce_path_allowed(&state.app_data_dir, &handle.path, "DOCX source")?;
    enforce_resolved_path_allowed(&state.app_data_dir, destination, "DOCX output")
}

fn source_changed() -> AppError {
    AppError::FileSystem(
        "The source PDF changed on disk or was closed. Reopen it before exporting.".into(),
    )
}

fn encrypted() -> AppError {
    AppError::InvalidInput("Editable DOCX export does not support encrypted PDFs.".into())
}

fn source_size_error() -> AppError {
    AppError::InvalidInput("Editable DOCX export supports source PDFs up to 256 MiB.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_all_table_cells_and_their_utf8_bytes_against_existing_limits() {
        let table = Block::Table(vec![
            vec!["é".into(), "".into()],
            vec!["".into(), "£".into()],
        ]);
        for (bytes, paragraphs) in [(3, 4), (4, 3)] {
            let mut budget = TextBudget { bytes, paragraphs };
            assert!(budget.record(&table).is_err());
        }

        let mut budget = TextBudget {
            bytes: 4,
            paragraphs: 4,
        };
        budget.record(&table).unwrap();
        assert_eq!((budget.bytes, budget.paragraphs), (0, 0));
    }
}
