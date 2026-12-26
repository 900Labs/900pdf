use super::*;
use image::{codecs::jpeg::JpegEncoder, ImageFormat, Rgb, RgbImage};

const JPEG_METADATA: &[u8] = b"Original JPEG comment for the fixture only";
const PDF_METADATA: &[u8] = b"Original PDF title for the fixture only";
const IMAGE_METADATA: &[u8] = b"OriginalFixtureImageName";
const LOGO: [[[u8; 3]; 2]; 2] = [
    [[220, 30, 30], [244, 220, 35]],
    [[30, 60, 220], [35, 220, 225]],
];
const FIGURE: [[u8; 3]; 2] = [[246, 116, 24], [16, 157, 122]];
const TABLE: [[&str; 3]; 4] = [
    ["Item", "Region", "Count"],
    ["Résumé", "Ångström", "12"],
    ["Paper & ink", "<North>", "7"],
    ["Folder", "South", "3"],
];

type Placement = (&'static str, [i32; 4]);
type Words = (i32, i32, i32, &'static [u8]);
type Sheet = (&'static [Placement], &'static [Words]);
const PICTURE_PAGES: &[Sheet] = &[
    (
        &[
            // Paint figure first even though the logo is above it.
            ("Figure", [72, 438, 208, 100]),
            ("Logo", [72, 606, 120, 54]),
            ("Hidden", [390, 751, 120, 28]),
        ],
        &[
            (24, 72, 700, b"Illustrated sample"),
            (12, 72, 574, b"Paragraph before the figure."),
            (12, 72, 404, b"Paragraph after the figure."),
            (12, 72, 351, b"Item"),
            (12, 220, 351, b"Region"),
            (12, 374, 351, b"Count"),
            (12, 72, 331, b"R\xe9sum\xe9"),
            (12, 220, 331, b"\xc5ngstr\xf6m"),
            (12, 374, 331, b"12"),
            (12, 72, 311, b"Paper & ink"),
            (12, 220, 311, b"<North>"),
            (12, 374, 311, b"7"),
            (12, 72, 291, b"Folder"),
            (12, 220, 291, b"South"),
            (12, 374, 291, b"3"),
            (12, 72, 248, b"Table tail stays editable."),
        ],
    ),
    (
        &[("Background", [41, 46, 530, 693])],
        &[
            (24, 72, 700, b"Background check"),
            (12, 72, 640, b"Background paragraph stays editable."),
        ],
    ),
    (
        &[
            ("Overlap", [72, 590, 130, 60]),
            ("Partial", [516, 460, 86, 54]),
            ("Hidden", [72, 752, 120, 36]),
        ],
        &[
            (24, 72, 700, b"Overlap and crop check"),
            (12, 85, 620, b"Text stays over artwork."),
            (12, 72, 428, b"Excluded artwork leaves this paragraph."),
        ],
    ),
];
const LEADING_PICTURE_PAGES: &[Sheet] = &[
    (&[], &[(12, 72, 705, b"Leading picture test begins.")]),
    (
        &[("Logo", [72, 606, 120, 54])],
        &[(12, 72, 574, b"Caption stays editable.")],
    ),
];

pub(super) fn run(state: tauri::State<'_, AppState>, dir: &Path) {
    let export = |source: &Path, output: &Path, sheets: &[Sheet], expected_pictures| {
        let jpeg = write_fixture(source, sheets);
        let original = fs::read(source).unwrap();
        assert!(
            contains(&original, &jpeg)
                && contains(&original, PDF_METADATA)
                && contains(&original, IMAGE_METADATA)
        );
        let opened = file::open_file(state.clone(), path_string(source), None).unwrap();
        let result =
            export::export_pdf_to_docx(state.clone(), opened.doc_id.clone(), path_string(output))
                .unwrap();
        assert!(result.supported, "{}", result.reason);
        assert_eq!(result.output_path, Some(path_string(output)));
        assert_eq!(result.page_count, sheets.len() as u32);
        assert_eq!(result.pages_without_text, 0);
        assert_eq!(result.picture_count, expected_pictures);
        assert_eq!(fs::read(source).unwrap(), original);
        file::close_document(state.clone(), opened.doc_id).unwrap();
        let docx = fs::read(output).unwrap();
        let dimensions = check_media(&docx, expected_pictures, &jpeg);
        page_blocks(&docx_document_xml(&docx), &dimensions)
    };

    let pages = export(
        &dir.join("docx-pictures-source.pdf"),
        &dir.join("docx-pictures.docx"),
        PICTURE_PAGES,
        2,
    );
    assert_eq!(
        pages,
        [
            vec![
                "Illustrated sample",
                "Picture 1",
                "Paragraph before the figure.",
                "Picture 2",
                "Paragraph after the figure.",
                "Table",
                "Table tail stays editable."
            ],
            vec!["Background check", "Background paragraph stays editable."],
            vec![
                "Overlap and crop check",
                "Text stays over artwork.",
                "Excluded artwork leaves this paragraph."
            ],
        ]
    );

    let leading = export(
        &dir.join("docx-picture-leading-source.pdf"),
        &dir.join("docx-picture-leading.docx"),
        LEADING_PICTURE_PAGES,
        1,
    );
    assert_eq!(
        leading,
        [
            vec!["Leading picture test begins."],
            vec!["Picture 1", "Caption stays editable."]
        ]
    );
}

fn check_media(docx: &[u8], picture_count: u32, jpeg: &[u8]) -> Vec<(u32, u32)> {
    let mut archive = zip::ZipArchive::new(Cursor::new(docx)).unwrap();
    let expected_names: Vec<_> = (1..=picture_count)
        .map(|index| format!("word/media/image{index}.png"))
        .collect();
    let mut media_names: Vec<_> = archive
        .file_names()
        .map(|name| name.unwrap().into_owned())
        .filter(|name| name.starts_with("word/media/"))
        .collect();
    media_names.sort();
    assert_eq!(media_names, expected_names);
    for index in 0..archive.len() {
        let mut part = archive.by_index(index).unwrap();
        let mut data = Vec::new();
        part.read_to_end(&mut data).unwrap();
        for marker in [JPEG_METADATA, PDF_METADATA, IMAGE_METADATA, jpeg] {
            assert!(
                !contains(&data, marker),
                "source data leaked into {}",
                part.name().unwrap()
            );
        }
    }

    let mut relationships = String::new();
    archive
        .by_name("word/_rels/document.xml.rels")
        .unwrap()
        .read_to_string(&mut relationships)
        .unwrap();
    let tags = regex::Regex::new(r"<Relationship\b[^>]*>").unwrap();
    let image_relationships: Vec<_> = tags
        .find_iter(&relationships)
        .map(|tag| tag.as_str())
        .filter(|tag| tag.contains("/relationships/image"))
        .collect();
    assert_eq!(image_relationships.len(), picture_count as usize);
    assert!(!relationships.contains("TargetMode=\"External\""));

    expected_names
        .iter()
        .enumerate()
        .map(|(index, name)| {
            let tag = image_relationships[index];
            assert!(tag.contains(&format!("Id=\"rId{}\"", index + 2)));
            assert!(tag.contains(&format!("Target=\"media/image{}.png\"", index + 1)));
            let mut png = Vec::new();
            archive
                .by_name(name)
                .unwrap()
                .read_to_end(&mut png)
                .unwrap();
            check_png_chunks(&png);
            let decoded = image::load_from_memory_with_format(&png, ImageFormat::Png).unwrap();
            assert!(
                decoded.to_rgba8().pixels().all(|pixel| {
                    let [r, g, b, a] = pixel.0;
                    a == 255 && r.max(g).max(b) > 96 && r.min(g).min(b) < 244
                }),
                "the opaque synthetic artwork must not include surrounding white space or dark text"
            );
            let image = decoded.into_rgb8();
            let (width, height) = image.dimensions();
            assert!(width >= 60 && height >= 32);
            if index == 0 {
                for (row, colors) in LOGO.into_iter().enumerate() {
                    for (column, color) in colors.into_iter().enumerate() {
                        check_sample(
                            &image,
                            (column as u32 * 2 + 1) * width / 4,
                            (row as u32 * 2 + 1) * height / 4,
                            color,
                            12,
                        );
                    }
                }
            } else {
                for (column, color) in FIGURE.into_iter().enumerate() {
                    check_sample(
                        &image,
                        (column as u32 * 2 + 1) * width / 4,
                        height / 2,
                        color,
                        5,
                    );
                }
            }
            (width, height)
        })
        .collect()
}

fn page_blocks(xml: &str, dimensions: &[(u32, u32)]) -> Vec<Vec<String>> {
    let blocks = regex::Regex::new(r"(?s)<w:tbl>.*?</w:tbl>|<w:p>.*?</w:p>").unwrap();
    let rows = regex::Regex::new(r"(?s)<w:tr>.*?</w:tr>").unwrap();
    let extent = regex::Regex::new(r#"<wp:extent cx="([0-9]+)" cy="([0-9]+)""#).unwrap();
    let mut pages = vec![vec![]];
    let mut picture = 0;
    for block in blocks.find_iter(xml).map(|block| block.as_str()) {
        if block.starts_with("<w:tbl>") {
            let cells: Vec<Vec<_>> = rows
                .find_iter(block)
                .map(|row| {
                    paragraphs_from_xml(row.as_str())
                        .into_iter()
                        .map(|(_, _, text)| text)
                        .collect()
                })
                .collect();
            assert_eq!(cells, TABLE);
            pages.last_mut().unwrap().push("Table".into());
            continue;
        }
        let paragraphs = paragraphs_from_xml(block);
        let [(_, page_break, text)] = paragraphs.as_slice() else {
            panic!("expected a single Word paragraph")
        };
        if *page_break {
            pages.push(vec![]);
        }
        if block.contains("<wp:inline") {
            if pages.len() > 1 && pages.last().is_some_and(Vec::is_empty) {
                assert!(
                    *page_break,
                    "a leading picture should carry its own page break"
                );
            }
            let (width, height) = dimensions[picture];
            let expected_points = [120., 208.][picture];
            let extent = extent.captures(block).unwrap();
            let cx = extent[1].parse::<f64>().unwrap();
            let cy = extent[2].parse::<f64>().unwrap();
            assert!((cx / cy - f64::from(width) / f64::from(height)).abs() < 0.02);
            assert!((cx / 12_700. - expected_points).abs() <= 4.);
            assert!(block.contains(&format!("r:embed=\"rId{}\"", picture + 2)));
            assert!(text.is_empty());
            picture += 1;
            pages.last_mut().unwrap().push(format!("Picture {picture}"));
        } else if !text.is_empty() {
            pages.last_mut().unwrap().push(text.clone());
        }
    }
    assert_eq!(picture, dimensions.len());
    assert!(!xml.contains("<wp:anchor"));
    pages
}

fn check_png_chunks(png: &[u8]) {
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
    let mut next = 8;
    while next < png.len() {
        let payload = u32::from_be_bytes(png[next..next + 4].try_into().unwrap()) as usize;
        let chunk = &png[next + 4..next + 8];
        assert!(!matches!(
            chunk,
            b"tEXt" | b"zTXt" | b"iTXt" | b"eXIf" | b"iCCP"
        ));
        next += 12 + payload;
    }
    assert_eq!(next, png.len());
}

fn check_sample(image: &RgbImage, x: u32, y: u32, expected: [u8; 3], tolerance: u8) {
    let actual = image.get_pixel(x, y).0;
    assert!(
        actual
            .into_iter()
            .zip(expected)
            .all(|(value, want)| value.abs_diff(want) <= tolerance),
        "pixel ({x}, {y}): expected {expected:?}, got {actual:?}"
    );
}

fn contains(bytes: &[u8], needle: &[u8]) -> bool {
    bytes.windows(needle.len()).any(|window| window == needle)
}

fn write_fixture(path: &Path, sheets: &[Sheet]) -> Vec<u8> {
    let mut pdf = LopdfDocument::with_version("1.5");
    let root = pdf.new_object_id();
    let font = pdf.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding",
    });
    let logo = RgbImage::from_fn(80, 36, |x, y| {
        Rgb(LOGO[(y / 18) as usize][(x / 40) as usize])
    });
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, 100)
        .encode_image(&logo)
        .unwrap();
    let comment_length = (JPEG_METADATA.len() as u16 + 2).to_be_bytes();
    jpeg.splice(
        2..2,
        [0xff, 0xfe, comment_length[0], comment_length[1]]
            .into_iter()
            .chain(JPEG_METADATA.iter().copied()),
    );
    let logo = image_object(&mut pdf, logo, Some(&jpeg));
    let figure = image_object(
        &mut pdf,
        RgbImage::from_fn(104, 50, |x, _| Rgb(FIGURE[usize::from(x >= 52)])),
        None,
    );
    let background = image_object(
        &mut pdf,
        RgbImage::from_pixel(50, 50, Rgb([248, 247, 216])),
        None,
    );
    let overlap = image_object(
        &mut pdf,
        RgbImage::from_pixel(48, 24, Rgb([197, 15, 188])),
        None,
    );
    let partial = image_object(
        &mut pdf,
        RgbImage::from_fn(48, 30, |x, _| {
            Rgb(if x < 32 {
                [180, 59, 196]
            } else {
                [255, 91, 29]
            })
        }),
        None,
    );
    let hidden = image_object(
        &mut pdf,
        RgbImage::from_pixel(42, 16, Rgb([73, 255, 24])),
        None,
    );

    let mut kids = Vec::new();
    for (placements, words) in sheets {
        let mut operations = Vec::new();
        for &(name, [x, y, width, height]) in *placements {
            operations.extend([
                Operation::new("q", vec![]),
                Operation::new(
                    "cm",
                    vec![
                        width.into(),
                        0.into(),
                        0.into(),
                        height.into(),
                        x.into(),
                        y.into(),
                    ],
                ),
                Operation::new("Do", vec![Object::Name(name.as_bytes().to_vec())]),
                Operation::new("Q", vec![]),
            ]);
        }
        for &(size, x, y, text) in *words {
            operations.extend([
                Operation::new("BT", vec![]),
                Operation::new("Tf", vec![Object::Name(b"F1".to_vec()), size.into()]),
                Operation::new("Td", vec![x.into(), y.into()]),
                Operation::new("Tj", vec![Object::string_literal(text)]),
                Operation::new("ET", vec![]),
            ]);
        }
        let contents = pdf.add_object(Stream::new(
            Dictionary::new(),
            Content { operations }.encode().unwrap(),
        ));
        let page = pdf
            .add_object(dictionary! { "Type" => "Page", "Parent" => root, "Contents" => contents });
        kids.push(Object::Reference(page));
    }
    pdf.objects.insert(root, Object::Dictionary(dictionary! {
        "Type" => "Pages", "Kids" => kids, "Count" => sheets.len() as i64,
        "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
        "CropBox" => vec![40.into(), 45.into(), 572.into(), 740.into()],
        "Resources" => dictionary! { "Font" => dictionary! { "F1" => font }, "XObject" => dictionary! {
            "Logo" => logo, "Figure" => figure, "Background" => background, "Overlap" => overlap, "Partial" => partial, "Hidden" => hidden,
        } },
    }));
    let catalog = pdf.add_object(dictionary! { "Type" => "Catalog", "Pages" => root });
    let info = pdf.add_object(dictionary! { "Title" => Object::string_literal(PDF_METADATA) });
    pdf.trailer.set("Root", catalog);
    pdf.trailer.set("Info", info);
    pdf.save(path).unwrap();
    jpeg
}

fn image_object(pdf: &mut LopdfDocument, image: RgbImage, jpeg: Option<&[u8]>) -> lopdf::ObjectId {
    let mut image_dict = dictionary! {
        "Type" => "XObject", "Subtype" => "Image", "ColorSpace" => "DeviceRGB",
        "Width" => i64::from(image.width()), "Height" => i64::from(image.height()),
        "BitsPerComponent" => 8, "Interpolate" => false,
        "Name" => Object::Name(IMAGE_METADATA.to_vec()),
    };
    if jpeg.is_some() {
        image_dict.set("Filter", "DCTDecode");
    }
    pdf.add_object(Stream::new(
        image_dict,
        jpeg.map_or_else(|| image.into_raw(), <[u8]>::to_vec),
    ))
}
