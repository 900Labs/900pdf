# Release preparation

## Desktop downloads for 1.0.0

The [v1.0.0 release](https://github.com/900Labs/900pdf/releases/tag/v1.0.0)
uses the [Desktop downloads workflow](../.github/workflows/unsigned-installers.yml).
This exception applies only to `v1.0.0`. It builds from a reviewed commit on
protected main without publisher credentials. The [installer guide](INSTALL.md)
explains SHA-256 verification, platform requirements and security warnings.

| Platform | Checks on the release files |
| --- | --- |
| Windows x64 | Inspect the unsigned MSI, extract it, install it, verify the installed executable and resources, run text export and OCR and remove the app. |
| macOS Intel and Apple Silicon | Mount each disk image read-only. Copy the app and eject the image. Check ad hoc signing, PDF association, architecture, renderer, resources, export and OCR. No Developer ID or notarization. |
| Linux x64 | Test the unsigned Debian package and AppImage separately on Ubuntu 24.04 and in clean offline Ubuntu 22.04, Ubuntu 24.04 and Debian 12 containers. Check viewer pixels, OCR and the order of 112 pages using Poppler. |

These are automated checks on hosted systems. The [installed desktop checks](#installed-desktop-checks)
track separate work on physical hardware, older systems, print devices and
desktop integration. A successful build cannot guarantee that local security
policies will permit execution.

### Publishing the five files

1. Merge through a reviewed pull request. Require green CI on the exact
   commit on main. Confirm the application version with
   `python3 scripts/release/verify.py version v1.0.0`.
2. Run **Desktop downloads** on main with the full reviewed commit ID.
   The workflow enforces all four main jobs. Pull requests exercise the
   packaging scripts without uploading. A manual run on main retains
   each verified artifact for one day. Treat these artifacts as public. The workflow cannot publish a release.
3. Check all four targets and the run's source commit. Download the four
   `unsigned-*` artifacts from that run, one directory per target.
   Use the [collector](../scripts/release/unsigned_assets.py) to compare
   filenames, versions, commit IDs, file sizes and hashes. For example,
   with the exact commit ID in `commit` and the run ID in `run`

   ```sh
   gh run download "$run" --pattern 'unsigned-*' --dir downloads
   python3 scripts/release/unsigned_assets.py collect downloads dist-release v1.0.0 "$commit"
   python3 scripts/release/unsigned_assets.py verify dist-release v1.0.0
   ```

4. Review the release notes and privacy checks. Use an annotated tag on
   that commit and attach only the five verified installers and `checksums.txt`
   to a draft. Keep the verification manifests out of release assets. The signed workflow excludes
   `v1.0.0` so tagging this version does not build a second set of files.
5. Download the draft into a new directory. Run the same `verify` command
   there and compare all files with the collected originals. Publish after
   the comparisons pass. Repeat using the public downloads. Keep the tag
   and files fixed once published.

## Source candidate

For future releases, use a reviewed commit on protected main to identify
the candidate. Rebuild the frontend and backend together. Run the
[workflow audit](POST_MVP_SPRINT_LEDGER.md#candidate-workflow-audit)
and [contributor checks](../CONTRIBUTING.md#running-tests).
Record skipped tests, review [platform evidence](../COMPATIBILITY_MATRIX.md#900pdf-release-targets)
and keep sensitive logs and local paths private. Use [installer rehearsals](#installer-rehearsals)
for disposable credentials. Never distribute a test-signed build.

## Installer drafts

For version tags matching `v*` other than `v1.0.0`, the Release workflow verifies a pushed version tag and requires successful main branch CI for the exact tagged commit. The tag and the versions in `package.json`, `package-lock.json`, `src-tauri/Cargo.toml`, `src-tauri/Cargo.lock`, and `src-tauri/tauri.conf.json` must agree. Use `python3 scripts/release/verify.py version v1.0.0` to check the current version locally without credentials. WiX limits major and minor to 255 and patch to 65535. If the version has a prerelease or build suffix, WiX accepts one numeric suffix up to 65535 and stores it as the fourth MSI version component.

Before tagging a publisher-signed release, choose the intended downloads. The repository Actions variable `RELEASE_PROFILE` controls the selection and persists across runs. Its default is `all`. Preview a selection with `python3 scripts/release/verify.py matrix linux-windows`.

| Profile | Required installers |
| --- | --- |
| `all` | Linux x64 Debian package and AppImage, Windows x64 MSI, Intel and Apple Silicon DMGs |
| `linux-windows` | Both Linux packages and the Windows MSI |
| `linux-only` | Both Linux packages |
| `windows-only` | Windows MSI |

Without Developer ID credentials, choose a profile that excludes macOS. These profiles require trusted signing. Missing credentials never trigger the separate 1.0.0 workflow. An unknown profile, missing signing credentials for a selected platform or failed verification stops the draft. Confirm the selection again before each tag.

Preflight records one selection for the builds and the draft. Each runner verifies its installers. The final job requires exactly the selected artifact sets, rehashes the downloads against the per-platform verification records and creates a draft with `checksums.txt`. It refuses an existing release or draft for the tag. Publication is a separate owner action.

## Source and installer checks

Before distributing installers, review the license and attribution, code ownership, reporting inboxes, repository history and CI logs. Verify that the repository rules and contribution instructions match the intended review process. Keep signing credentials restricted to the release workflow.

1. Review author and committer addresses on all branches, pull request descriptions, comments, attachments and retained workflow logs. [GitHub describes what changes with visibility](https://docs.github.com/en/repositories/managing-your-repositorys-settings-and-features/managing-repository-settings/setting-repository-visibility). Record gaps where older logs have expired. Agree on any changes to history with the owner.
2. Verify delivery through the two channels in [SECURITY.md](../SECURITY.md) and [CODE_OF_CONDUCT.md](../CODE_OF_CONDUCT.md). Keep receipt evidence private.
3. Check that [CODEOWNERS](../.github/CODEOWNERS) resolves and the named account can review changes. Keep workflow permissions read-only by default.
4. Maintain a [main branch protection rule](https://docs.github.com/en/repositories/configuring-branches-and-merges-in-your-repository/managing-protected-branches/about-protected-branches) requiring pull requests and the four checks from [CI](../.github/workflows/ci.yml). Select `CI (ubuntu-24.04)`, `CI (windows-latest)`, `CI (macos-latest)` and `Playwright e2e` from GitHub Actions. Keep force pushes and deletion disabled. Verify the rule with a test PR before accepting outside changes.

Run `npm run test:e2e` and `npm run test:e2e:production` after installing Chromium per [CONTRIBUTING.md](../CONTRIBUTING.md#running-tests). The second command builds the frontend and checks startup with a missing generated stylesheet or script. Both runs use a simulated desktop bridge.

For each installer, use a synthetic PDF with over 100 numbered pages. Reorder, extract, duplicate, crop and save a copy. Check every page number and crop in another reader. Print the full document and a range that skips pages. Check the first and last sheets and any repeated pages. Test a rotated form with non-ASCII values in the target reader and print it using the system dialog. Record the platform, reader and result.

## Installer rehearsals

The [Installer checks workflow](../.github/workflows/installer-checks.yml) runs on pull requests that touch application code, packaging or the installer tests and can be started manually in Actions. It builds optimized installers for all four targets independently of `RELEASE_PROFILE`. It has read-only repository access, receives no publisher credentials and uploads no packages. The version comes from the source checkout. No tag is needed.

- The [Linux rehearsal](#linux-package-rehearsal) tests both formats on the Ubuntu runner and in six offline containers. It uses a disposable GPG key for this run only.
- On Windows x64, the runner imports a temporary PFX and signs the MSI, application, OCR helper and PDFium. It checks the untrusted signer, requires the production verifier to reject the MSI, installs it quietly, compares the installed files, exports text through the installed executable and uninstalls it. The rehearsal skips the timestamp service and leaves the trusted roots unchanged.
- Both Mac runners verify and mount their DMGs read-only, check the app identity and PDF association, copy the app and detach the image. They validate the relocated executable and renderer, export text and run OCR. The rehearsal uses ad hoc signatures without Hardened Runtime because the app and PDFium have no shared Developer ID team. Developer ID builds keep Hardened Runtime. Developer ID signing, notarization and Gatekeeper acceptance remain separate checks.

The Mac and Windows command-line tests check the exact exported text and unchanged source bytes. Finder, Explorer and graphical startup need separate desktop checks.

Use these jobs only on disposable hosted runners. Record any failures before tagging. For publisher-signed releases, repeat installed tests with the final signed packages. The [1.0.0 downloads](#desktop-downloads-for-100) use separate verification.

### Linux package rehearsal

Start **Installer checks** on the reviewed commit. When checking a merge,
select `main` and match the run to the merge commit. The installer job uses
the version from the checkout. Leave the Release workflow and tag list alone.

1. On Ubuntu 24.04 x64, sign both packages with a temporary key. Run the
   [release collector](../scripts/release/verify.py) with the `linux-only`
   profile. Require a Debian package, an AppImage, their detached signatures
   and `checksums.txt`. A separate public keyring verifies both signatures
   and the embedded AppImage signature. Changed bytes must fail.
2. Install and remove the Debian package on the runner. Launch the extracted
   AppImage separately. If FUSE is available, also launch the AppImage directly
   and require a live mount containing the loaded renderer. Record a skipped
   mount separately when the runner lacks FUSE access.
3. Test each format in a fresh container on Ubuntu 22.04, Ubuntu 24.04 and
   Debian 12 x64. Install runtime dependencies first, disconnect the network
   and mount the collected files read-only. Check all four file hashes against
   the checksum list and verify the list against a digest derived separately
   from the original build manifest before installing or extracting anything.
4. Launch as an ordinary user. Verify a two-color marker at document scale
   on a virtual display, selectable text and bundled OCR. A sidebar thumbnail
   alone cannot pass. Check the reported application version in each container.
5. Split a 112-page PDF in half and merge the parts in reverse order. Reopen
   the copy with the packaged application and check every page with Poppler.
   Repeat the split with an existing destination and require refusal without
   changing the files. Purge the installed Debian package, check for leftovers
   and verify the original delivery again.

Record the commit, run, platform results and package hashes. These hashes
identify disposable test builds only. Repeat the [installed system checks](#installed-linux-compatibility)
on the final files before offering publisher-signed downloads.

## Debug package checks

Production installer builds include the [offline OCR helper](OCR.md), English, the searchable PDF font and notices. Build and bundle on the same host target. The launcher verifies staged files again before bundling. Rehearsals check a synthetic image-only PDF with isolated engine and data paths. On Linux the helper is built in an Ubuntu 22.04 container.

The desktop CI jobs build a local debug package and run `python -B scripts/release/smoke_bundle.py` with Python 3.12. The script inspects an extracted Windows MSI, an extracted Debian package or a macOS application. It checks the executable architecture, PDFium bytes and notices. On macOS, staging checks both pinned libraries against the configured minimum. Package verification checks the application metadata and the deployment targets of the executable and bundled library. No signing keys are used and these packages are never attached to a release. The release size limit applies to finished installers.

Use the npm Tauri commands on macOS. Their launcher sets `CARGO_PROFILE_RELEASE_STRIP=none` for the build because stripping can produce a misaligned Mach-O string table in a build helper or the executable. If invoking Cargo directly for a Mac release build, set that variable first. Both package checks run `xcrun dyld_info -validate_only` on the executable and PDFium. The 60 MiB installer limit still applies.

## Installed desktop checks

Use the exact candidate and record its SHA-256, OS version, architecture and reader for each run. Keep print-to-file and physical output results separate.

- **Windows 10 and 11 x64.** Test a clean system with and without WebView2. [Tauri's default installer](https://v2.tauri.app/distribute/windows-installer/#downloaded-bootstrapper) can need the network when this runtime is missing. For an offline setup, obtain the [Microsoft Evergreen Standalone Installer](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/distribution#offline-deployment) for x64 separately, install it first, then run the MSI offline. Open a PDF from Explorer, try a second file with the app running, save a filled copy and reopen both.
- **macOS 12 and newer, Intel and Apple Silicon.** Both pinned PDFium builds require macOS 12. On the oldest target, record the system WebView version, open a PDF from Finder, switch languages and undo and redo a freehand stroke. Edit two forms and test Close Tab, window close, Command-Q and Dock Quit. Cancel must leave drafts intact. Retry with Save Filled Copy, reopen the output, then verify Discard and clean quit.
- **Linux x64.** Check both formats on Ubuntu 24.04, then follow the [older distribution checks](#installed-linux-compatibility).
- **Constrained hardware.** On a dual-core machine with 4 GB of RAM, repeat long jumps through a 1,000-page text document and a large scanned document. Record peak memory, swap, crashes, missing pages and whether the same page still renders after repeated jumps. Label virtual resource limits separately.

For each candidate, record the tag, commit, installer filename, SHA-256, OS and CPU, runtime version, offline launch result, file associations, edit and export results, and any failures. Use synthetic documents. Keep machine and account details out of shared reports.

## Constrained viewer test

The Linux installer job runs the optimized viewer in two fresh, offline Debian 12 containers with two CPUs, a 4 GiB memory limit and no swap. To repeat it, use a Linux release executable built for the Docker host architecture and its matching PDFium library. Docker needs cgroup v2 with memory and CPU controls. Use a new results directory.

```bash
docker build -t 900pdf-lowram - < scripts/qa/lowram.Dockerfile
bash scripts/qa/rehearse-lowram.sh "$LINUX_EXECUTABLE" "$PDFIUM_LIBRARY" "$NEW_RESULTS_DIR" 900pdf-lowram
```

Set `LOWRAM_CPUSET` if the first two available CPUs differ from `0,1`. The test generates a 1,000-page text document and a 120-page image document outside the measured containers. It checks the first, last and middle pages and returns to earlier pages. Each visible page must match its marker twice. Scanned pages also carry a page-specific pattern inside the JPEG.

Inspect `text/report.json` and `scan/report.json` under the results directory. First-visible timings include screen sampling. The memory peak includes the viewer, virtual display and test tools. These measurements do not establish performance on physical hardware.

## Signing setup

Configure the Actions secrets and variables for each selected platform before a signing run. Obtain the expected fingerprints from known certificates or the release key independently of the uploaded credentials. Use the full fingerprints with no spaces or separators.

| Platform | Actions secrets | Actions variables |
| --- | --- | --- |
| Linux x64 | `LINUX_GPG_PRIVATE_KEY` (ASCII-armored secret-key export), `LINUX_GPG_PASSPHRASE` | `LINUX_GPG_FINGERPRINT` (complete primary signing key fingerprint from `gpg --fingerprint <key>`) |
| Windows x64 with PFX | `WINDOWS_CERTIFICATE` (base64-encoded password-protected PFX with one private signing key), `WINDOWS_CERTIFICATE_PASSWORD` | `WINDOWS_CERTIFICATE_SHA256` (64 hex digits from the signing leaf certificate) |
| Windows x64 with Azure Key Vault | `AZURE_TENANT_ID`, `AZURE_CLIENT_ID`, `AZURE_CLIENT_SECRET` | `WINDOWS_SIGNING_MODE=azure-key-vault`, `WINDOWS_AZURE_VAULT_NAME`, `WINDOWS_AZURE_CERTIFICATE_NAME`, `WINDOWS_CERTIFICATE_SHA256` |
| macOS Intel and Apple Silicon | `APPLE_CERTIFICATE` (base64-encoded password-protected Developer ID Application P12 with the private key and required intermediate), `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY` (Developer ID Application common name), `APPLE_ID`, `APPLE_PASSWORD` (Apple app-specific password), `APPLE_TEAM_ID` | `APPLE_CERTIFICATE_SHA256` (64 hex digits from the Developer ID Application leaf certificate) |

Choose one Windows signing method. Leave `WINDOWS_SIGNING_MODE` unset or use `pfx` to import a PFX on the signing runner. For a non-exportable RSA key in Azure Key Vault, choose `azure-key-vault` and set the vault and certificate names without a URL. Grant the signing identity permission to read the public certificate and public key and to sign with that key. Keep the private key in the vault. Set the same 64-digit SHA-256 leaf certificate pin for either method.

The vault path uses [Tauri's custom signing command](https://v2.tauri.app/distribute/sign/windows/#custom-sign-command). The workflow checks the [AzureSignTool v7.0.1](https://github.com/vcsjones/AzureSignTool/tree/v7.0.1) download against its pinned SHA-256 before passing credentials to the signing step. It restricts [Azure credential selection](https://learn.microsoft.com/en-us/dotnet/azure/sdk/authentication/credential-chains) to the supplied environment credentials. Keep credentials out of command arguments, configuration files and logs. A Windows runner can exercise both configurations without credentials using `pwsh -NoProfile -File scripts/release/test-windows.ps1`.

For a PEM copy of a known signing certificate, run `openssl x509 -in certificate.pem -noout -fingerprint -sha256`. For a DER copy add `-inform DER`. Remove the colons from the output when setting the variable. Rotate credentials and fingerprints together.

## What the installer checks cover

The following checks apply to the publisher-signed Release workflow. For 1.0.0, use the [desktop downloads checks](#desktop-downloads-for-100).

- Linux checks the Debian version and architecture, and extracts both the Debian package and AppImage. The AppImage includes a verified GPG signature over the AppImage digest with the signature and public key sections zeroed. Both Linux downloads have detached `.asc` signatures over the finished file bytes, verified against the pinned primary key. Use `gpg --verify installer.asc installer` with the independently trusted public key.
- Windows checks the MSI version, verifies the trusted timestamped Authenticode signature on the MSI, extracts it through Windows Installer, and verifies timestamped Authenticode signatures on the application executable, `900pdf-ocr.exe` and bundled PDFium DLL. All four signatures must use the pinned leaf certificate. Tauri signs the staged OCR executable before copying its bytes into the MSI.
- macOS verifies the Developer ID chain, Team ID and pinned leaf certificate for the DMG, contained application, PDFium library and `900PDF.app/Contents/MacOS/900pdf-ocr`. The application and DMG each need a valid stapled Apple notarization ticket. The macOS packaging hook signs a verified copy of PDFium immediately before Tauri bundles it. English OCR data, the PDF font and OCR notices are under `900PDF.app/Contents/Resources/ocr`.
- Every installer must be at most 60 MiB and match the target architecture. The verifier compares PDFium, OCR data and notices against their pinned sources or staging copies. It also checks that the Linux OCR executable and Windows signed OCR executable match their staged bytes. `checksums.txt` lists each final installer and Linux signature sidecar.

The synthetic verifier tests run without release credentials using `python3 -B -m unittest discover -s scripts/release`. GnuPG exercises status-based signer pinning and rejects changed bytes or a different key. Linux binutils are required for the embedded AppImage test. These tests do not establish that the real certificates, timestamp service, and Apple notarization credentials are available. Confirm each selected signing job succeeds before relying on its installer.

The bundling workflow can contact the package registries, timestamp service and Apple notarization service. The actual desktop app does not need those build-time services. If asset transfer is interrupted after draft creation, compare the draft against the completed workflow's verified asset list before deciding whether to recreate it.

## Installed Linux compatibility

Both Linux downloads use the system GTK 3 and WebKitGTK 4.1 runtime. On Ubuntu 24.04 install `libwebkit2gtk-4.1-0` and its dependencies before going offline. Normal AppImage mounting also needs FUSE. On a machine without FUSE, extract the verified AppImage with `--appimage-extract` and launch `squashfs-root/AppRun` in a fresh directory.

The desktop download, signed release and rehearsal workflows run `python3 scripts/release/appimage.py` after Tauri creates both packages and before any signing. This requires `squashfs-tools` and the same `TAURI_TARGET` as the build. The script combines the unsigned Type 2 runtime with Tauri’s AppImage application files, icons, desktop entry, pinned PDFium, OCR helper, language data and notices. This keeps the download within budget by leaving WebKitGTK and GTK to the distribution. A plain local Tauri bundle includes additional system libraries and can exceed the release limit.

The release workflow builds Linux x64 packages on Ubuntu 24.04. Before advertising support for Ubuntu 22.04 or Debian 12, test both the signed Debian package and the AppImage in clean x64 environments for each distribution. Record the installer checksum, OS version and results.

1. Install the package and its runtime dependencies. Disconnect the network, launch from the desktop and open a PDF with selectable text.
2. Confirm that a page renders and a text export contains the expected words. Repeat from the AppImage in a separate clean environment.
3. If startup fails, capture the loader message and check required GLIBC versions and shared libraries for the app and bundled PDFium before approving that target.
