use std::path::Path;
use std::sync::{Arc, Barrier};

use ninehundredpdf_lib::pdf_engine::{text, DocumentHandle, PdfEngine};

use super::{file, path_string, render, write_text_pdf, AppError, AppState};

pub(super) fn exercise_concurrent_close(
    state: tauri::State<'_, AppState>,
    directory: &Path,
) -> Arc<DocumentHandle> {
    let search_source = directory.join("pdfium-worker-search.pdf");
    let render_source = directory.join("pdfium-worker-render.pdf");
    write_text_pdf(&search_source, &["search worker fixture"; 4]);
    write_text_pdf(&render_source, &["render worker fixture"; 4]);

    let invalid_password = file::open_file(
        state.clone(),
        path_string(&search_source),
        Some("invalid\0password".into()),
    );
    assert!(matches!(invalid_password, Err(AppError::InvalidInput(_))));

    let search_tab = file::open_file(state.clone(), path_string(&search_source), None).unwrap();
    let render_tab = file::open_file(state.clone(), path_string(&render_source), None).unwrap();
    let search_id = uuid::Uuid::parse_str(&search_tab.doc_id).unwrap();
    let pending = Arc::clone(&state.open_documents.lock().unwrap()[&search_id]);

    let start = Barrier::new(3);
    std::thread::scope(|scope| {
        let search = scope.spawn(|| {
            start.wait();
            text::search_text(&pending, "search worker", false).unwrap()
        });
        let render_state = state.clone();
        let render_id = render_tab.doc_id.clone();
        let render_start = &start;
        let render = scope.spawn(move || {
            render_start.wait();
            for page in 0..4 {
                let result =
                    render::render_page(render_state.clone(), render_id.clone(), page, 72.0)
                        .unwrap();
                assert!(result.data.starts_with("iVBORw0KGgo"));
            }
        });

        start.wait();
        file::close_document(state.clone(), search_tab.doc_id.clone()).unwrap();
        assert!(render::get_page_dimensions(state.clone(), search_tab.doc_id, 0).is_err());
        assert_eq!(search.join().unwrap().len(), 4);
        render.join().unwrap();
    });

    // Keep an already-issued handle after the app drops its worker client and other tabs.
    pending
}

pub(super) fn verify_after_app_shutdown(pending: Arc<DocumentHandle>) {
    assert_eq!(
        text::extract_text(&pending, 0).unwrap().trim(),
        "search worker fixture"
    );

    // A client created while a document is still alive must reuse its worker.
    let reused = PdfEngine::new().unwrap();
    assert_eq!(reused.get_page_count(&pending).unwrap(), 4);
    drop(pending);
    drop(reused);

    // The last owner closes the worker and releases the PDFium library lock.
    drop(PdfEngine::new().unwrap());
}
