use std::collections::{BTreeMap, BTreeSet};

use lopdf::{Dictionary, Document, Object, ObjectId};

use super::OutputPage;
use crate::commands::forms::{pdf_text_string, FLAG_CHOICE_MULTI_SELECT, FLAG_TEXT_PASSWORD};
use crate::utils::error::{AppError, AppResult};

pub(super) fn copy_annotations(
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
        let widgets = copy_page_annotations(document, *page_id, page, output)?;
        if !widgets.is_empty() {
            copies.push((*page_id, widgets));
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

    for (page_id, widgets) in copies {
        for (id, copy) in widgets {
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

            document.objects.insert(copy, widget.into());
            fields.push(copy.into());
        }
    }
    form.set("Fields", fields);
    Ok(())
}

/// Give each duplicated page a fresh annotation array and one owned object
/// per annotation. Widgets also need new field names and appearances.
fn copy_page_annotations(
    document: &mut Document,
    page_id: ObjectId,
    page: &mut Dictionary,
    output: &mut Document,
) -> AppResult<Vec<(ObjectId, ObjectId)>> {
    let source = page
        .get_deref(b"Annots", document)
        .map_err(invalid_annotation)?;
    if matches!(source, Object::Null) {
        return Ok(Vec::new());
    }
    let source = source.as_array().map_err(invalid_annotation)?;
    let mut annotations = Vec::with_capacity(source.len());
    let mut remap = BTreeMap::new();
    let mut copies = Vec::new();
    let mut widgets = Vec::new();
    for annotation in source {
        let (resolved_id, object) = document
            .dereference(annotation)
            .map_err(invalid_annotation)?;
        let dictionary = object.as_dict().map_err(invalid_annotation)?;
        if let Some(copy) = resolved_id.and_then(|id| remap.get(&id)) {
            annotations.push(Object::Reference(*copy));
            continue;
        }
        let copy = output.new_object_id();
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
            widgets.push((id, copy));
        } else {
            copies.push((copy, dictionary.clone()));
        }
        if let Some(id) = resolved_id {
            remap.insert(id, copy);
        }
        annotations.push(Object::Reference(copy));
    }

    // Resolve local popup and reply pairs only after every target has an ID.
    // Link destinations still go through the document navigation pass.
    for (id, mut dictionary) in copies {
        dictionary.set("P", page_id);
        for key in [b"Popup".as_slice(), b"Parent", b"IRT"] {
            let Ok(relation) = dictionary.get_mut(key) else {
                continue;
            };
            // Follow aliases before looking up the copy. A relationship outside
            // this page's array would keep the original annotation reachable.
            let target = match document.dereference(relation) {
                Ok((_, Object::Null)) => continue,
                Ok((Some(id), _)) => remap.get(&id),
                _ => None,
            };
            let Some(&copy) = target else {
                return Err(AppError::InvalidInput(
                    "Cannot duplicate a page with unsupported annotation relationships".into(),
                ));
            };
            *relation = Object::Reference(copy);
        }
        document.objects.insert(id, dictionary.into());
    }
    page.set("Annots", annotations);
    Ok(widgets)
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
        || [b"A".as_slice(), b"AA", b"StructParent", b"Popup", b"IRT"]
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
