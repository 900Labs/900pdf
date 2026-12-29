use super::*;

const PRIOR: &[u8] = b"Earlier synthetic export";
const REFUSAL: &str = "Apply pending redactions";

#[test]
fn native_quick_exports_refuse_local_and_embedded_redactions() {
    let dir = unique_temp_dir();
    fs::create_dir_all(&dir).unwrap();
    let app = build_fixture_app(&dir);
    let state = app.state::<AppState>();
    fs::create_dir_all(&state.app_data_dir).unwrap();
    let outputs = dir.join("outputs");
    fs::create_dir(&outputs).unwrap();
    let prior = outputs.join("existing.txt");
    fs::write(&prior, PRIOR).unwrap();

    for embedded in [false, true] {
        let source = dir.join(if embedded {
            "embedded.pdf"
        } else {
            "local.pdf"
        });
        write_fixture(&source, &[mixed_prose(), mixed_table()]);
        if embedded {
            mark_saved_table(&source);
        }
        let original = fs::read(&source).unwrap();
        let id = file::open_file(state.clone(), path_string(&source), None)
            .unwrap()
            .doc_id;
        let local = (!embedded).then(|| mark_local_table(&state, &id));

        check_direct_refusals(&state, &id, &outputs);
        let jobs = export_jobs(&source, &outputs);
        for job in &jobs {
            let result =
                batch::run_batch_job(state.clone(), serde_json::from_value(job.clone()).unwrap())
                    .unwrap();
            check_failed_job(&result);
        }
        if embedded {
            // The CLI reads saved files only and has no access to the desktop database.
            let plan = dir.join("batch.json");
            fs::write(&plan, serde_json::to_vec(&json!({"jobs":jobs})).unwrap()).unwrap();
            let execution = std::process::Command::new(env!("CARGO_BIN_EXE_ninehundredpdf"))
                .args(["batch", "--plan"])
                .arg(&plan)
                .args(["--json", "--continue-on-error"])
                .env("TMPDIR", &dir)
                .env("TMP", &dir)
                .output()
                .unwrap();
            assert_eq!(execution.status.code(), Some(1));
            let summary: batch::BatchRunResult = serde_json::from_slice(&execution.stdout).unwrap();
            assert_eq!(summary.jobs.len(), jobs.len());
            for result in &summary.jobs {
                check_failed_job(result);
            }
        }
        assert!(fs::read(&source).unwrap() == original);
        assert_eq!(fs::read(&prior).unwrap(), PRIOR);
        assert_eq!(fs::read_dir(&outputs).unwrap().count(), 1);
        if let Some(mark) = local {
            annotate::delete_annotation(state.clone(), id.clone(), mark).unwrap();
        }
        file::close_document(state.clone(), id).unwrap();
    }
    fs::remove_dir_all(dir).unwrap();
}

fn mark_saved_table(source: &Path) {
    let mut pdf = LopdfDocument::load(source).unwrap();
    let second = pdf.get_pages()[&2];
    let mark = pdf.add_object(dictionary! {
        "Type" => "Annot", "Subtype" => "Redact",
        "Rect" => vec![42.into(), 40.into(), 498.into(), 698.into()],
    });
    let annotations = pdf.add_object(vec![Object::Reference(mark)]);
    pdf.get_dictionary_mut(second)
        .unwrap()
        .set("Annots", annotations);
    pdf.save(source).unwrap();
}

fn mark_local_table(state: &tauri::State<'_, AppState>, id: &str) -> String {
    annotate::create_annotation(
        state.clone(),
        id.into(),
        AnnotationInput {
            page_index: 1,
            annotation_type: AnnotationType::Redaction,
            color: None,
            bounds: AnnotationBounds {
                x: 2.,
                y: 2.,
                width: 456.,
                height: 660.,
            },
            content: None,
            status: None,
            stroke: None,
        },
    )
    .unwrap()
    .id
}

fn expect_pending<T>(result: AppResult<T>) {
    assert!(matches!(result, Err(AppError::InvalidInput(message)) if message.contains(REFUSAL)));
}

fn check_direct_refusals(state: &tauri::State<'_, AppState>, id: &str, dir: &Path) {
    for format in TEXT_ROUTES {
        expect_pending(export_text(
            state,
            id,
            format,
            &dir.join("existing.txt"),
            format.map(|_| true),
        ));
    }
    expect_pending(export::export_tables_to_csv(
        state.clone(),
        id.into(),
        None,
        path_string(&dir.join("invoice.csv")),
    ));
    expect_pending(ocr::export_ocr_text(
        state.clone(),
        id.into(),
        Some(vec![1]),
        Some("eng".into()),
        Some(6),
        Some(200.),
        path_string(&dir.join("ocr.txt")),
    ));
    expect_pending(export::export_page_as_image(
        state.clone(),
        id.into(),
        1,
        "png".into(),
        96.,
        path_string(&dir.join("invoice.png")),
    ));
    // Check the whole document even when the requested page is unmarked.
    expect_pending(export::export_pages_as_image_batch(
        state.clone(),
        id.into(),
        Some(vec![0]),
        "png".into(),
        96.,
        path_string(dir),
        None,
    ));
}

fn export_jobs(source: &Path, dir: &Path) -> Vec<Value> {
    let mut jobs = vec![
        table_job("csv", source, &dir.join("batch.csv"), Some(true)),
        json!({"id":"ocr", "operation":{"kind":"ocrText", "inputPath":source,
            "pageIndices":[1], "language":"eng", "outputPath":dir.join("ocr.txt")}}),
        json!({"id":"images", "operation":{"kind":"exportImages", "inputPath":source,
            "format":"png", "dpi":96, "outputDir":dir}}),
    ];
    for format in ["txt", "html", "rtf", "xml"] {
        jobs.push(text_job(
            format,
            source,
            &dir.join(format!("batch.{format}")),
            Some(format),
            None,
        ));
    }
    jobs
}

fn check_failed_job(result: &batch::BatchJobResult) {
    assert_eq!(result.status, batch::BatchJobStatus::Failed);
    assert!(
        result.message.contains(REFUSAL),
        "Unexpected failure for {}",
        result.id
    );
    assert!(result.output_paths.is_empty());
}

#[test]
fn native_quick_exports_check_the_saved_revision_after_a_local_deletion() {
    let dir = unique_temp_dir();
    fs::create_dir_all(&dir).unwrap();
    let app = build_fixture_app(&dir);
    let state = app.state::<AppState>();
    let source = dir.join("saved.pdf");
    write_fixture(&source, &[mixed_prose(), mixed_table()]);
    let id = file::open_file(state.clone(), path_string(&source), None)
        .unwrap()
        .doc_id;
    let mark = mark_local_table(&state, &id);
    let saved = file::save_file(state.clone(), id, path_string(&source)).unwrap();
    annotate::delete_annotation(state.clone(), saved.clone(), mark).unwrap();
    let prior = dir.join("existing.txt");
    fs::write(&prior, PRIOR).unwrap();
    expect_pending(export_text(&state, &saved, None, &prior, None));
    file::close_document(state.clone(), saved).unwrap();
    let id = file::open_file(state.clone(), path_string(&source), None)
        .unwrap()
        .doc_id;
    expect_pending(export_text(&state, &id, None, &prior, None));

    let mut revised = fs::read(&source).unwrap();
    revised.extend_from_slice(b"\n% revised fixture\n");
    fs::write(&source, &revised).unwrap();
    assert!(
        matches!(export_text(&state, &id, None, &prior, None), Err(AppError::FileSystem(message)) if message.contains("changed on disk"))
    );
    assert_eq!(fs::read(&prior).unwrap(), PRIOR);
    assert!(fs::read(&source).unwrap() == revised);
    file::close_document(state, id).unwrap();
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn native_quick_exports_check_redactions_on_password_unlocked_pdfs() {
    use lopdf::{EncryptionState, EncryptionVersion, Permissions};

    let dir = unique_temp_dir();
    fs::create_dir_all(&dir).unwrap();
    let app = build_fixture_app(&dir);
    let state = app.state::<AppState>();
    let output = dir.join("invoice.txt");
    for marked in [false, true] {
        let source = dir.join("locked.pdf");
        write_fixture(&source, &[mixed_prose(), mixed_table()]);
        if marked {
            mark_saved_table(&source);
        }
        let mut pdf = LopdfDocument::load(&source).unwrap();
        let tag = Object::string_literal("fixture");
        pdf.trailer.set("ID", vec![tag.clone(), tag]);
        let password = uuid::Uuid::new_v4().simple().to_string();
        let encryption = EncryptionState::try_from(EncryptionVersion::V2 {
            document: &pdf,
            owner_password: &uuid::Uuid::new_v4().simple().to_string(),
            user_password: &password,
            key_length: 128,
            permissions: Permissions::COPYABLE,
        })
        .unwrap();
        pdf.encrypt(&encryption).unwrap();
        pdf.save(&source).unwrap();
        let opened = file::open_file(state.clone(), path_string(&source), Some(password)).unwrap();
        assert!(opened.is_encrypted);
        let result = export_text(&state, &opened.doc_id, None, &output, None);
        if marked {
            expect_pending(result);
        } else {
            result.unwrap();
        }
        check_text_file(&output, "txt", false);
        file::close_document(state.clone(), opened.doc_id).unwrap();
    }
    fs::remove_dir_all(dir).unwrap();
}
