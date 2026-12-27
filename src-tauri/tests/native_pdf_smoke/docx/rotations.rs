use super::*;

const ANGLES: [i32; 4] = [0, 90, 180, 270];
const DISPLAY: (i32, i32) = (510, 690);
const CROP_ORIGIN: (i32, i32) = (43, 47);
const LEFT: [&str; 3] = ["ALPHA LEFT", "BRAVO LEFT", "CHARLIE LEFT"];
const RIGHT: [&str; 3] = ["DELTA RIGHT", "ECHO RIGHT", "FOXTROT RIGHT"];
const CELLS: [[&str; 3]; 4] = [
    ["Item", "Region", "Count"],
    ["Résumé", "Ångström", "12"],
    ["Paper & ink", "<North>", "7"],
    ["Folder", "South", "3"],
];
const SIDEWAYS: [&str; 9] = [
    "SIDE ONE",
    "SIDE TWO",
    "SIDE THREE",
    "SIDE FOUR",
    "SIDE FIVE",
    "SIDE SIX",
    "SIDE SEVEN",
    "SIDE EIGHT",
    "SIDE NINE",
];
const COLORS: [[[u8; 3]; 2]; 2] = [
    [[220, 30, 30], [244, 220, 35]],
    [[30, 60, 220], [35, 220, 225]],
];
const FORBIDDEN: [&str; 4] = [
    "ROTATEDHIDDENMARKER",
    "ROTATEDCROPMARKER",
    "ROTATEDCLIPMARKER",
    "ROTATEDCROSSMARKER",
];

#[test]
fn native_word_export_preserves_displayed_rotations() {
    let dir = unique_temp_dir();
    fs::create_dir_all(&dir).unwrap();
    let source = dir.join("docx-rotations-source.pdf");
    let output = dir.join("docx-rotations.docx");
    write_rotation_fixture(&source);
    let original = fs::read(&source).unwrap();
    for marker in FORBIDDEN {
        assert!(original
            .windows(marker.len())
            .any(|bytes| bytes == marker.as_bytes()));
    }

    let app = build_fixture_app(&dir);
    let state = app.state::<AppState>();
    let opened = file::open_file(state.clone(), path_string(&source), None).unwrap();
    assert_eq!(opened.page_count, 13);
    for page in 0..opened.page_count {
        let dimensions =
            render::get_page_dimensions(state.clone(), opened.doc_id.clone(), page).unwrap();
        assert_eq!(
            (dimensions.width, dimensions.height),
            (DISPLAY.0 as f32, DISPLAY.1 as f32)
        );
    }
    let sideways = search::extract_page_text(state.clone(), opened.doc_id.clone(), 12).unwrap();
    let result =
        export::export_pdf_to_docx(state.clone(), opened.doc_id.clone(), path_string(&output))
            .unwrap();
    assert!(result.supported, "{}", result.reason);
    assert_eq!(result.output_path, Some(path_string(&output)));
    assert_eq!(result.page_count, 13);
    assert_eq!(result.pages_without_text, 0);
    assert_eq!(result.picture_count, 4);
    assert!(fs::read(&source).unwrap() == original);
    file::close_document(state, opened.doc_id).unwrap();

    let docx = fs::read(&output).unwrap();
    visibility::assert_package_excludes(&docx, &FORBIDDEN);
    check_pages(&docx, &sideways);
    check_images(&docx);
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    check_independently(&dir);
    fs::remove_dir_all(dir).unwrap();
}

fn check_pages(docx: &[u8], sideways_source: &str) {
    let pages = page_texts(docx);
    assert_eq!(pages.len(), 13);
    for (index, angle) in ANGLES.into_iter().enumerate() {
        let first = index * 3;
        assert_eq!(
            pages[first]
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" "),
            format!(
                "Displayed columns {angle} {} {} End columns {angle}",
                LEFT.join(" "),
                RIGHT.join(" ")
            )
        );
        assert_eq!(
            pages[first + 1]
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" "),
            format!(
                "Displayed table {angle} {} Table notes {angle}.",
                CELLS
                    .iter()
                    .flatten()
                    .copied()
                    .collect::<Vec<_>>()
                    .join(" ")
            )
        );
        assert_eq!(
            pages[first + 2]
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" "),
            format!("Displayed picture {angle} Text above picture. Text below picture.")
        );
    }
    assert!(pages[12].contains("Sideways fallback"));
    assert_eq!(
        pages[12].split_whitespace().collect::<Vec<_>>(),
        sideways_source.split_whitespace().collect::<Vec<_>>()
    );
    for marker in SIDEWAYS {
        assert_eq!(
            pages[12].matches(marker).count(),
            1,
            "Missing or repeated fallback label {marker}"
        );
    }

    let xml = docx_document_xml(docx);
    let blocks = regex::Regex::new(r"(?s)<w:tbl>.*?</w:tbl>|<w:p>.*?</w:p>").unwrap();
    let rows = regex::Regex::new(r"(?s)<w:tr>(.*?)</w:tr>").unwrap();
    let cells = regex::Regex::new(r"(?s)<w:tc>(.*?)</w:tc>").unwrap();
    let mut table_pages = Vec::new();
    let mut figure_pages = Vec::new();
    let mut titles = Vec::new();
    let mut page = 1;
    for block in blocks.find_iter(&xml).map(|block| block.as_str()) {
        if block.contains("<w:pageBreakBefore/>") {
            page += 1;
        }
        if block.contains("<wp:inline") {
            figure_pages.push(page);
        }
        if page <= 12 && block.starts_with("<w:p>") {
            titles.extend(
                paragraphs_from_xml(block)
                    .into_iter()
                    .filter_map(|(heading, _, text)| heading.then_some((page, text))),
            );
        }
        if block.starts_with("<w:tbl>") {
            table_pages.push(page);
            let contents: Vec<Vec<_>> = rows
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
            assert_eq!(contents, CELLS);
        }
    }
    assert_eq!(table_pages, [2, 5, 8, 11]);
    assert_eq!(figure_pages, [3, 6, 9, 12]);
    let expected_titles: Vec<_> = ANGLES
        .into_iter()
        .flat_map(|angle| {
            ["columns", "table", "picture"].map(move |kind| format!("Displayed {kind} {angle}"))
        })
        .enumerate()
        .map(|(index, text)| (index + 1, text))
        .collect();
    assert_eq!(titles, expected_titles);
}

fn check_images(docx: &[u8]) {
    let mut archive = zip::ZipArchive::new(Cursor::new(docx)).unwrap();
    for (index, angle) in ANGLES.into_iter().enumerate() {
        let mut png = Vec::new();
        archive
            .by_name(&format!("word/media/image{}.png", index + 1))
            .unwrap()
            .read_to_end(&mut png)
            .unwrap();
        let image = image::load_from_memory_with_format(&png, ImageFormat::Png)
            .unwrap()
            .to_rgb8();
        let (width, height) = image.dimensions();
        assert!(width > 100 && height > 50);
        assert!(
            (width as f64 / height as f64 - 132. / 72.).abs() < 0.06,
            "Picture aspect changed at {angle}°"
        );
        for (row, colors) in COLORS.iter().enumerate() {
            for (column, expected) in colors.iter().enumerate() {
                let pixel = image
                    .get_pixel(
                        width * (1 + 2 * column as u32) / 4,
                        height * (1 + 2 * row as u32) / 4,
                    )
                    .0;
                assert!(pixel.iter().zip(expected).all(|(actual, wanted)| actual.abs_diff(*wanted) <= 8),
                    "Picture quadrant ({row}, {column}) at {angle}° changed from {expected:?} to {pixel:?}");
            }
        }
    }
}

fn write_rotation_fixture(path: &Path) {
    let mut pdf = LopdfDocument::with_version("1.5");
    let root = pdf.new_object_id();
    let font = pdf.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding",
    });
    let image = pdf.add_object(picture_stream());
    let mut groups = Vec::new();
    for angle in ANGLES {
        let group = pdf.new_object_id();
        let sheets = [
            column_sheet(angle),
            table_sheet(angle),
            picture_sheet(angle),
        ];
        let pages: Vec<_> = sheets
            .into_iter()
            .map(|mut content| {
                let mut display = vec![
                    Operation::new("q", vec![]),
                    Operation::new("cm", inverse(angle)),
                ];
                display.append(&mut content);
                display.push(Operation::new("Q", vec![]));
                add_page(&mut pdf, group, display)
            })
            .collect();
        let resources = dictionary! { "Font" => dictionary! { "F1" => font }, "XObject" => dictionary! { "Figure" => image } };
        add_group(&mut pdf, root, group, angle, pages, resources);
        groups.push(Object::Reference(group));
    }
    let group = pdf.new_object_id();
    let fallback = add_page(&mut pdf, group, sideways_sheet());
    add_group(
        &mut pdf,
        root,
        group,
        90,
        vec![fallback],
        dictionary! { "Font" => dictionary! { "F1" => font } },
    );
    groups.push(Object::Reference(group));
    pdf.objects.insert(
        root,
        Object::Dictionary(dictionary! { "Type" => "Pages", "Kids" => groups, "Count" => 13 }),
    );
    let catalog = pdf.add_object(dictionary! { "Type" => "Catalog", "Pages" => root });
    pdf.trailer.set("Root", catalog);
    pdf.save(path).unwrap();
}

pub(super) fn add_page(
    pdf: &mut LopdfDocument,
    parent: lopdf::ObjectId,
    operations: Vec<Operation>,
) -> Object {
    let stream = pdf.add_object(Stream::new(
        Dictionary::new(),
        Content { operations }.encode().unwrap(),
    ));
    Object::Reference(
        pdf.add_object(dictionary! { "Type" => "Page", "Parent" => parent, "Contents" => stream }),
    )
}

pub(super) fn add_group(
    pdf: &mut LopdfDocument,
    root: lopdf::ObjectId,
    id: lopdf::ObjectId,
    angle: i32,
    kids: Vec<Object>,
    resources: Dictionary,
) {
    let (left, bottom, right, top) = crop(angle);
    let count = kids.len() as i32;
    pdf.objects.insert(id, Object::Dictionary(dictionary! {
        "Type" => "Pages", "Parent" => root, "Kids" => kids, "Count" => count, "Rotate" => angle,
        "MediaBox" => vec![0.into(), 0.into(), (right + 53).into(), (top + 59).into()],
        "CropBox" => vec![left.into(), bottom.into(), right.into(), top.into()], "Resources" => resources,
    }));
}

fn crop(angle: i32) -> (i32, i32, i32, i32) {
    let (left, bottom) = CROP_ORIGIN;
    let (width, height) = if angle % 180 == 0 {
        DISPLAY
    } else {
        (DISPLAY.1, DISPLAY.0)
    };
    (left, bottom, left + width, bottom + height)
}

pub(super) fn inverse(angle: i32) -> Vec<Object> {
    let (left, bottom, right, top) = crop(angle);
    let values = match angle {
        0 => [1, 0, 0, 1, left, bottom],
        90 => [0, 1, -1, 0, right, bottom],
        180 => [-1, 0, 0, -1, right, top],
        270 => [0, -1, 1, 0, left, top],
        _ => unreachable!(),
    };
    values.into_iter().map(Object::from).collect()
}

pub(super) fn add_text(ops: &mut Vec<Operation>, size: i32, x: i32, y: i32, bytes: &[u8]) {
    ops.extend([
        Operation::new("BT", vec![]),
        Operation::new("Tf", vec![Object::Name(b"F1".to_vec()), size.into()]),
        Operation::new("Td", vec![x.into(), y.into()]),
        Operation::new("Tj", vec![Object::string_literal(bytes)]),
        Operation::new("ET", vec![]),
    ]);
}

pub(super) fn add_hidden(
    ops: &mut Vec<Operation>,
    mode: i32,
    x: i32,
    y: i32,
    text: impl AsRef<[u8]>,
) {
    ops.push(Operation::new("q", vec![]));
    let next = ops.len();
    add_text(ops, 12, x, y, text.as_ref());
    ops.insert(next + 1, Operation::new("Tr", vec![mode.into()]));
    ops.push(Operation::new("Q", vec![]));
}

fn column_sheet(angle: i32) -> Vec<Operation> {
    let mut ops = Vec::new();
    add_text(
        &mut ops,
        24,
        126,
        638,
        format!("Displayed columns {angle}").as_bytes(),
    );
    for (index, (left, right)) in LEFT.into_iter().zip(RIGHT).enumerate() {
        let y = 578 - index as i32 * 31;
        add_text(&mut ops, 12, 30, y, left.as_bytes());
        add_text(&mut ops, 12, 300, y, right.as_bytes());
    }
    add_text(
        &mut ops,
        12,
        177,
        82,
        format!("End columns {angle}").as_bytes(),
    );
    add_hidden(&mut ops, 3, 30, 340, FORBIDDEN[0]);
    add_text(&mut ops, 12, 30, 704, FORBIDDEN[1].as_bytes());
    add_hidden(&mut ops, 7, 32, 252, FORBIDDEN[2]);
    add_text(&mut ops, 12, 506, 355, FORBIDDEN[3].as_bytes());
    ops
}

fn table_sheet(angle: i32) -> Vec<Operation> {
    let mut ops = Vec::new();
    add_text(
        &mut ops,
        24,
        30,
        645,
        format!("Displayed table {angle}").as_bytes(),
    );
    let rows: [[&[u8]; 3]; 4] = [
        [b"Item", b"Region", b"Count"],
        [b"R\xe9sum\xe9", b"\xc5ngstr\xf6m", b"12"],
        [b"Paper & ink", b"<North>", b"7"],
        [b"Folder", b"South", b"3"],
    ];
    for (index, row) in rows.into_iter().enumerate() {
        for (x, bytes) in [30, 205, 350].into_iter().zip(row) {
            add_text(&mut ops, 12, x, 591 - index as i32 * 22, bytes);
        }
    }
    add_text(
        &mut ops,
        12,
        30,
        461,
        format!("Table notes {angle}.").as_bytes(),
    );
    ops
}

fn picture_sheet(angle: i32) -> Vec<Operation> {
    let mut ops = Vec::new();
    add_text(
        &mut ops,
        24,
        30,
        638,
        format!("Displayed picture {angle}").as_bytes(),
    );
    add_text(&mut ops, 13, 30, 574, b"Text above picture.");
    ops.extend([
        Operation::new("q", vec![]),
        Operation::new(
            "cm",
            [132, 0, 0, 72, 34, 450]
                .into_iter()
                .map(Object::from)
                .collect(),
        ),
        Operation::new("Do", vec![Object::Name(b"Figure".to_vec())]),
        Operation::new("Q", vec![]),
    ]);
    add_text(&mut ops, 13, 30, 407, b"Text below picture.");
    ops
}

fn sideways_sheet() -> Vec<Operation> {
    let mut ops = Vec::new();
    add_text(&mut ops, 24, 74, 490, b"Sideways fallback");
    for (index, label) in SIDEWAYS.into_iter().enumerate() {
        add_text(
            &mut ops,
            12,
            [74, 255, 454][index % 3],
            450 - index as i32 / 3 * 25,
            label.as_bytes(),
        );
    }
    ops
}

fn picture_stream() -> Stream {
    let (width, height) = (66, 36);
    let mut pixels = Vec::with_capacity(width * height * 3);
    for y in 0..height {
        for x in 0..width {
            pixels.extend_from_slice(&COLORS[y / (height / 2)][x / (width / 2)]);
        }
    }
    Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "Width" => width as i32, "Height" => height as i32,
            "BitsPerComponent" => 8, "ColorSpace" => "DeviceRGB",
        },
        pixels,
    )
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn check_independently(dir: &Path) {
    if std::env::var("NINEHUNDREDPDF_CHECK_OUTPUTS").as_deref() != Ok("1") {
        return;
    }
    let checker = Path::new(env!("CARGO_MANIFEST_DIR")).join("../scripts/qa/check_docx.py");
    let output = std::process::Command::new("python3")
        .arg("-B")
        .arg(checker)
        .arg("--rotations-only")
        .arg(dir)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "Independent rotated Word check failed\n{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    print!("{}", String::from_utf8_lossy(&output.stdout));
}
