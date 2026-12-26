//! Stream editable WordprocessingML into a deterministic, self-contained package.
use std::io::{self, BufWriter, Seek, Write};

use zip::{result::ZipError, write::SimpleFileOptions, CompressionMethod, DateTime, ZipWriter};

use super::layout::{MAX_TABLE_COLUMNS, MAX_TABLE_ROWS};
use crate::utils::error::{AppError, AppResult};

const CONTENT_TYPES: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
  <Override PartName="/word/document.xml"
    ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
  <Override PartName="/word/styles.xml"
    ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>
</Types>"#;

const PACKAGE_RELATIONSHIPS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument"
    Target="word/document.xml"/>
</Relationships>"#;

const DOCUMENT_RELATIONSHIPS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles"
    Target="styles.xml"/>
</Relationships>"#;

const STYLES: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:styles xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">
  <w:style w:type="paragraph" w:default="1" w:styleId="Normal">
    <w:name w:val="Normal"/>
    <w:qFormat/>
  </w:style>
  <w:style w:type="paragraph" w:styleId="Heading1">
    <w:name w:val="heading 1"/>
    <w:basedOn w:val="Normal"/>
    <w:next w:val="Normal"/>
    <w:qFormat/>
    <w:pPr>
      <w:keepNext/>
      <w:keepLines/>
      <w:spacing w:before="240" w:after="120"/>
      <w:outlineLvl w:val="0"/>
    </w:pPr>
    <w:rPr><w:b/><w:sz w:val="32"/></w:rPr>
  </w:style>
</w:styles>"#;

const DOCUMENT: &str = "word/document.xml";
const DOCUMENT_START: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>"#;
const TABLE_STYLE: &[u8] = br#"<w:tblPr><w:tblW w:w="5000" w:type="pct"/><w:tblBorders>
<w:top w:val="single" w:sz="4"/><w:left w:val="single" w:sz="4"/>
<w:bottom w:val="single" w:sz="4"/><w:right w:val="single" w:sz="4"/>
<w:insideH w:val="single" w:sz="4"/><w:insideV w:val="single" w:sz="4"/>
</w:tblBorders><w:tblLayout w:type="fixed"/><w:tblCellMar>
<w:top w:w="60" w:type="dxa"/><w:left w:w="100" w:type="dxa"/>
<w:bottom w:w="60" w:type="dxa"/><w:right w:w="100" w:type="dxa"/>
</w:tblCellMar></w:tblPr>"#;
const TABLE_SEPARATOR_PROPERTIES: &[u8] =
    br#"<w:spacing w:before="0" w:after="0" w:line="20" w:lineRule="exact"/>
<w:rPr><w:sz w:val="2"/></w:rPr></w:pPr></w:p>"#;
const TABLE_GRID_WIDTH_TWIPS: usize = 9_000;

const STATIC_PARTS: &[(&str, &str)] = &[
    ("[Content_Types].xml", CONTENT_TYPES),
    ("_rels/.rels", PACKAGE_RELATIONSHIPS),
    ("word/_rels/document.xml.rels", DOCUMENT_RELATIONSHIPS),
    ("word/styles.xml", STYLES),
];

#[derive(Clone, Copy)]
pub(super) enum ParagraphStyle {
    Body,
    Heading,
}

pub(super) struct DocxPackage<W: Write + Seek> {
    zip: ZipWriter<BufWriter<W>>,
    page_break_before: bool,
    previous_table: bool,
}

impl<W: Write + Seek> DocxPackage<W> {
    pub(super) fn new(output: W) -> AppResult<Self> {
        let mut zip = ZipWriter::new(BufWriter::new(output));
        // Normalize the ZIP creator and attributes across desktop platforms.
        let options = SimpleFileOptions::default()
            .system(zip::System::Unix)
            .compression_method(CompressionMethod::Stored)
            .last_modified_time(DateTime::default())
            .unix_permissions(0o644);
        for (name, xml) in STATIC_PARTS {
            zip.start_file(*name, options).map_err(zip_error)?;
            zip.write_all(xml.as_bytes())?;
        }
        zip.start_file(DOCUMENT, options).map_err(zip_error)?;
        zip.write_all(DOCUMENT_START.as_bytes())?;
        Ok(Self {
            zip,
            page_break_before: false,
            previous_table: false,
        })
    }

    pub(super) fn write_paragraph(&mut self, text: &str, style: ParagraphStyle) -> AppResult<()> {
        let heading = matches!(style, ParagraphStyle::Heading);
        // Headings already have space above them in their paragraph style.
        let space_after_table =
            self.previous_table && !self.page_break_before && !heading && !text.is_empty();
        self.zip.write_all(b"<w:p>")?;
        if heading || self.page_break_before || space_after_table {
            self.zip.write_all(b"<w:pPr>")?;
            if heading {
                self.zip.write_all(br#"<w:pStyle w:val="Heading1"/>"#)?;
            }
            if self.page_break_before {
                self.zip.write_all(b"<w:pageBreakBefore/>")?;
            }
            if space_after_table {
                self.zip.write_all(br#"<w:spacing w:before="80"/>"#)?;
            }
            self.zip.write_all(b"</w:pPr>")?;
        }
        if !text.is_empty() {
            self.zip.write_all(b"<w:r>")?;
            write_run_text(&mut self.zip, text)?;
            self.zip.write_all(b"</w:r>")?;
        }
        self.zip.write_all(b"</w:p>")?;
        self.page_break_before = false;
        self.previous_table = false;
        Ok(())
    }

    pub(super) fn write_table(&mut self, rows: &[Vec<String>]) -> AppResult<()> {
        let columns = rows.first().map_or(0, Vec::len);
        if !(2..=MAX_TABLE_COLUMNS).contains(&columns)
            || !(2..=MAX_TABLE_ROWS).contains(&rows.len())
            || rows.iter().any(|row| row.len() != columns)
        {
            return Err(AppError::InvalidInput(
                "Could not write an editable DOCX table with these dimensions.".into(),
            ));
        }
        if self.page_break_before || self.previous_table {
            // A small paragraph carries the page break outside any cell. It
            // also keeps two consecutive tables separate in Word.
            self.zip.write_all(b"<w:p><w:pPr><w:keepNext/>")?;
            if self.page_break_before {
                self.zip.write_all(b"<w:pageBreakBefore/>")?;
            }
            self.zip.write_all(TABLE_SEPARATOR_PROPERTIES)?;
            self.page_break_before = false;
            self.previous_table = false;
        }

        let column_width = TABLE_GRID_WIDTH_TWIPS / columns;
        self.zip.write_all(b"<w:tbl>")?;
        self.zip.write_all(TABLE_STYLE)?;
        self.zip.write_all(b"<w:tblGrid>")?;
        for _ in 0..columns {
            write!(self.zip, r#"<w:gridCol w:w="{column_width}"/>"#)?;
        }
        self.zip.write_all(b"</w:tblGrid>")?;
        for row in rows {
            self.zip.write_all(b"<w:tr>")?;
            for cell in row {
                self.zip.write_all(b"<w:tc>")?;
                self.write_paragraph(cell, ParagraphStyle::Body)?;
                self.zip.write_all(b"</w:tc>")?;
            }
            self.zip.write_all(b"</w:tr>")?;
        }
        self.zip.write_all(b"</w:tbl>")?;
        self.previous_table = true;
        Ok(())
    }

    pub(super) fn write_page_break(&mut self) -> AppResult<()> {
        // Putting the break on the next paragraph avoids a spacer line.
        // A second break still gives the intervening blank page a paragraph.
        if self.page_break_before {
            self.write_paragraph("", ParagraphStyle::Body)?;
        }
        self.page_break_before = true;
        Ok(())
    }

    pub(super) fn finish(mut self) -> AppResult<()> {
        if self.page_break_before {
            self.write_paragraph("", ParagraphStyle::Body)?;
        }
        self.zip.write_all(b"</w:body></w:document>")?;
        self.zip.finish().map_err(zip_error)?.flush()?;
        Ok(())
    }
}

fn zip_error(error: ZipError) -> AppError {
    AppError::FileSystem(format!("Could not write DOCX package: {error}"))
}

fn write_run_text(output: &mut impl Write, mut text: &str) -> io::Result<()> {
    while let Some(index) = text.find(['\n', '\r', '\t']) {
        let (prefix, tail) = text.split_at(index);
        write_text_element(output, prefix)?;
        let element = if tail.starts_with('\t') {
            b"<w:tab/>".as_slice()
        } else {
            b"<w:br/>".as_slice()
        };
        output.write_all(element)?;
        text = &tail[if tail.starts_with("\r\n") { 2 } else { 1 }..];
    }
    write_text_element(output, text)
}

fn write_text_element(output: &mut impl Write, text: &str) -> io::Result<()> {
    if text.is_empty() {
        return Ok(());
    }
    output.write_all(br#"<w:t xml:space="preserve">"#)?;
    let mut start = 0;
    for (index, ch) in text.char_indices() {
        let replacement = match ch {
            '&' => "&amp;",
            '<' => "&lt;",
            '>' => "&gt;",
            '"' => "&quot;",
            '\'' => "&apos;",
            '\u{fffe}' | '\u{ffff}' => "\u{fffd}",
            ch if ch.is_control() => "\u{fffd}",
            _ => continue,
        };
        output.write_all(&text.as_bytes()[start..index])?;
        output.write_all(replacement.as_bytes())?;
        start = index + ch.len_utf8();
    }
    output.write_all(&text.as_bytes()[start..])?;
    output.write_all(b"</w:t>")
}

#[cfg(test)]
mod tests {
    use std::io::{Cursor, Read};

    use zip::ZipArchive;

    use super::*;

    fn sample() -> Cursor<Vec<u8>> {
        let mut buffer = Cursor::new(Vec::new());
        let mut docx = DocxPackage::new(&mut buffer).unwrap();
        docx.write_paragraph("", ParagraphStyle::Body).unwrap();
        docx.write_page_break().unwrap();
        docx.write_paragraph("Résumé 東京", ParagraphStyle::Heading)
            .unwrap();
        docx.write_paragraph(
            "  a & <b> \"c\" 'd'\r\né\t𐐷\0\u{ffff}  ",
            ParagraphStyle::Body,
        )
        .unwrap();
        docx.write_page_break().unwrap();
        docx.write_paragraph("", ParagraphStyle::Body).unwrap();
        docx.write_page_break().unwrap();
        docx.finish().unwrap();
        buffer
    }

    #[test]
    fn writes_only_internal_document_and_style_parts_with_deterministic_zip_metadata() {
        let bytes = sample();
        assert_eq!(bytes.get_ref(), sample().get_ref());
        let mut zip = ZipArchive::new(bytes).unwrap();
        let mut names = zip.file_names().map(Result::unwrap).collect::<Vec<_>>();
        names.sort_unstable();
        assert_eq!(
            names,
            [
                "[Content_Types].xml",
                "_rels/.rels",
                "word/_rels/document.xml.rels",
                "word/document.xml",
                "word/styles.xml",
            ]
        );
        for index in 0..zip.len() {
            let mut entry = zip.by_index(index).unwrap();
            assert_eq!(entry.system(), zip::System::Unix);
            assert_eq!(entry.compression(), CompressionMethod::Stored);
            assert_eq!(entry.last_modified(), Some(DateTime::default()));
            assert_eq!(entry.unix_mode().unwrap() & 0o777, 0o644);
            if entry.name().unwrap().ends_with(".rels") {
                let mut relationships = String::new();
                entry.read_to_string(&mut relationships).unwrap();
                assert_eq!(relationships.matches("<Relationship ").count(), 1);
                assert!(!relationships.contains("TargetMode"));
            }
        }
        let mut styles = String::new();
        zip.by_name("word/styles.xml")
            .unwrap()
            .read_to_string(&mut styles)
            .unwrap();
        assert!(styles.contains(r#"w:styleId="Heading1""#));
        assert!(styles.contains(r#"<w:outlineLvl w:val="0"/>"#));
    }

    #[test]
    fn writes_editable_unicode_paragraphs_and_keeps_blank_pages() {
        let mut zip = ZipArchive::new(sample()).unwrap();
        let mut document = String::new();
        zip.by_name(DOCUMENT)
            .unwrap()
            .read_to_string(&mut document)
            .unwrap();
        assert!(document.contains(concat!(
            "<w:p></w:p><w:p><w:pPr>",
            r#"<w:pStyle w:val="Heading1"/><w:pageBreakBefore/></w:pPr>"#,
            r#"<w:r><w:t xml:space="preserve">Résumé 東京</w:t></w:r></w:p>"#,
            r#"<w:p><w:r><w:t xml:space="preserve">  a &amp; &lt;b&gt; &quot;c&quot; &apos;d&apos;</w:t>"#,
            r#"<w:br/><w:t xml:space="preserve">é</w:t><w:tab/><w:t xml:space="preserve">𐐷��  </w:t>"#,
            "</w:r></w:p>",
            "<w:p><w:pPr><w:pageBreakBefore/></w:pPr></w:p>",
            "<w:p><w:pPr><w:pageBreakBefore/></w:pPr></w:p></w:body></w:document>",
        )));
    }

    fn table() -> [Vec<String>; 2] {
        [
            vec!["Résumé & <stock>".into(), "".into()],
            vec!["東京\t12\r\n units".into(), " A  B ".into()],
        ]
    }

    fn tables_in_order() -> Cursor<Vec<u8>> {
        let mut buffer = Cursor::new(Vec::new());
        let mut docx = DocxPackage::new(&mut buffer).unwrap();
        docx.write_paragraph("First page", ParagraphStyle::Heading)
            .unwrap();
        docx.write_page_break().unwrap();
        docx.write_table(&table()).unwrap();
        docx.write_table(&table()).unwrap();
        docx.write_paragraph("After tables", ParagraphStyle::Body)
            .unwrap();
        docx.write_page_break().unwrap();
        docx.write_paragraph("", ParagraphStyle::Body).unwrap();
        docx.write_page_break().unwrap();
        docx.write_table(&table()).unwrap();
        docx.finish().unwrap();
        buffer
    }

    #[test]
    fn writes_editable_tables_and_keeps_adjacent_tables_and_page_breaks_separate() {
        let bytes = tables_in_order();
        assert_eq!(bytes.get_ref(), tables_in_order().get_ref());
        let mut zip = ZipArchive::new(bytes).unwrap();
        let mut document = String::new();
        zip.by_name(DOCUMENT)
            .unwrap()
            .read_to_string(&mut document)
            .unwrap();

        assert_eq!(document.matches("<w:tbl>").count(), 3);
        assert_eq!(document.matches("<w:tr>").count(), 6);
        assert_eq!(document.matches("<w:tc>").count(), 12);
        assert_eq!(document.matches("<w:pageBreakBefore/>").count(), 3);
        assert_eq!(document.matches("</w:pPr></w:p><w:tbl>").count(), 3);
        assert_eq!(document.matches("<w:tblCellMar>").count(), 3);
        assert_eq!(
            document
                .matches(concat!(
                    "<w:tblCellMar>\n",
                    r#"<w:top w:w="60" w:type="dxa"/><w:left w:w="100" w:type="dxa"/>"#,
                    "\n",
                    r#"<w:bottom w:w="60" w:type="dxa"/><w:right w:w="100" w:type="dxa"/>"#,
                    "\n</w:tblCellMar>",
                ))
                .count(),
            3,
        );
        assert!(document.contains("</w:tbl><w:p><w:pPr><w:keepNext/><w:spacing "));
        assert!(document.contains(concat!(
            r#"<w:tr><w:tc><w:p><w:r><w:t xml:space="preserve">Résumé &amp; &lt;stock&gt;</w:t>"#,
            "</w:r></w:p></w:tc><w:tc><w:p></w:p></w:tc></w:tr>",
        )));
        assert!(document.contains(concat!(
            r#"東京</w:t><w:tab/><w:t xml:space="preserve">12</w:t><w:br/>"#,
            r#"<w:t xml:space="preserve"> units</w:t>"#,
        )));
        assert_eq!(document.matches(r#"<w:spacing w:before="80"/>"#).count(), 1);
        assert!(document.contains(concat!(
            r#"</w:tbl><w:p><w:pPr><w:spacing w:before="80"/></w:pPr>"#,
            r#"<w:r><w:t xml:space="preserve">After tables</w:t></w:r></w:p>"#,
        )));
    }

    #[test]
    fn rejects_ragged_empty_or_oversized_tables() {
        let mut docx = DocxPackage::new(Cursor::new(Vec::new())).unwrap();
        let oversized_row = vec![String::new(); MAX_TABLE_COLUMNS + 1];
        let oversized_table = vec![vec![String::new(); 2]; MAX_TABLE_ROWS + 1];
        assert!(docx.write_table(&[]).is_err());
        assert!(docx.write_table(&[vec!["one".into()]]).is_err());
        assert!(docx
            .write_table(&[vec!["one".into(), "two".into()], vec![]])
            .is_err());
        assert!(docx
            .write_table(&[oversized_row.clone(), oversized_row])
            .is_err());
        assert!(docx.write_table(&oversized_table).is_err());
        docx.write_table(&table()).unwrap();
        docx.finish().unwrap();
    }
}
