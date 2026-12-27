use super::rotations::{add_group, add_hidden, add_page, add_text, inverse};
use super::*;

const INVOICE: [[&str; 3]; 5] = [
    ["Artikel / Item", "Antal / Qty", "Belopp / Amount"],
    ["Märkpenna", "002", "125,50"],
    ["Återvunnet papper", "011", "1 200,00"],
    ["Frakt / Freight", "001", "59,00"],
    ["Totalt / Total", "014", "1 384,50"],
];
const INVOICE_PDF: [[&[u8]; 3]; 5] = [
    [b"Artikel / Item", b"Antal / Qty", b"Belopp / Amount"],
    [b"M\xe4rkpenna", b"002", b"125,50"],
    [b"\xc5tervunnet papper", b"011", b"1 200,00"],
    [b"Frakt / Freight", b"001", b"59,00"],
    [b"Totalt / Total", b"014", b"1 384,50"],
];
const DELIMITED: [[&str; 3]; 2] = [
    ["Tjänst / Service", "Antal / Qty", "Belopp / Amount"],
    ["Arkivskåp", "007", "19,90"],
];
const HIDDEN_ITEM: &str = "DOLD FAKTURARAD";
const HIDDEN_SERVICE: &str = "DOLD SERVICERAD";
const HIDDEN_DELIMITED: [[&str; 3]; 2] = [
    ["Uppdrag / Service", "Antal / Qty", "Belopp / Amount"],
    [HIDDEN_SERVICE, "008", "29,95"],
];
const OUTSIDE: &str = "BORTKLIPPT TABELLRAD";
const CSV_HEADER: &str = "page,table,row,column_1,column_2,column_3";

#[test]
fn native_invoice_tables_match_csv_and_docx_across_rotations() {
    let dir = unique_temp_dir();
    fs::create_dir_all(&dir).unwrap();
    let source = dir.join("invoice-csv-source.pdf");
    write_invoice_fixture(&source);
    let original = fs::read(&source).unwrap();
    let app = build_fixture_app(&dir);
    let state = app.state::<AppState>();
    let opened = file::open_file(state.clone(), path_string(&source), None).unwrap();
    assert_eq!(opened.page_count, 8);
    let id = opened.doc_id;

    let word = dir.join("invoice-aligned.docx");
    let result = export::export_pdf_to_docx(state.clone(), id.clone(), path_string(&word)).unwrap();
    assert!(result.supported);
    let xml = docx_document_xml(&fs::read(&word).unwrap());
    assert!(!xml.contains(OUTSIDE) && !xml.contains(HIDDEN_ITEM) && !xml.contains(HIDDEN_SERVICE));
    check_word_tables(&xml);

    let csv = dir.join("invoice-aligned.csv");
    let summary = export::export_tables_to_csv(
        state.clone(),
        id.clone(),
        Some(vec![0, 1, 2, 3]),
        path_string(&csv),
    )
    .unwrap();
    assert_eq!(
        (summary.page_count, summary.table_count, summary.row_count),
        (4, 4, 20)
    );
    assert!(summary.best_effort && summary.pages_without_tables.is_empty());
    let mut expected = vec![CSV_HEADER.to_owned()];
    for page in 1..=4 {
        append_rows(&mut expected, page, 1, &INVOICE);
    }
    assert_csv(&csv, &expected);

    check_missing_pages(&state, &id, &dir);
    check_mixed_page(&state, &id, &dir);
    assert!(fs::read(&source).unwrap() == original);
    file::close_document(state, id).unwrap();
    fs::remove_dir_all(dir).unwrap();
}

fn check_missing_pages(state: &tauri::State<'_, AppState>, id: &str, dir: &Path) {
    let prose = dir.join("invoice-prose.csv");
    let summary =
        export::export_tables_to_csv(state.clone(), id.into(), Some(vec![4]), path_string(&prose))
            .unwrap();
    assert_eq!(
        (summary.page_count, summary.table_count, summary.row_count),
        (1, 0, 0)
    );
    assert_eq!(summary.pages_without_tables, [5]);
    assert!(fs::read_to_string(prose).unwrap().trim() == "page,table,row");

    // Include a real invoice, prose, a blank, and a hidden invoice, with missing
    // pages supplied out of order and one repeated. The mixed table page is unselected.
    let selected = vec![7, 4, 0, 6, 4];
    let default = dir.join("invoice-default.csv");
    let summary = export::export_tables_to_csv(
        state.clone(),
        id.into(),
        Some(selected.clone()),
        path_string(&default),
    )
    .unwrap();
    assert_eq!(
        (summary.page_count, summary.table_count, summary.row_count),
        (4, 1, 5)
    );
    assert_eq!(summary.pages_without_tables, [5, 7, 8]);
    let mut expected = vec![CSV_HEADER.to_owned()];
    append_rows(&mut expected, 1, 1, &INVOICE);
    assert_csv(&default, &expected);

    let included = dir.join("invoice-opt-in.csv");
    let summary = export::export_tables_to_csv_with_options(
        state.clone(),
        id.into(),
        Some(selected),
        path_string(&included),
        true,
    )
    .unwrap();
    assert_eq!(
        (summary.page_count, summary.table_count, summary.row_count),
        (4, 2, 10)
    );
    assert_eq!(summary.pages_without_tables, [5, 7]);
    let mut hidden = INVOICE;
    hidden[1][0] = HIDDEN_ITEM;
    append_rows(&mut expected, 8, 1, &hidden);
    assert_csv(&included, &expected);
}

fn check_mixed_page(state: &tauri::State<'_, AppState>, id: &str, dir: &Path) {
    let csv = dir.join("invoice-mixed.csv");
    let summary =
        export::export_tables_to_csv(state.clone(), id.into(), Some(vec![5]), path_string(&csv))
            .unwrap();
    assert_eq!(
        (summary.page_count, summary.table_count, summary.row_count),
        (1, 2, 7)
    );
    assert!(summary.pages_without_tables.is_empty());
    let mut expected = vec![CSV_HEADER.to_owned()];
    append_rows(&mut expected, 6, 1, &INVOICE);
    append_rows(&mut expected, 6, 2, &DELIMITED);
    assert_csv(&csv, &expected);

    let included = dir.join("invoice-mixed-opt-in.csv");
    let summary = export::export_tables_to_csv_with_options(
        state.clone(),
        id.into(),
        Some(vec![5]),
        path_string(&included),
        true,
    )
    .unwrap();
    assert_eq!(
        (summary.page_count, summary.table_count, summary.row_count),
        (1, 3, 9)
    );
    assert!(summary.pages_without_tables.is_empty());
    append_rows(&mut expected, 6, 3, &HIDDEN_DELIMITED);
    assert_csv(&included, &expected);
}

fn append_rows(lines: &mut Vec<String>, page: u32, table: u32, cells: &[[&str; 3]]) {
    for (index, row) in cells.iter().enumerate() {
        let [item, quantity, amount] = row;
        let amount = if amount.contains(',') {
            format!("\"{amount}\"")
        } else {
            amount.to_string()
        };
        lines.push(format!(
            "{page},{table},{},{item},{quantity},{amount}",
            index + 1
        ));
    }
}

fn assert_csv(path: &Path, expected: &[String]) {
    let content = fs::read_to_string(path).unwrap();
    assert!(!content.contains(OUTSIDE));
    assert_eq!(
        content.lines().collect::<Vec<_>>(),
        expected.iter().map(String::as_str).collect::<Vec<_>>()
    );
}

fn check_word_tables(xml: &str) {
    let blocks = regex::Regex::new(r"(?s)<w:tbl>.*?</w:tbl>|<w:p>.*?</w:p>").unwrap();
    let rows = regex::Regex::new(r"(?s)<w:tr>(.*?)</w:tr>").unwrap();
    let cells = regex::Regex::new(r"(?s)<w:tc>(.*?)</w:tc>").unwrap();
    let mut invoice_pages = Vec::new();
    let mut page = 1;
    for block in blocks.find_iter(xml).map(|block| block.as_str()) {
        if block.contains("<w:pageBreakBefore/>") {
            page += 1;
        }
        if !block.starts_with("<w:tbl>") || page == 6 {
            continue;
        }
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
        invoice_pages.push(page);
    }
    assert_eq!(invoice_pages, [1, 2, 3, 4]);
}

fn write_invoice_fixture(path: &Path) {
    let mut pdf = LopdfDocument::with_version("1.5");
    let root = pdf.new_object_id();
    let font = pdf.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding",
    });
    let mut sheets: Vec<_> = [0, 90, 180, 270]
        .into_iter()
        .map(|angle| (angle, invoice_sheet(false)))
        .collect();
    sheets.extend([
        (0, prose_sheet()),
        (90, mixed_sheet()),
        (0, Vec::new()),
        (270, invoice_sheet(true)),
    ]);
    let mut kids = Vec::new();
    for (angle, mut body) in sheets {
        let group = pdf.new_object_id();
        let mut operations = vec![
            Operation::new("q", vec![]),
            Operation::new("cm", inverse(angle)),
        ];
        operations.append(&mut body);
        operations.push(Operation::new("Q", vec![]));
        let page = add_page(&mut pdf, group, operations);
        add_group(
            &mut pdf,
            root,
            group,
            angle,
            vec![page],
            dictionary! { "Font" => dictionary! { "F1" => font } },
        );
        kids.push(Object::Reference(group));
    }
    let count = kids.len() as i32;
    pdf.objects.insert(
        root,
        Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count }),
    );
    let catalog = pdf.add_object(dictionary! { "Type" => "Catalog", "Pages" => root });
    pdf.trailer.set("Root", catalog);
    pdf.save(path).unwrap();
}

fn invoice_sheet(hidden: bool) -> Vec<Operation> {
    let mut ops = Vec::new();
    if hidden {
        add_hidden(
            &mut ops,
            3,
            30,
            644,
            "Arkiverad faktura / Archived invoice 00042",
        );
    } else {
        add_text(&mut ops, 24, 30, 644, b"Faktura / Invoice 00042");
    }
    for (index, row) in INVOICE_PDF.into_iter().enumerate() {
        let y = 580 - index as i32 * 22;
        for (column, (x, text)) in [30, 205, 350].into_iter().zip(row).enumerate() {
            if hidden {
                let text = if index == 1 && column == 0 {
                    HIDDEN_ITEM.as_bytes()
                } else {
                    text
                };
                add_hidden(&mut ops, 3, x, y, text);
            } else {
                add_text(&mut ops, 12, x, y, text);
            }
        }
    }
    if !hidden {
        add_text(&mut ops, 12, 30, 410, b"Belopp i SEK / Amounts in SEK");
    }
    add_hidden(&mut ops, 3, 30, 706, "BORTKLIPPT TABELLRAD | 999 | 9,00");
    ops
}

fn prose_sheet() -> Vec<Operation> {
    let mut ops = Vec::new();
    add_text(&mut ops, 24, 30, 644, b"Leveransnotering / Delivery notes");
    for (index, (left, right)) in [
        (
            b"Materialet levereras separat".as_slice(),
            b"Keep the packaging for returns".as_slice(),
        ),
        (
            b"Spara underlaget f\xf6r arkivet",
            b"Check the contents before filing",
        ),
        (
            b"Kontakta kundtj\xe4nst vid fr\xe5gor",
            b"See the enclosed delivery note",
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let y = 578 - index as i32 * 36;
        add_text(&mut ops, 12, 30, y, left);
        add_text(&mut ops, 12, 300, y, right);
    }
    ops
}

fn mixed_sheet() -> Vec<Operation> {
    let mut ops = invoice_sheet(false);
    add_text(&mut ops, 18, 30, 290, b"Service notes");
    add_text(
        &mut ops,
        12,
        30,
        240,
        b"Tj\xe4nst / Service | Antal / Qty | Belopp / Amount",
    );
    add_text(&mut ops, 12, 30, 218, b"Arkivsk\xe5p | 007 | 19,90");
    add_text(&mut ops, 12, 30, 174, b"Archival notes");
    for (index, row) in HIDDEN_DELIMITED.iter().enumerate() {
        add_hidden(&mut ops, 3, 30, 126 - index as i32 * 22, row.join(" | "));
    }
    ops
}
