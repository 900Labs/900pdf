use super::*;

const OCR_MARKERS: &[&str] = &["HIDDENOCRALPHA", "HIDDENOCRBRAVO"];
const FORBIDDEN: &[&str] = &[
    "CROPVISIBLEMARKER",
    "CROPHIDDENMARKER",
    "CROSSCROPMARKER",
    "TRANSPARENTMARKER",
    "CLIPMODEMARKER",
];
const VISIBLE_FIRST: &[u8] = b"BT /F1 15 Tf 1 0 0 1 55 340 Tm (Visible first paragraph.) Tj ET\n";
const VISIBLE_LAST: &[u8] = b"BT /F1 15 Tf 1 0 0 1 55 182 Tm (Visible final paragraph.) Tj ET\n";
const VISIBLE_THIRD: &[u8] = b"BT /F1 14 Tf 1 0 0 1 65 330 Tm (Visible final page.) Tj ET\n\
    q /StrokeOnly gs BT /F1 13 Tf 2 Tr 1 0 0 1 65 280 Tm (Stroke remains visible.) Tj ET Q\n";
const ALPHA: &[u8] = b"q BT /F1 13 Tf 3 Tr 1 0 0 1 55 265 Tm (HIDDENOCRALPHA) Tj ET Q\n";
const BRAVO: &[u8] = b"q BT /F1 13 Tf 3 Tr 1 0 0 1 65 310 Tm (HIDDENOCRBRAVO) Tj ET Q\n";
const DISALLOWED: &[u8] = b"BT /F1 12 Tf 1 0 0 1 55 445 Tm (CROPVISIBLEMARKER) Tj ET\n\
    q BT /F1 12 Tf 3 Tr 1 0 0 1 55 423 Tm (CROPHIDDENMARKER) Tj ET Q\n\
    q BT /F1 12 Tf 3 Tr 1 0 0 1 376 375 Tm (CROSSCROPMARKER) Tj ET Q\n\
    q /Transparent gs BT /F1 14 Tf 1 0 0 1 55 127 Tm (TRANSPARENTMARKER) Tj ET Q\n\
    q BT /F1 14 Tf 7 Tr 1 0 0 1 55 85 Tm (CLIPMODEMARKER) Tj ET Q\n";

#[test]
fn native_word_copies_default_to_visible_text() {
    let dir = unique_temp_dir();
    fs::create_dir_all(&dir).unwrap();
    let app = build_fixture_app(&dir);
    let state = app.state::<AppState>();
    let mixed = dir.join("docx-visibility-source.pdf");
    let first = [VISIBLE_FIRST, ALPHA, VISIBLE_LAST, DISALLOWED].concat();
    write_visibility_fixture(&mixed, &[(&first, 0), (BRAVO, 90), (VISIBLE_THIRD, 0)]);
    check_source_markers(
        &mixed,
        1,
        OCR_MARKERS.iter().take(1).chain(FORBIDDEN.iter()).copied(),
    );
    check_source_markers(&mixed, 2, [OCR_MARKERS[1]]);
    let original = fs::read(&mixed).unwrap();
    let id = open(&state, &mixed);

    let default_path = dir.join("docx-visibility-default.docx");
    let default =
        export::export_pdf_to_docx(state.clone(), id.clone(), path_string(&default_path)).unwrap();
    require_output(default, &default_path, 3, 1);
    let default_docx = fs::read(&default_path).unwrap();
    assert_eq!(
        page_texts(&default_docx),
        [
            "Visible first paragraph. Visible final paragraph.",
            "",
            "Visible final page. Stroke remains visible."
        ]
    );
    let private: Vec<_> = OCR_MARKERS.iter().chain(FORBIDDEN).copied().collect();
    assert_package_excludes(&default_docx, &private);

    let explicit_default = dir.join("docx-visibility-explicit-default.docx");
    require_output(
        export(&state, &id, &explicit_default, false).unwrap(),
        &explicit_default,
        3,
        1,
    );
    let explicit_docx = fs::read(&explicit_default).unwrap();
    assert_eq!(page_texts(&explicit_docx), page_texts(&default_docx));
    assert_package_excludes(&explicit_docx, &private);

    let opt_in = dir.join("docx-visibility-opt-in.docx");
    require_output(export(&state, &id, &opt_in, true).unwrap(), &opt_in, 3, 0);
    let included_docx = fs::read(&opt_in).unwrap();
    assert_eq!(
        page_texts(&included_docx),
        [
            "Visible first paragraph. HIDDENOCRALPHA Visible final paragraph.",
            "HIDDENOCRBRAVO",
            "Visible final page. Stroke remains visible.",
        ]
    );
    assert_package_excludes(&included_docx, FORBIDDEN);
    assert!(export(&state, &id, &default_path, true).is_err());
    assert!(fs::read(&default_path).unwrap() == default_docx);

    let redaction = annotate::create_annotation(
        state.clone(),
        id.clone(),
        AnnotationInput {
            page_index: 1,
            annotation_type: AnnotationType::Redaction,
            color: None,
            bounds: AnnotationBounds {
                x: 70.,
                y: 180.,
                width: 90.,
                height: 25.,
            },
            content: None,
            status: None,
            stroke: None,
        },
    )
    .unwrap();
    let refused = dir.join("docx-visibility-redaction-refused.docx");
    assert!(export(&state, &id, &refused, true)
        .unwrap_err()
        .to_string()
        .contains("redaction"));
    assert!(!refused.exists());
    annotate::delete_annotation(state.clone(), id.clone(), redaction.id).unwrap();
    assert!(fs::read(&mixed).unwrap() == original);
    file::close_document(state.clone(), id).unwrap();

    check_hidden_only(&state, &dir);
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    run_independent_check(&dir);
    fs::remove_dir_all(dir).unwrap();
}

fn check_hidden_only(state: &tauri::State<'_, AppState>, dir: &Path) {
    let hidden = dir.join("docx-visibility-hidden-only.pdf");
    let content = [BRAVO, DISALLOWED].concat();
    write_visibility_fixture(&hidden, &[(&content, 0)]);
    let original = fs::read(&hidden).unwrap();
    let id = open(state, &hidden);
    let missing = dir.join("docx-visibility-needs-opt-in.docx");
    let before = directory_names(dir);
    let default =
        export::export_pdf_to_docx(state.clone(), id.clone(), path_string(&missing)).unwrap();
    assert!(default.reason.contains("invisible layers"));
    require_no_output(default, &missing);
    assert_eq!(directory_names(dir), before);

    let output = dir.join("docx-visibility-hidden-only.docx");
    require_output(export(state, &id, &output, true).unwrap(), &output, 1, 0);
    let docx = fs::read(&output).unwrap();
    assert_eq!(page_texts(&docx), ["HIDDENOCRBRAVO"]);
    assert_package_excludes(&docx, FORBIDDEN);
    assert!(fs::read(&hidden).unwrap() == original);
    file::close_document(state.clone(), id).unwrap();

    let forbidden = dir.join("docx-visibility-forbidden-only.pdf");
    write_visibility_fixture(&forbidden, &[(DISALLOWED, 0)]);
    let id = open(state, &forbidden);
    let before = directory_names(dir);
    for include_hidden in [false, true] {
        require_no_output(
            export(state, &id, &missing, include_hidden).unwrap(),
            &missing,
        );
        assert_eq!(directory_names(dir), before);
    }
    file::close_document(state.clone(), id).unwrap();
}

fn require_output(
    result: export::DocxExportResult,
    path: &Path,
    pages: u32,
    pages_without_text: u32,
) {
    assert!(result.supported, "{}", result.reason);
    assert_eq!(result.output_path, Some(path_string(path)));
    assert_eq!(result.page_count, pages);
    assert_eq!(result.pages_without_text, pages_without_text);
    assert_eq!(result.picture_count, 0);
}

fn require_no_output(result: export::DocxExportResult, path: &Path) {
    assert!(!result.supported && result.output_path.is_none());
    assert!(!result.reason.is_empty());
    assert_eq!(result.page_count, 1);
    assert_eq!(result.pages_without_text, 1);
    assert_eq!(result.picture_count, 0);
    assert!(!path.exists());
}

fn open(state: &tauri::State<'_, AppState>, path: &Path) -> String {
    file::open_file(state.clone(), path_string(path), None)
        .expect("open synthetic visibility fixture")
        .doc_id
}

fn export(
    state: &tauri::State<'_, AppState>,
    id: &str,
    path: &Path,
    include_hidden: bool,
) -> AppResult<export::DocxExportResult> {
    export::export_pdf_to_docx_with_options(
        state.clone(),
        id.into(),
        path_string(path),
        include_hidden,
    )
}

fn directory_names(dir: &Path) -> Vec<std::ffi::OsString> {
    let mut entries: Vec<_> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    entries.sort();
    entries
}

pub(super) fn assert_package_excludes(docx: &[u8], markers: &[&str]) {
    for marker in markers {
        assert!(
            !docx
                .windows(marker.len())
                .any(|window| window == marker.as_bytes()),
            "Unexpected synthetic marker {marker} in raw DOCX bytes"
        );
    }
    let mut archive = zip::ZipArchive::new(Cursor::new(docx)).unwrap();
    assert!(archive.comment().is_empty());
    for index in 0..archive.len() {
        let mut part = archive.by_index(index).unwrap();
        assert!(part.comment().is_empty() && part.extra_data().is_none_or(|data| data.is_empty()));
        let mut bytes = Vec::new();
        part.read_to_end(&mut bytes).unwrap();
        let name = part.name().unwrap();
        for marker in markers {
            assert!(!name.contains(marker));
            assert!(
                !bytes
                    .windows(marker.len())
                    .any(|window| window == marker.as_bytes()),
                "Unexpected synthetic marker {marker} in {name}"
            );
        }
    }
}

fn check_source_markers<'a>(path: &Path, page: u32, markers: impl IntoIterator<Item = &'a str>) {
    let pdf = LopdfDocument::load(path).unwrap();
    let content = pdf.get_page_content(pdf.get_pages()[&page]);
    let operations = Content::decode(&content).unwrap().operations;
    for marker in markers {
        assert!(
            operations.iter().any(|operation| {
                operation.operator == "Tj"
                    && operation.operands[0].as_str().ok() == Some(marker.as_bytes())
            }),
            "Missing source fixture marker {marker}"
        );
    }
}

fn write_visibility_fixture(path: &Path, page_data: &[(&[u8], i32)]) {
    let mut pdf = LopdfDocument::with_version("1.5");
    let pages = pdf.new_object_id();
    let font = pdf.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding",
    });
    let transparent = pdf.add_object(dictionary! { "Type" => "ExtGState", "CA" => 0, "ca" => 0 });
    let stroke_only = pdf.add_object(dictionary! { "Type" => "ExtGState", "CA" => 1, "ca" => 0 });
    let mut kids = Vec::new();
    for &(stream, rotation) in page_data {
        let contents = pdf.add_object(Stream::new(Dictionary::new(), stream.to_vec()));
        kids.push(Object::Reference(pdf.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages, "Rotate" => rotation, "Contents" => contents,
        })));
    }
    pdf.objects.insert(pages, Object::Dictionary(dictionary! {
        "Type" => "Pages", "Count" => kids.len() as i64, "Kids" => kids,
        "MediaBox" => vec![0.into(), 0.into(), 530.into(), 470.into()],
        "CropBox" => vec![35.into(), 30.into(), 380.into(), 405.into()],
        "Resources" => dictionary! {
            "Font" => dictionary! { "F1" => font },
            "ExtGState" => dictionary! { "Transparent" => transparent, "StrokeOnly" => stroke_only },
        },
    }));
    let root = pdf.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    pdf.trailer.set("Root", root);
    pdf.save(path).unwrap();
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn run_independent_check(dir: &Path) {
    if std::env::var("NINEHUNDREDPDF_CHECK_OUTPUTS").as_deref() != Ok("1") {
        return;
    }
    let checker = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/qa/check_docx.py");
    let output = std::process::Command::new("python3")
        .arg("-B")
        .arg(checker)
        .arg("--visibility-only")
        .arg(dir)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "Independent Word visibility check failed\n{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    print!("{}", String::from_utf8_lossy(&output.stdout));
}
