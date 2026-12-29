use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{Arc, Mutex};

use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};
use ninehundredpdf_lib::commands::{annotate, batch, bookmarks, edit, file, forms, render};
use ninehundredpdf_lib::pdf_engine::{renderer::document_id_from_file, PdfEngine};
use ninehundredpdf_lib::storage::annotations::{AnnotationBounds, AnnotationInput, AnnotationType};
use ninehundredpdf_lib::storage::Database;
use ninehundredpdf_lib::utils::base64::decode_standard;
use ninehundredpdf_lib::utils::error::{AppError, AppResult};
use ninehundredpdf_lib::AppState;
use tauri::Manager;

#[path = "page_structure/copies.rs"]
mod copies;
#[path = "page_structure/workflow.rs"]
mod workflow;

struct Workspace(PathBuf);

impl Workspace {
    fn new() -> Self {
        let path =
            std::env::temp_dir().join(format!("900pdf-page-structure-{}", uuid::Uuid::new_v4()));
        fs::create_dir(&path).expect("fixture directory");
        Self(path)
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn fixture_app(workspace: &Workspace) -> tauri::App<tauri::test::MockRuntime> {
    let app_data_dir = workspace.0.join("app-data");
    tauri::test::mock_builder()
        .manage(AppState {
            engine: PdfEngine::new().expect("PDFium"),
            open_documents: Arc::new(Mutex::new(HashMap::new())),
            db: Arc::new(Mutex::new(Database::new(&app_data_dir).unwrap())),
            app_data_dir,
        })
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .unwrap()
}

#[test]
fn structural_edits_preserve_inherited_art_and_local_destinations() {
    let workspace = Workspace::new();
    let primary = workspace.0.join("primary.pdf");
    let secondary = workspace.0.join("secondary.pdf");
    write_nested_pdf(&primary, "Original report", 0);
    add_nested_page_labels(&primary);
    write_nested_pdf(&secondary, "Imported appendix", 40);
    let primary_bytes = fs::read(&primary).unwrap();
    let secondary_bytes = fs::read(&secondary).unwrap();

    let app = fixture_app(&workspace);
    let state = app.state::<AppState>();
    assert_page_edits_preserve_open_destination(state.clone(), &workspace);
    assert_page_edits_require_separate_output(state.clone(), &workspace);
    assert_page_edits_reject_ambiguous_geometry(state.clone(), &workspace);
    assert_split_stages_every_part(state.clone(), &workspace);
    workflow::check(state.clone(), &workspace);

    let original = render_pages(&state, &primary);
    let imported = render_pages(&state, &secondary);
    assert_ne!(original[0], original[1]);
    assert_ne!(original[0], imported[0]);
    assert!(original.iter().chain(&imported).all(|png| has_artwork(png)));

    let unlabeled = workspace.0.join("unlabeled-merged.pdf");
    assert!(run_merge(&[&secondary, &secondary], &unlabeled)
        .status
        .success());
    assert!(!Document::load(&unlabeled)
        .unwrap()
        .catalog()
        .unwrap()
        .has(b"PageLabels"));
    let second_doc = file::open_file(state.clone(), path_string(&secondary), None).unwrap();
    let unlabeled_reorder = workspace.0.join("unlabeled-reorder.pdf");
    edit::reorder_pages(
        state.clone(),
        second_doc.doc_id.clone(),
        vec![1, 0],
        path_string(&unlabeled_reorder),
    )
    .unwrap();
    assert!(!Document::load(&unlabeled_reorder)
        .unwrap()
        .catalog()
        .unwrap()
        .has(b"PageLabels"));
    file::close_document(state.clone(), second_doc.doc_id).unwrap();

    let doc = file::open_file(state.clone(), path_string(&primary), None).unwrap();
    let reordered = workspace.0.join("reordered.pdf");
    let result = edit::reorder_pages(
        state.clone(),
        doc.doc_id.clone(),
        vec![1, 0],
        path_string(&reordered),
    )
    .unwrap();
    assert!(result.is_none());
    assert_eq!(
        render_pages(&state, &reordered),
        vec![original[1].clone(), original[0].clone()]
    );
    assert_navigation(&reordered, "Original report", &[2, 1], 1);
    assert_label_ranges(&reordered, &[("D", "Body-", 7), ("r", "Intro-", 5)]);

    let extracted = workspace.0.join("extracted.pdf");
    edit::extract_pages(
        state.clone(),
        doc.doc_id.clone(),
        vec![1],
        path_string(&extracted),
    )
    .unwrap();
    assert_eq!(render_pages(&state, &extracted), vec![original[1].clone()]);
    assert_navigation(&extracted, "Original report", &[1], 1);
    assert_label_ranges(&extracted, &[("D", "Body-", 7)]);
    let extracted_doc = Document::load(&extracted).unwrap();
    let page = *extracted_doc.get_pages().get(&1).unwrap();
    assert!(!extracted_doc.catalog().unwrap().has(b"OpenAction"));
    assert!(!extracted_doc.get_page_annotations(page).unwrap()[0].has(b"Dest"));

    let duplicate = workspace.0.join("duplicate.pdf");
    edit::duplicate_pages(
        state.clone(),
        doc.doc_id.clone(),
        vec![1],
        path_string(&duplicate),
    )
    .unwrap();
    assert_eq!(
        render_pages(&state, &duplicate),
        vec![
            original[0].clone(),
            original[1].clone(),
            original[1].clone()
        ]
    );
    assert_navigation(&duplicate, "Original report", &[1, 2], 2);

    let inserted = workspace.0.join("inserted.pdf");
    edit::insert_pdf_pages(
        state.clone(),
        doc.doc_id.clone(),
        path_string(&secondary),
        Some(vec![1]),
        None,
        path_string(&inserted),
    )
    .unwrap();
    assert_eq!(
        render_pages(&state, &inserted),
        vec![
            imported[1].clone(),
            original[0].clone(),
            original[1].clone()
        ]
    );
    assert_navigation(&inserted, "Original report", &[2, 3, 1], 3);

    let merged = workspace.0.join("merged.pdf");
    let cli = run_merge(&[&primary, &secondary], &merged);
    assert!(
        cli.status.success(),
        "{}",
        String::from_utf8_lossy(&cli.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&cli.stdout).unwrap();
    assert_eq!(report["succeeded"], 1);
    assert_eq!(render_pages(&state, &merged), [original, imported].concat());
    assert_navigation(&merged, "Original report", &[1, 2, 3, 4], 2);
    assert_label_ranges(
        &merged,
        &[
            ("r", "Intro-", 5),
            ("D", "Body-", 7),
            ("D", "", 1),
            ("D", "", 2),
        ],
    );

    let repeated = workspace.0.join("repeated.pdf");
    assert!(run_merge(&[&primary, &primary], &repeated).status.success());
    assert_navigation(&repeated, "Original report", &[1, 2, 3, 4], 2);
    let repeated = Document::load(&repeated).unwrap();
    let pages = repeated.get_pages();
    for (linked_page, target) in [(2, 1), (4, 3)] {
        let annotation = repeated.get_page_annotations(pages[&linked_page]).unwrap()[0];
        assert_eq!(
            destination_page(annotation.get(b"Dest").unwrap()),
            pages[&target]
        );
    }

    let supplement = workspace.0.join("supplement.pdf");
    write_nested_pdf(&supplement, "Supplement", 10);
    add_form_and_layer(&supplement, "email", true);
    let second_form = workspace.0.join("second-form.pdf");
    write_nested_pdf(&second_form, "Second form", 20);
    add_form_and_layer(&second_form, "phone", false);

    let with_form = workspace.0.join("with-form.pdf");
    assert!(
        run_merge(&[&primary, &supplement, &second_form], &with_form)
            .status
            .success()
    );
    let reopened = file::open_file(state.clone(), path_string(&with_form), None).unwrap();
    let fields = forms::get_form_fields(state.clone(), reopened.doc_id.clone()).unwrap();
    assert_eq!(
        fields
            .iter()
            .map(|field| (field.name.as_str(), field.widgets[0].page_index))
            .collect::<Vec<_>>(),
        [("email", 3), ("phone", 5)]
    );
    file::close_document(state.clone(), reopened.doc_id).unwrap();
    let rendered_supplement = render_pages(&state, &supplement);
    assert!(!has_artwork(&rendered_supplement[0]));
    assert_eq!(
        &render_pages(&state, &with_form)[2..4],
        &rendered_supplement
    );

    let conflicting = workspace.0.join("conflicting.pdf");
    fs::write(&conflicting, b"existing output").unwrap();
    let failed = run_merge(&[&second_form, &second_form], &conflicting);
    assert!(!failed.status.success());
    assert!(String::from_utf8_lossy(&failed.stdout).contains("same field group 'phone'"));
    assert_eq!(fs::read(&conflicting).unwrap(), b"existing output");

    assert_eq!(fs::read(&primary).unwrap(), primary_bytes);
    assert_eq!(fs::read(&secondary).unwrap(), secondary_bytes);
    let in_place = workspace.0.join("in-place.pdf");
    write_nested_pdf(&in_place, "In-place report", 15);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&in_place, fs::Permissions::from_mode(0o640)).unwrap();
    }
    let original = render_pages(&state, &in_place);
    let in_place_doc = file::open_file(state.clone(), path_string(&in_place), None).unwrap();
    let note = annotate::create_annotation(
        state.clone(),
        in_place_doc.doc_id.clone(),
        AnnotationInput {
            page_index: 0,
            annotation_type: AnnotationType::TextNote,
            stroke: None,
            status: None,
            color: None,
            content: Some("Move with the first source page".into()),
            bounds: AnnotationBounds {
                x: 10.0,
                y: 10.0,
                width: 20.0,
                height: 20.0,
            },
        },
    )
    .unwrap();
    let bookmark = bookmarks::add_bookmark(
        state.clone(),
        in_place_doc.doc_id.clone(),
        1,
        Some("Second source page".into()),
    )
    .unwrap();
    let original_bytes = fs::read(&in_place).unwrap();
    assert!(edit::merge_pdfs(
        state.clone(),
        vec![path_string(&in_place), path_string(&secondary)],
        path_string(&in_place)
    )
    .is_err());
    assert_eq!(fs::read(&in_place).unwrap(), original_bytes);

    let collision = workspace.0.join("already-reordered.pdf");
    edit::reorder_pages(
        state.clone(),
        in_place_doc.doc_id.clone(),
        vec![1, 0],
        path_string(&collision),
    )
    .unwrap();
    let other_doc = file::open_file(state.clone(), path_string(&collision), None).unwrap();
    let other_bytes = fs::read(&collision).unwrap();
    assert!(edit::reorder_pages(
        state.clone(),
        in_place_doc.doc_id.clone(),
        vec![1, 0],
        path_string(&collision),
    )
    .is_err());
    assert_eq!(fs::read(&collision).unwrap(), other_bytes);
    assert!(edit::reorder_pages(
        state.clone(),
        in_place_doc.doc_id.clone(),
        vec![1, 0],
        path_string(&in_place),
    )
    .is_err());
    assert_eq!(fs::read(&in_place).unwrap(), original_bytes);
    file::close_document(state.clone(), other_doc.doc_id).unwrap();

    // Fail at COMMIT after the staged bytes are installed and reopened. On
    // Windows the backup is a hard link to the still-open original.
    let db = rusqlite::Connection::open(workspace.0.join("app-data/900pdf.db")).unwrap();
    db.execute_batch(
        "CREATE TABLE reorder_test_parent (id INTEGER PRIMARY KEY);
         CREATE TABLE reorder_test_child (
             parent INTEGER REFERENCES reorder_test_parent(id) DEFERRABLE INITIALLY DEFERRED
         );
         CREATE TRIGGER reorder_test_commit_failure AFTER UPDATE OF doc_id ON annotations
         BEGIN INSERT INTO reorder_test_child(parent) VALUES (123); END;",
    )
    .unwrap();
    let failed = edit::reorder_pages(
        state.clone(),
        in_place_doc.doc_id.clone(),
        vec![1, 0],
        path_string(&in_place),
    )
    .expect_err("the deferred constraint should fail when committing the reorder");
    assert!(failed.to_string().contains("original restored"), "{failed}");
    assert_eq!(fs::read(&in_place).unwrap(), original_bytes);
    let notes =
        annotate::get_annotations(state.clone(), in_place_doc.doc_id.clone(), None).unwrap();
    assert_eq!(
        (notes[0].id.as_str(), notes[0].page_index),
        (note.id.as_str(), 0)
    );
    let retained = bookmarks::get_bookmarks(state.clone(), in_place_doc.doc_id.clone()).unwrap();
    assert_eq!(
        (retained[0].id.as_str(), retained[0].page_index),
        (bookmark.id.as_str(), 1)
    );
    let still_open =
        render::render_page(state.clone(), in_place_doc.doc_id.clone(), 0, 72.0).unwrap();
    assert_eq!(decode_standard(&still_open.data).unwrap(), original[0]);
    assert!(!fs::read_dir(&workspace.0).unwrap().any(|entry| {
        let entry = entry.unwrap();
        entry.file_name().to_string_lossy().starts_with(".900pdf-")
    }));
    db.execute_batch(
        "DROP TRIGGER reorder_test_commit_failure;
         DROP TABLE reorder_test_child;
         DROP TABLE reorder_test_parent;",
    )
    .unwrap();
    drop(db);

    let updated = edit::reorder_pages(
        state.clone(),
        in_place_doc.doc_id.clone(),
        vec![1, 0],
        path_string(&in_place),
    )
    .unwrap()
    .expect("an in-place reorder should return the refreshed document");
    assert_ne!(in_place_doc.doc_id, updated.doc_id);
    let annotations =
        annotate::get_annotations(state.clone(), updated.doc_id.clone(), None).unwrap();
    assert_eq!(
        (annotations[0].id.as_str(), annotations[0].page_index),
        (note.id.as_str(), 1)
    );
    let bookmarks = bookmarks::get_bookmarks(state.clone(), updated.doc_id.clone()).unwrap();
    assert_eq!(
        (bookmarks[0].id.as_str(), bookmarks[0].page_index),
        (bookmark.id.as_str(), 0)
    );
    assert!(render::render_page(state.clone(), in_place_doc.doc_id.clone(), 0, 72.0).is_err());
    let live_first_page =
        render::render_page(state.clone(), updated.doc_id.clone(), 0, 72.0).unwrap();
    assert_eq!(decode_standard(&live_first_page.data).unwrap(), original[1]);
    assert_eq!(
        render_pages(&state, &in_place),
        vec![original[1].clone(), original[0].clone()]
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&in_place).unwrap().permissions().mode() & 0o777,
            0o640
        );
    }
    file::close_document(state.clone(), updated.doc_id).unwrap();
    file::close_document(state, doc.doc_id).unwrap();
}

fn assert_page_edits_preserve_open_destination(
    state: tauri::State<'_, AppState>,
    workspace: &Workspace,
) {
    let source = workspace.0.join("source.pdf");
    let destination = workspace.0.join("source_part_2.pdf");
    write_nested_pdf(&source, "Source", 0);
    write_nested_pdf(&destination, "Other open tab", 40);
    let source_bytes = fs::read(&source).unwrap();
    let destination_bytes = fs::read(&destination).unwrap();
    let destination_hash = document_id_from_file(&destination).unwrap();
    let source_tab = file::open_file(state.clone(), path_string(&source), None).unwrap();
    let destination_tab = file::open_file(state.clone(), path_string(&destination), None).unwrap();
    assert_ne!(source_tab.doc_id, destination_tab.doc_id);
    let initial_render =
        render::render_page(state.clone(), destination_tab.doc_id.clone(), 0, 72.0).unwrap();

    let assert_blocked = |operation: &str, result: AppResult<()>| {
        let error = result.expect_err(operation);
        assert!(
            matches!(error, AppError::InvalidInput(ref message) if message.contains("Cannot overwrite an open PDF")),
            "{operation} returned {error}"
        );
        assert_eq!(fs::read(&source).unwrap(), source_bytes, "{operation}");
        assert_eq!(
            fs::read(&destination).unwrap(),
            destination_bytes,
            "{operation}"
        );
        assert_eq!(
            document_id_from_file(&destination).unwrap(),
            destination_hash,
            "{operation}"
        );
        let live_render =
            render::render_page(state.clone(), destination_tab.doc_id.clone(), 0, 72.0).unwrap();
        assert_eq!(live_render.data, initial_render.data, "{operation}");
    };
    assert_blocked(
        "Delete",
        edit::delete_pages(
            state.clone(),
            source_tab.doc_id.clone(),
            vec![0],
            path_string(&destination),
        ),
    );
    assert_blocked(
        "Extract",
        edit::extract_pages(
            state.clone(),
            source_tab.doc_id.clone(),
            vec![1],
            path_string(&destination),
        ),
    );
    assert_blocked(
        "Split",
        edit::split_pdf(
            state.clone(),
            path_string(&source),
            vec![
                edit::PageRange { start: 0, end: 0 },
                edit::PageRange { start: 1, end: 1 },
            ],
            path_string(&workspace.0),
        )
        .map(|_| ()),
    );
    assert!(!workspace.0.join("source_part_1.pdf").exists());

    file::close_document(state.clone(), destination_tab.doc_id).unwrap();
    let closed = edit::split_pdf(
        state.clone(),
        path_string(&source),
        vec![
            edit::PageRange { start: 0, end: 0 },
            edit::PageRange { start: 1, end: 1 },
        ],
        path_string(&workspace.0),
    )
    .unwrap_err();
    assert!(
        matches!(closed, AppError::InvalidInput(message) if message.contains("Split output already exists"))
    );
    assert!(!workspace.0.join("source_part_1.pdf").exists());
    assert_eq!(fs::read(&destination).unwrap(), destination_bytes);
    file::close_document(state, source_tab.doc_id).unwrap();
}

fn assert_page_edits_require_separate_output(
    state: tauri::State<'_, AppState>,
    workspace: &Workspace,
) {
    let source = workspace.0.join("separate-output-source.pdf");
    let alias = workspace.0.join("separate-output-alias.pdf");
    let imported = workspace.0.join("protected-import.pdf");
    write_nested_pdf(&source, "Source requiring a separate output", 17);
    write_nested_pdf(&imported, "Imported source becomes read-only", 23);
    fs::hard_link(&source, &alias).unwrap();
    let original = fs::read(&source).unwrap();
    let import_bytes = fs::read(&imported).unwrap();
    let opened = file::open_file(state.clone(), path_string(&source), None).unwrap();
    let id = opened.doc_id;
    let original_render = render::render_page(state.clone(), id.clone(), 0, 72.0).unwrap();
    let bookmark =
        bookmarks::add_bookmark(state.clone(), id.clone(), 0, Some("Original".into())).unwrap();
    let note = annotate::create_annotation(
        state.clone(),
        id.clone(),
        AnnotationInput {
            page_index: 0,
            annotation_type: AnnotationType::TextNote,
            stroke: None,
            status: None,
            color: None,
            content: Some("Keep this note on the live source".into()),
            bounds: AnnotationBounds {
                x: 10.0,
                y: 10.0,
                width: 20.0,
                height: 20.0,
            },
        },
    )
    .unwrap();
    let assert_separate = |result: AppResult<()>| {
        let error = result.unwrap_err();
        assert!(
            matches!(error, AppError::InvalidInput(ref message) if message.contains("requires a separate output PDF")),
            "{error}"
        );
        assert_eq!(fs::read(&source).unwrap(), original);
        assert_eq!(fs::read(&alias).unwrap(), original);
    };
    assert_separate(edit::rotate_pages(
        state.clone(),
        id.clone(),
        vec![0],
        90,
        path_string(&source),
    ));
    assert_separate(edit::delete_pages(
        state.clone(),
        id.clone(),
        vec![0],
        path_string(&alias),
    ));
    assert_separate(edit::extract_pages(
        state.clone(),
        id.clone(),
        vec![1],
        path_string(&source),
    ));
    assert_separate(edit::duplicate_pages(
        state.clone(),
        id.clone(),
        vec![0],
        path_string(&alias),
    ));
    #[cfg(unix)]
    {
        let symlink = workspace.0.join("separate-output-symlink.pdf");
        std::os::unix::fs::symlink(&source, &symlink).unwrap();
        assert_separate(edit::rotate_pages(
            state.clone(),
            id.clone(),
            vec![0],
            90,
            path_string(&symlink),
        ));
    }
    let source_alias =
        edit::reorder_pages(state.clone(), id.clone(), vec![1, 0], path_string(&alias))
            .unwrap_err();
    assert!(
        matches!(source_alias, AppError::InvalidInput(message) if message.contains("Cannot overwrite an open PDF"))
    );
    let imported_alias = workspace.0.join("protected-import-alias.pdf");
    fs::hard_link(&imported, &imported_alias).unwrap();
    let protected_import = edit::insert_pdf_pages(
        state.clone(),
        id.clone(),
        path_string(&imported),
        Some(vec![0]),
        None,
        path_string(&imported_alias),
    )
    .unwrap_err();
    assert!(
        matches!(protected_import, AppError::InvalidInput(message) if message.contains("conflicts with an input"))
    );
    let protected_replace = edit::replace_pages_from_pdf(
        state.clone(),
        id.clone(),
        vec![0],
        path_string(&imported),
        Some(vec![0]),
        path_string(&imported_alias),
    )
    .unwrap_err();
    assert!(
        matches!(protected_replace, AppError::InvalidInput(message) if message.contains("conflicts with an input"))
    );
    assert_eq!(fs::read(&imported).unwrap(), import_bytes);
    assert_eq!(fs::read(&imported_alias).unwrap(), import_bytes);
    assert_eq!(
        bookmarks::get_bookmarks(state.clone(), id.clone()).unwrap()[0].id,
        bookmark.id
    );
    assert_eq!(
        render::render_page(state.clone(), id.clone(), 0, 72.0)
            .unwrap()
            .data,
        original_render.data
    );
    assert_eq!(
        annotate::get_annotations(state.clone(), id.clone(), None).unwrap()[0].id,
        note.id
    );
    file::close_document(state, id).unwrap();
}

fn assert_page_edits_reject_ambiguous_geometry(
    state: tauri::State<'_, AppState>,
    workspace: &Workspace,
) {
    let destination = workspace.0.join("existing-geometry-output.pdf");
    write_nested_pdf(&destination, "Existing output", 20);
    let destination_bytes = fs::read(&destination).unwrap();
    for (name, indirect) in [("direct", false), ("indirect", true)] {
        let source = workspace.0.join(format!("{name}-null-rotation.pdf"));
        write_nested_pdf(&source, "Ambiguous rotation", 0);
        let mut document = Document::load(&source).unwrap();
        let page = document.get_pages()[&2];
        // The second page's parent specifies 90 degrees.
        let null = if indirect {
            Object::Reference(document.add_object(Object::Null))
        } else {
            Object::Null
        };
        document
            .get_dictionary_mut(page)
            .unwrap()
            .set("Rotate", null.clone());
        document.save(&source).unwrap();
        let source_bytes = fs::read(&source).unwrap();
        let opened = file::open_file(state.clone(), path_string(&source), None).unwrap();
        let dimensions = render::get_page_dimensions(state.clone(), opened.doc_id.clone(), 1)
            .expect("PDFium should open the page with a null rotation");
        assert_eq!((dimensions.width, dimensions.height), (424., 228.));

        // Include an ordinary page first so a later failure cannot publish a partial edit.
        let reject_ambiguous_size = |doc_id: String, property| {
            let blank = edit::insert_blank_pages(
                state.clone(),
                doc_id.clone(),
                Some(1),
                1,
                None,
                None,
                path_string(&destination),
            );
            assert!(
                matches!(&blank, Err(AppError::PdfEngine(message)) if message.contains(property)),
                "Inserting a blank with a {name} null entry should report {property}, got {blank:?}"
            );
            assert_eq!(fs::read(&destination).unwrap(), destination_bytes);
            let result = edit::crop_pages(
                state.clone(),
                doc_id,
                vec![0, 1],
                edit::CropMargins {
                    top: 18.,
                    right: 3.,
                    bottom: 9.,
                    left: 6.,
                },
                path_string(&destination),
            );
            assert!(
                matches!(&result, Err(AppError::PdfEngine(message)) if message.contains(property)),
                "Crop with a {name} null entry should report {property}, got {result:?}"
            );
            assert_eq!(fs::read(&destination).unwrap(), destination_bytes);
        };
        reject_ambiguous_size(opened.doc_id.clone(), "Ambiguous PDF page rotation");
        let rotate = edit::rotate_pages(
            state.clone(),
            opened.doc_id.clone(),
            vec![0, 1],
            90,
            path_string(&destination),
        );
        assert!(
            matches!(&rotate, Err(AppError::PdfEngine(message)) if message.contains("Ambiguous PDF page rotation")),
            "{name} null Rotate returned {rotate:?}"
        );
        assert_eq!(fs::read(&destination).unwrap(), destination_bytes);
        assert_eq!(fs::read(&source).unwrap(), source_bytes);
        file::close_document(state.clone(), opened.doc_id).unwrap();

        let source = workspace.0.join(format!("{name}-null-crop-box.pdf"));
        let page = document.get_dictionary_mut(page).unwrap();
        page.remove(b"Rotate");
        page.set("CropBox", null);
        document.save(&source).unwrap();
        let source_bytes = fs::read(&source).unwrap();
        let opened = file::open_file(state.clone(), path_string(&source), None).unwrap();
        let dimensions = render::get_page_dimensions(state.clone(), opened.doc_id.clone(), 1)
            .expect("PDFium should open the page with a null CropBox");
        assert_eq!((dimensions.width, dimensions.height), (250., 440.));
        reject_ambiguous_size(opened.doc_id.clone(), "Ambiguous PDF CropBox");
        assert_eq!(fs::read(&source).unwrap(), source_bytes);
        file::close_document(state.clone(), opened.doc_id).unwrap();
    }
}

fn assert_split_stages_every_part(state: tauri::State<'_, AppState>, workspace: &Workspace) {
    let source = workspace.0.join("staged-split.pdf");
    let corrupted = workspace.0.join("broken-split.pdf");
    let out = workspace.0.join("split-parts");
    fs::create_dir(&out).unwrap();
    write_nested_pdf(&source, "Split all parts together", 13);
    let original = fs::read(&source).unwrap();
    let mut broken = Document::load(&source).unwrap();
    let broken_page = broken.get_pages()[&2];
    broken
        .get_dictionary_mut(broken_page)
        .unwrap()
        .set("Parent", Object::Reference((9999, 0)));
    broken.save(&corrupted).unwrap();
    let broken_bytes = fs::read(&corrupted).unwrap();
    let ranges = vec![
        edit::PageRange { start: 0, end: 0 },
        edit::PageRange { start: 1, end: 1 },
    ];
    let invalid_range = edit::split_pdf(
        state.clone(),
        path_string(&source),
        vec![ranges[0].clone(), edit::PageRange { start: 1, end: 2 }],
        path_string(&out),
    )
    .unwrap_err();
    assert!(
        matches!(invalid_range, AppError::InvalidInput(message) if message.contains("out of range"))
    );
    assert_eq!(fs::read_dir(&out).unwrap().count(), 0);
    let invalid_page = edit::split_pdf(
        state.clone(),
        path_string(&corrupted),
        ranges.clone(),
        path_string(&out),
    )
    .unwrap_err();
    assert!(
        invalid_page
            .to_string()
            .contains("Failed to read inherited page attributes"),
        "{invalid_page}"
    );
    assert_eq!(fs::read_dir(&out).unwrap().count(), 0);
    assert_eq!(fs::read(&corrupted).unwrap(), broken_bytes);

    let result = batch::run_batch_job(
        state,
        batch::BatchJob {
            id: "split-positive".into(),
            label: None,
            operation: batch::BatchOperation::Split {
                path: path_string(&source),
                ranges,
                output_dir: path_string(&out),
            },
        },
    )
    .unwrap();
    assert_eq!(result.output_paths.len(), 2, "{}", result.message);
    for path in result.output_paths {
        assert_eq!(Document::load(path).unwrap().get_pages().len(), 1);
    }
    assert_eq!(fs::read_dir(&out).unwrap().count(), 2);
    assert_eq!(fs::read(&source).unwrap(), original);
}

fn run_merge(paths: &[&Path], output: &Path) -> Output {
    let plan = output.with_extension("json");
    fs::write(
        &plan,
        serde_json::json!({
            "jobs": [{
                "id": "merge",
                "operation": {
                    "kind": "merge",
                    "paths": paths,
                    "outputPath": output
                }
            }]
        })
        .to_string(),
    )
    .unwrap();
    Command::new(env!("CARGO_BIN_EXE_ninehundredpdf"))
        .args(["batch", "--plan"])
        .arg(&plan)
        .arg("--json")
        .output()
        .expect("run the batch merge CLI")
}

fn path_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn render_pages(state: &AppState, path: &Path) -> Vec<Vec<u8>> {
    let engine = &state.engine;
    let document = engine.open_document(&path_string(path), None).unwrap();
    (0..engine.get_page_count(&document).unwrap())
        .map(|page_index| {
            let png_base64 = engine.render_page(&document, page_index, 72.0).unwrap();
            decode_standard(std::str::from_utf8(&png_base64).unwrap()).unwrap()
        })
        .collect()
}

fn has_artwork(png: &[u8]) -> bool {
    image::load_from_memory(png)
        .unwrap()
        .to_rgb8()
        .pixels()
        .any(|pixel| pixel.0 == [0, 0, 0])
}

fn assert_navigation(path: &Path, title: &str, outline_targets: &[u32], named_target: u32) {
    let pdf = Document::load(path).unwrap();
    let info = pdf.trailer.get(b"Info").unwrap().as_reference().unwrap();
    assert_eq!(
        pdf.get_dictionary(info)
            .unwrap()
            .get(b"Title")
            .unwrap()
            .as_str()
            .unwrap(),
        title.as_bytes()
    );

    let pages = pdf.get_pages();
    let outline = pdf
        .get_dict_in_dict(pdf.catalog().unwrap(), b"Outlines")
        .unwrap();
    let mut next = outline.get(b"First").and_then(Object::as_reference);
    for page_number in outline_targets {
        let item = pdf.get_dictionary(next.unwrap()).unwrap();
        assert_eq!(
            destination_page(item.get(b"Dest").unwrap()),
            pages[page_number]
        );
        next = item.get(b"Next").and_then(Object::as_reference);
    }
    assert!(next.is_err());

    let names = pdf
        .get_dict_in_dict(pdf.catalog().unwrap(), b"Names")
        .unwrap();
    let destinations = pdf.get_dict_in_dict(names, b"Dests").unwrap();
    let pairs = destinations.get(b"Names").unwrap().as_array().unwrap();
    assert_eq!(pairs[0].as_str().unwrap(), b"Shared");
    assert_eq!(destination_page(&pairs[1]), pages[&named_target]);
}

fn destination_page(destination: &Object) -> ObjectId {
    destination.as_array().unwrap()[0].as_reference().unwrap()
}

fn named_destination(page: ObjectId) -> Object {
    vec![Object::Reference(page), Object::Name(b"Fit".to_vec())].into()
}

fn write_nested_pdf(path: &Path, title: &str, offset: u32) {
    let mut document = Document::with_version("1.7");
    let page_root = document.new_object_id();
    let left = document.new_object_id();
    let right = document.new_object_id();
    let first = add_art_page(&mut document, left, offset);
    let second = add_art_page(&mut document, right, offset + 51);
    let link = document.add_object(dictionary! {
        "Type" => "Annot",
        "Subtype" => "Link",
        "Rect" => vec![1.into(), 1.into(), 20.into(), 20.into()],
        "Border" => vec![0.into(), 0.into(), 0.into()],
        "Dest" => named_destination(first),
    });
    document
        .get_dictionary_mut(second)
        .unwrap()
        .set("Annots", vec![Object::Reference(link)]);

    for (branch, page, rotation, width, height, size) in [
        (left, first, 0, 300, 380, 30),
        (right, second, 90, 440, 250, 55),
    ] {
        let form = document.add_object(Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Form",
                "BBox" => vec![0.into(), 0.into(), 60.into(), 60.into()],
                "Resources" => Dictionary::new(),
            },
            format!("0 0 0 rg 0 0 {size} {size} re f\n").into_bytes(),
        ));
        let resources = document.add_object(dictionary! {
            "XObject" => dictionary! { "Tile" => form },
        });
        document.objects.insert(
            branch,
            dictionary! {
                "Type" => "Pages",
                "Parent" => page_root,
                "Kids" => vec![Object::Reference(page)],
                "Count" => 1,
                "MediaBox" => vec![0.into(), 0.into(), Object::Integer(width), Object::Integer(height)],
                "CropBox" => vec![8.into(), 11.into(), Object::Integer(width - 8), Object::Integer(height - 11)],
                "Rotate" => rotation,
                "Resources" => resources,
            }
            .into(),
        );
    }
    document.objects.insert(
        page_root,
        dictionary! {
            "Type" => "Pages",
            "Kids" => vec![Object::Reference(left), Object::Reference(right)],
            "Count" => 2,
        }
        .into(),
    );

    let outlines = document.new_object_id();
    let first_item = document.new_object_id();
    let second_item = document.add_object(dictionary! {
        "Title" => Object::string_literal("Second"),
        "Parent" => outlines,
        "Prev" => first_item,
        "Dest" => Object::string_literal("Shared"),
    });
    document.objects.insert(
        first_item,
        dictionary! {
            "Title" => Object::string_literal("First"),
            "Parent" => outlines,
            "Next" => second_item,
            "Dest" => named_destination(first),
        }
        .into(),
    );
    document.objects.insert(
        outlines,
        dictionary! { "Type" => "Outlines", "First" => first_item, "Last" => second_item, "Count" => 2 }.into(),
    );
    let names = document.add_object(dictionary! {
        "Names" => vec![Object::string_literal("Shared"), named_destination(second)],
    });
    let open_action = document.add_object(named_destination(first));
    let catalog = document.add_object(dictionary! {
        "Type" => "Catalog",
        "Pages" => page_root,
        "Outlines" => outlines,
        "Names" => dictionary! { "Dests" => names },
        "OpenAction" => open_action,
    });
    let info = document.add_object(dictionary! { "Title" => Object::string_literal(title) });
    document.trailer.set("Root", catalog);
    document.trailer.set("Info", info);
    document.save(path).unwrap();
}

fn add_art_page(document: &mut Document, parent: ObjectId, offset: u32) -> ObjectId {
    let contents = document.add_object(Stream::new(
        Dictionary::new(),
        format!("q 1 0 0 1 {} 70 cm /Tile Do Q\n", 30 + offset).into_bytes(),
    ));
    document.add_object(dictionary! {
        "Type" => "Page",
        "Parent" => parent,
        "Contents" => contents,
    })
}

fn add_form_and_layer(path: &Path, field_name: &str, with_layer: bool) {
    let mut document = Document::load(path).unwrap();
    let pages = document.get_pages();
    let field_page = pages[&2];
    let widget = document.add_object(dictionary! {
        "Type" => "Annot",
        "Subtype" => "Widget",
        "FT" => "Tx",
        "T" => Object::string_literal(field_name),
        "Rect" => vec![20.into(), 25.into(), 85.into(), 50.into()],
        "P" => field_page,
        "DA" => Object::string_literal("/Helv 10 Tf 0 g"),
    });
    let field_page = document.get_dictionary_mut(field_page).unwrap();
    field_page
        .get_mut(b"Annots")
        .unwrap()
        .as_array_mut()
        .unwrap()
        .push(widget.into());
    let font = document.add_object(
        dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" },
    );
    document.catalog_mut().unwrap().set(
        "AcroForm",
        dictionary! {
            "Fields" => vec![Object::Reference(widget)],
            "DR" => dictionary! { "Font" => dictionary! { "Helv" => font } },
        },
    );

    if with_layer {
        let group = document.add_object(dictionary! {
            "Type" => "OCG",
            "Name" => Object::string_literal("Hidden artwork"),
        });
        document.catalog_mut().unwrap().set(
            "OCProperties",
            dictionary! {
                "OCGs" => vec![Object::Reference(group)],
                "D" => dictionary! { "OFF" => vec![Object::Reference(group)] },
            },
        );
        let page = document.get_dictionary(pages[&1]).unwrap();
        let parent = page.get(b"Parent").and_then(Object::as_reference).unwrap();
        let contents = page
            .get(b"Contents")
            .and_then(Object::as_reference)
            .unwrap();
        let resources = document
            .get_dictionary(parent)
            .unwrap()
            .get(b"Resources")
            .and_then(Object::as_reference)
            .unwrap();
        document.get_dictionary_mut(resources).unwrap().set(
            "Properties",
            dictionary! {
                "Layer" => group,
            },
        );
        let stream = document
            .get_object_mut(contents)
            .unwrap()
            .as_stream_mut()
            .unwrap();
        let original = stream.get_plain_content().unwrap();
        stream.set_plain_content([b"/OC /Layer BDC\n".as_slice(), &original, b"EMC\n"].concat());
    }
    document.save(path).unwrap();
}

fn add_nested_page_labels(path: &Path) {
    let mut pdf = Document::load(path).unwrap();
    let first = pdf.add_object(dictionary! { "Nums" => vec![Object::Integer(0), dictionary! { "S" => "r", "P" => Object::string_literal("Intro-"), "St" => 5 }.into()] });
    let second = pdf.add_object(dictionary! { "Nums" => vec![Object::Integer(1), dictionary! { "S" => "D", "P" => Object::string_literal("Body-"), "St" => 7 }.into()] });
    let root = pdf.add_object(
        dictionary! { "Kids" => vec![Object::Reference(first), Object::Reference(second)] },
    );
    pdf.catalog_mut()
        .unwrap()
        .set("PageLabels", Object::Reference(root));
    pdf.save(path).unwrap();
}

fn assert_label_ranges(path: &Path, expected: &[(&str, &str, i64)]) {
    let pdf = Document::load(path).unwrap();
    let labels = pdf
        .get_dict_in_dict(pdf.catalog().unwrap(), b"PageLabels")
        .unwrap();
    let nums = labels.get(b"Nums").unwrap().as_array().unwrap();
    let (pairs, remainder) = nums.as_chunks::<2>();
    assert!(remainder.is_empty());
    for (index, &(style, prefix, number)) in expected.iter().enumerate() {
        let pair = pairs
            .iter()
            .rev()
            .find(|pair| pair[0].as_i64().unwrap() <= index as i64)
            .unwrap();
        let start_index = pair[0].as_i64().unwrap();
        let label = pair[1].as_dict().unwrap();
        assert_eq!(
            label
                .get(b"S")
                .ok()
                .map(|s| s.as_name().unwrap())
                .unwrap_or_default(),
            style.as_bytes()
        );
        assert_eq!(
            label
                .get(b"P")
                .ok()
                .map(|p| p.as_str().unwrap())
                .unwrap_or_default(),
            prefix.as_bytes()
        );
        if !style.is_empty() {
            assert_eq!(
                label
                    .get(b"St")
                    .ok()
                    .map(|s| s.as_i64().unwrap())
                    .unwrap_or(1)
                    + index as i64
                    - start_index,
                number
            );
        }
    }
}

fn assert_label_range_count(path: &Path, expected: usize) {
    let pdf = Document::load(path).unwrap();
    let labels = pdf
        .get_dict_in_dict(pdf.catalog().unwrap(), b"PageLabels")
        .unwrap();
    assert_eq!(
        labels.get(b"Nums").unwrap().as_array().unwrap().len(),
        expected * 2
    );
}

#[test]
fn page_labels_preserve_inherited_ranges_and_reject_malformed_trees() {
    let workspace = Workspace::new();
    let input = workspace.0.join("labels.pdf");
    write_nested_pdf(&input, "Labels", 0);
    let mut pdf = Document::load(&input).unwrap();
    pdf.catalog_mut().unwrap().set("PageLabels", dictionary! { "Nums" => vec![Object::Integer(0), dictionary! { "S" => "R", "P" => Object::string_literal("Part-"), "St" => 9 }.into()] });
    pdf.save(&input).unwrap();
    let output = workspace.0.join("labels-out.pdf");
    let result = run_merge(&[&input, &input], &output);
    assert!(
        result.status.success(),
        "{}",
        String::from_utf8_lossy(&result.stderr)
    );
    assert_label_ranges(
        &output,
        &[
            ("R", "Part-", 9),
            ("R", "Part-", 10),
            ("R", "Part-", 9),
            ("R", "Part-", 10),
        ],
    );

    assert_label_range_count(&output, 2);
    let mut pdf = Document::load(&input).unwrap();
    pdf.catalog_mut().unwrap().set("PageLabels", dictionary! { "Nums" => vec![Object::Integer(0), dictionary! { "P" => Object::string_literal("constant") }.into()] });
    pdf.save(&input).unwrap();
    let constant = workspace.0.join("constant.pdf");
    assert!(run_merge(&[&input, &input], &constant).status.success());
    assert_label_ranges(&constant, &[("", "constant", 0); 4]);
    assert_label_range_count(&constant, 1);

    let mut pdf = Document::load(&input).unwrap();
    pdf.catalog_mut().unwrap().set(
        "PageLabels",
        dictionary! { "Nums" => vec![Object::Integer(0), dictionary! { "S" => "unknown" }.into()] },
    );
    pdf.save(&input).unwrap();
    let rejected = workspace.0.join("malformed.pdf");
    let result = run_merge(&[&input, &input], &rejected);
    assert!(!result.status.success());
    assert!(!rejected.exists());
}
