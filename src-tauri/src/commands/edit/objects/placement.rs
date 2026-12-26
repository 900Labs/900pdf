//! Translate the editor's generated drawing commands into the cropped page's raw space.
use lopdf::{
    content::{Content, Operation},
    Dictionary, Object,
};

use super::super::{include_path_point, pdf_number};
use super::{geometry::PageSpace, Bounds};
use crate::utils::error::{AppError, AppResult};

pub(in super::super) fn map_insertion_content(
    space: PageSpace,
    content: &[u8],
) -> AppResult<Vec<u8>> {
    let mut content = Content::decode_strict(content).map_err(|_| invalid_placement())?;
    let mut remaining = content.operations.as_mut_slice();
    if remaining.is_empty() {
        return Err(invalid_placement());
    }
    while let Some((save, tail)) = remaining.split_first_mut() {
        require_empty(save, "q")?;
        let end = tail
            .iter()
            .position(|op| op.operator == "Q")
            .ok_or_else(invalid_placement)?;
        let (body, rest) = tail.split_at_mut(end);
        let (restore, next) = rest.split_first_mut().ok_or_else(invalid_placement)?;
        require_empty(restore, "Q")?;
        map_group(space, body)?;
        remaining = next;
    }
    let mut encoded = content.encode().map_err(|_| invalid_placement())?;
    encoded.push(b'\n');
    Ok(encoded)
}

fn map_group(space: PageSpace, body: &mut [Operation]) -> AppResult<()> {
    match body {
        [matrix, invoke] if matrix.operator == "cm" => map_image(space, matrix, invoke),
        [color, rest @ ..] if color.operator == "rg" => {
            validate_color(color)?;
            if matches!(
                rest.first().map(|op| op.operator.as_str()),
                Some("BT" | "BDC")
            ) {
                map_text(space, rest)
            } else {
                map_shape(space, rest)
            }
        }
        _ => map_shape(space, body),
    }
}

fn map_image(space: PageSpace, matrix: &mut Operation, invoke: &Operation) -> AppResult<()> {
    let [image] = invoke.operands.as_slice() else {
        return Err(invalid_placement());
    };
    if invoke.operator != "Do" || !is_name(image) {
        return Err(invalid_placement());
    }
    let [width, b, c, height, x, y] = numbers(&matrix.operands)?;
    if width <= 0.
        || height <= 0.
        || b != 0.
        || c != 0.
        || !space.fits_display(&Bounds {
            x,
            y,
            width,
            height,
        })
    {
        return Err(invalid_placement());
    }
    let basis = space.display_to_raw_matrix();
    let [a, b, c, d, _, _] = basis;
    let [e, f] = point(basis, x, y);
    let encoded = pdf_reals([a * width, b * width, c * height, d * height, e, f])?;
    let [a, b, c, d, e, f] = encoded.map(f64::from);
    // Test the corners implied by the serialized cm, including when its
    // anchor is at the right or top of the raw image rectangle.
    let raw = Bounds {
        x: e + a.min(0.) + c.min(0.),
        y: f + b.min(0.) + d.min(0.),
        width: a.abs() + c.abs(),
        height: b.abs() + d.abs(),
    };
    if !space.fits_raw(&raw) {
        return Err(invalid_placement());
    }
    matrix.operands = real_operands(encoded);
    Ok(())
}

fn map_text(space: PageSpace, body: &mut [Operation]) -> AppResult<()> {
    let basis = space.display_to_raw_matrix();
    match body {
        [open, font, matrix, glyph, close] => {
            require_empty(open, "BT")?;
            validate_font(font)?;
            require_empty(close, "ET")?;
            map_glyph(basis, matrix, glyph, false)
        }
        [span, open, font, mode, stretch, rise, glyphs @ .., close, end] => {
            let properties = span_properties(span)?;
            let positioned_search = properties.is_empty();
            if !positioned_search {
                validate_actual_text(properties)?;
            }
            require_empty(open, "BT")?;
            validate_font(font)?;
            for (op, name, value) in [(mode, "Tr", 0.), (stretch, "Tz", 100.), (rise, "Ts", 0.)] {
                if op.operator != name || numbers::<1>(&op.operands)? != [value] {
                    return Err(invalid_placement());
                }
            }
            require_empty(close, "ET")?;
            require_empty(end, "EMC")?;
            if positioned_search {
                let [matrix, show] = glyphs else {
                    return Err(invalid_placement());
                };
                validate_horizontal_show(show)?;
                map_text_matrix(basis, matrix)
            } else {
                map_embedded_glyphs(basis, glyphs)
            }
        }
        _ => Err(invalid_placement()),
    }
}

fn validate_horizontal_show(show: &Operation) -> AppResult<()> {
    let [Object::Array(array)] = show.operands.as_slice() else {
        return Err(invalid_placement());
    };
    if show.operator != "TJ" || array.len().is_multiple_of(2) {
        return Err(invalid_placement());
    }
    for (index, item) in array.iter().enumerate() {
        let valid = if index.is_multiple_of(2) {
            item.as_str().is_ok_and(|bytes| bytes.len() == 2)
        } else {
            pdf_number(item).is_some_and(f64::is_finite)
        };
        if !valid {
            return Err(invalid_placement());
        }
    }
    Ok(())
}

fn map_embedded_glyphs(basis: [f64; 6], glyphs: &mut [Operation]) -> AppResult<()> {
    if glyphs.is_empty() || !glyphs.len().is_multiple_of(2) {
        return Err(invalid_placement());
    }
    for pair in glyphs.chunks_exact_mut(2) {
        let [matrix, glyph] = pair else {
            return Err(invalid_placement());
        };
        map_glyph(basis, matrix, glyph, true)?;
    }
    Ok(())
}

fn validate_font(font: &Operation) -> AppResult<()> {
    let [name, size] = font.operands.as_slice() else {
        return Err(invalid_placement());
    };
    if font.operator != "Tf"
        || !is_name(name)
        || !pdf_number(size).is_some_and(|size| (6.0..=240.0).contains(&size))
    {
        return Err(invalid_placement());
    }
    Ok(())
}

fn span_properties(span: &Operation) -> AppResult<&Dictionary> {
    let [Object::Name(name), Object::Dictionary(properties)] = span.operands.as_slice() else {
        return Err(invalid_placement());
    };
    if span.operator != "BDC" || name != b"Span" {
        return Err(invalid_placement());
    }
    Ok(properties)
}

fn validate_actual_text(properties: &Dictionary) -> AppResult<()> {
    if properties.len() != 1
        || !properties
            .get(b"ActualText")
            .and_then(Object::as_str)
            .is_ok_and(|text| {
                text.len() > 2 && text.len().is_multiple_of(2) && text.starts_with(&[0xFE, 0xFF])
            })
    {
        return Err(invalid_placement());
    }
    Ok(())
}

fn map_glyph(
    basis: [f64; 6],
    matrix: &mut Operation,
    glyph: &Operation,
    embedded: bool,
) -> AppResult<()> {
    let [Object::String(bytes, _)] = glyph.operands.as_slice() else {
        return Err(invalid_placement());
    };
    if glyph.operator != "Tj" || (embedded && bytes.len() != 2) {
        return Err(invalid_placement());
    }
    map_text_matrix(basis, matrix)
}

fn map_text_matrix(basis: [f64; 6], matrix: &mut Operation) -> AppResult<()> {
    let [a, b, c, d, x, y] = numbers(&matrix.operands)?;
    if matrix.operator != "Tm" || [a, b, c, d] != [1., 0., 0., 1.] {
        return Err(invalid_placement());
    }
    let [a, b, c, d, _, _] = basis;
    // The text generator fits ink in the requested box. A shaped glyph with
    // an offset can have its origin outside its own ink bounds.
    let [e, f] = point(basis, x, y);
    matrix.operands = real_operands(pdf_reals([a, b, c, d, e, f])?);
    Ok(())
}

fn map_shape(space: PageSpace, body: &mut [Operation]) -> AppResult<()> {
    let [stroke, width, path @ .., paint] = body else {
        return Err(invalid_placement());
    };
    let [line_width] = numbers(&width.operands)?;
    if stroke.operator != "RG"
        || width.operator != "w"
        || !matches!(paint.operator.as_str(), "S" | "B")
        || !paint.operands.is_empty()
        || !(0.0..=72.0).contains(&line_width)
    {
        return Err(invalid_placement());
    }
    validate_color(stroke)?;
    match path {
        [rectangle] if rectangle.operator == "re" => {
            let [x, y, width, height] = numbers(&rectangle.operands)?;
            let raw = space.bounds_to_editable_raw(&Bounds {
                x,
                y,
                width,
                height,
            })?;
            rectangle.operands = real_operands(pdf_reals([raw.x, raw.y, raw.width, raw.height])?);
            Ok(())
        }
        [start, line] if start.operator == "m" && line.operator == "l" => map_path(space, path),
        [start, curves @ ..]
            if start.operator == "m"
                && curves.len() == 4
                && curves.iter().all(|op| op.operator == "c") =>
        {
            map_path(space, path)
        }
        _ => Err(invalid_placement()),
    }
}

fn map_path(space: PageSpace, path: &mut [Operation]) -> AppResult<()> {
    let basis = space.display_to_raw_matrix();
    let (width, height) = space.displayed_size();
    let mut bounds = None;
    for op in path {
        if op.operands.len() != if op.operator == "c" { 6 } else { 2 } {
            return Err(invalid_placement());
        }
        for pair in op.operands.chunks_exact_mut(2) {
            let [x, y] = numbers(pair)?;
            if !(0.0..=width).contains(&x) || !(0.0..=height).contains(&y) {
                return Err(invalid_placement());
            }
            let [x, y] = pdf_reals(point(basis, x, y))?;
            include_path_point(&mut bounds, f64::from(x), f64::from(y));
            pair[0] = Object::Real(x);
            pair[1] = Object::Real(y);
        }
    }
    let [x, y, right, top] = bounds.ok_or_else(invalid_placement)?;
    if !space.fits_raw(&Bounds {
        x,
        y,
        width: right - x,
        height: top - y,
    }) {
        return Err(invalid_placement());
    }
    Ok(())
}

fn validate_color(op: &Operation) -> AppResult<()> {
    if numbers::<3>(&op.operands)?
        .into_iter()
        .any(|value| !(0.0..=1.0).contains(&value))
    {
        return Err(invalid_placement());
    }
    Ok(())
}

fn require_empty(op: &Operation, operator: &str) -> AppResult<()> {
    if op.operator != operator || !op.operands.is_empty() {
        return Err(invalid_placement());
    }
    Ok(())
}

fn is_name(object: &Object) -> bool {
    object.as_name().is_ok_and(|name| !name.is_empty())
}

fn numbers<const N: usize>(operands: &[Object]) -> AppResult<[f64; N]> {
    if operands.len() != N {
        return Err(invalid_placement());
    }
    let mut values = [0.; N];
    for (value, operand) in values.iter_mut().zip(operands) {
        *value = pdf_number(operand)
            .filter(|number| number.is_finite())
            .ok_or_else(invalid_placement)?;
    }
    Ok(values)
}

fn point([a, b, c, d, e, f]: [f64; 6], x: f64, y: f64) -> [f64; 2] {
    [a * x + c * y + e, b * x + d * y + f]
}

fn pdf_reals<const N: usize>(values: [f64; N]) -> AppResult<[f32; N]> {
    let values = values.map(|value| value as f32);
    if !values.into_iter().all(f32::is_finite) {
        return Err(invalid_placement());
    }
    Ok(values)
}

fn real_operands<const N: usize>(values: [f32; N]) -> Vec<Object> {
    values.into_iter().map(Object::Real).collect()
}

fn invalid_placement() -> AppError {
    AppError::InvalidInput(
        "Could not place the generated object safely inside the visible PDF page.".into(),
    )
}

#[cfg(test)]
mod tests {
    use lopdf::{dictionary, Document};

    use super::*;

    fn space(rotation: i64) -> PageSpace {
        let mut document = Document::new();
        let pages = document.new_object_id();
        let page = document.add_object(dictionary! { "Type" => "Page", "Parent" => pages });
        document.set_object(pages, dictionary! {
            "Type" => "Pages", "Kids" => vec![Object::Reference(page)], "Count" => 1,
            "MediaBox" => vec![0.into(), (-40).into(), 500.into(), 250.into()],
            "CropBox" => vec![37.into(), (-12).into(), 437.into(), 188.into()], "Rotate" => rotation,
        });
        let catalog = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        document.trailer.set("Root", catalog);
        PageSpace::for_page(&document, page).unwrap()
    }

    #[test]
    fn maps_each_object_to_raw_coordinates_once_at_every_rotation() {
        const SOURCE: &[u8] =
            b"q 1 0 0 rg BT /Font 12 Tf 1 0 0 1 15 29 Tm (hello \\(world\\)) Tj ET Q\n\
            q 30 0 0 40 10 20 cm /Image Do Q\n\
            q 0 0 1 rg 0 1 0 RG 2 w 10 20 30 40 re B Q\n\
            q 1 0 0 RG 3 w 10 20 m 40 60 l S Q\n\
            q 1 0 0 RG 3 w 40 40 m 40 51 33 60 25 60 c 17 60 10 51 10 40 c\n\
            10 29 17 20 25 20 c 33 20 40 29 40 40 c S Q";
        let original = Content::decode_strict(SOURCE).unwrap();
        for (rotation, text, image, rectangle, line, curve) in [
            (
                0,
                [1., 0., 0., 1., 52., 17.],
                [30., 0., 0., 40., 47., 8.],
                [47., 8., 30., 40.],
                [77., 48.],
                [77., 39., 70., 48., 62., 48.],
            ),
            (
                90,
                [0., 1., -1., 0., 408., 3.],
                [0., 30., -40., 0., 417., -2.],
                [377., -2., 40., 30.],
                [377., 28.],
                [386., 28., 377., 21., 377., 13.],
            ),
            (
                180,
                [-1., 0., 0., -1., 422., 159.],
                [-30., 0., 0., -40., 427., 168.],
                [397., 128., 30., 40.],
                [397., 128.],
                [397., 137., 404., 128., 412., 128.],
            ),
            (
                270,
                [0., -1., 1., 0., 66., 173.],
                [0., -30., 40., 0., 57., 178.],
                [57., 148., 40., 30.],
                [97., 148.],
                [88., 148., 97., 155., 97., 163.],
            ),
        ] {
            let output = map_insertion_content(space(rotation), SOURCE).unwrap();
            let output = Content::decode_strict(&output).unwrap();
            assert_eq!(output.operations.len(), original.operations.len());
            for (a, b) in output.operations.iter().zip(&original.operations) {
                assert_eq!(a.operator, b.operator);
                if !matches!(a.operator.as_str(), "Tm" | "cm" | "re" | "m" | "l" | "c") {
                    assert_eq!(a.operands, b.operands);
                }
            }
            let operands = |operator| {
                &output
                    .operations
                    .iter()
                    .find(|op| op.operator == operator)
                    .unwrap()
                    .operands
            };
            assert_eq!(numbers(operands("Tm")).unwrap(), text);
            assert_eq!(numbers(operands("cm")).unwrap(), image);
            assert_eq!(numbers(operands("re")).unwrap(), rectangle);
            assert_eq!(numbers(operands("l")).unwrap(), line);
            assert_eq!(numbers(operands("c")).unwrap(), curve);
        }
    }

    #[test]
    fn preserves_actual_text_and_glyph_order_in_rotated_font_runs() {
        let input = br#"q 0.25 0.5 0.75 rg /Span << /ActualText <FEFF00C500E9> >> BDC
            BT /EmbeddedText 12 Tf 0 Tr 100 Tz 0 Ts
            1 0 0 1 15 29 Tm <0001> Tj 1 0 0 1 21 29 Tm <0002> Tj ET EMC Q"#;
        let mapped = map_insertion_content(space(90), input).unwrap();
        let mapped = Content::decode_strict(&mapped).unwrap();
        let original = Content::decode_strict(input).unwrap();
        let matrices = mapped
            .operations
            .iter()
            .filter(|op| op.operator == "Tm")
            .map(|op| numbers::<6>(&op.operands).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(
            matrices,
            [[0., 1., -1., 0., 408., 3.], [0., 1., -1., 0., 408., 9.]]
        );
        for (a, b) in mapped.operations.iter().zip(original.operations) {
            if a.operator != "Tm" {
                assert_eq!(a.operands, b.operands);
            }
        }
    }

    #[test]
    fn maps_the_single_text_matrix_and_preserves_a_horizontal_runs_kerning() {
        let input = br#"q 0.25 0.5 0.75 rg /Span <<>> BDC BT /EmbeddedText 12 Tf 0 Tr 100 Tz 0 Ts
            1 0 0 1 15 29 Tm [<0001> -10.5 <0002> 3.25 <0003>] TJ ET EMC Q"#;
        let output = map_insertion_content(space(90), input).unwrap();
        let mapped = Content::decode_strict(&output).unwrap();
        let original = Content::decode_strict(input).unwrap();
        assert_eq!(mapped.operations.len(), original.operations.len());
        let mut matrices = mapped.operations.iter().filter(|op| op.operator == "Tm");
        for (a, b) in mapped.operations.iter().zip(original.operations) {
            assert_eq!(a.operator, b.operator);
            if a.operator != "Tm" {
                assert_eq!(a.operands, b.operands);
            }
        }
        assert_eq!(
            numbers::<6>(&matrices.next().unwrap().operands).unwrap(),
            [0., 1., -1., 0., 408., 3.]
        );
        assert!(matrices.next().is_none());
    }

    #[test]
    fn accepts_exact_edges_and_rejects_bad_geometry_and_unknown_commands() {
        for rotation in [0, 90, 180, 270] {
            let space = space(rotation);
            let (width, height) = space.displayed_size();
            let content = format!("q {width} 0 0 {height} 0 0 cm /Image Do Q q 0 0 0 RG 1 w 0 0 {width} {height} re S Q");
            assert!(map_insertion_content(space, content.as_bytes()).is_ok());
            assert!(map_insertion_content(space, b"q 0 0 0 RG 0 w 0 0 1 2 re S Q").is_ok());
        }
        for rejected in [
            "q 20 0 0 30 190 20 cm /Image Do Q",
            "q 20 1 0 30 10 20 cm /Image Do Q",
            "q 1 0 0 1 0 0 cm 0 0 0 RG 1 w 0 0 20 30 re S Q",
            "q 0 0 0 RG 1 w 1 1 m 201 201 l S Q",
            "q 0 0 0 RG 1 w 1 1 0 2 re S Q",
            "q 0 0 0 rg BT /Font 12 Tf 2 0 0 1 10 10 Tm (text) Tj ET Q",
            "q 0 0 0 rg BT /Font 12 Tf 1 0 0 1 10 10 Tm (text) Tj ET",
            "q 0 0 0 rg /Span <<>> BDC BT /Font 12 Tf 0 Tr 100 Tz 0 Ts 1 0 0 1 10 10 Tm [<0001> <0002>] TJ ET EMC Q",
            "q /External Do Q",
            "Q",
        ] {
            assert!(
                map_insertion_content(space(90), rejected.as_bytes()).is_err(),
                "{rejected}"
            );
        }
    }
}
