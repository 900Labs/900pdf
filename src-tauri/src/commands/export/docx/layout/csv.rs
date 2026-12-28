//! Reuse Word's positioned rows while retaining CSV's delimiter fallback.
use super::{positioned, project_glyph, table, DisplayedPage, PositionedPage, SourcePage};
use crate::commands::export::{
    parse_table_row,
    text_layer::{bounds_as_edges, visit_glyphs, LayerGlyph, PlainText},
};
use crate::pdf_engine::{geometry::PageGeometry, DocumentHandle};
use crate::utils::error::{AppError, AppResult};

pub(in crate::commands::export) type Table = Vec<Vec<String>>;

pub(in crate::commands::export) struct PageTables {
    pub(in crate::commands::export) tables: Vec<Table>,
    pub(in crate::commands::export) has_text: bool,
    pub(in crate::commands::export) excluded_hidden_text: bool,
}

pub(in crate::commands::export) fn extract_csv_tables(
    handle: &DocumentHandle,
    index: u32,
    include_hidden_text: bool,
) -> AppResult<PageTables> {
    extract_tables(handle, index, include_hidden_text, None)
}

pub(in super::super) fn extract_review_tables(
    handle: &DocumentHandle,
    index: u32,
    include_hidden_text: bool,
    source: SourcePage,
) -> AppResult<PageTables> {
    extract_tables(handle, index, include_hidden_text, Some(source))
}

fn extract_tables(
    handle: &DocumentHandle,
    index: u32,
    include_hidden_text: bool,
    source: Option<SourcePage>,
) -> AppResult<PageTables> {
    let index = u16::try_from(index)
        .map_err(|_| AppError::InvalidInput("Page index is out of range.".into()))?;
    let (page, positioned, width, hidden_lines) = handle.with_document(move |document| {
        let page = document.pages().get(index)?;
        let mut plain = PlainText::default();
        let Ok(text) = page.text() else {
            return Ok((plain.finish(), None, 0., Vec::new()));
        };
        let geometry = PageGeometry::from_page(&page)?;
        let displayed = match source {
            Some(SourcePage { crop, rotation }) => {
                DisplayedPage::from_geometry(crop, rotation, geometry)?
            }
            None => DisplayedPage::from_renderer(geometry)?,
        };
        let [width, height] = displayed.displayed_size();
        let can_position = displayed.allows_positioning() && text.len() <= positioned::MAX_GLYPHS;
        let mut visible = can_position.then(PositionedPage::default);
        let mut hidden = (can_position && include_hidden_text).then(PositionedPage::default);
        let mut has_visible = false;
        let mut source_line = 0;
        let mut hidden_lines = Vec::new();
        visit_glyphs(
            &text,
            displayed.raw_crop(),
            include_hidden_text,
            |item, glyph| {
                plain.push(glyph);
                match glyph {
                    LayerGlyph::Text {
                        ch,
                        bounds,
                        hidden: is_hidden,
                    } => {
                        let (active, other) = if is_hidden {
                            if hidden_lines.last() != Some(&source_line) {
                                hidden_lines.push(source_line);
                            }
                            (&mut hidden, &mut visible)
                        } else {
                            has_visible = true;
                            (&mut visible, &mut hidden)
                        };
                        if let Some(other) = other {
                            other.skip_glyph();
                        }
                        if let Some(candidate) = active {
                            let glyph = project_glyph(item, &displayed, bounds_as_edges(bounds));
                            if !glyph
                                .upright(ch, height)
                                .is_some_and(|glyph| candidate.glyph(glyph))
                            {
                                *active = None;
                            }
                        }
                    }
                    LayerGlyph::Separator(ch) => {
                        source_line += usize::from(ch == '\n');
                        for candidate in [&mut visible, &mut hidden].into_iter().flatten() {
                            candidate.whitespace(ch);
                        }
                    }
                    LayerGlyph::Omitted { .. } => {
                        for candidate in [&mut visible, &mut hidden].into_iter().flatten() {
                            candidate.skip_glyph();
                        }
                    }
                    LayerGlyph::IgnoredSpace => {}
                }
            },
        )?;
        // A hidden overlay may sit on top of existing digital text. Keep it
        // out of the geometry of mixed pages, while preserving delimiter rows.
        let positioned = if has_visible {
            visible
        } else {
            hidden_lines.clear();
            hidden
        };
        Ok((plain.finish(), positioned, width, hidden_lines))
    })?;

    let aligned = positioned.and_then(|candidate| candidate.rows(true));
    Ok(PageTables {
        tables: merge_tables(&page.text, aligned, width, &hidden_lines),
        has_text: page.has_text(),
        excluded_hidden_text: page.excluded_hidden_text,
    })
}

fn merge_tables(
    text: &str,
    positioned: Option<positioned::PositionedRows>,
    width: f32,
    hidden_lines: &[usize],
) -> Vec<Table> {
    let lines: Vec<_> = text
        .lines()
        .map(|line| (line, parse_table_row(line)))
        .collect();
    let mut starts = Vec::new();
    let mut covered = Vec::new();
    if let Some(mut page) = positioned {
        // Explicit delimiter rows take precedence, even if widely spaced
        // glyphs on the same row happen to form geometric columns.
        for row in &mut page.rows {
            if row.runs.iter().any(|run| run.text.contains(['|', '\t'])) {
                row.runs.clear();
            }
        }
        let mut row_lines = vec![Vec::new(); page.rows.len()];
        let mut line_rows = vec![None; lines.len()];
        for (line, row) in page.line_rows {
            if let Some(extent) = line_rows.get_mut(line) {
                let (source, parsed) = &lines[line];
                // A positioned run can end at a wide gutter and lose the
                // pending tab. Use the logical line unless it includes hidden
                // glyphs which could supply a delimiter absent from geometry.
                if parsed.is_some()
                    && source.trim().contains(['|', '\t'])
                    && hidden_lines.binary_search(&line).is_err()
                {
                    page.rows[row].runs.clear();
                }
                let (first, last) = extent.unwrap_or((row, row));
                *extent = Some((first.min(row), last.max(row)));
                row_lines[row].push(line);
            }
        }
        starts.resize_with(lines.len(), Vec::new);
        covered.resize(lines.len(), false);
        for matched in table::detect(&page.rows, width) {
            let sources = row_lines[matched.range.clone()].iter().flatten().copied();
            let Some(first) = sources.clone().min() else {
                continue;
            };
            // A PDFium line can touch multiple positioned rows. If its
            // delimiter interpretation spans outside this table, keep it
            // intact rather than duplicating or partially consuming it.
            if sources.clone().any(|line| {
                lines[line].1.is_some()
                    && line_rows[line].is_some_and(|(first, last)| {
                        !matched.range.contains(&first) || !matched.range.contains(&last)
                    })
            }) {
                continue;
            }
            starts[first].push(matched.cells);
            for line in sources {
                covered[line] = true;
            }
        }
    }

    let mut result = Vec::new();
    let mut delimiter_rows = Vec::new();
    for (index, (_, row)) in lines.into_iter().enumerate() {
        let uncovered = !covered.get(index).copied().unwrap_or_default();
        if let Some(row) = row.filter(|_| uncovered) {
            delimiter_rows.push(row);
        } else if !delimiter_rows.is_empty() {
            result.push(std::mem::take(&mut delimiter_rows));
        }
        if let Some(tables) = starts.get_mut(index) {
            result.append(tables);
        }
    }
    if !delimiter_rows.is_empty() {
        result.push(delimiter_rows);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::super::{Row, Run};
    use super::*;

    const INVOICE: [[&str; 3]; 3] = [
        ["Item", "Qty", "Unit"],
        ["Paper", "002", "12,50"],
        ["Ink", "015", "8,75"],
    ];

    fn row(cells: &[&str], top: f32) -> Row {
        Row {
            top,
            bottom: top + 8.,
            baseline: top + 8.,
            runs: cells
                .iter()
                .enumerate()
                .map(|(index, text)| {
                    let left = 20. + index as f32 * 80.;
                    Run {
                        text: (*text).into(),
                        left,
                        right: left + text.len() as f32 * 5.,
                        size: 12.,
                    }
                })
                .collect(),
        }
    }

    fn invoice_rows() -> Vec<Row> {
        INVOICE
            .iter()
            .enumerate()
            .map(|(index, cells)| row(cells, 50. + index as f32 * 14.))
            .collect()
    }

    #[test]
    fn aligns_invoice_once_between_delimiter_tables_in_source_order() {
        let mut rows = invoice_rows();
        rows.push(row(&["City |", "Units"], 110.));
        rows.push(row(&["Lund |", "007"], 124.));
        rows.push(row(&["Umeå |", "009"], 138.));
        let positioned = positioned::PositionedRows {
            rows,
            source_order: Vec::new(),
            line_rows: vec![(3, 0), (4, 1), (5, 2), (7, 3), (8, 4), (9, 5)],
        };
        let merged = merge_tables(
            "Key\tValue\r\nFirst\t010\r\n\r\nItem  Qty  Unit\r\nPaper  002  12,50\r\nInk  015  8,75\r\n\r\nCity | Units\r\nLund | 007\r\nUmeå | 009",
            Some(positioned),
            270.,
            &[],
        );
        assert_eq!(merged.len(), 3);
        assert_eq!(merged[0], [["Key", "Value"], ["First", "010"]]);
        assert_eq!(merged[1], INVOICE);
        assert_eq!(
            merged[2],
            [["City", "Units"], ["Lund", "007"], ["Umeå", "009"]]
        );
    }

    #[test]
    fn honors_source_tabs_lost_at_positioned_run_boundaries() {
        let positioned = || positioned::PositionedRows {
            rows: invoice_rows(),
            source_order: Vec::new(),
            line_rows: vec![(0, 0), (1, 1), (2, 2)],
        };
        let text = "Item\tQty Unit\nPaper\t002 12,50\nInk\t015 8,75";
        assert_eq!(
            merge_tables(text, Some(positioned()), 270., &[]),
            [[
                ["Item", "Qty Unit"],
                ["Paper", "002 12,50"],
                ["Ink", "015 8,75"]
            ]]
        );
        assert_eq!(
            merge_tables(text, Some(positioned()), 270., &[0, 1, 2]),
            [INVOICE]
        );
    }

    #[test]
    fn leaves_a_delimiter_line_intact_when_it_spans_two_layout_regions() {
        let mut rows = invoice_rows();
        rows.push(row(&["Outside"], 125.));
        let positioned = positioned::PositionedRows {
            rows,
            source_order: Vec::new(),
            line_rows: vec![(0, 0), (1, 1), (2, 2), (2, 3)],
        };
        let merged = merge_tables("Item\nPaper\nInk  015  8,75", Some(positioned), 270., &[]);
        assert_eq!(merged, [[["Ink", "015", "8,75"]]]);
    }

    #[test]
    fn preserves_delimited_rows_without_confident_geometry() {
        let merged = merge_tables("Intro\nName | Qty\nRice | 02\n\nX  Y\nZ  3", None, 0., &[]);
        assert_eq!(
            merged,
            [[["Name", "Qty"], ["Rice", "02"]], [["X", "Y"], ["Z", "3"]]]
        );
    }
}
