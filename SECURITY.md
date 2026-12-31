# Security Policy

## Supported Versions

Maintainers accept security reports for 900PDF 1.0.0 and the current source, including reports of document disclosure or data loss. The 1.0.0 downloads lack a trusted publisher signature. Check the [installation guide](docs/INSTALL.md) for verification steps and platform limitations.

## Reporting a Vulnerability

Contact **security@900labs.com** using the subject `[900PDF Security] Brief description`. Keep reports private. Start with the affected revision, operating system and a description of what happened. Use a synthetic PDF when possible. Ask the maintainers for a secure transfer method before sharing a confidential document.

### What to Include

Please provide as much of the following as you can:

- A description of the vulnerability and the potential impact
- The component or file(s) affected (e.g., "PDF password handling in `src-tauri/src/pdf_engine/renderer.rs`")
- Steps to reproduce the issue
- A proof-of-concept or sample file (if applicable and not itself malicious)
- Your name or alias, if you would like to be credited in the security advisory (optional)

You do not need to have a complete exploit or a proposed fix. A clear description of the problem is enough to start.

### What to Expect

| Timeframe | What happens |
|---|---|
| **Within 3 business days** | We acknowledge receipt of your report and confirm we have received it |
| **Within 10 business days** | We assess the severity, reproduce the issue, and provide an initial response with our planned timeline |
| **Within 45 days** | For most vulnerabilities, we aim to release a patch and publish a security advisory |
| **Coordinated disclosure** | We will work with you on a disclosure timeline. We ask that you do not publish details until the fix is released, and we commit to keeping you informed throughout the process |

We follow a **coordinated disclosure** model. We believe in transparency and will publish a public security advisory for all confirmed vulnerabilities after a fix is available.

### Credit

We will credit researchers who report valid security vulnerabilities in the security advisory, unless you prefer to remain anonymous. We are grateful for the work of security researchers.

---

## Security Design

Understanding 900PDF's security model helps clarify what kinds of issues are in scope.

### Offline operation

Document viewing and editing run locally. The application includes no telemetry, cloud sync, or crash-upload service. Building from source can download dependencies and PDFium. Developers can see local diagnostic logs, which may contain file paths.

### Local data and temporary files

Annotations, bookmarks, settings and recent-file records use SQLite. The default database paths are:

- Windows: `%APPDATA%\org.ninehundredlabs.ninehundredpdf\900pdf.db`
- macOS: `~/Library/Application Support/org.ninehundredlabs.ninehundredpdf/900pdf.db`
- Linux: `$XDG_DATA_HOME/org.ninehundredlabs.ninehundredpdf/900pdf.db`, with `~/.local/share` as the default data directory

SQLite can create journal files alongside the database. Saves and exports can create temporary files beside the chosen output. Optional local OCR stores page images and recognized text in a temporary folder under `ocr` in the application data directory. It uses the bundled or locally installed Tesseract executable. Interrupted operations can leave temporary files on disk. Treat those files, backups, logs and the original PDF as potentially sensitive.

Text, table CSV and Word exports omit invisible layers by default. Choosing to include an existing OCR layer can also include other invisible text. Text covered by artwork or hidden by a clipping path may be extracted either way. Apply redactions before exporting and inspect the result. Review saved command-line plans for explicit `includeHiddenText` choices before reuse.

### Password-protected PDFs

The password dialogs pass entered text through the WebView and Tauri IPC to native code for opening or saving the PDF. 900PDF does not intentionally write these passwords to SQLite or diagnostic logs. The frontend and native libraries can hold transient copies in process memory, and erasure of those copies is not guaranteed.

Password and permission changes in the Protect menu write separate files. The original, local notes and bookmarks remain as they were. Save the intended edits, apply pending redactions and reopen the resulting PDF before protecting it. Removing protection creates a readable copy and can create an unencrypted temporary file in its destination folder. Choose a private destination.

Opening a protected copy requires a password. The owner password allows changes to protection. Printing, copying and modification flags rely on reader cooperation. They cannot prevent a reader from reproducing visible information.

The [optional PDF/A check](docs/PDFA.md) passes a temporary snapshot to a local Java process. Keep Java current and set `JAVA_HOME` only to a trusted installation. The app checks the pinned veraPDF JAR before running it. The interface shows a verdict and rule identifiers. It does not display raw validator output. All three copy modes rasterize the visible pages and discard the original document structure. Two can add a new text layer from verified text or [local OCR](docs/OCR.md) using the installed languages you select. Use language files from a trusted source. Apply redactions first and check the new copy before sharing it.

The optional [digital signature check](docs/SIGNATURES.md) uses a local JDK and pinned Bouncy Castle libraries. It temporarily stores a snapshot of the saved PDF, signature data and any configured certificate fingerprint in a job folder under app data. A crash or interrupted cleanup can leave copies there. Keep this location private. The app returns status information only. It does not display names, fingerprints or raw verifier output. The check covers the indicated revision only. Certificate dates and an optional exact certificate match cannot establish signer identity, signing time or revocation status.

### Native access and parsing

The main local WebView can call the registered Rust commands and the native dialog plugin. The capability definition grants no remote origin native access. Filesystem operations performed inside Rust commands rely on those commands' own path and output checks. See `src-tauri/capabilities/main-local.json` and `src-tauri/src/lib.rs`.

PDFium renders documents. Other operations, including page edits and annotation export, also use lopdf. The source installer pins the PDFium archive and verifies its digest. Report unexpected access to files, incorrect redaction, or a parser failure that exposes sensitive document contents through the private channel above.

---

## Out of Scope

The following are generally **not** in scope for security reports:

- Vulnerabilities in the operating system or WebView runtime (report these to the OS vendor or Microsoft/Apple/Google respectively)
- Denial-of-service by opening a very large or complex PDF (this is a performance issue, not a security issue — please open a regular issue instead)
- Issues that require the attacker to already have physical access to the user's machine and their user account
- Social engineering attacks (outside the scope of software security)

If you are unsure whether something is in scope, err on the side of reporting it. We would rather review something out of scope than miss a real vulnerability.

---

Thank you for helping keep 900PDF secure.
