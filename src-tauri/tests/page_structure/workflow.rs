use super::*;

/// Prepare a duplicate of the body page as a cover. Only the cover should
/// change shape. References to the original body must still reach that page.
pub(super) fn check(state: tauri::State<'_, AppState>, workspace: &Workspace) {
    let source = workspace.0.join("report.pdf");
    let duplicate = workspace.0.join("report-duplicate.pdf");
    let rotated = workspace.0.join("report-rotated.pdf");
    let cropped = workspace.0.join("report-cropped.pdf");
    let reordered = workspace.0.join("report-reordered.pdf");
    let saved = workspace.0.join("report-saved.pdf");
    write_nested_pdf(&source, "Annual report", 12);
    add_nested_page_labels(&source);

    let original = fs::read(&source).unwrap();
    let artwork = render_pages(&state, &source);
    copy_from(&state, &source, |id| {
        edit::duplicate_pages(state.clone(), id, vec![1], path_string(&duplicate)).unwrap();
    });
    copy_from(&state, &duplicate, |id| {
        // Undo the inherited 90 degree rotation on the duplicate only.
        edit::rotate_pages(state.clone(), id, vec![2], 270, path_string(&rotated)).unwrap();
    });
    copy_from(&state, &rotated, |id| {
        edit::crop_pages(
            state.clone(),
            id,
            vec![2],
            edit::CropMargins {
                top: 5.,
                right: 13.,
                bottom: 7.,
                left: 11.,
            },
            path_string(&cropped),
        )
        .unwrap();
    });
    copy_from(&state, &cropped, |id| {
        let result =
            edit::reorder_pages(state.clone(), id, vec![2, 0, 1], path_string(&reordered)).unwrap();
        assert!(result.is_none());
    });
    copy_from(&state, &reordered, |id| {
        file::save_file(state.clone(), id, path_string(&saved)).unwrap();
    });

    let body = image::load_from_memory(&artwork[1]).unwrap().to_rgb8();
    assert_eq!(body.dimensions(), (228, 424));
    let upright = image::imageops::rotate270(&body);
    let expected = image::imageops::crop_imm(&upright, 11, 5, 400, 216).to_image();
    let output = render_pages(&state, &saved);
    assert_eq!(output.len(), 3);
    assert!(has_artwork(&output[0]));
    assert!(
        image::load_from_memory(&output[0]).unwrap().to_rgb8() == expected,
        "The new cover must match the rotated and cropped source pixels"
    );
    assert!(
        output[1..] == artwork,
        "The intro and original body must be unchanged"
    );
    assert_navigation(&saved, "Annual report", &[2, 3], 3);
    assert_label_ranges(
        &saved,
        &[("D", "Body-", 7), ("r", "Intro-", 5), ("D", "Body-", 7)],
    );

    let pdf = Document::load(&saved).unwrap();
    let pages = pdf.get_pages();
    for number in [1, 3] {
        let links = pdf.get_page_annotations(pages[&number]).unwrap();
        assert_eq!(links.len(), 1);
        assert_eq!(destination_page(links[0].get(b"Dest").unwrap()), pages[&2]);
    }
    assert!(fs::read(source).unwrap() == original);
}

fn copy_from(state: &tauri::State<'_, AppState>, path: &Path, save: impl FnOnce(String)) {
    let before = fs::read(path).unwrap();
    let doc = file::open_file(state.clone(), path_string(path), None).unwrap();
    save(doc.doc_id.clone());
    file::close_document(state.clone(), doc.doc_id).unwrap();
    assert!(
        fs::read(path).unwrap() == before,
        "A copy operation changed its input"
    );
}
