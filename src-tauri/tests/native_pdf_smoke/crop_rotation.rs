use std::fs;
use std::path::Path;

use image::RgbImage;
use lopdf::{dictionary, Dictionary, Document, Object, Stream};
use ninehundredpdf_lib::commands::{edit, file, render, search};
use ninehundredpdf_lib::utils::{base64::decode_standard, error::AppError};
use ninehundredpdf_lib::AppState;
use tauri::{Manager, State};

use super::{build_fixture_app, path_string, unique_temp_dir};

#[test]
fn crop_and_rotate_respect_visible_page_geometry() {
    let temp_dir = unique_temp_dir();
    fs::create_dir_all(&temp_dir).unwrap();
    let app = build_fixture_app(&temp_dir);
    let state = app.state::<AppState>();
    let source = temp_dir.join("geometry-source.pdf");
    let cropped = temp_dir.join("geometry-cropped.pdf");
    let rotated = temp_dir.join("geometry-rotated.pdf");
    write_fixture(&source);
    let source_bytes = fs::read(&source).unwrap();
    let opened = file::open_file(state.clone(), path_string(&source), None).unwrap();
    let margins = edit::CropMargins {
        left: 11.,
        bottom: 7.,
        right: 13.,
        top: 5.,
    };
    edit::crop_pages(
        state.clone(),
        opened.doc_id.clone(),
        vec![0, 1, 2, 3, 4],
        margins,
        path_string(&cropped),
    )
    .unwrap();
    let copy = file::open_file(state.clone(), path_string(&cropped), None).unwrap();
    let output = Document::load(&cropped).unwrap();
    let expected_boxes = [
        [51., 42., 167., 115.],
        [45., 46., 173., 107.],
        [53., 40., 169., 113.],
        [47., 48., 175., 109.],
        [31., 42., 207., 130.],
    ];
    for (number, page_id) in output.get_pages() {
        let index = number - 1;
        let original = render_page(&state, &opened.doc_id, index);
        let actual = render_page(&state, &copy.doc_id, index);
        if let Some(expected_box) = expected_boxes.get(index as usize) {
            let written_box = output
                .get_dictionary(page_id)
                .unwrap()
                .get(b"CropBox")
                .unwrap()
                .as_array()
                .unwrap()
                .iter()
                .map(|value| value.as_float().unwrap())
                .collect::<Vec<_>>();
            assert_eq!(written_box.as_slice(), expected_box, "page {number}");
            let expected = image::imageops::crop_imm(
                &original,
                11,
                5,
                original.width() - 24,
                original.height() - 12,
            )
            .to_image();
            assert_eq!(actual.dimensions(), expected.dimensions(), "page {number}");
            assert!(
                actual == expected,
                "page {number} should trim the displayed edges"
            );
        } else {
            assert!(actual == original, "unselected page should be unchanged");
        }
    }
    for doc in [&opened, &copy] {
        assert!(
            search::search_document(state.clone(), doc.doc_id.clone(), "HIDDEN".into(), true)
                .unwrap()
                .is_empty()
        );
    }
    file::close_document(state.clone(), copy.doc_id).unwrap();

    edit::rotate_pages(
        state.clone(),
        opened.doc_id.clone(),
        vec![0, 1, 2, 3],
        90,
        path_string(&rotated),
    )
    .unwrap();
    let copy = file::open_file(state.clone(), path_string(&rotated), None).unwrap();
    for (index, expected) in [90, 180, 270, 0, 0, 90].into_iter().enumerate() {
        let layer =
            search::extract_page_text_layer(state.clone(), copy.doc_id.clone(), index as u32)
                .unwrap();
        assert_eq!(layer.rotation, expected, "page {}", index + 1);
    }
    let output = Document::load(&rotated).unwrap();
    let zero_rotation_page = output.get_pages()[&4];
    assert_eq!(
        output
            .get_dictionary(zero_rotation_page)
            .unwrap()
            .get(b"Rotate")
            .unwrap(),
        &Object::Integer(0),
        "zero rotation must override the page tree's inherited 90 degrees"
    );
    file::close_document(state.clone(), copy.doc_id).unwrap();
    file::close_document(state.clone(), opened.doc_id).unwrap();
    assert_eq!(fs::read(&source).unwrap(), source_bytes);

    let invalid_path = temp_dir.join("geometry-invalid.pdf");
    let mut invalid = Document::load(&source).unwrap();
    let invalid_page = invalid.get_pages()[&2];
    let page = invalid.get_dictionary_mut(invalid_page).unwrap();
    page.set("CropBox", rectangle([300, 300, 400, 400]));
    page.set("Rotate", 45);
    invalid.save(&invalid_path).unwrap();
    let bad_doc = file::open_file(state.clone(), path_string(&invalid_path), None).unwrap();
    let previous_crop = fs::read(&cropped).unwrap();
    let previous_rotation = fs::read(&rotated).unwrap();
    let err = edit::crop_pages(
        state.clone(),
        bad_doc.doc_id.clone(),
        vec![0, 1],
        margins,
        path_string(&cropped),
    )
    .unwrap_err();
    assert!(matches!(err, AppError::PdfEngine(message) if message.contains("page box")));
    let err = edit::rotate_pages(
        state.clone(),
        bad_doc.doc_id.clone(),
        vec![0, 1],
        90,
        path_string(&rotated),
    )
    .unwrap_err();
    assert!(matches!(err, AppError::PdfEngine(message) if message.contains("rotation")));
    assert_eq!(fs::read(&cropped).unwrap(), previous_crop);
    assert_eq!(fs::read(&rotated).unwrap(), previous_rotation);
    file::close_document(state, bad_doc.doc_id).unwrap();
    drop(app);
    fs::remove_dir_all(&temp_dir).unwrap();
}

fn render_page(state: &State<'_, AppState>, doc_id: &str, page_index: u32) -> RgbImage {
    let render = render::render_page(state.clone(), doc_id.into(), page_index, 72.).unwrap();
    image::load_from_memory(&decode_standard(&render.data).unwrap())
        .unwrap()
        .to_rgb8()
}

fn rectangle(coords: [i64; 4]) -> Vec<Object> {
    coords.into_iter().map(Object::Integer).collect()
}

fn write_fixture(path: &Path) {
    let mut pdf = Document::with_version("1.5");
    let pages = pdf.new_object_id();
    let font = pdf.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
    });
    let crop = pdf.add_object(rectangle([180, 120, 40, 35]));
    let rotation = pdf.add_object(Object::Integer(90));
    let page_rotation = pdf.add_object(Object::Integer(270));
    let media = pdf.add_object(rectangle([10, 15, 220, 150]));
    let contents = pdf.add_object(Stream::new(
        Dictionary::new(),
        b"1 0 0 rg 12 50 25 34 re f\n0 .7 0 rg 45 39 40 34 re f\n\
          0 0 1 rg 95 43 70 30 re f\n0 .6 .8 rg 50 98 110 20 re f\n\
          0 0 0 rg BT /F1 8 Tf 30 25 Td (HIDDEN) Tj ET\n\
          BT /F1 8 Tf 80 75 Td (VISIBLE) Tj ET"
            .to_vec(),
    ));
    let mut page_ids = Vec::new();
    for (local_rotation, local_crop) in [
        (
            Some(Object::Integer(0)),
            Some(Object::Array(rectangle([40, 35, 180, 120]))),
        ),
        (None, None),
        (Some(Object::Integer(-180)), Some(Object::Reference(crop))),
        (Some(Object::Reference(page_rotation)), None),
        (
            Some(Object::Integer(0)),
            Some(Object::Array(rectangle([20, 35, 250, 135]))),
        ),
        (None, None),
    ] {
        let mut page = dictionary! { "Type" => "Page", "Parent" => pages, "Contents" => contents };
        if let Some(rotation) = local_rotation {
            page.set("Rotate", rotation);
        }
        if let Some(crop) = local_crop {
            page.set("CropBox", crop);
        }
        page_ids.push(Object::Reference(pdf.add_object(page)));
    }
    pdf.objects.insert(
        pages,
        Object::Dictionary(dictionary! {
            "Type" => "Pages", "Kids" => page_ids, "Count" => 6,
            "Rotate" => rotation, "CropBox" => crop, "MediaBox" => media,
            "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } },
        }),
    );
    let root = pdf.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    pdf.trailer.set("Root", root);
    pdf.save(path).unwrap();
}
