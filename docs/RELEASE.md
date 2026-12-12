# Installer drafts

The Release workflow accepts an existing version tag after the exact tagged commit passes the main branch CI workflow. The tag and the versions in `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, and `src-tauri/tauri.conf.json` must agree. Use `python3 scripts/release/verify.py version v1.0.0` to check the current version locally without credentials. WiX limits major and minor to 255 and patch to 65535. If the version has a prerelease or build suffix, WiX accepts one numeric suffix up to 65535 and stores it as the fourth MSI version component.

The workflow builds and verifies the installers on the platform runners. The final job checks the complete artifact list and rehashes the downloads against the per-platform verification records before creating a draft with `checksums.txt`. It refuses an existing release or draft for the tag. Publication is a separate owner action.

## Source and installer checks

Before opening the source, review the license and attribution, code ownership, reporting inboxes, repository history and CI logs. Verify that the repository rules and contribution instructions match the intended review process. Keep signing credentials restricted to the release workflow.

1. Review author and committer addresses on all branches, pull request descriptions, comments, attachments and retained workflow logs. [GitHub describes what changes with visibility](https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/managing-repository-settings/setting-repository-visibility). Record gaps where older logs have expired. Agree on any changes to history with the owner.
2. Verify delivery through the two channels in [SECURITY.md](../SECURITY.md) and [CODE_OF_CONDUCT.md](../CODE_OF_CONDUCT.md). Keep receipt evidence private.
3. Check that [CODEOWNERS](../.github/CODEOWNERS) resolves and the named account can review changes. Keep workflow permissions read-only by default.
4. Prepare a [main branch protection rule](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-protected-branches/about-protected-branches) requiring pull requests and the four checks from [CI](../.github/workflows/ci.yml). Select `CI (ubuntu-24.04)`, `CI (windows-latest)`, `CI (macos-latest)` and `Playwright e2e` from GitHub Actions. Keep force pushes and deletion disabled. Verify the rule with a test PR before accepting outside changes.

For each installer, use a synthetic PDF with over 100 numbered pages. Reorder, extract, duplicate, crop and save a copy. Check every page number and crop in another reader. Print the full document and a range that skips pages. Check the first and last sheets and any repeated pages. Test a rotated form with non-ASCII values in the target reader and print it using the system dialog. Record the platform, reader and result.

## Debug package checks

The desktop CI jobs build a local debug package and run `python -B scripts/release/smoke_bundle.py` with Python 3.12. The script inspects an extracted Windows MSI, an extracted Debian package or a macOS application. It checks the executable architecture, PDFium bytes and notices. No signing keys are used and these packages are never attached to a release. The release size limit applies to finished installers.

## Installed desktop checks

Use the signed candidate and record its SHA-256, OS version, architecture and reader for each run. Keep print-to-file and physical output results separate.

- **Windows 10 and 11 x64.** Test a clean system with and without WebView2. [Tauri's default installer](https://v2.tauri.app/distribute/windows-installer/#downloaded-bootstrapper) can need the network when this runtime is missing. For an offline setup, obtain the [Microsoft Evergreen Standalone Installer](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/distribution#offline-deployment) for x64 separately, install it first, then run the MSI offline. Open a PDF from Explorer, try a second file with the app running, save a filled copy and reopen both.
- **macOS 11 and newer, Intel and Apple Silicon.** Check the system WebView and Finder Open With. Edit two forms and test Close Tab, window close, Command-Q and Dock Quit. Cancel must leave drafts intact. Retry with Save Filled Copy, reopen the output, then verify Discard and clean quit.
- **Constrained hardware.** On a dual-core machine with 4 GB of RAM, repeat long jumps through a 1,000-page text document and a large scanned document. Record peak memory, swap, crashes, missing pages and whether the same page still renders after repeated jumps. Label virtual resource limits separately.

## Signing setup

Configure these Actions secrets and variables in the repository before a signing run. Obtain the expected fingerprints from known certificates or the release key independently of the uploaded credentials. Use the full fingerprints with no spaces or separators.

| Platform | Actions secrets | Actions variables |
| --- | --- | --- |
| Linux x64 | `LINUX_GPG_PRIVATE_KEY` (ASCII-armored secret-key export), `LINUX_GPG_PASSPHRASE` | `LINUX_GPG_FINGERPRINT` (complete primary signing key fingerprint from `gpg --fingerprint <key>`) |
| Windows x64 | `WINDOWS_CERTIFICATE` (base64-encoded password-protected PFX with one private signing key), `WINDOWS_CERTIFICATE_PASSWORD` | `WINDOWS_CERTIFICATE_SHA256` (64 hex digits from the signing leaf certificate) |
| macOS Intel and Apple Silicon | `APPLE_CERTIFICATE` (base64-encoded password-protected Developer ID Application P12 with the private key and required intermediate), `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY` (Developer ID Application common name), `APPLE_ID`, `APPLE_PASSWORD` (Apple app-specific password), `APPLE_TEAM_ID` | `APPLE_CERTIFICATE_SHA256` (64 hex digits from the Developer ID Application leaf certificate) |

For a PEM copy of a known signing certificate, run `openssl x509 -in certificate.pem -noout -fingerprint -sha256`. For a DER copy add `-inform DER`. Remove the colons from the output when setting the variable. Rotate credentials and fingerprints together.

## What the installer checks cover

- Linux checks the Debian version and architecture, and extracts both the Debian package and AppImage. The AppImage includes a verified GPG signature over the AppImage digest with the signature and public key sections zeroed. Both Linux downloads have detached `.asc` signatures over the finished file bytes, verified against the pinned primary key. Use `gpg --verify installer.asc installer` with the independently trusted public key.
- Windows checks the MSI version, verifies the trusted timestamped Authenticode signature on the MSI, extracts it through Windows Installer, and verifies the timestamped Authenticode signature on the application executable. Both signatures must use the pinned leaf certificate.
- macOS verifies the Developer ID chain, Team ID and pinned leaf certificate for the DMG, contained application and PDFium library. The application and DMG each need a valid stapled Apple notarization ticket. The macOS packaging hook signs a verified copy of PDFium immediately before Tauri bundles it.
- Every installer must be at most 60 MiB, carry exactly the intended PDFium library and upstream notice files at their installed resource paths, and match the target architecture. The verifier compares resource bytes against the archive-verified source, or against the freshly signed staged library on macOS. `checksums.txt` lists each final installer and Linux signature sidecar.

The synthetic verifier tests run without release credentials using `python3 -B -m unittest discover -s scripts/release`. GnuPG exercises status-based signer pinning and rejects changed bytes or a different key. Linux binutils are required for the embedded AppImage test. These tests do not establish that the real certificates, timestamp service, and Apple notarization credentials are available. Confirm each signed platform job succeeds before relying on its installer.

The bundling workflow can contact the package registries, timestamp service and Apple notarization service. The actual desktop app does not need those build-time services. If asset transfer is interrupted after draft creation, compare the draft against the completed workflow's verified asset list before deciding whether to recreate it.

## Installed Linux compatibility

The release workflow builds Linux x64 packages on Ubuntu 24.04. Before advertising support for Ubuntu 22.04 or Debian 12, test both the signed Debian package and the AppImage in clean x64 environments for each distribution. Record the installer checksum, OS version and results.

1. Install the package and its runtime dependencies. Disconnect the network, launch from the desktop and open a PDF with selectable text.
2. Confirm that a page renders and a text export contains the expected words. Repeat from the AppImage in a separate clean environment.
3. If startup fails, capture the loader message and check required GLIBC versions and shared libraries for the app and bundled PDFium before approving that target.
