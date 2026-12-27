//! Bounded grayscale rasterization for searchable OCR.
use std::path::Path;

use image::GrayImage;
use pdfium_render::prelude::{PdfBitmapFormat, PdfRenderConfig};

use crate::pdf_engine::{geometry::PageGeometry, DocumentHandle};
use crate::utils::error::{AppError, AppResult};

mod mask;

pub(super) struct OcrRaster {
    pub(super) geometry: PageGeometry,
    pub(super) pixels: (u32, u32),
}

pub(super) fn render_searchable_page(
    handle: &DocumentHandle,
    index: u32,
    dpi: f32,
    png: &Path,
    mask_existing_text: bool,
) -> AppResult<OcrRaster> {
    let (geometry, image) = handle.with_document(move |document| {
        let page = document.pages().get(index as u16)?;
        let geometry = PageGeometry::from_page(&page)?;
        let (width, height) = render_size(geometry.width, geometry.height, dpi)?;
        let config = PdfRenderConfig::new()
            .set_target_size(width, height)
            .set_format(PdfBitmapFormat::Gray)
            .set_reverse_byte_order(false)
            .render_annotations(false)
            .render_form_data(false)
            .use_grayscale_rendering(true)
            .limit_render_image_cache_size(true);
        let bitmap = page.render_with_config(&config)?;
        let mut image = compact_gray_rows(
            bitmap.as_raw_bytes(),
            bitmap.width() as u32,
            bitmap.height() as u32,
        )?;
        if mask_existing_text {
            mask::apply(&page, &geometry, &mut image)?;
        }
        Ok((geometry, image))
    })?;
    let pixels = image.dimensions();
    image.save(png).map_err(|error| {
        AppError::FileSystem(format!("Failed to prepare page for OCR: {error}"))
    })?;
    Ok(OcrRaster { geometry, pixels })
}

fn render_size(width: f32, height: f32, dpi: f32) -> AppResult<(i32, i32)> {
    let [w, h] = [width, height].map(|points| (points * dpi / 72.).round() as i32);
    if w <= 0 || h <= 0 || w > 16_384 || h > 16_384 || i64::from(w) * i64::from(h) > 16_000_000 {
        return Err(AppError::InvalidInput(
            "Page dimensions exceed the OCR rendering limit.".into(),
        ));
    }
    Ok((w, h))
}

fn compact_gray_rows(mut pixels: Vec<u8>, width: u32, height: u32) -> AppResult<GrayImage> {
    let invalid_bitmap =
        || AppError::PdfEngine("PDF renderer returned an invalid OCR bitmap.".into());
    let row_width = width as usize;
    // PDFium pads its rows to a four-byte boundary, while a grayscale PNG
    // encoder expects tightly packed rows. Reuse the bitmap copy in place.
    let stride = row_width.next_multiple_of(4);
    if stride.checked_mul(height as usize) != Some(pixels.len()) {
        return Err(invalid_bitmap());
    }
    if stride != row_width {
        for row in 1..height as usize {
            let start = row * stride;
            pixels.copy_within(start..start + row_width, row * row_width);
        }
        pixels.truncate(row_width * height as usize);
    }
    GrayImage::from_raw(width, height, pixels).ok_or_else(invalid_bitmap)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounds_both_pixel_count_and_long_edges_before_rendering() {
        assert_eq!(render_size(612., 792., 200.).unwrap(), (1700, 2200));
        assert!(render_size(1800., 1800., 200.).is_err());
        assert!(render_size(6000., 50., 200.).is_err());
        assert!(render_size(50., f32::NAN, 200.).is_err());
    }

    #[test]
    fn grayscale_rows_drop_padding_without_shifting_pixels() {
        let padded = vec![0, 15, 42, 0, 70, 127, 150, 0, 199, 224, 255, 0];
        let image = compact_gray_rows(padded, 3, 3).unwrap();
        assert_eq!(image.dimensions(), (3, 3));
        assert_eq!(image.into_raw(), [0, 15, 42, 70, 127, 150, 199, 224, 255]);

        let aligned = vec![10, 30, 50, 70, 90, 110, 130, 150];
        let image = compact_gray_rows(aligned.clone(), 4, 2).unwrap();
        assert_eq!(image.into_raw(), aligned);
        assert!(compact_gray_rows(vec![0; 9], 3, 3).is_err());
    }
}
