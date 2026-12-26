//! Reopen the private archival candidate and verify its reconstructed selection.
use std::path::Path;

use pdfium_render::prelude::{PdfPage, PdfPageTextRenderMode, PdfRect};

use super::visible::VisiblePage;
use crate::pdf_engine::PdfEngine;

const BOX_TOLERANCE_POINTS: f64 = 0.75;
const ORIGIN_TOLERANCE_POINTS: f64 = 0.25;

pub(super) fn selection_matches(
    engine: &PdfEngine,
    path: &Path,
    expected: Vec<VisiblePage>,
) -> bool {
    let Some(path) = path.to_str() else {
        return false;
    };
    let Ok(candidate) = engine.open_document(path, None) else {
        return false;
    };
    candidate
        .with_document(move |document| {
            let pages = document.pages();
            Ok(usize::from(pages.len()) == expected.len()
                && pages
                    .iter()
                    .zip(&expected)
                    .all(|(page, expected)| matches_page(&page, expected).is_some()))
        })
        .unwrap_or(false)
}

fn matches_page(page: &PdfPage<'_>, expected: &VisiblePage) -> Option<()> {
    if page.rotation().ok()?.as_degrees() != 0.
        || !close(page.width().value, expected.width)
        || !close(page.height().value, expected.height)
    {
        return None;
    }
    let text = page.text().ok()?;
    let mut glyphs = expected
        .lines
        .iter()
        .flat_map(|line| line.text.chars().zip(&line.glyphs));
    let characters = text.chars();
    let count = characters.len();
    // A generated CR/LF may follow a line, but no other generated text is
    // permitted and every literal character must match its source position.
    let max_count = glyphs.clone().count() + 2 * expected.lines.len();
    let visible = PdfRect::new_from_values(0., 0., expected.height, expected.width);
    if count > max_count || text.inside_rect(visible) != expected.copy_text {
        return None;
    }
    for index in 0..count {
        let candidate = characters.get(index).ok()?;
        let ch = candidate.unicode_char()?;
        if candidate.is_generated().ok()? {
            if !matches!(ch, '\r' | '\n') {
                return None;
            }
            continue;
        }
        let (original, glyph) = glyphs.next()?;
        let (x, y) = candidate.origin().ok()?;
        if original != ch
            || candidate.render_mode().ok()? != PdfPageTextRenderMode::Invisible
            || (f64::from(x.value) - glyph.x).abs() > ORIGIN_TOLERANCE_POINTS
            || (f64::from(y.value) - glyph.baseline).abs() > ORIGIN_TOLERANCE_POINTS
            || !x.value.is_finite()
            || !y.value.is_finite()
        {
            return None;
        }
        if !ch.is_whitespace() {
            let bounds = candidate.tight_bounds().ok()?;
            let edges = [bounds.left(), bounds.bottom(), bounds.right(), bounds.top()];
            if bounds.left() < visible.left()
                || bounds.bottom() < visible.bottom()
                || bounds.right() > visible.right()
                || bounds.top() > visible.top()
                || !edges.into_iter().zip(glyph.bounds).all(|(edge, original)| {
                    (f64::from(edge.value) - original).abs() <= BOX_TOLERANCE_POINTS
                })
            {
                return None;
            }
        }
    }
    glyphs.next().is_none().then_some(())
}

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 0.001
}
