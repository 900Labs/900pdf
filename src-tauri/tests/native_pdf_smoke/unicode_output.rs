use super::{path_string, write_blank_pdf};
use lopdf::Document;
use ninehundredpdf_lib::commands::{export, file, forms, protect};
use ninehundredpdf_lib::utils::error::AppError;
use ninehundredpdf_lib::AppState;
use std::fs;
use std::path::Path;

pub(super) fn run(state: tauri::State<'_, AppState>, temp_dir: &Path) {
    metadata_round_trip(state.clone(), temp_dir);
    text_conversion_round_trip(state, temp_dir);
}

fn metadata_round_trip(state: tauri::State<'_, AppState>, temp_dir: &Path) {
    let source = temp_dir.join("unicode-metadata-source.pdf");
    let output = temp_dir.join("unicode-metadata-copy.pdf");
    let title = "Åsa 東京 📄";
    let author = "محمد";
    let subject = "Malmö – 日本";
    let creator = "Équipe";
    let producer = "生成部";
    write_blank_pdf(&source, 1);
    let original = fs::read(&source).unwrap();
    let opened = file::open_file(state.clone(), path_string(&source), None).unwrap();

    protect::update_document_metadata(
        state.clone(),
        opened.doc_id.clone(),
        protect::MetadataUpdates {
            title: Some(title.into()),
            author: Some(author.into()),
            subject: Some(subject.into()),
            creator: Some(creator.into()),
            producer: Some(producer.into()),
            creation_date: Some("D:20261212010101Z".into()),
            modification_date: Some("D:20261212020202Z".into()),
        },
        path_string(&output),
    )
    .unwrap();
    assert_eq!(fs::read(&source).unwrap(), original);
    file::close_document(state.clone(), opened.doc_id).unwrap();

    let reopened = file::open_file(state.clone(), path_string(&output), None).unwrap();
    let metadata =
        protect::inspect_document_metadata(state.clone(), reopened.doc_id.clone()).unwrap();
    assert_eq!(metadata.title.as_deref(), Some(title));
    assert_eq!(metadata.author.as_deref(), Some(author));
    assert_eq!(metadata.subject.as_deref(), Some(subject));
    assert_eq!(metadata.creator.as_deref(), Some(creator));
    assert_eq!(metadata.producer.as_deref(), Some(producer));
    assert_eq!(
        metadata.creation_date.as_deref(),
        Some("2026-12-12T01:01:01Z")
    );
    let response = serde_json::to_value(metadata).unwrap();
    assert_eq!(response["title"], title);
    assert_eq!(response["author"], author);
    assert_eq!(response["creationDate"], "2026-12-12T01:01:01Z");
    assert_eq!(response["modificationDate"], "2026-12-12T02:02:02Z");
    assert_eq!(response["pageCount"], 1);
    assert!(response["fileSizeBytes"].as_u64().unwrap() > 0);
    assert_eq!(response["isEncrypted"], false);
    assert_eq!(response["hasForms"], false);
    assert!(response["pdfVersion"].is_string());
    file::close_document(state.clone(), reopened.doc_id).unwrap();

    // The usual UI order parses the form descriptors before the user inspects metadata.
    let reopened = file::open_file(state.clone(), path_string(&output), None).unwrap();
    forms::get_form_fields(state.clone(), reopened.doc_id.clone()).unwrap();
    let metadata =
        protect::inspect_document_metadata(state.clone(), reopened.doc_id.clone()).unwrap();
    assert_eq!(
        metadata.modification_date.as_deref(),
        Some("2026-12-12T02:02:02Z")
    );
    file::close_document(state.clone(), reopened.doc_id).unwrap();

    // Never mix the date of an external replacement into the open revision.
    let replaced = temp_dir.join("metadata-replaced.pdf");
    let replacement = temp_dir.join("metadata-replacement.pdf");
    fs::copy(&source, &replaced).unwrap();
    let opened = file::open_file(state.clone(), path_string(&replaced), None).unwrap();
    fs::copy(&output, &replacement).unwrap();
    fs::rename(replacement, replaced).unwrap();
    let metadata =
        protect::inspect_document_metadata(state.clone(), opened.doc_id.clone()).unwrap();
    assert!(metadata.modification_date.is_none());
    file::close_document(state, opened.doc_id).unwrap();

    // pdfium-render 0.8.37 queries "ModificationDate" rather than the
    // standard "ModDate". Independently inspect the date stored on disk.
    let document = Document::load(output).unwrap();
    let info = document
        .get_dict_in_dict(&document.trailer, b"Info")
        .unwrap();
    let modified = lopdf::decode_text_string(info.get(b"ModDate").unwrap()).unwrap();
    assert_eq!(modified, "D:20261212020202Z");
}

fn text_conversion_round_trip(state: tauri::State<'_, AppState>, temp_dir: &Path) {
    const LATIN: &str = "Åsa, café, naïve, Malmö — € •";
    for (extension, format, input) in [
        ("txt", "txt", format!("\u{FEFF}{LATIN}")),
        ("md", "markdown", format!("# {LATIN}")),
        (
            "html",
            "html",
            "<h1>&#197;sa, caf&#xE9;, naïve, Malmö — € •</h1>".into(),
        ),
    ] {
        let source = temp_dir.join(format!("unicode-text-source.{extension}"));
        let output = temp_dir.join(format!("unicode-text-{extension}.pdf"));
        let readback = temp_dir.join(format!("unicode-readback-{extension}.txt"));
        let missing = temp_dir.join(format!("unicode-rejected-{extension}.pdf"));
        let convert = |destination: &Path| {
            export::convert_text_file_to_pdf(
                state.clone(),
                path_string(&source),
                format.to_string(),
                path_string(destination),
            )
        };

        fs::write(&source, input).unwrap();
        let result = convert(&output).unwrap();
        assert_eq!(result.page_count, 1);
        assert_eq!(result.warnings.is_empty(), format == "txt");
        let opened = file::open_file(state.clone(), path_string(&output), None).unwrap();
        export::export_text(state.clone(), opened.doc_id.clone(), path_string(&readback)).unwrap();
        let extracted = fs::read_to_string(readback).unwrap();
        assert_eq!(extracted.trim(), LATIN);
        file::close_document(state.clone(), opened.doc_id).unwrap();

        let before = fs::read(&output).unwrap();
        for (text, code) in [("محمد", "U+0645"), ("東京", "U+6771")] {
            let input = match format {
                "html" => format!("<p>Some text {text}</p>"),
                "markdown" => format!("# Some text {text}"),
                _ => format!("Some text {text}"),
            };
            fs::write(&source, &input).unwrap();
            for destination in [&missing, &output] {
                let error = convert(destination).unwrap_err();
                assert!(matches!(error, AppError::InvalidInput(message)
                    if message.contains(code) && message.contains("supports your text")));
            }
            assert!(!missing.exists());
            assert_eq!(fs::read(&output).unwrap(), before);
            assert_eq!(fs::read_to_string(&source).unwrap(), input);
        }

        fs::write(&source, b"caf\xe9").unwrap();
        let error = convert(&output).unwrap_err();
        assert!(matches!(error, AppError::InvalidInput(message) if message.contains("UTF-8")));
        assert_eq!(fs::read(&output).unwrap(), before);
    }
}
