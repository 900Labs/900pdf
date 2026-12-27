use super::*;
use image::RgbImage;
use ninehundredpdf_lib::commands::pdfa::{export_pdfa_with_language, PdfaResult};

pub(crate) const DISPLAY: (u32, u32) = (480, 250);
pub(crate) const EXPECTED: [[&str; 2]; 3] = [
    ["BLÅBÄR OCH RÖDA ÄPPLEN", "VÄLKOMMEN TILL VÅREN"],
    ["OFFLINE READING TEST", "LOCAL ARCHIVE COPY"],
    ["GRÖNA PÄRON", "SEARCHABLE RECORD"],
];
const PRINTED: [[&[u8]; 2]; 3] = [
    [
        b"BL\xc5B\xc4R OCH R\xd6DA \xc4PPLEN",
        b"V\xc4LKOMMEN TILL V\xc5REN",
    ],
    [b"OFFLINE READING TEST", b"LOCAL ARCHIVE COPY"],
    [b"GR\xd6NA P\xc4RON", b"SEARCHABLE RECORD"],
];
const MISSING: &str = "zzzz_900pdf_fixture";

#[test]
fn native_pdfa_uses_selected_ocr_languages() {
    let required = std::env::var("NINEHUNDREDPDF_REQUIRE_SWEDISH_OCR").as_deref() == Ok("1");
    let dir = unique_temp_dir();
    fs::create_dir_all(&dir).unwrap();
    let app = build_fixture_app(&dir);
    let state = app.state::<AppState>();
    fs::create_dir_all(&state.app_data_dir).unwrap();
    let source = dir.join("pdfa-ocr-languages-source.pdf");
    let image_only = dir.join("pdfa-ocr-languages-image-only.pdf");
    let print = dir.join("printed-ocr-language-layout.pdf");
    let refused = dir.join("pdfa-ocr-languages-refused.pdf");
    write_print_layout(&print);
    let printed_id = open(&state, &print, 3);
    let pages: Vec<_> = (0..3)
        .map(|page| {
            let image = render::render_page(state.clone(), printed_id.clone(), page, 144.).unwrap();
            assert_eq!((image.width, image.height), (DISPLAY.0 * 2, DISPLAY.1 * 2));
            image::load_from_memory(&decode_standard(&image.data).unwrap())
                .unwrap()
                .to_rgb8()
        })
        .collect();
    write_scanned_fixture(&source, pages);
    let original = fs::read(&source).unwrap();
    let source_id = open(&state, &source, 3);
    assert_no_selectable_text(&state, &source_id);
    check_invalid_modes(&state, &source_id, &source, &dir, &refused);

    let baseline = export_pdfa_with_language(
        state.clone(),
        source_id.clone(),
        path_string(&image_only),
        false,
        None,
    )
    .unwrap();
    if baseline.status == "unavailable" {
        assert!(
            !required,
            "Required Swedish PDF/A OCR smoke needs a usable pinned veraPDF validator"
        );
        assert_no_artifact(&baseline, "unavailable", 3, &image_only);
        assert_no_artifact(
            &archive(&state, &source_id, &refused, "swe+eng"),
            "unavailable",
            3,
            &refused,
        );
    } else {
        assert_published(&baseline, &image_only);
        let reference = open_archive(&state, &image_only);
        assert_no_selectable_text(&state, &reference);
        let availability = ocr::inspect_ocr_availability(state.clone()).unwrap();
        let installed = |lang| {
            availability.supported && availability.languages.iter().any(|entry| entry == lang)
        };
        let swe = installed("swe");
        let eng = installed("eng");
        assert!(
            !required || (swe && eng),
            "Required Swedish PDF/A OCR smoke needs both swe and eng installed"
        );
        assert!(!installed(MISSING));
        assert_no_artifact(
            &archive(&state, &source_id, &refused, MISSING),
            "ocrUnavailable",
            3,
            &refused,
        );
        let incomplete = format!("eng+{MISSING}");
        assert_no_artifact(
            &archive(&state, &source_id, &refused, &incomplete),
            "ocrUnavailable",
            3,
            &refused,
        );

        let reference_pixels = render_archive(&state, &reference);
        check_source_artwork(&state, &source_id, &reference_pixels);
        for (stem, lang, available, checked_pages) in [
            ("swedish", "swe", swe, &[0][..]),
            ("english", "eng", eng, &[1][..]),
            ("combined", "swe+eng", swe && eng, &[0, 1, 2][..]),
        ] {
            let output = dir.join(format!("pdfa-ocr-languages-{stem}.pdf"));
            let result = archive(&state, &source_id, &output, lang);
            if available {
                assert_published(&result, &output);
                let id = open_archive(&state, &output);
                assert!(
                    render_archive(&state, &id) == reference_pixels,
                    "OCR changed page artwork for {lang}"
                );
                for &page in checked_pages {
                    check_search_page(&state, &printed_id, &id, page);
                }
                file::close_document(state.clone(), id).unwrap();
            } else {
                assert_no_artifact(&result, "ocrUnavailable", 3, &output);
            }
        }
        if swe || eng {
            let blank = dir.join("pdfa-ocr-languages-blank.pdf");
            write_scanned_fixture(
                &blank,
                vec![RgbImage::from_pixel(
                    DISPLAY.0 * 2,
                    DISPLAY.1 * 2,
                    image::Rgb([255; 3]),
                )],
            );
            let id = open(&state, &blank, 1);
            let lang = if swe { "swe" } else { "eng" };
            assert_no_artifact(&archive(&state, &id, &refused, lang), "noText", 1, &refused);
            file::close_document(state.clone(), id).unwrap();
        }
        file::close_document(state.clone(), reference).unwrap();
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        if swe && eng {
            check_native_outputs(&dir, "--ocr-languages-only");
        }
    }
    assert!(fs::read(&source).unwrap() == original);
    file::close_document(state.clone(), printed_id).unwrap();
    file::close_document(state, source_id).unwrap();
    fs::remove_dir_all(dir).unwrap();
}

fn check_invalid_modes(
    state: &tauri::State<'_, AppState>,
    id: &str,
    source: &Path,
    dir: &Path,
    refused: &Path,
) {
    for (searchable, language) in [
        (true, "swe++eng"),
        (true, "swe+SWE"),
        (true, "osd"),
        (false, "eng"),
    ] {
        let result = export_pdfa_with_language(
            state.clone(),
            id.into(),
            path_string(refused),
            searchable,
            Some(language.into()),
        );
        assert!(
            matches!(result, Err(AppError::InvalidInput(_))),
            "Expected a refusal for {language}"
        );
        assert!(!refused.exists());
    }
    let existing = dir.join("pdfa-ocr-languages-existing.pdf");
    fs::write(&existing, b"Prior synthetic output").unwrap();
    for path in [source, &existing] {
        assert!(export_pdfa_with_language(
            state.clone(),
            id.into(),
            path_string(path),
            true,
            Some("swe".into())
        )
        .is_err());
    }
    assert!(fs::read(&existing).unwrap() == b"Prior synthetic output");
}

fn check_search_page(
    state: &tauri::State<'_, AppState>,
    printed: &str,
    archive: &str,
    index: usize,
) {
    let page = index as u32;
    let read = |id| {
        search::extract_page_text(state.clone(), id, page)
            .unwrap()
            .to_uppercase()
    };
    let expected = EXPECTED[index].join(" ");
    assert_eq!(
        read(printed.into())
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" "),
        expected
    );
    assert_eq!(
        read(archive.into())
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" "),
        expected
    );
    for phrase in EXPECTED[index].into_iter().chain(
        EXPECTED[index]
            .iter()
            .flat_map(|line| line.split_whitespace()),
    ) {
        let source =
            search::search_document(state.clone(), printed.into(), phrase.into(), false).unwrap();
        let selectable =
            search::search_document(state.clone(), archive.into(), phrase.into(), false).unwrap();
        let original = source.iter().find(|hit| hit.page_index == page).unwrap();
        let saved = selectable
            .iter()
            .find(|hit| hit.page_index == page)
            .unwrap();
        let ([old], [new]) = (original.bounds.as_slice(), saved.bounds.as_slice()) else {
            panic!(
                "Expected one search match for {phrase:?} on page {}",
                page + 1
            );
        };
        assert!(
            (old.x - new.x).abs() <= 8.
                && (old.y + old.height / 2. - new.y - new.height / 2.).abs() <= 8.
                && (old.x + old.width - new.x - new.width).abs() <= 10.,
            "{phrase:?} on page {} moved from {old:?} to {new:?}",
            page + 1
        );
    }
}

fn assert_no_selectable_text(state: &tauri::State<'_, AppState>, id: &str) {
    for page in 0..3 {
        assert!(search::extract_page_text(state.clone(), id.into(), page)
            .unwrap()
            .trim()
            .is_empty());
    }
}

fn check_source_artwork(state: &tauri::State<'_, AppState>, source: &str, reference: &[String]) {
    for (before, after) in render_archive(state, source).iter().zip(reference) {
        let pixels = |data: &str| {
            image::load_from_memory(&decode_standard(data).unwrap())
                .unwrap()
                .to_rgb8()
        };
        let before = pixels(before);
        let after = pixels(after);
        assert_eq!(before.dimensions(), DISPLAY);
        assert_eq!(after.dimensions(), DISPLAY);
        let channels = before.len();
        let mean_difference: usize = before
            .into_raw()
            .iter()
            .zip(after.into_raw())
            .map(|(&left, right)| usize::from(left.abs_diff(right)))
            .sum();
        assert!(
            mean_difference <= channels * 4,
            "Archiving changed scan pixels"
        );
    }
}

fn render_archive(state: &tauri::State<'_, AppState>, id: &str) -> Vec<String> {
    (0..3)
        .map(|page| {
            let result = render::render_page(state.clone(), id.into(), page, 72.).unwrap();
            assert_eq!((result.width, result.height), DISPLAY);
            result.data
        })
        .collect()
}

fn open(state: &tauri::State<'_, AppState>, path: &Path, pages: u32) -> String {
    let doc = file::open_file(state.clone(), path_string(path), None).unwrap();
    assert_eq!(doc.page_count, pages);
    doc.doc_id
}

fn open_archive(state: &tauri::State<'_, AppState>, path: &Path) -> String {
    let id = open(state, path, 3);
    let checked = check_pdfa(state.clone(), id.clone()).unwrap();
    assert_eq!(checked.status, "compliant");
    assert_eq!(checked.page_count, 3);
    assert!(checked.output_path.is_none() && checked.findings.is_empty());
    id
}

fn archive(
    state: &tauri::State<'_, AppState>,
    id: &str,
    path: &Path,
    language: &str,
) -> PdfaResult {
    export_pdfa_with_language(
        state.clone(),
        id.into(),
        path_string(path),
        true,
        Some(language.into()),
    )
    .unwrap()
}

fn assert_published(result: &PdfaResult, path: &Path) {
    assert_eq!(result.status, "compliant");
    assert_eq!(result.page_count, 3);
    assert!(result.output_path.as_deref() == Some(path_string(path).as_str()));
    assert!(result.findings.is_empty());
}

fn assert_no_artifact(result: &PdfaResult, status: &str, pages: u32, path: &Path) {
    assert_eq!(result.status, status);
    assert_eq!(result.page_count, pages);
    assert!(result.output_path.is_none() && result.findings.is_empty() && !path.exists());
}

pub(crate) fn write_print_layout(path: &Path) {
    use lopdf::content::{Content, Operation};
    let mut pdf = LopdfDocument::with_version("1.5");
    let root = pdf.new_object_id();
    let font = pdf.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding",
    });
    let mut kids = Vec::new();
    for lines in PRINTED {
        let mut operations = Vec::new();
        for (y, line) in [150, 96].into_iter().zip(lines) {
            operations.extend([
                Operation::new("BT", vec![]),
                Operation::new("Tf", vec![Object::Name(b"F1".to_vec()), 24.into()]),
                Operation::new("Td", vec![40.into(), y.into()]),
                Operation::new("Tj", vec![Object::string_literal(line)]),
                Operation::new("ET", vec![]),
            ]);
        }
        let contents = pdf.add_object(Stream::new(
            Dictionary::new(),
            Content { operations }.encode().unwrap(),
        ));
        kids.push(Object::Reference(pdf.add_object(dictionary! {
            "Type" => "Page", "Parent" => root, "Contents" => contents,
            "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } },
        })));
    }
    write_pdf(
        path,
        pdf,
        root,
        kids,
        dictionary! {
            "MediaBox" => vec![0.into(), 0.into(), DISPLAY.0.into(), DISPLAY.1.into()],
        },
    );
}

pub(crate) fn write_scanned_fixture(path: &Path, pixels: Vec<RgbImage>) {
    let mut pdf = LopdfDocument::with_version("1.5");
    let root = pdf.new_object_id();
    let mut kids = Vec::new();
    for image in pixels {
        let mut raster = Stream::new(
            dictionary! {
                "Type" => "XObject", "Subtype" => "Image", "Width" => image.width(), "Height" => image.height(),
                "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8,
            },
            image.into_raw(),
        );
        raster.compress().unwrap();
        let raster = pdf.add_object(raster);
        let contents = pdf.add_object(Stream::new(
            Dictionary::new(),
            b"q 480 0 0 250 32 28 cm /Scan Do Q".to_vec(),
        ));
        kids.push(Object::Reference(pdf.add_object(dictionary! {
            "Type" => "Page", "Parent" => root, "Contents" => contents,
            "Resources" => dictionary! { "XObject" => dictionary! { "Scan" => raster } },
        })));
    }
    write_pdf(
        path,
        pdf,
        root,
        kids,
        dictionary! {
            "MediaBox" => vec![0.into(), 0.into(), 530.into(), 296.into()],
            "CropBox" => vec![32.into(), 28.into(), 512.into(), 278.into()],
        },
    );
}

fn write_pdf(
    path: &Path,
    mut pdf: LopdfDocument,
    root: lopdf::ObjectId,
    kids: Vec<Object>,
    mut pages: Dictionary,
) {
    pages.set("Type", "Pages");
    pages.set("Count", kids.len() as i32);
    pages.set("Kids", kids);
    pdf.objects.insert(root, Object::Dictionary(pages));
    let catalog = pdf.add_object(dictionary! { "Type" => "Catalog", "Pages" => root });
    pdf.trailer.set("Root", catalog);
    pdf.save(path).unwrap();
}
