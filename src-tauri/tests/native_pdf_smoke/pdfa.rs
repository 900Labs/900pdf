use super::*;
use lopdf::{dictionary, Dictionary, Object, Stream};
use ninehundredpdf_lib::commands::pdfa::{check_pdfa, export_pdfa};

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
    if inspected.status == "unavailable" {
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
    file::close_document(state, input.doc_id).unwrap();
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
