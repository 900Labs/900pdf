use super::*;

pub(super) fn run(state: tauri::State<'_, AppState>, temp_dir: &Path) {
    replaced_page_source(state.clone(), temp_dir);
    updated_form_source(state, temp_dir);
}

fn replaced_page_source(state: tauri::State<'_, AppState>, temp_dir: &Path) {
    let source = temp_dir.join("revision-pages.pdf");
    let replacement = temp_dir.join("revision-replacement.pdf");
    let output = temp_dir.join("revision-existing-output.pdf");
    let direct_output = temp_dir.join("revision-direct-output.pdf");
    let copy = temp_dir.join("revision-save-as.pdf");
    let batch_output = temp_dir.join("revision-batch-optimized.pdf");
    write_text_pdf(&source, &["Original first page", "Original second page"]);
    write_text_pdf(
        &replacement,
        &["Replaced first page", "Replaced second page"],
    );
    write_text_pdf(&output, &["Existing destination"]);
    let output_bytes = fs::read(&output).unwrap();
    let replacement_bytes = fs::read(&replacement).unwrap();

    let opened = file::open_file(state.clone(), path_string(&source), None).unwrap();
    assert_eq!(opened.page_count, 2);
    fs::rename(&replacement, &source).unwrap();

    let doc_id = opened.doc_id;
    let output_path = path_string(&output);
    assert_revision_rejected(edit::delete_pages(
        state.clone(),
        doc_id.clone(),
        vec![1],
        output_path.clone(),
    ));
    assert_revision_rejected(edit::reorder_pages(
        state.clone(),
        doc_id.clone(),
        vec![1, 0],
        output_path.clone(),
    ));
    assert_revision_rejected(edit::insert_blank_pages(
        state.clone(),
        doc_id.clone(),
        Some(0),
        1,
        None,
        None,
        output_path.clone(),
    ));
    assert_revision_rejected(edit::rotate_pages(
        state.clone(),
        doc_id.clone(),
        vec![0],
        90,
        output_path.clone(),
    ));
    assert_revision_rejected(edit::extract_pages(
        state.clone(),
        doc_id.clone(),
        vec![0],
        output_path.clone(),
    ));
    assert_revision_rejected(edit::duplicate_pages(
        state.clone(),
        doc_id.clone(),
        vec![0],
        output_path.clone(),
    ));
    assert_revision_rejected(edit::crop_pages(
        state.clone(),
        doc_id.clone(),
        vec![0],
        edit::CropMargins {
            top: 1.0,
            left: 1.0,
            bottom: 1.0,
            right: 1.0,
        },
        output_path.clone(),
    ));
    let import = temp_dir.join("revision-import.pdf");
    write_text_pdf(&import, &["Imported page"]);
    assert_revision_rejected(edit::insert_pdf_pages(
        state.clone(),
        doc_id.clone(),
        path_string(&import),
        None,
        Some(0),
        output_path.clone(),
    ));
    assert_revision_rejected(edit::replace_pages_from_pdf(
        state.clone(),
        doc_id.clone(),
        vec![1],
        path_string(&import),
        None,
        output_path.clone(),
    ));
    assert_revision_rejected(edit::apply_direct_content_edits(
        state.clone(),
        doc_id.clone(),
        vec![edit::DirectEditAddition::TextBox {
            page_index: 0,
            bounds: edit::DirectEditBounds {
                x: 10.0,
                y: 10.0,
                width: 100.0,
                height: 24.0,
            },
            text: "New local text".into(),
            style: edit::DirectEditTextStyle {
                font_path: None,
                font_size: 12.0,
                color: "#000000".into(),
            },
        }],
        Vec::new(),
        path_string(&direct_output),
    ));
    assert!(!direct_output.exists());
    assert_revision_rejected(edit::inspect_direct_page_objects(
        state.clone(),
        doc_id.clone(),
        0,
    ));
    assert_revision_rejected(export::optimize_pdf_lossless(
        state.clone(),
        doc_id.clone(),
        output_path.clone(),
    ));
    assert_revision_rejected(accessibility::inspect_pdf_accessibility(
        state.clone(),
        doc_id.clone(),
    ));
    assert_revision_rejected(accessibility::inspect_pdf_tag_tree(
        state.clone(),
        doc_id.clone(),
    ));
    assert_revision_rejected(accessibility::inspect_page_boxes(
        state.clone(),
        doc_id.clone(),
        0,
    ));
    assert_revision_rejected(protect::update_document_metadata(
        state.clone(),
        doc_id.clone(),
        protect::MetadataUpdates {
            title: Some("New local title".into()),
            ..Default::default()
        },
        output_path.clone(),
    ));
    assert_revision_rejected(protect::scrub_document_metadata(
        state.clone(),
        doc_id.clone(),
        output_path.clone(),
    ));
    assert_revision_rejected(signatures::flatten_pdf(
        state.clone(),
        doc_id.clone(),
        vec![signatures::FlattenPlacement {
            id: "local-overlay".into(),
            page_index: 0,
            kind: signatures::FlattenPlacementKind::Text,
            bounds: signatures::FlattenBounds {
                x: 10.0,
                y: 10.0,
                width: 100.0,
                height: 24.0,
            },
            text: Some("New local overlay".into()),
            image_data: None,
            color: Some("#000000".into()),
            opacity: None,
        }],
        Vec::new(),
        None,
        None,
        output_path,
    ));
    assert_eq!(fs::read(&output).unwrap(), output_bytes);
    assert_eq!(fs::read(&source).unwrap(), replacement_bytes);

    // Save As serializes the original PDFium handle instead of reopening the path.
    file::save_file(state.clone(), doc_id.clone(), path_string(&copy)).unwrap();
    assert_pdf_search_contains(state.clone(), &copy, "Original first page");

    // A batch job given the path explicitly processes the file now at that path.
    let result = batch::run_batch_job(
        state.clone(),
        batch::BatchJob {
            id: "revision-test-optimize".into(),
            label: None,
            operation: batch::BatchOperation::Optimize {
                input_path: path_string(&source),
                output_path: path_string(&batch_output),
            },
        },
    )
    .unwrap();
    assert_eq!(result.status, batch::BatchJobStatus::Succeeded);
    assert_pdf_search_contains(state.clone(), &batch_output, "Replaced first page");
    file::close_document(state, doc_id).unwrap();
}

fn updated_form_source(state: tauri::State<'_, AppState>, temp_dir: &Path) {
    let source = temp_dir.join("revision-form.pdf");
    let output = temp_dir.join("revision-form-output.pdf");
    write_form_pdf(&source);
    write_text_pdf(&output, &["Existing form destination"]);
    let output_bytes = fs::read(&output).unwrap();

    let opened = file::open_file(state.clone(), path_string(&source), None).unwrap();
    let fields = forms::get_form_fields(state.clone(), opened.doc_id.clone()).unwrap();
    assert_eq!(find_form_field(&fields, "applicant.name").value, "Sam");

    // Change the body in place while preserving the original size, xref and fields.
    let mut changed = fs::read(&source).unwrap();
    let old_text = b"AcroForm smoke";
    let new_text = b"replaced text!";
    let start = changed
        .windows(old_text.len())
        .position(|bytes| bytes == old_text)
        .unwrap();
    changed[start..start + old_text.len()].copy_from_slice(new_text);
    fs::write(&source, &changed).unwrap();

    let updates = vec![forms::FormValueUpdate {
        field_name: "applicant.name".into(),
        value: "Reopened form".into(),
    }];
    assert_revision_rejected(forms::save_filled_form(
        state.clone(),
        opened.doc_id.clone(),
        updates.clone(),
        path_string(&output),
    ));
    assert_revision_rejected(forms::get_form_fields(state.clone(), opened.doc_id.clone()));
    assert_eq!(fs::read(&output).unwrap(), output_bytes);
    assert_eq!(fs::read(&source).unwrap(), changed);

    file::close_document(state.clone(), opened.doc_id).unwrap();
    let reopened = file::open_file(state.clone(), path_string(&source), None).unwrap();
    forms::save_filled_form(
        state.clone(),
        reopened.doc_id.clone(),
        updates,
        path_string(&output),
    )
    .unwrap();
    assert_pdf_search_contains(state.clone(), &output, "replaced text!");
    file::close_document(state, reopened.doc_id).unwrap();
}

fn assert_revision_rejected<T>(result: AppResult<T>) {
    let error = result
        .err()
        .expect("an open tab's changed source must be rejected");
    assert!(error.to_string().contains("changed on disk"), "{error}");
}
