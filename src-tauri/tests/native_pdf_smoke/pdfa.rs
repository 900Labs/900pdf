use super::*;
use lopdf::{dictionary, Dictionary, Object, Stream};
use ninehundredpdf_lib::commands::pdfa::{check_pdfa, export_pdfa, export_pdfa_with_options};

#[path = "pdfa/ocr_languages.rs"]
pub(super) mod ocr_languages;
#[path = "pdfa/preserve.rs"]
mod preserve;
#[path = "pdfa/rotated_text.rs"]
mod rotated_text;
#[path = "pdfa/standard_fonts.rs"]
mod standard_fonts;

pub(super) fn run(state: tauri::State<'_, AppState>, dir: &Path, form: &Path) {
    let source = dir.join("pdfa-source.pdf");
    let output = dir.join("pdfa-archive.pdf");
    let refused = dir.join("pdfa-refused.pdf");
    write_fixture(&source);
    let original = fs::read(&source).unwrap();
    let open = |path: &Path| file::open_file(state.clone(), path_string(path), None).unwrap();
    let check = |id: &str| check_pdfa(state.clone(), id.into());
    let export = |id: &str, path: &Path| export_pdfa(state.clone(), id.into(), path_string(path));
    let input = open(&source);
    assert_eq!(input.page_count, 2);

    let inspected = check(&input.doc_id).unwrap();
    assert!(inspected.output_path.is_none());
    assert_eq!(inspected.page_count, 2);
    let validator_available = inspected.status != "unavailable";
    if !validator_available {
        assert_ne!(
            std::env::var("NINEHUNDREDPDF_REQUIRE_PDFA").as_deref(),
            Ok("1"),
            "PDF/A smoke requested a usable pinned veraPDF validator"
        );
        assert!(inspected.findings.is_empty());
        let result = export(&input.doc_id, &output).unwrap();
        assert_eq!(result.status, "unavailable");
        assert!(result.output_path.is_none() && result.findings.is_empty());
        assert!(!output.exists());
    } else {
        assert_eq!(inspected.status, "nonCompliant");
        let rule_id = regex::Regex::new(r"^[0-9]+(?:\.[0-9]+)+-[1-9][0-9]*$").unwrap();
        assert!(!inspected.findings.is_empty() && inspected.findings.len() <= 12);
        assert!(inspected
            .findings
            .iter()
            .all(|finding| finding.len() <= 32 && rule_id.is_match(finding)));

        let result = export(&input.doc_id, &output).unwrap();
        assert_eq!(result.status, "compliant");
        assert_eq!(result.output_path, Some(path_string(&output)));
        assert_eq!(result.page_count, 2);
        assert!(result.findings.is_empty());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&output).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        let bytes = fs::read(&output).unwrap();
        let archive = open(&output);
        assert_eq!(archive.page_count, 2);
        let validated = check(&archive.doc_id).unwrap();
        assert_eq!(validated.status, "compliant");
        assert_eq!(validated.page_count, 2);
        assert!(validated.output_path.is_none() && validated.findings.is_empty());
        assert_archive_pages(state.clone(), &input.doc_id, &archive.doc_id);
        file::close_document(state.clone(), archive.doc_id).unwrap();
        assert!(export(&input.doc_id, &output).is_err());
        assert_eq!(fs::read(&output).unwrap(), bytes);
    }

    let existing = dir.join("pdfa-existing.pdf");
    fs::write(&existing, b"prior archive output").unwrap();
    assert!(export(&input.doc_id, &existing).is_err());
    assert_eq!(fs::read(&existing).unwrap(), b"prior archive output");
    assert!(export(&input.doc_id, &source).is_err());

    let annotated = dir.join("pdfa-annotated.pdf");
    write_annotation_copy(&source, &annotated, "Text");
    for path in [form, annotated.as_path()] {
        let doc = open(path);
        let result = export(&doc.doc_id, &refused).unwrap();
        assert_eq!(result.status, "unsupported");
        assert!(result.output_path.is_none() && result.findings.is_empty());
        assert!(!refused.exists());
        file::close_document(state.clone(), doc.doc_id).unwrap();
    }

    let stale_path = dir.join("pdfa-stale-source.pdf");
    let replacement = dir.join("pdfa-replacement.pdf");
    fs::copy(&source, &stale_path).unwrap();
    let stale = open(&stale_path);
    write_text_pdf(&replacement, &["Replacement archive source"]);
    let replacement_bytes = fs::read(&replacement).unwrap();
    fs::rename(replacement, &stale_path).unwrap();
    for result in [check(&stale.doc_id), export(&stale.doc_id, &refused)] {
        assert!(result.unwrap_err().to_string().contains("changed on disk"));
    }
    assert!(!refused.exists());
    assert_eq!(fs::read(&stale_path).unwrap(), replacement_bytes);
    file::close_document(state.clone(), stale.doc_id).unwrap();

    let mark = annotate::create_annotation(
        state.clone(),
        input.doc_id.clone(),
        AnnotationInput {
            page_index: 1,
            annotation_type: AnnotationType::Redaction,
            color: None,
            bounds: AnnotationBounds {
                x: 25.,
                y: 66.,
                width: 52.,
                height: 23.,
            },
            content: None,
            status: None,
            stroke: None,
        },
    )
    .unwrap();
    for result in [check(&input.doc_id), export(&input.doc_id, &refused)] {
        assert!(result.unwrap_err().to_string().contains("redaction"));
    }
    assert!(!refused.exists());
    annotate::delete_annotation(state.clone(), input.doc_id.clone(), mark.id).unwrap();

    let native_mark = dir.join("pdfa-redaction.pdf");
    write_annotation_copy(&source, &native_mark, "Redact");
    let redacted = open(&native_mark);
    for result in [check(&redacted.doc_id), export(&redacted.doc_id, &refused)] {
        assert!(result.unwrap_err().to_string().contains("redaction"));
    }
    assert!(!refused.exists());
    assert_eq!(fs::read(&source).unwrap(), original);
    file::close_document(state.clone(), redacted.doc_id).unwrap();
    file::close_document(state.clone(), input.doc_id).unwrap();
    preserve::run(dir, validator_available);
    run_searchable(state, dir, validator_available);
}

fn run_searchable(state: tauri::State<'_, AppState>, dir: &Path, validator_available: bool) {
    let source = dir.join("pdfa-searchable-source.pdf");
    let image_only = dir.join("pdfa-searchable-image-only.pdf");
    let archive = dir.join("pdfa-searchable-archive.pdf");
    let refused = dir.join("pdfa-searchable-refused.pdf");
    let raster = render_scan_fixture(state.clone(), dir);
    write_searchable_fixture(&source, &raster);
    let original = fs::read(&source).unwrap();
    let raw_text = LopdfDocument::load(&source)
        .unwrap()
        .extract_text(&[1])
        .unwrap();
    assert!(raw_text.contains("HIDDEN FABLE") && raw_text.contains("OUTSIDE CROP"));
    assert!(!raw_text.contains("OFFLINE"));

    let open = |path: &Path| file::open_file(state.clone(), path_string(path), None).unwrap();
    let export = |id: &str, path: &Path, searchable| {
        export_pdfa_with_options(state.clone(), id.into(), path_string(path), searchable)
    };
    let input = open(&source);
    let existing = dir.join("pdfa-searchable-existing.pdf");
    fs::write(&existing, b"prior searchable archive").unwrap();
    assert!(export(&input.doc_id, &existing, true).is_err());
    assert_eq!(fs::read(&existing).unwrap(), b"prior searchable archive");
    assert!(export(&input.doc_id, &source, true).is_err());

    let mark = annotate::create_annotation(
        state.clone(),
        input.doc_id.clone(),
        AnnotationInput {
            page_index: 1,
            annotation_type: AnnotationType::Redaction,
            color: None,
            bounds: AnnotationBounds {
                x: 25.,
                y: 66.,
                width: 52.,
                height: 23.,
            },
            content: None,
            status: None,
            stroke: None,
        },
    )
    .unwrap();
    assert!(export(&input.doc_id, &refused, true)
        .unwrap_err()
        .to_string()
        .contains("redaction"));
    assert!(!refused.exists());
    annotate::delete_annotation(state.clone(), input.doc_id.clone(), mark.id).unwrap();

    let native_mark = dir.join("pdfa-searchable-redaction.pdf");
    write_annotation_copy(&source, &native_mark, "Redact");
    let redacted = open(&native_mark);
    assert!(export(&redacted.doc_id, &refused, true)
        .unwrap_err()
        .to_string()
        .contains("redaction"));
    assert!(!refused.exists());
    file::close_document(state.clone(), redacted.doc_id).unwrap();
    check_ocr_policy(dir, &source, validator_available);

    let image_result = export(&input.doc_id, &image_only, false).unwrap();
    let result = export(&input.doc_id, &archive, true).unwrap();
    if !validator_available {
        assert_eq!(image_result.status, "unavailable");
        assert_eq!(result.status, "unavailable");
        assert!(image_result.output_path.is_none() && result.output_path.is_none());
        assert!(!image_only.exists() && !archive.exists());
    } else {
        assert_eq!(image_result.status, "compliant");
        assert_eq!(image_result.output_path, Some(path_string(&image_only)));
        let availability = ocr::inspect_ocr_availability(state.clone()).unwrap();
        let has_english =
            availability.supported && availability.languages.iter().any(|lang| lang == "eng");
        if has_english {
            assert_eq!(result.status, "compliant");
            assert_eq!(result.output_path, Some(path_string(&archive)));
            assert_eq!(result.page_count, 2);
            assert!(result.findings.is_empty());
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                assert_eq!(
                    fs::metadata(&archive).unwrap().permissions().mode() & 0o777,
                    0o600
                );
            }
            let image = open_archive(state.clone(), &image_only);
            let searched = open_archive(state.clone(), &archive);
            assert_searchable_text(state.clone(), &searched);
            assert_matching_archive_pixels(state.clone(), &image, &searched);

            let image_bytes = fs::read(&image_only).unwrap();
            let from_archive = dir.join("pdfa-searchable-from-archive.pdf");
            let result = export(&image, &from_archive, true).unwrap();
            assert_eq!(result.status, "compliant");
            assert_eq!(result.output_path, Some(path_string(&from_archive)));
            let converted = open_archive(state.clone(), &from_archive);
            assert_searchable_text(state.clone(), &converted);
            assert_eq!(fs::read(&image_only).unwrap(), image_bytes);
            for id in [image, searched, converted] {
                file::close_document(state.clone(), id).unwrap();
            }

            let blank = dir.join("pdfa-searchable-blank.pdf");
            write_blank_pdf(&blank, 1);
            let blank = open(&blank);
            let no_text = export(&blank.doc_id, &refused, true).unwrap();
            assert_eq!(no_text.status, "noText");
            assert_eq!(no_text.page_count, 1);
            assert!(no_text.output_path.is_none() && no_text.findings.is_empty());
            assert!(!refused.exists());
            file::close_document(state.clone(), blank.doc_id).unwrap();
        } else {
            assert_eq!(result.status, "ocrUnavailable");
            assert!(result.output_path.is_none() && result.findings.is_empty());
            assert!(!archive.exists());
        }
    }
    assert_eq!(fs::read(&source).unwrap(), original);
    file::close_document(state, input.doc_id).unwrap();
}

fn open_archive(state: tauri::State<'_, AppState>, path: &Path) -> String {
    let archive = file::open_file(state.clone(), path_string(path), None).unwrap();
    let verified = check_pdfa(state, archive.doc_id.clone()).unwrap();
    assert_eq!(verified.status, "compliant");
    assert_eq!(archive.page_count, 2);
    assert_eq!(verified.page_count, 2);
    assert!(verified.output_path.is_none() && verified.findings.is_empty());
    archive.doc_id
}

fn assert_searchable_text(state: tauri::State<'_, AppState>, doc: &str) {
    let text = |page| search::extract_page_text(state.clone(), doc.into(), page).unwrap();
    assert_eq!(
        text(0).split_whitespace().collect::<Vec<_>>(),
        ["OFFLINE", "READING", "TEST"]
    );
    assert!(text(1).trim().is_empty());
    for (word, x_range) in [
        ("OFFLINE", 105.0..140.0),
        ("READING", 210.0..260.0),
        ("TEST", 305.0..350.0),
    ] {
        let hits = search::search_document(state.clone(), doc.into(), word.into(), true).unwrap();
        assert_eq!(hits.len(), 1, "unexpected matches for {word}");
        assert_eq!(hits[0].page_index, 0);
        assert_eq!(hits[0].bounds.len(), 1, "duplicate hit for {word}");
        let b = &hits[0].bounds[0];
        assert!(
            x_range.contains(&(b.x + b.width / 2.))
                && (102.0..130.0).contains(&(b.y + b.height / 2.)),
            "{word} moved away from its printed line: {b:?}"
        );
    }
    for word in ["HIDDEN", "FABLE", "OUTSIDE", "CROP"] {
        assert!(
            search::search_document(state.clone(), doc.into(), word.into(), true)
                .unwrap()
                .is_empty()
        );
    }
}

fn assert_matching_archive_pixels(state: tauri::State<'_, AppState>, image: &str, searched: &str) {
    for (index, size) in [(0, (400, 230)), (1, (240, 180))] {
        assert!(
            search::extract_page_text(state.clone(), image.into(), index)
                .unwrap()
                .trim()
                .is_empty()
        );
        let first = render::render_page(state.clone(), image.into(), index, 72.).unwrap();
        let second = render::render_page(state.clone(), searched.into(), index, 72.).unwrap();
        assert_eq!((first.width, first.height), size);
        assert_eq!((second.width, second.height), size);
        assert!(
            first.data == second.data,
            "searchability changed archive pixels on page {}",
            index + 1
        );
    }
}

fn check_ocr_policy(dir: &Path, source: &Path, validator_available: bool) {
    let app = build_fixture_app(&dir.join("pdfa-ocr-policy"));
    let state = app.state::<AppState>();
    fs::create_dir_all(&state.app_data_dir).unwrap();
    let managed_source = state.app_data_dir.join("scan.pdf");
    let refused = state.app_data_dir.join("searchable.pdf");
    let image = state.app_data_dir.join("image-only.pdf");
    fs::copy(source, &managed_source).unwrap();
    fs::write(
        state
            .app_data_dir
            .join(ninehundredpdf_lib::commands::policy::ADMIN_POLICY_FILE_NAME),
        r#"{"version":1,"networkDisabled":true,"ocrAvailability":{"enabled":false,"locked":true}}"#,
    )
    .unwrap();
    let doc = file::open_file(state.clone(), path_string(&managed_source), None).unwrap();
    let error = export_pdfa_with_options(
        state.clone(),
        doc.doc_id.clone(),
        path_string(&refused),
        true,
    )
    .unwrap_err();
    assert!(error
        .to_string()
        .contains("OCR is disabled by admin policy"));
    assert!(!refused.exists());
    let result = export_pdfa_with_options(
        state.clone(),
        doc.doc_id.clone(),
        path_string(&image),
        false,
    )
    .unwrap();
    assert_eq!(
        result.status,
        if validator_available {
            "compliant"
        } else {
            "unavailable"
        }
    );
    assert_eq!(image.exists(), validator_available);
    file::close_document(state, doc.doc_id).unwrap();
}

fn render_scan_fixture(state: tauri::State<'_, AppState>, dir: &Path) -> PathBuf {
    let layout = dir.join("pdfa-searchable-layout.pdf");
    let raster = dir.join("pdfa-searchable-raster.png");
    write_text_pdf(&layout, &["OFFLINE READING TEST"]);
    let doc = file::open_file(state.clone(), path_string(&layout), None).unwrap();
    let page = render::render_page(state.clone(), doc.doc_id.clone(), 0, 144.).unwrap();
    fs::write(&raster, decode_standard(&page.data).unwrap()).unwrap();
    file::close_document(state, doc.doc_id).unwrap();
    raster
}

fn write_searchable_fixture(path: &Path, raster: &Path) {
    let mut pdf = LopdfDocument::with_version("1.5");
    let pages = pdf.new_object_id();
    let scan = searchable_ocr::add_scan_strip(&mut pdf, raster);
    let font = pdf.add_object(
        dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" },
    );
    let stream = pdf.add_object(Stream::new(
        Dictionary::new(),
        concat!(
            "q 0 1 -1 0 255 37 cm\n",
            "q 400 0 0 130 0 45 cm /Scan Do Q\n",
            "BT /F1 18 Tf 42 195 Td 3 Tr (HIDDEN FABLE) Tj ET\n",
            "BT /F1 18 Tf 42 240 Td 0 Tr (OUTSIDE CROP) Tj ET\nQ\n"
        )
        .as_bytes()
        .to_vec(),
    ));
    let first = pdf.add_object(dictionary! {
        "Type" => "Page", "Parent" => pages, "Rotate" => 90,
        "MediaBox" => vec![0.into(), 0.into(), 500.into(), 500.into()],
        "CropBox" => vec![25.into(), 37.into(), 255.into(), 437.into()],
        "Resources" => dictionary! { "XObject" => dictionary! { "Scan" => scan }, "Font" => dictionary! { "F1" => font } },
        "Contents" => stream,
    });
    let blank = pdf.add_object(dictionary! {
        "Type" => "Page", "Parent" => pages,
        "MediaBox" => vec![0.into(), 0.into(), 240.into(), 180.into()],
    });
    pdf.objects.insert(pages, Object::Dictionary(dictionary! {
        "Type" => "Pages", "Count" => 2, "Kids" => vec![Object::Reference(first), Object::Reference(blank)],
    }));
    let root = pdf.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    pdf.trailer.set("Root", root);
    pdf.save(path).unwrap();
}

fn assert_archive_pages(state: tauri::State<'_, AppState>, source: &str, archive: &str) {
    let raster = |id: &str, index| {
        let rendered = render::render_page(state.clone(), id.into(), index, 150.).unwrap();
        image::load_from_memory(&decode_standard(&rendered.data).unwrap())
            .unwrap()
            .to_rgb8()
    };
    let text =
        |id: &str, index| search::extract_page_text(state.clone(), id.into(), index).unwrap();
    for (index, label, size, shape_colors) in [
        (
            0,
            "Archive landscape",
            (500, 375),
            [[255, 0, 0], [0, 255, 0]],
        ),
        (
            1,
            "Archive portrait",
            (375, 500),
            [[0, 0, 255], [255, 0, 255]],
        ),
    ] {
        assert_eq!(text(source, index).trim(), label);
        assert!(text(archive, index).trim().is_empty());
        let before = raster(source, index);
        let after = raster(archive, index);
        assert_eq!(before.dimensions(), size);
        assert_eq!(after.dimensions(), size);
        for color in shape_colors.into_iter().chain([[0, 0, 0]]) {
            let mask = |pixel: &[u8; 3]| {
                pixel
                    .iter()
                    .zip(color)
                    .all(|(&value, expected)| value.abs_diff(expected) <= 16)
            };
            let original = before.pixels().filter(|pixel| mask(&pixel.0)).count();
            let retained = before
                .pixels()
                .zip(after.pixels())
                .filter(|(left, right)| mask(&left.0) && mask(&right.0))
                .count();
            let (minimum_pixels, minimum_retained) = if color == [0, 0, 0] {
                (100, 75)
            } else {
                (2_000, 97)
            };
            assert!(
                original > minimum_pixels,
                "missing source ink on page {}",
                index + 1
            );
            assert!(
                retained * 100 >= original * minimum_retained,
                "moved or missing ink on page {}",
                index + 1
            );
        }
        assert!(!after.pixels().any(|pixel| {
            let [r, g, b] = pixel.0;
            r > 230 && g > 230 && b < 25
        }));
        // Painting vectors and embedding a raster can differ along anti-aliased edges.
        let changed = before
            .pixels()
            .zip(after.pixels())
            .filter(|(left, right)| left.0.iter().zip(right.0).any(|(&l, r)| l.abs_diff(r) > 24))
            .count();
        assert!(
            changed * 100 < (size.0 * size.1) as usize * 3,
            "visible pixels changed on page {}",
            index + 1
        );
    }
}

fn write_annotation_copy(source: &Path, output: &Path, kind: &str) {
    let mut pdf = LopdfDocument::load(source).unwrap();
    let page = pdf.get_pages()[&2];
    let mark = pdf.add_object(dictionary! {
        "Type" => "Annot", "Subtype" => Object::Name(kind.as_bytes().to_vec()),
        "Rect" => vec![42.into(), 84.into(), 93.into(), 117.into()],
        "Contents" => Object::string_literal("Synthetic annotation"),
    });
    pdf.get_dictionary_mut(page)
        .unwrap()
        .set("Annots", vec![Object::Reference(mark)]);
    pdf.save(output).unwrap();
}

fn write_fixture(path: &Path) {
    let mut pdf = LopdfDocument::with_version("1.5");
    let pages = pdf.new_object_id();
    let font = pdf.add_object(
        dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" },
    );
    let mut kids = Vec::new();
    for (rotation, art, label) in [
        (
            0,
            "1 0 0 rg 42 52 54 44 re f 0 1 0 rg 174 128 60 48 re f",
            "Archive landscape",
        ),
        (
            90,
            "0 0 1 rg 44 57 60 46 re f 1 0 1 rg 174 122 55 48 re f",
            "Archive portrait",
        ),
    ] {
        let content =
            format!("{art}\n1 1 0 rg 2 2 16 20 re f\n0 g BT /F1 14 Tf 50 177 Td ({label}) Tj ET\n");
        let stream = pdf.add_object(Stream::new(Dictionary::new(), content.into_bytes()));
        kids.push(Object::Reference(pdf.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages, "Rotate" => rotation,
            "MediaBox" => vec![0.into(), 0.into(), 300.into(), 240.into()],
            "CropBox" => vec![24.into(), 30.into(), 264.into(), 210.into()],
            "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } },
            "Contents" => stream,
        })));
    }
    pdf.objects.insert(
        pages,
        Object::Dictionary(dictionary! { "Type" => "Pages", "Count" => 2, "Kids" => kids }),
    );
    let catalog = pdf.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    pdf.trailer.set("Root", catalog);
    pdf.save(path).unwrap();
}
