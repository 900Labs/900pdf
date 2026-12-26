use super::*;
use ninehundredpdf_lib::commands::signature_check::inspect_pdf_signatures;
use serde_json::{json, Value};
use std::process::Command;

#[path = "signature_check/protection.rs"]
mod protection;

const PROBE_MODE: &str = "NINEHUNDREDPDF_SIGNATURE_FIXTURE_MODE";
const PROBE_DIRECTORY: &str = "NINEHUNDREDPDF_SIGNATURE_FIXTURE_DIR";
const VERIFIER_DIRECTORY: &str = "NINEHUNDREDPDF_SIGNATURE_DIR";
const TRUST_PIN: &str = "NINEHUNDREDPDF_TRUSTED_SIGNER_SHA256";
const TEST_NAME: &str =
    "signature_check::native_pdf_signature_inspection_reports_supported_revisions";
const BC_JARS: [&str; 3] = [
    "bcpkix-jdk18on-1.87.jar",
    "bcprov-jdk18on-1.87.jar",
    "bcutil-jdk18on-1.87.jar",
];

#[test]
fn native_pdf_signature_inspection_reports_supported_revisions() {
    if let Some(mode) = std::env::var_os(PROBE_MODE) {
        let directory = PathBuf::from(std::env::var_os(PROBE_DIRECTORY).unwrap());
        let mode = mode.to_str().unwrap();
        check_generated_pdfs(&directory, mode);
        fs::write(directory.join("signature-probe.ok"), mode).unwrap();
        return;
    }

    let dir = unique_temp_dir();
    fs::create_dir_all(&dir).unwrap();
    check_unsigned_and_stale(&dir);
    if std::env::var("NINEHUNDREDPDF_REQUIRE_SIGNATURES").as_deref() == Ok("1") {
        generate_signed_fixtures(&dir, &[]);
        let pin = fs::read_to_string(dir.join("signature-signer.sha256")).unwrap();
        let pin = pin.trim();
        assert!(pin.len() == 64 && pin.bytes().all(|byte| byte.is_ascii_hexdigit()));
        // Disturb only the child's environment. Other native tests and app
        // instances can keep using their installed validators and policies.
        run_probe(&dir, "default", None);
        run_probe(&dir, "matching", Some(pin));
        let other_pin = if pin.starts_with('0') { "F" } else { "0" }.repeat(64);
        run_probe(&dir, "nonmatching", Some(&other_pin));
        run_probe(&dir, "unavailable", None);
    }
    fs::remove_dir_all(dir).unwrap();
}

fn check_unsigned_and_stale(dir: &Path) {
    let app = build_fixture_app(dir);
    let state = app.state::<AppState>();
    let source = dir.join("signature-ordinary.pdf");
    write_text_pdf(&source, &["Unsigned synthetic page"]);
    let original = fs::read(&source).unwrap();
    let id = open(&state, &source, "ordinary");
    let result = inspect_pdf_signatures(state.clone(), id.clone()).unwrap();
    assert_eq!(json!(result), no_findings("unsigned"));
    assert_eq!(fs::read(&source).unwrap(), original);

    let replacement = dir.join("signature-replacement.pdf");
    write_text_pdf(&replacement, &["Replacement synthetic page"]);
    let replaced = fs::read(&replacement).unwrap();
    fs::rename(replacement, &source).unwrap();
    require_stale(&state, &id, "signature-ordinary");
    assert_eq!(fs::read(&source).unwrap(), replaced);
    file::close_document(state.clone(), id.clone()).unwrap();
    require_stale(&state, &id, "signature-ordinary");
}

fn require_stale(state: &tauri::State<'_, AppState>, id: &str, filename: &str) {
    let error = inspect_pdf_signatures(state.clone(), id.into()).unwrap_err();
    assert!(matches!(error, AppError::InvalidInput(_)));
    let message = error.to_string();
    assert!(message.contains("changed or closed"));
    assert!(!message.contains(filename));
}

fn generate_signed_fixtures(dir: &Path, args: &[&str]) {
    let jars = PathBuf::from(
        std::env::var_os(VERIFIER_DIRECTORY).expect("Required signature tests need staged BC jars"),
    );
    assert!(
        jars.is_absolute(),
        "Signature verifier directory must be absolute"
    );
    let classpath = std::env::join_paths(BC_JARS.map(|jar| jars.join(jar))).unwrap();
    let generator =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/native_pdf_smoke/SignFixture.java");
    let java = std::env::var_os("JAVA_HOME").map_or_else(
        || PathBuf::from("java"),
        |home| {
            PathBuf::from(home)
                .join("bin")
                .join(format!("java{}", std::env::consts::EXE_SUFFIX))
        },
    );
    let output = Command::new(java)
        .arg("--class-path")
        .arg(classpath)
        .arg(generator)
        .arg(dir)
        .args(args)
        .output()
        .expect("Required signature tests need Java 17 or newer");
    assert!(
        output.status.success(),
        "Synthetic signature fixture generation failed"
    );
}

fn run_probe(dir: &Path, mode: &str, pin: Option<&str>) {
    run_probe_test(dir, TEST_NAME, mode, pin, mode != "unavailable");
}

fn run_probe_test(dir: &Path, test: &str, mode: &str, pin: Option<&str>, with_verifier: bool) {
    let mut child = Command::new(std::env::current_exe().unwrap());
    child
        .args(["--exact", test, "--nocapture"])
        .env(PROBE_MODE, mode)
        .env(PROBE_DIRECTORY, dir)
        .env_remove(TRUST_PIN);
    if let Some(pin) = pin {
        child.env(TRUST_PIN, pin);
    }
    if !with_verifier {
        child.env_remove(VERIFIER_DIRECTORY);
    }
    assert!(
        child.status().unwrap().success(),
        "Signature probe failed: {mode}"
    );
    // Rust can exit successfully with zero tests if the exact test name changes.
    let marker = dir.join("signature-probe.ok");
    assert_eq!(fs::read_to_string(&marker).unwrap(), mode);
    fs::remove_file(marker).unwrap();
}

fn check_generated_pdfs(dir: &Path, mode: &str) {
    let app = build_fixture_app(dir);
    let state = app.state::<AppState>();
    fs::create_dir_all(&state.app_data_dir).unwrap();
    let inspect = |name| inspect_fixture(&state, dir, name);
    let cases: &[(&str, Value)] = match mode {
        "default" => &[
            ("unsigned", no_findings("unsigned")),
            (
                "valid",
                finding("valid", "entireFile", "current", "notChecked"),
            ),
            (
                "modified",
                finding("invalid", "entireFile", "current", "notChecked"),
            ),
            (
                "earlier",
                finding("valid", "earlierRevision", "current", "notChecked"),
            ),
            ("malformed", no_findings("unsupported")),
            (
                "expired",
                finding("valid", "entireFile", "expired", "notChecked"),
            ),
        ],
        "matching" => &[
            ("valid", finding("valid", "entireFile", "current", "pinned")),
            (
                "modified",
                finding("invalid", "entireFile", "current", "notChecked"),
            ),
        ],
        "nonmatching" => &[(
            "valid",
            finding("valid", "entireFile", "current", "untrusted"),
        )],
        "unavailable" => &[
            ("valid", no_findings("unavailable")),
            ("unsigned", no_findings("unsigned")),
            ("malformed", no_findings("unsupported")),
        ],
        _ => panic!("Invalid signature fixture mode"),
    };
    for (name, expected) in cases {
        assert_eq!(&inspect(name), expected, "Signature result for {name}");
    }
    if mode == "default" {
        let stale = dir.join("signature-stale.pdf");
        fs::copy(dir.join("signature-valid.pdf"), &stale).unwrap();
        let id = open(&state, &stale, "stale");
        let replacement = fs::read(dir.join("signature-modified.pdf")).unwrap();
        assert_eq!(
            fs::metadata(&stale).unwrap().len(),
            replacement.len() as u64
        );
        fs::write(&stale, &replacement).unwrap();
        require_stale(&state, &id, "signature-stale");
        assert_eq!(fs::read(&stale).unwrap(), replacement);
        file::close_document(state.clone(), id).unwrap();
    }
}

fn inspect_fixture(state: &tauri::State<'_, AppState>, dir: &Path, name: &str) -> Value {
    let path = dir.join(format!("signature-{name}.pdf"));
    let before = fs::read(&path).unwrap();
    let id = open(state, &path, name);
    let result = inspect_pdf_signatures(state.clone(), id.clone())
        .unwrap_or_else(|_| panic!("Could not inspect synthetic {name} fixture"));
    assert_eq!(
        fs::read(&path).unwrap(),
        before,
        "Inspection rewrote {name}"
    );
    file::close_document(state.clone(), id).unwrap();
    json!(result)
}

fn open(state: &tauri::State<'_, AppState>, path: &Path, name: &str) -> String {
    file::open_file(state.clone(), path_string(path), None)
        .unwrap_or_else(|_| panic!("Could not open synthetic {name} fixture"))
        .doc_id
}

fn no_findings(status: &str) -> Value {
    json!({"status": status, "signatures": []})
}

fn finding(integrity: &str, coverage: &str, certificate: &str, trust: &str) -> Value {
    // Exact equality of the serialized contract excludes certificate names,
    // identifiers, filesystem paths, and content from the application result.
    json!({ "status": "checked", "signatures": [{ "integrity": integrity,
        "coverage": coverage, "certificate": certificate, "trust": trust }] })
}
