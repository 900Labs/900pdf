//! Map editable rectangles between raw PDF space and the rotated visible page.
use std::collections::{hash_map::Entry, HashMap, HashSet};

use lopdf::{Dictionary, Document, Object, ObjectId};

use super::Bounds;
use crate::commands::annotation_export::{inherited_entry, page_rotation, visible_page_box};
use crate::utils::error::{AppError, AppResult};

const MAX_PAGE_TREE_DEPTH: usize = 64;
const MAX_PAGE_TREE_CHILDREN: usize = 262_144;

#[derive(Clone, Copy)]
enum Rotation {
    None,
    Clockwise,
    HalfTurn,
    Counterclockwise,
}

#[derive(Clone, Copy)]
pub(in crate::commands) struct PageSpace {
    crop: [f64; 4],
    rotation: Rotation,
}

impl PageSpace {
    pub(in crate::commands) fn for_page(document: &Document, page: ObjectId) -> AppResult<Self> {
        let root = page_tree_root(document).ok_or_else(invalid_page_tree)?;
        validate_page_tree_path(document, root, page, |_, parent, child, remaining| {
            let kids = page_tree_kids(document, parent, remaining)?;
            let mut found = false;
            for kid in kids {
                if kid.as_reference().ok()? == child {
                    if found {
                        return None;
                    }
                    found = true;
                }
            }
            found.then_some(kids.len())
        })
        .ok_or_else(invalid_page_tree)?;
        Self::from_page_geometry(document, page)
    }

    pub(in crate::commands) fn for_pages(
        document: &Document,
        pages: impl IntoIterator<Item = ObjectId>,
    ) -> AppResult<Vec<Self>> {
        let mut pages = pages.into_iter().peekable();
        if pages.peek().is_none() {
            return Ok(Vec::new());
        }
        let root = page_tree_root(document).ok_or_else(invalid_page_tree)?;
        let mut cache = PageTreeCache::new(MAX_PAGE_TREE_CHILDREN);
        pages
            .map(|page| {
                validate_page_tree_path(document, root, page, |id, parent, child, remaining| {
                    cache.require_child(document, id, parent, child, remaining)
                })
                .ok_or_else(invalid_page_tree)?;
                Self::from_page_geometry(document, page)
            })
            .collect()
    }

    fn from_page_geometry(document: &Document, page: ObjectId) -> AppResult<Self> {
        // PDF readers disagree on real and out-of-range rotation operands,
        // even when the number normalizes to a quarter-turn.
        let (rotation, _) = inherited_entry(document, page, b"Rotate")?;
        let consistent_rotation = match rotation {
            None => true,
            Some(Object::Integer(value)) => i32::try_from(*value).is_ok(),
            Some(Object::Real(value)) => *value == 0.,
            _ => false,
        };
        if !consistent_rotation {
            return Err(AppError::PdfEngine(
                "PDF page rotation cannot be interpreted consistently by PDF readers.".into(),
            ));
        }
        let (media, crossed_null) = inherited_entry(document, page, b"MediaBox")?;
        if crossed_null && media.is_some() {
            return Err(AppError::PdfEngine(
                "Ambiguous PDF MediaBox from a null entry and inherited bounds.".into(),
            ));
        }
        Self::new(
            visible_page_box(document, page)?.map(f64::from),
            page_rotation(document, page)?,
        )
    }

    fn new(crop: [f64; 4], clockwise_rotation: i64) -> AppResult<Self> {
        let invalid =
            || AppError::PdfEngine("Invalid visible PDF page geometry for object editing.".into());
        if !valid_pdf_edges(crop) {
            return Err(invalid());
        }
        let rotation = match clockwise_rotation {
            0 => Rotation::None,
            90 => Rotation::Clockwise,
            180 => Rotation::HalfTurn,
            270 => Rotation::Counterclockwise,
            _ => return Err(invalid()),
        };
        Ok(Self { crop, rotation })
    }

    pub(super) fn raw_crop(self) -> [f64; 4] {
        self.crop
    }

    pub(in crate::commands) fn displayed_size(self) -> (f64, f64) {
        let [left, bottom, right, top] = self.crop;
        let (width, height) = (right - left, top - bottom);
        match self.rotation {
            Rotation::None | Rotation::HalfTurn => (width, height),
            Rotation::Clockwise | Rotation::Counterclockwise => (height, width),
        }
    }

    pub(in super::super) fn display_to_raw_matrix(self) -> [f64; 6] {
        let [left, bottom, right, top] = self.crop;
        match self.rotation {
            Rotation::None => [1., 0., 0., 1., left, bottom],
            Rotation::Clockwise => [0., 1., -1., 0., right, bottom],
            Rotation::HalfTurn => [-1., 0., 0., -1., right, top],
            Rotation::Counterclockwise => [0., -1., 1., 0., left, top],
        }
    }

    pub(super) fn fits_raw(self, bounds: &Bounds) -> bool {
        let edges = rect_edges(bounds);
        valid_pdf_edges(edges) && encloses(self.crop, edges)
    }

    pub(in super::super) fn bounds_to_display(self, bounds: &Bounds) -> AppResult<Bounds> {
        let raw = rect_edges(bounds);
        if !valid_pdf_edges(raw) {
            return Err(invalid_object_bounds());
        }
        let [x0, y0, x1, y1] = raw;
        let [left, bottom, right, top] = self.crop;
        // After a clockwise quarter-turn, raw +Y points right and raw +X
        // points down. Subtract the far edge whenever an axis is reversed.
        let displayed = match self.rotation {
            Rotation::None => [x0 - left, y0 - bottom, x1 - left, y1 - bottom],
            Rotation::Clockwise => [y0 - bottom, right - x1, y1 - bottom, right - x0],
            Rotation::HalfTurn => [right - x1, top - y1, right - x0, top - y0],
            Rotation::Counterclockwise => [top - y1, x0 - left, top - y0, x1 - left],
        };
        if !valid_edges(displayed) {
            return Err(invalid_object_bounds());
        }
        Ok(rect_from_edges(displayed))
    }

    pub(in super::super) fn fits_display(self, bounds: &Bounds) -> bool {
        let displayed = rect_edges(bounds);
        let (width, height) = self.displayed_size();
        valid_edges(displayed) && encloses([0., 0., width, height], displayed)
    }

    pub(in super::super) fn bounds_to_raw(self, bounds: &Bounds) -> AppResult<Bounds> {
        let displayed = rect_edges(bounds);
        if !valid_edges(displayed) {
            return Err(invalid_object_bounds());
        }
        let (width, height) = self.displayed_size();
        if !encloses([0., 0., width, height], displayed) {
            return Err(outside_page());
        }

        let [x0, y0, x1, y1] = displayed;
        let [left, bottom, right, top] = self.crop;
        let raw = match self.rotation {
            Rotation::None => [left + x0, bottom + y0, left + x1, bottom + y1],
            Rotation::Clockwise => [right - y1, bottom + x0, right - y0, bottom + x1],
            Rotation::HalfTurn => [right - x1, top - y1, right - x0, top - y0],
            Rotation::Counterclockwise => [left + y0, top - x1, left + y1, top - x0],
        };
        if !valid_pdf_edges(raw) {
            return Err(invalid_object_bounds());
        }
        if !encloses(self.crop, raw) {
            return Err(outside_page());
        }
        Ok(rect_from_edges(raw))
    }

    pub(in super::super) fn bounds_to_editable_raw(self, bounds: &Bounds) -> AppResult<Bounds> {
        let bounds = self.bounds_to_raw(bounds)?;
        // Rectangles and images serialize the origin and size as separate PDF
        // real operands. Check the edges implied by those rounded operands.
        let encoded = rect_edges(&Bounds {
            x: f64::from(bounds.x as f32),
            y: f64::from(bounds.y as f32),
            width: f64::from(bounds.width as f32),
            height: f64::from(bounds.height as f32),
        });
        if !valid_pdf_edges(encoded) {
            return Err(invalid_object_bounds());
        }
        if !encloses(self.crop, encoded) {
            return Err(outside_page());
        }
        Ok(bounds)
    }
}

fn page_tree_root(document: &Document) -> Option<ObjectId> {
    let catalog = document.trailer.get(b"Root").ok()?.as_reference().ok()?;
    let catalog = typed_dictionary(document, catalog, b"Catalog")?;
    let root = catalog.get(b"Pages").ok()?.as_reference().ok()?;
    let root_node = typed_dictionary(document, root, b"Pages")?;
    (!root_node.has(b"Parent")).then_some(root)
}

fn validate_page_tree_path(
    document: &Document,
    root: ObjectId,
    page: ObjectId,
    mut require_child: impl FnMut(ObjectId, &Dictionary, ObjectId, usize) -> Option<usize>,
) -> Option<()> {
    let mut id = page;
    let mut node = typed_dictionary(document, id, b"Page")?;
    if node.has(b"Kids") {
        return None;
    }
    let mut seen = HashSet::new();
    let mut children_left = MAX_PAGE_TREE_CHILDREN;

    // A renderer can inherit through Parent while a reader uses the catalog's
    // Kids traversal. Require both to identify the same tree for this page.
    for _ in 0..=MAX_PAGE_TREE_DEPTH {
        if !seen.insert(id) {
            return None;
        }
        if id == root {
            return Some(());
        }
        let parent = node.get(b"Parent").ok()?.as_reference().ok()?;
        node = typed_dictionary(document, parent, b"Pages")?;
        let checked = require_child(parent, node, id, children_left)?;
        children_left = children_left.checked_sub(checked)?;
        id = parent;
    }
    None
}

fn page_tree_kids<'a>(
    document: &'a Document,
    parent: &'a Dictionary,
    remaining: usize,
) -> Option<&'a [Object]> {
    let kids = parent.get_deref(b"Kids", document).ok()?.as_array().ok()?;
    (kids.len() <= remaining).then_some(kids.as_slice())
}

struct KidsMembership {
    len: usize,
    unique: HashMap<ObjectId, bool>,
}

struct PageTreeCache {
    parents: HashMap<ObjectId, KidsMembership>,
    children_left: usize,
}

impl PageTreeCache {
    fn new(children_left: usize) -> Self {
        Self {
            parents: HashMap::new(),
            children_left,
        }
    }

    fn require_child(
        &mut self,
        document: &Document,
        parent_id: ObjectId,
        parent: &Dictionary,
        child: ObjectId,
        remaining_on_path: usize,
    ) -> Option<usize> {
        let membership = match self.parents.entry(parent_id) {
            Entry::Occupied(entry) => entry.into_mut(),
            Entry::Vacant(entry) => {
                let kids =
                    page_tree_kids(document, parent, remaining_on_path.min(self.children_left))?;
                self.children_left -= kids.len();
                let mut unique = HashMap::with_capacity(kids.len());
                for kid in kids {
                    let id = kid.as_reference().ok()?;
                    unique
                        .entry(id)
                        .and_modify(|listed| *listed = false)
                        .or_insert(true);
                }
                entry.insert(KidsMembership {
                    len: kids.len(),
                    unique,
                })
            }
        };
        (membership.len <= remaining_on_path && membership.unique.get(&child) == Some(&true))
            .then_some(membership.len)
    }
}

fn invalid_page_tree() -> AppError {
    AppError::PdfEngine("PDF page has an inconsistent parent chain for object editing.".into())
}

fn typed_dictionary<'a>(
    document: &'a Document,
    id: ObjectId,
    expected: &[u8],
) -> Option<&'a Dictionary> {
    let node = document.objects.get(&id)?.as_dict().ok()?;
    (node.get(b"Type").ok()?.as_name().ok()? == expected).then_some(node)
}

fn rect_edges(bounds: &Bounds) -> [f64; 4] {
    [
        bounds.x,
        bounds.y,
        bounds.x + bounds.width,
        bounds.y + bounds.height,
    ]
}

fn rect_from_edges([left, bottom, right, top]: [f64; 4]) -> Bounds {
    Bounds {
        x: left,
        y: bottom,
        width: right - left,
        height: top - bottom,
    }
}

fn valid_edges([left, bottom, right, top]: [f64; 4]) -> bool {
    [left, bottom, right, top, right - left, top - bottom]
        .into_iter()
        .all(f64::is_finite)
        && left < right
        && bottom < top
}

fn valid_pdf_edges(edges: [f64; 4]) -> bool {
    let [left, bottom, right, top] = edges.map(|edge| edge as f32);
    valid_edges(edges)
        && [left, bottom, right, top, right - left, top - bottom]
            .into_iter()
            .all(f32::is_finite)
        && left < right
        && bottom < top
}

fn encloses([left, bottom, right, top]: [f64; 4], [x0, y0, x1, y1]: [f64; 4]) -> bool {
    x0 >= left && y0 >= bottom && x1 <= right && y1 <= top
}

fn invalid_object_bounds() -> AppError {
    AppError::InvalidInput(
        "Object bounds cannot be represented in the PDF page coordinate system.".into(),
    )
}

fn outside_page() -> AppError {
    AppError::InvalidInput("The object must fit inside the visible page.".into())
}

#[cfg(test)]
mod tests {
    use lopdf::dictionary;

    use super::*;

    const CROP: [f64; 4] = [37., -12., 437., 188.];

    fn rect(x: f64, y: f64, width: f64, height: f64) -> Bounds {
        Bounds {
            x,
            y,
            width,
            height,
        }
    }

    fn values(bounds: Bounds) -> [f64; 4] {
        [bounds.x, bounds.y, bounds.width, bounds.height]
    }

    fn attach_catalog(document: &mut Document, root: ObjectId, child: ObjectId) {
        document
            .get_dictionary_mut(root)
            .unwrap()
            .set("Kids", vec![Object::Reference(child)]);
        document.get_dictionary_mut(root).unwrap().set("Count", 1);
        let catalog = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => root });
        document.trailer.set("Root", catalog);
    }

    fn nested_page_tree() -> (Document, ObjectId, ObjectId, ObjectId) {
        let mut document = Document::new();
        let root = document.add_object(dictionary! {
            "Type" => "Pages", "MediaBox" => vec![37.into(), (-12).into(), 437.into(), 188.into()],
            "Rotate" => -90,
        });
        let branch =
            document.add_object(dictionary! { "Type" => "Pages", "Parent" => root, "Count" => 1 });
        let page = document.add_object(dictionary! { "Type" => "Page", "Parent" => branch });
        let kids = document.add_object(vec![Object::Reference(page)]);
        document
            .get_dictionary_mut(branch)
            .unwrap()
            .set("Kids", kids);
        attach_catalog(&mut document, root, branch);
        (document, root, branch, page)
    }

    #[test]
    fn asymmetric_offset_crop_maps_clockwise_and_roundtrips_all_quarter_turns() {
        let raw = rect(58.25, 11., 53.5, 27.125);
        for (rotation, size, display) in [
            (0, (400., 200.), [21.25, 23., 53.5, 27.125]),
            (90, (200., 400.), [23., 325.25, 27.125, 53.5]),
            (180, (400., 200.), [325.25, 149.875, 53.5, 27.125]),
            (270, (200., 400.), [149.875, 21.25, 27.125, 53.5]),
        ] {
            let space = PageSpace::new(CROP, rotation).unwrap();
            assert_eq!(space.displayed_size(), size);
            assert!(space.fits_raw(&raw));
            let visible = space.bounds_to_display(&raw).unwrap();
            assert_eq!(values(visible.clone()), display);
            assert_eq!(
                values(space.bounds_to_editable_raw(&visible).unwrap()),
                values(raw.clone())
            );
        }
    }

    #[test]
    fn accepts_the_exact_crop_edges_and_refuses_overflow_on_each_display_edge() {
        for rotation in [0, 90, 180, 270] {
            let space = PageSpace::new(CROP, rotation).unwrap();
            assert!(space.fits_raw(&rect(37., -12., 400., 200.)));
            assert!(!space.fits_raw(&rect(36.99, -12., 400., 200.)));
            assert!(!space.fits_raw(&rect(37., -12., 400.01, 200.)));
            let (width, height) = space.displayed_size();
            let full = rect(0., 0., width, height);
            assert!(space.fits_display(&full));
            assert_eq!(
                rect_edges(&space.bounds_to_editable_raw(&full).unwrap()),
                CROP
            );
            for bounds in [
                rect(-0.001, 0., width, height),
                rect(0., -0.001, width, height),
                rect(0., 0., width + 0.001, height),
                rect(0., 0., width, height + 0.001),
            ] {
                assert!(!space.fits_display(&bounds));
                assert!(space.bounds_to_editable_raw(&bounds).is_err());
            }
        }
    }

    #[test]
    fn rejects_invalid_crop_angles_and_rectangles_and_bounds_lost_at_pdf_precision() {
        for crop in [
            [0., 0., 0., 1.],
            [1., 0., 0., 1.],
            [0., 0., f64::NAN, 1.],
            [0., 0., f64::MAX, 1.],
        ] {
            assert!(PageSpace::new(crop, 0).is_err());
        }
        assert!(PageSpace::new(CROP, 45).is_err());
        let space = PageSpace::new(CROP, 270).unwrap();
        for bounds in [
            rect(0., 0., 0., 20.),
            rect(0., 0., 20., -1.),
            rect(f64::NAN, 0., 20., 20.),
            rect(f64::MAX, 0., f64::MAX, 20.),
        ] {
            assert!(space.bounds_to_display(&bounds).is_err());
            assert!(space.bounds_to_editable_raw(&bounds).is_err());
        }
        let space = PageSpace::new([16_777_216., -12., 16_777_220., 188.], 90).unwrap();
        assert!(space
            .bounds_to_editable_raw(&rect(40., 3.75, 4., 0.25))
            .is_err());

        // Each rounded component fits by itself, but their sum extends past
        // the crop. Checking only the exact or rounded endpoints misses this.
        let space = PageSpace::new([0., 0., 1., 1.], 0).unwrap();
        let boundary = rect(0.2, 0.2, 0.8, 0.5);
        assert!(space.fits_display(&boundary));
        assert!(space.bounds_to_raw(&boundary).is_ok());
        assert!(space.bounds_to_editable_raw(&boundary).is_err());
    }

    #[test]
    fn resolves_indirect_inherited_crop_and_rotation_and_refuses_ambiguous_nulls() {
        let mut document = Document::new();
        let crop = document.add_object(vec![37.into(), (-12).into(), 477.into(), 188.into()]);
        let rotation = document.add_object(Object::Integer(-90));
        let parent = document.add_object(dictionary! {
            "Type" => "Pages", "MediaBox" => vec![(-50).into(), (-50).into(), 437.into(), 250.into()],
            "CropBox" => crop, "Rotate" => rotation,
        });
        let page = document.add_object(dictionary! { "Type" => "Page", "Parent" => parent });
        attach_catalog(&mut document, parent, page);
        let space = PageSpace::for_page(&document, page).unwrap();
        assert_eq!(space.raw_crop(), CROP);
        assert_eq!(space.displayed_size(), (200., 400.));
        assert_eq!(
            values(space.bounds_to_display(&rect(58., 11., 53., 27.)).unwrap()),
            [150., 21., 27., 53.]
        );

        document.get_dictionary_mut(page).unwrap().set("Rotate", 0);
        assert_eq!(
            PageSpace::for_page(&document, page)
                .unwrap()
                .displayed_size(),
            (400., 200.)
        );
        document
            .get_dictionary_mut(page)
            .unwrap()
            .set("Rotate", Object::Null);
        assert!(PageSpace::for_page(&document, page).is_err());
        document.get_dictionary_mut(page).unwrap().set("Rotate", 0);
        document
            .get_dictionary_mut(page)
            .unwrap()
            .set("CropBox", Object::Null);
        assert!(PageSpace::for_page(&document, page).is_err());
    }

    #[test]
    fn refuses_rotation_and_media_entries_that_readers_interpret_differently() {
        let mut document = Document::new();
        let parent = document.add_object(dictionary! {
            "Type" => "Pages", "MediaBox" => vec![37.into(), (-12).into(), 437.into(), 188.into()],
        });
        let page = document.add_object(dictionary! { "Type" => "Page", "Parent" => parent });
        attach_catalog(&mut document, parent, page);
        for invalid in [
            Object::Real(90.),
            Object::Integer(2_147_483_970),
            Object::Integer(-2_147_483_970),
        ] {
            let rotation = document.add_object(invalid);
            document
                .get_dictionary_mut(parent)
                .unwrap()
                .set("Rotate", rotation);
            let error = PageSpace::for_page(&document, page).err().unwrap();
            assert!(error.to_string().contains("rotation"));
        }

        document
            .get_dictionary_mut(parent)
            .unwrap()
            .set("Rotate", -450);
        assert_eq!(
            PageSpace::for_page(&document, page)
                .unwrap()
                .displayed_size(),
            (200., 400.)
        );
        document
            .get_dictionary_mut(page)
            .unwrap()
            .set("Rotate", Object::Real(0.));
        assert_eq!(
            PageSpace::for_page(&document, page)
                .unwrap()
                .displayed_size(),
            (400., 200.)
        );
        document
            .get_dictionary_mut(page)
            .unwrap()
            .set("MediaBox", Object::Null);
        let error = PageSpace::for_page(&document, page).err().unwrap();
        assert!(error.to_string().contains("MediaBox"));
    }

    #[test]
    fn accepts_rooted_nested_pages_and_refuses_direct_detached_or_duplicate_parent_links() {
        let (mut document, root, branch, page) = nested_page_tree();
        assert_eq!(
            PageSpace::for_page(&document, page)
                .unwrap()
                .displayed_size(),
            (200., 400.)
        );

        let detached = document.add_object(dictionary! {
            "Type" => "Pages", "Parent" => root, "Kids" => vec![Object::Reference(page)],
        });
        document
            .get_dictionary_mut(page)
            .unwrap()
            .set("Parent", detached);
        assert!(PageSpace::for_page(&document, page).is_err());

        let direct = dictionary! { "Type" => "Pages", "Kids" => vec![Object::Reference(page)] };
        document
            .get_dictionary_mut(page)
            .unwrap()
            .set("Parent", direct);
        assert!(PageSpace::for_page(&document, page).is_err());

        document
            .get_dictionary_mut(page)
            .unwrap()
            .set("Parent", branch);
        document
            .get_dictionary_mut(branch)
            .unwrap()
            .set("Kids", vec![Object::Reference(page); 2]);
        assert!(PageSpace::for_page(&document, page).is_err());

        document
            .get_dictionary_mut(branch)
            .unwrap()
            .set("Kids", vec![Object::Reference(page)]);
        document.catalog_mut().unwrap().set("Pages", page);
        assert!(PageSpace::for_page(&document, page).is_err());
    }

    #[test]
    fn refuses_cycles_even_with_reciprocal_kids_and_limits_tree_depth() {
        let (mut document, _, branch, page) = nested_page_tree();
        let cycle = document.add_object(dictionary! {
            "Type" => "Pages", "Parent" => branch, "Kids" => vec![Object::Reference(branch)],
        });
        let branch = document.get_dictionary_mut(branch).unwrap();
        branch.set("Parent", cycle);
        branch.set(
            "Kids",
            vec![Object::Reference(page), Object::Reference(cycle)],
        );
        assert!(PageSpace::for_page(&document, page).is_err());

        let (mut document, _, branch, page) = nested_page_tree();
        let mut parent = branch;
        for _ in 0..MAX_PAGE_TREE_DEPTH {
            let child = document
                .add_object(dictionary! { "Type" => "Pages", "Parent" => parent, "Count" => 1 });
            document
                .get_dictionary_mut(parent)
                .unwrap()
                .set("Kids", vec![Object::Reference(child)]);
            parent = child;
        }
        document
            .get_dictionary_mut(parent)
            .unwrap()
            .set("Kids", vec![Object::Reference(page)]);
        document
            .get_dictionary_mut(page)
            .unwrap()
            .set("Parent", parent);
        assert!(PageSpace::for_page(&document, page).is_err());
    }

    #[test]
    fn batch_page_spaces_keep_order_and_apply_duplicate_checks_to_each_selected_path() {
        assert!(PageSpace::for_pages(&Document::new(), [])
            .unwrap()
            .is_empty());
        let (mut document, _, parent, first) = nested_page_tree();
        let second = document
            .add_object(dictionary! { "Type" => "Page", "Parent" => parent, "Rotate" => 0 });
        let kids = |first, second| vec![Object::Reference(first), Object::Reference(second)];
        document
            .get_dictionary_mut(parent)
            .unwrap()
            .set("Kids", kids(first, second));
        let spaces = PageSpace::for_pages(&document, [second, first]).unwrap();
        assert_eq!(
            spaces
                .into_iter()
                .map(PageSpace::displayed_size)
                .collect::<Vec<_>>(),
            [(400., 200.), (200., 400.)]
        );

        let mut repeated = kids(first, second);
        repeated.push(Object::Reference(second));
        document
            .get_dictionary_mut(parent)
            .unwrap()
            .set("Kids", repeated);
        assert!(PageSpace::for_pages(&document, [first]).is_ok());
        assert!(PageSpace::for_pages(&document, [first, second]).is_err());

        document
            .get_dictionary_mut(parent)
            .unwrap()
            .set("Kids", vec![Object::Reference(first), Object::Null]);
        assert!(PageSpace::for_pages(&document, [first]).is_err());
    }

    #[test]
    fn cached_siblings_consume_global_scan_budget_once_but_keep_the_path_limit() {
        let (mut document, root, parent, first) = nested_page_tree();
        let second = document.add_object(dictionary! { "Type" => "Page", "Parent" => parent });
        document.get_dictionary_mut(parent).unwrap().set(
            "Kids",
            vec![Object::Reference(first), Object::Reference(second)],
        );
        let branch = document.get_dictionary(parent).unwrap();
        let mut cache = PageTreeCache::new(2);
        assert_eq!(
            cache.require_child(&document, parent, branch, first, 2),
            Some(2)
        );
        assert_eq!(cache.children_left, 0);
        assert_eq!(
            cache.require_child(&document, parent, branch, second, 2),
            Some(2)
        );
        assert_eq!(
            cache.require_child(&document, parent, branch, second, 1),
            None
        );
        let root_dict = document.get_dictionary(root).unwrap();
        assert_eq!(
            cache.require_child(&document, root, root_dict, parent, 2),
            None
        );
    }
}
