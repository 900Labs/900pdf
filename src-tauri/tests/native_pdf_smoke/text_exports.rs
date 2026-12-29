use super::*;
use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Dictionary, Object, Stream};
use serde_json::{json, Value};

#[path = "text_exports/redaction.rs"]
mod redaction;

const OCR_TEXT: &str = "HIDDEN OCR MARKER";
const OCR_ROW: &str = "HIDDEN TABLE MARKER";
const ONLY_HIDDEN: &str = "HIDDEN ONLY MARKER";
const MARKUP: &str = r"PUBLIC NOTE & <tag> {braces} \path";
const FORBIDDEN: &[&str] = &[
    "CROPVISIBLEMARKER",
    "CROPHIDDENMARKER",
    "CROPTABLEMARKER",
    "TRANSPARENTMARKER",
    "CLIPMODEMARKER",
];
const TEXT_ROUTES: [Option<&str>; 5] = [None, Some("txt"), Some("rtf"), Some("xml"), Some("html")];

#[test]
fn native_text_exports_require_opt_in_for_invisible_text() {
    let dir = unique_temp_dir();
    fs::create_dir_all(&dir).unwrap();
    let source = dir.join("text-privacy-source.pdf");
    let hidden = dir.join("text-privacy-hidden-only.pdf");
    write_fixture(&source, &[mixed_prose(), mixed_table()]);
    write_fixture(
        &hidden,
        &[vec![Run::invisible(610, "HIDDEN ONLY MARKER | 07 | 8")]],
    );
    let before = fs::read(&source).unwrap();
    for marker in FORBIDDEN.iter().copied().chain([OCR_TEXT, OCR_ROW]) {
        assert!(before
            .windows(marker.len())
            .any(|bytes| bytes == marker.as_bytes()));
    }
    let hidden_before = fs::read(&hidden).unwrap();
    let app = build_fixture_app(&dir);
    let state = app.state::<AppState>();
    let opened = file::open_file(state.clone(), path_string(&source), None).unwrap();
    assert_eq!(opened.page_count, 2);
    let id = opened.doc_id;

    check_direct_exports(&state, &id, &dir);
    check_hidden_only(&state, &hidden, &dir);
    check_blank_page(&state, &dir);
    check_output_guards(&state, &id, &source, &dir);
    check_batch_exports(&state, &source, &dir);
    for (page, marker) in [(0, OCR_TEXT), (1, OCR_ROW)] {
        let hits = search::search_document(state.clone(), id.clone(), marker.into(), true).unwrap();
        assert_eq!(
            hits.len(),
            1,
            "Expected the original invisible text to remain searchable"
        );
        assert_eq!(hits[0].page_index, page);
        assert_eq!(hits[0].bounds.len(), 1);
    }
    assert!(fs::read(&source).unwrap() == before);
    assert!(fs::read(&hidden).unwrap() == hidden_before);
    file::close_document(state, id).unwrap();
    fs::remove_dir_all(dir).unwrap();
}

fn check_direct_exports(state: &tauri::State<'_, AppState>, id: &str, dir: &Path) {
    for format in TEXT_ROUTES {
        let route = format.unwrap_or("plain");
        let extension = format.unwrap_or("txt");
        for include in [None, Some(true)] {
            let mode = if include.is_some() {
                "opt-in"
            } else {
                "default"
            };
            let output = dir.join(format!("direct-{route}-{mode}.{extension}"));
            let result = export_text(state, id, format, &output, include).unwrap();
            assert!(result == path_string(&output));
            check_text_file(&output, extension, include == Some(true));
        }
    }
    let explicit_default = dir.join("direct-explicit-default.txt");
    export_text(state, id, None, &explicit_default, Some(false)).unwrap();
    assert!(
        fs::read(explicit_default).unwrap()
            == fs::read(dir.join("direct-plain-default.txt")).unwrap()
    );

    let default = dir.join("direct-default.csv");
    let included = dir.join("direct-opt-in.csv");
    let normal = export::export_tables_to_csv(
        state.clone(),
        id.into(),
        Some(vec![1]),
        path_string(&default),
    )
    .unwrap();
    let enabled = export::export_tables_to_csv_with_options(
        state.clone(),
        id.into(),
        Some(vec![1]),
        path_string(&included),
        true,
    )
    .unwrap();
    assert_eq!(
        (normal.page_count, normal.row_count, normal.table_count),
        (1, 2, 1)
    );
    assert_eq!(
        (enabled.page_count, enabled.row_count, enabled.table_count),
        (1, 3, 1)
    );
    assert!(normal.best_effort && enabled.best_effort);
    check_csv_file(&default, false);
    check_csv_file(&included, true);
}

fn check_blank_page(state: &tauri::State<'_, AppState>, dir: &Path) {
    let source = dir.join("blank.pdf");
    write_fixture(&source, &[Vec::new()]);
    let id = file::open_file(state.clone(), path_string(&source), None)
        .unwrap()
        .doc_id;
    let output = dir.join("previous.txt");
    fs::write(&output, b"Earlier text").unwrap();
    for include in [false, true] {
        assert!(
            matches!(export_text(state, &id, None, &output, Some(include)),
            Err(AppError::InvalidInput(message)) if message == "No selectable text was found inside the visible pages.")
        );
        assert_eq!(fs::read(&output).unwrap(), b"Earlier text");
        let csv = dir.join("blank.csv");
        assert!(matches!(
            export::export_tables_to_csv_with_options(
                state.clone(),
                id.clone(),
                None,
                path_string(&csv),
                include
            ),
            Err(AppError::InvalidInput(_))
        ));
        assert!(!csv.exists());
    }
    file::close_document(state.clone(), id).unwrap();
}

fn check_hidden_only(state: &tauri::State<'_, AppState>, source: &Path, dir: &Path) {
    let id = file::open_file(state.clone(), path_string(source), None)
        .unwrap()
        .doc_id;
    let prior = b"Previous synthetic export";
    for format in TEXT_ROUTES {
        let extension = format.unwrap_or("txt");
        let route = format.unwrap_or("plain");
        let refused = dir.join(format!("hidden-only-{route}-default.{extension}"));
        expect_hidden_refusal(export_text(state, &id, format, &refused, None));
        assert!(!refused.exists());
        fs::write(&refused, prior).unwrap();
        expect_hidden_refusal(export_text(state, &id, format, &refused, Some(false)));
        assert!(fs::read(refused).unwrap() == prior);

        let included = dir.join(format!("hidden-only-{route}-opt-in.{extension}"));
        export_text(state, &id, format, &included, Some(true)).unwrap();
        assert!(fs::read_to_string(included).unwrap().contains(ONLY_HIDDEN));
    }

    let refused = dir.join("hidden-only-default.csv");
    expect_hidden_refusal(export::export_tables_to_csv(
        state.clone(),
        id.clone(),
        Some(vec![0]),
        path_string(&refused),
    ));
    assert!(!refused.exists());
    fs::write(&refused, prior).unwrap();
    expect_hidden_refusal(export::export_tables_to_csv_with_options(
        state.clone(),
        id.clone(),
        Some(vec![0]),
        path_string(&refused),
        false,
    ));
    assert!(fs::read(refused).unwrap() == prior);

    let included = dir.join("hidden-only-opt-in.csv");
    let enabled = export::export_tables_to_csv_with_options(
        state.clone(),
        id.clone(),
        Some(vec![0]),
        path_string(&included),
        true,
    )
    .unwrap();
    assert_eq!(
        (enabled.page_count, enabled.row_count, enabled.table_count),
        (1, 1, 1)
    );
    assert!(fs::read_to_string(included)
        .unwrap()
        .contains("1,1,1,HIDDEN ONLY MARKER,07,8"));
    file::close_document(state.clone(), id).unwrap();
}

fn expect_hidden_refusal<T>(result: AppResult<T>) {
    let Err(AppError::InvalidInput(message)) = result else {
        panic!("An export with no visible text should request an explicit choice");
    };
    assert_eq!(message, "No selectable text was found with invisible layers excluded. To include an existing layer, select Include existing invisible text layers and try again.");
}

fn check_output_guards(state: &tauri::State<'_, AppState>, id: &str, source: &Path, dir: &Path) {
    let alias = dir.join("text-privacy-source-alias.pdf");
    fs::hard_link(source, &alias).unwrap();
    let initial = fs::read(source).unwrap();
    for path in [source, &alias] {
        for format in TEXT_ROUTES {
            assert!(export_text(state, id, format, path, Some(true)).is_err());
        }
        assert!(export::export_tables_to_csv_with_options(
            state.clone(),
            id.into(),
            Some(vec![1]),
            path_string(path),
            true
        )
        .is_err());
        assert!(fs::read(path).unwrap() == initial);
    }
    let existing = dir.join("invalid-format-output.txt");
    fs::write(&existing, b"Prior synthetic output").unwrap();
    assert!(export_text(state, id, Some("invalid"), &existing, Some(true)).is_err());
    assert!(export::export_tables_to_csv_with_options(
        state.clone(),
        id.into(),
        Some(vec![12]),
        path_string(&existing),
        true
    )
    .is_err());
    assert!(fs::read(existing).unwrap() == b"Prior synthetic output");
}

fn check_batch_exports(state: &tauri::State<'_, AppState>, source: &Path, dir: &Path) {
    let desktop_text = dir.join("batch-native-default.txt");
    let desktop_tables = dir.join("batch-native-opt-in.csv");
    let desktop = serde_json::from_value(json!({"jobs":[
        text_job("desktop-default", source, &desktop_text, None, None),
        table_job("desktop-opt-in", source, &desktop_tables, Some(true)),
    ]}))
    .unwrap();
    let summary = batch::run_batch_plan(state.clone(), desktop, None).unwrap();
    assert_eq!(
        (summary.succeeded, summary.failed, summary.skipped),
        (2, 0, 0)
    );
    check_text_file(&desktop_text, "txt", false);
    check_csv_file(&desktop_tables, true);

    let mut jobs = Vec::new();
    let mut checks = Vec::new();
    for (label, include) in [("default", None), ("opt-in", Some(true))] {
        for format in [None, Some("rtf"), Some("xml"), Some("html")] {
            let extension = format.unwrap_or("txt");
            let id = format!("cli-{label}-{extension}");
            let path = dir.join(format!("{id}.{extension}"));
            jobs.push(text_job(&id, source, &path, format, include));
            checks.push((path, extension, include.is_some()));
        }
        let id = format!("cli-{label}-csv");
        let path = dir.join(format!("{id}.csv"));
        jobs.push(table_job(&id, source, &path, include));
        checks.push((path, "csv", include.is_some()));
    }

    // An opt-in job cannot overwrite a default export already produced by this plan.
    let skipped = dir.join("cli-skipped.csv");
    jobs.push(text_job(
        "attempt-replacement",
        source,
        &checks[0].0,
        None,
        Some(true),
    ));
    jobs.push(table_job("after-failure", source, &skipped, Some(true)));
    let plan = dir.join("text-privacy-batch.json");
    let raw = serde_json::to_vec(&json!({"jobs":jobs})).unwrap();
    fs::write(&plan, &raw).unwrap();
    let execution = std::process::Command::new(env!("CARGO_BIN_EXE_ninehundredpdf"))
        .args(["batch", "--plan"])
        .arg(&plan)
        .arg("--json")
        .env("TMPDIR", dir)
        .env("TMP", dir)
        .output()
        .expect("start synthetic text export batch");
    assert_eq!(execution.status.code(), Some(1));
    let summary: batch::BatchRunResult =
        serde_json::from_slice(&execution.stdout).expect("read batch status report");
    assert_eq!(
        (summary.succeeded, summary.failed, summary.skipped),
        (10, 1, 1)
    );
    assert!(summary.jobs[10].message.contains("already produced"));
    assert!(!skipped.exists());
    assert!(fs::read(&plan).unwrap() == raw);
    for (path, extension, include) in checks {
        if extension == "csv" {
            check_csv_file(&path, include);
        } else {
            check_text_file(&path, extension, include);
        }
    }
}

fn text_job(
    id: &str,
    source: &Path,
    output: &Path,
    format: Option<&str>,
    include: Option<bool>,
) -> Value {
    let mut operation = json!({"kind":"exportText", "inputPath":path_string(source), "outputPath":path_string(output)});
    if let Some(format) = format {
        operation["format"] = json!(format);
    }
    if let Some(include) = include {
        operation["includeHiddenText"] = json!(include);
    }
    json!({"id":id, "operation":operation})
}

fn table_job(id: &str, source: &Path, output: &Path, include: Option<bool>) -> Value {
    let mut operation = json!({"kind":"exportTables", "inputPath":path_string(source), "outputPath":path_string(output), "pageIndices":[1]});
    if let Some(include) = include {
        operation["includeHiddenText"] = json!(include);
    }
    json!({"id":id, "operation":operation})
}

fn export_text(
    state: &tauri::State<'_, AppState>,
    id: &str,
    format: Option<&str>,
    output: &Path,
    include: Option<bool>,
) -> AppResult<String> {
    let state = state.clone();
    let output = path_string(output);
    match (format, include) {
        (None, None) => export::export_text(state, id.into(), output),
        (None, Some(include)) => {
            export::export_text_with_options(state, id.into(), output, include)
        }
        (Some(format), None) => {
            export::export_text_as_format(state, id.into(), format.into(), output)
        }
        (Some(format), Some(include)) => export::export_text_as_format_with_options(
            state,
            id.into(),
            format.into(),
            output,
            include,
        ),
    }
}

fn check_text_file(path: &Path, format: &str, include: bool) {
    let output = fs::read_to_string(path).unwrap();
    assert!(output.contains("VISIBLE RECORD"));
    assert!(output.contains("Blue, print | 02 | 1,250"));
    assert_eq!(output.matches(OCR_TEXT).count(), usize::from(include));
    assert_eq!(output.matches(OCR_ROW).count(), usize::from(include));
    for marker in FORBIDDEN {
        assert!(
            !output.contains(marker),
            "Privacy marker {marker} leaked into {format}"
        );
    }
    let (prefix, escaped) = match format {
        "rtf" => (r"{\rtf1", r"PUBLIC NOTE & <tag> \{braces\} \\path"),
        "xml" => ("<?xml", r"PUBLIC NOTE &amp; &lt;tag&gt; {braces} \path"),
        "html" => (
            "<!doctype html>",
            r"PUBLIC NOTE &amp; &lt;tag&gt; {braces} \path",
        ),
        "txt" => ("", MARKUP),
        _ => unreachable!(),
    };
    assert!(
        output.starts_with(prefix) && output.contains(escaped),
        "Visible text formatting changed in {format}"
    );
}

fn check_csv_file(path: &Path, include: bool) {
    let csv = fs::read_to_string(path).unwrap();
    let mut expected = vec![
        "page,table,row,column_1,column_2,column_3",
        "2,1,1,Item,Qty,Amount",
        r#"2,1,2,"Blue, print",02,"1,250""#,
    ];
    if include {
        expected.push("2,1,3,HIDDEN TABLE MARKER,07,990");
    }
    assert_eq!(csv.lines().collect::<Vec<_>>(), expected);
    for marker in FORBIDDEN {
        assert!(
            !csv.contains(marker),
            "Privacy marker {marker} leaked into CSV"
        );
    }
}

fn mixed_prose() -> Vec<Run> {
    vec![
        Run::visible(645, "VISIBLE RECORD"),
        Run::visible(605, MARKUP),
        Run::invisible(565, OCR_TEXT),
        Run::visible(745, FORBIDDEN[0]),
        Run::invisible(723, FORBIDDEN[1]),
        Run {
            y: 515,
            text: FORBIDDEN[3],
            style: Paint::Transparent,
        },
        Run {
            y: 475,
            text: FORBIDDEN[4],
            style: Paint::ClipOnly,
        },
    ]
}

fn mixed_table() -> Vec<Run> {
    vec![
        Run::visible(645, "Item | Qty | Amount"),
        Run::visible(625, "Blue, print | 02 | 1,250"),
        Run::invisible(605, "HIDDEN TABLE MARKER | 07 | 990"),
        Run::invisible(745, "CROPTABLEMARKER | 99 | 9"),
    ]
}

enum Paint {
    Visible,
    Invisible,
    Transparent,
    ClipOnly,
}

struct Run {
    y: i32,
    text: &'static str,
    style: Paint,
}

impl Run {
    fn visible(y: i32, text: &'static str) -> Self {
        Self {
            y,
            text,
            style: Paint::Visible,
        }
    }
    fn invisible(y: i32, text: &'static str) -> Self {
        Self {
            y,
            text,
            style: Paint::Invisible,
        }
    }
}

fn write_fixture(path: &Path, page_runs: &[Vec<Run>]) {
    let mut pdf = LopdfDocument::with_version("1.5");
    let root = pdf.new_object_id();
    let font = pdf.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1",
    "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding" });
    let transparent = pdf.add_object(dictionary! { "Type" => "ExtGState", "CA" => 0, "ca" => 0 });
    let mut kids = Vec::new();
    for runs in page_runs {
        let mut operations = Vec::new();
        for run in runs {
            operations.push(Operation::new("q", vec![]));
            let mode = match run.style {
                Paint::Visible => 0,
                Paint::Invisible => 3,
                Paint::ClipOnly => 7,
                Paint::Transparent => {
                    operations.push(Operation::new(
                        "gs",
                        vec![Object::Name(b"Transparent".to_vec())],
                    ));
                    0
                }
            };
            operations.extend([
                Operation::new("BT", vec![]),
                Operation::new("Tf", vec![Object::Name(b"F1".to_vec()), 14.into()]),
                Operation::new("Tr", vec![mode.into()]),
                Operation::new("Td", vec![72.into(), run.y.into()]),
                Operation::new("Tj", vec![Object::string_literal(run.text)]),
                Operation::new("ET", vec![]),
                Operation::new("Q", vec![]),
            ]);
        }
        let stream = pdf.add_object(Stream::new(
            Dictionary::new(),
            Content { operations }.encode().unwrap(),
        ));
        let page = pdf.add_object(
            dictionary! { "Type" => "Page", "Parent" => root, "Contents" => stream,
                "Resources" => dictionary! { "Font" => dictionary! { "F1" => font },
                    "ExtGState" => dictionary! { "Transparent" => transparent } },
            },
        );
        kids.push(Object::Reference(page));
    }
    let count = kids.len() as i32;
    pdf.objects.insert(
        root,
        Object::Dictionary(
            dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count,
                "MediaBox" => vec![0.into(), 0.into(), 550.into(), 780.into()],
                "CropBox" => vec![40.into(), 35.into(), 500.into(), 700.into()],
            },
        ),
    );
    let catalog = pdf.add_object(dictionary! { "Type" => "Catalog", "Pages" => root });
    pdf.trailer.set("Root", catalog);
    pdf.save(path).unwrap();
}
