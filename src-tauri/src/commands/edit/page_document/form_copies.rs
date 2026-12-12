use std::collections::{BTreeMap, BTreeSet};

use lopdf::{Dictionary, Document, Object, ObjectId};

use super::OutputPage;
use crate::commands::forms::{pdf_text_string, FLAG_CHOICE_MULTI_SELECT, FLAG_TEXT_PASSWORD};
use crate::utils::error::{AppError, AppResult};

pub(super) fn copy_widgets(
    document: &mut Document,
    selected: &BTreeSet<ObjectId>,
    pages: &mut [OutputPage],
    form: Option<&mut Dictionary>,
    output: &mut Document,
) -> AppResult<()> {
    let mut copies = Vec::new();
    for (number, page_id, page) in pages {
        if number.is_none() || selected.contains(page_id) {
            continue;
        }
        if form.as_ref().is_some_and(|form| form.has(b"XFA")) {
            return Err(unsupported_form());
        }
        if !page.has(b"Annots") {
            continue;
        }
        let annotations = page
            .get_deref(b"Annots", document)
            .map_err(invalid_annotation)?;
        if matches!(annotations, Object::Null) {
            continue;
        }
        let annotations = annotations.as_array().map_err(invalid_annotation)?;
        let mut widgets = Vec::new();
        for (index, annotation) in annotations.iter().enumerate() {
            let (resolved_id, object) = document
                .dereference(annotation)
                .map_err(invalid_annotation)?;
            let dictionary = object.as_dict().map_err(invalid_annotation)?;
            if matches!(
                dictionary
                    .get_deref(b"Subtype", document)
                    .and_then(Object::as_name),
                Ok(b"Widget")
            ) {
                let id = annotation.as_reference().map_err(|_| unsupported_form())?;
                if resolved_id != Some(id)
                    || !matches!(
                        dictionary.get(b"Subtype").and_then(Object::as_name),
                        Ok(b"Widget")
                    )
                {
                    return Err(unsupported_form());
                }
                widgets.push((index, id));
            }
        }
        if !widgets.is_empty() {
            let annotations = annotations.clone();
            copies.push((*page_id, page, annotations, widgets));
        }
    }
    if copies.is_empty() {
        return Ok(());
    }

    let form = form.ok_or_else(unsupported_form)?;
    if form.has(b"CO")
        && !form
            .get_deref(b"CO", document)
            .and_then(Object::as_array)
            .is_ok_and(Vec::is_empty)
    {
        return Err(unsupported_form());
    }
    let mut fields = form
        .get_deref(b"Fields", document)
        .and_then(Object::as_array)
        .map_err(|_| unsupported_form())?
        .clone();
    let mut field_names = BTreeMap::new();
    let mut used_names = BTreeSet::new();
    for field in &fields {
        let id = field.as_reference().map_err(|_| unsupported_form())?;
        let dictionary = document
            .get_dictionary(id)
            .map_err(|_| unsupported_form())?;
        // A flat field tree lets us reserve every name without changing existing fields.
        if dictionary.has(b"Kids") || dictionary.has(b"Parent") {
            return Err(unsupported_form());
        }
        let name = dictionary
            .get(b"T")
            .ok()
            .and_then(pdf_text_string)
            .filter(|name| !name.is_empty())
            .ok_or_else(unsupported_form)?;
        if !used_names.insert(name.clone()) {
            return Err(unsupported_form());
        }
        field_names.insert(id, name);
    }

    for (page_id, page, mut annotations, widgets) in copies {
        for (index, id) in widgets {
            let original_name = field_names.get(&id).ok_or_else(unsupported_form)?;
            let mut widget = document
                .get_dictionary(id)
                .map_err(invalid_annotation)?
                .clone();
            validate_widget(&widget)?;
            let name = (1..)
                .map(|number| format!("{original_name} (copy {number})"))
                .find(|name| used_names.insert(name.clone()))
                .expect("finite field name set");
            widget.set("T", lopdf::text_string(&name));
            widget.set("P", page_id);
            if let Ok(appearance) = widget.get(b"AP") {
                let appearance = copy_appearance(document, output, appearance)?;
                widget.set("AP", appearance);
            }

            let id = output.new_object_id();
            document.objects.insert(id, widget.into());
            fields.push(id.into());
            annotations[index] = id.into();
        }
        page.set("Annots", annotations);
    }
    form.set("Fields", fields);
    Ok(())
}

fn validate_widget(widget: &Dictionary) -> AppResult<()> {
    // Only copy flat widgets with explicit, supported flags or the default flags.
    let flags = match widget.get(b"Ff") {
        Ok(Object::Integer(flags)) => u32::try_from(*flags).map_err(|_| unsupported_form())?,
        Ok(_) => return Err(unsupported_form()),
        Err(_) => 0,
    };
    let supported_type = match widget.get(b"FT").and_then(Object::as_name) {
        Ok(b"Tx") => i64::from(flags) & FLAG_TEXT_PASSWORD == 0,
        Ok(b"Ch") => i64::from(flags) & FLAG_CHOICE_MULTI_SELECT == 0,
        // A standalone checkbox only uses the common field flags. Buttons and radio controls
        // have additional relationships that need their own remapping.
        Ok(b"Btn") => flags & !0b111 == 0,
        _ => false,
    };
    if !supported_type
        || [b"A".as_slice(), b"AA", b"StructParent", b"Popup"]
            .iter()
            .any(|key| widget.has(key))
    {
        return Err(unsupported_form());
    }
    Ok(())
}

fn copy_appearance(
    document: &mut Document,
    output: &mut Document,
    value: &Object,
) -> AppResult<Dictionary> {
    // AP contains N/R/D appearances, each of which is a stream or a dictionary of states.
    // Field edits can regenerate a stream, so give the duplicate its own streams as well.
    let (_, value) = document.dereference(value).map_err(invalid_annotation)?;
    let entries = value.as_dict().map_err(|_| unsupported_form())?.clone();
    let mut appearance = Dictionary::new();
    let mut streams = BTreeMap::new();
    for (name, entry) in entries.iter() {
        if !matches!(name.as_slice(), b"N" | b"R" | b"D") {
            return Err(unsupported_form());
        }
        let (_, value) = document.dereference(entry).map_err(invalid_annotation)?;
        let copied = match value {
            Object::Stream(_) => copy_appearance_stream(document, output, entry, &mut streams)?,
            Object::Dictionary(states) => {
                let states = states.clone();
                let mut copied_states = Dictionary::new();
                for (state, entry) in states.iter() {
                    copied_states.set(
                        state.clone(),
                        copy_appearance_stream(document, output, entry, &mut streams)?,
                    );
                }
                Object::Dictionary(copied_states)
            }
            _ => return Err(unsupported_form()),
        };
        appearance.set(name.clone(), copied);
    }
    Ok(appearance)
}

fn copy_appearance_stream(
    document: &mut Document,
    output: &mut Document,
    value: &Object,
    streams: &mut BTreeMap<ObjectId, ObjectId>,
) -> AppResult<Object> {
    // Follow only appearance streams, keeping their resources shared. Repeated state names may
    // use the same stream, which only needs one copy for this widget.
    let (id, value) = document.dereference(value).map_err(invalid_annotation)?;
    let id = id.ok_or_else(unsupported_form)?;
    if let Some(copy) = streams.get(&id) {
        return Ok((*copy).into());
    }
    let stream = value.as_stream().map_err(|_| unsupported_form())?.clone();
    let copy = output.new_object_id();
    document.objects.insert(copy, stream.into());
    streams.insert(id, copy);
    Ok(copy.into())
}

fn invalid_annotation(error: lopdf::Error) -> AppError {
    AppError::PdfEngine(format!(
        "Failed to read the annotations on a duplicated page: {error}"
    ))
}

fn unsupported_form() -> AppError {
    AppError::InvalidInput("Cannot duplicate pages with this PDF form structure".into())
}
