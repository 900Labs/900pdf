//! Align word highlights from older versions of Tesseract's PDF renderer.
use super::{invalid, number, AppResult, Document, Object, Operation};

fn legacy_producer(layer: &Document) -> bool {
    let Ok(producer) = layer
        .trailer
        .get_deref(b"Info", layer)
        .and_then(Object::as_dict)
        .and_then(|info| info.get(b"Producer"))
        .and_then(Object::as_str)
    else {
        return false;
    };
    // Only the upstream releases whose src/api/pdfrenderer.cpp counts
    // the appended U+0020 in pdf_word_len. Tesseract 5.4.0 removed that increment.
    matches!(
        std::str::from_utf8(producer)
            .ok()
            .and_then(|s| s.strip_prefix("Tesseract ")),
        Some(
            "5.0.0" | "5.0.1" | "5.1.0" | "5.2.0" | "5.3.0" | "5.3.1" | "5.3.2" | "5.3.3" | "5.3.4"
        )
    )
}

fn is_position(op: &Operation) -> bool {
    matches!(op.operator.as_str(), "Tm" | "Td")
}

fn is_text(op: &Operation) -> bool {
    matches!(op.operator.as_str(), "TJ" | "Tj")
}

// The renderer sets each word's origin and horizontal scale independently.
// Skip other layouts wholesale so a changed scale cannot affect later text.
fn scaled_word(run: &[Operation]) -> bool {
    let [.., scale, show] = run else {
        return false;
    };
    scale.operator == "Tz"
        && show.operator == "TJ"
        && run.iter().filter(|op| is_text(op)).count() == 1
}

pub(super) fn correct_legacy_words(
    layer: &Document,
    operations: &mut [Operation],
) -> AppResult<()> {
    if !legacy_producer(layer) {
        return Ok(());
    }
    let boundary = |op: &Operation| is_position(op) || op.operator == "ET";
    for run in operations.split(boundary) {
        if run.iter().any(is_text) && !scaled_word(run) {
            return Ok(());
        }
    }
    for run in operations.split_mut(boundary) {
        let [.., scale, show] = run else { continue };
        if show.operator != "TJ" {
            continue;
        }
        // These operands were validated by invisible_commands. Only a
        // single UTF-16BE word with one appended U+0020 needs adjustment.
        let [Object::String(bytes, _)] = show.operands[0]
            .as_array()
            .map_err(|_| invalid())?
            .as_slice()
        else {
            continue;
        };
        let Some(word) = bytes.strip_suffix(&[0, b' ']) else {
            continue;
        };
        let (units, tail) = word.as_chunks::<2>();
        if units.is_empty()
            || !tail.is_empty()
            || units.iter().any(|unit| {
                char::from_u32(u16::from_be_bytes(*unit).into()).is_none_or(char::is_whitespace)
            })
        {
            continue;
        }
        // 5.0–5.3 divided the measured width by the letter count plus
        // the synthetic separator. Match 5.4+ without deleting the space.
        let count = units.len() as f32;
        let corrected = number(&scale.operands[0])? * ((count + 1.) / count);
        if !corrected.is_finite() {
            return Err(invalid());
        }
        scale.operands[0] = corrected.into();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::pdfa::text::invisible_commands;
    use lopdf::{content::Content, dictionary};

    fn commands(producer: &str, input: &[u8]) -> Vec<u8> {
        let mut layer = Document::new();
        let info = layer.add_object(dictionary! { "Producer" => Object::string_literal(producer) });
        layer.trailer.set("Info", info);
        invisible_commands(input, b"f", [1., 1.], &layer)
            .unwrap()
            .unwrap()
    }

    #[test]
    fn aligns_legacy_word_end_without_moving_the_next_word_or_changing_text() {
        let input = b"BT 3 Tr 1 0 0 1 277.44 149.68 Tm /f 24 Tf 110.286 Tz [<00C400500050004C0045004E0020>] TJ 100 0 Td 134.4 Tz [<005600C500520045004E>] TJ ET";
        let original = commands("Tesseract 5.5.2", input);
        let before = Content::decode_strict(&original).unwrap().operations;
        let scale = before.iter().position(|op| op.operator == "Tz").unwrap();
        let mut fixed = Content::decode_strict(&commands("Tesseract 5.3.4", input))
            .unwrap()
            .operations;
        let right =
            |ops: &[Operation]| 277.44 + 6. * 12. * number(&ops[scale].operands[0]).unwrap() / 100.;
        assert!((right(&before) - 356.846).abs() < 0.001);
        assert!((right(&fixed) - 370.08).abs() < 0.001);
        fixed[scale] = before[scale].clone();
        assert_eq!(
            Content { operations: fixed }.encode().unwrap(),
            original.trim_ascii_end()
        );
        for version in [
            "5.0.0", "5.0.1", "5.1.0", "5.2.0", "5.3.0", "5.3.1", "5.3.2", "5.3.3",
        ] {
            assert_eq!(
                commands(&format!("Tesseract {version}"), input),
                commands("Tesseract 5.3.4", input)
            );
        }
        for producer in [
            "Tesseract 5.3.5",
            "Tesseract 5.4.0",
            "Tesseract 5.30.0",
            "Tesseract 5.3.x",
            "Other 5.3.4",
        ] {
            assert_eq!(commands(producer, input), original);
        }
    }

    #[test]
    fn leaves_ambiguous_runs_unchanged() {
        for run in [
            "[<0041002000420020>] TJ",
            "[<004100200020>] TJ",
            "[<0041> 10 <00420020>] TJ",
            "[<00410020>] TJ <0042> Tj",
            "[<00410020>] TJ 5 0 Td <0042> Tj",
            "[<D83DDE000020>] TJ",
            "<00410020> Tj",
        ] {
            let input =
                format!("BT 1 0 0 1 10 20 Tm /f 24 Tf 100 Tz [<0041>] TJ 42 0 Td 100 Tz {run} ET");
            assert_eq!(
                commands("Tesseract 5.3.4", input.as_bytes()),
                commands("Tesseract 5.4.0", input.as_bytes())
            );
        }
    }
}
