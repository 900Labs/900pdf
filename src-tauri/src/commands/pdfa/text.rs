//! Consume Tesseract's generated Unicode text layer without importing PDF artwork or metadata.
mod spacing;

use lopdf::content::{Content, Operation};
use lopdf::{Dictionary, Document, Object};

use crate::utils::error::{AppError, AppResult};

const MAX_CONTENT_BYTES: usize = 8 * 1024 * 1024;
const CID_MAP_BYTES: usize = 2 * 65_536;
const MAX_PROGRAM_BYTES: usize = 64 * 1024;
const MAX_CMAP_BYTES: usize = 4 * 1024;

pub(super) const CMAP: &[u8] = b"/CIDInit /ProcSet findresource begin
12 dict begin
begincmap
/CIDSystemInfo
<<
  /Registry (Adobe)
  /Ordering (UCS)
  /Supplement 0
>> def
/CMapName /Adobe-Identify-UCS def
/CMapType 2 def
1 begincodespacerange
<0000> <FFFF>
endcodespacerange
1 beginbfrange
<0000> <FFFF> <0000>
endbfrange
endcmap
CMapName currentdict /CMap defineresource pop
end
end
";

#[derive(PartialEq, Eq)]
pub(super) struct Font {
    pub cid_map: Vec<u8>,
    pub program: Vec<u8>,
}

pub(super) struct Text {
    pub commands: Vec<u8>,
    pub font: Font,
}

pub(super) fn read(
    layer: &Document,
    width_points: f32,
    height_points: f32,
    expected_size: [f32; 2],
) -> AppResult<Option<Text>> {
    let mut pages = layer.page_iter();
    let page = pages.next().ok_or_else(invalid)?;
    if pages.next().is_some() {
        return Err(invalid());
    }
    let dictionary = layer.get_dictionary(page).map_err(|_| invalid())?;
    let [left, bottom, right, top] = dictionary
        .get_deref(b"MediaBox", layer)
        .and_then(Object::as_array)
        .map_err(|_| invalid())?
        .as_slice()
    else {
        return Err(invalid());
    };
    let (width, height) = (number(right)?, number(top)?);
    if number(left)? != 0.
        || number(bottom)? != 0.
        || width <= 0.
        || height <= 0.
        || (width - expected_size[0]).abs() > 0.02
        || (height - expected_size[1]).abs() > 0.02
    {
        return Err(invalid());
    }
    let fonts = child_dict(dictionary, b"Resources", layer)
        .and_then(|resource| child_dict(resource, b"Font", layer))?;
    let (name, font) = fonts
        .iter()
        .next()
        .filter(|_| fonts.len() == 1)
        .ok_or_else(invalid)?;
    let scale = [width_points / width, height_points / height];
    let content = layer
        .get_page_content_with_limit(page, MAX_CONTENT_BYTES)
        .map_err(|_| invalid())?;
    let Some(commands) = invisible_commands(&content, name, scale, layer)? else {
        return Ok(None);
    };
    let font_id = font.as_reference().map_err(|_| invalid())?;
    let font = layer.get_dictionary(font_id).map_err(|_| invalid())?;
    Ok(Some(Text {
        commands,
        font: read_font(font, layer)?,
    }))
}

fn child_dict<'a>(
    dict: &'a Dictionary,
    key: &[u8],
    layer: &'a Document,
) -> AppResult<&'a Dictionary> {
    dict.get_deref(key, layer)
        .and_then(Object::as_dict)
        .map_err(|_| invalid())
}

fn name_is(dict: &Dictionary, key: &[u8], expected: &[u8]) -> bool {
    dict.get(key)
        .and_then(Object::as_name)
        .is_ok_and(|name| name == expected)
}

fn stream_bytes(
    dict: &Dictionary,
    key: &[u8],
    layer: &Document,
    limit: usize,
) -> AppResult<Vec<u8>> {
    let stream = dict
        .get_deref(key, layer)
        .and_then(Object::as_stream)
        .map_err(|_| invalid())?;
    if stream.dict.has(b"F") {
        return Err(invalid());
    }
    stream
        .get_plain_content_with_limit(limit)
        .map_err(|_| invalid())
}

fn read_font(font: &Dictionary, layer: &Document) -> AppResult<Font> {
    if !name_is(font, b"Type", b"Font")
        || !name_is(font, b"Subtype", b"Type0")
        || !name_is(font, b"BaseFont", b"GlyphLessFont")
        || !name_is(font, b"Encoding", b"Identity-H")
    {
        return Err(invalid());
    }
    let descendants = font
        .get_deref(b"DescendantFonts", layer)
        .and_then(Object::as_array)
        .map_err(|_| invalid())?;
    let [descendant] = descendants.as_slice() else {
        return Err(invalid());
    };
    let descendant = layer
        .get_dictionary(descendant.as_reference().map_err(|_| invalid())?)
        .map_err(|_| invalid())?;
    if !name_is(descendant, b"Type", b"Font")
        || !name_is(descendant, b"Subtype", b"CIDFontType2")
        || !name_is(descendant, b"BaseFont", b"GlyphLessFont")
        || descendant.has(b"W")
        || descendant.get(b"DW").and_then(Object::as_i64).ok() != Some(500)
    {
        return Err(invalid());
    }
    let encoding = child_dict(descendant, b"CIDSystemInfo", layer)?;
    if encoding.get(b"Ordering").and_then(Object::as_str).ok() != Some(b"Identity")
        || encoding.get(b"Registry").and_then(Object::as_str).ok() != Some(b"Adobe")
        || encoding.get(b"Supplement").and_then(Object::as_i64).ok() != Some(0)
    {
        return Err(invalid());
    }
    let identity = stream_bytes(font, b"ToUnicode", layer, MAX_CMAP_BYTES)?;
    if !cmap_is_identity(&identity) {
        return Err(invalid());
    }
    let cid_map = stream_bytes(descendant, b"CIDToGIDMap", layer, CID_MAP_BYTES)?;
    if cid_map.len() != CID_MAP_BYTES
        || !cid_map.as_chunks::<2>().0.iter().all(|cid| *cid == [0, 1])
    {
        return Err(invalid());
    }
    let descriptor = child_dict(descendant, b"FontDescriptor", layer)?;
    if !name_is(descriptor, b"Type", b"FontDescriptor")
        || !name_is(descriptor, b"FontName", b"GlyphLessFont")
    {
        return Err(invalid());
    }
    let program = stream_bytes(descriptor, b"FontFile2", layer, MAX_PROGRAM_BYTES)?;
    if !program.starts_with(&[0, 1, 0, 0]) {
        return Err(invalid());
    }
    Ok(Font { cid_map, program })
}

fn cmap_is_identity(input: &[u8]) -> bool {
    fn tokens(bytes: &[u8]) -> impl Iterator<Item = &[u8]> {
        bytes
            .split(u8::is_ascii_whitespace)
            .filter(|token| !token.is_empty())
    }
    tokens(input).eq(tokens(CMAP))
}

fn invisible_commands(
    input: &[u8],
    font: &[u8],
    scale: [f32; 2],
    layer: &Document,
) -> AppResult<Option<Vec<u8>>> {
    let mut operations = vec![
        Operation::new("q", vec![]),
        Operation::new(
            "cm",
            [scale[0], 0., 0., scale[1], 0., 0.]
                .map(Object::from)
                .to_vec(),
        ),
    ];
    let mut in_text = false;
    let mut empty_image_group = false;
    let mut font_selected = false;
    let mut has_text = false;
    for mut operation in Content::decode_strict(input)
        .map_err(|_| invalid())?
        .operations
    {
        let values = &operation.operands;
        match operation.operator.as_str() {
            // Tesseract emits an empty image transform even in text-only mode.
            "q" if !in_text && !empty_image_group && values.is_empty() => {
                empty_image_group = true;
                continue;
            }
            "Q" if empty_image_group && values.is_empty() => {
                empty_image_group = false;
                continue;
            }
            "cm" if empty_image_group && numeric_operands(values, 6) => continue,
            "BT" if !in_text && !empty_image_group && values.is_empty() => {
                in_text = true;
                operations.push(operation);
                operations.push(Operation::new("Tr", vec![3.into()]));
                continue;
            }
            "ET" if in_text && values.is_empty() => in_text = false,
            "Tr" if in_text && values.as_slice() == [Object::Integer(3)] => continue,
            "Tf" if in_text
                && values.len() == 2
                && values[0].as_name().ok() == Some(font)
                && number(&values[1])? > 0. =>
            {
                operation.operands[0] = Object::Name(b"OCR".to_vec());
                font_selected = true;
            }
            "Tm" if in_text && numeric_operands(values, 6) => {}
            "Td" if in_text && numeric_operands(values, 2) => {}
            "Tz" if in_text && numeric_operands(values, 1) => {}
            "Tj" if in_text && font_selected && values.len() == 1 => {
                has_text |= selectable(&values[0])?;
            }
            "TJ" if in_text && font_selected && values.len() == 1 => {
                for item in values[0].as_array().map_err(|_| invalid())? {
                    if matches!(item, Object::String(_, _)) {
                        has_text |= selectable(item)?;
                    } else {
                        number(item)?;
                    }
                }
            }
            _ => return Err(invalid()),
        }
        operations.push(operation);
    }
    if in_text || empty_image_group {
        return Err(invalid());
    }
    if !has_text {
        return Ok(None);
    }
    spacing::correct_legacy_words(layer, &mut operations)?;
    operations.push(Operation::new("Q", vec![]));
    let mut content = Content { operations }.encode().map_err(|_| invalid())?;
    content.push(b'\n');
    Ok(Some(content))
}

fn selectable(object: &Object) -> AppResult<bool> {
    let bytes = object.as_str().map_err(|_| invalid())?;
    let (words, trailing) = bytes.as_chunks::<2>();
    if !trailing.is_empty() {
        return Err(invalid());
    }
    let mut has_text = false;
    for scalar in char::decode_utf16(words.iter().copied().map(u16::from_be_bytes)) {
        let character = scalar.map_err(|_| invalid())?;
        has_text |= character.is_alphanumeric();
    }
    Ok(has_text)
}

fn number(object: &Object) -> AppResult<f32> {
    object
        .as_float()
        .ok()
        .filter(|value| value.is_finite())
        .ok_or_else(invalid)
}

fn numeric_operands(values: &[Object], count: usize) -> bool {
    values.len() == count && values.iter().all(|value| number(value).is_ok())
}

fn invalid() -> AppError {
    AppError::PdfEngine("Could not use the generated PDF/A OCR text layer.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_positions_and_unicode_in_an_invisible_text_layer() {
        let content = b"q 120 0 0 90 0 0 cm Q /Image Do";
        assert!(invisible_commands(content, b"f-0-0", [1., 1.], &Document::new()).is_err());
        let content =
            b"q 120 0 0 90 0 0 cm Q BT 3 Tr 1 0 0 1 10 20 Tm /f-0-0 12 Tf [<00C500E9>] TJ ET";
        let output = invisible_commands(content, b"f-0-0", [0.5, 0.75], &Document::new())
            .unwrap()
            .unwrap();
        let operations = Content::decode_strict(&output).unwrap().operations;
        assert_eq!(
            operations
                .iter()
                .map(|op| op.operator.as_str())
                .collect::<Vec<_>>(),
            ["q", "cm", "BT", "Tr", "Tm", "Tf", "TJ", "ET", "Q"]
        );
        assert_eq!(
            operations[1]
                .operands
                .iter()
                .map(|operand| number(operand).unwrap())
                .collect::<Vec<_>>(),
            [0.5, 0., 0., 0.75, 0., 0.]
        );
        assert_eq!(operations[3].operands, [Object::Integer(3)]);
        assert_eq!(operations[5].operands[0].as_name().unwrap(), b"OCR");
        assert_eq!(
            operations[6].operands[0].as_array().unwrap()[0]
                .as_str()
                .unwrap(),
            [0, 0xc5, 0, 0xe9]
        );
    }

    #[test]
    fn rejects_transformed_text_and_omits_layers_without_words() {
        for content in [
            b"q cm BT /f-0-0 12 Tf <0041> Tj ET Q".as_slice(),
            b"q 1 0 0 1 50 0 cm BT /f-0-0 12 Tf <0041> Tj ET Q",
            b"BT 0 Tr /f-0-0 12 Tf <0041> Tj ET",
            b"BT /other 12 Tf <0041> Tj ET",
        ] {
            assert!(invisible_commands(content, b"f-0-0", [1., 1.], &Document::new()).is_err());
        }
        for content in [
            b"q 120 0 0 90 0 0 cm Q".as_slice(),
            b"BT /f-0-0 12 Tf <0020002E> Tj ET",
        ] {
            assert!(
                invisible_commands(content, b"f-0-0", [1., 1.], &Document::new())
                    .unwrap()
                    .is_none()
            );
        }
    }
}
