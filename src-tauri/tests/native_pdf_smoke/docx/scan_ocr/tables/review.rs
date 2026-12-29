use super::*;

use export::{TableReviewOptions, TableReviewPreview};

#[path = "workbook.rs"]
mod workbook;

const HEADER: &str = "page,table,row,column_1,column_2,column_3";

#[test]
fn native_table_review_saves_only_matching_scanned_invoice_rows() {
    let dir = unique_temp_dir();
    fs::create_dir_all(&dir).unwrap();
    let app = build_fixture_app(&dir);
    let state = app.state::<AppState>();
    let availability = ocr::inspect_ocr_availability(state.clone()).unwrap();
    if !availability.supported || !availability.languages.iter().any(|model| model == "eng") {
        assert_ne!(
            std::env::var("NINEHUNDREDPDF_REQUIRE_ENGLISH_OCR").as_deref(),
            Ok("1"),
            "The required table review test needs English data"
        );
        fs::remove_dir_all(dir).unwrap();
        return;
    }
    fs::create_dir_all(&state.app_data_dir).unwrap();
    let source = dir.join("table-review-scans.pdf");
    write_scanned_invoice(&state, &dir, &source);
    let original = fs::read(&source).unwrap();
    let opened = file::open_file(state.clone(), path_string(&source), None).unwrap();
    let id = opened.doc_id;
    let before = files_in(&dir);

    let empty = preview(&state, &id, TableReviewOptions::default()).unwrap();
    assert_eq!(empty.page_count, 3);
    assert_eq!(empty.pages_without_tables, [1, 2, 3]);
    assert!(empty.rows.is_empty());
    let refused = dir.join("table-review-refused.csv");
    assert!(save(&state, &id, &refused, &empty, TableReviewOptions::default()).is_err());
    assert!(!refused.exists() && files_in(&dir) == before);

    let scans = preview(&state, &id, recognition(false)).unwrap();
    check_scanned_preview(&scans, &[1], &[2, 3]);
    let mixed = preview(&state, &id, recognition(true)).unwrap();
    check_scanned_preview(&mixed, &[1, 2], &[3]);
    assert_eq!(
        files_in(&dir),
        before,
        "Review must leave the fixture tree unchanged"
    );

    assert!(save(&state, &id, &refused, &scans, recognition(true)).is_err());
    let mut stale = mixed.clone();
    stale.rows[1].cells[0] = "42 PAPER".into();
    assert!(save(&state, &id, &refused, &stale, recognition(true)).is_err());
    assert!(!refused.exists() && files_in(&dir) == before);

    check_refused_review_saves(&state, &id, &refused, &mixed);
    assert_eq!(files_in(&dir), before);

    let sent = dir.join("table-review-mixed.csv");
    save(&state, &id, &sent, &mixed, recognition(true)).unwrap();
    let mut expected = vec![HEADER.to_string()];
    for page in [1, 2] {
        for (index, row) in INVOICE.iter().enumerate() {
            expected.push(format!("{page},1,{},{}", index + 1, row.join(",")));
        }
    }
    let bytes = fs::read(&sent).unwrap();
    assert_eq!(
        std::str::from_utf8(&bytes)
            .unwrap()
            .lines()
            .collect::<Vec<_>>(),
        expected
    );
    assert!(save(&state, &id, &sent, &mixed, recognition(true)).is_err());
    assert!(save(&state, &id, &sent, &empty, TableReviewOptions::default()).is_err());
    assert!(fs::read(&sent).unwrap() == bytes);
    let book = workbook::check_scanned_workbook(&state, &id, &dir, &mixed, &empty);
    assert!(fs::read(&source).unwrap() == original);

    let mut expected = before;
    expected.extend(["table-review-mixed.csv", book].map(PathBuf::from));
    expected.sort();
    assert_eq!(files_in(&dir), expected);
    file::close_document(state, id).unwrap();
    fs::remove_dir_all(dir).unwrap();
}

fn check_scanned_preview(review: &TableReviewPreview, pages: &[u32], skipped: &[u32]) {
    assert_eq!(review.page_count, 3);
    assert_eq!(review.pages_without_tables, skipped);
    assert_eq!(review.rows.len(), pages.len() * INVOICE.len());
    for (page, group) in pages.iter().zip(review.rows.chunks_exact(INVOICE.len())) {
        for (index, (row, cells)) in group.iter().zip(INVOICE).enumerate() {
            assert_eq!((row.page, row.table, row.row), (*page, 1, index as u32 + 1));
            assert_eq!(row.cells, cells);
            assert_eq!(row.uncertain.len(), row.cells.len());
        }
    }
}

fn check_refused_review_saves(
    state: &tauri::State<'_, AppState>,
    id: &str,
    output: &Path,
    expected: &TableReviewPreview,
) {
    let mark = add_redaction(state, id);
    let error = preview(state, id, recognition(true)).unwrap_err();
    assert!(error.to_string().contains("redaction"));
    let error = save(state, id, output, expected, recognition(true)).unwrap_err();
    assert!(error.to_string().contains("redaction"));
    assert!(!output.exists());
    annotate::delete_annotation(state.clone(), id.into(), mark).unwrap();

    let progress = RefCell::new(Vec::new());
    let job_id = uuid::Uuid::new_v4().to_string();
    let job = SearchablePdfJob::new(&job_id, |completed, total| {
        progress.borrow_mut().push((completed, total));
        if completed == 1 {
            assert!(ocr::cancel_ocr_searchable_pdf(job_id.clone()));
        }
    })
    .unwrap();
    let result = export::save_reviewed_tables(
        state.clone(),
        id.into(),
        path_string(output),
        expected,
        recognition(true),
        &job,
    );
    assert!(result.unwrap_err().to_string().contains("cancel"));
    assert_eq!(*progress.borrow(), [(0, 3), (1, 3)]);
    assert!(!output.exists());
}

fn recognition(mixed: bool) -> TableReviewOptions<'static> {
    TableReviewOptions {
        ocr_language: Some("eng"),
        recognize_mixed_pages: mixed.then_some(true),
        include_hidden_text: false,
    }
}

fn preview(
    state: &tauri::State<'_, AppState>,
    id: &str,
    options: TableReviewOptions<'_>,
) -> AppResult<TableReviewPreview> {
    export::preview_pdf_tables(state.clone(), id.into(), options, &new_job(|_, _| {}))
}

fn save(
    state: &tauri::State<'_, AppState>,
    id: &str,
    output: &Path,
    expected: &TableReviewPreview,
    options: TableReviewOptions<'_>,
) -> AppResult<()> {
    export::save_reviewed_tables(
        state.clone(),
        id.into(),
        path_string(output),
        expected,
        options,
        &new_job(|_, _| {}),
    )
}

const DIGITAL: [[&str; 3]; 4] = [
    ["Item", "Quantity", "Amount"],
    [r#"Paper "A""#, "002", "24,50"],
    ["Label", "010", "18,75"],
    ["Total", "012", "43,25"],
];

#[test]
fn native_table_review_keeps_decimal_commas_quotes_and_hidden_choice() {
    let dir = unique_temp_dir();
    fs::create_dir_all(&dir).unwrap();
    let app = build_fixture_app(&dir);
    let state = app.state::<AppState>();
    fs::create_dir_all(&state.app_data_dir).unwrap();
    let source = dir.join("table-review-digital.pdf");
    let hidden = write_digital_invoice(&source);
    let original = fs::read(&source).unwrap();
    let opened = file::open_file(state.clone(), path_string(&source), None).unwrap();
    let id = opened.doc_id;

    let visible = preview(&state, &id, TableReviewOptions::default()).unwrap();
    assert_eq!(visible.page_count, 2);
    assert_eq!(visible.pages_without_tables, [2]);
    assert_eq!(visible.rows.len(), DIGITAL.len());
    let included = preview(
        &state,
        &id,
        TableReviewOptions {
            include_hidden_text: true,
            ..TableReviewOptions::default()
        },
    )
    .unwrap();
    assert_eq!(included.page_count, 2);
    assert!(included.pages_without_tables.is_empty());
    assert_eq!(included.rows.len(), DIGITAL.len() + hidden.len());
    assert_eq!(visible.rows, included.rows[..DIGITAL.len()]);

    for (index, (row, cells)) in included
        .rows
        .iter()
        .zip(DIGITAL.into_iter().chain(hidden))
        .enumerate()
    {
        assert_eq!(
            (row.page, row.table, row.row),
            (
                1 + (index / DIGITAL.len()) as u32,
                1,
                1 + (index % DIGITAL.len()) as u32
            )
        );
        assert_eq!(row.cells, cells);
        assert_eq!(row.uncertain, [false; 3]);
    }

    let output = dir.join("table-review-digital.csv");
    save(
        &state,
        &id,
        &output,
        &visible,
        TableReviewOptions::default(),
    )
    .unwrap();
    let csv = fs::read_to_string(output).unwrap();
    assert_eq!(
        csv.lines().collect::<Vec<_>>(),
        [
            HEADER,
            "1,1,1,Item,Quantity,Amount",
            r#"1,1,2,"Paper ""A""",002,"24,50""#,
            r#"1,1,3,Label,010,"18,75""#,
            r#"1,1,4,Total,012,"43,25""#,
        ]
    );
    assert!(fs::read(&source).unwrap() == original);

    file::close_document(state.clone(), id).unwrap();
    let reopened = file::open_file(state.clone(), path_string(&source), None).unwrap();
    let id = reopened.doc_id;
    let current = preview(&state, &id, TableReviewOptions::default()).unwrap();
    assert_eq!(current.page_count, visible.page_count);
    assert_eq!(current.rows, visible.rows);
    assert_eq!(current.pages_without_tables, visible.pages_without_tables);
    assert_ne!(current.source_revision, visible.source_revision);

    let reopened_output = dir.join("table-review-reopened.csv");
    assert!(save(
        &state,
        &id,
        &reopened_output,
        &visible,
        TableReviewOptions::default()
    )
    .is_err());
    assert!(!reopened_output.exists());
    save(
        &state,
        &id,
        &reopened_output,
        &current,
        TableReviewOptions::default(),
    )
    .unwrap();
    assert_eq!(fs::read_to_string(reopened_output).unwrap(), csv);

    let mut revised = original;
    revised.extend_from_slice(b"\n% synthetic revision\n");
    fs::write(&source, &revised).unwrap();
    let stale = dir.join("table-review-stale-source.csv");
    assert!(save(&state, &id, &stale, &current, TableReviewOptions::default()).is_err());
    assert!(!stale.exists() && fs::read(&source).unwrap() == revised);

    file::close_document(state, id).unwrap();
    fs::remove_dir_all(dir).unwrap();
}

fn write_digital_invoice(path: &Path) -> [[&'static str; 3]; 4] {
    write_sized_text_pdf(path, &["", ""], 540, 360);
    let mut pdf = LopdfDocument::load(path).unwrap();
    let mut hidden = DIGITAL;
    hidden[2][0] = "HIDDEN LABEL";
    for (number, page) in pdf.get_pages() {
        let stream = pdf.get_page_contents(page)[0];
        let mut content = if number == 1 {
            String::new()
        } else {
            String::from("q\nBT 3 Tr ET\n")
        };
        for (index, row) in (if number == 1 { DIGITAL } else { hidden })
            .iter()
            .enumerate()
        {
            for (x, cell) in [48, 259, 415].into_iter().zip(row) {
                content.push_str(&print_line(17, x, 265 - index * 26, cell));
            }
        }
        if number == 2 {
            content.push_str("Q\n");
        }
        pdf.get_object_mut(stream)
            .unwrap()
            .as_stream_mut()
            .unwrap()
            .set_content(content.into_bytes());
    }
    pdf.save(path).unwrap();
    hidden
}

#[test]
fn native_table_review_rechecks_late_changes_before_publication() {
    let dir = unique_temp_dir();
    fs::create_dir_all(&dir).unwrap();
    let app = build_fixture_app(&dir);
    let state = app.state::<AppState>();
    fs::create_dir_all(&state.app_data_dir).unwrap();
    let source = dir.join("reviewed.pdf");
    write_digital_invoice(&source);
    let original = fs::read(&source).unwrap();
    let id = file::open_file(state.clone(), path_string(&source), None)
        .unwrap()
        .doc_id;
    let options = TableReviewOptions::default();
    let reviewed = preview(&state, &id, options).unwrap();
    assert_eq!(reviewed.rows.len(), DIGITAL.len());
    let before = files_in(&dir);

    // The second extraction already read every page. A new mark must still
    // prevent publishing the spreadsheet that the user approved earlier.
    let workbook = dir.join("reviewed.xlsx");
    let mark = RefCell::new(None);
    let result = export::save_reviewed_workbook(
        state.clone(),
        id.clone(),
        path_string(&workbook),
        &reviewed,
        options,
        &new_job(|completed, total| {
            if completed == total {
                assert!(mark.replace(Some(add_redaction(&state, &id))).is_none());
            }
        }),
    );
    assert!(
        matches!(result, Err(AppError::InvalidInput(message)) if message.contains("redaction"))
    );
    assert!(!workbook.exists() && files_in(&dir) == before);
    annotate::delete_annotation(state.clone(), id.clone(), mark.into_inner().unwrap()).unwrap();

    // A competing file can appear after the picker and the first path check.
    let csv = dir.join("reviewed.csv");
    let competing_bytes = b"separate export\n";
    let result = export::save_reviewed_tables(
        state.clone(),
        id.clone(),
        path_string(&csv),
        &reviewed,
        options,
        &new_job(|completed, total| {
            if completed == total {
                assert!(!csv.exists());
                fs::write(&csv, competing_bytes).unwrap();
            }
        }),
    );
    assert!(
        matches!(result, Err(AppError::InvalidInput(message)) if message.contains("already exists"))
    );
    assert_eq!(fs::read(&csv).unwrap(), competing_bytes);
    let mut expected = before;
    expected.push(PathBuf::from("reviewed.csv"));
    expected.sort();
    assert_eq!(files_in(&dir), expected);
    assert!(fs::read(&source).unwrap() == original);

    // Even an edit that leaves all extracted cells identical invalidates
    // the reviewed revision. Keep both that edit and the competing file.
    let mut changed = original;
    changed.extend_from_slice(b"\n% late revision\n");
    let result = export::save_reviewed_workbook(
        state.clone(),
        id.clone(),
        path_string(&workbook),
        &reviewed,
        options,
        &new_job(|completed, total| {
            if completed == total {
                fs::write(&source, &changed).unwrap();
            }
        }),
    );
    assert!(
        matches!(result, Err(AppError::FileSystem(message)) if message.contains("source PDF changed"))
    );
    assert!(fs::read(&source).unwrap() == changed);
    assert_eq!(fs::read(&csv).unwrap(), competing_bytes);
    assert!(!workbook.exists() && files_in(&dir) == expected);
    file::close_document(state, id).unwrap();
    fs::remove_dir_all(dir).unwrap();
}
