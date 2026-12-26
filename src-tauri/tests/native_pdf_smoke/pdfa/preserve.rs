use super::*;
use ninehundredpdf_lib::commands::pdfa::{export_pdfa_preserving_text, PdfaResult};

const EXPECTED: [&[&str]; 2] = [
    &[
        "Archive record",
        "Résumé Ångström",
        "ID INV-0427",
        "Total 1,234.50",
    ],
    &[
        "Quarter report",
        "Café 17 / Qty 208",
        "Balance -0.75",
        "Ref ZX-090",
    ],
];
const SIZE: (u32, u32) = (430, 280);
const PAGE_STREAMS: [&[u8]; 2] = [
    b"BT /F1 18 Tf 1 0 0 1 65 265 Tm (Archive record) Tj ET\n\
      BT /F1 16 Tf 1 0 0 1 65 222 Tm (R\xe9sum\xe9 \xc5ngstr\xf6m) Tj ET\n\
      BT /F1 14 Tf 1 0 0 1 65 180 Tm (ID INV-0427) Tj ET\n\
      BT /F1 14 Tf 1 0 0 1 65 142 Tm (Total 1,234.50) Tj ET\n",
    b"BT /F1 18 Tf 1 0 0 1 85 267 Tm (Quarter report) Tj ET\n\
      BT /F1 14 Tf 1 0 0 1 85 212 Tm (Caf\xe9 17 / Qty 208) Tj ET\n\
      BT /F1 14 Tf 1 0 0 1 85 171 Tm (Balance -0.75) Tj ET\n\
      BT /F1 14 Tf 1 0 0 1 85 132 Tm (Ref ZX-090) Tj ET\n",
];

pub(super) fn build_ocr_disabled_app(dir: &Path) -> tauri::App<tauri::test::MockRuntime> {
    let app = build_fixture_app(&dir.join("pdfa-preserve-policy"));
    let app_data = app.state::<AppState>().app_data_dir.clone();
    fs::create_dir_all(&app_data).unwrap();
    let policy = serde_json::json!({
        "version": 1,
        "networkDisabled": true,
        "allowedPaths": { "mode": "explicitAllowlist", "paths": [dir], "locked": true },
        "ocrAvailability": { "enabled": false, "locked": true },
    });
    fs::write(
        app_data.join(ninehundredpdf_lib::commands::policy::ADMIN_POLICY_FILE_NAME),
        policy.to_string(),
    )
    .unwrap();
    app
}

pub(super) fn run(dir: &Path, validator_available: bool) {
    let app = build_ocr_disabled_app(dir);
    let state = app.state::<AppState>();
    let source = dir.join("pdfa-preserve-source.pdf");
    let image = dir.join("pdfa-preserve-image-only.pdf");
    let output = dir.join("pdfa-preserve-selectable.pdf");
    let refused = dir.join("pdfa-preserve-refused.pdf");
    write_fixture(&source, PAGE_STREAMS);
    let original = fs::read(&source).unwrap();
    let id = open(&state, &source);

    let blocked = export_pdfa_with_options(state.clone(), id.clone(), path_string(&refused), true)
        .unwrap_err();
    assert!(blocked
        .to_string()
        .contains("OCR is disabled by admin policy"));
    assert!(!refused.exists());
    check_guards(&state, dir, &source, &id, &refused);
    check_ineligible_sources(&state, dir, &source, &refused, validator_available);

    let result = preserve(&state, &id, &output).unwrap();
    if validator_available {
        check_compliant(result, &output);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&output).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        check_compliant(
            export_pdfa(state.clone(), id.clone(), path_string(&image)).unwrap(),
            &image,
        );
        let selected = open(&state, &output);
        let image_only = open(&state, &image);
        for doc in [&selected, &image_only] {
            let checked = check_pdfa(state.clone(), doc.clone()).unwrap();
            assert_eq!(checked.status, "compliant");
            assert_eq!(checked.page_count, 2);
            assert!(checked.output_path.is_none() && checked.findings.is_empty());
        }
        check_visible_selection(&state, &id, &selected, &image_only, &EXPECTED);
        let archived = fs::read(&output).unwrap();
        assert!(preserve(&state, &id, &output).is_err());
        assert_eq!(fs::read(&output).unwrap(), archived);
        for doc in [selected, image_only] {
            file::close_document(state.clone(), doc).unwrap();
        }
    } else {
        check_no_output(&result, "unavailable", &output);
        assert!(!image.exists());
    }
    assert_eq!(fs::read(&source).unwrap(), original);
    file::close_document(state, id).unwrap();
}

fn check_guards(
    state: &tauri::State<'_, AppState>,
    dir: &Path,
    source: &Path,
    id: &str,
    refused: &Path,
) {
    let existing = dir.join("pdfa-preserve-existing.pdf");
    let sentinel = b"Previous archive destination";
    fs::write(&existing, sentinel).unwrap();
    let alias = dir.join("pdfa-preserve-alias.pdf");
    fs::hard_link(source, &alias).unwrap();
    for path in [
        source,
        &existing,
        &alias,
        &dir.join("pdfa-preserve-invalid.ext"),
    ] {
        assert!(preserve(state, id, path).is_err());
    }
    assert_eq!(fs::read(&existing).unwrap(), sentinel);

    let mark = annotate::create_annotation(
        state.clone(),
        id.into(),
        AnnotationInput {
            page_index: 1,
            annotation_type: AnnotationType::Redaction,
            color: None,
            bounds: AnnotationBounds {
                x: 43.,
                y: 145.,
                width: 120.,
                height: 24.,
            },
            content: None,
            status: None,
            stroke: None,
        },
    )
    .unwrap();
    let result = preserve(state, id, refused);
    assert!(result.unwrap_err().to_string().contains("redaction"));
    assert!(!refused.exists());
    annotate::delete_annotation(state.clone(), id.into(), mark.id).unwrap();

    let marked = dir.join("pdfa-preserve-embedded-redact.pdf");
    write_annotation_copy(source, &marked, "Redact");
    let marked = open(state, &marked);
    assert!(preserve(state, &marked, refused)
        .unwrap_err()
        .to_string()
        .contains("redaction"));
    assert!(!refused.exists());
    file::close_document(state.clone(), marked).unwrap();

    let stale = dir.join("pdfa-preserve-stale.pdf");
    let replacement = dir.join("pdfa-preserve-new-source.pdf");
    // Keep an eligible initial source open and replace its bytes in place.
    fs::copy(source, &stale).unwrap();
    let old_id = open(state, &stale);
    write_fixture(
        &replacement,
        [
            PAGE_STREAMS[0],
            b"BT /F1 14 Tf 1 0 0 1 65 235 Tm (Replacement source) Tj ET",
        ],
    );
    let new_bytes = fs::read(&replacement).unwrap();
    fs::rename(replacement, &stale).unwrap();
    assert!(preserve(state, &old_id, refused)
        .unwrap_err()
        .to_string()
        .contains("changed on disk"));
    assert_eq!(fs::read(&stale).unwrap(), new_bytes);
    assert!(!refused.exists());
    file::close_document(state.clone(), old_id).unwrap();
}

fn check_ineligible_sources(
    state: &tauri::State<'_, AppState>,
    dir: &Path,
    source: &Path,
    refused: &Path,
    validator_available: bool,
) {
    for (name, tail) in [
        (
            "invisible",
            b"BT /F1 14 Tf 3 Tr 1 0 0 1 85 95 Tm (Invisible fixture text) Tj ET".as_slice(),
        ),
        (
            "outside-crop",
            b"BT /F1 12 Tf 1 0 0 1 85 324 Tm (Outside crop fixture) Tj ET",
        ),
        (
            "partly-cropped",
            b"BT /F1 12 Tf 1 0 0 1 428 92 Tm (Clipped text) Tj ET",
        ),
        (
            "light-colored",
            b"0.98 g BT /F1 14 Tf 1 0 0 1 85 93 Tm (Light fixture text) Tj ET",
        ),
        ("overpainted", b"1 g 80 165 130 23 re f"),
    ] {
        let path = dir.join(format!("pdfa-preserve-{name}.pdf"));
        let page = [PAGE_STREAMS[1], tail].concat();
        write_fixture(&path, [PAGE_STREAMS[0], &page]);
        let original = fs::read(&path).unwrap();
        let doc = open(state, &path);
        check_no_output(
            &preserve(state, &doc, refused).unwrap(),
            "preserveUnavailable",
            refused,
        );
        if name == "invisible" && validator_available {
            let fallback = dir.join("pdfa-preserve-safe-fallback.pdf");
            check_compliant(
                export_pdfa(state.clone(), doc.clone(), path_string(&fallback)).unwrap(),
                &fallback,
            );
            let fallback = open(state, &fallback);
            assert!(page_text(state, &fallback, 1).is_empty());
            file::close_document(state.clone(), fallback).unwrap();
        }
        assert_eq!(fs::read(&path).unwrap(), original);
        file::close_document(state.clone(), doc).unwrap();
    }

    let rotated = dir.join("pdfa-preserve-rotation.pdf");
    let mut pdf = LopdfDocument::load(source).unwrap();
    let second = pdf.get_pages()[&2];
    pdf.get_dictionary_mut(second).unwrap().set("Rotate", 90);
    pdf.save(&rotated).unwrap();

    let remapped = dir.join("pdfa-preserve-remapped.pdf");
    let mut pdf = LopdfDocument::load(source).unwrap();
    let cmap = pdf.add_object(Stream::new(
        Dictionary::new(),
        br#"/CIDInit /ProcSet findresource begin
12 dict begin begincmap /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def
/CMapName /SyntheticFixture def /CMapType 2 def
1 begincodespacerange <00> <FF> endcodespacerange
1 beginbfchar <41> <005A> endbfchar
endcmap CMapName currentdict /CMap defineresource pop end end
"#
        .to_vec(),
    ));
    let font = pdf
        .objects
        .values_mut()
        .find_map(|value| {
            let font = value.as_dict_mut().ok()?;
            (font.get(b"Type").and_then(Object::as_name).ok()? == b"Font").then_some(font)
        })
        .unwrap();
    font.set("ToUnicode", cmap);
    pdf.save(&remapped).unwrap();

    let blank = dir.join("pdfa-preserve-blank.pdf");
    write_fixture(&blank, [b"", b""]);
    for path in [&rotated, &remapped, &blank] {
        let doc = open(state, path);
        check_no_output(
            &preserve(state, &doc, refused).unwrap(),
            "preserveUnavailable",
            refused,
        );
        file::close_document(state.clone(), doc).unwrap();
    }
}

pub(super) fn check_visible_selection(
    state: &tauri::State<'_, AppState>,
    source: &str,
    selected: &str,
    image_only: &str,
    expected_pages: &[&[&str]],
) {
    for (index, expected) in expected_pages.iter().copied().enumerate() {
        let page = index as u32;
        let original = page_text(state, source, page);
        let saved = page_text(state, selected, page);
        assert_eq!(original.lines().collect::<Vec<_>>(), expected);
        assert_eq!(saved, original);
        assert!(page_text(state, image_only, page).is_empty());

        let image = render::render_page(state.clone(), image_only.into(), page, 72.).unwrap();
        let preserved = render::render_page(state.clone(), selected.into(), page, 72.).unwrap();
        assert_eq!((image.width, image.height), SIZE);
        assert_eq!((preserved.width, preserved.height), SIZE);
        assert!(
            image.data == preserved.data,
            "selection changed visible page {}",
            page + 1
        );

        for phrase in expected
            .iter()
            .copied()
            .chain(expected.iter().flat_map(|line| line.split_whitespace()))
        {
            let before =
                search::search_document(state.clone(), source.into(), phrase.into(), true).unwrap();
            let after =
                search::search_document(state.clone(), selected.into(), phrase.into(), true)
                    .unwrap();
            let expected_matches = expected_pages
                .iter()
                .filter(|lines| lines.iter().any(|line| line.contains(phrase)))
                .count();
            assert_eq!(
                before.len(),
                expected_matches,
                "source pages matching {phrase:?}"
            );
            assert_eq!(
                after.len(),
                expected_matches,
                "archive pages matching {phrase:?}"
            );
            let old = before
                .iter()
                .find(|found| found.page_index == page)
                .unwrap();
            let new = after.iter().find(|found| found.page_index == page).unwrap();
            let ([old], [new]) = (old.bounds.as_slice(), new.bounds.as_slice()) else {
                panic!(
                    "expected one search hit on page {} for {phrase:?}",
                    page + 1
                );
            };
            assert!(
                (new.x - old.x).abs() <= 2.
                    && (new.x + new.width - old.x - old.width).abs() <= 2.
                    && (new.y - old.y).abs() <= 4.
                    && (new.y + new.height - old.y - old.height).abs() <= 4.,
                "{phrase:?} on page {} moved from {old:?} to {new:?}",
                page + 1,
            );
        }
    }
}

fn open(state: &tauri::State<'_, AppState>, path: &Path) -> String {
    let doc = file::open_file(state.clone(), path_string(path), None).unwrap();
    assert_eq!(doc.page_count, 2);
    doc.doc_id
}

fn preserve(state: &tauri::State<'_, AppState>, id: &str, path: &Path) -> AppResult<PdfaResult> {
    export_pdfa_preserving_text(state.clone(), id.into(), path_string(path))
}

fn check_no_output(result: &PdfaResult, expected: &str, path: &Path) {
    assert_eq!(result.status, expected, "{result:?}");
    assert_eq!(result.page_count, 2);
    assert!(result.output_path.is_none() && result.findings.is_empty());
    assert!(!path.exists());
}

fn check_compliant(result: PdfaResult, path: &Path) {
    assert_eq!(result.status, "compliant", "{result:?}");
    assert_eq!(result.page_count, 2);
    assert_eq!(result.output_path, Some(path_string(path)));
    assert!(result.findings.is_empty());
}

fn page_text(state: &tauri::State<'_, AppState>, id: &str, page: u32) -> String {
    search::extract_page_text(state.clone(), id.into(), page)
        .unwrap()
        .trim()
        .replace("\r\n", "\n")
}

fn write_fixture(path: &Path, pages: [&[u8]; 2]) {
    let mut pdf = LopdfDocument::with_version("1.5");
    let root = pdf.new_object_id();
    let font = pdf.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding",
    });
    let mut kids = Vec::new();
    for page in pages {
        let content = pdf.add_object(Stream::new(Dictionary::new(), page.to_vec()));
        let id = pdf
            .add_object(dictionary! { "Type" => "Page", "Parent" => root, "Contents" => content });
        kids.push(Object::Reference(id));
    }
    pdf.objects.insert(
        root,
        Object::Dictionary(dictionary! {
            "Type" => "Pages", "Kids" => kids, "Count" => 2,
            "MediaBox" => vec![0.into(), 0.into(), 500.into(), 340.into()],
            "CropBox" => vec![35.into(), 30.into(), 465.into(), 310.into()],
            "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } },
        }),
    );
    let catalog = pdf.add_object(dictionary! { "Type" => "Catalog", "Pages" => root });
    pdf.trailer.set("Root", catalog);
    pdf.save(path).unwrap();
}
