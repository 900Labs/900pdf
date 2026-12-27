//! Read positioned Word text from one bounded Tesseract TSV result.
use std::path::Path;

use super::{clean_text, read_text, unusable_text, AppResult, MAX_PAGE_TEXT_BYTES};

// TSV carries one record per word plus page, block, paragraph, and line records.
const MAX_PAGE_TSV_BYTES: u64 = 8 * MAX_PAGE_TEXT_BYTES;
const MAX_PAGE_LINES: usize = 4096;
const HEADER: &str =
    "level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext";

#[derive(Debug)]
pub(crate) struct DocxOcrLine {
    pub(crate) text: String,
    /// Points from the top of the displayed and cropped page.
    pub(crate) top: f32,
    pub(crate) bottom: f32,
    pub(crate) paragraph: [u32; 2],
}

pub(super) fn read_lines(
    path: &Path,
    raster: (u32, u32),
    display_height: f32,
) -> AppResult<Vec<DocxOcrLine>> {
    parse_lines(
        &read_text(path, MAX_PAGE_TSV_BYTES)?,
        raster,
        display_height,
    )
}

fn parse_lines(
    source: &str,
    (raster_width, raster_height): (u32, u32),
    display_height: f32,
) -> AppResult<Vec<DocxOcrLine>> {
    let mut records = source.lines();
    if records.next() != Some(HEADER) {
        return Err(unusable_text());
    }
    let to_points = |pixel: u32| pixel as f32 / raster_height as f32 * display_height;
    let integer = |field: &str| field.parse::<u32>().map_err(|_| unusable_text());
    let mut lines: Vec<DocxOcrLine> = Vec::new();
    let mut last_key = None;
    let mut bytes_remaining = MAX_PAGE_TEXT_BYTES as usize;
    for record in records.filter(|row| row.starts_with("5\t")) {
        let fields = record.splitn(12, '\t').collect::<Vec<_>>();
        let [_, "1", block, paragraph, line, _, left, top, width, height, _, text] =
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
        let bottom = top.checked_add(height).ok_or_else(unusable_text)?;
        if width == 0
            || height == 0
            || left
                .checked_add(width)
                .is_none_or(|right| right > raster_width)
            || bottom > raster_height
        {
            return Err(unusable_text());
        }
        let [block, paragraph, line] = [integer(block)?, integer(paragraph)?, integer(line)?];
        let key = [block, paragraph, line];
        bytes_remaining = bytes_remaining
            .checked_sub(text.len() + 1)
            .ok_or_else(unusable_text)?;
        if let Some(previous) = lines.last_mut().filter(|_| last_key == Some(key)) {
            previous.top = previous.top.min(to_points(top));
            previous.bottom = previous.bottom.max(to_points(bottom));
            previous.text.push(' ');
            previous.text.push_str(text);
        } else {
            if lines.len() == MAX_PAGE_LINES {
                return Err(unusable_text());
            }
            lines.push(DocxOcrLine {
                text: text.to_owned(),
                top: to_points(top),
                bottom: to_points(bottom),
                paragraph: [block, paragraph],
            });
        }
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
        let lines = parse_lines(&source, (100, 100), 200.).unwrap();
        assert_eq!(lines.len(), 3);
        assert_eq!(lines[0].text, "Blåbär 0007");
        assert_eq!([lines[0].top, lines[0].bottom], [16., 40.]);
        assert_eq!(lines[1].text, "Äpplen");
        assert_eq!(lines[1].paragraph, lines[0].paragraph);
        assert_eq!(lines[2].text, "Päron");
        assert_ne!(lines[2].paragraph, lines[0].paragraph);
    }

    #[test]
    fn rejects_outside_words_and_accepts_blank_results() {
        assert!(parse_lines(HEADER, (100, 100), 200.).unwrap().is_empty());
        for rows in [
            "5\t1\t1\t1\t1\t1\t80\t50\t21\t8\t95\tOutside right",
            "5\t1\t1\t1\t1\t1\t1\t95\t20\t6\t95\tOutside bottom",
            "5\t1\t1\t1\t1\t1\t1\t20\t0\t8\t95\tEmpty box",
            "5\t2\t1\t1\t1\t1\t1\t50\t20\t8\t95\tExtra page",
        ] {
            assert!(parse_lines(&format!("{HEADER}\n{rows}"), (100, 100), 200.).is_err());
        }
    }
}
