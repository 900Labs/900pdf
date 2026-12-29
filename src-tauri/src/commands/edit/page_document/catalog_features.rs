use std::collections::{BTreeMap, BTreeSet};

use lopdf::{Dictionary, Document, Object, ObjectId};

use super::{form_copies, OutputPage};
use crate::utils::error::{AppError, AppResult};

#[derive(Default)]
pub(super) struct CatalogFeatures {
    forms: Vec<Dictionary>,
    layers: Option<Object>,
}

impl CatalogFeatures {
    pub(super) fn collect(
        &mut self,
        document: &mut Document,
        selected: &BTreeSet<ObjectId>,
        pages: &mut [OutputPage],
        output: &mut Document,
    ) -> AppResult<()> {
        if selected.is_empty() {
            return Ok(());
        }
        let Ok(catalog) = document.catalog() else {
            return Ok(());
        };
        if let Ok(properties) = catalog.get(b"OCProperties") {
            if self.layers.is_some() {
                return Err(AppError::InvalidInput(
                    "Cannot combine the layer configurations of multiple PDFs".into(),
                ));
            }
            self.layers = Some(properties.clone());
        }
        let mut form = document
            .get_dict_in_dict(catalog, b"AcroForm")
            .ok()
            .cloned();
        form_copies::copy_annotations(document, selected, pages, form.as_mut(), output)?;
        if let Some(mut form) = form {
            retain_fields(document, &mut form, selected, pages)?;
            if form.has(b"XFA")
                || form
                    .get(b"Fields")
                    .and_then(Object::as_array)
                    .is_ok_and(|fields| !fields.is_empty())
            {
                self.forms.push(form);
            }
        }
        Ok(())
    }

    pub(super) fn write(self, document: &Document, catalog: &mut Dictionary) -> AppResult<()> {
        if let Some(layers) = self.layers {
            catalog.set("OCProperties", layers);
        } else {
            catalog.remove(b"OCProperties");
        }

        let mut forms = self.forms.into_iter();
        if let Some(mut form) = forms.next() {
            for incoming in forms {
                merge_forms(document, &mut form, &incoming)?;
            }
            catalog.set("AcroForm", form);
        } else {
            catalog.remove(b"AcroForm");
        }
        Ok(())
    }
}

fn retain_fields(
    document: &mut Document,
    form: &mut Dictionary,
    selected: &BTreeSet<ObjectId>,
    pages: &[OutputPage],
) -> AppResult<()> {
    let mut widgets = BTreeMap::new();
    for (_, page, dictionary) in pages {
        if let Ok(annotations) = dictionary
            .get_deref(b"Annots", document)
            .and_then(Object::as_array)
        {
            for annotation in annotations {
                if let Ok(id) = annotation.as_reference() {
                    widgets.insert(id, *page);
                }
            }
        }
    }

    let mut updates = BTreeMap::new();
    let mut visited = BTreeSet::new();
    if form.has(b"Fields") {
        let fields = form
            .get_deref(b"Fields", document)
            .and_then(Object::as_array)
            .map_err(invalid_form)?;
        let mut kept = Vec::new();
        for field in fields {
            if let Some(field) = retain_field(
                document,
                field,
                selected,
                &widgets,
                &mut visited,
                &mut updates,
                0,
            )? {
                kept.push(field);
            }
        }
        form.set("Fields", kept);
    }
    if let Ok(order) = form.get_deref(b"CO", document).and_then(Object::as_array) {
        let retained: Vec<_> = order
            .iter()
            .filter(|field| {
                field
                    .as_reference()
                    .is_ok_and(|id| updates.contains_key(&id))
            })
            .cloned()
            .collect();
        form.set("CO", retained);
    }
    document.objects.extend(updates);
    Ok(())
}

fn retain_field(
    document: &Document,
    field: &Object,
    selected: &BTreeSet<ObjectId>,
    widgets: &BTreeMap<ObjectId, ObjectId>,
    visited: &mut BTreeSet<ObjectId>,
    updates: &mut BTreeMap<ObjectId, Object>,
    depth: usize,
) -> AppResult<Option<Object>> {
    let (id, value) = document.dereference(field).map_err(invalid_form)?;
    if depth >= 64 || id.is_some_and(|id| !visited.insert(id)) {
        return Err(AppError::PdfEngine(
            "Cannot edit a PDF with a cyclic or excessively deep AcroForm field tree".into(),
        ));
    }
    let mut dictionary = value.as_dict().map_err(invalid_form)?.clone();
    let is_widget = dictionary
        .get(b"Subtype")
        .and_then(Object::as_name)
        .is_ok_and(|name| name == b"Widget");
    if is_widget {
        let page = id.and_then(|id| widgets.get(&id).copied()).or_else(|| {
            dictionary
                .get(b"P")
                .and_then(Object::as_reference)
                .ok()
                .filter(|page| selected.contains(page))
        });
        let Some(page) = page else { return Ok(None) };
        dictionary.set("P", page);
    }
    if dictionary.has(b"Kids") {
        let kids = dictionary
            .get_deref(b"Kids", document)
            .and_then(Object::as_array)
            .map_err(invalid_form)?;
        let mut kept = Vec::new();
        for kid in kids {
            if let Some(kid) = retain_field(
                document,
                kid,
                selected,
                widgets,
                visited,
                updates,
                depth + 1,
            )? {
                kept.push(kid);
            }
        }
        if kept.is_empty() && !is_widget && !kids.is_empty() {
            return Ok(None);
        }
        dictionary.set("Kids", kept);
    }

    if let Some(id) = id {
        updates.insert(id, dictionary.into());
        Ok(Some(field.clone()))
    } else {
        Ok(Some(dictionary.into()))
    }
}

fn invalid_form(error: lopdf::Error) -> AppError {
    AppError::PdfEngine(format!("Failed to read the AcroForm field tree: {error}"))
}

fn merge_forms(document: &Document, form: &mut Dictionary, incoming: &Dictionary) -> AppResult<()> {
    if form.has(b"XFA") || incoming.has(b"XFA") {
        return Err(AppError::InvalidInput(
            "Cannot combine an XFA form with another PDF form".into(),
        ));
    }
    let fields = form
        .get(b"Fields")
        .and_then(Object::as_array)
        .map_err(invalid_form)?;
    let incoming_fields = incoming
        .get(b"Fields")
        .and_then(Object::as_array)
        .map_err(invalid_form)?;
    let existing_names = field_groups(document, fields)?;
    let incoming_names = field_groups(document, incoming_fields)?;
    if let Some(name) = existing_names.intersection(&incoming_names).next() {
        return Err(AppError::InvalidInput(format!(
            "Cannot combine PDF forms with the same field group '{}'",
            name
        )));
    }
    form.set(
        "Fields",
        [fields.as_slice(), incoming_fields.as_slice()].concat(),
    );

    if let Ok(incoming_resources) = document.get_dict_in_dict(incoming, b"DR") {
        let mut resources = document
            .get_dict_in_dict(form, b"DR")
            .cloned()
            .unwrap_or_default();
        merge_resources(document, &mut resources, incoming_resources)?;
        form.set("DR", resources);
    }
    if let Ok(incoming_order) = incoming.get(b"CO").and_then(Object::as_array) {
        let mut order = form
            .get(b"CO")
            .and_then(Object::as_array)
            .cloned()
            .unwrap_or_default();
        order.extend_from_slice(incoming_order);
        form.set("CO", order);
    }

    if matches!(
        incoming.get(b"NeedAppearances").and_then(Object::as_bool),
        Ok(true)
    ) {
        form.set("NeedAppearances", true);
    }
    if let Ok(flags) = incoming.get(b"SigFlags").and_then(Object::as_i64) {
        form.set(
            "SigFlags",
            flags | form.get(b"SigFlags").and_then(Object::as_i64).unwrap_or(0),
        );
    }

    // These defaults apply to all fields. A different default would alter one document's widgets.
    if alignment(form) != alignment(incoming) {
        return Err(incompatible_setting(b"Q"));
    }
    for (key, value) in incoming.iter() {
        if matches!(
            key.as_slice(),
            b"Fields" | b"DR" | b"CO" | b"SigFlags" | b"NeedAppearances" | b"Q"
        ) {
            continue;
        }
        match form.get(key) {
            Ok(existing) if !equivalent(document, existing, value) => {
                return Err(incompatible_setting(key))
            }
            Ok(_) => {}
            Err(_) => form.set(key.to_vec(), value.clone()),
        }
    }
    Ok(())
}

fn alignment(form: &Dictionary) -> i64 {
    form.get(b"Q").and_then(Object::as_i64).unwrap_or(0)
}

fn field_groups(document: &Document, fields: &[Object]) -> AppResult<BTreeSet<String>> {
    fields
        .iter()
        .map(|field| {
            let (_, field) = document.dereference(field).map_err(invalid_form)?;
            let dictionary = field.as_dict().map_err(invalid_form)?;
            let name = dictionary.get_deref(b"T", document).map_err(|_| {
                AppError::InvalidInput(
                    "Cannot combine PDF forms with an unnamed field group".into(),
                )
            })?;
            lopdf::decode_text_string(name).map_err(invalid_form)
        })
        .collect()
}

fn merge_resources(
    document: &Document,
    resources: &mut Dictionary,
    incoming: &Dictionary,
) -> AppResult<()> {
    for (kind, incoming_value) in incoming.iter() {
        let Ok(existing) = resources.get(kind) else {
            resources.set(kind.to_vec(), incoming_value.clone());
            continue;
        };
        if equivalent(document, existing, incoming_value) {
            continue;
        }
        let mut category = document
            .get_dict_in_dict(resources, kind)
            .cloned()
            .map_err(|_| incompatible_setting(kind))?;
        let incoming_category = document
            .get_dict_in_dict(incoming, kind)
            .map_err(|_| incompatible_setting(kind))?;
        for (name, value) in incoming_category.iter() {
            if let Ok(existing) = category.get(name) {
                if !equivalent(document, existing, value) {
                    return Err(incompatible_setting(name));
                }
            } else {
                category.set(name.to_vec(), value.clone());
            }
        }
        resources.set(kind.to_vec(), category);
    }
    Ok(())
}

fn equivalent(document: &Document, left: &Object, right: &Object) -> bool {
    match (document.dereference(left), document.dereference(right)) {
        (Ok((_, left)), Ok((_, right))) => left == right,
        _ => false,
    }
}

fn incompatible_setting(key: &[u8]) -> AppError {
    AppError::InvalidInput(format!(
        "Cannot combine PDF forms with conflicting '{}' settings or resources",
        String::from_utf8_lossy(key)
    ))
}
