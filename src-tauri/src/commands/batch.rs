//! Local batch execution for GUI queue jobs and the headless CLI.
//!
//! Batch jobs deliberately call the same helpers that power the existing menus.
//! Each operation writes a separate output file or directory and never mutates a
//! source PDF in place.

use std::collections::{HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::time::Instant;

use chrono::Utc;
use serde::{Deserialize, Deserializer, Serialize};

use crate::commands::edit::{self, PageRange};
use crate::commands::export::{
    self, ImageBatchExportResult, PdfOptimizationResult, TableCsvExportResult,
};
use crate::commands::ocr::{self, OcrTextExportResult};
use crate::commands::output_safety::{
    check_open_outputs, check_outputs, resolve_output, same_file,
};
use crate::commands::path_validation::validate_pdf_source_path;
use crate::commands::policy::{enforce_ocr_allowed, enforce_resolved_path_allowed};
use crate::commands::protect::{self, ApplyRedactionsResult, RedactionMark};
use crate::pdf_engine::{DocumentHandle, PdfEngine};
use crate::utils::error::{AppError, AppResult};
use crate::AppState;

const MAX_BATCH_JOBS: usize = 100;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchPlan {
    pub jobs: Vec<BatchJob>,
    pub name: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchJob {
    pub id: String,
    pub label: Option<String>,
    pub operation: BatchOperation,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum BatchOperation {
    #[serde(rename_all = "camelCase")]
    Merge {
        paths: Vec<String>,
        output_path: String,
    },
    #[serde(rename_all = "camelCase")]
    Split {
        path: String,
        ranges: Vec<PageRange>,
        output_dir: String,
    },
    #[serde(rename_all = "camelCase")]
    Optimize {
        input_path: String,
        output_path: String,
    },
    #[serde(rename_all = "camelCase")]
    ExportImages {
        input_path: String,
        page_indices: Option<Vec<u32>>,
        format: String,
        dpi: f32,
        output_dir: String,
        file_prefix: Option<String>,
    },
    #[serde(rename_all = "camelCase")]
    ExportText {
        input_path: String,
        format: Option<String>,
        output_path: String,
        #[serde(
            default,
            deserialize_with = "deserialize_hidden_text_flag",
            skip_serializing_if = "Option::is_none"
        )]
        include_hidden_text: Option<bool>,
    },
    #[serde(rename_all = "camelCase")]
    ExportTables {
        input_path: String,
        page_indices: Option<Vec<u32>>,
        output_path: String,
        #[serde(
            default,
            deserialize_with = "deserialize_hidden_text_flag",
            skip_serializing_if = "Option::is_none"
        )]
        include_hidden_text: Option<bool>,
    },
    #[serde(rename_all = "camelCase")]
    OcrText {
        input_path: String,
        page_indices: Option<Vec<u32>>,
        language: Option<String>,
        page_segmentation_mode: Option<u8>,
        dpi: Option<f32>,
        output_path: String,
    },
    #[serde(rename_all = "camelCase")]
    Redact {
        input_path: String,
        marks: Vec<RedactionMark>,
        output_path: String,
    },
}

fn deserialize_hidden_text_flag<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<bool>, D::Error> {
    // The field's default handles omission. A supplied value must be a boolean.
    bool::deserialize(deserializer).map(Some)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchRunOptions {
    pub stop_on_error: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum BatchJobStatus {
    Pending,
    Running,
    Succeeded,
    Failed,
    Skipped,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchJobResult {
    pub id: String,
    pub label: Option<String>,
    pub kind: String,
    pub status: BatchJobStatus,
    pub output_paths: Vec<String>,
    pub message: String,
    pub warnings: Vec<String>,
    pub started_at: Option<String>,
    pub completed_at: Option<String>,
    pub duration_ms: u128,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchRunResult {
    pub name: Option<String>,
    pub total: u32,
    pub succeeded: u32,
    pub failed: u32,
    pub skipped: u32,
    pub output_paths: Vec<String>,
    pub jobs: Vec<BatchJobResult>,
}

#[derive(Debug)]
struct BatchOperationOutcome {
    output_paths: Vec<String>,
    message: String,
    warnings: Vec<String>,
}

struct BatchOutputGuard {
    original_inputs: Vec<PathBuf>,
    published_paths: HashSet<PathBuf>,
    published_identities: HashMap<u64, Vec<PathBuf>>,
}

impl BatchOutputGuard {
    fn new(original_inputs: Vec<PathBuf>) -> Self {
        Self {
            original_inputs,
            published_paths: HashSet::new(),
            published_identities: HashMap::new(),
        }
    }

    fn check(&self, outputs: &[PathBuf]) -> AppResult<()> {
        if outputs.is_empty() {
            return Ok(());
        }
        check_outputs(outputs, &self.original_inputs)?;
        for output in outputs {
            if self.was_published(output)? {
                return Err(AppError::InvalidInput(format!(
                    "Output '{}' was already produced by this batch plan; choose a different path",
                    output.display()
                )));
            }
        }
        Ok(())
    }

    fn was_published(&self, output: &Path) -> AppResult<bool> {
        if self.published_paths.contains(output) {
            return Ok(true);
        }
        if !self.published_identities.is_empty() && output.try_exists()? {
            if let Some(candidates) = self.published_identities.get(&file_identity_hash(output)?) {
                for candidate in candidates {
                    if same_file(candidate, output)? {
                        return Ok(true);
                    }
                }
            }
        }
        Ok(false)
    }

    fn record(&mut self, path: PathBuf) {
        // Index aliases without holding an open file handle for every image or split part.
        if let Ok(identity) = file_identity_hash(&path) {
            self.published_identities
                .entry(identity)
                .or_default()
                .push(path.clone());
        }
        self.published_paths.insert(path);
    }
}

enum BatchOutputScope<'a> {
    Plan(&'a mut BatchOutputGuard),
    Job(&'a [PathBuf]),
}

impl BatchOutputScope<'_> {
    fn check(&self, outputs: &[PathBuf]) -> AppResult<()> {
        match self {
            Self::Plan(guard) => guard.check(outputs),
            Self::Job(protected_paths) => {
                for output in outputs {
                    // A missing destination may be an input generated by this job
                    // for a later job. Only existing files can be overwritten.
                    if protected_paths.is_empty() || !output.try_exists()? {
                        continue;
                    }
                    let output_identity = same_file::Handle::from_path(output)?;
                    for path in *protected_paths {
                        // Compare one candidate at a time so long queues do not
                        // hold file handles for every split part and image.
                        if path.try_exists()?
                            && same_file::Handle::from_path(path)? == output_identity
                        {
                            return Err(AppError::InvalidInput(format!(
                                "Output '{}' conflicts with an existing queue input or output; choose a different path",
                                output.display()
                            )));
                        }
                    }
                }
                Ok(())
            }
        }
    }
}

fn file_identity_hash(path: &Path) -> std::io::Result<u64> {
    let mut hasher = DefaultHasher::new();
    same_file::Handle::from_path(path)?.hash(&mut hasher);
    Ok(hasher.finish())
}

impl Default for BatchRunOptions {
    fn default() -> Self {
        Self {
            stop_on_error: true,
        }
    }
}

pub fn run_batch_job(
    state: tauri::State<'_, AppState>,
    job: BatchJob,
) -> AppResult<BatchJobResult> {
    ipc::run_batch_job(state, job, None)
}

pub mod ipc {
    use super::*;

    #[tauri::command(async)]
    pub fn run_batch_job(
        state: tauri::State<'_, AppState>,
        job: BatchJob,
        protected_paths: Option<Vec<PathBuf>>,
    ) -> AppResult<BatchJobResult> {
        let _guard = crate::commands::output_safety::guard_outputs(Some(&state), &[], &[])?;
        let engine = &state.engine;
        Ok(execute_batch_job_with_result(
            engine,
            &state.app_data_dir,
            &job,
            Some(&state),
            BatchOutputScope::Job(protected_paths.as_deref().unwrap_or(&[])),
        ))
    }
}

#[tauri::command]
pub fn run_batch_plan(
    state: tauri::State<'_, AppState>,
    plan: BatchPlan,
    options: Option<BatchRunOptions>,
) -> AppResult<BatchRunResult> {
    let _guard = crate::commands::output_safety::guard_outputs(Some(&state), &[], &[])?;
    let engine = &state.engine;
    Ok(execute_batch_plan_for_state(
        engine,
        &state.app_data_dir,
        plan,
        options.unwrap_or_default(),
        Some(&state),
        &[],
    ))
}

pub fn try_run_cli(args: impl IntoIterator<Item = String>) -> Option<i32> {
    let mut args = args.into_iter();
    let _program = args.next();
    let command = args.next()?;
    if command != "batch" {
        return None;
    }

    Some(run_batch_cli(args.collect()))
}

pub fn execute_batch_plan(
    engine: &PdfEngine,
    app_data_dir: &Path,
    plan: BatchPlan,
    options: BatchRunOptions,
) -> BatchRunResult {
    execute_batch_plan_for_state(engine, app_data_dir, plan, options, None, &[])
}

fn execute_batch_plan_for_state(
    engine: &PdfEngine,
    app_data_dir: &Path,
    plan: BatchPlan,
    options: BatchRunOptions,
    state: Option<&AppState>,
    additional_inputs: &[PathBuf],
) -> BatchRunResult {
    let mut results = Vec::new();
    let mut output_paths = Vec::new();
    let mut succeeded = 0_u32;
    let mut failed = 0_u32;
    let mut skipped = 0_u32;

    let shape_error = validate_batch_plan(&plan).err();
    let total = plan.jobs.len() as u32;
    if let Some(error) = shape_error {
        failed = plan.jobs.len().max(1) as u32;
        results.push(BatchJobResult {
            id: "plan".to_string(),
            label: plan.name.clone(),
            kind: "plan".to_string(),
            status: BatchJobStatus::Failed,
            output_paths: Vec::new(),
            message: error.to_string(),
            warnings: Vec::new(),
            started_at: Some(Utc::now().to_rfc3339()),
            completed_at: Some(Utc::now().to_rfc3339()),
            duration_ms: 0,
        });
        return BatchRunResult {
            name: plan.name,
            total,
            succeeded,
            failed,
            skipped,
            output_paths,
            jobs: results,
        };
    }

    // Paths already present when the plan begins are external inputs, even if
    // another job consumes them later. Outputs created by earlier jobs remain
    // available as dependencies, but cannot overwrite an original input.
    let original_inputs = plan
        .jobs
        .iter()
        .flat_map(|job| batch_inputs(&job.operation))
        .filter(|path| path.exists())
        .chain(additional_inputs.iter().cloned())
        .collect::<Vec<_>>();
    let mut output_guard = BatchOutputGuard::new(original_inputs);
    let mut should_skip = false;
    for job in &plan.jobs {
        if should_skip {
            skipped += 1;
            results.push(skipped_job_result(job));
            continue;
        }

        let result = execute_batch_job_with_result(
            engine,
            app_data_dir,
            job,
            state,
            BatchOutputScope::Plan(&mut output_guard),
        );
        if result.status == BatchJobStatus::Succeeded {
            succeeded += 1;
            output_paths.extend(result.output_paths.clone());
        } else {
            failed += 1;
            if options.stop_on_error {
                should_skip = true;
            }
        }
        results.push(result);
    }

    BatchRunResult {
        name: plan.name,
        total,
        succeeded,
        failed,
        skipped,
        output_paths,
        jobs: results,
    }
}

fn execute_batch_job_with_result(
    engine: &PdfEngine,
    app_data_dir: &Path,
    job: &BatchJob,
    state: Option<&AppState>,
    output_scope: BatchOutputScope<'_>,
) -> BatchJobResult {
    let started_at = Utc::now();
    let started = Instant::now();
    let kind = job.operation.kind_name().to_string();

    match execute_batch_operation(engine, app_data_dir, &job.operation, state, output_scope) {
        Ok(outcome) => BatchJobResult {
            id: job.id.clone(),
            label: job.label.clone(),
            kind,
            status: BatchJobStatus::Succeeded,
            output_paths: outcome.output_paths,
            message: outcome.message,
            warnings: outcome.warnings,
            started_at: Some(started_at.to_rfc3339()),
            completed_at: Some(Utc::now().to_rfc3339()),
            duration_ms: started.elapsed().as_millis(),
        },
        Err(error) => BatchJobResult {
            id: job.id.clone(),
            label: job.label.clone(),
            kind,
            status: BatchJobStatus::Failed,
            output_paths: Vec::new(),
            message: error.to_string(),
            warnings: Vec::new(),
            started_at: Some(started_at.to_rfc3339()),
            completed_at: Some(Utc::now().to_rfc3339()),
            duration_ms: started.elapsed().as_millis(),
        },
    }
}

fn execute_batch_operation(
    engine: &PdfEngine,
    app_data_dir: &Path,
    operation: &BatchOperation,
    state: Option<&AppState>,
    output_scope: BatchOutputScope<'_>,
) -> AppResult<BatchOperationOutcome> {
    let (outputs, inputs): (Vec<PathBuf>, Vec<PathBuf>) = match operation {
        BatchOperation::Merge { paths, output_path } => (
            vec![output_path.into()],
            paths.iter().map(PathBuf::from).collect(),
        ),
        BatchOperation::Optimize {
            input_path,
            output_path,
        }
        | BatchOperation::ExportText {
            input_path,
            output_path,
            ..
        }
        | BatchOperation::ExportTables {
            input_path,
            output_path,
            ..
        }
        | BatchOperation::OcrText {
            input_path,
            output_path,
            ..
        }
        | BatchOperation::Redact {
            input_path,
            output_path,
            ..
        } => (vec![output_path.into()], vec![input_path.into()]),
        BatchOperation::ExportImages { input_path, .. } => (vec![], vec![input_path.into()]),
        BatchOperation::Split { .. } => (vec![], vec![]),
    };
    let outputs = outputs
        .iter()
        .map(|path| resolve_output(path))
        .collect::<AppResult<Vec<_>>>()?;
    check_outputs(&outputs, &inputs)?;
    output_scope.check(&outputs)?;
    if let Some(state) = state {
        check_open_outputs(state, &outputs)?;
    }
    let outcome = match operation {
        BatchOperation::Merge { paths, output_path } => {
            edit::merge_pdfs_to_path(paths, &outputs[0])?;
            single_output(output_path.clone(), "Merged PDFs")
        }
        BatchOperation::Split {
            path,
            ranges,
            output_dir,
        } => {
            let output_paths = edit::split_pdf_to_dir(state, path, ranges, output_dir)?;
            BatchOperationOutcome {
                message: format!("Split PDF into {} file(s)", output_paths.len()),
                output_paths,
                warnings: Vec::new(),
            }
        }
        BatchOperation::Optimize {
            input_path,
            output_path,
        } => {
            let mut result = export::optimize_pdf_lossless_file(
                input_path,
                outputs[0].to_str().ok_or_else(|| {
                    AppError::InvalidInput(
                        "Resolved output path is not representable as text".into(),
                    )
                })?,
            )?;
            result.output_path = output_path.clone();
            outcome_from_optimization(result)
        }
        BatchOperation::ExportImages {
            input_path,
            page_indices,
            format,
            dpi,
            output_dir,
            file_prefix,
        } => {
            let handle = open_batch_document(engine, input_path)?;
            let result = export::export_pages_as_image_batch_for_handle(
                engine,
                &handle,
                page_indices.as_deref(),
                format,
                *dpi,
                output_dir,
                file_prefix.as_deref(),
                state,
            )?;
            outcome_from_image_batch(result)
        }
        BatchOperation::ExportText {
            input_path,
            format,
            output_path,
            include_hidden_text,
        } => {
            let handle = open_batch_document(engine, input_path)?;
            let pinned = outputs[0].to_str().ok_or_else(|| {
                AppError::InvalidInput("Resolved output path is not representable as text".into())
            })?;
            export::export_text_as_format_for_handle(
                state,
                &handle,
                format.as_deref().unwrap_or("txt"),
                pinned,
                include_hidden_text.unwrap_or_default(),
            )?;
            single_output(output_path.clone(), "Exported selectable text")
        }
        BatchOperation::ExportTables {
            input_path,
            page_indices,
            output_path,
            include_hidden_text,
        } => {
            let handle = open_batch_document(engine, input_path)?;
            let mut result = export::export_tables_to_csv_for_handle(
                state,
                &handle,
                page_indices.as_deref(),
                outputs[0].to_str().ok_or_else(|| {
                    AppError::InvalidInput(
                        "Resolved output path is not representable as text".into(),
                    )
                })?,
                include_hidden_text.unwrap_or_default(),
            )?;
            result.output_path = output_path.clone();
            outcome_from_table_csv(result)
        }
        BatchOperation::OcrText {
            input_path,
            page_indices,
            language,
            page_segmentation_mode,
            dpi,
            output_path,
        } => {
            enforce_ocr_allowed(app_data_dir)?;
            let input = validate_pdf_source_path(input_path)?;
            enforce_resolved_path_allowed(app_data_dir, &input, "OCR source")?;
            let handle = engine.open_document(input.to_string_lossy().as_ref(), None)?;
            let result = ocr::export_ocr_text_for_handle(
                state,
                engine,
                app_data_dir,
                &handle,
                ocr::OcrTextExportOptions {
                    page_indices: page_indices.as_deref(),
                    language: language.as_deref(),
                    page_segmentation_mode: *page_segmentation_mode,
                    dpi: *dpi,
                    output_path,
                    destination: &outputs[0],
                },
            )?;
            outcome_from_ocr_text(result)
        }
        BatchOperation::Redact {
            input_path,
            marks,
            output_path,
        } => {
            let handle = open_batch_document(engine, input_path)?;
            let result = protect::apply_redactions_for_handle(
                engine,
                &handle,
                marks,
                output_path,
                &outputs[0],
            )?;
            outcome_from_redactions(result)
        }
    };
    if let BatchOutputScope::Plan(guard) = output_scope {
        if outputs.is_empty() {
            for path in &outcome.output_paths {
                if let Ok(path) = resolve_output(Path::new(path)) {
                    guard.record(path);
                }
            }
        } else {
            for path in outputs {
                guard.record(path);
            }
        }
    }
    Ok(outcome)
}

fn batch_inputs(operation: &BatchOperation) -> Vec<PathBuf> {
    match operation {
        BatchOperation::Merge { paths, .. } => paths.iter().map(PathBuf::from).collect(),
        BatchOperation::Split { path, .. } => vec![path.into()],
        BatchOperation::Optimize { input_path, .. }
        | BatchOperation::ExportImages { input_path, .. }
        | BatchOperation::ExportText { input_path, .. }
        | BatchOperation::ExportTables { input_path, .. }
        | BatchOperation::OcrText { input_path, .. }
        | BatchOperation::Redact { input_path, .. } => vec![input_path.into()],
    }
}

fn open_batch_document(engine: &PdfEngine, input_path: &str) -> AppResult<DocumentHandle> {
    let validated_path = validate_pdf_source_path(input_path)?;
    engine.open_document(validated_path.to_string_lossy().as_ref(), None)
}

fn validate_batch_plan(plan: &BatchPlan) -> AppResult<()> {
    if plan.jobs.is_empty() {
        return Err(AppError::InvalidInput(
            "Batch plan requires at least one job".to_string(),
        ));
    }
    if plan.jobs.len() > MAX_BATCH_JOBS {
        return Err(AppError::InvalidInput(format!(
            "Batch plan cannot exceed {} jobs",
            MAX_BATCH_JOBS
        )));
    }
    for (index, job) in plan.jobs.iter().enumerate() {
        if job.id.trim().is_empty() {
            return Err(AppError::InvalidInput(format!(
                "Batch job {} requires a non-empty id",
                index + 1
            )));
        }
    }
    Ok(())
}

fn skipped_job_result(job: &BatchJob) -> BatchJobResult {
    BatchJobResult {
        id: job.id.clone(),
        label: job.label.clone(),
        kind: job.operation.kind_name().to_string(),
        status: BatchJobStatus::Skipped,
        output_paths: Vec::new(),
        message: "Skipped because a previous job failed and stopOnError is enabled.".to_string(),
        warnings: Vec::new(),
        started_at: None,
        completed_at: None,
        duration_ms: 0,
    }
}

fn single_output(output_path: String, message: &str) -> BatchOperationOutcome {
    BatchOperationOutcome {
        output_paths: vec![output_path],
        message: message.to_string(),
        warnings: Vec::new(),
    }
}

fn outcome_from_optimization(result: PdfOptimizationResult) -> BatchOperationOutcome {
    BatchOperationOutcome {
        output_paths: vec![result.output_path],
        message: format!(
            "Optimized PDF losslessly ({} byte delta)",
            result.bytes_saved
        ),
        warnings: result.warnings,
    }
}

fn outcome_from_image_batch(result: ImageBatchExportResult) -> BatchOperationOutcome {
    BatchOperationOutcome {
        output_paths: result.files,
        message: format!("Exported {} page image(s)", result.page_count),
        warnings: Vec::new(),
    }
}

fn outcome_from_table_csv(result: TableCsvExportResult) -> BatchOperationOutcome {
    const MAX_LISTED_PAGES: usize = 8;
    let mut message = format!(
        "Exported {} best-effort table row(s) from {} page(s)",
        result.row_count, result.page_count
    );
    let mut warnings = vec![result.heuristic];
    let gap_warning = match result.pages_without_tables.as_slice() {
        [] => None,
        [page] => Some(format!("No tables found on page {page}.")),
        pages => {
            let listed_pages = pages
                .iter()
                .take(MAX_LISTED_PAGES)
                .map(u32::to_string)
                .collect::<Vec<_>>()
                .join(", ");
            let remaining = pages.len().saturating_sub(MAX_LISTED_PAGES);
            let more = if remaining == 0 {
                String::new()
            } else {
                format!(" and {remaining} more")
            };
            Some(format!("No tables found on pages {listed_pages}{more}."))
        }
    };
    if let Some(warning) = gap_warning {
        // The batch queue and plain CLI both display the result message.
        message.push_str(". ");
        message.push_str(&warning);
        warnings.push(warning);
    }
    BatchOperationOutcome {
        output_paths: vec![result.output_path],
        message,
        warnings,
    }
}

fn outcome_from_ocr_text(result: OcrTextExportResult) -> BatchOperationOutcome {
    BatchOperationOutcome {
        output_paths: vec![result.output_path],
        message: format!("Exported OCR text from {} page(s)", result.page_count),
        warnings: Vec::new(),
    }
}

fn outcome_from_redactions(result: ApplyRedactionsResult) -> BatchOperationOutcome {
    BatchOperationOutcome {
        output_paths: vec![result.output_path],
        message: format!(
            "Applied {} redaction mark(s) across {} page(s)",
            result.redaction_count, result.redacted_page_count
        ),
        warnings: Vec::new(),
    }
}

fn run_batch_cli(args: Vec<String>) -> i32 {
    let mut plan_path: Option<PathBuf> = None;
    let mut json_output = false;
    let mut stop_on_error = true;
    let mut index = 0;

    while index < args.len() {
        match args[index].as_str() {
            "--plan" => {
                index += 1;
                let Some(path) = args.get(index) else {
                    eprintln!("Missing path after --plan");
                    print_batch_cli_usage();
                    return 2;
                };
                plan_path = Some(PathBuf::from(path));
            }
            "--json" => json_output = true,
            "--continue-on-error" => stop_on_error = false,
            "--help" | "-h" => {
                print_batch_cli_usage();
                return 0;
            }
            other => {
                eprintln!("Unknown batch option: {other}");
                print_batch_cli_usage();
                return 2;
            }
        }
        index += 1;
    }

    let Some(plan_path) = plan_path else {
        eprintln!("A batch plan JSON file is required.");
        print_batch_cli_usage();
        return 2;
    };

    match run_batch_cli_plan(&plan_path, json_output, stop_on_error) {
        Ok(result) => {
            if result.failed > 0 {
                1
            } else {
                0
            }
        }
        Err(error) => {
            eprintln!("{error}");
            1
        }
    }
}

fn run_batch_cli_plan(
    plan_path: &Path,
    json_output: bool,
    stop_on_error: bool,
) -> AppResult<BatchRunResult> {
    let plan_error = |error| {
        AppError::FileSystem(format!(
            "Failed to read batch plan '{}': {}",
            plan_path.display(),
            error
        ))
    };
    let resolved_plan = std::fs::canonicalize(plan_path).map_err(plan_error)?;
    let raw_plan = std::fs::read_to_string(&resolved_plan).map_err(plan_error)?;
    let plan: BatchPlan = serde_json::from_str(&raw_plan).map_err(|error| {
        AppError::InvalidInput(format!(
            "Failed to parse batch plan '{}': {}",
            plan_path.display(),
            error
        ))
    })?;
    let app_data_dir = if plan
        .jobs
        .iter()
        .any(|job| matches!(job.operation, BatchOperation::OcrText { .. }))
    {
        ocr::cli_batch_app_data_dir()?
    } else {
        std::env::temp_dir().join("900pdf-cli")
    };
    let engine = PdfEngine::new()?;
    let result = execute_batch_plan_for_state(
        &engine,
        &app_data_dir,
        plan,
        BatchRunOptions { stop_on_error },
        None,
        &[resolved_plan],
    );

    if json_output {
        println!(
            "{}",
            serde_json::to_string_pretty(&result).map_err(|error| {
                AppError::InvalidInput(format!("Failed to serialize batch result: {error}"))
            })?
        );
    } else {
        println!(
            "Batch complete: {} succeeded, {} failed, {} skipped.",
            result.succeeded, result.failed, result.skipped
        );
        for job in &result.jobs {
            println!("[{:?}] {}: {}", job.status, job.id, job.message);
        }
    }

    Ok(result)
}

fn print_batch_cli_usage() {
    eprintln!(
        "Usage: ninehundredpdf batch --plan /path/to/plan.json [--json] [--continue-on-error]"
    );
}

impl BatchOperation {
    fn kind_name(&self) -> &'static str {
        match self {
            BatchOperation::Merge { .. } => "merge",
            BatchOperation::Split { .. } => "split",
            BatchOperation::Optimize { .. } => "optimize",
            BatchOperation::ExportImages { .. } => "exportImages",
            BatchOperation::ExportText { .. } => "exportText",
            BatchOperation::ExportTables { .. } => "exportTables",
            BatchOperation::OcrText { .. } => "ocrText",
            BatchOperation::Redact { .. } => "redact",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn csv_result(pages_without_tables: Vec<u32>) -> TableCsvExportResult {
        TableCsvExportResult {
            output_path: "output.csv".into(),
            page_count: 2 + pages_without_tables.len() as u32,
            table_count: 2,
            row_count: 4,
            best_effort: true,
            heuristic: "Review the detected table rows.".into(),
            pages_without_tables,
        }
    }

    #[test]
    fn reports_table_gaps_in_the_summary_and_preserves_existing_warnings() {
        let complete = outcome_from_table_csv(csv_result(Vec::new()));
        assert_eq!(
            complete.message,
            "Exported 4 best-effort table row(s) from 2 page(s)"
        );
        assert_eq!(complete.warnings, ["Review the detected table rows."]);

        let single = outcome_from_table_csv(csv_result(vec![7]));
        assert!(single.message.ends_with("No tables found on page 7."));
        assert_eq!(
            single.warnings,
            [
                "Review the detected table rows.",
                "No tables found on page 7."
            ]
        );

        let multiple = outcome_from_table_csv(csv_result(vec![2, 8, 19]));
        assert!(multiple
            .message
            .ends_with("No tables found on pages 2, 8, 19."));
        assert_eq!(multiple.warnings[1], "No tables found on pages 2, 8, 19.");
    }

    #[test]
    fn bounds_long_table_gap_lists_and_reports_the_remaining_count() {
        let result = outcome_from_table_csv(csv_result((101..=127).collect()));
        let summary =
            "No tables found on pages 101, 102, 103, 104, 105, 106, 107, 108 and 19 more.";
        assert!(result.message.ends_with(summary));
        assert_eq!(result.warnings[1], summary);
        assert_eq!(result.output_paths, ["output.csv"]);
    }

    #[test]
    fn validates_non_empty_plan() {
        let plan = BatchPlan {
            name: None,
            jobs: Vec::new(),
        };

        assert!(validate_batch_plan(&plan).is_err());
    }

    #[test]
    fn legacy_exports_keep_hidden_text_excluded_when_the_option_is_absent() {
        for (kind, output_path) in [("exportText", "output.txt"), ("exportTables", "output.csv")] {
            let plan: BatchPlan = serde_json::from_value(serde_json::json!({
                "jobs": [{ "id": "legacy", "operation": {
                    "kind": kind, "inputPath": "input.pdf", "outputPath": output_path
                }}]
            }))
            .unwrap();
            let job = &plan.jobs[0];
            match &job.operation {
                BatchOperation::ExportText {
                    include_hidden_text,
                    ..
                }
                | BatchOperation::ExportTables {
                    include_hidden_text,
                    ..
                } => {
                    assert_eq!(*include_hidden_text, None);
                    assert!(!include_hidden_text.unwrap_or_default());
                }
                _ => panic!("expected a selectable-text export operation"),
            }
            let serialized = serde_json::to_value(job).unwrap();
            assert!(serialized["operation"].get("includeHiddenText").is_none());
        }
    }

    #[test]
    fn each_batch_export_requires_its_own_boolean_opt_in() {
        let plan: BatchPlan = serde_json::from_value(serde_json::json!({
            "jobs": [
                { "id": "formatted", "operation": {
                    "kind": "exportText", "inputPath": "input.pdf", "format": "xml",
                    "outputPath": "output.xml", "includeHiddenText": true
                }},
                { "id": "table", "operation": {
                    "kind": "exportTables", "inputPath": "input.pdf", "pageIndices": [0],
                    "outputPath": "output.csv", "includeHiddenText": false
                }}
            ]
        }))
        .unwrap();
        assert!(matches!(
            plan.jobs[0].operation,
            BatchOperation::ExportText {
                include_hidden_text: Some(true),
                ..
            }
        ));
        assert!(matches!(
            plan.jobs[1].operation,
            BatchOperation::ExportTables {
                include_hidden_text: Some(false),
                ..
            }
        ));
        let serialized = serde_json::to_value(&plan).unwrap();
        assert_eq!(
            serialized["jobs"][0]["operation"]["includeHiddenText"],
            true
        );
        assert_eq!(
            serialized["jobs"][1]["operation"]["includeHiddenText"],
            false
        );
    }

    #[test]
    fn rejects_explicit_null_and_other_non_boolean_hidden_text_flags() {
        for kind in ["exportText", "exportTables"] {
            for flag in [serde_json::Value::Null, serde_json::json!("true")] {
                let operation = serde_json::json!({
                    "kind": kind, "inputPath": "input.pdf", "outputPath": "output",
                    "includeHiddenText": flag
                });
                assert!(serde_json::from_value::<BatchOperation>(operation).is_err());
            }
        }
    }

    #[test]
    fn serializes_camel_case_operation_fields() {
        let job = BatchJob {
            id: "job-1".to_string(),
            label: None,
            operation: BatchOperation::Optimize {
                input_path: "/tmp/input.pdf".to_string(),
                output_path: "/tmp/output.pdf".to_string(),
            },
        };

        let json = serde_json::to_string(&job).unwrap();
        assert!(json.contains("\"kind\":\"optimize\""));
        assert!(json.contains("\"inputPath\""));
        assert!(json.contains("\"outputPath\""));
    }
}
