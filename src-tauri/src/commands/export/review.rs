//! Prepare an offline table preview and publish only freshly verified rows.
mod workbook;

use std::collections::HashSet;
use std::fs::{File, Metadata, OpenOptions};
use std::io::{BufWriter, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use lopdf::Document;
use same_file::Handle as FileIdentity;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tauri::State;
use uuid::Uuid;

use super::{csv_field, docx::extract_preview_tables, ExportStaging};
use crate::commands::file::{
    get_open_document, lock_document_file_operation_cancelable, lock_file_operation_cancelable,
};
use crate::commands::ocr::{prepare_docx_ocr, validate_docx_ocr_language, SearchablePdfJob};
use crate::commands::output_safety::{guard_outputs_with_lock, publish_no_clobber, OutputGuard};
use crate::commands::pdf_write::{
    guard_against_pending_redactions, has_pdf_encryption, reject_pending_redactions,
};
use crate::commands::policy::{enforce_ocr_allowed, enforce_resolved_path_allowed};
use crate::pdf_engine::{metadata, renderer::content_uuid, DocumentHandle};
use crate::utils::error::{AppError, AppResult};
use crate::AppState;

static REVIEW_LOCK: Mutex<()> = Mutex::new(());
const MAX_SOURCE_BYTES: u64 = 256 * 1024 * 1024;
const MAX_PAGES: u32 = 1_000;
const MAX_ROWS: usize = 5_000;
const MAX_COLUMNS: usize = 128;
const MAX_CELL_BYTES: usize = 4_096;
const MAX_TEXT_BYTES: usize = 2 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ReviewFormat {
    Csv,
    Xlsx,
}

impl ReviewFormat {
    fn extension(self) -> &'static str {
        match self {
            Self::Csv => "csv",
            Self::Xlsx => "xlsx",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::Csv => "CSV",
            Self::Xlsx => "XLSX",
        }
    }

    fn policy_purpose(self) -> &'static str {
        match self {
            Self::Csv => "table CSV",
            Self::Xlsx => "table XLSX",
        }
    }

    fn check_extension(self, destination: &Path) -> AppResult<()> {
        if destination
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case(self.extension()))
        {
            Ok(())
        } else {
            Err(AppError::InvalidInput(format!(
                "Choose a new .{} file for the table review.",
                self.extension()
            )))
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct TableReviewOptions<'a> {
    pub ocr_language: Option<&'a str>,
    pub recognize_mixed_pages: Option<bool>,
    pub include_hidden_text: bool,
}

impl TableReviewOptions<'_> {
    fn validate(self) -> AppResult<()> {
        match self.ocr_language {
            Some(language) => validate_docx_ocr_language(language),
            None if self.recognize_mixed_pages.is_none() => Ok(()),
            None => Err(AppError::InvalidInput(
                "Mixed-page table recognition requires an OCR language.".into(),
            )),
        }
    }

    fn check_policy(self, state: &AppState, handle: &DocumentHandle) -> AppResult<()> {
        if self.ocr_language.is_some() {
            enforce_ocr_allowed(&state.app_data_dir)?;
        }
        enforce_resolved_path_allowed(
            &state.app_data_dir,
            Path::new(&handle.path),
            "table review source",
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TableReviewPreview {
    pub source_revision: String,
    pub page_count: u32,
    pub rows: Vec<TableReviewRow>,
    pub pages_without_tables: Vec<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TableReviewRow {
    pub page: u32,
    pub table: u32,
    pub row: u32,
    pub cells: Vec<String>,
    pub uncertain: Vec<bool>,
}

/// Preview detectable tables in the current revision of an open PDF.
pub fn preview_pdf_tables(
    state: State<'_, AppState>,
    doc_id: String,
    options: TableReviewOptions<'_>,
    job: &SearchablePdfJob<'_>,
) -> AppResult<TableReviewPreview> {
    run_review(job, || {
        options.validate()?;
        let handle = get_open_document(&state, &doc_id)?;
        let (preview, source_file) = extract(&state, &handle, options, job)?;
        let _file_operation = lock_document_file_operation_cancelable(|| job.check())?;
        with_verified_revision(&state, &handle, &source_file, options, job, || {
            job.begin_publication()?;
            Ok(preview)
        })
    })
}

/// Save a new CSV using freshly extracted cells matching the exact preview.
pub fn save_reviewed_tables(
    state: State<'_, AppState>,
    doc_id: String,
    output_path: String,
    expected: &TableReviewPreview,
    options: TableReviewOptions<'_>,
    job: &SearchablePdfJob<'_>,
) -> AppResult<()> {
    save_reviewed_tables_as(
        state,
        doc_id,
        output_path,
        expected,
        options,
        job,
        ReviewFormat::Csv,
    )
}

/// Save a new workbook using freshly extracted cells matching the exact preview.
pub fn save_reviewed_workbook(
    state: State<'_, AppState>,
    doc_id: String,
    output_path: String,
    expected: &TableReviewPreview,
    options: TableReviewOptions<'_>,
    job: &SearchablePdfJob<'_>,
) -> AppResult<()> {
    save_reviewed_tables_as(
        state,
        doc_id,
        output_path,
        expected,
        options,
        job,
        ReviewFormat::Xlsx,
    )
}

pub(super) fn save_reviewed_tables_as(
    state: State<'_, AppState>,
    doc_id: String,
    output_path: String,
    expected: &TableReviewPreview,
    options: TableReviewOptions<'_>,
    job: &SearchablePdfJob<'_>,
    format: ReviewFormat,
) -> AppResult<()> {
    run_review(job, || {
        options.validate()?;
        validate_expected(expected)?;
        let handle = get_open_document(&state, &doc_id)?;
        if expected.source_revision != source_revision(handle.id, handle.content_id) {
            return Err(stale_preview());
        }
        let source = Path::new(&handle.path);
        let requested = PathBuf::from(output_path);
        format.check_extension(&requested)?;
        let guard = guard_destination(&state, &requested, source, job, format)?;
        let destination = guard.output(0).to_owned();
        drop(guard);

        let (fresh, source_file) = extract(&state, &handle, options, job)?;
        if fresh != *expected {
            return Err(stale_preview());
        }
        let parent = destination.parent().ok_or_else(|| {
            AppError::InvalidInput("Choose a destination for the reviewed tables.".into())
        })?;
        let staging = ExportStaging::new(parent, "table-review")?;
        let staged = staging.0.join(format!("tables.{}", format.extension()));
        let staged_file = create_staged_file(&staged)?;
        match format {
            ReviewFormat::Csv => write_csv_file(staged_file, &fresh.rows, job)?,
            ReviewFormat::Xlsx => workbook::write_workbook(staged_file, &fresh.rows, job)?,
        }

        let guard = guard_destination(&state, &requested, source, job, format)?;
        if guard.output(0) != destination {
            return Err(AppError::FileSystem(format!(
                "The {} destination changed during table review.",
                format.label()
            )));
        }
        with_verified_revision(&state, &handle, &source_file, options, job, || {
            enforce_resolved_path_allowed(
                &state.app_data_dir,
                &destination,
                format.policy_purpose(),
            )?;
            job.begin_publication()?;
            publish_no_clobber(&staged, &destination)?;
            Ok(())
        })
    })
}

fn run_review<T>(
    job: &SearchablePdfJob<'_>,
    operation: impl FnOnce() -> AppResult<T>,
) -> AppResult<T> {
    let result = (|| {
        let _review = lock_file_operation_cancelable(&REVIEW_LOCK, || job.check())?;
        operation()
    })();
    if job.finish() {
        return Err(AppError::InvalidInput("Table review canceled.".into()));
    }
    result
}

fn extract(
    state: &AppState,
    handle: &DocumentHandle,
    options: TableReviewOptions<'_>,
    job: &SearchablePdfJob<'_>,
) -> AppResult<(TableReviewPreview, SourcePin)> {
    options.check_policy(state, handle)?;
    let (page_count, encrypted) =
        handle.with_document(|doc| Ok((doc.pages().len() as u32, metadata::is_protected(doc))))?;
    if encrypted {
        return Err(encrypted_source());
    }
    if !(1..=MAX_PAGES).contains(&page_count) {
        return Err(AppError::InvalidInput(format!(
            "Table review supports PDFs with 1 to {MAX_PAGES} pages."
        )));
    }

    let mut bytes = Vec::new();
    let source_file =
        visit_verified_source(Path::new(&handle.path), handle.content_id, job, |chunk| {
            bytes.extend_from_slice(chunk);
        })?;
    let source = Document::load_mem(&bytes).map_err(|_| {
        AppError::PdfEngine("Could not read the PDF structure for table review.".into())
    })?;
    drop(bytes);
    job.check()?;
    if has_pdf_encryption(&source) || source.trailer.has(b"Encrypt") {
        return Err(encrypted_source());
    }
    let ids = source
        .page_iter()
        .take(page_count as usize + 1)
        .collect::<Vec<_>>();
    if ids.len() != page_count as usize
        || ids.iter().copied().collect::<HashSet<_>>().len() != ids.len()
    {
        return Err(AppError::PdfEngine(
            "Could not match the visible pages to the source PDF.".into(),
        ));
    }
    reject_pending_redactions(state, handle, Some(&source))?;
    job.progress(0, page_count)?;
    let engine = options
        .ocr_language
        .map(|language| prepare_docx_ocr(state, language, job))
        .transpose()?;
    let ocr = engine.as_ref().map(|engine| (engine, job));

    let mut preview = TableReviewPreview {
        source_revision: source_revision(handle.id, handle.content_id),
        page_count,
        rows: Vec::new(),
        pages_without_tables: Vec::new(),
    };
    let mut budget = ReviewBudget::default();
    for (index, id) in ids.into_iter().enumerate() {
        let index = index as u32;
        job.check()?;
        let page = extract_preview_tables(
            handle,
            index,
            &source,
            id,
            options.include_hidden_text,
            ocr,
            options.recognize_mixed_pages.unwrap_or_default(),
        )?;
        let page_number = index + 1;
        if page.tables.is_empty() {
            preview.pages_without_tables.push(page_number);
        }
        for (table_index, table) in page.tables.into_iter().enumerate() {
            if table.cells.is_empty() || table.cells.len() != table.uncertain.len() {
                return Err(invalid_rows());
            }
            for (row_index, (cells, uncertain)) in
                table.cells.into_iter().zip(table.uncertain).enumerate()
            {
                budget.record(&cells, &uncertain)?;
                preview.rows.push(TableReviewRow {
                    page: page_number,
                    table: table_index as u32 + 1,
                    row: row_index as u32 + 1,
                    cells,
                    uncertain,
                });
            }
        }
        job.progress(page_number, page_count)?;
    }
    Ok((preview, source_file))
}

fn source_revision(session: Uuid, content: Uuid) -> String {
    let mut digest = Sha256::new();
    digest.update(session.as_bytes());
    digest.update(content.as_bytes());
    content_uuid(&digest.finalize()).to_string()
}

#[derive(Default)]
struct ReviewBudget {
    rows: usize,
    bytes: usize,
}

impl ReviewBudget {
    fn record(&mut self, cells: &[String], uncertain: &[bool]) -> AppResult<()> {
        if cells.len() != uncertain.len() || cells.len() < 2 {
            return Err(invalid_rows());
        }
        if self.rows == MAX_ROWS || cells.len() > MAX_COLUMNS {
            return Err(review_limit());
        }
        for cell in cells {
            if cell.len() > MAX_CELL_BYTES || cell.len() > MAX_TEXT_BYTES - self.bytes {
                return Err(review_limit());
            }
            self.bytes += cell.len();
        }
        self.rows += 1;
        Ok(())
    }
}

fn validate_expected(preview: &TableReviewPreview) -> AppResult<()> {
    if preview.rows.is_empty() {
        return Err(AppError::InvalidInput(
            "There are no reviewed tables to save.".into(),
        ));
    }
    if !(1..=MAX_PAGES).contains(&preview.page_count)
        || preview.pages_without_tables.len() > preview.page_count as usize
        || preview.rows.len() > MAX_ROWS
    {
        return Err(review_limit());
    }
    let mut budget = ReviewBudget::default();
    for row in &preview.rows {
        budget.record(&row.cells, &row.uncertain)?;
    }
    Ok(())
}

#[derive(PartialEq, Eq)]
struct SourcePin {
    identity: FileIdentity,
    size: u64,
    modified: SystemTime,
}

impl SourcePin {
    fn matches_metadata(&self, metadata: &Metadata) -> bool {
        metadata.is_file()
            && metadata.len() == self.size
            && metadata.modified().is_ok_and(|time| time == self.modified)
    }
}

fn visit_verified_source(
    path: &Path,
    expected_content: Uuid,
    job: &SearchablePdfJob<'_>,
    mut visit: impl FnMut(&[u8]),
) -> AppResult<SourcePin> {
    job.check()?;
    if !path
        .symlink_metadata()
        .is_ok_and(|metadata| metadata.is_file())
    {
        return Err(source_changed());
    }
    let mut file = File::open(path).map_err(|_| source_changed())?;
    let metadata = file.metadata().map_err(|_| source_changed())?;
    if !metadata.is_file() {
        return Err(source_changed());
    }
    if metadata.len() > MAX_SOURCE_BYTES {
        return Err(source_limit());
    }

    let pin = SourcePin {
        identity: FileIdentity::from_file(file.try_clone().map_err(|_| source_changed())?)
            .map_err(|_| source_changed())?,
        size: metadata.len(),
        modified: metadata.modified().map_err(|_| source_changed())?,
    };
    let mut digest = Sha256::new();
    let mut remaining = MAX_SOURCE_BYTES;
    let mut buffer = [0; 64 * 1024];
    loop {
        job.check()?;
        let count = file.read(&mut buffer).map_err(|_| source_changed())?;
        if count == 0 {
            break;
        }
        remaining = remaining
            .checked_sub(count as u64)
            .ok_or_else(source_limit)?;
        let chunk = &buffer[..count];
        digest.update(chunk);
        visit(chunk);
    }
    if content_uuid(&digest.finalize()) != expected_content
        || !file
            .metadata()
            .is_ok_and(|metadata| pin.matches_metadata(&metadata))
    {
        return Err(source_changed());
    }
    require_pinned_source(path, &pin)?;
    job.check()?;
    Ok(pin)
}

fn require_pinned_source(path: &Path, pin: &SourcePin) -> AppResult<()> {
    if path
        .symlink_metadata()
        .is_ok_and(|metadata| pin.matches_metadata(&metadata))
        && FileIdentity::from_path(path).is_ok_and(|current| current == pin.identity)
    {
        Ok(())
    } else {
        Err(source_changed())
    }
}

/// The caller holds the file-operation lock. Hold the redaction and tab
/// locks in the same order as Save while making the result visible.
fn with_verified_revision<T>(
    state: &AppState,
    handle: &Arc<DocumentHandle>,
    source_file: &SourcePin,
    options: TableReviewOptions<'_>,
    job: &SearchablePdfJob<'_>,
    complete: impl FnOnce() -> AppResult<T>,
) -> AppResult<T> {
    let path = Path::new(&handle.path);
    let current_file = visit_verified_source(path, handle.content_id, job, |_| {})?;
    if &current_file != source_file {
        return Err(source_changed());
    }
    options.check_policy(state, handle)?;
    let _annotations = guard_against_pending_redactions(&state.db, handle.content_id)?;
    let sessions = state.open_documents.lock().map_err(|_| {
        AppError::PdfEngine("Could not verify the open PDF for table review.".into())
    })?;
    if !sessions
        .get(&handle.id)
        .is_some_and(|current| Arc::ptr_eq(current, handle))
    {
        return Err(source_changed());
    }
    require_pinned_source(path, source_file)?;
    complete()
}

fn guard_destination(
    state: &AppState,
    requested: &Path,
    source: &Path,
    job: &SearchablePdfJob<'_>,
    format: ReviewFormat,
) -> AppResult<OutputGuard> {
    let lock = lock_document_file_operation_cancelable(|| job.check())?;
    let guard = guard_outputs_with_lock(
        Some(state),
        &[requested.to_path_buf()],
        &[source.to_path_buf()],
        lock,
    )?;
    let destination = guard.output(0);
    match destination.symlink_metadata() {
        Ok(_) => {
            return Err(AppError::InvalidInput(format!(
                "The {} destination already exists. Choose a new file.",
                format.label()
            )));
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    enforce_resolved_path_allowed(&state.app_data_dir, destination, format.policy_purpose())?;
    Ok(guard)
}

fn create_staged_file(path: &Path) -> AppResult<File> {
    let mut options = OpenOptions::new();
    options.create_new(true).write(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    Ok(options.open(path)?)
}

fn write_csv_file(
    file: File,
    rows: &[TableReviewRow],
    job: &SearchablePdfJob<'_>,
) -> AppResult<()> {
    let mut writer = BufWriter::new(file);
    write_csv(&mut writer, rows, || job.check())?;
    writer.flush()?;
    writer.get_ref().sync_all()?;
    Ok(())
}

fn write_csv(
    writer: &mut impl Write,
    rows: &[TableReviewRow],
    check: impl Fn() -> AppResult<()>,
) -> AppResult<()> {
    let columns = rows.iter().map(|row| row.cells.len()).max().unwrap_or(0);
    write!(writer, "page,table,row")?;
    for column in 1..=columns {
        write!(writer, ",column_{column}")?;
    }
    writeln!(writer)?;
    for row in rows {
        check()?;
        write!(writer, "{},{},{}", row.page, row.table, row.row)?;
        for column in 0..columns {
            writer.write_all(b",")?;
            if let Some(cell) = row.cells.get(column) {
                writer.write_all(csv_field(cell).as_bytes())?;
            }
        }
        writeln!(writer)?;
    }
    Ok(())
}

fn stale_preview() -> AppError {
    AppError::InvalidInput(
        "The saved preview would differ from the current tables. Review the tables again before saving.".into(),
    )
}

fn source_changed() -> AppError {
    AppError::FileSystem(
        "The source PDF changed or was closed. Reopen it before reviewing tables.".into(),
    )
}

fn encrypted_source() -> AppError {
    AppError::InvalidInput("Table review requires an unencrypted PDF.".into())
}

fn source_limit() -> AppError {
    AppError::InvalidInput("Table review supports PDFs up to 256 MiB.".into())
}

fn review_limit() -> AppError {
    AppError::InvalidInput(
        "The table preview exceeds its limits of 5,000 rows, 128 columns, 4,096 bytes per cell, or 2 MiB of text. Split the PDF and try again.".into(),
    )
}

fn invalid_rows() -> AppError {
    AppError::InvalidInput("The table review contains invalid rows.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn requires_a_filename_extension_matching_the_review_format() {
        for (format, correct, wrong) in [
            (ReviewFormat::Csv, "tables.CSV", "tables.xlsx"),
            (ReviewFormat::Xlsx, "tables.XLSX", "tables.csv"),
        ] {
            assert!(format.check_extension(Path::new(correct)).is_ok());
            assert!(format.check_extension(Path::new(wrong)).is_err());
            assert!(format.check_extension(Path::new("tables")).is_err());
        }
    }

    #[test]
    fn reviewed_csv_keeps_source_text_and_uses_existing_csv_quoting() {
        let rows = vec![
            TableReviewRow {
                page: 1,
                table: 1,
                row: 1,
                cells: vec!["0017".into(), "8,25".into(), "A \"quoted\" value".into()],
                uncertain: vec![false, true, false],
            },
            TableReviewRow {
                page: 3,
                table: 1,
                row: 1,
                cells: vec!["First\nnext".into(), "=2+3".into()],
                uncertain: vec![false, false],
            },
        ];
        let mut bytes = Vec::new();
        write_csv(&mut bytes, &rows, || Ok(())).unwrap();
        assert_eq!(
            bytes,
            b"page,table,row,column_1,column_2,column_3\n\
              1,1,1,0017,\"8,25\",\"A \"\"quoted\"\" value\"\n\
              3,1,1,\"First\nnext\",=2+3,\n"
        );
    }

    #[test]
    fn review_budget_counts_utf8_bytes_and_enforces_row_and_column_limits() {
        let mut budget = ReviewBudget::default();
        let longest = "å".repeat(MAX_CELL_BYTES / 2);
        let row = [longest, String::new()];
        assert!(budget.record(&row, &[false, false]).is_ok());
        assert!(budget.record(&row, &[false]).is_err());
        assert!(budget
            .record(&[format!("{}å", row[0]), String::new()], &[false, false])
            .is_err());

        let cells = vec![String::new(); MAX_COLUMNS + 1];
        assert!(budget.record(&cells, &vec![false; cells.len()]).is_err());
        budget.bytes = MAX_TEXT_BYTES - 1;
        assert!(budget
            .record(&["å".into(), String::new()], &[false, false])
            .is_err());
        budget.bytes = 0;
        budget.rows = MAX_ROWS;
        assert!(budget
            .record(&[String::new(), String::new()], &[false, false])
            .is_err());
    }

    #[test]
    fn refuses_a_path_replaced_with_identical_bytes_while_hashing() {
        let directory = ExportStaging::new(&std::env::temp_dir(), "table-source-test").unwrap();
        let path = directory.0.join("source.pdf");
        let removed = directory.0.join("removed.pdf");
        let text = b"Synthetic source revision";
        std::fs::write(&path, text).unwrap();
        let content = content_uuid(&Sha256::digest(text));
        let id = Uuid::new_v4().to_string();
        let job = SearchablePdfJob::new(&id, |_, _| {}).unwrap();
        let identity = visit_verified_source(&path, content, &job, |_| {}).unwrap();
        assert!(require_pinned_source(&path, &identity).is_ok());

        let changed = visit_verified_source(&path, content, &job, |_| {
            std::fs::rename(&path, &removed).unwrap();
            std::fs::write(&path, text).unwrap();
        });
        assert!(changed.is_err());
        assert!(require_pinned_source(&path, &identity).is_err());
    }

    #[test]
    fn refuses_source_changes_after_the_affected_bytes_were_read() {
        let directory =
            ExportStaging::new(&std::env::temp_dir(), "table-source-stamp-test").unwrap();
        let path = directory.0.join("source.pdf");
        let text = b"Synthetic source revision";
        std::fs::write(&path, text).unwrap();
        let content = content_uuid(&Sha256::digest(text));
        let id = Uuid::new_v4().to_string();
        let job = SearchablePdfJob::new(&id, |_, _| {}).unwrap();
        let file = OpenOptions::new().write(true).open(&path).unwrap();
        let pin = visit_verified_source(&path, content, &job, |_| {}).unwrap();

        // The entire source is already in the digest when the file shrinks.
        assert!(visit_verified_source(&path, content, &job, |_| file.set_len(0).unwrap()).is_err());
        assert!(require_pinned_source(&path, &pin).is_err());

        std::fs::write(&path, text).unwrap();
        let before = visit_verified_source(&path, content, &job, |_| {}).unwrap();
        file.set_times(std::fs::FileTimes::new().set_modified(SystemTime::UNIX_EPOCH))
            .unwrap();
        assert!(require_pinned_source(&path, &before).is_err());
    }

    #[test]
    fn source_revision_changes_with_either_session_or_content() {
        let session = Uuid::new_v4();
        let content = Uuid::new_v4();
        let revision = source_revision(session, content);
        assert!(Uuid::parse_str(&revision).is_ok());
        assert_eq!(revision, source_revision(session, content));
        assert_ne!(revision, source_revision(Uuid::new_v4(), content));
        assert_ne!(revision, source_revision(session, Uuid::new_v4()));
    }

    #[test]
    fn validates_optional_ocr_and_refuses_to_save_an_empty_preview() {
        assert!(TableReviewOptions::default().validate().is_ok());
        for mixed in [Some(false), Some(true)] {
            let options = TableReviewOptions {
                recognize_mixed_pages: mixed,
                ..TableReviewOptions::default()
            };
            assert!(options.validate().is_err());
            assert!(TableReviewOptions {
                ocr_language: Some("swe+eng"),
                ..options
            }
            .validate()
            .is_ok());
        }
        let preview = TableReviewPreview {
            source_revision: source_revision(Uuid::new_v4(), Uuid::new_v4()),
            page_count: 2,
            rows: Vec::new(),
            pages_without_tables: vec![1, 2],
        };
        assert!(validate_expected(&preview).is_err());
    }
}
