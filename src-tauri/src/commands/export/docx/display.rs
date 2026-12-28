//! Coordinate agreement between the saved crop and PDFium's displayed page.
use pdfium_render::prelude::{PdfMatrix, PdfRect};

use super::invalid_geometry;
use crate::pdf_engine::geometry::PageGeometry;
use crate::utils::error::AppResult;

const GEOMETRY_TOLERANCE: f32 = 1. / 64.;

/// Coordinates returned by this transform are points from the displayed
/// bottom-left corner, with X increasing rightward and Y increasing upward.
pub(super) struct DisplayedPage {
    visible_raw: [f32; 4],
    renderer_raw: [f32; 4],
    size: [f32; 2],
    rotation: u16,
    positioned: bool,
}

impl DisplayedPage {
    pub(super) fn from_renderer(geometry: PageGeometry) -> AppResult<Self> {
        let size = [geometry.width, geometry.height];
        let (raw, positioned) = renderer_viewport(geometry.rotation, size, geometry.image_matrix)?;
        Ok(Self {
            visible_raw: raw,
            renderer_raw: raw,
            size,
            rotation: geometry.rotation,
            positioned,
        })
    }

    pub(super) fn from_geometry(
        crop: [f32; 4],
        rotation: u16,
        geometry: PageGeometry,
    ) -> AppResult<Self> {
        Self::from_viewport(
            crop,
            rotation,
            geometry.rotation,
            [geometry.width, geometry.height],
            geometry.image_matrix,
        )
    }

    fn from_viewport(
        crop: [f32; 4],
        rotation: u16,
        renderer_rotation: u16,
        size: [f32; 2],
        matrix: PdfMatrix,
    ) -> AppResult<Self> {
        if rotation != renderer_rotation || !valid_rect(crop) {
            return Err(invalid_geometry());
        }
        let (renderer_raw, matches_size) = renderer_viewport(rotation, size, matrix)?;
        let visible_raw = [
            crop[0].max(renderer_raw[0]),
            crop[1].max(renderer_raw[1]),
            crop[2].min(renderer_raw[2]),
            crop[3].min(renderer_raw[3]),
        ];
        if !valid_rect(visible_raw) {
            return Err(invalid_geometry());
        }
        let positioned = matches_size
            && crop
                .into_iter()
                .zip(renderer_raw)
                .all(|(source, renderer)| (source - renderer).abs() <= GEOMETRY_TOLERANCE);
        Ok(Self {
            visible_raw,
            renderer_raw,
            size,
            rotation,
            positioned,
        })
    }

    /// Wholly contain source glyphs/objects here before projecting them.
    pub(super) fn raw_crop(&self) -> [f32; 4] {
        self.visible_raw
    }

    pub(super) fn allows_positioning(&self) -> bool {
        self.positioned
    }

    pub(super) fn allows_full_page_ocr(&self, source: [f32; 4], effective: [f32; 4]) -> bool {
        // Device-to-page sampling inverts a float matrix and can drift even
        // on integer crop edges. Check containment against PDFium's actual
        // effective raw box. Tolerance applies only to the sampled transform.
        self.positioned
            && valid_rect(effective)
            && effective[0] >= source[0]
            && effective[1] >= source[1]
            && effective[2] <= source[2]
            && effective[3] <= source[3]
            && self
                .renderer_raw
                .into_iter()
                .zip(effective)
                .all(|(sampled, exact)| (sampled - exact).abs() <= GEOMETRY_TOLERANCE)
    }

    pub(super) fn displayed_size(&self) -> [f32; 2] {
        self.size
    }

    pub(super) fn point_from_raw(&self, x: f32, y: f32) -> [f32; 2] {
        let [left, bottom, right, top] = self.renderer_raw;
        match self.rotation {
            0 => [x - left, y - bottom],
            90 => [y - bottom, right - x],
            180 => [right - x, top - y],
            270 => [top - y, x - left],
            _ => unreachable!("checked PDF page rotation"),
        }
    }

    pub(super) fn bounds_from_raw(&self, [left, bottom, right, top]: [f32; 4]) -> [f32; 4] {
        let [x0, y0] = self.point_from_raw(left, bottom);
        let [x1, y1] = self.point_from_raw(right, top);
        [x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)]
    }

    pub(super) fn raw_to_display_vector(&self, [x, y]: [f32; 2]) -> [f32; 2] {
        match self.rotation {
            0 => [x, y],
            90 => [y, -x],
            180 => [-x, -y],
            270 => [-y, x],
            _ => unreachable!("checked PDF page rotation"),
        }
    }

    /// PDFium reports text angles clockwise. Layout uses counterclockwise
    /// angles measured in the displayed, bottom-left coordinate system.
    pub(super) fn angle_from_raw(&self, radians: f32) -> f32 {
        let (sin, cos) = radians.sin_cos();
        let [x, y] = self.raw_to_display_vector([cos, -sin]);
        y.atan2(x)
    }
}

/// A raw-axis crop for filtering PDFium glyphs in the displayed viewport.
pub(in crate::commands::export) fn renderer_crop(geometry: PageGeometry) -> AppResult<[f32; 4]> {
    renderer_viewport(
        geometry.rotation,
        [geometry.width, geometry.height],
        geometry.image_matrix,
    )
    .map(|(crop, _)| crop)
}

fn renderer_viewport(
    rotation: u16,
    size: [f32; 2],
    matrix: PdfMatrix,
) -> AppResult<([f32; 4], bool)> {
    let [width, height] = size;
    let axes = [matrix.a(), matrix.b(), matrix.c(), matrix.d()];
    let expected = match rotation {
        0 => [width, 0., 0., height],
        90 => [0., width, -height, 0.],
        180 => [-width, 0., 0., -height],
        270 => [0., -width, height, 0.],
        _ => return Err(invalid_geometry()),
    };
    if !size
        .into_iter()
        .all(|length| length.is_finite() && length > 0.)
        || !axes
            .into_iter()
            .chain([matrix.e(), matrix.f()])
            .all(f32::is_finite)
    {
        return Err(invalid_geometry());
    }
    // A skewed viewport cannot be safely represented by its bounding box:
    // doing so would admit text outside the visible page at the corners.
    if !axes.into_iter().zip(expected).all(|(actual, expected)| {
        if expected == 0. {
            actual == 0.
        } else {
            actual != 0. && actual.is_sign_positive() == expected.is_sign_positive()
        }
    }) {
        return Err(invalid_geometry());
    }
    let rect = PdfRect::new_from_values(0., 0., 1., 1.).transform(matrix);
    let bounds = [
        rect.left().value,
        rect.bottom().value,
        rect.right().value,
        rect.top().value,
    ];
    if !valid_rect(bounds) {
        return Err(invalid_geometry());
    }
    let matches_size = axes
        .into_iter()
        .zip(expected)
        .all(|(actual, expected)| (actual - expected).abs() <= GEOMETRY_TOLERANCE);
    Ok((bounds, matches_size))
}

fn valid_rect([left, bottom, right, top]: [f32; 4]) -> bool {
    [left, bottom, right, top].into_iter().all(f32::is_finite) && left < right && bottom < top
}

#[cfg(test)]
mod tests {
    use std::f32::consts::{FRAC_PI_2, PI};

    use super::*;

    const CROP: [f32; 4] = [40., 55., 350., 265.];

    #[test]
    fn projects_offset_crop_and_upright_baseline_at_all_four_turns() {
        let cases = [
            (
                0,
                [310., 210.],
                PdfMatrix::new(310., 0., 0., 210., 40., 55.),
                [30., 25., 78., 55.],
                0.,
            ),
            (
                90,
                [210., 310.],
                PdfMatrix::new(0., 210., -310., 0., 350., 55.),
                [25., 232., 55., 280.],
                3. * FRAC_PI_2,
            ),
            (
                180,
                [310., 210.],
                PdfMatrix::new(-310., 0., 0., -210., 350., 265.),
                [232., 155., 280., 185.],
                PI,
            ),
            (
                270,
                [210., 310.],
                PdfMatrix::new(0., -210., 310., 0., 40., 265.),
                [155., 30., 185., 78.],
                FRAC_PI_2,
            ),
        ];
        for (rotation, size, matrix, bounds, angle) in cases {
            let displayed =
                DisplayedPage::from_viewport(CROP, rotation, rotation, size, matrix).unwrap();
            assert!(displayed.allows_positioning());
            assert!(displayed.allows_full_page_ocr(CROP, CROP));
            assert_eq!(displayed.raw_crop(), CROP);
            assert_eq!(displayed.displayed_size(), size);
            assert_eq!(displayed.bounds_from_raw([70., 80., 118., 110.]), bounds);
            assert!(displayed.angle_from_raw(angle).abs() < 0.00001);
            assert!((displayed.angle_from_raw(angle - FRAC_PI_2) - FRAC_PI_2).abs() < 0.00001);
        }
    }

    #[test]
    fn full_page_ocr_uses_effective_crop_instead_of_sampled_rounding() {
        let crop = [32., 28., 512., 278.];
        let sampled = PdfMatrix::new(479.99997, 0., 0., 249.99998, 32., 27.999985);
        let displayed = DisplayedPage::from_viewport(crop, 0, 0, [480., 250.], sampled).unwrap();
        assert_ne!(displayed.renderer_raw, crop);
        assert!(displayed.allows_full_page_ocr(crop, crop));
    }

    #[test]
    fn full_page_ocr_rejects_actual_overhang_even_within_layout_tolerance() {
        let overhang = PdfMatrix::new(0., 210., -310., 0., 350. + 1. / 128., 55.);
        let displayed = DisplayedPage::from_viewport(CROP, 90, 90, [210., 310.], overhang).unwrap();
        let effective = [40. + 1. / 128., 55., 350. + 1. / 128., 265.];
        assert!(displayed.allows_positioning());
        assert!(!displayed.allows_full_page_ocr(CROP, effective));
    }

    #[test]
    fn reviewed_rows_exclude_glyphs_outside_the_saved_rotated_crop() {
        use crate::commands::export::text_layer::inside_crop;

        let size = [210., 310.];
        let matrix = PdfMatrix::new(0., 210., -310., 0., 350., 55.);
        let saved = [47., 55., 348., 265.];
        let reviewed = DisplayedPage::from_viewport(saved, 90, 90, size, matrix).unwrap();
        let (quick, _) = renderer_viewport(90, size, matrix).unwrap();
        assert_eq!(reviewed.raw_crop(), saved);
        assert!(!reviewed.allows_positioning());

        let outside = PdfRect::new_from_values(70., 41., 83., 46.);
        let clipped = PdfRect::new_from_values(70., 46., 83., 54.);
        let inside = PdfRect::new_from_values(70., 48., 83., 54.);
        for glyph in [outside, clipped] {
            assert!(inside_crop(glyph, quick).unwrap());
            assert!(!inside_crop(glyph, reviewed.raw_crop()).unwrap());
        }
        assert!(inside_crop(inside, reviewed.raw_crop()).unwrap());
    }

    #[test]
    fn mismatched_viewports_keep_only_the_crop_intersection_for_fallback() {
        let shifted = PdfMatrix::new(310., 0., 0., 210., 46., 55.);
        let displayed = DisplayedPage::from_viewport(CROP, 0, 0, [310., 210.], shifted).unwrap();
        assert_eq!(displayed.raw_crop(), [46., 55., 350., 265.]);
        assert!(!displayed.allows_positioning());

        let narrower = PdfMatrix::new(308., 0., 0., 210., 40., 55.);
        let displayed = DisplayedPage::from_viewport(CROP, 0, 0, [310., 210.], narrower).unwrap();
        assert_eq!(displayed.raw_crop(), [40., 55., 348., 265.]);
        assert!(!displayed.allows_positioning());

        let skew = PdfMatrix::new(300., 0., 10., 210., 40., 55.);
        assert!(DisplayedPage::from_viewport(CROP, 0, 0, [310., 210.], skew).is_err());
        assert!(DisplayedPage::from_viewport(CROP, 90, 0, [310., 210.], shifted).is_err());
    }
}
