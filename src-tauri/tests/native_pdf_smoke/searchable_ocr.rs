use super::*;
use lopdf::{dictionary, Dictionary, Object, Stream};
use std::cell::{Cell, RefCell};
use std::sync::mpsc;
use std::time::Duration;

const LARGE_SCAN_PAGE_COUNT: u32 = 128;

pub(super) fn run(state: tauri::State<'_, AppState>, dir: &Path, languages: &[String]) {
    let source = dir.join("ocr-mixed.pdf");
    write_mixed_scan(&source, &dir.join("ocr-input.png"));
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

    check_canceled_export(state.clone(), &id, dir);
    check_destination_opened_during_export(state.clone(), &id, dir);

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

fn check_canceled_export(state: tauri::State<'_, AppState>, id: &str, dir: &Path) {
    let destination_dir = dir.join("ocr-canceled");
    fs::create_dir(&destination_dir).unwrap();
    let destination = destination_dir.join("preserve.pdf");
    fs::write(&destination, b"prior output").unwrap();

    let job_id = uuid::Uuid::new_v4().to_string();
    let progress = RefCell::new(Vec::new());
    let job = ocr::SearchablePdfJob::new(&job_id, |completed, total| {
        progress.borrow_mut().push((completed, total));
        // Progress includes the page with existing text and the first scanned page.
        if completed == 2 {
            assert!(ocr::cancel_ocr_searchable_pdf(job_id.clone()));
        }
    })
    .unwrap();
    let result = ocr::export_ocr_searchable_pdf_with_job(
        state.clone(),
        id.into(),
        Some(vec![0, 1, 2]),
        Some("eng".into()),
        Some(6),
        Some(path_string(&destination)),
        &job,
    )
    .unwrap();
    assert!(result.canceled && result.output_path.is_none());
    assert_eq!(*progress.borrow(), [(0, 3), (1, 3), (2, 3)]);
    assert_eq!(fs::read(&destination).unwrap(), b"prior output");
    assert_eq!(fs::read_dir(destination_dir).unwrap().count(), 1);
    assert!(fs::read_dir(state.app_data_dir.join("ocr"))
        .unwrap()
        .next()
        .is_none());
}

fn check_destination_opened_during_export(state: tauri::State<'_, AppState>, id: &str, dir: &Path) {
    let destination = dir.join("ocr-opened-during-export.pdf");
    write_text_pdf(&destination, &["Open destination"]);
    let original = fs::read(&destination).unwrap();
    let job_id = uuid::Uuid::new_v4().to_string();

    std::thread::scope(|scope| {
        let (start_open, wait_to_open) = mpsc::channel();
        let (finished_open, wait_for_open) = mpsc::channel();
        let opening_state = state.clone();
        let destination_path = path_string(&destination);
        let opener = scope.spawn(move || {
            wait_to_open.recv().unwrap();
            let opened = file::open_file(opening_state, destination_path, None);
            let _ = finished_open.send(());
            opened
        });
        let opened_during_export = Cell::new(false);
        let job = ocr::SearchablePdfJob::new(&job_id, |completed, _| {
            if completed == 0 {
                start_open.send(()).unwrap();
                let ready = wait_for_open.recv_timeout(Duration::from_secs(5)).is_ok();
                opened_during_export.set(ready);
                if !ready {
                    // Release the worker if a regression holds the file lock during OCR.
                    assert!(ocr::cancel_ocr_searchable_pdf(job_id.clone()));
                }
            }
        })
        .unwrap();
        let result = ocr::export_ocr_searchable_pdf_with_job(
            state.clone(),
            id.into(),
            Some(vec![1]),
            Some("eng".into()),
            Some(6),
            Some(path_string(&destination)),
            &job,
        );
        drop(job);
        drop(start_open);
        let tab = opener.join().unwrap().unwrap();
        file::close_document(state.clone(), tab.doc_id).unwrap();
        assert!(opened_during_export.get(), "opening a PDF blocked on OCR");
        assert!(result.unwrap_err().to_string().contains("open PDF"));
    });
    assert_eq!(fs::read(&destination).unwrap(), original);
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
    let scan = add_scan_strip(&mut pdf, raster);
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

pub(super) fn add_scan_strip(pdf: &mut LopdfDocument, raster: &Path) -> lopdf::ObjectId {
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
    pdf.add_object(image)
}

pub(super) fn run_large_scan(state: tauri::State<'_, AppState>, dir: &Path) {
    let availability = ocr::inspect_ocr_availability(state.clone()).unwrap();
    assert!(
        availability.supported && availability.languages.iter().any(|lang| lang == "eng"),
        "Expected Tesseract with English data for the requested 128-page OCR test"
    );

    let source = dir.join("ocr-long.pdf");
    let output = dir.join("ocr-long-copy.pdf");
    let markers: Vec<_> = (1..=LARGE_SCAN_PAGE_COUNT)
        .map(|page| format!("SCAN MARKER {}", 1000 + page))
        .collect();
    write_large_scan(&state.engine, dir, &source, &markers);

    let original = fs::read(&source).unwrap();
    let input = file::open_file(state.clone(), path_string(&source), None).unwrap();
    assert_eq!(input.page_count, LARGE_SCAN_PAGE_COUNT);
    let analysis = ocr::analyze_ocr_pages(state.clone(), input.doc_id.clone(), None).unwrap();
    assert_eq!(analysis.scanned_page_count, LARGE_SCAN_PAGE_COUNT);
    assert!(analysis.pages.iter().all(|page| page.text_char_count == 0));

    let job_id = uuid::Uuid::new_v4().to_string();
    let next_progress = Cell::new(0);
    let job = ocr::SearchablePdfJob::new(&job_id, |completed, total| {
        assert_eq!(total, LARGE_SCAN_PAGE_COUNT);
        assert_eq!(completed, next_progress.get());
        next_progress.set(completed + 1);
    })
    .unwrap();
    let result = ocr::export_ocr_searchable_pdf_with_job(
        state.clone(),
        input.doc_id.clone(),
        None,
        Some("eng".into()),
        None,
        Some(path_string(&output)),
        &job,
    )
    .unwrap();
    assert!(result.supported, "{}", result.reason);
    assert!(!result.canceled);
    assert_eq!(result.output_path, Some(path_string(&output)));
    assert_eq!(next_progress.get(), LARGE_SCAN_PAGE_COUNT + 1);
    assert_eq!(fs::read(&source).unwrap(), original);
    drop(original);
    file::close_document(state.clone(), input.doc_id).unwrap();

    let reopened = file::open_file(state.clone(), path_string(&output), None).unwrap();
    assert_eq!(reopened.page_count, LARGE_SCAN_PAGE_COUNT);
    let hits = search::search_document(
        state.clone(),
        reopened.doc_id.clone(),
        "MARKER".into(),
        true,
    )
    .unwrap();
    assert_eq!(hits.len(), markers.len());
    for (index, (hit, marker)) in hits.iter().zip(&markers).enumerate() {
        assert_eq!(hit.page_index as usize, index);
        let text =
            search::extract_page_text(state.clone(), reopened.doc_id.clone(), hit.page_index)
                .unwrap();
        assert!(
            text.lines().any(|line| line.trim() == marker),
            "expected {marker:?} on page {}, got {text:?}",
            index + 1
        );
    }
    file::close_document(state, reopened.doc_id).unwrap();
}

fn write_large_scan(engine: &PdfEngine, dir: &Path, source: &Path, markers: &[String]) {
    let layout = dir.join("ocr-long-layout.pdf");
    let sheets: Vec<_> = markers
        .iter()
        .map(|marker| {
            [
                marker.as_str(),
                "",
                "Warehouse receiving report",
                "Packing materials and office supplies",
                "All cartons passed visual inspection",
                "File with the monthly dispatch record",
            ]
        })
        .collect();
    let lines: Vec<_> = sheets.iter().map(|sheet| sheet.as_slice()).collect();
    write_multiline_text_pdf(&layout, &lines);
    let layout = engine.open_document(&path_string(&layout), None).unwrap();

    let mut pdf = LopdfDocument::with_version("1.4");
    let parent = pdf.new_object_id();
    let mut kids = Vec::new();
    for index in 0..LARGE_SCAN_PAGE_COUNT {
        // Full letter-size sheets at 200 dpi, encoded independently like an office scan.
        let encoded = engine.render_page(&layout, index, 200.0).unwrap();
        let png = decode_standard(std::str::from_utf8(&encoded).unwrap()).unwrap();
        let pixels = image::load_from_memory_with_format(&png, ImageFormat::Png)
            .unwrap()
            .into_luma8();
        let (width, height) = pixels.dimensions();
        let mut jpeg = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 80)
            .encode(&pixels, width, height, image::ExtendedColorType::L8)
            .unwrap();
        let scan = pdf.add_object(Stream::new(
            dictionary! {
                "Type" => "XObject", "Subtype" => "Image",
                "Width" => i64::from(width), "Height" => i64::from(height),
                "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8, "Filter" => "DCTDecode",
            },
            jpeg,
        ));
        let content = pdf.add_object(Stream::new(
            Dictionary::new(),
            b"q 612 0 0 792 0 0 cm /Scan Do Q\n".to_vec(),
        ));
        kids.push(Object::Reference(pdf.add_object(dictionary! {
            "Type" => "Page", "Parent" => parent,
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
            "Resources" => dictionary! { "XObject" => dictionary! { "Scan" => scan } },
            "Contents" => content,
        })));
    }
    pdf.objects.insert(
        parent,
        Object::Dictionary(dictionary! {
            "Type" => "Pages", "Count" => i64::from(LARGE_SCAN_PAGE_COUNT), "Kids" => kids,
        }),
    );
    let catalog = pdf.add_object(dictionary! { "Type" => "Catalog", "Pages" => parent });
    pdf.trailer.set("Root", catalog);
    pdf.save(source).unwrap();
}
