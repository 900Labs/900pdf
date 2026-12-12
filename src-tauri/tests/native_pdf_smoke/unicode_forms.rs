use super::{find_form_field, path_string, write_form_pdf};
use lopdf::{Document, Object, ObjectId, StringFormat};
use ninehundredpdf_lib::commands::{file, forms};
use ninehundredpdf_lib::AppState;
use std::fs;
use std::path::Path;

const SWEDISH_FIELD: &str = "Förnamn";
const NON_LATIN_FIELD: &str = "नाम";
const CHOICE_FIELD: &str = "Ort";
const SWEDISH_VALUE: &str = "Åsa";
const NON_LATIN_VALUE: &str = "محمد";
const CHOICE_VALUE: &str = "東京";
const UNMARKED_VALUE: &[u8] = b"\xC3\x85sa";

pub(super) fn run(state: tauri::State<'_, AppState>, temp_dir: &Path) {
    let source = temp_dir.join("form-unicode.pdf");
    let filled = temp_dir.join("filled-form-unicode.pdf");
    write_unicode_form(&source);
    let original = fs::read(&source).unwrap();
    let opened = file::open_file(state.clone(), path_string(&source), None).unwrap();
    let fields = forms::get_form_fields(state.clone(), opened.doc_id.clone()).unwrap();

    let swedish = find_form_field(&fields, SWEDISH_FIELD);
    assert_eq!(swedish.label, "Förnamn – person");
    // Both UTF-8 and PDFDocEncoding can interpret these bytes. An unmarked
    // PDF string follows PDFDocEncoding, even when its bytes are valid UTF-8.
    assert_eq!(swedish.value, "Ã–sa");
    let non_latin = find_form_field(&fields, NON_LATIN_FIELD);
    assert_eq!(non_latin.label, "\u{FEFF}Name");
    assert_eq!(non_latin.value, "प्रिया");
    let choice = find_form_field(&fields, CHOICE_FIELD);
    assert_eq!(choice.value, "Malmö");
    assert_eq!(choice.options.len(), 2);
    assert_eq!(choice.options[0].label, "Malmö");
    assert!(choice.options[0].selected);
    assert_eq!(choice.options[1].label, "東京都");
    assert_eq!(choice.options[1].value, CHOICE_VALUE);
    assert!(!choice.options[1].selected);

    let save = |values: &[(&str, &str)], path: &Path| {
        forms::save_filled_form(
            state.clone(),
            opened.doc_id.clone(),
            values
                .iter()
                .map(|&(field_name, value)| forms::FormValueUpdate {
                    field_name: field_name.to_owned(),
                    value: value.to_owned(),
                })
                .collect(),
            path_string(path),
        )
        .unwrap()
    };
    let retained = temp_dir.join("retained-form-unicode.pdf");
    save(
        &[
            (SWEDISH_FIELD, &swedish.value),
            (NON_LATIN_FIELD, &non_latin.value),
        ],
        &retained,
    );
    let retained = Document::load(retained).unwrap();
    let retained_fields = field_ids(&retained);
    let retained_value = |index: usize| {
        retained
            .get_dictionary(retained_fields[index])
            .unwrap()
            .get(b"V")
            .unwrap()
            .as_str()
            .unwrap()
    };
    assert_eq!(retained_value(0), UNMARKED_VALUE);
    assert_eq!(
        retained_value(1),
        utf8_bom_string("प्रिया").as_str().unwrap()
    );

    let values = [
        (SWEDISH_FIELD, SWEDISH_VALUE),
        (NON_LATIN_FIELD, NON_LATIN_VALUE),
        (CHOICE_FIELD, CHOICE_VALUE),
    ];
    let result = save(&values, &filled);
    assert_eq!(result.field_count, 3);
    assert_eq!(fs::read(&source).unwrap(), original);
    file::close_document(state.clone(), opened.doc_id).unwrap();

    let saved = Document::load(&filled).unwrap();
    for (field_id, (_, expected)) in field_ids(&saved).into_iter().zip(values) {
        let value = saved.get_dictionary(field_id).unwrap().get(b"V").unwrap();
        let bytes = value.as_str().unwrap();
        let payload = bytes.strip_prefix(&[0xFE, 0xFF]).expect("UTF-16BE BOM");
        let units = payload.chunks_exact(2);
        assert!(units.remainder().is_empty());
        let units: Vec<_> = units
            .map(|pair| u16::from_be_bytes([pair[0], pair[1]]))
            .collect();
        assert_eq!(String::from_utf16(&units).unwrap(), expected);
    }

    let reopened = file::open_file(state.clone(), path_string(&filled), None).unwrap();
    let fields = forms::get_form_fields(state.clone(), reopened.doc_id.clone()).unwrap();
    for (name, value) in values {
        assert_eq!(find_form_field(&fields, name).value, value);
    }
    let choice = find_form_field(&fields, CHOICE_FIELD);
    assert!(!choice.options[0].selected);
    assert!(choice.options[1].selected);
    file::close_document(state.clone(), reopened.doc_id).unwrap();

    let hidden = temp_dir.join("hidden-widget.pdf");
    let mut document = saved;
    let id = field_ids(&document)[0];
    let flags = document.add_object(Object::Integer(6)); // Hidden and Print
    document.get_dictionary_mut(id).unwrap().set("F", flags);
    document.save(&hidden).unwrap();
    let reopened = file::open_file(state.clone(), path_string(&hidden), None).unwrap();
    let fields = forms::get_form_fields(state.clone(), reopened.doc_id.clone()).unwrap();
    let field = find_form_field(&fields, SWEDISH_FIELD);
    assert_eq!(field.value, SWEDISH_VALUE);
    assert!(field.widgets.is_empty());
    assert!(!find_form_field(&fields, CHOICE_FIELD).widgets.is_empty());
    file::close_document(state, reopened.doc_id).unwrap();
}

fn write_unicode_form(path: &Path) {
    write_form_pdf(path);
    let mut document = Document::load(path).unwrap();
    document.version = "2.0".to_string();
    let page = document.get_pages()[&1];
    document.get_dictionary_mut(page).unwrap().set("Rotate", 90);
    let ids = field_ids(&document);

    let swedish = document.get_dictionary_mut(ids[0]).unwrap();
    swedish.set("T", utf16be_string(SWEDISH_FIELD));
    swedish.set("TU", Object::string_literal(b"F\xF6rnamn \x85 person"));
    swedish.set("V", Object::string_literal(UNMARKED_VALUE));

    let non_latin = document.get_dictionary_mut(ids[1]).unwrap();
    non_latin.set("FT", "Tx");
    non_latin.set("T", utf8_bom_string(NON_LATIN_FIELD));
    non_latin.set("TU", utf8_bom_string("\u{FEFF}Name"));
    non_latin.set("V", utf8_bom_string("प्रिया"));
    non_latin.set("DA", Object::string_literal("/F1 10 Tf 0 g"));
    non_latin.remove(b"AS");

    let choice = document.get_dictionary_mut(ids[2]).unwrap();
    choice.set("T", Object::string_literal(CHOICE_FIELD));
    choice.set("V", utf16be_string("Malmö"));
    choice.set(
        "Opt",
        vec![
            utf8_bom_string("Malmö"),
            Object::Array(vec![
                utf8_bom_string(CHOICE_VALUE),
                utf16be_string("東京都"),
            ]),
        ],
    );
    document.save(path).unwrap();
}

fn field_ids(document: &Document) -> Vec<ObjectId> {
    document
        .catalog()
        .unwrap()
        .get_deref(b"AcroForm", document)
        .unwrap()
        .as_dict()
        .unwrap()
        .get(b"Fields")
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .map(|field| field.as_reference().unwrap())
        .collect()
}

fn utf16be_string(text: &str) -> Object {
    let mut bytes = vec![0xFE, 0xFF];
    bytes.extend(text.encode_utf16().flat_map(u16::to_be_bytes));
    Object::String(bytes, StringFormat::Hexadecimal)
}

fn utf8_bom_string(text: &str) -> Object {
    let mut bytes = vec![0xEF, 0xBB, 0xBF];
    bytes.extend_from_slice(text.as_bytes());
    Object::String(bytes, StringFormat::Hexadecimal)
}
