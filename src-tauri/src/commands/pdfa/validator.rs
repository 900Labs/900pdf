use std::borrow::Cow;
use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use serde::{de::IgnoredAny, Deserialize};
use sha2::{Digest, Sha256};

use super::Validation;

const JAR_NAME: &str = "cli-1.30.4.jar";
const JAR_SIZE: u64 = 16_057_024;
const JAR_SHA256: &str = "f00c4d2a18dd3af7e9450bc9ac6688726fc4acf1a9d97d52e3e992021e84f93e";
const TIMEOUT: Duration = Duration::from_secs(30);
const REPORT_LIMIT: usize = 512 * 1024;
const STDERR_LIMIT: usize = 32 * 1024;
const MAX_FINDINGS: usize = 12;
const PROFILE: &str = "PDF/A-2b validation profile";
const PASS_STATEMENT: &str = "PDF file is compliant with Validation Profile requirements.";
const FAIL_STATEMENT: &str = "PDF file is not compliant with Validation Profile requirements.";

pub(super) fn available(app_data_dir: &Path) -> bool {
    discover(app_data_dir).is_some()
}

pub(super) fn check(document: &Path, app_data_dir: &Path) -> Validation {
    match validate(document, app_data_dir) {
        Ok(verdict) => verdict,
        Err(RunError::Unavailable) => Validation::Unavailable,
        Err(RunError::Failed) => Validation::Failed,
    }
}

fn discover(app_data_dir: &Path) -> Option<(PathBuf, PathBuf)> {
    let jar = std::env::var_os("NINEHUNDREDPDF_VERAPDF_JAR").map_or_else(
        || app_data_dir.join("validators").join(JAR_NAME),
        PathBuf::from,
    );
    if !jar.is_absolute()
        || !jar
            .metadata()
            .is_ok_and(|info| info.is_file() && info.len() == JAR_SIZE)
    {
        return None;
    }
    Some((jar, java_path()?))
}

fn java_path() -> Option<PathBuf> {
    let path = match std::env::var_os("JAVA_HOME") {
        Some(home) => {
            let home = PathBuf::from(home);
            if !home.is_absolute() {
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

fn validate(document: &Path, app_data_dir: &Path) -> Result<Validation, RunError> {
    let (jar, java) = discover(app_data_dir).ok_or(RunError::Unavailable)?;
    let snapshot = document.metadata()?;
    if !document.is_absolute() || !snapshot.is_file() {
        return Err(RunError::Failed);
    }
    let parent = document.parent().ok_or(RunError::Failed)?;
    let job = ValidatorJob::new(parent)?;
    stage_jar(&jar, &job.0.join("cli.jar"))?;
    let input = Path::new("..").join(document.file_name().ok_or(RunError::Failed)?);
    let job_path = java_path_argument(&job.0);
    let mut command = validator_command(&java, &job_path, &input);
    let (exit_code, report) = run_with_limits(&mut command, TIMEOUT)?;
    let expected = job_path.join(input);
    Ok(
        parse_report(exit_code, &report, [&expected, document], snapshot.len())
            .unwrap_or(Validation::Failed),
    )
}

fn stage_jar(source: &Path, destination: &Path) -> Result<(), RunError> {
    let file = File::open(source).map_err(|_| RunError::Unavailable)?;
    if !file
        .metadata()
        .is_ok_and(|info| info.is_file() && info.len() == JAR_SIZE)
    {
        return Err(RunError::Unavailable);
    }
    let mut bytes = Vec::with_capacity(JAR_SIZE as usize);
    file.take(JAR_SIZE + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| RunError::Unavailable)?;
    if bytes.len() as u64 != JAR_SIZE || format!("{:x}", Sha256::digest(&bytes)) != JAR_SHA256 {
        return Err(RunError::Unavailable);
    }

    // Execute the authenticated bytes, even if the configured source path changes.
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(destination)?.write_all(&bytes)?;
    Ok(())
}

struct ValidatorJob(PathBuf);

impl ValidatorJob {
    fn new(parent: &Path) -> io::Result<Self> {
        let path = parent.join(format!("validator-{}", uuid::Uuid::new_v4()));
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            fs::DirBuilder::new().mode(0o700).create(&path)?;
        }
        #[cfg(not(unix))]
        fs::create_dir(&path)?;
        Ok(Self(path))
    }
}

impl Drop for ValidatorJob {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[cfg(not(windows))]
fn java_path_argument(path: &Path) -> Cow<'_, Path> {
    Cow::Borrowed(path)
}

#[cfg(windows)]
fn java_path_argument(path: &Path) -> Cow<'_, Path> {
    use std::ffi::OsString;
    use std::path::{Component, Prefix};

    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return Cow::Borrowed(path);
    };
    // The JDK launcher and File API use ordinary DOS and UNC paths. Rust retains
    // the canonical verbatim paths for the source and filesystem checks.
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
    ordinary.extend(parts.filter(|part| *part != Component::RootDir));
    Cow::Owned(ordinary)
}

fn validator_command(java: &Path, job: &Path, document: &Path) -> Command {
    let mut command = Command::new(java);
    command.current_dir(job).env_clear();
    #[cfg(target_os = "linux")]
    command.env("LC_ALL", "C.UTF-8");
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
        // Keep the Windows loader's system directory and avoid opening a console window.
        for key in ["SystemRoot", "WINDIR"] {
            if let Some(value) = std::env::var_os(key) {
                command.env(key, value);
            }
        }
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }

    // The pinned CLI loads only its built-in profile. The JVM and veraPDF use this
    // job directory for configuration, temporary files, and any diagnostic file.
    command.args([
        "-Xmx384m",
        "-XX:-UsePerfData",
        "-XX:-HeapDumpOnOutOfMemoryError",
        "-XX:-CreateCoredumpOnCrash",
        "-XX:ErrorFile=./jvm-error.log",
        "-Djava.awt.headless=true",
        "-Dfile.encoding=UTF-8",
        "-Duser.home=.",
        "-Djava.io.tmpdir=.",
        "-Djavax.xml.accessExternalDTD=",
        "-Djavax.xml.accessExternalSchema=",
        "-Djavax.xml.accessExternalStylesheet=",
    ]);
    command
        .args([
            "-jar",
            "cli.jar",
            "--format",
            "json",
            "-f",
            "2b",
            "--maxfailuresdisplayed",
            "1",
            "--loglevel",
            "0",
        ])
        .arg(document)
        .stdin(Stdio::null());
    command
}

#[derive(Debug)]
enum RunError {
    Unavailable,
    Failed,
}

impl From<io::Error> for RunError {
    fn from(_: io::Error) -> Self {
        Self::Failed
    }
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

type Capture = Result<(bool, Vec<u8>), RunError>;

fn capture_pipe(
    pipe: impl Read + Send + 'static,
    is_stdout: bool,
    limit: usize,
    sender: Sender<Capture>,
) -> io::Result<()> {
    thread::Builder::new().spawn(move || {
        let mut bytes = Vec::new();
        let result = pipe.take((limit + 1) as u64).read_to_end(&mut bytes);
        let captured = match result {
            Ok(length) if length <= limit => Ok((is_stdout, bytes)),
            _ => Err(RunError::Failed),
        };
        let _ = sender.send(captured);
    })?;
    Ok(())
}

fn run_with_limits(command: &mut Command, timeout: Duration) -> Result<(i32, Vec<u8>), RunError> {
    let started = Instant::now();
    let macos_java_stub = cfg!(target_os = "macos") && command.get_program() == "/usr/bin/java";
    let mut child = RunningChild(
        command
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|_| RunError::Unavailable)?,
    );
    let stdout = child.0.stdout.take().ok_or(RunError::Failed)?;
    let stderr = child.0.stderr.take().ok_or(RunError::Failed)?;
    let (sender, receiver) = mpsc::channel();
    capture_pipe(stdout, true, REPORT_LIMIT, sender.clone())?;
    capture_pipe(stderr, false, STDERR_LIMIT, sender)?;

    // Drain both pipes concurrently. A process blocked writing output must still
    // be subject to the deadline and the output caps.
    let mut report = None;
    let mut clean_stderr = false;
    loop {
        let remaining = timeout.saturating_sub(started.elapsed());
        if remaining.is_zero() {
            return Err(RunError::Failed);
        }
        let interval = remaining.min(Duration::from_millis(25));
        if report.is_some() && clean_stderr {
            if let Some(status) = child.0.try_wait()? {
                return Ok((
                    status.code().ok_or(RunError::Failed)?,
                    report.ok_or(RunError::Failed)?,
                ));
            }
            thread::sleep(interval);
            continue;
        }
        match receiver.recv_timeout(interval) {
            Ok(Ok((true, bytes))) => report = Some(bytes),
            Ok(Ok((false, bytes))) if bytes.iter().all(u8::is_ascii_whitespace) => {
                clean_stderr = true
            }
            Ok(Ok((false, bytes))) if macos_java_stub && missing_java_runtime(&bytes) => {
                return Err(RunError::Unavailable)
            }
            Err(RecvTimeoutError::Timeout) => continue,
            _ => return Err(RunError::Failed),
        }
    }
}

fn missing_java_runtime(stderr: &[u8]) -> bool {
    let output = String::from_utf8_lossy(stderr);
    output.contains("Unable to locate a Java Runtime") || output.contains("No Java runtime present")
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    report: Report,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Report {
    #[serde(rename = "buildInformation")]
    _build_information: IgnoredAny,
    jobs: Vec<Job>,
    batch_summary: BatchSummary,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Job {
    item_details: Item,
    validation_result: Vec<Verdict>,
    #[serde(rename = "processingTime")]
    _processing_time: IgnoredAny,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Item {
    name: String,
    size: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Verdict {
    profile_name: String,
    job_end_status: String,
    statement: String,
    compliant: bool,
    details: Details,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Details {
    passed_rules: u64,
    passed_checks: u64,
    failed_rules: u64,
    failed_checks: u64,
    rule_summaries: Vec<Rule>,
    #[serde(rename = "tags")]
    _tags: Option<IgnoredAny>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Rule {
    specification: String,
    clause: String,
    test_number: u32,
    status: String,
    rule_status: String,
    failed_checks: u64,
    #[serde(rename = "passedChecks")]
    _passed_checks: Option<IgnoredAny>,
    #[serde(rename = "tags")]
    _tags: Option<IgnoredAny>,
    #[serde(rename = "description")]
    _description: Option<IgnoredAny>,
    #[serde(rename = "object")]
    _object: Option<IgnoredAny>,
    #[serde(rename = "test")]
    _test: Option<IgnoredAny>,
    #[serde(rename = "checks")]
    _checks: Option<IgnoredAny>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct BatchSummary {
    total_jobs: u64,
    out_of_memory: u64,
    vera_exceptions: u64,
    failed_encrypted_jobs: u64,
    failed_parsing_jobs: u64,
    multi_job: bool,
    validation_summary: ValidationSummary,
    features_summary: JobCounts,
    repair_summary: JobCounts,
    #[serde(rename = "duration")]
    _duration: IgnoredAny,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct ValidationSummary {
    compliant_pdfa_count: u64,
    non_compliant_pdfa_count: u64,
    total_job_count: u64,
    successful_job_count: u64,
    failed_job_count: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct JobCounts {
    #[serde(rename = "totalJobCount")]
    total: u64,
    #[serde(rename = "successfulJobCount")]
    successful: u64,
    #[serde(rename = "failedJobCount")]
    failed: u64,
}

impl JobCounts {
    fn empty(&self) -> bool {
        self.total == 0 && self.successful == 0 && self.failed == 0
    }
}

fn parse_report(
    exit: i32,
    bytes: &[u8],
    expected_paths: [&Path; 2],
    size: u64,
) -> Option<Validation> {
    if !matches!(exit, 0 | 1) || bytes.len() > REPORT_LIMIT {
        return None;
    }
    let report = serde_json::from_slice::<Envelope>(bytes).ok()?.report;
    let [job] = report.jobs.as_slice() else {
        return None;
    };
    let [verdict] = job.validation_result.as_slice() else {
        return None;
    };
    let reported_path = java_path_argument(Path::new(&job.item_details.name));
    if !expected_paths
        .iter()
        .any(|path| reported_path == java_path_argument(path))
        || job.item_details.size != size
        || verdict.profile_name != PROFILE
        || verdict.job_end_status != "normal"
        || !report.batch_summary.accepts(verdict.compliant)
    {
        return None;
    }

    let details = &verdict.details;
    match (exit, verdict.compliant, verdict.statement.as_str()) {
        (0, true, PASS_STATEMENT)
            if details.passed_rules > 0
                && details.passed_checks > 0
                && details.failed_rules == 0
                && details.failed_checks == 0
                && details.rule_summaries.is_empty() =>
        {
            Some(Validation::Compliant)
        }
        (1, false, FAIL_STATEMENT) => non_compliant(details),
        _ => None,
    }
}

impl BatchSummary {
    fn accepts(&self, compliant: bool) -> bool {
        let result = &self.validation_summary;
        self.total_jobs == 1
            && self.out_of_memory == 0
            && self.vera_exceptions == 0
            && self.failed_encrypted_jobs == 0
            && self.failed_parsing_jobs == 0
            && !self.multi_job
            && self.features_summary.empty()
            && self.repair_summary.empty()
            && result.compliant_pdfa_count == u64::from(compliant)
            && result.non_compliant_pdfa_count == u64::from(!compliant)
            && result.total_job_count == 1
            && result.successful_job_count == 1
            && result.failed_job_count == 0
    }
}

fn non_compliant(details: &Details) -> Option<Validation> {
    if details.failed_rules == 0 || details.failed_rules != details.rule_summaries.len() as u64 {
        return None;
    }
    let mut findings = BTreeSet::new();
    let mut failed_checks = 0u64;
    for rule in &details.rule_summaries {
        if rule.specification != "ISO 19005-2:2011"
            || rule.status != "failed"
            || rule.rule_status != "FAILED"
            || rule.failed_checks == 0
            || !findings.insert(rule.identifier()?)
        {
            return None;
        }
        failed_checks = failed_checks.checked_add(rule.failed_checks)?;
    }
    (failed_checks == details.failed_checks)
        .then(|| Validation::NonCompliant(findings.into_iter().take(MAX_FINDINGS).collect()))
}

impl Rule {
    fn identifier(&self) -> Option<String> {
        if self.clause.len() > 30
            || !self.clause.contains('.')
            || !self.clause.split('.').all(|segment| {
                !segment.is_empty() && segment.bytes().all(|byte| byte.is_ascii_digit())
            })
            || self.test_number == 0
        {
            return None;
        }
        let id = format!("{}-{}", self.clause, self.test_number);
        (id.len() <= 32).then_some(id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    const SIZE: u64 = 1234;

    fn document() -> PathBuf {
        std::env::temp_dir().join("snapshot.pdf")
    }

    fn fixture(compliant: bool, failed_count: u32) -> Value {
        let summaries: Vec<_> = (1..=failed_count)
            .map(|number| {
                json!({
                    "clause": format!("6.1.{number}"), "testNumber": 1,
                    "specification": "ISO 19005-2:2011", "status": "failed", "ruleStatus": "FAILED",
                    "failedChecks": 1, "description": "ignored user content"
                })
            })
            .collect();
        let no_jobs = json!({"totalJobCount": 0, "successfulJobCount": 0, "failedJobCount": 0});
        json!({"report": {
            "buildInformation": {},
            "jobs": [{
                "itemDetails": {"name": document().to_str().unwrap(), "size": SIZE},
                "processingTime": {},
                "validationResult": [{
                    "profileName": PROFILE, "jobEndStatus": "normal", "compliant": compliant,
                    "statement": if compliant { PASS_STATEMENT } else { FAIL_STATEMENT },
                    "details": {
                        "passedRules": 31, "failedRules": failed_count, "passedChecks": 37,
                        "failedChecks": failed_count, "ruleSummaries": summaries
                    }
                }]
            }],
            "batchSummary": {
                "duration": {}, "totalJobs": 1, "outOfMemory": 0, "veraExceptions": 0,
                "failedEncryptedJobs": 0, "failedParsingJobs": 0, "multiJob": false,
                "featuresSummary": no_jobs, "repairSummary": no_jobs,
                "validationSummary": {
                    "compliantPdfaCount": u64::from(compliant), "nonCompliantPdfaCount": u64::from(!compliant),
                    "totalJobCount": 1, "successfulJobCount": 1, "failedJobCount": 0
                }
            }
        }})
    }

    fn parse(exit: i32, fixture: &Value) -> Option<Validation> {
        parse_report(
            exit,
            &serde_json::to_vec(fixture).unwrap(),
            [&document(), &document()],
            SIZE,
        )
    }

    #[test]
    fn accepts_only_matching_exit_codes_and_verdicts() {
        assert!(matches!(
            parse(0, &fixture(true, 0)),
            Some(Validation::Compliant)
        ));
        assert!(
            matches!(parse(1, &fixture(false, 1)), Some(Validation::NonCompliant(findings)) if findings == ["6.1.1-1"])
        );
        assert!(parse(1, &fixture(true, 0)).is_none());
        assert!(parse(0, &fixture(false, 1)).is_none());
        assert!(parse(7, &fixture(true, 0)).is_none());
    }

    #[test]
    fn accepts_the_exact_relative_job_path_reported_by_java() {
        let document = document();
        let invoked = document.parent().unwrap().join("job/../snapshot.pdf");
        let mut report = fixture(true, 0);
        report["report"]["jobs"][0]["itemDetails"]["name"] = json!(invoked.to_str().unwrap());
        assert!(matches!(
            parse_report(
                0,
                &serde_json::to_vec(&report).unwrap(),
                [&invoked, &document],
                SIZE
            ),
            Some(Validation::Compliant)
        ));
    }

    #[cfg(windows)]
    #[test]
    fn accepts_normal_windows_paths_for_a_verbatim_snapshot() {
        let root = std::env::temp_dir().canonicalize().unwrap();
        let document = root.join("snapshot.pdf");
        let ordinary = java_path_argument(&root);
        assert!(matches!(ordinary, Cow::Owned(_)));
        let invoked = ordinary.join("job").join("..").join("snapshot.pdf");
        for reported in [ordinary.join("snapshot.pdf"), invoked.clone()] {
            let mut report = fixture(true, 0);
            report["report"]["jobs"][0]["itemDetails"]["name"] = json!(reported);
            assert!(matches!(
                parse_report(
                    0,
                    &serde_json::to_vec(&report).unwrap(),
                    [&invoked, &document],
                    SIZE
                ),
                Some(Validation::Compliant)
            ));
        }
    }

    #[test]
    fn rejects_contradictory_job_summary_and_diagnostics() {
        let changes = [
            ("/report/jobs/0/itemDetails/size", json!(0)),
            ("/report/jobs/0/itemDetails/name", json!("other.pdf")),
            (
                "/report/jobs/0/validationResult/0/profileName",
                json!("PDF/A-1b validation profile"),
            ),
            (
                "/report/jobs/0/validationResult/0/jobEndStatus",
                json!("error"),
            ),
            (
                "/report/jobs/0/validationResult/0/statement",
                json!(FAIL_STATEMENT),
            ),
            (
                "/report/jobs/0/validationResult/0/details/failedRules",
                json!(1),
            ),
            (
                "/report/jobs/0/validationResult/0/details/passedChecks",
                json!(0),
            ),
            ("/report/batchSummary/totalJobs", json!(2)),
            ("/report/batchSummary/outOfMemory", json!(1)),
            ("/report/batchSummary/veraExceptions", json!(1)),
            ("/report/batchSummary/failedParsingJobs", json!(1)),
            ("/report/batchSummary/failedEncryptedJobs", json!(1)),
            (
                "/report/batchSummary/validationSummary/compliantPdfaCount",
                json!(0),
            ),
            (
                "/report/batchSummary/validationSummary/failedJobCount",
                json!(1),
            ),
            (
                "/report/batchSummary/repairSummary/successfulJobCount",
                json!(1),
            ),
        ];
        for (path, value) in changes {
            let mut report = fixture(true, 0);
            *report.pointer_mut(path).unwrap() = value;
            assert!(parse(0, &report).is_none(), "{path}");
        }
        let mut report = fixture(true, 0);
        report["report"]["jobs"][0]["taskException"] = json!({});
        assert!(parse(0, &report).is_none());
        let mut report = fixture(true, 0);
        let job = report["report"]["jobs"][0].clone();
        report["report"]["jobs"].as_array_mut().unwrap().push(job);
        assert!(parse(0, &report).is_none());
        assert!(parse_report(0, b"{} trailing", [&document(), &document()], SIZE).is_none());
        assert!(parse_report(
            0,
            &vec![b' '; REPORT_LIMIT + 1],
            [&document(), &document()],
            SIZE
        )
        .is_none());
    }

    #[test]
    fn returns_only_bounded_numeric_findings_and_checks_all_rules() {
        let mut report = fixture(false, 20);
        assert!(
            matches!(parse(1, &report), Some(Validation::NonCompliant(findings)) if findings.len() == MAX_FINDINGS)
        );
        let rule =
            &mut report["report"]["jobs"][0]["validationResult"][0]["details"]["ruleSummaries"][19];
        rule["clause"] = json!("6.1.bad-value");
        assert!(parse(1, &report).is_none());
        let mut report = fixture(false, 1);
        report["report"]["jobs"][0]["validationResult"][0]["details"]["failedChecks"] = json!(2);
        assert!(parse(1, &report).is_none());
    }

    #[cfg(unix)]
    #[test]
    fn kills_subprocess_on_timeout_or_oversize_output() {
        let mut sleeper = Command::new("/bin/sleep");
        sleeper.arg("60");
        assert!(matches!(
            run_with_limits(&mut sleeper, Duration::from_millis(100)),
            Err(RunError::Failed)
        ));
        assert!(matches!(
            run_with_limits(&mut Command::new("/usr/bin/yes"), Duration::from_secs(5)),
            Err(RunError::Failed)
        ));
    }
}
