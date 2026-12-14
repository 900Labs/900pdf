//! Merge a single Tesseract text-only page without importing its page tree,
//! document metadata, or bitmap. Existing page artwork remains in place.
use std::collections::HashSet;

use lopdf::content::{Content, Operation};
use lopdf::{dictionary, Dictionary, Document, Error, Object, ObjectId, Result, Stream};
use pdfium_render::prelude::PdfMatrix;

use super::AppError;

pub(super) fn pdf_error(error: Error) -> AppError {
    AppError::PdfEngine(format!("Could not prepare searchable PDF: {error}"))
}

fn invalid_layer() -> Error {
    Error::InvalidStream("Expected an invisible Tesseract text layer".into())
}

pub(super) fn insert(
    document: &mut Document,
    page: ObjectId,
    display: PdfMatrix,
    mut layer: Document,
    shared_font: &mut Option<ObjectId>,
) -> Result<bool> {
    let ids = layer.page_iter().take(2).collect::<Vec<_>>();
    let &[layer_page] = ids.as_slice() else {
        return Err(invalid_layer());
    };
    let layer_dict = layer.get_dictionary(layer_page)?;
    let [left, bottom, right, top] = layer_dict.get(b"MediaBox")?.as_array()?.as_slice() else {
        return Err(invalid_layer());
    };
    let (width, height) = (right.as_float()?, top.as_float()?);
    if left.as_float()? != 0.
        || bottom.as_float()? != 0.
        || !width.is_finite()
        || !height.is_finite()
        || width <= 0.
        || height <= 0.
    {
        return Err(invalid_layer());
    }

    let mut resources = page_resources(document, page)?;
    let mut fonts = if resources.has(b"Font") {
        resources.get_deref(b"Font", document)?.as_dict()?.clone()
    } else {
        Dictionary::new()
    };
    let mut name = "OCR".to_string();
    let mut suffix = 0;
    while fonts.has(name.as_bytes()) {
        suffix += 1;
        name = format!("OCR{suffix}");
    }

    // Map Tesseract's MediaBox (which includes raster rounding) through
    // PDFium's actual display transform, including inherited crop and rotation.
    let scale = [
        display.a() / width,
        display.b() / width,
        display.c() / height,
        display.d() / height,
        display.e(),
        display.f(),
    ];
    let bytes = layer.get_page_content_with_limit(layer_page, 8 * 1024 * 1024)?;
    let Some(content) = invisible_content(&bytes, &name, scale)? else {
        return Ok(false);
    };

    let font_id = match *shared_font {
        Some(id) => id,
        None => {
            let fonts = layer_dict
                .get_deref(b"Resources", &layer)?
                .as_dict()?
                .get_deref(b"Font", &layer)?
                .as_dict()?;
            let font_id = fonts
                .iter()
                .next()
                .ok_or_else(invalid_layer)?
                .1
                .as_reference()?;
            let font = layer.get_dictionary(font_id)?;
            if fonts.len() != 1
                || font.get(b"BaseFont")?.as_name()? != b"GlyphLessFont"
                || font.get(b"Encoding")?.as_name()? != b"Identity-H"
                || !font.has(b"ToUnicode")
            {
                return Err(invalid_layer());
            }
            // Tesseract uses one identity-mapped Unicode font for all pages.
            // Retain only its dependency graph and give each object a fresh ID.
            layer.trailer = dictionary! { "Font" => font_id };
            layer.prune_objects();
            layer.renumber_objects_with(document.max_id + 1);
            let id = layer.trailer.get(b"Font")?.as_reference()?;
            document.max_id = layer.max_id;
            document.objects.extend(layer.objects);
            *shared_font = Some(id);
            id
        }
    };
    fonts.set(name, font_id);
    resources.set("Font", fonts);

    // Prepend and isolate graphics state. Appending after the source stream
    // could leave the text transformed or clipped by its final graphics state.
    let mut stream = Stream::new(Dictionary::new(), content);
    stream.compress()?;
    let mut contents = vec![Object::Reference(document.add_object(stream))];
    contents.extend(
        document
            .get_page_contents(page)
            .into_iter()
            .map(Object::Reference),
    );
    let page = document.get_dictionary_mut(page)?;
    page.set("Contents", contents);
    page.set("Resources", resources);
    Ok(true)
}

fn page_resources(document: &Document, mut page: ObjectId) -> Result<Dictionary> {
    let mut visited = HashSet::new();
    loop {
        if !visited.insert(page) {
            return Err(Error::ReferenceCycle(page));
        }
        let dict = document.get_dictionary(page)?;
        if dict.has(b"Resources") {
            let resources = dict.get_deref(b"Resources", document)?;
            if !matches!(resources, Object::Null) {
                return resources.as_dict().cloned();
            }
        }
        if !dict.has(b"Parent") {
            return Ok(Dictionary::new());
        }
        page = dict.get(b"Parent")?.as_reference()?;
    }
}

fn invisible_content(bytes: &[u8], name: &str, scale: [f32; 6]) -> Result<Option<Vec<u8>>> {
    let mut operations = vec![
        Operation::new("q", vec![]),
        Operation::new("cm", scale.into_iter().map(Object::from).collect()),
    ];
    let mut text = false;
    for mut operation in Content::decode_strict(bytes)?.operations {
        match operation.operator.as_str() {
            // Tesseract emits an empty image transform even in text-only mode.
            "q" | "cm" | "Q" => continue,
            "BT" => {
                operations.push(operation);
                operations.push(Operation::new("Tr", vec![3.into()]));
                continue;
            }
            "Tr" => continue,
            "Tf" if operation.operands.len() == 2 => {
                operation.operands[0] = name.into();
            }
            "ET" | "Tm" | "Td" | "Tz" => (),
            "Tj" | "TJ" => text = true,
            _ => return Err(invalid_layer()),
        }
        operations.push(operation);
    }
    if !text {
        return Ok(None);
    }
    operations.push(Operation::new("Q", vec![]));
    let mut content = Content { operations }.encode()?;
    content.push(b'\n');
    Ok(Some(content))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn imports_unicode_without_changing_shared_resources_or_existing_content() -> Result<()> {
        let mut source = Document::new();
        let fonts = source.add_object(dictionary! { "OCR" => "Original" });
        let parent = source.add_object(dictionary! {
            "Resources" => dictionary! { "Font" => fonts, "XObject" => dictionary! { "Scan" => "OriginalImage" } }
        });
        let scan = source.add_object(Stream::new(Dictionary::new(), b"/Scan Do".to_vec()));
        let contents = source.add_object(vec![Object::Reference(scan)]);
        let page = source.add_object(dictionary! { "Parent" => parent, "Contents" => contents });

        let mut layer = Document::new();
        let cmap = layer.add_object(Stream::new(Dictionary::new(), b"sample".to_vec()));
        let font = layer.add_object(dictionary! {
            "Type" => "Font", "BaseFont" => "GlyphLessFont", "Encoding" => "Identity-H", "ToUnicode" => cmap
        });
        let content = layer.add_object(Stream::new(
            Dictionary::new(),
            b"q 50 0 0 100 0 0 cm Q BT 3 Tr 1 0 0 1 4 5 Tm /f-0-0 12 Tf [<00C500C400D6>] TJ ET"
                .to_vec(),
        ));
        let layer_page = layer.add_object(dictionary! {
            "Type" => "Page", "Contents" => content, "MediaBox" => vec![0.into(), 0.into(), 50.into(), 100.into()],
            "Resources" => dictionary! {"Font" => dictionary! {"f-0-0" => font}}
        });
        let pages = layer.add_object(dictionary! {
            "Type" => "Pages", "Count" => 1, "Kids" => vec![Object::Reference(layer_page)]
        });
        let catalog = layer.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        layer.trailer.set("Root", catalog);
        let info = layer.add_object(dictionary! { "Title" => "Unused" });
        layer.trailer.set("Info", info);

        let previous_count = source.objects.len();
        let mut imported = None;
        let matrix = PdfMatrix::new(0., 100., -200., 0., 250., 30.);
        assert!(insert(&mut source, page, matrix, layer, &mut imported)?);
        assert_eq!(source.objects.len(), previous_count + 3);
        assert_eq!(source.get_page_contents(page)[1..], [scan]);
        assert_eq!(source.get_dictionary(fonts)?.len(), 1);
        let resources = page_resources(&source, page)?;
        assert!(resources.get(b"XObject")?.as_dict()?.has(b"Scan"));
        assert_eq!(
            resources
                .get(b"Font")?
                .as_dict()?
                .get(b"OCR1")?
                .as_reference()?,
            imported.unwrap()
        );
        let content = String::from_utf8(source.get_page_content(page)).unwrap();
        assert!(content.contains("0 2 -2 0 250 30 cm"), "{content}");
        assert!(content.contains("3 Tr") && content.contains("/OCR1 12 Tf"));
        assert!(content.contains("00C500C400D6"));
        assert!(content.ends_with("/Scan Do\n"));
        Ok(())
    }

    #[test]
    fn rejects_painting_and_skips_empty_layers() {
        let scale = [1., 0., 0., 1., 0., 0.];
        assert!(invisible_content(b"BT 3 Tr ET", "Test", scale)
            .unwrap()
            .is_none());
        assert!(invisible_content(b"q /Im0 Do Q", "Test", scale).is_err());
    }
}
