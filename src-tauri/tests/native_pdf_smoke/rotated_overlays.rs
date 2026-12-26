use super::*;
use image::{Rgb, RgbImage};
use lopdf::{dictionary, Dictionary, Object, ObjectId, Stream};
use signatures::{
    BatesNumberingOptions, BatesPosition, FlattenAnnotation, FlattenAnnotationType, FlattenBounds,
    FlattenPlacement, FlattenPlacementKind as Kind, HeaderFooterOptions,
};

const ROTATIONS: [i64; 5] = [0, 90, 180, 270, 90];
const MEDIA: [i32; 4] = [10, 20, 390, 300];
const CROP: [i32; 4] = [40, 55, 350, 265];
const NEIGHBOR: &str = "KEEP OVERLAY";
const SIGNATURE: &str = "Démo Sign";
type Rect = [u32; 4];
const SIGN_IMAGE: Rect = [28, 152, 64, 32];
const SIGN_TEXT: Rect = [108, 152, 81, 34];
const INITIAL_TEXT: Rect = [28, 103, 54, 30];
const INITIAL_IMAGE: Rect = [28, 66, 34, 17];
const STAMP: Rect = [101, 102, 88, 32];
const WATERMARK: Rect = [63, 57, 124, 36];
const HIGHLIGHT: Rect = [24, 25, 66, 12];
const INK: Rect = [108, 18, 63, 19];
const QUADRANTS: [[[u8; 3]; 2]; 2] = [[[255, 0, 0], [255, 255, 0]], [[0, 0, 255], [0, 255, 255]]];

pub(super) fn run(state: tauri::State<'_, AppState>, dir: &Path) {
    let source = dir.join("rotated-overlays-source.pdf");
    let output = dir.join("rotated-overlays-flattened.pdf");
    write_fixture(&source);
    let original = fs::read(&source).unwrap();
    let id = open(&state, &source);
    let before = render_all(&state, &id);
    let placements = placements();
    let annotations = annotations();
    check_refusals(&state, dir, &source, &id, &placements, &annotations);
    let report = signatures::flatten_pdf(
        state.clone(),
        id.clone(),
        placements,
        annotations,
        None,
        None,
        path_string(&output),
    )
    .unwrap();
    assert_eq!(report.output_path, path_string(&output));
    assert_eq!(report.placement_count, 24);
    assert_eq!(report.annotation_count, 8);
    assert_eq!(report.page_count, 5);
    check_page_tree(&output);
    let reopened = open(&state, &output);
    let after = render_all(&state, &reopened);
    for (page, pixels) in after.iter().take(4).enumerate() {
        check_image(pixels, SIGN_IMAGE, false);
        check_image(pixels, INITIAL_IMAGE, true);
        check_color(display_pixel(pixels, 101, 117), [192, 32, 32]);
        check_color(display_pixel(pixels, 48, 30), [255, 221, 166]);
        for (area, color, tolerance) in [
            (SIGN_TEXT, [106, 13, 173], 12),
            (INITIAL_TEXT, [0, 100, 0], 24),
            (WATERMARK, [176, 176, 219], 8),
        ] {
            let [x, y, width, height] = area;
            assert!(
                (x..x + width).any(|px| (y..y + height).any(|py| color_matches(
                    display_pixel(pixels, px, py),
                    color,
                    tolerance
                ))),
                "missing text ink {color:?} on page {}",
                page + 1
            );
        }
        for (x, y) in [(119, 26), (140, 28), (161, 30)] {
            assert!(
                (x - 1..=x + 1).any(|px| (y - 1..=y + 1).any(|py| {
                    let [r, g, b] = display_pixel(pixels, px, py).0;
                    g > 155 && g.saturating_sub(r.max(b)) > 30
                })),
                "missing mixed ink on page {} near ({x},{y})",
                page + 1
            );
        }
        let text = search::extract_page_text(state.clone(), reopened.clone(), page as u32).unwrap();
        assert_eq!(text.matches(NEIGHBOR).count(), 1, "{text:?}");
        check_pixels_unchanged(
            &before[page],
            pixels,
            &[
                SIGN_IMAGE,
                SIGN_TEXT,
                INITIAL_TEXT,
                INITIAL_IMAGE,
                STAMP,
                WATERMARK,
                HIGHLIGHT,
                INK,
            ],
        );
    }
    assert_eq!(before[4], after[4]);
    check_text_hits(&state, &reopened, SIGNATURE, SIGN_TEXT, 30.);
    check_text_hits(&state, &reopened, "XZ", INITIAL_TEXT, 12.);
    check_text_hits(&state, &reopened, "MARKED", STAMP, 30.);
    check_text_hits(&state, &reopened, "LOCAL COPY", WATERMARK, 60.);
    check_numbering(&state, &id, dir, &before);
    check_stacked_numbering(&state, &id, dir, &before[1]);
    assert_eq!(fs::read(&source).unwrap(), original);
    for doc in [id, reopened] {
        file::close_document(state.clone(), doc).unwrap();
    }
}

fn placements() -> Vec<FlattenPlacement> {
    let image = RgbImage::from_fn(4, 2, |x, y| Rgb(QUADRANTS[y as usize][(x / 2) as usize]));
    let mut bytes = Cursor::new(Vec::new());
    image.write_to(&mut bytes, ImageFormat::Png).unwrap();
    let image_data = format!("data:image/png;base64,{}", encode_standard(bytes.get_ref()));
    (0..4)
        .flat_map(|page_index| {
            [
                (Kind::SignatureImage, SIGN_IMAGE, None, None, 1.),
                (
                    Kind::SignatureText,
                    SIGN_TEXT,
                    Some(SIGNATURE),
                    Some("#6A0DAD"),
                    1.,
                ),
                (
                    Kind::InitialsText,
                    INITIAL_TEXT,
                    Some("XZ"),
                    Some("#006400"),
                    1.,
                ),
                (Kind::InitialsImage, INITIAL_IMAGE, None, None, 0.5),
                (Kind::Stamp, STAMP, Some("MARKED"), Some("#C02020"), 1.),
                (
                    Kind::Watermark,
                    WATERMARK,
                    Some("LOCAL COPY"),
                    Some("#4444AA"),
                    0.42,
                ),
            ]
            .into_iter()
            .enumerate()
            .map({
                let image_data = &image_data;
                move |(index, (kind, location, text, color, opacity))| FlattenPlacement {
                    id: format!("overlay-{page_index}-{index}"),
                    page_index,
                    bounds: bounds(location),
                    image_data: matches!(kind, Kind::SignatureImage | Kind::InitialsImage)
                        .then(|| image_data.clone()),
                    kind,
                    text: text.map(str::to_owned),
                    color: color.map(str::to_owned),
                    opacity: Some(opacity),
                }
            })
        })
        .collect()
}

fn annotations() -> Vec<FlattenAnnotation> {
    (0..4)
        .flat_map(|page_index| {
            [
                FlattenAnnotation {
                    id: format!("highlight-{page_index}"),
                    page_index,
                    annotation_type: FlattenAnnotationType::Highlight,
                    color: "#FF9F00".into(),
                    content: None,
                    bounds: bounds(HIGHLIGHT),
                    stroke: None,
                },
                FlattenAnnotation {
                    id: format!("ink-{page_index}"),
                    page_index,
                    annotation_type: FlattenAnnotationType::FreehandDraw,
                    color: "#008000".into(),
                    content: None,
                    bounds: bounds(INK),
                    stroke: Some(
                        [(108., 18.), (130., 33.), (151., 22.), (171., 37.)]
                            .map(|(x, y)| StrokePoint { x, y })
                            .to_vec(),
                    ),
                },
            ]
        })
        .collect()
}

fn check_refusals(
    state: &tauri::State<'_, AppState>,
    dir: &Path,
    source: &Path,
    id: &str,
    placements: &[FlattenPlacement],
    annotations: &[FlattenAnnotation],
) {
    let refused = dir.join("rotated-overlays-refused.pdf");
    let existing = dir.join("rotated-overlays-existing.pdf");
    let sentinel = b"Previous flattened copy";
    fs::write(&existing, sentinel).unwrap();
    let flatten = |id: &str, placements, annotations, path: &Path| {
        signatures::flatten_pdf(
            state.clone(),
            id.into(),
            placements,
            annotations,
            None,
            None,
            path_string(path),
        )
    };

    let mut overflow = placements.to_vec();
    // The last page being edited is 210 points wide after rotation, not 310.
    overflow.last_mut().unwrap().bounds.x = 207.;
    for path in [&refused, &existing] {
        let result = flatten(id, overflow.clone(), annotations.to_vec(), path);
        assert!(
            matches!(&result, Err(AppError::InvalidInput(message)) if message.contains("bounds") && message.contains("page")),
            "{result:?}"
        );
        assert!(!refused.exists());
        assert_eq!(fs::read(&existing).unwrap(), sentinel);
    }
    let mut outside_ink = annotations.to_vec();
    let ink = outside_ink.last_mut().unwrap();
    ink.bounds.width = 103.;
    ink.stroke.as_mut().unwrap().last_mut().unwrap().x = 211.;
    let result = flatten(id, placements.to_vec(), outside_ink, &existing);
    assert!(
        matches!(&result, Err(AppError::InvalidInput(message)) if message.contains("stroke") && message.contains("outside")),
        "{result:?}"
    );
    assert_eq!(fs::read(&existing).unwrap(), sentinel);

    let mut unsupported = placements
        .iter()
        .find(|item| item.kind == Kind::SignatureText)
        .unwrap()
        .clone();
    unsupported.text = Some("日本語".into());
    let result = flatten(id, vec![unsupported], vec![], &refused);
    assert!(
        matches!(&result, Err(AppError::InvalidInput(_))),
        "{result:?}"
    );
    assert!(!refused.exists());

    for (key, name, reason) in [
        (
            b"Rotate".as_slice(),
            "rotated-overlays-null-rotation.pdf",
            "Ambiguous PDF page rotation",
        ),
        (
            b"CropBox".as_slice(),
            "rotated-overlays-null-crop.pdf",
            "Ambiguous PDF CropBox",
        ),
    ] {
        let ambiguous = dir.join(name);
        let mut pdf = LopdfDocument::load(source).unwrap();
        let page = pdf.get_pages()[&2];
        pdf.get_dictionary_mut(page).unwrap().set(key, Object::Null);
        pdf.save(&ambiguous).unwrap();
        let broken = open(state, &ambiguous);
        let input = fs::read(&ambiguous).unwrap();
        let result = flatten(
            &broken,
            placements.to_vec(),
            annotations.to_vec(),
            &existing,
        );
        assert!(
            matches!(&result, Err(AppError::PdfEngine(message)) if message.contains(reason)),
            "{result:?}"
        );
        assert_eq!(fs::read(&ambiguous).unwrap(), input);
        assert_eq!(fs::read(&existing).unwrap(), sentinel);
        file::close_document(state.clone(), broken).unwrap();
    }
    let alias = dir.join("rotated-overlays-source-alias.pdf");
    fs::hard_link(source, &alias).unwrap();
    assert!(flatten(id, placements.to_vec(), annotations.to_vec(), &alias).is_err());
}

fn check_numbering(
    state: &tauri::State<'_, AppState>,
    id: &str,
    dir: &Path,
    original: &[RgbImage; 5],
) {
    let numbered = dir.join("rotated-overlays-numbered.pdf");
    let fields = HeaderFooterOptions {
        header_left: Some("VIEW HEADER".into()),
        header_center: None,
        header_right: None,
        footer_left: None,
        footer_center: None,
        footer_right: Some("VIEW FOOTER".into()),
        include_page_numbers: false,
        page_number_format: None,
        font_size: 10.,
        color: "#000000".into(),
        margin: 26.,
    };
    let bates = BatesNumberingOptions {
        enabled: true,
        prefix: "ROT-".into(),
        suffix: String::new(),
        start_number: 1,
        digits: 4,
        position: BatesPosition::TopRight,
        font_size: 10.,
        color: "#000000".into(),
        margin: 26.,
        page_indices: Some(vec![0, 1, 2, 3]),
    };
    let result = signatures::flatten_pdf(
        state.clone(),
        id.into(),
        vec![],
        vec![],
        Some(fields),
        Some(bates),
        path_string(&numbered),
    )
    .unwrap();
    assert_eq!(result.output_path, path_string(&numbered));
    assert_eq!(result.page_count, 5);
    check_page_tree(&numbered);
    let reopened = open(state, &numbered);
    let pixels = render_all(state, &reopened);
    let header_footer_hits = ["VIEW HEADER", "VIEW FOOTER"].map(|label| {
        let hits =
            search::search_document(state.clone(), reopened.clone(), label.into(), true).unwrap();
        assert_eq!(hits.len(), 5);
        hits
    });
    for (page, image) in pixels.iter().enumerate() {
        let (width, height) = image.dimensions();
        let top_left = [25, height - 38, 79, 16];
        let top_right = [width - 100, height - 38, 80, 16];
        let bottom_right = [width - 109, 24, 88, 17];
        let mut expected = vec![top_left, bottom_right];
        for (hits, region) in header_footer_hits.iter().zip([top_left, bottom_right]) {
            assert_eq!(hits[page].page_index, page as u32);
            assert_hit(&hits[page].bounds, region, 45.);
        }
        let text = search::extract_page_text(state.clone(), reopened.clone(), page as u32).unwrap();
        assert_eq!(text.matches(NEIGHBOR).count(), 1);
        if page < 4 {
            let label = format!("ROT-{:04}", page + 1);
            let hits =
                search::search_document(state.clone(), reopened.clone(), label, true).unwrap();
            assert_eq!(hits.len(), 1);
            assert_eq!(hits[0].page_index, page as u32);
            assert_hit(&hits[0].bounds, top_right, 30.);
            expected.push(top_right);
        } else {
            assert!(!text.contains("ROT-"));
        }
        check_pixels_unchanged(&original[page], image, &expected);
    }
    file::close_document(state.clone(), reopened).unwrap();
}

fn open(state: &tauri::State<'_, AppState>, path: &Path) -> String {
    let doc = file::open_file(state.clone(), path_string(path), None).unwrap();
    assert_eq!(doc.page_count, 5);
    doc.doc_id
}

fn check_stacked_numbering(
    state: &tauri::State<'_, AppState>,
    id: &str,
    dir: &Path,
    before: &RgbImage,
) {
    let output = dir.join("rotated-overlays-stacked.pdf");
    let fields = HeaderFooterOptions {
        header_left: None,
        header_center: None,
        header_right: None,
        footer_left: None,
        footer_center: None,
        footer_right: Some("VIEW FOOTER".into()),
        include_page_numbers: true,
        page_number_format: Some("Page {page} of {total}".into()),
        font_size: 10.,
        color: "#000000".into(),
        margin: 26.,
    };
    let bates = BatesNumberingOptions {
        enabled: true,
        prefix: "ROT-".into(),
        suffix: String::new(),
        start_number: 1,
        digits: 4,
        position: BatesPosition::BottomRight,
        font_size: 10.,
        color: "#000000".into(),
        margin: 26.,
        page_indices: Some(vec![1]),
    };
    let result = signatures::flatten_pdf(
        state.clone(),
        id.into(),
        vec![],
        vec![],
        Some(fields),
        Some(bates),
        path_string(&output),
    )
    .unwrap();
    assert_eq!(result.output_path, path_string(&output));
    check_page_tree(&output);
    let reopened = open(state, &output);
    let text = search::extract_page_text(state.clone(), reopened.clone(), 1).unwrap();
    let right_corner = [104, 23, 81, 40];
    let highlights = [
        ("VIEW FOOTER", 26.),
        ("Page 2 of 5", 39.),
        ("ROT-0001", 52.),
    ]
    .map(|(label, baseline)| {
        assert_eq!(
            text.lines().filter(|line| line.trim() == label).count(),
            1,
            "{text:?}"
        );
        let hits =
            search::search_document(state.clone(), reopened.clone(), label.into(), true).unwrap();
        let hit = hits.iter().find(|hit| hit.page_index == 1).unwrap();
        assert_hit(&hit.bounds, right_corner, 35.);
        let highlight = &hit.bounds[0];
        assert!(
            (baseline - 2.5..=baseline + 1.).contains(&highlight.y)
                && (181.5..=184.).contains(&(highlight.x + highlight.width)),
            "{label}: expected the cropped right margin and baseline {baseline}, got {highlight:?}"
        );
        highlight.clone()
    });
    assert!(
        highlights
            .windows(2)
            .all(|pair| pair[0].y + pair[0].height < pair[1].y),
        "overlapping right-corner labels: {highlights:?}"
    );
    let image = render_all(state, &reopened);
    assert_ne!(&image[1], before);
    check_pixels_unchanged(before, &image[1], &[right_corner]);
    file::close_document(state.clone(), reopened).unwrap();
}

fn render_all(state: &tauri::State<'_, AppState>, id: &str) -> [RgbImage; 5] {
    std::array::from_fn(|page| {
        let size = if ROTATIONS[page] % 180 == 0 {
            (310, 210)
        } else {
            (210, 310)
        };
        let viewport = render::get_page_dimensions(state.clone(), id.into(), page as u32).unwrap();
        assert_eq!(
            (viewport.width, viewport.height),
            (size.0 as f32, size.1 as f32)
        );
        let render = render::render_page(state.clone(), id.into(), page as u32, 72.).unwrap();
        let pixels = image::load_from_memory(&decode_standard(&render.data).unwrap())
            .unwrap()
            .to_rgb8();
        assert_eq!(pixels.dimensions(), size);
        pixels
    })
}

fn check_text_hits(
    state: &tauri::State<'_, AppState>,
    id: &str,
    text: &str,
    area: Rect,
    minimum: f32,
) {
    let hits = search::search_document(state.clone(), id.into(), text.into(), true).unwrap();
    assert_eq!(hits.len(), 4, "{text}: {hits:?}");
    for (page, hit) in hits.iter().enumerate() {
        assert_eq!(hit.page_index, page as u32);
        assert_hit(&hit.bounds, area, minimum);
    }
}

fn assert_hit(hits: &[ninehundredpdf_lib::pdf_engine::TextBounds], area: Rect, minimum: f32) {
    let [hit] = hits else {
        panic!("expected one selectable result: {hits:?}")
    };
    let [x, y, width, height] = area.map(|n| n as f32);
    assert!(
        hit.width >= minimum
            && hit.width > hit.height * 1.25
            && hit.x >= x - 1.
            && hit.y >= y - 1.
            && hit.x + hit.width <= x + width + 1.
            && hit.y + hit.height <= y + height + 1.,
        "expected upright text inside {area:?}, got {hit:?}"
    );
}

fn check_pixels_unchanged(before: &RgbImage, after: &RgbImage, painted: &[Rect]) {
    for (x, row, pixel) in before.enumerate_pixels() {
        if pixel != after.get_pixel(x, row) {
            let y = before.height() - 1 - row;
            assert!(
                painted.iter().any(|&[left, bottom, width, height]| {
                    (left - 2..left + width + 2).contains(&x)
                        && (bottom - 2..bottom + height + 2).contains(&y)
                }),
                "unrelated pixel changed at displayed ({x}, {y})"
            );
        }
    }
}

fn bounds([x, y, width, height]: Rect) -> FlattenBounds {
    FlattenBounds {
        x: x.into(),
        y: y.into(),
        width: width.into(),
        height: height.into(),
    }
}

fn display_pixel(image: &RgbImage, x: u32, y: u32) -> Rgb<u8> {
    *image.get_pixel(x, image.height() - 1 - y)
}

fn check_image(image: &RgbImage, [x, y, width, height]: Rect, translucent: bool) {
    for (row, colors) in QUADRANTS.into_iter().enumerate() {
        for (column, color) in colors.into_iter().enumerate() {
            let px = x + (1 + column as u32 * 2) * width / 4;
            let py = y + (3 - row as u32 * 2) * height / 4;
            let expected = if translucent {
                color.map(|channel| 128 + channel / 2)
            } else {
                color
            };
            check_color(display_pixel(image, px, py), expected);
        }
    }
}

fn check_color(actual: Rgb<u8>, expected: [u8; 3]) {
    assert!(
        color_matches(actual, expected, 3),
        "expected {expected:?}, got {actual:?}"
    );
}

fn color_matches(actual: Rgb<u8>, expected: [u8; 3], tolerance: u8) -> bool {
    actual
        .0
        .into_iter()
        .zip(expected)
        .all(|(value, want)| value.abs_diff(want) <= tolerance)
}

fn check_page_tree(path: &Path) {
    let pdf = LopdfDocument::load(path).unwrap();
    let pages = pdf.get_pages();
    assert_eq!(pages.len(), 5);
    for ((_, page), turn) in pages.into_iter().zip(ROTATIONS) {
        assert_eq!(inherited(&pdf, page, b"Rotate").as_i64().unwrap(), turn);
        for (key, expected) in [
            (b"CropBox".as_slice(), CROP),
            (b"MediaBox".as_slice(), MEDIA),
        ] {
            let actual: Vec<_> = inherited(&pdf, page, key)
                .as_array()
                .unwrap()
                .iter()
                .map(|value| value.as_float().unwrap())
                .collect();
            assert_eq!(actual, expected.map(|n| n as f32));
        }
        assert!(pdf.get_page_annotations(page).unwrap().is_empty());
    }
}

fn inherited<'a>(pdf: &'a LopdfDocument, mut page: ObjectId, key: &[u8]) -> &'a Object {
    loop {
        let node = pdf.get_dictionary(page).unwrap();
        if let Ok(value) = node.get_deref(key, pdf) {
            return value;
        }
        page = node.get(b"Parent").unwrap().as_reference().unwrap();
    }
}

fn write_fixture(path: &Path) {
    let mut pdf = LopdfDocument::with_version("1.5");
    let root = pdf.new_object_id();
    let font = pdf.add_object(
        dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" },
    );
    let content = pdf.add_object(Stream::new(
        Dictionary::new(),
        b"BT /F900PDFSignature 12 Tf 47 69 Td (KEEP OVERLAY) Tj ET\n".to_vec(),
    ));
    let mut branches = Vec::new();
    for turn in ROTATIONS {
        let parent = pdf.new_object_id();
        let page = pdf
            .add_object(dictionary! {"Type" => "Page", "Parent" => parent, "Contents" => content});
        pdf.objects.insert(parent, Object::Dictionary(dictionary! {
            "Type" => "Pages", "Parent" => root, "Count" => 1, "Kids" => vec![Object::Reference(page)],
            "Rotate" => turn,
        }));
        branches.push(Object::Reference(parent));
    }
    pdf.objects.insert(root, Object::Dictionary(dictionary! {
        "Type" => "Pages", "Kids" => branches, "Count" => 5,
        "MediaBox" => MEDIA.map(Object::from).to_vec(), "CropBox" => CROP.map(Object::from).to_vec(),
            "Resources" => dictionary! { "Font" => dictionary! { "F900PDFSignature" => font } },
    }));
    let catalog = pdf.add_object(dictionary! { "Type" => "Catalog", "Pages" => root });
    pdf.trailer.set("Root", catalog);
    pdf.save(path).unwrap();
}
