//! Resolve the shipped engine and isolate optional OCR language data.
use std::borrow::Cow;
use std::env;
use std::fs::{self, File, Metadata};
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::{is_ocr_language_code, AppError, AppResult, OcrScratch, SearchablePdfJob};

const SIDECAR_NAME: &str = if cfg!(windows) {
    "900pdf-ocr.exe"
} else {
    "900pdf-ocr"
};
const SYSTEM_NAME: &str = if cfg!(windows) {
    "tesseract.exe"
} else {
    "tesseract"
};
const PDF_FONT: &str = "pdf.ttf";
const MODEL_EXTENSION: &str = ".traineddata";
const MAX_MODEL_BYTES: u64 = 128 * 1024 * 1024;
const MAX_SELECTED_MODEL_BYTES: u64 = 256 * 1024 * 1024;

#[derive(Clone, Debug)]
pub(super) struct TesseractEngine {
    pub(super) executable: PathBuf,
    tessdata: Option<PathBuf>,
}

impl TesseractEngine {
    pub(super) fn discover() -> AppResult<Option<Self>> {
        let exe_dir = executable_directory()?;
        let bundle_required = !cfg!(debug_assertions) && is_installed(&exe_dir);
        if let Some(engine) = Self::bundled(&exe_dir, &bundle_resources(&exe_dir), bundle_required)?
        {
            return Ok(Some(engine));
        }
        Ok(env::var_os("PATH").and_then(|path| {
            env::split_paths(&path)
                .filter(|directory| directory.is_absolute())
                .map(|directory| directory.join(SYSTEM_NAME))
                .find(|candidate| is_executable_file(candidate))
                .map(Self::system)
        }))
    }

    pub(super) fn bundled(
        exe_dir: &Path,
        resources: &Path,
        required: bool,
    ) -> AppResult<Option<Self>> {
        let executable = exe_dir.join(SIDECAR_NAME);
        if !required && !executable.exists() {
            return Ok(None);
        }
        let tessdata = resources.join("ocr/tessdata");
        if !regular_file(&executable).is_some_and(|_| is_executable_file(&executable))
            || regular_file(&tessdata.join("eng.traineddata")).is_none()
            || regular_file(&tessdata.join(PDF_FONT)).is_none()
        {
            if !required {
                return Ok(None);
            }
            return Err(AppError::PdfEngine(
                "The bundled OCR engine or its English language files are missing. Reinstall 900PDF to restore offline OCR.".into(),
            ));
        }
        let tessdata = tessdata.canonicalize().map_err(|_| language_copy_error())?;
        Ok(Some(Self {
            executable,
            tessdata: Some(tessdata),
        }))
    }

    pub(super) fn system(executable: PathBuf) -> Self {
        Self {
            executable,
            tessdata: None,
        }
    }

    pub(super) fn command(&self) -> Command {
        self.command_using(self.tessdata.as_deref())
    }

    fn command_using(&self, tessdata: Option<&Path>) -> Command {
        let mut command = Command::new(subprocess_path(&self.executable).as_ref());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        if let Some(tessdata) = tessdata {
            command.env("TESSDATA_PREFIX", subprocess_path(tessdata).as_ref());
        }
        command
    }

    pub(super) fn add_optional_languages(&self, app_data_dir: &Path, languages: &mut Vec<String>) {
        if self.tessdata.is_none() {
            return;
        }
        if let Some(directory) = language_directory(app_data_dir) {
            if let Ok(files) = fs::read_dir(directory) {
                languages.extend(files.flatten().filter_map(|file| {
                    let name = file.file_name();
                    let code = name.to_str()?.strip_suffix(MODEL_EXTENSION)?;
                    if !is_optional_language_code(code) || model_file(&file.path()).is_none() {
                        return None;
                    }
                    Some(code.to_owned())
                }));
            }
        }
        languages.sort_unstable();
        languages.dedup();
    }

    pub(super) fn prepare(
        &self,
        app_data_dir: &Path,
        language: &str,
        page_segmentation_mode: Option<u8>,
        job: Option<&SearchablePdfJob<'_>>,
    ) -> AppResult<RecognitionEngine> {
        let Some(bundled) = self.tessdata.as_deref() else {
            return Ok(RecognitionEngine {
                engine: self.clone(),
                scratch: None,
            });
        };
        let mut codes = language.split('+').collect::<Vec<_>>();
        if matches!(page_segmentation_mode, Some(0 | 1 | 12))
            || codes.iter().any(|code| code.eq_ignore_ascii_case("osd"))
        {
            return Err(AppError::InvalidInput(
                "Bundled OCR does not support orientation or script detection. Rotate the page if needed and choose a recognition mode without orientation detection.".into(),
            ));
        }
        let optional = language_directory(app_data_dir);
        codes.sort_unstable();
        codes.dedup();
        let needs_scratch = codes
            .iter()
            .any(|code| model_file(&model_path(bundled, code)).is_none());
        if !needs_scratch {
            return Ok(RecognitionEngine {
                engine: self.clone(),
                scratch: None,
            });
        }

        let mut models = Vec::new();
        let mut bytes_remaining = MAX_SELECTED_MODEL_BYTES;
        for code in codes {
            let bundled_model = model_path(bundled, code);
            let source = if model_file(&bundled_model).is_some() {
                Some(bundled_model)
            } else {
                optional
                    .as_ref()
                    .filter(|_| is_optional_language_code(code))
                    .map(|dir| model_path(dir, code))
            };
            let Some((source, size)) =
                source.and_then(|path| model_file(&path).map(|size| (path, size)))
            else {
                return Err(AppError::InvalidInput(format!(
                    "OCR language '{code}' is unavailable. Choose installed recognition languages."
                )));
            };
            bytes_remaining = bytes_remaining.checked_sub(size).ok_or_else(|| {
                AppError::InvalidInput(
                    "The selected OCR language files are too large to use together.".into(),
                )
            })?;
            models.push((code, source, size));
        }

        let scratch = OcrScratch::new(app_data_dir)?;
        for (code, source, size) in models {
            copy_model(&source, &model_path(&scratch.0, code), size, job)?;
        }
        fs::copy(bundled.join(PDF_FONT), scratch.0.join(PDF_FONT))
            .map_err(|_| language_copy_error())?;
        Ok(RecognitionEngine {
            engine: self.clone(),
            scratch: Some(scratch),
        })
    }
}

pub(super) struct RecognitionEngine {
    engine: TesseractEngine,
    scratch: Option<OcrScratch>,
}

impl RecognitionEngine {
    pub(super) fn command(&self) -> Command {
        let tessdata = self.scratch.as_ref().map(|scratch| scratch.0.as_path());
        self.engine
            .command_using(tessdata.or(self.engine.tessdata.as_deref()))
    }
}

#[cfg(not(windows))]
pub(super) fn subprocess_path(path: &Path) -> Cow<'_, Path> {
    Cow::Borrowed(path)
}

#[cfg(windows)]
pub(super) fn subprocess_path(path: &Path) -> Cow<'_, Path> {
    use std::ffi::OsString;
    use std::path::{Component, Prefix};

    let mut components = path.components();
    let Some(Component::Prefix(prefix)) = components.next() else {
        return Cow::Borrowed(path);
    };
    // Tesseract joins paths with forward slashes. Windows verbatim paths
    // produced by canonicalize intentionally disable slash translation.
    let mut ordinary = match prefix.kind() {
        Prefix::VerbatimDisk(drive) => PathBuf::from(format!("{}:\\", char::from(drive))),
        Prefix::VerbatimUNC(server, share) => {
            let mut unc = OsString::from(r"\\");
            unc.push(server);
            unc.push(r"\");
            unc.push(share);
            PathBuf::from(unc)
        }
        _ => return Cow::Borrowed(path),
    };
    ordinary.extend(components.filter(|part| *part != Component::RootDir));
    Cow::Owned(ordinary)
}

fn bundle_resources(exe_dir: &Path) -> PathBuf {
    if is_macos_app(exe_dir) {
        return exe_dir.join("../Resources");
    }
    if cfg!(target_os = "linux") && exe_dir.ends_with("bin") {
        return exe_dir.join("../lib/900PDF");
    }
    exe_dir.to_path_buf()
}

fn is_macos_app(exe_dir: &Path) -> bool {
    cfg!(target_os = "macos") && exe_dir.ends_with("Contents/MacOS")
}

fn is_installed(exe_dir: &Path) -> bool {
    if cfg!(target_os = "macos") {
        // Tauri reports App for all Macs, including unbundled Cargo binaries.
        return is_macos_app(exe_dir);
    }
    let resources = bundle_resources(exe_dir);
    let has_resources = resources.join("ocr").is_dir() || resources.join("pdfium").is_dir();
    tauri::utils::platform::bundle_type().is_some()
        || (!exe_dir.join(".cargo-lock").is_file()
            && has_resources
            && (cfg!(windows) || (cfg!(target_os = "linux") && exe_dir.ends_with("bin"))))
}

fn executable_directory() -> AppResult<PathBuf> {
    tauri::utils::platform::external_bin_dir().map_err(|_| {
        AppError::FileSystem("Could not locate the 900PDF executable directory.".into())
    })
}

pub(super) fn cli_batch_app_data_dir() -> AppResult<PathBuf> {
    let exe_dir = executable_directory()?;
    let packaged = is_installed(&exe_dir) || exe_dir.join(SIDECAR_NAME).exists();
    if !packaged {
        return Ok(env::temp_dir().join("900pdf-cli"));
    }
    let config: serde_json::Value = serde_json::from_str(include_str!("../../../tauri.conf.json"))
        .expect("bundled Tauri configuration must be valid JSON");
    let identifier = config["identifier"]
        .as_str()
        .expect("Tauri bundle identifier is required");
    platform_data_dir()
        .map(|dir| dir.join(identifier))
        .ok_or_else(|| {
            AppError::FileSystem("Could not find the 900PDF application data directory.".into())
        })
}

#[cfg(not(windows))]
fn platform_data_dir() -> Option<PathBuf> {
    let home = || env::home_dir().filter(|dir| dir.is_absolute());
    if cfg!(target_os = "macos") {
        home().map(|dir| dir.join("Library/Application Support"))
    } else {
        env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|dir| dir.is_absolute())
            .or_else(|| home().map(|dir| dir.join(".local/share")))
    }
}

#[cfg(windows)]
fn platform_data_dir() -> Option<PathBuf> {
    use std::{
        ffi::{c_void, OsString},
        os::windows::ffi::OsStringExt,
        ptr,
    };

    #[repr(C)]
    struct Guid(u32, u16, u16, [u8; 8]);

    const ROAMING_APP_DATA: Guid = Guid(
        0x3eb685db,
        0x65f9,
        0x4cf6,
        [0xa0, 0x3a, 0xe3, 0xef, 0x65, 0x72, 0x9f, 0x3d],
    );
    const KF_FLAG_DONT_VERIFY: u32 = 0x0000_4000;

    #[link(name = "shell32")]
    extern "system" {
        fn SHGetKnownFolderPath(
            folder: *const Guid,
            flags: u32,
            token: *mut c_void,
            path: *mut *mut u16,
        ) -> i32;
    }
    #[link(name = "ole32")]
    extern "system" {
        fn CoTaskMemFree(memory: *mut c_void);
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn lstrlenW(value: *const u16) -> i32;
    }
    let mut buffer = ptr::null_mut();
    // The Windows shell returns a NUL-terminated UTF-16 allocation for the same
    // Roaming AppData known folder Tauri uses. Free it on both result paths.
    // Its directory can be absent on a fresh profile. Resolving the location
    // without an existence check lets the policy reader and OCR own filesystem access.
    unsafe {
        let status = SHGetKnownFolderPath(
            &ROAMING_APP_DATA,
            KF_FLAG_DONT_VERIFY,
            ptr::null_mut(),
            &mut buffer,
        );
        let result = if status == 0 && !buffer.is_null() {
            let chars = std::slice::from_raw_parts(buffer, lstrlenW(buffer) as usize);
            Some(PathBuf::from(OsString::from_wide(chars)))
        } else {
            None
        };
        CoTaskMemFree(buffer.cast());
        result
    }
}

fn language_directory(app_data_dir: &Path) -> Option<PathBuf> {
    let root = app_data_dir.canonicalize().ok()?;
    let languages = root.join("ocr/languages");
    // Stay within the app data directory even if the import folder is replaced with a link.
    if languages.canonicalize().ok().as_ref() == Some(&languages) && languages.is_dir() {
        return Some(languages);
    }
    None
}

fn is_optional_language_code(code: &str) -> bool {
    !code.eq_ignore_ascii_case("eng")
        && !code.eq_ignore_ascii_case("osd")
        && code.bytes().all(|byte| !byte.is_ascii_uppercase())
        && is_ocr_language_code(code)
}

fn model_path(directory: &Path, code: &str) -> PathBuf {
    directory.join(format!("{code}{MODEL_EXTENSION}"))
}

fn model_file(path: &Path) -> Option<u64> {
    regular_file(path)
        .map(|info| info.len())
        .filter(|size| (1..=MAX_MODEL_BYTES).contains(size))
}

fn regular_file(path: &Path) -> Option<Metadata> {
    fs::symlink_metadata(path).ok().filter(Metadata::is_file)
}

#[cfg(unix)]
fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path).is_ok_and(|info| info.is_file() && info.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable_file(path: &Path) -> bool {
    path.is_file()
}

fn copy_model(
    source: &Path,
    destination: &Path,
    size: u64,
    job: Option<&SearchablePdfJob<'_>>,
) -> AppResult<()> {
    let input = File::open(source).map_err(|_| language_copy_error())?;
    let input = same_file::Handle::from_file(input).map_err(|_| language_copy_error())?;
    if !input
        .as_file()
        .metadata()
        .is_ok_and(|meta| meta.is_file() && meta.len() == size)
        || source.canonicalize().ok().as_deref() != Some(source)
        || same_file::Handle::from_path(source).ok().as_ref() != Some(&input)
    {
        return Err(language_copy_error());
    }
    let mut input = io::Read::take(input.as_file(), size + 1);
    let mut output = File::create(destination).map_err(|_| language_copy_error())?;
    copy_model_bytes(&mut input, &mut output, size, job)
}

fn copy_model_bytes(
    input: &mut impl io::Read,
    output: &mut impl io::Write,
    expected: u64,
    job: Option<&SearchablePdfJob<'_>>,
) -> AppResult<()> {
    let mut buffer = [0; 64 * 1024];
    let mut copied = 0;
    loop {
        if let Some(job) = job {
            job.check()?;
        }
        let read = input.read(&mut buffer).map_err(|_| language_copy_error())?;
        if read == 0 {
            break;
        }
        copied += read as u64;
        if copied > expected {
            return Err(language_copy_error());
        }
        output
            .write_all(&buffer[..read])
            .map_err(|_| language_copy_error())?;
    }
    if copied != expected {
        return Err(language_copy_error());
    }
    Ok(())
}

fn language_copy_error() -> AppError {
    AppError::FileSystem("Could not prepare the selected offline OCR language files.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    fn set_up() -> (OcrScratch, PathBuf, PathBuf) {
        let fixture = OcrScratch::new(std::env::temp_dir().as_path()).unwrap();
        let exe_dir = fixture.0.join("bin");
        let resources = fixture.0.join("resources");
        let tessdata = resources.join("ocr/tessdata");
        fs::create_dir(&exe_dir).unwrap();
        fs::create_dir_all(&tessdata).unwrap();
        (fixture, exe_dir, resources)
    }

    fn install_mock(exe_dir: &Path, resources: &Path) -> TesseractEngine {
        let helper = exe_dir.join(SIDECAR_NAME);
        fs::write(&helper, b"fixture helper").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&helper, fs::Permissions::from_mode(0o700)).unwrap();
        }
        let tessdata = resources.join("ocr/tessdata");
        fs::write(tessdata.join("eng.traineddata"), b"bundled English").unwrap();
        fs::write(tessdata.join(PDF_FONT), b"bundled font").unwrap();
        TesseractEngine::bundled(exe_dir, resources, true)
            .unwrap()
            .unwrap()
    }

    fn tessdata(command: &Command) -> Option<PathBuf> {
        command
            .get_envs()
            .find(|(key, _)| *key == OsStr::new("TESSDATA_PREFIX"))
            .and_then(|(_, value)| value)
            .map(PathBuf::from)
    }

    #[test]
    fn installed_engine_requires_sidecar_and_english_data() {
        let (_fixture, exe_dir, resources) = set_up();
        assert!(TesseractEngine::bundled(&exe_dir, &resources, false)
            .unwrap()
            .is_none());
        assert!(TesseractEngine::bundled(&exe_dir, &resources, true).is_err());
        let bundled = install_mock(&exe_dir, &resources);
        assert_eq!(bundled.command().get_program(), exe_dir.join(SIDECAR_NAME));
        let bundled_data = resources.join("ocr/tessdata").canonicalize().unwrap();
        assert_eq!(
            tessdata(&bundled.command()).as_deref(),
            Some(subprocess_path(&bundled_data).as_ref())
        );
        assert_eq!(
            tessdata(&TesseractEngine::system(exe_dir.join(SYSTEM_NAME)).command()),
            None
        );
        fs::remove_file(resources.join("ocr/tessdata").join(PDF_FONT)).unwrap();
        assert!(TesseractEngine::bundled(&exe_dir, &resources, true).is_err());
        assert!(TesseractEngine::bundled(&exe_dir, &resources, false)
            .unwrap()
            .is_none());
    }

    #[test]
    fn copies_only_selected_models_and_never_uses_an_imported_english_model() {
        let (fixture, exe_dir, resources) = set_up();
        let bundle = install_mock(&exe_dir, &resources);
        let imports = fixture.0.join("ocr/languages");
        fs::create_dir_all(&imports).unwrap();
        fs::write(imports.join("swe.traineddata"), b"Swedish model").unwrap();
        fs::write(imports.join("deu.traineddata"), b"German model").unwrap();
        fs::write(imports.join("eng.traineddata"), b"replacement").unwrap();
        fs::write(imports.join("osd.traineddata"), b"orientation model").unwrap();
        fs::write(imports.join("900pdf-ocr"), b"unrelated file").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(
            imports.join("swe.traineddata"),
            imports.join("fra.traineddata"),
        )
        .unwrap();
        let mut languages = vec!["eng".to_owned()];
        bundle.add_optional_languages(&fixture.0, &mut languages);
        assert_eq!(languages, ["deu", "eng", "swe"]);

        let english = bundle.prepare(&fixture.0, "eng", None, None).unwrap();
        assert_eq!(tessdata(&english.command()), tessdata(&bundle.command()));
        assert!(bundle.prepare(&fixture.0, "fra", None, None).is_err());
        assert!(bundle.prepare(&fixture.0, "eng+osd", None, None).is_err());
        for mode in [0, 1, 12] {
            assert!(bundle.prepare(&fixture.0, "eng", Some(mode), None).is_err());
        }
        let recognition = bundle.prepare(&fixture.0, "eng+swe", None, None).unwrap();
        let data = tessdata(&recognition.command()).unwrap();
        assert_eq!(
            fs::read(data.join("eng.traineddata")).unwrap(),
            b"bundled English"
        );
        assert_eq!(
            fs::read(data.join("swe.traineddata")).unwrap(),
            b"Swedish model"
        );
        assert_eq!(fs::read(data.join(PDF_FONT)).unwrap(), b"bundled font");
        assert_eq!(fs::read_dir(&data).unwrap().count(), 3);
        drop(recognition);
        assert!(!data.exists());
    }

    #[test]
    fn copy_stops_if_the_model_size_changes() {
        let mut output = Vec::new();
        assert!(copy_model_bytes(&mut &b"too long"[..], &mut output, 3, None).is_err());
        assert!(output.is_empty());
        assert!(copy_model_bytes(&mut &b"short"[..], &mut output, 6, None).is_err());
    }

    #[cfg(windows)]
    #[test]
    fn resolves_roaming_app_data_for_an_isolated_windows_profile() {
        const CHILD: &str = "NINEHUNDREDPDF_KNOWN_FOLDER_TEST_CHILD";
        const READY: &[u8] = b"Isolated Roaming AppData resolved";
        const TEST: &str =
            "commands::ocr::engine::tests::resolves_roaming_app_data_for_an_isolated_windows_profile";
        if let Some(marker) = env::var_os(CHILD) {
            assert!(platform_data_dir().is_some_and(|path| path.is_absolute()));
            fs::write(marker, READY).unwrap();
            return;
        }

        let fixture = OcrScratch::new(env::temp_dir().as_path()).unwrap();
        let profile = fixture.0.join("profile ÅÄÖ");
        fs::create_dir(&profile).unwrap();
        let marker = profile.join("resolved");
        let mut child = Command::new(env::current_exe().unwrap());
        child
            .env_clear()
            .env(CHILD, &marker)
            .args(["--exact", TEST]);
        for key in ["SYSTEMROOT", "SYSTEMDRIVE", "WINDIR"] {
            if let Some(value) = env::var_os(key) {
                child.env(key, value);
            }
        }
        for key in ["USERPROFILE", "APPDATA", "LOCALAPPDATA", "TEMP", "TMP"] {
            child.env(key, &profile);
        }
        assert!(child.status().unwrap().success());
        assert_eq!(fs::read(marker).unwrap(), READY);
        assert!(!profile.join("AppData/Roaming").exists());
    }

    #[cfg(windows)]
    #[test]
    fn tesseract_receives_ordinary_windows_paths() {
        let drive = 'Z';
        let model = format!(r"{drive}:\Synthetic Folder\OCR\tessdata");
        let verbatim = format!(r"\\?\{model}");
        for (original, normalized) in [
            (verbatim.as_str(), model.as_str()),
            (
                r"\\?\UNC\server\share\OCR\scan.png",
                r"\\server\share\OCR\scan.png",
            ),
            (model.as_str(), model.as_str()),
        ] {
            assert_eq!(
                subprocess_path(Path::new(original)).as_ref(),
                Path::new(normalized)
            );
        }
    }
}
