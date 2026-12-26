//! Run a pinned, offline CMS verifier against a private copy of the saved bytes.
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Sender};
use std::thread;
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use super::{CertificateStatus, SignatureIntegrity, SignatureTrust, MAX_PDF_BYTES, MAX_SIGNATURES};
use crate::commands::policy::enforce_path_allowed;

const DIRECTORY_OVERRIDE: &str = "NINEHUNDREDPDF_SIGNATURE_DIR";
const TRUST_PIN: &str = "NINEHUNDREDPDF_TRUSTED_SIGNER_SHA256";
const PROTOCOL: &str = "900PDF-SIGNATURE-V1";
const HELPER_SOURCE: &[u8] = include_bytes!("Verify.java");
const TIMEOUT: Duration = Duration::from_secs(30);
const STDOUT_LIMIT: usize = 2_048;
const STDERR_LIMIT: usize = 8_192;
const MAX_CMS_BYTES: usize = 1024 * 1024;
const MAX_VERIFIED_BYTES: u64 = 512 * 1024 * 1024;

const JARS: [Jar; 3] = [
    Jar {
        name: "bcprov-jdk18on-1.87.jar",
        size: 7_337_657,
        sha256: "12d2d3dd82a9ec15e92ec7c7943ee64f6097c6dc12c07e984f1693b77565b9aa",
    },
    Jar {
        name: "bcpkix-jdk18on-1.87.jar",
        size: 1_381_169,
        sha256: "a44be2660d72ed88673372b8cc2d53a25a5aaf27122fb803ed93f07147536aa1",
    },
    Jar {
        name: "bcutil-jdk18on-1.87.jar",
        size: 804_361,
        sha256: "af46dd381553fdc466cd0c18f8bf2144c7dbcb7337eee3e16cab15e96613ddf0",
    },
];

struct Jar {
    name: &'static str,
    size: u64,
    sha256: &'static str,
}

pub(super) struct Input<'a> {
    pub(super) first_length: u64,
    pub(super) second_offset: u64,
    pub(super) second_length: u64,
    pub(super) cms: &'a [u8],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Finding {
    pub(super) integrity: SignatureIntegrity,
    pub(super) certificate: CertificateStatus,
    pub(super) trust: SignatureTrust,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Error {
    Unavailable,
    Failed,
}

impl From<io::Error> for Error {
    fn from(_: io::Error) -> Self {
        Self::Failed
    }
}

pub(super) fn verify(
    app_data_dir: &Path,
    bytes: Vec<u8>,
    signatures: &[Input<'_>],
) -> Result<Vec<Finding>, Error> {
    let directory = std::env::var_os(DIRECTORY_OVERRIDE)
        .map_or_else(|| app_data_dir.join("validators"), PathBuf::from);
    if !local_absolute(&directory) || !local_absolute(app_data_dir) {
        return Err(Error::Unavailable);
    }
    let java = java_path().ok_or(Error::Unavailable)?;
    let pin = match std::env::var_os(TRUST_PIN) {
        Some(pin) => Some(parse_pin(pin.to_str().ok_or(Error::Unavailable)?)?),
        None => None,
    };
    let request = request_bytes(bytes.len(), signatures, pin.as_deref())?;
    let job = Job::new(app_data_dir)?;
    let mut staged = Vec::new();
    for jar in &JARS {
        let path = directory.join(jar.name);
        let path_text = path.to_str().ok_or(Error::Unavailable)?;
        enforce_path_allowed(app_data_dir, path_text, "signature verifier dependency")
            .map_err(|_| Error::Unavailable)?;
        staged.push(stage_jar(&path, &job.0.join(jar.name), jar)?);
    }
    staged.push(write_private(&job.0.join("Verify.java"), HELPER_SOURCE)?);
    staged.push(write_private(&job.0.join("request.txt"), &request)?);
    staged.push(write_private(&job.0.join("source.pdf"), &bytes)?);
    drop(bytes);
    for (index, signature) in signatures.iter().enumerate() {
        staged.push(write_private(
            &job.0.join(format!("signature-{index}.der")),
            signature.cms,
        )?);
    }

    let mut command = verifier_command(&java, &job.0)?;
    let (success, stdout) = run_with_limits(&mut command, TIMEOUT)?;
    if !success || !staged.iter().all(StagedFile::unchanged) {
        return Err(Error::Failed);
    }
    parse_report(&stdout, signatures.len(), pin.is_some()).ok_or(Error::Failed)
}

fn parse_pin(value: &str) -> Result<String, Error> {
    if value.len() != 64 || !value.as_bytes().iter().all(u8::is_ascii_hexdigit) {
        return Err(Error::Unavailable);
    }
    Ok(value.to_ascii_lowercase())
}

fn request_bytes(
    size: usize,
    signatures: &[Input<'_>],
    pin: Option<&str>,
) -> Result<Vec<u8>, Error> {
    if size as u64 > MAX_PDF_BYTES || !(1..=MAX_SIGNATURES).contains(&signatures.len()) {
        return Err(Error::Failed);
    }
    let mut request = Vec::new();
    writeln!(
        request,
        "{PROTOCOL}\n{}\n{}",
        pin.unwrap_or("-"),
        signatures.len()
    )?;
    let mut remaining = MAX_VERIFIED_BYTES;
    for signature in signatures {
        let Input {
            first_length,
            second_offset,
            second_length,
            cms,
        } = *signature;
        if first_length == 0
            || second_length == 0
            || first_length >= second_offset
            || second_offset
                .checked_add(second_length)
                .is_none_or(|end| end > size as u64)
            || cms.is_empty()
            || cms.len() > MAX_CMS_BYTES
        {
            return Err(Error::Failed);
        }
        remaining = remaining
            .checked_sub(first_length + second_length)
            .ok_or(Error::Failed)?;
        writeln!(request, "{first_length} {second_offset} {second_length}")?;
    }
    Ok(request)
}

fn parse_report(bytes: &[u8], count: usize, has_pin: bool) -> Option<Vec<Finding>> {
    if count == 0 || count > MAX_SIGNATURES || bytes.len() > STDOUT_LIMIT {
        return None;
    }
    let text = std::str::from_utf8(bytes).ok()?.strip_suffix('\n')?;
    let mut lines = text
        .split('\n')
        .map(|line| line.strip_suffix('\r').unwrap_or(line));
    if lines.next()? != PROTOCOL {
        return None;
    }
    let findings = (&mut lines)
        .take(count)
        .map(|line| parse_finding(line, has_pin))
        .collect::<Option<Vec<_>>>()?;
    (findings.len() == count && lines.next().is_none()).then_some(findings)
}

fn parse_finding(line: &str, has_pin: bool) -> Option<Finding> {
    let mut fields = line.split(' ');
    let integrity = match fields.next()? {
        "valid" => SignatureIntegrity::Valid,
        "invalid" => SignatureIntegrity::Invalid,
        "unsupported" => SignatureIntegrity::Unsupported,
        _ => return None,
    };
    let certificate = match fields.next()? {
        "current" => CertificateStatus::Current,
        "expired" => CertificateStatus::Expired,
        "notYetValid" => CertificateStatus::NotYetValid,
        "unknown" => CertificateStatus::Unknown,
        _ => return None,
    };
    let trust = match fields.next()? {
        "pinned" => SignatureTrust::Pinned,
        "untrusted" => SignatureTrust::Untrusted,
        "notChecked" => SignatureTrust::NotChecked,
        _ => return None,
    };
    let consistent = match integrity {
        SignatureIntegrity::Valid => {
            certificate != CertificateStatus::Unknown
                && has_pin == (trust != SignatureTrust::NotChecked)
        }
        SignatureIntegrity::Invalid => trust == SignatureTrust::NotChecked,
        SignatureIntegrity::Unsupported => {
            certificate == CertificateStatus::Unknown && trust == SignatureTrust::NotChecked
        }
    };
    (consistent && fields.next().is_none()).then_some(Finding {
        integrity,
        certificate,
        trust,
    })
}

#[cfg(not(windows))]
fn local_absolute(path: &Path) -> bool {
    path.is_absolute()
}

#[cfg(windows)]
fn local_absolute(path: &Path) -> bool {
    use std::path::{Component, Prefix};
    path.is_absolute()
        && matches!(
            path.components().next(),
            Some(Component::Prefix(prefix))
                if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))
        )
}

fn java_path() -> Option<PathBuf> {
    let path = match std::env::var_os("JAVA_HOME") {
        Some(home) => {
            let home = PathBuf::from(home);
            if !local_absolute(&home) {
                return None;
            }
            home.join("bin")
                .join(if cfg!(windows) { "java.exe" } else { "java" })
        }
        #[cfg(unix)]
        None => PathBuf::from("/usr/bin/java"),
        #[cfg(not(unix))]
        None => return None,
    };
    let info = path.metadata().ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if info.permissions().mode() & 0o111 == 0 {
            return None;
        }
    }
    info.is_file().then_some(path)
}

struct Job(PathBuf);

impl Job {
    fn new(parent: &Path) -> io::Result<Self> {
        let path = parent.join(format!(".900pdf-signatures-{}", uuid::Uuid::new_v4()));
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.recursive(false).create(&path)?;
        Ok(Self(path))
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct StagedFile {
    path: PathBuf,
    identity: same_file::Handle,
    size: u64,
    hash: [u8; 32],
}

impl StagedFile {
    fn unchanged(&self) -> bool {
        self.check().unwrap_or(false)
    }

    fn check(&self) -> io::Result<bool> {
        let metadata = self.path.symlink_metadata()?;
        if !metadata.is_file() || metadata.len() != self.size {
            return Ok(false);
        }
        let file = File::open(&self.path)?;
        if !file.metadata()?.is_file() {
            return Ok(false);
        }
        let current = same_file::Handle::from_file(file)?;
        if current != self.identity {
            return Ok(false);
        }
        let mut digest = Sha256::new();
        let size = io::copy(&mut current.as_file().take(self.size + 1), &mut digest)?;
        let hash: [u8; 32] = digest.finalize().into();
        Ok(size == self.size && self.hash == hash)
    }
}

fn write_private(path: &Path, bytes: &[u8]) -> io::Result<StagedFile> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut file = options.open(path)?;
    file.write_all(bytes)?;
    Ok(StagedFile {
        path: path.to_owned(),
        identity: same_file::Handle::from_file(file)?,
        size: bytes.len() as u64,
        hash: Sha256::digest(bytes).into(),
    })
}

fn stage_jar(source: &Path, destination: &Path, jar: &Jar) -> Result<StagedFile, Error> {
    if !source
        .symlink_metadata()
        .is_ok_and(|info| info.is_file() && info.len() == jar.size)
    {
        return Err(Error::Unavailable);
    }
    let file = File::open(source).map_err(|_| Error::Unavailable)?;
    if !file
        .metadata()
        .is_ok_and(|info| info.is_file() && info.len() == jar.size)
    {
        return Err(Error::Unavailable);
    }
    let mut bytes = Vec::with_capacity(jar.size as usize);
    file.take(jar.size + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Error::Unavailable)?;
    if bytes.len() as u64 != jar.size || format!("{:x}", Sha256::digest(&bytes)) != jar.sha256 {
        return Err(Error::Unavailable);
    }
    Ok(write_private(destination, &bytes)?)
}

fn verifier_command(java: &Path, job: &Path) -> Result<Command, Error> {
    let classpath =
        std::env::join_paths(JARS.iter().map(|jar| jar.name)).map_err(|_| Error::Failed)?;
    let mut command = Command::new(java);
    command.current_dir(job).env_clear().stdin(Stdio::null());
    #[cfg(target_os = "linux")]
    command.env("LC_ALL", "C.UTF-8");
    // All Java configuration and transient files stay in the private job.
    for key in [
        "HOME",
        "USERPROFILE",
        "APPDATA",
        "LOCALAPPDATA",
        "XDG_CONFIG_HOME",
        "TEMP",
        "TMP",
        "TMPDIR",
    ] {
        command.env(key, job);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        for key in ["SystemRoot", "WINDIR"] {
            if let Some(value) = std::env::var_os(key) {
                command.env(key, value);
            }
        }
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    command
        .args([
            "-Xmx192m",
            "-XX:ActiveProcessorCount=2",
            "-XX:-UsePerfData",
            "-XX:-HeapDumpOnOutOfMemoryError",
            "-XX:-CreateCoredumpOnCrash",
            "-XX:ErrorFile=./jvm-error.log",
            "-Dfile.encoding=UTF-8",
            "-Duser.home=.",
            "-Djava.io.tmpdir=.",
            "-Djava.awt.headless=true",
            "--source",
            "17",
            "--class-path",
        ])
        .arg(classpath)
        .arg("Verify.java");
    Ok(command)
}

struct RunningChild(Child);

impl Drop for RunningChild {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }
}

type Capture = Result<(bool, Vec<u8>), Error>;

fn capture_pipe(
    pipe: impl Read + Send + 'static,
    is_stdout: bool,
    limit: usize,
    sender: Sender<Capture>,
) -> io::Result<()> {
    thread::Builder::new().spawn(move || {
        let mut bytes = Vec::new();
        let result = match pipe.take((limit + 1) as u64).read_to_end(&mut bytes) {
            Ok(length) if length <= limit => Ok((is_stdout, bytes)),
            _ => Err(Error::Failed),
        };
        let _ = sender.send(result);
    })?;
    Ok(())
}

fn run_with_limits(command: &mut Command, timeout: Duration) -> Result<(bool, Vec<u8>), Error> {
    let started = Instant::now();
    let mut child = RunningChild(
        command
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|_| Error::Unavailable)?,
    );
    let stdout = child.0.stdout.take().ok_or(Error::Failed)?;
    let stderr = child.0.stderr.take().ok_or(Error::Failed)?;
    let (sender, receiver) = mpsc::channel();
    capture_pipe(stdout, true, STDOUT_LIMIT, sender.clone())?;
    capture_pipe(stderr, false, STDERR_LIMIT, sender)?;

    let mut report = None;
    let mut clean_stderr = false;
    loop {
        let remaining = timeout.saturating_sub(started.elapsed());
        if remaining.is_zero() {
            return Err(Error::Failed);
        }
        let interval = remaining.min(Duration::from_millis(25));
        if report.is_some() && clean_stderr {
            if let Some(status) = child.0.try_wait()? {
                return Ok((status.success(), report.ok_or(Error::Failed)?));
            }
            thread::sleep(interval);
            continue;
        }
        match receiver.recv_timeout(interval) {
            Ok(Ok((true, bytes))) => report = Some(bytes),
            Ok(Ok((false, bytes))) if bytes.iter().all(u8::is_ascii_whitespace) => {
                clean_stderr = true
            }
            Ok(Ok((false, bytes))) if missing_java_runtime(&bytes) => {
                return Err(Error::Unavailable)
            }
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            _ => return Err(Error::Failed),
        }
    }
}

fn missing_java_runtime(stderr: &[u8]) -> bool {
    let text = String::from_utf8_lossy(stderr);
    text.contains("Unable to locate a Java Runtime")
        || text.contains("No Java runtime present")
        || text.contains("Unrecognized option: --source")
        || text.contains("invalid source release: 17")
        || text.contains("Module jdk.compiler not found")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn verifier_paths_require_an_absolute_local_directory() {
        assert!(!local_absolute(Path::new("validators")));
        assert!(local_absolute(&std::env::current_dir().unwrap()));
        #[cfg(windows)]
        assert!(!local_absolute(Path::new(r"\\server\share\validators")));
    }

    #[test]
    fn report_accepts_only_the_expected_number_of_consistent_enum_records() {
        let report = b"900PDF-SIGNATURE-V1\nvalid current pinned\ninvalid expired notChecked\n";
        let findings = parse_report(report, 2, true).unwrap();
        assert_eq!(findings[0].trust, SignatureTrust::Pinned);
        assert_eq!(findings[1].integrity, SignatureIntegrity::Invalid);
        assert_eq!(findings[1].certificate, CertificateStatus::Expired);
        assert!(parse_report(report, 1, true).is_none());
        assert!(parse_report(report, 3, true).is_none());
        assert!(parse_report(report, 2, false).is_none());
        for malformed in [
            b"900PDF-SIGNATURE-V1\ninvalid current pinned\n".as_slice(),
            b"900PDF-SIGNATURE-V1\nunsupported current notChecked\n",
            b"900PDF-SIGNATURE-V1\nvalid unknown notChecked\n",
            b"900PDF-SIGNATURE-V1\nvalid  current notChecked\n",
            b"900PDF-SIGNATURE-V1\nvalid current notChecked detail\n",
            b"900PDF-SIGNATURE-V1\nvalid current notChecked",
            b"900PDF-SIGNATURE-V1\nvalid current notChecked\n\n",
        ] {
            assert!(parse_report(malformed, 1, false).is_none());
        }
        let unsupported = b"900PDF-SIGNATURE-V1\r\nunsupported unknown notChecked\r\n";
        assert!(parse_report(unsupported, 1, false).is_some());
    }

    #[test]
    fn input_limits_bound_ranges_count_and_combined_streaming_work() {
        let signature = Input {
            first_length: 10,
            second_offset: 25,
            second_length: 15,
            cms: b"synthetic",
        };
        let request = request_bytes(40, &[signature], None).unwrap();
        assert_eq!(request, b"900PDF-SIGNATURE-V1\n-\n1\n10 25 15\n");
        assert_eq!(request_bytes(40, &[], None), Err(Error::Failed));
        let out_of_bounds = Input {
            first_length: 10,
            second_offset: u64::MAX,
            second_length: 15,
            cms: b"synthetic",
        };
        assert_eq!(
            request_bytes(40, &[out_of_bounds], None),
            Err(Error::Failed)
        );
        let maximums: Vec<_> = (0..MAX_SIGNATURES)
            .map(|_| Input {
                first_length: MAX_PDF_BYTES - 2,
                second_offset: MAX_PDF_BYTES - 1,
                second_length: 1,
                cms: b"synthetic",
            })
            .collect();
        assert_eq!(
            request_bytes(MAX_PDF_BYTES as usize, &maximums, None),
            Err(Error::Failed)
        );
        assert_eq!(parse_pin(&"AB".repeat(32)).unwrap(), "ab".repeat(32));
        assert_eq!(parse_pin("invalid"), Err(Error::Unavailable));
    }

    #[test]
    fn stages_only_the_pinned_dependency_bytes_and_removes_private_files() {
        let job = Job::new(&std::env::temp_dir()).unwrap();
        let jar = Jar {
            name: "fixture.jar",
            size: 3,
            sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        };
        let source = job.0.join("candidate.jar");
        let staged = job.0.join(jar.name);
        write_private(&source, b"bad").unwrap();
        assert!(matches!(
            stage_jar(&source, &staged, &jar),
            Err(Error::Unavailable)
        ));
        assert!(!staged.exists());
        fs::write(&source, b"abc").unwrap();
        let pin = stage_jar(&source, &staged, &jar).unwrap();
        assert_eq!(fs::read(&staged).unwrap(), b"abc");
        assert!(pin.unchanged());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                staged.metadata().unwrap().permissions().mode() & 0o777,
                0o600
            );
            assert_eq!(
                job.0.metadata().unwrap().permissions().mode() & 0o777,
                0o700
            );
        }
        fs::write(&staged, b"tam").unwrap();
        assert!(!pin.unchanged());
        fs::rename(&staged, job.0.join("moved.jar")).unwrap();
        fs::write(&staged, b"abc").unwrap();
        assert!(!pin.unchanged());
        drop(pin);
        let path = job.0.clone();
        drop(job);
        assert!(!path.exists());
    }

    #[cfg(unix)]
    #[test]
    fn runner_reaps_a_timed_out_child_and_refuses_oversized_output() {
        let mut hanging = Command::new("/bin/sh");
        hanging.args(["-c", "while :; do :; done"]);
        assert_eq!(
            run_with_limits(&mut hanging, Duration::from_millis(40)),
            Err(Error::Failed)
        );
        let mut noisy = Command::new("/bin/sh");
        noisy.args(["-c", "while :; do printf '%4096s' a; done"]);
        assert_eq!(
            run_with_limits(&mut noisy, Duration::from_secs(2)),
            Err(Error::Failed)
        );
    }
}
