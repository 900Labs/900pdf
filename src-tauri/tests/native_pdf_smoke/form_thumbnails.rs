use std::fs;
use std::path::Path;

use image::RgbImage;
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};
use ninehundredpdf_lib::commands::{file, render};
use ninehundredpdf_lib::utils::base64::decode_standard;
use ninehundredpdf_lib::AppState;
use tauri::{Manager, State};

use super::{build_fixture_app, path_string, unique_temp_dir};

#[test]
fn thumbnails_can_omit_widgets_while_preserving_rotated_page_ink_and_annotations() {
    let temp_dir = unique_temp_dir();
    fs::create_dir_all(&temp_dir).unwrap();
    let filled = temp_dir.join("filled.pdf");
    let unfilled = temp_dir.join("no-widgets.pdf");
    write_fixture(&filled, true);
    write_fixture(&unfilled, false);

    let app = build_fixture_app(&temp_dir);
    let state = app.state::<AppState>();
    let filled = file::open_file(state.clone(), path_string(&filled), None).unwrap();
    let unfilled = file::open_file(state.clone(), path_string(&unfilled), None).unwrap();
    for (index, width) in [140, 120, 140, 120].into_iter().enumerate() {
        let index = index as u32;
        for width in [width, 317] {
            let normal = thumbnail(&state, &filled.doc_id, index, width, None);
            let explicit_default = thumbnail(&state, &filled.doc_id, index, width, Some(false));
            let form_free = thumbnail(&state, &filled.doc_id, index, width, Some(true));
            let expected = thumbnail(&state, &unfilled.doc_id, index, width, None);
            assert!(normal == explicit_default);
            assert_eq!(form_free.dimensions(), normal.dimensions());
            // Blue form lines extend into the widget. Green is a non-widget appearance.
            let blue = |p: &image::Rgb<u8>| p[2] > 170 && p[0] < 60 && p[1] < 60;
            let green = |p: &image::Rgb<u8>| p[1] > 150 && p[0] < 60 && p[2] < 60;
            let red = |p: &image::Rgb<u8>| p[0] > 170 && p[1] < 60 && p[2] < 60;
            assert!(form_free.pixels().any(blue));
            assert!(form_free.pixels().any(green));
            assert!(normal.pixels().any(red));
            assert!(!form_free.pixels().any(red));
            assert!(
                form_free == expected,
                "page {index} at width {width} must match the widget-free source exactly"
            );
        }
    }
    file::close_document(state.clone(), filled.doc_id).unwrap();
    file::close_document(state, unfilled.doc_id).unwrap();
    drop(app);
    fs::remove_dir_all(&temp_dir).unwrap();
}

fn thumbnail(
    state: &State<'_, AppState>,
    doc_id: &str,
    index: u32,
    width: u32,
    omit_form_data: Option<bool>,
) -> RgbImage {
    let png = render::render_thumbnail(state.clone(), doc_id.into(), index, width, omit_form_data)
        .unwrap();
    image::load_from_memory(&decode_standard(&png).unwrap())
        .unwrap()
        .to_rgb8()
}

fn write_fixture(path: &Path, filled: bool) {
    let mut pdf = Document::with_version("1.5");
    let pages = pdf.new_object_id();
    let contents = pdf.add_object(Stream::new(
        Dictionary::new(),
        b"0 0 1 rg 35 64 115 6 re f\n0 g 45 45 100 2 re f".to_vec(),
    ));
    let stamp = appearance(&mut pdf, 30, 22, b"0 .7 0 rg 0 0 30 22 re f");
    let widget = appearance(&mut pdf, 60, 50, b"1 0 0 rg 17 10 5 31 re f");
    let mut page_ids = Vec::new();
    let mut fields = Vec::new();
    for rotation in [0, 90, 180, 270] {
        let page_id = pdf.new_object_id();
        let stamp = pdf.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Stamp", "F" => 4,
            "Rect" => rect([115, 78, 145, 100]), "P" => page_id,
            "AP" => dictionary! { "N" => stamp },
        });
        let mut annotations = vec![Object::Reference(stamp)];
        if filled {
            let field = pdf.add_object(dictionary! {
                "Type" => "Annot", "Subtype" => "Widget", "F" => 4,
                "FT" => "Tx", "T" => Object::string_literal(format!("filled-{rotation}")),
                "V" => Object::string_literal("previous form value"),
                "Rect" => rect([45, 45, 105, 95]), "P" => page_id,
                "AP" => dictionary! { "N" => widget },
            });
            annotations.push(Object::Reference(field));
            fields.push(Object::Reference(field));
        }
        let page = dictionary! {
            "Type" => "Page", "Parent" => pages, "Contents" => contents,
            "Rotate" => rotation, "Annots" => annotations,
        };
        pdf.objects.insert(page_id, Object::Dictionary(page));
        page_ids.push(Object::Reference(page_id));
    }
    pdf.objects.insert(
        pages,
        Object::Dictionary(dictionary! {
            "Type" => "Pages", "Kids" => page_ids, "Count" => 4,
            "MediaBox" => rect([0, 0, 180, 140]), "CropBox" => rect([20, 10, 160, 130]),
            "Resources" => Dictionary::new(),
        }),
    );
    let mut catalog = dictionary! { "Type" => "Catalog", "Pages" => pages };
    if filled {
        catalog.set("AcroForm", dictionary! { "Fields" => fields });
    }
    let root = pdf.add_object(catalog);
    pdf.trailer.set("Root", root);
    pdf.save(path).unwrap();
}

fn appearance(pdf: &mut Document, width: i64, height: i64, paint: &[u8]) -> ObjectId {
    pdf.add_object(Stream::new(
        dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => rect([0, 0, width, height]) },
        paint.to_vec(),
    ))
}

fn rect(points: [i64; 4]) -> Vec<Object> {
    points.into_iter().map(Object::Integer).collect()
}
