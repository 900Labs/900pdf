use super::*;

#[path = "tables/review.rs"]
mod review;

const INVOICE: [[&str; 3]; 5] = [
    ["ITEM CODE", "QTY", "AMOUNT"],
    ["0042 PAPER", "120", "24.50"],
    ["0017 INK", "210", "18.75"],
    ["0093 LABELS", "310", "41.20"],
    ["TOTAL", "640", "84.45"],
];
const PROSE: [&str; 6] = [
    "PACKING GUIDANCE",
    "Use paper sleeves",
    "Keep labels dry",
    "Check parcel seals",
    "Avoid folded edges",
    "Close the carton",
];

#[test]
fn native_docx_recognizes_scanned_invoice_cells() {
    let dir = unique_temp_dir();
    fs::create_dir_all(&dir).unwrap();
    let app = build_fixture_app(&dir);
    let state = app.state::<AppState>();
    let availability = ocr::inspect_ocr_availability(state.clone()).unwrap();
    if !availability.supported || !availability.languages.iter().any(|model| model == "eng") {
        assert_ne!(
            std::env::var("NINEHUNDREDPDF_REQUIRE_ENGLISH_OCR").as_deref(),
            Ok("1"),
            "The required scanned invoice test needs English data"
        );
        fs::remove_dir_all(dir).unwrap();
        return;
    }
    fs::create_dir_all(&state.app_data_dir).unwrap();
    let source = dir.join("docx-ocr-tables-source.pdf");
    write_scanned_invoice(&state, &dir, &source);
    let original = fs::read(&source).unwrap();
    let opened = file::open_file(state.clone(), path_string(&source), None).unwrap();
    assert_eq!(opened.page_count, 3);
    let id = opened.doc_id;
    for page in [0, 2] {
        assert!(
            search::extract_page_text_layer(state.clone(), id.clone(), page)
                .unwrap()
                .spans
                .is_empty()
        );
    }
    for text in ["0042", "84.45", "Close the carton"] {
        assert!(
            search::search_document(state.clone(), id.clone(), text.into(), true)
                .unwrap()
                .is_empty()
        );
    }
    let before = files_in(&dir);
    let cases = ["docx-ocr-tables-scans.docx", "docx-ocr-tables-mixed.docx"];
    for (mixed, name) in [(false, cases[0]), (true, cases[1])] {
        let output = dir.join(name);
        let job = new_job(|_, _| {});
        let result = if mixed {
            export::export_pdf_to_docx_with_mixed_ocr(
                state.clone(),
                id.clone(),
                path_string(&output),
                false,
                "eng".into(),
                &job,
            )
        } else {
            run_ocr(&state, &id, &output, false, "eng", &job)
        }
        .unwrap();
        assert!(result.supported);
        assert!(result.output_path.as_deref() == Some(path_string(&output).as_str()));
        assert_eq!(
            (
                result.page_count,
                result.ocr_page_count,
                result.pages_without_text
            ),
            (3, if mixed { 3 } else { 2 }, 0)
        );
        check_invoice_cells(&fs::read(&output).unwrap(), mixed);
    }
    let mut expected = before;
    expected.extend(cases.map(PathBuf::from));
    expected.sort();
    assert_eq!(files_in(&dir), expected);
    assert!(fs::read(&source).unwrap() == original);

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    check_writer(&dir, Some("--tables-only"));
    file::close_document(state, id).unwrap();
    fs::remove_dir_all(dir).unwrap();
}

fn check_invoice_cells(docx: &[u8], mixed: bool) {
    let xml = docx_document_xml(docx);
    let blocks = regex::Regex::new(r"(?s)<w:tbl>.*?</w:tbl>|<w:p>.*?</w:p>").unwrap();
    let rows = regex::Regex::new(r"(?s)<w:tr>(.*?)</w:tr>").unwrap();
    let cells = regex::Regex::new(r"(?s)<w:tc>(.*?)</w:tc>").unwrap();
    let mut pages = vec![Vec::new()];
    let mut invoices = Vec::new();
    for block in blocks.find_iter(&xml).map(|block| block.as_str()) {
        if block.starts_with("<w:tbl>") {
            let actual: Vec<Vec<_>> = rows
                .captures_iter(block)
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
            assert_eq!(actual, INVOICE);
            invoices.push(pages.len());
            pages.last_mut().unwrap().push("[invoice]".to_string());
        } else {
            let (_, page_break, content) = paragraphs_from_xml(block).pop().unwrap();
            if page_break {
                pages.push(Vec::new());
            }
            if !content.trim().is_empty() {
                pages.last_mut().unwrap().push(content);
            }
        }
    }
    assert_eq!(invoices, if mixed { &[1, 2][..] } else { &[1][..] });
    assert_eq!(pages.len(), 3);
    assert_eq!(
        pages[0].join(" "),
        "SCANNED INVOICE [invoice] AMOUNTS IN SEK SCAN FOOTER"
    );
    let middle = if mixed {
        "MIXED INVOICE [invoice] AMOUNTS IN SEK MIXED FOOTER"
    } else {
        "MIXED INVOICE MIXED FOOTER"
    };
    assert_eq!(pages[1].join(" "), middle);

    let prose = pages[2].join(" ");
    let mut words = prose.split_whitespace().collect::<Vec<_>>();
    let normalized = words.join(" ");
    assert!(normalized.starts_with(PROSE[0]));
    for phrase in PROSE {
        assert_eq!(
            normalized.matches(phrase).count(),
            1,
            "The prose fallback split or duplicated {phrase}"
        );
    }
    let mut expected = PROSE
        .iter()
        .flat_map(|line| line.split_whitespace())
        .collect::<Vec<_>>();
    words.sort_unstable();
    expected.sort_unstable();
    assert_eq!(
        words, expected,
        "The prose fallback lost or duplicated words"
    );
}

fn write_scanned_invoice(state: &tauri::State<'_, AppState>, dir: &Path, path: &Path) {
    let print = dir.join("invoice-print-master.pdf");
    write_sized_text_pdf(&print, &["", "", ""], 540, 360);
    let mut master = LopdfDocument::load(&print).unwrap();
    let captions = ["SCANNED INVOICE", "MIXED INVOICE", "PACKING GUIDANCE"];
    let footers = ["SCAN FOOTER", "MIXED FOOTER"];
    for (number, page) in master.get_pages() {
        let stream = master.get_page_contents(page)[0];
        let mut ink = String::new();
        if number != 2 {
            ink.push_str(&print_line(24, 48, 323, captions[number as usize - 1]));
        }
        if number == 3 {
            for (index, phrase) in PROSE[1..].iter().enumerate() {
                ink.push_str(&print_line(
                    17,
                    [48, 259][index % 2],
                    265 - (index / 2) * 26,
                    phrase,
                ));
            }
        } else {
            for (index, row) in INVOICE.iter().enumerate() {
                for (x, cell) in [48, 259, 415].into_iter().zip(row) {
                    ink.push_str(&print_line(17, x, 265 - index * 26, cell));
                }
            }
            ink.push_str(&print_line(17, 48, 98, "AMOUNTS IN SEK"));
            if number == 1 {
                ink.push_str(&print_line(17, 48, 44, footers[0]));
            }
        }
        master
            .get_object_mut(stream)
            .unwrap()
            .as_stream_mut()
            .unwrap()
            .set_content(ink.into_bytes());
    }
    master.save(&print).unwrap();

    let opened = file::open_file(state.clone(), path_string(&print), None).unwrap();
    let mut pdf = LopdfDocument::with_version("1.5");
    let pages = pdf.new_object_id();
    let font = pdf.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
    });
    let mut kids = Vec::new();
    for index in 0..3 {
        let rendered =
            render::render_page(state.clone(), opened.doc_id.clone(), index, 144.).unwrap();
        let pixels = image::load_from_memory(&decode_standard(&rendered.data).unwrap())
            .unwrap()
            .to_rgb8();
        assert_eq!(pixels.dimensions(), (1080, 720));
        let mut scan = Stream::new(
            dictionary! {
                "Type" => "XObject", "Subtype" => "Image", "Width" => 1080, "Height" => 720,
                "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8,
            },
            pixels.into_raw(),
        );
        scan.compress().unwrap();
        let scan = pdf.add_object(scan);
        let mut resources = dictionary! { "XObject" => dictionary! { "Scan" => scan } };
        let mut body = String::from("q\n");
        let (rotation, crop) = if index == 1 {
            body.push_str("0 1 -1 0 377 29 cm\n");
            (90, [17, 29, 377, 569])
        } else {
            (0, [0, 0, 540, 360])
        };
        body.push_str("q 540 0 0 360 0 0 cm /Scan Do Q\n");
        if index == 1 {
            resources.set("Font", dictionary! { "F1" => font });
            body.push_str(&print_line(24, 48, 323, captions[1]));
            body.push_str(&print_line(17, 48, 44, footers[1]));
        }
        body.push_str("Q\n");
        let contents = pdf.add_object(Stream::new(Dictionary::new(), body.into_bytes()));
        kids.push(Object::Reference(pdf.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages, "Rotate" => rotation,
            "MediaBox" => vec![0.into(), 0.into(), 600.into(), 600.into()],
            "CropBox" => crop.map(Object::from).to_vec(),
            "Resources" => resources, "Contents" => contents,
        })));
    }
    file::close_document(state.clone(), opened.doc_id).unwrap();
    fs::remove_file(print).unwrap();
    pdf.objects.insert(
        pages,
        Object::Dictionary(
            dictionary! { "Type" => "Pages", "Count" => kids.len() as i64, "Kids" => kids },
        ),
    );
    let catalog = pdf.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    pdf.trailer.set("Root", catalog);
    pdf.save(path).unwrap();
}

fn print_line(size: usize, x: usize, y: usize, text: &str) -> String {
    format!("BT /F1 {size} Tf {x} {y} Td ({text}) Tj ET\n")
}
