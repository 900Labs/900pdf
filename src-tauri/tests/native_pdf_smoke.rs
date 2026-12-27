use std::collections::HashMap;
use std::fs;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use image::{GenericImageView, ImageBuffer, ImageFormat, Rgba};
use lopdf::{Document as LopdfDocument, Object as LopdfObject};
use ninehundredpdf_lib::commands::{
    accessibility, annotate, batch, bookmarks, compare, edit, export, file, forms, ocr, protect,
    render, search, signatures,
};
use ninehundredpdf_lib::pdf_engine::PdfEngine;
use ninehundredpdf_lib::storage::annotations::{
    AnnotationBounds, AnnotationInput, AnnotationReplyInput, AnnotationStatus, AnnotationType,
    AnnotationUpdate, StrokePoint,
};
use ninehundredpdf_lib::storage::Database;
use ninehundredpdf_lib::utils::base64::{decode_standard, encode_standard};
use ninehundredpdf_lib::utils::error::{AppError, AppResult};
use ninehundredpdf_lib::AppState;
use tauri::Manager;

#[path = "native_pdf_smoke/crop_rotation.rs"]
mod crop_rotation;
#[path = "native_pdf_smoke/direct_objects.rs"]
mod direct_objects;
#[path = "native_pdf_smoke/display_geometry.rs"]
mod display_geometry;
#[path = "native_pdf_smoke/docx.rs"]
mod docx;
#[path = "native_pdf_smoke/duplicate_forms.rs"]
mod duplicate_forms;
#[path = "native_pdf_smoke/encryption.rs"]
mod encryption;
#[path = "native_pdf_smoke/form_thumbnails.rs"]
mod form_thumbnails;
#[path = "native_pdf_smoke/mixed_page_ocr.rs"]
mod mixed_page_ocr;
#[path = "native_pdf_smoke/office_workflow.rs"]
mod office_workflow;
#[path = "native_pdf_smoke/output_safety.rs"]
mod output_safety;
#[path = "native_pdf_smoke/password_copies.rs"]
mod password_copies;
#[path = "native_pdf_smoke/pdfa.rs"]
mod pdfa;
#[path = "native_pdf_smoke/pdfium_worker.rs"]
mod pdfium_worker;
#[path = "native_pdf_smoke/redaction.rs"]
mod redaction;
#[path = "native_pdf_smoke/revisions.rs"]
mod revisions;
#[path = "native_pdf_smoke/rotated_insertions.rs"]
mod rotated_insertions;
#[path = "native_pdf_smoke/rotated_objects.rs"]
mod rotated_objects;
#[path = "native_pdf_smoke/rotated_overlays.rs"]
mod rotated_overlays;
#[path = "native_pdf_smoke/searchable_ocr.rs"]
mod searchable_ocr;
#[path = "native_pdf_smoke/signature_check.rs"]
mod signature_check;
#[path = "native_pdf_smoke/text_exports.rs"]
mod text_exports;
#[path = "native_pdf_smoke/unicode_boxes.rs"]
mod unicode_boxes;
#[path = "native_pdf_smoke/unicode_direct.rs"]
mod unicode_direct;
#[path = "native_pdf_smoke/unicode_forms.rs"]
mod unicode_forms;
#[path = "native_pdf_smoke/unicode_output.rs"]
mod unicode_output;

fn ordinary_save_preserves_sources_and_embeds_local_annotations(
    state: tauri::State<'_, AppState>,
    temp_dir: &Path,
) {
    let source = temp_dir.join("save-source.pdf");
    write_text_pdf(&source, &["Save source text"]);
    #[cfg(target_os = "macos")]
    assert!(std::process::Command::new("xattr")
        .args(["-w", "com.900pdf.save-test", "retained"])
        .arg(&source)
        .status()
        .unwrap()
        .success());
    let original = fs::read(&source).expect("source bytes");
    let opened = file::open_file(state.clone(), path_string(&source), None).expect("open source");
    let original_render = render::render_page(state.clone(), opened.doc_id.clone(), 0, 72.0)
        .unwrap()
        .data;
    let created = annotate::create_annotation(
        state.clone(),
        opened.doc_id.clone(),
        AnnotationInput {
            stroke: None,
            page_index: 0,
            annotation_type: AnnotationType::TextNote,
            status: None,
            color: Some("#FFFF00".to_string()),
            content: Some("Recipient can read this note".to_string()),
            bounds: AnnotationBounds {
                x: 72.0,
                y: 700.0,
                width: 96.0,
                height: 32.0,
            },
        },
    )
    .expect("create note");
    bookmarks::add_bookmark(
        state.clone(),
        opened.doc_id.clone(),
        0,
        Some("Saved place".into()),
    )
    .expect("create bookmark");

    let copy = temp_dir.join("existing-output.pdf");
    fs::write(&copy, b"old output").expect("write existing output");
    let copy_id = file::save_file(state.clone(), opened.doc_id.clone(), path_string(&copy))
        .expect("save over existing destination");
    assert_eq!(copy_id, opened.doc_id);
    assert_eq!(fs::read(&source).unwrap(), original);
    assert_embedded_note(&copy, "Recipient can read this note");
    let portable_copy = state
        .engine
        .open_document(&path_string(&copy), None)
        .unwrap();
    assert_ne!(
        state.engine.render_page(&portable_copy, 0, 72.0).unwrap(),
        original_render.as_bytes(),
        "PDFium renders the embedded note when the local overlay does not own it"
    );
    drop(portable_copy);
    recipient_save_preserves_previous_native_annotations(state.engine.clone(), &copy, temp_dir);
    assert_eq!(
        annotate::get_annotations(state.clone(), opened.doc_id.clone(), None)
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        bookmarks::get_bookmarks(state.clone(), opened.doc_id.clone())
            .unwrap()
            .len(),
        1
    );

    let invalid = annotate::create_annotation(
        state.clone(),
        opened.doc_id.clone(),
        AnnotationInput {
            stroke: None,
            page_index: 99,
            annotation_type: AnnotationType::TextNote,
            status: None,
            color: Some("#FFFF00".into()),
            content: Some("Invalid page".into()),
            bounds: AnnotationBounds {
                x: 1.0,
                y: 1.0,
                width: 10.0,
                height: 10.0,
            },
        },
    )
    .expect("create out-of-range stored note");
    let old_copy = fs::read(&copy).unwrap();
    assert!(file::save_file(state.clone(), opened.doc_id.clone(), path_string(&copy)).is_err());
    assert_eq!(fs::read(&copy).unwrap(), old_copy);
    assert!(file::save_file(state.clone(), opened.doc_id.clone(), path_string(&source)).is_err());
    assert_eq!(fs::read(&source).unwrap(), original);
    annotate::delete_annotation(state.clone(), opened.doc_id.clone(), invalid.id).unwrap();

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&source, fs::Permissions::from_mode(0o400)).unwrap();
        assert!(
            file::save_file(state.clone(), opened.doc_id.clone(), path_string(&source)).is_err()
        );
        assert_eq!(fs::read(&source).unwrap(), original);
        fs::set_permissions(&source, fs::Permissions::from_mode(0o600)).unwrap();
    }

    let blocked = temp_dir.join("destination-directory.pdf");
    fs::create_dir(&blocked).unwrap();
    fs::write(blocked.join("sentinel"), b"preserve").unwrap();
    assert!(file::save_file(state.clone(), opened.doc_id.clone(), path_string(&blocked)).is_err());
    assert_eq!(fs::read(&source).unwrap(), original);
    assert_eq!(fs::read(blocked.join("sentinel")).unwrap(), b"preserve");
    assert!(!fs::read_dir(temp_dir).unwrap().any(|entry| entry
        .unwrap()
        .file_name()
        .to_string_lossy()
        .starts_with(".900pdf-save-")));

    // A deferred foreign-key failure occurs at COMMIT, after file replacement.
    // The source backup must be restored and the old session must remain valid.
    {
        let db = rusqlite::Connection::open(temp_dir.join("app-data/900pdf.db")).unwrap();
        db.execute_batch(
            "CREATE TABLE save_test_parent (id INTEGER PRIMARY KEY);\n\
             CREATE TABLE save_test_child (parent INTEGER REFERENCES save_test_parent(id) DEFERRABLE INITIALLY DEFERRED);\n\
             CREATE TRIGGER save_test_commit_failure AFTER UPDATE OF doc_id ON annotations\n\
             BEGIN INSERT INTO save_test_child(parent) VALUES (123); END;",
        ).unwrap();
    }
    assert!(file::save_file(state.clone(), opened.doc_id.clone(), path_string(&source)).is_err());
    assert_eq!(fs::read(&source).unwrap(), original);
    assert_eq!(
        annotate::get_annotations(state.clone(), opened.doc_id.clone(), None)
            .unwrap()
            .len(),
        1
    );
    {
        let db = rusqlite::Connection::open(temp_dir.join("app-data/900pdf.db")).unwrap();
        db.execute_batch("DROP TRIGGER save_test_commit_failure; DROP TABLE save_test_child; DROP TABLE save_test_parent;").unwrap();
    }
    assert!(!fs::read_dir(temp_dir).unwrap().any(|entry| entry
        .unwrap()
        .file_name()
        .to_string_lossy()
        .starts_with(".900pdf-backup-")));

    let mut current_id =
        file::save_file(state.clone(), opened.doc_id.clone(), path_string(&source))
            .expect("save over open source without truncation");
    #[cfg(target_os = "macos")]
    {
        let attr = std::process::Command::new("xattr")
            .args(["-p", "com.900pdf.save-test"])
            .arg(&source)
            .output()
            .unwrap();
        assert!(attr.status.success());
        assert_eq!(String::from_utf8_lossy(&attr.stdout).trim(), "retained");
    }
    assert_embedded_note(&source, "Recipient can read this note");
    assert_eq!(
        annotate::get_annotations(state.clone(), current_id.clone(), None)
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        bookmarks::get_bookmarks(state.clone(), current_id.clone()).unwrap()[0].label,
        "Saved place"
    );
    annotate::update_annotation(
        state.clone(),
        current_id.clone(),
        created.id,
        AnnotationUpdate {
            stroke: None,
            status: None,
            color: None,
            content: Some(Some("Updated after save".into())),
            bounds: None,
        },
    )
    .expect("live tab retains annotation identity");
    current_id = file::save_file(state.clone(), current_id, path_string(&source))
        .expect("repeat save from same live tab");
    assert_embedded_note(&source, "Updated after save");
    assert_eq!(
        annotate::get_annotations(state.clone(), current_id.clone(), None)
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        bookmarks::get_bookmarks(state.clone(), current_id.clone())
            .unwrap()
            .len(),
        1
    );
    file::close_document(state.clone(), current_id.clone()).unwrap();
    let before_reopen = fs::read(&source).unwrap();
    let reopened =
        file::open_file(state.clone(), path_string(&source), None).expect("saved source reopens");
    assert_eq!(
        fs::read(&source).unwrap(),
        before_reopen,
        "opening must not rewrite the PDF"
    );
    assert_eq!(
        render::render_page(state.clone(), reopened.doc_id.clone(), 0, 72.0)
            .unwrap()
            .data,
        original_render,
        "owned note is rendered by the local overlay only"
    );
    assert_ne!(reopened.doc_id, current_id);
    let note = annotate::get_annotations(state.clone(), reopened.doc_id.clone(), None)
        .unwrap()
        .remove(0);
    assert!(matches!(
        annotate::delete_annotation(state.clone(), current_id, note.id.clone()),
        Err(AppError::NotFound(_))
    ));
    assert_eq!(
        annotate::get_annotations(state.clone(), reopened.doc_id.clone(), None)
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        bookmarks::get_bookmarks(state.clone(), reopened.doc_id.clone())
            .unwrap()
            .len(),
        1
    );
    annotate::update_annotation(
        state.clone(),
        reopened.doc_id.clone(),
        note.id.clone(),
        AnnotationUpdate {
            stroke: None,
            status: None,
            color: None,
            content: Some(Some("Edited after reopening".into())),
            bounds: None,
        },
    )
    .expect("a reopened local annotation remains editable");
    let updated_id = file::save_file(state.clone(), reopened.doc_id, path_string(&source))
        .expect("save updated note after reopening");
    assert_embedded_note(&source, "Edited after reopening");
    annotate::delete_annotation(state.clone(), updated_id.clone(), note.id).unwrap();
    let after_delete = file::save_file(state.clone(), updated_id, path_string(&source))
        .expect("save deleted note after reopening");
    let pdf = LopdfDocument::load(&source).expect("saved PDF should remain readable");
    let page = pdf
        .get_dictionary(*pdf.get_pages().get(&1).unwrap())
        .unwrap();
    let remaining = page
        .get_deref(b"Annots", &pdf)
        .ok()
        .and_then(|value| value.as_array().ok());
    assert!(
        remaining.is_none_or(|annotations| annotations.is_empty()),
        "deleted owned annotation should not remain in the PDF"
    );
    assert_eq!(
        bookmarks::get_bookmarks(state.clone(), after_delete.clone())
            .unwrap()
            .len(),
        1
    );
    file::close_document(state, after_delete).unwrap();
}

fn recipient_save_preserves_previous_native_annotations(
    engine: PdfEngine,
    exported: &Path,
    temp_dir: &Path,
) {
    let recipient_copy = temp_dir.join("recipient-copy.pdf");
    fs::copy(exported, &recipient_copy).expect("recipient obtains a portable PDF");
    let app_data_dir = temp_dir.join("recipient-app-data");
    let recipient = tauri::test::mock_builder()
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .expect("create recipient app");
    recipient.manage(AppState {
        engine,
        open_documents: Arc::new(Mutex::new(HashMap::new())),
        db: Arc::new(Mutex::new(Database::new(&app_data_dir).unwrap())),
        app_data_dir,
    });
    let state = recipient.state::<AppState>();
    let opened = file::open_file(state.clone(), path_string(&recipient_copy), None)
        .expect("recipient opens the annotated PDF with a fresh database");
    assert!(
        annotate::get_annotations(state.clone(), opened.doc_id.clone(), None)
            .unwrap()
            .is_empty()
    );
    annotate::create_annotation(
        state.clone(),
        opened.doc_id.clone(),
        AnnotationInput {
            stroke: None,
            page_index: 0,
            annotation_type: AnnotationType::TextNote,
            status: None,
            color: Some("#00AAFF".into()),
            content: Some("Receiver’s local note".into()),
            bounds: AnnotationBounds {
                x: 120.0,
                y: 680.0,
                width: 96.0,
                height: 32.0,
            },
        },
    )
    .expect("recipient creates their own editable note");
    let saved_id = file::save_file(state.clone(), opened.doc_id, path_string(&recipient_copy))
        .expect("recipient saves both native and local annotations");
    assert_embedded_notes(
        &recipient_copy,
        &["Recipient can read this note", "Receiver’s local note"],
    );
    assert_embedded_note(exported, "Recipient can read this note");
    file::close_document(state, saved_id).unwrap();
}

fn assert_embedded_note(path: &Path, content: &str) {
    assert_embedded_notes(path, &[content]);
}

fn assert_embedded_notes(path: &Path, contents: &[&str]) {
    let pdf = LopdfDocument::load(path).expect("saved copy should be independently readable");
    let page_id = *pdf.get_pages().get(&1).expect("saved page");
    let page = pdf.get_dictionary(page_id).unwrap();
    let annotations = page
        .get_deref(b"Annots", &pdf)
        .and_then(LopdfObject::as_array)
        .expect("native annotations array");
    assert_eq!(
        annotations.len(),
        contents.len(),
        "repeated save must not duplicate native annotations"
    );
    for (entry, content) in annotations.iter().zip(contents) {
        let note = pdf.dereference(entry).unwrap().1.as_dict().unwrap();
        assert_eq!(note.get(b"Subtype").unwrap().as_name().unwrap(), b"Text");
        assert_eq!(
            lopdf::decode_text_string(note.get(b"Contents").unwrap()).unwrap(),
            *content,
        );
    }
}

fn ordinary_save_preserves_an_external_source_replacement(
    state: tauri::State<'_, AppState>,
    temp_dir: &Path,
) {
    let source = temp_dir.join("editable-conflict-source.pdf");
    let replacement = temp_dir.join("editable-conflict-replacement.pdf");
    let copy = temp_dir.join("editable-conflict-copy.pdf");
    write_text_pdf(&source, &["Original open snapshot"]);
    write_text_pdf(&replacement, &["Replacement from another writer"]);
    let replacement_bytes = fs::read(&replacement).unwrap();
    let opened = file::open_file(state.clone(), path_string(&source), None).unwrap();
    fs::rename(replacement, &source).expect("replace the original outside 900PDF");

    assert!(file::save_file(state.clone(), opened.doc_id.clone(), path_string(&source)).is_err());
    assert_eq!(fs::read(&source).unwrap(), replacement_bytes);
    file::save_file(state.clone(), opened.doc_id.clone(), path_string(&copy))
        .expect("the original open snapshot remains available for Save As");
    let saved = LopdfDocument::load(copy).unwrap();
    assert!(saved
        .extract_text(&[1])
        .unwrap()
        .contains("Original open snapshot"));
    file::close_document(state, opened.doc_id).unwrap();
}

fn ordinary_save_preserves_encryption(state: tauri::State<'_, AppState>, temp_dir: &Path) {
    let source = temp_dir.join("protected-save-source.pdf");
    let output = temp_dir.join("protected-save-output.pdf");
    let fixture = include_bytes!("../../tests/fixtures/encrypted-save.pdf");
    fs::write(&source, fixture).unwrap();
    let password = "test-user";
    let opened = file::open_file(
        state.clone(),
        path_string(&source),
        Some(password.to_string()),
    )
    .expect("open password-protected fixture");
    assert!(opened.is_encrypted);

    file::save_file(state.clone(), opened.doc_id.clone(), path_string(&output))
        .expect("encrypted fixture must still support unannotated Save As");
    assert!(matches!(
        file::open_file(state.clone(), path_string(&output), None),
        Err(AppError::Unauthorized(_))
    ));
    let reopened = file::open_file(
        state.clone(),
        path_string(&output),
        Some(password.to_string()),
    )
    .expect("saved PDF must reopen under its original password");
    assert!(reopened.is_encrypted);
    assert_eq!(reopened.page_count, opened.page_count);
    file::close_document(state.clone(), reopened.doc_id).unwrap();
    let saved_bytes = fs::read(&output).unwrap();
    assert_eq!(fs::read(&source).unwrap(), fixture);

    annotate::create_annotation(
        state.clone(),
        opened.doc_id.clone(),
        AnnotationInput {
            stroke: None,
            page_index: 0,
            annotation_type: AnnotationType::TextNote,
            status: None,
            color: None,
            content: Some("Protected note".into()),
            bounds: AnnotationBounds {
                x: 25.0,
                y: 25.0,
                width: 30.0,
                height: 20.0,
            },
        },
    )
    .expect("store a local annotation for the protected PDF");
    for path in [&source, &output] {
        let error = file::save_file(state.clone(), opened.doc_id.clone(), path_string(path))
            .expect_err("annotated save must refuse the encrypted PDF");
        assert!(error.to_string().contains("encrypted PDF"), "{error}");
    }
    assert_eq!(fs::read(&source).unwrap(), fixture);
    assert_eq!(fs::read(&output).unwrap(), saved_bytes);
    file::close_document(state, opened.doc_id).unwrap();
}

fn racing_open_and_save_agree_on_destination(state: tauri::State<'_, AppState>, temp_dir: &Path) {
    use std::sync::Barrier;

    for iteration in 0..8 {
        let source = temp_dir.join(format!("race-source-{iteration}.pdf"));
        let destination = temp_dir.join(format!("race-destination-{iteration}.pdf"));
        write_text_pdf(&source, &["New source content"]);
        write_text_pdf(&destination, &["Original destination content"]);
        let original_destination = fs::read(&destination).unwrap();
        let source_tab = file::open_file(state.clone(), path_string(&source), None).unwrap();
        let start = Barrier::new(3);

        let (save, opened) = std::thread::scope(|scope| {
            let save_state = state.clone();
            let source_id = source_tab.doc_id.clone();
            let save_path = path_string(&destination);
            let save_start = &start;
            let save = scope.spawn(move || {
                save_start.wait();
                file::save_file(save_state, source_id, save_path)
            });
            let open_state = state.clone();
            let open_path = path_string(&destination);
            let open_start = &start;
            let open = scope.spawn(move || {
                open_start.wait();
                file::open_file(open_state, open_path, None)
            });
            start.wait();
            (save.join().unwrap(), open.join().unwrap().unwrap())
        });

        let expected = if let Err(error) = &save {
            assert!(
                error
                    .to_string()
                    .contains("Cannot overwrite another open document"),
                "unexpected save error: {error}"
            );
            assert_eq!(fs::read(&destination).unwrap(), original_destination);
            "Original destination content"
        } else {
            assert_eq!(save.as_ref().unwrap(), &source_tab.doc_id);
            assert_ne!(fs::read(&destination).unwrap(), original_destination);
            "New source content"
        };
        let disk_id = ninehundredpdf_lib::pdf_engine::renderer::document_id_from_file(&destination)
            .unwrap()
            .to_string();
        let session = opened.doc_id.parse::<uuid::Uuid>().unwrap();
        assert_eq!(
            state.open_documents.lock().unwrap()[&session]
                .content_id
                .to_string(),
            disk_id,
            "the open tab's persistent identity must match the saved file"
        );
        assert!(
            LopdfDocument::load(&destination)
                .unwrap()
                .extract_text(&[1])
                .unwrap()
                .contains(expected),
            "the saved PDF must contain the winning document"
        );
        let matches =
            search::search_document(state.clone(), opened.doc_id.clone(), expected.into(), false)
                .expect("the opened tab remains usable");
        assert!(
            !matches.is_empty(),
            "the open tab must show the destination's actual content"
        );

        file::close_document(state.clone(), opened.doc_id.clone()).unwrap();
        if source_tab.doc_id != opened.doc_id {
            file::close_document(state.clone(), source_tab.doc_id).unwrap();
        }
    }
}

fn identical_files_keep_independent_sessions(state: tauri::State<'_, AppState>, temp_dir: &Path) {
    let first = temp_dir.join("identical-first.pdf");
    let second = temp_dir.join("identical-second.pdf");
    write_text_pdf(
        &first,
        &["Identical fixture page one", "Identical fixture page two"],
    );
    let content_key = ninehundredpdf_lib::pdf_engine::renderer::document_id_from_file(&first)
        .unwrap()
        .to_string();
    let note_input = |content: &str| AnnotationInput {
        stroke: None,
        page_index: 0,
        annotation_type: AnnotationType::TextNote,
        status: None,
        color: None,
        content: Some(content.into()),
        bounds: AnnotationBounds {
            x: 25.0,
            y: 30.0,
            width: 35.0,
            height: 20.0,
        },
    };
    // Seed existing installations' persisted content key before opening a tab.
    let (legacy_note, legacy_bookmark) = {
        let db = state.db.lock().unwrap();
        (
            ninehundredpdf_lib::storage::annotations::create_annotation(
                &db,
                &content_key,
                note_input("Legacy note"),
            )
            .unwrap(),
            ninehundredpdf_lib::storage::bookmarks::add_bookmark(
                &db,
                &content_key,
                0,
                "Legacy bookmark",
            )
            .unwrap(),
        )
    };
    let source = file::open_file(state.clone(), path_string(&first), None).unwrap();
    assert_ne!(source.doc_id, content_key);
    assert_eq!(
        annotate::get_annotations(state.clone(), source.doc_id.clone(), None).unwrap()[0].id,
        legacy_note.id
    );
    let removed = annotate::create_annotation(
        state.clone(),
        source.doc_id.clone(),
        note_input("Owned note removed before fork"),
    )
    .unwrap();
    let first_id = file::save_file(state.clone(), source.doc_id, path_string(&first)).unwrap();
    fs::copy(&first, &second).unwrap();
    let baseline = fs::read(&second).unwrap();
    let other = file::open_file(state.clone(), path_string(&second), None).unwrap();
    assert_ne!(other.doc_id, first_id);
    let same_path_dir = temp_dir.join("same-path");
    fs::create_dir(&same_path_dir).unwrap();
    let alias = same_path_dir.join("..").join(first.file_name().unwrap());
    let alias_tab = file::open_file(state.clone(), path_string(&alias), None).unwrap();
    assert_eq!(alias_tab.doc_id, first_id);

    let old_bookmarks = bookmarks::get_bookmarks(state.clone(), other.doc_id.clone()).unwrap();
    assert_eq!(old_bookmarks[0].id, legacy_bookmark.id);
    assert_eq!(old_bookmarks[0].doc_id, other.doc_id);
    let reply = annotate::add_annotation_reply(
        state.clone(),
        other.doc_id.clone(),
        legacy_note.id.clone(),
        AnnotationReplyInput {
            author: Some("Other open copy".into()),
            content: "Shared while the bytes match".into(),
        },
    )
    .unwrap();
    assert_eq!(reply.doc_id, other.doc_id);
    assert_eq!(reply.replies[0].annotation_id, legacy_note.id);
    annotate::delete_annotation(state.clone(), other.doc_id.clone(), removed.id.clone()).unwrap();
    let source_notes = annotate::get_annotations(state.clone(), first_id.clone(), None).unwrap();
    assert_eq!(source_notes.len(), 1);
    assert_eq!(source_notes[0].doc_id, first_id);
    assert_eq!(source_notes[0].replies[0].id, reply.replies[0].id);

    let protected_alias = temp_dir.join("identical-hardlink.pdf");
    if fs::hard_link(&second, &protected_alias).is_ok() {
        let result = file::save_file(
            state.clone(),
            first_id.clone(),
            path_string(&protected_alias),
        );
        let error = result.expect_err("an alias of another open tab must be protected");
        assert!(
            error
                .to_string()
                .contains("Cannot overwrite another open document"),
            "{error}"
        );
        assert_eq!(fs::read(&protected_alias).unwrap(), baseline);
    }

    #[cfg(unix)]
    let output_alias = {
        let alias = temp_dir.join("identical-first-alias.pdf");
        std::os::unix::fs::symlink(&first, &alias).unwrap();
        alias
    };
    #[cfg(not(unix))]
    let output_alias = first.clone();
    let reordered = edit::reorder_pages(
        state.clone(),
        first_id,
        vec![1, 0],
        path_string(&output_alias),
    )
    .unwrap()
    .expect("only the first session is refreshed");
    assert_ne!(reordered.doc_id, other.doc_id);
    assert_eq!(fs::read(&second).unwrap(), baseline);
    let fork = annotate::get_annotations(state.clone(), reordered.doc_id.clone(), None).unwrap();
    assert_eq!(fork.len(), 1);
    assert_ne!(fork[0].id, legacy_note.id);
    assert_eq!(fork[0].doc_id, reordered.doc_id);
    assert_eq!(fork[0].page_index, 1);
    assert_ne!(fork[0].replies[0].id, reply.replies[0].id);
    assert_eq!(fork[0].replies[0].annotation_id, fork[0].id);
    assert_eq!(fork[0].replies[0].content, reply.replies[0].content);
    let fork_bookmarks = bookmarks::get_bookmarks(state.clone(), reordered.doc_id.clone()).unwrap();
    assert_ne!(fork_bookmarks[0].id, legacy_bookmark.id);
    assert_eq!(fork_bookmarks[0].page_index, 1);

    let pre_save_copy = temp_dir.join("identical-pre-save.pdf");
    if fs::hard_link(&first, &pre_save_copy).is_err() {
        fs::copy(&first, &pre_save_copy).unwrap();
    }
    let pristine_copy = fs::read(&pre_save_copy).unwrap();
    let pre_save_tab = file::open_file(state.clone(), path_string(&pre_save_copy), None).unwrap();
    assert_ne!(pre_save_tab.doc_id, reordered.doc_id);

    let first_saved =
        file::save_file(state.clone(), reordered.doc_id, path_string(&output_alias)).unwrap();
    #[cfg(unix)]
    assert_eq!(fs::read_link(&output_alias).unwrap(), first);
    let saved_notes = annotate::get_annotations(state.clone(), first_saved.clone(), None).unwrap();
    let saved_copy_notes =
        annotate::get_annotations(state.clone(), pre_save_tab.doc_id.clone(), None).unwrap();
    assert_ne!(saved_notes[0].id, fork[0].id);
    assert_eq!(saved_copy_notes[0].id, fork[0].id);
    assert_eq!(fs::read(&pre_save_copy).unwrap(), pristine_copy);
    file::close_document(state.clone(), pre_save_tab.doc_id).unwrap();
    let saved_pdf = LopdfDocument::load(&first).unwrap();
    for (number, page) in saved_pdf.get_pages() {
        let native_ids = saved_pdf.get_page_annotations(page).unwrap();
        assert_eq!(native_ids.len(), usize::from(number == 2));
        assert!(native_ids.iter().all(|note| {
            note.get(b"NM").unwrap().as_str().unwrap()
                != format!("900pdf-annotation:{}", removed.id).as_bytes()
        }));
    }
    file::close_document(state.clone(), first_saved).unwrap();

    let still_open = annotate::get_annotations(state.clone(), other.doc_id.clone(), None).unwrap();
    assert_eq!(still_open[0].id, legacy_note.id);
    assert_eq!(still_open[0].page_index, 0);
    assert_eq!(still_open[0].replies[0].id, reply.replies[0].id);
    assert_eq!(fs::read(&second).unwrap(), baseline);
    assert_eq!(
        search::search_document(
            state.clone(),
            other.doc_id.clone(),
            "fixture page one".into(),
            false
        )
        .unwrap()[0]
            .page_index,
        0
    );
    file::close_document(state.clone(), other.doc_id).unwrap();
    let reopened = file::open_file(state.clone(), path_string(&first), None).unwrap();
    let reopened_notes =
        annotate::get_annotations(state.clone(), reopened.doc_id.clone(), None).unwrap();
    assert_eq!(reopened_notes[0].id, saved_notes[0].id);
    assert_eq!(
        reopened_notes[0].replies[0].content,
        reply.replies[0].content
    );
    file::close_document(state, reopened.doc_id).unwrap();
}

fn run_freehand_roundtrip(state: tauri::State<'_, AppState>, temp_dir: &Path) {
    let source = temp_dir.join("freehand-source.pdf");
    write_text_pdf(&source, &["freehand fixture"]);
    let opened = file::open_file(state.clone(), path_string(&source), None).unwrap();
    let points = vec![
        StrokePoint { x: 20., y: 30. },
        StrokePoint { x: 50., y: 60. },
        StrokePoint { x: 20., y: 30. },
    ];
    let created = annotate::create_annotation(
        state.clone(),
        opened.doc_id.clone(),
        AnnotationInput {
            page_index: 0,
            annotation_type: AnnotationType::FreehandDraw,
            status: None,
            color: Some("#123456".into()),
            content: None,
            bounds: AnnotationBounds {
                x: 20.,
                y: 30.,
                width: 30.,
                height: 30.,
            },
            stroke: Some(points),
        },
    )
    .unwrap();
    let package = annotate::export_review_package(state.clone(), opened.doc_id.clone()).unwrap();
    annotate::delete_annotation(state.clone(), opened.doc_id.clone(), created.id).unwrap();
    let imported =
        annotate::import_review_package(state.clone(), opened.doc_id.clone(), package).unwrap();
    assert_eq!(imported[0].stroke.as_ref().unwrap()[1].x, 50.);
    let copy = temp_dir.join("freehand-export.pdf");
    file::save_file(state.clone(), opened.doc_id.clone(), path_string(&copy)).unwrap();
    let pdf = LopdfDocument::load(&copy).unwrap();
    let page = *pdf.get_pages().get(&1).unwrap();
    let annotations = pdf.get_page_annotations(page).unwrap();
    let ink = annotations
        .iter()
        .find(|a| a.get(b"Subtype").unwrap().as_name().unwrap() == b"Ink")
        .unwrap();
    let list = ink.get(b"InkList").unwrap().as_array().unwrap()[0]
        .as_array()
        .unwrap();
    let coords: Vec<_> = list.iter().map(|n| n.as_float().unwrap()).collect();
    assert_eq!(coords, vec![20., 30., 50., 60., 20., 30.]);
    file::close_document(state, opened.doc_id).unwrap();
}

#[test]
fn native_pdf_command_smoke_opens_renders_searches_and_exports_real_pdf() {
    let temp_dir = unique_temp_dir();
    fs::create_dir_all(&temp_dir).expect("temp dir should be writable");

    let edit_source = temp_dir.join("source.pdf");
    let edit_appendix = temp_dir.join("appendix.pdf");
    write_blank_pdf(&edit_source, 3);
    write_blank_pdf(&edit_appendix, 1);

    let app = build_test_app(&temp_dir);
    let state = app.state::<AppState>();

    ordinary_save_preserves_sources_and_embeds_local_annotations(state.clone(), &temp_dir);
    ordinary_save_preserves_an_external_source_replacement(state.clone(), &temp_dir);
    ordinary_save_preserves_encryption(state.clone(), &temp_dir);
    encryption::run(state.clone(), &temp_dir);
    password_copies::run(state.clone(), &temp_dir);
    racing_open_and_save_agree_on_destination(state.clone(), &temp_dir);
    identical_files_keep_independent_sessions(state.clone(), &temp_dir);
    run_open_render_search_export_smoke(state.clone(), &temp_dir);
    run_oversized_page_constrained_preview_smoke(state.clone(), &temp_dir);
    run_edit_smoke(state.clone(), &temp_dir, &edit_source, &edit_appendix);
    unicode_boxes::run(state.clone(), &temp_dir);
    direct_objects::run(state.clone(), &temp_dir);
    rotated_objects::run(state.clone(), &temp_dir);
    rotated_insertions::run(state.clone(), &temp_dir);
    unicode_direct::run(state.clone(), &temp_dir);
    output_safety::run(state.clone(), &temp_dir);
    run_freehand_roundtrip(state.clone(), &temp_dir);
    run_annotation_and_bookmark_smoke(state, &temp_dir);
    run_form_fill_smoke(app.state::<AppState>(), &temp_dir);
    run_signature_flatten_smoke(app.state::<AppState>(), &temp_dir);
    rotated_overlays::run(app.state::<AppState>(), &temp_dir);
    run_protect_smoke(app.state::<AppState>(), &temp_dir);
    redaction::run(app.state::<AppState>(), &temp_dir);
    revisions::run(app.state::<AppState>(), &temp_dir);
    unicode_forms::run(app.state::<AppState>(), &temp_dir);
    display_geometry::run(app.state::<AppState>(), &temp_dir);
    office_workflow::run(app.state::<AppState>(), &temp_dir);
    run_ocr_smoke(app.state::<AppState>(), &edit_appendix, &temp_dir);
    run_conversion_smoke(app.state::<AppState>(), &temp_dir);
    pdfa::run(
        app.state::<AppState>(),
        &temp_dir,
        &temp_dir.join("form.pdf"),
    );
    unicode_output::run(app.state::<AppState>(), &temp_dir);
    run_compare_smoke(app.state::<AppState>(), &temp_dir);
    run_accessibility_navigation_smoke(app.state::<AppState>(), &temp_dir);
    run_batch_smoke(
        app.state::<AppState>(),
        &temp_dir,
        &edit_source,
        &edit_appendix,
    );

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    check_native_outputs(&temp_dir, env!("CARGO_BIN_EXE_ninehundredpdf"));

    let pending = pdfium_worker::exercise_concurrent_close(app.state::<AppState>(), &temp_dir);
    drop(app);
    pdfium_worker::verify_after_app_shutdown(pending);
    let _ = fs::remove_dir_all(temp_dir);
}

#[test]
fn large_searchable_ocr_preserves_128_distinct_scan_pages() {
    if std::env::var("NINEHUNDREDPDF_CHECK_LARGE_OCR").as_deref() != Ok("1") {
        return;
    }

    let temp_dir = unique_temp_dir();
    fs::create_dir_all(&temp_dir).unwrap();
    let app = build_fixture_app(&temp_dir);
    searchable_ocr::run_large_scan(app.state::<AppState>(), &temp_dir);

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    check_native_outputs(&temp_dir, "--large-ocr-only");

    drop(app);
    fs::remove_dir_all(temp_dir).unwrap();
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn check_native_outputs(temp_dir: &Path, checker_arg: &str) {
    if std::env::var("NINEHUNDREDPDF_CHECK_OUTPUTS").as_deref() != Ok("1") {
        return;
    }
    let checker =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/qa/check_native_outputs.py");
    let output = std::process::Command::new("python3")
        .arg("-B")
        .arg(checker)
        .arg(temp_dir)
        .arg(checker_arg)
        .output()
        .expect("start the independent PDF output checker with Python 3 and Poppler on PATH");
    assert!(
        output.status.success(),
        "independent PDF output check failed ({})\n{}{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    print!("{}", String::from_utf8_lossy(&output.stdout));
}

fn run_batch_smoke(
    state: tauri::State<'_, AppState>,
    temp_dir: &Path,
    source: &Path,
    appendix: &Path,
) {
    let batch_split_dir = temp_dir.join("batch-split");
    fs::create_dir_all(&batch_split_dir).expect("batch split dir should be writable");

    let merged_path = temp_dir.join("batch-merged.pdf");
    let optimized_path = temp_dir.join("batch-optimized.pdf");
    let text_path = temp_dir.join("batch-text.txt");
    let plan = batch::BatchPlan {
        name: Some("native smoke batch".to_string()),
        jobs: vec![
            batch::BatchJob {
                id: "merge".to_string(),
                label: Some("Merge smoke PDFs".to_string()),
                operation: batch::BatchOperation::Merge {
                    paths: vec![path_string(source), path_string(appendix)],
                    output_path: path_string(&merged_path),
                },
            },
            batch::BatchJob {
                id: "split".to_string(),
                label: Some("Split first page".to_string()),
                operation: batch::BatchOperation::Split {
                    path: path_string(source),
                    ranges: vec![edit::PageRange { start: 0, end: 0 }],
                    output_dir: path_string(&batch_split_dir),
                },
            },
            batch::BatchJob {
                id: "optimize".to_string(),
                label: Some("Optimize source".to_string()),
                operation: batch::BatchOperation::Optimize {
                    input_path: path_string(source),
                    output_path: path_string(&optimized_path),
                },
            },
            batch::BatchJob {
                id: "text".to_string(),
                label: Some("Export text".to_string()),
                operation: batch::BatchOperation::ExportText {
                    input_path: path_string(&smoke_pdf_fixture_path()),
                    format: Some("txt".to_string()),
                    output_path: path_string(&text_path),
                    include_hidden_text: None,
                },
            },
        ],
    };

    let result = batch::run_batch_plan(
        state.clone(),
        plan,
        Some(batch::BatchRunOptions {
            stop_on_error: true,
        }),
    )
    .expect("batch plan should execute");

    assert_eq!(result.total, 4);
    assert_eq!(result.succeeded, 4);
    assert_eq!(result.failed, 0);
    assert_eq!(result.skipped, 0);
    assert_pdf_page_count(state.clone(), &path_string(&merged_path), 4);
    assert_pdf_page_count(state.clone(), &path_string(&optimized_path), 3);
    let split_output = batch_split_dir.join("source_part_1.pdf");
    assert_pdf_page_count(state.clone(), &path_string(&split_output), 1);
    let exported_text = fs::read_to_string(text_path).expect("batch text export should exist");
    assert!(exported_text.contains("Native Smoke"));
}

fn run_open_render_search_export_smoke(state: tauri::State<'_, AppState>, temp_dir: &Path) {
    let pdf_path = smoke_pdf_fixture_path();
    let pdf_path_string = path_string(&pdf_path);
    let opened =
        file::open_file(state.clone(), pdf_path_string, None).expect("real PDF should open");

    assert_eq!(opened.page_count, 1);
    assert_eq!(opened.file_name, "native-smoke.pdf");

    let dimensions = render::get_page_dimensions(state.clone(), opened.doc_id.clone(), 0)
        .expect("page dimensions should load");
    assert!(dimensions.width > 500.0);
    assert!(dimensions.height > 700.0);

    let rendered = render::render_page(state.clone(), opened.doc_id.clone(), 0, 96.0)
        .expect("page should render");
    assert!(rendered.width > 700);
    assert!(rendered.height > 900);
    assert!(rendered.data.starts_with("iVBORw0KGgo"));

    let clamped_render = render::render_page(state.clone(), opened.doc_id.clone(), 0, 20.0)
        .expect("low requested DPI should clamp to the engine minimum");
    let clamped_png_bytes =
        decode_standard(&clamped_render.data).expect("clamped render should be base64 PNG");
    let clamped_image =
        image::load_from_memory(&clamped_png_bytes).expect("clamped render should decode as PNG");
    assert_eq!(
        clamped_image.dimensions(),
        (clamped_render.width, clamped_render.height)
    );
    assert_eq!(clamped_render.width, dimensions.width.round() as u32);
    assert_eq!(clamped_render.height, dimensions.height.round() as u32);

    let matches = search::search_document(
        state.clone(),
        opened.doc_id.clone(),
        "Native Smoke".to_string(),
        false,
    )
    .expect("search should run against selectable PDF text");
    assert_eq!(matches.len(), 1);
    assert_eq!(matches[0].page_index, 0);
    assert!(!matches[0].bounds.is_empty());

    let export_path = temp_dir.join("native-smoke.txt");
    let exported_path = export::export_text(
        state.clone(),
        opened.doc_id.clone(),
        export_path.to_string_lossy().into_owned(),
    )
    .expect("text export should write a local file");
    let exported_text =
        fs::read_to_string(exported_path).expect("exported text should be readable");
    assert!(exported_text.contains("900PDF"));
    assert!(exported_text.contains("Native Smoke"));

    file::close_document(state, opened.doc_id).expect("document should close");
}

fn run_oversized_page_constrained_preview_smoke(
    state: tauri::State<'_, AppState>,
    temp_dir: &Path,
) {
    let pdf_path = temp_dir.join("oversized-page.pdf");
    write_sized_text_pdf(&pdf_path, &["Oversized page smoke"], 5000, 7000);

    let opened = file::open_file(state.clone(), path_string(&pdf_path), None)
        .expect("large PDF should open");

    let dimensions = render::get_page_dimensions(state.clone(), opened.doc_id.clone(), 0)
        .expect("large page dimensions should load");
    assert_eq!(dimensions.width.round() as u32, 5000);
    assert_eq!(dimensions.height.round() as u32, 7000);

    let preview = render::render_thumbnail(state.clone(), opened.doc_id.clone(), 0, 1024, None)
        .expect("large page should render through the constrained preview path");
    let preview_png_bytes = decode_standard(&preview).expect("preview should be base64 PNG");
    let preview_image =
        image::load_from_memory(&preview_png_bytes).expect("preview should decode as PNG");
    assert_eq!(preview_image.dimensions(), (1024, 1434));

    file::close_document(state, opened.doc_id).expect("large document should close");
}

fn run_edit_smoke(
    state: tauri::State<'_, AppState>,
    temp_dir: &Path,
    source: &Path,
    appendix: &Path,
) {
    let opened =
        file::open_file(state.clone(), path_string(source), None).expect("source should open");
    assert_eq!(opened.page_count, 3);

    let saved_path = temp_dir.join("saved-copy.pdf");
    file::save_file(
        state.clone(),
        opened.doc_id.clone(),
        path_string(&saved_path),
    )
    .expect("save-as should write a copy");
    assert!(saved_path.exists());

    let image_path = temp_dir.join("page-one.png");
    let exported_image_path = export::export_page_as_image(
        state.clone(),
        opened.doc_id.clone(),
        0,
        "png".to_string(),
        96.0,
        path_string(&image_path),
    )
    .expect("page image export should write a PNG");
    assert_eq!(exported_image_path, path_string(&image_path));
    let image_bytes = fs::read(&image_path).expect("exported image should be readable");
    assert!(image_bytes.starts_with(b"\x89PNG\r\n\x1A\n"));

    let split_dir = temp_dir.join("split");
    fs::create_dir_all(&split_dir).expect("split output dir should be writable");
    let split_paths = edit::split_pdf(
        state.clone(),
        path_string(source),
        vec![
            edit::PageRange { start: 0, end: 0 },
            edit::PageRange { start: 1, end: 2 },
        ],
        path_string(&split_dir),
    )
    .expect("split should write requested ranges");
    assert_eq!(split_paths.len(), 2);
    assert_pdf_page_count(state.clone(), &split_paths[0], 1);
    assert_pdf_page_count(state.clone(), &split_paths[1], 2);

    let merged_path = temp_dir.join("merged.pdf");
    let merged_result = edit::merge_pdfs(
        state.clone(),
        vec![path_string(source), path_string(appendix)],
        path_string(&merged_path),
    )
    .expect("merge should combine source PDFs");
    assert_eq!(merged_result, path_string(&merged_path));
    assert_pdf_page_count(state.clone(), &merged_result, 4);

    let deleted_path = temp_dir.join("deleted.pdf");
    edit::delete_pages(
        state.clone(),
        opened.doc_id.clone(),
        vec![1],
        path_string(&deleted_path),
    )
    .expect("delete should save a copy without the selected page");
    assert_pdf_page_count(state.clone(), &path_string(&deleted_path), 2);

    let rotated_path = temp_dir.join("rotated.pdf");
    edit::rotate_pages(
        state.clone(),
        opened.doc_id.clone(),
        vec![0],
        90,
        path_string(&rotated_path),
    )
    .expect("rotate should save a rotated copy");
    assert_pdf_page_count(state.clone(), &path_string(&rotated_path), 3);

    let reordered_path = temp_dir.join("reordered.pdf");
    edit::reorder_pages(
        state.clone(),
        opened.doc_id.clone(),
        vec![2, 0, 1],
        path_string(&reordered_path),
    )
    .expect("reorder should save a copy in the requested order");
    assert_pdf_page_count(state.clone(), &path_string(&reordered_path), 3);

    let extracted_path = temp_dir.join("extracted.pdf");
    edit::extract_pages(
        state.clone(),
        opened.doc_id.clone(),
        vec![0, 2],
        path_string(&extracted_path),
    )
    .expect("extract should save only selected pages");
    assert_pdf_page_count(state.clone(), &path_string(&extracted_path), 2);

    let duplicated_path = temp_dir.join("duplicated.pdf");
    edit::duplicate_pages(
        state.clone(),
        opened.doc_id.clone(),
        vec![1],
        path_string(&duplicated_path),
    )
    .expect("duplicate should save a copy with repeated pages");
    assert_pdf_page_count(state.clone(), &path_string(&duplicated_path), 4);

    let blank_inserted_path = temp_dir.join("blank-inserted.pdf");
    edit::insert_blank_pages(
        state.clone(),
        opened.doc_id.clone(),
        Some(0),
        2,
        None,
        None,
        path_string(&blank_inserted_path),
    )
    .expect("blank insertion should save inserted pages");
    assert_pdf_page_count(state.clone(), &path_string(&blank_inserted_path), 5);

    let imported_path = temp_dir.join("imported.pdf");
    edit::insert_pdf_pages(
        state.clone(),
        opened.doc_id.clone(),
        path_string(appendix),
        None,
        Some(1),
        path_string(&imported_path),
    )
    .expect("PDF insertion should import source pages");
    assert_pdf_page_count(state.clone(), &path_string(&imported_path), 4);

    let replaced_path = temp_dir.join("replaced.pdf");
    edit::replace_pages_from_pdf(
        state.clone(),
        opened.doc_id.clone(),
        vec![1, 2],
        path_string(appendix),
        None,
        path_string(&replaced_path),
    )
    .expect("PDF replacement should replace target pages");
    assert_pdf_page_count(state.clone(), &path_string(&replaced_path), 2);

    let cropped_path = temp_dir.join("cropped.pdf");
    edit::crop_pages(
        state.clone(),
        opened.doc_id.clone(),
        vec![0],
        edit::CropMargins {
            top: 12.0,
            right: 12.0,
            bottom: 12.0,
            left: 12.0,
        },
        path_string(&cropped_path),
    )
    .expect("crop should save selected pages with adjusted CropBox");
    assert_pdf_page_count(state.clone(), &path_string(&cropped_path), 3);

    let direct_image_path = temp_dir.join("direct-object.png");
    write_test_png(&direct_image_path, 4, 3, [20, 120, 220, 192]);
    let direct_edited_path = temp_dir.join("direct-edited.pdf");
    let direct_result = edit::apply_direct_content_edits(
        state.clone(),
        opened.doc_id.clone(),
        vec![
            edit::DirectEditAddition::TextBox {
                page_index: 0,
                bounds: edit::DirectEditBounds {
                    x: 72.0,
                    y: 72.0,
                    width: 180.0,
                    height: 36.0,
                },
                text: "Sprint 8 direct text".to_string(),
                style: edit::DirectEditTextStyle {
                    font_path: None,
                    font_size: 14.0,
                    color: "#111111".to_string(),
                },
            },
            edit::DirectEditAddition::Image {
                page_index: 0,
                bounds: edit::DirectEditBounds {
                    x: 72.0,
                    y: 128.0,
                    width: 80.0,
                    height: 48.0,
                },
                image_data: None,
                image_path: Some(path_string(&direct_image_path)),
                alt_text: Some("direct object".to_string()),
            },
            edit::DirectEditAddition::Shape {
                page_index: 0,
                bounds: edit::DirectEditBounds {
                    x: 180.0,
                    y: 128.0,
                    width: 120.0,
                    height: 48.0,
                },
                shape: edit::DirectEditShapeKind::Rectangle,
                stroke_color: "#1d4ed8".to_string(),
                fill_color: Some("#dbeafe".to_string()),
                line_width: 2.0,
            },
            edit::DirectEditAddition::Link {
                page_index: 0,
                bounds: edit::DirectEditBounds {
                    x: 72.0,
                    y: 190.0,
                    width: 180.0,
                    height: 24.0,
                },
                url: "https://example.com/sprint-8".to_string(),
            },
        ],
        vec![],
        path_string(&direct_edited_path),
    )
    .expect("direct content edits should save a PDF copy");
    assert_eq!(direct_result.output_path, path_string(&direct_edited_path));
    assert_eq!(direct_result.added_content_object_count, 3);
    assert_eq!(direct_result.added_link_annotation_count, 1);
    assert_direct_edit_pdf_objects(&direct_edited_path);
    let inspected = file::open_file(state.clone(), path_string(&direct_edited_path), None)
        .expect("direct-edited PDF should reopen for inspection");
    let inspection = edit::inspect_direct_page_objects(state.clone(), inspected.doc_id.clone(), 0)
        .expect("direct-edited PDF objects should be inspectable");
    assert!(inspection
        .objects
        .iter()
        .any(|object| object.kind == edit::DirectPageObjectKind::Text));
    assert!(inspection
        .objects
        .iter()
        .any(|object| object.kind == edit::DirectPageObjectKind::Image));
    assert!(inspection
        .objects
        .iter()
        .any(|object| object.kind == edit::DirectPageObjectKind::Shape));
    assert!(inspection.objects.iter().any(|object| {
        object.kind == edit::DirectPageObjectKind::Link
            && object.target.as_deref() == Some("https://example.com/sprint-8")
    }));
    file::close_document(state.clone(), inspected.doc_id)
        .expect("direct-edited PDF should close after inspection");

    file::close_document(state.clone(), opened.doc_id).expect("source should close");
}

fn run_annotation_and_bookmark_smoke(state: tauri::State<'_, AppState>, temp_dir: &Path) {
    let source = temp_dir.join("annotated.pdf");
    write_text_pdf(&source, &["Annotation and bookmark smoke"]);

    let opened =
        file::open_file(state.clone(), path_string(&source), None).expect("source should open");

    let input = AnnotationInput {
        stroke: None,
        page_index: 0,
        annotation_type: AnnotationType::TextNote,
        status: None,
        color: Some("#FFFF00".to_string()),
        content: Some("Initial note".to_string()),
        bounds: AnnotationBounds {
            x: 72.0,
            y: 700.0,
            width: 96.0,
            height: 32.0,
        },
    };
    run_annotation_batch_smoke(state.clone(), &opened.doc_id, &input);

    let created = annotate::create_annotation(state.clone(), opened.doc_id.clone(), input)
        .expect("annotation should persist");
    assert_eq!(created.doc_id, opened.doc_id);
    assert_eq!(created.page_index, 0);

    // Omitted text is a partial update, whereas explicit null undoes typing.
    let update_text = |payload: &str| {
        annotate::update_annotation(
            state.clone(),
            opened.doc_id.clone(),
            created.id.clone(),
            serde_json::from_str(payload).unwrap(),
        )
        .unwrap()
        .content
    };
    assert_eq!(
        update_text(r##"{"color":"#FFFF00"}"##).as_deref(),
        Some("Initial note")
    );
    assert_eq!(update_text(r#"{"content":null}"#), None);

    let updated = annotate::update_annotation(
        state.clone(),
        opened.doc_id.clone(),
        created.id.clone(),
        AnnotationUpdate {
            stroke: None,
            status: Some(AnnotationStatus::Resolved),
            color: Some("#00FF00".to_string()),
            content: Some(Some("Updated note".to_string())),
            bounds: None,
        },
    )
    .expect("annotation update should persist");
    assert_eq!(updated.status, AnnotationStatus::Resolved);
    assert_eq!(updated.color, "#00FF00");
    assert_eq!(updated.content.as_deref(), Some("Updated note"));

    let with_reply = annotate::add_annotation_reply(
        state.clone(),
        opened.doc_id.clone(),
        updated.id.clone(),
        AnnotationReplyInput {
            author: Some("Reviewer".to_string()),
            content: "Looks good".to_string(),
        },
    )
    .expect("annotation reply should persist");
    assert_eq!(with_reply.replies.len(), 1);
    assert_eq!(with_reply.replies[0].annotation_id, updated.id);
    assert_eq!(with_reply.replies[0].author, "Reviewer");
    assert_eq!(with_reply.replies[0].content, "Looks good");

    let filtered_review_comments = annotate::get_review_comments(
        state.clone(),
        opened.doc_id.clone(),
        Some(0),
        Some(AnnotationType::TextNote),
        Some(AnnotationStatus::Resolved),
    )
    .expect("review comments should filter by page, type, and status");
    assert_eq!(filtered_review_comments.len(), 1);
    assert_eq!(filtered_review_comments[0].replies.len(), 1);

    let annotations = annotate::get_annotations(state.clone(), opened.doc_id.clone(), None)
        .expect("annotations should load");
    assert_eq!(annotations.len(), 1);

    // Regression guard (audit C3): saving a page edit to a DIFFERENT file
    // (save-as copy) must NOT migrate the source's annotations away. The source
    // the user is still viewing must keep them; only a true in-place overwrite
    // re-keys the content-hash doc_id.
    let rotated_copy = temp_dir.join("annotation_rotated_copy.pdf");
    edit::rotate_pages(
        state.clone(),
        opened.doc_id.clone(),
        vec![0],
        90,
        path_string(&rotated_copy),
    )
    .expect("rotate should save a copy");
    assert_eq!(
        annotate::get_annotations(state.clone(), opened.doc_id.clone(), None)
            .expect("source annotations should survive a save-as copy")
            .len(),
        1,
        "source doc must retain its annotations after a save-as-copy edit"
    );

    let annotation_json = annotate::export_annotations(state.clone(), opened.doc_id.clone())
        .expect("annotation JSON export should succeed");
    assert!(annotation_json.contains("Updated note"));
    assert!(annotation_json.contains("Looks good"));
    assert!(annotation_json.contains("resolved"));

    let alias = temp_dir.join("open-pdf-as-json.json");
    let original = fs::read(&source).unwrap();
    fs::hard_link(&source, &alias).unwrap();
    assert!(annotate::export_annotations_to_file(
        state.clone(),
        opened.doc_id.clone(),
        path_string(&alias)
    )
    .is_err());
    assert!(annotate::export_review_package_to_file(
        state.clone(),
        opened.doc_id.clone(),
        path_string(&alias)
    )
    .is_err());
    assert_eq!(fs::read(&source).unwrap(), original);
    assert_eq!(fs::read(alias).unwrap(), original);

    let annotation_file = temp_dir.join("annotations.json");
    let annotation_file_path = annotate::export_annotations_to_file(
        state.clone(),
        opened.doc_id.clone(),
        path_string(&annotation_file),
    )
    .expect("annotation file export should succeed");
    assert_eq!(annotation_file_path, path_string(&annotation_file));

    let review_package_json = annotate::export_review_package(state.clone(), opened.doc_id.clone())
        .expect("review package JSON export should succeed");
    assert!(review_package_json.contains("900pdf.review-package"));
    assert!(review_package_json.contains("Updated note"));
    assert!(review_package_json.contains("Looks good"));
    assert!(review_package_json.contains("XFDF"));

    let review_package_file = temp_dir.join("900pdf-review-package.json");
    let review_package_file_path = annotate::export_review_package_to_file(
        state.clone(),
        opened.doc_id.clone(),
        path_string(&review_package_file),
    )
    .expect("review package file export should succeed");
    assert_eq!(review_package_file_path, path_string(&review_package_file));

    let summary = temp_dir.join("annotation-summary.csv");
    assert_eq!(
        annotate::export_annotation_summary_csv(
            state.clone(),
            opened.doc_id.clone(),
            path_string(&summary)
        )
        .expect("export local annotation summary"),
        path_string(&summary)
    );
    let csv = fs::read_to_string(summary).unwrap();
    assert_eq!(csv.lines().count(), 3);
    assert!(csv.contains("1,1,TextNote,resolved,annotation,,\"Updated note\","));
    assert!(csv.contains("1,1,TextNote,resolved,reply,\"Reviewer\",\"Looks good\","));
    assert!(!csv.contains(&updated.id));
    let csv_alias = temp_dir.join("open-pdf-as-csv.csv");
    fs::hard_link(&source, &csv_alias).unwrap();
    let conflict = annotate::export_annotation_summary_csv(
        state.clone(),
        opened.doc_id.clone(),
        path_string(&csv_alias),
    )
    .unwrap_err();
    assert!(conflict.to_string().contains("open PDF"));
    assert_eq!(fs::read(&csv_alias).unwrap(), original);
    assert_eq!(fs::read(&source).unwrap(), original);
    let saved_review = fs::read(&review_package_file).unwrap();
    assert!(annotate::export_annotation_summary_csv(
        state.clone(),
        opened.doc_id.clone(),
        path_string(&review_package_file)
    )
    .is_err());
    assert_eq!(fs::read(&review_package_file).unwrap(), saved_review);

    annotate::delete_annotation(state.clone(), opened.doc_id.clone(), created.id)
        .expect("annotation should delete");
    assert!(
        annotate::get_annotations(state.clone(), opened.doc_id.clone(), None)
            .expect("annotations should load after delete")
            .is_empty()
    );

    // Simulate a reply failing after its parent has been inserted. Retrying
    // the same restore must never leave a duplicate or an orphaned thread.
    let db = rusqlite::Connection::open(temp_dir.join("app-data/900pdf.db")).unwrap();
    db.execute_batch(
        "CREATE TRIGGER reject_test_reply BEFORE INSERT ON annotation_replies
         BEGIN SELECT RAISE(ABORT, 'simulated reply failure'); END;",
    )
    .unwrap();
    let failed = annotate::import_annotations(
        state.clone(),
        opened.doc_id.clone(),
        annotation_json.clone(),
    )
    .unwrap_err();
    assert!(failed.to_string().contains("simulated reply failure"));
    db.execute_batch("DROP TRIGGER reject_test_reply").unwrap();
    drop(db);
    assert!(
        annotate::get_annotations(state.clone(), opened.doc_id.clone(), None)
            .unwrap()
            .is_empty()
    );

    let imported_from_json =
        annotate::import_annotations(state.clone(), opened.doc_id.clone(), annotation_json)
            .expect("annotation JSON import should succeed");
    assert_eq!(imported_from_json.len(), 1);
    assert_ne!(imported_from_json[0].id, with_reply.id);
    let reply = &imported_from_json[0].replies[0];
    assert_eq!(reply.annotation_id, imported_from_json[0].id);
    assert_eq!(reply.created_at, with_reply.replies[0].created_at);
    assert_eq!(reply.content, with_reply.replies[0].content);

    let imported_from_file = annotate::import_annotations_from_file(
        state.clone(),
        opened.doc_id.clone(),
        path_string(&annotation_file),
    )
    .expect("annotation file import should succeed");
    assert_eq!(imported_from_file.len(), 1);
    assert_eq!(imported_from_file[0].status, AnnotationStatus::Resolved);
    assert_eq!(imported_from_file[0].replies.len(), 1);

    let imported_review_package = annotate::import_review_package_from_file(
        state.clone(),
        opened.doc_id.clone(),
        path_string(&review_package_file),
    )
    .expect("review package file import should succeed");
    assert_eq!(imported_review_package.len(), 1);
    assert_eq!(
        imported_review_package[0].status,
        AnnotationStatus::Resolved
    );
    assert_eq!(imported_review_package[0].replies.len(), 1);
    assert_eq!(
        imported_review_package[0].replies[0].annotation_id,
        imported_review_package[0].id
    );
    assert_eq!(
        annotate::get_annotations(state.clone(), opened.doc_id.clone(), None)
            .expect("annotations should load after imports")
            .len(),
        3
    );

    let bookmark = bookmarks::add_bookmark(
        state.clone(),
        opened.doc_id.clone(),
        0,
        Some("Start".to_string()),
    )
    .expect("bookmark should persist");
    assert_eq!(bookmark.page_index, 0);
    assert_eq!(bookmark.label, "Start");

    let updated_bookmark = bookmarks::add_bookmark(
        state.clone(),
        opened.doc_id.clone(),
        0,
        Some("Updated Start".to_string()),
    )
    .expect("bookmark on the same page should update");
    assert_eq!(updated_bookmark.id, bookmark.id);
    assert_eq!(updated_bookmark.label, "Updated Start");

    let saved_bookmarks = bookmarks::get_bookmarks(state.clone(), opened.doc_id.clone())
        .expect("bookmarks should load");
    assert_eq!(saved_bookmarks.len(), 1);

    bookmarks::delete_bookmark(state.clone(), opened.doc_id.clone(), bookmark.id)
        .expect("bookmark should delete");
    assert!(
        bookmarks::get_bookmarks(state.clone(), opened.doc_id.clone())
            .expect("bookmarks should load after delete")
            .is_empty()
    );

    file::close_document(state, opened.doc_id).expect("document should close");
}

fn run_annotation_batch_smoke(
    state: tauri::State<'_, AppState>,
    doc_id: &str,
    input: &AnnotationInput,
) {
    let read = || annotate::get_annotations(state.clone(), doc_id.to_string(), None).unwrap();
    let invalid = AnnotationInput {
        color: Some("invalid color".into()),
        ..input.clone()
    };
    assert!(matches!(
        annotate::create_annotations(
            state.clone(),
            doc_id.to_string(),
            vec![input.clone(), invalid],
        ),
        Err(AppError::InvalidInput(_))
    ));
    assert!(
        read().is_empty(),
        "failed create must roll back its first note"
    );

    let second = AnnotationInput {
        content: Some("Second note".into()),
        ..input.clone()
    };
    let created = annotate::create_annotations(
        state.clone(),
        doc_id.to_string(),
        vec![input.clone(), second],
    )
    .expect("both annotations should persist");
    assert_eq!(created.len(), 2);
    assert_eq!(created[0].content, input.content);
    assert_eq!(created[1].content.as_deref(), Some("Second note"));
    assert!(created.iter().all(|note| note.doc_id == doc_id));
    let ids = created.into_iter().map(|note| note.id).collect::<Vec<_>>();

    assert!(matches!(
        annotate::delete_annotations(
            state.clone(),
            doc_id.to_string(),
            vec![ids[0].clone(), uuid::Uuid::new_v4().to_string()],
        ),
        Err(AppError::NotFound(_))
    ));
    let remaining = read();
    assert_eq!(remaining.len(), 2);
    assert!(remaining.iter().all(|note| ids.contains(&note.id)));

    annotate::delete_annotations(state.clone(), doc_id.to_string(), ids)
        .expect("both annotations should delete");
    assert!(read().is_empty());
}

fn run_compare_smoke(state: tauri::State<'_, AppState>, temp_dir: &Path) {
    let left = temp_dir.join("compare-left.pdf");
    let right = temp_dir.join("compare-right.pdf");
    let shorter = temp_dir.join("compare-shorter.pdf");
    write_text_pdf(&left, &["Same first page", "Left second page"]);
    write_text_pdf(&right, &["Same first page", "Right second page"]);
    write_text_pdf(&shorter, &["Same first page"]);

    let summary = compare::compare_pdfs(
        state.clone(),
        path_string(&left),
        path_string(&right),
        Some(96.0),
    )
    .expect("PDF compare should diff two local PDFs");
    assert_eq!(summary.left_page_count, 2);
    assert_eq!(summary.right_page_count, 2);
    assert_eq!(summary.compared_pages, 2);
    assert!(summary.page_count_equal);
    assert_eq!(summary.pages.len(), 2);
    assert!(summary.pages[0].image_equal);
    assert!(summary.pages[0].text_equal);
    assert!(!summary.pages[1].image_equal);
    assert!(!summary.pages[1].text_equal);
    assert_eq!(summary.different_pages, vec![1]);

    let page_count_summary =
        compare::compare_pdfs(state, path_string(&left), path_string(&shorter), Some(96.0))
            .expect("PDF compare should report page count differences");
    assert!(!page_count_summary.page_count_equal);
    assert_eq!(page_count_summary.compared_pages, 1);
    assert_eq!(page_count_summary.different_pages, vec![1]);
    assert_eq!(page_count_summary.pages[1].left_image_hash, None);
    assert_eq!(page_count_summary.pages[1].right_text_hash, None);
}

fn run_accessibility_navigation_smoke(state: tauri::State<'_, AppState>, temp_dir: &Path) {
    let pdf_path = temp_dir.join("accessibility-navigation.pdf");
    write_text_pdf(&pdf_path, &["Accessible text smoke page"]);

    let opened = file::open_file(state.clone(), path_string(&pdf_path), None)
        .expect("accessibility smoke PDF should open");

    let report = accessibility::inspect_pdf_accessibility(state.clone(), opened.doc_id.clone())
        .expect("accessibility report should inspect generated PDF");
    assert_eq!(report.page_count, 1);
    assert!(!report.is_tagged);
    assert_eq!(report.pages.len(), 1);
    assert!(report.pages[0].text_object_count > 0);
    assert!(report
        .issues
        .iter()
        .any(|issue| issue.category == "tagging"));

    let tag_tree = accessibility::inspect_pdf_tag_tree(state.clone(), opened.doc_id.clone())
        .expect("tag tree inspection should run");
    assert!(!tag_tree.has_struct_tree_root);

    let boxes = accessibility::inspect_page_boxes(state.clone(), opened.doc_id.clone(), 0)
        .expect("page boxes should inspect");
    assert_eq!(boxes.page_index, 0);
    assert!(boxes.media_box.is_some());

    let measurement = accessibility::measure_pdf_geometry(
        "distance".to_string(),
        vec![
            accessibility::MeasurementPoint { x: 0.0, y: 0.0 },
            accessibility::MeasurementPoint { x: 72.0, y: 0.0 },
        ],
    )
    .expect("measurement should run");
    assert_eq!(measurement.distance_points, Some(72.0));
    assert_eq!(measurement.distance_inches, Some(1.0));

    file::close_document(state, opened.doc_id).expect("document should close");
}

fn assert_pdf_copy_blocks_open_destinations<T: std::fmt::Debug>(
    state: tauri::State<'_, AppState>,
    source: &Path,
    write: impl Fn(&Path) -> AppResult<T>,
) {
    let alias = source.with_extension("alias.pdf");
    fs::hard_link(source, &alias).expect("create a hard-link alias to the open source");
    let other_path = source.with_extension("other.pdf");
    write_text_pdf(&other_path, &["Separate open PDF"]);
    let other =
        file::open_file(state.clone(), path_string(&other_path), None).expect("open another PDF");

    for path in [source, &alias, &other_path] {
        let previous = fs::read(path).expect("read destination before attempted write");
        let error = write(path).expect_err("copy must reject an open destination");
        assert!(matches!(error, AppError::InvalidInput(_)), "{error}");
        assert_eq!(
            fs::read(path).expect("read protected destination"),
            previous
        );
    }

    file::close_document(state, other.doc_id).expect("close separate PDF");
}

fn run_form_fill_smoke(state: tauri::State<'_, AppState>, temp_dir: &Path) {
    let source = temp_dir.join("form.pdf");
    write_form_pdf(&source);

    let opened =
        file::open_file(state.clone(), path_string(&source), None).expect("form PDF should open");
    let fields = forms::get_form_fields(state.clone(), opened.doc_id.clone())
        .expect("form fields should parse");
    assert_eq!(fields.len(), 3);

    let name = find_form_field(&fields, "applicant.name");
    assert_eq!(name.field_type, "text");
    assert_eq!(name.value, "Sam");
    assert_eq!(name.max_length, Some(20));
    assert_eq!(name.widgets.len(), 1);
    assert_eq!(name.widgets[0].page_index, 0);

    let checkbox = find_form_field(&fields, "agree");
    assert_eq!(checkbox.field_type, "checkbox");
    assert_eq!(checkbox.value, "false");

    let state_field = find_form_field(&fields, "state");
    assert_eq!(state_field.field_type, "choice");
    assert_eq!(state_field.value, "CA");
    assert_eq!(state_field.options.len(), 2);

    let values = vec![
        forms::FormValueUpdate {
            field_name: "applicant.name".to_string(),
            value: "Morgan".to_string(),
        },
        forms::FormValueUpdate {
            field_name: "agree".to_string(),
            value: "true".to_string(),
        },
        forms::FormValueUpdate {
            field_name: "state".to_string(),
            value: "NY".to_string(),
        },
    ];
    let save = |values, path: &Path| {
        forms::save_filled_form(
            state.clone(),
            opened.doc_id.clone(),
            values,
            path_string(path),
        )
    };
    let original = fs::read(&source).expect("read original form");
    assert_pdf_copy_blocks_open_destinations(state.clone(), &source, |path| {
        save(values.clone(), path)
    });
    let filled_path = temp_dir.join("filled-form.pdf");
    let previous = b"Previous closed form copy";
    fs::write(&filled_path, previous).expect("write existing destination");
    let mut invalid_values = values.clone();
    invalid_values[2].field_name = "missing-field".to_string();
    save(invalid_values, &filled_path).expect_err("unknown field must fail");
    assert_eq!(
        fs::read(&filled_path).expect("read untouched copy"),
        previous
    );

    let save_result =
        save(values, &filled_path).expect("filled form copy should replace closed destination");
    assert_eq!(save_result.output_path, path_string(&filled_path));
    assert_eq!(save_result.field_count, 3);
    assert_eq!(fs::read(&source).expect("read preserved source"), original);

    file::close_document(state.clone(), opened.doc_id).expect("form document should close");

    let reopened = file::open_file(state.clone(), path_string(&filled_path), None)
        .expect("filled form PDF should reopen");
    let filled_fields = forms::get_form_fields(state.clone(), reopened.doc_id.clone())
        .expect("filled form fields should parse");
    assert_eq!(
        find_form_field(&filled_fields, "applicant.name").value,
        "Morgan"
    );
    assert_eq!(find_form_field(&filled_fields, "agree").value, "true");
    assert_eq!(find_form_field(&filled_fields, "state").value, "NY");

    file::close_document(state, reopened.doc_id).expect("filled form document should close");
}

fn run_signature_flatten_smoke(state: tauri::State<'_, AppState>, temp_dir: &Path) {
    let source = temp_dir.join("signature-source.pdf");
    write_text_pdf(&source, &["Signature flatten smoke"]);

    let opened =
        file::open_file(state.clone(), path_string(&source), None).expect("source should open");
    let placements = vec![
        signatures::FlattenPlacement {
            id: "sig-1".to_string(),
            page_index: 0,
            kind: signatures::FlattenPlacementKind::SignatureText,
            bounds: signatures::FlattenBounds {
                x: 72.0,
                y: 120.0,
                width: 180.0,
                height: 48.0,
            },
            text: Some("Sam User".to_string()),
            image_data: None,
            color: Some("#111111".to_string()),
            opacity: Some(1.0),
        },
        signatures::FlattenPlacement {
            id: "sig-image-1".to_string(),
            page_index: 0,
            kind: signatures::FlattenPlacementKind::InitialsImage,
            bounds: signatures::FlattenBounds {
                x: 72.0,
                y: 190.0,
                width: 120.0,
                height: 64.0,
            },
            text: None,
            image_data: Some(test_signature_png_data_url()),
            color: None,
            opacity: Some(0.72),
        },
    ];
    let annotations = vec![signatures::FlattenAnnotation {
        stroke: None,
        id: "stamp-1".to_string(),
        page_index: 0,
        annotation_type: signatures::FlattenAnnotationType::Stamp,
        color: "#8A1F11".to_string(),
        content: Some("APPROVED".to_string()),
        bounds: signatures::FlattenBounds {
            x: 320.0,
            y: 120.0,
            width: 150.0,
            height: 52.0,
        },
    }];
    let header_footer = signatures::HeaderFooterOptions {
        header_left: Some("Local Header".to_string()),
        header_center: None,
        header_right: None,
        footer_left: None,
        footer_center: None,
        footer_right: None,
        include_page_numbers: true,
        page_number_format: Some("Page {page} of {total}".to_string()),
        font_size: 9.0,
        color: "#111111".to_string(),
        margin: 36.0,
    };
    let bates = signatures::BatesNumberingOptions {
        enabled: true,
        prefix: "BATES-".to_string(),
        suffix: String::new(),
        start_number: 7,
        digits: 4,
        position: signatures::BatesPosition::BottomLeft,
        font_size: 9.0,
        color: "#111111".to_string(),
        margin: 36.0,
        page_indices: None,
    };
    let flatten = |placements, path: &Path| {
        signatures::flatten_pdf(
            state.clone(),
            opened.doc_id.clone(),
            placements,
            annotations.clone(),
            Some(header_footer.clone()),
            Some(bates.clone()),
            path_string(path),
        )
    };
    let original = fs::read(&source).expect("read signature source");
    assert_pdf_copy_blocks_open_destinations(state.clone(), &source, |path| {
        flatten(placements.clone(), path)
    });
    let flattened_path = temp_dir.join("signature-flattened.pdf");
    let previous = b"Previous closed flattened copy";
    fs::write(&flattened_path, previous).expect("write existing destination");
    let mut invalid_placements = placements.clone();
    invalid_placements[1].image_data = Some("data:image/png;base64,AAAA".to_string());
    flatten(invalid_placements, &flattened_path).expect_err("invalid image must fail");
    assert_eq!(
        fs::read(&flattened_path).expect("read untouched copy"),
        previous
    );

    let result =
        flatten(placements, &flattened_path).expect("flatten should replace closed destination");

    assert_eq!(result.output_path, path_string(&flattened_path));
    assert_eq!(result.placement_count, 2);
    assert_eq!(result.annotation_count, 1);
    assert_eq!(result.page_count, 1);
    assert_eq!(fs::read(&source).expect("read preserved source"), original);

    file::close_document(state.clone(), opened.doc_id).expect("source should close");

    let reopened = file::open_file(state.clone(), path_string(&flattened_path), None)
        .expect("flattened PDF should reopen");
    assert_eq!(reopened.page_count, 1);
    let rendered = render::render_page(state.clone(), reopened.doc_id.clone(), 0, 96.0)
        .expect("flattened page should render");
    assert!(rendered.data.starts_with("iVBORw0KGgo"));

    let signature_matches = search::search_document(
        state.clone(),
        reopened.doc_id.clone(),
        "Sam User".to_string(),
        false,
    )
    .expect("flattened signature text should be searchable");
    assert_eq!(signature_matches.len(), 1);

    let bates_matches = search::search_document(
        state.clone(),
        reopened.doc_id.clone(),
        "BATES-0007".to_string(),
        false,
    )
    .expect("flattened Bates text should be searchable");
    assert_eq!(bates_matches.len(), 1);

    file::close_document(state, reopened.doc_id).expect("flattened document should close");
}

fn run_protect_smoke(state: tauri::State<'_, AppState>, temp_dir: &Path) {
    let secret = "TOKEN-900PDF-SECRET";
    let source = temp_dir.join("protect-source.pdf");
    write_multiline_text_pdf(
        &source,
        &[&[
            &format!("Protect smoke visible text {secret}"),
            "Contact secret@example.com +1 415 555 0101",
        ]],
    );

    let opened =
        file::open_file(state.clone(), path_string(&source), None).expect("source should open");

    let exact_hits = protect::search_redaction_targets(
        state.clone(),
        opened.doc_id.clone(),
        protect::RedactionSearchKind::ExactText,
        secret.to_string(),
        true,
    )
    .expect("exact redaction target search should find selectable text");
    assert_eq!(exact_hits.len(), 1);

    let email_hits = protect::search_redaction_targets(
        state.clone(),
        opened.doc_id.clone(),
        protect::RedactionSearchKind::Email,
        String::new(),
        false,
    )
    .expect("email redaction target search should run");
    assert_eq!(email_hits.len(), 1);
    assert_eq!(email_hits[0].text, "secret@example.com");

    assert!(
        protect::search_redaction_targets(
            state.clone(),
            opened.doc_id.clone(),
            protect::RedactionSearchKind::CustomRegex,
            " ".to_string(),
            false,
        )
        .is_err(),
        "blank custom regex should be rejected"
    );

    let redacted_path = temp_dir.join("redacted-output.pdf");
    let result = protect::apply_redactions(
        state.clone(),
        opened.doc_id.clone(),
        exact_hits
            .iter()
            .map(|hit| protect::RedactionMark {
                page_index: hit.page_index,
                bounds: hit.bounds.clone(),
            })
            .collect(),
        path_string(&redacted_path),
    )
    .expect("redaction export should save an irreversible copy");
    assert_eq!(result.redaction_count, 1);
    assert_eq!(result.redacted_page_count, 1);
    assert_eq!(result.rasterized_page_count, 1);

    let updated_metadata_path = temp_dir.join("metadata-updated.pdf");
    protect::update_document_metadata(
        state.clone(),
        opened.doc_id.clone(),
        protect::MetadataUpdates {
            title: Some("Sprint 5 Protect Smoke".to_string()),
            author: Some("900PDF Test".to_string()),
            ..Default::default()
        },
        path_string(&updated_metadata_path),
    )
    .expect("metadata update should save a copy");

    let scrubbed_metadata_path = temp_dir.join("metadata-scrubbed.pdf");
    let scrub_result = protect::scrub_document_metadata(
        state.clone(),
        opened.doc_id.clone(),
        path_string(&scrubbed_metadata_path),
    )
    .expect("metadata scrub should save a copy");
    assert!(scrub_result.scrubbed);

    file::close_document(state.clone(), opened.doc_id).expect("source should close");

    let redacted = file::open_file(state.clone(), path_string(&redacted_path), None)
        .expect("redacted PDF should reopen");
    let redacted_matches = search::search_document(
        state.clone(),
        redacted.doc_id.clone(),
        secret.to_string(),
        true,
    )
    .expect("redacted PDF search should run");
    assert!(
        redacted_matches.is_empty(),
        "secret must not remain searchable after redaction"
    );
    let redacted_text = search::extract_page_text(state.clone(), redacted.doc_id.clone(), 0)
        .expect("redacted PDF text extraction should run");
    assert!(
        !redacted_text.contains(secret),
        "secret must not remain extractable after redaction"
    );
    let redacted_bytes = fs::read(&redacted_path).expect("redacted output should be readable");
    assert!(
        !redacted_bytes
            .windows(secret.len())
            .any(|window| window == secret.as_bytes()),
        "secret bytes must not remain in the saved redacted PDF"
    );
    assert_rendered_redaction_center_is_black(
        state.clone(),
        redacted.doc_id.clone(),
        &exact_hits[0].bounds,
    );
    file::close_document(state.clone(), redacted.doc_id).expect("redacted document should close");

    let cropped_secret = "CROPBOX-900PDF-SECRET";
    let cropped_source = temp_dir.join("protect-cropped-source.pdf");
    write_cropped_text_pdf(
        &cropped_source,
        &format!("Cropped redaction smoke {cropped_secret}"),
    );
    let cropped_opened = file::open_file(state.clone(), path_string(&cropped_source), None)
        .expect("cropped source should open");
    let cropped_hits = protect::search_redaction_targets(
        state.clone(),
        cropped_opened.doc_id.clone(),
        protect::RedactionSearchKind::ExactText,
        cropped_secret.to_string(),
        true,
    )
    .expect("cropped exact redaction target search should find selectable text");
    assert_eq!(cropped_hits.len(), 1);
    let cropped_redacted_path = temp_dir.join("redacted-cropped-output.pdf");
    protect::apply_redactions(
        state.clone(),
        cropped_opened.doc_id.clone(),
        cropped_hits
            .iter()
            .map(|hit| protect::RedactionMark {
                page_index: hit.page_index,
                bounds: hit.bounds.clone(),
            })
            .collect(),
        path_string(&cropped_redacted_path),
    )
    .expect("cropped redaction export should save a visible burned copy");
    file::close_document(state.clone(), cropped_opened.doc_id)
        .expect("cropped source should close");

    let cropped_redacted =
        file::open_file(state.clone(), path_string(&cropped_redacted_path), None)
            .expect("cropped redacted PDF should reopen");
    assert_rendered_redaction_center_is_black(
        state.clone(),
        cropped_redacted.doc_id.clone(),
        &cropped_hits[0].bounds,
    );
    let cropped_matches = search::search_document(
        state.clone(),
        cropped_redacted.doc_id.clone(),
        cropped_secret.to_string(),
        true,
    )
    .expect("cropped redacted PDF search should run");
    assert!(
        cropped_matches.is_empty(),
        "cropped secret must not remain searchable after redaction"
    );
    file::close_document(state.clone(), cropped_redacted.doc_id)
        .expect("cropped redacted document should close");

    let metadata_updated =
        file::open_file(state.clone(), path_string(&updated_metadata_path), None)
            .expect("metadata-updated PDF should reopen");
    let metadata =
        protect::inspect_document_metadata(state.clone(), metadata_updated.doc_id.clone())
            .expect("metadata inspection should run");
    assert_eq!(metadata.title.as_deref(), Some("Sprint 5 Protect Smoke"));
    assert_eq!(metadata.author.as_deref(), Some("900PDF Test"));
    file::close_document(state.clone(), metadata_updated.doc_id)
        .expect("metadata-updated document should close");

    let scrubbed = file::open_file(state.clone(), path_string(&scrubbed_metadata_path), None)
        .expect("metadata-scrubbed PDF should reopen");
    let scrubbed_metadata =
        protect::inspect_document_metadata(state.clone(), scrubbed.doc_id.clone())
            .expect("scrubbed metadata inspection should run");
    assert!(scrubbed_metadata.title.is_none());
    assert!(scrubbed_metadata.author.is_none());
    file::close_document(state, scrubbed.doc_id).expect("scrubbed document should close");
}

fn run_ocr_smoke(state: tauri::State<'_, AppState>, zero_text_path: &Path, dir: &Path) {
    let availability = ocr::inspect_ocr_availability(state.clone())
        .expect("OCR availability check should not fail");
    if availability.supported {
        assert_eq!(availability.engine, "tesseract");
        assert!(availability
            .path
            .as_deref()
            .is_some_and(|path| !path.is_empty()));
    } else {
        assert!(availability
            .reason
            .as_deref()
            .is_some_and(|s| !s.is_empty()));
    }

    let opened = file::open_file(state.clone(), path_string(zero_text_path), None)
        .expect("zero-text PDF should open");

    let analysis = ocr::analyze_ocr_pages(state.clone(), opened.doc_id.clone(), Some(12))
        .expect("OCR analysis should classify pages by selectable text");
    assert_eq!(analysis.page_count, 1);
    assert_eq!(analysis.scanned_page_count, 1);
    assert_eq!(analysis.pages[0].page_index, 0);
    assert_eq!(analysis.pages[0].text_char_count, 0);
    assert_eq!(
        analysis.pages[0].classification,
        ocr::OcrPageClassification::ImageOnly
    );
    assert!(analysis.pages[0].needs_ocr);

    let searchable_pdf = ocr::export_ocr_searchable_pdf(
        state.clone(),
        opened.doc_id.clone(),
        None,
        None,
        None,
        None,
    )
    .expect("searchable OCR PDF command should return an explicit support result");
    let has_english =
        availability.supported && availability.languages.iter().any(|lang| lang == "eng");
    assert_eq!(searchable_pdf.supported, has_english);
    assert!(searchable_pdf.output_path.is_none());
    if !has_english {
        assert!(!searchable_pdf.reason.is_empty());
    }
    let blank = dir.join("ocr-blank.pdf");
    let empty = ocr::export_ocr_searchable_pdf(
        state.clone(),
        opened.doc_id.clone(),
        None,
        None,
        Some(6),
        Some(path_string(&blank)),
    )
    .unwrap();
    assert_eq!(empty.supported, has_english);
    assert!(empty.output_path.is_none() && !blank.exists());
    assert!(!empty.reason.is_empty());

    if !availability.supported {
        let error = ocr::ocr_page_text(
            state.clone(),
            opened.doc_id.clone(),
            0,
            Some("eng".to_string()),
            None,
            Some(200.0),
        )
        .expect_err("OCR should fail cleanly when Tesseract is missing");
        assert!(error.to_string().contains("OCR engine unavailable"));
    }

    file::close_document(state.clone(), opened.doc_id).expect("zero-text document should close");

    // Ubuntu CI provisions the English model. Other builds can test without OCR installed.
    if has_english {
        run_image_only_ocr(state.clone(), dir);
        searchable_ocr::run(state.clone(), dir, &availability.languages);
        mixed_page_ocr::run(state, dir);
    } else if std::env::var_os("NINEHUNDREDPDF_REQUIRE_ENGLISH_OCR").is_some() {
        panic!("Expected Tesseract with English data");
    }
}

fn run_image_only_ocr(state: tauri::State<'_, AppState>, dir: &Path) {
    let source = dir.join("ocr-input.pdf");
    let raster = dir.join("ocr-input.png");
    let scan = dir.join("ocr-image-only.pdf");
    let output = dir.join("ocr-output.txt");
    let phrase = "OFFLINE READING TEST";
    write_text_pdf(&source, &[phrase]);
    let id = file::open_file(state.clone(), path_string(&source), None)
        .unwrap()
        .doc_id;
    export::export_page_as_image(
        state.clone(),
        id.clone(),
        0,
        "png".into(),
        144.0,
        path_string(&raster),
    )
    .unwrap();
    file::close_document(state.clone(), id).unwrap();
    export::convert_images_to_pdf(
        state.clone(),
        vec![path_string(&raster)],
        path_string(&scan),
    )
    .unwrap();
    let id = file::open_file(state.clone(), path_string(&scan), None)
        .unwrap()
        .doc_id;
    let analysis = ocr::analyze_ocr_pages(state.clone(), id.clone(), Some(12)).unwrap();
    assert_eq!(analysis.scanned_page_count, 1);
    assert_eq!(analysis.pages[0].text_char_count, 0);
    let page = ocr::ocr_page_text(
        state.clone(),
        id.clone(),
        0,
        Some("eng".into()),
        Some(6),
        Some(200.0),
    )
    .unwrap();
    assert_eq!(page.text.trim(), phrase);
    let exported = ocr::export_ocr_text(
        state.clone(),
        id.clone(),
        None,
        Some("eng".into()),
        Some(6),
        Some(200.0),
        path_string(&output),
    )
    .unwrap();
    assert_eq!(exported.page_count, 1);
    assert!(fs::read_to_string(output).unwrap().contains(phrase));
    file::close_document(state, id).unwrap();
}

fn run_conversion_smoke(state: tauri::State<'_, AppState>, temp_dir: &Path) {
    let source = temp_dir.join("conversion-source.pdf");
    let page_one = [
        "900PDF Sprint 7 conversion smoke",
        "Name | Qty | Price",
        "Rice | 2 | 10",
        "Beans | 1 | 4",
    ];
    let page_two = ["Second conversion page", "Item\tCount", "Pens\t3"];
    write_multiline_text_pdf(&source, &[&page_one, &page_two]);

    let opened =
        file::open_file(state.clone(), path_string(&source), None).expect("source should open");
    assert_eq!(opened.page_count, 2);

    let batch_dir = temp_dir.join("page-images");
    fs::create_dir_all(&batch_dir).expect("batch output dir should be writable");
    let image_batch = export::export_pages_as_image_batch(
        state.clone(),
        opened.doc_id.clone(),
        None,
        "png".to_string(),
        96.0,
        path_string(&batch_dir),
        Some("sprint-7".to_string()),
    )
    .expect("image batch export should write PNG files");
    assert_eq!(image_batch.page_count, 2);
    assert_eq!(image_batch.files.len(), 2);
    assert!(image_batch.files[0].ends_with("sprint-7_page_001.png"));
    for file_path in &image_batch.files {
        let bytes = fs::read(file_path).expect("batch image should be readable");
        assert!(bytes.starts_with(b"\x89PNG\r\n\x1A\n"));
    }

    let single_tiff = temp_dir.join("second-page.tif");
    export::export_page_as_image(
        state.clone(),
        opened.doc_id.clone(),
        1,
        "TIF".into(),
        96.0,
        path_string(&single_tiff),
    )
    .expect("export a TIFF with the short extension");
    let tiff_batch = export::export_pages_as_image_batch(
        state.clone(),
        opened.doc_id.clone(),
        Some(vec![1, 0, 1]),
        "tiff".into(),
        96.0,
        path_string(&batch_dir),
        Some("review".into()),
    )
    .expect("batch should export each distinct page once");
    assert_eq!(tiff_batch.format, "tiff");
    assert_eq!(tiff_batch.page_count, 2);
    assert_eq!(tiff_batch.files.len(), 2);
    for (index, path) in tiff_batch.files.iter().enumerate() {
        assert!(path.ends_with(&format!("review_page_{:03}.tiff", index + 1)));
        let tiff = image::load_from_memory_with_format(&fs::read(path).unwrap(), ImageFormat::Tiff)
            .expect("decode TIFF image");
        let png = image::open(&image_batch.files[index]).unwrap();
        assert_eq!(tiff.dimensions(), png.dimensions());
        assert_eq!(tiff.to_rgba8(), png.to_rgba8(), "page pixels must match");
    }
    let second = fs::read(&tiff_batch.files[1]).unwrap();
    assert_eq!(fs::read(&single_tiff).unwrap(), second);
    fs::remove_file(&tiff_batch.files[0]).unwrap();
    let conflict = export::export_pages_as_image_batch(
        state.clone(),
        opened.doc_id.clone(),
        None,
        "tif".into(),
        96.0,
        path_string(&batch_dir),
        Some("review".into()),
    )
    .expect_err("a later TIFF already exists");
    assert!(conflict.to_string().contains("already exists"));
    assert!(!Path::new(&tiff_batch.files[0]).exists());
    assert_eq!(fs::read(&tiff_batch.files[1]).unwrap(), second);

    let csv_path = temp_dir.join("tables.csv");
    let table_result = export::export_tables_to_csv(
        state.clone(),
        opened.doc_id.clone(),
        Some(vec![0]),
        path_string(&csv_path),
    )
    .expect("table CSV export should run");
    assert!(table_result.best_effort);
    assert_eq!(table_result.page_count, 1);
    assert!(table_result.table_count >= 1);
    assert!(table_result.row_count >= 3);
    let csv = fs::read_to_string(&csv_path).expect("table CSV should be readable");
    assert!(csv.contains("page,table,row,column_1,column_2,column_3"));
    assert!(csv.contains("1,1,1,Name,Qty,Price"));
    assert!(csv.contains("1,1,2,Rice,2,10"));
    assert!(
        !csv.contains("Pens"),
        "page-one table export should not include page-two rows"
    );

    let csv_page_two_path = temp_dir.join("tables-page-two.csv");
    let table_page_two_result = export::export_tables_to_csv(
        state.clone(),
        opened.doc_id.clone(),
        Some(vec![1]),
        path_string(&csv_page_two_path),
    )
    .expect("page-two table CSV export should run");
    assert_eq!(table_page_two_result.page_count, 1);
    assert!(table_page_two_result.row_count >= 2);
    let csv_page_two =
        fs::read_to_string(&csv_page_two_path).expect("page-two CSV should be readable");
    assert!(csv_page_two.contains("2,1,1,Item,Count"));
    assert!(csv_page_two.contains("2,1,2,Pens,3"));
    assert!(
        !csv_page_two.contains("Rice"),
        "page-two table export should not include page-one rows"
    );

    let optimized_path = temp_dir.join("conversion-source-optimized.pdf");
    let optimization = export::optimize_pdf_lossless(
        state.clone(),
        opened.doc_id.clone(),
        path_string(&optimized_path),
    )
    .expect("lossless optimization should save a PDF copy");
    assert!(optimization.supported);
    assert_eq!(optimization.quality, "lossless");
    assert!(optimization.before_bytes > 0);
    assert!(optimization.after_bytes > 0);
    assert_pdf_page_count(state.clone(), &path_string(&optimized_path), 2);

    file::close_document(state.clone(), opened.doc_id).expect("conversion source should close");

    let image_one = temp_dir.join("image-source-one.png");
    let image_two = temp_dir.join("image-source-two.png");
    write_test_png(&image_one, 8, 6, [180, 30, 30, 255]);
    write_test_png(&image_two, 6, 8, [20, 90, 180, 220]);
    let images_pdf = temp_dir.join("images-to-pdf.pdf");
    let image_conversion = export::convert_images_to_pdf(
        state.clone(),
        vec![path_string(&image_one), path_string(&image_two)],
        path_string(&images_pdf),
    )
    .expect("image files should convert to a local PDF");
    assert_eq!(image_conversion.page_count, 2);
    assert_eq!(image_conversion.source_count, 2);
    assert!(image_conversion.warnings.is_empty());
    assert_pdf_page_count(state.clone(), &path_string(&images_pdf), 2);
    docx::run(state.clone(), temp_dir, &images_pdf);

    let text_source = temp_dir.join("plain-source.txt");
    fs::write(&text_source, "Plain text PDF conversion smoke")
        .expect("plain text source should be writable");
    let text_pdf = temp_dir.join("plain-source.pdf");
    let text_result = export::convert_text_file_to_pdf(
        state.clone(),
        path_string(&text_source),
        "txt".to_string(),
        path_string(&text_pdf),
    )
    .expect("plain text should convert to PDF");
    assert_eq!(text_result.page_count, 1);
    assert!(text_result.warnings.is_empty());
    assert_pdf_search_contains(state.clone(), &text_pdf, "Plain text");

    let markdown_source = temp_dir.join("markdown-source.md");
    fs::write(
        &markdown_source,
        "# Markdown Conversion\n- [Local link](https://example.invalid)\n",
    )
    .expect("Markdown source should be writable");
    let markdown_pdf = temp_dir.join("markdown-source.pdf");
    let markdown_result = export::convert_text_file_to_pdf(
        state.clone(),
        path_string(&markdown_source),
        "markdown".to_string(),
        path_string(&markdown_pdf),
    )
    .expect("Markdown should convert to a plain-text PDF");
    assert_eq!(markdown_result.page_count, 1);
    assert!(markdown_result
        .warnings
        .iter()
        .any(|warning| warning.contains("stripped plain text")));
    assert_pdf_search_contains(state.clone(), &markdown_pdf, "Markdown Conversion");

    let html_source = temp_dir.join("html-source.html");
    fs::write(
        &html_source,
        "<html><body><h1>HTML Conversion</h1><p>Local only</p><script>secret()</script></body></html>",
    )
    .expect("HTML source should be writable");
    let html_pdf = temp_dir.join("html-source.pdf");
    let html_result = export::convert_text_file_to_pdf(
        state.clone(),
        path_string(&html_source),
        "html".to_string(),
        path_string(&html_pdf),
    )
    .expect("HTML should convert to a plain-text PDF");
    assert_eq!(html_result.page_count, 1);
    assert!(html_result
        .warnings
        .iter()
        .any(|warning| warning.contains("stripped plain text")));
    assert_pdf_search_contains(state, &html_pdf, "HTML Conversion");
}

fn assert_rendered_redaction_center_is_black(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    bounds: &protect::RedactionBounds,
) {
    let dimensions = render::get_page_dimensions(state.clone(), doc_id.clone(), 0)
        .expect("redacted page dimensions should load");
    let rendered =
        render::render_page(state, doc_id, 0, 72.0).expect("redacted page should render");
    let png_bytes = decode_standard(&rendered.data).expect("render should be base64 PNG");
    let image = image::load_from_memory(&png_bytes).expect("render should decode as image");
    let center_x = bounds.x + bounds.width / 2.0;
    let center_y = bounds.y + bounds.height / 2.0;
    let pixel_x = (center_x / dimensions.width * rendered.width as f32)
        .round()
        .clamp(0.0, (rendered.width - 1) as f32) as u32;
    let pixel_y = ((dimensions.height - center_y) / dimensions.height * rendered.height as f32)
        .round()
        .clamp(0.0, (rendered.height - 1) as f32) as u32;
    let pixel = image.get_pixel(pixel_x, pixel_y).0;
    assert!(
        pixel[0] <= 8 && pixel[1] <= 8 && pixel[2] <= 8,
        "expected redaction center pixel to be black, got rgba({},{},{},{}) at ({},{})",
        pixel[0],
        pixel[1],
        pixel[2],
        pixel[3],
        pixel_x,
        pixel_y
    );
}

fn find_form_field<'a>(
    fields: &'a [forms::FormFieldDescriptor],
    name: &str,
) -> &'a forms::FormFieldDescriptor {
    fields
        .iter()
        .find(|field| field.name == name)
        .unwrap_or_else(|| panic!("expected form field named {name}"))
}

fn unique_temp_dir() -> PathBuf {
    std::env::temp_dir().join(format!("900pdf-native-smoke-{}", uuid::Uuid::new_v4()))
}

fn smoke_pdf_fixture_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("src-tauri should have a repository parent")
        .join("tests")
        .join("fixtures")
        .join("native-smoke.pdf")
}

fn build_test_app(temp_dir: &Path) -> tauri::App<tauri::test::MockRuntime> {
    let app_data_dir = temp_dir.join("app-data");
    let db = Database::new(&app_data_dir).expect("test database should initialize");
    build_app_with_database(app_data_dir, db)
}

// The mock runtime can retain managed state after the app is dropped. Use
// SQLite in memory for PDF fixtures so Windows can delete the whole directory.
fn build_fixture_app(temp_dir: &Path) -> tauri::App<tauri::test::MockRuntime> {
    let db = Database::in_memory().expect("fixture database should initialize");
    build_app_with_database(temp_dir.join("app-data"), db)
}

fn build_app_with_database(
    app_data_dir: PathBuf,
    db: Database,
) -> tauri::App<tauri::test::MockRuntime> {
    tauri::test::mock_builder()
        .manage(AppState {
            engine: PdfEngine::new().expect("pdfium should initialize"),
            open_documents: Arc::new(Mutex::new(HashMap::new())),
            db: Arc::new(Mutex::new(db)),
            app_data_dir,
        })
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .expect("mock app should build")
}

fn path_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn test_signature_png_data_url() -> String {
    let image: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::from_fn(3, 2, |x, y| {
        if (x + y) % 2 == 0 {
            Rgba([20, 20, 20, 255])
        } else {
            Rgba([20, 20, 20, 96])
        }
    });
    let mut bytes = Cursor::new(Vec::new());
    image::DynamicImage::ImageRgba8(image)
        .write_to(&mut bytes, ImageFormat::Png)
        .expect("test signature image should encode as PNG");
    format!("data:image/png;base64,{}", encode_standard(bytes.get_ref()))
}

fn assert_pdf_page_count(state: tauri::State<'_, AppState>, path: &str, expected: u32) {
    let opened =
        file::open_file(state.clone(), path.to_string(), None).expect("PDF output should open");
    assert_eq!(
        opened.page_count, expected,
        "unexpected page count for {path}"
    );
    file::close_document(state, opened.doc_id).expect("PDF output should close");
}

fn assert_pdf_search_contains(state: tauri::State<'_, AppState>, path: &Path, needle: &str) {
    let opened =
        file::open_file(state.clone(), path_string(path), None).expect("PDF output should open");
    let matches = search::search_document(
        state.clone(),
        opened.doc_id.clone(),
        needle.to_string(),
        false,
    )
    .expect("PDF output search should run");
    assert!(
        !matches.is_empty(),
        "expected converted PDF {} to contain searchable text {needle}",
        path.display()
    );
    file::close_document(state, opened.doc_id).expect("PDF output should close");
}

fn assert_direct_edit_pdf_objects(path: &Path) {
    let document = LopdfDocument::load(path).expect("direct-edited PDF should load externally");
    let page_id = *document
        .get_pages()
        .get(&1)
        .expect("direct-edited PDF should keep first page");
    let content = document.get_page_content(page_id);
    let content = String::from_utf8_lossy(&content);
    assert!(content.contains("Sprint 8 direct text"));
    assert!(content.contains(" re"));
    assert!(content.contains(" Do"));

    let page = document
        .get_dictionary(page_id)
        .expect("direct-edited page dictionary should be readable");
    let resources = page
        .get(b"Resources")
        .and_then(LopdfObject::as_dict)
        .expect("direct-edited page resources should be readable");
    let xobjects = resources
        .get(b"XObject")
        .and_then(LopdfObject::as_dict)
        .expect("direct image XObject should be registered as a page resource");
    assert_eq!(xobjects.len(), 1);

    let annotations = page
        .get(b"Annots")
        .and_then(LopdfObject::as_array)
        .expect("direct link annotation should be stored on the page");
    assert_eq!(annotations.len(), 1);
    let annotation_id = annotations[0]
        .as_reference()
        .expect("direct link annotation should be indirect");
    let annotation = document
        .get_dictionary(annotation_id)
        .expect("direct link annotation dictionary should be readable");
    assert_eq!(
        annotation
            .get(b"Subtype")
            .and_then(LopdfObject::as_name)
            .expect("direct link annotation subtype should be readable"),
        b"Link"
    );
    let action = annotation
        .get(b"A")
        .and_then(LopdfObject::as_dict)
        .expect("direct link annotation action should be readable");
    assert_eq!(
        std::str::from_utf8(
            action
                .get(b"URI")
                .and_then(LopdfObject::as_str)
                .expect("direct link URI should be a literal string")
        )
        .expect("direct link URI should be UTF-8"),
        "https://example.com/sprint-8"
    );
}

fn write_test_png(path: &Path, width: u32, height: u32, rgba: [u8; 4]) {
    let image: ImageBuffer<Rgba<u8>, Vec<u8>> = ImageBuffer::from_fn(width, height, |x, y| {
        let mut pixel = rgba;
        if (x + y) % 2 == 1 {
            pixel[0] = pixel[0].saturating_sub(30);
            pixel[1] = pixel[1].saturating_add(20);
            pixel[2] = pixel[2].saturating_add(10);
        }
        Rgba(pixel)
    });
    image::DynamicImage::ImageRgba8(image)
        .save_with_format(path, ImageFormat::Png)
        .expect("test PNG should be writable");
}

fn write_blank_pdf(path: &Path, page_count: usize) {
    assert!(
        page_count > 0,
        "blank test PDF must contain at least one page"
    );

    write_sized_text_pdf(path, &vec![""; page_count], 595, 842);
}

fn write_text_pdf(path: &Path, page_texts: &[&str]) {
    write_text_pdf_with_page_box(path, page_texts, 612, 792, None);
}

fn write_sized_text_pdf(path: &Path, page_texts: &[&str], width: u32, height: u32) {
    write_text_pdf_with_page_box(path, page_texts, width, height, None);
}

fn write_cropped_text_pdf(path: &Path, text: &str) {
    let page_texts = [text];
    write_text_pdf_with_page_box(path, &page_texts, 700, 900, Some((50, 50, 662, 842)));
}

fn write_multiline_text_pdf(path: &Path, page_lines: &[&[&str]]) {
    assert!(
        !page_lines.is_empty(),
        "test PDF must contain at least one page"
    );

    let page_count = page_lines.len();
    let font_object_id = 3;
    let page_object_ids: Vec<usize> = (0..page_count).map(|index| 4 + index * 2).collect();
    let content_object_ids: Vec<usize> = (0..page_count).map(|index| 5 + index * 2).collect();
    let object_count = 3 + page_count * 2;

    let kids = page_object_ids
        .iter()
        .map(|id| format!("{id} 0 R"))
        .collect::<Vec<_>>()
        .join(" ");

    let mut pdf = String::from("%PDF-1.4\n");
    let mut offsets: Vec<usize> = Vec::with_capacity(object_count);

    push_pdf_object(
        &mut pdf,
        &mut offsets,
        1,
        "<< /Type /Catalog /Pages 2 0 R >>\n",
    );
    push_pdf_object(
        &mut pdf,
        &mut offsets,
        2,
        &format!("<< /Type /Pages /Kids [{kids}] /Count {page_count} >>\n"),
    );
    push_pdf_object(
        &mut pdf,
        &mut offsets,
        font_object_id,
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\n",
    );

    for ((page_object_id, content_object_id), lines) in page_object_ids
        .iter()
        .zip(content_object_ids.iter())
        .zip(page_lines.iter())
    {
        push_pdf_object(
            &mut pdf,
            &mut offsets,
            *page_object_id,
            &format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 {font_object_id} 0 R >> >> /Contents {content_object_id} 0 R >>\n",
            ),
        );

        let mut content = String::from("BT\n/F1 18 Tf\n24 TL\n72 720 Td\n");
        for line in *lines {
            content.push_str(&format!("({}) Tj\nT*\n", escape_pdf_text(line)));
        }
        content.push_str("ET\n");
        push_pdf_object(
            &mut pdf,
            &mut offsets,
            *content_object_id,
            &format!(
                "<< /Length {} >>\nstream\n{}endstream\n",
                content.len(),
                content
            ),
        );
    }

    let xref_offset = pdf.len();
    pdf.push_str(&format!("xref\n0 {}\n", object_count + 1));
    pdf.push_str("0000000000 65535 f \n");
    for offset in offsets {
        pdf.push_str(&format!("{offset:010} 00000 n \n"));
    }
    pdf.push_str(&format!(
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n",
        object_count + 1,
        xref_offset
    ));

    fs::write(path, pdf).expect("multiline text test PDF should be writable");
}

fn write_text_pdf_with_page_box(
    path: &Path,
    page_texts: &[&str],
    width: u32,
    height: u32,
    crop_box: Option<(u32, u32, u32, u32)>,
) {
    assert!(
        !page_texts.is_empty(),
        "test PDF must contain at least one page"
    );

    let page_count = page_texts.len();
    let font_object_id = 3;
    let page_object_ids: Vec<usize> = (0..page_count).map(|index| 4 + index * 2).collect();
    let content_object_ids: Vec<usize> = (0..page_count).map(|index| 5 + index * 2).collect();
    let object_count = 3 + page_count * 2;

    let kids = page_object_ids
        .iter()
        .map(|id| format!("{id} 0 R"))
        .collect::<Vec<_>>()
        .join(" ");

    let mut pdf = String::from("%PDF-1.4\n");
    let mut offsets: Vec<usize> = Vec::with_capacity(object_count);

    push_pdf_object(
        &mut pdf,
        &mut offsets,
        1,
        "<< /Type /Catalog /Pages 2 0 R >>\n",
    );
    push_pdf_object(
        &mut pdf,
        &mut offsets,
        2,
        &format!("<< /Type /Pages /Kids [{kids}] /Count {page_count} >>\n"),
    );
    push_pdf_object(
        &mut pdf,
        &mut offsets,
        font_object_id,
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\n",
    );

    for ((page_object_id, content_object_id), text) in page_object_ids
        .iter()
        .zip(content_object_ids.iter())
        .zip(page_texts.iter())
    {
        push_pdf_object(
            &mut pdf,
            &mut offsets,
            *page_object_id,
            &format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width} {height}]{crop_box_entry} /Resources << /Font << /F1 {font_object_id} 0 R >> >> /Contents {content_object_id} 0 R >>\n",
                crop_box_entry = crop_box
                    .map(|(left, bottom, right, top)| format!(
                        " /CropBox [{left} {bottom} {right} {top}]"
                    ))
                    .unwrap_or_default()
            ),
        );

        let content = format!(
            "BT\n/F1 24 Tf\n72 720 Td\n({}) Tj\nET\n",
            escape_pdf_text(text)
        );
        push_pdf_object(
            &mut pdf,
            &mut offsets,
            *content_object_id,
            &format!(
                "<< /Length {} >>\nstream\n{}endstream\n",
                content.len(),
                content
            ),
        );
    }

    let xref_offset = pdf.len();
    pdf.push_str(&format!("xref\n0 {}\n", object_count + 1));
    pdf.push_str("0000000000 65535 f \n");
    for offset in offsets {
        pdf.push_str(&format!("{offset:010} 00000 n \n"));
    }
    pdf.push_str(&format!(
        "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n",
        object_count + 1,
        xref_offset
    ));

    fs::write(path, pdf).expect("test PDF should be writable");
}

fn write_form_pdf(path: &Path) {
    let mut pdf = String::from("%PDF-1.4\n");
    let mut offsets: Vec<usize> = Vec::with_capacity(9);

    push_pdf_object(
        &mut pdf,
        &mut offsets,
        1,
        "<< /Type /Catalog /Pages 2 0 R /AcroForm 5 0 R >>\n",
    );
    push_pdf_object(
        &mut pdf,
        &mut offsets,
        2,
        "<< /Type /Pages /Kids [4 0 R] /Count 1 >>\n",
    );
    push_pdf_object(
        &mut pdf,
        &mut offsets,
        3,
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>\n",
    );
    push_pdf_object(
        &mut pdf,
        &mut offsets,
        4,
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >> /Contents 6 0 R /Annots [7 0 R 8 0 R 9 0 R] >>\n",
    );
    push_pdf_object(
        &mut pdf,
        &mut offsets,
        5,
        "<< /Fields [7 0 R 8 0 R 9 0 R] /NeedAppearances true >>\n",
    );

    let content = "BT\n/F1 14 Tf\n72 710 Td\n(900PDF AcroForm smoke) Tj\nET\n".to_string();
    push_pdf_object(
        &mut pdf,
        &mut offsets,
        6,
        &format!(
            "<< /Length {} >>\nstream\n{}endstream\n",
            content.len(),
            content
        ),
    );
    push_pdf_object(
        &mut pdf,
        &mut offsets,
        7,
        "<< /Type /Annot /Subtype /Widget /FT /Tx /T (applicant.name) /TU (Applicant name) /Rect [72 650 260 674] /V (Sam) /Ff 2 /MaxLen 20 /P 4 0 R /DA (/F1 10 Tf 0 g) >>\n",
    );
    push_pdf_object(
        &mut pdf,
        &mut offsets,
        8,
        "<< /Type /Annot /Subtype /Widget /FT /Btn /T (agree) /TU (Agree) /Rect [72 610 88 626] /V /Off /AS /Off /P 4 0 R >>\n",
    );
    push_pdf_object(
        &mut pdf,
        &mut offsets,
        9,
        "<< /Type /Annot /Subtype /Widget /FT /Ch /T (state) /TU (State) /Rect [72 570 220 594] /V (CA) /Opt [(CA) [(NY) (New York)]] /P 4 0 R >>\n",
    );

    let xref_offset = pdf.len();
    pdf.push_str("xref\n0 10\n");
    pdf.push_str("0000000000 65535 f \n");
    for offset in offsets {
        pdf.push_str(&format!("{offset:010} 00000 n \n"));
    }
    pdf.push_str(&format!(
        "trailer\n<< /Size 10 /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n",
        xref_offset
    ));

    fs::write(path, pdf).expect("form test PDF should be writable");
}

fn push_pdf_object(pdf: &mut String, offsets: &mut Vec<usize>, id: usize, body: &str) {
    assert_eq!(
        offsets.len() + 1,
        id,
        "test PDF objects must be written in ascending order"
    );
    offsets.push(pdf.len());
    pdf.push_str(&format!("{id} 0 obj\n{body}endobj\n"));
}

fn escape_pdf_text(text: &str) -> String {
    text.replace('\\', "\\\\")
        .replace('(', "\\(")
        .replace(')', "\\)")
}
