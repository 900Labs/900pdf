//! Write reviewed tables as literal text cells in a standalone Excel workbook.
use std::fs::File;
use std::io::{self, BufWriter, Seek, Write};

use zip::{result::ZipError, write::SimpleFileOptions, CompressionMethod, DateTime, ZipWriter};

use super::{TableReviewRow, MAX_CELL_BYTES, MAX_COLUMNS, MAX_PAGES, MAX_ROWS, MAX_TEXT_BYTES};
use crate::commands::ocr::SearchablePdfJob;
use crate::utils::error::{AppError, AppResult};

const MAX_WORKBOOK_SHEETS: usize = 256;
const XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
const SHEET_NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const REL_NS: &str = "http://schemas.openxmlformats.org/package/2006/relationships";
const OFFICE_REL_NS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const CONTENT_NS: &str = "http://schemas.openxmlformats.org/package/2006/content-types";

pub(super) fn write_workbook(
    file: File,
    rows: &[TableReviewRow],
    job: &SearchablePdfJob<'_>,
) -> AppResult<()> {
    let output = write_package(BufWriter::new(file), rows, job)?;
    output.get_ref().sync_all()?;
    job.check()
}

fn write_package<W: Write + Seek>(
    output: W,
    rows: &[TableReviewRow],
    job: &SearchablePdfJob<'_>,
) -> AppResult<W> {
    let sheets = validated_sheets(rows, job)?;
    let mut zip = ZipWriter::new(output);
    write_content_types(&mut zip, sheets.len())?;

    start_part(&mut zip, "_rels/.rels")?;
    write!(
        zip,
        r#"{XML}<Relationships xmlns="{REL_NS}"><Relationship Id="rId1" Type="{OFFICE_REL_NS}/officeDocument" Target="xl/workbook.xml"/></Relationships>"#
    )?;

    start_part(&mut zip, "xl/workbook.xml")?;
    write!(
        zip,
        r#"{XML}<workbook xmlns="{SHEET_NS}" xmlns:r="{OFFICE_REL_NS}"><sheets>"#
    )?;
    for (index, rows) in sheets.iter().enumerate() {
        let id = index + 1;
        let (page, table) = (rows[0].page, rows[0].table);
        write!(
            zip,
            r#"<sheet name="Page {page} Table {table}" sheetId="{id}" r:id="rId{id}"/>"#
        )?;
    }
    zip.write_all(b"</sheets></workbook>")?;

    write_relationships(&mut zip, sheets.len())?;
    start_part(&mut zip, "xl/styles.xml")?;
    write!(zip, "{XML}{}", STYLES)?;

    for (index, rows) in sheets.into_iter().enumerate() {
        job.check()?;
        start_part(&mut zip, &format!("xl/worksheets/sheet{}.xml", index + 1))?;
        write_sheet(&mut zip, rows, job)?;
    }

    job.check()?;
    let mut output = zip.finish().map_err(zip_error)?;
    output.flush()?;
    job.check()?;
    Ok(output)
}

fn validated_sheets<'a>(
    rows: &'a [TableReviewRow],
    job: &SearchablePdfJob<'_>,
) -> AppResult<Vec<&'a [TableReviewRow]>> {
    job.check()?;
    if rows.is_empty() || rows.len() > MAX_ROWS {
        return Err(workbook_limit());
    }
    let mut sheets = Vec::new();
    let mut previous = (0, 0);
    let mut remaining = MAX_TEXT_BYTES;
    for sheet in rows.chunk_by(|a, b| a.page == b.page && a.table == b.table) {
        if sheets.len() == MAX_WORKBOOK_SHEETS {
            return Err(AppError::InvalidInput(format!(
                "Excel workbook export supports up to {MAX_WORKBOOK_SHEETS} tables."
            )));
        }
        let first = &sheet[0];
        let key = (first.page, first.table);
        if first.page == 0
            || first.page > MAX_PAGES
            || (first.page == previous.0 && first.table != previous.1 + 1)
            || (first.page != previous.0 && (first.page < previous.0 || first.table != 1))
        {
            return Err(invalid_rows());
        }
        for (index, row) in sheet.iter().enumerate() {
            job.check()?;
            if row.row as usize != index + 1
                || row.cells.len() < 2
                || row.cells.len() != row.uncertain.len()
            {
                return Err(invalid_rows());
            }
            if row.cells.len() > MAX_COLUMNS {
                return Err(workbook_limit());
            }
            for cell in &row.cells {
                if cell.len() > MAX_CELL_BYTES {
                    return Err(workbook_limit());
                }
                remaining = remaining
                    .checked_sub(cell.len())
                    .ok_or_else(workbook_limit)?;
            }
        }
        sheets.push(sheet);
        previous = key;
    }
    Ok(sheets)
}

fn write_content_types<W: Write + Seek>(zip: &mut ZipWriter<W>, sheets: usize) -> AppResult<()> {
    start_part(zip, "[Content_Types].xml")?;
    write!(
        zip,
        r#"{XML}<Types xmlns="{CONTENT_NS}">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="xml" ContentType="application/xml"/>
<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>
<Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/>"#
    )?;
    for index in 1..=sheets {
        write!(
            zip,
            r#"<Override PartName="/xl/worksheets/sheet{index}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>"#
        )?;
    }
    zip.write_all(b"</Types>")?;
    Ok(())
}

fn write_relationships<W: Write + Seek>(zip: &mut ZipWriter<W>, sheets: usize) -> AppResult<()> {
    start_part(zip, "xl/_rels/workbook.xml.rels")?;
    write!(zip, r#"{XML}<Relationships xmlns="{REL_NS}">"#)?;
    for index in 1..=sheets {
        write!(
            zip,
            r#"<Relationship Id="rId{index}" Type="{OFFICE_REL_NS}/worksheet" Target="worksheets/sheet{index}.xml"/>"#
        )?;
    }
    let styles = sheets + 1;
    write!(
        zip,
        r#"<Relationship Id="rId{styles}" Type="{OFFICE_REL_NS}/styles" Target="styles.xml"/></Relationships>"#
    )?;
    Ok(())
}

const STYLES: &str = r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">
<fonts count="1"><font><sz val="11"/><name val="Calibri"/></font></fonts>
<fills count="3">
<fill><patternFill patternType="none"/></fill>
<fill><patternFill patternType="gray125"/></fill>
<fill><patternFill patternType="solid"><fgColor rgb="FFFFF2CC"/><bgColor indexed="64"/></patternFill></fill>
</fills>
<borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders>
<cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>
<cellXfs count="2">
<xf numFmtId="49" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1" applyAlignment="1"><alignment vertical="top" wrapText="1"/></xf>
<xf numFmtId="49" fontId="0" fillId="2" borderId="0" xfId="0" applyNumberFormat="1" applyFill="1" applyAlignment="1"><alignment vertical="top" wrapText="1"/></xf>
</cellXfs>
<cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles>
</styleSheet>"#;

fn write_sheet(
    output: &mut impl Write,
    rows: &[TableReviewRow],
    job: &SearchablePdfJob<'_>,
) -> AppResult<()> {
    let mut widths = Vec::new();
    for row in rows {
        job.check()?;
        if widths.len() < row.cells.len() {
            widths.resize(row.cells.len(), 10);
        }
        for (cell, width) in row.cells.iter().zip(&mut widths) {
            let longest_line = cell
                .split(['\n', '\r'])
                .map(|line| line.chars().take(40).count())
                .max()
                .unwrap_or_default();
            *width = (*width).max(longest_line + 2);
        }
    }

    let columns = (0..widths.len()).map(column_name).collect::<Vec<_>>();
    let last = columns.last().ok_or_else(invalid_rows)?;
    let height = rows.len();
    write!(
        output,
        r#"{XML}<worksheet xmlns="{SHEET_NS}"><dimension ref="A1:{last}{height}"/><cols>"#
    )?;
    for (index, width) in widths.into_iter().enumerate() {
        let column = index + 1;
        write!(
            output,
            r#"<col min="{column}" max="{column}" width="{width}" customWidth="1"/>"#
        )?;
    }
    output.write_all(b"</cols><sheetData>")?;
    for row in rows {
        job.check()?;
        let number = row.row;
        write!(output, r#"<row r="{number}">"#)?;
        for ((cell, uncertain), column) in row.cells.iter().zip(&row.uncertain).zip(&columns) {
            let style = usize::from(*uncertain);
            write!(
                output,
                r#"<c r="{column}{number}" s="{style}" t="inlineStr"><is><t xml:space="preserve">"#
            )?;
            write_inline_text(output, cell)?;
            output.write_all(b"</t></is></c>")?;
        }
        output.write_all(b"</row>")?;
    }
    output.write_all(b"</sheetData></worksheet>")?;
    Ok(())
}

fn column_name(index: usize) -> String {
    let last = char::from(b'A' + (index % 26) as u8);
    if index < 26 {
        last.to_string()
    } else {
        let first = char::from(b'A' + (index / 26 - 1) as u8);
        format!("{first}{last}")
    }
}

fn write_inline_text(output: &mut impl Write, text: &str) -> io::Result<()> {
    let mut start = 0;
    for (offset, ch) in text.char_indices() {
        let entity = match ch {
            '&' => "&amp;",
            '<' => "&lt;",
            '>' => "&gt;",
            '"' => "&quot;",
            '\'' => "&apos;",
            '_' if looks_like_escape(&text.as_bytes()[offset..]) => "_x005F_",
            '\r'
            | '\u{0000}'..='\u{0008}'
            | '\u{000b}'..='\u{000c}'
            | '\u{000e}'..='\u{001f}'
            | '\u{fffe}'
            | '\u{ffff}' => {
                output.write_all(&text.as_bytes()[start..offset])?;
                write!(output, "_x{:04X}_", u32::from(ch))?;
                start = offset + ch.len_utf8();
                continue;
            }
            _ => continue,
        };
        output.write_all(&text.as_bytes()[start..offset])?;
        output.write_all(entity.as_bytes())?;
        start = offset + ch.len_utf8();
    }
    output.write_all(&text.as_bytes()[start..])
}

fn looks_like_escape(bytes: &[u8]) -> bool {
    match bytes {
        [b'_', b'x' | b'X', a, b, c, d, b'_', ..] => {
            [a, b, c, d].into_iter().all(u8::is_ascii_hexdigit)
        }
        _ => false,
    }
}

fn start_part<W: Write + Seek>(zip: &mut ZipWriter<W>, name: &str) -> AppResult<()> {
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Stored)
        .last_modified_time(DateTime::default());
    zip.start_file(name, options).map_err(zip_error)
}

fn invalid_rows() -> AppError {
    AppError::InvalidInput("The reviewed table rows are invalid.".into())
}

fn workbook_limit() -> AppError {
    AppError::InvalidInput("The reviewed tables exceed Excel workbook export limits.".into())
}

fn zip_error(_: ZipError) -> AppError {
    AppError::FileSystem("Could not write the Excel workbook package.".into())
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Read};

    use zip::ZipArchive;

    use super::*;
    use crate::commands::ocr::cancel_ocr_searchable_pdf;

    fn row(page: u32, table: u32, row: u32, cells: &[&str]) -> TableReviewRow {
        TableReviewRow {
            page,
            table,
            row,
            cells: cells.iter().map(|value| (*value).to_owned()).collect(),
            uncertain: vec![false; cells.len()],
        }
    }

    fn read_part(archive: &mut ZipArchive<Cursor<Vec<u8>>>, name: &str) -> String {
        let mut text = String::new();
        archive
            .by_name(name)
            .unwrap()
            .read_to_string(&mut text)
            .unwrap();
        text
    }

    #[test]
    fn writes_deterministic_editable_text_sheets_with_native_review_styles() {
        let text = "  Äpplen & <tea> \" ' _x0041_ _x0041_x0042_ \t\n\r\u{0001}\u{ffff}  ";
        let mut first = row(1, 1, 1, &["0007", "=1+1", "+001", "-003", "@SUM(B2)", text]);
        first.uncertain[5] = true;
        let mut last = row(3, 1, 1, &["Only left", "012,50"]);
        last.cells.resize(MAX_COLUMNS, String::new());
        last.uncertain.resize(MAX_COLUMNS, false);
        let rows = [
            first,
            row(1, 1, 2, &["Name", "Price"]),
            row(1, 2, 1, &["Runs", "008"]),
            last,
        ];
        let id = uuid::Uuid::new_v4().to_string();
        let job = SearchablePdfJob::new(&id, |_, _| {}).unwrap();
        let first = write_package(Cursor::new(Vec::new()), &rows, &job).unwrap();
        let second = write_package(Cursor::new(Vec::new()), &rows, &job).unwrap();
        assert_eq!(first.get_ref(), second.get_ref());

        let mut archive = ZipArchive::new(first).unwrap();
        assert_eq!(archive.len(), 8);
        let book = read_part(&mut archive, "xl/workbook.xml");
        for name in ["Page 1 Table 1", "Page 1 Table 2", "Page 3 Table 1"] {
            assert!(book.contains(name));
        }
        let sheet = read_part(&mut archive, "xl/worksheets/sheet1.xml");
        for expected in [
            ">0007</t>",
            ">=1+1</t>",
            ">+001</t>",
            ">-003</t>",
            ">@SUM(B2)</t>",
        ] {
            assert!(sheet.contains(expected));
        }
        assert!(sheet.contains(r#"<c r="F1" s="1" t="inlineStr"><is><t xml:space="preserve">"#));
        assert!(sheet.contains("  Äpplen &amp; &lt;tea&gt; &quot; &apos; _x005F_x0041_"));
        assert!(sheet.contains("_x005F_x0041_x005F_x0042_ \t\n_x000D__x0001__xFFFF_  "));
        assert!(!sheet.contains("<f"));
        let last = read_part(&mut archive, "xl/worksheets/sheet3.xml");
        assert!(last.contains(r#"<dimension ref="A1:DX1"/>"#));
        assert!(last.contains(r#"<c r="DX1" s="0" t="inlineStr">"#));
        let styles = read_part(&mut archive, "xl/styles.xml");
        assert!(styles.contains(r#"numFmtId="49""#));
        assert!(styles.contains(r#"fgColor rgb="FFFFF2CC""#));
        for part in archive.file_names() {
            let part = part.unwrap();
            assert!(!part.starts_with("docProps/"));
            assert!(!part.contains("externalLinks"));
        }
    }

    #[test]
    fn refuses_excessive_sheets_invalid_rows_and_canceled_jobs_before_writing() {
        let id = uuid::Uuid::new_v4().to_string();
        let job = SearchablePdfJob::new(&id, |_, _| {}).unwrap();
        let mut output = Cursor::new(Vec::new());
        let too_many = (1..=MAX_WORKBOOK_SHEETS as u32 + 1)
            .map(|page| row(page, 1, 1, &["Item", "Amount"]))
            .collect::<Vec<_>>();
        assert!(write_package(&mut output, &too_many, &job).is_err());
        let invalid = [
            row(3, 1, 1, &["Item", "Amount"]),
            row(3, 2, 2, &["Other", "42"]),
        ];
        assert!(write_package(&mut output, &invalid, &job).is_err());
        assert!(cancel_ocr_searchable_pdf(id));
        let valid = [row(1, 1, 1, &["Item", "Amount"])];
        assert!(write_package(&mut output, &valid, &job).is_err());
        assert!(output.get_ref().is_empty());
    }
}
