//! Write a fresh PDF/A-2b document from visible page images and an optional text layer.
use std::fs::OpenOptions;
use std::io::{self, BufWriter, Write};
use std::path::Path;

use lopdf::{Dictionary, Document, Stream};
use pdfium_render::prelude::{PdfBitmapFormat, PdfColor, PdfRenderConfig};
use sha2::{Digest, Sha256};

use super::{selection, text, visible};
use crate::commands::ocr::pdfa::PdfaOcr;
use crate::pdf_engine::{geometry::PageGeometry, DocumentHandle};
use crate::utils::error::{AppError, AppResult};

const DPI: u32 = 150;
const MAX_EDGE: i32 = 16_384;
const MAX_PIXELS: i64 = 16_000_000;
const MAX_OUTPUT_BYTES: u64 = 128 * 1024 * 1024;
const FIRST_PAGE_OBJECT: u32 = 6;
const SRGB: &[u8] = include!("srgb.rs");
const XMP: &str = concat!(
    "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n",
    r#"<x:xmpmeta xmlns:x="adobe:ns:meta/">
  <rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#">
    <rdf:Description rdf:about="" xmlns:pdfaid="http://www.aiim.org/pdfa/ns/id/">
      <pdfaid:part>2</pdfaid:part>
      <pdfaid:conformance>B</pdfaid:conformance>
    </rdf:Description>
  </rdf:RDF>
</x:xmpmeta>
<?xpacket end="w"?>"#,
);

pub(super) enum LayerSource<'a> {
    Raster,
    Ocr(&'a PdfaOcr),
    Preserved {
        pages: &'a [visible::VisiblePage],
        font: &'a selection::Font,
    },
}

pub(super) fn write(
    handle: &DocumentHandle,
    page_count: u32,
    destination: &Path,
    source: LayerSource<'_>,
) -> AppResult<bool> {
    let file = OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(destination)?;
    write_document(
        BufWriter::new(file),
        page_count,
        MAX_OUTPUT_BYTES,
        |index| render_page(handle, index),
        |index, page| match source {
            LayerSource::Raster => Ok(None),
            LayerSource::Ocr(engine) => {
                let recognized =
                    engine.recognize(&page.rgb, page.width as u32, page.height as u32, DPI)?;
                ocr_layer(&recognized, page)
            }
            LayerSource::Preserved { pages, font } => {
                let expected = pages
                    .get(usize::from(index))
                    .ok_or_else(invalid_selection)?;
                preserved_layer(expected, page, font)
            }
        },
    )
}

enum OverlayFont<'a> {
    Ocr(text::Font),
    Selection(&'a selection::Font),
}

impl OverlayFont<'_> {
    fn is_same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Ocr(left), Self::Ocr(right)) => left == right,
            (Self::Selection(left), Self::Selection(right)) => std::ptr::eq(*left, *right),
            _ => false,
        }
    }

    fn resource_entries(&self, id: u32) -> String {
        match self {
            Self::Ocr(_) => format!("/OCR {id} 0 R "),
            Self::Selection(font) => font.resource_entries(id),
        }
    }
}

struct Overlay<'a> {
    font: OverlayFont<'a>,
    commands: Vec<u8>,
}

fn ocr_layer(recognized: &Document, page: &RasterPage) -> AppResult<Option<Overlay<'static>>> {
    let expected_size = [page.width, page.height].map(|pixels| pixels as f32 * 72. / DPI as f32);
    Ok(text::read(
        recognized,
        page.width_points,
        page.height_points,
        expected_size,
    )?
    .map(|layer| Overlay {
        font: OverlayFont::Ocr(layer.font),
        commands: layer.commands,
    }))
}

fn preserved_layer<'a>(
    expected: &visible::VisiblePage,
    page: &RasterPage,
    font: &'a selection::Font,
) -> AppResult<Option<Overlay<'a>>> {
    if (expected.width, expected.height) != (page.width_points, page.height_points) {
        return Err(invalid_selection());
    }
    if expected.lines.is_empty() {
        return Ok(None);
    }
    visible::verify_raster(
        &expected.lines,
        page.width_points,
        page.height_points,
        &page.rgb,
        page.width as u32,
        page.height as u32,
    )?;
    let commands = font.build(&expected.lines, page.width_points, page.height_points)?;
    if commands.is_empty() {
        return Err(invalid_selection());
    }
    Ok(Some(Overlay {
        font: OverlayFont::Selection(font),
        commands,
    }))
}

fn invalid_selection() -> AppError {
    AppError::InvalidInput("The visible text could not be preserved safely.".into())
}

struct RasterPage {
    width_points: f32,
    height_points: f32,
    width: i32,
    height: i32,
    rgb: Vec<u8>,
}

fn render_page(handle: &DocumentHandle, index: u16) -> AppResult<RasterPage> {
    handle.with_document(move |document| {
        let page = document.pages().get(index)?;
        let geometry = PageGeometry::from_page(&page)?;
        let (width, height) = render_size(geometry.width, geometry.height)?;
        let config = PdfRenderConfig::new()
            .set_target_size(width, height)
            .set_format(PdfBitmapFormat::BGR)
            .set_reverse_byte_order(false)
            .set_clear_color(PdfColor::WHITE)
            .render_annotations(false)
            .render_form_data(false)
            .limit_render_image_cache_size(true);
        let bitmap = page.render_with_config(&config)?;
        if (bitmap.width(), bitmap.height()) != (width, height)
            || bitmap.format()? != PdfBitmapFormat::BGR
        {
            return Err(invalid_bitmap());
        }
        let rgb = pack_rgb(bitmap.as_raw_bytes(), width as usize, height as usize)?;
        Ok(RasterPage {
            width_points: geometry.width,
            height_points: geometry.height,
            width,
            height,
            rgb,
        })
    })
}

fn render_size(width: f32, height: f32) -> AppResult<(i32, i32)> {
    let [width, height] = [width, height].map(|points| (points * DPI as f32 / 72.).round() as i32);
    if !(1..=MAX_EDGE).contains(&width)
        || !(1..=MAX_EDGE).contains(&height)
        || i64::from(width) * i64::from(height) > MAX_PIXELS
    {
        return Err(AppError::InvalidInput(
            "Page dimensions exceed the PDF/A rendering limit.".into(),
        ));
    }
    Ok((width, height))
}

fn invalid_bitmap() -> AppError {
    AppError::PdfEngine("PDF renderer returned an invalid PDF/A bitmap.".into())
}

fn pack_rgb(mut pixels: Vec<u8>, width: usize, height: usize) -> AppResult<Vec<u8>> {
    let row_bytes = width * 3;
    let stride = row_bytes.next_multiple_of(4);
    if stride.checked_mul(height) != Some(pixels.len()) {
        return Err(invalid_bitmap());
    }
    // PDFium aligns the opaque BGR rows to four bytes. Compact them and
    // reorder the color channels in place without allocating another image.
    if stride != row_bytes {
        for row in 1..height {
            let start = row * stride;
            pixels.copy_within(start..start + row_bytes, row * row_bytes);
        }
        pixels.truncate(row_bytes * height);
    }
    for pixel in pixels.as_chunks_mut::<3>().0 {
        pixel.swap(0, 2);
    }
    Ok(pixels)
}

fn write_document<'a>(
    output: impl Write,
    page_count: u32,
    limit: u64,
    mut render: impl FnMut(u16) -> AppResult<RasterPage>,
    mut overlay: impl FnMut(u16, &RasterPage) -> AppResult<Option<Overlay<'a>>>,
) -> AppResult<bool> {
    let count = u16::try_from(page_count)
        .ok()
        .filter(|&count| count > 0)
        .ok_or_else(|| AppError::InvalidInput("Invalid page count for PDF/A export.".into()))?;
    let mut pdf = PdfWriter::new(output, limit);
    pdf.write_all(b"%PDF-1.7\n%\xe2\xe3\xcf\xd3\n")?;
    pdf.object(format_args!(
        "<< /Type /Catalog /Pages 2 0 R /Metadata 3 0 R /OutputIntents [4 0 R] >>"
    ))?;
    pdf.begin_object()?;
    write!(pdf, "<< /Type /Pages /Count {count} /Kids [")?;
    for index in 0..count {
        write!(pdf, " {} 0 R", FIRST_PAGE_OBJECT + 3 * u32::from(index))?;
    }
    pdf.write_all(b" ] >>\nendobj\n")?;
    pdf.stream(
        format_args!("/Type /Metadata /Subtype /XML"),
        XMP.as_bytes(),
    )?;
    pdf.object(format_args!(
        "<< /Type /OutputIntent /S /GTS_PDFA1 /OutputConditionIdentifier (sRGB) /DestOutputProfile 5 0 R >>"
    ))?;
    pdf.stream(format_args!("/N 3"), SRGB)?;
    let font_id = FIRST_PAGE_OBJECT + 3 * u32::from(count);
    let mut font = None;
    for index in 0..count {
        let page = render(index)?;
        let contents = FIRST_PAGE_OBJECT + 3 * u32::from(index) + 1;
        let image = contents + 1;
        let (width, height) = (page.width_points, page.height_points);
        let layer = overlay(index, &page)?;
        let fonts = layer.as_ref().map_or_else(String::new, |layer| {
            let resources = layer.font.resource_entries(font_id);
            format!("/Font << {resources}>> ")
        });
        pdf.object(format_args!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width:.6} {height:.6}] \
             /Resources << /XObject << /Im0 {image} 0 R >> {fonts}>> /Contents {contents} 0 R >>"
        ))?;
        let mut commands =
            format!("q\n{width:.6} 0 0 {height:.6} 0 0 cm\n/Im0 Do\nQ\n").into_bytes();
        if let Some(layer) = layer {
            if font
                .as_ref()
                .is_some_and(|shared: &OverlayFont<'_>| !shared.is_same(&layer.font))
            {
                return Err(AppError::PdfEngine(
                    "The generated PDF/A text font changed between pages.".into(),
                ));
            }
            font.get_or_insert(layer.font);
            commands.extend(layer.commands);
        }
        pdf.stream(format_args!(""), &commands)?;
        let mut raster = Stream::new(Dictionary::new(), page.rgb);
        raster.compress().map_err(|error| {
            AppError::FileSystem(format!("Could not compress a PDF/A page image: {error}"))
        })?;
        let filter = if raster.dict.has(b"Filter") {
            " /Filter /FlateDecode"
        } else {
            ""
        };
        let (width, height) = (page.width, page.height);
        pdf.stream(
            format_args!(
                "/Type /XObject /Subtype /Image /Width {width} /Height {height} \
                 /ColorSpace [/ICCBased 5 0 R] /BitsPerComponent 8{filter}"
            ),
            &raster.content,
        )?;
    }
    let has_text = font.is_some();
    match font {
        Some(OverlayFont::Ocr(font)) => write_ocr_font(&mut pdf, font_id, font)?,
        Some(OverlayFont::Selection(font)) => font.write(&mut pdf, font_id)?,
        None => {}
    }
    pdf.finish()?;
    Ok(has_text)
}

fn write_ocr_font(pdf: &mut PdfWriter<impl Write>, id: u32, font: text::Font) -> AppResult<()> {
    let (descendant, map, cmap, descriptor, program) = (id + 1, id + 2, id + 3, id + 4, id + 5);
    pdf.object(format_args!(
        "<< /Type /Font /Subtype /Type0 /BaseFont /GlyphLessFont /Encoding /Identity-H \
         /DescendantFonts [{descendant} 0 R] /ToUnicode {cmap} 0 R >>"
    ))?;
    pdf.object(format_args!(
        "<< /Type /Font /Subtype /CIDFontType2 /BaseFont /GlyphLessFont /DW 500 \
         /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> \
         /CIDToGIDMap {map} 0 R /FontDescriptor {descriptor} 0 R >>"
    ))?;
    let mut mapping = Stream::new(Dictionary::new(), font.cid_map);
    mapping
        .compress()
        .map_err(|_| AppError::PdfEngine("Could not encode the PDF/A OCR font.".into()))?;
    let filter = if mapping.dict.has(b"Filter") {
        "/Filter /FlateDecode"
    } else {
        ""
    };
    pdf.stream(format_args!("{filter}"), &mapping.content)?;
    pdf.stream(format_args!(""), text::CMAP)?;
    pdf.object(format_args!(
        "<< /Type /FontDescriptor /FontName /GlyphLessFont /Flags 5 /FontBBox [0 0 500 1000] \
         /Ascent 1000 /Descent -1 /CapHeight 1000 /ItalicAngle 0 /StemV 80 /FontFile2 {program} 0 R >>"
    ))?;
    pdf.stream(
        format_args!("/Length1 {}", font.program.len()),
        &font.program,
    )?;
    Ok(())
}

/// The writer keeps only object offsets and maintains a byte limit even while
/// emitting the cross-reference table and trailer.
pub(super) struct PdfWriter<W> {
    output: W,
    offsets: Vec<u64>,
    written: u64,
    limit: u64,
    digest: Sha256,
}

impl<W: Write> PdfWriter<W> {
    fn new(output: W, limit: u64) -> Self {
        Self {
            output,
            offsets: vec![0],
            written: 0,
            limit,
            digest: Sha256::new(),
        }
    }

    fn begin_object(&mut self) -> io::Result<()> {
        let number = self.offsets.len();
        self.offsets.push(self.written);
        writeln!(self, "{number} 0 obj")
    }

    pub(super) fn object(&mut self, data: std::fmt::Arguments<'_>) -> io::Result<()> {
        self.begin_object()?;
        self.write_fmt(data)?;
        self.write_all(b"\nendobj\n")
    }

    pub(super) fn stream(
        &mut self,
        dictionary: std::fmt::Arguments<'_>,
        data: &[u8],
    ) -> io::Result<()> {
        self.begin_object()?;
        let length = data.len();
        writeln!(self, "<< {dictionary} /Length {length} >>\nstream")?;
        self.write_all(data)?;
        self.write_all(b"\nendstream\nendobj\n")
    }

    fn finish(mut self) -> io::Result<()> {
        let id = self.digest.clone().finalize();
        let xref = self.written;
        let count = self.offsets.len();
        writeln!(self, "xref\n0 {count}\n0000000000 65535 f ")?;
        for index in 1..count {
            let offset = self.offsets[index];
            writeln!(self, "{offset:010} 00000 n ")?;
        }
        write!(self, "trailer\n<< /Size {count} /Root 1 0 R /ID [")?;
        for _ in 0..2 {
            self.write_all(b" <")?;
            for byte in &id[..16] {
                write!(self, "{byte:02x}")?;
            }
            self.write_all(b">")?;
        }
        writeln!(self, " ] >>\nstartxref\n{xref}\n%%EOF")?;
        self.flush()
    }
}

impl<W: Write> Write for PdfWriter<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() as u64 > self.limit - self.written {
            return Err(io::Error::other("The PDF/A copy exceeds its size limit."));
        }
        let written = self.output.write(bytes)?;
        self.written += written as u64;
        self.digest.update(&bytes[..written]);
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.output.flush()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::pdfa::visible::{StandardFont, VisibleGlyph, VisibleLine, VisiblePage};
    use lopdf::{content::Content, dictionary, Object, ObjectId};

    fn sample_page(_: u16) -> AppResult<RasterPage> {
        Ok(RasterPage {
            width_points: 72.,
            height_points: 144.,
            width: 1,
            height: 2,
            rgb: vec![255, 0, 0, 0, 0, 255],
        })
    }

    #[test]
    fn validates_raster_limits_and_packs_odd_width_bgr_rows() {
        assert_eq!(render_size(612., 792.).unwrap(), (1275, 1650));
        assert!(render_size(2000., 2000.).is_err());
        assert!(render_size(8000., 50.).is_err());
        assert!(render_size(f32::NAN, 50.).is_err());
        assert!(render_size(50., 0.).is_err());
        assert_eq!(
            pack_rgb(vec![3, 2, 1, 0, 30, 20, 10, 0], 1, 2).unwrap(),
            [1, 2, 3, 10, 20, 30]
        );
        assert!(pack_rgb(vec![0; 6], 1, 2).is_err());
    }

    #[test]
    fn writes_deterministic_pdf_with_icc_and_bounds_final_file_size() {
        let mut first = Vec::new();
        assert!(
            !write_document(&mut first, 2, MAX_OUTPUT_BYTES, sample_page, |_, _| Ok(
                None
            ))
            .unwrap()
        );
        let mut second = Vec::new();
        write_document(&mut second, 2, first.len() as u64, sample_page, |_, _| {
            Ok(None)
        })
        .unwrap();
        assert_eq!(first, second);
        assert!(write_document(
            Vec::new(),
            2,
            first.len() as u64 - 1,
            sample_page,
            |_, _| Ok(None)
        )
        .is_err());
        let pdf = lopdf::Document::load_mem(&first).unwrap();
        assert_eq!(pdf.version, "1.7");
        assert_eq!(pdf.get_pages().len(), 2);
        let ids = pdf.trailer.get(b"ID").unwrap().as_array().unwrap();
        assert_eq!(ids[0].as_str().unwrap(), ids[1].as_str().unwrap());
        assert_eq!(ids[0].as_str().unwrap().len(), 16);
        assert_eq!(
            pdf.get_object((5, 0)).unwrap().as_stream().unwrap().content,
            SRGB
        );
        let image = pdf.get_object((8, 0)).unwrap().as_stream().unwrap();
        assert_eq!(image.content, [255, 0, 0, 0, 0, 255]);
    }

    #[test]
    fn keeps_overlapping_winansi_codes_in_distinct_selection_faces() {
        let line = |font, baseline, advance| {
            let bounds = [10., baseline - 1., 10. + advance - 0.5, baseline + 8.];
            VisibleLine {
                text: "É".into(),
                bounds,
                font_size: 10.,
                font,
                glyphs: vec![VisibleGlyph {
                    code: 0xC9,
                    x: 10.,
                    baseline,
                    advance,
                    bounds,
                }],
            }
        };
        let page = |lines, copy_text: &str| VisiblePage {
            lines,
            copy_text: copy_text.into(),
            width: 72.,
            height: 144.,
        };
        let pages = [
            page(vec![line(StandardFont::Helvetica, 110., 6.)], "É"),
            page(
                vec![
                    line(StandardFont::HelveticaBold, 130., 6.5),
                    line(StandardFont::TimesBold, 110., 5.5),
                    line(StandardFont::TimesRoman, 90., 5.),
                    line(StandardFont::Courier, 70., 7.),
                    line(StandardFont::Helvetica, 50., 6.),
                ],
                "É\nÉ\nÉ\nÉ\nÉ",
            ),
        ];
        let font = selection::Font::new(&pages).unwrap();
        let mut output = Vec::new();
        assert!(write_document(
            &mut output,
            2,
            MAX_OUTPUT_BYTES,
            sample_page,
            |index, page| Ok(Some(Overlay {
                font: OverlayFont::Selection(&font),
                commands: font.build(
                    &pages[usize::from(index)].lines,
                    page.width_points,
                    page.height_points,
                )?,
            }))
        )
        .unwrap());
        let document = Document::load_mem(&output).unwrap();
        let pages: Vec<_> = document.page_iter().collect();
        let resources = document
            .get_dictionary(pages[1])
            .unwrap()
            .get_deref(b"Resources", &document)
            .unwrap()
            .as_dict()
            .unwrap()
            .get_deref(b"Font", &document)
            .unwrap()
            .as_dict()
            .unwrap();
        assert_eq!(resources.len(), 5);
        let mut ids = Vec::new();
        for (resource, name, width) in [
            (b"SEL".as_slice(), b"ArchiveSelection".as_slice(), 600.),
            (b"SELC", b"ArchiveCourierSelection", 700.),
            (b"SELT", b"ArchiveTimesSelection", 500.),
            (b"SELHB", b"ArchiveHelveticaBoldSelection", 650.),
            (b"SELTB", b"ArchiveTimesBoldSelection", 550.),
        ] {
            let id = resources.get(resource).unwrap().as_reference().unwrap();
            assert!(!ids.contains(&id));
            ids.push(id);
            let face = document.get_dictionary(id).unwrap();
            assert_eq!(face.get(b"Name").unwrap().as_name().unwrap(), name);
            let widths = face.get(b"Widths").unwrap().as_array().unwrap();
            assert_eq!(widths.len(), 1);
            assert_eq!(widths[0].as_float().unwrap(), width);
            let cmap = face
                .get_deref(b"ToUnicode", &document)
                .unwrap()
                .as_stream()
                .unwrap();
            assert!(std::str::from_utf8(&cmap.content)
                .unwrap()
                .contains("<C9> <00C9>"));
        }
        let content = Content::decode_strict(&document.get_page_content(pages[1]))
            .unwrap()
            .operations;
        let fonts: Vec<_> = content
            .iter()
            .filter(|op| op.operator == "Tf")
            .map(|op| op.operands[0].as_name().unwrap())
            .collect();
        assert_eq!(
            fonts,
            [b"SELHB".as_slice(), b"SELTB", b"SELT", b"SELC", b"SEL"]
        );
    }

    fn sample_recognition(x: f32, digit: u8) -> Document {
        let mut document = Document::new();
        let cid_map = document.add_object(Stream::new(Dictionary::new(), [0, 1].repeat(65_536)));
        let cmap = document.add_object(Stream::new(Dictionary::new(), text::CMAP.to_vec()));
        // The archive structure test only needs the program's marker. Real font
        // conformance and extraction are exercised by the Tesseract integration.
        let program = document.add_object(Stream::new(Dictionary::new(), vec![0, 1, 0, 0]));
        let descriptor = document.add_object(dictionary! {
            "Type" => "FontDescriptor", "FontName" => "GlyphLessFont", "FontFile2" => program
        });
        let descendant = document.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "CIDFontType2", "BaseFont" => "GlyphLessFont", "DW" => 500,
            "CIDToGIDMap" => cid_map, "FontDescriptor" => descriptor,
            "CIDSystemInfo" => dictionary! { "Registry" => Object::string_literal("Adobe"),
                "Ordering" => Object::string_literal("Identity"), "Supplement" => 0 }
        });
        let font = document.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type0", "BaseFont" => "GlyphLessFont", "Encoding" => "Identity-H",
            "DescendantFonts" => vec![Object::Reference(descendant)], "ToUnicode" => cmap
        });
        let contents = format!("BT 3 Tr 1 0 0 1 {x} 0.4 Tm /F1 0.1 Tf <0041{digit:04X}> Tj ET");
        let contents = document.add_object(Stream::new(Dictionary::new(), contents.into_bytes()));
        let pages = document.new_object_id();
        let page = document.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages, "MediaBox" => vec![0.into(), 0.into(), 0.48.into(), 0.96.into()],
            "Resources" => dictionary! { "Font" => dictionary! { "F1" => font } },
            "Contents" => contents,
        });
        document.objects.insert(
            pages,
            dictionary! {
                "Type" => "Pages", "Count" => 1, "Kids" => vec![Object::Reference(page)]
            }
            .into(),
        );
        let catalog = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        document.trailer.set("Root", catalog);
        document
    }

    #[test]
    fn shares_an_ocr_font_across_searchable_pages_with_independent_positions() {
        let mut output = Vec::new();
        let mut samples =
            [sample_recognition(0.1, b'1'), sample_recognition(0.2, b'2')].into_iter();
        assert!(
            write_document(&mut output, 2, MAX_OUTPUT_BYTES, sample_page, |_, page| {
                samples
                    .next()
                    .map(|sample| ocr_layer(&sample, page))
                    .transpose()
                    .map(Option::flatten)
            })
            .unwrap()
        );
        let document = Document::load_mem(&output).unwrap();
        let pages: Vec<_> = document.page_iter().collect();
        let font_id = |page: ObjectId| {
            document
                .get_dictionary(page)
                .unwrap()
                .get_deref(b"Resources", &document)
                .unwrap()
                .as_dict()
                .unwrap()
                .get_deref(b"Font", &document)
                .unwrap()
                .as_dict()
                .unwrap()
                .get(b"OCR")
                .unwrap()
                .as_reference()
                .unwrap()
        };
        assert_eq!(pages.len(), 2);
        assert_eq!(font_id(pages[0]), font_id(pages[1]));
        let type0_fonts = document
            .objects
            .values()
            .filter(|object| {
                object
                    .as_dict()
                    .ok()
                    .and_then(|dict| dict.get(b"Subtype").ok())
                    .and_then(|object| object.as_name().ok())
                    == Some(b"Type0".as_slice())
            })
            .count();
        assert_eq!(type0_fonts, 1);
        for (page, x, digit) in [(pages[0], 0.1, b'1'), (pages[1], 0.2, b'2')] {
            let content = document.get_page_content(page);
            let commands = Content::decode_strict(&content).unwrap();
            let position = commands
                .operations
                .iter()
                .find(|op| op.operator == "Tm")
                .unwrap();
            assert_eq!(position.operands[4].as_float().unwrap(), x);
            let paint = commands
                .operations
                .iter()
                .find(|op| op.operator == "Tj")
                .unwrap();
            assert_eq!(paint.operands[0].as_str().unwrap(), [0, b'A', 0, digit]);
        }
    }
}
