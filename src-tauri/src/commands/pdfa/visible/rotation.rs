//! Agreement between the saved page and PDFium's displayed viewport.
use pdfium_render::prelude::{PdfMatrix, PdfPage};

use super::{unsupported, Bounds};
use crate::pdf_engine::geometry::PageGeometry;
use crate::utils::error::AppResult;

const VIEWPORT_TOLERANCE: f64 = 1. / 64.;

/// Unit text axes in raw page coordinates for a line upright on display.
pub(super) fn upright_axes(rotation: u16) -> Option<[f64; 4]> {
    match rotation {
        0 => Some([1., 0., 0., 1.]),
        90 => Some([0., 1., -1., 0.]),
        180 => Some([-1., 0., 0., -1.]),
        270 => Some([0., -1., 1., 0.]),
        _ => None,
    }
}

pub(super) struct Rotation {
    crop: Bounds,
    size: [f32; 2],
    origin: [f64; 2],
    axes: [f64; 4],
}

impl Rotation {
    pub(super) fn checked(page: &PdfPage<'_>, saved: Bounds, rotation: u16) -> AppResult<Self> {
        let geometry = PageGeometry::from_page(page).map_err(|_| unsupported())?;
        // The effective bounding box is in raw page coordinates. Device-to-page
        // sampling checks the transform but can drift slightly at the crop edges.
        let actual = page
            .boundaries()
            .bounding()
            .map_err(|_| unsupported())?
            .bounds;
        let effective = [actual.left(), actual.bottom(), actual.right(), actual.top()]
            .map(|edge| f64::from(edge.value));
        Self::from_viewport(
            saved,
            effective,
            rotation,
            geometry.rotation,
            [geometry.width, geometry.height],
            geometry.image_matrix,
        )
        .ok_or_else(unsupported)
    }

    fn from_viewport(
        saved: Bounds,
        effective: Bounds,
        rotation: u16,
        renderer_rotation: u16,
        size: [f32; 2],
        sampled: PdfMatrix,
    ) -> Option<Self> {
        let axes = upright_axes(rotation)?;
        if rotation != renderer_rotation
            || !valid_crop(saved)
            || !valid_crop(effective)
            || !contains(saved, effective)
            || !near(saved, effective)
            || !size
                .into_iter()
                .all(|length| length.is_finite() && length > 0.)
        {
            return None;
        }
        let [left, bottom, right, top] = effective;
        let raw_width = right - left;
        let raw_height = top - bottom;
        let (origin, displayed) = match rotation {
            0 => ([left, bottom], [raw_width, raw_height]),
            90 => ([right, bottom], [raw_height, raw_width]),
            180 => ([right, top], [raw_width, raw_height]),
            270 => ([left, top], [raw_height, raw_width]),
            _ => return None,
        };
        let [width, height] = size.map(f64::from);
        if !near([width, height], displayed)
            || !near([sampled.e(), sampled.f()].map(f64::from), origin)
        {
            return None;
        }
        let [a, b, c, d] = axes;
        let expected = [width * a, width * b, height * c, height * d];
        let actual = [sampled.a(), sampled.b(), sampled.c(), sampled.d()].map(f64::from);
        if !near(actual, expected)
            || !actual.into_iter().zip(expected).all(|(value, reference)| {
                if reference == 0. {
                    value == 0.
                } else {
                    value * reference > 0.
                }
            })
        {
            return None;
        }
        Some(Self {
            crop: effective,
            size,
            origin,
            axes,
        })
    }

    pub(super) fn raw_crop(&self) -> Bounds {
        self.crop
    }

    pub(super) fn size(&self) -> [f32; 2] {
        self.size
    }

    pub(super) fn admits_matrix(&self, axes: [f64; 4]) -> bool {
        self.axes == axes
    }

    /// Project into bottom-left display points, retaining any overhang so the
    /// caller can reject an out-of-crop glyph.
    pub(super) fn point(&self, [x, y]: [f64; 2]) -> [f64; 2] {
        let [a, b, c, d] = self.axes;
        let dx = x - self.origin[0];
        let dy = y - self.origin[1];
        [a * dx + b * dy, c * dx + d * dy]
    }

    pub(super) fn rect(&self, raw: Bounds) -> Option<Bounds> {
        if !valid_crop(raw) {
            return None;
        }
        let [left, bottom, right, top] = raw;
        let [x0, y0] = self.point([left, bottom]);
        let [x1, y1] = self.point([right, top]);
        Some([x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1)])
    }
}

fn valid_crop([left, bottom, right, top]: Bounds) -> bool {
    [left, bottom, right, top].into_iter().all(f64::is_finite) && left < right && bottom < top
}

fn contains([left, bottom, right, top]: Bounds, [l, b, r, t]: Bounds) -> bool {
    l >= left && b >= bottom && r <= right && t <= top
}

fn near<const N: usize>(actual: [f64; N], expected: [f64; N]) -> bool {
    actual
        .into_iter()
        .zip(expected)
        .all(|(a, b)| (a - b).abs() <= VIEWPORT_TOLERANCE)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CROP: Bounds = [40., 55., 350., 265.];

    #[test]
    fn projects_offset_crops_at_every_quarter_turn_without_clipping() {
        let cases = [
            (
                0,
                [310., 210.],
                PdfMatrix::new(310., 0., 0., 210., 40., 55.),
                [30., 25., 78., 55.],
            ),
            (
                90,
                [210., 310.],
                PdfMatrix::new(0., 210., -310., 0., 350., 55.),
                [25., 232., 55., 280.],
            ),
            (
                180,
                [310., 210.],
                PdfMatrix::new(-310., 0., 0., -210., 350., 265.),
                [232., 155., 280., 185.],
            ),
            (
                270,
                [210., 310.],
                PdfMatrix::new(0., -210., 310., 0., 40., 265.),
                [155., 30., 185., 78.],
            ),
        ];
        for (rotation, size, sampled, bounds) in cases {
            let space =
                Rotation::from_viewport(CROP, CROP, rotation, rotation, size, sampled).unwrap();
            assert_eq!(space.raw_crop(), CROP);
            assert_eq!(space.size(), size);
            assert_eq!(
                space.rect(CROP).unwrap(),
                [0., 0., f64::from(size[0]), f64::from(size[1])]
            );
            assert_eq!(space.rect([70., 80., 118., 110.]), Some(bounds));
            assert!(space.admits_matrix(upright_axes(rotation).unwrap()));
            let expanded = space.rect([39., 54., 351., 266.]).unwrap();
            assert_eq!(
                expanded,
                [-1., -1., f64::from(size[0]) + 1., f64::from(size[1]) + 1.]
            );
        }
    }

    #[test]
    fn uses_exact_effective_crop_despite_device_sampling_roundoff() {
        let sampled = PdfMatrix::new(0., -209.99998, 309.99997, 0., 39.99997, 265.00003);
        let space = Rotation::from_viewport(CROP, CROP, 270, 270, [210., 310.], sampled).unwrap();
        assert_eq!(space.raw_crop(), CROP);
        assert_eq!(space.point([40., 265.]), [0., 0.]);
        assert_eq!(space.point([350., 55.]), [210., 310.]);
    }

    #[test]
    fn refuses_effective_renderer_overhang_even_within_sampling_tolerance() {
        let sampled = PdfMatrix::new(0., 210., -310., 0., 350., 55.);
        let size = [210., 310.];
        let inset = 1. / 128.;
        let inside = [40. + inset, 55. + inset, 350., 265.];
        assert!(Rotation::from_viewport(CROP, inside, 90, 90, size, sampled).is_some());
        for outside in [
            [40. - inset, 55., 350., 265.],
            [40., 55. - inset, 350., 265.],
            [40., 55., 350. + inset, 265.],
            [40., 55., 350., 265. + inset],
        ] {
            assert!(Rotation::from_viewport(CROP, outside, 90, 90, size, sampled).is_none());
        }
    }

    #[test]
    fn refuses_malformed_raw_bounds_before_projecting() {
        let sampled = PdfMatrix::new(0., 210., -310., 0., 350., 55.);
        let space = Rotation::from_viewport(CROP, CROP, 90, 90, [210., 310.], sampled).unwrap();
        for raw in [
            [f64::NAN, 55., 350., 265.],
            [40., 55., 350., f64::INFINITY],
            [350., 55., 40., 265.],
            [40., 265., 350., 55.],
            [40., 55., 40., 265.],
        ] {
            assert!(space.rect(raw).is_none());
        }
    }

    #[test]
    fn rejects_disagreement_on_rotation_crop_extent_and_axes() {
        let sampled = PdfMatrix::new(0., 210., -310., 0., 350., 55.);
        let size = [210., 310.];
        assert!(Rotation::from_viewport(CROP, CROP, 90, 270, size, sampled).is_none());
        assert!(Rotation::from_viewport(CROP, CROP, 90, 90, [310., 210.], sampled).is_none());
        let moved_crop = [41., 55., 351., 265.];
        assert!(Rotation::from_viewport(CROP, moved_crop, 90, 90, size, sampled).is_none());
        let moved_sample = PdfMatrix::new(0., 210., -310., 0., 351., 55.);
        assert!(Rotation::from_viewport(CROP, CROP, 90, 90, size, moved_sample).is_none());
        let skew = PdfMatrix::new(0.001, 210., -310., 0., 350., 55.);
        assert!(Rotation::from_viewport(CROP, CROP, 90, 90, size, skew).is_none());
        let mirrored = PdfMatrix::new(0., 210., 310., 0., 350., 55.);
        assert!(Rotation::from_viewport(CROP, CROP, 90, 90, size, mirrored).is_none());
    }

    #[test]
    fn text_basis_is_exactly_the_upright_inverse_turn() {
        let sampled = PdfMatrix::new(0., 210., -310., 0., 350., 55.);
        let space = Rotation::from_viewport(CROP, CROP, 90, 90, [210., 310.], sampled).unwrap();
        for axes in [
            [1., 0., 0., 1.],
            [0., 1., 1., 0.],
            [0.001, 1., -1., 0.],
            [0., 2., -2., 0.],
        ] {
            assert!(!space.admits_matrix(axes));
        }
        assert!(space.admits_matrix([0., 1., -1., 0.]));
        assert!(upright_axes(360).is_none());
    }
}
