//! Accessibility, compliance, navigation, and measurement inspection commands.
//!
//! These commands intentionally stay read-only. They expose native PDF structure
//! that the UI can use to flag common accessibility problems and inspect the
//! navigation geometry needed before writing structural PDF changes.

use std::collections::{HashMap, HashSet};

use lopdf::{
    content::Content, Dictionary, Document as LopdfDocument, Object as LopdfObject,
    ObjectId as LopdfObjectId,
};
use serde::{Deserialize, Serialize};

use crate::commands::file::get_open_document;
use crate::commands::pdf_write::load_open_pdf;
use crate::pdf_engine::metadata;
use crate::utils::error::{AppError, AppResult};
use crate::AppState;

const MAX_TAG_TREE_DEPTH: usize = 8;
const MAX_TAG_TREE_NODES: usize = 200;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum AccessibilityIssueSeverity {
    Info,
    Warning,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccessibilityIssue {
    pub severity: AccessibilityIssueSeverity,
    pub category: String,
    pub message: String,
    pub page_index: Option<u32>,
    pub object_kind: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageAccessibilitySummary {
    pub page_index: u32,
    pub width: f64,
    pub height: f64,
    pub text_object_count: u32,
    pub image_object_count: u32,
    pub images_with_alt_text_count: u32,
    pub link_annotation_count: u32,
    pub has_crop_box: bool,
    pub has_bleed_box: bool,
    pub has_trim_box: bool,
    pub has_art_box: bool,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagTreeNode {
    pub role: String,
    pub title: Option<String>,
    pub alt_text: Option<String>,
    pub actual_text: Option<String>,
    pub page_index: Option<u32>,
    pub child_count: u32,
    pub children: Vec<TagTreeNode>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TagTreeInspection {
    pub is_tagged: bool,
    pub has_struct_tree_root: bool,
    pub root: Option<TagTreeNode>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AccessibilityReport {
    pub doc_id: String,
    pub page_count: u32,
    pub is_tagged: bool,
    pub has_language: bool,
    pub has_title: bool,
    pub outline_item_count: u32,
    pub link_annotation_count: u32,
    pub image_object_count: u32,
    pub images_with_alt_text_count: u32,
    pub pages: Vec<PageAccessibilitySummary>,
    pub issues: Vec<AccessibilityIssue>,
    pub tag_tree: TagTreeInspection,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PdfPageBox {
    pub name: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub inherited: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PageBoxInspection {
    pub page_index: u32,
    pub rotation: i32,
    pub media_box: Option<PdfPageBox>,
    pub crop_box: Option<PdfPageBox>,
    pub bleed_box: Option<PdfPageBox>,
    pub trim_box: Option<PdfPageBox>,
    pub art_box: Option<PdfPageBox>,
    pub warnings: Vec<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeasurementPoint {
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MeasurementResult {
    pub kind: String,
    pub point_count: u32,
    pub distance_points: Option<f64>,
    pub distance_inches: Option<f64>,
    pub distance_millimeters: Option<f64>,
    pub area_square_points: Option<f64>,
    pub area_square_inches: Option<f64>,
    pub area_square_millimeters: Option<f64>,
    pub perimeter_points: Option<f64>,
    pub perimeter_inches: Option<f64>,
    pub perimeter_millimeters: Option<f64>,
}

#[tauri::command]
pub fn inspect_pdf_accessibility(
    state: tauri::State<'_, AppState>,
    doc_id: String,
) -> AppResult<AccessibilityReport> {
    let handle = get_open_document(&state, &doc_id)?;
    let outline_item_count = metadata::get_outline(&handle)
        .map(|entries| count_outline_entries(&entries))
        .unwrap_or(0);
    inspect_pdf_accessibility_document(load_open_pdf(&handle)?, &doc_id, outline_item_count)
}

#[tauri::command]
pub fn inspect_pdf_tag_tree(
    state: tauri::State<'_, AppState>,
    doc_id: String,
) -> AppResult<TagTreeInspection> {
    let handle = get_open_document(&state, &doc_id)?;
    let document = load_open_pdf(&handle)?;
    Ok(inspect_tag_tree_document(&document))
}

#[tauri::command]
pub fn inspect_page_boxes(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    page_index: u32,
) -> AppResult<PageBoxInspection> {
    let handle = get_open_document(&state, &doc_id)?;
    inspect_page_boxes_in_document(load_open_pdf(&handle)?, &handle.path, page_index)
}

#[tauri::command]
pub fn measure_pdf_geometry(
    kind: String,
    points: Vec<MeasurementPoint>,
) -> AppResult<MeasurementResult> {
    measure_pdf_geometry_points(&kind, &points)
}

fn inspect_pdf_accessibility_document(
    document: LopdfDocument,
    doc_id: &str,
    outline_item_count: u32,
) -> AppResult<AccessibilityReport> {
    let pages = document.get_pages();
    let page_count = pages.len() as u32;
    let tag_tree = inspect_tag_tree_document(&document);
    let has_language = catalog_text(&document, b"Lang").is_some();
    let has_title = document_info_text(&document, b"Title").is_some();

    let mut issues = Vec::new();
    let mut warnings = Vec::new();
    let mut page_summaries = Vec::new();
    let mut link_annotation_count = 0;
    let mut image_object_count = 0;
    let mut images_with_alt_text_count = 0;

    if !tag_tree.is_tagged {
        issues.push(issue(
            AccessibilityIssueSeverity::Error,
            "tagging",
            "PDF is not marked as tagged and has no inspectable structure tree.",
            None,
            None,
        ));
    }

    if !has_language {
        issues.push(issue(
            AccessibilityIssueSeverity::Warning,
            "language",
            "Document language is missing from the catalog.",
            None,
            None,
        ));
    }

    if !has_title {
        issues.push(issue(
            AccessibilityIssueSeverity::Warning,
            "metadata",
            "Document title metadata is missing.",
            None,
            None,
        ));
    }

    if outline_item_count == 0 {
        issues.push(issue(
            AccessibilityIssueSeverity::Info,
            "navigation",
            "No document outline entries were found.",
            None,
            None,
        ));
    }

    for (page_number, page_id) in pages {
        let page_index = page_number.saturating_sub(1);
        match inspect_page_accessibility(&document, page_id, page_index) {
            Ok(summary) => {
                if summary.image_object_count > summary.images_with_alt_text_count {
                    issues.push(issue(
                        AccessibilityIssueSeverity::Warning,
                        "altText",
                        "One or more image XObjects on this page have no directly inspectable alt text.",
                        Some(page_index),
                        Some("image"),
                    ));
                }

                if summary.text_object_count == 0 && summary.image_object_count > 0 {
                    issues.push(issue(
                        AccessibilityIssueSeverity::Warning,
                        "readingOrder",
                        "Page appears image-only; add OCR text and tags before public distribution.",
                        Some(page_index),
                        Some("page"),
                    ));
                }

                if !tag_tree.is_tagged && summary.link_annotation_count > 0 {
                    issues.push(issue(
                        AccessibilityIssueSeverity::Info,
                        "links",
                        "Link annotations exist, but an untagged PDF may not expose them reliably to assistive technology.",
                        Some(page_index),
                        Some("link"),
                    ));
                }

                link_annotation_count += summary.link_annotation_count;
                image_object_count += summary.image_object_count;
                images_with_alt_text_count += summary.images_with_alt_text_count;
                page_summaries.push(summary);
            }
            Err(error) => warnings.push(format!(
                "Could not inspect page {}: {}",
                page_number,
                error_message(&error)
            )),
        }
    }

    if images_with_alt_text_count == 0 && image_object_count > 0 && !tag_tree.is_tagged {
        warnings.push(
            "Image alt-text checks are limited without a structure tree; image findings are best-effort."
                .to_string(),
        );
    }

    Ok(AccessibilityReport {
        doc_id: doc_id.to_string(),
        page_count,
        is_tagged: tag_tree.is_tagged,
        has_language,
        has_title,
        outline_item_count,
        link_annotation_count,
        image_object_count,
        images_with_alt_text_count,
        pages: page_summaries,
        issues,
        tag_tree,
        warnings,
    })
}

fn inspect_page_accessibility(
    document: &LopdfDocument,
    page_id: LopdfObjectId,
    page_index: u32,
) -> AppResult<PageAccessibilitySummary> {
    let page_box = resolve_page_box(document, page_id, b"CropBox")
        .or_else(|| resolve_page_box(document, page_id, b"MediaBox"))
        .ok_or_else(|| {
            AppError::PdfEngine(format!("Missing page box for page {}", page_index + 1))
        })?
        .values;
    let mut warnings = Vec::new();
    let resources = resolve_page_resources(document, page_id);
    let image_resources = resources
        .as_ref()
        .and_then(|resource_dictionary| {
            resolve_resource_dictionary(document, resource_dictionary, b"XObject")
        })
        .map(|xobjects| image_resource_alt_map(document, &xobjects))
        .unwrap_or_default();

    let (text_object_count, image_object_count, images_with_alt_text_count, contrast_warnings) =
        inspect_page_content_counts(document, page_id, &image_resources)?;
    warnings.extend(contrast_warnings);

    let link_annotation_count = count_link_annotations(document, page_id)?;

    Ok(PageAccessibilitySummary {
        page_index,
        width: page_box[2] - page_box[0],
        height: page_box[3] - page_box[1],
        text_object_count,
        image_object_count,
        images_with_alt_text_count,
        link_annotation_count,
        has_crop_box: resolve_page_box(document, page_id, b"CropBox").is_some(),
        has_bleed_box: resolve_page_box(document, page_id, b"BleedBox").is_some(),
        has_trim_box: resolve_page_box(document, page_id, b"TrimBox").is_some(),
        has_art_box: resolve_page_box(document, page_id, b"ArtBox").is_some(),
        warnings,
    })
}

fn inspect_page_content_counts(
    document: &LopdfDocument,
    page_id: LopdfObjectId,
    image_resources: &HashMap<String, bool>,
) -> AppResult<(u32, u32, u32, Vec<String>)> {
    let content = document.get_page_content(page_id);
    let content = Content::decode(&content)
        .map_err(|e| map_lopdf_error("Failed to decode page content for accessibility", e))?;
    let mut text_object_count = 0;
    let mut image_object_count = 0;
    let mut images_with_alt_text_count = 0;
    let mut fill_color = (0.0, 0.0, 0.0);
    let mut contrast_warning_emitted = false;
    let mut warnings = Vec::new();

    for operation in content.operations {
        match operation.operator.as_str() {
            "rg" => {
                if let Some(rgb) = rgb_operands(&operation.operands) {
                    fill_color = rgb;
                }
            }
            "Tj" | "'" | "\"" | "TJ" => {
                text_object_count += 1;
                if !contrast_warning_emitted && relative_luminance(fill_color) > 0.85 {
                    warnings.push(
                        "Very light text color was found; contrast needs visual review against the page background."
                            .to_string(),
                    );
                    contrast_warning_emitted = true;
                }
            }
            "Do" => {
                if let Some(resource_name) = operation.operands.first().and_then(pdf_name_string) {
                    if let Some(has_alt_text) = image_resources.get(&resource_name) {
                        image_object_count += 1;
                        if *has_alt_text {
                            images_with_alt_text_count += 1;
                        }
                    }
                }
            }
            _ => {}
        }
    }

    if image_object_count == 0 {
        image_object_count = image_resources.len() as u32;
        images_with_alt_text_count =
            image_resources.values().filter(|has_alt| **has_alt).count() as u32;
    }

    Ok((
        text_object_count,
        image_object_count,
        images_with_alt_text_count,
        warnings,
    ))
}

fn inspect_tag_tree_document(document: &LopdfDocument) -> TagTreeInspection {
    let mut warnings = Vec::new();
    let has_struct_tree_root = document
        .catalog()
        .ok()
        .and_then(|catalog| catalog.get(b"StructTreeRoot").ok())
        .is_some();
    let is_marked = document
        .catalog()
        .ok()
        .and_then(|catalog| catalog.get(b"MarkInfo").ok())
        .and_then(|mark_info| object_dictionary(document, mark_info))
        .and_then(|dictionary| dictionary.get(b"Marked").ok())
        .and_then(object_bool)
        .unwrap_or(false);
    let is_tagged = has_struct_tree_root && is_marked;

    let pages = document.get_pages();
    let page_map = pages
        .iter()
        .map(|(page_number, object_id)| (*object_id, page_number.saturating_sub(1)))
        .collect::<HashMap<_, _>>();

    let root = document
        .catalog()
        .ok()
        .and_then(|catalog| catalog.get(b"StructTreeRoot").ok())
        .and_then(|root_object| {
            let mut visited = HashSet::new();
            let mut remaining = MAX_TAG_TREE_NODES;
            walk_tag_node(
                document,
                root_object,
                "StructTreeRoot",
                0,
                &page_map,
                &mut visited,
                &mut remaining,
            )
        });

    if !has_struct_tree_root {
        warnings.push("No StructTreeRoot entry exists in the PDF catalog.".to_string());
    } else if !is_marked {
        warnings.push("StructTreeRoot exists, but MarkInfo/Marked is not true.".to_string());
    }

    if root.is_none() && has_struct_tree_root {
        warnings.push("The structure tree could not be traversed.".to_string());
    }

    TagTreeInspection {
        is_tagged,
        has_struct_tree_root,
        root,
        warnings,
    }
}

fn walk_tag_node(
    document: &LopdfDocument,
    object: &LopdfObject,
    fallback_role: &str,
    depth: usize,
    page_map: &HashMap<LopdfObjectId, u32>,
    visited: &mut HashSet<LopdfObjectId>,
    remaining: &mut usize,
) -> Option<TagTreeNode> {
    if depth > MAX_TAG_TREE_DEPTH || *remaining == 0 {
        return None;
    }
    *remaining -= 1;

    if let LopdfObject::Reference(id) = object {
        if !visited.insert(*id) {
            return None;
        }
    }

    let dictionary = object_dictionary(document, object)?;
    let role = dictionary
        .get(b"S")
        .ok()
        .and_then(object_name_or_text)
        .unwrap_or_else(|| fallback_role.to_string());
    let title = dictionary.get(b"T").ok().and_then(object_text);
    let alt_text = dictionary.get(b"Alt").ok().and_then(object_text);
    let actual_text = dictionary.get(b"ActualText").ok().and_then(object_text);
    let page_index = dictionary.get(b"Pg").ok().and_then(|object| match object {
        LopdfObject::Reference(id) => page_map.get(id).copied(),
        _ => None,
    });
    let children_objects = tag_children(dictionary.get(b"K").ok());
    let child_count = children_objects.len() as u32;
    let children = children_objects
        .iter()
        .filter_map(|child| {
            walk_tag_node(
                document,
                child,
                "StructElem",
                depth + 1,
                page_map,
                visited,
                remaining,
            )
        })
        .collect();

    Some(TagTreeNode {
        role,
        title,
        alt_text,
        actual_text,
        page_index,
        child_count,
        children,
    })
}

fn tag_children(object: Option<&LopdfObject>) -> Vec<&LopdfObject> {
    match object {
        Some(LopdfObject::Array(values)) => values
            .iter()
            .filter(|value| {
                matches!(
                    value,
                    LopdfObject::Dictionary(_) | LopdfObject::Reference(_)
                )
            })
            .collect(),
        Some(value @ (LopdfObject::Dictionary(_) | LopdfObject::Reference(_))) => vec![value],
        _ => Vec::new(),
    }
}

fn inspect_page_boxes_in_document(
    document: LopdfDocument,
    source_path: &str,
    page_index: u32,
) -> AppResult<PageBoxInspection> {
    let page_number = page_index + 1;
    let pages = document.get_pages();
    let page_id = pages.get(&page_number).copied().ok_or_else(|| {
        AppError::InvalidInput(format!(
            "Page index {} is out of range for '{}'",
            page_index, source_path
        ))
    })?;
    let media_box = resolve_page_box(&document, page_id, b"MediaBox");
    let crop_box = resolve_page_box(&document, page_id, b"CropBox");
    let bleed_box = resolve_page_box(&document, page_id, b"BleedBox");
    let trim_box = resolve_page_box(&document, page_id, b"TrimBox");
    let art_box = resolve_page_box(&document, page_id, b"ArtBox");
    let mut warnings = Vec::new();

    if media_box.is_none() {
        warnings.push("MediaBox is missing; page geometry may be invalid.".to_string());
    }
    if crop_box.is_none() {
        warnings.push("CropBox is not set; viewers will fall back to MediaBox.".to_string());
    }

    Ok(PageBoxInspection {
        page_index,
        rotation: resolve_page_rotation(&document, page_id).unwrap_or(0),
        media_box: media_box.map(|entry| pdf_page_box("mediaBox", entry)),
        crop_box: crop_box.map(|entry| pdf_page_box("cropBox", entry)),
        bleed_box: bleed_box.map(|entry| pdf_page_box("bleedBox", entry)),
        trim_box: trim_box.map(|entry| pdf_page_box("trimBox", entry)),
        art_box: art_box.map(|entry| pdf_page_box("artBox", entry)),
        warnings,
    })
}

fn measure_pdf_geometry_points(
    kind: &str,
    points: &[MeasurementPoint],
) -> AppResult<MeasurementResult> {
    let normalized_kind = kind.trim().to_ascii_lowercase();
    validate_measurement_points(&normalized_kind, points)?;

    let distance_points = if normalized_kind == "distance" {
        Some(distance(points[0], points[1]))
    } else {
        None
    };
    let perimeter_points = if normalized_kind == "perimeter" || normalized_kind == "area" {
        Some(perimeter(points))
    } else {
        None
    };
    let area_square_points = if normalized_kind == "area" {
        Some(shoelace_area(points))
    } else {
        None
    };

    Ok(MeasurementResult {
        kind: normalized_kind,
        point_count: points.len() as u32,
        distance_points,
        distance_inches: distance_points.map(points_to_inches),
        distance_millimeters: distance_points.map(points_to_millimeters),
        area_square_points,
        area_square_inches: area_square_points.map(square_points_to_square_inches),
        area_square_millimeters: area_square_points.map(square_points_to_square_millimeters),
        perimeter_points,
        perimeter_inches: perimeter_points.map(points_to_inches),
        perimeter_millimeters: perimeter_points.map(points_to_millimeters),
    })
}

fn validate_measurement_points(kind: &str, points: &[MeasurementPoint]) -> AppResult<()> {
    if !matches!(kind, "distance" | "perimeter" | "area") {
        return Err(AppError::InvalidInput(
            "Measurement kind must be distance, perimeter, or area".to_string(),
        ));
    }

    for point in points {
        if !point.x.is_finite() || !point.y.is_finite() {
            return Err(AppError::InvalidInput(
                "Measurement points must be finite numbers".to_string(),
            ));
        }
    }

    match kind {
        "distance" if points.len() != 2 => Err(AppError::InvalidInput(
            "Distance measurement requires exactly two points".to_string(),
        )),
        "perimeter" | "area" if points.len() < 3 => Err(AppError::InvalidInput(
            "Area and perimeter measurement require at least three points".to_string(),
        )),
        _ => Ok(()),
    }
}

fn distance(left: MeasurementPoint, right: MeasurementPoint) -> f64 {
    ((right.x - left.x).powi(2) + (right.y - left.y).powi(2)).sqrt()
}

fn perimeter(points: &[MeasurementPoint]) -> f64 {
    points
        .iter()
        .zip(points.iter().cycle().skip(1))
        .take(points.len())
        .map(|(left, right)| distance(*left, *right))
        .sum()
}

fn shoelace_area(points: &[MeasurementPoint]) -> f64 {
    points
        .iter()
        .zip(points.iter().cycle().skip(1))
        .take(points.len())
        .map(|(left, right)| left.x * right.y - right.x * left.y)
        .sum::<f64>()
        .abs()
        / 2.0
}

fn points_to_inches(value: f64) -> f64 {
    value / 72.0
}

fn points_to_millimeters(value: f64) -> f64 {
    points_to_inches(value) * 25.4
}

fn square_points_to_square_inches(value: f64) -> f64 {
    value / (72.0 * 72.0)
}

fn square_points_to_square_millimeters(value: f64) -> f64 {
    square_points_to_square_inches(value) * 25.4 * 25.4
}

fn count_outline_entries(entries: &[metadata::OutlineEntry]) -> u32 {
    entries
        .iter()
        .map(|entry| 1 + count_outline_entries(&entry.children))
        .sum()
}

fn count_link_annotations(document: &LopdfDocument, page_id: LopdfObjectId) -> AppResult<u32> {
    let mut count = 0;
    for annotation in page_annotations(document, page_id)? {
        if annotation_dictionary(document, annotation)
            .and_then(|dictionary| dictionary.get(b"Subtype").ok())
            .and_then(|object| {
                object
                    .as_name()
                    .ok()
                    .and_then(|bytes| std::str::from_utf8(bytes).ok())
            })
            == Some("Link")
        {
            count += 1;
        }
    }
    Ok(count)
}

fn page_annotations(
    document: &LopdfDocument,
    page_id: LopdfObjectId,
) -> AppResult<Vec<&LopdfObject>> {
    let page = document
        .get_dictionary(page_id)
        .map_err(|e| map_lopdf_error("Failed to read page dictionary", e))?;
    match page.get(b"Annots") {
        Ok(LopdfObject::Array(annotations)) => Ok(annotations.iter().collect()),
        Ok(LopdfObject::Reference(id)) => match document.get_object(*id) {
            Ok(LopdfObject::Array(annotations)) => Ok(annotations.iter().collect()),
            Ok(_) => Ok(Vec::new()),
            Err(e) => Err(map_lopdf_error("Failed to read referenced annotations", e)),
        },
        _ => Ok(Vec::new()),
    }
}

fn annotation_dictionary<'a>(
    document: &'a LopdfDocument,
    annotation_ref: &'a LopdfObject,
) -> Option<&'a Dictionary> {
    match annotation_ref {
        LopdfObject::Reference(id) => document.get_dictionary(*id).ok(),
        LopdfObject::Dictionary(dictionary) => Some(dictionary),
        _ => None,
    }
}

#[derive(Debug, Clone, Copy)]
struct ResolvedPageBox {
    values: [f64; 4],
    inherited: bool,
}

fn resolve_page_box(
    document: &LopdfDocument,
    page_id: LopdfObjectId,
    box_name: &[u8],
) -> Option<ResolvedPageBox> {
    let mut current_id = page_id;
    let mut inherited = false;

    for _ in 0..16 {
        let dictionary = document.get_object(current_id).ok()?.as_dict().ok()?;
        if let Ok(object) = dictionary.get(box_name) {
            if let Some(values) = pdf_box_from_object(object) {
                return Some(ResolvedPageBox { values, inherited });
            }
        }

        current_id = match dictionary.get(b"Parent").ok()? {
            LopdfObject::Reference(parent_id) => {
                inherited = true;
                *parent_id
            }
            _ => return None,
        };
    }

    None
}

fn pdf_page_box(name: &str, entry: ResolvedPageBox) -> PdfPageBox {
    PdfPageBox {
        name: name.to_string(),
        x: entry.values[0],
        y: entry.values[1],
        width: entry.values[2] - entry.values[0],
        height: entry.values[3] - entry.values[1],
        inherited: entry.inherited,
    }
}

fn pdf_box_from_object(object: &LopdfObject) -> Option<[f64; 4]> {
    let values = object.as_array().ok()?;
    if values.len() != 4 {
        return None;
    }

    Some([
        pdf_number(&values[0])?,
        pdf_number(&values[1])?,
        pdf_number(&values[2])?,
        pdf_number(&values[3])?,
    ])
}

fn resolve_page_rotation(document: &LopdfDocument, page_id: LopdfObjectId) -> Option<i32> {
    let mut current_id = page_id;
    for _ in 0..16 {
        let dictionary = document.get_object(current_id).ok()?.as_dict().ok()?;
        if let Ok(object) = dictionary.get(b"Rotate") {
            return pdf_number(object).map(|value| value as i32);
        }
        current_id = match dictionary.get(b"Parent").ok()? {
            LopdfObject::Reference(parent_id) => *parent_id,
            _ => return None,
        };
    }
    None
}

fn resolve_page_resources(document: &LopdfDocument, page_id: LopdfObjectId) -> Option<Dictionary> {
    let mut current_id = page_id;
    for _ in 0..16 {
        let dictionary = document.get_object(current_id).ok()?.as_dict().ok()?;
        if let Ok(object) = dictionary.get(b"Resources") {
            return object_dictionary(document, object).cloned();
        }
        current_id = match dictionary.get(b"Parent").ok()? {
            LopdfObject::Reference(parent_id) => *parent_id,
            _ => return None,
        };
    }
    None
}

fn resolve_resource_dictionary(
    document: &LopdfDocument,
    resources: &Dictionary,
    key: &[u8],
) -> Option<Dictionary> {
    resources
        .get(key)
        .ok()
        .and_then(|object| object_dictionary(document, object))
        .cloned()
}

fn image_resource_alt_map(
    document: &LopdfDocument,
    xobjects: &Dictionary,
) -> HashMap<String, bool> {
    xobjects
        .iter()
        .filter_map(|(name, object)| {
            let dictionary = object_dictionary(document, object)?;
            if dictionary.get(b"Subtype").ok().and_then(|object| {
                object
                    .as_name()
                    .ok()
                    .and_then(|bytes| std::str::from_utf8(bytes).ok())
            }) != Some("Image")
            {
                return None;
            }
            let resource_name = String::from_utf8_lossy(name).to_string();
            Some((resource_name, object_has_accessible_text(dictionary)))
        })
        .collect()
}

fn object_has_accessible_text(dictionary: &Dictionary) -> bool {
    dictionary
        .get(b"Alt")
        .ok()
        .and_then(object_text)
        .filter(|value| !value.trim().is_empty())
        .is_some()
        || dictionary
            .get(b"ActualText")
            .ok()
            .and_then(object_text)
            .filter(|value| !value.trim().is_empty())
            .is_some()
}

fn object_dictionary<'a>(
    document: &'a LopdfDocument,
    object: &'a LopdfObject,
) -> Option<&'a Dictionary> {
    match object {
        LopdfObject::Dictionary(dictionary) => Some(dictionary),
        LopdfObject::Reference(id) => document.get_dictionary(*id).ok(),
        _ => None,
    }
}

fn catalog_text(document: &LopdfDocument, key: &[u8]) -> Option<String> {
    document
        .catalog()
        .ok()
        .and_then(|catalog| catalog.get(key).ok())
        .and_then(object_text)
        .filter(|value| !value.trim().is_empty())
}

fn document_info_text(document: &LopdfDocument, key: &[u8]) -> Option<String> {
    let info = document.trailer.get(b"Info").ok()?;
    object_dictionary(document, info)?
        .get(key)
        .ok()
        .and_then(object_text)
        .filter(|value| !value.trim().is_empty())
}

fn object_text(object: &LopdfObject) -> Option<String> {
    if let Ok(bytes) = object.as_str() {
        return String::from_utf8(bytes.to_vec()).ok();
    }
    object
        .as_name()
        .ok()
        .and_then(|bytes| std::str::from_utf8(bytes).ok())
        .map(ToOwned::to_owned)
}

fn object_name_or_text(object: &LopdfObject) -> Option<String> {
    object
        .as_name()
        .ok()
        .and_then(|bytes| std::str::from_utf8(bytes).ok())
        .map(ToOwned::to_owned)
        .or_else(|| object_text(object))
}

fn object_bool(object: &LopdfObject) -> Option<bool> {
    match object {
        LopdfObject::Boolean(value) => Some(*value),
        _ => None,
    }
}

fn pdf_number(object: &LopdfObject) -> Option<f64> {
    match object {
        LopdfObject::Integer(value) => Some(*value as f64),
        LopdfObject::Real(value) => Some((*value).into()),
        _ => None,
    }
}

fn pdf_name_string(object: &LopdfObject) -> Option<String> {
    object
        .as_name()
        .ok()
        .and_then(|bytes| std::str::from_utf8(bytes).ok())
        .map(ToOwned::to_owned)
}

fn rgb_operands(operands: &[LopdfObject]) -> Option<(f64, f64, f64)> {
    if operands.len() != 3 {
        return None;
    }
    Some((
        pdf_number(&operands[0])?,
        pdf_number(&operands[1])?,
        pdf_number(&operands[2])?,
    ))
}

fn relative_luminance((red, green, blue): (f64, f64, f64)) -> f64 {
    0.2126 * red.clamp(0.0, 1.0) + 0.7152 * green.clamp(0.0, 1.0) + 0.0722 * blue.clamp(0.0, 1.0)
}

fn issue(
    severity: AccessibilityIssueSeverity,
    category: &str,
    message: &str,
    page_index: Option<u32>,
    object_kind: Option<&str>,
) -> AccessibilityIssue {
    AccessibilityIssue {
        severity,
        category: category.to_string(),
        message: message.to_string(),
        page_index,
        object_kind: object_kind.map(ToOwned::to_owned),
    }
}

fn map_lopdf_error(context: &str, error: lopdf::Error) -> AppError {
    AppError::PdfEngine(format!("{}: {}", context, error))
}

fn error_message(error: &AppError) -> String {
    match error {
        AppError::PdfEngine(message)
        | AppError::FileSystem(message)
        | AppError::InvalidInput(message)
        | AppError::Database(message)
        | AppError::NotFound(message)
        | AppError::Unauthorized(message) => message.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        measure_pdf_geometry_points, validate_measurement_points, AccessibilityIssueSeverity,
        MeasurementPoint,
    };

    #[test]
    fn measures_distance_in_pdf_points_and_real_units() {
        let result = measure_pdf_geometry_points(
            "distance",
            &[
                MeasurementPoint { x: 0.0, y: 0.0 },
                MeasurementPoint { x: 72.0, y: 0.0 },
            ],
        )
        .expect("distance should measure");

        assert_eq!(result.distance_points, Some(72.0));
        assert_eq!(result.distance_inches, Some(1.0));
        assert_eq!(result.distance_millimeters, Some(25.4));
    }

    #[test]
    fn measures_polygon_area_and_perimeter() {
        let result = measure_pdf_geometry_points(
            "area",
            &[
                MeasurementPoint { x: 0.0, y: 0.0 },
                MeasurementPoint { x: 72.0, y: 0.0 },
                MeasurementPoint { x: 72.0, y: 72.0 },
                MeasurementPoint { x: 0.0, y: 72.0 },
            ],
        )
        .expect("area should measure");

        assert_eq!(result.area_square_points, Some(5184.0));
        assert_eq!(result.area_square_inches, Some(1.0));
        assert_eq!(result.perimeter_points, Some(288.0));
    }

    #[test]
    fn rejects_short_area_measurements() {
        let error = validate_measurement_points(
            "area",
            &[
                MeasurementPoint { x: 0.0, y: 0.0 },
                MeasurementPoint { x: 72.0, y: 0.0 },
            ],
        )
        .expect_err("area requires at least three points");

        assert!(format!("{error}").contains("at least three points"));
    }

    #[test]
    fn severity_serialization_is_camel_case() {
        let value = serde_json::to_value(AccessibilityIssueSeverity::Warning)
            .expect("severity should serialize");
        assert_eq!(value, "warning");
    }
}
