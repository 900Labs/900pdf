use pdfium_render::prelude::{PdfDocument, PdfMatrix, PdfPage, PdfRect, PdfRenderConfig};

use crate::utils::error::{AppError, AppResult};

/// PDFium's visible, intrinsically rotated page in bottom-left display points.
#[derive(Debug, Clone, Copy)]
pub(crate) struct PageGeometry {
    pub width: f32,
    pub height: f32,
    pub rotation: u16,
    /// Maps a unit PDF image in display coordinates into PDF page space.
    pub image_matrix: PdfMatrix,
    page_to_unit: PdfMatrix,
}

impl PageGeometry {
    pub(crate) fn for_page_index(document: &PdfDocument<'_>, page_index: u32) -> AppResult<Self> {
        let page_index = u16::try_from(page_index)
            .map_err(|_| AppError::InvalidInput("Page index is out of range".into()))?;
        Self::from_page(&document.pages().get(page_index)?)
    }

    pub(crate) fn from_page(page: &PdfPage<'_>) -> AppResult<Self> {
        let width = page.width().value;
        let height = page.height().value;
        // Use PDFium's display transform so inherited boxes and rotated crops
        // match the renderer. The square grid gives us three unit basis points.
        const GRID: i32 = 1024;
        let config = PdfRenderConfig::new().set_fixed_size(GRID, GRID);
        let (left, bottom) = page.pixels_to_points(0, GRID, &config)?;
        let (right_x, right_y) = page.pixels_to_points(GRID, GRID, &config)?;
        let (top_x, top_y) = page.pixels_to_points(0, 0, &config)?;
        let image_matrix = PdfMatrix::new(
            (right_x - left).value,
            (right_y - bottom).value,
            (top_x - left).value,
            (top_y - bottom).value,
            left.value,
            bottom.value,
        );
        let determinant = image_matrix.determinant();
        if !width.is_finite()
            || !height.is_finite()
            || width <= 0.0
            || height <= 0.0
            || !determinant.is_finite()
            || determinant <= 0.0
            || !left.value.is_finite()
            || !bottom.value.is_finite()
        {
            return Err(AppError::PdfEngine(
                "Could not determine visible page geometry".into(),
            ));
        }
        Ok(Self {
            width,
            height,
            rotation: page.rotation()?.as_degrees() as u16,
            image_matrix,
            page_to_unit: image_matrix.invert(),
        })
    }

    /// Projects a PDF-space rectangle into the viewer and clips it to the crop.
    pub(crate) fn display_rect(&self, rect: PdfRect) -> Option<PdfRect> {
        if ![rect.left(), rect.right(), rect.bottom(), rect.top()]
            .into_iter()
            .all(|point| point.value.is_finite())
        {
            return None;
        }
        let unit = rect.transform(self.page_to_unit);
        let left = unit.left().value.clamp(0.0, 1.0) * self.width;
        let right = unit.right().value.clamp(0.0, 1.0) * self.width;
        let bottom = unit.bottom().value.clamp(0.0, 1.0) * self.height;
        let top = unit.top().value.clamp(0.0, 1.0) * self.height;
        (right > left && top > bottom).then(|| PdfRect::new_from_values(bottom, left, top, right))
    }

    /// Compare widget edges in PDF space. Inverting the transform first can round
    /// a field exactly on the page edge past 1.0, blocking a safe print.
    pub(crate) fn display_rect_with_clipping(&self, rect: PdfRect) -> Option<(PdfRect, bool)> {
        let visible = self.display_rect(rect)?;
        let page = PdfRect::new_from_values(0., 0., 1., 1.).transform(self.image_matrix);
        let clipped = rect.left() < page.left()
            || rect.bottom() < page.bottom()
            || rect.right() > page.right()
            || rect.top() > page.top();
        Some((visible, clipped))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn field_at_exact_crop_edge_is_printable_but_a_partial_field_is_not() {
        let image_matrix = PdfMatrix::new(612., 0., 0., 792., 37., 0.);
        let geometry = PageGeometry {
            width: 612.,
            height: 792.,
            rotation: 0,
            image_matrix,
            page_to_unit: image_matrix.invert(),
        };
        for (right, expected) in [(649., false), (649.01, true)] {
            let rect = PdfRect::new_from_values(10., 620., 60., right);
            let (_, clipped) = geometry.display_rect_with_clipping(rect).unwrap();
            assert_eq!(clipped, expected);
        }
    }
}
