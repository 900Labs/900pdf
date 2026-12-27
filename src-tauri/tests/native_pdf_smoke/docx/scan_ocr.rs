use super::*;
use crate::pdfa::ocr_languages::{write_print_layout, write_scanned_fixture, DISPLAY, EXPECTED};
use ninehundredpdf_lib::commands::ocr::SearchablePdfJob;
use std::cell::RefCell;

#[path = "scan_ocr/mixed.rs"]
mod mixed;
#[path = "scan_ocr/tables.rs"]
mod tables;

const LANGUAGE: &str = "swe+eng";
const MISSING: &str = "swe+zzzz_900pdf_fixture";
const VISIBLE: &str = "SEARCHABLE RECORD";
const HIDDEN: &str = "HIDDEN ORIGINAL LAYER";
const CROPPED: &str = "CROP HIDDEN LAYER";
const CANCELED: &str = "Word export canceled.";
const UNAVAILABLE: &str = "Word OCR language unavailable.";

#[test]
fn native_docx_recognizes_scans_without_an_intermediate_pdf() {
    let dir = unique_temp_dir();
    fs::create_dir_all(&dir).unwrap();
    let app = build_fixture_app(&dir);
    let state = app.state::<AppState>();
    fs::create_dir_all(&state.app_data_dir).unwrap();
    let source = dir.join("docx-scan-ocr-source.pdf");
    write_source(&state, &dir, &source);
    let original = fs::read(&source).unwrap();
    let opened = file::open_file(state.clone(), path_string(&source), None).unwrap();
    assert_eq!(opened.page_count, 5);
    let id = opened.doc_id;
    assert_source_layers(&state, &id);
    check_refusals(&state, &id, &dir);

    let available = ocr::inspect_ocr_availability(state.clone()).unwrap();
    let models = available.supported
        && ["swe", "eng"]
            .iter()
            .all(|model| available.languages.iter().any(|entry| entry == *model));
    let required = std::env::var("NINEHUNDREDPDF_REQUIRE_SWEDISH_OCR").as_deref() == Ok("1");
    assert!(
        !required || models,
        "Required direct Word OCR test needs swe and eng installed"
    );
    if models {
        check_cancel(&state, &id, &dir);
        check_completed(&state, &id, &dir);
        check_late_redaction(&state, &id, &dir);
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        check_writer(&dir, None);
    }
    assert!(fs::read(&source).unwrap() == original);
    file::close_document(state, id).unwrap();
    fs::remove_dir_all(dir).unwrap();
}

fn check_refusals(state: &tauri::State<'_, AppState>, id: &str, dir: &Path) {
    let output = dir.join("scan-ocr-refused.docx");
    let before = files_in(dir);
    assert_fixed_refusal(
        run_ocr(state, id, &output, false, MISSING, &new_job(|_, _| {})),
        UNAVAILABLE,
    );
    assert!(!output.exists() && files_in(dir) == before);

    let redaction = add_redaction(state, id);
    let refused = run_ocr(state, id, &output, true, LANGUAGE, &new_job(|_, _| {})).unwrap_err();
    assert!(refused.to_string().contains("redaction"));
    assert!(!output.exists() && files_in(dir) == before);
    annotate::delete_annotation(state.clone(), id.into(), redaction).unwrap();
}

fn add_redaction(state: &tauri::State<'_, AppState>, id: &str) -> String {
    annotate::create_annotation(
        state.clone(),
        id.into(),
        AnnotationInput {
            page_index: 0,
            annotation_type: AnnotationType::Redaction,
            color: None,
            bounds: AnnotationBounds {
                x: 40.,
                y: 145.,
                width: 100.,
                height: 28.,
            },
            content: None,
            status: None,
            stroke: None,
        },
    )
    .unwrap()
    .id
}

fn check_late_redaction(state: &tauri::State<'_, AppState>, id: &str, dir: &Path) {
    let output = dir.join("scan-ocr-late-redaction.docx");
    let existing = dir.join("docx-scan-ocr-default.docx");
    let existing_bytes = fs::read(&existing).unwrap();
    let before = files_in(dir);
    let mark = RefCell::new(None);
    let job = new_job(|completed, total| {
        if completed == 5 && total == 5 {
            assert!(mark.replace(Some(add_redaction(state, id))).is_none());
        }
    });
    let result = run_ocr(state, id, &output, false, LANGUAGE, &job);
    let redaction = mark
        .borrow_mut()
        .take()
        .expect("Final progress was not reported");
    assert!(
        matches!(result, Err(AppError::InvalidInput(message)) if message.contains("redaction"))
    );
    assert!(!output.exists() && files_in(dir) == before);
    assert!(fs::read(&existing).unwrap() == existing_bytes);
    annotate::delete_annotation(state.clone(), id.into(), redaction).unwrap();
}

fn check_cancel(state: &tauri::State<'_, AppState>, id: &str, dir: &Path) {
    let output = dir.join("scan-ocr-canceled.docx");
    let before = files_in(dir);
    let progress = RefCell::new(Vec::new());
    let job_id = uuid::Uuid::new_v4().to_string();
    let job = SearchablePdfJob::new(&job_id, |completed, total| {
        progress.borrow_mut().push((completed, total));
        if completed == 1 {
            assert!(ocr::cancel_ocr_searchable_pdf(job_id.clone()));
        }
    })
    .unwrap();
    assert_fixed_refusal(run_ocr(state, id, &output, false, LANGUAGE, &job), CANCELED);
    assert_eq!(*progress.borrow(), [(0, 5), (1, 5)]);
    assert!(!output.exists() && files_in(dir) == before);
}

fn check_completed(state: &tauri::State<'_, AppState>, id: &str, dir: &Path) {
    for (include_hidden, name) in [
        (false, "docx-scan-ocr-default.docx"),
        (true, "docx-scan-ocr-opt-in.docx"),
    ] {
        let output = dir.join(name);
        let mut expected_files = files_in(dir);
        expected_files.push(PathBuf::from(name));
        expected_files.sort();
        let progress = RefCell::new(Vec::new());
        let job = new_job(|completed, total| progress.borrow_mut().push((completed, total)));
        let result = run_ocr(state, id, &output, include_hidden, LANGUAGE, &job).unwrap();
        assert!(result.supported);
        assert!(result.output_path.as_deref() == Some(path_string(&output).as_str()));
        assert_eq!(
            (
                result.page_count,
                result.ocr_page_count,
                result.picture_count
            ),
            (5, 2, 0)
        );
        assert_eq!(
            result.pages_without_text,
            if include_hidden { 1 } else { 2 }
        );
        assert_eq!(
            *progress.borrow(),
            [(0, 5), (1, 5), (2, 5), (3, 5), (4, 5), (5, 5)]
        );
        assert_eq!(files_in(dir), expected_files);

        let docx = fs::read(&output).unwrap();
        let actual: Vec<_> = page_texts(&docx)
            .into_iter()
            .map(|text| text.split_whitespace().collect::<Vec<_>>().join(" "))
            .collect();
        let expected = vec![
            EXPECTED[0].join(" "),
            EXPECTED[1].join(" "),
            VISIBLE.into(),
            if include_hidden {
                HIDDEN.into()
            } else {
                String::new()
            },
            String::new(),
        ];
        assert_eq!(actual, expected);
        let mut excluded = vec!["GRÖNA PÄRON", CROPPED];
        if !include_hidden {
            excluded.push(HIDDEN);
        }
        visibility::assert_package_excludes(&docx, &excluded);

        let other_choice = run_ocr(
            state,
            id,
            &output,
            !include_hidden,
            LANGUAGE,
            &new_job(|_, _| {}),
        );
        assert!(other_choice.is_err());
        assert!(fs::read(&output).unwrap() == docx);
        assert_eq!(files_in(dir), expected_files);
    }
}

fn run_ocr(
    state: &tauri::State<'_, AppState>,
    id: &str,
    output: &Path,
    include_hidden: bool,
    language: &str,
    job: &SearchablePdfJob<'_>,
) -> AppResult<export::DocxExportResult> {
    export::export_pdf_to_docx_with_ocr(
        state.clone(),
        id.into(),
        path_string(output),
        include_hidden,
        language.into(),
        job,
    )
}

fn new_job<'a>(progress: impl Fn(u32, u32) + 'a) -> SearchablePdfJob<'a> {
    SearchablePdfJob::new(&uuid::Uuid::new_v4().to_string(), progress).unwrap()
}

fn assert_fixed_refusal(result: AppResult<export::DocxExportResult>, expected: &str) {
    let Err(AppError::InvalidInput(message)) = result else {
        panic!("Expected a fixed refusal for the synthetic Word export {expected}");
    };
    assert_eq!(message, expected);
}

fn files_in(dir: &Path) -> Vec<PathBuf> {
    let mut pending = vec![dir.to_owned()];
    let mut files = Vec::new();
    while let Some(folder) = pending.pop() {
        for entry in fs::read_dir(folder).unwrap() {
            let entry = entry.unwrap();
            let path = entry.path();
            if entry.file_type().unwrap().is_dir() {
                pending.push(path);
            } else {
                files.push(path.strip_prefix(dir).unwrap().to_owned());
            }
        }
    }
    files.sort();
    files
}

fn assert_source_layers(state: &tauri::State<'_, AppState>, id: &str) {
    let extract =
        |page_index| search::extract_page_text(state.clone(), id.into(), page_index).unwrap();
    for page in [0, 1, 4] {
        assert!(extract(page).trim().is_empty());
    }
    assert_eq!(extract(2).trim(), VISIBLE);
    assert!(extract(3).contains(HIDDEN));
}

fn write_source(state: &tauri::State<'_, AppState>, dir: &Path, source: &Path) {
    let print = dir.join("scan-ocr-print-layout.pdf");
    write_print_layout(&print);
    let printed = file::open_file(state.clone(), path_string(&print), None).unwrap();
    let mut pixels: Vec<_> = (0..3)
        .map(|page| {
            let png =
                render::render_page(state.clone(), printed.doc_id.clone(), page, 144.).unwrap();
            assert_eq!((png.width, png.height), (DISPLAY.0 * 2, DISPLAY.1 * 2));
            image::load_from_memory(&decode_standard(&png.data).unwrap())
                .unwrap()
                .to_rgb8()
        })
        .collect();
    file::close_document(state.clone(), printed.doc_id).unwrap();
    fs::remove_file(print).unwrap();
    pixels.push(pixels[2].clone());
    pixels.push(image::RgbImage::from_pixel(
        DISPLAY.0 * 2,
        DISPLAY.1 * 2,
        image::Rgb([255; 3]),
    ));
    write_scanned_fixture(source, pixels);

    let mut pdf = LopdfDocument::load(source).unwrap();
    let font = pdf.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding",
    });
    for (number, overlay) in [
        (3, format!("\nBT /F1 24 Tf 72 124 Td ({VISIBLE}) Tj ET\n")),
        (4, format!("\nq BT /F1 14 Tf 3 Tr 72 160 Td ({HIDDEN}) Tj ET Q\nq BT /F1 14 Tf 3 Tr 72 282 Td ({CROPPED}) Tj ET Q\n")),
    ] {
        let page = pdf.get_pages()[&number];
        let stream = pdf.get_page_contents(page)[0];
        let stream = pdf.get_object_mut(stream).unwrap().as_stream_mut().unwrap();
        let mut content = std::mem::take(&mut stream.content);
        content.extend_from_slice(overlay.as_bytes());
        stream.set_content(content);
        let page = pdf.get_dictionary_mut(page).unwrap();
        page.get_mut(b"Resources").unwrap().as_dict_mut().unwrap().set("Font", dictionary! { "F1" => font });
    }
    pdf.save(source).unwrap();
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn check_writer(dir: &Path, mode: Option<&str>) {
    if std::env::var("NINEHUNDREDPDF_CHECK_OUTPUTS").as_deref() != Ok("1") {
        return;
    }
    let checker =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/qa/check_docx_scan_ocr.py");
    let result = std::process::Command::new("python3")
        .arg("-B")
        .arg(checker)
        .arg(dir)
        .args(mode)
        .output()
        .unwrap();
    assert!(
        result.status.success(),
        "Independent scan-to-Word check failed\n{}{}",
        String::from_utf8_lossy(&result.stdout),
        String::from_utf8_lossy(&result.stderr)
    );
    print!("{}", String::from_utf8_lossy(&result.stdout));
}
