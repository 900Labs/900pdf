//! Standard PDF Type 1 advances for unkerned WinAnsi text.

use std::sync::LazyLock;

use serde::Deserialize;

#[derive(Deserialize)]
struct FontWidths {
    #[serde(rename = "Helvetica")]
    helvetica: Vec<u16>,
    #[serde(rename = "Helvetica-Bold")]
    helvetica_bold: Vec<u16>,
    #[serde(rename = "Times-Italic")]
    times_italic: Vec<u16>,
}

// Advances in thousandths of an em, indexed by WinAnsi byte. Measured from
// consecutive glyph origins in synthetic unembedded Base14 Tj streams using
// the bundled PDFium. Control-byte widths are zero. WinAnsi's extra bullet
// codes have the same advance as the bullet code at 0x95. PDFium and Poppler
// agree on these advances when specified in the PDF font dictionary.
static WIDTHS: LazyLock<Option<FontWidths>> = LazyLock::new(|| {
    serde_json::from_str(include_str!(
        "../../../../src/lib/signatures/base14-winansi-widths.json"
    ))
    .ok()
});

pub(super) fn font_widths(base_font: &str) -> Option<&'static [u16; 256]> {
    let widths = WIDTHS.as_ref()?;
    let advances = match base_font {
        "Helvetica" => &widths.helvetica,
        "Helvetica-Bold" => &widths.helvetica_bold,
        "Times-Italic" => &widths.times_italic,
        _ => return None,
    };
    advances.as_slice().try_into().ok()
}

/// Returns the PDF advance in points for the exact encoded bytes drawn by Tj.
pub(super) fn text_width(base_font: &str, win_ansi: &[u8], font_size: f64) -> Option<f64> {
    if !font_size.is_finite() || font_size <= 0. {
        return None;
    }
    let advances = font_widths(base_font)?;
    let units = win_ansi.iter().try_fold(0_u64, |total, &byte| {
        let width = advances
            .get(usize::from(byte))
            .filter(|&&width| width > 0)?;
        total.checked_add(u64::from(*width))
    })?;
    let width = units as f64 * (font_size / 1000.);
    width.is_finite().then_some(width)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_width(font: &str, bytes: &[u8], size: f64, expected: f64) {
        let actual = text_width(font, bytes, size).unwrap();
        assert!(
            (actual - expected).abs() < 0.000_001,
            "{font}: {actual} != {expected}"
        );
    }

    #[test]
    fn distinguishes_wide_and_narrow_characters_in_each_font() {
        for (font, wide, narrow) in [
            ("Helvetica", 47.20, 13.32),
            ("Helvetica-Bold", 47.20, 16.68),
            ("Times-Italic", 41.65, 16.68),
        ] {
            assert_width(font, b"WWWWW", 10., wide);
            assert_width(font, b"iiiiii", 10., narrow);
        }
    }

    #[test]
    fn measures_mixed_initials_and_win_ansi_accents() {
        for (font, initials, accents, punctuation) in [
            ("Helvetica", 21.68, 30.57, 24.44),
            ("Helvetica-Bold", 22.78, 31.67, 26.67),
            ("Times-Italic", 19.72, 27.22, 24.99),
        ] {
            assert_width(font, b"A. B.", 10., initials);
            assert_width(font, b"A. Ch\xe9", 10., accents);
            assert_width(font, b"D\x92Arc", 10., punctuation);
        }
        assert_width("Helvetica", b"\xc9vie", 20., 38.90);
        assert_width("Times-Italic", b"n\x9cud", 10., 21.67);
    }

    #[test]
    fn covers_all_win_ansi_bytes_in_every_font() {
        for font in ["Helvetica", "Helvetica-Bold", "Times-Italic"] {
            let table = font_widths(font).unwrap();
            for byte in u8::MIN..=u8::MAX {
                let expected = if byte < b' ' {
                    assert_eq!(table[usize::from(byte)], 0);
                    None
                } else {
                    let units = table[usize::from(byte)];
                    assert!(units > 0);
                    Some(f64::from(units))
                };
                assert_eq!(
                    text_width(font, &[byte], 1000.),
                    expected,
                    "{font} {byte:#04x}"
                );
            }
        }
    }

    #[test]
    fn rejects_controls_unknown_fonts_and_invalid_sizes() {
        assert_eq!(text_width("Courier", b"A", 12.), None);
        assert_eq!(text_width("Helvetica", b"A\nB", 12.), None);
        assert_eq!(text_width("Helvetica", b"A", 0.), None);
        assert_eq!(text_width("Helvetica", b"A", f64::NAN), None);
        assert_eq!(text_width("Helvetica", b"A", f64::INFINITY), None);
        assert_eq!(text_width("Helvetica", b"WWWWW", f64::MAX), None);
        assert_eq!(text_width("Helvetica", b"", 12.), Some(0.));
    }
}
