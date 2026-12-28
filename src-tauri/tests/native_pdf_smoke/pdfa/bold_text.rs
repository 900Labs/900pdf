use super::*;

const BOLD_LINES: [&str; 5] = [
    "Faktura / Årsöversikt 00042",
    "Résumé Ångström",
    "Antal / Qty 007",
    "Totalt / Total 1 234,50",
    "Referens REF-0042",
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum BoldFixture {
    Headings,
    MixedLine,
    Hidden,
    Clipped,
    HelveticaOblique,
    TimesItalic,
}

#[test]
fn native_pdfa_preserves_bold_headings_across_rotations() {
    let dir = unique_temp_dir();
    fs::create_dir_all(&dir).unwrap();
    let app = preserve::build_ocr_disabled_app(&dir);
    let state = app.state::<AppState>();
    let source = dir.join("pdfa-bold-text-source.pdf");
    let selectable = dir.join("pdfa-bold-text-selectable.pdf");
    let image_only = dir.join("pdfa-bold-text-image-only.pdf");
    let refused = dir.join("pdfa-bold-text-refused.pdf");
    write_bold_fixture(&source, BoldFixture::Headings);
    let original = fs::read(&source).unwrap();
    let id = open(&state, &source);
    let ocr = export_pdfa_with_options(state.clone(), id.clone(), path_string(&refused), true);
    assert!(
        matches!(ocr, Err(AppError::InvalidInput(message)) if message.contains("OCR is disabled by admin policy"))
    );
    assert!(!refused.exists());
    check_bold_refusals(&state, &dir, &refused);

    let result = save_selectable(&state, &id, &selectable);
    if result.status == "unavailable" {
        assert_ne!(
            std::env::var("NINEHUNDREDPDF_REQUIRE_PDFA").as_deref(),
            Ok("1"),
            "The required bold-heading PDF/A smoke needs a usable pinned veraPDF validator"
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
        let reference = open(&state, &image_only);
        for doc in [&archive, &reference] {
            let checked = check_pdfa(state.clone(), doc.clone()).unwrap();
            assert_eq!(checked.status, "compliant");
            assert_eq!(checked.page_count, 4);
            assert!(checked.output_path.is_none() && checked.findings.is_empty());
        }

        check_selection(&state, &id, &archive, &reference, &BOLD_LINES, 1.5);
        let saved = fs::read(&selectable).unwrap();
        check_bold_resources(&saved);
        assert!(
            export_pdfa_preserving_text(state.clone(), id.clone(), path_string(&selectable))
                .is_err()
        );
        assert!(fs::read(&selectable).unwrap() == saved);
        file::close_document(state.clone(), archive).unwrap();
        file::close_document(state.clone(), reference).unwrap();
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        check_native_outputs(&dir, "--bold-selectable-only");
    }

    assert!(fs::read(&source).unwrap() == original);
    file::close_document(state, id).unwrap();
    fs::remove_dir_all(dir).unwrap();
}

fn check_bold_refusals(state: &tauri::State<'_, AppState>, dir: &Path, output: &Path) {
    for (name, fixture) in [
        ("same-line-change", BoldFixture::MixedLine),
        ("hidden-heading", BoldFixture::Hidden),
        ("clipped-heading", BoldFixture::Clipped),
        ("helvetica-bold-oblique", BoldFixture::HelveticaOblique),
        ("times-bold-italic", BoldFixture::TimesItalic),
    ] {
        let path = dir.join(format!("pdfa-bold-text-{name}.pdf"));
        write_bold_fixture(&path, fixture);
        let original = fs::read(&path).unwrap();
        let id = open(state, &path);
        let result = save_selectable(state, &id, output);
        assert_eq!(
            result.status, "preserveUnavailable",
            "Unexpected {name} result"
        );
        assert_no_artifact(result, "preserveUnavailable", output);
        assert!(fs::read(&path).unwrap() == original);
        file::close_document(state.clone(), id).unwrap();
    }
}

fn check_bold_resources(bytes: &[u8]) {
    let pdf = LopdfDocument::load_mem(bytes).unwrap();
    for page in pdf.page_iter() {
        let fonts = pdf
            .get_dictionary(page)
            .unwrap()
            .get_deref(b"Resources", &pdf)
            .unwrap()
            .as_dict()
            .unwrap()
            .get_deref(b"Font", &pdf)
            .unwrap()
            .as_dict()
            .unwrap();
        let face = |resource, name| {
            let object_id = fonts.get(resource).unwrap().as_reference().unwrap();
            let font = pdf.get_dictionary(object_id).unwrap();
            assert_eq!(font.get(b"Subtype").unwrap().as_name().unwrap(), b"Type3");
            assert_eq!(font.get(b"Name").unwrap().as_name().unwrap(), name);
            let mapping = font.get(b"ToUnicode").unwrap().as_reference().unwrap();
            assert!(pdf.get_object(mapping).unwrap().as_stream().is_ok());
            (object_id, mapping)
        };
        let helvetica = face(
            b"SELHB".as_slice(),
            b"ArchiveHelveticaBoldSelection".as_slice(),
        );
        let times = face(b"SELTB".as_slice(), b"ArchiveTimesBoldSelection".as_slice());
        assert_ne!(helvetica.0, times.0);
        assert_ne!(helvetica.1, times.1);

        let page_contents = Content::decode_strict(&pdf.get_page_content(page)).unwrap();
        let selection_fonts: Vec<_> = page_contents
            .operations
            .iter()
            .filter(|op| op.operator == "Tf")
            .map(|op| op.operands[0].as_name().unwrap())
            .collect();
        assert_eq!(
            selection_fonts,
            [b"SELHB".as_slice(), b"SELTB", b"SEL", b"SELT", b"SELC"]
        );
    }
}

fn write_bold_fixture(path: &Path, fixture: BoldFixture) {
    write_fixture(path, Fixture::Upright);
    let mut pdf = LopdfDocument::load(path).unwrap();
    let helvetica = if fixture == BoldFixture::HelveticaOblique {
        "Helvetica-BoldOblique"
    } else {
        "Helvetica-Bold"
    };
    let times = if fixture == BoldFixture::TimesItalic {
        "Times-BoldItalic"
    } else {
        "Times-Bold"
    };
    let [helvetica, times] = [helvetica, times].map(|base| {
        pdf.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => base,
            "Encoding" => "WinAnsiEncoding",
        })
    });
    for (angle, page) in ANGLES.into_iter().zip(pdf.get_pages().into_values()) {
        let mut operations = Vec::new();
        let heading_x = if angle == 90 && fixture == BoldFixture::Clipped {
            420
        } else {
            34
        };
        add_line(
            &mut operations,
            "F4",
            22,
            upright(angle, heading_x, 228),
            b"Faktura / \xc5rs\xf6versikt 00042",
        );
        if angle == 90 {
            match fixture {
                BoldFixture::MixedLine => {
                    let end = operations.pop().unwrap();
                    operations.extend([
                        Operation::new("Tf", vec![Object::Name(b"F1".to_vec()), 22.into()]),
                        Operation::new("Tj", vec![Object::string_literal(b"regular suffix")]),
                        end,
                    ]);
                }
                BoldFixture::Hidden => {
                    // Switch rendering mode immediately before painting the first heading.
                    let paint = operations.len() - 2;
                    operations.insert(paint, Operation::new("Tr", vec![3.into()]));
                    operations.insert(0, Operation::new("q", vec![]));
                    operations.push(Operation::new("Q", vec![]));
                }
                _ => {}
            }
        }
        for (font, size, x, y, text) in [
            ("F5", 20, 43, 181, b"R\xe9sum\xe9 \xc5ngstr\xf6m".as_slice()),
            ("F1", 14, 38, 133, b"Antal / Qty 007"),
            ("F2", 16, 47, 83, b"Totalt / Total 1 234,50"),
            ("F3", 13, 53, 41, b"Referens REF-0042"),
        ] {
            add_line(&mut operations, font, size, upright(angle, x, y), text);
        }
        let stream = pdf.get_page_contents(page)[0];
        pdf.get_object_mut(stream)
            .unwrap()
            .as_stream_mut()
            .unwrap()
            .set_content(Content { operations }.encode().unwrap());
        let fonts = pdf
            .get_dictionary_mut(page)
            .unwrap()
            .get_mut(b"Resources")
            .unwrap()
            .as_dict_mut()
            .unwrap()
            .get_mut(b"Font")
            .unwrap()
            .as_dict_mut()
            .unwrap();
        fonts.set("F4", helvetica);
        fonts.set("F5", times);
    }
    pdf.save(path).unwrap();
}
