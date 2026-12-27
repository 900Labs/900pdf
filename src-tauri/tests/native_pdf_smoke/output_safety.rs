use super::*;

pub(super) fn run(state: tauri::State<'_, AppState>, temp_dir: &Path) {
    let source = temp_dir.join("guard-source.pdf");
    let other = temp_dir.join("guard-other.pdf");
    let alias = temp_dir.join("guard-alias.pdf");
    write_text_pdf(&source, &["Original source"]);
    write_text_pdf(&other, &["Other open document"]);
    fs::hard_link(&source, &alias).unwrap();
    let source_bytes = fs::read(&source).unwrap();
    let other_bytes = fs::read(&other).unwrap();
    let source_tab = file::open_file(state.clone(), path_string(&source), None).unwrap();
    let other_tab = file::open_file(state.clone(), path_string(&other), None).unwrap();
    for path in [&source, &alias, &other] {
        assert!(
            export::export_text(state.clone(), source_tab.doc_id.clone(), path_string(path))
                .is_err()
        );
    }
    assert!(export::export_page_as_image(
        state.clone(),
        source_tab.doc_id.clone(),
        0,
        "png".into(),
        96.,
        path_string(&source)
    )
    .is_err());
    assert_eq!(fs::read(&source).unwrap(), source_bytes);
    assert_eq!(fs::read(&other).unwrap(), other_bytes);

    let single = batch::run_batch_job(
        state.clone(),
        batch::BatchJob {
            id: "text-over-input".into(),
            label: None,
            operation: batch::BatchOperation::ExportText {
                input_path: path_string(&source),
                format: None,
                output_path: path_string(&alias),
                include_hidden_text: None,
            },
        },
    )
    .unwrap();
    assert_eq!(single.status, batch::BatchJobStatus::Failed);
    let merge = batch::run_batch_job(
        state.clone(),
        batch::BatchJob {
            id: "merge-over-open".into(),
            label: None,
            operation: batch::BatchOperation::Merge {
                paths: vec![path_string(&source), path_string(&source)],
                output_path: path_string(&other),
            },
        },
    )
    .unwrap();
    assert_eq!(merge.status, batch::BatchJobStatus::Failed);
    assert_eq!(fs::read(&source).unwrap(), source_bytes);
    assert_eq!(fs::read(&other).unwrap(), other_bytes);

    let output = temp_dir.join("guard-output.txt");
    export::export_text(
        state.clone(),
        source_tab.doc_id.clone(),
        path_string(&output),
    )
    .unwrap();
    assert!(fs::read_to_string(&output)
        .unwrap()
        .contains("Original source"));

    let image_dir = temp_dir.join("guard-images");
    fs::create_dir(&image_dir).unwrap();
    let existing = image_dir.join("keep_page_001.png");
    fs::write(&existing, b"preexisting").unwrap();
    assert!(export::export_pages_as_image_batch(
        state.clone(),
        source_tab.doc_id.clone(),
        None,
        "png".into(),
        96.,
        path_string(&image_dir),
        Some("keep".into())
    )
    .is_err());
    assert_eq!(fs::read(&existing).unwrap(), b"preexisting");

    file::close_document(state.clone(), other_tab.doc_id).unwrap();
    let protected_output = temp_dir.join("guard-protected.txt");
    let plan = batch::BatchPlan {
        name: None,
        jobs: vec![
            batch::BatchJob {
                id: "overwrite-later-input".into(),
                label: None,
                operation: batch::BatchOperation::ExportText {
                    input_path: path_string(&source),
                    format: None,
                    output_path: path_string(&other),
                    include_hidden_text: None,
                },
            },
            batch::BatchJob {
                id: "read-later".into(),
                label: None,
                operation: batch::BatchOperation::ExportText {
                    input_path: path_string(&other),
                    format: None,
                    output_path: path_string(&protected_output),
                    include_hidden_text: None,
                },
            },
        ],
    };
    let result = batch::run_batch_plan(state.clone(), plan, None).unwrap();
    assert_eq!((result.failed, result.skipped), (1, 1));
    assert_eq!(fs::read(&other).unwrap(), other_bytes);

    let generated = temp_dir.join("guard-generated.pdf");
    let text = temp_dir.join("guard-generated.txt");
    let plan = batch::BatchPlan {
        name: None,
        jobs: vec![
            batch::BatchJob {
                id: "create".into(),
                label: None,
                operation: batch::BatchOperation::Merge {
                    paths: vec![path_string(&source), path_string(&source)],
                    output_path: path_string(&generated),
                },
            },
            batch::BatchJob {
                id: "consume".into(),
                label: None,
                operation: batch::BatchOperation::ExportText {
                    input_path: path_string(&generated),
                    format: None,
                    output_path: path_string(&text),
                    include_hidden_text: None,
                },
            },
        ],
    };
    let result = batch::run_batch_plan(state.clone(), plan, None).unwrap();
    assert_eq!((result.succeeded, result.failed), (2, 0));
    assert!(fs::read_to_string(text)
        .unwrap()
        .contains("Original source"));

    let duplicate = temp_dir.join("guard-duplicate.txt");
    let plan = batch::BatchPlan {
        name: None,
        jobs: vec![
            export_text_job("first", &source, &duplicate),
            export_text_job("duplicate", &other, &duplicate),
        ],
    };
    let result = batch::run_batch_plan(state.clone(), plan, None).unwrap();
    assert_eq!((result.succeeded, result.failed), (1, 1));
    assert!(result.jobs[1].message.contains("already produced"));
    assert!(fs::read_to_string(&duplicate)
        .unwrap()
        .contains("Original source"));

    let protected_alias = temp_dir.join("guard-duplicate-alias.txt");
    fs::hard_link(&duplicate, &protected_alias).unwrap();
    let first_bytes = fs::read(&duplicate).unwrap();
    let app = tauri::test::mock_builder()
        .manage(AppState {
            engine: state.engine.clone(),
            open_documents: Arc::clone(&state.open_documents),
            db: Arc::clone(&state.db),
            app_data_dir: state.app_data_dir.clone(),
        })
        .invoke_handler(tauri::generate_handler![batch::ipc::run_batch_job])
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .unwrap();
    let webview = tauri::WebviewWindowBuilder::new(&app, "batch-test", Default::default())
        .build()
        .unwrap();
    let invoke_job = |args| {
        tauri::test::get_ipc_response(
            &webview,
            tauri::webview::InvokeRequest {
                cmd: "run_batch_job".into(),
                callback: tauri::ipc::CallbackFn(0),
                error: tauri::ipc::CallbackFn(1),
                url: if cfg!(windows) {
                    "http://tauri.localhost"
                } else {
                    "tauri://localhost"
                }
                .parse()
                .unwrap(),
                body: tauri::ipc::InvokeBody::Json(args),
                headers: Default::default(),
                invoke_key: tauri::test::INVOKE_KEY.into(),
            },
        )
        .unwrap()
        .deserialize::<batch::BatchJobResult>()
        .unwrap()
    };
    let rejected = invoke_job(serde_json::json!({
        "job": export_text_job("overwrite-prior-output", &source, &protected_alias),
        "protectedPaths": [duplicate],
    }));
    assert_eq!(rejected.status, batch::BatchJobStatus::Failed);
    assert!(rejected.message.contains("existing queue input or output"));
    assert_eq!(fs::read(&protected_alias).unwrap(), first_bytes);
    let rejected = invoke_job(serde_json::json!({
        "job": export_text_job("overwrite-later-input", &source, &other),
        "protectedPaths": [other],
    }));
    assert_eq!(rejected.status, batch::BatchJobStatus::Failed);
    assert!(rejected.message.contains("existing queue input or output"));
    assert_eq!(fs::read(&other).unwrap(), other_bytes);
    let legacy = invoke_job(serde_json::json!({
        "job": export_text_job("no-protection-argument", &source, &temp_dir.join("guard-legacy.txt")),
    }));
    assert_eq!(legacy.status, batch::BatchJobStatus::Succeeded);

    let split_dir = temp_dir.join("guard-split");
    fs::create_dir(&split_dir).unwrap();
    let split_part = split_dir.join("guard-source_part_1.pdf");
    let plan = batch::BatchPlan {
        name: None,
        jobs: vec![
            batch::BatchJob {
                id: "split".into(),
                label: None,
                operation: batch::BatchOperation::Split {
                    path: path_string(&source),
                    ranges: vec![edit::PageRange { start: 0, end: 0 }],
                    output_dir: path_string(&split_dir),
                },
            },
            export_text_job("overwrite-part", &other, &split_part),
        ],
    };
    let result = batch::run_batch_plan(state.clone(), plan, None).unwrap();
    assert_eq!((result.succeeded, result.failed), (1, 1));
    assert!(result.jobs[1].message.contains("already produced"));
    assert!(lopdf::Document::load(&split_part).is_ok());

    let plan_file = temp_dir.join("guard-plan.json");
    let plan_alias = temp_dir.join("guard-plan-alias.txt");
    let plan = batch::BatchPlan {
        name: None,
        jobs: vec![
            export_text_job("overwrite-plan-alias", &source, &plan_alias),
            export_text_job("overwrite-plan", &source, &plan_file),
        ],
    };
    let plan_json = serde_json::to_vec(&plan).unwrap();
    fs::write(&plan_file, &plan_json).unwrap();
    fs::hard_link(&plan_file, &plan_alias).unwrap();
    assert_eq!(
        batch::try_run_cli([
            "ninehundredpdf".into(),
            "batch".into(),
            "--plan".into(),
            path_string(&plan_file),
            "--continue-on-error".into(),
        ]),
        Some(1)
    );
    assert_eq!(fs::read(&plan_file).unwrap(), plan_json);
    assert_eq!(fs::read(&plan_alias).unwrap(), plan_json);
    file::close_document(state, source_tab.doc_id).unwrap();
}

fn export_text_job(id: &str, input: &Path, output: &Path) -> batch::BatchJob {
    batch::BatchJob {
        id: id.into(),
        label: None,
        operation: batch::BatchOperation::ExportText {
            input_path: path_string(input),
            format: None,
            output_path: path_string(output),
            include_hidden_text: None,
        },
    }
}
