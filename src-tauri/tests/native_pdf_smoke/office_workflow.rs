use super::*;

/// Follow a large document through several generations of copies. Every page
/// has its own label so a correct page count cannot mask a reordered output.
pub(super) fn run(state: tauri::State<'_, AppState>, dir: &Path) {
    let source = dir.join("office-source.pdf");
    let reversed = dir.join("office-reversed.pdf");
    let extracted = dir.join("office-extracted.pdf");
    let duplicated = dir.join("office-duplicated.pdf");
    let cropped = dir.join("office-cropped.pdf");
    let saved = dir.join("office-saved.pdf");
    let labels: Vec<_> = (1..=120).map(|i| format!("Page {i:03}")).collect();
    write_text_pdf(
        &source,
        &labels.iter().map(String::as_str).collect::<Vec<_>>(),
    );
    let original = fs::read(&source).unwrap();
    let open = |p: &Path| file::open_file(state.clone(), path_string(p), None).unwrap();

    edit::reorder_pages(
        state.clone(),
        open(&source).doc_id,
        (0..120).rev().collect(),
        path_string(&reversed),
    )
    .unwrap();
    edit::extract_pages(
        state.clone(),
        open(&reversed).doc_id,
        (5..115).collect(),
        path_string(&extracted),
    )
    .unwrap();
    edit::duplicate_pages(
        state.clone(),
        open(&extracted).doc_id,
        vec![0, 109],
        path_string(&duplicated),
    )
    .unwrap();
    edit::crop_pages(
        state.clone(),
        open(&duplicated).doc_id,
        (0..112).collect(),
        edit::CropMargins {
            top: 12.0,
            bottom: 12.0,
            left: 18.0,
            right: 18.0,
        },
        path_string(&cropped),
    )
    .unwrap();
    file::save_file(state.clone(), open(&cropped).doc_id, path_string(&saved)).unwrap();

    let result = open(&saved);
    assert_eq!(result.page_count, 112);
    let order = std::iter::once(115)
        .chain((6..=115).rev())
        .chain(std::iter::once(6));
    for (index, label) in order.enumerate() {
        let text =
            search::extract_page_text(state.clone(), result.doc_id.clone(), index as u32).unwrap();
        assert_eq!(text.trim(), format!("Page {label:03}"), "index {index}");
        let dims = render::get_page_dimensions(state.clone(), result.doc_id.clone(), index as u32)
            .unwrap();
        assert_eq!((dims.width, dims.height), (576.0, 768.0));
    }
    assert_eq!(fs::read(source).unwrap(), original);
}
