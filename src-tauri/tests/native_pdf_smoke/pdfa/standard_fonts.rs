use super::*;
use ninehundredpdf_lib::commands::pdfa::{export_pdfa_preserving_text, PdfaResult};

const EXPECTED: [&[&str]; 3] = [
    &[
        "Courier ledger",
        "Résumé Ångström",
        "Invoice CN-0417",
        "Total 1,234.50",
    ],
    &[
        "Times summary",
        "Café déjà vu",
        "Ref TS-090",
        "Balance -0.75",
    ],
    &[
        "Mixed font ledger",
        "Réf MIX-208",
        "Total 9,876.10",
        "Charge 17.30",
    ],
];
const COURIER: &[u8] = b"BT /F1 18 Tf 1 0 0 1 65 265 Tm (Courier ledger) Tj ET\n\
    BT /F1 16 Tf 1 0 0 1 65 222 Tm (R\xe9sum\xe9 \xc5ngstr\xf6m) Tj ET\n\
    BT /F1 14 Tf 1 0 0 1 65 180 Tm (Invoice CN-0417) Tj ET\n\
    BT /F1 14 Tf 1 0 0 1 65 142 Tm (Total 1,234.50) Tj ET\n";
const TIMES: &[u8] = b"BT /F2 18 Tf 1 0 0 1 85 267 Tm (Times summary) Tj ET\n\
    BT /F2 14 Tf 1 0 0 1 85 212 Tm (Caf\xe9 d\xe9j\xe0 vu) Tj ET\n\
    BT /F2 14 Tf 1 0 0 1 85 171 Tm (Ref TS-090) Tj ET\n\
    BT /F2 14 Tf 1 0 0 1 85 132 Tm (Balance -0.75) Tj ET\n";
const MIXED: &[u8] = b"BT /F2 18 Tf 1 0 0 1 75 266 Tm (Mixed font ledger) Tj ET\n\
    BT /F1 14 Tf 1 0 0 1 75 220 Tm (R\xe9f MIX-208) Tj ET\n\
    BT /F3 14 Tf 1 0 0 1 75 172 Tm (Total 9,876.10) Tj ET\n\
    BT /F2 14 Tf 1 0 0 1 75 127 Tm (Charge 17.30) Tj ET\n";

#[test]
fn native_pdfa_preserves_standard_type1_fonts() {
    let dir = unique_temp_dir();
    fs::create_dir_all(&dir).unwrap();
    let app = preserve::build_ocr_disabled_app(&dir);
    let state = app.state::<AppState>();
    let source = dir.join("pdfa-standard-fonts-source.pdf");
    let image = dir.join("pdfa-standard-fonts-image-only.pdf");
    let selectable = dir.join("pdfa-standard-fonts-selectable.pdf");
    let refused = dir.join("pdfa-standard-fonts-refused.pdf");
    write_standard_font_fixture(&source);
    let original = fs::read(&source).unwrap();
    let input = open(&state, &source);
    let original_ocr =
        export_pdfa_with_options(state.clone(), input.clone(), path_string(&refused), true)
            .unwrap_err();
    assert!(original_ocr
        .to_string()
        .contains("OCR is disabled by admin policy"));
    assert!(!refused.exists());

    check_ineligible_fonts(&state, &dir, &source, &refused);
    let saved = save_selectable(&state, &input, &selectable);
    if saved.status == "unavailable" {
        assert_ne!(
            std::env::var("NINEHUNDREDPDF_REQUIRE_PDFA").as_deref(),
            Ok("1"),
            "Required PDF/A smoke needs a usable pinned veraPDF validator"
        );
        assert_no_artifact(&saved, "unavailable", &selectable);
        assert!(!image.exists());
    } else {
        assert_published(saved, &selectable);
        assert_published(
            export_pdfa(state.clone(), input.clone(), path_string(&image)).unwrap(),
            &image,
        );
        let archive = open(&state, &selectable);
        let raster = open(&state, &image);
        for id in [&archive, &raster] {
            let result = check_pdfa(state.clone(), id.clone()).unwrap();
            assert_eq!(result.status, "compliant");
            assert_eq!(result.page_count, 3);
            assert!(result.findings.is_empty() && result.output_path.is_none());
        }
        preserve::check_visible_selection(&state, &input, &archive, &raster, &EXPECTED);
        file::close_document(state.clone(), raster).unwrap();
        file::close_document(state.clone(), archive).unwrap();
        #[cfg(any(target_os = "linux", target_os = "macos"))]
        check_native_outputs(&dir, "--standard-fonts-only");
    }
    assert!(fs::read(&source).unwrap() == original);
    file::close_document(state, input).unwrap();
    fs::remove_dir_all(dir).unwrap();
}

fn check_ineligible_fonts(
    state: &tauri::State<'_, AppState>,
    dir: &Path,
    source: &Path,
    refused: &Path,
) {
    for (name, base, key, value) in [
        (
            "courier-lookalike",
            b"Courier".as_slice(),
            "BaseFont",
            Object::Name(b"CourierNewPSMT".to_vec()),
        ),
        (
            "styled-times",
            b"Times-Roman".as_slice(),
            "BaseFont",
            Object::Name(b"Times-Bold".to_vec()),
        ),
        (
            "encoding-override",
            b"Courier".as_slice(),
            "Encoding",
            Object::Name(b"MacRomanEncoding".to_vec()),
        ),
        (
            "width-override",
            b"Times-Roman".as_slice(),
            "Widths",
            Object::Array(vec![450.into()]),
        ),
    ] {
        let mut pdf = LopdfDocument::load(source).unwrap();
        let id = find_font(&pdf, base);
        pdf.get_dictionary_mut(id).unwrap().set(key, value);
        check_refusal(state, dir, refused, name, &mut pdf);
    }

    let mut pdf = LopdfDocument::load(source).unwrap();
    let id = find_font(&pdf, b"Times-Roman");
    let program = b"%!PS-AdobeFont-1.0: Synthetic Times Override 1.0\n";
    let font_file = pdf.add_object(Stream::new(
        dictionary! { "Length1" => program.len() as i32,
        "Length2" => 0, "Length3" => 0 },
        program.to_vec(),
    ));
    let descriptor = pdf.add_object(dictionary! {
        "Type" => "FontDescriptor", "FontName" => "Times-Roman", "FontFile" => font_file,
        "FontBBox" => vec![(-200).into(), (-220).into(), 1000.into(), 920.into()],
        "Flags" => 34, "ItalicAngle" => 0, "Ascent" => 720, "Descent" => -200,
        "CapHeight" => 660, "StemV" => 70,
    });
    pdf.get_dictionary_mut(id)
        .unwrap()
        .set("FontDescriptor", descriptor);
    check_refusal(state, dir, refused, "embedded-override", &mut pdf);

    for (name, tail) in [
        (
            "invisible-courier",
            b"BT /F1 13 Tf 3 Tr 1 0 0 1 75 80 Tm (Hidden Courier marker) Tj ET".as_slice(),
        ),
        (
            "cropped-times",
            b"BT /F2 13 Tf 1 0 0 1 75 15 Tm (Outside Times marker) Tj ET",
        ),
    ] {
        let mut pdf = LopdfDocument::load(source).unwrap();
        let page = pdf.get_pages()[&3];
        let contents = pdf.get_page_contents(page)[0];
        pdf.get_object_mut(contents)
            .unwrap()
            .as_stream_mut()
            .unwrap()
            .set_content([MIXED, tail].concat());
        check_refusal(state, dir, refused, name, &mut pdf);
    }
}

fn check_refusal(
    state: &tauri::State<'_, AppState>,
    dir: &Path,
    output: &Path,
    name: &str,
    pdf: &mut LopdfDocument,
) {
    let source = dir.join(format!("pdfa-standard-fonts-{name}.pdf"));
    pdf.save(&source).unwrap();
    let before = fs::read(&source).unwrap();
    let id = open(state, &source);
    let result = save_selectable(state, &id, output);
    assert_eq!(
        result.status, "preserveUnavailable",
        "Unexpected result for {name}"
    );
    assert_no_artifact(&result, "preserveUnavailable", output);
    assert!(fs::read(&source).unwrap() == before);
    file::close_document(state.clone(), id).unwrap();
}

fn open(state: &tauri::State<'_, AppState>, path: &Path) -> String {
    let doc = file::open_file(state.clone(), path_string(path), None).unwrap();
    assert_eq!(doc.page_count, 3);
    doc.doc_id
}

fn save_selectable(state: &tauri::State<'_, AppState>, id: &str, path: &Path) -> PdfaResult {
    export_pdfa_preserving_text(state.clone(), id.into(), path_string(path)).unwrap()
}

fn assert_no_artifact(result: &PdfaResult, status: &str, path: &Path) {
    assert_eq!(result.status, status);
    assert_eq!(result.page_count, 3);
    assert!(result.output_path.is_none() && result.findings.is_empty());
    assert!(!path.exists());
}

fn assert_published(result: PdfaResult, path: &Path) {
    assert_eq!(
        result.status, "compliant",
        "Expected a validated standard-font archive"
    );
    assert_eq!(result.page_count, 3);
    assert!(result.output_path.as_deref() == Some(path_string(path).as_str()));
    assert!(result.findings.is_empty());
}

fn find_font(pdf: &LopdfDocument, base: &[u8]) -> lopdf::ObjectId {
    pdf.objects
        .iter()
        .find_map(|(&id, object)| {
            let font = object.as_dict().ok()?;
            (font.get(b"Type").and_then(Object::as_name).ok()? == b"Font"
                && font.get(b"BaseFont").and_then(Object::as_name).ok()? == base)
                .then_some(id)
        })
        .unwrap()
}

fn write_standard_font_fixture(path: &Path) {
    let mut pdf = LopdfDocument::with_version("1.5");
    let root = pdf.new_object_id();
    let [courier, times, helvetica] = ["Courier", "Times-Roman", "Helvetica"].map(|base| {
        pdf.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => base, "Encoding" => "WinAnsiEncoding",
    })
    });
    let pages = [
        (COURIER, dictionary! { "F1" => courier }),
        (TIMES, dictionary! { "F2" => times }),
        (
            MIXED,
            dictionary! { "F1" => courier, "F2" => times, "F3" => helvetica },
        ),
    ];
    let mut kids = Vec::new();
    for (content, fonts) in pages {
        let stream = pdf.add_object(Stream::new(Dictionary::new(), content.to_vec()));
        let page = pdf.add_object(
            dictionary! { "Type" => "Page", "Parent" => root, "Contents" => stream,
                "Resources" => dictionary! { "Font" => fonts },
            },
        );
        kids.push(Object::Reference(page));
    }
    pdf.objects.insert(
        root,
        Object::Dictionary(dictionary! {
            "Type" => "Pages", "Kids" => kids, "Count" => 3,
            "MediaBox" => vec![0.into(), 0.into(), 500.into(), 340.into()],
            "CropBox" => vec![35.into(), 30.into(), 465.into(), 310.into()],
        }),
    );
    let catalog = pdf.add_object(dictionary! { "Type" => "Catalog", "Pages" => root });
    pdf.trailer.set("Root", catalog);
    pdf.save(path).unwrap();
}
