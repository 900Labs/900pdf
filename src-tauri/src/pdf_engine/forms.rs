//! PDF form (AcroForm) field inspection and manipulation.
//!
//! This module provides tools for reading and writing the interactive form fields
//! embedded in AcroForm-compatible PDF documents (PDF specification §12.7).
//!
//! # Supported Field Types
//!
//! The [`FormField`] enum mirrors the five AcroForm field categories:
//!
//! - **Text** — Single-line or multiline text input.
//! - **Checkbox** — Boolean on/off field.
//! - **Radio** — One-of-many choice within a radio group.
//! - **Dropdown** — A combo-box or list-box with a fixed option set.
//! - **Signature** — A digital signature field (currently read-only inspection).
//!
//! # Form Flattening
//!
//! "Flattening" converts all interactive form fields into static page content so
//! the filled values become part of the visual page and can no longer be edited.
//! This is the standard approach for archiving filled forms.  The
//! [`flatten_forms`] function implements this by saving a copy of the document
//! with flattened fields to a new output path.
//!
//! # Limitations
//!
//! - XFA (XML Forms Architecture) forms are not supported; only AcroForms.
//! - Digital signature creation/validation is out of scope for this version.

use pdfium_render::prelude::*;
use serde::{Deserialize, Serialize};
use std::path::Path;

use crate::pdf_engine::bindings::new_pdfium;
use crate::pdf_engine::renderer::DocumentHandle;
use crate::utils::error::{AppError, AppResult};

// ─────────────────────────────────────────────────────────────────────────────
// Data types
// ─────────────────────────────────────────────────────────────────────────────

/// Represents a single interactive form field within a PDF document.
///
/// Each variant carries the field's name and current value along with any
/// type-specific properties (options for dropdowns, group for radio buttons, etc.).
///
/// All variants are serializable so they can be sent to the TypeScript frontend
/// via Tauri IPC for rendering the appropriate form input UI.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum FormField {
    /// A plain-text input field.
    Text {
        /// The unique AcroForm field name (may use dot notation for hierarchy, e.g.
        /// `"PersonalInfo.FirstName"`).
        name: String,
        /// The current value of the text field, or an empty string if unfilled.
        value: String,
        /// Whether the field accepts multiple lines of text.
        multiline: bool,
        /// Whether the field is read-only and cannot be edited by the user.
        read_only: bool,
        /// Optional maximum character length enforced by the field definition.
        max_length: Option<u32>,
    },

    /// A boolean checkbox field.
    Checkbox {
        /// The unique AcroForm field name.
        name: String,
        /// `true` if the checkbox is currently checked.
        checked: bool,
        /// Whether the field is read-only.
        read_only: bool,
    },

    /// A single option within a radio button group.
    ///
    /// Radio buttons in PDF are modeled as individual fields that share a group
    /// name.  The selected option is determined by which field's export value
    /// matches the group's current value.
    Radio {
        /// The group name shared by all radio buttons in this group.
        group_name: String,
        /// The individual option label for this button.
        option_value: String,
        /// `true` if this specific radio button is currently selected.
        selected: bool,
        /// Whether the field is read-only.
        read_only: bool,
    },

    /// A combo-box or list-box field with a predefined list of options.
    Dropdown {
        /// The unique AcroForm field name.
        name: String,
        /// The currently selected option value.
        current_value: String,
        /// All available options as `(display_label, export_value)` pairs.
        options: Vec<(String, String)>,
        /// Whether the field is read-only.
        read_only: bool,
    },

    /// A digital signature field.
    ///
    /// Only inspection is supported in this version; signing is not implemented.
    Signature {
        /// The unique AcroForm field name.
        name: String,
        /// `true` if this field has already been signed.
        is_signed: bool,
    },
}

impl FormField {
    /// Returns the field name for any variant.
    ///
    /// Useful when iterating over a heterogeneous list of fields and needing to
    /// look up a field by name without pattern-matching on the variant.
    pub fn name(&self) -> &str {
        match self {
            FormField::Text { name, .. } => name,
            FormField::Checkbox { name, .. } => name,
            FormField::Radio { group_name, .. } => group_name,
            FormField::Dropdown { name, .. } => name,
            FormField::Signature { name, .. } => name,
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Public API
// ─────────────────────────────────────────────────────────────────────────────

/// Returns all interactive form fields present in the document.
///
/// If the document does not contain an AcroForm, an empty `Vec` is returned
/// (not an error).
///
/// # Parameters
///
/// - `handle` — An open document handle.
///
/// # Returns
///
/// A vector of [`FormField`] values, one per field widget found in the document.
/// Fields are returned in the order they appear in the AcroForm field tree.
///
/// # Errors
///
/// Returns [`AppError::PdfEngine`] if pdfium reports an error while traversing
/// the form structure.
pub fn get_form_fields(handle: &DocumentHandle) -> AppResult<Vec<FormField>> {
    let doc = handle
        .document
        .lock()
        .map_err(|e| AppError::PdfEngine(format!("Document mutex poisoned: {}", e)))?;

    // Check whether the document has a form at all.
    let form = match doc.form() {
        Ok(f) => f,
        Err(_) => {
            log::debug!(
                "Document {} has no AcroForm — returning empty field list",
                handle.path
            );
            return Ok(Vec::new());
        }
    };

    let mut fields: Vec<FormField> = Vec::new();

    // Iterate over every field in the AcroForm field tree.
    for field in form.field_iter() {
        let field_name = field.name().unwrap_or_default().to_string();
        let read_only = field.is_read_only();

        let form_field = match field.field_type() {
            PdfFormFieldType::Text => {
                let text_field = field.as_text_field();
                FormField::Text {
                    name: field_name,
                    value: text_field
                        .map(|f| f.value().unwrap_or_default().to_string())
                        .unwrap_or_default(),
                    multiline: text_field.map(|f| f.is_multiline()).unwrap_or(false),
                    read_only,
                    max_length: text_field.and_then(|f| f.max_len().ok()).flatten(),
                }
            }
            PdfFormFieldType::CheckBox => {
                let cb = field.as_checkbox_field();
                FormField::Checkbox {
                    name: field_name,
                    checked: cb.map(|f| f.is_checked()).unwrap_or(false),
                    read_only,
                }
            }
            PdfFormFieldType::Radio => {
                let rb = field.as_radio_button_field();
                let group_name = field_name.clone();
                let option_value = rb
                    .map(|f| f.export_value().unwrap_or_default().to_string())
                    .unwrap_or_default();
                let selected = rb.map(|f| f.is_checked()).unwrap_or(false);
                FormField::Radio {
                    group_name,
                    option_value,
                    selected,
                    read_only,
                }
            }
            PdfFormFieldType::ComboBox | PdfFormFieldType::ListBox => {
                let combo = field.as_combo_box_field();
                let options: Vec<(String, String)> = combo
                    .map(|f| {
                        f.options()
                            .iter()
                            .map(|opt| {
                                (
                                    opt.label().to_string(),
                                    opt.value().unwrap_or(opt.label()).to_string(),
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let current_value = combo
                    .and_then(|f| f.value().ok())
                    .flatten()
                    .map(|v| v.to_string())
                    .unwrap_or_default();
                FormField::Dropdown {
                    name: field_name,
                    current_value,
                    options,
                    read_only,
                }
            }
            PdfFormFieldType::Signature => FormField::Signature {
                name: field_name,
                is_signed: field
                    .as_signature_field()
                    .map(|f| f.value().is_some())
                    .unwrap_or(false),
            },
            _ => {
                // Unknown/unsupported field type — skip.
                log::trace!("Skipping unsupported form field type for '{}'", field_name);
                continue;
            }
        };

        fields.push(form_field);
    }

    log::debug!("Found {} form fields in {}", fields.len(), handle.path);

    Ok(fields)
}

/// Sets the value of a form field identified by its name.
///
/// Only text fields and checkboxes can have their values set programmatically
/// via this function.  Dropdowns can be set by passing the option's export value
/// string.
///
/// # Parameters
///
/// - `handle`      — An open document handle.
/// - `field_name`  — The AcroForm field name (exact match, case-sensitive).
/// - `value`       — The new value to assign.
///                   - For text fields: the new text string.
///                   - For checkboxes: `"true"` or `"false"`.
///                   - For dropdowns: the export value of the desired option.
///
/// # Errors
///
/// - [`AppError::NotFound`]     — No field with the given name exists.
/// - [`AppError::InvalidInput`] — The value is invalid for the field type (e.g.,
///                                 not `"true"`/`"false"` for a checkbox).
/// - [`AppError::PdfEngine`]    — A pdfium-level error occurred.
pub fn set_form_field_value(
    handle: &DocumentHandle,
    field_name: &str,
    value: &str,
) -> AppResult<()> {
    let mut doc = handle
        .document
        .lock()
        .map_err(|e| AppError::PdfEngine(format!("Document mutex poisoned: {}", e)))?;

    let mut form = doc
        .form_mut()
        .map_err(|_| AppError::NotFound(format!("Document '{}' has no AcroForm", handle.path)))?;

    // Search for the field by name.
    let mut found = false;
    for mut field in form.field_iter_mut() {
        if field.name().unwrap_or_default() == field_name {
            found = true;
            match field.field_type() {
                PdfFormFieldType::Text => {
                    if let Some(mut text_field) = field.as_text_field_mut() {
                        text_field.set_value(value).map_err(AppError::from)?;
                    }
                }
                PdfFormFieldType::CheckBox => {
                    let checked = match value.to_lowercase().as_str() {
                        "true" | "yes" | "on" | "1" => true,
                        "false" | "no" | "off" | "0" => false,
                        other => {
                            return Err(AppError::InvalidInput(format!(
                                "Invalid checkbox value '{}'; expected 'true' or 'false'",
                                other
                            )))
                        }
                    };
                    if let Some(mut cb) = field.as_checkbox_field_mut() {
                        cb.set_checked(checked).map_err(AppError::from)?;
                    }
                }
                PdfFormFieldType::ComboBox | PdfFormFieldType::ListBox => {
                    if let Some(mut combo) = field.as_combo_box_field_mut() {
                        combo.set_value(value).map_err(AppError::from)?;
                    }
                }
                _ => {
                    return Err(AppError::InvalidInput(format!(
                        "Field '{}' is of a type that cannot be set programmatically",
                        field_name
                    )))
                }
            }
            break;
        }
    }

    if !found {
        return Err(AppError::NotFound(format!(
            "No form field named '{}' was found in document '{}'",
            field_name, handle.path
        )));
    }

    log::debug!(
        "Set form field '{}' = '{}' in {}",
        field_name,
        value,
        handle.path
    );

    Ok(())
}

/// Saves a copy of the document with all AcroForm fields flattened.
///
/// Flattening converts interactive form widgets into static page content.
/// The original document at `input_path` is read; the flattened version is
/// written to `output_path`. The original file is not modified.
///
/// # Parameters
///
/// - `input_path`  — Absolute path to the source PDF.
/// - `output_path` — Absolute path where the flattened PDF will be written.
///                   The parent directory must already exist.
///
/// # Errors
///
/// - [`AppError::FileSystem`] — Input file not found, or output path is not writable.
/// - [`AppError::PdfEngine`]  — pdfium could not load or flatten the document.
pub fn flatten_forms(input_path: &str, output_path: &str) -> AppResult<()> {
    if !Path::new(input_path).is_file() {
        return Err(AppError::FileSystem(format!(
            "Input file not found: {}",
            input_path
        )));
    }
    let guard = crate::commands::output_safety::guard_outputs(
        None,
        &[std::path::PathBuf::from(output_path)],
        &[std::path::PathBuf::from(input_path)],
    )?;

    // Ensure the output parent directory exists.
    if let Some(parent) = Path::new(output_path).parent() {
        if !parent.exists() {
            return Err(AppError::FileSystem(format!(
                "Output directory does not exist: {}",
                parent.display()
            )));
        }
    }

    log::info!("Flattening forms: '{}' → '{}'", input_path, output_path);

    let pending = crate::commands::file::PendingOutput::capture(guard.output(0))?;
    // Load a fresh Pdfium binding for this standalone operation.
    let pdfium = new_pdfium()?;

    let mut doc = pdfium
        .load_pdf_from_file(input_path, None)
        .map_err(AppError::from)?;

    // Flatten all form fields by iterating through pages and flattening widgets.
    doc.flatten()
        .map_err(|e| AppError::PdfEngine(format!("Failed to flatten form fields: {:?}", e)))?;

    // Save the flattened document to the output path.
    pending.write(|staging| {
        doc.save_to_file(staging).map_err(|e| {
            AppError::FileSystem(format!(
                "Failed to save flattened document to '{}': {:?}",
                output_path, e
            ))
        })?;
        Ok(())
    })?;

    log::info!("Form flattening complete: '{}'", output_path);

    Ok(())
}
