//! Keep only independently placed, visible pictures from simple digital pages.
use std::io::Cursor;

use image::{codecs::png::PngEncoder, ExtendedColorType, ImageEncoder, ImageFormat, ImageReader};
use lopdf::{content::Content, Dictionary, Document, Object, ObjectId, Stream};
use pdfium_render::prelude::{
    PdfBitmapFormat, PdfColor, PdfPage, PdfPageObjectCommon, PdfPageObjectType,
    PdfPageObjectsCommon, PdfRenderConfig,
};

use super::display::DisplayedPage;
use super::package::{MAX_MEDIA_BYTES, MAX_PICTURES, MAX_PICTURE_BYTES};
use crate::commands::{annotation_export::inherited_entry, edit::PageSpace};
use crate::pdf_engine::{geometry::PageGeometry, DocumentHandle};

const MAX_PAGE_CONTENT: usize = 512 * 1024;
const MAX_CONTENT_STREAMS: usize = 32;
const MAX_OPERATIONS: usize = 8_192;
const MAX_OBJECTS: usize = 512;
const MAX_PAGE_IMAGES: usize = 16;
const MAX_IMAGE_SAMPLES: i64 = 4_000_000;
const MAX_SOURCE_SAMPLES: i64 = 12_000_000;
const MAX_PAGE_PIXELS: u32 = 4_000_000;
const MAX_BITMAP_EDGE: u32 = 4_096;
const MAX_CROP_COORDINATE: f64 = 16_384.;
const MAX_SOURCE_IMAGE_BYTES: usize = 12 * 1024 * 1024;
const ISOLATION_POINTS: f64 = 2.;

type Bounds = [f64; 4];

pub(super) struct CandidatePage {
    crop: [f32; 4],
    rotation: u16,
    image_count: usize,
}

pub(super) struct Picture {
    /// Visible page points from the displayed bottom-left corner.
    pub(super) bounds: Bounds,
    pub(super) width: u32,
    pub(super) height: u32,
    pub(super) png: Vec<u8>,
}

/// Cap the cost of checking repeated source streams across one export.
pub(super) struct PreparationBudget {
    content_bytes: usize,
    image_bytes: usize,
}

impl Default for PreparationBudget {
    fn default() -> Self {
        Self {
            content_bytes: 64 * 1024 * 1024,
            image_bytes: 256 * 1024 * 1024,
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct PictureBudget {
    pictures: usize,
    bytes: usize,
    pixels: u32,
}

impl Default for PictureBudget {
    fn default() -> Self {
        Self {
            pictures: MAX_PICTURES,
            bytes: MAX_MEDIA_BYTES,
            pixels: 64_000_000,
        }
    }
}

impl CandidatePage {
    pub(super) fn prepare(
        document: &Document,
        id: ObjectId,
        crop: [f32; 4],
        rotation: u16,
        budget: &mut PreparationBudget,
    ) -> Option<Self> {
        let page = document.get_dictionary(id).ok()?;
        let catalog = document.catalog().ok()?;
        if catalog.has(b"OCProperties")
            || page.has(b"Group")
            || page.has(b"UserUnit")
            || page.has(b"OC")
            || !plain_annotations(document, page)?
        {
            return None;
        }
        let (resources, crossed_null) = inherited_entry(document, id, b"Resources").ok()?;
        let resources = resources?.as_dict().ok()?;
        if crossed_null || resources.has(b"ColorSpace") {
            return None;
        }
        let images = resources
            .get_deref(b"XObject", document)
            .ok()?
            .as_dict()
            .ok()?;
        let fonts = resources
            .get_deref(b"Font", document)
            .ok()?
            .as_dict()
            .ok()?;
        raster_size(crop.map(f64::from))?;
        PageSpace::for_page(document, id).ok()?;
        let content_limit = MAX_PAGE_CONTENT.min(budget.content_bytes);
        budget.content_bytes -= content_limit;
        let (contents, cost) = read_content(document, page, content_limit)?;
        budget.content_bytes += content_limit - cost;
        let operations = Content::decode_strict(&contents).ok()?.operations;
        if operations.len() > MAX_OPERATIONS {
            return None;
        }
        let mut depth = 0;
        let mut in_text = false;
        let mut image_count = 0;
        let mut samples = 0;
        for operation in operations {
            let args = operation.operands.as_slice();
            match operation.operator.as_str() {
                "q" if !in_text && args.is_empty() && depth < 32 => depth += 1,
                "Q" if !in_text && args.is_empty() && depth > 0 => depth -= 1,
                "BT" if !in_text && args.is_empty() => in_text = true,
                "ET" if in_text && args.is_empty() => in_text = false,
                "Do" if !in_text => {
                    let [Object::Name(name)] = args else {
                        return None;
                    };
                    let stream = images.get_deref(name, document).ok()?.as_stream().ok()?;
                    samples += opaque_image_samples(stream, budget)?;
                    image_count += 1;
                    if image_count > MAX_PAGE_IMAGES || samples > MAX_SOURCE_SAMPLES {
                        return None;
                    }
                }
                "Tf" if in_text => {
                    let [Object::Name(name), size] = args else {
                        return None;
                    };
                    if !numeric_operands(std::slice::from_ref(size), 1)
                        || !ordinary_font(fonts.get_deref(name, document).ok()?.as_dict().ok()?)
                    {
                        return None;
                    }
                }
                "Tr" if in_text && matches!(args, [Object::Integer(0 | 3)]) => {}
                "Tm" if in_text && numeric_operands(args, 6) => {}
                "Td" | "TD" if in_text && numeric_operands(args, 2) => {}
                "Tc" | "Tw" | "Tz" | "TL" | "Ts" if in_text && numeric_operands(args, 1) => {}
                "T*" if in_text && args.is_empty() => {}
                "Tj" | "'" if in_text && matches!(args, [Object::String(..)]) => {}
                "\"" if in_text
                    && matches!(args, [_, _, Object::String(..)])
                    && numeric_operands(&args[..2], 2) => {}
                "TJ" if in_text && valid_text_array(args) => {}
                "cm" if !in_text && numeric_operands(args, 6) => {}
                "g" | "G" if numeric_operands(args, 1) => {}
                "rg" | "RG" if numeric_operands(args, 3) => {}
                "k" | "K" if numeric_operands(args, 4) => {}
                "m" | "l" if !in_text && numeric_operands(args, 2) => {}
                "c" if !in_text && numeric_operands(args, 6) => {}
                "v" | "y" | "re" if !in_text && numeric_operands(args, 4) => {}
                "h" | "f" | "F" | "f*" | "n" if !in_text && args.is_empty() => {}
                _ => return None,
            }
        }
        (depth == 0 && !in_text && image_count > 0).then_some(Self {
            crop,
            rotation,
            image_count,
        })
    }
}

fn plain_annotations(document: &Document, page: &Dictionary) -> Option<bool> {
    if !page.has(b"Annots") {
        return Some(true);
    }
    match page.get_deref(b"Annots", document).ok()? {
        Object::Null => Some(true),
        Object::Array(annotations) => Some(annotations.is_empty()),
        _ => None,
    }
}

fn read_content(document: &Document, page: &Dictionary, limit: usize) -> Option<(Vec<u8>, usize)> {
    let contents = page.get_deref(b"Contents", document).ok()?;
    let entries = match contents {
        Object::Stream(_) => std::slice::from_ref(page.get(b"Contents").ok()?),
        Object::Array(entries) if entries.len() <= MAX_CONTENT_STREAMS => entries,
        _ => return None,
    };
    let mut bytes = Vec::new();
    let mut cost = 0;
    for entry in entries {
        let stream = document.dereference(entry).ok()?.1.as_stream().ok()?;
        let filter = single_filter(&stream.dict)?;
        if stream.dict.has(b"F")
            || stream.dict.has(b"DecodeParms")
            || !matches!(filter, None | Some(b"FlateDecode"))
        {
            return None;
        }
        if filter.is_some() {
            cost += stream.content.len();
        }
        let remaining = limit.checked_sub(cost)?;
        let decoded = stream.get_plain_content_with_limit(remaining).ok()?;
        cost += decoded.len();
        // A token or comment must not straddle two streams.
        if !bytes.is_empty()
            && !decoded.is_empty()
            && !bytes.ends_with(b"\n")
            && !bytes.ends_with(b"\r")
        {
            return None;
        }
        bytes.extend_from_slice(&decoded);
    }
    Some((bytes, cost))
}

fn numeric_operands(args: &[Object], count: usize) -> bool {
    args.len() == count
        && args.iter().all(|arg| {
            arg.as_float()
                .is_ok_and(|value| (-1_000_000. ..=1_000_000.).contains(&value))
        })
}

fn valid_text_array(args: &[Object]) -> bool {
    let [Object::Array(items)] = args else {
        return false;
    };
    items.iter().all(|item| {
        matches!(item, Object::String(..)) || numeric_operands(std::slice::from_ref(item), 1)
    })
}

fn ordinary_font(font: &Dictionary) -> bool {
    matches!(
        font.get(b"Subtype").and_then(Object::as_name),
        Ok(b"Type0" | b"Type1" | b"MMType1" | b"TrueType")
    )
}

fn single_filter(stream: &Dictionary) -> Option<Option<&[u8]>> {
    if !stream.has(b"Filter") {
        return Some(None);
    }
    let filter = match stream.get(b"Filter").ok()? {
        Object::Array(filters) if filters.len() == 1 => &filters[0],
        other => other,
    };
    filter.as_name().ok().map(Some)
}

fn opaque_image_samples(stream: &Stream, budget: &mut PreparationBudget) -> Option<i64> {
    let image = &stream.dict;
    if image.get(b"Subtype").ok()?.as_name().ok()? != b"Image"
        || image.get(b"BitsPerComponent").ok()?.as_i64().ok()? != 8
        || !matches!(
            image.get(b"ColorSpace").ok()?.as_name().ok()?,
            b"DeviceRGB" | b"DeviceGray"
        )
        || image.iter().any(|(name, _)| {
            !matches!(
                name.as_slice(),
                b"Type"
                    | b"Subtype"
                    | b"Width"
                    | b"Height"
                    | b"BitsPerComponent"
                    | b"ColorSpace"
                    | b"Length"
                    | b"Filter"
                    | b"Interpolate"
                    | b"Decode"
                    | b"Intent"
                    | b"Name"
            )
        })
    {
        return None;
    }
    let width = image.get(b"Width").ok()?.as_i64().ok()?;
    let height = image.get(b"Height").ok()?.as_i64().ok()?;
    if !(1..=i64::from(MAX_BITMAP_EDGE)).contains(&width)
        || !(1..=i64::from(MAX_BITMAP_EDGE)).contains(&height)
    {
        return None;
    }
    let samples = width * height;
    if samples > MAX_IMAGE_SAMPLES || stream.content.len() > MAX_SOURCE_IMAGE_BYTES {
        return None;
    }
    let colors = if image.get(b"ColorSpace").ok()?.as_name().ok()? == b"DeviceRGB" {
        3
    } else {
        1
    };
    let bytes = (samples * colors) as usize;
    match single_filter(image)? {
        None if stream.content.len() == bytes => {}
        Some(b"FlateDecode") => {
            // Validate length under the declared raster bound. The transient
            // decoded payload is never passed to rendering or packaging.
            budget.image_bytes = budget
                .image_bytes
                .checked_sub(bytes + stream.content.len())?;
            if stream.get_plain_content_with_limit(bytes).ok()?.len() != bytes {
                return None;
            }
        }
        Some(b"DCTDecode") => {
            budget.image_bytes = budget.image_bytes.checked_sub(stream.content.len())?;
            // Inspect the codestream dimensions without decoding pixels or
            // transferring its payload to the output document.
            let jpeg = ImageReader::with_format(Cursor::new(&stream.content), ImageFormat::Jpeg);
            if jpeg.into_dimensions().ok()? != (width as u32, height as u32) {
                return None;
            }
        }
        _ => return None,
    }
    Some(samples)
}

pub(super) fn extract(
    handle: &DocumentHandle,
    index: u16,
    candidates: CandidatePage,
    budget: &mut PictureBudget,
    allowed_y: &[[f64; 2]],
) -> Vec<Picture> {
    if allowed_y.is_empty() || budget.pictures == 0 || budget.bytes == 0 || budget.pixels == 0 {
        return Vec::new();
    }
    let mut allowance = *budget;
    let allowed_y = allowed_y.to_vec();
    let result = handle.with_document(move |document| {
        let pictures = document
            .pages()
            .get(index)
            .ok()
            .and_then(|page| render_pictures(&page, candidates, &mut allowance, &allowed_y));
        Ok((pictures.unwrap_or_default(), allowance))
    });
    match result {
        Ok((pictures, allowance)) => {
            *budget = allowance;
            pictures
        }
        Err(_) => Vec::new(),
    }
}

fn render_pictures(
    page: &PdfPage<'_>,
    candidates: CandidatePage,
    budget: &mut PictureBudget,
    allowed_y: &[[f64; 2]],
) -> Option<Vec<Picture>> {
    let geometry = PageGeometry::from_page(page).ok()?;
    let display =
        DisplayedPage::from_geometry(candidates.crop, candidates.rotation, geometry).ok()?;
    if !display.allows_positioning() {
        return None;
    }
    let raw_crop = display.raw_crop().map(f64::from);
    let points = display.displayed_size().map(f64::from);
    let crop = [0., 0., points[0], points[1]];
    let size = raster_size(crop)?;
    let objects = page.objects();
    if !page.annotations().is_empty() || objects.len() > MAX_OBJECTS {
        return None;
    }
    let mut bounds = Vec::with_capacity(objects.len());
    let mut images = Vec::new();
    let mut has_text = false;
    for index in 0..objects.len() {
        let object = objects.get(index).ok()?;
        let rectangle = object.bounds().ok()?;
        let raw = [
            rectangle.left().value,
            rectangle.bottom().value,
            rectangle.right().value,
            rectangle.top().value,
        ];
        let raw_bounds = raw.map(f64::from);
        if !valid_edges(raw_bounds) || object.has_transparency() {
            return None;
        }
        let displayed_bounds = display.bounds_from_raw(raw).map(f64::from);
        if !valid_edges(displayed_bounds) {
            return None;
        }
        match object.object_type() {
            PdfPageObjectType::Image => {
                let matrix = object.matrix().ok()?;
                let x_axis = display.raw_to_display_vector([matrix.a(), matrix.b()]);
                let y_axis = display.raw_to_display_vector([matrix.c(), matrix.d()]);
                let has_supported_placement = upright_axes(x_axis, y_axis)
                    && fits_visible(raw_bounds, raw_crop)
                    && fits_visible(displayed_bounds, crop);
                images.push((index, has_supported_placement));
            }
            PdfPageObjectType::Text => has_text = true,
            PdfPageObjectType::Path => {}
            _ => return None,
        }
        bounds.push(displayed_bounds);
    }
    if !has_text || images.len() != candidates.image_count {
        return None;
    }
    let selected: Vec<_> = images
        .into_iter()
        .filter_map(|(index, has_supported_placement)| {
            let edges = bounds[index];
            (has_supported_placement && fits_gap(edges, allowed_y) && isolated(index, &bounds))
                .then_some(edges)
        })
        .collect();
    let selected: Vec<_> = ordered_non_overlapping(selected)
        .into_iter()
        .filter_map(|edges| PixelRect::inward(edges, points, size))
        .collect();
    if selected.is_empty() {
        return None;
    }
    budget.pixels = budget.pixels.checked_sub(size[0] * size[1])?;
    // With form rendering off, PDFium's matrix path must scale page artwork
    // to the target dimensions as well as allocating a bitmap of that size.
    let config = PdfRenderConfig::new()
        .set_target_size(size[0] as i32, size[1] as i32)
        .set_format(PdfBitmapFormat::BGR)
        .set_reverse_byte_order(false)
        .set_clear_color(PdfColor::WHITE)
        .render_annotations(false)
        .render_form_data(false)
        .limit_render_image_cache_size(true);
    let bitmap = page.render_with_config(&config).ok()?;
    if bitmap.width() != size[0] as i32
        || bitmap.height() != size[1] as i32
        || bitmap.format().ok()? != PdfBitmapFormat::BGR
    {
        return None;
    }
    let bytes = bitmap.as_raw_bytes();
    let stride = (size[0] as usize * 3).next_multiple_of(4);
    if bytes.len() != stride * size[1] as usize {
        return None;
    }
    let mut pictures = Vec::new();
    for rectangle in selected {
        if budget.pictures == 0 || budget.bytes == 0 {
            break;
        }
        let Some(picture) = rectangle.encode(&bytes, stride, points, size) else {
            continue;
        };
        if picture.png.len() <= budget.bytes {
            budget.bytes -= picture.png.len();
            budget.pictures -= 1;
            pictures.push(picture);
        }
    }
    Some(pictures)
}

fn upright_axes([xx, xy]: [f32; 2], [yx, yy]: [f32; 2]) -> bool {
    xx.is_finite() && yy.is_finite() && xx > 0. && yy > 0. && xy == 0. && yx == 0.
}

fn ordered_non_overlapping(mut pictures: Vec<Bounds>) -> Vec<Bounds> {
    pictures.sort_by(|first, second| second[3].total_cmp(&first[3]));
    pictures
        .iter()
        .enumerate()
        .filter_map(|(index, picture)| {
            (!pictures.iter().enumerate().any(|(other, candidate)| {
                other != index && picture[1] < candidate[3] && candidate[1] < picture[3]
            }))
            .then_some(*picture)
        })
        .collect()
}

fn valid_edges([left, bottom, right, top]: Bounds) -> bool {
    [left, bottom, right, top]
        .into_iter()
        .all(|v| v.is_finite())
        && left <= right
        && bottom <= top
}

fn fits_visible([left, bottom, right, top]: Bounds, crop: Bounds) -> bool {
    let width = right - left;
    let height = top - bottom;
    let page_width = crop[2] - crop[0];
    let page_height = crop[3] - crop[1];
    left >= crop[0]
        && bottom >= crop[1]
        && right <= crop[2]
        && top <= crop[3]
        && width >= 8.
        && height >= 8.
        && width <= page_width * 0.85
        && height <= page_height * 0.85
        && width * height <= page_width * page_height * 0.4
}

fn fits_gap([_, bottom, _, top]: Bounds, allowed_y: &[[f64; 2]]) -> bool {
    allowed_y
        .iter()
        .any(|&[start, end]| bottom >= start && top <= end)
}

fn isolated(index: usize, all_bounds: &[Bounds]) -> bool {
    let [left, bottom, right, top] = all_bounds[index];
    all_bounds
        .iter()
        .enumerate()
        .all(|(other, &[x0, y0, x1, y1])| {
            other == index
                || x1 < left - ISOLATION_POINTS
                || y1 < bottom - ISOLATION_POINTS
                || x0 > right + ISOLATION_POINTS
                || y0 > top + ISOLATION_POINTS
        })
}

fn raster_size([left, bottom, right, top]: Bounds) -> Option<[u32; 2]> {
    // Keep PDFium's f32 point-to-pixel precision within the inward margin,
    // even for a visible page whose crop origin is offset from zero.
    if ![left, bottom, right, top]
        .into_iter()
        .all(|coordinate| coordinate.abs() <= MAX_CROP_COORDINATE)
    {
        return None;
    }
    let [width, height] = [right - left, top - bottom].map(|points| (points * 2.).round() as u32);
    if !(1..=MAX_BITMAP_EDGE).contains(&width)
        || !(1..=MAX_BITMAP_EDGE).contains(&height)
        || width * height > MAX_PAGE_PIXELS
    {
        return None;
    }
    Some([width, height])
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct PixelRect {
    left: u32,
    top: u32,
    right: u32,
    bottom: u32,
}

impl PixelRect {
    fn inward(
        [left, bottom, right, top]: Bounds,
        [width, height]: [f64; 2],
        size: [u32; 2],
    ) -> Option<Self> {
        let sx = f64::from(size[0]) / width;
        let sy = f64::from(size[1]) / height;
        // Keep at least one device pixel away from any antialiased footprint edge.
        let rectangle = Self {
            left: ((left * sx).ceil() as u32).checked_add(1)?,
            top: (((height - top) * sy).ceil() as u32).checked_add(1)?,
            right: ((right * sx).floor() as u32).checked_sub(1)?,
            bottom: (((height - bottom) * sy).floor() as u32).checked_sub(1)?,
        };
        (rectangle.left < rectangle.right
            && rectangle.top < rectangle.bottom
            && rectangle.right <= size[0]
            && rectangle.bottom <= size[1])
            .then_some(rectangle)
    }

    fn encode(
        self,
        bitmap: &[u8],
        stride: usize,
        [page_width, page_height]: [f64; 2],
        size: [u32; 2],
    ) -> Option<Picture> {
        let width = self.right - self.left;
        let height = self.bottom - self.top;
        let mut rgb = Vec::with_capacity((width * height) as usize * 3);
        for y in self.top as usize..self.bottom as usize {
            let row = y * stride;
            for bgr in bitmap[row + self.left as usize * 3..row + self.right as usize * 3]
                .as_chunks::<3>()
                .0
            {
                rgb.extend_from_slice(&[bgr[2], bgr[1], bgr[0]]);
            }
        }
        if rgb.iter().all(|&channel| channel >= 250) {
            return None;
        }
        let mut png = Vec::new();
        PngEncoder::new(&mut png)
            .write_image(&rgb, width, height, ExtendedColorType::Rgb8)
            .ok()?;
        if png.len() > MAX_PICTURE_BYTES {
            return None;
        }
        let dx = page_width / f64::from(size[0]);
        let dy = page_height / f64::from(size[1]);
        Some(Picture {
            bounds: [
                f64::from(self.left) * dx,
                page_height - f64::from(self.bottom) * dy,
                f64::from(self.right) * dx,
                page_height - f64::from(self.top) * dy,
            ],
            width,
            height,
            png,
        })
    }
}

#[cfg(test)]
mod tests {
    use lopdf::dictionary;

    use super::*;

    #[test]
    fn rounds_inward_in_display_space_and_emits_only_opaque_composited_pixels() {
        let points = [190., 80.];
        let size = [380, 160];
        let rectangle = PixelRect::inward([2.1, 1.1, 10.1, 10.1], points, size).unwrap();
        assert_eq!(
            rectangle,
            PixelRect {
                left: 6,
                top: 141,
                right: 19,
                bottom: 156
            }
        );
        let stride = (size[0] as usize * 3).next_multiple_of(4);
        let mut bitmap = vec![255; stride * size[1] as usize];
        for y in rectangle.top as usize..rectangle.bottom as usize {
            for x in rectangle.left as usize..rectangle.right as usize {
                bitmap[y * stride + x * 3..][..3].copy_from_slice(&[200, 30, 11]);
            }
        }
        let outside = rectangle.top as usize * stride + (rectangle.left as usize - 1) * 3;
        bitmap[outside..outside + 3].copy_from_slice(&[1, 2, 3]);
        let picture = rectangle.encode(&bitmap, stride, points, size).unwrap();
        assert_eq!(picture.bounds, [3., 2., 9.5, 9.5]);
        assert_eq!((picture.width, picture.height), (13, 15));
        let png = image::load_from_memory(&picture.png).unwrap();
        assert_eq!(png.color(), image::ColorType::Rgb8);
        assert!(png
            .into_rgb8()
            .pixels()
            .all(|pixel| pixel.0 == [11, 30, 200]));
    }

    #[test]
    fn excludes_partial_full_page_and_touching_pictures() {
        let crop = [10., 20., 210., 220.];
        let picture = [20., 30., 80., 100.];
        assert!(fits_visible(picture, crop));
        assert!(!fits_visible([9.99, 30., 80., 100.], crop));
        assert!(!fits_visible([20., 30., 211., 100.], crop));
        assert!(!fits_visible([11., 21., 209., 219.], crop));
        assert!(!fits_visible([20., 30., 160., 180.], crop));
        assert!(fits_gap(picture, &[[20., 100.]]));
        assert!(!fits_gap(picture, &[[40., 100.]]));
        assert!(!isolated(0, &[picture, [82., 60., 86., 85.]]));
        assert!(!isolated(0, &[picture, [0., 0., 200., 200.]]));
        assert!(isolated(0, &[picture, [82.1, 60., 86., 85.]]));
        assert!(raster_size([0., 0., 2400., 10.]).is_none());
        assert!(raster_size([0., 0., 2000., 1500.]).is_none());
        assert!(raster_size([30_000., 0., 30_200., 200.]).is_none());
    }

    #[test]
    fn accepts_only_positive_orthogonal_image_axes_in_display_space() {
        assert!(upright_axes([132., 0.], [0., 72.]));
        assert!(!upright_axes([-132., 0.], [0., 72.]));
        assert!(!upright_axes([132., 0.], [0., -72.]));
        assert!(!upright_axes([0., 132.], [-72., 0.]));
        assert!(!upright_axes([132., 0.01], [0., 72.]));
        assert!(!upright_axes([f32::INFINITY, 0.], [0., 72.]));
    }

    #[test]
    fn enforces_strict_containment_at_a_fractional_crop_edge() {
        let source = [23.67, 29.13, 237.11, 402.24];
        let intersection = [source[0] + 0.001, source[1], source[2], source[3]];
        let clipped = [source[0], 30., 80., 100.];
        assert_eq!(raster_size(source), Some([427, 746]));
        assert!(fits_visible(clipped, source));
        assert!(!fits_visible(clipped, intersection));
    }

    #[test]
    fn skips_both_pictures_in_an_ambiguous_vertical_band_before_budgeting() {
        let first = [10., 50., 30., 60.];
        let ambiguous = [70., 45., 90., 50.1];
        let middle = [10., 30., 30., 40.];
        let last = [10., 10., 30., 20.];
        assert_eq!(
            ordered_non_overlapping(vec![last, ambiguous, middle, first]),
            vec![middle, last]
        );
    }

    fn synthetic_page(program: &[u8]) -> (Document, ObjectId, ObjectId) {
        let mut document = Document::new();
        let pages = document.new_object_id();
        let catalog = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        document.trailer.set("Root", catalog);
        let font = document.add_object(
            dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" },
        );
        let image = document.add_object(Stream::new(dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "ColorSpace" => "DeviceRGB", "Width" => 1, "Height" => 1, "BitsPerComponent" => 8,
        }, vec![255, 0, 0]));
        let contents = document.add_object(Stream::new(Dictionary::new(), program.to_vec()));
        let page = document.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages, "Contents" => contents,
            "Resources" => dictionary! { "XObject" => dictionary! { "Logo" => image }, "Font" => dictionary! { "F0" => font } },
        });
        document.objects.insert(
            pages,
            dictionary! {
                "Type" => "Pages", "Kids" => vec![Object::Reference(page)], "Count" => 1,
                "MediaBox" => vec![0.into(), 0.into(), 200.into(), 300.into()],
            }
            .into(),
        );
        (document, page, image)
    }

    const SIMPLE: &[u8] =
        b"BT /F0 12 Tf 12 280 Td (Visible title) Tj ET\nq 45 0 0 40 30 180 cm /Logo Do Q\n";
    const CROP: [f32; 4] = [0., 0., 200., 300.];

    #[test]
    fn prepares_cropped_pages_at_every_inherited_quarter_turn() {
        let crop = [13., 19., 183., 289.];
        for rotation in [0, 90, 180, 270] {
            let (mut document, page, _) = synthetic_page(SIMPLE);
            let parent = document
                .get_dictionary(page)
                .unwrap()
                .get(b"Parent")
                .unwrap()
                .as_reference()
                .unwrap();
            let parent = document.get_dictionary_mut(parent).unwrap();
            parent.set("Rotate", i64::from(rotation));
            parent.set("CropBox", crop.map(Object::Real).to_vec());
            let candidate = CandidatePage::prepare(
                &document,
                page,
                crop,
                rotation,
                &mut PreparationBudget::default(),
            )
            .unwrap();
            assert_eq!(candidate.crop, crop);
            assert_eq!(candidate.rotation, rotation);
            assert_eq!(candidate.image_count, 1);
        }
    }

    #[test]
    fn rejects_clipping_marked_layers_graphics_state_and_nonempty_annotations() {
        let (mut doc, page, _) = synthetic_page(SIMPLE);
        assert!(
            CandidatePage::prepare(&doc, page, CROP, 0, &mut PreparationBudget::default())
                .is_some()
        );
        for expression in [
            b"0 0 10 10 re W n".as_slice(),
            b"/OC /Background BDC EMC",
            b"/Transparency gs",
            b"/Unknown Do",
            b"0 0 m 100 100 l S",
        ] {
            let (doc, page, _) = synthetic_page(&[expression, b"\n", SIMPLE].concat());
            assert!(
                CandidatePage::prepare(&doc, page, CROP, 0, &mut PreparationBudget::default())
                    .is_none()
            );
        }
        let annotation = doc.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Square" });
        doc.get_dictionary_mut(page)
            .unwrap()
            .set("Annots", vec![Object::Reference(annotation)]);
        assert!(
            CandidatePage::prepare(&doc, page, CROP, 0, &mut PreparationBudget::default())
                .is_none()
        );
        doc.get_dictionary_mut(page).unwrap().remove(b"Annots");
        doc.catalog_mut()
            .unwrap()
            .set("OCProperties", Dictionary::new());
        assert!(
            CandidatePage::prepare(&doc, page, CROP, 0, &mut PreparationBudget::default())
                .is_none()
        );
    }

    #[test]
    fn validates_jpeg_dimensions_and_refuses_decompression_predictors() {
        let mut bytes = Vec::new();
        image::codecs::jpeg::JpegEncoder::new(&mut bytes)
            .encode(&[10; 6], 2, 1, image::ExtendedColorType::Rgb8)
            .unwrap();
        let mut image = Stream::new(
            dictionary! {
                "Subtype" => "Image", "ColorSpace" => "DeviceRGB", "Width" => 2,
                "Height" => 1, "BitsPerComponent" => 8, "Filter" => "DCTDecode",
            },
            bytes,
        );
        assert_eq!(
            opaque_image_samples(&image, &mut PreparationBudget::default()),
            Some(2)
        );
        image.dict.set("Width", 1);
        assert_eq!(
            opaque_image_samples(&image, &mut PreparationBudget::default()),
            None
        );
        image.dict.set("Filter", "FlateDecode");
        image.dict.set(
            "DecodeParms",
            dictionary! { "Predictor" => 12, "Columns" => i32::MAX },
        );
        assert_eq!(
            opaque_image_samples(&image, &mut PreparationBudget::default()),
            None
        );
        let (mut doc, page, _) = synthetic_page(SIMPLE);
        let id = doc.get_page_contents(page)[0];
        let Object::Stream(stream) = doc.get_object_mut(id).unwrap() else {
            panic!("expected content stream")
        };
        stream.dict.set("Filter", "FlateDecode");
        stream.dict.set(
            "DecodeParms",
            dictionary! { "Predictor" => 12, "Columns" => i32::MAX },
        );
        assert!(
            CandidatePage::prepare(&doc, page, CROP, 0, &mut PreparationBudget::default())
                .is_none()
        );
    }

    #[test]
    fn validates_flate_expansion_against_declared_bytes_and_global_budget() {
        let mut image = Stream::new(
            dictionary! {
                "Subtype" => "Image", "ColorSpace" => "DeviceRGB", "Width" => 30,
                "Height" => 10, "BitsPerComponent" => 8,
            },
            vec![17; 900],
        );
        image.compress().unwrap();
        assert_eq!(
            single_filter(&image.dict),
            Some(Some(b"FlateDecode".as_slice()))
        );
        let mut budget = PreparationBudget {
            content_bytes: 0,
            image_bytes: 900 + image.content.len(),
        };
        assert_eq!(opaque_image_samples(&image, &mut budget), Some(300));
        assert_eq!(budget.image_bytes, 0);
        assert_eq!(opaque_image_samples(&image, &mut budget), None);
        for width in [29, 31] {
            image.dict.set("Width", width);
            assert_eq!(
                opaque_image_samples(&image, &mut PreparationBudget::default()),
                None
            );
        }
    }

    #[test]
    fn rejects_image_masks_optional_content_forms_and_excessive_declared_pixels() {
        for (key, value) in [
            ("SMask", Object::Reference((20, 0))),
            ("Mask", Object::Array(vec![1.into(), 200.into()])),
            ("OC", Object::Reference((20, 0))),
            ("ImageMask", Object::Boolean(true)),
            ("Subtype", Object::Name(b"Form".to_vec())),
            ("Width", Object::Integer(20_000)),
        ] {
            let (mut doc, page, id) = synthetic_page(SIMPLE);
            let Object::Stream(stream) = doc.get_object_mut(id).unwrap() else {
                panic!("expected image stream")
            };
            stream.dict.set(key, value);
            assert!(
                CandidatePage::prepare(&doc, page, CROP, 0, &mut PreparationBudget::default())
                    .is_none()
            );
        }
    }
}
