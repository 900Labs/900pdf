use super::*;

const BODY: &str = "OFFLINE READING TEST";
const NEARBY: &str = "NEARBY WORD";
const MIXED_HIDDEN: &str = "HIDDEN TEXT LAYER";
const MIXED_CROPPED: &str = "CROP HIDDEN MARKER";

#[test]
fn native_docx_recognizes_mixed_pages_only_when_requested() {
    let dir = unique_temp_dir();
    fs::create_dir_all(&dir).unwrap();
    let app = build_fixture_app(&dir);
    let state = app.state::<AppState>();
    let availability = ocr::inspect_ocr_availability(state.clone()).unwrap();
    if !availability.supported || !availability.languages.iter().any(|model| model == "eng") {
        assert_ne!(
            std::env::var("NINEHUNDREDPDF_REQUIRE_ENGLISH_OCR").as_deref(),
            Ok("1"),
            "The required mixed Word OCR test needs English data"
        );
        fs::remove_dir_all(dir).unwrap();
        return;
    }
    fs::create_dir_all(&state.app_data_dir).unwrap();
    let source = dir.join("docx-mixed-ocr-source.pdf");
    write_mixed_source(&state, &dir, &source);
    let original = fs::read(&source).unwrap();
    let opened = file::open_file(state.clone(), path_string(&source), None).unwrap();
    assert_eq!(opened.page_count, 3);
    let id = opened.doc_id;
    for (text, pages) in [(BODY, &[][..]), (NEARBY, &[][..]), (MIXED_HIDDEN, &[1][..])] {
        let hits = search::search_document(state.clone(), id.clone(), text.into(), true).unwrap();
        let indices: Vec<_> = hits
            .iter()
            .flat_map(|hit| std::iter::repeat_n(hit.page_index, hit.bounds.len()))
            .collect();
        assert_eq!(indices, pages, "Invalid source text for {text}");
    }

    let unmasked = ocr::ocr_page_text(
        state.clone(),
        id.clone(),
        1,
        Some("eng".into()),
        Some(6),
        Some(200.),
    )
    .unwrap();
    let ink = unmasked
        .text
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    for line in [BODY, NEARBY, MIXED_HIDDEN] {
        assert!(ink.contains(line), "Unmasked OCR failed to read {line}");
    }

    check_mixed_guards(&state, &id, &dir);

    let scan_only = dir.join("docx-mixed-ocr-scan-only.docx");
    let result = run_ocr(&state, &id, &scan_only, false, "eng", &new_job(|_, _| {})).unwrap();
    assert!(result.supported);
    assert_eq!(result.ocr_page_count, 0);
    let docx = fs::read(&scan_only).unwrap();
    assert_eq!(
        normalized_pages(&docx),
        [
            "SECTION ALPHA FOOTER ALPHA",
            "SECTION BETA FOOTER BETA",
            "ORDINARY RECORD"
        ]
    );
    visibility::assert_package_excludes(&docx, &[BODY, NEARBY, MIXED_HIDDEN, MIXED_CROPPED]);

    for (include_hidden, name) in [
        (false, "docx-mixed-ocr-default.docx"),
        (true, "docx-mixed-ocr-opt-in.docx"),
    ] {
        let output = dir.join(name);
        let mut files = files_in(&dir);
        files.push(PathBuf::from(name));
        files.sort();
        let progress = RefCell::new(Vec::new());
        let job = new_job(|completed, total| progress.borrow_mut().push((completed, total)));
        let result = run_mixed(&state, &id, &output, include_hidden, &job).unwrap();
        assert!(result.supported);
        assert!(result.output_path.as_deref() == Some(path_string(&output).as_str()));
        assert_eq!(
            (
                result.page_count,
                result.ocr_page_count,
                result.pages_without_text
            ),
            (3, 2, 0)
        );
        assert_eq!(*progress.borrow(), [(0, 3), (1, 3), (2, 3), (3, 3)]);
        let docx = fs::read(&output).unwrap();
        let beta = if include_hidden {
            "SECTION BETA OFFLINE READING TEST NEARBY WORD HIDDEN TEXT LAYER FOOTER BETA"
        } else {
            "SECTION BETA OFFLINE READING TEST NEARBY WORD FOOTER BETA"
        };
        assert_eq!(
            normalized_pages(&docx),
            [
                "SECTION ALPHA OFFLINE READING TEST FOOTER ALPHA",
                beta,
                "ORDINARY RECORD"
            ]
        );
        let mut excluded = vec![MIXED_CROPPED];
        if !include_hidden {
            excluded.push(MIXED_HIDDEN);
        }
        visibility::assert_package_excludes(&docx, &excluded);

        assert!(run_mixed(&state, &id, &output, !include_hidden, &new_job(|_, _| {})).is_err());
        assert!(fs::read(&output).unwrap() == docx);
        assert_eq!(files_in(&dir), files);
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    check_writer(&dir, Some("--mixed-only"));
    assert!(fs::read(&source).unwrap() == original);
    file::close_document(state, id).unwrap();
    fs::remove_dir_all(dir).unwrap();
}

fn normalized_pages(docx: &[u8]) -> Vec<String> {
    page_texts(docx)
        .into_iter()
        .map(|page| page.split_whitespace().collect::<Vec<_>>().join(" "))
        .collect()
}

fn run_mixed(
    state: &tauri::State<'_, AppState>,
    id: &str,
    output: &Path,
    include_hidden: bool,
    job: &SearchablePdfJob<'_>,
) -> AppResult<export::DocxExportResult> {
    export::export_pdf_to_docx_with_mixed_ocr(
        state.clone(),
        id.into(),
        path_string(output),
        include_hidden,
        "eng".into(),
        job,
    )
}

fn check_mixed_guards(state: &tauri::State<'_, AppState>, id: &str, dir: &Path) {
    let output = dir.join("docx-mixed-ocr-refused.docx");
    let before = files_in(dir);

    let mark = add_redaction(state, id);
    let error = run_mixed(state, id, &output, true, &new_job(|_, _| {})).unwrap_err();
    assert!(matches!(error, AppError::InvalidInput(message) if message.contains("redaction")));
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
    assert_fixed_refusal(run_mixed(state, id, &output, false, &job), CANCELED);
    assert_eq!(*progress.borrow(), [(0, 3), (1, 3)]);
    assert!(!output.exists() && files_in(dir) == before);
}

fn write_mixed_source(state: &tauri::State<'_, AppState>, dir: &Path, destination: &Path) {
    let mut pdf = LopdfDocument::with_version("1.5");
    let scans = add_printed_scans(state, dir, &mut pdf);
    let pages = pdf.new_object_id();
    let font = pdf.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
    });
    let mut kids = Vec::new();
    for (rotation, right, top, matrix, heading, footer, hidden) in [
        (
            90,
            255,
            437,
            "0 1 -1 0 255 37",
            "SECTION ALPHA",
            "FOOTER ALPHA",
            false,
        ),
        (
            270,
            255,
            437,
            "0 -1 1 0 25 437",
            "SECTION BETA",
            "FOOTER BETA",
            true,
        ),
        (0, 425, 267, "1 0 0 1 25 37", "ORDINARY RECORD", "", false),
    ] {
        let mut resources = dictionary! { "Font" => dictionary! { "F1" => font } };
        let mut content = format!("q {matrix} cm\n0 g\nBT /F1 18 Tf 42 195 Td ({heading}) Tj ET\n");
        if !footer.is_empty() {
            resources.set(
                "XObject",
                dictionary! { "Scan" => scans[usize::from(hidden)] },
            );
            content.push_str(&format!(
                "BT /F1 15 Tf 42 22 Td ({footer}) Tj ET\nq 400 0 0 130 0 45 cm /Scan Do Q\n"
            ));
        }
        if hidden {
            content.push_str(&format!(
                "BT /F1 18 Tf 3 Tr 42 76 Td ({MIXED_HIDDEN} ) Tj ET\n\
                 BT /F1 14 Tf 3 Tr 42 238 Td ({MIXED_CROPPED}) Tj ET\n"
            ));
        }
        content.push_str("Q\n");
        let stream = pdf.add_object(Stream::new(Dictionary::new(), content.into_bytes()));
        kids.push(Object::Reference(pdf.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages, "Rotate" => rotation,
            "MediaBox" => vec![0.into(), 0.into(), 460.into(), 460.into()],
            "CropBox" => vec![25.into(), 37.into(), right.into(), top.into()],
            "Resources" => resources, "Contents" => stream,
        })));
    }
    let catalog = pdf.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    pdf.objects.insert(
        pages,
        Object::Dictionary(
            dictionary! { "Type" => "Pages", "Count" => kids.len() as i64, "Kids" => kids },
        ),
    );
    pdf.trailer.set("Root", catalog);
    pdf.save(destination).unwrap();
}

fn add_printed_scans(
    state: &tauri::State<'_, AppState>,
    dir: &Path,
    pdf: &mut LopdfDocument,
) -> [lopdf::ObjectId; 2] {
    let print = dir.join("mixed-ocr-print.pdf");
    write_sized_text_pdf(&print, &["", ""], 400, 130);
    let mut printed = LopdfDocument::load(&print).unwrap();
    for (number, page) in printed.get_pages() {
        let stream = printed.get_page_contents(page)[0];
        let mut ink = format!("BT /F1 24 Tf 72 91 Td ({BODY}) Tj ET\n");
        if number == 2 {
            // The scan is placed at y=45. The invisible layer matches the
            // printed baseline at y=76, leaving the nearby scanned line intact.
            ink.push_str(&format!(
                "BT /F1 18 Tf 42 54 Td ({NEARBY}) Tj ET\n\
                 BT /F1 18 Tf 42 31 Td ({MIXED_HIDDEN} ) Tj ET\n"
            ));
        }
        printed
            .get_object_mut(stream)
            .unwrap()
            .as_stream_mut()
            .unwrap()
            .set_content(ink.into_bytes());
    }
    printed.save(&print).unwrap();
    let opened = file::open_file(state.clone(), path_string(&print), None).unwrap();
    let scans = [0, 1].map(|index| {
        let raster = dir.join(format!("mixed-ocr-print-{index}.png"));
        export::export_page_as_image(
            state.clone(),
            opened.doc_id.clone(),
            index,
            "png".into(),
            144.0,
            path_string(&raster),
        )
        .unwrap();
        let image = searchable_ocr::add_scan_strip(pdf, &raster);
        fs::remove_file(raster).unwrap();
        image
    });
    file::close_document(state.clone(), opened.doc_id).unwrap();
    fs::remove_file(print).unwrap();
    scans
}
