//! Tauri commands for local signatures, stamps, headers, and flattened output.
//!
//! These commands intentionally write a new PDF copy. They draw selected local
//! overlays into normal page content streams so the exported file looks the same
//! in external PDF readers without depending on cloud e-signature services.

mod metrics;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use image::DynamicImage;
use lopdf::{
    dictionary, Document as LopdfDocument, Object as LopdfObject, ObjectId as LopdfObjectId, Stream,
};
use serde::{Deserialize, Serialize};

use super::annotation_export::encode_stamp_label;
use super::edit::{
    append_displayed_overlay, set_overlay_page_resource_reference as set_page_resource_reference,
    PageSpace,
};
use crate::commands::file::{get_open_document, PendingOutput};
use crate::commands::output_safety::guard_outputs;
use crate::commands::pdf_write::load_open_unencrypted_pdf_for_write;
use crate::utils::base64::decode_standard;
use crate::utils::error::{AppError, AppResult};
use crate::AppState;

const FONT_REGULAR_RESOURCE_BASE: &str = "F900PDFRegular";
const FONT_BOLD_RESOURCE_BASE: &str = "F900PDFBold";
const FONT_SIGNATURE_RESOURCE_BASE: &str = "F900PDFSignature";
const DEFAULT_TEXT_COLOR: &str = "#111111";
const DEFAULT_STAMP_COLOR: &str = "#8A1F11";
const DEFAULT_WATERMARK_COLOR: &str = "#666666";
const MAX_FLATTEN_ITEMS: usize = 2_000;
const MAX_TEXT_BYTES: usize = 8_192;
const MAX_IMAGE_BYTES: usize = 8 * 1024 * 1024;
const BOUNDS_TOLERANCE: f64 = 0.5;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlattenBounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum FlattenPlacementKind {
    SignatureText,
    SignatureImage,
    InitialsText,
    InitialsImage,
    Stamp,
    Watermark,
    Text,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlattenPlacement {
    pub id: String,
    pub page_index: u32,
    pub kind: FlattenPlacementKind,
    pub bounds: FlattenBounds,
    pub text: Option<String>,
    pub image_data: Option<String>,
    pub color: Option<String>,
    pub opacity: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum FlattenAnnotationType {
    Highlight,
    Underline,
    Strikethrough,
    FreehandDraw,
    TextNote,
    Rectangle,
    Circle,
    Arrow,
    Stamp,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlattenAnnotation {
    pub id: String,
    pub page_index: u32,
    pub annotation_type: FlattenAnnotationType,
    pub color: String,
    pub content: Option<String>,
    pub bounds: FlattenBounds,
    #[serde(default)]
    pub stroke: Option<Vec<crate::storage::annotations::StrokePoint>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct HeaderFooterOptions {
    pub header_left: Option<String>,
    pub header_center: Option<String>,
    pub header_right: Option<String>,
    pub footer_left: Option<String>,
    pub footer_center: Option<String>,
    pub footer_right: Option<String>,
    pub include_page_numbers: bool,
    pub page_number_format: Option<String>,
    pub font_size: f64,
    pub color: String,
    pub margin: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum BatesPosition {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatesNumberingOptions {
    pub enabled: bool,
    pub prefix: String,
    pub suffix: String,
    pub start_number: u32,
    pub digits: u32,
    pub position: BatesPosition,
    pub font_size: f64,
    pub color: String,
    pub margin: f64,
    pub page_indices: Option<Vec<u32>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FlattenPdfResult {
    pub output_path: String,
    pub placement_count: u32,
    pub annotation_count: u32,
    pub page_count: u32,
}

#[derive(Debug, Clone, Copy)]
enum TextAlign {
    Left,
    Center,
    Right,
}

impl TextAlign {
    fn start_at(self, x: f64, width: f64) -> f64 {
        match self {
            Self::Left => x,
            Self::Center => x - width / 2.,
            Self::Right => x - width,
        }
    }
}

#[derive(Clone, Copy)]
enum PageLabelEdge {
    Top,
    Bottom,
}

struct LabelFootprint {
    left: f64,
    right: f64,
    bottom: f64,
    top: f64,
}

struct PageLabelLayout {
    width: f64,
    height: f64,
    occupied: Vec<LabelFootprint>,
}

impl PageLabelLayout {
    fn new((width, height): (f64, f64)) -> Self {
        Self {
            width,
            height,
            occupied: Vec::new(),
        }
    }

    fn reserve(
        &mut self,
        left: f64,
        width: f64,
        baseline: f64,
        font_size: f64,
        edge: PageLabelEdge,
    ) -> AppResult<f64> {
        // Reserve a full line for the regular PDF font, including accents
        // and descenders. Preserve the requested baseline unless it overlaps.
        let ascent = 0.95 * font_size;
        let descent = 0.25 * font_size;
        let right = left + width;
        let mut y = baseline;
        for _ in 0..=self.occupied.len() {
            let footprint = LabelFootprint {
                left,
                right,
                bottom: y - descent,
                top: y + ascent,
            };
            if !(left >= 0.
                && right <= self.width
                && footprint.bottom >= 0.
                && footprint.top <= self.height)
            {
                return Err(page_label_fit_error());
            }
            let mut next = y;
            for other in &self.occupied {
                if other.left < footprint.right + 0.5
                    && footprint.left < other.right + 0.5
                    && other.bottom < footprint.top
                    && footprint.bottom < other.top
                {
                    next = match edge {
                        PageLabelEdge::Top => next.min(other.bottom - 1. - ascent),
                        PageLabelEdge::Bottom => next.max(other.top + 1. + descent),
                    };
                }
            }
            if next == y {
                self.occupied.push(footprint);
                return Ok(y);
            }
            y = next;
        }
        Err(page_label_fit_error())
    }
}

fn page_label_fit_error() -> AppError {
    AppError::InvalidInput(
        "The page labels do not fit. Reduce the font size or margin, or shorten a header, footer, page number or Bates label.".into(),
    )
}

#[derive(Debug, Clone, Copy)]
enum TextFont {
    Regular,
    Bold,
    Signature,
}

#[derive(Debug, Clone, Copy)]
struct FontResource {
    base_name: &'static str,
    object_id: LopdfObjectId,
    pdf_font: &'static str,
}

#[derive(Debug, Clone, Copy)]
struct FontResources {
    regular: FontResource,
    bold: FontResource,
    signature: FontResource,
}

impl FontResources {
    fn get(self, font: TextFont) -> FontResource {
        match font {
            TextFont::Regular => self.regular,
            TextFont::Bold => self.bold,
            TextFont::Signature => self.signature,
        }
    }
}

#[tauri::command]
pub fn flatten_pdf(
    state: tauri::State<'_, AppState>,
    doc_id: String,
    placements: Vec<FlattenPlacement>,
    annotations: Vec<FlattenAnnotation>,
    header_footer: Option<HeaderFooterOptions>,
    bates: Option<BatesNumberingOptions>,
    output_path: String,
) -> AppResult<FlattenPdfResult> {
    let guard = guard_outputs(Some(&state), &[PathBuf::from(&output_path)], &[])?;
    let handle = get_open_document(&state, &doc_id)?;
    let pending = PendingOutput::capture(guard.output(0))?;
    let page_count = handle.page_count()?;

    validate_flatten_request(
        page_count,
        &placements,
        &annotations,
        header_footer.as_ref(),
        bates.as_ref(),
    )?;

    let mut document = load_open_unencrypted_pdf_for_write(&handle)?;
    let pages = document.get_pages();
    let page_spaces = validate_flatten_geometry(
        &document,
        &pages,
        page_count,
        &placements,
        &annotations,
        header_footer.as_ref(),
        bates.as_ref(),
    )?;

    let fonts = FontResources {
        regular: add_base14_font(&mut document, FONT_REGULAR_RESOURCE_BASE, "Helvetica")?,
        bold: add_base14_font(&mut document, FONT_BOLD_RESOURCE_BASE, "Helvetica-Bold")?,
        signature: add_base14_font(&mut document, FONT_SIGNATURE_RESOURCE_BASE, "Times-Italic")?,
    };
    let mut ext_gstates = BTreeMap::<u32, LopdfObjectId>::new();
    let mut image_counter = 0_u32;
    let mut bates_sequence = 0_u32;

    for (page_index, space) in page_spaces {
        let page_id = pages[&(page_index + 1)];
        let mut content = String::new();
        let mut labels = PageLabelLayout::new(space.displayed_size());

        for annotation in annotations
            .iter()
            .filter(|annotation| annotation.page_index == page_index)
        {
            let annotation_content = draw_annotation_content(
                &mut document,
                page_id,
                fonts,
                &mut ext_gstates,
                annotation,
            )?;
            content.push_str(&annotation_content);
        }

        for placement in placements
            .iter()
            .filter(|placement| placement.page_index == page_index)
        {
            let placement_content = draw_placement_content(
                &mut document,
                page_id,
                fonts,
                &mut ext_gstates,
                &mut image_counter,
                placement,
            )?;
            content.push_str(&placement_content);
        }

        if let Some(options) = &header_footer {
            let header_footer_content = draw_header_footer_content(
                &mut document,
                page_id,
                fonts,
                &mut ext_gstates,
                options,
                &mut labels,
                page_index,
                page_count,
            )?;
            if !header_footer_content.is_empty() {
                content.push_str(&header_footer_content);
            }
        }

        if let Some(options) = &bates {
            if options.enabled && bates_applies_to_page(options, page_index) {
                bates_sequence += 1;
                let bates_content = draw_bates_content(
                    &mut document,
                    page_id,
                    fonts,
                    &mut ext_gstates,
                    options,
                    &mut labels,
                    bates_sequence,
                )?;
                content.push_str(&bates_content);
            }
        }

        append_displayed_overlay(&mut document, page_id, space, content.as_bytes())?;
    }

    document.compress();
    pending.write(|staging| {
        document
            .save(staging)
            .map_err(|_| AppError::FileSystem("Failed to save the flattened PDF.".into()))?;
        Ok(())
    })?;

    log::info!(
        "flatten_pdf: saved {} placements and {} annotations across {} pages",
        placements.len(),
        annotations.len(),
        page_count
    );

    Ok(FlattenPdfResult {
        output_path,
        placement_count: placements.len() as u32,
        annotation_count: annotations.len() as u32,
        page_count,
    })
}

fn validate_flatten_request(
    page_count: u32,
    placements: &[FlattenPlacement],
    annotations: &[FlattenAnnotation],
    header_footer: Option<&HeaderFooterOptions>,
    bates: Option<&BatesNumberingOptions>,
) -> AppResult<()> {
    if placements.len() + annotations.len() > MAX_FLATTEN_ITEMS {
        return Err(AppError::InvalidInput(format!(
            "Flatten request cannot contain more than {} placements and annotations",
            MAX_FLATTEN_ITEMS
        )));
    }

    for placement in placements {
        validate_page_index(placement.page_index, page_count, "flatten placement")?;
        validate_bounds(&placement.bounds, "flatten placement")?;
        validate_optional_color(placement.color.as_deref(), "flatten placement color")?;
        match placement.kind {
            FlattenPlacementKind::SignatureImage | FlattenPlacementKind::InitialsImage => {
                if placement
                    .image_data
                    .as_deref()
                    .map(str::trim)
                    .unwrap_or_default()
                    .is_empty()
                {
                    return Err(AppError::InvalidInput(format!(
                        "Flatten placement '{}' requires image data",
                        placement.id
                    )));
                }
            }
            _ => {
                let text = placement.text.as_deref().unwrap_or_default();
                if text.trim().is_empty() {
                    return Err(AppError::InvalidInput(format!(
                        "Flatten placement '{}' requires text",
                        placement.id
                    )));
                }
                validate_text_length(text, "flatten placement text")?;
            }
        }
        validate_opacity(
            placement.opacity.unwrap_or(1.0),
            "flatten placement opacity",
        )?;
    }

    for annotation in annotations {
        validate_page_index(annotation.page_index, page_count, "flatten annotation")?;
        validate_bounds(&annotation.bounds, "flatten annotation")?;
        crate::storage::annotations::validate_stroke(
            &annotation.stroke,
            &crate::storage::annotations::AnnotationBounds {
                x: annotation.bounds.x as f32,
                y: annotation.bounds.y as f32,
                width: annotation.bounds.width as f32,
                height: annotation.bounds.height as f32,
            },
        )?;
        validate_color(&annotation.color, "flatten annotation color")?;
        if let Some(content) = &annotation.content {
            validate_text_length(content, "flatten annotation content")?;
        }
    }

    if let Some(options) = header_footer {
        validate_positive_size(options.font_size, "header/footer font size")?;
        validate_non_negative(options.margin, "header/footer margin")?;
        validate_color(&options.color, "header/footer color")?;
        for (label, value) in [
            ("header left", options.header_left.as_deref()),
            ("header center", options.header_center.as_deref()),
            ("header right", options.header_right.as_deref()),
            ("footer left", options.footer_left.as_deref()),
            ("footer center", options.footer_center.as_deref()),
            ("footer right", options.footer_right.as_deref()),
            ("page number format", options.page_number_format.as_deref()),
        ] {
            if let Some(text) = value {
                validate_text_length(text, label)?;
            }
        }
    }

    if let Some(options) = bates {
        if options.enabled {
            validate_positive_size(options.font_size, "Bates font size")?;
            validate_non_negative(options.margin, "Bates margin")?;
            validate_color(&options.color, "Bates color")?;
            validate_text_length(&options.prefix, "Bates prefix")?;
            validate_text_length(&options.suffix, "Bates suffix")?;
            if options.digits == 0 || options.digits > 12 {
                return Err(AppError::InvalidInput(
                    "Bates digits must be between 1 and 12".to_string(),
                ));
            }
            if let Some(indices) = &options.page_indices {
                let mut seen = BTreeSet::new();
                for &page_index in indices {
                    validate_page_index(page_index, page_count, "Bates page index")?;
                    if !seen.insert(page_index) {
                        return Err(AppError::InvalidInput(
                            "Bates page indices must not contain duplicates".to_string(),
                        ));
                    }
                }
            }
        }
    }

    Ok(())
}

fn validate_flatten_geometry(
    document: &LopdfDocument,
    pages: &BTreeMap<u32, LopdfObjectId>,
    page_count: u32,
    placements: &[FlattenPlacement],
    annotations: &[FlattenAnnotation],
    header_footer: Option<&HeaderFooterOptions>,
    bates: Option<&BatesNumberingOptions>,
) -> AppResult<BTreeMap<u32, PageSpace>> {
    if pages.len() != page_count as usize
        || pages.values().collect::<BTreeSet<_>>().len() != pages.len()
    {
        return Err(AppError::InvalidInput(
            "The document has ambiguous page references.".into(),
        ));
    }
    let mut targets = placements
        .iter()
        .map(|placement| placement.page_index)
        .chain(annotations.iter().map(|annotation| annotation.page_index))
        .collect::<BTreeSet<_>>();
    if header_footer.is_some_and(header_footer_outputs) {
        targets.extend(0..page_count);
    }
    if let Some(bates) = bates.filter(|options| options.enabled) {
        if let Some(indices) = &bates.page_indices {
            targets.extend(indices);
        } else {
            targets.extend(0..page_count);
        }
    }

    let target_ids = targets
        .into_iter()
        .map(|index| {
            let page_number = index + 1;
            pages
                .get(&page_number)
                .copied()
                .map(|id| (index, id))
                .ok_or_else(|| {
                    AppError::PdfEngine(format!("Failed to resolve page {}", page_number))
                })
        })
        .collect::<AppResult<Vec<_>>>()?;
    let spaces = PageSpace::for_pages(document, target_ids.iter().map(|&(_, id)| id))?;
    let spaces = target_ids
        .into_iter()
        .map(|(index, _)| index)
        .zip(spaces)
        .collect::<BTreeMap<_, _>>();

    for placement in placements {
        validate_bounds_within_page(
            &placement.bounds,
            spaces[&placement.page_index],
            "flatten placement",
        )?;
    }
    for annotation in annotations {
        let space = spaces[&annotation.page_index];
        if let (FlattenAnnotationType::FreehandDraw, Some(stroke)) =
            (&annotation.annotation_type, &annotation.stroke)
        {
            let (width, height) = space.displayed_size();
            for point in stroke {
                if !(-BOUNDS_TOLERANCE..=width + BOUNDS_TOLERANCE).contains(&f64::from(point.x))
                    || !(-BOUNDS_TOLERANCE..=height + BOUNDS_TOLERANCE)
                        .contains(&f64::from(point.y))
                {
                    return Err(AppError::InvalidInput(
                        "Freehand stroke lies outside the page".into(),
                    ));
                }
            }
        } else {
            validate_bounds_within_page(&annotation.bounds, space, "flatten annotation")?;
        }
    }

    Ok(spaces)
}

fn validate_page_index(page_index: u32, page_count: u32, label: &str) -> AppResult<()> {
    if page_index >= page_count {
        return Err(AppError::InvalidInput(format!(
            "{} page index {} is out of range (document has {} pages)",
            label, page_index, page_count
        )));
    }
    Ok(())
}

fn validate_bounds(bounds: &FlattenBounds, label: &str) -> AppResult<()> {
    for (field, value) in [
        ("x", bounds.x),
        ("y", bounds.y),
        ("width", bounds.width),
        ("height", bounds.height),
    ] {
        if !value.is_finite() {
            return Err(AppError::InvalidInput(format!(
                "{} bound '{}' must be finite",
                label, field
            )));
        }
    }

    if bounds.width <= 0.0 || bounds.height <= 0.0 {
        return Err(AppError::InvalidInput(format!(
            "{} bounds must have positive width and height",
            label
        )));
    }
    Ok(())
}

fn validate_bounds_within_page(
    bounds: &FlattenBounds,
    space: PageSpace,
    label: &str,
) -> AppResult<()> {
    let (width, height) = space.displayed_size();
    let right = bounds.x + bounds.width;
    let top = bounds.y + bounds.height;
    if bounds.x < -BOUNDS_TOLERANCE
        || bounds.y < -BOUNDS_TOLERANCE
        || right > width + BOUNDS_TOLERANCE
        || top > height + BOUNDS_TOLERANCE
    {
        return Err(AppError::InvalidInput(format!(
            "{} bounds must fit within page size {} x {}",
            label,
            fmt(width),
            fmt(height)
        )));
    }

    Ok(())
}

fn validate_positive_size(value: f64, label: &str) -> AppResult<()> {
    if !value.is_finite() || value <= 0.0 || value > 240.0 {
        return Err(AppError::InvalidInput(format!(
            "{} must be finite and between 0 and 240",
            label
        )));
    }
    Ok(())
}

fn validate_non_negative(value: f64, label: &str) -> AppResult<()> {
    if !value.is_finite() || value < 0.0 {
        return Err(AppError::InvalidInput(format!(
            "{} must be a non-negative finite number",
            label
        )));
    }
    Ok(())
}

fn validate_text_length(value: &str, label: &str) -> AppResult<()> {
    if value.len() > MAX_TEXT_BYTES {
        return Err(AppError::InvalidInput(format!(
            "{} cannot exceed {} bytes",
            label, MAX_TEXT_BYTES
        )));
    }
    Ok(())
}

fn validate_color(value: &str, label: &str) -> AppResult<()> {
    if color_to_rgb(value).is_none() {
        return Err(AppError::InvalidInput(format!(
            "{} must be a 6-digit hex color",
            label
        )));
    }
    Ok(())
}

fn validate_optional_color(value: Option<&str>, label: &str) -> AppResult<()> {
    if let Some(value) = value {
        validate_color(value, label)?;
    }
    Ok(())
}

fn validate_opacity(value: f64, label: &str) -> AppResult<()> {
    if !value.is_finite() || !(0.0..=1.0).contains(&value) {
        return Err(AppError::InvalidInput(format!(
            "{} must be between 0 and 1",
            label
        )));
    }
    Ok(())
}

fn add_base14_font(
    document: &mut LopdfDocument,
    base_name: &'static str,
    base_font: &'static str,
) -> AppResult<FontResource> {
    let advances = metrics::font_widths(base_font)
        .ok_or_else(|| AppError::PdfEngine("Could not load the PDF overlay font widths.".into()))?;
    // Use the same advances in the reader and in our positioning calculation.
    let widths = advances[32..]
        .iter()
        .map(|&width| LopdfObject::Integer(i64::from(width)))
        .collect::<Vec<_>>();
    let object_id = document.add_object(dictionary! {
        "Type" => "Font",
        "Subtype" => "Type1",
        "BaseFont" => base_font,
        "Encoding" => "WinAnsiEncoding",
        "FirstChar" => 32,
        "LastChar" => 255,
        "Widths" => widths,
    });
    Ok(FontResource {
        base_name,
        object_id,
        pdf_font: base_font,
    })
}

fn header_footer_outputs(options: &HeaderFooterOptions) -> bool {
    options.include_page_numbers
        || [
            options.header_left.as_deref(),
            options.header_center.as_deref(),
            options.header_right.as_deref(),
            options.footer_left.as_deref(),
            options.footer_center.as_deref(),
            options.footer_right.as_deref(),
        ]
        .into_iter()
        .flatten()
        .any(|value| !value.trim().is_empty())
}

fn draw_annotation_content(
    document: &mut LopdfDocument,
    page_id: LopdfObjectId,
    fonts: FontResources,
    ext_gstates: &mut BTreeMap<u32, LopdfObjectId>,
    annotation: &FlattenAnnotation,
) -> AppResult<String> {
    let color = color_to_rgb(&annotation.color).unwrap_or_else(|| color_to_rgb("#FFFF00").unwrap());
    let bounds = &annotation.bounds;
    let content = match annotation.annotation_type {
        FlattenAnnotationType::Highlight => {
            draw_filled_rect(document, page_id, ext_gstates, bounds, color, 0.35)?
        }
        FlattenAnnotationType::Underline => draw_line(
            document,
            page_id,
            ext_gstates,
            bounds.x,
            bounds.y,
            bounds.x + bounds.width,
            bounds.y,
            color,
            1.5,
            0.9,
        )?,
        FlattenAnnotationType::Strikethrough => draw_line(
            document,
            page_id,
            ext_gstates,
            bounds.x,
            bounds.y + bounds.height / 2.0,
            bounds.x + bounds.width,
            bounds.y + bounds.height / 2.0,
            color,
            1.5,
            0.9,
        )?,
        FlattenAnnotationType::Rectangle => format!(
            "{}{}",
            draw_filled_rect(document, page_id, ext_gstates, bounds, color, 0.07)?,
            draw_stroked_rect(document, page_id, ext_gstates, bounds, color, 2.0, 0.7)?
        ),
        FlattenAnnotationType::Circle => format!(
            "{}{}",
            draw_filled_ellipse(document, page_id, ext_gstates, bounds, color, 0.07)?,
            draw_ellipse(document, page_id, ext_gstates, bounds, color, 2.0, 0.7)?
        ),
        FlattenAnnotationType::Arrow => {
            draw_arrow(document, page_id, ext_gstates, bounds, color, 2.0, 0.7)?
        }
        FlattenAnnotationType::TextNote => {
            draw_text_note_icon(document, page_id, ext_gstates, bounds, color, 0.7)?
        }
        FlattenAnnotationType::Stamp => draw_stamp(
            document,
            page_id,
            fonts,
            ext_gstates,
            annotation.content.as_deref().unwrap_or("STAMP"),
            bounds,
            color,
            0.7,
        )?,
        FlattenAnnotationType::FreehandDraw => {
            if let Some(points) = &annotation.stroke {
                let graphics_state = graphics_state_prefix(document, page_id, ext_gstates, 0.5)?;
                let mut path = format!(
                    "q\n{}{} {} {} RG\n1.5 w 1 J 1 j\n",
                    graphics_state,
                    fmt(color.0),
                    fmt(color.1),
                    fmt(color.2)
                );
                for (index, point) in points.iter().enumerate() {
                    path.push_str(&format!(
                        "{} {} {}\n",
                        fmt(f64::from(point.x)),
                        fmt(f64::from(point.y)),
                        if index == 0 { "m" } else { "l" }
                    ));
                }
                path.push_str("S\nQ\n");
                path
            } else {
                draw_dashed_stroked_rect(
                    document,
                    page_id,
                    ext_gstates,
                    bounds,
                    color,
                    1.5,
                    0.5,
                    3.0,
                    2.0,
                )?
            }
        }
    };

    Ok(content)
}

fn draw_placement_content(
    document: &mut LopdfDocument,
    page_id: LopdfObjectId,
    fonts: FontResources,
    ext_gstates: &mut BTreeMap<u32, LopdfObjectId>,
    image_counter: &mut u32,
    placement: &FlattenPlacement,
) -> AppResult<String> {
    let bounds = &placement.bounds;
    let opacity = placement.opacity.unwrap_or(match placement.kind {
        FlattenPlacementKind::Watermark => 0.18,
        FlattenPlacementKind::Stamp => 0.7,
        _ => 1.0,
    });
    let color = color_to_rgb(placement.color.as_deref().unwrap_or(match placement.kind {
        FlattenPlacementKind::Stamp => DEFAULT_STAMP_COLOR,
        FlattenPlacementKind::Watermark => DEFAULT_WATERMARK_COLOR,
        _ => DEFAULT_TEXT_COLOR,
    }))
    .unwrap_or_else(|| color_to_rgb(DEFAULT_TEXT_COLOR).unwrap());

    match placement.kind {
        FlattenPlacementKind::SignatureImage | FlattenPlacementKind::InitialsImage => {
            let image_data = placement.image_data.as_deref().unwrap_or_default();
            draw_image_placement(
                document,
                page_id,
                ext_gstates,
                image_counter,
                image_data,
                bounds,
                opacity,
            )
        }
        FlattenPlacementKind::Stamp => draw_stamp(
            document,
            page_id,
            fonts,
            ext_gstates,
            placement.text.as_deref().unwrap_or("STAMP"),
            bounds,
            color,
            opacity,
        ),
        FlattenPlacementKind::Watermark => draw_text_box(
            document,
            page_id,
            fonts.get(TextFont::Bold),
            ext_gstates,
            placement.text.as_deref().unwrap_or("WATERMARK"),
            bounds,
            color,
            (bounds.height * 0.42).clamp(18.0, 72.0),
            opacity,
        ),
        FlattenPlacementKind::SignatureText | FlattenPlacementKind::InitialsText => draw_text_box(
            document,
            page_id,
            fonts.get(TextFont::Signature),
            ext_gstates,
            placement.text.as_deref().unwrap_or_default(),
            bounds,
            color,
            (bounds.height * 0.46).clamp(10.0, 36.0),
            opacity,
        ),
        FlattenPlacementKind::Text => draw_text_box(
            document,
            page_id,
            fonts.get(TextFont::Regular),
            ext_gstates,
            placement.text.as_deref().unwrap_or_default(),
            bounds,
            color,
            (bounds.height * 0.46).clamp(10.0, 36.0),
            opacity,
        ),
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_header_footer_content(
    document: &mut LopdfDocument,
    page_id: LopdfObjectId,
    fonts: FontResources,
    ext_gstates: &mut BTreeMap<u32, LopdfObjectId>,
    options: &HeaderFooterOptions,
    labels: &mut PageLabelLayout,
    page_index: u32,
    page_count: u32,
) -> AppResult<String> {
    let mut content = String::new();
    let color =
        color_to_rgb(&options.color).unwrap_or_else(|| color_to_rgb(DEFAULT_TEXT_COLOR).unwrap());
    let (width, height) = (labels.width, labels.height);
    let margin = options.margin.max(0.0);
    let font_size = options.font_size.clamp(6.0, 72.0);
    let header_y = height - margin - font_size;
    let footer_y = margin;
    let left_x = margin;
    let center_x = width / 2.0;
    let right_x = width - margin;

    for (text, x, y, align, edge) in [
        (
            options.header_left.as_deref(),
            left_x,
            header_y,
            TextAlign::Left,
            PageLabelEdge::Top,
        ),
        (
            options.header_center.as_deref(),
            center_x,
            header_y,
            TextAlign::Center,
            PageLabelEdge::Top,
        ),
        (
            options.header_right.as_deref(),
            right_x,
            header_y,
            TextAlign::Right,
            PageLabelEdge::Top,
        ),
        (
            options.footer_left.as_deref(),
            left_x,
            footer_y,
            TextAlign::Left,
            PageLabelEdge::Bottom,
        ),
        (
            options.footer_center.as_deref(),
            center_x,
            footer_y,
            TextAlign::Center,
            PageLabelEdge::Bottom,
        ),
        (
            options.footer_right.as_deref(),
            right_x,
            footer_y,
            TextAlign::Right,
            PageLabelEdge::Bottom,
        ),
    ] {
        if let Some(text) = text.map(str::trim).filter(|text| !text.is_empty()) {
            content.push_str(&draw_text_at(
                document,
                page_id,
                fonts.get(TextFont::Regular),
                ext_gstates,
                text,
                x,
                y,
                font_size,
                color,
                align,
                labels,
                edge,
            )?);
        }
    }

    if options.include_page_numbers {
        let format = options
            .page_number_format
            .as_deref()
            .filter(|value| !value.trim().is_empty())
            .unwrap_or("Page {page} of {total}");
        let page_label = render_page_template(format, page_index, page_count);
        content.push_str(&draw_text_at(
            document,
            page_id,
            fonts.get(TextFont::Regular),
            ext_gstates,
            &page_label,
            right_x,
            footer_y,
            font_size,
            color,
            TextAlign::Right,
            labels,
            PageLabelEdge::Bottom,
        )?);
    }

    Ok(content)
}

fn draw_bates_content(
    document: &mut LopdfDocument,
    page_id: LopdfObjectId,
    fonts: FontResources,
    ext_gstates: &mut BTreeMap<u32, LopdfObjectId>,
    options: &BatesNumberingOptions,
    labels: &mut PageLabelLayout,
    sequence: u32,
) -> AppResult<String> {
    let value = options
        .start_number
        .saturating_add(sequence.saturating_sub(1));
    let label = format!(
        "{}{:0width$}{}",
        options.prefix,
        value,
        options.suffix,
        width = options.digits as usize
    );
    let color =
        color_to_rgb(&options.color).unwrap_or_else(|| color_to_rgb(DEFAULT_TEXT_COLOR).unwrap());
    let (width, height) = (labels.width, labels.height);
    let margin = options.margin.max(0.0);
    let font_size = options.font_size.clamp(6.0, 72.0);
    let (x, y, align, edge) = match options.position {
        BatesPosition::TopLeft => (
            margin,
            height - margin - font_size,
            TextAlign::Left,
            PageLabelEdge::Top,
        ),
        BatesPosition::TopRight => (
            width - margin,
            height - margin - font_size,
            TextAlign::Right,
            PageLabelEdge::Top,
        ),
        BatesPosition::BottomLeft => (margin, margin, TextAlign::Left, PageLabelEdge::Bottom),
        BatesPosition::BottomRight => (
            width - margin,
            margin,
            TextAlign::Right,
            PageLabelEdge::Bottom,
        ),
    };

    draw_text_at(
        document,
        page_id,
        fonts.get(TextFont::Regular),
        ext_gstates,
        &label,
        x,
        y,
        font_size,
        color,
        align,
        labels,
        edge,
    )
}

fn bates_applies_to_page(options: &BatesNumberingOptions, page_index: u32) -> bool {
    options
        .page_indices
        .as_ref()
        .map(|indices| indices.contains(&page_index))
        .unwrap_or(true)
}

fn render_page_template(template: &str, page_index: u32, page_count: u32) -> String {
    template
        .replace("{page}", &(page_index + 1).to_string())
        .replace("{total}", &page_count.to_string())
}

#[allow(clippy::too_many_arguments)]
fn draw_stamp(
    document: &mut LopdfDocument,
    page_id: LopdfObjectId,
    fonts: FontResources,
    ext_gstates: &mut BTreeMap<u32, LopdfObjectId>,
    text: &str,
    bounds: &FlattenBounds,
    color: (f64, f64, f64),
    opacity: f64,
) -> AppResult<String> {
    let mut content = draw_filled_rect(
        document,
        page_id,
        ext_gstates,
        bounds,
        color,
        (opacity * 0.08).clamp(0.0, 1.0),
    )?;
    content.push_str(&draw_stroked_rect(
        document,
        page_id,
        ext_gstates,
        bounds,
        color,
        2.0,
        opacity,
    )?);
    content.push_str(&draw_text_box(
        document,
        page_id,
        fonts.get(TextFont::Bold),
        ext_gstates,
        text,
        bounds,
        color,
        (bounds.height * 0.38).clamp(10.0, 34.0),
        opacity,
    )?);
    Ok(content)
}

struct OverlayLabel {
    hex: String,
    width_per_em: f64,
}

impl OverlayLabel {
    fn new(document: &LopdfDocument, font: FontResource, text: &str) -> AppResult<Self> {
        let encoding = document
            .get_dictionary(font.object_id)
            .and_then(|dictionary| dictionary.get_font_encoding(document))
            .map_err(|_| AppError::PdfEngine("Could not prepare the PDF overlay font.".into()))?;
        let normalized = text.replace(['\r', '\n'], " ");
        let invalid = || {
            AppError::InvalidInput(
            "Some overlay characters cannot be displayed. Edit the label, or use a PNG or JPEG for a signature or initials.".into(),
        )
        };
        let bytes = encode_stamp_label(&encoding, &normalized).ok_or_else(invalid)?;
        let width_per_em = metrics::text_width(font.pdf_font, &bytes, 1.).ok_or_else(invalid)?;
        let hex = bytes.iter().map(|byte| format!("{byte:02X}")).collect();
        Ok(Self { hex, width_per_em })
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_text_box(
    document: &mut LopdfDocument,
    page_id: LopdfObjectId,
    font: FontResource,
    ext_gstates: &mut BTreeMap<u32, LopdfObjectId>,
    text: &str,
    bounds: &FlattenBounds,
    color: (f64, f64, f64),
    preferred_font_size: f64,
    opacity: f64,
) -> AppResult<String> {
    let label = OverlayLabel::new(document, font, text)?;
    if label.hex.is_empty() {
        return Ok(String::new());
    }
    let padding = (bounds.width * 0.1).min(2.);
    let width_limit = (bounds.width - 2. * padding) / label.width_per_em;
    let font_size = preferred_font_size.min(bounds.height).min(width_limit);
    // Round down to the output's precision so the written text still fits.
    let font_size = (font_size * 1000.).floor() / 1000.;
    if font_size < 1. {
        return Err(AppError::InvalidInput(
            "The text needs more room. Shorten it or enlarge its box before saving.".into(),
        ));
    }
    let x = bounds.x + bounds.width / 2.;
    let y = bounds.y + bounds.height / 2. - 0.30 * font_size;
    draw_overlay_label(
        document,
        page_id,
        font,
        ext_gstates,
        label,
        x,
        y,
        font_size,
        color,
        TextAlign::Center,
        opacity,
    )
}

#[allow(clippy::too_many_arguments)]
fn draw_text_at(
    document: &mut LopdfDocument,
    page_id: LopdfObjectId,
    font: FontResource,
    ext_gstates: &mut BTreeMap<u32, LopdfObjectId>,
    text: &str,
    x: f64,
    y: f64,
    font_size: f64,
    color: (f64, f64, f64),
    align: TextAlign,
    labels: &mut PageLabelLayout,
    edge: PageLabelEdge,
) -> AppResult<String> {
    let label = OverlayLabel::new(document, font, text)?;
    let width = label.width_per_em * font_size;
    let y = labels.reserve(align.start_at(x, width), width, y, font_size, edge)?;
    draw_overlay_label(
        document,
        page_id,
        font,
        ext_gstates,
        label,
        x,
        y,
        font_size,
        color,
        align,
        1.0,
    )
}

#[allow(clippy::too_many_arguments)]
fn draw_overlay_label(
    document: &mut LopdfDocument,
    page_id: LopdfObjectId,
    font: FontResource,
    ext_gstates: &mut BTreeMap<u32, LopdfObjectId>,
    label: OverlayLabel,
    x: f64,
    y: f64,
    font_size: f64,
    color: (f64, f64, f64),
    align: TextAlign,
    opacity: f64,
) -> AppResult<String> {
    let font_name =
        set_page_resource_reference(document, page_id, b"Font", font.base_name, font.object_id)?;
    let adjusted_x = align.start_at(x, label.width_per_em * font_size);
    let graphics_state = graphics_state_prefix(document, page_id, ext_gstates, opacity)?;
    Ok(format!(
        "q\n{}{} {} {} rg\nBT\n/{} {} Tf\n1 0 0 1 {} {} Tm\n<{}> Tj\nET\nQ\n",
        graphics_state,
        fmt(color.0),
        fmt(color.1),
        fmt(color.2),
        font_name,
        fmt(font_size),
        fmt(adjusted_x),
        fmt(y),
        label.hex
    ))
}

fn draw_filled_rect(
    document: &mut LopdfDocument,
    page_id: LopdfObjectId,
    ext_gstates: &mut BTreeMap<u32, LopdfObjectId>,
    bounds: &FlattenBounds,
    color: (f64, f64, f64),
    opacity: f64,
) -> AppResult<String> {
    let graphics_state = graphics_state_prefix(document, page_id, ext_gstates, opacity)?;
    Ok(format!(
        "q\n{}{} {} {} rg\n{} {} {} {} re\nf\nQ\n",
        graphics_state,
        fmt(color.0),
        fmt(color.1),
        fmt(color.2),
        fmt(bounds.x),
        fmt(bounds.y),
        fmt(bounds.width),
        fmt(bounds.height)
    ))
}

fn draw_stroked_rect(
    document: &mut LopdfDocument,
    page_id: LopdfObjectId,
    ext_gstates: &mut BTreeMap<u32, LopdfObjectId>,
    bounds: &FlattenBounds,
    color: (f64, f64, f64),
    line_width: f64,
    opacity: f64,
) -> AppResult<String> {
    let graphics_state = graphics_state_prefix(document, page_id, ext_gstates, opacity)?;
    Ok(format!(
        "q\n{}{} {} {} RG\n{} w\n{} {} {} {} re\nS\nQ\n",
        graphics_state,
        fmt(color.0),
        fmt(color.1),
        fmt(color.2),
        fmt(line_width),
        fmt(bounds.x),
        fmt(bounds.y),
        fmt(bounds.width),
        fmt(bounds.height)
    ))
}

#[allow(clippy::too_many_arguments)]
fn draw_dashed_stroked_rect(
    document: &mut LopdfDocument,
    page_id: LopdfObjectId,
    ext_gstates: &mut BTreeMap<u32, LopdfObjectId>,
    bounds: &FlattenBounds,
    color: (f64, f64, f64),
    line_width: f64,
    opacity: f64,
    dash_on: f64,
    dash_off: f64,
) -> AppResult<String> {
    let graphics_state = graphics_state_prefix(document, page_id, ext_gstates, opacity)?;
    Ok(format!(
        "q\n{}[{} {}] 0 d\n{} {} {} RG\n{} w\n{} {} {} {} re\nS\nQ\n",
        graphics_state,
        fmt(dash_on),
        fmt(dash_off),
        fmt(color.0),
        fmt(color.1),
        fmt(color.2),
        fmt(line_width),
        fmt(bounds.x),
        fmt(bounds.y),
        fmt(bounds.width),
        fmt(bounds.height)
    ))
}

#[allow(clippy::too_many_arguments)]
fn draw_line(
    document: &mut LopdfDocument,
    page_id: LopdfObjectId,
    ext_gstates: &mut BTreeMap<u32, LopdfObjectId>,
    x1: f64,
    y1: f64,
    x2: f64,
    y2: f64,
    color: (f64, f64, f64),
    line_width: f64,
    opacity: f64,
) -> AppResult<String> {
    let graphics_state = graphics_state_prefix(document, page_id, ext_gstates, opacity)?;
    Ok(format!(
        "q\n{}{} {} {} RG\n{} w\n{} {} m\n{} {} l\nS\nQ\n",
        graphics_state,
        fmt(color.0),
        fmt(color.1),
        fmt(color.2),
        fmt(line_width),
        fmt(x1),
        fmt(y1),
        fmt(x2),
        fmt(y2)
    ))
}

fn draw_arrow(
    document: &mut LopdfDocument,
    page_id: LopdfObjectId,
    ext_gstates: &mut BTreeMap<u32, LopdfObjectId>,
    bounds: &FlattenBounds,
    color: (f64, f64, f64),
    line_width: f64,
    opacity: f64,
) -> AppResult<String> {
    let x1 = bounds.x;
    let y1 = bounds.y;
    let x2 = bounds.x + bounds.width;
    let y2 = bounds.y + bounds.height;
    let angle = (y2 - y1).atan2(x2 - x1);
    let head = 12.0_f64
        .min(bounds.width.abs().max(bounds.height.abs()) / 3.0)
        .max(4.0);
    let left_angle = angle + std::f64::consts::PI * 0.82;
    let right_angle = angle - std::f64::consts::PI * 0.82;
    let left_x = x2 + head * left_angle.cos();
    let left_y = y2 + head * left_angle.sin();
    let right_x = x2 + head * right_angle.cos();
    let right_y = y2 + head * right_angle.sin();
    let graphics_state = graphics_state_prefix(document, page_id, ext_gstates, opacity)?;

    Ok(format!(
        "q\n{}{} {} {} RG\n{} w\n{} {} m\n{} {} l\n{} {} m\n{} {} l\n{} {} m\n{} {} l\nS\nQ\n",
        graphics_state,
        fmt(color.0),
        fmt(color.1),
        fmt(color.2),
        fmt(line_width),
        fmt(x1),
        fmt(y1),
        fmt(x2),
        fmt(y2),
        fmt(x2),
        fmt(y2),
        fmt(left_x),
        fmt(left_y),
        fmt(x2),
        fmt(y2),
        fmt(right_x),
        fmt(right_y)
    ))
}

fn draw_ellipse(
    document: &mut LopdfDocument,
    page_id: LopdfObjectId,
    ext_gstates: &mut BTreeMap<u32, LopdfObjectId>,
    bounds: &FlattenBounds,
    color: (f64, f64, f64),
    line_width: f64,
    opacity: f64,
) -> AppResult<String> {
    let k = 0.552_284_749_8;
    let cx = bounds.x + bounds.width / 2.0;
    let cy = bounds.y + bounds.height / 2.0;
    let rx = bounds.width / 2.0;
    let ry = bounds.height / 2.0;
    let graphics_state = graphics_state_prefix(document, page_id, ext_gstates, opacity)?;
    Ok(format!(
        "q\n{}{} {} {} RG\n{} w\n{} {} m\n{} {} {} {} {} {} c\n{} {} {} {} {} {} c\n{} {} {} {} {} {} c\n{} {} {} {} {} {} c\nS\nQ\n",
        graphics_state,
        fmt(color.0),
        fmt(color.1),
        fmt(color.2),
        fmt(line_width),
        fmt(cx + rx),
        fmt(cy),
        fmt(cx + rx),
        fmt(cy + k * ry),
        fmt(cx + k * rx),
        fmt(cy + ry),
        fmt(cx),
        fmt(cy + ry),
        fmt(cx - k * rx),
        fmt(cy + ry),
        fmt(cx - rx),
        fmt(cy + k * ry),
        fmt(cx - rx),
        fmt(cy),
        fmt(cx - rx),
        fmt(cy - k * ry),
        fmt(cx - k * rx),
        fmt(cy - ry),
        fmt(cx),
        fmt(cy - ry),
        fmt(cx + k * rx),
        fmt(cy - ry),
        fmt(cx + rx),
        fmt(cy - k * ry),
        fmt(cx + rx),
        fmt(cy)
    ))
}

fn draw_filled_ellipse(
    document: &mut LopdfDocument,
    page_id: LopdfObjectId,
    ext_gstates: &mut BTreeMap<u32, LopdfObjectId>,
    bounds: &FlattenBounds,
    color: (f64, f64, f64),
    opacity: f64,
) -> AppResult<String> {
    let k = 0.552_284_749_8;
    let cx = bounds.x + bounds.width / 2.0;
    let cy = bounds.y + bounds.height / 2.0;
    let rx = bounds.width / 2.0;
    let ry = bounds.height / 2.0;
    let graphics_state = graphics_state_prefix(document, page_id, ext_gstates, opacity)?;
    Ok(format!(
        "q\n{}{} {} {} rg\n{} {} m\n{} {} {} {} {} {} c\n{} {} {} {} {} {} c\n{} {} {} {} {} {} c\n{} {} {} {} {} {} c\nf\nQ\n",
        graphics_state,
        fmt(color.0),
        fmt(color.1),
        fmt(color.2),
        fmt(cx + rx),
        fmt(cy),
        fmt(cx + rx),
        fmt(cy + k * ry),
        fmt(cx + k * rx),
        fmt(cy + ry),
        fmt(cx),
        fmt(cy + ry),
        fmt(cx - k * rx),
        fmt(cy + ry),
        fmt(cx - rx),
        fmt(cy + k * ry),
        fmt(cx - rx),
        fmt(cy),
        fmt(cx - rx),
        fmt(cy - k * ry),
        fmt(cx - k * rx),
        fmt(cy - ry),
        fmt(cx),
        fmt(cy - ry),
        fmt(cx + k * rx),
        fmt(cy - ry),
        fmt(cx + rx),
        fmt(cy - k * ry),
        fmt(cx + rx),
        fmt(cy)
    ))
}

fn draw_text_note_icon(
    document: &mut LopdfDocument,
    page_id: LopdfObjectId,
    ext_gstates: &mut BTreeMap<u32, LopdfObjectId>,
    bounds: &FlattenBounds,
    color: (f64, f64, f64),
    opacity: f64,
) -> AppResult<String> {
    let icon_width = 22.0_f64.min(bounds.width);
    let icon_height = 20.0_f64.min(bounds.height);
    let icon = FlattenBounds {
        x: bounds.x,
        y: bounds.y + bounds.height - icon_height,
        width: icon_width,
        height: icon_height,
    };
    let graphics_state = graphics_state_prefix(document, page_id, ext_gstates, opacity)?;
    Ok(format!(
        "q\n{}{} {} {} rg\n{} {} {} {} re\nf\n{} {} m\n{} {} l\n{} {} l\nf\n1 1 1 RG\n1.5 w\n{} {} m\n{} {} l\n{} {} m\n{} {} l\nS\nQ\n",
        graphics_state,
        fmt(color.0),
        fmt(color.1),
        fmt(color.2),
        fmt(icon.x),
        fmt(icon.y),
        fmt(icon.width),
        fmt(icon.height),
        fmt(icon.x + 4.0),
        fmt(icon.y - 2.0),
        fmt(icon.x + 8.0),
        fmt(icon.y),
        fmt(icon.x + 4.0),
        fmt(icon.y),
        fmt(icon.x + 5.0),
        fmt(icon.y + icon.height - 7.0),
        fmt(icon.x + 17.0),
        fmt(icon.y + icon.height - 7.0),
        fmt(icon.x + 5.0),
        fmt(icon.y + icon.height - 11.0),
        fmt(icon.x + 13.0),
        fmt(icon.y + icon.height - 11.0)
    ))
}

fn draw_image_placement(
    document: &mut LopdfDocument,
    page_id: LopdfObjectId,
    ext_gstates: &mut BTreeMap<u32, LopdfObjectId>,
    image_counter: &mut u32,
    image_data: &str,
    bounds: &FlattenBounds,
    opacity: f64,
) -> AppResult<String> {
    let image_bytes = decode_image_data(image_data)?;
    if image_bytes.len() > MAX_IMAGE_BYTES {
        return Err(AppError::InvalidInput(format!(
            "Signature image cannot exceed {} bytes",
            MAX_IMAGE_BYTES
        )));
    }
    let image = super::export::decode_overlay_image(&image_bytes, "Signature")?;
    let (width, height, rgb, alpha) = image_to_pdf_rgb_and_alpha(image);
    if width == 0 || height == 0 {
        return Err(AppError::InvalidInput(
            "Signature image must have positive dimensions".to_string(),
        ));
    }

    let mut image_dictionary = dictionary! {
            "Type" => "XObject",
            "Subtype" => "Image",
            "Width" => width as i64,
            "Height" => height as i64,
            "ColorSpace" => "DeviceRGB",
            "BitsPerComponent" => 8,
    };
    if let Some(alpha) = alpha {
        let mask_id = document.add_object(Stream::new(
            dictionary! {
                "Type" => "XObject",
                "Subtype" => "Image",
                "Width" => width as i64,
                "Height" => height as i64,
                "ColorSpace" => "DeviceGray",
                "BitsPerComponent" => 8,
            },
            alpha,
        ));
        image_dictionary.set("SMask", LopdfObject::Reference(mask_id));
    }

    let image_id = document.add_object(Stream::new(image_dictionary, rgb));
    *image_counter += 1;
    let resource_name = set_page_resource_reference(
        document,
        page_id,
        b"XObject",
        &format!("Im900PDF{}", image_counter),
        image_id,
    )?;
    let graphics_state = graphics_state_prefix(document, page_id, ext_gstates, opacity)?;
    let (draw_width, draw_height, draw_x, draw_y) = fit_image_in_bounds(width, height, bounds);

    Ok(format!(
        "q\n{}{w} 0 0 {h} {x} {y} cm\n/{name} Do\nQ\n",
        graphics_state,
        w = fmt(draw_width),
        h = fmt(draw_height),
        x = fmt(draw_x),
        y = fmt(draw_y),
        name = resource_name
    ))
}

fn decode_image_data(value: &str) -> AppResult<Vec<u8>> {
    let base64_part = value
        .split_once(',')
        .map(|(_, payload)| payload)
        .unwrap_or(value)
        .trim();
    decode_standard(base64_part)
        .map_err(|e| AppError::InvalidInput(format!("Invalid base64 image data: {e}")))
}

fn image_to_pdf_rgb_and_alpha(image: DynamicImage) -> (u32, u32, Vec<u8>, Option<Vec<u8>>) {
    let rgba = image.to_rgba8();
    let (width, height) = rgba.dimensions();
    let mut rgb = Vec::with_capacity((width * height * 3) as usize);
    let mut alpha = Vec::with_capacity((width * height) as usize);
    let mut has_alpha = false;
    for pixel in rgba.pixels() {
        rgb.extend_from_slice(&[pixel[0], pixel[1], pixel[2]]);
        alpha.push(pixel[3]);
        if pixel[3] < 255 {
            has_alpha = true;
        }
    }
    (width, height, rgb, has_alpha.then_some(alpha))
}

fn fit_image_in_bounds(width: u32, height: u32, bounds: &FlattenBounds) -> (f64, f64, f64, f64) {
    let image_aspect = f64::from(width) / f64::from(height);
    let bounds_aspect = bounds.width / bounds.height;
    let (draw_width, draw_height) = if image_aspect > bounds_aspect {
        (bounds.width, bounds.width / image_aspect)
    } else {
        (bounds.height * image_aspect, bounds.height)
    };
    let draw_x = bounds.x + (bounds.width - draw_width) / 2.0;
    let draw_y = bounds.y + (bounds.height - draw_height) / 2.0;
    (draw_width, draw_height, draw_x, draw_y)
}

fn graphics_state_prefix(
    document: &mut LopdfDocument,
    page_id: LopdfObjectId,
    ext_gstates: &mut BTreeMap<u32, LopdfObjectId>,
    opacity: f64,
) -> AppResult<String> {
    validate_opacity(opacity, "opacity")?;
    if opacity >= 0.999 {
        return Ok(String::new());
    }

    let key = (opacity * 1000.0).round().clamp(0.0, 1000.0) as u32;
    let object_id = match ext_gstates.get(&key) {
        Some(object_id) => *object_id,
        None => {
            let object_id = document.add_object(dictionary! {
                "Type" => "ExtGState",
                "CA" => opacity,
                "ca" => opacity,
            });
            ext_gstates.insert(key, object_id);
            object_id
        }
    };
    let resource_name = set_page_resource_reference(
        document,
        page_id,
        b"ExtGState",
        &format!("GS900PDF{}", key),
        object_id,
    )?;
    Ok(format!("/{resource_name} gs\n"))
}

fn color_to_rgb(value: &str) -> Option<(f64, f64, f64)> {
    let hex = value.trim().strip_prefix('#').unwrap_or(value.trim());
    if hex.len() != 6 || !hex.is_ascii() {
        return None;
    }
    let red = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let green = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let blue = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some((
        f64::from(red) / 255.0,
        f64::from(green) / 255.0,
        f64::from(blue) / 255.0,
    ))
}

fn fmt(value: f64) -> String {
    if value.is_finite() {
        format!("{value:.3}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string()
    } else {
        "0".to_string()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::{
        add_base14_font, color_to_rgb, draw_annotation_content, draw_placement_content,
        draw_text_at, fit_image_in_bounds, image_to_pdf_rgb_and_alpha, render_page_template,
        validate_bounds, validate_flatten_request, BatesNumberingOptions, BatesPosition,
        FlattenAnnotation, FlattenAnnotationType, FlattenBounds, FlattenPlacement,
        FlattenPlacementKind, FontResources, OverlayLabel, PageLabelEdge, PageLabelLayout,
        TextAlign, TextFont, FONT_BOLD_RESOURCE_BASE, FONT_REGULAR_RESOURCE_BASE,
        FONT_SIGNATURE_RESOURCE_BASE, MAX_TEXT_BYTES,
    };
    use crate::utils::error::AppError;
    use image::{DynamicImage, Rgba, RgbaImage};
    use lopdf::{dictionary, Document as LopdfDocument, Object as LopdfObject};

    fn test_fonts(document: &mut LopdfDocument) -> FontResources {
        FontResources {
            regular: add_base14_font(document, FONT_REGULAR_RESOURCE_BASE, "Helvetica").unwrap(),
            bold: add_base14_font(document, FONT_BOLD_RESOURCE_BASE, "Helvetica-Bold").unwrap(),
            signature: add_base14_font(document, FONT_SIGNATURE_RESOURCE_BASE, "Times-Italic")
                .unwrap(),
        }
    }

    #[test]
    fn validates_flatten_placement_page_bounds_and_text() {
        let err = validate_flatten_request(
            1,
            &[FlattenPlacement {
                id: "sig-1".to_string(),
                page_index: 2,
                kind: FlattenPlacementKind::SignatureText,
                bounds: FlattenBounds {
                    x: 1.0,
                    y: 1.0,
                    width: 10.0,
                    height: 10.0,
                },
                text: Some("Sam".to_string()),
                image_data: None,
                color: None,
                opacity: None,
            }],
            &[],
            None,
            None,
        )
        .expect_err("out-of-range placement should fail");

        match err {
            AppError::InvalidInput(message) => assert!(message.contains("out of range")),
            other => panic!("unexpected error variant: {other:?}"),
        }
    }

    #[test]
    fn validates_positive_flatten_bounds() {
        let err = validate_bounds(
            &FlattenBounds {
                x: 0.0,
                y: 0.0,
                width: 0.0,
                height: 12.0,
            },
            "placement",
        )
        .expect_err("zero width should fail");

        match err {
            AppError::InvalidInput(message) => assert!(message.contains("positive")),
            other => panic!("unexpected error variant: {other:?}"),
        }
    }

    #[test]
    fn validates_bates_page_indices() {
        let err = validate_flatten_request(
            2,
            &[],
            &[],
            None,
            Some(&BatesNumberingOptions {
                enabled: true,
                prefix: "ABC-".to_string(),
                suffix: String::new(),
                start_number: 1,
                digits: 4,
                position: BatesPosition::BottomRight,
                font_size: 8.0,
                color: "#000000".to_string(),
                margin: 24.0,
                page_indices: Some(vec![1, 1]),
            }),
        )
        .expect_err("duplicate Bates page indices should fail");

        match err {
            AppError::InvalidInput(message) => assert!(message.contains("duplicates")),
            other => panic!("unexpected error variant: {other:?}"),
        }
    }

    #[test]
    fn renders_page_number_templates() {
        assert_eq!(
            render_page_template("Page {page} of {total}", 2, 9),
            "Page 3 of 9"
        );
    }

    #[test]
    fn parses_hex_colors() {
        assert_eq!(color_to_rgb("#FF8000"), Some((1.0, 128.0 / 255.0, 0.0)));
        assert_eq!(color_to_rgb("not-a-color"), None);
    }

    #[test]
    fn validates_colors_and_text_lengths() {
        let long_text = "x".repeat(MAX_TEXT_BYTES + 1);
        let err = validate_flatten_request(
            1,
            &[FlattenPlacement {
                id: "sig-1".to_string(),
                page_index: 0,
                kind: FlattenPlacementKind::SignatureText,
                bounds: FlattenBounds {
                    x: 1.0,
                    y: 1.0,
                    width: 10.0,
                    height: 10.0,
                },
                text: Some(long_text),
                image_data: None,
                color: Some("not-a-color".to_string()),
                opacity: None,
            }],
            &[],
            None,
            None,
        )
        .expect_err("invalid color should fail before drawing");

        match err {
            AppError::InvalidInput(message) => assert!(message.contains("hex color")),
            other => panic!("unexpected error variant: {other:?}"),
        }
    }

    #[test]
    fn encodes_winansi_hex_and_rejects_lossy_overlay_labels() {
        let mut document = LopdfDocument::new();
        let fonts = test_fonts(&mut document);
        let font = fonts.get(TextFont::Signature);
        for (text, expected) in [
            ("Démo Sign", "44E96D6F205369676E"),
            (
                "Example (signer)\\stamp\nNext",
                "4578616D706C6520287369676E6572295C7374616D70204E657874",
            ),
        ] {
            assert_eq!(
                OverlayLabel::new(&document, font, text).unwrap().hex,
                expected
            );
        }
        for text in ["日本語", "Example\u{0007}", "a\u{0301}"] {
            assert!(matches!(
                OverlayLabel::new(&document, font, text),
                Err(AppError::InvalidInput(message)) if message.contains("Edit the label")
            ));
        }
        assert_eq!(color_to_rgb("A€BC"), None);
    }

    #[test]
    fn preserves_image_aspect_ratio_inside_bounds() {
        let bounds = FlattenBounds {
            x: 10.0,
            y: 20.0,
            width: 120.0,
            height: 120.0,
        };

        assert_eq!(
            fit_image_in_bounds(400, 200, &bounds),
            (120.0, 60.0, 10.0, 50.0)
        );
    }

    #[test]
    fn extracts_image_alpha_for_soft_masks() {
        let mut image = RgbaImage::new(2, 1);
        image.put_pixel(0, 0, Rgba([10, 20, 30, 255]));
        image.put_pixel(1, 0, Rgba([40, 50, 60, 128]));

        let (width, height, rgb, alpha) =
            image_to_pdf_rgb_and_alpha(DynamicImage::ImageRgba8(image));

        assert_eq!((width, height), (2, 1));
        assert_eq!(rgb, vec![10, 20, 30, 40, 50, 60]);
        assert_eq!(alpha, Some(vec![255, 128]));
    }

    #[test]
    fn circle_annotations_flatten_with_fill_and_stroke_opacity() {
        let mut document = LopdfDocument::with_version("1.7");
        let page_id = document.add_object(dictionary! {
            "Type" => "Page",
            "Resources" => dictionary! {},
        });
        let fonts = test_fonts(&mut document);
        let annotation = FlattenAnnotation {
            stroke: None,
            id: "circle-1".to_string(),
            page_index: 0,
            annotation_type: FlattenAnnotationType::Circle,
            color: "#336699".to_string(),
            content: None,
            bounds: FlattenBounds {
                x: 10.0,
                y: 20.0,
                width: 80.0,
                height: 40.0,
            },
        };
        let mut ext_gstates = BTreeMap::new();

        let content =
            draw_annotation_content(&mut document, page_id, fonts, &mut ext_gstates, &annotation)
                .expect("circle annotation should draw");

        assert!(content.contains("/GS900PDF70 gs"));
        assert!(content.contains(" rg\n"));
        assert!(content.contains("f\nQ\n"));
        assert!(content.contains("/GS900PDF700 gs"));
        assert!(content.contains(" RG\n"));
        assert!(content.contains("S\nQ\n"));
    }

    #[test]
    fn text_notes_flatten_as_compact_icons_not_full_note_boxes() {
        let mut document = LopdfDocument::with_version("1.7");
        let page_id = document.add_object(dictionary! {
            "Type" => "Page",
            "Resources" => dictionary! {},
        });
        let fonts = test_fonts(&mut document);
        let annotation = FlattenAnnotation {
            stroke: None,
            id: "note-1".to_string(),
            page_index: 0,
            annotation_type: FlattenAnnotationType::TextNote,
            color: "#336699".to_string(),
            content: Some("Do not flatten this popup as page text".to_string()),
            bounds: FlattenBounds {
                x: 10.0,
                y: 20.0,
                width: 120.0,
                height: 80.0,
            },
        };
        let mut ext_gstates = BTreeMap::new();

        let content =
            draw_annotation_content(&mut document, page_id, fonts, &mut ext_gstates, &annotation)
                .expect("text note should draw as icon");

        assert!(content.contains("10 80 22 20 re"));
        assert!(content.contains("1 1 1 RG"));
        assert!(!content.contains("Do not flatten this popup"));
        assert!(!content.contains("/F900PDF"));
    }

    fn inherited_crop_page(rotation: LopdfObject) -> (LopdfDocument, lopdf::ObjectId) {
        let mut document = LopdfDocument::with_version("1.7");
        let crop = document.add_object(vec![30.into(), 20.into(), 280.into(), 115.into()]);
        let rotation = document.add_object(rotation);
        let parent = document.new_object_id();
        let page = document.add_object(dictionary! {
            "Type" => "Page", "Parent" => parent, "Resources" => dictionary! {},
        });
        document.objects.insert(
            parent,
            LopdfObject::Dictionary(dictionary! {
                "Type" => "Pages",
                "Kids" => vec![LopdfObject::Reference(page)],
                "Count" => 1,
                "MediaBox" => vec![220.into(), 130.into(), 0.into(), 0.into()],
                "CropBox" => crop,
                "Rotate" => rotation,
            }),
        );
        let catalog = document.add_object(dictionary! {"Type" => "Catalog", "Pages" => parent});
        document.trailer.set("Root", catalog);
        (document, page)
    }

    #[test]
    fn mixed_rotated_ink_and_annotation_share_visible_page_space() {
        let (mut document, page) = inherited_crop_page(90.into());
        let pages = document.get_pages();
        let mut ink = FlattenAnnotation {
            id: "ink".into(),
            page_index: 0,
            annotation_type: FlattenAnnotationType::FreehandDraw,
            color: "#336699".into(),
            content: None,
            bounds: FlattenBounds {
                x: 10.,
                y: 20.,
                width: 40.,
                height: 160.,
            },
            stroke: Some(vec![
                crate::storage::annotations::StrokePoint { x: 10., y: 20. },
                crate::storage::annotations::StrokePoint { x: 50., y: 180. },
                crate::storage::annotations::StrokePoint { x: 10., y: 20. },
            ]),
        };
        let highlight = FlattenAnnotation {
            id: "highlight".into(),
            annotation_type: FlattenAnnotationType::Highlight,
            bounds: FlattenBounds {
                x: 3.,
                y: 140.,
                width: 25.,
                height: 30.,
            },
            stroke: None,
            ..ink.clone()
        };
        let check = |ink: &FlattenAnnotation| {
            super::validate_flatten_geometry(
                &document,
                &pages,
                1,
                &[],
                &[ink.clone(), highlight.clone()],
                None,
                None,
            )
        };
        let space = check(&ink).unwrap()[&0];
        assert_eq!(space.displayed_size(), (95., 190.));
        ink.stroke.as_mut().unwrap()[1].x = 100.;
        assert!(check(&ink).is_err());
        ink.stroke.as_mut().unwrap()[1].x = 50.;
        ink.stroke.as_mut().unwrap()[1].y = 195.;
        assert!(check(&ink).is_err());
        ink.stroke.as_mut().unwrap()[1].y = 180.;

        let fonts = test_fonts(&mut document);
        let mut states = BTreeMap::new();
        let ink = draw_annotation_content(&mut document, page, fonts, &mut states, &ink).unwrap();
        let highlight =
            draw_annotation_content(&mut document, page, fonts, &mut states, &highlight).unwrap();
        assert!(ink.contains("10 20 m\n50 180 l\n10 20 l"));
        assert!(!ink.contains(" re"));
        assert!(highlight.contains("3 140 25 30 re"));
        super::append_displayed_overlay(
            &mut document,
            page,
            space,
            format!("{ink}{highlight}").as_bytes(),
        )
        .unwrap();
        let ops = lopdf::content::Content::decode_strict(&document.get_page_content(page))
            .unwrap()
            .operations;
        let matrices = ops
            .iter()
            .filter(|op| op.operator == "cm")
            .collect::<Vec<_>>();
        assert_eq!(matrices.len(), 1);
        let matrix = matrices[0]
            .operands
            .iter()
            .map(|object| object.as_float().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(matrix, [0., 1., -1., 0., 220., 20.]);
    }

    #[test]
    fn freehand_annotations_flatten_as_dashed_preview_boxes() {
        let mut document = LopdfDocument::with_version("1.7");
        let page_id = document.add_object(dictionary! {
            "Type" => "Page",
            "Resources" => dictionary! {},
        });
        let fonts = test_fonts(&mut document);
        let annotation = FlattenAnnotation {
            stroke: None,
            id: "draw-1".to_string(),
            page_index: 0,
            annotation_type: FlattenAnnotationType::FreehandDraw,
            color: "#336699".to_string(),
            content: None,
            bounds: FlattenBounds {
                x: 10.0,
                y: 20.0,
                width: 80.0,
                height: 40.0,
            },
        };
        let mut ext_gstates = BTreeMap::new();

        let content =
            draw_annotation_content(&mut document, page_id, fonts, &mut ext_gstates, &annotation)
                .expect("freehand annotation should draw as dashed box");

        assert!(content.contains("/GS900PDF500 gs"));
        assert!(content.contains("[3 2] 0 d"));
        assert!(content.contains("1.5 w"));
        assert!(content.contains("10 20 80 40 re"));
        assert!(!content.contains("\nf\nQ\n"));
    }

    #[test]
    fn text_placements_use_pdf_base_fonts_that_match_viewer_contract() {
        let mut document = LopdfDocument::with_version("1.7");
        let page_id = document.add_object(dictionary! {
            "Type" => "Page",
            "Resources" => dictionary! {},
        });
        let fonts = test_fonts(&mut document);
        let mut ext_gstates = BTreeMap::new();
        let mut image_counter = 0;

        let signature_content = draw_placement_content(
            &mut document,
            page_id,
            fonts,
            &mut ext_gstates,
            &mut image_counter,
            &FlattenPlacement {
                id: "sig-1".to_string(),
                page_index: 0,
                kind: FlattenPlacementKind::SignatureText,
                bounds: FlattenBounds {
                    x: 10.0,
                    y: 20.0,
                    width: 140.0,
                    height: 42.0,
                },
                text: Some("Sam User".to_string()),
                image_data: None,
                color: None,
                opacity: None,
            },
        )
        .expect("signature should draw");

        let stamp_content = draw_placement_content(
            &mut document,
            page_id,
            fonts,
            &mut ext_gstates,
            &mut image_counter,
            &FlattenPlacement {
                id: "stamp-1".to_string(),
                page_index: 0,
                kind: FlattenPlacementKind::Stamp,
                bounds: FlattenBounds {
                    x: 10.0,
                    y: 80.0,
                    width: 140.0,
                    height: 42.0,
                },
                text: Some("APPROVED".to_string()),
                image_data: None,
                color: None,
                opacity: None,
            },
        )
        .expect("stamp should draw");

        assert!(signature_content.contains("/F900PDFSignature "));
        assert!(stamp_content.contains("/F900PDFBold "));
    }

    #[test]
    fn resource_registration_does_not_overwrite_existing_page_names() {
        let mut document = LopdfDocument::with_version("1.7");
        let existing_font_id = document.add_object(dictionary! {
            "Type" => "Font",
            "Subtype" => "Type1",
            "BaseFont" => "Courier",
        });
        let page_id = document.add_object(dictionary! {
            "Type" => "Page",
            "Resources" => dictionary! {
                "Font" => dictionary! {
                    FONT_REGULAR_RESOURCE_BASE => LopdfObject::Reference(existing_font_id),
                },
            },
        });
        let fonts = test_fonts(&mut document);
        let mut ext_gstates = BTreeMap::new();

        let content = draw_text_at(
            &mut document,
            page_id,
            fonts.get(TextFont::Regular),
            &mut ext_gstates,
            "Header",
            12.0,
            24.0,
            10.0,
            (0.0, 0.0, 0.0),
            TextAlign::Left,
            &mut PageLabelLayout::new((200., 200.)),
            PageLabelEdge::Bottom,
        )
        .expect("text should draw with collision-safe resource name");

        assert!(content.contains("/F900PDFRegular_1 10 Tf"));
        let page = document.get_dictionary(page_id).expect("page dictionary");
        let resources = page
            .get(b"Resources")
            .and_then(LopdfObject::as_dict)
            .expect("page resources");
        let fonts_group = resources
            .get(b"Font")
            .and_then(LopdfObject::as_dict)
            .expect("font resources");
        assert_eq!(
            fonts_group.get(FONT_REGULAR_RESOURCE_BASE.as_bytes()).ok(),
            Some(&LopdfObject::Reference(existing_font_id))
        );
        assert!(matches!(
            fonts_group.get(b"F900PDFRegular_1"),
            Ok(LopdfObject::Reference(_))
        ));
    }

    #[test]
    fn refuses_ambiguous_rotation_for_a_selected_overlay() {
        let (mut document, page) = inherited_crop_page(90.into());
        let pages = document.get_pages();
        let bates = BatesNumberingOptions {
            enabled: true,
            prefix: "R-".into(),
            suffix: String::new(),
            start_number: 14,
            digits: 4,
            position: BatesPosition::BottomRight,
            font_size: 10.,
            color: "#000000".into(),
            margin: 12.,
            page_indices: None,
        };
        document
            .get_dictionary_mut(page)
            .unwrap()
            .set("Rotate", LopdfObject::Null);
        let error =
            super::validate_flatten_geometry(&document, &pages, 1, &[], &[], None, Some(&bates))
                .err()
                .unwrap();
        assert!(error.to_string().contains("rotation"));

        document.get_dictionary_mut(page).unwrap().remove(b"Rotate");
        let spaces =
            super::validate_flatten_geometry(&document, &pages, 1, &[], &[], None, Some(&bates))
                .unwrap();
        let fonts = test_fonts(&mut document);
        let content = super::draw_bates_content(
            &mut document,
            page,
            fonts,
            &mut BTreeMap::new(),
            &bates,
            &mut PageLabelLayout::new(spaces[&0].displayed_size()),
            1,
        )
        .unwrap();
        assert!(content.contains("<522D30303134> Tj"));
        assert!(content.contains(" 12 Tm"));
    }

    #[test]
    fn centers_exact_advances_and_fits_long_watermarks_in_a_narrow_box() {
        let (mut document, page) = inherited_crop_page(90.into());
        let fonts = test_fonts(&mut document);
        let mut states = BTreeMap::new();
        let color = (0., 0., 0.);
        for (text, expected_x) in [("WWW", "75.01"), ("iii", "91.66")] {
            let content = draw_text_at(
                &mut document,
                page,
                fonts.get(TextFont::Signature),
                &mut states,
                text,
                100.,
                40.,
                20.,
                color,
                TextAlign::Center,
                &mut PageLabelLayout::new((200., 200.)),
                PageLabelEdge::Bottom,
            )
            .unwrap();
            assert!(
                content.contains(&format!("1 0 0 1 {expected_x} 40 Tm")),
                "{content}"
            );
        }

        let bounds = FlattenBounds {
            x: 5.,
            y: 10.,
            width: 44.,
            height: 160.,
        };
        let label = "WATERMARK";
        let content = super::draw_text_box(
            &mut document,
            page,
            fonts.get(TextFont::Bold),
            &mut states,
            label,
            &bounds,
            color,
            72.,
            0.18,
        )
        .unwrap();
        let ops = lopdf::content::Content::decode_strict(content.as_bytes())
            .unwrap()
            .operations;
        let op = |name| ops.iter().find(|op| op.operator == name).unwrap();
        let size = f64::from(op("Tf").operands[1].as_float().unwrap());
        let baseline = f64::from(op("Tm").operands[5].as_float().unwrap());
        assert!((1. ..18.).contains(&size));
        assert!((baseline - (90. - 0.30 * size)).abs() < 0.001);
        let bytes = op("Tj").operands[0].as_str().unwrap();
        assert_eq!(bytes, label.as_bytes());
        assert!(super::metrics::text_width("Helvetica-Bold", bytes, size).unwrap() <= 40.);
    }
    #[test]
    fn header_footer_and_bates_keep_displayed_anchors_at_all_turns() {
        let header_footer = super::HeaderFooterOptions {
            header_left: Some("Header".into()),
            header_center: None,
            header_right: None,
            footer_left: Some("Footer".into()),
            footer_center: None,
            footer_right: None,
            include_page_numbers: false,
            page_number_format: None,
            font_size: 10.,
            color: "#000000".into(),
            margin: 12.,
        };
        let bates = BatesNumberingOptions {
            enabled: true,
            prefix: "R-".into(),
            suffix: String::new(),
            start_number: 14,
            digits: 4,
            position: BatesPosition::BottomRight,
            font_size: 10.,
            color: "#000000".into(),
            margin: 12.,
            page_indices: None,
        };
        for rotation in [0, 90, 180, 270] {
            let (mut document, page) = inherited_crop_page(rotation.into());
            let spaces = super::validate_flatten_geometry(
                &document,
                &document.get_pages(),
                1,
                &[],
                &[],
                Some(&header_footer),
                Some(&bates),
            )
            .unwrap();
            let space = spaces[&0];
            let (width, height) = space.displayed_size();
            let fonts = test_fonts(&mut document);
            let mut states = BTreeMap::new();
            let mut labels = PageLabelLayout::new((width, height));
            let header_content = super::draw_header_footer_content(
                &mut document,
                page,
                fonts,
                &mut states,
                &header_footer,
                &mut labels,
                0,
                1,
            )
            .unwrap();
            assert!(header_content.contains(&format!(
                "1 0 0 1 12 {} Tm\n<486561646572> Tj",
                height - 22.
            )));
            assert!(header_content.contains("1 0 0 1 12 12 Tm\n<466F6F746572> Tj"));

            let text = super::draw_bates_content(
                &mut document,
                page,
                fonts,
                &mut states,
                &bates,
                &mut labels,
                1,
            )
            .unwrap();
            let advance = super::metrics::text_width("Helvetica", b"R-0014", 10.).unwrap();
            assert!(text.contains(&format!(
                "1 0 0 1 {} 12 Tm\n<522D30303134> Tj",
                super::fmt(width - 12. - advance)
            )));
        }
    }
    #[test]
    fn overlapping_footer_page_number_and_bates_stack_or_refuse_before_writing() {
        let (mut document, page) = inherited_crop_page(90.into());
        let fonts = test_fonts(&mut document);
        let mut states = BTreeMap::new();
        let header_footer = super::HeaderFooterOptions {
            header_left: None,
            header_center: None,
            header_right: None,
            footer_left: None,
            footer_center: None,
            footer_right: Some("VIEW FOOTER".into()),
            include_page_numbers: true,
            page_number_format: None,
            font_size: 10.,
            color: "#000000".into(),
            margin: 26.,
        };
        let bates = BatesNumberingOptions {
            enabled: true,
            prefix: "ROT-".into(),
            suffix: String::new(),
            start_number: 1,
            digits: 4,
            position: BatesPosition::BottomRight,
            font_size: 10.,
            color: "#000000".into(),
            margin: 26.,
            page_indices: None,
        };
        let mut labels = PageLabelLayout::new((210., 310.));
        let content = super::draw_header_footer_content(
            &mut document,
            page,
            fonts,
            &mut states,
            &header_footer,
            &mut labels,
            1,
            5,
        )
        .unwrap()
            + &super::draw_bates_content(
                &mut document,
                page,
                fonts,
                &mut states,
                &bates,
                &mut labels,
                1,
            )
            .unwrap();
        let ops = lopdf::content::Content::decode_strict(content.as_bytes())
            .unwrap()
            .operations;
        let baselines = ops
            .iter()
            .filter(|op| op.operator == "Tm")
            .map(|op| op.operands[5].as_float().unwrap())
            .collect::<Vec<_>>();
        let labels_written = ops
            .iter()
            .filter(|op| op.operator == "Tj")
            .map(|op| op.operands[0].as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(baselines, [26., 39., 52.]);
        assert_eq!(
            labels_written,
            [
                b"VIEW FOOTER".as_slice(),
                b"Page 2 of 5".as_slice(),
                b"ROT-0001".as_slice()
            ]
        );
        assert!(labels
            .occupied
            .windows(2)
            .all(|pair| pair[0].top < pair[1].bottom));

        for size in [(210., 38.), (90., 310.)] {
            let error = super::draw_header_footer_content(
                &mut document,
                page,
                fonts,
                &mut states,
                &header_footer,
                &mut PageLabelLayout::new(size),
                1,
                5,
            )
            .unwrap_err();
            assert!(
                matches!(error, AppError::InvalidInput(message) if message.contains("page labels do not fit"))
            );
        }
    }
}
