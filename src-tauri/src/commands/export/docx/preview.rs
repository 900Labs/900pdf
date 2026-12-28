//! Collect selectable and scan table candidates for review.
use lopdf::{Document, ObjectId};

use super::invalid_geometry;
use super::layout::{self, OcrInput, ScanTable, SourcePage};
use crate::commands::annotation_export::{page_rotation, visible_page_box};
use crate::commands::ocr::{DocxOcr, SearchablePdfJob};
use crate::pdf_engine::DocumentHandle;
use crate::utils::error::{AppError, AppResult};

const MAX_ROWS: usize = 5_000;
const MAX_COLUMNS: usize = 128;
const MAX_CELL_BYTES: usize = 4096;
const MAX_TEXT_BYTES: usize = 2 * 1024 * 1024;

pub(in crate::commands::export) struct PreviewPageTables {
    pub(in crate::commands::export) tables: Vec<PreviewTable>,
}

pub(in crate::commands::export) struct PreviewTable {
    pub(in crate::commands::export) cells: Vec<Vec<String>>,
    pub(in crate::commands::export) uncertain: Vec<Vec<bool>>,
}

pub(in crate::commands::export) fn extract_preview_tables(
    handle: &DocumentHandle,
    index: u32,
    source: &Document,
    id: ObjectId,
    include_hidden_text: bool,
    ocr: Option<(&DocxOcr, &SearchablePdfJob<'_>)>,
    recognize_mixed_pages: bool,
) -> AppResult<PreviewPageTables> {
    if let Some((_, job)) = ocr {
        job.check()?;
    }
    let crop = visible_page_box(source, id).map_err(|_| invalid_geometry())?;
    let rotation = u16::try_from(page_rotation(source, id).map_err(|_| invalid_geometry())?)
        .map_err(|_| invalid_geometry())?;
    let page = SourcePage { crop, rotation };
    let selectable =
        layout::extract_review_tables(handle, index, include_hidden_text, page)?.tables;
    let mut budget = PreviewBudget::default();
    for cells in &selectable {
        budget.record(cells)?;
    }
    let recognized = if let Some((engine, job)) = ocr {
        let page_index = u16::try_from(index).map_err(|_| invalid_geometry())?;
        let layout = layout::extract(
            handle,
            page_index,
            page,
            include_hidden_text,
            recognize_mixed_pages,
        )?;
        let recognized = match layout.ocr_input()? {
            input @ (OcrInput::Scan | OcrInput::Mixed) => {
                let mixed = matches!(input, OcrInput::Mixed);
                let page = engine.recognize_positioned_page(handle, index, job, mixed)?;
                layout.preview_ocr_tables(page, mixed)
            }
            OcrInput::TextLayer => Vec::new(),
            OcrInput::AmbiguousCrop => return Err(invalid_geometry()),
        };
        job.check()?;
        recognized
    } else {
        Vec::new()
    };

    for table in &recognized {
        budget.record(&table.cells)?;
    }
    let tables = selectable
        .into_iter()
        .map(|cells| {
            let uncertain = cells.iter().map(|row| vec![false; row.len()]).collect();
            PreviewTable { cells, uncertain }
        })
        .chain(recognized.into_iter().map(
            |ScanTable {
                 cells, uncertain, ..
             }| { PreviewTable { cells, uncertain } },
        ))
        .collect();
    Ok(PreviewPageTables { tables })
}

#[derive(Default)]
struct PreviewBudget {
    rows: usize,
    bytes: usize,
}

impl PreviewBudget {
    fn record(&mut self, table: &[Vec<String>]) -> AppResult<()> {
        self.rows += table.len();
        if self.rows > MAX_ROWS {
            return Err(too_much_content());
        }
        for row in table {
            if row.len() > MAX_COLUMNS {
                return Err(too_much_content());
            }
            for cell in row {
                self.bytes += cell.len();
                if cell.len() > MAX_CELL_BYTES || self.bytes > MAX_TEXT_BYTES {
                    return Err(too_much_content());
                }
            }
        }
        Ok(())
    }
}

fn too_much_content() -> AppError {
    AppError::InvalidInput("This page contains too much table content to review.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_page_limits_before_forming_the_review_rows() {
        let limits = [
            (
                PreviewBudget {
                    rows: MAX_ROWS,
                    bytes: 0,
                },
                vec![String::new(); 2],
            ),
            (
                PreviewBudget::default(),
                vec![String::new(); MAX_COLUMNS + 1],
            ),
            (
                PreviewBudget::default(),
                vec!["a".repeat(MAX_CELL_BYTES + 1), String::new()],
            ),
            (
                PreviewBudget {
                    rows: 0,
                    bytes: MAX_TEXT_BYTES - 1,
                },
                vec!["a".into(), "b".into()],
            ),
        ];
        for (mut budget, row) in limits {
            assert!(budget.record(&[row]).is_err());
        }
    }
}
