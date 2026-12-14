use super::*;

const TEXT: &str = "Ångström Ωμέγα Привет";

pub(super) fn run(state: tauri::State<'_, AppState>, dir: &Path) {
    let source = dir.join("box-source.pdf");
    write_cropped_text_pdf(&source, "Anchor text");
    let original = fs::read(&source).unwrap();
    let opened = file::open_file(state.clone(), path_string(&source), None).unwrap();
    let write = |path: &Path, font: Option<&Path>, text: &str, width| {
        edit::apply_direct_content_edits(
            state.clone(),
            opened.doc_id.clone(),
            vec![edit::DirectEditAddition::TextBox {
                page_index: 0,
                bounds: edit::DirectEditBounds {
                    x: 72.,
                    y: 200.,
                    width,
                    height: 40.,
                },
                text: text.into(),
                style: edit::DirectEditTextStyle {
                    font_size: 14.,
                    color: "#0000FF".into(),
                    font_path: font.map(path_string),
                },
            }],
            vec![],
            path_string(path),
        )
    };
    let failed = dir.join("box-refused.pdf");
    let malformed = dir.join("box-malformed.ttf");
    fs::write(&malformed, b"synthetic invalid font").unwrap();
    assert!(write(&failed, None, TEXT, 350.).is_err());
    assert!(write(&failed, Some(&malformed), TEXT, 350.).is_err());
    let oversized = dir.join("box-oversized.ttf");
    fs::File::create(&oversized)
        .unwrap()
        .set_len(16 * 1024 * 1024 + 1)
        .unwrap();
    let error = write(&failed, Some(&oversized), TEXT, 350.).unwrap_err();
    assert!(error.to_string().contains("16 MiB"));
    assert!(!failed.exists());

    for (variable, name, expected) in [
        ("NINEHUNDREDPDF_TEST_FONT", "box-unicode.pdf", TEXT),
        ("NINEHUNDREDPDF_TEST_BENGALI", "box-bengali.pdf", "বাংলা"),
        ("NINEHUNDREDPDF_TEST_ETHIOPIC", "box-ethiopic.pdf", "አማርኛ"),
    ] {
        let Some(selected) = std::env::var_os(variable) else {
            continue;
        };
        let font = Path::new(&selected);
        for (text, width) in [(expected, 5.), ("two\nlines", 350.), ("\u{10ffff}", 350.)] {
            assert!(write(&failed, Some(font), text, width).is_err());
            assert!(!failed.exists());
        }
        let output = dir.join(name);
        let result = write(&output, Some(font), expected, 350.).unwrap();
        assert_eq!(result.added_content_object_count, 1);
        let path = path_string(font);
        assert!(
            !fs::read(&output)
                .unwrap()
                .windows(path.len())
                .any(|s| s == path.as_bytes()),
            "the selected font path leaked into the PDF"
        );

        let copy = file::open_file(state.clone(), path_string(&output), None).unwrap();
        let text = search::extract_page_text(state.clone(), copy.doc_id.clone(), 0).unwrap();
        assert!(
            text.contains("Anchor text") && text.contains(expected),
            "{text:?}"
        );
        for word in expected.split_whitespace() {
            let hits =
                search::search_document(state.clone(), copy.doc_id.clone(), word.into(), true)
                    .unwrap();
            assert_eq!(hits.len(), 1);
            let b = &hits[0].bounds[0];
            assert!(
                b.x >= 71. && b.y >= 199. && b.x + b.width <= 423. && b.y + b.height <= 241.,
                "embedded text moved outside the cropped box: {b:?}"
            );
        }
        file::close_document(state.clone(), copy.doc_id).unwrap();
    }
    assert_eq!(fs::read(&source).unwrap(), original);
    file::close_document(state, opened.doc_id).unwrap();
}
