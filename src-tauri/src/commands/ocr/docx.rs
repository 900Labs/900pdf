//! Recognize editable Word paragraphs from a checked, visible page raster.
mod positioned;
pub(crate) use positioned::DocxOcrLine;

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::pdf_engine::DocumentHandle;
use crate::AppState;

use super::{
    check_recognition, enforce_ocr_allowed, enforce_path_allowed, inspect_tesseract,
    prepare_selected_recognition, raster, recognition_language_failed, run_tesseract_output,
    validate_recognition_languages, AppError, AppResult, OcrOptions, OcrScratch, RecognitionEngine,
    SearchablePdfJob, DEFAULT_OCR_DPI,
};

const MAX_PAGE_TEXT_BYTES: u64 = 1024 * 1024;
const MAX_PAGE_PARAGRAPHS: usize = 4096;

pub(crate) struct DocxOcr {
    app_data_dir: PathBuf,
    recognition: RecognitionEngine,
    options: OcrOptions,
}

pub(crate) fn validate_docx_ocr_language(language: &str) -> AppResult<()> {
    validate_recognition_languages(Some(language), "Word").map(drop)
}

pub(crate) fn prepare_docx_ocr(
    state: &AppState,
    language: &str,
    job: &SearchablePdfJob<'_>,
) -> AppResult<DocxOcr> {
    job.check()?;
    enforce_ocr_allowed(&state.app_data_dir)?;
    let language = validate_recognition_languages(Some(language), "Word")?;
    let inspection = inspect_tesseract(&state.app_data_dir, Some(job));
    let recognition =
        prepare_selected_recognition(&state.app_data_dir, &language, inspection, Some(job))?
            .ok_or_else(language_unavailable)?;
    Ok(DocxOcr {
        app_data_dir: state.app_data_dir.clone(),
        recognition,
        options: OcrOptions {
            language,
            page_segmentation_mode: None,
            dpi: DEFAULT_OCR_DPI,
        },
    })
}

impl DocxOcr {
    pub(crate) fn recognize_page(
        &self,
        handle: &DocumentHandle,
        index: u32,
        job: &SearchablePdfJob<'_>,
    ) -> AppResult<Vec<String>> {
        self.with_page_raster(handle, index, job, false, |png, directory, _| {
            self.recognize_raster(png, directory, job)
        })
    }

    pub(crate) fn recognize_mixed_page(
        &self,
        handle: &DocumentHandle,
        index: u32,
        job: &SearchablePdfJob<'_>,
    ) -> AppResult<Vec<DocxOcrLine>> {
        self.with_page_raster(handle, index, job, true, |png, directory, raster| {
            let path = self.recognize_to_file(png, directory, job, "tsv")?;
            positioned::read_lines(&path, raster.pixels, raster.geometry.height)
        })
    }

    fn with_page_raster<T>(
        &self,
        handle: &DocumentHandle,
        index: u32,
        job: &SearchablePdfJob<'_>,
        mask_existing_text: bool,
        recognize: impl FnOnce(&Path, &Path, raster::OcrRaster) -> AppResult<T>,
    ) -> AppResult<T> {
        job.check()?;
        enforce_ocr_allowed(&self.app_data_dir)?;
        enforce_path_allowed(&self.app_data_dir, &handle.path, "Word OCR source")?;
        if u16::try_from(index).is_err() {
            return Err(AppError::InvalidInput(
                "Page index is out of range for Word OCR.".into(),
            ));
        }
        let scratch = OcrScratch::new(&self.app_data_dir)?;
        let png = scratch.0.join("page.png");
        let raster = raster::render_searchable_page(
            handle,
            index,
            self.options.dpi,
            &png,
            mask_existing_text,
        )?;
        let result = recognize(&png, &scratch.0, raster)?;
        job.check()?;
        Ok(result)
    }

    fn recognize_raster(
        &self,
        png: &Path,
        directory: &Path,
        job: &SearchablePdfJob<'_>,
    ) -> AppResult<Vec<String>> {
        let path = self.recognize_to_file(png, directory, job, "txt")?;
        let result = read_paragraphs(&path)?;
        job.check()?;
        Ok(result)
    }

    fn recognize_to_file(
        &self,
        png: &Path,
        directory: &Path,
        job: &SearchablePdfJob<'_>,
        format: &str,
    ) -> AppResult<PathBuf> {
        job.check()?;
        let base = directory.join("recognition");
        let output_option = format!("tessedit_create_{format}=1");
        let mut command = self.recognition.command();
        command.env("OMP_THREAD_LIMIT", "1");
        let result = run_tesseract_output(
            command,
            png,
            &base,
            &self.options,
            &[
                "--dpi",
                &self.options.dpi.round().to_string(),
                "-c",
                &output_option,
                "-c",
                "tessedit_create_pdf=0",
            ],
            Some(job),
        )?;
        if recognition_language_failed(&result.stderr) {
            return Err(language_unavailable());
        }
        check_recognition(result.status.success(), &result.stderr)?;
        Ok(base.with_extension(format))
    }
}

fn read_paragraphs(path: &Path) -> AppResult<Vec<String>> {
    paragraphs(&read_text(path, MAX_PAGE_TEXT_BYTES)?)
}

fn read_text(path: &Path, limit: u64) -> AppResult<String> {
    let metadata = fs::symlink_metadata(path).map_err(|_| unusable_text())?;
    if !metadata.is_file() || metadata.len() > limit {
        return Err(unusable_text());
    }
    let mut text = String::new();
    File::open(path)
        .and_then(|file| file.take(limit + 1).read_to_string(&mut text))
        .map_err(|_| unusable_text())?;
    if text.len() as u64 > limit {
        return Err(unusable_text());
    }
    Ok(text)
}

fn paragraphs(text: &str) -> AppResult<Vec<String>> {
    let mut paragraphs = Vec::new();
    let mut paragraph = String::new();
    // Tesseract separates text blocks with blank lines and may append a form feed.
    for block in text.split('\u{000c}') {
        for line in block.lines().chain(std::iter::once("")) {
            let line = clean_text(line);
            let line = line.trim();
            if line.is_empty() {
                if !paragraph.is_empty() {
                    if paragraphs.len() == MAX_PAGE_PARAGRAPHS {
                        return Err(AppError::InvalidInput(
                            "A scanned page contains too many OCR paragraphs for Word export."
                                .into(),
                        ));
                    }
                    paragraphs.push(std::mem::take(&mut paragraph));
                }
                continue;
            }
            if !paragraph.is_empty() {
                paragraph.push('\n');
            }
            paragraph.push_str(line);
        }
    }
    Ok(paragraphs)
}

fn clean_text(line: &str) -> String {
    line.chars()
        .filter(|&ch| (!ch.is_control() || ch == '\t') && !matches!(ch, '\u{fffe}' | '\u{ffff}'))
        .collect()
}

fn language_unavailable() -> AppError {
    AppError::InvalidInput("Word OCR language unavailable.".into())
}

fn unusable_text() -> AppError {
    AppError::PdfEngine("Word OCR did not produce usable text within the page limit.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_ordered_local_languages_and_rejects_malformed_choices() {
        assert_eq!(
            validate_recognition_languages(Some(" swe+eng "), "Word").unwrap(),
            "swe+eng"
        );
        for invalid in ["", "eng+", "eng+SWE+swe", "eng+osd", "eng/swe", "eng;ls"] {
            assert!(validate_docx_ocr_language(invalid).is_err());
        }
        assert!(validate_docx_ocr_language("swe+eng").is_ok());
    }

    #[test]
    fn recognizes_paragraphs_and_preserves_accents_and_internal_spacing() {
        let text = "  Blåbär och röda äpplen  \r\nVälkommen\r\n\r\nRésumé  0007\u{000c}Green\tpears\u{0000}\n";
        assert_eq!(
            paragraphs(text).unwrap(),
            [
                "Blåbär och röda äpplen\nVälkommen",
                "Résumé  0007",
                "Green\tpears"
            ]
        );
        assert!(paragraphs(" \r\n\u{000c}\u{ffff} ").unwrap().is_empty());
        assert!(paragraphs(&"a\n\n".repeat(MAX_PAGE_PARAGRAPHS + 1)).is_err());
    }

    #[test]
    fn bounds_and_validates_the_private_text_file() {
        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let scratch = OcrScratch::new(&root).unwrap();
        let output = scratch.0.join("recognition.txt");
        assert!(read_paragraphs(&output).is_err());
        fs::write(&output, b"\xFF\xFF").unwrap();
        assert!(read_paragraphs(&output).is_err());
        File::create(&output)
            .unwrap()
            .set_len(MAX_PAGE_TEXT_BYTES + 1)
            .unwrap();
        assert!(read_paragraphs(&output).is_err());
        drop(scratch);
        fs::remove_dir(root.join("ocr")).unwrap();
        fs::remove_dir(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn word_ocr_uses_one_text_only_invocation_and_refuses_partial_success() {
        use super::super::{cancel_ocr_searchable_pdf, TesseractEngine};
        use std::os::unix::fs::PermissionsExt;

        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let test_dir = OcrScratch::new(&root).unwrap();
        let executable = test_dir.0.join("tesseract");
        fs::write(
            &executable,
            r#"#!/bin/sh
set -eu
[ "$OMP_THREAD_LIMIT" = 1 ]
[ "$#" = 10 ]
[ "$3 $4 $5 $6 $7 $8 $9 ${10}" = '-l swe+eng --dpi 200 -c tessedit_create_txt=1 -c tessedit_create_pdf=0' ]
[ -s "$1" ]
printf '%s\n\n%s\n' 'Välkommen' 'Editable phrase' > "$2.txt"
if [ -e "$0.partial" ]; then
    printf '%s\n' "Failed loading language 'swe'" >&2
fi
"#,
        )
        .unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
        let recognition = DocxOcr {
            app_data_dir: test_dir.0.clone(),
            recognition: TesseractEngine::system(executable.clone())
                .prepare(&test_dir.0, "swe+eng", None, None)
                .unwrap(),
            options: OcrOptions {
                language: "swe+eng".into(),
                page_segmentation_mode: None,
                dpi: DEFAULT_OCR_DPI,
            },
        };
        let scratch = OcrScratch::new(&test_dir.0).unwrap();
        let png = scratch.0.join("page.png");
        fs::write(&png, b"synthetic raster placeholder").unwrap();
        let job_id = uuid::Uuid::new_v4().to_string();
        let job = SearchablePdfJob::new(&job_id, |_, _| {}).unwrap();
        let paragraphs = recognition
            .recognize_raster(&png, &scratch.0, &job)
            .unwrap();
        assert_eq!(paragraphs, ["Välkommen", "Editable phrase"]);
        assert!(!scratch.0.join("recognition.pdf").exists());

        fs::write(executable.with_extension("partial"), []).unwrap();
        assert!(matches!(
            recognition.recognize_raster(&png, &scratch.0, &job),
            Err(AppError::InvalidInput(message)) if message == "Word OCR language unavailable."
        ));
        let text = scratch.0.join("recognition.txt");
        fs::remove_file(&text).unwrap();
        assert!(cancel_ocr_searchable_pdf(job_id));
        assert!(recognition
            .recognize_raster(&png, &scratch.0, &job)
            .is_err());
        assert!(!text.exists());
        let stage = scratch.0.clone();
        drop(scratch);
        assert!(!stage.exists());
        drop(test_dir);
        fs::remove_dir(root.join("ocr")).unwrap();
        fs::remove_dir(root).unwrap();
    }
}
