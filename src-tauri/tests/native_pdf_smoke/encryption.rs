use super::{path_string, write_text_pdf};
use lopdf::{Document, EncryptionState, EncryptionVersion, Object, Permissions};
use ninehundredpdf_lib::commands::{batch, edit, export, file, forms, protect, search, signatures};
use ninehundredpdf_lib::utils::error::{AppError, AppResult};
use ninehundredpdf_lib::AppState;
use std::fs;
use std::path::Path;

const FIRST_PAGE: &str = "Protected first page";

fn write_protected_fixture(path: &Path, user_password: &str, owner_password: &str) {
    write_text_pdf(path, &[FIRST_PAGE, "Protected second page"]);
    let mut document = Document::load(path).unwrap();
    let id = Object::String(
        b"900PDF test file".to_vec(),
        lopdf::StringFormat::Hexadecimal,
    );
    document.trailer.set("ID", vec![id.clone(), id]);
    let encryption = EncryptionState::try_from(EncryptionVersion::V2 {
        document: &document,
        owner_password,
        user_password,
        key_length: 128,
        permissions: Permissions::PRINTABLE,
    })
    .unwrap();
    document.encrypt(&encryption).unwrap();
    document.save(path).unwrap();
}

fn assert_rejected<T>(operation: &str, result: AppResult<T>) {
    match result {
        Err(AppError::InvalidInput(message)) if message.contains("encrypted PDFs") => (),
        Err(error) => panic!("{operation} returned an unrelated error: {error}"),
        Ok(_) => panic!("{operation} accepted an encrypted PDF"),
    }
}

pub(super) fn run(state: tauri::State<'_, AppState>, temp_dir: &Path) {
    for (name, password) in [
        ("requires-password", "test-user"),
        ("empty-user-password", ""),
    ] {
        let workspace = temp_dir.join(name);
        fs::create_dir(&workspace).unwrap();
        let encrypted = workspace.join("encrypted.pdf");
        let unencrypted = workspace.join("plain.pdf");
        let sentinel = workspace.join("unchanged.pdf");
        let fresh = workspace.join("never-created.pdf");
        let split_dir = workspace.join("split");
        fs::create_dir(&split_dir).unwrap();
        let owner = uuid::Uuid::new_v4().simple().to_string();
        write_protected_fixture(&encrypted, password, &owner);
        write_text_pdf(&unencrypted, &["Unencrypted first input"]);
        write_text_pdf(&sentinel, &["Previous output must survive"]);
        let encrypted_bytes = fs::read(&encrypted).unwrap();
        let sentinel_bytes = fs::read(&sentinel).unwrap();

        let parsed = Document::load(&encrypted).unwrap();
        if password.is_empty() {
            assert!(!parsed.is_encrypted() && parsed.was_encrypted());
        } else {
            assert!(parsed.is_encrypted());
        }
        let opened = file::open_file(
            state.clone(),
            path_string(&encrypted),
            (!password.is_empty()).then(|| password.to_owned()),
        )
        .unwrap();
        assert!(opened.is_encrypted);
        let plain_tab = file::open_file(state.clone(), path_string(&unencrypted), None).unwrap();
        let doc = || opened.doc_id.clone();
        let output = || path_string(&sentinel);
        let inputs = || vec![path_string(&unencrypted), path_string(&encrypted)];
        let ranges = || vec![edit::PageRange { start: 0, end: 0 }];

        // The password writer supports verified revision 6 owners only.
        // A legacy input must remain protected even when it opens automatically.
        assert!(
            protect::remove_pdf_password(state.clone(), doc(), Some(owner.clone()), output())
                .is_err()
        );
        assert!(protect::change_pdf_password(
            state.clone(),
            doc(),
            Some(owner),
            super::password_copies::options(2),
            output(),
        )
        .is_err());
        assert_rejected(
            "Merge with encrypted second input",
            edit::merge_pdfs(state.clone(), inputs(), output()),
        );
        assert_rejected(
            "Split",
            edit::split_pdf(
                state.clone(),
                path_string(&encrypted),
                ranges(),
                path_string(&split_dir),
            ),
        );
        assert_rejected(
            "Delete",
            edit::delete_pages(state.clone(), doc(), vec![0], output()),
        );
        assert_rejected(
            "Rotate",
            edit::rotate_pages(state.clone(), doc(), vec![0], 90, output()),
        );
        assert_rejected(
            "Reorder",
            edit::reorder_pages(state.clone(), doc(), vec![1, 0], output()),
        );
        assert_rejected(
            "Reorder in place",
            edit::reorder_pages(state.clone(), doc(), vec![1, 0], path_string(&encrypted)),
        );
        assert_rejected(
            "Extract",
            edit::extract_pages(state.clone(), doc(), vec![0], output()),
        );
        assert_rejected(
            "Duplicate",
            edit::duplicate_pages(state.clone(), doc(), vec![0], output()),
        );
        assert_rejected(
            "Insert blank page",
            edit::insert_blank_pages(
                state.clone(),
                doc(),
                None,
                1,
                Some(612.0),
                Some(792.0),
                output(),
            ),
        );
        assert_rejected(
            "Insert encrypted import",
            edit::insert_pdf_pages(
                state.clone(),
                plain_tab.doc_id.clone(),
                path_string(&encrypted),
                Some(vec![0]),
                None,
                output(),
            ),
        );
        assert_rejected(
            "Replace from encrypted import",
            edit::replace_pages_from_pdf(
                state.clone(),
                plain_tab.doc_id.clone(),
                vec![0],
                path_string(&encrypted),
                Some(vec![1]),
                output(),
            ),
        );
        assert_rejected(
            "Crop",
            edit::crop_pages(
                state.clone(),
                doc(),
                vec![0],
                edit::CropMargins {
                    left: 10.0,
                    right: 0.0,
                    top: 0.0,
                    bottom: 0.0,
                },
                output(),
            ),
        );
        assert_rejected(
            "Direct Edit",
            edit::apply_direct_content_edits(
                state.clone(),
                doc(),
                vec![edit::DirectEditAddition::Link {
                    page_index: 0,
                    bounds: edit::DirectEditBounds {
                        x: 25.0,
                        y: 25.0,
                        width: 40.0,
                        height: 20.0,
                    },
                    url: "https://example.test/".into(),
                }],
                vec![],
                path_string(&fresh),
            ),
        );
        assert_rejected(
            "Replace text",
            edit::replace_direct_text(
                state.clone(),
                doc(),
                0,
                None,
                FIRST_PAGE.into(),
                "Updated".into(),
                path_string(&fresh),
            ),
        );
        if let Some(font) = std::env::var_os("NINEHUNDREDPDF_TEST_FONT") {
            assert_rejected(
                "Replace Unicode text",
                edit::replace_direct_text_with_font(
                    state.clone(),
                    doc(),
                    0,
                    None,
                    FIRST_PAGE.into(),
                    "ÅÄÖ café ü".into(),
                    path_string(&fresh),
                    Some(path_string(Path::new(&font))),
                ),
            );
        }
        assert_rejected(
            "Delete object",
            edit::edit_direct_page_object(
                state.clone(),
                doc(),
                0,
                "selection".into(),
                edit::DirectPageObjectAction::Delete,
                None,
                path_string(&fresh),
            ),
        );
        assert_rejected(
            "Optimize",
            export::optimize_pdf_lossless(state.clone(), doc(), output()),
        );
        assert_rejected(
            "Fill Form",
            forms::save_filled_form(state.clone(), doc(), vec![], output()),
        );
        assert_rejected(
            "Flatten",
            signatures::flatten_pdf(state.clone(), doc(), vec![], vec![], None, None, output()),
        );
        assert_rejected(
            "Apply redactions",
            protect::apply_redactions(
                state.clone(),
                doc(),
                vec![protect::RedactionMark {
                    page_index: 0,
                    bounds: protect::RedactionBounds {
                        x: 25.0,
                        y: 25.0,
                        width: 40.0,
                        height: 20.0,
                    },
                }],
                output(),
            ),
        );
        assert_rejected(
            "Update metadata",
            protect::update_document_metadata(
                state.clone(),
                doc(),
                protect::MetadataUpdates {
                    title: Some("New title".into()),
                    ..Default::default()
                },
                output(),
            ),
        );
        assert_rejected(
            "Scrub metadata",
            protect::scrub_document_metadata(state.clone(), doc(), output()),
        );

        // The CLI dispatches through the standalone batch entry point.
        let plan = batch::execute_batch_plan(
            &state.engine,
            &state.app_data_dir,
            batch::BatchPlan {
                name: None,
                jobs: [
                    (
                        "merge",
                        batch::BatchOperation::Merge {
                            paths: inputs(),
                            output_path: output(),
                        },
                    ),
                    (
                        "split",
                        batch::BatchOperation::Split {
                            path: path_string(&encrypted),
                            ranges: ranges(),
                            output_dir: path_string(&split_dir),
                        },
                    ),
                    (
                        "optimize",
                        batch::BatchOperation::Optimize {
                            input_path: path_string(&encrypted),
                            output_path: output(),
                        },
                    ),
                ]
                .into_iter()
                .map(|(id, operation)| batch::BatchJob {
                    id: id.into(),
                    label: None,
                    operation,
                })
                .collect(),
            },
            batch::BatchRunOptions {
                stop_on_error: false,
            },
        );
        assert_eq!(plan.failed, 3, "{plan:?}");
        assert!(plan.output_paths.is_empty());
        for job in &plan.jobs {
            assert!(job.message.contains("encrypted PDFs"), "{job:?}");
        }
        assert!(!fresh.exists(), "protected Direct Edit created a file");
        assert!(fs::read_dir(&split_dir).unwrap().next().is_none());
        assert_eq!(fs::read(&sentinel).unwrap(), sentinel_bytes);
        assert_eq!(fs::read(&encrypted).unwrap(), encrypted_bytes);
        let saved = workspace.join("still-encrypted.pdf");
        file::save_file(state.clone(), doc(), path_string(&saved))
            .expect("copying the unannotated PDF should preserve encryption");
        file::close_document(state.clone(), doc()).unwrap();
        file::close_document(state.clone(), plain_tab.doc_id).unwrap();

        let reopened = file::open_file(
            state.clone(),
            path_string(&saved),
            (!password.is_empty()).then(|| password.to_owned()),
        )
        .unwrap();
        assert!(reopened.is_encrypted);
        assert_eq!(reopened.page_count, 2);
        assert!(
            search::extract_page_text(state.clone(), reopened.doc_id.clone(), 0)
                .unwrap()
                .contains(FIRST_PAGE)
        );
        file::close_document(state.clone(), reopened.doc_id).unwrap();
    }
}
