//! Recognize English text in the exact RGB pixels used by a PDF/A copy.
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use image::{codecs::png::PngEncoder, ExtendedColorType, ImageEncoder};
use lopdf::Document;

use super::{
    enforce_ocr_allowed, inspect_tesseract, run_tesseract_text_layer, AppError, AppResult,
    OcrOptions, OcrScratch, TesseractEngine,
};

const DPI: u32 = 150;
const LANGUAGE: &str = "eng";
const MAX_EDGE: u32 = 16_384;
const MAX_PIXELS: u64 = 16_000_000;
const MAX_LAYER_OBJECTS: usize = 64;

pub(crate) struct PdfaOcr {
    engine: TesseractEngine,
    app_data_dir: PathBuf,
    options: OcrOptions,
}

impl PdfaOcr {
    pub(crate) fn prepare(app_data_dir: &Path) -> AppResult<Option<Self>> {
        enforce_ocr_allowed(app_data_dir)?;
        let inspection = inspect_tesseract(app_data_dir, None);
        let available = inspection.availability.supported
            && inspection
                .availability
                .languages
                .iter()
                .any(|code| code == LANGUAGE);
        Ok(inspection.engine.filter(|_| available).map(|engine| Self {
            engine,
            app_data_dir: app_data_dir.to_owned(),
            options: OcrOptions {
                language: LANGUAGE.into(),
                page_segmentation_mode: None,
                dpi: DPI as f32,
            },
        }))
    }

    pub(crate) fn recognize(
        &self,
        rgb: &[u8],
        width: u32,
        height: u32,
        dpi: u32,
    ) -> AppResult<Document> {
        validate_raster(rgb.len(), width, height, dpi)?;
        let scratch = OcrScratch::new(&self.app_data_dir)?;
        let png = scratch.0.join("page.png");
        let mut writer = BufWriter::new(File::create(&png)?);
        PngEncoder::new(&mut writer)
            .write_image(rgb, width, height, ExtendedColorType::Rgb8)
            .map_err(|_| AppError::FileSystem("Could not encode the PDF/A page for OCR.".into()))?;
        writer.flush()?;
        drop(writer);

        let mut command = self.engine.command();
        command.env("OMP_THREAD_LIMIT", "1");
        let layer =
            run_tesseract_text_layer(command, &png, &scratch.0.join("layer"), &self.options, None)?;
        validate_layer(&layer)?;
        Ok(layer)
    }
}

fn validate_raster(bytes: usize, width: u32, height: u32, dpi: u32) -> AppResult<()> {
    let pixels = u64::from(width) * u64::from(height);
    if dpi != DPI
        || width > MAX_EDGE
        || height > MAX_EDGE
        || pixels == 0
        || pixels > MAX_PIXELS
        || bytes as u64 != pixels * 3
    {
        return Err(AppError::InvalidInput(
            "The rendered PDF/A OCR page has invalid dimensions or exceeds the raster limit."
                .into(),
        ));
    }
    Ok(())
}

fn validate_layer(layer: &Document) -> AppResult<()> {
    if layer.was_encrypted()
        || layer.trailer.has(b"Encrypt")
        || layer.objects.len() > MAX_LAYER_OBJECTS
        || layer.page_iter().take(2).count() != 1
    {
        return Err(AppError::PdfEngine(
            "Tesseract returned an invalid PDF/A text layer.".into(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use lopdf::{dictionary, Object, Stream};

    fn blank_layer() -> Document {
        let mut document = Document::new();
        let pages = document.new_object_id();
        let content = document.add_object(Stream::new(dictionary! {}, Vec::new()));
        let page = document.add_object(dictionary! {
            "Type" => "Page", "Parent" => pages, "Contents" => content,
            "MediaBox" => vec![0.into(), 0.into(), 2.into(), 2.into()],
        });
        document.set_object(
            pages,
            dictionary! {
                "Type" => "Pages", "Kids" => vec![Object::Reference(page)], "Count" => 1,
            },
        );
        let catalog = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages });
        document.trailer.set("Root", catalog);
        document
    }

    #[test]
    fn recognition_requires_packed_rgb_at_the_archive_resolution() {
        assert!(validate_raster(2 * 3 * 3, 2, 3, 150).is_ok());
        assert!(validate_raster(2 * 3 * 4, 2, 3, 150).is_err());
        assert!(validate_raster(2 * 3 * 3, 2, 3, 200).is_err());
        assert!(validate_raster(0, 0, 3, 150).is_err());
        assert!(validate_raster(0, MAX_EDGE + 1, 1, 150).is_err());
        assert!(validate_raster(4_001 * 4_000 * 3, 4_001, 4_000, 150).is_err());
        assert!(validate_raster(4_000 * 4_000 * 3, 4_000, 4_000, 150).is_ok());
    }

    #[test]
    fn allows_blank_layer_and_rejects_encrypted_or_excessive_layers() {
        let mut document = blank_layer();
        assert!(validate_layer(&document).is_ok());
        document.trailer.set("Encrypt", Object::Null);
        assert!(validate_layer(&document).is_err());
        document.trailer.remove(b"Encrypt");
        for _ in 0..MAX_LAYER_OBJECTS {
            document.add_object(Object::Null);
        }
        assert!(validate_layer(&document).is_err());
        assert!(validate_layer(&Document::new()).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn receives_blank_and_rejects_bad_output_without_leaking_rasters() {
        use std::{fs, os::unix::fs::PermissionsExt};

        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let test_dir = OcrScratch::new(&root).unwrap();
        let executable = test_dir.0.join("tesseract");
        fs::write(
            &executable,
            r#"#!/bin/sh
set -eu
[ -s "$1" ]
[ "$OMP_THREAD_LIMIT" = 1 ]
[ "$#" = 10 ]
[ "$3 $4 $5 $6 $7 $8 $9 ${10}" = '-l eng --dpi 150 -c textonly_pdf=1 -c tessedit_create_pdf=1' ]
cp "${0%/*}/response.pdf" "$2.pdf"
"#,
        )
        .unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
        let recognition = PdfaOcr {
            engine: TesseractEngine::system(executable),
            app_data_dir: test_dir.0.clone(),
            options: OcrOptions {
                language: LANGUAGE.into(),
                page_segmentation_mode: None,
                dpi: DPI as f32,
            },
        };
        let response = test_dir.0.join("response.pdf");
        blank_layer().save(&response).unwrap();
        let layer = recognition.recognize(&[255; 27], 3, 3, 150).unwrap();
        assert_eq!(layer.page_iter().count(), 1);
        assert_eq!(fs::read_dir(test_dir.0.join("ocr")).unwrap().count(), 0);

        fs::write(&response, b"not a PDF").unwrap();
        assert!(recognition.recognize(&[255; 27], 3, 3, 150).is_err());
        assert_eq!(fs::read_dir(test_dir.0.join("ocr")).unwrap().count(), 0);

        File::create(&response)
            .unwrap()
            .set_len(super::super::MAX_TEXT_LAYER_BYTES + 1)
            .unwrap();
        let error = recognition.recognize(&[255; 27], 3, 3, 150).unwrap_err();
        assert!(error.to_string().contains("usable text-only PDF"));
        assert_eq!(fs::read_dir(test_dir.0.join("ocr")).unwrap().count(), 0);

        drop(test_dir);
        fs::remove_dir(root.join("ocr")).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
