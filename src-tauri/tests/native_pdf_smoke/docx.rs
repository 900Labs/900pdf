use super::*;
use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Dictionary, Object, Stream};
use std::io::Read;

#[path = "docx/invoice_csv.rs"]
mod invoice_csv;
#[path = "docx/pictures.rs"]
mod pictures;
#[path = "docx/rotations.rs"]
mod rotations;
#[path = "docx/scan_ocr.rs"]
mod scan_ocr;
#[path = "docx/visibility.rs"]
mod visibility;

const HIDDEN: &[u8] = b"Hidden crop marker.";

pub(super) fn run(state: tauri::State<'_, AppState>, dir: &Path, image_only: &Path) {
    let source = dir.join("docx-source.pdf");
    let output = dir.join("docx-editable.docx");
    let refused = dir.join("docx-refused.docx");
    write_fixture(
        &source,
        &[
            &[
                (24, 72, 710, b"Export sample"),
                (12, 72, 672, b"R\xe9sum\xe9 \xc5ngstr\xf6m & <tag>."),
                (12, 72, 638, b"First page paragraph."),
                (12, 72, 770, HIDDEN),
            ],
            &[],
            &[
                (24, 72, 710, b"Final page"),
                (12, 72, 672, b"Second text page."),
            ],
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
    assert_eq!(result.picture_count, 0);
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
        &[&[
            (12, 72, 770, HIDDEN),
            (14, 72, 748, b"CROSSING CROP MARKER"),
        ]],
    );
    for (path, count) in [(image_only, 2), (entirely_hidden.as_path(), 1)] {
        let empty = open(path);
        let result = export(&empty.doc_id, &refused).unwrap();
        assert!(!result.supported && result.output_path.is_none());
        assert!(result.reason.contains("No selectable text"));
        assert_eq!(result.page_count, count);
        assert_eq!(result.pages_without_text, count);
        assert_eq!(result.picture_count, 0);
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
    check_layout(state.clone(), dir);
    pictures::run(state.clone(), dir);
    check_searchable_ocr(state, dir);
}

fn check_layout(state: tauri::State<'_, AppState>, dir: &Path) {
    let source = dir.join("docx-layout-source.pdf");
    let output = dir.join("docx-layout.docx");
    write_fixture(
        &source,
        &[
            &[
                // Draw the two columns in alternating source order.
                (24, 150, 710, b"Layout field report and notes"),
                (12, 72, 651, b"ALPHA LEFT"),
                (12, 330, 651, b"DELTA RIGHT"),
                (12, 72, 620, b"BRAVO LEFT"),
                (12, 330, 620, b"ECHO RIGHT"),
                (12, 72, 589, b"CHARLIE LEFT"),
                (12, 330, 589, b"FOXTROT RIGHT"),
                (12, 200, 115, b"End of the layout field report"),
                (12, 72, 770, b"Hidden layout marker."),
            ],
            &[
                // The first visible content on page two is an aligned table.
                (12, 72, 710, b"Item"),
                (12, 245, 710, b"Region"),
                (12, 403, 710, b"Count"),
                (12, 72, 690, b"R\xe9sum\xe9"),
                (12, 245, 690, b"\xc5ngstr\xf6m"),
                (12, 403, 690, b"12"),
                (12, 72, 670, b"Paper & ink"),
                (12, 245, 670, b"<North>"),
                (12, 403, 670, b"7"),
                (12, 72, 650, b"Folder"),
                (12, 245, 650, b"South"),
                (12, 403, 650, b"3"),
                (12, 72, 584, b"Table notes remain editable."),
            ],
            &[
                // The staggered, uneven lanes are ordinary prose.
                (12, 72, 700, b"Ambiguous lead."),
                (12, 245, 700, b"One staggered phrase."),
                (12, 338, 680, b"Another shifted phrase."),
                (12, 116, 643, b"Plain final sentence."),
            ],
            &[],
        ],
    );
    let original = fs::read(&source).unwrap();
    assert!(LopdfDocument::load(&source)
        .unwrap()
        .extract_text(&[1])
        .unwrap()
        .contains("Hidden layout marker."));

    let opened = file::open_file(state.clone(), path_string(&source), None).unwrap();
    let result =
        export::export_pdf_to_docx(state.clone(), opened.doc_id.clone(), path_string(&output))
            .unwrap();
    assert!(result.supported, "{}", result.reason);
    assert_eq!(result.output_path, Some(path_string(&output)));
    assert_eq!(result.page_count, 4);
    assert_eq!(result.pages_without_text, 1);
    assert_eq!(result.picture_count, 0);

    let xml = docx_document_xml(&fs::read(&output).unwrap());
    let tables = regex::Regex::new(r"(?s)<w:tbl>(.*?)</w:tbl>").unwrap();
    let tables: Vec<_> = tables.captures_iter(&xml).collect();
    assert_eq!(tables.len(), 1);
    let rows = regex::Regex::new(r"(?s)<w:tr>(.*?)</w:tr>").unwrap();
    let cells = regex::Regex::new(r"(?s)<w:tc>(.*?)</w:tc>").unwrap();
    let values: Vec<Vec<_>> = rows
        .captures_iter(&tables[0][1])
        .map(|row| {
            cells
                .captures_iter(&row[1])
                .map(|cell| {
                    let paragraphs = paragraphs_from_xml(&cell[1]);
                    assert_eq!(paragraphs.len(), 1);
                    paragraphs.into_iter().next().unwrap().2
                })
                .collect()
        })
        .collect();
    assert_eq!(
        values,
        [
            ["Item", "Region", "Count"],
            ["Résumé", "Ångström", "12"],
            ["Paper & ink", "<North>", "7"],
            ["Folder", "South", "3"],
        ]
    );

    let paragraphs = paragraphs_from_xml(&xml);
    assert_eq!(
        paragraphs[0],
        (true, false, "Layout field report and notes".into())
    );
    let mut pages = vec![Vec::new()];
    for (_, page_break, text) in &paragraphs {
        if *page_break {
            pages.push(Vec::new());
        }
        pages.last_mut().unwrap().extend(text.split_whitespace());
    }
    assert_eq!(
        pages.iter().map(|page| page.join(" ")).collect::<Vec<_>>(),
        [
            "Layout field report and notes ALPHA LEFT BRAVO LEFT CHARLIE LEFT DELTA RIGHT ECHO RIGHT FOXTROT RIGHT End of the layout field report",
            "Item Region Count Résumé Ångström 12 Paper & ink <North> 7 Folder South 3 Table notes remain editable.",
            "Ambiguous lead. One staggered phrase. Another shifted phrase. Plain final sentence.",
            "",
        ]
    );
    assert_eq!(fs::read(&source).unwrap(), original);
    file::close_document(state, opened.doc_id).unwrap();
}

fn check_searchable_ocr(state: tauri::State<'_, AppState>, dir: &Path) {
    let source = dir.join("ocr-searchable.pdf");
    if !source.is_file() {
        return;
    }
    let original = fs::read(&source).unwrap();
    let output = dir.join("docx-ocr.docx");
    let default_output = dir.join("docx-ocr-default.docx");
    let opened = file::open_file(state.clone(), path_string(&source), None).unwrap();
    let default = export::export_pdf_to_docx(
        state.clone(),
        opened.doc_id.clone(),
        path_string(&default_output),
    )
    .unwrap();
    assert!(default.supported, "{}", default.reason);
    assert_eq!(default.output_path, Some(path_string(&default_output)));
    assert_eq!(default.page_count, 6);
    assert_eq!(default.pages_without_text, 5);
    assert_eq!(default.picture_count, 0);
    let default_docx = fs::read(&default_output).unwrap();
    visibility::assert_package_excludes(&default_docx, &["OFFLINE", "READING TEST"]);
    assert_eq!(page_texts(&default_docx), ["ON FILE", "", "", "", "", ""]);

    let result = export::export_pdf_to_docx_with_options(
        state.clone(),
        opened.doc_id.clone(),
        path_string(&output),
        true,
    )
    .unwrap();
    assert!(result.supported, "{}", result.reason);
    assert_eq!(result.output_path, Some(path_string(&output)));
    assert_eq!(result.page_count, 6);
    assert_eq!(result.pages_without_text, 1);
    assert_eq!(result.picture_count, 0);
    assert_eq!(
        page_texts(&fs::read(&output).unwrap()),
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

fn page_texts(docx: &[u8]) -> Vec<String> {
    let mut pages = vec![Vec::new()];
    for (_, page_break, text) in docx_paragraphs(docx) {
        if page_break {
            pages.push(Vec::new());
        }
        pages.last_mut().unwrap().push(text);
    }
    pages
        .iter()
        .map(|paragraphs| paragraphs.join(" ").trim().to_owned())
        .collect()
}

fn docx_paragraphs(docx: &[u8]) -> Vec<(bool, bool, String)> {
    paragraphs_from_xml(&docx_document_xml(docx))
}

fn docx_document_xml(docx: &[u8]) -> String {
    let mut archive = zip::ZipArchive::new(Cursor::new(docx)).unwrap();
    let mut xml = String::new();
    archive
        .by_name("word/document.xml")
        .unwrap()
        .read_to_string(&mut xml)
        .unwrap();
    xml
}

fn paragraphs_from_xml(xml: &str) -> Vec<(bool, bool, String)> {
    let paragraphs = regex::Regex::new(r"(?s)<w:p>(.*?)</w:p>").unwrap();
    let text = regex::Regex::new(r"<w:t(?: [^>]*)?>([^<]*)</w:t>|<w:(?:br|tab)/>").unwrap();
    paragraphs
        .captures_iter(xml)
        .map(|paragraph| {
            let content = &paragraph[1];
            let text = text
                .captures_iter(content)
                .map(|run| {
                    run.get(1)
                        .map_or(" ", |text| text.as_str())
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

type Line<'a> = (i32, i32, i32, &'a [u8]);

fn write_fixture(path: &Path, page_lines: &[&[Line<'_>]]) {
    let mut pdf = LopdfDocument::with_version("1.5");
    let pages = pdf.new_object_id();
    let font = pdf.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding",
    });
    let mut kids = Vec::new();
    for lines in page_lines {
        let mut operations = Vec::new();
        for &(size, x, y, text) in *lines {
            operations.extend([
                Operation::new("BT", vec![]),
                Operation::new("Tf", vec![Object::Name(b"F1".to_vec()), size.into()]),
                Operation::new("Td", vec![x.into(), y.into()]),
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
