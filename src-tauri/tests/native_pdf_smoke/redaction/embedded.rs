use super::super::{
    annotate, batch, build_fixture_app, unique_temp_dir, AnnotationBounds, AnnotationInput,
    AnnotationType, AppError,
};
use super::*;
use serde_json::json;
use tauri::Manager;

const PRIOR: &[u8] = b"Earlier synthetic file";
const REFUSAL: &str = "embedded redaction";

fn mark_local(state: &State<'_, AppState>, id: &str, mark: &protect::RedactionMark) -> String {
    let area = &mark.bounds;
    annotate::create_annotation(
        state.clone(),
        id.into(),
        AnnotationInput {
            page_index: mark.page_index,
            annotation_type: AnnotationType::Redaction,
            color: None,
            bounds: AnnotationBounds {
                x: area.x,
                y: area.y,
                width: area.width,
                height: area.height,
            },
            content: None,
            status: None,
            stroke: None,
        },
    )
    .unwrap()
    .id
}

#[test]
fn apply_checks_all_saved_marks_before_removing_page_annotations() {
    let dir = unique_temp_dir();
    fs::create_dir_all(&dir).unwrap();
    let app = build_fixture_app(&dir);
    let state = app.state::<AppState>();
    let original = dir.join("geometry.pdf");
    let source = dir.join("marked.pdf");
    let output = dir.join("applied.pdf");
    write_geometry_pdf(&original);
    let opened = file::open_file(state.clone(), path_string(&original), None).unwrap();
    let mut marks = Vec::new();
    for (index, (x, y, width, height)) in ROTATED_RECTS.into_iter().enumerate() {
        let mark = protect::RedactionMark {
            page_index: index as u32,
            bounds: protect::RedactionBounds {
                x: x - 0.13,
                y: y - 0.17,
                width: width + 0.26,
                height: height + 0.34,
            },
        };
        mark_local(&state, &opened.doc_id, &mark);
        marks.push(mark);
    }
    let original_id = file::save_file(state.clone(), opened.doc_id, path_string(&source)).unwrap();
    file::close_document(state.clone(), original_id).unwrap();
    let id = file::open_file(state.clone(), path_string(&source), None)
        .unwrap()
        .doc_id;
    let saved = fs::read(&source).unwrap();
    fs::write(&output, PRIOR).unwrap();
    // The local overlay can change independently of the embedded mark in the saved PDF.
    let mut different = marks.clone();
    different[1].bounds.y = 25.0;
    for mark in &different {
        mark_local(&state, &id, mark);
    }
    let mut partial = marks.clone();
    partial[1].bounds.width -= 2.0;
    let mut omitted = marks.clone();
    omitted.remove(1);
    for supplied in [different.clone(), partial, omitted] {
        let result =
            protect::apply_redactions(state.clone(), id.clone(), supplied, path_string(&output));
        assert!(
            matches!(result, Err(AppError::InvalidInput(message)) if message.contains(REFUSAL))
        );
        assert_eq!(fs::read(&output).unwrap(), PRIOR);
        assert!(fs::read(&source).unwrap() == saved);
    }
    let plan = dir.join("plan.json");
    fs::write(
        &plan,
        serde_json::to_vec(&json!({"jobs": [{
            "id":"redact", "operation":{"kind":"redact","inputPath":source,
                "marks":different,"outputPath":output}
        }]}))
        .unwrap(),
    )
    .unwrap();
    let execution = std::process::Command::new(env!("CARGO_BIN_EXE_ninehundredpdf"))
        .args(["batch", "--plan"])
        .arg(&plan)
        .arg("--json")
        .output()
        .unwrap();
    assert_eq!(execution.status.code(), Some(1));
    let summary: batch::BatchRunResult = serde_json::from_slice(&execution.stdout).unwrap();
    assert_eq!(summary.jobs[0].status, batch::BatchJobStatus::Failed);
    assert!(summary.jobs[0].message.contains(REFUSAL));
    assert!(summary.jobs[0].output_paths.is_empty());
    assert_eq!(fs::read(&output).unwrap(), PRIOR);

    // Every saved mark now has matching coverage, including fractional coordinates
    // on all four rotations of an inherited crop.
    mark_local(&state, &id, &marks[1]);
    marks.push(different[1].clone());
    protect::apply_redactions(state.clone(), id.clone(), marks, path_string(&output)).unwrap();
    assert!(fs::read(&source).unwrap() == saved);
    let applied = file::open_file(state.clone(), path_string(&output), None).unwrap();
    for (index, (x, y, width, height)) in ROTATED_RECTS.into_iter().enumerate() {
        let image = render_rgb(state.clone(), &applied.doc_id, index as u32);
        assert_eq!(pixel_bounds(&image, red), None);
        let center = image.get_pixel(
            (x + width / 2.) as u32,
            image.height() - (y + height / 2.) as u32,
        );
        assert_eq!(center, &Rgb([0, 0, 0]));
    }
    file::close_document(state.clone(), applied.doc_id).unwrap();
    file::close_document(state, id).unwrap();
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn apply_checks_the_saved_mark_after_a_local_deletion() {
    let dir = unique_temp_dir();
    fs::create_dir_all(&dir).unwrap();
    let app = build_fixture_app(&dir);
    let state = app.state::<AppState>();
    let source = dir.join("owned.pdf");
    let output = dir.join("applied.pdf");
    write_geometry_pdf(&source);
    let opened = file::open_file(state.clone(), path_string(&source), None).unwrap();
    let old = mark_at(20., 25.);
    let annotation = mark_local(&state, &opened.doc_id, &old);
    let id = file::save_file(state.clone(), opened.doc_id, path_string(&source)).unwrap();
    let saved = fs::read(&source).unwrap();
    annotate::delete_annotation(state.clone(), id.clone(), annotation).unwrap();
    let other = mark_at(100., 52.);
    mark_local(&state, &id, &other);
    let result = protect::apply_redactions(
        state.clone(),
        id.clone(),
        vec![other.clone()],
        path_string(&output),
    );
    assert!(matches!(result, Err(AppError::InvalidInput(message)) if message.contains(REFUSAL)));
    assert!(!output.exists());
    assert!(fs::read(&source).unwrap() == saved);
    mark_local(&state, &id, &old);
    protect::apply_redactions(
        state.clone(),
        id.clone(),
        vec![old, other],
        path_string(&output),
    )
    .unwrap();
    assert!(fs::read(&source).unwrap() == saved);
    let copy = Document::load(&output).unwrap();
    assert!(!copy
        .get_dictionary(copy.get_pages()[&1])
        .unwrap()
        .has(b"Annots"));
    file::close_document(state, id).unwrap();
    fs::remove_dir_all(dir).unwrap();
}
