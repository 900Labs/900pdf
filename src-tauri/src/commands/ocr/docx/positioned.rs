//! Read positioned Word text from one bounded Tesseract TSV result.
use std::path::Path;

use super::{clean_text, read_text, unusable_text, AppResult, MAX_PAGE_TEXT_BYTES};

// TSV carries one record per word plus page, block, paragraph, and line records.
const MAX_PAGE_TSV_BYTES: u64 = 8 * MAX_PAGE_TEXT_BYTES;
const MAX_PAGE_LINES: usize = 4096;
const MAX_POSITIONED_WORDS: usize = 32_768;
const HEADER: &str =
    "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext";

#[derive(Debug)]
pub(crate) struct DocxOcrWord {
    pub(crate) text: String,
    /// Edges in cropped display points, with Y increasing downward.
    pub(crate) left: f32,
    pub(crate) right: f32,
    pub(crate) top: f32,
    pub(crate) bottom: f32,
    pub(crate) confidence: Option<f32>,
    /// Zero-based order of recognized words in the TSV stream.
    pub(crate) sequence: usize,
}

#[derive(Debug)]
pub(crate) struct DocxOcrLine {
    pub(crate) text: String,
    /// Points from the top of the displayed and cropped page.
    pub(crate) top: f32,
    pub(crate) bottom: f32,
    pub(crate) paragraph: [u32; 2],
    pub(crate) words: Vec<DocxOcrWord>,
}

pub(super) fn read_lines(
    path: &Path,
    raster: (u32, u32),
    display_size: [f32; 2],
) -> AppResult<Vec<DocxOcrLine>> {
    parse_lines(&read_text(path, MAX_PAGE_TSV_BYTES)?, raster, display_size)
}

fn parse_lines(
    source: &str,
    (raster_width, raster_height): (u32, u32),
    [display_width, display_height]: [f32; 2],
) -> AppResult<Vec<DocxOcrLine>> {
    if raster_width == 0
        || raster_height == 0
        || ![display_width, display_height]
            .into_iter()
            .all(|dimension| dimension.is_finite() && dimension > 0.)
    {
        return Err(unusable_text());
    }
    let mut records = source.lines();
    if records.next() != Some(HEADER) {
        return Err(unusable_text());
    }
    let to_x = |pixel: u32| pixel as f32 / raster_width as f32 * display_width;
    let to_y = |pixel: u32| pixel as f32 / raster_height as f32 * display_height;
    let integer = |field: &str| field.parse::<u32>().map_err(|_| unusable_text());
    let mut lines: Vec<DocxOcrLine> = Vec::new();
    let mut last_key = None;
    let mut bytes_remaining = MAX_PAGE_TEXT_BYTES as usize;
    let mut sequence = 0;
    for record in records.filter(|row| row.starts_with("5\t")) {
        let fields = record.splitn(12, '\t').collect::<Vec<_>>();
        let [_, "1", block, paragraph, line, _, left, top, width, height, confidence, text] =
            fields.as_slice()
        else {
            return Err(unusable_text());
        };
        let text = clean_text(text);
        let text = text.trim();
        if text.is_empty() {
            continue;
        }
        let [left, top, width, height] = [
            integer(left)?,
            integer(top)?,
            integer(width)?,
            integer(height)?,
        ];
        let right = left.checked_add(width).ok_or_else(unusable_text)?;
        let bottom = top.checked_add(height).ok_or_else(unusable_text)?;
        if width == 0 || height == 0 || right > raster_width || bottom > raster_height {
            return Err(unusable_text());
        }
        let [block, paragraph, line] = [integer(block)?, integer(paragraph)?, integer(line)?];
        let key = [block, paragraph, line];
        bytes_remaining = bytes_remaining
            .checked_sub(text.len() + 1)
            .ok_or_else(unusable_text)?;
        if sequence == MAX_POSITIONED_WORDS {
            // Keep the existing prose and line bounds, but drop the entire
            // optional word layout when it would exceed the geometry budget.
            for line in &mut lines {
                line.words.clear();
            }
        }
        let top = to_y(top);
        let bottom = to_y(bottom);
        if let Some(previous) = lines.last_mut().filter(|_| last_key == Some(key)) {
            previous.top = previous.top.min(top);
            previous.bottom = previous.bottom.max(bottom);
            previous.text.push(' ');
            previous.text.push_str(text);
        } else {
            if lines.len() == MAX_PAGE_LINES {
                return Err(unusable_text());
            }
            lines.push(DocxOcrLine {
                text: text.to_owned(),
                top,
                bottom,
                paragraph: [block, paragraph],
                words: Vec::new(),
            });
        }
        if sequence < MAX_POSITIONED_WORDS {
            let confidence = confidence
                .parse::<f32>()
                .ok()
                .filter(|value| (0. ..=100.).contains(value));
            lines
                .last_mut()
                .ok_or_else(unusable_text)?
                .words
                .push(DocxOcrWord {
                    text: text.to_owned(),
                    left: to_x(left),
                    right: to_x(right),
                    top,
                    bottom,
                    confidence,
                    sequence,
                });
        }
        sequence += 1;
        last_key = Some(key);
    }
    Ok(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_positioned_words_in_lines_and_paragraphs() {
        let source = format!(
            "{HEADER}\n4\t1\t1\t1\t1\t0\t1\t0\t50\t20\t-1\t\n\
             5\t1\t1\t1\t1\t1\t1\t10\t20\t8\t92\tBlåbär\n\
             5\t1\t1\t1\t1\t2\t24\t8\t25\t12\t94\t0007\n\
             5\t1\t1\t1\t2\t1\t1\t30\t20\t8\t95\tÄpplen\n\
             5\t1\t2\t1\t1\t1\t1\t80\t20\t8\t96\tPäron"
        );
        let lines = parse_lines(&source, (128, 128), [320., 256.]).unwrap();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].text, "Blåbär 0007");
        assert_eq!([lines[0].top, lines[0].bottom], [16., 40.]);
        assert_eq!(lines[1].text, "Äpplen");
        assert_eq!(lines[1].paragraph, lines[0].paragraph);
        assert_eq!(lines[2].text, "Päron");
        assert_ne!(lines[2].paragraph, lines[0].paragraph);
        let digits = &lines[0].words[1];
        assert_eq!(digits.text, "0007");
        assert_eq!(
            [digits.left, digits.top, digits.right, digits.bottom],
            [60., 16., 122.5, 40.]
        );
        assert_eq!(digits.confidence, Some(94.));
        assert_eq!(digits.sequence, 1);
        assert_eq!(lines[2].words[0].sequence, 3);
    }

    #[test]
    fn keeps_prose_when_the_optional_word_budget_is_exceeded() {
        let row = "5\t1\t1\t1\t1\t1\t1\t10\t20\t8\t92\tWord\n";
        let input = format!("{HEADER}\n{}", row.repeat(MAX_POSITIONED_WORDS + 1));
        let lines = parse_lines(&input, (100, 100), [100., 200.]).unwrap();
        assert_eq!(lines.len(), 1);
        assert!(lines[0].words.is_empty());
        assert_eq!(
            lines[0].text.split_whitespace().count(),
            MAX_POSITIONED_WORDS + 1
        );
    }

    #[test]
    fn unknown_and_nonfinite_confidences_do_not_claim_trust() {
        for confidence in ["-1", "NaN", "inf", "101"] {
            let source = format!("{HEADER}\n5\t1\t1\t1\t1\t1\t1\t10\t20\t8\t{confidence}\tWord");
            let lines = parse_lines(&source, (100, 100), [100., 200.]).unwrap();
            assert_eq!(lines[0].words[0].confidence, None);
            assert_eq!(lines[0].text, "Word");
        }
    }

    #[test]
    fn rejects_outside_words_and_accepts_blank_results() {
        assert!(parse_lines(HEADER, (100, 100), [100., 200.])
            .unwrap()
            .is_empty());
        for rows in [
            "5\t1\t1\t1\t1\t1\t80\t50\t21\t8\t95\tOutside right",
            "5\t1\t1\t1\t1\t1\t1\t95\t20\t6\t95\tOutside bottom",
            "5\t1\t1\t1\t1\t1\t1\t20\t0\t8\t95\tEmpty box",
            "5\t2\t1\t1\t1\t1\t1\t50\t20\t8\t95\tExtra page",
        ] {
            assert!(parse_lines(&format!("{HEADER}\n{rows}"), (100, 100), [100., 200.]).is_err());
        }
    }
}
