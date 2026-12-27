//! Recognize text in the exact RGB pixels used by a PDF/A copy.
use std::collections::HashSet;
use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};

use image::{codecs::png::PngEncoder, ExtendedColorType, ImageEncoder};
use lopdf::Document;

use super::{
    check_recognition, enforce_ocr_allowed, inspect_tesseract, ocr_timeout,
    run_command_with_timeout, run_tesseract_text_layer, validate_ocr_language, AppError, AppResult,
    OcrOptions, OcrScratch, RecognitionEngine, TesseractInspection,
};

const DPI: u32 = 150;
const MAX_EDGE: u32 = 16_384;
const MAX_PIXELS: u64 = 16_000_000;
const MAX_LAYER_OBJECTS: usize = 64;

pub(crate) struct PdfaOcr {
    engine: RecognitionEngine,
    app_data_dir: PathBuf,
    options: OcrOptions,
}

impl PdfaOcr {
    pub(crate) fn prepare(app_data_dir: &Path, language: Option<&str>) -> AppResult<Option<Self>> {
        enforce_ocr_allowed(app_data_dir)?;
        let language = validated_language(language)?;
        Ok(Self::prepare_recognition(
            app_data_dir,
            language,
            inspect_tesseract(app_data_dir, None),
        ))
    }

    fn prepare_recognition(
        app_data_dir: &Path,
        language: String,
        inspection: TesseractInspection,
    ) -> Option<Self> {
        let availability = inspection.availability;
        let engine = inspection.engine.filter(|_| availability.supported)?;
        if !language.split('+').all(|requested| {
            availability
                .languages
                .iter()
                .any(|model| model == requested)
        }) {
            return None;
        }
        let engine = engine.prepare(app_data_dir, &language, None, None).ok()?;
        let mut command = engine.command();
        command
            .env("OMP_THREAD_LIMIT", "1")
            .arg("-l")
            .arg(&language)
            .arg("--print-parameters");
        // Listing models proves their presence, while this command initializes
        // the exact selected set without opening a page. A partial set can exit
        // zero, so check the same bounded diagnostics as real page recognition.
        let probe = run_command_with_timeout(command, ocr_timeout(), None).ok()?;
        if !model_probe_initialized(probe.status.success(), &probe.stdout, &probe.stderr) {
            return None;
        }
        Some(Self {
            engine,
            app_data_dir: app_data_dir.to_owned(),
            options: OcrOptions {
                language,
                page_segmentation_mode: None,
                dpi: DPI as f32,
            },
        })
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

pub(crate) fn validate_pdfa_language(language: Option<&str>) -> AppResult<()> {
    validated_language(language).map(drop)
}

fn validated_language(language: Option<&str>) -> AppResult<String> {
    let language = validate_ocr_language(language)?;
    let mut codes = HashSet::new();
    for code in language.split('+') {
        if code.eq_ignore_ascii_case("osd") {
            return Err(AppError::InvalidInput(
                "Choose recognition languages for PDF/A OCR. The osd model only detects orientation and script.".into(),
            ));
        }
        if !codes.insert(code.to_ascii_lowercase()) {
            return Err(AppError::InvalidInput(
                "Choose each PDF/A OCR language only once.".into(),
            ));
        }
    }
    Ok(language)
}

fn model_probe_initialized(success: bool, stdout: &[u8], stderr: &[u8]) -> bool {
    check_recognition(success, stderr).is_ok()
        && stdout
            .split(|&byte| byte == b'\n')
            .any(|line| line.trim_ascii_end() == b"Tesseract parameters:")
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
    fn checks_ordered_distinct_recognition_languages() {
        assert_eq!(validated_language(None).unwrap(), "eng");
        assert_eq!(validated_language(Some("swe")).unwrap(), "swe");
        assert_eq!(validated_language(Some(" swe+eng ")).unwrap(), "swe+eng");
        assert_eq!(
            validated_language(Some("chi_tra_vert+eng")).unwrap(),
            "chi_tra_vert+eng"
        );
        for invalid in [
            "",
            "eng+",
            "eng++swe",
            "eng + swe",
            "eng;ls",
            "osd",
            "eng+OSD",
            "swe+swe",
            "eng+ENG",
        ] {
            assert!(
                validate_pdfa_language(Some(invalid)).is_err(),
                "accepted {invalid:?}"
            );
        }
        assert!(validate_pdfa_language(Some(&"a".repeat(97))).is_err());
    }

    #[test]
    fn initialization_refuses_a_successful_partial_model_load() {
        let parameters = b"Tesseract parameters:\r\ntextonly_pdf\t0\n";
        assert!(model_probe_initialized(true, parameters, b""));
        assert!(!model_probe_initialized(false, parameters, b""));
        assert!(!model_probe_initialized(true, b"", b""));
        for warning in [
            b"Error opening data file fixture/swe.traineddata".as_slice(),
            b"Failed loading language 'swe'",
        ] {
            assert!(!model_probe_initialized(true, parameters, warning));
        }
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
    fn bundled_combination_reuses_prepared_models_and_refuses_partial_loads() {
        use super::super::{OcrAvailability, TesseractEngine};
        use std::{fs, os::unix::fs::PermissionsExt};

        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let fixture = OcrScratch::new(&root).unwrap();
        let bin = fixture.0.join("bin");
        let resources = fixture.0.join("resources");
        let tessdata = resources.join("ocr/tessdata");
        let app_data = fixture.0.join("app-data");
        let ocr = app_data.join("ocr");
        let optional = ocr.join("languages");
        fs::create_dir_all(&bin).unwrap();
        fs::create_dir_all(&tessdata).unwrap();
        fs::create_dir_all(&optional).unwrap();
        fs::write(tessdata.join("eng.traineddata"), b"bundled English").unwrap();
        fs::write(tessdata.join("pdf.ttf"), b"bundled PDF font").unwrap();
        let swedish = optional.join("swe.traineddata");
        fs::write(&swedish, b"imported Swedish").unwrap();
        fs::write(optional.join("deu.traineddata"), b"unused model").unwrap();
        let executable = bin.join("900pdf-ocr");
        fs::write(
            &executable,
            r#"#!/bin/sh
set -eu
[ "$OMP_THREAD_LIMIT" = 1 ]
[ "$(cat "$TESSDATA_PREFIX/eng.traineddata")" = 'bundled English' ]
[ "$(cat "$TESSDATA_PREFIX/pdf.ttf")" = 'bundled PDF font' ]
[ ! -e "$TESSDATA_PREFIX/deu.traineddata" ]
if [ "$(cat "$TESSDATA_PREFIX/swe.traineddata")" != 'imported Swedish' ]; then
    printf '%s\n' "Failed loading language 'swe'" >&2
fi
if [ "$#" = 3 ]; then
    [ "$1 $2 $3" = '-l eng+swe --print-parameters' ]
    printf '%s\n' "$TESSDATA_PREFIX" > "${0%/*}/prepared-path"
    printf '%s\n' 'Tesseract parameters:'
else
    [ "$#" = 10 ]
    [ "$3 $4 $5 $6 $7 $8 $9 ${10}" = '-l eng+swe --dpi 150 -c textonly_pdf=1 -c tessedit_create_pdf=1' ]
    [ "$TESSDATA_PREFIX" = "$(cat "${0%/*}/prepared-path")" ]
    [ -s "$1" ]
    cp "${0%/*}/response.pdf" "$2.pdf"
fi
"#,
        )
        .unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
        blank_layer().save(bin.join("response.pdf")).unwrap();
        let prepared = || {
            let engine = TesseractEngine::bundled(&bin, &resources, true)
                .unwrap()
                .unwrap();
            let mut languages = vec!["eng".to_owned()];
            engine.add_optional_languages(&app_data, &mut languages);
            let inspection = TesseractInspection {
                engine: Some(engine),
                availability: OcrAvailability {
                    engine: "tesseract".into(),
                    supported: true,
                    path: None,
                    version: None,
                    languages,
                    reason: None,
                },
            };
            PdfaOcr::prepare_recognition(&app_data, "eng+swe".into(), inspection)
        };
        let scratch_count = || fs::read_dir(&ocr).unwrap().count() - 1; // installed languages
        let recognition = prepared().unwrap();
        assert_eq!(scratch_count(), 1);
        let model_dir = fs::read_to_string(bin.join("prepared-path")).unwrap();
        let model_dir = Path::new(model_dir.trim_end());
        for _ in 0..2 {
            assert!(recognition.recognize(&[255; 27], 3, 3, 150).is_ok());
            assert_eq!(scratch_count(), 1);
        }
        fs::write(model_dir.join("swe.traineddata"), b"unusable model").unwrap();
        assert!(recognition.recognize(&[255; 27], 3, 3, 150).is_err());
        assert_eq!(scratch_count(), 1);
        drop(recognition);
        assert!(!model_dir.exists());
        assert_eq!(scratch_count(), 0);

        fs::write(&swedish, b"unusable model").unwrap();
        assert!(prepared().is_none());
        assert_eq!(scratch_count(), 0);
        fs::remove_file(swedish).unwrap();
        assert!(prepared().is_none());
        assert_eq!(scratch_count(), 0);

        drop(fixture);
        fs::remove_dir(root.join("ocr")).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn receives_blank_and_rejects_bad_output_without_leaking_rasters() {
        use super::super::TesseractEngine;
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
            engine: TesseractEngine::system(executable)
                .prepare(&test_dir.0, "eng", None, None)
                .unwrap(),
            app_data_dir: test_dir.0.clone(),
            options: OcrOptions {
                language: "eng".into(),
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
