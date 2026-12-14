use super::*;
use lopdf::{dictionary, Dictionary, Object, Stream};

pub(super) fn run(state: tauri::State<'_, AppState>, dir: &Path, languages: &[String]) {
    let source = dir.join("ocr-mixed.pdf");
    write_mixed_scan(&source, &dir.join("ocr-input.png"));
    if std::env::var("NINEHUNDREDPDF_CHECK_LARGE_OCR").as_deref() == Ok("1") {
        run_large_scan(state.clone(), dir, &source);
    }
    let original = fs::read(&source).unwrap();
    let id = file::open_file(state.clone(), path_string(&source), None)
        .unwrap()
        .doc_id;
    let export = |pages: &[u32], lang: &str, path: &Path| {
        ocr::export_ocr_searchable_pdf(
            state.clone(),
            id.clone(),
            Some(pages.to_vec()),
            Some(lang.into()),
            Some(6),
            Some(path_string(path)),
        )
    };
    let other = dir.join("ocr-input.pdf");
    let other_bytes = fs::read(&other).unwrap();
    let other_tab = file::open_file(state.clone(), path_string(&other), None).unwrap();
    let alias = dir.join("ocr-alias.pdf");
    fs::hard_link(&source, &alias).unwrap();
    for path in [&source, &alias, &other] {
        assert!(export(&[1], "eng", path).is_err());
    }
    assert!(same_file::is_same_file(&source, &alias).unwrap());
    assert_eq!(fs::read(&other).unwrap(), other_bytes);
    file::close_document(state.clone(), other_tab.doc_id).unwrap();

    let kept = dir.join("ocr-unchanged.pdf");
    fs::write(&kept, b"prior output").unwrap();
    let missing = export(&[1], "eng+missing_model", &kept).unwrap();
    assert!(!missing.supported && missing.output_path.is_none());
    let existing = export(&[0], "eng", &kept).unwrap();
    assert!(existing.supported && existing.output_path.is_none());
    assert!(!existing.reason.is_empty());
    assert_eq!(fs::read(&kept).unwrap(), b"prior output");

    let copy = dir.join("ocr-searchable.pdf");
    let result = export(&[0, 1, 2, 3, 4], "eng", &copy).unwrap();
    assert!(result.supported, "{}", result.reason);
    assert_eq!(result.output_path, Some(path_string(&copy)));
    assert_eq!(fs::read(&source).unwrap(), original);
    assert!(
        search::search_document(state.clone(), id.clone(), "READING".into(), true)
            .unwrap()
            .is_empty()
    );

    let reopened = file::open_file(state.clone(), path_string(&copy), None).unwrap();
    assert_eq!(reopened.page_count, 6);
    let read =
        |index| search::extract_page_text(state.clone(), reopened.doc_id.clone(), index).unwrap();
    assert_eq!(read(0).trim(), "ON FILE");
    assert!(read(5).trim().is_empty(), "unselected scan gained text");
    let matches = search::search_document(
        state.clone(),
        reopened.doc_id.clone(),
        "READING".into(),
        true,
    )
    .unwrap();
    assert_eq!(matches.len(), 4);
    for (index, hit) in matches.iter().enumerate() {
        assert_eq!(hit.page_index, index as u32 + 1);
        assert_eq!(hit.bounds.len(), 1);
        let b = &hit.bounds[0];
        let (x, y) = (b.x + b.width / 2., b.y + b.height / 2.);
        assert!(
            (220.0..245.0).contains(&x) && (58.0..76.0).contains(&y),
            "search hit moved away from the visible word on page {}: {b:?}",
            hit.page_index + 1
        );
    }
    file::close_document(state.clone(), reopened.doc_id).unwrap();

    if languages.iter().any(|lang| lang == "swe") {
        let combined = dir.join("ocr-combined.pdf");
        let result = export(&[5], "eng+swe", &combined).unwrap();
        assert_eq!(result.output_path, Some(path_string(&combined)));
        let opened = file::open_file(state.clone(), path_string(&combined), None).unwrap();
        let hits =
            search::search_document(state.clone(), opened.doc_id.clone(), "READING".into(), true)
                .unwrap();
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].page_index, 5);
        file::close_document(state.clone(), opened.doc_id).unwrap();
    }

    let stale = dir.join("ocr-stale.pdf");
    fs::copy(dir.join("ocr-image-only.pdf"), &stale).unwrap();
    let stale_tab = file::open_file(state.clone(), path_string(&stale), None).unwrap();
    let replacement = dir.join("ocr-replacement.pdf");
    write_text_pdf(&replacement, &["Replacement"]);
    fs::rename(replacement, &stale).unwrap();
    let error = ocr::export_ocr_searchable_pdf(
        state.clone(),
        stale_tab.doc_id.clone(),
        None,
        None,
        None,
        Some(path_string(&kept)),
    )
    .unwrap_err();
    assert!(error.to_string().contains("changed on disk"));
    file::close_document(state.clone(), stale_tab.doc_id).unwrap();

    annotate::create_annotation(
        state.clone(),
        id.clone(),
        AnnotationInput {
            page_index: 1,
            annotation_type: AnnotationType::Redaction,
            color: None,
            bounds: AnnotationBounds {
                x: 72.,
                y: 58.,
                width: 100.,
                height: 20.,
            },
            content: None,
            status: None,
            stroke: None,
        },
    )
    .unwrap();
    let error = export(&[1], "eng", &kept).unwrap_err();
    assert!(error.to_string().contains("redaction"));
    assert_eq!(fs::read(&kept).unwrap(), b"prior output");
    assert_eq!(fs::read(&source).unwrap(), original);
    file::close_document(state, id).unwrap();
}

fn write_mixed_scan(path: &Path, raster: &Path) {
    // Keep an existing page with less text than the OCR analysis threshold.
    write_text_pdf(path, &["ON FILE"]);
    let mut pdf = LopdfDocument::load(path).unwrap();
    let first = pdf.get_pages()[&1];
    let parent = pdf
        .get_dictionary(first)
        .unwrap()
        .get(b"Parent")
        .unwrap()
        .as_reference()
        .unwrap();
    let mut kids = vec![Object::Reference(first)];
    // The top strip of the 144 dpi fixture contains all three printed words.
    let pixels = image::open(raster)
        .unwrap()
        .crop_imm(0, 0, 800, 260)
        .to_rgb8();
    let mut image = Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Image",
            "Width" => 800, "Height" => 260, "ColorSpace" => "DeviceRGB",
            "BitsPerComponent" => 8,
        },
        pixels.into_raw(),
    );
    image.compress().unwrap();
    let scan = pdf.add_object(image);
    // Apply the inverse rotation so every crop displays the same upright 400 x 130 strip.
    for (rotation, right, top, matrix) in [
        (0, 425, 167, "400 0 0 130 25 37"),
        (90, 155, 437, "0 400 -130 0 155 37"),
        (180, 425, 167, "-400 0 0 -130 425 167"),
        (270, 155, 437, "0 -400 130 0 25 437"),
        (0, 425, 167, "400 0 0 130 25 37"),
    ] {
        let stream = pdf.add_object(Stream::new(
            Dictionary::new(),
            format!("q {matrix} cm /Scan Do Q\n").into_bytes(),
        ));
        kids.push(Object::Reference(pdf.add_object(dictionary! {
            "Type" => "Page", "Parent" => parent, "Rotate" => rotation,
            "MediaBox" => vec![0.into(), 0.into(), 460.into(), 460.into()],
            "CropBox" => vec![25.into(), 37.into(), right.into(), top.into()],
            "Resources" => dictionary! { "XObject" => dictionary! { "Scan" => scan } },
            "Contents" => stream,
        })));
    }
    let pages = pdf.get_dictionary_mut(parent).unwrap();
    pages.set("Count", kids.len() as i64);
    pages.set("Kids", kids);
    pdf.save(path).unwrap();
}

// Repeat the four rotated pages with a shared image to exercise a long job
// without adding large fixtures or requiring 128 engine launches on every run.
fn run_large_scan(state: tauri::State<'_, AppState>, dir: &Path, sample: &Path) {
    let source = dir.join("ocr-long.pdf");
    let output = dir.join("ocr-long-copy.pdf");
    let mut pdf = LopdfDocument::load(sample).unwrap();
    let pages = pdf.get_pages();
    let parent = pdf
        .get_dictionary(pages[&2])
        .unwrap()
        .get(b"Parent")
        .unwrap()
        .as_reference()
        .unwrap();
    let mut kids = Vec::new();
    for index in 0..128 {
        let page = pdf.get_dictionary(pages[&(index % 4 + 2)]).unwrap().clone();
        kids.push(Object::Reference(pdf.add_object(page)));
    }
    let root = pdf.get_dictionary_mut(parent).unwrap();
    root.set("Count", 128);
    root.set("Kids", kids);
    pdf.prune_objects();
    pdf.save(&source).unwrap();
    let original = fs::read(&source).unwrap();
    let input = file::open_file(state.clone(), path_string(&source), None).unwrap();
    let result = ocr::export_ocr_searchable_pdf(
        state.clone(),
        input.doc_id.clone(),
        None,
        Some("eng".into()),
        Some(6),
        Some(path_string(&output)),
    )
    .unwrap();
    assert_eq!(result.output_path, Some(path_string(&output)));
    assert_eq!(fs::read(&source).unwrap(), original);
    let reopened = file::open_file(state.clone(), path_string(&output), None).unwrap();
    assert_eq!(reopened.page_count, 128);
    let hits = search::search_document(
        state.clone(),
        reopened.doc_id.clone(),
        "READING".into(),
        true,
    )
    .unwrap();
    assert_eq!(hits.len(), 128);
    for (index, hit) in hits.iter().enumerate() {
        assert_eq!(hit.page_index as usize, index);
    }
    file::close_document(state.clone(), reopened.doc_id).unwrap();
    file::close_document(state, input.doc_id).unwrap();
}
