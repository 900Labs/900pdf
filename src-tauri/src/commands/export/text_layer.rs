//! Shared visible text eligibility for document and table exports.
use pdfium_render::prelude::{PdfPageText, PdfPageTextChar, PdfPageTextRenderMode, PdfRect};

use super::docx::display::renderer_crop;
use crate::pdf_engine::{geometry::PageGeometry, DocumentHandle};
use crate::utils::error::{AppError, AppResult};

pub(super) const MAX_PAGE_CHARACTERS: i32 = 200_000;

#[derive(Clone, Copy)]
pub(super) enum LayerGlyph {
    Text {
        ch: char,
        bounds: PdfRect,
        hidden: bool,
    },
    Separator(char),
    Omitted {
        hidden: bool,
    },
    IgnoredSpace,
}

pub(super) fn filter_glyph(
    item: &PdfPageTextChar<'_>,
    visible: [f32; 4],
    include_hidden_text: bool,
) -> AppResult<LayerGlyph> {
    let Some(ch) = item.unicode_char() else {
        return Ok(LayerGlyph::Omitted { hidden: false });
    };
    let generated = item.is_generated()?;
    let eligible = |mode| {
        eligible_mode(
            mode,
            include_hidden_text,
            || Ok(item.fill_color()?.alpha()),
            || Ok(item.stroke_color()?.alpha()),
        )
    };
    if ch.is_whitespace() {
        // PDFium adds separators without an origin. Literal spaces have a
        // source origin and paint mode even when their ink box is empty.
        let separator = generated
            || (item
                .origin()
                .ok()
                .is_some_and(|(x, y)| origin_in_crop([x.value, y.value], visible))
                && eligible(item.render_mode()?)?);
        return Ok(if separator {
            LayerGlyph::Separator(ch)
        } else {
            LayerGlyph::IgnoredSpace
        });
    }
    if ch.is_control() || matches!(ch, '\u{fffe}' | '\u{ffff}') || generated {
        return Ok(LayerGlyph::Omitted { hidden: false });
    }
    let bounds = item.tight_bounds().map_err(|_| invalid_geometry())?;
    if !inside_crop(bounds, visible)? {
        return Ok(LayerGlyph::Omitted { hidden: false });
    }
    let mode = item.render_mode()?;
    let hidden = mode == PdfPageTextRenderMode::Invisible;
    Ok(if eligible(mode)? {
        LayerGlyph::Text { ch, bounds, hidden }
    } else {
        LayerGlyph::Omitted { hidden }
    })
}

pub(super) fn inside_crop(bounds: PdfRect, visible: [f32; 4]) -> AppResult<bool> {
    let [left, bottom, right, top] = bounds_as_edges(bounds);
    if ![left, bottom, right, top].into_iter().all(f32::is_finite) || left > right || bottom > top {
        return Err(invalid_geometry());
    }
    Ok(left < right
        && bottom < top
        && left >= visible[0]
        && bottom >= visible[1]
        && right <= visible[2]
        && top <= visible[3])
}

pub(super) fn origin_in_crop([x, y]: [f32; 2], [left, bottom, right, top]: [f32; 4]) -> bool {
    x.is_finite() && y.is_finite() && (left..=right).contains(&x) && (bottom..=top).contains(&y)
}

pub(super) fn bounds_as_edges(bounds: PdfRect) -> [f32; 4] {
    [
        bounds.left().value,
        bounds.bottom().value,
        bounds.right().value,
        bounds.top().value,
    ]
}

pub(super) fn eligible_mode(
    mode: PdfPageTextRenderMode,
    include_hidden_text: bool,
    fill_alpha: impl FnOnce() -> AppResult<u8>,
    stroke_alpha: impl FnOnce() -> AppResult<u8>,
) -> AppResult<bool> {
    use PdfPageTextRenderMode::*;

    Ok(match mode {
        Invisible => include_hidden_text,
        Unknown | InvisibleClipping => false,
        FilledUnstroked | FilledUnstrokedClipping => fill_alpha()? > 0,
        StrokedUnfilled | StrokedUnfilledClipping => stroke_alpha()? > 0,
        FilledThenStroked | FilledThenStrokedClipping => fill_alpha()? > 0 || stroke_alpha()? > 0,
    })
}

pub(super) struct PageText {
    pub(super) text: String,
    pub(super) excluded_hidden_text: bool,
}

impl PageText {
    pub(super) fn has_text(&self) -> bool {
        !self.text.trim().is_empty()
    }
}

pub(super) fn extract_page(
    handle: &DocumentHandle,
    index: u32,
    include_hidden_text: bool,
) -> AppResult<PageText> {
    let index = u16::try_from(index)
        .map_err(|_| AppError::InvalidInput("Page index is out of range.".into()))?;
    handle.with_document(move |document| {
        let page = document.pages().get(index)?;
        let Ok(text) = page.text() else {
            return Ok(PlainText::default().finish());
        };
        let visible = renderer_crop(PageGeometry::from_page(&page)?)?;
        let mut output = PlainText::default();
        visit_glyphs(&text, visible, include_hidden_text, |_, glyph| {
            output.push(glyph);
        })?;
        Ok(output.finish())
    })
}

pub(super) fn visit_glyphs(
    text: &PdfPageText<'_>,
    visible: [f32; 4],
    include_hidden_text: bool,
    mut visit: impl FnMut(&PdfPageTextChar<'_>, LayerGlyph),
) -> AppResult<()> {
    let count = text.len();
    if count < 0 {
        return Err(AppError::PdfEngine(
            "Could not read the PDF text page.".into(),
        ));
    }
    if count > MAX_PAGE_CHARACTERS {
        return Err(AppError::InvalidInput(
            "A PDF page contains too much text to export.".into(),
        ));
    }
    let characters = text.chars();
    for index in 0..characters.len() {
        let item = characters.get(index)?;
        visit(&item, filter_glyph(&item, visible, include_hidden_text)?);
    }
    Ok(())
}

pub(super) fn extract_all(handle: &DocumentHandle, include_hidden_text: bool) -> AppResult<String> {
    let count = handle.page_count()?;
    let mut full_text = String::new();
    let mut excluded_hidden_text = false;
    for index in 0..count {
        let page = extract_page(handle, index, include_hidden_text)?;
        excluded_hidden_text |= page.excluded_hidden_text;
        if page.has_text() {
            if !full_text.is_empty() {
                full_text.push_str("\n\n");
            }
            full_text.push_str(&page.text);
        }
    }
    if full_text.is_empty() {
        return Err(AppError::InvalidInput(
            no_text_reason(excluded_hidden_text).into(),
        ));
    }
    Ok(full_text)
}

pub(super) fn no_text_reason(excluded_hidden_text: bool) -> &'static str {
    if excluded_hidden_text {
        "No selectable text was found with invisible layers excluded. To include an existing layer, select Include existing invisible text layers and try again."
    } else {
        "No selectable text was found inside the visible pages."
    }
}

pub(super) fn invalid_geometry() -> AppError {
    AppError::PdfEngine("Could not determine which text is inside the visible PDF page.".into())
}

#[derive(Default)]
pub(super) struct PlainText {
    text: String,
    spaces: String,
    omitted: bool,
    excluded_hidden_text: bool,
}

impl PlainText {
    pub(super) fn push(&mut self, glyph: LayerGlyph) {
        match glyph {
            LayerGlyph::Text { ch, .. } => {
                if self.omitted {
                    // Masked glyphs must not join adjacent words or turn two
                    // single spaces into a repeated-space CSV delimiter.
                    if self
                        .text
                        .chars()
                        .next_back()
                        .is_some_and(|previous| !previous.is_whitespace())
                    {
                        self.text.push(' ');
                    }
                    self.spaces.clear();
                } else {
                    self.flush_spaces();
                }
                self.omitted = false;
                self.text.push(ch);
            }
            LayerGlyph::Separator(ch) => match ch {
                '\r' | '\n' | '\u{2028}' | '\u{2029}' => {
                    self.flush_spaces();
                    self.text.push(ch);
                    self.omitted = false;
                }
                ch if !ch.is_control() || ch == '\t' => self.spaces.push(ch),
                _ => {}
            },
            LayerGlyph::Omitted { hidden } => {
                self.excluded_hidden_text |= hidden;
                self.omitted = true;
                self.spaces.clear();
            }
            LayerGlyph::IgnoredSpace => {}
        }
    }

    fn flush_spaces(&mut self) {
        if !self.omitted {
            self.text.push_str(&self.spaces);
        }
        self.spaces.clear();
    }

    pub(super) fn finish(mut self) -> PageText {
        self.flush_spaces();
        PageText {
            text: self.text,
            excluded_hidden_text: self.excluded_hidden_text,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(output: &mut PlainText, value: &str) {
        for ch in value.chars() {
            output.push(if ch.is_whitespace() {
                LayerGlyph::Separator(ch)
            } else {
                LayerGlyph::Text {
                    ch,
                    bounds: PdfRect::new_from_values(0., 0., 1., 1.),
                    hidden: false,
                }
            });
        }
    }

    #[test]
    fn keeps_delimiters_and_line_endings_when_text_is_retained() {
        let mut output = PlainText::default();
        let value = "  Name  Qty\r\nReceipt\t1,25\r\n| Part 07 | 005 |";
        text(&mut output, value);
        let result = output.finish();
        assert_eq!(result.text, value);
        assert!(result.has_text());
        assert!(!result.excluded_hidden_text);
    }

    #[test]
    fn omitting_glyphs_does_not_create_new_delimiters_or_join_words() {
        let mut output = PlainText::default();
        text(&mut output, "Left ");
        output.push(LayerGlyph::Omitted { hidden: true });
        text(&mut output, " right\r\n");
        output.push(LayerGlyph::Omitted { hidden: false });
        text(&mut output, "Visible");
        let result = output.finish();
        assert_eq!(result.text, "Left right\r\nVisible");
        assert!(result.excluded_hidden_text);
    }

    #[test]
    fn hidden_only_text_does_not_make_an_exportable_page() {
        let mut output = PlainText::default();
        output.push(LayerGlyph::Omitted { hidden: true });
        output.push(LayerGlyph::Separator('\n'));
        let result = output.finish();
        assert!(!result.has_text());
        assert!(no_text_reason(result.excluded_hidden_text)
            .contains("Include existing invisible text layers"));
        assert!(!no_text_reason(false).contains("Include existing invisible text layers"));
    }
}
