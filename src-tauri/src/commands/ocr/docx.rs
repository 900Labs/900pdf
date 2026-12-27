//! Recognize editable Word text and word positions from a checked page raster.
mod positioned;
pub(crate) use positioned::{DocxOcrLine, DocxOcrWord};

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

pub(crate) struct DocxOcrPage {
    pub(crate) lines: Vec<DocxOcrLine>,
    /// Original plain OCR reading order for image-only pages.
    pub(crate) paragraphs: Vec<String>,
    /// Width of the cropped, rotated page in displayed PDF points.
    pub(crate) width: f32,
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
    pub(crate) fn recognize_positioned_page(
        &self,
        handle: &DocumentHandle,
        index: u32,
        job: &SearchablePdfJob<'_>,
        mask_existing_text: bool,
    ) -> AppResult<DocxOcrPage> {
        self.with_page_raster(
            handle,
            index,
            job,
            mask_existing_text,
            |png, directory, raster| {
                let include_text = !mask_existing_text;
                let base = self.recognize_to_files(png, directory, job, include_text)?;
                read_recognition(
                    &base,
                    raster.pixels,
                    [raster.geometry.width, raster.geometry.height],
                    include_text,
                )
            },
        )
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

    fn recognize_to_files(
        &self,
        png: &Path,
        directory: &Path,
        job: &SearchablePdfJob<'_>,
        include_text: bool,
    ) -> AppResult<PathBuf> {
        job.check()?;
        let base = directory.join("recognition");
        let text_option = if include_text {
            "tessedit_create_txt=1"
        } else {
            "tessedit_create_txt=0"
        };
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
                text_option,
                "-c",
                "tessedit_create_tsv=1",
                "-c",
                "tessedit_create_pdf=0",
            ],
            Some(job),
        )?;
        if recognition_language_failed(&result.stderr) {
            return Err(language_unavailable());
        }
        check_recognition(result.status.success(), &result.stderr)?;
        job.check()?;
        Ok(base)
    }
}

fn read_recognition(
    base: &Path,
    raster: (u32, u32),
    display_size: [f32; 2],
    include_text: bool,
) -> AppResult<DocxOcrPage> {
    let (paragraphs, lines) = if include_text {
        let paragraphs = read_paragraphs(&base.with_extension("txt"))?;
        // Pure scans keep their established TXT fallback when optional word
        // geometry is unavailable. Mixed pages require a validated TSV.
        let lines = positioned::read_lines(&base.with_extension("tsv"), raster, display_size)
            .unwrap_or_default();
        (paragraphs, lines)
    } else {
        let lines = positioned::read_lines(&base.with_extension("tsv"), raster, display_size)?;
        (Vec::new(), lines)
    };
    Ok(DocxOcrPage {
        lines,
        paragraphs,
        width: display_size[0],
    })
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
    fn word_ocr_uses_one_invocation_for_text_and_positions_and_refuses_partial_success() {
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
[ "$#" = 12 ]
[ "$3 $4 $5 $6 $7 $9 ${10} ${11} ${12}" = '-l swe+eng --dpi 200 -c -c tessedit_create_tsv=1 -c tessedit_create_pdf=0' ]
[ -s "$1" ]
printf 'call\n' >> "$2.calls"
case "$8" in
    tessedit_create_txt=1) printf '%s\n\n%s\n' 'Välkommen' 'Editable phrase' > "$2.txt" ;;
    tessedit_create_txt=0) ;;
    *) exit 1 ;;
esac
printf 'level\tpage_num\tblock_num\tpar_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n5\t1\t1\t1\t1\t1\t2\t4\t20\t8\t92\tVälkommen\n' > "$2.tsv"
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
        let base = recognition
            .recognize_to_files(&png, &scratch.0, &job, true)
            .unwrap();
        let pixels = (128, 128);
        let display = [320., 256.];
        let result = read_recognition(&base, pixels, display, true).unwrap();
        assert_eq!(result.paragraphs, ["Välkommen", "Editable phrase"]);
        assert_eq!(result.width, 320.);
        assert_eq!(result.lines[0].words[0].text, "Välkommen");
        assert_eq!(result.lines[0].words[0].confidence, Some(92.));
        assert_eq!(
            fs::read_to_string(base.with_extension("calls")).unwrap(),
            "call\n"
        );
        assert!(!base.with_extension("pdf").exists());

        fs::write(base.with_extension("tsv"), b"invalid").unwrap();
        let fallback = read_recognition(&base, pixels, display, true).unwrap();
        assert_eq!(fallback.paragraphs, result.paragraphs);
        assert!(fallback.lines.is_empty());
        assert!(read_recognition(&base, pixels, display, false).is_err());

        let text = base.with_extension("txt");
        fs::remove_file(&text).unwrap();
        recognition
            .recognize_to_files(&png, &scratch.0, &job, false)
            .unwrap();
        let mixed = read_recognition(&base, pixels, display, false).unwrap();
        assert!(mixed.paragraphs.is_empty());
        assert_eq!(mixed.lines[0].words[0].sequence, 0);
        assert!(!text.exists());

        fs::write(executable.with_extension("partial"), []).unwrap();
        assert!(matches!(
            recognition.recognize_to_files(&png, &scratch.0, &job, true),
            Err(AppError::InvalidInput(message)) if message == "Word OCR language unavailable."
        ));
        fs::remove_file(&text).unwrap();
        assert!(cancel_ocr_searchable_pdf(job_id));
        assert!(recognition
            .recognize_to_files(&png, &scratch.0, &job, true)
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
