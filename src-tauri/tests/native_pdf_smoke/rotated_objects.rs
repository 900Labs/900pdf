use super::*;
use edit::{DirectEditBounds as Bounds, DirectObjectEdit, DirectPageObjectAction as Action};
use edit::{DirectPageObject, DirectPageObjectInspection, DirectPageObjectKind as Kind};
use image::{Rgb, RgbImage};
use lopdf::{dictionary, Dictionary, Object, ObjectId, Stream};

const ROTATIONS: [i64; 4] = [0, 90, 180, 270];
const CROP: [i32; 4] = [40, 55, 350, 265];
const MEDIA: [i32; 4] = [10, 20, 390, 300];
const BEFORE: &str = "Wide original rotation test";
const AFTER: &str = "Revised rotation text";
const UNICODE: &str = "ÅÄÖ café ü";
const NEIGHBOR: &str = "KEEP ROTATED";
type Rect = [f64; 4];
const IMAGE_FROM: Rect = [70., 80., 48., 30.];
const IMAGE_TO: Rect = [240., 90., 64., 36.];
const SHAPE_FROM: Rect = [200., 125., 36., 24.];
const SHAPE_TO: Rect = [90., 130., 44., 27.];
const TEXT_AREA: Rect = [112., 204., 225., 27.];
const TEXT_TO: Rect = [125., 235., 130., 24.];
const TEXT_TO_AREA: Rect = [123., 229., 134., 32.];

#[derive(Clone, Copy)]
struct Scene {
    image: Rect,
    shape: Option<Rect>,
    text: &'static str,
}

const ORIGINAL: Scene = Scene {
    image: IMAGE_FROM,
    shape: Some(SHAPE_FROM),
    text: BEFORE,
};
const EDITED: Scene = Scene {
    image: IMAGE_TO,
    shape: Some(SHAPE_TO),
    text: AFTER,
};
const EDITED_WITHOUT_SHAPE: Scene = Scene {
    shape: None,
    ..EDITED
};

pub(super) fn run(state: tauri::State<'_, AppState>, dir: &Path) {
    let source = dir.join("rotated-objects-source.pdf");
    let refused = dir.join("rotated-objects-refused.pdf");
    write_fixture(&source);
    let original = fs::read(&source).unwrap();
    let open = |path: &Path| {
        file::open_file(state.clone(), path_string(path), None)
            .unwrap()
            .doc_id
    };
    let inspect =
        |id: &str, page| edit::inspect_direct_page_objects(state.clone(), id.into(), page).unwrap();
    let change = |id: &str, page, object: &DirectPageObject, action, bounds, path: &Path| {
        edit::edit_direct_page_object(
            state.clone(),
            id.into(),
            page,
            object_id(object),
            action,
            bounds,
            path_string(path),
        )
    };
    let replace = |id: &str, page, bounds, text: &str, path: &Path, font| {
        edit::replace_direct_text_with_font(
            state.clone(),
            id.into(),
            page,
            bounds,
            BEFORE.into(),
            text.into(),
            path_string(path),
            font,
        )
    };
    let apply = |id: &str, edits, path: &Path| {
        edit::apply_direct_object_edits(state.clone(), id.into(), edits, path_string(path))
    };
    let id = open(&source);
    let original_pixels = [0, 1, 2, 3].map(|page| render_page(&state, &id, page));
    let pages = [0, 1, 2, 3].map(|page| inspect(&id, page));
    check_scenes(&state, &id, &source, &original_pixels, [ORIGINAL; 4]);

    let page = &pages[1];
    let mut wrong_selection = object(page, Kind::Text, Some(BEFORE))
        .bounds
        .clone()
        .unwrap();
    wrong_selection.x += 3.;
    let wrong = replace(&id, 1, Some(wrong_selection), AFTER, &refused, None).unwrap();
    assert!(!wrong.supported && wrong.output_path.is_none());
    let mut outside = display_rect(90, IMAGE_TO);
    outside.x = page.page_width - 2.;
    let image = object(page, Kind::Image, None);
    let result = change(&id, 1, image, Action::Transform, Some(outside), &refused);
    assert!(matches!(result, Err(AppError::InvalidInput(_))));
    assert!(!refused.exists());

    for (key, value, name, reason) in [
        (
            b"Rotate".as_slice(),
            Object::Null,
            "rotated-objects-null-rotation.pdf",
            "Ambiguous PDF page rotation",
        ),
        (
            b"CropBox".as_slice(),
            Object::Null,
            "rotated-objects-null-crop.pdf",
            "Ambiguous PDF CropBox",
        ),
        (
            b"Rotate".as_slice(),
            Object::Integer(45),
            "rotated-objects-invalid-rotation.pdf",
            "multiple of 90 degrees",
        ),
    ] {
        let ambiguous = dir.join(name);
        let mut pdf = LopdfDocument::load(&source).unwrap();
        let page_id = pdf.get_pages()[&2];
        pdf.get_dictionary_mut(page_id).unwrap().set(key, value);
        pdf.save(&ambiguous).unwrap();
        let ambiguous_id = open(&ambiguous);
        let result = replace(&ambiguous_id, 1, None, AFTER, &refused, None);
        assert!(
            matches!(&result, Err(AppError::PdfEngine(message)) if message.contains(reason)),
            "{name}: {result:?}"
        );
        assert!(!refused.exists());
        file::close_document(state.clone(), ambiguous_id).unwrap();
    }

    let image_copy = dir.join("rotated-objects-direct-image.pdf");
    check_written(
        change(
            &id,
            1,
            image,
            Action::Transform,
            Some(display_rect(90, IMAGE_TO)),
            &image_copy,
        )
        .unwrap(),
        &image_copy,
    );
    let image_id = open(&image_copy);
    assert!(matches!(
        change(&image_id, 1, image, Action::Delete, None, &refused),
        Err(AppError::InvalidInput(message)) if message.contains("revision")
    ));
    assert!(!refused.exists());
    let shape_copy = dir.join("rotated-objects-direct-shape.pdf");
    let reopened_image = inspect(&image_id, 1);
    check_written(
        change(
            &image_id,
            1,
            object(&reopened_image, Kind::Shape, None),
            Action::Transform,
            Some(display_rect(90, SHAPE_TO)),
            &shape_copy,
        )
        .unwrap(),
        &shape_copy,
    );
    let shape_id = open(&shape_copy);
    let directed = dir.join("rotated-objects-direct.pdf");
    let reopened_shape = inspect(&shape_id, 1);
    let selection = object(&reopened_shape, Kind::Text, Some(BEFORE))
        .bounds
        .clone();
    check_written(
        replace(&shape_id, 1, selection, AFTER, &directed, None).unwrap(),
        &directed,
    );
    let directed_id = open(&directed);
    check_scenes(
        &state,
        &directed_id,
        &directed,
        &original_pixels,
        [ORIGINAL, EDITED, ORIGINAL, ORIGINAL],
    );

    let resized = dir.join("rotated-objects-text-resized.pdf");
    check_written(
        change(
            &id,
            1,
            object(page, Kind::Text, Some(BEFORE)),
            Action::Transform,
            Some(display_rect(90, TEXT_TO)),
            &resized,
        )
        .unwrap(),
        &resized,
    );
    let resized_id = open(&resized);
    let resized_page = inspect(&resized_id, 1);
    assert_bounds(
        object(&resized_page, Kind::Text, Some(BEFORE)),
        &display_rect(90, TEXT_TO),
    );
    let resized_pixels = render_page(&state, &resized_id, 1);
    let original_ink = display_rect(90, [112., 208., 225., 17.]);
    assert!(contains_ink(&original_pixels[1], &original_ink));
    assert!(!contains_ink(&resized_pixels, &original_ink));
    assert!(contains_ink(
        &resized_pixels,
        &display_rect(90, TEXT_TO_AREA)
    ));
    assert_unchanged_outside(
        &original_pixels[1],
        &resized_pixels,
        90,
        &[TEXT_AREA, TEXT_TO_AREA],
    );
    assert_text(&state, &resized_id, 1, BEFORE);

    let deleted = dir.join("rotated-objects-deleted-180.pdf");
    check_written(
        change(
            &id,
            2,
            object(&pages[2], Kind::Shape, None),
            Action::Delete,
            None,
            &deleted,
        )
        .unwrap(),
        &deleted,
    );
    let deleted_id = open(&deleted);
    check_scenes(
        &state,
        &deleted_id,
        &deleted,
        &original_pixels,
        [
            ORIGINAL,
            ORIGINAL,
            Scene {
                shape: None,
                ..ORIGINAL
            },
            ORIGINAL,
        ],
    );

    let mut edits = Vec::new();
    for (index, (rotation, page)) in ROTATIONS.into_iter().zip(&pages).enumerate() {
        let page_index = index as u32;
        edits.push(DirectObjectEdit::Transform {
            page_index,
            object_id: object_id(object(page, Kind::Image, None)),
            bounds: display_rect(rotation, IMAGE_TO),
        });
        let shape = object_id(object(page, Kind::Shape, None));
        edits.push(if index < 2 {
            DirectObjectEdit::Transform {
                page_index,
                object_id: shape,
                bounds: display_rect(rotation, SHAPE_TO),
            }
        } else {
            DirectObjectEdit::Delete {
                page_index,
                object_id: shape,
            }
        });
        edits.push(DirectObjectEdit::Replace {
            page_index,
            object_id: object_id(object(page, Kind::Text, Some(BEFORE))),
            search_text: BEFORE.into(),
            replacement_text: AFTER.into(),
            font_path: None,
        });
    }
    let mut failing = edits.clone();
    let DirectObjectEdit::Transform { bounds, .. } = &mut failing[9] else {
        unreachable!("page four starts with the image move")
    };
    bounds.y = pages[3].page_height - 1.;
    assert!(matches!(
        apply(&id, failing, &refused),
        Err(AppError::InvalidInput(_))
    ));
    assert!(!refused.exists());
    let queued = dir.join("rotated-objects-queued.pdf");
    check_written(apply(&id, edits, &queued).unwrap(), &queued);
    let queued_id = open(&queued);
    check_scenes(
        &state,
        &queued_id,
        &queued,
        &original_pixels,
        [EDITED, EDITED, EDITED_WITHOUT_SHAPE, EDITED_WITHOUT_SHAPE],
    );

    if let Some(font) = std::env::var_os("NINEHUNDREDPDF_TEST_FONT") {
        let font_copy = dir.join("rotated-objects-font.pdf");
        let selection = object(&pages[3], Kind::Text, Some(BEFORE)).bounds.clone();
        check_written(
            replace(
                &id,
                3,
                selection,
                UNICODE,
                &font_copy,
                Some(path_string(Path::new(&font))),
            )
            .unwrap(),
            &font_copy,
        );
        let font_id = open(&font_copy);
        check_scenes(
            &state,
            &font_id,
            &font_copy,
            &original_pixels,
            [
                ORIGINAL,
                ORIGINAL,
                ORIGINAL,
                Scene {
                    text: UNICODE,
                    ..ORIGINAL
                },
            ],
        );
        file::close_document(state.clone(), font_id).unwrap();
    }
    assert_eq!(fs::read(&source).unwrap(), original);
    for doc in [
        id,
        image_id,
        shape_id,
        directed_id,
        resized_id,
        deleted_id,
        queued_id,
    ] {
        file::close_document(state.clone(), doc).unwrap();
    }
}

fn object<'a>(
    page: &'a DirectPageObjectInspection,
    kind: Kind,
    label: Option<&str>,
) -> &'a DirectPageObject {
    page.objects
        .iter()
        .find(|obj| {
            obj.kind == kind && label.is_none_or(|value| obj.label.as_deref() == Some(value))
        })
        .unwrap_or_else(|| {
            panic!(
                "missing {kind:?} {label:?} on page {}: {:?}",
                page.page_index + 1,
                page.warnings
            )
        })
}

fn object_id(object: &DirectPageObject) -> String {
    object.object_id.clone().expect("editable fixture object")
}

fn check_written(result: edit::DirectTextEditResult, path: &Path) {
    assert!(result.supported, "{}", result.reason);
    assert_eq!(result.output_path, Some(path_string(path)));
}

fn render_page(state: &tauri::State<'_, AppState>, id: &str, page: u32) -> RgbImage {
    let rendered = render::render_page(state.clone(), id.into(), page, 72.).unwrap();
    image::load_from_memory(&decode_standard(&rendered.data).unwrap())
        .unwrap()
        .to_rgb8()
}

fn assert_text(state: &tauri::State<'_, AppState>, id: &str, page: u32, text: &str) {
    let extracted = search::extract_page_text(state.clone(), id.into(), page).unwrap();
    assert_eq!(extracted.matches(text).count(), 1, "{extracted:?}");
    assert_eq!(extracted.matches(NEIGHBOR).count(), 1, "{extracted:?}");
    if text != BEFORE {
        assert!(!extracted.contains(BEFORE), "{extracted:?}");
    }
}

fn check_scenes(
    state: &tauri::State<'_, AppState>,
    id: &str,
    path: &Path,
    source_pixels: &[RgbImage; 4],
    scenes: [Scene; 4],
) {
    let pdf = LopdfDocument::load(path).unwrap();
    let page_ids = pdf.get_pages();
    assert_eq!(page_ids.len(), ROTATIONS.len());
    for (index, (rotation, scene)) in ROTATIONS.into_iter().zip(scenes).enumerate() {
        let page = index as u32;
        let page_id = page_ids[&(page + 1)];
        assert_eq!(
            inherited(&pdf, page_id, b"Rotate").as_i64().unwrap(),
            rotation
        );
        for (key, expected) in [
            (b"CropBox".as_slice(), CROP),
            (b"MediaBox".as_slice(), MEDIA),
        ] {
            let actual: Vec<_> = inherited(&pdf, page_id, key)
                .as_array()
                .unwrap()
                .iter()
                .map(|value| value.as_float().unwrap())
                .collect();
            assert_eq!(actual, expected.map(|value| value as f32));
        }
        let inspected = edit::inspect_direct_page_objects(state.clone(), id.into(), page).unwrap();
        let dimensions = if rotation % 180 == 0 {
            (310, 210)
        } else {
            (210, 310)
        };
        assert_eq!(
            (inspected.page_width, inspected.page_height),
            (dimensions.0 as f64, dimensions.1 as f64)
        );
        assert_bounds(
            object(&inspected, Kind::Image, None),
            &display_rect(rotation, scene.image),
        );
        if let Some(shape) = scene.shape {
            assert_bounds(
                object(&inspected, Kind::Shape, None),
                &display_rect(rotation, shape),
            );
        } else {
            assert!(!inspected.objects.iter().any(|obj| obj.kind == Kind::Shape));
        }
        assert_text(state, id, page, scene.text);
        let pixels = render_page(state, id, page);
        assert_eq!(pixels.dimensions(), dimensions);
        let [x, y, w, h] = scene.image;
        for (u, v, color) in [
            (0.25, 0.75, [255, 0, 0]),
            (0.75, 0.75, [255, 255, 0]),
            (0.25, 0.25, [0, 0, 255]),
            (0.75, 0.25, [0, 255, 255]),
        ] {
            assert_eq!(
                sample(&pixels, rotation, x + u * w, y + v * h),
                Rgb(color),
                "{rotation}° image quadrant ({u}, {v})"
            );
        }
        if let Some([x, y, w, h]) = scene.shape {
            assert_eq!(
                sample(&pixels, rotation, x + w / 2., y + h / 2.),
                Rgb([0, 255, 0])
            );
        }
        let mut allowed = Vec::new();
        if scene.image != IMAGE_FROM {
            allowed.extend([IMAGE_FROM, scene.image]);
            assert_eq!(sample(&pixels, rotation, 94., 95.), Rgb([255, 255, 255]));
        }
        if scene.shape != Some(SHAPE_FROM) {
            allowed.push(SHAPE_FROM);
            allowed.extend(scene.shape);
            assert_eq!(sample(&pixels, rotation, 218., 137.), Rgb([255, 255, 255]));
        }
        if scene.text != BEFORE {
            allowed.push(TEXT_AREA);
            assert!(contains_ink(&pixels, &display_rect(rotation, TEXT_AREA)));
        }
        assert_unchanged_outside(&source_pixels[index], &pixels, rotation, &allowed);
    }
}

fn assert_bounds(object: &DirectPageObject, expected: &Bounds) {
    let actual = object.bounds.as_ref().unwrap();
    for (actual, expected) in [
        (actual.x, expected.x),
        (actual.y, expected.y),
        (actual.width, expected.width),
        (actual.height, expected.height),
    ] {
        assert!((actual - expected).abs() < 0.02, "{object:?}");
    }
}

fn display_point(rotation: i64, raw_x: f64, raw_y: f64) -> (f64, f64) {
    let (x, y) = (raw_x - 40., raw_y - 55.);
    match rotation {
        0 => (x, y),
        90 => (y, 310. - x),
        180 => (310. - x, 210. - y),
        270 => (210. - y, x),
        _ => unreachable!("quarter turn fixture"),
    }
}

fn display_rect(rotation: i64, [x, y, width, height]: Rect) -> Bounds {
    let (x1, y1) = display_point(rotation, x, y);
    let (x2, y2) = display_point(rotation, x + width, y + height);
    Bounds {
        x: x1.min(x2),
        y: y1.min(y2),
        width: (x1 - x2).abs(),
        height: (y1 - y2).abs(),
    }
}

fn sample(image: &RgbImage, rotation: i64, x: f64, y: f64) -> Rgb<u8> {
    let (x, y) = display_point(rotation, x, y);
    *image.get_pixel(x.floor() as u32, image.height() - 1 - y.floor() as u32)
}

fn covers(rect: &Bounds, x: f64, y: f64, tolerance: f64) -> bool {
    (rect.x - tolerance..rect.x + rect.width + tolerance).contains(&x)
        && (rect.y - tolerance..rect.y + rect.height + tolerance).contains(&y)
}

fn contains_ink(image: &RgbImage, rect: &Bounds) -> bool {
    image.enumerate_pixels().any(|(x, y, pixel)| {
        covers(
            rect,
            x as f64 + 0.5,
            (image.height() - 1 - y) as f64 + 0.5,
            0.,
        ) && pixel.0.iter().all(|&channel| channel < 80)
    })
}

fn assert_unchanged_outside(before: &RgbImage, after: &RgbImage, rotation: i64, allowed: &[Rect]) {
    assert_eq!(before.dimensions(), after.dimensions());
    let allowed: Vec<_> = allowed
        .iter()
        .map(|&rect| display_rect(rotation, rect))
        .collect();
    for (x, y, pixel) in before.enumerate_pixels() {
        if pixel != after.get_pixel(x, y) {
            let bottom_y = before.height() - 1 - y;
            assert!(
                allowed
                    .iter()
                    .any(|rect| covers(rect, x as f64 + 0.5, bottom_y as f64 + 0.5, 1.)),
                "{rotation}° unexpected pixel change at {x},{y}"
            );
        }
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
        dictionary! {"Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica"},
    );
    let image = pdf.add_object(Stream::new(
        dictionary! {"Type" => "XObject", "Subtype" => "Image", "ColorSpace" => "DeviceRGB",
        "Width" => 2, "Height" => 2, "BitsPerComponent" => 8, "Interpolate" => false},
        vec![255, 0, 0, 255, 255, 0, 0, 0, 255, 0, 255, 255],
    ));
    let content = pdf.add_object(Stream::new(
        Dictionary::new(),
        concat!(
            "q 48 0 0 30 70 80 cm /Im0 Do Q\n",
            "0 1 0 rg 200 125 36 24 re f\n",
            "0 0 0 rg BT /F1 18 Tf 115 210 Td (Wide original rotation test) Tj ET\n",
            "BT /F1 12 Tf 115 180 Td (KEEP ROTATED) Tj ET\n",
        )
        .as_bytes()
        .to_vec(),
    ));
    let mut branches = Vec::new();
    for rotation in ROTATIONS {
        let parent = pdf.new_object_id();
        let page = pdf
            .add_object(dictionary! {"Type" => "Page", "Parent" => parent, "Contents" => content});
        pdf.objects.insert(parent, Object::Dictionary(dictionary! {
            "Type" => "Pages", "Parent" => root, "Count" => 1, "Kids" => vec![Object::Reference(page)],
            "Rotate" => rotation,
        }));
        branches.push(Object::Reference(parent));
    }
    pdf.objects.insert(root, Object::Dictionary(dictionary! {
        "Type" => "Pages", "Kids" => branches, "Count" => 4,
        "MediaBox" => MEDIA.map(Object::from).to_vec(),
        "CropBox" => CROP.map(Object::from).to_vec(),
        "Resources" => dictionary! {"Font" => dictionary! {"F1" => font}, "XObject" => dictionary! {"Im0" => image}},
    }));
    let catalog = pdf.add_object(dictionary! {"Type" => "Catalog", "Pages" => root});
    pdf.trailer.set("Root", catalog);
    pdf.save(path).unwrap();
}
