use super::*;
use edit::{DirectEditBounds, DirectPageObjectAction as Action, DirectPageObjectKind as Kind};
use lopdf::{dictionary, Dictionary, Object, Stream};

pub(super) fn run(state: tauri::State<'_, AppState>, dir: &Path) {
    let source = dir.join("objects-source.pdf");
    let replaced = dir.join("objects-replaced.pdf");
    let moved = dir.join("objects-moved.pdf");
    let deleted = dir.join("objects-deleted.pdf");
    let refused = dir.join("objects-refused.pdf");
    let existing = dir.join("objects-existing.pdf");
    let alias = dir.join("objects-alias.pdf");
    write_fixture(&source, false);
    let original = fs::read(&source).unwrap();
    fs::write(&existing, b"existing output").unwrap();
    fs::hard_link(&source, &alias).unwrap();

    let open = |path: &Path| {
        file::open_file(state.clone(), path_string(path), None)
            .unwrap()
            .doc_id
    };
    let inspect =
        |id: &str| edit::inspect_direct_page_objects(state.clone(), id.into(), 0).unwrap();
    let replace = |id: &str, bounds, text: &str, path: &Path| {
        edit::replace_direct_text(
            state.clone(),
            id.into(),
            0,
            bounds,
            text.into(),
            "Edited".into(),
            path_string(path),
        )
    };
    let edit_object = |id: &str, object: &str, action, bounds, path: &Path| {
        edit::edit_direct_page_object(
            state.clone(),
            id.into(),
            0,
            object.into(),
            action,
            bounds,
            path_string(path),
        )
    };
    let id = open(&source);
    let inspection = inspect(&id);
    let old_image = object_id(&inspection, Kind::Image);
    let text = inspection
        .objects
        .iter()
        .find(|obj| obj.kind == Kind::Text)
        .unwrap();
    let partial = replace(&id, None, "Orig", &refused).unwrap();
    assert!(!partial.supported && partial.output_path.is_none());
    assert!(partial.reason.contains("exact"));
    let duplicate = dir.join("objects-duplicate.pdf");
    write_fixture(&duplicate, true);
    let duplicate_id = open(&duplicate);
    let ambiguous = replace(&duplicate_id, None, "Original", &refused).unwrap();
    assert!(!ambiguous.supported && ambiguous.output_path.is_none());
    file::close_document(state.clone(), duplicate_id).unwrap();

    for path in [&source, &alias, &existing] {
        assert!(replace(&id, None, "Original", path).is_err());
        assert!(edit_object(&id, old_image, Action::Delete, None, path).is_err());
    }
    assert!(same_file::is_same_file(&source, &alias).unwrap());
    assert_eq!(fs::read(&existing).unwrap(), b"existing output");
    let text_moved = dir.join("objects-text-moved.pdf");
    let text_deleted = dir.join("objects-text-deleted.pdf");
    let target = DirectEditBounds {
        x: 120.,
        y: 110.,
        width: 90.,
        height: 24.,
    };
    let result = edit_object(
        &id,
        object_id(&inspection, Kind::Text),
        Action::Transform,
        Some(target),
        &text_moved,
    )
    .unwrap();
    check_written(result, &text_moved);
    let next = open(&text_moved);
    let hits =
        search::search_document(state.clone(), next.clone(), "Original".into(), true).unwrap();
    assert_eq!(hits.len(), 1);
    let b = &hits[0].bounds[0];
    assert!(
        b.x >= 119. && b.y >= 100. && b.width > 60.,
        "unexpected text bounds {b:?}"
    );
    let result = edit_object(
        &next,
        object_id(&inspect(&next), Kind::Text),
        Action::Delete,
        None,
        &text_deleted,
    )
    .unwrap();
    check_written(result, &text_deleted);
    file::close_document(state.clone(), next).unwrap();

    let result = replace(&id, text.bounds.clone(), "Original", &replaced).unwrap();
    check_written(result, &replaced);
    annotate::create_annotation(
        state.clone(),
        id.clone(),
        AnnotationInput {
            page_index: 0,
            annotation_type: AnnotationType::Redaction,
            color: None,
            bounds: AnnotationBounds {
                x: 10.,
                y: 160.,
                width: 60.,
                height: 20.,
            },
            content: None,
            status: None,
            stroke: None,
        },
    )
    .unwrap();
    for result in [
        replace(&id, None, "Original", &refused),
        edit_object(&id, old_image, Action::Delete, None, &refused),
    ] {
        assert!(result.unwrap_err().to_string().contains("redaction"));
    }
    assert!(!refused.exists());
    assert_eq!(fs::read(&source).unwrap(), original);
    file::close_document(state.clone(), id).unwrap();

    let id = open(&replaced);
    let before = fs::read(&replaced).unwrap();
    assert!(matches!(
        edit_object(&id, old_image, Action::Delete, None, &refused),
        Err(AppError::InvalidInput(_))
    ));
    let inspection = inspect(&id);
    let image = object_id(&inspection, Kind::Image);
    let target = DirectEditBounds {
        x: 160.,
        y: 100.,
        width: 75.,
        height: 38.,
    };
    let outside = DirectEditBounds {
        x: 240.,
        ..target.clone()
    };
    assert!(edit_object(&id, image, Action::Transform, Some(outside), &refused).is_err());
    assert!(!refused.exists());
    let result = edit_object(&id, image, Action::Transform, Some(target), &moved).unwrap();
    check_written(result, &moved);
    assert_eq!(fs::read(&replaced).unwrap(), before);
    file::close_document(state.clone(), id).unwrap();

    let id = open(&moved);
    let before = fs::read(&moved).unwrap();
    let inspection = inspect(&id);
    let shape = object_id(&inspection, Kind::Shape);
    let result = edit_object(&id, shape, Action::Delete, None, &deleted).unwrap();
    check_written(result, &deleted);
    assert_eq!(fs::read(&moved).unwrap(), before);

    file::close_document(state.clone(), id).unwrap();

    // Replacing an open file invalidates even a previously inspected object.
    let stale = dir.join("objects-stale.pdf");
    fs::copy(&moved, &stale).unwrap();
    let id = open(&stale);
    let inspection = inspect(&id);
    let shape = object_id(&inspection, Kind::Shape);
    fs::rename(&duplicate, &stale).unwrap();
    let error = edit_object(&id, shape, Action::Delete, None, &refused).unwrap_err();
    assert!(error.to_string().contains("changed on disk"));
    assert!(!refused.exists());
    file::close_document(state.clone(), id).unwrap();

    let id = open(&deleted);
    assert!(!inspect(&id)
        .objects
        .iter()
        .any(|obj| obj.kind == Kind::Shape));
    for (index, expected) in [(0, "Edited"), (1, "Untouched")] {
        let text = search::extract_page_text(state.clone(), id.clone(), index).unwrap();
        assert_eq!(text.trim(), expected);
        let page = render::render_page(state.clone(), id.clone(), index, 72.).unwrap();
        let pixels = image::load_from_memory(&decode_standard(&page.data).unwrap())
            .unwrap()
            .to_rgb8();
        assert_eq!(pixels.dimensions(), (260, 200));
        let color = |x: u32, y: u32| pixels.get_pixel(x, 199 - y).0;
        if index == 0 {
            assert_eq!(color(50, 50), [255, 255, 255]);
            assert_eq!(color(125, 60), [255, 255, 255]);
            assert_eq!(color(200, 125), [255, 0, 0]);
        } else {
            assert_eq!(color(125, 60), [255, 0, 0]);
        }
    }
    file::close_document(state, id).unwrap();
}

fn object_id(inspection: &edit::DirectPageObjectInspection, kind: Kind) -> &str {
    inspection
        .objects
        .iter()
        .find(|object| object.kind == kind)
        .and_then(|object| object.object_id.as_deref())
        .expect("expected an editable object")
}

fn check_written(result: edit::DirectTextEditResult, path: &Path) {
    assert!(result.supported, "{}", result.reason);
    assert_eq!(result.output_path, Some(path_string(path)));
}

// The same red image is painted on both pages. Editing one occurrence must
// preserve the other and use display coordinates relative to the cropped page.
fn write_fixture(path: &Path, duplicate: bool) {
    let mut pdf = LopdfDocument::with_version("1.5");
    let pages = pdf.new_object_id();
    let font = pdf.add_object(
        dictionary! {"Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica"},
    );
    let image = pdf.add_object(Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "ColorSpace" => "DeviceRGB",
            "Width" => 1, "Height" => 1, "BitsPerComponent" => 8,
        },
        vec![255, 0, 0],
    ));
    let resources = pdf.add_object(dictionary! {
        "Font" => dictionary! { "F1" => font },
        "XObject" => dictionary! { "Im0" => image },
    });
    let mut kids = Vec::new();
    for label in ["Original", "Untouched"] {
        let mut content = format!("BT /F1 14 Tf 20 180 Td ({label}) Tj ET\n");
        if duplicate {
            content.push_str("BT /F1 14 Tf 100 180 Td (Original) Tj ET\n");
        }
        content.push_str("0 1 0 rg 30 55 60 40 re f\nq 50 0 0 25 120 70 cm /Im0 Do Q\n");
        let stream = pdf.add_object(Stream::new(Dictionary::new(), content.into_bytes()));
        kids.push(Object::Reference(pdf.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages, "Resources" => resources,
            "MediaBox" => vec![0.into(), 0.into(), 300.into(), 230.into()],
            "CropBox" => vec![10.into(), 20.into(), 270.into(), 220.into()],
            "Contents" => stream,
        })));
    }
    pdf.objects.insert(
        pages,
        Object::Dictionary(dictionary! {
            "Type" => "Pages", "Count" => 2, "Kids" => kids
        }),
    );
    let root = pdf.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    pdf.trailer.set("Root", root);
    pdf.save(path).unwrap();
}
