# Bundled PDFium

Run `npm run pdfium:install` from the repository root. The installer verifies
the SHA-256 digest of the PDFium [chromium/7543 release archive][release] and
compares its license files against the notices here before installing the
library. Set `PDFIUM_TARGET` to select a different row or `PDFIUM_ARCHIVE` to
use a local copy of that target's archive. The same verification applies to
local archives.

| Target | Library relative to this directory | Upstream notices |
| --- | --- | --- |
| `macos-aarch64` | `macos-aarch64/libpdfium.dylib` | [macOS](notices/macos/) |
| `macos-x86_64` | `macos-x86_64/libpdfium.dylib` | [macOS](notices/macos/) |
| `windows-x86_64` | `windows-x86_64/pdfium.dll` | [Windows](notices/windows/) |
| `linux-x86_64` | `linux-x86_64/libpdfium.so` | [Linux](notices/linux/) |
| `linux-arm64` | `linux-arm64/libpdfium.so` | [Linux](notices/linux/) |

Each notice folder contains the archive's original `LICENSE` and `licenses/`
files. Both archives for each of macOS and Linux have identical notices.
Preserve the upstream filenames and bytes, including original line endings.

Tauri build, bundle and development hooks stage only the library and notices
for the selected target under `resources/pdfium-bundle/`. A missing target or
unsupported triple fails staging and clears any prior staged resources.
The hook checks the installed library and complete notice tree against pinned
SHA-256 digests before copying them.
For both macOS architectures, staging checks the Mach-O deployment target
against the minimum in `src-tauri/tauri.conf.json`. Both pinned libraries
require macOS 12.0. When updating them, check the deployment target of each
new library before changing the supported OS versions.

For cross-builds, install the matching `PDFIUM_TARGET` before selecting that
target with the Tauri CLI. The app and batch CLI look for the architecture-
specific library in the bundle before falling back to the system library path.
The downloaded libraries and generated staging tree are ignored by Git.

[release]: https://github.com/bblanchon/pdfium-binaries/releases/tag/chromium%2F7543

The `npm run tauri:build`, `npm run tauri:dev`, and `npm run tauri -- ...`
commands use a separate temporary staging directory for each invocation.
Direct Tauri CLI invocations use a shared staging directory and must run one
target at a time per checkout; use separate checkouts for parallel builds.
A build or release system can set `PDFIUM_STAGING_DIR` to the dedicated
`src-tauri/resources/pdfium-bundle` directory to retain the staged files for
verification after the command exits. Do not share an explicitly configured
staging directory between concurrent builds.
