use super::*;
use lopdf::{dictionary, Dictionary, Object, Stream};

const PAGES: [u32; 5] = [0, 1, 2, 3, 4];

pub(super) fn run(state: tauri::State<'_, AppState>, dir: &Path) {
    let source = dir.join("ocr-mixed-opt-in-source.pdf");
    let first = dir.join("ocr-mixed-opt-in-copy.pdf");
    let second = dir.join("ocr-mixed-opt-in-second.pdf");
    let refused = dir.join("ocr-mixed-opt-in-refused.pdf");
    write_fixture(&source, &dir.join("ocr-input.png"));
    let original = fs::read(&source).unwrap();
    let open = |path: &Path| file::open_file(state.clone(), path_string(path), None).unwrap();
    let input = open(&source);
    assert_eq!(input.page_count as usize, PAGES.len());

    let skipped = ocr::export_ocr_searchable_pdf(
        state.clone(),
        input.doc_id.clone(),
        None,
        Some("eng".into()),
        Some(6),
        Some(path_string(&refused)),
    )
    .unwrap();
    assert!(skipped.supported && skipped.output_path.is_none());
    assert!(!refused.exists());
    check_page_text(state.clone(), &input.doc_id, &[]);
    let anchors = ["NATIVE HEADING", "NATIVE FOOTER"]
        .map(|term| locations(state.clone(), &input.doc_id, term, &PAGES));
    let before = PAGES.map(|index| pixels(state.clone(), &input.doc_id, index));

    let selected = &PAGES[..4];
    let result = export_mixed(state.clone(), &input.doc_id, Some(selected), &first, None).unwrap();
    assert_eq!(
        result.output_path,
        Some(path_string(&first)),
        "{}",
        result.reason
    );
    let first_tab = open(&first);
    assert_eq!(first_tab.page_count, input.page_count);
    check_page_text(state.clone(), &first_tab.doc_id, selected);

    // The second pass sees invisible OCR on four pages and new scan ink on the fifth.
    let result = export_mixed(state.clone(), &first_tab.doc_id, None, &second, None).unwrap();
    assert_eq!(
        result.output_path,
        Some(path_string(&second)),
        "{}",
        result.reason
    );
    let second_tab = open(&second);
    assert_eq!(second_tab.page_count, input.page_count);
    check_page_text(state.clone(), &second_tab.doc_id, &PAGES);

    for (doc, expected) in [
        (&first_tab.doc_id, selected),
        (&second_tab.doc_id, PAGES.as_slice()),
    ] {
        let current = ["NATIVE HEADING", "NATIVE FOOTER"]
            .map(|term| locations(state.clone(), doc, term, &PAGES));
        assert_eq!(current, anchors, "selectable heading or footer moved");
        for (index, original_pixels) in PAGES.into_iter().zip(&before) {
            assert!(
                pixels(state.clone(), doc, index) == *original_pixels,
                "OCR changed the visible page at index {index}"
            );
        }
        for word in ["OFFLINE", "READING", "TEST"] {
            let found = locations(state.clone(), doc, word, expected);
            assert!(
                found
                    .iter()
                    .all(|bounds| (102.0..123.0).contains(&(bounds[1] + bounds[3] / 2.))),
                "OCR word moved away from its raster line: {word} {found:?}"
            );
        }
    }
    let unchanged = export_mixed(state.clone(), &second_tab.doc_id, None, &refused, None).unwrap();
    assert!(unchanged.supported && !unchanged.canceled && unchanged.output_path.is_none());
    assert!(!refused.exists());
    file::close_document(state.clone(), second_tab.doc_id).unwrap();
    file::close_document(state.clone(), first_tab.doc_id).unwrap();

    let kept = dir.join("ocr-mixed-opt-in-kept.pdf");
    fs::write(&kept, b"prior mixed OCR output").unwrap();
    let job_id = uuid::Uuid::new_v4().to_string();
    let job = ocr::SearchablePdfJob::new(&job_id, |completed, total| {
        assert_eq!(total, 2);
        if completed == 1 {
            assert!(ocr::cancel_ocr_searchable_pdf(job_id.clone()));
        }
    })
    .unwrap();
    let canceled = export_mixed(
        state.clone(),
        &input.doc_id,
        Some(&PAGES[..2]),
        &kept,
        Some(&job),
    )
    .unwrap();
    assert!(canceled.canceled && canceled.output_path.is_none());
    assert_eq!(fs::read(&kept).unwrap(), b"prior mixed OCR output");
    assert!(fs::read_dir(state.app_data_dir.join("ocr"))
        .unwrap()
        .next()
        .is_none());

    let stale = dir.join("ocr-mixed-opt-in-stale.pdf");
    let replacement = dir.join("ocr-mixed-opt-in-replacement.pdf");
    fs::copy(&source, &stale).unwrap();
    let stale_tab = open(&stale);
    write_text_pdf(&replacement, &["Replacement"]);
    let replacement_bytes = fs::read(&replacement).unwrap();
    fs::rename(replacement, &stale).unwrap();
    let error = export_mixed(state.clone(), &stale_tab.doc_id, None, &refused, None).unwrap_err();
    assert!(error.to_string().contains("changed on disk"));
    assert_eq!(fs::read(&stale).unwrap(), replacement_bytes);
    file::close_document(state.clone(), stale_tab.doc_id).unwrap();

    // Refuse to copy a PDF with a pending redaction even on its unselected page.
    annotate::create_annotation(
        state.clone(),
        input.doc_id.clone(),
        AnnotationInput {
            page_index: 4,
            annotation_type: AnnotationType::Redaction,
            color: None,
            bounds: AnnotationBounds {
                x: 70.,
                y: 120.,
                width: 110.,
                height: 24.,
            },
            content: None,
            status: None,
            stroke: None,
        },
    )
    .unwrap();
    let error =
        export_mixed(state.clone(), &input.doc_id, Some(selected), &refused, None).unwrap_err();
    assert!(error.to_string().contains("redaction"));
    assert!(!refused.exists());
    assert_eq!(fs::read(&source).unwrap(), original);
    file::close_document(state, input.doc_id).unwrap();
}

fn export_mixed(
    state: tauri::State<'_, AppState>,
    doc: &str,
    pages: Option<&[u32]>,
    path: &Path,
    job: Option<&ocr::SearchablePdfJob<'_>>,
) -> AppResult<ocr::OcrSearchablePdfResult> {
    ocr::export_ocr_searchable_pdf_with_options(
        state,
        doc.into(),
        pages.map(<[u32]>::to_vec),
        Some("eng".into()),
        None,
        Some(path_string(path)),
        ocr::SearchablePdfOptions {
            mixed_pages: true,
            job,
        },
    )
}

fn check_page_text(state: tauri::State<'_, AppState>, doc: &str, recognized: &[u32]) {
    for index in PAGES {
        // Inspect visible glyphs. The plain-text API's bounded extraction can
        // omit characters outside its raw-origin rectangle on rotated crops.
        let layer = search::extract_page_text_layer(state.clone(), doc.into(), index).unwrap();
        let mut glyphs = layer
            .spans
            .iter()
            .flat_map(|span| span.text.chars())
            .filter(|ch| !ch.is_whitespace())
            .collect::<Vec<_>>();
        let mut expected = "NATIVEHEADINGNATIVEFOOTER".chars().collect::<Vec<_>>();
        if recognized.contains(&index) {
            expected.extend("OFFLINEREADINGTEST".chars());
        }
        glyphs.sort_unstable();
        expected.sort_unstable();
        assert_eq!(
            glyphs,
            expected,
            "page {} gained or lost searchable glyphs",
            index + 1
        );
    }
}

fn locations(
    state: tauri::State<'_, AppState>,
    doc: &str,
    word: &str,
    pages: &[u32],
) -> Vec<[f32; 4]> {
    let results = search::search_document(state, doc.into(), word.into(), true).unwrap();
    assert_eq!(
        results.iter().map(|r| r.page_index).collect::<Vec<_>>(),
        pages,
        "{word}"
    );
    results
        .iter()
        .map(|result| {
            assert_eq!(
                result.bounds.len(),
                1,
                "duplicate {word} on page {}",
                result.page_index + 1
            );
            let b = &result.bounds[0];
            [b.x, b.y, b.width, b.height]
        })
        .collect()
}

fn pixels(state: tauri::State<'_, AppState>, doc: &str, index: u32) -> String {
    let page = render::render_page(state, doc.into(), index, 72.).unwrap();
    assert_eq!((page.width, page.height), (400, 230));
    page.data
}

fn write_fixture(path: &Path, raster: &Path) {
    let mut pdf = LopdfDocument::with_version("1.5");
    let pages = pdf.new_object_id();
    let scan = searchable_ocr::add_scan_strip(&mut pdf, raster);
    let font = pdf.add_object(
        dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" },
    );
    let mut kids = Vec::new();
    for (rotation, right, top, matrix) in [
        (0, 425, 267, "1 0 0 1 25 37"),
        (90, 255, 437, "0 1 -1 0 255 37"),
        (180, 425, 267, "-1 0 0 -1 425 267"),
        (270, 255, 437, "0 -1 1 0 25 437"),
        (0, 425, 267, "1 0 0 1 25 37"),
    ] {
        let stream = pdf.add_object(Stream::new(
            Dictionary::new(),
            format!(
                "q {matrix} cm\nq 400 0 0 130 0 45 cm /Scan Do Q\n0 g\n\
                 BT /F1 18 Tf 42 195 Td (NATIVE HEADING) Tj ET\n\
                 BT /F1 15 Tf 42 22 Td (NATIVE FOOTER) Tj ET\nQ\n"
            )
            .into_bytes(),
        ));
        kids.push(Object::Reference(pdf.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages, "Rotate" => rotation,
            "MediaBox" => vec![0.into(), 0.into(), 460.into(), 460.into()],
            "CropBox" => vec![25.into(), 37.into(), right.into(), top.into()],
            "Resources" => dictionary! { "XObject" => dictionary! { "Scan" => scan }, "Font" => dictionary! { "F1" => font } },
            "Contents" => stream,
        })));
    }
    pdf.objects.insert(
        pages,
        Object::Dictionary(
            dictionary! { "Type" => "Pages", "Count" => kids.len() as i64, "Kids" => kids },
        ),
    );
    let catalog = pdf.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    pdf.trailer.set("Root", catalog);
    pdf.save(path).unwrap();
}
