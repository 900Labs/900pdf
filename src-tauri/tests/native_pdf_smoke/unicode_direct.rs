use super::*;
use edit::{DirectObjectEdit, DirectPageObjectInspection, DirectPageObjectKind};
use image::{Rgb, RgbImage};
use lopdf::{dictionary, Dictionary, Object, Stream};
use std::collections::HashSet;
use unicode_script::{Script, UnicodeScript};

const ALPHA: &str = "Wide original sample Alpha";
const BRAVO: &str = "Wide original sample Bravo";
const CHARLIE: &str = "Wide original sample Charlie";
const RED_TEXT: &str = "ÅÄÖ café ü";
const BLUE_TEXT: &str = "café déjà ü";
const SECOND_TEXT: &str = "Zürich ÅÄÖ";
const FIRST_PAGE: &str = concat!(
    "0.80 0.12 0.18 rg BT /F1 18 Tf 76 232 Td (Wide original sample Alpha) Tj ET\n",
    "0.12 0.24 0.80 rg BT /F1 18 Tf 76 178 Td (Wide original sample Bravo) Tj ET\n",
    "0 0 0 rg BT /F1 12 Tf 315 232 Td (KEEP RIGHT) Tj ET\n",
    "BT /F1 12 Tf 76 112 Td (KEEP LOWER) Tj ET\n",
    "0 0.65 0 rg 76 60 30 20 re f\n",
);
const SECOND_PAGE: &str = "BT /F1 18 Tf 76 232 Td (Wide original sample Charlie) Tj ET\n";

pub(super) fn run(state: tauri::State<'_, AppState>, dir: &Path) {
    let source = dir.join("unicode-direct-source.pdf");
    let refused = dir.join("unicode-direct-refused.pdf");
    write_fixture(&source, FIRST_PAGE, SECOND_PAGE);
    let original = fs::read(&source).unwrap();
    let open = |path: &Path| {
        file::open_file(state.clone(), path_string(path), None)
            .unwrap()
            .doc_id
    };
    let close = |id| file::close_document(state.clone(), id).unwrap();
    let inspect =
        |id: &str, page| edit::inspect_direct_page_objects(state.clone(), id.into(), page).unwrap();
    let replace = |id: &str, search: &str, text: &str, path: &Path, font: Option<&Path>, bounds| {
        edit::replace_direct_text_with_font(
            state.clone(),
            id.into(),
            0,
            bounds,
            search.into(),
            text.into(),
            path_string(path),
            font.map(path_string),
        )
    };
    let apply = |id: &str, edits, path: &Path| {
        edit::apply_direct_object_edits(state.clone(), id.into(), edits, path_string(path))
    };
    let id = open(&source);
    let first = inspect(&id, 0);
    let second = inspect(&id, 1);
    let alpha = text_object(&first, ALPHA);
    let replace_object =
        |page_index, object_id: &str, search: &str, text: &str, font: Option<&Path>| {
            DirectObjectEdit::Replace {
                page_index,
                object_id: object_id.into(),
                search_text: search.into(),
                replacement_text: text.into(),
                font_path: font.map(path_string),
            }
        };
    let alpha_id = alpha.object_id.as_deref().unwrap();
    check_refused(replace(&id, ALPHA, RED_TEXT, &refused, None, None));
    check_refused(apply(
        &id,
        vec![replace_object(0, alpha_id, ALPHA, RED_TEXT, None)],
        &refused,
    ));
    assert!(!refused.exists());

    let Some(selected) = std::env::var_os("NINEHUNDREDPDF_TEST_FONT") else {
        close(id);
        return;
    };
    let font = dir.join("unicode-direct-coverage.ttf");
    fs::copy(selected, &font).unwrap();
    let direct = dir.join("unicode-direct-replaced.pdf");
    let queued = dir.join("unicode-direct-queued.pdf");
    let existing = dir.join("unicode-direct-existing.pdf");
    let source_alias = dir.join("unicode-direct-source-alias.pdf");
    let font_alias = dir.join("unicode-direct-font-alias.pdf");
    fs::write(&existing, b"keep initial contents").unwrap();
    fs::hard_link(&source, &source_alias).unwrap();
    fs::hard_link(&font, &font_alias).unwrap();
    let font_bytes = fs::read(&font).unwrap();

    let delete = DirectObjectEdit::Delete {
        page_index: 0,
        object_id: shape_id(&first),
    };
    let bravo_id = text_object(&first, BRAVO).object_id.as_deref().unwrap();
    let charlie_id = text_object(&second, CHARLIE).object_id.as_deref().unwrap();
    let edits = vec![
        serde_json::from_value(serde_json::json!({
            "action": "replace",
            "pageIndex": 0,
            "objectId": alpha_id,
            "searchText": ALPHA,
            "replacementText": RED_TEXT,
            "fontPath": path_string(&font),
        }))
        .unwrap(),
        delete,
        replace_object(0, bravo_id, BRAVO, BLUE_TEXT, Some(&font)),
        replace_object(1, charlie_id, CHARLIE, SECOND_TEXT, Some(&font)),
    ];
    for path in [&source, &source_alias, &font_alias, &existing] {
        assert!(replace(&id, ALPHA, RED_TEXT, path, Some(&font), None).is_err());
        assert!(apply(&id, edits.clone(), path).is_err());
    }
    assert_eq!(fs::read(&existing).unwrap(), b"keep initial contents");
    assert_eq!(fs::read(&source_alias).unwrap(), original);
    assert_eq!(fs::read(&font_alias).unwrap(), font_bytes);

    let duplicate = dir.join("unicode-direct-duplicate.pdf");
    let duplicate_page = format!("{FIRST_PAGE}0 0 0 rg BT /F1 18 Tf 76 142 Td ({ALPHA}) Tj ET\n");
    write_fixture(&duplicate, &duplicate_page, SECOND_PAGE);
    let duplicate = open(&duplicate);
    let result = replace(&duplicate, ALPHA, RED_TEXT, &refused, Some(&font), None).unwrap();
    assert!(!result.supported && result.output_path.is_none());
    close(duplicate);

    let limits = dir.join("unicode-direct-limits.pdf");
    write_fixture(
        &limits,
        concat!(
            "BT /F1 18 Tf 76 31 Td (WIDE CAPS BASELINE) Tj ET\n",
            "BT /F1 10 Tf 410 232 Td (IV) Tj ET\n",
            "BT /F1 18 Tf 76 165 Td (XX) Tj ET\n",
            "BT 245 165 Td (KEEP INHERITED) Tj ET\n",
            "BT /F1 8 Tf 424 110 Td (HIDDEN) Tj ET\n",
        ),
        SECOND_PAGE,
    );
    let limits = open(&limits);
    // Both original runs are visible. The new descenders and rightward advance
    // would exceed the available space even when a font covers the characters.
    for (search, text) in [("WIDE CAPS BASELINE", "gypü"), ("IV", "ü    ")] {
        let result = replace(&limits, search, text, &refused, Some(&font), None);
        assert!(
            matches!(&result, Err(AppError::InvalidInput(message)) if message.contains("beyond the visible page")),
            "{search}: {result:?}"
        );
        assert!(!refused.exists());
    }
    let wider = dir.join("unicode-direct-wider.pdf");
    let original_width = text_object(&inspect(&limits, 0), "XX")
        .bounds
        .as_ref()
        .unwrap()
        .width;
    check_written(
        replace(&limits, "XX", RED_TEXT, &wider, Some(&font), None).unwrap(),
        &wider,
    );
    let wider = open(&wider);
    let hits =
        search::search_document(state.clone(), wider.clone(), RED_TEXT.into(), true).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].page_index, 0);
    assert_eq!(hits[0].bounds.len(), 1);
    let wider_bounds = hits[0].bounds[0].clone();
    let baseline_before = raster_page(&state, &limits, 0);
    let baseline_after = raster_page(&state, &wider, 0);
    let ink_width = |image: &RgbImage| {
        let columns: Vec<_> = (32..170)
            .filter(|&x| (124..155).any(|y| image.get_pixel(x, y).0.iter().all(|&part| part < 120)))
            .collect();
        columns.last().unwrap() - columns.first().unwrap() + 1
    };
    assert!(ink_width(&baseline_after) > ink_width(&baseline_before) * 2);
    for (x, y, width, height) in [(198, 120, 176, 35), (361, 51, 19, 45)] {
        assert_eq!(
            image::imageops::crop_imm(&baseline_before, x, y, width, height).to_image(),
            image::imageops::crop_imm(&baseline_after, x, y, width, height).to_image(),
            "neighboring text changed"
        );
    }
    let text = search::extract_page_text(state.clone(), wider.clone(), 0).unwrap();
    assert!(
        text.contains("WIDE CAPS BASELINE")
            && text.contains(RED_TEXT)
            && text.contains("IV")
            && text.contains("KEEP INHERITED")
            && !text.contains("XX")
            && !text.contains("HIDDEN"),
        "{text:?}"
    );
    close(wider);
    close(limits);

    let missing = '\u{1df00}';
    assert_eq!(missing.script(), Script::Latin);
    assert!(rustybuzz::Face::from_slice(&font_bytes, 0)
        .unwrap()
        .glyph_index(missing)
        .is_none());
    let missing_text = format!("Å{missing}");
    let result = replace(&id, ALPHA, &missing_text, &refused, Some(&font), None);
    assert!(
        matches!(&result, Err(AppError::InvalidInput(message)) if message.contains("includes all the characters")),
        "{result:?}"
    );
    let mut failing = edits[..edits.len() - 1].to_vec();
    failing.push(replace_object(
        1,
        charlie_id,
        CHARLIE,
        &missing_text,
        Some(&font),
    ));
    let result = apply(&id, failing, &refused);
    assert!(
        matches!(&result, Err(AppError::InvalidInput(message)) if message.contains("includes all the characters")),
        "{result:?}"
    );
    assert!(!refused.exists());

    check_written(
        replace(
            &id,
            ALPHA,
            RED_TEXT,
            &direct,
            Some(&font),
            alpha.bounds.clone(),
        )
        .unwrap(),
        &direct,
    );
    check_written(apply(&id, edits.clone(), &queued).unwrap(), &queued);
    let direct_id = open(&direct);
    let queued_id = open(&queued);
    assert!(matches!(
        apply(&queued_id, edits, &refused),
        Err(AppError::InvalidInput(message)) if message.contains("revision")
    ));
    assert!(!refused.exists());

    check_outputs(state.clone(), &id, &direct_id, &queued_id);
    let neighbor = dir.join("unicode-direct-neighbor.pdf");
    let direct_bytes = fs::read(&direct).unwrap();
    check_written(
        replace(
            &direct_id,
            "KEEP LOWER",
            "NEIGHBOR EDIT",
            &neighbor,
            None,
            None,
        )
        .unwrap(),
        &neighbor,
    );
    let neighbor_id = open(&neighbor);
    let text = search::extract_page_text(state.clone(), neighbor_id.clone(), 0).unwrap();
    assert!(
        text.contains(RED_TEXT) && text.contains("NEIGHBOR EDIT") && !text.contains("KEEP LOWER")
    );
    assert_eq!(fs::read(&direct).unwrap(), direct_bytes);
    for path in [&direct, &queued] {
        let bytes = fs::read(path).unwrap();
        let selected = path_string(&font);
        assert!(!bytes
            .windows(selected.len())
            .any(|window| window == selected.as_bytes()));
        let pdf = LopdfDocument::load(path).unwrap();
        let embedded: HashSet<_> = pdf
            .objects
            .values()
            .filter_map(|obj| obj.as_dict().ok())
            .filter_map(|dict| dict.get(b"FontFile2").and_then(Object::as_reference).ok())
            .collect();
        assert_eq!(embedded.len(), 1, "replacement font bytes must be shared");
        assert!(!pdf
            .get_object(*embedded.iter().next().unwrap())
            .unwrap()
            .as_stream()
            .unwrap()
            .content
            .is_empty());
    }
    assert_eq!(fs::read(&source).unwrap(), original);
    assert_eq!(fs::read(&font).unwrap(), font_bytes);
    for opened in [id, direct_id, queued_id, neighbor_id] {
        close(opened);
    }
    assert!(
        f64::from(wider_bounds.width) > original_width * 2.,
        "search highlights only {wider_bounds:?} for the wide replacement of the {original_width}-point original"
    );
}

fn check_refused(result: AppResult<edit::DirectTextEditResult>) {
    match result {
        Err(AppError::InvalidInput(_)) => (),
        Ok(result) => assert!(!result.supported && result.output_path.is_none()),
        Err(error) => panic!("unexpected text replacement error: {error}"),
    }
}

fn check_written(result: edit::DirectTextEditResult, path: &Path) {
    assert!(result.supported, "{}", result.reason);
    assert_eq!(result.output_path, Some(path_string(path)));
}

fn text_object<'a>(page: &'a DirectPageObjectInspection, text: &str) -> &'a edit::DirectPageObject {
    page.objects
        .iter()
        .find(|obj| obj.kind == DirectPageObjectKind::Text && obj.label.as_deref() == Some(text))
        .unwrap()
}

fn shape_id(page: &DirectPageObjectInspection) -> String {
    page.objects
        .iter()
        .find(|obj| obj.kind == DirectPageObjectKind::Shape)
        .unwrap()
        .object_id
        .clone()
        .unwrap()
}

fn check_outputs(state: tauri::State<'_, AppState>, original: &str, direct: &str, queued: &str) {
    let text = |id: &str, page| search::extract_page_text(state.clone(), id.into(), page).unwrap();
    let render = |id: &str, page| raster_page(&state, id, page);
    let before = render(original, 0);
    let before_second = render(original, 1);
    let direct_image = render(direct, 0);
    let queued_image = render(queued, 0);
    assert_eq!(render(direct, 1), before_second);
    assert_eq!(text(direct, 1).trim(), CHARLIE);
    for (id, pixels) in [(direct, &direct_image), (queued, &queued_image)] {
        let page = text(id, 0);
        assert!(!page.contains(ALPHA));
        for expected in [RED_TEXT, "KEEP RIGHT", "KEEP LOWER"] {
            assert_eq!(page.matches(expected).count(), 1, "{page:?}");
        }
        for (x, y, width, height) in [(270, 54, 104, 34), (29, 179, 164, 32)] {
            assert_eq!(
                image::imageops::crop_imm(&before, x, y, width, height).to_image(),
                image::imageops::crop_imm(pixels, x, y, width, height).to_image(),
                "neighboring text changed"
            );
        }
        assert_ink_near_baseline(pixels, 78, |[r, g, b]| r > 140 && g < 80 && b < 90);
    }
    assert!(text(direct, 0).contains(BRAVO));
    assert!(!text(queued, 0).contains(BRAVO));
    assert_eq!(text(queued, 0).matches(BLUE_TEXT).count(), 1);
    assert_eq!(text(queued, 1).trim(), SECOND_TEXT);
    assert_ink_near_baseline(&queued_image, 132, |[r, g, b]| r < 95 && g < 100 && b > 135);
    assert_ne!(*before.get_pixel(50, 240), Rgb([255, 255, 255]));
    assert_eq!(before.get_pixel(50, 240), direct_image.get_pixel(50, 240));
    assert_eq!(*queued_image.get_pixel(50, 240), Rgb([255, 255, 255]));

    for (id, page, words, baseline) in [
        (direct, 0, RED_TEXT, 78.),
        (queued, 0, RED_TEXT, 78.),
        (queued, 0, BLUE_TEXT, 132.),
        (queued, 1, SECOND_TEXT, 78.),
    ] {
        let hits = search::search_document(state.clone(), id.into(), words.into(), true).unwrap();
        let [hit] = hits.as_slice() else {
            panic!("expected one search hit for {words}")
        };
        assert_eq!(hit.page_index, page);
        let [b] = hit.bounds.as_slice() else {
            panic!("expected one match for {words}")
        };
        let bottom = 280. - b.y;
        let top = bottom - b.height;
        assert!(
            (34. ..=42.).contains(&b.x)
                && (baseline - 23. ..baseline - 8.).contains(&top)
                && (baseline - 5. ..=baseline + 7.).contains(&bottom),
            "{words} left the original baseline: {b:?}"
        );
    }
}

fn raster_page(state: &tauri::State<'_, AppState>, doc: &str, page: u32) -> RgbImage {
    let result = render::render_page(state.clone(), doc.into(), page, 72.).unwrap();
    let pixels = image::load_from_memory(&decode_standard(&result.data).unwrap())
        .unwrap()
        .to_rgb8();
    assert_eq!(pixels.dimensions(), (380, 280));
    pixels
}

fn assert_ink_near_baseline(image: &RgbImage, baseline: u32, matches: impl Fn([u8; 3]) -> bool) {
    let ink: Vec<_> = image
        .enumerate_pixels()
        .filter(|&(x, y, pixel)| {
            (30..220).contains(&x) && (baseline - 23..baseline + 6).contains(&y) && matches(pixel.0)
        })
        .collect();
    assert!(ink.len() > 35, "replacement lost its text color");
    let l = ink.iter().map(|pixel| pixel.0).min().unwrap();
    let b = ink.iter().map(|pixel| pixel.1).max().unwrap();
    assert!((34..=42).contains(&l) && (baseline - 4..=baseline + 4).contains(&b));
}

fn write_fixture(path: &Path, first: &str, second: &str) {
    let mut pdf = LopdfDocument::with_version("1.5");
    let pages = pdf.new_object_id();
    let font = pdf.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding",
    });
    let resources = pdf.add_object(dictionary! { "Font" => dictionary! { "F1" => font } });
    let mut kids = Vec::new();
    for stream in [first, second] {
        let contents = pdf.add_object(Stream::new(Dictionary::new(), stream.as_bytes().to_vec()));
        kids.push(Object::Reference(pdf.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages, "Resources" => resources,
            "MediaBox" => vec![0.into(), 0.into(), 460.into(), 340.into()],
            "CropBox" => vec![40.into(), 30.into(), 420.into(), 310.into()],
            "Contents" => contents,
        })));
    }
    pdf.objects.insert(
        pages,
        Object::Dictionary(dictionary! { "Type" => "Pages", "Count" => 2, "Kids" => kids }),
    );
    let root = pdf.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
    pdf.trailer.set("Root", root);
    pdf.save(path).unwrap();
}
