//! Write a fresh PDF/A-2b document with one opaque, color-managed image per page.
use std::fs::OpenOptions;
use std::io::{self, BufWriter, Write};
use std::path::Path;

use lopdf::{Dictionary, Stream};
use pdfium_render::prelude::{PdfBitmapFormat, PdfColor, PdfRenderConfig};
use sha2::{Digest, Sha256};

use crate::pdf_engine::{geometry::PageGeometry, DocumentHandle};
use crate::utils::error::{AppError, AppResult};

const DPI: f32 = 150.0;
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

pub(super) fn write(handle: &DocumentHandle, page_count: u32, destination: &Path) -> AppResult<()> {
    let file = OpenOptions::new()
        .write(true)
        .truncate(true)
        .open(destination)?;
    write_document(
        BufWriter::new(file),
        page_count,
        MAX_OUTPUT_BYTES,
        |index| render_page(handle, index),
    )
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
    let [width, height] = [width, height].map(|points| (points * DPI / 72.).round() as i32);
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

fn write_document(
    output: impl Write,
    page_count: u32,
    limit: u64,
    mut render: impl FnMut(u16) -> AppResult<RasterPage>,
) -> AppResult<()> {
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
    for index in 0..count {
        let page = render(index)?;
        let contents = FIRST_PAGE_OBJECT + 3 * u32::from(index) + 1;
        let image = contents + 1;
        let (width, height) = (page.width_points, page.height_points);
        pdf.object(format_args!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width:.6} {height:.6}] \
             /Resources << /XObject << /Im0 {image} 0 R >> >> /Contents {contents} 0 R >>"
        ))?;
        let commands = format!("q\n{width:.6} 0 0 {height:.6} 0 0 cm\n/Im0 Do\nQ\n");
        pdf.stream(format_args!(""), commands.as_bytes())?;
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
    pdf.finish()?;
    Ok(())
}

/// The writer keeps only object offsets and maintains a byte limit even while
/// emitting the cross-reference table and trailer.
struct PdfWriter<W> {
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

    fn object(&mut self, data: std::fmt::Arguments<'_>) -> io::Result<()> {
        self.begin_object()?;
        self.write_fmt(data)?;
        self.write_all(b"\nendobj\n")
    }

    fn stream(&mut self, dictionary: std::fmt::Arguments<'_>, data: &[u8]) -> io::Result<()> {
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
        write_document(&mut first, 2, MAX_OUTPUT_BYTES, sample_page).unwrap();
        let mut second = Vec::new();
        write_document(&mut second, 2, first.len() as u64, sample_page).unwrap();
        assert_eq!(first, second);
        assert!(write_document(Vec::new(), 2, first.len() as u64 - 1, sample_page).is_err());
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
}
