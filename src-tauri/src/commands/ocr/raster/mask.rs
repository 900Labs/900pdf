//! Hide existing selectable glyphs in the recognition input only.
use std::ops::Range;

use image::GrayImage;
use pdfium_render::prelude::{PdfPage, PdfPageTextChar, PdfPageTextRenderMode, PdfRect};

use crate::pdf_engine::geometry::PageGeometry;
use crate::utils::error::{AppError, AppResult};

const MAX_PAGE_CHARACTERS: i32 = 32_768;
const MAX_MASKED_PIXEL_WRITES: usize = 64_000_000;
const PADDING_PIXELS: usize = 2;

pub(super) fn apply(
    page: &PdfPage<'_>,
    geometry: &PageGeometry,
    raster: &mut GrayImage,
) -> AppResult<()> {
    let text = page.text()?;
    let count = text.len();
    if count < 0 {
        return Err(unreliable_bounds());
    }
    if count > MAX_PAGE_CHARACTERS {
        return Err(mask_limit());
    }
    if count == 0 {
        return Ok(());
    }

    let visible = PdfRect::new_from_values(0., 0., 1., 1.).transform(geometry.image_matrix);
    if !has_area(visible) {
        return Err(unreliable_bounds());
    }
    let dimensions = raster.dimensions();
    let width = dimensions.0 as usize;
    let pixels: &mut [u8] = raster.as_mut();
    let mut budget = MAX_MASKED_PIXEL_WRITES;
    let chars = text.chars();
    if chars.len() != count as usize {
        return Err(unreliable_bounds());
    }
    // The text page includes placed Form XObjects and reports their character
    // boxes in page space, so the same projection works for nested text.
    for index in 0..chars.len() {
        let glyph = chars.get(index)?;
        if glyph.is_generated()? {
            continue;
        }
        let mode = glyph.render_mode()?;
        if !masks_character(mode, glyph.unicode_char()) {
            continue;
        }
        let bounds = glyph_bounds(&glyph, mode)?;
        if !bounds.does_overlap(&visible) {
            continue;
        }
        let display = geometry
            .display_rect(bounds)
            .ok_or_else(unreliable_bounds)?;
        let mask =
            RasterRect::from_display(display, (geometry.width, geometry.height), dimensions)?;
        // Bound repeated work as well as the raster size: a PDF may place many
        // glyphs with overlapping boxes or use very large decorative glyphs.
        budget = budget.checked_sub(mask.area()).ok_or_else(mask_limit)?;
        mask.apply(pixels, width);
    }
    Ok(())
}

fn masks_character(mode: PdfPageTextRenderMode, character: Option<char>) -> bool {
    use PdfPageTextRenderMode::*;

    // An OCR layer can include a space in an invisible word's scaled
    // advance. Its box can cover the last of the photographed word's ink.
    matches!(mode, Invisible | InvisibleClipping) || !character.is_some_and(char::is_whitespace)
}

fn glyph_bounds(glyph: &PdfPageTextChar<'_>, mode: PdfPageTextRenderMode) -> AppResult<PdfRect> {
    use PdfPageTextRenderMode::*;

    let bounds = match mode {
        FilledUnstroked | FilledUnstrokedClipping => glyph.tight_bounds(),
        // Hidden OCR may have a font with empty outlines. Its typographic
        // box describes the photographed text that must be hidden from OCR.
        Invisible | InvisibleClipping => glyph.loose_bounds(),
        // The text API does not include painted stroke extents in glyph
        // boxes. A fixed pixel margin cannot bound a stroke of unknown size.
        _ => return Err(unreliable_bounds()),
    }
    .map_err(|_| unreliable_bounds())?;
    if !has_area(bounds) {
        return Err(unreliable_bounds());
    }
    Ok(bounds)
}

fn has_area(bounds: PdfRect) -> bool {
    let [left, bottom, right, top] =
        [bounds.left(), bounds.bottom(), bounds.right(), bounds.top()].map(|point| point.value);
    [left, bottom, right, top].into_iter().all(f32::is_finite) && left < right && bottom < top
}

#[derive(Debug, PartialEq, Eq)]
struct RasterRect {
    x: Range<usize>,
    y: Range<usize>,
}

impl RasterRect {
    fn from_display(bounds: PdfRect, points: (f32, f32), pixels: (u32, u32)) -> AppResult<Self> {
        if !has_area(bounds) || pixels.0 == 0 || pixels.1 == 0 {
            return Err(unreliable_bounds());
        }
        let (width, height) = (f64::from(points.0), f64::from(points.1));
        let to_x = |x: f32| f64::from(x) / width * f64::from(pixels.0);
        let to_y = |y: f32| (height - f64::from(y)) / height * f64::from(pixels.1);
        let x = outward_pixels(
            to_x(bounds.left().value),
            to_x(bounds.right().value),
            pixels.0,
        )?;
        let y = outward_pixels(
            to_y(bounds.top().value),
            to_y(bounds.bottom().value),
            pixels.1,
        )?;
        Ok(Self { x, y })
    }

    fn area(&self) -> usize {
        self.x.len() * self.y.len()
    }

    fn apply(&self, pixels: &mut [u8], width: usize) {
        for row in self.y.clone() {
            let start = row * width;
            pixels[start + self.x.start..start + self.x.end].fill(u8::MAX);
        }
    }
}

fn outward_pixels(start: f64, end: f64, limit: u32) -> AppResult<Range<usize>> {
    let limit_float = f64::from(limit);
    if !start.is_finite() || !end.is_finite() || start >= end || end <= 0. || start >= limit_float {
        return Err(unreliable_bounds());
    }
    let start = (start.floor() as usize).saturating_sub(PADDING_PIXELS);
    let end = (end.ceil().min(limit_float) as usize + PADDING_PIXELS).min(limit as usize);
    Ok(start..end)
}

fn unreliable_bounds() -> AppError {
    AppError::PdfEngine("Could not safely mask existing text on a selected OCR page.".into())
}

fn mask_limit() -> AppError {
    AppError::InvalidInput("A selected OCR page exceeds the existing-text mask limit.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_explicit_invisible_spaces_and_leaves_painted_spaces_alone() {
        use PdfPageTextRenderMode::*;

        assert!(masks_character(Invisible, Some(' ')));
        assert!(masks_character(InvisibleClipping, Some('\u{a0}')));
        assert!(!masks_character(FilledUnstroked, Some(' ')));
        assert!(!masks_character(FilledUnstrokedClipping, Some('\u{a0}')));
        assert!(masks_character(FilledUnstroked, Some('G')));
    }

    #[test]
    fn rounds_outward_flips_display_y_and_pads_the_mask() {
        let glyph = PdfRect::new_from_values(27.5, 10.1, 49.9, 21.3);
        let mask = RasterRect::from_display(glyph, (100., 80.), (200, 80)).unwrap();
        assert_eq!(
            mask,
            RasterRect {
                x: 18..45,
                y: 28..55
            }
        );
        let mut pixels = vec![0; 200 * 80];
        mask.apply(&mut pixels, 200);
        assert_eq!(
            pixels.iter().filter(|&&pixel| pixel == 255).count(),
            27 * 27
        );
        assert_eq!(pixels[28 * 200 + 18], 255);
        assert_eq!(pixels[27 * 200 + 18], 0);
        assert_eq!(pixels[54 * 200 + 45], 0);
    }

    #[test]
    fn clips_margin_at_raster_edges_and_refuses_ambiguous_boxes() {
        let glyph = PdfRect::new_from_values(0., 9., 10., 10.);
        let mask = RasterRect::from_display(glyph, (10., 10.), (20, 20)).unwrap();
        assert_eq!(
            mask,
            RasterRect {
                x: 16..20,
                y: 0..20
            }
        );
        for bounds in [
            PdfRect::new_from_values(0., 0., 1., f32::NAN),
            PdfRect::new_from_values(0., 0., 0., 1.),
            PdfRect::new_from_values(0., 11., 1., 12.),
        ] {
            assert!(RasterRect::from_display(bounds, (10., 10.), (20, 20)).is_err());
        }
    }
}
