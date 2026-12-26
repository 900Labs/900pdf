use super::*;
use edit::{
    DirectEditAddition as Addition, DirectEditBounds as Bounds, DirectEditLinkDeletion,
    DirectEditResult, DirectEditShapeKind, DirectEditTextStyle, DirectObjectEdit,
    DirectPageObjectKind as Kind,
};
use image::{Rgb, RgbImage};
use lopdf::{dictionary, Dictionary, Object, ObjectId, Stream};

const ROTATIONS: [i64; 5] = [0, 90, 180, 270, 90];
const MEDIA: [i32; 4] = [10, 20, 390, 300];
const CROP: [i32; 4] = [40, 55, 350, 265];
const NEIGHBOR: &str = "KEEP INSERTION";
const KEEP_URL: &str = "https://example.test/keep";
const KEEP_LINK: [i32; 4] = [330, 240, 344, 254];
const STANDARD: &str = "Upright insert";
const UNICODE: &str = "ÅÄÖ café ü";
type Rect = [u32; 4];
const IMAGE: Rect = [28, 94, 64, 32];
const RECTANGLE: Rect = [122, 96, 44, 28];
const LINE: Rect = [24, 132, 73, 11];
const TEXT: Rect = [34, 148, 142, 40];
const FONT_TEXT: Rect = [34, 44, 142, 40];
const LINK: Rect = [128, 10, 57, 22];
const QUADRANTS: [[[u8; 3]; 2]; 2] = [[[255, 0, 0], [255, 255, 0]], [[0, 0, 255], [0, 255, 255]]];

pub(super) fn run(state: tauri::State<'_, AppState>, dir: &Path) {
    let source = dir.join("rotated-insertions-source.pdf");
    let added = dir.join("rotated-insertions-added.pdf");
    let refused = dir.join("rotated-insertions-refused.pdf");
    let image = dir.join("rotated-insertions-quadrants.png");
    write_fixture(&source);
    RgbImage::from_fn(4, 2, |x, y| Rgb(QUADRANTS[y as usize][(x / 2) as usize]))
        .save(&image)
        .unwrap();
    let original = fs::read(&source).unwrap();
    let source_id = open(&state, &source);
    let before = render_all(&state, &source_id);
    let additions = additions(&image);
    let write = |id: &str, additions, deletions, path: &Path| {
        edit::apply_direct_content_edits(
            state.clone(),
            id.into(),
            additions,
            deletions,
            path_string(path),
        )
    };

    let mut invalid_batch = additions.clone();
    invalid_batch.push(Addition::Link {
        page_index: 3,
        bounds: Bounds {
            x: 208.,
            y: 10.,
            width: 2.25,
            height: 7.,
        },
        url: "https://example.test/outside".into(),
    });
    let overflow = write(&source_id, invalid_batch, vec![], &refused);
    assert!(matches!(overflow, Err(AppError::InvalidInput(_))));
    assert!(!refused.exists());

    let bad_link = Addition::Link {
        page_index: 1,
        bounds: bounds(LINK),
        url: "ftp://example.test/unsafe".into(),
    };
    assert!(matches!(
        write(&source_id, vec![bad_link], vec![], &refused),
        Err(AppError::InvalidInput(_))
    ));
    assert!(!refused.exists());

    let ambiguous = dir.join("rotated-insertions-ambiguous.pdf");
    let mut pdf = LopdfDocument::load(&source).unwrap();
    let page = pdf.get_pages()[&2];
    pdf.get_dictionary_mut(page)
        .unwrap()
        .set("CropBox", Object::Null);
    pdf.save(&ambiguous).unwrap();
    let ambiguous_id = open(&state, &ambiguous);
    let result = write(&ambiguous_id, vec![added_link(1)], vec![], &refused);
    assert!(
        matches!(&result, Err(AppError::PdfEngine(reason)) if reason.contains("Ambiguous PDF CropBox")),
        "{result:?}"
    );
    assert!(!refused.exists());
    file::close_document(state.clone(), ambiguous_id).unwrap();

    let existing = dir.join("rotated-insertions-existing.pdf");
    fs::write(&existing, b"prior contents").unwrap();
    for path in [&source, &existing] {
        assert!(write(&source_id, vec![added_link(1)], vec![], path).is_err());
    }
    assert_eq!(fs::read(&existing).unwrap(), b"prior contents");

    check_result(
        write(&source_id, additions, vec![], &added).unwrap(),
        &added,
        [16, 4, 0],
    );
    let added_id = open(&state, &added);
    let added_bytes = fs::read(&added).unwrap();
    let pixels = render_all(&state, &added_id);
    for page in 0..4 {
        let output = &pixels[page];
        check_quadrants(output, IMAGE);
        assert_eq!(display_pixel(output, 144, 110), Rgb([0, 255, 0]));
        check_line(output);
        check_ink(output, TEXT, |[r, g, b]| r.max(g).max(b) < 80);
        check_text(&state, &added_id, page as u32, Some(STANDARD), None);
        check_pixel_changes(&before[page], output, &[IMAGE, RECTANGLE, LINE, TEXT]);
    }
    assert_eq!(pixels[4], before[4]);
    check_text(&state, &added_id, 4, None, None);
    check_links(&state, &source_id, &source, [false; 5]);
    check_links(&state, &added_id, &added, [true, true, true, true, false]);

    let removed = dir.join("rotated-insertions-links-deleted.pdf");
    let mut deletions = Vec::new();
    for page in [1, 2, 3] {
        let url = inserted_url(page);
        let inspected =
            edit::inspect_direct_page_objects(state.clone(), added_id.clone(), page).unwrap();
        let selected = inspected
            .objects
            .iter()
            .find(|object| object.target.as_deref() == Some(&url))
            .unwrap();
        deletions.push(DirectEditLinkDeletion {
            page_index: page,
            bounds: selected.bounds.clone().unwrap(),
            url: Some(if page == 2 { KEEP_URL.into() } else { url }),
        });
    }
    check_result(
        write(&added_id, vec![], deletions, &removed).unwrap(),
        &removed,
        [0, 0, 2],
    );
    let removed_id = open(&state, &removed);
    check_links(
        &state,
        &removed_id,
        &removed,
        [true, false, true, false, false],
    );
    assert_eq!(render_all(&state, &removed_id), pixels);
    file::close_document(state.clone(), removed_id).unwrap();

    check_reopened_edits(&state, &added_id, dir, &pixels);
    check_pending_clip(&state, &source, dir, &before);

    if let Some(selected) = std::env::var_os("NINEHUNDREDPDF_TEST_FONT") {
        let font = dir.join("rotated-insertions-font.pdf");
        let commands = (0..4)
            .map(|page_index| Addition::TextBox {
                page_index,
                bounds: bounds(FONT_TEXT),
                text: UNICODE.into(),
                style: DirectEditTextStyle {
                    font_path: Some(path_string(Path::new(&selected))),
                    font_size: 18.,
                    color: "#0000ff".into(),
                },
            })
            .collect();
        check_result(
            write(&added_id, commands, vec![], &font).unwrap(),
            &font,
            [4, 0, 0],
        );
        let font_id = open(&state, &font);
        let with_font = render_all(&state, &font_id);
        for page in 0..4 {
            check_text(&state, &font_id, page as u32, Some(STANDARD), Some(UNICODE));
            let inspected =
                edit::inspect_direct_page_objects(state.clone(), font_id.clone(), page as u32)
                    .unwrap();
            assert!(
                inspected.objects.iter().any(|object| {
                    object.label.as_deref() == Some(STANDARD) && object.object_id.is_some()
                }),
                "existing text should remain editable next to the font insertion: {inspected:?}"
            );
            check_ink(&with_font[page], FONT_TEXT, |[r, g, b]| {
                r < 100 && g < 100 && b > 175
            });
            check_pixel_changes(&pixels[page], &with_font[page], &[FONT_TEXT]);
        }
        assert_eq!(with_font[4], before[4]);
        check_font_search(&state, &font_id);
        check_links(&state, &font_id, &font, [true, true, true, true, false]);
        check_reopened_font(&state, &font_id, dir, Path::new(&selected), &with_font);
        file::close_document(state.clone(), font_id).unwrap();
    }
    assert_eq!(fs::read(&source).unwrap(), original);
    assert_eq!(fs::read(&added).unwrap(), added_bytes);
    for id in [source_id, added_id] {
        file::close_document(state.clone(), id).unwrap();
    }
}

fn additions(image: &Path) -> Vec<Addition> {
    (0..4)
        .flat_map(|page_index| {
            [
                Addition::Image {
                    page_index,
                    bounds: bounds(IMAGE),
                    image_data: None,
                    image_path: Some(path_string(image)),
                    alt_text: Some("color quadrants".into()),
                },
                rectangle(page_index),
                Addition::Shape {
                    page_index,
                    bounds: bounds(LINE),
                    shape: DirectEditShapeKind::Line,
                    stroke_color: "#ff0000".into(),
                    fill_color: None,
                    line_width: 2.,
                },
                Addition::TextBox {
                    page_index,
                    bounds: bounds(TEXT),
                    text: STANDARD.into(),
                    style: DirectEditTextStyle {
                        font_path: None,
                        font_size: 18.,
                        color: "#000000".into(),
                    },
                },
                added_link(page_index),
            ]
        })
        .collect()
}

fn added_link(page_index: u32) -> Addition {
    Addition::Link {
        page_index,
        bounds: bounds(LINK),
        url: inserted_url(page_index),
    }
}

fn rectangle(page_index: u32) -> Addition {
    Addition::Shape {
        page_index,
        bounds: bounds(RECTANGLE),
        shape: DirectEditShapeKind::Rectangle,
        stroke_color: "#00ff00".into(),
        fill_color: Some("#00ff00".into()),
        line_width: 2.,
    }
}

fn inserted_url(page_index: u32) -> String {
    format!(
        "https://example.test/inserted-{}",
        ROTATIONS[page_index as usize]
    )
}

fn check_reopened_edits(
    state: &tauri::State<'_, AppState>,
    id: &str,
    dir: &Path,
    before: &[RgbImage; 5],
) {
    let inspected = edit::inspect_direct_page_objects(state.clone(), id.into(), 1).unwrap();
    let locator = |kind, label: Option<&str>| {
        inspected
            .objects
            .iter()
            .find(|object| {
                object.kind == kind
                    && label.is_none_or(|value| object.label.as_deref() == Some(value))
            })
            .and_then(|object| object.object_id.clone())
            .unwrap_or_else(|| panic!("missing editable {kind:?} {label:?}: {inspected:?}"))
    };
    let moved_image = [29, 52, 64, 32];
    let revised_text = "Reopened insert";
    let output = dir.join("rotated-insertions-reopened.pdf");
    let result = edit::apply_direct_object_edits(
        state.clone(),
        id.into(),
        vec![
            DirectObjectEdit::Transform {
                page_index: 1,
                object_id: locator(Kind::Image, None),
                bounds: bounds(moved_image),
            },
            DirectObjectEdit::Delete {
                page_index: 1,
                object_id: locator(Kind::Shape, Some("Rectangle")),
            },
            DirectObjectEdit::Replace {
                page_index: 1,
                object_id: locator(Kind::Text, Some(STANDARD)),
                search_text: STANDARD.into(),
                replacement_text: revised_text.into(),
                font_path: None,
            },
        ],
        path_string(&output),
    )
    .unwrap();
    assert!(result.supported, "{}", result.reason);
    assert_eq!(result.output_path, Some(path_string(&output)));
    let reopened = open(state, &output);
    let after = render_all(state, &reopened);
    check_quadrants(&after[1], moved_image);
    check_line(&after[1]);
    assert_eq!(display_pixel(&after[1], 44, 118), Rgb([255, 255, 255]));
    assert_eq!(display_pixel(&after[1], 144, 110), Rgb([255, 255, 255]));
    check_text(state, &reopened, 1, Some(revised_text), None);
    let text = search::extract_page_text(state.clone(), reopened.clone(), 1).unwrap();
    assert!(!text.contains(STANDARD));
    check_ink(&after[1], TEXT, |[r, g, b]| r.max(g).max(b) < 80);
    check_pixel_changes(
        &before[1],
        &after[1],
        &[IMAGE, moved_image, RECTANGLE, TEXT],
    );
    for page in [0, 2, 3, 4] {
        assert_eq!(before[page], after[page]);
    }
    check_links(state, &reopened, &output, [true, true, true, true, false]);
    file::close_document(state.clone(), reopened).unwrap();
}

fn check_pending_clip(
    state: &tauri::State<'_, AppState>,
    source: &Path,
    dir: &Path,
    original: &[RgbImage; 5],
) {
    let input = dir.join("rotated-insertions-pending-clip-source.pdf");
    let output = dir.join("rotated-insertions-pending-clip-added.pdf");
    let mut pdf = LopdfDocument::load(source).unwrap();
    let page = pdf.get_pages()[&2];
    let mut contents = pdf.get_page_content(page);
    assert!(!contents.is_empty());
    // W leaves a pending clip until the path ends. The new box is outside it.
    contents.extend_from_slice(b"\n47 69 14 12 re W\n");
    let stream = pdf.add_object(Stream::new(Dictionary::new(), contents));
    pdf.get_dictionary_mut(page)
        .unwrap()
        .set("Contents", stream);
    pdf.save(&input).unwrap();
    let id = open(state, &input);
    assert_eq!(&render_all(state, &id), original);

    let result = edit::apply_direct_content_edits(
        state.clone(),
        id.clone(),
        vec![rectangle(1)],
        vec![],
        path_string(&output),
    )
    .unwrap();
    check_result(result, &output, [1, 0, 0]);
    let inserted = open(state, &output);
    let after = render_all(state, &inserted);
    for x in 124..164 {
        for y in 98..122 {
            assert_eq!(display_pixel(&after[1], x, y), Rgb([0, 255, 0]));
        }
    }
    check_pixel_changes(&original[1], &after[1], &[RECTANGLE]);
    for page in [0, 2, 3, 4] {
        assert_eq!(after[page], original[page]);
    }
    for doc in [id, inserted] {
        file::close_document(state.clone(), doc).unwrap();
    }
}

fn check_result(
    result: DirectEditResult,
    path: &Path,
    [content, added_links, removed_links]: [u32; 3],
) {
    assert_eq!(result.output_path, path_string(path));
    assert_eq!(result.added_content_object_count, content);
    assert_eq!(result.added_link_annotation_count, added_links);
    assert_eq!(result.deleted_link_annotation_count, removed_links);
    assert_eq!(result.unsupported_deletion_count, 0);
    assert!(result.warnings.is_empty(), "{:?}", result.warnings);
}

fn open(state: &tauri::State<'_, AppState>, path: &Path) -> String {
    let doc = file::open_file(state.clone(), path_string(path), None).unwrap();
    assert_eq!(doc.page_count, ROTATIONS.len() as u32);
    doc.doc_id
}

fn render_all(state: &tauri::State<'_, AppState>, id: &str) -> [RgbImage; 5] {
    std::array::from_fn(|page| {
        let render = render::render_page(state.clone(), id.into(), page as u32, 72.).unwrap();
        let pixels = image::load_from_memory(&decode_standard(&render.data).unwrap())
            .unwrap()
            .to_rgb8();
        let expected = if ROTATIONS[page] % 180 == 0 {
            (310, 210)
        } else {
            (210, 310)
        };
        let dimensions =
            render::get_page_dimensions(state.clone(), id.into(), page as u32).unwrap();
        assert_eq!(
            (dimensions.width, dimensions.height),
            (expected.0 as f32, expected.1 as f32)
        );
        assert_eq!(pixels.dimensions(), expected);
        pixels
    })
}

fn check_text(
    state: &tauri::State<'_, AppState>,
    id: &str,
    page: u32,
    standard: Option<&str>,
    unicode: Option<&str>,
) {
    let actual = search::extract_page_text(state.clone(), id.into(), page).unwrap();
    let expected = [Some(NEIGHBOR), standard, unicode];
    for text in expected.into_iter().flatten() {
        assert_eq!(
            actual.matches(text).count(),
            1,
            "page {}: {actual:?}",
            page + 1
        );
    }
    if standard.is_none() {
        assert_eq!(actual.trim(), NEIGHBOR);
    }
}

fn check_font_search(state: &tauri::State<'_, AppState>, id: &str) {
    let hits = search::search_document(state.clone(), id.into(), UNICODE.into(), true).unwrap();
    assert_eq!(
        hits.len(),
        4,
        "expected the full phrase on all four rotated pages"
    );
    let [x, y, width, height] = FONT_TEXT.map(|n| n as f32);
    for (page, hit) in hits.iter().enumerate() {
        assert_eq!(hit.page_index, page as u32);
        let [highlight] = hit.bounds.as_slice() else {
            panic!(
                "expected one highlight for the full phrase on page {}: {hit:?}",
                page + 1
            );
        };
        assert!(
            (85. ..=112.).contains(&highlight.width)
                && (12. ..=25.).contains(&highlight.height)
                && highlight.x >= x
                && highlight.x + highlight.width <= x + width
                && highlight.y >= y
                && highlight.y + highlight.height <= y + height,
            "{}° font insertion highlight: {highlight:?}",
            ROTATIONS[page],
        );
    }
}

fn check_reopened_font(
    state: &tauri::State<'_, AppState>,
    id: &str,
    dir: &Path,
    font: &Path,
    before: &[RgbImage; 5],
) {
    let inspected = edit::inspect_direct_page_objects(state.clone(), id.into(), 1).unwrap();
    let bounds = inspected
        .objects
        .iter()
        .find(|object| object.label.as_deref() == Some(STANDARD))
        .unwrap()
        .bounds
        .clone();
    let output = dir.join("rotated-insertions-reopened-font.pdf");
    let result = edit::replace_direct_text_with_font(
        state.clone(),
        id.into(),
        1,
        bounds,
        STANDARD.into(),
        "Étage".into(),
        path_string(&output),
        Some(path_string(font)),
    )
    .unwrap();
    assert!(result.supported, "{}", result.reason);
    assert_eq!(result.output_path, Some(path_string(&output)));
    let reopened = open(state, &output);
    check_text(state, &reopened, 1, Some("Étage"), Some(UNICODE));
    let text = search::extract_page_text(state.clone(), reopened.clone(), 1).unwrap();
    assert!(!text.contains(STANDARD));
    let hits =
        search::search_document(state.clone(), reopened.clone(), "Étage".into(), true).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].page_index, 1);
    assert_eq!(hits[0].bounds.len(), 1);
    let highlight = &hits[0].bounds[0];
    assert!(
        (35. ..=60.).contains(&highlight.width) && (148. ..=171.).contains(&highlight.y),
        "{highlight:?}"
    );
    let after = render_all(state, &reopened);
    assert_ne!(before[1], after[1]);
    check_pixel_changes(&before[1], &after[1], &[TEXT]);
    for page in [0, 2, 3, 4] {
        assert_eq!(before[page], after[page]);
    }
    file::close_document(state.clone(), reopened).unwrap();
}

fn bounds([x, y, width, height]: Rect) -> Bounds {
    Bounds {
        x: x.into(),
        y: y.into(),
        width: width.into(),
        height: height.into(),
    }
}

fn display_pixel(image: &RgbImage, x: u32, y: u32) -> Rgb<u8> {
    *image.get_pixel(x, image.height() - 1 - y)
}

fn check_quadrants(image: &RgbImage, [x, y, width, height]: Rect) {
    for (row, colors) in QUADRANTS.into_iter().enumerate() {
        for (column, color) in colors.into_iter().enumerate() {
            let x = x + (1 + column as u32 * 2) * width / 4;
            let y = y + (3 - row as u32 * 2) * height / 4;
            assert_eq!(
                display_pixel(image, x, y),
                Rgb(color),
                "image orientation at ({x}, {y})"
            );
        }
    }
}

fn check_line(image: &RgbImage) {
    let near_red = |x: u32, y: u32| {
        (x - 2..=x + 2).any(|px| {
            (y - 2..=y + 2).any(|py| {
                let [r, g, b] = display_pixel(image, px, py).0;
                r > 225 && g < 50 && b < 50
            })
        })
    };
    assert!(near_red(31, 133) && near_red(60, 137) && near_red(89, 142));
    assert!(!near_red(31, 142), "the inserted line slopes the wrong way");
}

fn check_ink(image: &RgbImage, [x, y, width, height]: Rect, matches: impl Fn([u8; 3]) -> bool) {
    let mut ink = Vec::new();
    for px in x..x + width {
        for py in y..y + height {
            if matches(display_pixel(image, px, py).0) {
                ink.push((px, py));
            }
        }
    }
    assert!(ink.len() > 60, "the text box did not render visible text");
    let width = ink.iter().map(|pixel| pixel.0).max().unwrap()
        - ink.iter().map(|pixel| pixel.0).min().unwrap();
    let height = ink.iter().map(|pixel| pixel.1).max().unwrap()
        - ink.iter().map(|pixel| pixel.1).min().unwrap();
    assert!(
        width > height * 3 && height > 9,
        "text does not read upright: {width}×{height}"
    );
}

fn check_pixel_changes(before: &RgbImage, after: &RgbImage, allowed: &[Rect]) {
    assert_eq!(before.dimensions(), after.dimensions());
    for (x, row, pixel) in before.enumerate_pixels() {
        if pixel != after.get_pixel(x, row) {
            let y = before.height() - 1 - row;
            assert!(
                allowed.iter().any(|&[left, bottom, width, height]| {
                    (left - 2..left + width + 2).contains(&x)
                        && (bottom - 2..bottom + height + 2).contains(&y)
                }),
                "unexpected change outside the edit at display ({x}, {y})"
            );
        }
    }
}

fn check_links(state: &tauri::State<'_, AppState>, id: &str, path: &Path, added_links: [bool; 5]) {
    let pdf = LopdfDocument::load(path).unwrap();
    let pages = pdf.get_pages();
    assert_eq!(pages.len(), 5);
    for (index, added) in added_links.into_iter().enumerate() {
        let page_index = index as u32;
        let page = pages[&(page_index + 1)];
        let turn = ROTATIONS[index];
        assert_eq!(inherited(&pdf, page, b"Rotate").as_i64().unwrap(), turn);
        for (key, expected) in [
            (b"CropBox".as_slice(), CROP),
            (b"MediaBox".as_slice(), MEDIA),
        ] {
            assert_eq!(
                number_array(inherited(&pdf, page, key)),
                expected.map(|n| n as f32)
            );
        }
        let annots = pdf.get_page_annotations(page).unwrap();
        assert_eq!(annots.len(), if added { 2 } else { 1 });
        let raw_url = |annotation: &Dictionary| {
            let action = annotation.get(b"A").unwrap().as_dict().unwrap();
            assert_eq!(action.get(b"S").unwrap().as_name().unwrap(), b"URI");
            String::from_utf8(action.get(b"URI").unwrap().as_str().unwrap().to_vec()).unwrap()
        };
        let unchanged = annots
            .iter()
            .find(|entry| raw_url(entry) == KEEP_URL)
            .unwrap();
        assert_eq!(
            number_array(unchanged.get(b"Rect").unwrap()),
            KEEP_LINK.map(|n| n as f32)
        );
        let inspected =
            edit::inspect_direct_page_objects(state.clone(), id.into(), page_index).unwrap();
        let url = inserted_url(page_index);
        let new = inspected
            .objects
            .iter()
            .find(|object| object.kind == Kind::Link && object.target.as_deref() == Some(&url));
        if added {
            let annotation = annots.iter().find(|entry| raw_url(entry) == url).unwrap();
            assert_eq!(
                number_array(annotation.get(b"Rect").unwrap()),
                raw_link(turn)
            );
            let display = new.unwrap().bounds.as_ref().unwrap();
            assert_eq!(
                [display.x, display.y, display.width, display.height],
                LINK.map(f64::from)
            );
        } else {
            assert!(new.is_none());
        }
    }
}

fn raw_link(turn: i64) -> [f32; 4] {
    let point = |x: u32, y: u32| match turn {
        0 => (40. + x as f32, 55. + y as f32),
        90 => (350. - y as f32, 55. + x as f32),
        180 => (350. - x as f32, 265. - y as f32),
        270 => (40. + y as f32, 265. - x as f32),
        _ => unreachable!("quarter turn fixture"),
    };
    let [x, y, width, height] = LINK;
    let (a, b) = point(x, y);
    let (c, d) = point(x + width, y + height);
    [a.min(c), b.min(d), a.max(c), b.max(d)]
}

fn number_array(object: &Object) -> [f32; 4] {
    let values = object.as_array().unwrap();
    assert_eq!(values.len(), 4);
    std::array::from_fn(|index| values[index].as_float().unwrap())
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
        dictionary! {"Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica"},
    );
    let content = pdf.add_object(Stream::new(
        Dictionary::new(),
        b"BT /F1 12 Tf 47 69 Td (KEEP INSERTION) Tj ET\n".to_vec(),
    ));
    let mut branches = Vec::new();
    for turn in ROTATIONS {
        let parent = pdf.new_object_id();
        let page = pdf.new_object_id();
        let existing_link = pdf.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Link", "P" => page,
            "Rect" => KEEP_LINK.map(Object::from).to_vec(), "Border" => vec![0.into(), 0.into(), 0.into()],
            "A" => dictionary! {"S" => "URI", "URI" => Object::string_literal(KEEP_URL)},
        });
        pdf.objects.insert(
            page,
            Object::Dictionary(dictionary! {
                "Type" => "Page", "Parent" => parent, "Contents" => content,
                "Annots" => vec![Object::Reference(existing_link)],
            }),
        );
        pdf.objects.insert(parent, Object::Dictionary(dictionary! {
            "Type" => "Pages", "Parent" => root, "Count" => 1, "Kids" => vec![Object::Reference(page)],
            "Rotate" => turn,
        }));
        branches.push(Object::Reference(parent));
    }
    pdf.objects.insert(root, Object::Dictionary(dictionary! {
        "Type" => "Pages", "Kids" => branches, "Count" => ROTATIONS.len() as i64,
        "MediaBox" => MEDIA.map(Object::from).to_vec(), "CropBox" => CROP.map(Object::from).to_vec(),
        "Resources" => dictionary! {"Font" => dictionary! {"F1" => font}},
    }));
    let catalog = pdf.add_object(dictionary! {"Type" => "Catalog", "Pages" => root});
    pdf.trailer.set("Root", catalog);
    pdf.save(path).unwrap();
}
