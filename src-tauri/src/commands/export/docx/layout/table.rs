//! Recognize short, consistently aligned table rows before ordering prose columns.

use super::{Row, Run, TableMatch, MAX_TABLE_COLUMNS, MAX_TABLE_ROWS};

const MIN_ROWS: usize = 3;
const MAX_CELL_BYTES: usize = 192;
const MAX_CELL_CHARS: usize = 48;
const MAX_CELL_WORDS: usize = 5;
const LEFT: u8 = 1;
const RIGHT: u8 = 2;
const CENTER: u8 = 4;

pub(super) fn detect(rows: &[Row], page_width: f32) -> Vec<TableMatch> {
    detect_aligned(rows, page_width, |_| true, has_table_content, false)
}

pub(super) fn detect_scan(rows: &[Row], page_width: f32, reliable: &[bool]) -> Vec<TableMatch> {
    detect_aligned(
        rows,
        page_width,
        |index| reliable[index],
        has_scanned_values,
        true,
    )
}

fn detect_aligned(
    rows: &[Row],
    page_width: f32,
    reliable: impl Fn(usize) -> bool,
    has_content: fn(&[Row]) -> bool,
    require_disjoint_rows: bool,
) -> Vec<TableMatch> {
    let mut matched = Vec::new();
    if !page_width.is_finite() || page_width <= 0. {
        return matched;
    }

    let mut start = 0;
    while start < rows.len() {
        let first = &rows[start];
        let Some(font) = reliable(start)
            .then(|| row_font(first, page_width))
            .flatten()
        else {
            start += 1;
            continue;
        };
        let mut anchors = [LEFT | RIGHT | CENTER; MAX_TABLE_COLUMNS];
        let mut end = start + 1;
        let mut pitch = None;
        while let Some(next) = rows.get(end) {
            let previous = &rows[end - 1];
            let step = midpoint(next) - midpoint(previous);
            if !reliable(end)
                || (require_disjoint_rows && next.top < previous.bottom)
                || next.runs.len() != first.runs.len()
                || !row_font(next, page_width)
                    .is_some_and(|size| (font * 0.65..=font * 1.6).contains(&size))
                || !valid_step(step, font)
                || pitch.is_some_and(|expected| !similar_step(step, expected))
                || !aligns(first, next, &mut anchors)
            {
                break;
            }
            pitch.get_or_insert(step);
            end += 1;
        }

        let group = &rows[start..end];
        if (MIN_ROWS..=MAX_TABLE_ROWS).contains(&group.len())
            && has_content(group)
            && pitch.is_some_and(|pitch| !ambiguous_boundary(rows, start, end, pitch))
        {
            // Every input run in this range is copied exactly once. Other rows
            // remain with the caller for ordinary text layout.
            matched.push(TableMatch {
                range: start..end,
                cells: group
                    .iter()
                    .map(|row| row.runs.iter().map(|run| run.text.clone()).collect())
                    .collect(),
            });
        }
        start = end;
    }
    matched
}

fn row_font(row: &Row, page_width: f32) -> Option<f32> {
    if !(2..=MAX_TABLE_COLUMNS).contains(&row.runs.len())
        || !row.top.is_finite()
        || !row.bottom.is_finite()
        || row.bottom <= row.top
    {
        return None;
    }
    let mut max_font = 0f32;
    for run in &row.runs {
        if !(run.size > 0. && run.size <= page_width)
            || !(run.left >= -0.5 && run.right > run.left && run.right <= page_width + 0.5)
            || !compact_cell(&run.text)
        {
            return None;
        }
        max_font = max_font.max(run.size);
    }
    if row.runs.windows(2).any(|pair| {
        let gutter = (pair[0].size.max(pair[1].size) * 0.9).max(10.);
        pair[1].left - pair[0].right < gutter
    }) {
        return None;
    }
    Some(max_font)
}

fn compact_cell(text: &str) -> bool {
    if text.len() > MAX_CELL_BYTES {
        return false;
    }
    let text = text.trim();
    !text.is_empty()
        && text.chars().count() <= MAX_CELL_CHARS
        && text.split_whitespace().count() <= MAX_CELL_WORDS
        && !text.contains(['\n', '\r', '\u{2028}', '\u{2029}', '\u{2026}'])
        && !text.contains("..")
        && !text.ends_with(['.', '!', '?', '。', '！', '？', '؟', '।'])
}

fn midpoint(row: &Row) -> f32 {
    row.top + (row.bottom - row.top) * 0.5
}

fn valid_step(step: f32, font: f32) -> bool {
    step >= (font * 0.7).max(5.) && step <= (font * 3.).max(30.)
}

fn similar_step(step: f32, expected: f32) -> bool {
    step.is_finite() && (step - expected).abs() <= (expected * 0.25).max(3.)
}

fn matching_edges(anchor: &Run, run: &Run) -> u8 {
    let tolerance = (anchor.size.max(run.size) * 0.22).clamp(2., 4.);
    let left = anchor.left - run.left;
    let right = anchor.right - run.right;
    let mut edges = 0;
    if left.abs() <= tolerance {
        edges |= LEFT;
    }
    if right.abs() <= tolerance {
        edges |= RIGHT;
    }
    if ((left + right) * 0.5).abs() <= tolerance {
        edges |= CENTER;
    }
    edges
}

fn aligns(first: &Row, next: &Row, anchors: &mut [u8; MAX_TABLE_COLUMNS]) -> bool {
    for ((anchor, run), edges) in first.runs.iter().zip(&next.runs).zip(anchors) {
        *edges &= matching_edges(anchor, run);
        if *edges == 0 {
            return false;
        }
    }
    true
}

fn has_table_content(rows: &[Row]) -> bool {
    if rows[0].runs.len() == 2 {
        // A compact text header is optional, but every subsequent right cell
        // must be a value, not a second column of prose.
        return rows[1..].iter().all(|row| numeric_cell(&row.runs[1].text));
    }

    // Three or more short aligned lanes can be a text table. In a fully
    // textual row, require short labels rather than sentence-like fragments.
    rows.iter().all(|row| {
        row.runs.iter().any(|run| numeric_cell(&run.text))
            || row
                .runs
                .iter()
                .all(|run| run.text.split_whitespace().count() <= 3)
    })
}

fn has_scanned_values(rows: &[Row]) -> bool {
    // Word positions alone cannot distinguish several short columns of prose
    // from a table. Require at least one recurring value lane below a possible
    // header. Keep the original value string, including punctuation and zeros.
    let columns = rows[0].runs.len();
    let first_value_column = usize::from(columns == 2);
    (first_value_column..columns).any(|column| {
        rows[1..]
            .iter()
            .all(|row| numeric_cell(&row.runs[column].text))
    })
}

fn numeric_cell(text: &str) -> bool {
    let text = text.trim();
    let text = text
        .strip_prefix('(')
        .and_then(|inner| inner.strip_suffix(')'))
        .unwrap_or(text);
    let text = text.strip_prefix(['+', '-', '−']).unwrap_or(text);
    let text = text
        .strip_prefix(['$', '£', '€', '¥'])
        .unwrap_or(text)
        .trim();
    let text = text.strip_suffix('%').unwrap_or(text).trim_end();

    number_with_separators(text, '.', ',') || number_with_separators(text, ',', '.')
}

fn number_with_separators(text: &str, decimal: char, grouping: char) -> bool {
    let ascii_digits =
        |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
    let (integer, fraction) = text
        .split_once(decimal)
        .map_or((text, None), |(before, after)| (before, Some(after)));
    if fraction.is_some_and(|part| !ascii_digits(part)) {
        return false;
    }
    let mut groups = integer.split(grouping);
    let head = groups.next().unwrap_or_default();
    ascii_digits(head)
        && (!integer.contains(grouping)
            || (head.len() <= 3 && groups.all(|chunk| chunk.len() == 3 && ascii_digits(chunk))))
}

fn ambiguous_boundary(rows: &[Row], start: usize, end: usize, pitch: f32) -> bool {
    let first = &rows[start];
    let last = &rows[end - 1];
    let before = start.checked_sub(1).map(|index| &rows[index]);
    let after = rows.get(end);
    // An adjacent row at table cadence that still shares an anchor may be a
    // merged or missing cell. Avoid turning only part of that block into a table.
    [(before, first), (after, last)]
        .into_iter()
        .any(|(nearby, edge)| {
            nearby.is_some_and(|nearby| {
                similar_step((midpoint(nearby) - midpoint(edge)).abs(), pitch)
                    && nearby.runs.iter().take(MAX_TABLE_COLUMNS + 1).any(|run| {
                        edge.runs
                            .iter()
                            .any(|anchor| matching_edges(anchor, run) != 0)
                            || edge.runs.windows(2).any(|pair| {
                                let gutter_center = (pair[0].right + pair[1].left) * 0.5;
                                run.left < gutter_center && gutter_center < run.right
                            })
                    })
            })
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDTH: f32 = 612.;

    fn row(top: f32, cells: &[(f32, f32, &str)]) -> Row {
        Row {
            top,
            bottom: top + 12.,
            baseline: top + 8.,
            runs: cells
                .iter()
                .map(|&(left, right, text)| Run {
                    text: text.into(),
                    left,
                    right,
                    size: 12.,
                })
                .collect(),
        }
    }

    #[test]
    fn preserves_every_cell_in_a_text_table_and_leaves_other_rows_to_prose() {
        let rows = [
            row(10., &[(48., 260., "Introductory paragraph.")]),
            row(
                65.,
                &[
                    (48., 70., "Name"),
                    (170., 223., "Category"),
                    (290., 320., "Region"),
                ],
            ),
            row(
                83.,
                &[
                    (48., 105., " Résumé  "),
                    (170., 205., "Paper"),
                    (290., 328., "Åland"),
                ],
            ),
            row(
                100.,
                &[
                    (49., 96., "Folder"),
                    (170., 211., "Office"),
                    (291., 332., "North"),
                ],
            ),
            row(145., &[(49., 268., "Closing paragraph.")]),
        ];
        let tables = detect(&rows, WIDTH);
        assert_eq!(tables.len(), 1);
        assert_eq!(tables[0].range, 1..4);
        assert_eq!(
            tables[0].cells,
            [
                ["Name", "Category", "Region"],
                [" Résumé  ", "Paper", "Åland"],
                ["Folder", "Office", "North"],
            ]
        );
    }

    #[test]
    fn recognizes_a_two_column_table_with_right_aligned_numbers() {
        let rows = [
            row(30., &[(70., 120., "Product"), (251., 300., "Amount")]),
            row(50., &[(70., 95., "Tape"), (260., 300., "-4.50")]),
            row(70., &[(70., 103., "Paper"), (257., 300., "€10,50")]),
            row(90., &[(70., 90., "Ink"), (245., 300., "1,234.50")]),
        ];
        let tables = detect(&rows, WIDTH);
        assert_eq!(tables.len(), 1);
        assert_eq!(tables[0].range, 0..4);
        assert_eq!(tables[0].cells[2], ["Paper", "€10,50"]);
    }

    #[test]
    fn rejects_parallel_prose_number_like_punctuation_and_short_matches() {
        let rows: Vec<_> = (0..5)
            .map(|index| {
                row(
                    index as f32 * 15.,
                    &[
                        (60., 170., "A phrase in prose"),
                        (340., 440., "Another phrase"),
                    ],
                )
            })
            .collect();
        assert!(detect(&rows, WIDTH).is_empty());
        assert!(detect(&rows[..2], WIDTH).is_empty());

        let rows: Vec<_> = (0..5)
            .map(|index| {
                row(
                    index as f32 * 15.,
                    &[
                        (60., 150., "First short prose line"),
                        (225., 297., "Second short prose line"),
                        (420., 510., "Words in last column"),
                    ],
                )
            })
            .collect();
        assert!(detect(&rows, WIDTH).is_empty());

        for invalid in ["1.2.3", "10 kg", "++4", "...", "-", "1,2.3", "3,000,0"] {
            assert!(!numeric_cell(invalid), "{invalid}");
        }
        for value in ["12", "15%", "−2", "(200.00)", "€3.999,01", "1,234,000"] {
            assert!(numeric_cell(value), "{value}");
        }
    }

    #[test]
    fn leaves_the_whole_block_as_prose_when_a_neighbor_has_missing_or_merged_cells() {
        let regular = [
            (60., 95., "North"),
            (200., 230., "Large"),
            (340., 370., "Gold"),
        ];
        let mut rows = vec![row(10., &regular), row(30., &regular), row(50., &regular)];
        assert_eq!(detect(&rows, WIDTH).len(), 1);
        rows.push(row(70., &[(60., 95., "South"), (340., 363., "Silver")]));
        rows.extend([row(90., &regular), row(110., &regular), row(130., &regular)]);
        assert!(detect(&rows, WIDTH).is_empty());
        rows[3] = row(
            70.,
            &[(60., 248., "Text spans two cells"), (340., 363., "Silver")],
        );
        assert!(detect(&rows, WIDTH).is_empty());
        rows[3] = row(70., &[(120., 174., "Merged note")]);
        assert!(detect(&rows, WIDTH).is_empty());
    }

    #[test]
    fn does_not_materialize_or_split_an_oversized_aligned_block() {
        let cells = [
            (60., 95., "North"),
            (200., 230., "Large"),
            (340., 370., "Gold"),
        ];
        let rows: Vec<_> = (0..=MAX_TABLE_ROWS)
            .map(|index| row(index as f32 * 18., &cells))
            .collect();
        assert_eq!(
            detect(&rows[..MAX_TABLE_ROWS], WIDTH)[0].cells.len(),
            MAX_TABLE_ROWS
        );
        assert!(detect(&rows, WIDTH).is_empty());
    }
}
