use std::collections::BTreeSet;
use std::fs;

use lopdf::{dictionary, Document, Object, ObjectId, Stream};
use ninehundredpdf_lib::commands::{edit, file, forms};
use ninehundredpdf_lib::utils::error::AppError;
use ninehundredpdf_lib::AppState;
use tauri::Manager;

use super::{build_fixture_app, find_form_field, path_string, unique_temp_dir, write_form_pdf};

#[test]
fn duplicate_form_pages_keep_separately_editable_fields() {
    let temp_dir = unique_temp_dir();
    fs::create_dir_all(&temp_dir).unwrap();
    let source = temp_dir.join("source.pdf");
    let duplicate = temp_dir.join("duplicate.pdf");
    let filled = temp_dir.join("filled.pdf");
    write_form_pdf(&source);
    let mut document = Document::load(&source).unwrap();
    let fields = field_ids(&document);
    let appearance = document.add_object(Stream::new(
        dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => vec![0.into(), 0.into(), 188.into(), 24.into()] },
        b"0.9 g 0 0 188 24 re f".to_vec(),
    ));
    let text = document.get_dictionary_mut(fields[0]).unwrap();
    text.set("T", lopdf::text_string("Ålder"));
    text.set("AP", dictionary! { "N" => appearance, "R" => appearance });
    let unchecked = document.add_object(Stream::new(
        dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => vec![0.into(), 0.into(), 16.into(), 16.into()] },
        b"0 G 1 1 14 14 re S".to_vec(),
    ));
    let checked = document.add_object(Stream::new(
        dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => vec![0.into(), 0.into(), 16.into(), 16.into()] },
        b"0 G 1 1 14 14 re S 1 1 14 14 l S".to_vec(),
    ));
    let states = document.add_object(dictionary! { "Off" => unchecked, "Accepted" => checked });
    let checkbox_appearance = document.add_object(dictionary! { "N" => states });
    let checkbox = document.get_dictionary_mut(fields[1]).unwrap();
    checkbox.set("AP", checkbox_appearance);
    checkbox.set("V", "Accepted");
    checkbox.set("AS", "Accepted");
    document
        .get_dictionary_mut(fields[2])
        .unwrap()
        .set("T", lopdf::text_string("Ålder (copy 1)"));
    document.save(&source).unwrap();
    let original = fs::read(&source).unwrap();

    let app = build_fixture_app(&temp_dir);
    let state = app.state::<AppState>();
    let opened = file::open_file(state.clone(), path_string(&source), None).unwrap();
    edit::duplicate_pages(
        state.clone(),
        opened.doc_id.clone(),
        vec![0],
        path_string(&duplicate),
    )
    .unwrap();
    assert_eq!(fs::read(&source).unwrap(), original);

    let reopened = file::open_file(state.clone(), path_string(&duplicate), None).unwrap();
    assert_eq!(reopened.page_count, 2);
    let fields = forms::get_form_fields(state.clone(), reopened.doc_id.clone()).unwrap();
    assert_eq!(fields.len(), 6);
    for (name, value, page) in [
        ("Ålder", "Sam", 0),
        ("agree", "true", 0),
        ("Ålder (copy 1)", "CA", 0),
        ("Ålder (copy 2)", "Sam", 1),
        ("agree (copy 1)", "true", 1),
        ("Ålder (copy 1) (copy 1)", "CA", 1),
    ] {
        let field = find_form_field(&fields, name);
        assert_eq!(field.value, value);
        assert_eq!(field.widgets.len(), 1);
        assert_eq!(field.widgets[0].page_index, page);
    }

    let saved = Document::load(&duplicate).unwrap();
    let mut annotation_ids = BTreeSet::new();
    let mut appearances = Vec::new();
    for page in saved.get_pages().into_values() {
        let annotations = saved
            .get_dictionary(page)
            .unwrap()
            .get_deref(b"Annots", &saved)
            .unwrap()
            .as_array()
            .unwrap();
        assert_eq!(annotations.len(), 3);
        for annotation in annotations {
            let id = annotation.as_reference().unwrap();
            assert!(annotation_ids.insert(id));
            let widget = saved.get_dictionary(id).unwrap();
            assert_eq!(widget.get(b"P").unwrap().as_reference().unwrap(), page);
            if let Ok(b"Tx") = widget.get(b"FT").and_then(Object::as_name) {
                let appearance = saved.get_dict_in_dict(widget, b"AP").unwrap();
                let normal = appearance.get(b"N").unwrap().as_reference().unwrap();
                let rollover = appearance.get(b"R").unwrap().as_reference().unwrap();
                assert_eq!(normal, rollover, "one shared stream per widget");
                appearances.push(normal);
            }
        }
    }
    assert_eq!(annotation_ids, field_ids(&saved).into_iter().collect());
    assert_eq!(appearances.len(), 2);
    assert_ne!(appearances[0], appearances[1]);
    assert_eq!(
        saved.get_object(appearances[0]).unwrap(),
        saved.get_object(appearances[1]).unwrap()
    );

    forms::save_filled_form(
        state.clone(),
        reopened.doc_id.clone(),
        fields
            .iter()
            .map(|field| forms::FormValueUpdate {
                field_name: field.name.clone(),
                value: match field.name.as_str() {
                    "Ålder" => "Original edit".into(),
                    "Ålder (copy 2)" => "Duplicate edit".into(),
                    "agree (copy 1)" => "false".into(),
                    _ => field.value.clone(),
                },
            })
            .collect(),
        path_string(&filled),
    )
    .unwrap();
    let filled_doc = file::open_file(state.clone(), path_string(&filled), None).unwrap();
    let filled_fields = forms::get_form_fields(state.clone(), filled_doc.doc_id.clone()).unwrap();
    assert_eq!(
        find_form_field(&filled_fields, "Ålder").value,
        "Original edit"
    );
    assert_eq!(
        find_form_field(&filled_fields, "Ålder (copy 2)").value,
        "Duplicate edit"
    );
    assert_eq!(find_form_field(&filled_fields, "agree").value, "true");
    assert_eq!(
        find_form_field(&filled_fields, "agree (copy 1)").value,
        "false"
    );
    let saved = Document::load(&filled).unwrap();
    for (page, expected) in saved
        .get_pages()
        .into_values()
        .zip([b"Accepted".as_slice(), b"Off"])
    {
        let page = saved.get_dictionary(page).unwrap();
        let annotations = page
            .get_deref(b"Annots", &saved)
            .unwrap()
            .as_array()
            .unwrap();
        let checkbox = saved
            .get_dictionary(annotations[1].as_reference().unwrap())
            .unwrap();
        let states = saved
            .get_dict_in_dict(checkbox, b"AP")
            .unwrap()
            .get_deref(b"N", &saved)
            .unwrap()
            .as_dict()
            .unwrap();
        assert_eq!(checkbox.get(b"V").unwrap().as_name().unwrap(), expected);
        assert_eq!(checkbox.get(b"AS").unwrap().as_name().unwrap(), expected);
        assert!(states.has(expected));
    }
    for doc_id in [filled_doc.doc_id, reopened.doc_id, opened.doc_id] {
        file::close_document(state.clone(), doc_id).unwrap();
    }
    drop(app);
    fs::remove_dir_all(temp_dir).unwrap();
}

#[test]
fn duplicate_hierarchical_form_page_preserves_the_source_and_destination() {
    let temp_dir = unique_temp_dir();
    fs::create_dir_all(&temp_dir).unwrap();
    let source = temp_dir.join("nested.pdf");
    let existing = temp_dir.join("existing.pdf");
    let missing = temp_dir.join("missing.pdf");
    write_form_pdf(&source);
    write_form_pdf(&existing);
    let destination_bytes = fs::read(&existing).unwrap();
    let mut document = Document::load(&source).unwrap();
    let mut fields = field_ids(&document);
    let widget = fields[0];
    let parent = document.add_object(dictionary! {
        "T" => lopdf::text_string("Applicant"),
        "FT" => "Tx",
        "V" => lopdf::text_string("Sam"),
        "Kids" => vec![Object::Reference(widget)],
    });
    let widget_dictionary = document.get_dictionary_mut(widget).unwrap();
    for key in [b"T".as_slice(), b"FT", b"V"] {
        widget_dictionary.remove(key);
    }
    widget_dictionary.set("Parent", parent);
    fields[0] = parent;
    let form = document
        .catalog()
        .unwrap()
        .get(b"AcroForm")
        .unwrap()
        .as_reference()
        .unwrap();
    document.get_dictionary_mut(form).unwrap().set(
        "Fields",
        fields
            .into_iter()
            .map(Object::Reference)
            .collect::<Vec<_>>(),
    );
    document.save(&source).unwrap();
    let original = fs::read(&source).unwrap();

    let app = build_fixture_app(&temp_dir);
    let state = app.state::<AppState>();
    let opened = file::open_file(state.clone(), path_string(&source), None).unwrap();
    assert_duplication_rejected(state.clone(), &opened.doc_id, &existing);
    assert_duplication_rejected(state.clone(), &opened.doc_id, &missing);
    assert_eq!(fs::read(&source).unwrap(), original);
    assert_eq!(fs::read(&existing).unwrap(), destination_bytes);
    assert!(!missing.exists());
    let fields = forms::get_form_fields(state.clone(), opened.doc_id.clone()).unwrap();
    let original = find_form_field(&fields, "Applicant");
    assert_eq!(original.value, "Sam");
    assert_eq!(original.widgets[0].page_index, 0);
    file::close_document(state, opened.doc_id).unwrap();
    drop(app);
    fs::remove_dir_all(temp_dir).unwrap();
}

#[test]
fn specialized_widgets_keep_their_values_out_of_plain_overlays_and_filled_updates() {
    let temp_dir = unique_temp_dir();
    fs::create_dir_all(&temp_dir).unwrap();
    let source = temp_dir.join("specialized.pdf");
    let output = temp_dir.join("filled.pdf");
    write_form_pdf(&source);
    let mut document = Document::load(&source).unwrap();
    let ids = field_ids(&document);
    let password_flag = document.add_object(Object::Integer(1 << 13));
    document
        .get_dictionary_mut(ids[0])
        .unwrap()
        .set("Ff", password_flag);
    let choices = vec![lopdf::text_string("CA"), lopdf::text_string("NY")];
    let list = document.get_dictionary_mut(ids[2]).unwrap();
    list.set("Ff", 1 << 21);
    list.set("V", choices.clone());
    document.save(&source).unwrap();

    let app = build_fixture_app(&temp_dir);
    let state = app.state::<AppState>();
    let opened = file::open_file(state.clone(), path_string(&source), None).unwrap();
    let fields = forms::get_form_fields(state.clone(), opened.doc_id.clone()).unwrap();
    for name in ["applicant.name", "state"] {
        let field = find_form_field(&fields, name);
        assert_eq!(field.field_type, "unsupported");
        assert!(field.value.is_empty());
        assert_eq!(field.widgets.len(), 1);
        assert!(forms::save_filled_form(
            state.clone(),
            opened.doc_id.clone(),
            vec![forms::FormValueUpdate {
                field_name: name.into(),
                value: String::new()
            }],
            path_string(&output)
        )
        .is_err());
        assert!(!output.exists());
    }
    assert_duplication_rejected(state.clone(), &opened.doc_id, &output);
    forms::save_filled_form(
        state.clone(),
        opened.doc_id.clone(),
        vec![forms::FormValueUpdate {
            field_name: "agree".into(),
            value: "false".into(),
        }],
        path_string(&output),
    )
    .unwrap();
    let filled = Document::load(&output).unwrap();
    let ids = field_ids(&filled);
    assert_eq!(
        filled
            .get_dictionary(ids[0])
            .unwrap()
            .get(b"V")
            .unwrap()
            .as_str()
            .unwrap(),
        b"Sam"
    );
    assert_eq!(
        filled
            .get_dictionary(ids[2])
            .unwrap()
            .get(b"V")
            .unwrap()
            .as_array()
            .unwrap(),
        &choices
    );
    file::close_document(state, opened.doc_id).unwrap();
    drop(app);
    fs::remove_dir_all(temp_dir).unwrap();
}

#[test]
fn duplicate_form_page_rejects_an_indirect_button_flag_or_malformed_appearance() {
    let temp_dir = unique_temp_dir();
    fs::create_dir_all(&temp_dir).unwrap();
    let source = temp_dir.join("source.pdf");
    let indirect_flags = temp_dir.join("indirect-flags.pdf");
    let malformed_appearance = temp_dir.join("malformed-appearance.pdf");
    let output = temp_dir.join("output.pdf");
    write_form_pdf(&source);
    let mut document = Document::load(&source).unwrap();
    let fields = field_ids(&document);
    let radio_flag = document.add_object(Object::Integer(1 << 15));
    document
        .get_dictionary_mut(fields[1])
        .unwrap()
        .set("Ff", radio_flag);
    document.save(&indirect_flags).unwrap();
    document
        .get_dictionary_mut(fields[1])
        .unwrap()
        .remove(b"Ff");
    let cycle = document.new_object_id();
    document
        .objects
        .insert(cycle, dictionary! { "On" => cycle }.into());
    document
        .get_dictionary_mut(fields[1])
        .unwrap()
        .set("AP", dictionary! { "N" => cycle });
    document.save(&malformed_appearance).unwrap();

    let app = build_fixture_app(&temp_dir);
    let state = app.state::<AppState>();
    for source in [indirect_flags, malformed_appearance] {
        let opened = file::open_file(state.clone(), path_string(&source), None).unwrap();
        assert_duplication_rejected(state.clone(), &opened.doc_id, &output);
        assert!(!output.exists());
        file::close_document(state.clone(), opened.doc_id).unwrap();
    }
    drop(app);
    fs::remove_dir_all(temp_dir).unwrap();
}

fn assert_duplication_rejected(
    state: tauri::State<'_, AppState>,
    doc_id: &str,
    output: &std::path::Path,
) {
    let error =
        edit::duplicate_pages(state, doc_id.to_owned(), vec![0], path_string(output)).unwrap_err();
    assert!(
        matches!(error, AppError::InvalidInput(message) if message.contains("Cannot duplicate pages with this PDF form structure"))
    );
}

fn field_ids(document: &Document) -> Vec<ObjectId> {
    document
        .catalog()
        .unwrap()
        .get_deref(b"AcroForm", document)
        .unwrap()
        .as_dict()
        .unwrap()
        .get_deref(b"Fields", document)
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|field| field.as_reference().unwrap())
        .collect()
}
