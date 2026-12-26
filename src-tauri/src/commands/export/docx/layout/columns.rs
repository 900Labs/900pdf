use super::{row_line, run_line, Line, Row, Run};

const MIN_LINES: usize = 3;
const ANCHOR_TOLERANCE: f32 = 8.;
const MIN_GUTTER: f32 = 18.;
const MAX_ANCHORS: usize = 8;

/// Find an unambiguous pair of consistently aligned text lanes. Rows spanning
/// the gutter divide the page into sections with independent reading orders.
pub(super) fn order(rows: &[Row], page_width: f32) -> Option<Vec<Vec<Line>>> {
    if rows.len() < MIN_LINES || rows.iter().any(|row| row.runs.len() > 2) {
        return None;
    }
    let anchors = anchors(rows);
    if anchors.len() > MAX_ANCHORS {
        return None;
    }

    let mut matched = None;
    for (index, &left) in anchors.iter().enumerate() {
        for &right in &anchors[index + 1..] {
            if left > page_width * 0.35
                || !(page_width * 0.30..=page_width * 0.76).contains(&right)
                || right - left < (page_width * 0.24).max(48.)
            {
                continue;
            }
            if let Some(layout) = section_flows(rows, left, right, page_width) {
                if matched.is_some() {
                    return None;
                }
                matched = Some(layout);
            }
        }
    }
    matched
}

fn anchors(rows: &[Row]) -> Vec<f32> {
    let mut starts = rows
        .iter()
        .flat_map(|row| row.runs.iter().map(|run| run.left))
        .collect::<Vec<_>>();
    starts.sort_by(f32::total_cmp);

    let mut anchors = Vec::new();
    let mut start = 0;
    while start < starts.len() {
        let count =
            starts[start..].partition_point(|left| *left - starts[start] <= ANCHOR_TOLERANCE);
        if count >= MIN_LINES {
            anchors.push(starts[start + (count - 1) / 2]);
        }
        start += count;
    }
    anchors
}

enum Placement<'a> {
    Left(&'a Run),
    Right(&'a Run),
    Both(&'a Run, &'a Run),
    Span,
}

fn placement(row: &Row, left: f32, right: f32) -> Option<Placement<'_>> {
    // Accept a modest paragraph indent but count repeated starts separately.
    let starts_left = |run: &Run| {
        (left - ANCHOR_TOLERANCE..=left + 30.).contains(&run.left)
            && run.right <= right - MIN_GUTTER
    };
    let starts_right = |run: &Run| (right - ANCHOR_TOLERANCE..=right + 30.).contains(&run.left);
    match row.runs.as_slice() {
        [first, second]
            if starts_left(first)
                && starts_right(second)
                && second.left - first.right >= MIN_GUTTER =>
        {
            Some(Placement::Both(first, second))
        }
        [run] if starts_left(run) => Some(Placement::Left(run)),
        [run] if starts_right(run) => Some(Placement::Right(run)),
        [_] => Some(Placement::Span),
        _ => None,
    }
}

fn section_flows(rows: &[Row], left: f32, right: f32, page_width: f32) -> Option<Vec<Vec<Line>>> {
    let placements = rows
        .iter()
        .map(|row| placement(row, left, right))
        .collect::<Option<Vec<_>>>()?;
    for (pair, place) in rows.windows(2).zip(placements.windows(2)) {
        if pair[0].bottom > pair[1].top + 2.
            && place.iter().any(|place| matches!(place, Placement::Span))
        {
            return None;
        }
    }
    let mut flows = Vec::new();
    let mut reordered = false;
    let mut first = 0;
    while first < rows.len() {
        if matches!(placements[first], Placement::Span) {
            let count = placements[first..]
                .iter()
                .take_while(|place| matches!(place, Placement::Span))
                .count();
            let end = first + count;
            flows.push(rows[first..end].iter().map(row_line).collect());
            first = end;
            continue;
        }
        let count = placements[first..]
            .iter()
            .take_while(|place| !matches!(place, Placement::Span))
            .count();
        let end = first + count;
        let section = &rows[first..end];
        let mut left_runs = Vec::new();
        let mut right_runs = Vec::new();
        for (row, place) in section.iter().zip(&placements[first..end]) {
            match place {
                Placement::Left(run) => left_runs.push((row, *run)),
                Placement::Right(run) => right_runs.push((row, *run)),
                Placement::Both(left_run, right_run) => {
                    left_runs.push((row, *left_run));
                    right_runs.push((row, *right_run));
                }
                Placement::Span => unreachable!("section excludes spanning rows"),
            }
        }
        if parallel_lanes(&left_runs, &right_runs, left, right, page_width) {
            flows.push(
                left_runs
                    .into_iter()
                    .map(|(row, run)| run_line(row, run))
                    .collect(),
            );
            flows.push(
                right_runs
                    .into_iter()
                    .map(|(row, run)| run_line(row, run))
                    .collect(),
            );
            reordered = true;
        } else {
            // An unrecognized pair could be a sidebar, a form, or a complex
            // layout. Preserve PDFium's order for the page in those cases.
            if !left_runs.is_empty() && !right_runs.is_empty() {
                return None;
            }
            flows.push(section.iter().map(row_line).collect());
        }
        first = end;
    }
    reordered.then_some(flows)
}

type Lane<'a> = [(&'a Row, &'a Run)];

fn parallel_lanes(
    left: &Lane<'_>,
    right: &Lane<'_>,
    left_x: f32,
    right_x: f32,
    page_width: f32,
) -> bool {
    let reliable_lane = |lines: &Lane<'_>, anchor: f32| {
        let aligned = lines
            .iter()
            .filter(|(_, run)| (run.left - anchor).abs() <= ANCHOR_TOLERANCE)
            .count();
        let legible_width = (page_width * 0.10).max(36.);
        let has_body = lines
            .iter()
            .filter(|(_, run)| {
                run.right - run.left >= legible_width
                    && run
                        .text
                        .split_whitespace()
                        .filter(|word| word.chars().any(char::is_alphabetic))
                        .take(2)
                        .count()
                        >= 2
            })
            .take(2)
            .count()
            == 2;
        aligned >= MIN_LINES
            && aligned * 4 >= lines.len() * 3
            && has_body
            && lines
                .windows(2)
                .all(|pair| pair[0].0.bottom <= pair[1].0.top + 2.)
    };
    if !reliable_lane(left, left_x) || !reliable_lane(right, right_x) {
        return false;
    }

    let (left_top, left_bottom) = (left[0].0.top, left[left.len() - 1].0.bottom);
    let (right_top, right_bottom) = (right[0].0.top, right[right.len() - 1].0.bottom);
    let left_height = left_bottom - left_top;
    let right_height = right_bottom - right_top;
    let overlap = left_bottom.min(right_bottom) - left_top.max(right_top);
    let line_size = left[0].1.size.max(right[0].1.size);
    overlap >= left_height.max(right_height) * 0.65
        && (left_top - right_top).abs() <= line_size * 2.
        && (left_bottom - right_bottom).abs() <= line_size * 2.
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(top: f32, runs: &[(&str, f32, f32)]) -> Row {
        Row {
            top,
            bottom: top + 10.,
            baseline: top + 8.,
            runs: runs
                .iter()
                .map(|(text, left, right)| Run {
                    text: (*text).into(),
                    left: *left,
                    right: *right,
                    size: 12.,
                })
                .collect(),
        }
    }

    #[test]
    fn reads_columns_before_crossing_spanning_text() {
        let mut rows = vec![
            row(10., &[("Opening title", 130., 380.)]),
            row(30., &[("Left  with space", 55., 140.)]),
            row(34., &[("Right first", 300., 390.)]),
            row(46., &[("Left continues", 55., 145.)]),
            row(50., &[("Right continues", 300., 395.)]),
            row(62., &[("Left last", 55., 110.)]),
            row(66., &[("Right last", 300., 370.)]),
            row(96., &[("Spanning section title", 65., 420.)]),
        ];
        for index in 0..3 {
            rows.push(row(
                126. + 16. * index as f32,
                &[
                    ("Left second section", 55., 170.),
                    ("Right second section", 300., 430.),
                ],
            ));
        }
        rows.push(row(210., &[("Footer", 234., 280.)]));
        let flows = order(&rows, 520.).unwrap();
        let text = flows
            .iter()
            .map(|flow| {
                flow.iter()
                    .map(|line| line.text.as_str())
                    .collect::<Vec<_>>()
            })
            .collect::<Vec<_>>();
        assert_eq!(
            text,
            vec![
                vec!["Opening title"],
                vec!["Left  with space", "Left continues", "Left last"],
                vec!["Right first", "Right continues", "Right last"],
                vec!["Spanning section title"],
                vec!["Left second section"; 3],
                vec!["Right second section"; 3],
                vec!["Footer"],
            ]
        );
    }

    #[test]
    fn refuses_indented_prose_and_short_sidebars() {
        let prose = (0..6)
            .map(|index| {
                let left = if index % 2 == 0 { 55. } else { 77. };
                row(
                    30. + index as f32 * 15.,
                    &[("Ordinary sentence", left, 170.)],
                )
            })
            .collect::<Vec<_>>();
        assert!(order(&prose, 520.).is_none());

        let sidebar = (0..9)
            .map(|index| {
                let mut runs = vec![("Left body", 55., 150.)];
                if (3..6).contains(&index) {
                    runs.push(("Small sidebar", 300., 390.));
                }
                row(30. + index as f32 * 15., &runs)
            })
            .collect::<Vec<_>>();
        assert!(order(&sidebar, 520.).is_none());
    }
    #[test]
    fn refuses_uneven_numeric_grids_even_with_a_wide_header() {
        let rows = vec![
            row(
                30.,
                &[
                    ("Inventory label", 55., 152.),
                    ("Retail price in store", 300., 423.),
                ],
            ),
            row(46., &[("First item", 55., 112.), ("15.25", 300., 331.)]),
            row(62., &[("Missing value", 55., 135.)]),
            row(78., &[("Third item", 55., 120.), ("17.30", 300., 331.)]),
        ];
        assert!(order(&rows, 520.).is_none());
    }

    #[test]
    fn refuses_columns_that_cross_an_interleaved_spanning_row() {
        let mut rows = (0..6)
            .map(|index| {
                row(
                    30. + index as f32 * 15.,
                    &[("Left prose", 55., 150.), ("Right prose", 300., 390.)],
                )
            })
            .collect::<Vec<_>>();
        rows.insert(3, row(65., &[("Overlapping span", 80., 440.)]));
        assert!(order(&rows, 520.).is_none());
    }
}
