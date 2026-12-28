use super::*;
use std::io::Read;

const MIXED_BOOK: &str = "table-review-mixed.xlsx";
const LITERAL_BOOK: &str = "table-review-literals.xlsx";
const LITERALS: [[&str; 3]; 5] = [
    ["Item", "Quantity", "Amount"],
    [r#"Paper "A" & ink"#, "00042", "24,50"],
    ["=1+1", "+0012", "18,75"],
    ["@label", "-09", "0,00"],
    ["Total", "00045", "43,25"],
];
const SECOND: [[&str; 3]; 3] = [
    ["Code", "Qty", "Amount"],
    ["008", "001", "0,10"],
    ["_x0041_", "002", "12,25"],
];

pub(super) fn check_scanned_workbook(
    state: &tauri::State<'_, AppState>,
    id: &str,
    dir: &Path,
    expected: &TableReviewPreview,
    empty: &TableReviewPreview,
) -> &'static str {
    let refused = dir.join("workbook-refused.xlsx");
    let before = files_in(dir);
    assert!(save_workbook(state, id, &refused, empty, TableReviewOptions::default()).is_err());
    let mut stale = expected.clone();
    stale.rows[1].cells[0] = "42 PAPER".into();
    assert!(save_workbook(state, id, &refused, &stale, recognition(true)).is_err());

    let progress = RefCell::new(Vec::new());
    let job_id = uuid::Uuid::new_v4().to_string();
    let job = SearchablePdfJob::new(&job_id, |completed, total| {
        progress.borrow_mut().push((completed, total));
        if completed == 1 {
            assert!(ocr::cancel_ocr_searchable_pdf(job_id.clone()));
        }
    })
    .unwrap();
    let result = export::save_reviewed_workbook(
        state.clone(),
        id.into(),
        path_string(&refused),
        expected,
        recognition(true),
        &job,
    );
    assert!(result.unwrap_err().to_string().contains("cancel"));
    assert_eq!(*progress.borrow(), [(0, 3), (1, 3)]);
    assert!(!refused.exists() && files_in(dir) == before);

    let output = dir.join(MIXED_BOOK);
    save_workbook(state, id, &output, expected, recognition(true)).unwrap();
    let bytes = fs::read(&output).unwrap();
    check_container(&bytes, &["Page 1 Table 1", "Page 2 Table 1"]);
    assert!(save_workbook(state, id, &output, expected, recognition(true)).is_err());
    assert!(fs::read(&output).unwrap() == bytes);

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    check_calc(&output, "scan");
    MIXED_BOOK
}

#[test]
fn native_reviewed_workbook_preserves_literal_tables() {
    let dir = unique_temp_dir();
    fs::create_dir_all(&dir).unwrap();
    let app = build_fixture_app(&dir);
    let state = app.state::<AppState>();
    fs::create_dir_all(&state.app_data_dir).unwrap();
    let source = dir.join("workbook-literals.pdf");
    write_literal_invoice(&source);
    let original = fs::read(&source).unwrap();
    let opened = file::open_file(state.clone(), path_string(&source), None).unwrap();
    let options = TableReviewOptions::default();
    let old = preview(&state, &opened.doc_id, options).unwrap();
    file::close_document(state.clone(), opened.doc_id).unwrap();

    let reopened = file::open_file(state.clone(), path_string(&source), None).unwrap();
    let id = reopened.doc_id;
    let current = preview(&state, &id, options).unwrap();
    assert_eq!(current.page_count, 1);
    assert!(current.pages_without_tables.is_empty());
    assert_eq!(current.rows, old.rows);
    assert_ne!(current.source_revision, old.source_revision);
    assert_eq!(current.rows.len(), LITERALS.len() + SECOND.len());
    let rows = LITERALS
        .into_iter()
        .zip(1..)
        .map(|(cells, row)| (1, row, cells))
        .chain(
            SECOND
                .into_iter()
                .zip(1..)
                .map(|(cells, row)| (2, row, cells)),
        );
    for (actual, (table, row, cells)) in current.rows.iter().zip(rows) {
        assert_eq!((actual.page, actual.table, actual.row), (1, table, row));
        assert_eq!(actual.cells, cells);
        assert_eq!(actual.uncertain, [false; 3]);
    }

    let output = dir.join(LITERAL_BOOK);
    assert!(save_workbook(&state, &id, &output, &old, options).is_err());
    assert!(!output.exists());
    save_workbook(&state, &id, &output, &current, options).unwrap();
    check_container(
        &fs::read(&output).unwrap(),
        &["Page 1 Table 1", "Page 1 Table 2"],
    );
    assert!(fs::read(&source).unwrap() == original);

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    check_calc(&output, "literal");
    file::close_document(state, id).unwrap();
    fs::remove_dir_all(dir).unwrap();
}

fn save_workbook(
    state: &tauri::State<'_, AppState>,
    id: &str,
    output: &Path,
    expected: &TableReviewPreview,
    options: TableReviewOptions<'_>,
) -> AppResult<()> {
    export::save_reviewed_workbook(
        state.clone(),
        id.into(),
        path_string(output),
        expected,
        options,
        &new_job(|_, _| {}),
    )
}

fn write_literal_invoice(path: &Path) {
    write_sized_text_pdf(path, &[""], 540, 360);
    let mut pdf = LopdfDocument::load(path).unwrap();
    let mut content = String::new();
    for (rows, first_y) in [(&LITERALS[..], 320), (&SECOND[..], 128)] {
        for (index, row) in rows.iter().enumerate() {
            for (x, cell) in [48, 259, 415].into_iter().zip(row) {
                content.push_str(&print_line(17, x, first_y - index * 24, cell));
            }
        }
    }
    let stream = pdf.get_page_contents(pdf.get_pages()[&1])[0];
    pdf.get_object_mut(stream)
        .unwrap()
        .as_stream_mut()
        .unwrap()
        .set_content(content.into_bytes());
    pdf.save(path).unwrap();
}

fn check_container(bytes: &[u8], sheets: &[&str]) {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
    let mut workbook = String::new();
    zip.by_name("xl/workbook.xml")
        .unwrap()
        .read_to_string(&mut workbook)
        .unwrap();
    for name in sheets {
        assert!(
            workbook.contains(&format!("name=\"{name}\"")),
            "Expected worksheet {name}"
        );
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn check_calc(output: &Path, mode: &str) {
    if std::env::var("NINEHUNDREDPDF_CHECK_OUTPUTS").as_deref() != Ok("1")
        && std::env::var("NINEHUNDREDPDF_REQUIRE_CALC_READER").as_deref() != Ok("1")
    {
        return;
    }
    let checker =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/qa/check_reviewed_workbook.py");
    let result = std::process::Command::new("python3")
        .arg("-B")
        .arg(checker)
        .arg(mode)
        .arg(output)
        .output()
        .expect("Reviewed workbook verifier should start");
    assert!(
        result.status.success(),
        "Independent reviewed-workbook verification failed"
    );
    print!("{}", String::from_utf8_lossy(&result.stdout));
}
