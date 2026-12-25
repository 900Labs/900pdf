//! Stream editable WordprocessingML into a deterministic, self-contained package.
use std::io::{self, BufWriter, Seek, Write};

use zip::{result::ZipError, write::SimpleFileOptions, CompressionMethod, DateTime, ZipWriter};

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
        })
    }

    pub(super) fn write_paragraph(&mut self, text: &str, style: ParagraphStyle) -> AppResult<()> {
        let heading = matches!(style, ParagraphStyle::Heading);
        self.zip.write_all(b"<w:p>")?;
        if heading || self.page_break_before {
            self.zip.write_all(b"<w:pPr>")?;
            if heading {
                self.zip.write_all(br#"<w:pStyle w:val="Heading1"/>"#)?;
            }
            if self.page_break_before {
                self.zip.write_all(b"<w:pageBreakBefore/>")?;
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
}
