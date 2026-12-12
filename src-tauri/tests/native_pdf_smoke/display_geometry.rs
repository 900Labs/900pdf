use super::path_string;
use lopdf::{dictionary, Dictionary, Document, Object, Stream};
use ninehundredpdf_lib::commands::{annotate, file, forms, protect, render, search};
use ninehundredpdf_lib::pdf_engine::TextBounds;
use ninehundredpdf_lib::storage::annotations::{AnnotationBounds, AnnotationInput, AnnotationType};
use ninehundredpdf_lib::utils::base64::decode_standard;
use ninehundredpdf_lib::AppState;
use std::path::Path;
use tauri::State;

const ROTATIONS: [u16; 4] = [0, 90, 180, 270];
const LABEL: &str = "GREEN42";

pub(super) fn run(state: State<'_, AppState>, temp_dir: &Path) {
    let path = temp_dir.join("display-geometry.pdf");
    write_fixture(&path, [30, 20, 190, 115]);
    let doc_id = file::open_file(state.clone(), path_string(&path), None)
        .unwrap()
        .doc_id;
    let matches =
        search::search_document(state.clone(), doc_id.clone(), LABEL.into(), true).unwrap();
    assert_eq!(matches.len(), 4);
    assert!(
        search::search_document(state.clone(), doc_id.clone(), "CROPPED".into(), true)
            .unwrap()
            .is_empty()
    );
    let fields = forms::get_form_fields(state.clone(), doc_id.clone()).unwrap();

    let expected_widget_rects = [
        [20.0, 25.0, 38.0, 37.0],
        [25.0, 122.0, 37.0, 140.0],
        [122.0, 58.0, 140.0, 70.0],
        [58.0, 20.0, 70.0, 38.0],
    ];
    let expected_clipped_rects = [
        [0.0, 23.0, 8.0, 35.0],
        [23.0, 152.0, 35.0, 160.0],
        [152.0, 60.0, 160.0, 72.0],
        [60.0, 0.0, 72.0, 8.0],
    ];

    for (index, rotation) in ROTATIONS.into_iter().enumerate() {
        let page_index = index as u32;
        let layer =
            search::extract_page_text_layer(state.clone(), doc_id.clone(), page_index).unwrap();
        assert_eq!(layer.rotation, rotation);
        assert_eq!(
            layer
                .spans
                .iter()
                .map(|span| span.text.as_str())
                .collect::<String>(),
            LABEL
        );

        let page = render::render_page(state.clone(), doc_id.clone(), page_index, 72.0).unwrap();
        let image = image::load_from_memory(&decode_standard(&page.data).unwrap())
            .unwrap()
            .to_rgb8();
        assert_eq!(
            image.dimensions(),
            if index % 2 == 0 { (160, 95) } else { (95, 160) }
        );
        let display_width = image.width() as f32;
        let display_height = image.height() as f32;
        let ink: Vec<_> = image
            .enumerate_pixels()
            .filter(|(_, _, color)| color[0] < 65 && color[1] > 170 && color[2] < 65)
            .map(|(x, y, _)| (x as f32 + 0.5, display_height - y as f32 - 0.5))
            .collect();
        assert!(!ink.is_empty());
        assert_eq!(matches[index].page_index, page_index);
        assert_eq!(matches[index].bounds.len(), 1);
        let hit = &matches[index].bounds[0];
        assert_inside_page(hit, display_width, display_height);
        assert!(
            ink.iter().all(|&(x, y)| contains_ink(hit, x, y)),
            "{rotation}: {hit:?}"
        );
        for span in &layer.spans {
            assert_inside_page(&span.bounds, display_width, display_height);
            assert!(
                ink.iter().any(|&(x, y)| contains_ink(&span.bounds, x, y)),
                "{rotation}: {span:?}"
            );
        }

        for (prefix, expected) in [
            ("visible", expected_widget_rects[index]),
            ("clipped", expected_clipped_rects[index]),
        ] {
            let field = fields
                .iter()
                .find(|field| field.name == format!("{prefix}-{rotation}"))
                .unwrap();
            assert_eq!(field.widgets.len(), 1);
            let widget = &field.widgets[0];
            assert_eq!(widget.page_index, page_index);
            assert_eq!(widget.rotation, rotation);
            assert_eq!(widget.clipped, prefix == "clipped", "{prefix}-{rotation}");
            let rect = &widget.rect;
            for (actual, expected) in [rect.left, rect.bottom, rect.right, rect.top]
                .into_iter()
                .zip(expected)
            {
                assert!((actual - expected).abs() < 0.01, "{rotation}: {rect:?}");
            }
        }
        let hidden = fields
            .iter()
            .find(|field| field.name == format!("hidden-{rotation}"))
            .unwrap();
        assert!(hidden.widgets.is_empty());
    }

    for (kind, query) in [
        (protect::RedactionSearchKind::ExactText, LABEL),
        (protect::RedactionSearchKind::CustomRegex, r"GREEN\d+"),
    ] {
        let hits = protect::search_redaction_targets(
            state.clone(),
            doc_id.clone(),
            kind,
            query.into(),
            true,
        )
        .unwrap();
        assert_eq!(hits.len(), 4);
        for (hit, search) in hits.iter().zip(&matches) {
            assert_eq!(hit.page_index, search.page_index);
            let bounds = &search.bounds[0];
            assert!((hit.bounds.x - bounds.x).abs() < 0.01);
            assert!((hit.bounds.y - bounds.y).abs() < 0.01);
            assert!((hit.bounds.width - bounds.width).abs() < 0.01);
            assert!((hit.bounds.height - bounds.height).abs() < 0.01);
        }
    }
    file::close_document(state.clone(), doc_id).unwrap();
    save_annotation_inside_media_box(state, temp_dir);
}

fn save_annotation_inside_media_box(state: State<'_, AppState>, temp_dir: &Path) {
    let source = temp_dir.join("display-geometry-extended-crop.pdf");
    let output = temp_dir.join("display-geometry-annotation.pdf");
    // Reversed corners and a crop extending beyond the right media edge.
    write_fixture(&source, [280, 115, 30, 20]);
    let opened = file::open_file(state.clone(), path_string(&source), None).unwrap();
    let page_index = 1; // 90° clockwise
    let bounds = AnnotationBounds {
        x: 65.0,
        y: 80.0,
        width: 18.0,
        height: 36.0,
    };
    annotate::create_annotation(
        state.clone(),
        opened.doc_id.clone(),
        AnnotationInput {
            page_index,
            annotation_type: AnnotationType::Highlight,
            color: Some("#0000FF".into()),
            bounds: bounds.clone(),
            content: None,
            status: None,
            stroke: None,
        },
    )
    .unwrap();
    file::save_file(state.clone(), opened.doc_id.clone(), path_string(&output)).unwrap();
    file::close_document(state.clone(), opened.doc_id).unwrap();

    let reopened = file::open_file(state.clone(), path_string(&output), None).unwrap();
    let page =
        render::render_page(state.clone(), reopened.doc_id.clone(), page_index, 72.0).unwrap();
    let image = image::load_from_memory(&decode_standard(&page.data).unwrap())
        .unwrap()
        .to_rgb8();
    assert_eq!(image.dimensions(), (95, 190));
    let expected = TextBounds {
        x: bounds.x,
        y: bounds.y,
        width: bounds.width,
        height: bounds.height,
    };
    let mut colored = 0;
    for (x, y, color) in image.enumerate_pixels() {
        if color[2].saturating_sub(color[0].max(color[1])) > 60 {
            colored += 1;
            let x = x as f32 + 0.5;
            let y = image.height() as f32 - y as f32 - 0.5;
            assert!(
                contains_ink(&expected, x, y),
                "saved highlight rendered at ({x}, {y}), outside {expected:?}"
            );
        }
    }
    assert!(colored > 100, "the reopened copy must render the highlight");
    file::close_document(state, reopened.doc_id).unwrap();
}

fn assert_inside_page(bounds: &TextBounds, width: f32, height: f32) {
    assert!(bounds.x >= 0.0 && bounds.y >= 0.0, "{bounds:?}");
    assert!(bounds.width > 0.0 && bounds.height > 0.0, "{bounds:?}");
    assert!(bounds.x + bounds.width <= width + 0.01, "{bounds:?}");
    assert!(bounds.y + bounds.height <= height + 0.01, "{bounds:?}");
}

fn contains_ink(bounds: &TextBounds, x: f32, y: f32) -> bool {
    let margin = 1.0;
    x >= bounds.x - margin
        && x <= bounds.x + bounds.width + margin
        && y >= bounds.y - margin
        && y <= bounds.y + bounds.height + margin
}

fn write_fixture(path: &Path, crop_box: [i64; 4]) {
    let mut pdf = Document::with_version("1.5");
    let pages = pdf.new_object_id();
    let font = pdf.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
    });
    let fonts = dictionary! { "F1" => font };
    let mut page_ids = Vec::new();
    let mut fields = Vec::new();
    for rotation in ROTATIONS {
        let page = pdf.new_object_id();
        let mut widgets = Vec::new();
        for (name, rect) in [
            ("visible", [50, 45, 68, 57]),
            ("clipped", [24, 43, 38, 55]),
            ("hidden", [0, 2, 20, 15]),
        ] {
            widgets.push(Object::Reference(pdf.add_object(dictionary! {
                "Type" => "Annot",
                "Subtype" => "Widget",
                "FT" => "Tx",
                "T" => Object::string_literal(format!("{name}-{rotation}")),
                "Rect" => rect.into_iter().map(Object::Integer).collect::<Vec<_>>(),
                "P" => page,
                "DA" => Object::string_literal("/F1 8 Tf 0 g"),
            })));
        }
        fields.extend(widgets.iter().cloned());
        let content = format!(
            "0 1 0 rg BT /F1 14 Tf 74 42 Td ({LABEL}) Tj ET\n0 0 0 rg BT /F1 10 Tf 15 7 Td (CROPPED) Tj ET"
        );
        let contents = pdf.add_object(Stream::new(Dictionary::new(), content.into_bytes()));
        let mut page_dict = dictionary! {
            "Type" => "Page", "Parent" => pages, "Contents" => contents,
        };
        if rotation % 180 == 0 {
            page_dict.set("Annots", widgets);
        } else {
            page_dict.set("Annots", pdf.add_object(widgets));
        }
        if rotation != 270 {
            page_dict.set("Rotate", i64::from(rotation));
        }
        pdf.objects.insert(page, Object::Dictionary(page_dict));
        page_ids.push(Object::Reference(page));
    }
    let crop = pdf.add_object(
        crop_box
            .into_iter()
            .map(Object::Integer)
            .collect::<Vec<_>>(),
    );
    pdf.objects.insert(
        pages,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Kids" => page_ids,
            "Count" => 4,
            "Rotate" => 270,
            "MediaBox" => vec![0.into(), 0.into(), 220.into(), 130.into()],
            "CropBox" => crop,
            "Resources" => dictionary! { "Font" => fonts.clone() },
        }),
    );
    let acroform = pdf.add_object(dictionary! {
        "Fields" => fields, "DR" => dictionary! { "Font" => fonts },
    });
    let catalog = pdf
        .add_object(dictionary! { "Type" => "Catalog", "Pages" => pages, "AcroForm" => acroform });
    pdf.trailer.set("Root", catalog);
    pdf.save(path).unwrap();
}
