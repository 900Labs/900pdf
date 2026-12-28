use super::*;
use lopdf::content::{Content, Operation};
use ninehundredpdf_lib::commands::pdfa::{export_pdfa_preserving_text, PdfaResult};

#[path = "bold_text.rs"]
mod bold_text;

const ANGLES: [i32; 4] = [0, 90, 180, 270];
const DISPLAY: (u32, u32) = (430, 280);
const EXPECTED: [&str; 4] = [
    "Faktura / Invoice 00042",
    "Résumé Ångström",
    "Antal / Qty 007",
    "Totalt / Total 1 234,50",
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Fixture {
    Upright,
    Sideways,
    Clipped,
    AmbiguousRotation,
    AmbiguousCrop,
}

#[test]
fn native_pdfa_preserves_upright_text_across_rotations() {
    let dir = unique_temp_dir();
    fs::create_dir_all(&dir).unwrap();
    let app = preserve::build_ocr_disabled_app(&dir);
    let state = app.state::<AppState>();
    let source = dir.join("pdfa-rotated-text-source.pdf");
    let selectable = dir.join("pdfa-rotated-text-selectable.pdf");
    let image_only = dir.join("pdfa-rotated-text-image-only.pdf");
    let refused = dir.join("pdfa-rotated-text-refused.pdf");
    write_fixture(&source, Fixture::Upright);
    let before = fs::read(&source).unwrap();
    let id = open(&state, &source);
    let ocr = export_pdfa_with_options(state.clone(), id.clone(), path_string(&refused), true);
    assert!(
        matches!(ocr, Err(AppError::InvalidInput(message)) if message.contains("OCR is disabled by admin policy"))
    );
    assert!(!refused.exists());

    let existing = dir.join("pdfa-rotated-text-existing.pdf");
    fs::write(&existing, b"Prior synthetic output").unwrap();
    for path in [&source, &existing] {
        assert!(export_pdfa_preserving_text(state.clone(), id.clone(), path_string(path)).is_err());
    }
    assert!(fs::read(existing).unwrap() == b"Prior synthetic output");
    check_refusals(&state, &dir, &refused);

    let result = save_selectable(&state, &id, &selectable);
    if result.status == "unavailable" {
        assert_ne!(
            std::env::var("NINEHUNDREDPDF_REQUIRE_PDFA").as_deref(),
            Ok("1"),
            "Required rotated PDF/A smoke needs a usable pinned veraPDF validator"
        );
        assert_no_artifact(result, "unavailable", &selectable);
        assert!(!image_only.exists());
    } else {
        assert_published(result, &selectable);
        assert_published(
            export_pdfa(state.clone(), id.clone(), path_string(&image_only)).unwrap(),
            &image_only,
        );
        let archive = open(&state, &selectable);
        let image = open(&state, &image_only);
        for doc in [&archive, &image] {
            let checked = check_pdfa(state.clone(), doc.clone()).unwrap();
            assert_eq!(checked.status, "compliant");
            assert_eq!(checked.page_count, 4);
            assert!(checked.output_path.is_none() && checked.findings.is_empty());
        }
        check_selection(&state, &id, &archive, &image, &EXPECTED, 2.);

        let saved = fs::read(&selectable).unwrap();
        assert!(
            export_pdfa_preserving_text(state.clone(), id.clone(), path_string(&selectable))
                .is_err()
        );
        assert!(fs::read(&selectable).unwrap() == saved);
        file::close_document(state.clone(), archive).unwrap();
        file::close_document(state.clone(), image).unwrap();
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        check_native_outputs(&dir, "--rotated-selectable-only");
    }
    assert!(fs::read(&source).unwrap() == before);
    file::close_document(state, id).unwrap();
    fs::remove_dir_all(dir).unwrap();
}

fn check_refusals(state: &tauri::State<'_, AppState>, dir: &Path, output: &Path) {
    for (name, fixture) in [
        ("sideways", Fixture::Sideways),
        ("clipped", Fixture::Clipped),
        ("ambiguous-rotation", Fixture::AmbiguousRotation),
        ("ambiguous-crop", Fixture::AmbiguousCrop),
    ] {
        let path = dir.join(format!("pdfa-rotated-text-{name}.pdf"));
        write_fixture(&path, fixture);
        let original = fs::read(&path).unwrap();
        let id = open(state, &path);
        let result = save_selectable(state, &id, output);
        assert_eq!(
            result.status, "preserveUnavailable",
            "Unexpected result for {name}"
        );
        assert_no_artifact(result, "preserveUnavailable", output);
        assert!(fs::read(&path).unwrap() == original);
        file::close_document(state.clone(), id).unwrap();
    }
}

fn check_selection(
    state: &tauri::State<'_, AppState>,
    source: &str,
    archive: &str,
    image_only: &str,
    expected: &[&str],
    end_tolerance: f32,
) {
    let canonical = expected.join("\n");
    let without_line_breaks = |text: &str| {
        text.chars()
            .filter(|ch| !matches!(ch, '\r' | '\n'))
            .collect::<String>()
    };
    for (index, angle) in ANGLES.into_iter().enumerate() {
        let page = index as u32;
        let extract = |id: &str| search::extract_page_text(state.clone(), id.into(), page).unwrap();
        // PDFium can omit source line boundaries after transforming rotated glyphs.
        assert_eq!(
            without_line_breaks(&extract(source)),
            without_line_breaks(&canonical),
            "Source characters or spaces changed at {angle} degrees"
        );
        assert_eq!(
            extract(archive).replace("\r\n", "\n").trim_matches('\n'),
            canonical,
            "Archive lines or spaces changed at {angle} degrees"
        );
        assert!(extract(image_only).trim().is_empty());
        let dimensions = render::get_page_dimensions(state.clone(), source.into(), page).unwrap();
        assert_eq!(
            (dimensions.width, dimensions.height),
            (DISPLAY.0 as f32, DISPLAY.1 as f32)
        );
        let reference = render::render_page(state.clone(), image_only.into(), page, 72.).unwrap();
        let result = render::render_page(state.clone(), archive.into(), page, 72.).unwrap();
        assert_eq!((reference.width, reference.height), DISPLAY);
        assert_eq!((result.width, result.height), DISPLAY);
        assert!(
            reference.data == result.data,
            "Selection changed the archived pixels at {angle} degrees"
        );
    }
    for phrase in expected
        .iter()
        .copied()
        .chain(expected.iter().flat_map(|line| line.split_whitespace()))
    {
        let occurrences: usize = expected
            .iter()
            .map(|line| line.matches(phrase).count())
            .sum();
        let before =
            search::search_document(state.clone(), source.into(), phrase.into(), true).unwrap();
        let after =
            search::search_document(state.clone(), archive.into(), phrase.into(), true).unwrap();
        assert_eq!(
            (before.len(), after.len()),
            (4, 4),
            "Missing source or archive search term {phrase:?}"
        );
        for (page, (old, new)) in before.iter().zip(&after).enumerate() {
            assert_eq!(old.page_index, page as u32);
            assert_eq!(new.page_index, old.page_index);
            assert_eq!(
                (old.bounds.len(), new.bounds.len()),
                (occurrences, occurrences),
                "Unexpected search rectangle count for {phrase:?} on page {}",
                page + 1
            );
            for (old, new) in old.bounds.iter().zip(&new.bounds) {
                assert!(
                    (old.x - new.x).abs() <= 2.
                        && (old.y - new.y).abs() <= 4.
                        && (old.x + old.width - new.x - new.width).abs() <= end_tolerance
                        && (old.y + old.height - new.y - new.height).abs() <= 4.,
                    "Misplaced search term {phrase:?} on page {}: {old:?} to {new:?}",
                    page + 1
                );
            }
        }
    }
}

fn save_selectable(state: &tauri::State<'_, AppState>, id: &str, path: &Path) -> PdfaResult {
    export_pdfa_preserving_text(state.clone(), id.into(), path_string(path)).unwrap()
}

fn open(state: &tauri::State<'_, AppState>, path: &Path) -> String {
    let source = file::open_file(state.clone(), path_string(path), None).unwrap();
    assert_eq!(source.page_count, 4);
    source.doc_id
}

fn assert_no_artifact(result: PdfaResult, status: &str, path: &Path) {
    assert_eq!(result.status, status);
    assert_eq!(result.page_count, 4);
    assert!(result.output_path.is_none() && result.findings.is_empty() && !path.exists());
}

fn assert_published(result: PdfaResult, path: &Path) {
    assert_eq!(result.status, "compliant");
    assert_eq!(result.page_count, 4);
    assert!(result.output_path.as_deref() == Some(path_string(path).as_str()));
    assert!(result.findings.is_empty());
}

fn write_fixture(path: &Path, fixture: Fixture) {
    let mut pdf = LopdfDocument::with_version("1.5");
    let root = pdf.new_object_id();
    let [helvetica, times, courier] = ["Helvetica", "Times-Roman", "Courier"].map(|base| {
        pdf.add_object(
            dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => base,
            "Encoding" => "WinAnsiEncoding" },
        )
    });
    let mut kids = Vec::new();
    for angle in ANGLES {
        let group = pdf.new_object_id();
        let (right, top) = if angle % 180 == 0 {
            (465, 310)
        } else {
            (315, 460)
        };
        let contents = pdf.add_object(Stream::new(
            Dictionary::new(),
            page_contents(angle, fixture),
        ));
        let mut page = dictionary! { "Type" => "Page", "Parent" => group, "Contents" => contents,
            "Resources" => dictionary! { "Font" => dictionary! { "F1" => helvetica, "F2" => times, "F3" => courier } },
        };
        if angle == 90 {
            if fixture == Fixture::AmbiguousRotation {
                page.set("Rotate", Object::Null);
            }
            if fixture == Fixture::AmbiguousCrop {
                page.set("CropBox", Object::Null);
            }
        }
        let page = pdf.add_object(page);
        pdf.objects.insert(group, Object::Dictionary(dictionary! {
            "Type" => "Pages", "Parent" => root, "Kids" => vec![Object::Reference(page)], "Count" => 1, "Rotate" => angle,
            "MediaBox" => vec![0.into(), 0.into(), 610.into(), 610.into()],
            "CropBox" => vec![35.into(), 30.into(), right.into(), top.into()],
        }));
        kids.push(Object::Reference(group));
    }
    pdf.objects.insert(
        root,
        Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => 4 }),
    );
    let catalog = pdf.add_object(dictionary! { "Type" => "Catalog", "Pages" => root });
    pdf.trailer.set("Root", catalog);
    pdf.save(path).unwrap();
}

fn page_contents(angle: i32, fixture: Fixture) -> Vec<u8> {
    let mut operations = Vec::new();
    if angle == 90 && fixture == Fixture::Sideways {
        add_line(
            &mut operations,
            "F1",
            14,
            [1, 0, 0, 1, 66, 330],
            b"Sideways source text",
        );
    } else {
        for (font, size, x, y, text) in [
            ("F1", 18, 34, 228, b"Faktura / Invoice 00042".as_slice()),
            ("F2", 16, 43, 181, b"R\xe9sum\xe9 \xc5ngstr\xf6m"),
            ("F3", 14, 38, 133, b"Antal / Qty 007"),
            ("F2", 16, 47, 83, b"Totalt / Total 1 234,50"),
        ] {
            add_line(&mut operations, font, size, upright(angle, x, y), text);
        }
        if angle == 90 && fixture == Fixture::Clipped {
            add_line(
                &mut operations,
                "F1",
                16,
                upright(angle, 424, 40),
                b"Clipped source text",
            );
        }
    }
    Content { operations }.encode().unwrap()
}

fn upright(angle: i32, x: i32, y: i32) -> [i32; 6] {
    match angle {
        0 => [1, 0, 0, 1, 35 + x, 30 + y],
        90 => [0, 1, -1, 0, 315 - y, 30 + x],
        180 => [-1, 0, 0, -1, 465 - x, 310 - y],
        270 => [0, -1, 1, 0, 35 + y, 460 - x],
        _ => unreachable!(),
    }
}

fn add_line(ops: &mut Vec<Operation>, font: &str, size: i32, matrix: [i32; 6], text: &[u8]) {
    ops.extend([
        Operation::new("BT", vec![]),
        Operation::new(
            "Tf",
            vec![Object::Name(font.as_bytes().to_vec()), size.into()],
        ),
        Operation::new("Tm", matrix.into_iter().map(Object::from).collect()),
        Operation::new("Tj", vec![Object::string_literal(text)]),
        Operation::new("ET", vec![]),
    ]);
}
