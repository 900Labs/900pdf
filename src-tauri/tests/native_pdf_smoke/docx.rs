use super::*;
use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Dictionary, Object, Stream};
use std::io::Read;

const HIDDEN: &[u8] = b"Hidden crop marker.";

pub(super) fn run(state: tauri::State<'_, AppState>, dir: &Path, image_only: &Path) {
    let source = dir.join("docx-source.pdf");
    let output = dir.join("docx-editable.docx");
    let refused = dir.join("docx-refused.docx");
    write_fixture(
        &source,
        &[
            &[
                (24, 710, b"Export sample"),
                (12, 672, b"R\xe9sum\xe9 \xc5ngstr\xf6m & <tag>."),
                (12, 638, b"First page paragraph."),
                (12, 770, HIDDEN),
            ],
            &[],
            &[(24, 710, b"Final page"), (12, 672, b"Second text page.")],
        ],
    );
    let original = fs::read(&source).unwrap();
    let pdf = LopdfDocument::load(&source).unwrap();
    assert!(pdf
        .extract_text(&[1])
        .unwrap()
        .contains(std::str::from_utf8(HIDDEN).unwrap()));

    let open = |path: &Path| file::open_file(state.clone(), path_string(path), None).unwrap();
    let export = |id: &str, path: &Path| {
        export::export_pdf_to_docx(state.clone(), id.into(), path_string(path))
    };
    let opened = open(&source);
    let result = export(&opened.doc_id, &output).unwrap();
    assert!(result.supported, "{}", result.reason);
    assert_eq!(result.output_path, Some(path_string(&output)));
    assert_eq!(result.page_count, 3);
    assert_eq!(result.pages_without_text, 1);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&output).unwrap().permissions().mode() & 0o777,
            0o600
        );
    }
    let docx = fs::read(&output).unwrap();
    check_docx(&docx);
    assert!(export(&opened.doc_id, &output).is_err());
    assert_eq!(fs::read(&output).unwrap(), docx);
    let existing = dir.join("docx-existing.docx");
    fs::write(&existing, b"prior contents").unwrap();
    assert!(export(&opened.doc_id, &existing).is_err());
    assert_eq!(fs::read(&existing).unwrap(), b"prior contents");

    let entirely_hidden = dir.join("docx-cropped-only.pdf");
    write_fixture(
        &entirely_hidden,
        &[&[(12, 770, HIDDEN), (14, 748, b"CROSSING CROP MARKER")]],
    );
    for (path, count) in [(image_only, 2), (entirely_hidden.as_path(), 1)] {
        let empty = open(path);
        let result = export(&empty.doc_id, &refused).unwrap();
        assert!(!result.supported && result.output_path.is_none());
        assert!(result.reason.contains("No selectable text"));
        assert_eq!(result.page_count, count);
        assert_eq!(result.pages_without_text, count);
        assert!(!refused.exists());
        file::close_document(state.clone(), empty.doc_id).unwrap();
    }

    let stale = dir.join("docx-stale-source.pdf");
    let replacement = dir.join("docx-replacement.pdf");
    fs::copy(&source, &stale).unwrap();
    let stale_copy = open(&stale);
    write_text_pdf(&replacement, &["Replacement contents"]);
    let replaced = fs::read(&replacement).unwrap();
    fs::rename(replacement, &stale).unwrap();
    let error = export(&stale_copy.doc_id, &refused).unwrap_err();
    assert!(error.to_string().contains("changed on disk"));
    assert_eq!(fs::read(&stale).unwrap(), replaced);
    assert!(!refused.exists());
    file::close_document(state.clone(), stale_copy.doc_id).unwrap();

    // A redaction on an otherwise empty page still blocks a document-wide export.
    let mark = annotate::create_annotation(
        state.clone(),
        opened.doc_id.clone(),
        AnnotationInput {
            page_index: 1,
            annotation_type: AnnotationType::Redaction,
            color: None,
            bounds: AnnotationBounds {
                x: 65.,
                y: 145.,
                width: 75.,
                height: 24.,
            },
            content: None,
            status: None,
            stroke: None,
        },
    )
    .unwrap();
    let error = export(&opened.doc_id, &refused).unwrap_err();
    assert!(error.to_string().contains("redaction"));
    assert!(!refused.exists());
    annotate::delete_annotation(state.clone(), opened.doc_id.clone(), mark.id).unwrap();

    let embedded_path = dir.join("docx-embedded-redaction.pdf");
    let mut pdf = pdf;
    let second_page = pdf.get_pages()[&2];
    let annotation = pdf.add_object(dictionary! {
        "Type" => "Annot", "Subtype" => "Redact",
        "Rect" => vec![65.into(), 145.into(), 140.into(), 169.into()],
    });
    pdf.get_dictionary_mut(second_page)
        .unwrap()
        .set("Annots", vec![Object::Reference(annotation)]);
    pdf.save(&embedded_path).unwrap();
    let embedded = open(&embedded_path);
    let error = export(&embedded.doc_id, &refused).unwrap_err();
    assert!(error.to_string().contains("redaction"));
    assert!(!refused.exists());
    assert_eq!(fs::read(&source).unwrap(), original);
    file::close_document(state.clone(), embedded.doc_id).unwrap();
    file::close_document(state.clone(), opened.doc_id).unwrap();
    check_searchable_ocr(state, dir);
}

fn check_searchable_ocr(state: tauri::State<'_, AppState>, dir: &Path) {
    let source = dir.join("ocr-searchable.pdf");
    if !source.is_file() {
        return;
    }
    let original = fs::read(&source).unwrap();
    let output = dir.join("docx-ocr.docx");
    let opened = file::open_file(state.clone(), path_string(&source), None).unwrap();
    let result =
        export::export_pdf_to_docx(state.clone(), opened.doc_id.clone(), path_string(&output))
            .unwrap();
    assert!(result.supported, "{}", result.reason);
    assert_eq!(result.output_path, Some(path_string(&output)));
    assert_eq!(result.page_count, 6);
    assert_eq!(result.pages_without_text, 1);
    let mut pages = vec![Vec::new()];
    for (_, page_break, text) in docx_paragraphs(&fs::read(&output).unwrap()) {
        if page_break {
            pages.push(Vec::new());
        }
        pages.last_mut().unwrap().push(text);
    }
    let pages: Vec<_> = pages
        .iter()
        .map(|paragraphs| paragraphs.join(" "))
        .collect();
    assert_eq!(
        pages,
        [
            "ON FILE",
            "OFFLINE READING TEST",
            "OFFLINE READING TEST",
            "OFFLINE READING TEST",
            "OFFLINE READING TEST",
            "",
        ]
    );
    assert_eq!(fs::read(&source).unwrap(), original);
    file::close_document(state, opened.doc_id).unwrap();
}

fn docx_paragraphs(docx: &[u8]) -> Vec<(bool, bool, String)> {
    let mut archive = zip::ZipArchive::new(Cursor::new(docx)).unwrap();
    let mut xml = String::new();
    archive
        .by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    let paragraphs = regex::Regex::new(r"(?s)<w:p>(.*?)</w:p>").unwrap();
    let text = regex::Regex::new(r"<w:t(?: [^>]*)?>([^<]*)</w:t>").unwrap();
    paragraphs
        .captures_iter(&xml)
        .map(|paragraph| {
            let content = &paragraph[1];
            let text = text
                .captures_iter(content)
                .map(|run| {
                    run[1]
                        .replace("&lt;", "<")
                        .replace("&gt;", ">")
                        .replace("&amp;", "&")
                })
                .collect::<String>();
            (
                content.contains(r#"<w:pStyle w:val="Heading1"/>"#),
                content.contains("<w:pageBreakBefore/>"),
                text,
            )
        })
        .collect()
}

fn check_docx(docx: &[u8]) {
    assert!(!docx.windows(HIDDEN.len()).any(|bytes| bytes == HIDDEN));
    assert_eq!(
        docx_paragraphs(docx),
        [
            (true, false, "Export sample"),
            (false, false, "Résumé Ångström & <tag>."),
            (false, false, "First page paragraph."),
            (false, true, ""),
            (true, true, "Final page"),
            (false, false, "Second text page."),
        ]
        .map(|(heading, page_break, text)| (heading, page_break, text.to_owned()))
    );
}

type Line<'a> = (i32, i32, &'a [u8]);

fn write_fixture(path: &Path, page_lines: &[&[Line<'_>]]) {
    let mut pdf = LopdfDocument::with_version("1.5");
    let pages = pdf.new_object_id();
    let font = pdf.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding",
    });
    let mut kids = Vec::new();
    for lines in page_lines {
        let mut operations = Vec::new();
        for &(size, y, text) in *lines {
            operations.extend([
                Operation::new("BT", vec![]),
                Operation::new("Tf", vec![Object::Name(b"F1".to_vec()), size.into()]),
                Operation::new("Td", vec![72.into(), y.into()]),
                Operation::new("Tj", vec![Object::string_literal(text)]),
                Operation::new("ET", vec![]),
            ]);
        }
        let content = pdf.add_object(Stream::new(
            Dictionary::new(),
            Content { operations }.encode().unwrap(),
        ));
        kids.push(Object::Reference(pdf.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages,
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
            "CropBox" => vec![48.into(), 40.into(), 565.into(), 752.into()],
            "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } },
            "Contents" => content,
        })));
    }
    pdf.objects.insert(
        pages,
        Object::Dictionary(dictionary! {
            "Type" => "Pages", "Count" => kids.len() as i64, "Kids" => kids,
        }),
    );
    let root = pdf.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    pdf.trailer.set("Root", root);
    pdf.save(path).unwrap();
}
