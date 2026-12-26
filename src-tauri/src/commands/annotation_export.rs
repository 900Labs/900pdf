//! Embed local annotations in the PDF snapshot written by ordinary Save As.

use std::collections::{BTreeMap, HashSet};
use std::io::Cursor;

use image::{ImageFormat, ImageReader, Limits};
use lopdf::{dictionary, text_string, Dictionary, Document, Object, ObjectId, Stream};
use pdfium_render::prelude::{
    PdfDocument, PdfPageAnnotationCommon, PdfPageContentRegenerationStrategy,
};
use serde::Deserialize;

use crate::storage::annotations::{Annotation, AnnotationType};
use crate::utils::base64::decode_standard;
use crate::utils::error::{AppError, AppResult};

const ANNOTATION_NAME_PREFIX: &str = "900pdf-annotation:";
const SIGNATURE_CONTENT_PREFIX: &str = "900pdf-signature-v1:";
const MAX_STAMP_IMAGE_BYTES: usize = 8 * 1024 * 1024;
const MAX_STAMP_BASE64_BYTES: usize = MAX_STAMP_IMAGE_BYTES.div_ceil(3) * 4;

/// The caller supplies a fresh snapshot of the currently open source on every save.
/// A separately opened copy retains its embedded annotations as native annotations.
pub(crate) fn embed_local_annotations(
    document: &mut Document,
    annotations: &[Annotation],
    owned_ids: &HashSet<String>,
) -> AppResult<()> {
    if annotations.is_empty() && owned_ids.is_empty() {
        return Ok(());
    }
    if document.is_encrypted() {
        return Err(AppError::InvalidInput(
            "Saving local annotations into an encrypted PDF is not supported".to_string(),
        ));
    }

    let pages = document.get_pages();
    let mut annotations_by_page = BTreeMap::<u32, Vec<&Annotation>>::new();
    for annotation in annotations {
        let page_number = annotation.page_index.saturating_add(1);
        if !pages.contains_key(&page_number) {
            return Err(AppError::InvalidInput(format!(
                "Annotation is on page {page_number}, outside the document"
            )));
        }
        annotations_by_page
            .entry(page_number)
            .or_default()
            .push(annotation);
    }

    let active_ids = annotations
        .iter()
        .map(|annotation| annotation.id.as_str())
        .collect::<HashSet<_>>();
    let mut replaced = false;
    for (page_number, page_id) in pages {
        let additions = annotations_by_page.remove(&page_number).unwrap_or_default();
        if additions.is_empty() && owned_ids.is_empty() {
            continue;
        }
        let mut native = read_page_annotations(document, page_id)?;
        let original_len = native.len();
        native.retain(|entry| {
            let name = document
                .dereference(entry)
                .and_then(|(_, object)| object.as_dict())
                .and_then(|annotation| annotation.get(b"NM"))
                .and_then(Object::as_str);
            !name
                .ok()
                .and_then(|name| std::str::from_utf8(name).ok())
                .and_then(local_annotation_id)
                .is_some_and(|id| owned_ids.contains(id) || active_ids.contains(id))
        });
        let removed = native.len() != original_len;
        replaced |= removed;
        if additions.is_empty() && !removed {
            continue;
        }
        if !additions.is_empty() {
            let geometry = PageGeometry::read(document, page_id)?;
            for annotation in additions {
                native.push(Object::Reference(add_annotation(
                    document, page_id, &geometry, annotation,
                )?));
            }
        }
        // Replace the page's array directly. Indirect arrays may be shared by pages.
        document
            .get_dictionary_mut(page_id)
            .map_err(pdf_error)?
            .set("Annots", Object::Array(native));
    }
    if replaced || !owned_ids.is_empty() {
        // The serialized PDFium snapshot can still contain detached annotation
        // objects. Exclude them and their appearances from the resulting file.
        document.prune_objects();
    }
    if !annotations.is_empty()
        && matches!(
            document.version.as_str(),
            "1.0" | "1.1" | "1.2" | "1.3" | "1.4" | "1.5" | "1.6"
        )
    {
        document.version = "1.7".to_string();
    }
    Ok(())
}

/// Keep editable local overlays from being painted a second time by PDFium.
/// PDFium changes only the loaded document. It never writes to the source file
/// until Save As serializes a snapshot to its separate staging path.
pub(crate) fn remove_owned_annotations_from_view(
    document: &mut PdfDocument<'_>,
    owned_ids: &HashSet<String>,
) -> AppResult<()> {
    if owned_ids.is_empty() {
        return Ok(());
    }
    for page_index in document.pages().as_range() {
        let mut page = document.pages().get(page_index)?;
        page.set_content_regeneration_strategy(PdfPageContentRegenerationStrategy::Manual);
        for index in page.annotations().as_range().rev() {
            let annotation = page.annotations().get(index)?;
            if annotation
                .name()
                .as_deref()
                .and_then(local_annotation_id)
                .is_some_and(|id| owned_ids.contains(id))
            {
                page.annotations_mut().delete_annotation(annotation)?;
            }
        }
    }
    Ok(())
}

fn local_annotation_id(name: &str) -> Option<&str> {
    name.strip_prefix(ANNOTATION_NAME_PREFIX)
}

fn read_page_annotations(document: &Document, page_id: ObjectId) -> AppResult<Vec<Object>> {
    let page = document.get_dictionary(page_id).map_err(pdf_error)?;
    if !page.has(b"Annots") {
        return Ok(Vec::new());
    }
    match page.get_deref(b"Annots", document).map_err(pdf_error)? {
        Object::Null => Ok(Vec::new()),
        entry => entry.as_array().cloned().map_err(pdf_error),
    }
}

fn annotation_name(annotation: &Annotation) -> Vec<u8> {
    format!("{ANNOTATION_NAME_PREFIX}{}", annotation.id).into_bytes()
}

fn add_annotation(
    document: &mut Document,
    page_id: ObjectId,
    geometry: &PageGeometry,
    annotation: &Annotation,
) -> AppResult<ObjectId> {
    use AnnotationType::*;

    let bounds = &annotation.bounds;
    if ![bounds.x, bounds.y, bounds.width, bounds.height]
        .into_iter()
        .all(f32::is_finite)
        || bounds.width < 0.0
        || bounds.height < 0.0
    {
        return Err(AppError::InvalidInput(
            "Annotation bounds must be finite with non-negative dimensions".to_string(),
        ));
    }
    // Straight lines can have a zero-height or zero-width selection in the UI.
    let padding = if annotation.annotation_type == AnnotationType::FreehandDraw
        && annotation.stroke.is_some()
    {
        0.75
    } else {
        0.0
    };
    let width = bounds.width.max(1.0) + padding * 2.0;
    let height = bounds.height.max(1.0) + padding * 2.0;
    let left = bounds.x - padding;
    let bottom = bounds.y - padding;
    let right = left + width;
    let top = bottom + height;
    let top_left = geometry.point(left, top);
    let top_right = geometry.point(right, top);
    let bottom_left = geometry.point(left, bottom);
    let bottom_right = geometry.point(right, bottom);
    let rect = rectangle_bounds([top_left, top_right, bottom_left, bottom_right])?;

    let (subtype, opacity) = match annotation.annotation_type {
        Highlight => ("Highlight", 0.35),
        Underline => ("Underline", 0.9),
        Strikethrough => ("StrikeOut", 0.9),
        FreehandDraw => ("Ink", 0.5),
        TextNote => ("Text", 0.7),
        Rectangle => ("Square", 0.7),
        Circle => ("Circle", 0.7),
        Arrow => ("Line", 0.7),
        Stamp => ("Stamp", 0.7),
        Redaction => ("Redact", 0.72),
    };
    let color = annotation_color(&annotation.color);
    let mut dictionary = dictionary! {
        "Type" => "Annot",
        "Subtype" => subtype,
        "Rect" => numbers(rect),
        "P" => Object::Reference(page_id),
        "F" => 4,
        "C" => numbers(color),
        "CA" => opacity,
        "NM" => Object::string_literal(annotation_name(annotation)),
    };
    if let Some(content) = &annotation.content {
        dictionary.set("Contents", text_string(content));
    }
    if let Ok(date) = chrono::DateTime::parse_from_rfc3339(&annotation.updated_at) {
        dictionary.set(
            "M",
            Object::string_literal(
                date.with_timezone(&chrono::Utc)
                    .format("D:%Y%m%d%H%M%SZ")
                    .to_string(),
            ),
        );
    }

    match annotation.annotation_type {
        Highlight | Underline | Strikethrough | Redaction => dictionary.set(
            "QuadPoints",
            numbers(
                [top_left, top_right, bottom_left, bottom_right]
                    .into_iter()
                    .flatten(),
            ),
        ),
        TextNote => dictionary.set("Name", "Comment"),
        Rectangle | Circle => dictionary.set("BS", dictionary! { "W" => 2 }),
        Arrow => {
            dictionary.set("L", numbers([bottom_left, top_right].into_iter().flatten()));
            dictionary.set(
                "LE",
                Object::Array(vec![
                    Object::Name(b"None".to_vec()),
                    Object::Name(b"ClosedArrow".to_vec()),
                ]),
            );
            dictionary.set("BS", dictionary! { "W" => 2 });
        }
        FreehandDraw => {
            let path: Vec<f32> = if let Some(points) = &annotation.stroke {
                points
                    .iter()
                    .flat_map(|point| geometry.point(point.x, point.y))
                    .collect()
            } else {
                [bottom_left, bottom_right, top_right, top_left, bottom_left]
                    .into_iter()
                    .flatten()
                    .collect()
            };
            dictionary.set("InkList", Object::Array(vec![numbers(path)]));
            if annotation.stroke.is_some() {
                dictionary.set("BS", dictionary! { "W" => 1.5 });
            } else {
                dictionary.set(
                    "BS",
                    dictionary! { "W" => 1.5, "S" => "D", "D" => vec![3.into(), 2.into()] },
                );
            }
        }
        Stamp => dictionary.set("Name", "Draft"),
    }

    let appearance = Appearance {
        width,
        height,
        color,
        opacity,
        resources: Dictionary::new(),
    };
    let appearance = appearance.add(document, annotation, geometry, &mut dictionary)?;
    dictionary.set("AP", dictionary! { "N" => Object::Reference(appearance) });
    let annotation_id = document.add_object(dictionary);
    Ok(annotation_id)
}

struct PageGeometry {
    left: f32,
    bottom: f32,
    width: f32,
    height: f32,
    rotation: i64,
}

impl PageGeometry {
    fn read(document: &Document, page_id: ObjectId) -> AppResult<Self> {
        let [left, bottom, right, top] = visible_page_box(document, page_id)?;
        Ok(Self {
            left,
            bottom,
            width: right - left,
            height: top - bottom,
            rotation: page_rotation(document, page_id)?,
        })
    }

    /// Convert crop-relative display coordinates back to default PDF user space.
    fn point(&self, x: f32, y: f32) -> [f32; 2] {
        let (x, y) = match self.rotation {
            90 => (self.width - y, x),
            180 => (self.width - x, self.height - y),
            270 => (y, self.height - x),
            _ => (x, y),
        };
        [self.left + x, self.bottom + y]
    }

    fn appearance_matrix(&self) -> [f32; 6] {
        match self.rotation {
            90 => [0., 1., -1., 0., 0., 0.],
            180 => [-1., 0., 0., -1., 0., 0.],
            270 => [0., -1., 1., 0., 0., 0.],
            _ => [1., 0., 0., 1., 0., 0.],
        }
    }
}

pub(super) fn page_rotation(document: &Document, page_id: ObjectId) -> AppResult<i64> {
    let (entry, crossed_null) = inherited_entry(document, page_id, b"Rotate")?;
    let rotation = match entry {
        None => 0,
        Some(Object::Real(degrees)) if degrees.fract() == 0.0 => {
            i64::from((*degrees % 360.) as i32)
        }
        Some(entry) => entry.as_i64().map_err(page_geometry_error)?,
    };
    if rotation % 90 != 0 {
        return Err(AppError::PdfEngine(
            "PDF page rotation must be a multiple of 90 degrees".into(),
        ));
    }
    let rotation = rotation.rem_euclid(360);
    // PDFium treats null as zero, while other readers inherit the parent's rotation.
    if crossed_null && rotation != 0 {
        return Err(AppError::PdfEngine(
            "Ambiguous PDF page rotation from a null entry and nonzero inherited angle".into(),
        ));
    }
    Ok(rotation)
}

/// PDFium clips the inherited crop to the media box before applying rotation.
pub(super) fn visible_page_box(document: &Document, page_id: ObjectId) -> AppResult<[f32; 4]> {
    let (crop_entry, crossed_null) = inherited_entry(document, page_id, b"CropBox")?;
    let crop = crop_entry
        .map(|entry| read_page_box(document, entry))
        .transpose()?;
    let media = inherited_entry(document, page_id, b"MediaBox")?
        .0
        .map(|entry| read_page_box(document, entry))
        .transpose()?;
    let bounds = match (crop, media) {
        (Some(crop), Some(media)) => [
            crop[0].max(media[0]),
            crop[1].max(media[1]),
            crop[2].min(media[2]),
            crop[3].min(media[3]),
        ],
        (Some(bounds), None) | (None, Some(bounds)) => bounds,
        (None, None) => return Err(AppError::PdfEngine("Cannot locate a PDF page box".into())),
    };
    // At a null CropBox, PDFium shows the media box. Other readers inherit the crop.
    if crossed_null && crop.is_some() && Some(bounds) != media {
        return Err(AppError::PdfEngine(
            "Ambiguous PDF CropBox from a null entry and differing inherited bounds".into(),
        ));
    }
    let [left, bottom, right, top] = bounds;
    let width = right - left;
    let height = top - bottom;
    if !width.is_finite() || !height.is_finite() || width <= 0.0 || height <= 0.0 {
        return Err(AppError::PdfEngine("Invalid PDF page box".into()));
    }
    Ok(bounds)
}

fn read_page_box(document: &Document, entry: &Object) -> AppResult<[f32; 4]> {
    let [left, bottom, right, top] = entry.as_array().map_err(page_geometry_error)?.as_slice()
    else {
        return Err(AppError::PdfEngine("Invalid PDF page box".into()));
    };
    let coordinate = |object| {
        document
            .dereference(object)
            .and_then(|(_, object)| object.as_float())
            .map_err(page_geometry_error)
    };
    let bounds = [
        coordinate(left)?,
        coordinate(bottom)?,
        coordinate(right)?,
        coordinate(top)?,
    ];
    if !bounds.into_iter().all(f32::is_finite) {
        return Err(AppError::PdfEngine("Invalid PDF page box".into()));
    }
    // A PDF rectangle may specify either pair of opposite corners.
    let [x1, y1, x2, y2] = bounds;
    Ok([x1.min(x2), y1.min(y2), x1.max(x2), y1.max(y2)])
}

pub(super) fn inherited_entry<'a>(
    document: &'a Document,
    mut id: ObjectId,
    key: &[u8],
) -> AppResult<(Option<&'a Object>, bool)> {
    let mut visited = HashSet::new();
    let mut crossed_null = false;
    while visited.insert(id) {
        let page = document.get_dictionary(id).map_err(page_geometry_error)?;
        if let Ok(entry) = page.get(key) {
            let (_, entry) = document.dereference(entry).map_err(page_geometry_error)?;
            if !matches!(entry, Object::Null) {
                return Ok((Some(entry), crossed_null));
            }
            crossed_null = true;
        }
        let Ok(parent) = page.get(b"Parent").and_then(Object::as_reference) else {
            return Ok((None, crossed_null));
        };
        id = parent;
    }
    Err(AppError::PdfEngine("Cycle in PDF page tree".to_string()))
}

fn page_geometry_error(error: lopdf::Error) -> AppError {
    AppError::PdfEngine(format!("Could not resolve PDF page geometry: {error}"))
}

fn rectangle_bounds(points: [[f32; 2]; 4]) -> AppResult<[f32; 4]> {
    if !points.iter().flatten().copied().all(f32::is_finite) {
        return Err(AppError::InvalidInput(
            "Annotation coordinates exceed PDF limits".to_string(),
        ));
    }
    let [mut left, mut bottom] = points[0];
    let (mut right, mut top) = (left, bottom);
    for [x, y] in points {
        left = left.min(x);
        bottom = bottom.min(y);
        right = right.max(x);
        top = top.max(y);
    }
    if left == right || bottom == top {
        return Err(AppError::InvalidInput(
            "Annotation rectangle has no area".to_string(),
        ));
    }
    Ok([left, bottom, right, top])
}

fn numbers(values: impl IntoIterator<Item = f32>) -> Object {
    Object::Array(values.into_iter().map(Object::Real).collect())
}

fn annotation_color(color: &str) -> [f32; 3] {
    let rgb = color
        .strip_prefix('#')
        .filter(|value| value.len() == 6)
        .and_then(|value| u32::from_str_radix(value, 16).ok())
        .unwrap_or(0xffff00);
    [16, 8, 0].map(|shift| ((rgb >> shift) & 0xff) as f32 / 255.0)
}

fn pdf_error(error: lopdf::Error) -> AppError {
    AppError::PdfEngine(format!("Could not embed PDF annotations: {error}"))
}

/// A form XObject gives each annotation a portable visual without altering page content.
struct Appearance {
    width: f32,
    height: f32,
    color: [f32; 3],
    opacity: f32,
    resources: Dictionary,
}

impl Appearance {
    fn add(
        mut self,
        document: &mut Document,
        annotation: &Annotation,
        geometry: &PageGeometry,
        dictionary: &mut Dictionary,
    ) -> AppResult<ObjectId> {
        use AnnotationType::*;
        let (w, h) = (self.width, self.height);
        let border = format!("0.5 0.5 {} {} re", (w - 1.).max(0.), (h - 1.).max(0.));
        let body = match annotation.annotation_type {
            Highlight => format!("0 0 {w} {h} re f"),
            Underline => format!("1.5 w 1 J 0 0.75 m {w} 0.75 l S"),
            Strikethrough => {
                let mid = h / 2.0;
                format!("1.5 w 1 J 0 {mid} m {w} {mid} l S")
            }
            FreehandDraw => {
                if let Some(points) = &annotation.stroke {
                    let mut path = String::from("1.5 w 1 J 1 j ");
                    for (i, point) in points.iter().enumerate() {
                        path.push_str(&format!(
                            "{} {} {} ",
                            point.x - annotation.bounds.x + 0.75,
                            point.y - annotation.bounds.y + 0.75,
                            if i == 0 { "m" } else { "l" }
                        ));
                    }
                    path.push('S');
                    path
                } else {
                    format!("1.5 w [3 2] 0 d {border} S")
                }
            }
            TextNote => {
                let note_w = w.min(22.0);
                let note_h = h.min(20.0);
                let bottom = h - note_h;
                let first = bottom + note_h * 0.65;
                let second = bottom + note_h * 0.43;
                format!("0 {bottom} {note_w} {note_h} re f 1 1 1 RG 1 w {} {first} m {} {first} l {} {second} m {} {second} l S", note_w * 0.22, note_w * 0.78, note_w * 0.22, note_w * 0.61)
            }
            Rectangle => format!("q /Fill gs {border} f Q 2 w {border} S"),
            Circle => {
                let ellipse = ellipse_path(w, h);
                format!("q /Fill gs {ellipse} f Q 2 w {ellipse} S")
            }
            Arrow => {
                let head_length = w.hypot(h).min(16.0) / 2.0;
                let theta = h.atan2(w);
                let angle = std::f32::consts::FRAC_PI_6;
                let tip_x = (w - 1.0).max(0.);
                let tip_y = (h - 1.0).max(0.);
                let left = (
                    tip_x - head_length * (theta - angle).cos(),
                    tip_y - head_length * (theta - angle).sin(),
                );
                let right = (
                    tip_x - head_length * (theta + angle).cos(),
                    tip_y - head_length * (theta + angle).sin(),
                );
                format!(
                    "2 w 1 J 1 1 m {tip_x} {tip_y} l S {tip_x} {tip_y} m {} {} l {} {} l h f",
                    left.0, left.1, right.0, right.1
                )
            }
            Redaction => {
                // A visible pending mark must not be mistaken for burned redaction.
                if annotation.content.is_none() {
                    dictionary.set("Contents", text_string("Pending redaction"));
                }
                format!("1.5 w [3 2] 0 d {border} S [] 0 d 0 0 m {w} {h} l S 0 {h} m {w} 0 l S")
            }
            Stamp => self.stamp(document, annotation, dictionary, &border)?,
        };
        self.resources.set("ExtGState", dictionary! {
            "Normal" => dictionary! { "Type" => "ExtGState", "CA" => self.opacity, "ca" => self.opacity },
            "Fill" => dictionary! { "Type" => "ExtGState", "CA" => 0.07, "ca" => 0.07 },
        });
        let [red, green, blue] = self.color;
        let content =
            format!("q /Normal gs {red} {green} {blue} RG {red} {green} {blue} rg {body}\nQ\n");
        let mut stream = Stream::new(
            dictionary! {
                "Type" => "XObject", "Subtype" => "Form",
                "BBox" => numbers([0., 0., w, h]),
                "Matrix" => numbers(geometry.appearance_matrix()),
                "Resources" => self.resources,
            },
            content.into_bytes(),
        );
        stream.compress().map_err(pdf_error)?;
        Ok(document.add_object(stream))
    }

    fn stamp(
        &mut self,
        document: &mut Document,
        annotation: &Annotation,
        dictionary: &mut Dictionary,
        border: &str,
    ) -> AppResult<String> {
        let content = annotation.content.as_deref().unwrap_or("STAMP");
        let payload = content
            .strip_prefix(SIGNATURE_CONTENT_PREFIX)
            .and_then(|json| serde_json::from_str::<SignaturePayload>(json).ok());
        let (w, h) = (self.width, self.height);
        let (label, font, decorated) = if let Some(payload) = payload.as_ref() {
            let is_signature = matches!(payload.kind.as_str(), "signature" | "initials");
            self.opacity = payload
                .opacity
                .unwrap_or(if is_signature { 1.0 } else { self.opacity })
                .clamp(0.0, 1.0);
            dictionary.set("CA", self.opacity);
            if payload.mode == "image" {
                dictionary.set("Contents", text_string(&payload.label));
                let (image_ref, width, height) = add_stamp_image(document, &payload.value)?;
                self.resources.set(
                    "XObject",
                    dictionary! { "Im" => Object::Reference(image_ref) },
                );
                let scale = (w / width).min(h / height);
                let (width, height) = (width * scale, height * scale);
                let (x, y) = ((w - width) / 2., (h - height) / 2.);
                return Ok(format!("{width} 0 0 {height} {x} {y} cm /Im Do"));
            }
            (
                &*payload.value,
                if is_signature {
                    "Times-Italic"
                } else {
                    "Helvetica-Bold"
                },
                payload.kind == "stamp",
            )
        } else {
            (content, "Helvetica-Bold", true)
        };
        dictionary.set("Contents", text_string(label));
        let font = dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => font, "Encoding" => "WinAnsiEncoding",
        };
        let encoding = font.get_font_encoding(document).map_err(pdf_error)?;
        // lopdf silently drops characters that are missing from a one-byte
        // encoding. Require an exact round trip so the visible signature or
        // stamp can never differ from its stored text.
        let visible = encode_stamp_label(&encoding, label).ok_or_else(|| {
            let kind = match payload.as_ref().map(|value| value.kind.as_str()) {
                Some("signature") => "signature",
                Some("initials") => "initials annotation",
                Some("watermark") => "watermark",
                _ => "stamp",
            };
            let page = annotation.page_index + 1;
            AppError::InvalidInput(format!(
                "The {kind} on page {page} contains text that cannot be displayed in the saved PDF. Edit the text or replace it with a PNG or JPEG using Signatures > Source > Image."
            ))
        })?;
        self.resources.set("Font", dictionary! { "F1" => font });
        let hex = visible
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        let count = visible.len().max(1) as f32;
        let size = (h * 0.42).min(w / (count * 0.65)).min(36.0);
        let x = ((w - size * count * 0.52) / 2.).max(0.);
        let y = (h - size) / 2.;
        let outline = if decorated {
            format!("2 w {border} S ")
        } else {
            String::new()
        };
        Ok(format!(
            "{outline}BT /F1 {size} Tf {x} {y} Td <{hex}> Tj ET"
        ))
    }
}

pub(super) fn encode_stamp_label(encoding: &lopdf::Encoding<'_>, label: &str) -> Option<Vec<u8>> {
    let encoded = Document::encode_text(encoding, label);
    if label.chars().any(char::is_control)
        || encoded.len() != label.chars().count()
        || Document::decode_text(encoding, &encoded).ok().as_deref() != Some(label)
    {
        return None;
    }
    Some(encoded)
}

#[derive(Deserialize)]
struct SignaturePayload {
    kind: String,
    mode: String,
    label: String,
    value: String,
    opacity: Option<f32>,
}

fn ellipse_path(width: f32, height: f32) -> String {
    let (x, y) = (width / 2., height / 2.);
    let (rx, ry) = ((x - 0.5).max(0.), (y - 0.5).max(0.));
    let kappa = 0.552_284_8;
    let (dx, dy) = (rx * kappa, ry * kappa);
    format!(
        "{right} {y} m {right} {cy_top} {cx_right} {top} {x} {top} c {cx_left} {top} {left} {cy_top} {left} {y} c {left} {cy_bottom} {cx_left} {bottom} {x} {bottom} c {cx_right} {bottom} {right} {cy_bottom} {right} {y} c h",
        right = x + rx, left = x - rx, top = y + ry, bottom = y - ry,
        cx_right = x + dx, cx_left = x - dx, cy_top = y + dy, cy_bottom = y - dy,
    )
}

fn add_stamp_image(document: &mut Document, data_url: &str) -> AppResult<(ObjectId, f32, f32)> {
    let invalid = || {
        AppError::InvalidInput(
            "Signature stamp image must be PNG or JPEG and fit within the image limits".to_string(),
        )
    };
    let (prefix, payload) = data_url.split_once(',').ok_or_else(invalid)?;
    let format = match prefix {
        "data:image/png;base64" => ImageFormat::Png,
        "data:image/jpeg;base64" => ImageFormat::Jpeg,
        _ => return Err(invalid()),
    };
    if payload.len() > MAX_STAMP_BASE64_BYTES {
        return Err(invalid());
    }
    let bytes = decode_standard(payload).map_err(|_| invalid())?;
    if bytes.len() > MAX_STAMP_IMAGE_BYTES {
        return Err(invalid());
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    let image = reader.decode().map_err(|_| invalid())?;
    let rgba = image.into_rgba8();
    let (width, height) = rgba.dimensions();
    let mut rgb = Vec::with_capacity(rgba.len() / 4 * 3);
    let mut alpha = Vec::with_capacity(rgba.len() / 4);
    for pixel in rgba.pixels() {
        rgb.extend_from_slice(&pixel.0[..3]);
        alpha.push(pixel[3]);
    }
    let mut stream = image_stream(width, height, "DeviceRGB", rgb);
    if alpha.iter().any(|value| *value != 255) {
        let mut mask = image_stream(width, height, "DeviceGray", alpha);
        mask.compress().map_err(pdf_error)?;
        stream
            .dict
            .set("SMask", Object::Reference(document.add_object(mask)));
    }
    stream.compress().map_err(pdf_error)?;
    Ok((document.add_object(stream), width as f32, height as f32))
}

fn image_stream(width: u32, height: u32, color_space: &str, data: Vec<u8>) -> Stream {
    Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Image",
            "Width" => i64::from(width), "Height" => i64::from(height),
            "ColorSpace" => color_space, "BitsPerComponent" => 8,
        },
        data,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::storage::annotations::{AnnotationBounds, AnnotationStatus};

    fn test_document(rotation: i64) -> (Document, ObjectId) {
        let mut document = Document::with_version("1.4");
        let pages_id = document.new_object_id();
        let native_annotation = document.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Text",
            "NM" => Object::string_literal("third-party"),
            "Rect" => numbers([50., 70., 80., 90.]),
            "Contents" => text_string("third-party annotation"),
        });
        let annotation_array =
            document.add_object(Object::Array(vec![Object::Reference(native_annotation)]));
        let page_id = document.add_object(dictionary! {
            "Type" => "Page", "Parent" => Object::Reference(pages_id),
            "Annots" => Object::Reference(annotation_array),
        });
        document.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages", "Kids" => vec![Object::Reference(page_id)], "Count" => 1,
                "MediaBox" => numbers([0., 0., 500., 600.]),
                "CropBox" => numbers([10., 20., 410., 520.]), "Rotate" => rotation,
            }),
        );
        let catalog = document.add_object(dictionary! {
            "Type" => "Catalog", "Pages" => Object::Reference(pages_id),
        });
        document.trailer.set("Root", Object::Reference(catalog));
        (document, page_id)
    }

    #[test]
    fn null_page_entries_are_accepted_if_they_do_not_change_geometry() {
        let (mut document, page_id) = test_document(90);
        let null = document.add_object(Object::Null);
        let page = document.get_dictionary_mut(page_id).unwrap();
        let parent = page.get(b"Parent").unwrap().as_reference().unwrap();
        page.set("CropBox", Object::Null);
        let parent = document.get_dictionary_mut(parent).unwrap();
        parent.set("CropBox", numbers([-10., -20., 510., 620.]));
        assert_eq!(
            visible_page_box(&document, page_id).unwrap(),
            [0., 0., 500., 600.]
        );
        assert_eq!(page_rotation(&document, page_id).unwrap(), 90);

        let page = document.add_object(dictionary! {
            "Type" => "Page", "MediaBox" => numbers([3., 5., 200., 300.]),
            "CropBox" => null, "Rotate" => Object::Null,
        });
        assert_eq!(
            visible_page_box(&document, page).unwrap(),
            [3., 5., 200., 300.]
        );
        assert_eq!(page_rotation(&document, page).unwrap(), 0);

        document
            .get_dictionary_mut(page)
            .unwrap()
            .set("Rotate", -90.0_f32);
        assert_eq!(page_rotation(&document, page).unwrap(), 270);
    }

    fn annotation(id: &str, annotation_type: AnnotationType, content: &str) -> Annotation {
        Annotation {
            stroke: None,
            id: id.into(),
            doc_id: "document".into(),
            page_index: 0,
            annotation_type,
            status: AnnotationStatus::default(),
            color: "#26BAE8".into(),
            content: Some(content.into()),
            bounds: AnnotationBounds {
                x: 10.,
                y: 30.,
                width: 40.,
                height: 20.,
            },
            replies: Vec::new(),
            created_at: "2026-12-09T12:00:00Z".into(),
            updated_at: "2026-12-09T12:00:00Z".into(),
        }
    }

    #[test]
    fn freehand_inklist_and_appearance_preserve_loop_points() {
        use crate::storage::annotations::StrokePoint;
        let (mut document, page_id) = test_document(0);
        let mut ink = annotation("ink", AnnotationType::FreehandDraw, "");
        ink.stroke = Some(vec![
            StrokePoint { x: 10., y: 30. },
            StrokePoint { x: 50., y: 50. },
            StrokePoint { x: 10., y: 30. },
        ]);
        embed_local_annotations(&mut document, &[ink], &Default::default()).unwrap();
        let annotations = page_annotation_dicts(&document, page_id);
        let ink = annotations
            .iter()
            .find(|a| a.get(b"Subtype").unwrap().as_name().unwrap() == b"Ink")
            .unwrap();
        let list = ink.get(b"InkList").unwrap().as_array().unwrap()[0]
            .as_array()
            .unwrap();
        let coords: Vec<_> = list.iter().map(|n| n.as_float().unwrap()).collect();
        assert_eq!(coords, vec![20., 50., 60., 70., 20., 50.]);
        let appearance = ink
            .get(b"AP")
            .unwrap()
            .as_dict()
            .unwrap()
            .get(b"N")
            .unwrap()
            .as_reference()
            .unwrap();
        let stream = document
            .get_object(appearance)
            .unwrap()
            .as_stream()
            .unwrap();
        let content = String::from_utf8(stream.decompressed_content().unwrap()).unwrap();
        assert!(content.contains("0.75 0.75 m 40.75 20.75 l 0.75 0.75 l"));
    }

    fn page_annotation_dicts(document: &Document, page_id: ObjectId) -> Vec<&Dictionary> {
        document
            .get_dictionary(page_id)
            .unwrap()
            .get_deref(b"Annots", document)
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| document.dereference(entry).unwrap().1.as_dict().unwrap())
            .collect()
    }

    fn numeric_array(object: &Object) -> Vec<f32> {
        object
            .as_array()
            .unwrap()
            .iter()
            .map(|number| number.as_float().unwrap())
            .collect()
    }

    #[test]
    fn annotation_export_has_native_types_and_rotated_crop_relative_geometry() {
        let (mut document, page_id) = test_document(90);
        let annotations = [
            annotation("local-note", AnnotationType::TextNote, "Ångström 測試"),
            annotation(
                "local-highlight",
                AnnotationType::Highlight,
                "highlight text",
            ),
        ];
        embed_local_annotations(&mut document, &annotations, &HashSet::new()).unwrap();
        let mut bytes = Vec::new();
        document.save_to(&mut bytes).unwrap();
        let reopened = Document::load_mem(&bytes).unwrap();
        let exported = page_annotation_dicts(&reopened, page_id);
        assert_eq!(exported.len(), 3);
        assert_eq!(
            lopdf::decode_text_string(exported[0].get(b"Contents").unwrap()).unwrap(),
            "third-party annotation"
        );
        assert_eq!(
            exported[1].get(b"Subtype").unwrap().as_name().unwrap(),
            b"Text"
        );
        assert_eq!(
            lopdf::decode_text_string(exported[1].get(b"Contents").unwrap()).unwrap(),
            "Ångström 測試"
        );
        assert_eq!(
            exported[2].get(b"Subtype").unwrap().as_name().unwrap(),
            b"Highlight"
        );
        assert_eq!(
            numeric_array(exported[2].get(b"Rect").unwrap()),
            [360., 30., 380., 70.]
        );
        assert_eq!(
            numeric_array(exported[2].get(b"QuadPoints").unwrap()),
            [360., 30., 360., 70., 380., 30., 380., 70.]
        );
        assert_eq!(
            numeric_array(exported[2].get(b"C").unwrap()),
            annotation_color("#26BAE8")
        );
        assert_eq!(exported[2].get(b"CA").unwrap().as_float().unwrap(), 0.35);
        let appearance = exported[2]
            .get(b"AP")
            .unwrap()
            .as_dict()
            .unwrap()
            .get_deref(b"N", &reopened)
            .unwrap()
            .as_stream()
            .unwrap();
        assert_eq!(
            numeric_array(appearance.dict.get(b"Matrix").unwrap()),
            [0., 1., -1., 0., 0., 0.]
        );
    }

    #[test]
    fn annotation_export_replaces_owned_annotations_and_retains_independent_ones() {
        let (mut document, page_id) = test_document(0);
        let original = [
            annotation("known", AnnotationType::TextNote, "stale original note"),
            annotation("keep", AnnotationType::TextNote, "independent note"),
        ];
        embed_local_annotations(&mut document, &original, &HashSet::new()).unwrap();
        let ids = HashSet::from(["known".to_string()]);
        let changed = [annotation("known", AnnotationType::TextNote, "edited note")];
        embed_local_annotations(&mut document, &changed, &ids).unwrap();
        let contents = |document: &Document| {
            page_annotation_dicts(document, page_id)
                .iter()
                .map(|annotation| {
                    lopdf::decode_text_string(annotation.get(b"Contents").unwrap()).unwrap()
                })
                .collect::<Vec<_>>()
        };
        assert_eq!(
            contents(&document),
            ["third-party annotation", "independent note", "edited note"]
        );
        embed_local_annotations(&mut document, &[], &ids).unwrap();
        assert_eq!(
            contents(&document),
            ["third-party annotation", "independent note"]
        );
        let recipient = [annotation(
            "recipient",
            AnnotationType::TextNote,
            "recipient note",
        )];
        embed_local_annotations(&mut document, &recipient, &HashSet::new()).unwrap();
        assert_eq!(
            contents(&document),
            [
                "third-party annotation",
                "independent note",
                "recipient note"
            ]
        );
        let mut bytes = Vec::new();
        document.save_to(&mut bytes).unwrap();
        let raw = String::from_utf8_lossy(&bytes);
        assert!(!raw.contains("stale original note"));
        assert!(!raw.contains("edited note"));
    }

    #[test]
    fn annotation_export_refuses_an_out_of_range_page() {
        let (mut document, _) = test_document(0);
        let mut invalid = annotation("invalid", AnnotationType::TextNote, "invalid note");
        invalid.page_index = 2;
        let error =
            embed_local_annotations(&mut document, &[invalid], &HashSet::new()).unwrap_err();
        assert!(matches!(error, AppError::InvalidInput(message) if message.contains("page 3")));
    }

    #[test]
    fn typed_stamp_uses_exact_win_ansi_glyphs_and_rejects_lossy_text() {
        let document = Document::with_version("1.7");
        let font = dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica-Bold",
            "Encoding" => "WinAnsiEncoding",
        };
        let encoding = font.get_font_encoding(&document).unwrap();
        let label = "Zoë € “Hi” – £";
        let encoded = encode_stamp_label(&encoding, label).unwrap();
        assert_eq!(
            encoded,
            [b'Z', b'o', 0xeb, b' ', 0x80, b' ', 0x93, b'H', b'i', 0x94, b' ', 0x96, b' ', 0xa3]
        );
        assert_eq!(Document::decode_text(&encoding, &encoded).unwrap(), label);

        for unsupported in ["姓名", "Sam 😀", "e\u{301}", "Sam\nName", "A\u{00a0}B"] {
            assert!(encode_stamp_label(&encoding, unsupported).is_none());
        }
    }

    #[test]
    fn typed_signature_with_unsupported_glyph_does_not_replace_page_annotations() {
        let (mut document, page_id) = test_document(0);
        let signature = annotation(
            "signature",
            AnnotationType::Stamp,
            r#"900pdf-signature-v1:{"kind":"signature","mode":"typed","label":"Signature","value":"Sam 李"}"#,
        );
        let error =
            embed_local_annotations(&mut document, &[signature], &HashSet::new()).unwrap_err();
        assert!(
            matches!(error, AppError::InvalidInput(message) if message.contains("signature on page 1") && message.contains("Source > Image"))
        );
        let annotations = page_annotation_dicts(&document, page_id);
        assert_eq!(annotations.len(), 1);
        assert_eq!(
            lopdf::decode_text_string(annotations[0].get(b"Contents").unwrap()).unwrap(),
            "third-party annotation"
        );
    }

    #[test]
    fn typed_stamp_appearance_contains_the_correct_extended_ansi_bytes() {
        let (mut document, page_id) = test_document(0);
        let stamp = annotation("stamp", AnnotationType::Stamp, "Zoë € “Hi” – £");
        embed_local_annotations(&mut document, &[stamp], &HashSet::new()).unwrap();
        let annotations = page_annotation_dicts(&document, page_id);
        let appearance = annotations[1]
            .get(b"AP")
            .unwrap()
            .as_dict()
            .unwrap()
            .get_deref(b"N", &document)
            .unwrap()
            .as_stream()
            .unwrap();
        let bytes = appearance.decompressed_content().unwrap();
        let operators = String::from_utf8(bytes).unwrap();
        assert!(
            operators.contains("<5a6feb20802093486994209620a3> Tj"),
            "{operators}"
        );
        assert_eq!(
            lopdf::decode_text_string(annotations[1].get(b"Contents").unwrap()).unwrap(),
            "Zoë € “Hi” – £"
        );
    }
}
