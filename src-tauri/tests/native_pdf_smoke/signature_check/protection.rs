use super::*;
use lopdf::{dictionary, Object};
use ninehundredpdf_lib::commands::signature_check::{
    CertificateStatus, SignatureCheckStatus, SignatureCoverage, SignatureIntegrity,
};

const TEST_NAME: &str =
    "signature_check::protection::native_signed_save_and_reorder_protect_originals";
const PAGE_TEXT: [&str; 2] = ["Signed first page", "Signed second page"];
const NOTE: &str = "Synthetic saved note";

#[test]
fn native_signed_save_and_reorder_protect_originals() {
    if let Some(mode) = std::env::var_os(PROBE_MODE) {
        let dir = PathBuf::from(std::env::var_os(PROBE_DIRECTORY).unwrap());
        let mode = mode.to_str().unwrap();
        match mode {
            "structural" => check_structural_protection(&dir),
            "preserve" => check_signed_copies(&dir),
            "verify" => verify_saved_signatures(&dir),
            _ => panic!("Invalid signed Save As test mode"),
        }
        fs::write(dir.join("signature-probe.ok"), mode).unwrap();
        return;
    }

    let dir = unique_temp_dir();
    fs::create_dir_all(&dir).unwrap();
    run_probe_test(&dir, TEST_NAME, "structural", None, false);
    if std::env::var("NINEHUNDREDPDF_REQUIRE_SIGNATURES").as_deref() == Ok("1") {
        generate_signed_fixtures(&dir, &["save"]);
        run_probe_test(&dir, TEST_NAME, "preserve", None, false);
        run_probe_test(&dir, TEST_NAME, "verify", None, true);
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        check_native_outputs(&dir, "--signed-copies-only");
    }
    fs::remove_dir_all(dir).unwrap();
}

fn check_structural_protection(dir: &Path) {
    let app = build_fixture_app(dir);
    let state = app.state::<AppState>();
    fs::create_dir_all(&state.app_data_dir).unwrap();
    let blank = dir.join("signature-empty-field.pdf");
    write_signature_field(&blank, None);
    let document = open_info(&state, &blank);
    assert!(!document.has_digital_signatures);
    let id = document.doc_id;
    assert_eq!(
        inspection_status(&state, &id),
        SignatureCheckStatus::Unsigned
    );
    add_note(&state, &id);
    let saved = file::save_file(state.clone(), id, path_string(&blank)).unwrap();
    assert_embedded_note(&blank);
    let updated = edit::reorder_pages(state.clone(), saved, vec![1, 0], path_string(&blank))
        .unwrap()
        .expect("An empty signature field should allow in-place reorder");
    assert!(!updated.has_digital_signatures);
    file::close_document(state.clone(), updated.doc_id).unwrap();
    assert_page_order(&state, &blank, [PAGE_TEXT[1], PAGE_TEXT[0]]);

    for (name, value) in [
        (
            "signature-unsupported-subfilter.pdf",
            dictionary! {
                "Type" => "Sig", "Filter" => "Adobe.PPKLite", "SubFilter" => "ETSI.RFC3161",
                "ByteRange" => vec![0.into(), 111111111.into(), 222222222.into(), 333333333.into()],
                "Contents" => Object::String(vec![0x30, 0x00], lopdf::StringFormat::Hexadecimal),
            },
        ),
        (
            "signature-malformed-range.pdf",
            dictionary! {
                "Type" => "Sig", "Filter" => "Adobe.PPKLite", "SubFilter" => "adbe.pkcs7.detached",
                "ByteRange" => vec![0.into(), 23.into(), 42.into()],
                "Contents" => Object::String(vec![0x30, 0x00], lopdf::StringFormat::Hexadecimal),
            },
        ),
    ] {
        let path = dir.join(name);
        write_signature_field(&path, Some(value));
        if name == "signature-unsupported-subfilter.pdf" {
            fill_unsupported_byte_range(&path);
        }
        let bytes = fs::read(&path).unwrap();
        let document = open_info(&state, &path);
        assert!(document.has_digital_signatures);
        let id = document.doc_id;
        assert_eq!(
            inspection_status(&state, &id),
            SignatureCheckStatus::Unsupported
        );
        assert_signature_refusal(save(&state, &id, &path, true));
        assert_signature_refusal(reorder(&state, &id, &path, true));
        let exact_copy = dir.join(format!("copy-{name}"));
        file::save_file(state.clone(), id.clone(), path_string(&exact_copy)).unwrap();
        assert_file_bytes(&exact_copy, &bytes);
        assert_file_bytes(&path, &bytes);
        file::close_document(state.clone(), id).unwrap();
    }
}

fn check_signed_copies(dir: &Path) {
    let app = build_fixture_app(dir);
    let state = app.state::<AppState>();
    fs::create_dir_all(&state.app_data_dir).unwrap();
    let source = dir.join("signature-save-source.pdf");
    let bytes = fs::read(&source).unwrap();
    let document = open_info(&state, &source);
    assert!(document.has_digital_signatures);
    assert_eq!(json!(document)["hasDigitalSignatures"], true);
    let id = document.doc_id;
    assert_eq!(
        inspection_status(&state, &id),
        SignatureCheckStatus::Unavailable
    );
    assert_signature_refusal(file::save_file(
        state.clone(),
        id.clone(),
        path_string(&source),
    ));

    let clean = dir.join("signature-save-clean.pdf");
    let saved = file::save_file(state.clone(), id.clone(), path_string(&clean)).unwrap();
    assert_eq!(saved, id);
    assert_file_bytes(&clean, &bytes);

    let note = add_note(&state, &id);
    let annotated = dir.join("signature-save-annotated.pdf");
    assert_signature_refusal(file::save_file(
        state.clone(),
        id.clone(),
        path_string(&annotated),
    ));
    assert!(!annotated.exists());
    assert_signature_refusal(save(&state, &id, &source, true));
    assert_signature_refusal(reorder(&state, &id, &source, true));
    check_alias_refusals(&state, dir, &source, &id, &bytes);

    save(&state, &id, &annotated, true).unwrap();
    assert_embedded_note(&annotated);
    assert!(fs::read(&annotated).unwrap() != bytes);
    assert_page_order(&state, &annotated, PAGE_TEXT);
    annotate::delete_annotation(state.clone(), id.clone(), note).unwrap();

    let reordered = dir.join("signature-save-reordered.pdf");
    assert_signature_refusal(edit::reorder_pages(
        state.clone(),
        id.clone(),
        vec![1, 0],
        path_string(&reordered),
    ));
    assert!(!reordered.exists());
    assert!(reorder(&state, &id, &reordered, true).unwrap().is_none());
    assert_page_order(&state, &reordered, [PAGE_TEXT[1], PAGE_TEXT[0]]);

    let occupied = dir.join("signature-save-occupied.pdf");
    fs::copy(&source, &occupied).unwrap();
    assert_signature_refusal(save(&state, &id, &occupied, true));
    assert_signature_refusal(reorder(&state, &id, &occupied, true));
    let plain = dir.join("signature-save-plain.pdf");
    write_text_pdf(&plain, &["Unsigned first", "Unsigned second"]);
    let plain_id = open_info(&state, &plain).doc_id;
    assert_signature_refusal(save(&state, &plain_id, &occupied, true));
    assert_signature_refusal(reorder(&state, &plain_id, &occupied, true));
    file::close_document(state.clone(), plain_id).unwrap();
    assert_file_bytes(&occupied, &bytes);
    assert_file_bytes(&source, &bytes);
    file::close_document(state.clone(), id).unwrap();
    check_stale_aliases(&state, dir, &source, &bytes);
    check_removed_signature(&state, dir);
}

fn check_removed_signature(state: &tauri::State<'_, AppState>, dir: &Path) {
    let source = dir.join("signature-save-earlier-removed.pdf");
    let document = open_info(state, &source);
    assert!(document.has_digital_signatures);
    let id = document.doc_id;
    let output = dir.join("signature-save-earlier-removed-clean.pdf");
    let source_bytes = fs::read(&source).unwrap();
    let revision = fs::read(dir.join("signature-save-source.pdf")).unwrap();
    assert!(source_bytes.starts_with(&revision) && source_bytes.len() > revision.len());
    assert!(!LopdfDocument::load(&source)
        .unwrap()
        .catalog()
        .unwrap()
        .has(b"AcroForm"));
    assert_signature_refusal(save(state, &id, &source, true));
    assert_signature_refusal(reorder(state, &id, &source, true));
    let reordered = dir.join("signature-save-earlier-removed-reordered.pdf");
    assert_signature_refusal(reorder(state, &id, &reordered, false));
    assert!(!reordered.exists());
    assert!(reorder(state, &id, &reordered, true).unwrap().is_none());
    assert_page_order(state, &reordered, [PAGE_TEXT[1], PAGE_TEXT[0]]);
    file::save_file(state.clone(), id.clone(), path_string(&output)).unwrap();
    assert_file_bytes(&output, &source_bytes);
    assert_file_bytes(&source, &source_bytes);
    file::close_document(state.clone(), id).unwrap();
}

fn check_alias_refusals(
    state: &tauri::State<'_, AppState>,
    dir: &Path,
    source: &Path,
    id: &str,
    bytes: &[u8],
) {
    let hard = dir.join("signature-save-hardlink.pdf");
    fs::hard_link(source, &hard).unwrap();
    assert!(save(state, id, &hard, true).is_err());
    assert!(reorder(state, id, &hard, true).is_err());
    assert_file_bytes(&hard, bytes);
    #[cfg(unix)]
    {
        let symbolic = dir.join("signature-save-symlink.pdf");
        std::os::unix::fs::symlink(source, &symbolic).unwrap();
        assert!(save(state, id, &symbolic, true).is_err());
        assert!(reorder(state, id, &symbolic, true).is_err());
        assert!(fs::symlink_metadata(&symbolic).unwrap().is_symlink());
        assert_file_bytes(&symbolic, bytes);
    }
    assert_file_bytes(source, bytes);
}

fn check_stale_aliases(
    state: &tauri::State<'_, AppState>,
    dir: &Path,
    source: &Path,
    bytes: &[u8],
) {
    let stale = dir.join("signature-save-stale.pdf");
    let stale_hard = dir.join("signature-save-stale-hard.pdf");
    let changed = dir.join("signature-save-external.pdf");
    let missing = dir.join("signature-save-refused.pdf");
    fs::copy(source, &stale).unwrap();
    fs::hard_link(&stale, &stale_hard).unwrap();
    let doc = open_info(state, &stale);
    assert!(doc.has_digital_signatures);
    let id = doc.doc_id;
    write_text_pdf(&changed, &["External replacement", "External second"]);
    let external = fs::read(&changed).unwrap();
    fs::rename(changed, &stale).unwrap();
    assert!(save(state, &id, &missing, true).is_err());
    assert!(reorder(state, &id, &missing, true).is_err());
    assert!(!missing.exists());
    for path in [&stale, &stale_hard] {
        assert!(save(state, &id, path, true).is_err());
        assert!(reorder(state, &id, path, true).is_err());
    }
    #[cfg(unix)]
    {
        let stale_link = dir.join("signature-save-stale-symbolic.pdf");
        std::os::unix::fs::symlink(&stale, &stale_link).unwrap();
        assert!(save(state, &id, &stale_link, true).is_err());
        assert!(reorder(state, &id, &stale_link, true).is_err());
        assert!(fs::symlink_metadata(&stale_link).unwrap().is_symlink());
        assert_file_bytes(&stale_link, &external);
    }
    assert_file_bytes(&stale, &external);
    assert_file_bytes(&stale_hard, bytes);
    file::close_document(state.clone(), id).unwrap();
}

fn verify_saved_signatures(dir: &Path) {
    let app = build_fixture_app(dir);
    let state = app.state::<AppState>();
    fs::create_dir_all(&state.app_data_dir).unwrap();
    for name in ["source", "clean", "annotated", "reordered"] {
        let path = dir.join(format!("signature-save-{name}.pdf"));
        let doc = open_info(&state, &path);
        let result = inspect_pdf_signatures(state.clone(), doc.doc_id.clone()).unwrap();
        if matches!(name, "source" | "clean") {
            assert!(doc.has_digital_signatures);
            assert_eq!(result.status, SignatureCheckStatus::Checked);
            assert_eq!(result.signatures.len(), 1);
            let signature = result.signatures[0];
            assert_eq!(signature.integrity, SignatureIntegrity::Valid);
            assert_eq!(signature.coverage, SignatureCoverage::EntireFile);
            assert_eq!(signature.certificate, CertificateStatus::Current);
        } else {
            assert!(result
                .signatures
                .iter()
                .all(|finding| finding.integrity != SignatureIntegrity::Valid));
        }
        file::close_document(state.clone(), doc.doc_id).unwrap();
    }
}

fn write_signature_field(path: &Path, value: Option<lopdf::Dictionary>) {
    write_text_pdf(path, &PAGE_TEXT);
    let mut pdf = LopdfDocument::load(path).unwrap();
    pdf.reference_table.cross_reference_type = lopdf::xref::XrefType::CrossReferenceTable;
    let page = pdf.get_pages()[&1];
    let mut widget = dictionary! {
        "Type" => "Annot", "Subtype" => "Widget", "FT" => "Sig", "P" => page,
        "Rect" => vec![0.into(), 0.into(), 0.into(), 0.into()],
        "T" => Object::string_literal("Synthetic signature field"),
    };
    if let Some(value) = value {
        widget.set("V", pdf.add_object(value));
    }
    let field = pdf.add_object(widget);
    let acroform = pdf.add_object(dictionary! { "Fields" => vec![Object::Reference(field)] });
    pdf.catalog_mut().unwrap().set("AcroForm", acroform);
    pdf.get_dictionary_mut(page)
        .unwrap()
        .set("Annots", vec![Object::Reference(field)]);
    pdf.save(path).unwrap();
}

fn fill_unsupported_byte_range(path: &Path) {
    let mut bytes = fs::read(path).unwrap();
    let hex = b"<3000>";
    let start = bytes
        .windows(hex.len())
        .position(|value| value == hex)
        .unwrap();
    let end = start + hex.len();
    for (placeholder, number) in [
        (b"111111111", start),
        (b"222222222", end),
        (b"333333333", bytes.len() - end),
    ] {
        let found = bytes
            .windows(placeholder.len())
            .position(|value| value == placeholder)
            .unwrap();
        bytes[found..found + placeholder.len()].copy_from_slice(format!("{number:09}").as_bytes());
    }
    // Exclude exactly the hexadecimal token while keeping an unsupported timestamp profile.
    fs::write(path, bytes).unwrap();
}

fn add_note(state: &tauri::State<'_, AppState>, id: &str) -> String {
    annotate::create_annotation(
        state.clone(),
        id.to_owned(),
        AnnotationInput {
            page_index: 0,
            annotation_type: AnnotationType::TextNote,
            color: Some("#FFFF00".into()),
            bounds: AnnotationBounds {
                x: 45.,
                y: 115.,
                width: 24.,
                height: 24.,
            },
            content: Some(NOTE.into()),
            status: None,
            stroke: None,
        },
    )
    .unwrap()
    .id
}

fn assert_embedded_note(path: &Path) {
    let pdf = LopdfDocument::load(path).unwrap();
    let notes: Vec<_> = pdf
        .get_page_annotations(pdf.get_pages()[&1])
        .unwrap()
        .into_iter()
        .filter(|dict| {
            dict.get(b"Subtype")
                .and_then(Object::as_name)
                .is_ok_and(|name| name == b"Text")
        })
        .map(|dict| lopdf::decode_text_string(dict.get(b"Contents").unwrap()).unwrap())
        .collect();
    assert_eq!(notes, [NOTE]);
}

fn assert_page_order(state: &tauri::State<'_, AppState>, path: &Path, expected: [&str; 2]) {
    let doc = open_info(state, path);
    for (page, label) in expected.into_iter().enumerate() {
        let text =
            search::extract_page_text(state.clone(), doc.doc_id.clone(), page as u32).unwrap();
        assert_eq!(text.trim(), label);
    }
    file::close_document(state.clone(), doc.doc_id).unwrap();
}

fn assert_file_bytes(path: &Path, expected: &[u8]) {
    assert!(
        fs::read(path).is_ok_and(|bytes| bytes == expected),
        "Expected unchanged synthetic PDF bytes for {:?}",
        path.file_name().unwrap()
    );
}

fn inspection_status(state: &tauri::State<'_, AppState>, id: &str) -> SignatureCheckStatus {
    inspect_pdf_signatures(state.clone(), id.to_owned())
        .unwrap()
        .status
}

fn open_info(state: &tauri::State<'_, AppState>, path: &Path) -> file::DocumentInfo {
    let result = file::open_file(state.clone(), path_string(path), None)
        .unwrap_or_else(|_| panic!("Could not open the synthetic two-page signature fixture"));
    assert_eq!(result.page_count, 2);
    result
}

fn save(
    state: &tauri::State<'_, AppState>,
    id: &str,
    path: &Path,
    acknowledge: bool,
) -> AppResult<String> {
    file::save_file_with_options(state.clone(), id.to_owned(), path_string(path), acknowledge)
}

fn reorder(
    state: &tauri::State<'_, AppState>,
    id: &str,
    path: &Path,
    acknowledge: bool,
) -> AppResult<Option<file::DocumentInfo>> {
    edit::reorder_pages_with_options(
        state.clone(),
        id.to_owned(),
        vec![1, 0],
        path_string(path),
        acknowledge,
    )
}

fn assert_signature_refusal<T: std::fmt::Debug>(result: AppResult<T>) {
    let err = result.unwrap_err();
    assert!(matches!(err, AppError::InvalidInput(_)));
    let message = err.to_string().to_ascii_lowercase();
    assert!(
        message.contains("signature") || message.contains("signed pdf"),
        "Expected a warning about signature protection"
    );
}
