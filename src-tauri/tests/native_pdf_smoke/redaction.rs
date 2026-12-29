use super::{path_string, write_form_pdf, write_text_pdf};
use image::{Rgb, RgbImage};
use lopdf::{dictionary, Dictionary, Document, Object, Stream};
use ninehundredpdf_lib::commands::{file, protect, render, search};
use ninehundredpdf_lib::utils::base64::decode_standard;
use ninehundredpdf_lib::AppState;
use std::{fs, path::Path};
use tauri::State;

#[path = "redaction/embedded.rs"]
mod embedded;

// Positions measured from the displayed page's bottom-left corner. The source rectangle
// occupies raw x=50..68, y=45..57 with the visible crop x=30..190, y=20..115.
const ROTATED_RECTS: [(f32, f32, f32, f32); 4] = [
    (20.0, 25.0, 18.0, 12.0),
    (25.0, 122.0, 12.0, 18.0),
    (122.0, 58.0, 18.0, 12.0),
    (58.0, 20.0, 12.0, 18.0),
];

const EXACT_LABEL: &str = "GREENMARK";
const REGEX_LABEL: &str = "PURPLE42";
const UNMARKED_LABEL: &str = "Selectable unmarked page";

pub(super) fn run(state: State<'_, AppState>, temp_dir: &Path) {
    let source = temp_dir.join("redaction-geometry.pdf");
    let output = temp_dir.join("redaction-geometry-copy.pdf");
    write_geometry_pdf(&source);
    let original = fs::read(&source).unwrap();
    let source_doc = file::open_file(state.clone(), path_string(&source), None).unwrap();
    let doc_id = &source_doc.doc_id;

    let mut marks: Vec<_> = ROTATED_RECTS
        .into_iter()
        .enumerate()
        .map(|(page, (x, y, width, height))| protect::RedactionMark {
            page_index: page as u32,
            bounds: protect::RedactionBounds {
                x,
                y,
                width,
                height,
            },
        })
        .collect();
    for (kind, query, ink) in [
        (
            protect::RedactionSearchKind::ExactText,
            EXACT_LABEL,
            green as fn(&Rgb<u8>) -> bool,
        ),
        (
            protect::RedactionSearchKind::CustomRegex,
            r"PURPLE\d+",
            purple,
        ),
    ] {
        let hits = protect::search_redaction_targets(
            state.clone(),
            doc_id.clone(),
            kind,
            query.into(),
            true,
        )
        .unwrap();
        assert_eq!(hits.len(), 4);
        for (page, hit) in hits.into_iter().enumerate() {
            assert_eq!(hit.page_index, page as u32);
            let image = render_rgb(state.clone(), doc_id, hit.page_index);
            let [left, top, right, bottom] = pixel_bounds(&image, ink).unwrap();
            let bounds = &hit.bounds;
            // The displayed selection must cover the glyph ink in the source, allowing
            // one device pixel of rounding for the raster at 72 DPI.
            let image_height = image.height() as f32;
            assert!(bounds.x <= left as f32 + 1.0, "{bounds:?}");
            assert!(bounds.x + bounds.width >= right as f32 - 1.0, "{bounds:?}");
            assert!(
                image_height - bounds.y - bounds.height <= top as f32 + 1.0,
                "{bounds:?}"
            );
            assert!(image_height - bounds.y >= bottom as f32 - 1.0, "{bounds:?}");
            marks.push(protect::RedactionMark {
                page_index: hit.page_index,
                bounds: hit.bounds,
            });
        }
    }

    let source_alias = temp_dir.join("redaction-source-alias.pdf");
    fs::hard_link(&source, &source_alias).unwrap();
    #[cfg(unix)]
    let source_symlink = {
        let path = temp_dir.join("redaction-source-symlink.pdf");
        std::os::unix::fs::symlink(&source, &path).unwrap();
        path
    };
    let other = temp_dir.join("redaction-other-open.pdf");
    write_text_pdf(&other, &["Separate open document"]);
    let other_before = fs::read(&other).unwrap();
    let other_doc = file::open_file(state.clone(), path_string(&other), None).unwrap();
    let other_alias = temp_dir.join("redaction-other-open-alias.pdf");
    fs::hard_link(&other, &other_alias).unwrap();
    for path in [&source, &source_alias, &other, &other_alias] {
        assert_refused(state.clone(), doc_id, marks.clone(), path);
    }
    #[cfg(unix)]
    assert_refused(state.clone(), doc_id, marks.clone(), &source_symlink);
    assert_eq!(fs::read(&source).unwrap(), original);
    assert_eq!(fs::read(&source_alias).unwrap(), original);
    assert_eq!(fs::read(&other).unwrap(), other_before);
    assert_eq!(fs::read(&other_alias).unwrap(), other_before);
    file::close_document(state.clone(), other_doc.doc_id).unwrap();

    fs::write(&output, b"Existing destination bytes").unwrap();
    let mut out_of_bounds = marks[0].clone();
    out_of_bounds.bounds.x = 9999.0;
    assert!(protect::apply_redactions(
        state.clone(),
        doc_id.clone(),
        vec![out_of_bounds],
        path_string(&output),
    )
    .is_err());
    assert_eq!(fs::read(&output).unwrap(), b"Existing destination bytes");
    let result =
        protect::apply_redactions(state.clone(), doc_id.clone(), marks, path_string(&output))
            .unwrap();
    assert_eq!(result.redaction_count, 12);
    assert_eq!(result.rasterized_page_count, 4);
    assert_eq!(fs::read(&source).unwrap(), original);

    let copy_doc = file::open_file(state.clone(), path_string(&output), None).unwrap();
    for (page, (x, y, width, height)) in ROTATED_RECTS.into_iter().enumerate() {
        let page_index = page as u32;
        let before = render_rgb(state.clone(), doc_id, page_index);
        let after = render_rgb(state.clone(), &copy_doc.doc_id, page_index);
        assert_eq!(before.dimensions(), after.dimensions());
        assert_eq!(
            before.dimensions(),
            if page % 2 == 0 { (160, 95) } else { (95, 160) }
        );
        let red_box = [
            x as u32,
            before.height() - (y + height) as u32,
            (x + width) as u32,
            before.height() - y as u32,
        ];
        assert_eq!(pixel_bounds(&before, red), Some(red_box));
        assert_eq!(pixel_bounds(&after, red), None, "page {page_index}");
        assert_eq!(pixel_bounds(&after, green), None, "page {page_index}");
        assert_eq!(pixel_bounds(&after, purple), None, "page {page_index}");
        assert_eq!(
            after.get_pixel((red_box[0] + red_box[2]) / 2, (red_box[1] + red_box[3]) / 2),
            &Rgb([0, 0, 0])
        );
        for (before_edge, after_edge) in pixel_bounds(&before, blue)
            .unwrap()
            .into_iter()
            .zip(pixel_bounds(&after, blue).unwrap())
        {
            assert!(before_edge.abs_diff(after_edge) <= 1, "page {page_index}");
        }
        assert!(
            search::extract_page_text(state.clone(), copy_doc.doc_id.clone(), page_index)
                .unwrap()
                .trim()
                .is_empty()
        );
    }
    assert!(
        search::extract_page_text(state.clone(), copy_doc.doc_id.clone(), 4)
            .unwrap()
            .contains(UNMARKED_LABEL)
    );
    assert_eq!(
        protect::search_redaction_targets(
            state.clone(),
            doc_id.clone(),
            protect::RedactionSearchKind::ExactText,
            EXACT_LABEL.into(),
            true,
        )
        .unwrap()
        .len(),
        4
    );
    let saved_copy = temp_dir.join("redaction-copy-saved-again.pdf");
    file::save_file(
        state.clone(),
        copy_doc.doc_id.clone(),
        path_string(&saved_copy),
    )
    .unwrap();
    let reopened_copy = file::open_file(state.clone(), path_string(&saved_copy), None).unwrap();
    assert_eq!(
        pixel_bounds(&render_rgb(state.clone(), &reopened_copy.doc_id, 1), red),
        None
    );
    file::close_document(state.clone(), reopened_copy.doc_id).unwrap();
    file::close_document(state.clone(), copy_doc.doc_id).unwrap();
    refuse_changed_source(state.clone(), temp_dir, doc_id, &source, &output);
    file::close_document(state.clone(), source_doc.doc_id).unwrap();
    refuse_unsupported_sources(state.clone(), temp_dir, &source_alias);
    refuse_attachments(state.clone(), temp_dir);
    remove_outline_titles(state.clone(), temp_dir);
    inherited_and_shared_artwork(state.clone(), temp_dir);
    refuse_shared_shading_and_glyph_programs(state, temp_dir);
}

fn inherited_and_shared_artwork(state: State<'_, AppState>, temp_dir: &Path) {
    let source = temp_dir.join("redaction-inherited-artwork.pdf");
    let shared_source = temp_dir.join("redaction-shared-artwork.pdf");
    let shared_annotation = temp_dir.join("redaction-shared-appearance.pdf");
    let output = temp_dir.join("redaction-artwork-destination.pdf");
    write_text_pdf(&source, &["Artwork on page one", UNMARKED_LABEL]);
    let mut pdf = Document::load(&source).unwrap();
    let first_page = pdf.get_pages()[&1];
    let second_page = pdf.get_pages()[&2];
    let page_tree = pdf
        .get_dictionary(first_page)
        .unwrap()
        .get(b"Parent")
        .unwrap()
        .as_reference()
        .unwrap();
    let image = pdf.add_object(Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Image",
            "Width" => 2, "Height" => 2, "ColorSpace" => "DeviceRGB",
            "BitsPerComponent" => 8,
        },
        [255, 0, 0].repeat(4),
    ));
    let form = pdf.add_object(Stream::new(
        dictionary! {
            "Type" => "XObject", "Subtype" => "Form",
            "BBox" => vec![0.into(), 0.into(), 1.into(), 1.into()],
            "Resources" => dictionary! { "XObject" => dictionary! { "Picture" => image } },
        },
        b"/Picture Do".to_vec(),
    ));
    let original_contents = pdf.get_page_contents(first_page)[0];
    let artwork = pdf.add_object(Stream::new(
        Dictionary::new(),
        b"q 24 0 0 12 72 300 cm /Artwork Do Q".to_vec(),
    ));
    let page = pdf.get_dictionary_mut(first_page).unwrap();
    let mut inherited = page
        .remove(b"Resources")
        .unwrap()
        .as_dict()
        .unwrap()
        .clone();
    inherited.set("XObject", dictionary! { "Artwork" => form });
    page.set(
        "Contents",
        vec![
            Object::Reference(original_contents),
            Object::Reference(artwork),
        ],
    );
    pdf.get_dictionary_mut(page_tree)
        .unwrap()
        .set("Resources", inherited);
    pdf.save(&source).unwrap();
    let original = fs::read(&source).unwrap();

    let opened = file::open_file(state.clone(), path_string(&source), None).unwrap();
    assert!(pixel_bounds(&render_rgb(state.clone(), &opened.doc_id, 0), red).is_some());
    protect::apply_redactions(
        state.clone(),
        opened.doc_id.clone(),
        vec![mark_at(72.0, 300.0)],
        path_string(&output),
    )
    .unwrap();
    assert_eq!(fs::read(&source).unwrap(), original);
    file::close_document(state.clone(), opened.doc_id).unwrap();

    // Both pages shared the original Helvetica font. The artwork was unique
    // to the marked page, so the shared font must not prevent redaction.
    let copy = Document::load(&output).unwrap();
    for replaced in [original_contents, artwork, form, image] {
        assert!(copy.get_object(replaced).is_err());
    }
    let reopened = file::open_file(state.clone(), path_string(&output), None).unwrap();
    assert!(pixel_bounds(&render_rgb(state.clone(), &reopened.doc_id, 0), red).is_none());
    assert!(
        search::extract_page_text(state.clone(), reopened.doc_id.clone(), 1)
            .unwrap()
            .contains(UNMARKED_LABEL)
    );
    file::close_document(state.clone(), reopened.doc_id).unwrap();

    // The second page now references the original artwork through its effective
    // resources, so the writer cannot guarantee removal while keeping that page.
    pdf.get_dictionary_mut(second_page)
        .unwrap()
        .remove(b"Resources");
    pdf.save(&shared_source).unwrap();

    // Keep the Form only as annotation appearance data. The pages have distinct
    // annotation objects but still share the underlying artwork stream.
    pdf.get_dictionary_mut(page_tree)
        .unwrap()
        .get_mut(b"Resources")
        .unwrap()
        .as_dict_mut()
        .unwrap()
        .remove(b"XObject");
    pdf.get_dictionary_mut(first_page)
        .unwrap()
        .set("Contents", original_contents);
    for page_id in [first_page, second_page] {
        let annotation = pdf.add_object(dictionary! {
            "Type" => "Annot", "Subtype" => "Square",
            "Rect" => vec![72.into(), 300.into(), 96.into(), 312.into()],
            "F" => 4,
            "AP" => dictionary! { "N" => form },
        });
        pdf.get_dictionary_mut(page_id)
            .unwrap()
            .set("Annots", vec![Object::Reference(annotation)]);
    }
    pdf.save(&shared_annotation).unwrap();

    let existing = fs::read(&output).unwrap();
    for source in [shared_source, shared_annotation] {
        let shared_original = fs::read(&source).unwrap();
        let opened = file::open_file(state.clone(), path_string(&source), None).unwrap();
        assert!(pixel_bounds(&render_rgb(state.clone(), &opened.doc_id, 0), red).is_some());
        let error = protect::apply_redactions(
            state.clone(),
            opened.doc_id.clone(),
            vec![mark_at(72.0, 300.0)],
            path_string(&output),
        )
        .expect_err("the output would retain the original artwork");
        assert!(
            error
                .to_string()
                .contains("shared with another retained page or object"),
            "{error}"
        );
        assert_eq!(fs::read(source).unwrap(), shared_original);
        assert_eq!(fs::read(&output).unwrap(), existing);
        file::close_document(state.clone(), opened.doc_id).unwrap();
    }
}

fn refuse_shared_shading_and_glyph_programs(state: State<'_, AppState>, temp_dir: &Path) {
    let source = temp_dir.join("redaction-streamed-artwork.pdf");
    let output = temp_dir.join("redaction-streamed-artwork-destination.pdf");
    write_text_pdf(&source, &["Page one", UNMARKED_LABEL]);
    let mut pdf = Document::load(&source).unwrap();

    // A solid red triangle represented by a free-form Gouraud mesh.
    let shading = pdf.add_object(Stream::new(
        dictionary! {
            "ShadingType" => 4, "ColorSpace" => "DeviceRGB",
            "BitsPerCoordinate" => 8, "BitsPerComponent" => 8, "BitsPerFlag" => 8,
            "Decode" => vec![72.into(), 96.into(), 300.into(), 324.into(),
                             0.into(), 1.into(), 0.into(), 1.into(), 0.into(), 1.into()],
        },
        vec![
            0, 0, 0, 255, 0, 0, 0, 255, 0, 255, 0, 0, 0, 0, 255, 255, 0, 0,
        ],
    ));
    let sampled_colors = pdf.add_object(Stream::new(
        dictionary! {
            "FunctionType" => 0, "BitsPerSample" => 8,
            "Domain" => vec![0.into(), 1.into()],
            "Range" => vec![0.into(), 1.into(), 0.into(), 1.into(), 0.into(), 1.into()],
            "Size" => vec![Object::Integer(2)],
        },
        vec![255, 0, 0, 0, 0, 255],
    ));
    let axial_shading = dictionary! {
        "ShadingType" => 2, "ColorSpace" => "DeviceRGB",
        "Coords" => vec![72.into(), 300.into(), 96.into(), 300.into()],
        "BBox" => vec![72.into(), 300.into(), 96.into(), 324.into()],
        "Function" => sampled_colors,
    };
    // This indirect shading has no indirect function objects to trigger refusal.
    let mut analytic_shading = axial_shading.clone();
    analytic_shading.set(
        "Function",
        dictionary! {
            "FunctionType" => 2, "N" => 1,
            "Domain" => vec![0.into(), 1.into()],
            "C0" => vec![1.into(), 0.into(), 0.into()],
            "C1" => vec![0.into(), 0.into(), 1.into()],
        },
    );
    let analytic_shading = pdf.add_object(analytic_shading);
    let glyph = pdf.add_object(Stream::new(
        Dictionary::new(),
        b"1000 0 0 0 1000 1000 d1 0 0 1000 1000 re f".to_vec(),
    ));
    let glyphs = pdf.add_object(dictionary! { "A" => glyph });
    let font = pdf.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type3",
        "FontBBox" => vec![0.into(), 0.into(), 1000.into(), 1000.into()],
        "FontMatrix" => vec![Object::Real(0.001), 0.into(), 0.into(), Object::Real(0.001), 0.into(), 0.into()],
        "CharProcs" => glyphs,
        "Encoding" => dictionary! { "Type" => "Encoding", "Differences" => vec![65.into(), Object::Name(b"A".to_vec())] },
        "FirstChar" => 65, "LastChar" => 65, "Widths" => vec![Object::Integer(1000)],
        "Resources" => Dictionary::new(),
    });

    let sentinel = b"Existing destination bytes";
    fs::write(&output, sentinel).unwrap();
    for (name, resources, operators) in [
        (
            "mesh",
            dictionary! { "Shading" => dictionary! { "Artwork" => shading } },
            "/Artwork sh",
        ),
        (
            "sampled-axial",
            dictionary! { "Shading" => dictionary! { "Artwork" => axial_shading } },
            "/Artwork sh",
        ),
        (
            "analytic-axial",
            dictionary! { "Shading" => dictionary! { "Artwork" => analytic_shading } },
            "/Artwork sh",
        ),
        (
            "glyph",
            dictionary! { "Font" => dictionary! { "Artwork" => font } },
            "1 0 0 rg BT /Artwork 24 Tf 72 300 Td (A) Tj ET",
        ),
    ] {
        let destination_source = temp_dir.join(format!("redaction-shared-{name}.pdf"));
        for page_id in pdf.get_pages().into_values() {
            let content = pdf.add_object(Stream::new(
                Dictionary::new(),
                operators.as_bytes().to_vec(),
            ));
            let page = pdf.get_dictionary_mut(page_id).unwrap();
            page.set("Resources", resources.clone());
            page.set("Contents", content);
        }
        pdf.save(&destination_source).unwrap();

        let original = fs::read(&destination_source).unwrap();
        let opened =
            file::open_file(state.clone(), path_string(&destination_source), None).unwrap();
        assert!(
            pixel_bounds(&render_rgb(state.clone(), &opened.doc_id, 0), red).is_some(),
            "the {name} must paint the source page"
        );
        let error = protect::apply_redactions(
            state.clone(),
            opened.doc_id.clone(),
            vec![mark_at(72.0, 300.0)],
            path_string(&output),
        )
        .expect_err("the output would retain the original artwork");
        assert!(
            error
                .to_string()
                .contains("shared with another retained page or object"),
            "{name}: {error}"
        );
        assert_eq!(fs::read(&destination_source).unwrap(), original);
        assert_eq!(fs::read(&output).unwrap(), sentinel);
        file::close_document(state.clone(), opened.doc_id).unwrap();
    }
}

fn refuse_attachments(state: State<'_, AppState>, temp_dir: &Path) {
    let ordinary_pdf = temp_dir.join("redaction-attachment-base.pdf");
    let output = temp_dir.join("redaction-attachment-destination.pdf");
    write_text_pdf(
        &ordinary_pdf,
        &["Marked page example", "Unmarked page example"],
    );
    write_text_pdf(&output, &["Existing destination example"]);
    let existing = fs::read(&output).unwrap();

    for location in [
        "names",
        "catalog-af",
        "page-af",
        "annotation",
        "embedded-action",
    ] {
        let source = temp_dir.join(format!("redaction-attachment-{location}.pdf"));
        let mut pdf = Document::load(&ordinary_pdf).unwrap();
        let embedded = pdf.add_object(Stream::new(
            dictionary! { "Type" => "EmbeddedFile", "Subtype" => "text/plain" },
            b"Example attachment text".to_vec(),
        ));
        let specification = pdf.add_object(dictionary! {
            "Type" => "Filespec",
            "F" => Object::string_literal("example.txt"),
            "UF" => Object::string_literal("example.txt"),
            "AFRelationship" => "Data",
            "EF" => dictionary! { "F" => embedded },
        });
        let unmarked_page = pdf.get_pages()[&2];
        match location {
            "names" => {
                let leaf = pdf.add_object(dictionary! {
                    "Names" => vec![Object::string_literal("example.txt"), specification.into()],
                    "Limits" => vec![Object::string_literal("example.txt"), Object::string_literal("example.txt")],
                });
                let tree = pdf.add_object(dictionary! { "Kids" => vec![Object::Reference(leaf)] });
                let names = pdf.add_object(dictionary! { "EmbeddedFiles" => tree });
                pdf.catalog_mut().unwrap().set("Names", names);
            }
            "catalog-af" => {
                pdf.catalog_mut()
                    .unwrap()
                    .set("AF", vec![Object::Reference(specification)]);
            }
            "page-af" => {
                let associated = pdf.add_object(vec![Object::Reference(specification)]);
                pdf.get_object_mut(unmarked_page)
                    .unwrap()
                    .as_dict_mut()
                    .unwrap()
                    .set("AF", associated);
            }
            "annotation" => {
                let annotation = pdf.add_object(dictionary! {
                    "Type" => "Annot",
                    "Subtype" => "FileAttachment",
                    "Rect" => vec![72.into(), 680.into(), 84.into(), 692.into()],
                    "FS" => specification,
                });
                pdf.get_object_mut(unmarked_page)
                    .unwrap()
                    .as_dict_mut()
                    .unwrap()
                    .set("Annots", vec![Object::Reference(annotation)]);
            }
            "embedded-action" => {
                let action = pdf.add_object(dictionary! {
                    "S" => "GoToE",
                    "F" => specification,
                    "D" => vec![0.into(), Object::Name(b"Fit".to_vec())],
                });
                pdf.catalog_mut().unwrap().set("OpenAction", action);
            }
            _ => unreachable!(),
        }
        if location == "names" {
            pdf.save_modern(&mut fs::File::create(&source).unwrap())
                .unwrap();
        } else {
            pdf.save(&source).unwrap();
        }
        let original = fs::read(&source).unwrap();
        let opened = file::open_file(state.clone(), path_string(&source), None).unwrap();
        let error = protect::apply_redactions(
            state.clone(),
            opened.doc_id.clone(),
            vec![mark_at(72.0, 715.0)],
            path_string(&output),
        )
        .expect_err("attachment-bearing redaction copies must be refused");
        assert!(
            error.to_string().contains("attachments"),
            "{location}: {error}"
        );
        assert_eq!(fs::read(&source).unwrap(), original);
        assert_eq!(fs::read(&output).unwrap(), existing);
        file::close_document(state.clone(), opened.doc_id).unwrap();
    }
}

fn remove_outline_titles(state: State<'_, AppState>, temp_dir: &Path) {
    const TITLE: &str = "Example outline title";
    let source = temp_dir.join("redaction-with-outline.pdf");
    let output = temp_dir.join("redaction-without-outline.pdf");
    write_text_pdf(&source, &[TITLE, UNMARKED_LABEL]);
    let mut pdf = Document::load(&source).unwrap();
    let first_page = pdf.get_pages()[&1];
    let second_page = pdf.get_pages()[&2];
    let fonts = pdf
        .get_dictionary_mut(second_page)
        .unwrap()
        .get_mut(b"Resources")
        .unwrap()
        .as_dict_mut()
        .unwrap()
        .get_mut(b"Font")
        .unwrap()
        .as_dict_mut()
        .unwrap();
    let font = fonts.get(b"F1").unwrap().clone();
    fonts.set("AF", font.clone());
    fonts.set("FS", font);
    let outline = pdf.new_object_id();
    let item = pdf.add_object(dictionary! {
        "Title" => Object::string_literal(TITLE),
        "Parent" => outline,
        "Dest" => vec![first_page.into(), Object::Name(b"Fit".to_vec())],
    });
    pdf.objects.insert(
        outline,
        Object::Dictionary(dictionary! {
            "Type" => "Outlines", "First" => item, "Last" => item, "Count" => 1,
        }),
    );
    let named_destinations = pdf.add_object(dictionary! {
        "Names" => vec![
            Object::string_literal("unmarked-page"),
            Object::Array(vec![second_page.into(), Object::Name(b"Fit".to_vec())]),
        ],
    });
    let names = pdf.add_object(dictionary! { "Dests" => named_destinations });
    let catalog = pdf.catalog_mut().unwrap();
    catalog.set("Outlines", outline);
    catalog.set("PageMode", "UseOutlines");
    catalog.set("Names", names);
    pdf.save(&source).unwrap();
    let original = fs::read(&source).unwrap();
    let opened = file::open_file(state.clone(), path_string(&source), None).unwrap();
    let targets = protect::search_redaction_targets(
        state.clone(),
        opened.doc_id.clone(),
        protect::RedactionSearchKind::ExactText,
        TITLE.into(),
        true,
    )
    .unwrap();
    assert_eq!(targets.len(), 1);
    protect::apply_redactions(
        state.clone(),
        opened.doc_id.clone(),
        vec![protect::RedactionMark {
            page_index: targets[0].page_index,
            bounds: targets[0].bounds.clone(),
        }],
        path_string(&output),
    )
    .unwrap();
    assert_eq!(fs::read(&source).unwrap(), original);

    let copy = Document::load(&output).unwrap();
    assert!(!copy.catalog().unwrap().has(b"Outlines"));
    assert!(!copy.catalog().unwrap().has(b"PageMode"));
    assert!(copy.get_object(outline).is_err());
    assert!(copy.get_object(item).is_err());
    assert!(copy.get_dictionary(names).unwrap().has(b"Dests"));
    let reopened = file::open_file(state.clone(), path_string(&output), None).unwrap();
    assert!(
        search::extract_page_text(state.clone(), reopened.doc_id.clone(), 0)
            .unwrap()
            .trim()
            .is_empty()
    );
    assert!(
        search::extract_page_text(state.clone(), reopened.doc_id.clone(), 1)
            .unwrap()
            .contains(UNMARKED_LABEL)
    );
    file::close_document(state.clone(), reopened.doc_id).unwrap();
    file::close_document(state, opened.doc_id).unwrap();
}

fn refuse_changed_source(
    state: State<'_, AppState>,
    temp_dir: &Path,
    doc_id: &str,
    source: &Path,
    output: &Path,
) {
    let replacement = temp_dir.join("redaction-external-replacement.pdf");
    // Keep the same five-page layout so a mismatch cannot be caught by page count alone.
    write_text_pdf(&replacement, &["Externally replaced PDF"; 5]);
    let replacement_bytes = fs::read(&replacement).unwrap();
    let output_bytes = fs::read(output).unwrap();
    fs::rename(replacement, source).unwrap();

    let error = protect::apply_redactions(
        state,
        doc_id.to_owned(),
        vec![mark_at(20.0, 25.0)],
        path_string(output),
    )
    .expect_err("marks from a stale document must not be used on updated bytes");
    assert!(error.to_string().contains("changed on disk"), "{error}");
    assert_eq!(fs::read(source).unwrap(), replacement_bytes);
    assert_eq!(fs::read(output).unwrap(), output_bytes);
}

fn refuse_unsupported_sources(state: State<'_, AppState>, temp_dir: &Path, geometry_pdf: &Path) {
    let forms_source = temp_dir.join("redaction-forms.pdf");
    write_form_pdf(&forms_source);
    let tagged_source = temp_dir.join("redaction-tagged.pdf");
    let mut tagged = Document::load(geometry_pdf).unwrap();
    let first_page = tagged.get_pages()[&1];
    let structure_root = tagged.new_object_id();
    let element = tagged.add_object(dictionary! {
        "Type" => "StructElem",
        "S" => "Figure",
        "P" => structure_root,
        "Pg" => first_page,
        "Alt" => Object::string_literal("Example red figure"),
        "ActualText" => Object::string_literal("Example representation"),
        "K" => 0,
    });
    tagged.objects.insert(
        structure_root,
        Object::Dictionary(dictionary! {
            "Type" => "StructTreeRoot", "K" => element,
        }),
    );
    tagged
        .catalog_mut()
        .unwrap()
        .set("StructTreeRoot", structure_root);
    tagged.save(&tagged_source).unwrap();
    let encrypted_source = temp_dir.join("redaction-encrypted.pdf");
    fs::write(
        &encrypted_source,
        include_bytes!("../../../tests/fixtures/encrypted-save.pdf"),
    )
    .unwrap();
    let output = temp_dir.join("redaction-unsupported-out.pdf");
    fs::write(&output, b"Existing destination bytes").unwrap();

    for (source, mark, password, reason) in [
        (
            &forms_source,
            mark_at(72.0, 650.0),
            None,
            "interactive forms or accessibility tags",
        ),
        (
            &tagged_source,
            mark_at(20.0, 25.0),
            None,
            "interactive forms or accessibility tags",
        ),
        (
            &encrypted_source,
            mark_at(20.0, 25.0),
            Some("test-user".into()),
            "encrypted PDFs",
        ),
    ] {
        let before = fs::read(source).unwrap();
        let opened = file::open_file(state.clone(), path_string(source), password).unwrap();
        let result = protect::apply_redactions(
            state.clone(),
            opened.doc_id.clone(),
            vec![mark],
            path_string(&output),
        );
        let error = result.expect_err("support error must occur before export");
        assert!(error.to_string().contains(reason), "{error}");
        assert_eq!(fs::read(source).unwrap(), before);
        assert_eq!(fs::read(&output).unwrap(), b"Existing destination bytes");
        file::close_document(state.clone(), opened.doc_id).unwrap();
    }
}

fn mark_at(x: f32, y: f32) -> protect::RedactionMark {
    protect::RedactionMark {
        page_index: 0,
        bounds: protect::RedactionBounds {
            x,
            y,
            width: 30.0,
            height: 15.0,
        },
    }
}

fn assert_refused(
    state: State<'_, AppState>,
    doc_id: &str,
    marks: Vec<protect::RedactionMark>,
    path: &Path,
) {
    let error = protect::apply_redactions(state, doc_id.to_owned(), marks, path_string(path))
        .expect_err("redaction must refuse a destination alias");
    assert!(error.to_string().contains("choose a different"), "{error}");
}

fn render_rgb(state: State<'_, AppState>, doc_id: &str, page: u32) -> RgbImage {
    let rendered = render::render_page(state, doc_id.to_owned(), page, 72.0).unwrap();
    image::load_from_memory(&decode_standard(&rendered.data).unwrap())
        .unwrap()
        .into_rgb8()
}

fn pixel_bounds(image: &RgbImage, matches: fn(&Rgb<u8>) -> bool) -> Option<[u32; 4]> {
    let mut bounds = [image.width(), image.height(), 0, 0];
    for (x, y, _) in image
        .enumerate_pixels()
        .filter(|(_, _, pixel)| matches(pixel))
    {
        bounds = [
            bounds[0].min(x),
            bounds[1].min(y),
            bounds[2].max(x + 1),
            bounds[3].max(y + 1),
        ];
    }
    (bounds[0] < bounds[2]).then_some(bounds)
}

fn red(Rgb([r, g, b]): &Rgb<u8>) -> bool {
    *r > 190 && *g < 40 && *b < 40
}

fn blue(Rgb([r, g, b]): &Rgb<u8>) -> bool {
    *r < 40 && *g < 40 && *b > 190
}

fn green(Rgb([r, g, b]): &Rgb<u8>) -> bool {
    *r < 65 && *g > 175 && *b < 65
}

fn purple(Rgb([r, g, b]): &Rgb<u8>) -> bool {
    *r > 175 && *g < 65 && *b > 175
}

fn write_geometry_pdf(path: &Path) {
    let mut pdf = Document::with_version("1.5");
    let root = pdf.new_object_id();
    let font = pdf.add_object(
        dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" },
    );
    let mut kids = Vec::new();
    for (page_index, rotation) in [Some(0), Some(90), Some(180), None, Some(0)]
        .into_iter()
        .enumerate()
    {
        let content = if page_index < 4 {
            format!("1 0 0 rg 50 45 18 12 re f\n0 0 1 rg 130 72 15 14 re f\n0 1 0 rg BT /F1 14 Tf 74 42 Td ({EXACT_LABEL}) Tj ET\n1 0 1 rg BT /F1 14 Tf 68 90 Td ({REGEX_LABEL}) Tj ET")
        } else {
            format!("0 0 0 rg BT /F1 10 Tf 44 55 Td ({UNMARKED_LABEL}) Tj ET")
        };
        let stream = pdf.add_object(Stream::new(Dictionary::new(), content.into_bytes()));
        let mut page = dictionary! { "Type" => "Page", "Parent" => root, "Contents" => stream };
        if let Some(rotation) = rotation {
            page.set("Rotate", rotation);
        }
        kids.push(Object::Reference(pdf.add_object(page)));
    }
    let crop = pdf.add_object(vec![30.into(), 20.into(), 190.into(), 115.into()]);
    pdf.objects.insert(
        root,
        Object::Dictionary(dictionary! {
            "Type" => "Pages",
            "Count" => kids.len() as i64,
            "Kids" => kids,
            "Rotate" => 270,
            "MediaBox" => vec![0.into(), 0.into(), 220.into(), 130.into()],
            "CropBox" => crop,
            "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } },
        }),
    );
    let catalog = pdf.add_object(dictionary! { "Type" => "Catalog", "Pages" => root });
    pdf.trailer.set("Root", catalog);
    pdf.save(path).unwrap();
}
