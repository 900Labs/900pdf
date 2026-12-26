//! Stream editable WordprocessingML into a deterministic, self-contained package.
use std::io::{self, BufWriter, Seek, Write};

use zip::{result::ZipError, write::SimpleFileOptions, CompressionMethod, DateTime, ZipWriter};

use super::layout::{MAX_TABLE_COLUMNS, MAX_TABLE_ROWS};
use crate::utils::error::{AppError, AppResult};

const CONTENT_TYPES_START: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
"#;
const CONTENT_TYPES_END: &str = r#"  <Override PartName="/word/document.xml"
    ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>
  <Override PartName="/word/styles.xml"
    ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/>
</Types>"#;

const PACKAGE_RELATIONSHIPS: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument"
    Target="word/document.xml"/>
</Relationships>"#;

const DOCUMENT_RELATIONSHIPS_START: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
  <Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles"
    Target="styles.xml"/>
"#;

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
pub(super) const MAX_PICTURES: usize = 128;
pub(super) const MAX_PICTURE_BYTES: usize = 8 * 1024 * 1024;
pub(super) const MAX_MEDIA_BYTES: usize = 32 * 1024 * 1024;
const MAX_PICTURE_WIDTH_PT: f64 = 450.;
const MAX_PICTURE_HEIGHT_PT: f64 = 600.;
const EMU_PER_POINT: f64 = 12_700.;

const STATIC_PARTS: &[(&str, &str)] = &[
    ("_rels/.rels", PACKAGE_RELATIONSHIPS),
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
    pictures: Vec<Vec<u8>>,
    media_bytes: usize,
}

impl<W: Write + Seek> DocxPackage<W> {
    pub(super) fn new(output: W) -> AppResult<Self> {
        let mut zip = ZipWriter::new(BufWriter::new(output));
        let options = part_options();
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
            pictures: Vec::new(),
            media_bytes: 0,
        })
    }

    fn begin_paragraph(&mut self, heading: bool, has_content: bool) -> AppResult<()> {
        // Headings already have space above them in their paragraph style.
        let space_after_table =
            self.previous_table && !self.page_break_before && !heading && has_content;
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
        Ok(())
    }

    fn end_paragraph(&mut self) -> AppResult<()> {
        self.zip.write_all(b"</w:p>")?;
        self.page_break_before = false;
        self.previous_table = false;
        Ok(())
    }

    pub(super) fn write_paragraph(&mut self, text: &str, style: ParagraphStyle) -> AppResult<()> {
        self.begin_paragraph(matches!(style, ParagraphStyle::Heading), !text.is_empty())?;
        if !text.is_empty() {
            self.zip.write_all(b"<w:r>")?;
            write_run_text(&mut self.zip, text)?;
            self.zip.write_all(b"</w:r>")?;
        }
        self.end_paragraph()
    }

    pub(super) fn write_picture(
        &mut self,
        png: Vec<u8>,
        width_px: u32,
        height_px: u32,
        width_pt: f64,
        height_pt: f64,
    ) -> AppResult<()> {
        if self.pictures.len() >= MAX_PICTURES
            || png.len() > MAX_PICTURE_BYTES
            || png.len() > MAX_MEDIA_BYTES.saturating_sub(self.media_bytes)
        {
            return Err(AppError::InvalidInput(
                "The pictures exceed the editable DOCX export limits.".into(),
            ));
        }
        if png_dimensions(&png) != Some((width_px, height_px)) {
            return Err(invalid_picture());
        }
        let (cx, cy) =
            picture_extent(width_px, height_px, width_pt, height_pt).ok_or_else(invalid_picture)?;
        let id = self.pictures.len() + 1;

        self.begin_paragraph(false, true)?;
        write_inline_picture(&mut self.zip, id, cx, cy)?;
        self.end_paragraph()?;

        // Document XML is the open ZIP entry. Keep only the bounded, already
        // encoded PNGs until that entry is finished.
        self.media_bytes += png.len();
        self.pictures.push(png);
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
        self.write_content_types_and_relationships()?;
        for (index, png) in self.pictures.into_iter().enumerate() {
            let target = picture_target(index + 1);
            self.zip
                .start_file(format!("word/{target}"), part_options())
                .map_err(zip_error)?;
            self.zip.write_all(&png)?;
        }
        self.zip.finish().map_err(zip_error)?.flush()?;
        Ok(())
    }

    fn write_content_types_and_relationships(&mut self) -> AppResult<()> {
        self.zip
            .start_file("[Content_Types].xml", part_options())
            .map_err(zip_error)?;
        self.zip.write_all(CONTENT_TYPES_START.as_bytes())?;
        if !self.pictures.is_empty() {
            self.zip
                .write_all(b"  <Default Extension=\"png\" ContentType=\"image/png\"/>\n")?;
        }
        self.zip.write_all(CONTENT_TYPES_END.as_bytes())?;

        self.zip
            .start_file("word/_rels/document.xml.rels", part_options())
            .map_err(zip_error)?;
        self.zip
            .write_all(DOCUMENT_RELATIONSHIPS_START.as_bytes())?;
        for id in 1..=self.pictures.len() {
            let target = picture_target(id);
            let relation = id + 1;
            writeln!(
                self.zip,
                r#"  <Relationship Id="rId{relation}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="{target}"/>"#
            )?;
        }
        self.zip.write_all(b"</Relationships>")?;
        Ok(())
    }
}

fn part_options() -> SimpleFileOptions {
    // Normalize the ZIP creator and attributes across desktop platforms.
    SimpleFileOptions::default()
        .system(zip::System::Unix)
        .compression_method(CompressionMethod::Stored)
        .last_modified_time(DateTime::default())
        .unix_permissions(0o644)
}

fn picture_target(id: usize) -> String {
    format!("media/image{id}.png")
}

fn invalid_picture() -> AppError {
    AppError::InvalidInput("Could not write an editable DOCX picture with these dimensions.".into())
}

fn png_dimensions(png: &[u8]) -> Option<(u32, u32)> {
    // The extraction path supplies a sanitized PNG. Check its signature and
    // dimensions against the geometry metadata without decoding it again.
    let header = png.get(..33)?;
    if &header[..16] != b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR" {
        return None;
    }
    let width = u32::from_be_bytes(header[16..20].try_into().ok()?);
    let height = u32::from_be_bytes(header[20..24].try_into().ok()?);
    Some((width, height))
}

fn picture_extent(width: u32, height: u32, width_pt: f64, height_pt: f64) -> Option<(u64, u64)> {
    if width == 0 || height == 0 || !width_pt.is_finite() || !height_pt.is_finite() {
        return None;
    }
    let aspect = f64::from(width) / f64::from(height);
    let display_width = width_pt
        .min(MAX_PICTURE_WIDTH_PT)
        .min(height_pt.min(MAX_PICTURE_HEIGHT_PT) * aspect);
    let cx = (display_width * EMU_PER_POINT).round();
    let cy = (display_width / aspect * EMU_PER_POINT).round();
    (cx >= 1. && cy >= 1.).then_some((cx as u64, cy as u64))
}

fn write_inline_picture(output: &mut impl Write, id: usize, cx: u64, cy: u64) -> io::Result<()> {
    let relation = id + 1;
    write!(
        output,
        r#"<w:r><w:drawing
 xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"
 xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"
 xmlns:pic="http://schemas.openxmlformats.org/drawingml/2006/picture"
 xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><wp:inline distT="0" distB="0" distL="0" distR="0">
<wp:extent cx="{cx}" cy="{cy}"/><wp:effectExtent l="0" t="0" r="0" b="0"/>
<wp:docPr id="{id}" name="Picture {id}" descr="Picture {id}"/>
<wp:cNvGraphicFramePr><a:graphicFrameLocks noChangeAspect="1"/></wp:cNvGraphicFramePr>
<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/picture"><pic:pic>
<pic:nvPicPr><pic:cNvPr id="{id}" name="Picture {id}"/><pic:cNvPicPr/></pic:nvPicPr>
<pic:blipFill><a:blip r:embed="rId{relation}"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill>
<pic:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{cx}" cy="{cy}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></pic:spPr>
</pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing></w:r>"#
    )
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

    fn png(width: u32, height: u32) -> Vec<u8> {
        let pixels = image::RgbImage::from_pixel(width, height, image::Rgb([30, 70, 160]));
        let mut output = Cursor::new(Vec::new());
        pixels
            .write_to(&mut output, image::ImageFormat::Png)
            .unwrap();
        output.into_inner()
    }

    fn illustrated_sample() -> Cursor<Vec<u8>> {
        let mut buffer = Cursor::new(Vec::new());
        let mut docx = DocxPackage::new(&mut buffer).unwrap();
        docx.write_paragraph("Illustrations", ParagraphStyle::Heading)
            .unwrap();
        docx.write_picture(png(16, 8), 16, 8, 64., 48.).unwrap();
        docx.write_table(&table()).unwrap();
        docx.write_picture(png(8, 16), 8, 16, 620., 900.).unwrap();
        docx.write_page_break().unwrap();
        docx.write_picture(png(20, 20), 20, 20, 36., 36.).unwrap();
        docx.write_paragraph("After pictures", ParagraphStyle::Body)
            .unwrap();
        docx.finish().unwrap();
        buffer
    }

    #[test]
    fn packages_inline_pictures_with_unique_internal_targets_and_expected_order() {
        let bytes = illustrated_sample();
        assert_eq!(bytes.get_ref(), illustrated_sample().get_ref());
        let mut zip = ZipArchive::new(bytes).unwrap();
        assert_eq!(zip.len(), 8);
        let mut content_types = String::new();
        zip.by_name("[Content_Types].xml")
            .unwrap()
            .read_to_string(&mut content_types)
            .unwrap();
        assert!(content_types.contains(r#"<Default Extension="png" ContentType="image/png"/>"#));

        let mut relationships = String::new();
        zip.by_name("word/_rels/document.xml.rels")
            .unwrap()
            .read_to_string(&mut relationships)
            .unwrap();
        assert_eq!(relationships.matches("<Relationship ").count(), 4);
        assert!(!relationships.contains("TargetMode"));

        let mut document = String::new();
        zip.by_name(DOCUMENT)
            .unwrap()
            .read_to_string(&mut document)
            .unwrap();
        assert_eq!(document.matches("<wp:inline ").count(), 3);
        assert!(!document.contains("r:link="));
        for (index, dimensions) in [(16, 8), (8, 16), (20, 20)].into_iter().enumerate() {
            let id = index + 1;
            let relation = id + 1;
            let target = format!("media/image{id}.png");
            assert!(relationships.contains(&format!(
                r#"Id="rId{relation}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/image" Target="{target}""#
            )));
            assert_eq!(
                document
                    .matches(&format!(r#"r:embed="rId{relation}""#))
                    .count(),
                1
            );
            assert!(document.contains(&format!(
                r#"<wp:docPr id="{id}" name="Picture {id}" descr="Picture {id}"/>"#
            )));
            let mut media = Vec::new();
            zip.by_name(&format!("word/{target}"))
                .unwrap()
                .read_to_end(&mut media)
                .unwrap();
            assert_eq!(media, png(dimensions.0, dimensions.1));
        }
        assert!(document.contains(r#"<wp:extent cx="812800" cy="406400"/>"#));
        assert!(document.contains(r#"<wp:extent cx="3810000" cy="7620000"/>"#));
        assert!(document
            .contains(r#"</w:tbl><w:p><w:pPr><w:spacing w:before="80"/></w:pPr><w:r><w:drawing"#));
        assert!(document.contains("<w:p><w:pPr><w:pageBreakBefore/></w:pPr><w:r><w:drawing"));
        assert_eq!(document.matches("<w:pageBreakBefore/>").count(), 1);
        let picture = |id| document.find(&format!(r#"<wp:docPr id="{id}""#)).unwrap();
        let table = document.find("<w:tbl>").unwrap();
        assert!(picture(1) < table && table < picture(2) && picture(2) < picture(3));
        assert!(picture(3) < document.find("After pictures").unwrap());
    }

    #[test]
    fn rejects_invalid_or_over_budget_images_before_writing_a_picture() {
        let mut bytes = Cursor::new(Vec::new());
        let mut docx = DocxPackage::new(&mut bytes).unwrap();
        let image = png(3, 2);
        assert!(docx.write_picture(Vec::new(), 3, 2, 60., 40.).is_err());
        assert!(docx.write_picture(image.clone(), 2, 3, 60., 40.).is_err());
        assert!(docx
            .write_picture(image.clone(), 3, 2, f64::NAN, 40.)
            .is_err());
        assert!(docx.write_picture(image.clone(), 3, 2, 60., 0.).is_err());
        assert!(docx
            .write_picture(vec![0; MAX_PICTURE_BYTES + 1], 3, 2, 60., 40.)
            .is_err());

        docx.media_bytes = MAX_MEDIA_BYTES;
        assert!(docx.write_picture(image.clone(), 3, 2, 60., 40.).is_err());
        docx.media_bytes = 0;
        docx.pictures.resize_with(MAX_PICTURES, Vec::new);
        assert!(docx.write_picture(image.clone(), 3, 2, 60., 40.).is_err());
        docx.pictures.clear();

        docx.write_picture(image, 3, 2, 60., 40.).unwrap();
        docx.finish().unwrap();
        let mut zip = ZipArchive::new(bytes).unwrap();
        assert_eq!(zip.len(), 6);
        let mut document = String::new();
        zip.by_name(DOCUMENT)
            .unwrap()
            .read_to_string(&mut document)
            .unwrap();
        assert_eq!(document.matches("<wp:inline ").count(), 1);
    }
}
