//! Tauri commands for AcroForm inspection and filled-copy output.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;

use lopdf::{
    decode_text_string, text_string, Dictionary, Document as LopdfDocument, Object as LopdfObject,
    ObjectId as LopdfObjectId,
};
use pdfium_render::prelude::PdfRect;
use serde::{Deserialize, Serialize};

use crate::commands::file::{get_open_document, PendingOutput};
use crate::commands::output_safety::guard_outputs;
use crate::commands::pdf_write::{load_open_pdf, load_open_unencrypted_pdf_for_write};
use crate::pdf_engine::{geometry::PageGeometry, DocumentHandle};
use crate::utils::error::{AppError, AppResult};
use crate::AppState;

const FLAG_READ_ONLY: i64 = 1 << 0;
const FLAG_REQUIRED: i64 = 1 << 1;
const FLAG_TEXT_MULTILINE: i64 = 1 << 12;
pub(crate) const FLAG_TEXT_PASSWORD: i64 = 1 << 13;
const FLAG_BUTTON_RADIO: i64 = 1 << 15;
const FLAG_BUTTON_PUSHBUTTON: i64 = 1 << 16;
pub(crate) const FLAG_CHOICE_MULTI_SELECT: i64 = 1 << 21;
const ANNOTATION_HIDDEN: i64 = 1 << 1;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FormRect {
    pub left: f64,
    pub bottom: f64,
    pub right: f64,
    pub top: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FormFieldWidget {
    pub page_index: u32,
    /// Intrinsic clockwise page rotation in degrees.
    pub rotation: u16,
    /// Widget bounds in points from the bottom-left of the visible, rotated page.
    pub rect: FormRect,
    /// Only part of the original widget is visible inside the page crop.
    pub clipped: bool,
    pub export_value: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FormFieldOption {
    pub label: String,
    pub value: String,
    pub selected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct FormFieldDescriptor {
    pub name: String,
    pub label: String,
    pub field_type: String,
    pub value: String,
    pub read_only: bool,
    pub required: bool,
    pub multiline: bool,
    pub max_length: Option<u32>,
    pub options: Vec<FormFieldOption>,
    pub widgets: Vec<FormFieldWidget>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FormValueUpdate {
    pub field_name: String,
    pub value: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveFilledFormResult {
    pub output_path: String,
    pub field_count: u32,
}

#[derive(Debug, Clone, Default)]
struct FieldContext {
    full_name: String,
    label: Option<String>,
    field_type: Option<String>,
    flags: i64,
    value: Option<LopdfObject>,
    options: Option<LopdfObject>,
    max_length: Option<u32>,
}

#[derive(Debug, Clone)]
struct WidgetRef {
    id: LopdfObjectId,
    hidden: bool,
    page_index: u32,
    rect: FormRect,
    export_value: Option<String>,
}

#[derive(Debug, Clone)]
struct FieldEntry {
    id: LopdfObjectId,
    name: String,
    label: String,
    field_type: String,
    flags: i64,
    value: Option<LopdfObject>,
    options: Option<LopdfObject>,
    max_length: Option<u32>,
    widgets: Vec<WidgetRef>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FormFieldKind {
    Text,
    Checkbox,
    Radio,
    Choice,
    Signature,
    Unsupported,
}

#[tauri::command]
pub fn get_form_fields(
    state: tauri::State<'_, AppState>,
    doc_id: String,
) -> AppResult<Vec<FormFieldDescriptor>> {
    let handle = get_open_document(&state, &doc_id)?;
    let document = load_open_pdf(&handle)?;
    let descriptors = display_form_fields(&handle, extract_form_fields(&document)?)?;

    log::info!(
        "get_form_fields: doc={} -> {} field(s)",
        doc_id,
        descriptors.len()
    );

    Ok(descriptors)
}

#[tauri::command]
pub fn save_filled_form(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    values: Vec<FormValueUpdate>,
    output_path: String,
) -> AppResult<SaveFilledFormResult> {
    let guard = guard_outputs(Some(&state), &[PathBuf::from(&output_path)], &[])?;
    let handle = get_open_document(&state, &doc_id)?;
    let pending = PendingOutput::capture(guard.output(0))?;
    let mut document = load_open_unencrypted_pdf_for_write(&handle)?;
    let field_entries = extract_form_fields(&document)?;
    let field_by_name = field_entries
        .iter()
        .map(|field| (field.name.clone(), field.clone()))
        .collect::<HashMap<_, _>>();

    let mut seen = BTreeSet::new();
    for update in &values {
        if !seen.insert(update.field_name.clone()) {
            return Err(AppError::InvalidInput(format!(
                "Duplicate form value supplied for '{}'",
                update.field_name
            )));
        }
        let field = field_by_name.get(&update.field_name).ok_or_else(|| {
            AppError::InvalidInput(format!("No form field named '{}'", update.field_name))
        })?;
        apply_form_value(&mut document, field, &update.value)?;
    }

    set_need_appearances(&mut document)?;
    pending.write(|staging| {
        document.save(staging).map_err(|e| {
            AppError::FileSystem(format!(
                "Failed to save filled form to '{}': {:?}",
                output_path, e
            ))
        })?;
        Ok(())
    })?;

    log::info!(
        "save_filled_form: doc={} wrote {} value(s) -> '{}'",
        doc_id,
        values.len(),
        output_path
    );

    Ok(SaveFilledFormResult {
        output_path,
        field_count: values.len() as u32,
    })
}

fn extract_form_fields(document: &LopdfDocument) -> AppResult<Vec<FieldEntry>> {
    let acroform = match document
        .catalog()
        .ok()
        .and_then(|catalog| catalog.get_deref(b"AcroForm", document).ok())
        .and_then(|object| object.as_dict().ok())
    {
        Some(acroform) => acroform,
        None => return Ok(Vec::new()),
    };

    let fields = match acroform.get(b"Fields").and_then(LopdfObject::as_array) {
        Ok(fields) => fields,
        Err(_) => return Ok(Vec::new()),
    };

    let page_index_by_annotation = page_annotation_index(document);
    let mut entries = Vec::new();
    for object in fields {
        collect_field_entries(
            document,
            object,
            FieldContext::default(),
            &page_index_by_annotation,
            &mut entries,
        )?;
    }

    entries.sort_by(|left, right| {
        let left_page = left
            .widgets
            .first()
            .map(|widget| widget.page_index)
            .unwrap_or(u32::MAX);
        let right_page = right
            .widgets
            .first()
            .map(|widget| widget.page_index)
            .unwrap_or(u32::MAX);
        left_page
            .cmp(&right_page)
            .then_with(|| left.name.cmp(&right.name))
    });

    Ok(entries)
}

fn collect_field_entries(
    document: &LopdfDocument,
    object: &LopdfObject,
    parent_context: FieldContext,
    page_index_by_annotation: &BTreeMap<LopdfObjectId, u32>,
    entries: &mut Vec<FieldEntry>,
) -> AppResult<()> {
    let (field_id, dictionary) = resolve_field_dictionary(document, object)?;
    let context = merge_field_context(document, dictionary, &parent_context);
    let mut widgets = Vec::new();
    let mut child_field_count = 0;

    if is_widget(dictionary) {
        if let Some(widget) =
            widget_from_dictionary(document, field_id, dictionary, page_index_by_annotation)
        {
            widgets.push(widget);
        }
    }

    if let Ok(kids) = dictionary.get(b"Kids").and_then(LopdfObject::as_array) {
        for kid in kids {
            let (kid_id, kid_dictionary) = resolve_field_dictionary(document, kid)?;
            if is_widget(kid_dictionary) && !kid_dictionary.has(b"T") && !kid_dictionary.has(b"FT")
            {
                if let Some(widget) = widget_from_dictionary(
                    document,
                    kid_id,
                    kid_dictionary,
                    page_index_by_annotation,
                ) {
                    widgets.push(widget);
                }
            } else {
                child_field_count += 1;
                collect_field_entries(
                    document,
                    kid,
                    context.clone(),
                    page_index_by_annotation,
                    entries,
                )?;
            }
        }
    }

    if child_field_count == 0 {
        if let Some(field_type) = &context.field_type {
            if !context.full_name.is_empty() {
                entries.push(FieldEntry {
                    id: field_id,
                    name: context.full_name.clone(),
                    label: context
                        .label
                        .clone()
                        .filter(|label| !label.trim().is_empty())
                        .unwrap_or_else(|| context.full_name.clone()),
                    field_type: field_type.clone(),
                    flags: context.flags,
                    value: context.value.clone(),
                    options: context.options.clone(),
                    max_length: context.max_length,
                    widgets,
                });
            }
        }
    }

    Ok(())
}

fn resolve_field_dictionary<'a>(
    document: &'a LopdfDocument,
    object: &'a LopdfObject,
) -> AppResult<(LopdfObjectId, &'a Dictionary)> {
    match object {
        LopdfObject::Reference(id) => {
            let dictionary = document
                .get_dictionary(*id)
                .map_err(|e| AppError::PdfEngine(format!("Failed to read form field: {:?}", e)))?;
            Ok((*id, dictionary))
        }
        LopdfObject::Dictionary(dictionary) => Ok(((0, 0), dictionary)),
        _ => Err(AppError::PdfEngine(
            "AcroForm field entry is not a dictionary".to_string(),
        )),
    }
}

fn merge_field_context(
    document: &LopdfDocument,
    dictionary: &Dictionary,
    parent: &FieldContext,
) -> FieldContext {
    let partial_name = dictionary.get(b"T").ok().and_then(pdf_text_string);
    let full_name = match (parent.full_name.as_str(), partial_name.as_deref()) {
        ("", Some(name)) => name.to_string(),
        (parent_name, Some(name)) if !name.is_empty() => format!("{}.{}", parent_name, name),
        (parent_name, _) => parent_name.to_string(),
    };

    FieldContext {
        full_name,
        label: dictionary
            .get(b"TU")
            .ok()
            .and_then(pdf_text_string)
            .or_else(|| partial_name.clone())
            .or_else(|| parent.label.clone()),
        field_type: dictionary
            .get_deref(b"FT", document)
            .ok()
            .and_then(pdf_name_string)
            .or_else(|| parent.field_type.clone()),
        flags: dictionary
            .get_deref(b"Ff", document)
            .ok()
            .and_then(pdf_integer)
            .unwrap_or(parent.flags),
        value: dictionary
            .get(b"V")
            .ok()
            .cloned()
            .or_else(|| parent.value.clone()),
        options: dictionary
            .get(b"Opt")
            .ok()
            .cloned()
            .or_else(|| parent.options.clone()),
        max_length: dictionary
            .get(b"MaxLen")
            .ok()
            .and_then(pdf_integer)
            .and_then(|value| u32::try_from(value).ok())
            .or(parent.max_length),
    }
}

fn page_annotation_index(document: &LopdfDocument) -> BTreeMap<LopdfObjectId, u32> {
    let mut result = BTreeMap::new();
    for (page_number, page_id) in document.get_pages() {
        let page_index = page_number.saturating_sub(1);
        let page = match document.get_dictionary(page_id) {
            Ok(page) => page,
            Err(_) => continue,
        };
        let annotations = match page
            .get_deref(b"Annots", document)
            .and_then(LopdfObject::as_array)
        {
            Ok(annotations) => annotations,
            Err(_) => continue,
        };
        for annotation in annotations {
            if let Ok(annotation_id) = annotation.as_reference() {
                result.insert(annotation_id, page_index);
            }
        }
    }
    result
}

fn widget_from_dictionary(
    document: &LopdfDocument,
    widget_id: LopdfObjectId,
    dictionary: &Dictionary,
    page_index_by_annotation: &BTreeMap<LopdfObjectId, u32>,
) -> Option<WidgetRef> {
    let page_index = page_index_by_annotation.get(&widget_id).copied()?;
    let rect = dictionary
        .get(b"Rect")
        .ok()
        .and_then(|object| form_rect_from_object(document, object))?;
    Some(WidgetRef {
        id: widget_id,
        hidden: dictionary
            .get_deref(b"F", document)
            .ok()
            .and_then(pdf_integer)
            .is_some_and(|flags| has_flag(flags, ANNOTATION_HIDDEN)),
        page_index,
        rect,
        export_value: widget_export_value(document, dictionary),
    })
}

fn display_form_fields(
    handle: &DocumentHandle,
    fields: Vec<FieldEntry>,
) -> AppResult<Vec<FormFieldDescriptor>> {
    let page_indices = fields
        .iter()
        .flat_map(|field| field.widgets.iter().map(|widget| widget.page_index))
        .collect::<BTreeSet<_>>();
    let geometries = if page_indices.is_empty() {
        BTreeMap::new()
    } else {
        handle.with_document(move |document| {
            page_indices
                .into_iter()
                .map(|index| Ok((index, PageGeometry::for_page_index(document, index)?)))
                .collect::<AppResult<BTreeMap<_, _>>>()
        })?
    };
    Ok(fields
        .into_iter()
        .map(|field| field_entry_to_descriptor(field, &geometries))
        .collect())
}

fn field_entry_to_descriptor(
    field: FieldEntry,
    geometries: &BTreeMap<u32, PageGeometry>,
) -> FormFieldDescriptor {
    let kind = classify_field(&field);
    let value = field_value_as_string(kind, field.value.as_ref());
    let options = match kind {
        FormFieldKind::Checkbox => checkbox_options(&field, &value),
        FormFieldKind::Radio => radio_options(&field, &value),
        FormFieldKind::Choice => choice_options(field.options.as_ref(), &value),
        _ => Vec::new(),
    };

    FormFieldDescriptor {
        name: field.name,
        label: field.label,
        field_type: field_kind_name(kind).to_string(),
        value,
        read_only: has_flag(field.flags, FLAG_READ_ONLY),
        required: has_flag(field.flags, FLAG_REQUIRED),
        multiline: kind == FormFieldKind::Text && has_flag(field.flags, FLAG_TEXT_MULTILINE),
        max_length: field.max_length,
        options,
        widgets: field
            .widgets
            .into_iter()
            // Hidden widgets still participate in saves, but must never become
            // visible through a replacement control on screen or in print.
            .filter(|widget| !widget.hidden)
            .filter_map(|widget| {
                let geometry = geometries.get(&widget.page_index)?;
                let (rect, clipped) =
                    geometry.display_rect_with_clipping(PdfRect::new_from_values(
                        widget.rect.bottom as f32,
                        widget.rect.left as f32,
                        widget.rect.top as f32,
                        widget.rect.right as f32,
                    ))?;
                Some(FormFieldWidget {
                    page_index: widget.page_index,
                    rotation: geometry.rotation,
                    clipped,
                    rect: FormRect {
                        left: f64::from(rect.left().value),
                        bottom: f64::from(rect.bottom().value),
                        right: f64::from(rect.right().value),
                        top: f64::from(rect.top().value),
                    },
                    export_value: widget.export_value,
                })
            })
            .collect(),
    }
}

fn apply_form_value(
    document: &mut LopdfDocument,
    field: &FieldEntry,
    value: &str,
) -> AppResult<()> {
    if has_flag(field.flags, FLAG_READ_ONLY) {
        return Err(AppError::InvalidInput(format!(
            "Field '{}' is read-only",
            field.name
        )));
    }

    match classify_field(field) {
        FormFieldKind::Text => {
            if let Some(max_length) = field.max_length {
                if value.chars().count() > max_length as usize {
                    return Err(AppError::InvalidInput(format!(
                        "Field '{}' exceeds maximum length {}",
                        field.name, max_length
                    )));
                }
            }
            set_text_field_value(document, field, value)
        }
        FormFieldKind::Choice => {
            if !choice_options(field.options.as_ref(), value).is_empty()
                && !choice_options(field.options.as_ref(), value)
                    .iter()
                    .any(|option| option.value == value)
            {
                return Err(AppError::InvalidInput(format!(
                    "Value '{}' is not a valid option for '{}'",
                    value, field.name
                )));
            }
            set_text_field_value(document, field, value)
        }
        FormFieldKind::Checkbox => {
            let checked = parse_bool_value(value).ok_or_else(|| {
                AppError::InvalidInput(format!(
                    "Checkbox field '{}' expects true or false",
                    field.name
                ))
            })?;
            let on_value = field
                .widgets
                .first()
                .and_then(|widget| widget.export_value.clone())
                .unwrap_or_else(|| "Yes".to_string());
            let value_name = if checked { on_value.as_str() } else { "Off" };
            set_field_value_object(document, field.id, pdf_name_object(value_name))?;
            for widget in &field.widgets {
                set_widget_appearance(document, widget.id, value_name)?;
            }
            Ok(())
        }
        FormFieldKind::Radio => {
            let allowed = radio_options(field, value);
            if !value.is_empty() && !allowed.iter().any(|option| option.value == value) {
                return Err(AppError::InvalidInput(format!(
                    "Value '{}' is not a valid radio option for '{}'",
                    value, field.name
                )));
            }
            set_field_value_object(
                document,
                field.id,
                pdf_name_object(if value.is_empty() { "Off" } else { value }),
            )?;
            for widget in &field.widgets {
                let selected = widget.export_value.as_deref() == Some(value);
                set_widget_appearance(
                    document,
                    widget.id,
                    if selected {
                        widget.export_value.as_deref().unwrap_or("Yes")
                    } else {
                        "Off"
                    },
                )?;
            }
            Ok(())
        }
        FormFieldKind::Signature | FormFieldKind::Unsupported => Err(AppError::InvalidInput(
            format!("Field '{}' cannot be filled by 900PDF yet", field.name),
        )),
    }
}

fn set_text_field_value(
    document: &mut LopdfDocument,
    field: &FieldEntry,
    value: &str,
) -> AppResult<()> {
    // The form panel submits unchanged fields as well. Keep their original
    // byte strings, including ambiguous unmarked values from older copies.
    if field.value.as_ref().and_then(pdf_text_string).as_deref() == Some(value) {
        return Ok(());
    }
    set_field_value_object(document, field.id, text_string(value))
}

fn set_field_value_object(
    document: &mut LopdfDocument,
    field_id: LopdfObjectId,
    value: LopdfObject,
) -> AppResult<()> {
    if field_id == (0, 0) {
        return Err(AppError::PdfEngine(
            "Cannot update direct AcroForm field dictionaries".to_string(),
        ));
    }

    let dictionary = document
        .get_object_mut(field_id)
        .and_then(LopdfObject::as_dict_mut)
        .map_err(|e| AppError::PdfEngine(format!("Failed to update form field: {:?}", e)))?;
    dictionary.set("V", value);
    Ok(())
}

fn set_widget_appearance(
    document: &mut LopdfDocument,
    widget_id: LopdfObjectId,
    appearance: &str,
) -> AppResult<()> {
    if widget_id == (0, 0) {
        return Ok(());
    }
    let dictionary = document
        .get_object_mut(widget_id)
        .and_then(LopdfObject::as_dict_mut)
        .map_err(|e| AppError::PdfEngine(format!("Failed to update widget: {:?}", e)))?;
    dictionary.set("AS", pdf_name_object(appearance));
    Ok(())
}

fn set_need_appearances(document: &mut LopdfDocument) -> AppResult<()> {
    let acroform_ref = document
        .catalog()
        .ok()
        .and_then(|catalog| catalog.get(b"AcroForm").ok())
        .and_then(|object| object.as_reference().ok());

    if let Some(acroform_ref) = acroform_ref {
        let acroform = document
            .get_object_mut(acroform_ref)
            .and_then(LopdfObject::as_dict_mut)
            .map_err(|e| AppError::PdfEngine(format!("Failed to update AcroForm: {:?}", e)))?;
        acroform.set("NeedAppearances", true);
        return Ok(());
    }

    if let Ok(catalog) = document.catalog_mut() {
        if let Ok(LopdfObject::Dictionary(acroform)) = catalog.get_mut(b"AcroForm") {
            acroform.set("NeedAppearances", true);
        }
    }
    Ok(())
}

fn classify_field(field: &FieldEntry) -> FormFieldKind {
    match field.field_type.as_str() {
        // A scalar text control cannot preserve masked text or multiple selections.
        "Tx" if has_flag(field.flags, FLAG_TEXT_PASSWORD) => FormFieldKind::Unsupported,
        "Ch" if has_flag(field.flags, FLAG_CHOICE_MULTI_SELECT) => FormFieldKind::Unsupported,
        "Tx" => FormFieldKind::Text,
        "Btn" if has_flag(field.flags, FLAG_BUTTON_PUSHBUTTON) => FormFieldKind::Unsupported,
        "Btn" if has_flag(field.flags, FLAG_BUTTON_RADIO) => FormFieldKind::Radio,
        "Btn" => FormFieldKind::Checkbox,
        "Ch" => FormFieldKind::Choice,
        "Sig" => FormFieldKind::Signature,
        _ => FormFieldKind::Unsupported,
    }
}

fn field_kind_name(kind: FormFieldKind) -> &'static str {
    match kind {
        FormFieldKind::Text => "text",
        FormFieldKind::Checkbox => "checkbox",
        FormFieldKind::Radio => "radio",
        FormFieldKind::Choice => "choice",
        FormFieldKind::Signature => "signature",
        FormFieldKind::Unsupported => "unsupported",
    }
}

fn field_value_as_string(kind: FormFieldKind, value: Option<&LopdfObject>) -> String {
    match kind {
        FormFieldKind::Unsupported => String::new(),
        FormFieldKind::Checkbox => {
            if value
                .and_then(pdf_name_string)
                .filter(|name| name != "Off")
                .is_some()
            {
                "true".to_string()
            } else {
                "false".to_string()
            }
        }
        FormFieldKind::Radio => value
            .and_then(pdf_name_string)
            .filter(|name| name != "Off")
            .unwrap_or_default(),
        _ => value
            .and_then(pdf_text_string)
            .or_else(|| value.and_then(pdf_name_string))
            .unwrap_or_default(),
    }
}

fn checkbox_options(field: &FieldEntry, current_value: &str) -> Vec<FormFieldOption> {
    let value = field
        .widgets
        .first()
        .and_then(|widget| widget.export_value.clone())
        .unwrap_or_else(|| "Yes".to_string());
    vec![FormFieldOption {
        label: value.clone(),
        value,
        selected: current_value == "true",
    }]
}

fn radio_options(field: &FieldEntry, current_value: &str) -> Vec<FormFieldOption> {
    let mut seen = BTreeSet::new();
    let mut options = Vec::new();
    for widget in &field.widgets {
        if let Some(value) = &widget.export_value {
            if seen.insert(value.clone()) {
                options.push(FormFieldOption {
                    label: value.clone(),
                    value: value.clone(),
                    selected: value == current_value,
                });
            }
        }
    }
    options
}

fn choice_options(options: Option<&LopdfObject>, current_value: &str) -> Vec<FormFieldOption> {
    match options.and_then(|object| object.as_array().ok()) {
        Some(items) => items
            .iter()
            .filter_map(choice_option_from_object)
            .map(|(value, label)| FormFieldOption {
                selected: value == current_value || label == current_value,
                value,
                label,
            })
            .collect(),
        None => Vec::new(),
    }
}

fn choice_option_from_object(object: &LopdfObject) -> Option<(String, String)> {
    match object {
        LopdfObject::Array(items) if items.len() >= 2 => {
            let value = pdf_text_string(&items[0])?;
            let label = pdf_text_string(&items[1]).unwrap_or_else(|| value.clone());
            Some((value, label))
        }
        _ => {
            let value = pdf_text_string(object)?;
            Some((value.clone(), value))
        }
    }
}

fn widget_export_value(document: &LopdfDocument, dictionary: &Dictionary) -> Option<String> {
    let states = document
        .get_dict_in_dict(dictionary, b"AP")
        .ok()?
        .get_deref(b"N", document)
        .ok()?
        .as_dict()
        .ok()?;
    states
        .iter()
        .filter_map(|(name, _)| std::str::from_utf8(name).ok())
        .filter(|name| *name != "Off")
        .min()
        .map(str::to_owned)
}

fn form_rect_from_object(document: &LopdfDocument, object: &LopdfObject) -> Option<FormRect> {
    let object = document
        .dereference(object)
        .ok()
        .map(|(_, object)| object)
        .unwrap_or(object);
    let values = object.as_array().ok()?;
    if values.len() != 4 {
        return None;
    }
    let left = pdf_number(&values[0])?;
    let bottom = pdf_number(&values[1])?;
    let right = pdf_number(&values[2])?;
    let top = pdf_number(&values[3])?;
    Some(FormRect {
        left: left.min(right),
        bottom: bottom.min(top),
        right: left.max(right),
        top: bottom.max(top),
    })
}

pub(super) fn pdf_text_string(object: &LopdfObject) -> Option<String> {
    // lopdf decodes PDF 2.0 UTF-8 but retains its encoding marker.
    if let Some(utf8) = object.as_str().ok()?.strip_prefix(b"\xEF\xBB\xBF") {
        return std::str::from_utf8(utf8).ok().map(str::to_owned);
    }
    // Unmarked strings use PDFDocEncoding, even when their bytes also form valid UTF-8.
    decode_text_string(object).ok()
}

fn pdf_name_string(object: &LopdfObject) -> Option<String> {
    object.as_name().ok().map(|name| {
        String::from_utf8_lossy(name)
            .trim_start_matches('/')
            .to_string()
    })
}

fn pdf_integer(object: &LopdfObject) -> Option<i64> {
    match object {
        LopdfObject::Integer(value) => Some(*value),
        _ => None,
    }
}

fn pdf_number(object: &LopdfObject) -> Option<f64> {
    match object {
        LopdfObject::Integer(value) => Some(*value as f64),
        LopdfObject::Real(value) => Some(*value as f64),
        _ => None,
    }
}

fn pdf_name_object(value: &str) -> LopdfObject {
    LopdfObject::Name(value.trim_start_matches('/').as_bytes().to_vec())
}

fn has_flag(flags: i64, flag: i64) -> bool {
    flags & flag != 0
}

fn is_widget(dictionary: &Dictionary) -> bool {
    dictionary
        .get(b"Subtype")
        .ok()
        .and_then(pdf_name_string)
        .as_deref()
        == Some("Widget")
}

fn parse_bool_value(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "true" | "yes" | "on" | "1" => Some(true),
        "false" | "no" | "off" | "0" => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indirect_child_type_and_flags_override_an_inherited_form_type() {
        let mut document = LopdfDocument::with_version("1.7");
        for (inherited, child, flags) in [
            ("Ch", "Tx", FLAG_TEXT_PASSWORD),
            ("Tx", "Ch", FLAG_CHOICE_MULTI_SELECT),
        ] {
            let parent = FieldContext {
                field_type: Some(inherited.into()),
                ..Default::default()
            };
            let mut field = Dictionary::new();
            field.set(
                "FT",
                document.add_object(LopdfObject::Name(child.as_bytes().into())),
            );
            field.set("Ff", document.add_object(LopdfObject::Integer(flags)));
            let context = merge_field_context(&document, &field, &parent);
            assert_eq!(context.field_type.as_deref(), Some(child));
            assert_eq!(context.flags, flags);
        }
    }

    #[test]
    fn parses_choice_options_from_strings_and_pairs() {
        let options = LopdfObject::Array(vec![
            text_string("CA"),
            LopdfObject::Array(vec![text_string("NY"), text_string("New York")]),
        ]);

        assert_eq!(
            choice_options(Some(&options), "NY"),
            vec![
                FormFieldOption {
                    label: "CA".to_string(),
                    value: "CA".to_string(),
                    selected: false,
                },
                FormFieldOption {
                    label: "New York".to_string(),
                    value: "NY".to_string(),
                    selected: true,
                },
            ]
        );
    }

    #[test]
    fn rejects_invalid_checkbox_value() {
        let field = FieldEntry {
            id: (1, 0),
            name: "agree".to_string(),
            label: "Agree".to_string(),
            field_type: "Btn".to_string(),
            flags: 0,
            value: None,
            options: None,
            max_length: None,
            widgets: Vec::new(),
        };
        let mut document = LopdfDocument::with_version("1.7");
        document
            .objects
            .insert((1, 0), LopdfObject::Dictionary(Dictionary::new()));

        let err = apply_form_value(&mut document, &field, "maybe")
            .expect_err("invalid checkbox value should fail");
        match err {
            AppError::InvalidInput(message) => assert!(message.contains("true or false")),
            other => panic!("unexpected error variant: {other:?}"),
        }
    }
}
