//! Recover unambiguous rows from the physical positions of scan words.
use super::{lower_median, positioned::horizontal_script, table, Row, Run, VerticalSpan};
use crate::commands::ocr::{DocxOcrLine, DocxOcrWord};

const MIN_WORD_CONFIDENCE: f32 = 70.;
const MIN_NUMERIC_PREVIEW_CONFIDENCE: f32 = 90.;

pub(in super::super) struct ScanTable {
    lines: Vec<usize>,
    insert_before: usize,
    pub(super) position: VerticalSpan,
    pub(in super::super) cells: Vec<Vec<String>>,
    pub(in super::super) uncertain: Vec<Vec<bool>>,
}

pub(super) enum ScanItem {
    Line(DocxOcrLine),
    Table(ScanTable),
}

impl ScanItem {
    pub(super) fn position(&self) -> VerticalSpan {
        match self {
            Self::Line(line) => VerticalSpan {
                top: line.top,
                bottom: line.bottom,
            },
            Self::Table(table) => table.position,
        }
    }
}

/// Replace whole OCR lines, even when the engine recognized their columns
/// separately. All unclaimed lines retain the engine's relative order.
pub(super) fn detect(lines: &[DocxOcrLine], width: f32) -> Vec<ScanTable> {
    detect_tables(lines, width, false)
}

pub(super) fn detect_preview(lines: &[DocxOcrLine], width: f32) -> Vec<ScanTable> {
    detect_tables(lines, width, true)
}

fn detect_tables(lines: &[DocxOcrLine], width: f32, preview: bool) -> Vec<ScanTable> {
    let mut heights = lines
        .iter()
        .flat_map(|line| line.words.iter().map(|word| word.bottom - word.top))
        .collect::<Vec<_>>();
    let Some(height) =
        lower_median(&mut heights).filter(|height| height.is_finite() && *height > 0.)
    else {
        return Vec::new();
    };
    let tolerance = (height * 0.45).clamp(2., 6.);
    let size = height * 1.3;
    let mut fragments = lines
        .iter()
        .enumerate()
        .map(|(index, line)| {
            let mut bottoms = line
                .words
                .iter()
                .map(|word| word.bottom)
                .collect::<Vec<_>>();
            let baseline = lower_median(&mut bottoms).unwrap_or(line.bottom);
            (index, baseline)
        })
        .collect::<Vec<_>>();
    fragments.sort_by(|a, b| a.1.total_cmp(&b.1));

    let mut source_lines = Vec::new();
    let mut rows = Vec::new();
    let mut reliable = Vec::new();
    let mut uncertainty = Vec::new();
    let mut start = 0;
    while start < fragments.len() {
        let baseline = fragments[start].1;
        let remaining = &fragments[start..];
        let count = remaining.partition_point(|fragment| fragment.1 - baseline <= tolerance);
        let indices = remaining[..count]
            .iter()
            .map(|&(index, _)| index)
            .collect::<Vec<_>>();
        let (row, valid, flags) = row(lines, &indices, size, baseline, tolerance, preview);
        rows.push(row);
        reliable.push(valid);
        uncertainty.push(flags);
        source_lines.push(indices);
        start += count;
    }

    let mut found = table::detect_scan(&rows, width, &reliable)
        .into_iter()
        .filter_map(|table| {
            let mut selected = source_lines[table.range.clone()]
                .iter()
                .flatten()
                .copied()
                .collect::<Vec<_>>();
            selected.sort_unstable();
            let position = rows[table.range.clone()]
                .iter()
                .map(|row| VerticalSpan {
                    top: row.top,
                    bottom: row.bottom,
                })
                .reduce(VerticalSpan::union)?;
            let insert_before = table_insertion(lines, &selected, position)?;
            Some(ScanTable {
                lines: selected,
                insert_before,
                position,
                cells: table.cells,
                uncertain: uncertainty[table.range].to_vec(),
            })
        })
        .collect::<Vec<_>>();
    found.sort_by(|a, b| {
        a.insert_before
            .cmp(&b.insert_before)
            .then_with(|| a.position.top.total_cmp(&b.position.top))
    });
    found
}

/// A later OCR column can follow a note or footer in the stream. Place the
/// table after any such prose above it and before any prose below it. Decline
/// overlapping text or an order that cannot satisfy both relationships.
fn table_insertion(
    lines: &[DocxOcrLine],
    selected: &[usize],
    position: VerticalSpan,
) -> Option<usize> {
    let first = *selected.first()?;
    let mut lower = 0;
    let mut upper = lines.len();
    let mut selected = selected.iter().copied().peekable();
    for (index, line) in lines.iter().enumerate() {
        if selected.peek() == Some(&index) {
            selected.next();
            continue;
        }
        if line.bottom <= position.top {
            lower = index + 1;
        } else if line.top >= position.bottom {
            upper = upper.min(index);
        } else {
            return None;
        }
    }
    (lower <= upper).then(|| first.clamp(lower, upper))
}

fn row(
    lines: &[DocxOcrLine],
    indices: &[usize],
    size: f32,
    baseline: f32,
    tolerance: f32,
    preview: bool,
) -> (Row, bool, Vec<bool>) {
    let mut words: Vec<(usize, &DocxOcrWord)> = indices
        .iter()
        .flat_map(|&index| lines[index].words.iter().map(move |word| (index, word)))
        .collect::<Vec<_>>();
    words.sort_by(|(_, a), (_, b)| a.left.total_cmp(&b.left));
    let mut runs: Vec<Run> = Vec::new();
    let mut uncertain = Vec::new();
    let mut valid = indices.iter().all(|&index| {
        let words = &lines[index].words;
        !words.is_empty()
            && words
                .windows(2)
                .all(|pair| pair[0].sequence < pair[1].sequence && pair[0].left <= pair[1].left)
    });
    let mut previous = None;
    for (index, word) in words {
        valid &= (preview
            || word
                .confidence
                .is_some_and(|value| value >= MIN_WORD_CONFIDENCE))
            && (word.bottom - baseline).abs() <= tolerance * 1.6
            && word.text.chars().all(horizontal_script);
        if let Some(run) = runs
            .last_mut()
            .filter(|run| word.left - run.right < (size * 1.15).max(10.))
        {
            // Different OCR lines in one cell or crossing word boxes make the
            // segmentation doubtful. Keep that row in the prose fallback.
            valid &= previous.is_some_and(|(line, sequence)| {
                line == index && sequence < word.sequence && word.left >= run.right - 1.
            });
            run.text.push(' ');
            run.text.push_str(&word.text);
            run.right = run.right.max(word.right);
            if let Some(flag) = uncertain.last_mut() {
                *flag |= needs_review(word);
            }
        } else {
            if preview {
                uncertain.push(needs_review(word));
            }
            runs.push(Run {
                text: word.text.clone(),
                left: word.left,
                right: word.right,
                size,
            });
        }
        previous = Some((index, word.sequence));
    }
    let top = indices
        .iter()
        .map(|&index| lines[index].top)
        .fold(f32::INFINITY, f32::min);
    let bottom = indices
        .iter()
        .map(|&index| lines[index].bottom)
        .fold(f32::NEG_INFINITY, f32::max);
    (
        Row {
            runs,
            top,
            bottom,
            baseline,
        },
        valid,
        uncertain,
    )
}

fn needs_review(word: &DocxOcrWord) -> bool {
    let minimum = if resembles_number(&word.text) {
        MIN_NUMERIC_PREVIEW_CONFIDENCE
    } else {
        MIN_WORD_CONFIDENCE
    };
    !word
        .confidence
        .is_some_and(|value| (minimum..=100.).contains(&value))
}

/// OCR can read every digit of an amount as a letter. Flag plausible
/// substitutions without changing the literal recognized text.
fn resembles_number(text: &str) -> bool {
    if text.bytes().any(|byte| byte.is_ascii_digit()) {
        return true;
    }
    let lookalike = |ch| matches!(ch, 'O' | 'o' | 'I' | 'l' | 'S' | 's' | 'B' | 'Z' | 'z');
    text.chars().any(lookalike)
        && text.chars().all(|ch| {
            lookalike(ch)
                || matches!(
                    ch,
                    '+' | '-' | '−' | '.' | ',' | '(' | ')' | '%' | '$' | '€' | '£'
                )
        })
}

pub(super) fn items(lines: Vec<DocxOcrLine>, tables: Vec<ScanTable>) -> Vec<ScanItem> {
    let mut used = vec![false; lines.len()];
    for table in &tables {
        for &index in &table.lines {
            used[index] = true;
        }
    }
    let mut tables = tables.into_iter().peekable();
    let mut items = Vec::new();
    for (index, line) in lines.into_iter().enumerate() {
        while tables
            .peek()
            .is_some_and(|table| table.insert_before == index)
        {
            items.extend(tables.next().map(ScanItem::Table));
        }
        if !used[index] {
            items.push(ScanItem::Line(line));
        }
    }
    items.extend(tables.map(ScanItem::Table));
    items
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str, x: f32, top: f32, sequence: usize) -> DocxOcrLine {
        let bottom = top + 12.;
        let words = text
            .split_whitespace()
            .scan(x, |left, word| {
                let right = *left + word.chars().count() as f32 * 6.;
                let bounds = (*left, right);
                *left = right + 4.;
                Some((word, bounds))
            })
            .enumerate()
            .map(|(index, (word, (left, right)))| DocxOcrWord {
                text: word.into(),
                left,
                right,
                top,
                bottom,
                confidence: Some(95.),
                sequence: sequence + index,
            })
            .collect();
        DocxOcrLine {
            text: text.into(),
            top,
            bottom,
            paragraph: [1, sequence as u32],
            words,
        }
    }

    fn two_columns() -> Vec<DocxOcrLine> {
        [
            ("Product", 40., 70.),
            ("Åland paper", 40., 93.),
            ("Green ink", 40., 116.),
            ("Total", 40., 139.),
            ("Amount", 264., 71.),
            ("008,25", 264., 94.),
            ("004,50", 264., 117.),
            ("012,75", 264., 140.),
        ]
        .into_iter()
        .enumerate()
        .map(|(index, (text, x, top))| line(text, x, top, index * 10))
        .collect()
    }

    #[test]
    fn aligns_complete_rows_across_ocr_columns_without_touching_surrounding_prose() {
        let mut lines = two_columns();
        lines.insert(0, line("Scanned receipt", 40., 18., 0));
        // An OCR column can be emitted after the receipt note.
        lines.insert(5, line("Keep the original receipt.", 40., 197., 90));
        let tables = detect(&lines, 400.);
        assert_eq!(tables.len(), 1);
        assert_eq!(
            tables[0].cells,
            [
                ["Product", "Amount"],
                ["Åland paper", "008,25"],
                ["Green ink", "004,50"],
                ["Total", "012,75"]
            ]
        );
        let items = items(lines, tables);
        assert!(matches!(
            items.as_slice(),
            [ScanItem::Line(before), ScanItem::Table(_), ScanItem::Line(after)]
              if before.text == "Scanned receipt" && after.text == "Keep the original receipt."
        ));
    }

    #[test]
    fn review_retains_decimal_commas_and_flags_uncertain_cells_without_changing_word() {
        let mut lines = two_columns();
        lines[1].words[1].confidence = None;
        lines[5].words[0].confidence = Some(88.);
        lines[6].words[0].confidence = Some(92.);
        assert!(detect(&lines, 400.).is_empty());

        let tables = detect_preview(&lines, 400.);
        assert_eq!(tables.len(), 1);
        assert_eq!(tables[0].cells[1], ["Åland paper", "008,25"]);
        assert_eq!(tables[0].cells[2], ["Green ink", "004,50"]);
        assert_eq!(
            tables[0].uncertain,
            [[false, false], [true, true], [false, false], [false, false],]
        );
    }

    #[test]
    fn review_flags_numeric_lookalikes_without_rewriting_the_amount() {
        let data = [
            ["Name", "Qty", "Amount"],
            ["Paper", "002", "OO,OO"],
            ["Ink", "015", "12,50"],
        ];
        let lines = [40., 160., 280.]
            .into_iter()
            .enumerate()
            .flat_map(|(column, x)| {
                data.into_iter().enumerate().map(move |(row, cells)| {
                    let text = cells[column];
                    let mut line = line(text, x, 40. + 23. * row as f32, (column * 3 + row) * 10);
                    if matches!(text, "Paper" | "OO,OO") {
                        line.words[0].confidence = Some(88.);
                    }
                    line
                })
            })
            .collect::<Vec<_>>();
        let tables = detect_preview(&lines, 400.);
        assert_eq!(tables.len(), 1);
        assert_eq!(tables[0].cells, data);
        assert_eq!(tables[0].uncertain[1], [false, false, true]);
    }

    #[test]
    fn mixed_page_review_skips_scan_tables_through_existing_text() {
        use super::super::{Block, Layout, LocatedBlock, OcrInput, Paragraph};
        use crate::commands::ocr::DocxOcrPage;

        let layout = |position| Layout {
            blocks: vec![LocatedBlock {
                block: Block::Paragraph(Paragraph {
                    text: "Existing text".into(),
                    heading: false,
                    position,
                }),
                position,
            }],
            ocr_input: OcrInput::Mixed,
            picture_slots: Vec::new(),
            picture_flow: false,
            height: 220.,
            excluded_hidden_text: false,
        };
        let page = || DocxOcrPage {
            lines: two_columns(),
            paragraphs: Vec::new(),
            width: 400.,
        };
        let overlap = Some(VerticalSpan {
            top: 96.,
            bottom: 112.,
        });
        let separate = Some(VerticalSpan {
            top: 184.,
            bottom: 199.,
        });
        assert!(layout(overlap).preview_ocr_tables(page(), true).is_empty());
        assert!(layout(None).preview_ocr_tables(page(), true).is_empty());
        assert_eq!(layout(separate).preview_ocr_tables(page(), true).len(), 1);
    }

    #[test]
    fn recognizes_a_three_column_table_with_single_digit_quantities() {
        let data = [
            ["Item code", "QTY", "Amount"],
            ["0042 Paper", "2", "24.50"],
            ["0017 Ink", "1", "18.75"],
            ["0093 Labels", "3", "41.20"],
            ["Total", "6", "84.45"],
        ];
        let lines = [40., 160., 280.]
            .into_iter()
            .enumerate()
            .flat_map(|(column, x)| {
                data.into_iter().enumerate().map(move |(row, cells)| {
                    line(
                        cells[column],
                        x,
                        40. + 23. * row as f32,
                        (column * 5 + row) * 10,
                    )
                })
            })
            .collect::<Vec<_>>();
        let tables = detect(&lines, 400.);
        assert_eq!(tables.len(), 1);
        assert_eq!(tables[0].cells, data);
    }

    #[test]
    fn places_tables_using_prose_even_outside_the_selected_ocr_lines() {
        let mut lines = two_columns();
        lines.insert(0, line("Footer first in OCR", 40., 197., 90));
        let tables = detect(&lines, 400.);
        assert!(matches!(
            items(lines, tables).as_slice(),
            [ScanItem::Table(_), ScanItem::Line(footer)] if footer.text == "Footer first in OCR"
        ));

        let mut lines = two_columns();
        lines.push(line("Heading last in OCR", 40., 20., 90));
        let tables = detect(&lines, 400.);
        assert!(matches!(
            items(lines, tables).as_slice(),
            [ScanItem::Line(heading), ScanItem::Table(_)] if heading.text == "Heading last in OCR"
        ));

        let mut lines = two_columns();
        lines.insert(0, line("Footer first in OCR", 40., 197., 90));
        lines.push(line("Heading last in OCR", 40., 20., 91));
        assert!(detect(&lines, 400.).is_empty());
    }

    #[test]
    fn leaves_uncertain_rows_and_interleaved_prose_in_the_original_order() {
        let mut uncertain = two_columns();
        uncertain[5].words[0].confidence = Some(42.);
        assert!(detect(&uncertain, 400.).is_empty());

        let mut interleaved = two_columns();
        interleaved.insert(4, line("Read the packing guide.", 40., 105., 45));
        let tables = detect(&interleaved, 400.);
        assert!(tables.is_empty());
        let remaining = items(interleaved, tables);
        assert!(
            matches!(&remaining[4], ScanItem::Line(line) if line.text == "Read the packing guide.")
        );
        assert_eq!(remaining.len(), 9);
    }

    #[test]
    fn declines_left_numbered_lists_and_right_to_left_cells() {
        let mut numbered = two_columns();
        for index in 0..4 {
            numbered[index] = line(
                &format!("{}", index + 1),
                40.,
                70. + 23. * index as f32,
                index * 10,
            );
            numbered[index + 4] = line(
                "Packing note",
                264.,
                71. + 23. * index as f32,
                (index + 4) * 10,
            );
        }
        assert!(detect(&numbered, 400.).is_empty());

        let mut rtl = two_columns();
        rtl[1] = line("نص", 40., 93., 10);
        assert!(detect(&rtl, 400.).is_empty());
    }

    #[test]
    fn rejects_backward_words_across_cells_and_overlapping_rows() {
        let mut backward = two_columns();
        let right = backward.remove(4);
        let mut first = backward.remove(0);
        first.words[0].sequence = 401;
        first
            .words
            .insert(0, right.words.into_iter().next().unwrap());
        first.text = "Amount Product".into();
        backward.insert(0, first);
        assert!(detect(&backward, 400.).is_empty());

        let mut overlapping = two_columns();
        for line in &mut overlapping {
            line.bottom += 13.;
            for word in &mut line.words {
                word.bottom += 13.;
            }
        }
        assert!(detect(&overlapping, 400.).is_empty());
    }

    #[test]
    fn leaves_aligned_prose_as_lines_even_when_every_lane_is_compact() {
        let lines = (0..12)
            .map(|index| {
                line(
                    ["Short notes", "Parcel guidance", "More advice"][index / 4],
                    40. + 120. * (index / 4) as f32,
                    40. + 23. * (index % 4) as f32,
                    index * 10,
                )
            })
            .collect::<Vec<_>>();
        assert!(detect(&lines, 400.).is_empty());
    }
}
