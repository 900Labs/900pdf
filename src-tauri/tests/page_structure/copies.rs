use super::*;

#[test]
fn inserted_blanks_match_the_displayed_page_unless_a_size_is_given() {
    let workspace = Workspace::new();
    let app = fixture_app(&workspace);
    let state = app.state::<AppState>();
    let source = workspace.0.join("blank-anchor.pdf");
    write_nested_pdf(&source, "Blank anchors", 0);
    let original = fs::read(&source).unwrap();
    let artwork = render_pages(&state, &source);
    let opened = file::open_file(state.clone(), path_string(&source), None).unwrap();

    for (name, anchor, size, expected) in [
        ("start", None, None, (284, 358)),
        ("turned", Some(1), None, (228, 424)),
        ("custom", Some(1), Some((170., 100.)), (170, 100)),
    ] {
        let path = workspace.0.join(format!("blank-{name}.pdf"));
        edit::insert_blank_pages(
            state.clone(),
            opened.doc_id.clone(),
            anchor,
            2,
            size.map(|(w, _)| w),
            size.map(|(_, h)| h),
            path_string(&path),
        )
        .unwrap();
        let mut pages = render_pages(&state, &path);
        let at = anchor.map_or(0, |index| index as usize + 1);
        for blank in pages.drain(at..at + 2) {
            assert_eq!(
                image::load_from_memory(&blank)
                    .unwrap()
                    .to_rgb8()
                    .dimensions(),
                expected,
                "{name}"
            );
            assert!(!has_artwork(&blank));
        }
        assert!(pages == artwork, "The original pages changed");
    }
    file::close_document(state, opened.doc_id).unwrap();
    assert!(fs::read(source).unwrap() == original);
}

#[test]
fn extracted_duplicate_owns_its_annotations_and_drops_omitted_destinations() {
    let workspace = Workspace::new();
    let app = fixture_app(&workspace);
    let state = app.state::<AppState>();
    for indirect in [false, true] {
        let source = workspace.0.join(format!("links-{indirect}.pdf"));
        let duplicate = workspace.0.join(format!("copies-{indirect}.pdf"));
        let extracted = workspace.0.join(format!("extracted-{indirect}.pdf"));
        write_nested_pdf(&source, "Links", 0);
        if indirect {
            add_form_and_layer(&source, "Field", false);
        }
        let mut pdf = Document::load(&source).unwrap();
        let body = pdf.get_pages()[&2];
        let mut entries = pdf
            .get_dictionary(body)
            .unwrap()
            .get(b"Annots")
            .unwrap()
            .as_array()
            .unwrap()
            .clone();
        let link = entries[0].as_reference().unwrap();
        pdf.get_dictionary_mut(link).unwrap().set("P", body);
        if indirect {
            // Include a popup and a reply along with the original link and widget.
            let note = pdf.new_object_id();
            let note_alias = pdf.add_object(Object::Reference(note));
            let popup = pdf.add_object(dictionary! {
                "Type" => "Annot", "Subtype" => "Popup", "Parent" => note_alias, "P" => body,
                "Rect" => vec![60.into(), 25.into(), 110.into(), 90.into()],
            });
            let no_popup = pdf.add_object(Object::Null);
            let popup_alias = pdf.add_object(Object::Reference(popup));
            pdf.objects.insert(
                note,
                dictionary! {
                    "Type" => "Annot", "Subtype" => "Text", "Popup" => popup_alias, "P" => body,
                    "IRT" => Object::Null,
                    "Rect" => vec![60.into(), 75.into(), 76.into(), 91.into()],
                }
                .into(),
            );
            entries.extend([
                note.into(),
                popup.into(),
                dictionary! {
                    "Type" => "Annot", "Subtype" => "Text", "IRT" => note_alias, "P" => body,
                    "Popup" => no_popup,
                    "Rect" => vec![80.into(), 75.into(), 96.into(), 91.into()],
                }
                .into(),
            ]);
            let annots = pdf.add_object(Object::Array(entries));
            pdf.get_dictionary_mut(body).unwrap().set("Annots", annots);
        }
        pdf.save(&source).unwrap();
        let original = fs::read(&source).unwrap();
        let opened = file::open_file(state.clone(), path_string(&source), None).unwrap();
        edit::duplicate_pages(
            state.clone(),
            opened.doc_id.clone(),
            vec![1],
            path_string(&duplicate),
        )
        .unwrap();
        file::close_document(state.clone(), opened.doc_id).unwrap();
        let pdf = Document::load(&duplicate).unwrap();
        let pages = pdf.get_pages();
        assert_eq!(pages.len(), 3);
        check_annotations(&pdf, pages[&2], Some(pages[&1]), indirect);
        check_annotations(&pdf, pages[&3], Some(pages[&1]), indirect);

        let copy = fs::read(&duplicate).unwrap();
        let opened = file::open_file(state.clone(), path_string(&duplicate), None).unwrap();
        edit::extract_pages(
            state.clone(),
            opened.doc_id.clone(),
            vec![2],
            path_string(&extracted),
        )
        .unwrap();
        file::close_document(state.clone(), opened.doc_id).unwrap();
        let pdf = Document::load(&extracted).unwrap();
        let pages = pdf.get_pages();
        assert_eq!(pages.len(), 1);
        check_annotations(&pdf, pages[&1], None, indirect);
        assert!(fs::read(source).unwrap() == original);
        assert!(fs::read(duplicate).unwrap() == copy);
    }
}

fn check_annotations(pdf: &Document, owner: ObjectId, target: Option<ObjectId>, mixed: bool) {
    let entries = pdf
        .get_dictionary(owner)
        .unwrap()
        .get_deref(b"Annots", pdf)
        .unwrap()
        .as_array()
        .unwrap();
    assert_eq!(entries.len(), if mixed { 5 } else { 1 });
    let annotations = entries
        .iter()
        .map(|entry| pdf.dereference(entry).unwrap().1.as_dict().unwrap())
        .collect::<Vec<_>>();
    for annotation in &annotations {
        assert_eq!(annotation.get(b"P").unwrap().as_reference().unwrap(), owner);
    }
    let link = annotations[0];
    assert_eq!(link.get(b"Dest").ok().map(destination_page), target);
    if mixed {
        assert_eq!(
            annotations[1].get(b"Subtype").unwrap().as_name().unwrap(),
            b"Widget"
        );
        for (index, key, target) in [(2, "Popup", 3), (3, "Parent", 2), (4, "IRT", 2)] {
            let relation = annotations[index].get(key.as_bytes()).unwrap();
            assert_eq!(
                pdf.dereference(relation).unwrap().0,
                Some(entries[target].as_reference().unwrap()),
                "{key}"
            );
        }
    }
}

#[test]
fn rejects_missing_annotation_relations_before_creating_or_replacing_output() {
    let workspace = Workspace::new();
    let app = fixture_app(&workspace);
    let state = app.state::<AppState>();
    let existing = workspace.0.join("keep.pdf");
    write_nested_pdf(&existing, "Keep", 12);
    let previous = fs::read(&existing).unwrap();
    let unused = workspace.0.join("unused.pdf");
    for (key, subtype, target) in [
        ("Popup", "Text", "Popup"),
        ("Parent", "Popup", "Text"),
        ("IRT", "Text", "Text"),
    ] {
        let source = workspace.0.join(format!("missing-{key}.pdf"));
        write_nested_pdf(&source, "Missing relation", 0);
        let mut pdf = Document::load(&source).unwrap();
        let body = pdf.get_pages()[&2];
        let note = |kind: &str| {
            dictionary! {
                "Type" => "Annot", "Subtype" => kind, "P" => body,
                "Rect" => vec![60.into(), 25.into(), 110.into(), 90.into()],
            }
        };
        // The target exists but is outside the page's annotation array.
        let other = pdf.add_object(note(target));
        let mut item = note(subtype);
        item.set(key, other);
        let id = pdf.add_object(item);
        pdf.get_dictionary_mut(body)
            .unwrap()
            .set("Annots", vec![Object::Reference(id)]);
        pdf.save(&source).unwrap();
        let original = fs::read(&source).unwrap();
        let opened = file::open_file(state.clone(), path_string(&source), None).unwrap();
        for output in [&existing, &unused] {
            let error = edit::duplicate_pages(
                state.clone(),
                opened.doc_id.clone(),
                vec![1],
                path_string(output),
            )
            .unwrap_err();
            assert!(
                matches!(error, AppError::InvalidInput(message) if message.contains("annotation relationships"))
            );
            assert!(!unused.exists());
            assert!(fs::read(&existing).unwrap() == previous);
        }
        file::close_document(state.clone(), opened.doc_id).unwrap();
        assert!(fs::read(source).unwrap() == original);
    }
}
