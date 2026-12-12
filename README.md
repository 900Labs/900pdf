```
  ___   ___   ___  ____  ____  _____
 / _ \ / _ \ / _ \|  _ \|  _ \|  ___|
| (_) | | | | | | | |_) | | | | |_
 \__, | |_| | |_| |  __/| |_| |  _|
   /_/ \___/ \___/|_|   |____/|_|

  Offline-first PDF viewer & editor — built for the 900 million.
```

[![License: Apache 2.0](https://img.shields.io/badge/License-Apache%202.0-blue.svg)](https://opensource.org/licenses/Apache-2.0)
[![Status: Alpha](https://img.shields.io/badge/Status-Alpha-orange.svg)](https://github.com/900Labs/900pdf)
[![PRs Welcome](https://img.shields.io/badge/PRs-welcome-brightgreen.svg)](CONTRIBUTING.md)
[![Contributor Covenant](https://img.shields.io/badge/Contributor%20Covenant-2.1-4baaaa.svg)](CODE_OF_CONDUCT.md)

---

## The 900 Mission

> 900 Labs is building enterprise-grade open source tools for the **900 million+ people** in developing economies who are priced out of the software that modern businesses depend on.

A startup in Lagos pays the same $50/seat/month for CRM software as a startup in San Francisco — but operates in an economy where the average monthly salary is $150. A small business in Dhaka needs the same invoicing tools as one in London, but can't justify $20/user for what should be a commodity.

AI has made it possible to build production-quality software at a fraction of the traditional cost. We believe that advantage should flow to the people who need it most — not just to those who can already afford it.

Every tool we release is **free and open source** under permissive licenses. No freemium traps, no usage limits, no surprise paywalls. **If we build it, you own it.**

Learn more at [900labs.com/impact](https://www.900labs.com/impact).

---

## What is 900PDF?

900PDF is a desktop PDF viewer and editor designed to work offline, built with [Tauri](https://tauri.app/) (Rust) and [SvelteKit](https://kit.svelte.dev/). This is a source alpha with no downloadable releases. Windows, macOS, and Linux builds are targets that require platform-specific verification.

900PDF is built especially for users in developing nations, remote communities, schools, clinics, government offices, and anyone who needs reliable document tooling without depending on cloud infrastructure or expensive subscriptions. Your documents stay on your device. Nothing is ever uploaded anywhere.

<!-- Screenshot will be added after first build -->

---

## Current Feature Status

900PDF is an alpha desktop app. The list below describes the current runtime surface, not the full long-term roadmap.

### Viewing
- Open and render PDF files with high fidelity using the PDFium rendering engine
- Zoom, scroll/pan, and page navigation controls
- Full-text search over selectable PDF text
- Thumbnail panel for fast page overview
- Document outline/table-of-contents panel when the PDF provides one
- Local user bookmarks stored in SQLite, with page-label editing
- Light and dark themes
- Multiple open PDFs with an in-app tab strip. Use the native picker, drag PDFs
  onto the window, or choose 900PDF from the operating system’s Open With menu
  when the file association is installed. Drops into Merge add source files.

### Annotation
- Add highlights, freehand drawings, and text notes
- Use the toolbar to undo or redo annotation edits in the active tab. Press Ctrl+Z to undo and Ctrl+Shift+Z or Ctrl+Y to redo. On a Mac use Command+Z and Command+Shift+Z. Text fields keep their own editing shortcuts. Switching documents clears the annotation history.
- Select annotation colours from the toolbar
- Store annotations locally in SQLite, non-destructively by default
- Embed supported annotations into saved PDF copies for other PDF apps to read
- Export and import annotation backups as JSON
- Review comments support open/resolved/accepted/rejected status, threaded
  replies, sidebar filters, and local JSON review packages for offline handoff

### Editing
- Reorder, rotate, and delete pages
- Merge multiple PDF files into one
- Split a PDF into separate files by page range
- Add direct text boxes, PNG/JPEG images, basic shapes, and link annotations to
  new saved PDF copies as additive page-content overlays
- Inspect simple direct page objects for text, image, shape, and link metadata
- Inspect tagged/untagged PDFs, basic structure trees, current-page media/crop/
  bleed/trim/art boxes, link counts, and PDF-point distance/area/perimeter
  measurements
- Keep arbitrary existing PDF text replacement explicitly unsupported unless a
  future parser can safely rewrite the original text operators

### Security & Privacy
- Open encrypted PDFs through the password-aware backend/API path
- Prompt for a document password when encrypted PDF open flows require one
- Keep password-protection, password-removal, and permission-change commands as
  explicit unsupported errors until an encrypted-PDF writer is implemented
- Mark redaction areas, search for redaction targets, and export burned,
  redacted copies with rasterized marked pages
- Inspect, update, and scrub PDF metadata in saved copies
- Keep all document content local; there is no account system, telemetry, cloud sync, or remote document upload
- Save edited copies explicitly to user-selected local paths

### Export
- Export the current page as PNG or JPEG
- Export all pages or selected pages as a deterministic PNG/JPEG image batch
- Export all selectable document text to a plain-text file
- Export selectable text as TXT, RTF, HTML text, or XML
- Extract delimiter-like selectable text tables to CSV as a best-effort workflow
- Export and import annotation backups as plain JSON arrays
- Export and import local JSON review packages; XFDF/FDF round-trip is not
  supported in the lightweight offline build
- Export filled form copies, flattened annotation copies, signed/stamped copies,
  and redacted copies through explicit Save Copy workflows
- Analyze scanned or low-selectable-text pages and export OCR text with an
  optional local Tesseract CLI install; searchable OCR PDF output is still
  unsupported
- Save a lossless optimized PDF copy by pruning/renumbering/compressing PDF
  objects without downsampling images
- Print the active document with page-range and fit/scale options through the
  platform print flow. Cancel or press Escape to stop preparing pages before
  the system print dialog opens.
- Queue local batch jobs for merge, split, lossless compression, page-image
  export, selectable-text export, table CSV export, OCR text export, and
  redaction, with local presets and retry/stop-after-current controls
- Run equivalent headless batch plans with
  `ninehundredpdf batch --plan /path/to/plan.json [--json]`

Batch jobs can read files created by earlier jobs. Use a different output name for each job. The queue and CLI protect existing input files and successful outputs from later writes, including writes through a hard link.

### Conversion
- Convert PNG/JPEG image files into a simple local PDF, one image per page
- Convert UTF-8 TXT, Markdown, or HTML files into simple text PDFs. The built-in
  font supports WinAnsi text, including many accented Latin letters. Conversion
  stops before writing if it encounters characters it cannot display. For other
  scripts, use a program that can embed the required fonts.
- Keep PDF-to-DOCX and other high-fidelity Office reconstruction unsupported in
  the lightweight build rather than writing placeholder Office files

### Planned, Not Yet In Current Builds
- Password and permission writing for saved PDFs; command/API boundaries exist
  today, but intentionally return unsupported errors
- Packaged OCR engine/tessdata, searchable OCR PDF text-layer output, and PDF/A
  verification/export
- Direct movement/resizing/deletion of existing PDF content-stream objects,
  Unicode text boxes through embedded fonts,
  TIFF image export, and high-fidelity Office conversion
- CSV annotation export
- Runtime plugin loading

---

## Why 900PDF?

**Offline-First**
Most PDF tools today assume a permanent, fast internet connection. 900PDF assumes the opposite. Every feature works without a network connection. There are no "cloud sync" features, no accounts to create, no servers to reach.

**No Cloud, No Compromise**
Your documents never leave your device. 900PDF makes zero network requests. There is no telemetry, no analytics, no crash reporting that phones home. Your legal contracts, medical records, personal documents, and student assignments belong to you alone.

**Handles Large Files**
Large PDFs are an important target; performance on low-resource hardware has not yet been verified.

**Small Installer Target**
Release bundles have a size budget because slow or metered connections are part of the target environment. Installer sizes will require measurement on verified release builds.

**Privacy-First by Design**
There is nothing to opt out of. No settings to turn off. No data collection in the first place. This is not a promise — it is how the software is built.

---

## Design Principles

| Principle | What it means in practice |
|---|---|
| **Offline-First** | Every feature must work without a network connection. Nothing is gated behind connectivity. |
| **Hardware-Humble** | Target modest hardware; performance on a 4 GB machine remains unverified. |
| **Small Footprint** | Keep installers and runtime memory within documented budgets, publish measured release sizes, and minimize disk writes. |
| **Data Sovereignty** | Users own their data completely. No cloud storage, no accounts, no external APIs that touch document content. |
| **Extensible** | A plugin system is planned, but today the core command surface is closed and feature extensions require source changes. |
| **Localizable** | Many interface strings use translation catalogs, though some labels remain hardcoded. New locales require a source change, catalog and contract updates, and loader registration. RTL layout support is available. |

---

## Tech Stack

| Technology | Role | Why we chose it |
|---|---|---|
| [Tauri v2](https://tauri.app/) | Desktop shell & native OS integration | Rust-based, tiny binaries, no Chromium bundled, strong security model |
| [Rust](https://www.rust-lang.org/) | Backend logic, file I/O, IPC | Memory-safe, fast, compiles to native code on all platforms |
| [SvelteKit](https://kit.svelte.dev/) | Frontend UI (Svelte 5) | Small runtime, fast compilation, reactivity without a virtual DOM |
| [PDFium](https://pdfium.googlesource.com/pdfium/) | PDF rendering engine | Used by Chrome to render complex PDFs; distributed under BSD-style terms |
| [SQLite](https://www.sqlite.org/) | Local annotation & settings storage | Zero-configuration, single-file databases, excellent performance |
| [TypeScript](https://www.typescriptlang.org/) | Frontend type safety | Catches bugs at compile time, improves IDE support |

---

## Quick Start

Build the alpha from source using the steps below. No downloadable installers are currently available.

### Prerequisites

Before you begin, you need to have the following installed:

- **Node.js 22.17 or later in the 22.x series, or Node.js 24.x** — [Download from nodejs.org](https://nodejs.org/)
  - Verify: `node --version` should print a supported version from `package.json`.
- **npm 9 or later** — comes with Node.js
  - Verify: `npm --version`
- **Rust 1.94 or newer** (required by the desktop file-dialog dependencies) — [Install via rustup.rs](https://rustup.rs/)
  - Verify: `rustc --version` and `cargo --version`
- **Git** — [Download from git-scm.com](https://git-scm.com/)
  - Verify: `git --version`

You also need **platform-specific dependencies** depending on your operating system:

#### Linux (Ubuntu / Debian)

```bash
sudo apt update
sudo apt install -y \
  libwebkit2gtk-4.1-dev \
  build-essential \
  curl \
  wget \
  file \
  libssl-dev \
  libayatana-appindicator3-dev \
  librsvg2-dev \
  libgtk-3-dev
```

For other Linux distributions, see the [Tauri prerequisites documentation](https://tauri.app/start/prerequisites/).

#### Windows

1. Install [Microsoft C++ Build Tools](https://visualstudio.microsoft.com/visual-cpp-build-tools/) or Visual Studio 2019/2022 with the "Desktop development with C++" workload.
2. Verify that the [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/) is installed.
3. Install Git for Windows with Git Bash. Run the PDFium setup command below in Git Bash so that `bash`, `tar`, `curl` and the checksum tools are available.

#### macOS

Use macOS 12 or later on Intel or Apple Silicon. Both bundled PDFium libraries require this minimum.

1. Install **Xcode Command Line Tools**:
   ```bash
   xcode-select --install
   ```
2. That is all. The Rust toolchain handles the rest.

---

### Step-by-Step Setup

**Step 1 — Clone the repository**

```bash
git clone https://github.com/900Labs/900pdf.git
cd 900pdf
```

**Step 2 — Install Node.js dependencies**

```bash
npm ci
```

This installs the locked frontend dependencies including SvelteKit, Svelte 5, TypeScript, and Prettier. It may take a minute or two on a slow connection.

**Step 3 — Install the matching PDFium library**

```bash
npm run pdfium:install
```

This downloads the library for the host platform into `src-tauri/resources/pdfium/`.
The script supports the platform and architecture combinations listed in that directory's README.
The Tauri CLI is installed locally by `npm ci`; no global CLI installation is required.

**Step 4 — Run in development mode**

```bash
npm run tauri:dev
```

This command:
1. Starts the SvelteKit dev server (hot-reload enabled)
2. Compiles the Rust backend
3. Opens the 900PDF application window

The desktop window opens if the platform prerequisites and PDFium library are available. Svelte changes hot-reload, while Rust changes trigger a backend rebuild.

**That's it!** You are now running 900PDF from source.

---

## Building for Production

To attempt a local optimized bundle after setup:

```bash
npm run tauri:build
```

This will:
1. Build the SvelteKit frontend in production mode
2. Compile the Rust backend with optimizations
3. Bundle everything into a platform-native installer

**Where to find the output:**

| Platform | Output location | File type |
|---|---|---|
| Linux | `src-tauri/target/release/bundle/deb/` | `.deb` package |
| Linux | `src-tauri/target/release/bundle/appimage/` | `.AppImage` |
| Windows | `src-tauri/target/release/bundle/msi/` | `.msi` installer |
| macOS | `src-tauri/target/release/bundle/dmg/` | `.dmg` disk image |

The release AppImage uses the system GTK 3 and WebKitGTK 4.1 runtime. Install these dependencies before offline use. The [Linux installer guide](./docs/RELEASE.md#installed-linux-compatibility) covers packaging and the launch option without FUSE.

Bundle formats and locations depend on the target and installed tooling. A locally generated bundle is not evidence of signing, notarization, offline installation, or release readiness; verify those on each target before distribution.

---

## Development Scripts

`package.json` exposes the following scripts:

| Script | Purpose |
|---|---|
| `npm run dev` | Start Vite development server |
| `npm run build` | Build frontend production assets |
| `npm run preview` | Preview production frontend build |
| `npm run check` | Run Svelte sync and type checks |
| `npm run check:watch` | Run type checks in watch mode |
| `npm run lint` | Run lint entrypoint (`lint:eslint`) |
| `npm run lint:eslint` | Run ESLint with zero warnings allowed |
| `npm run lint:format` | Check formatting with Prettier |
| `npm run format` | Apply Prettier formatting |
| `npm run test` | Run Vitest suite |
| `npm run test:e2e` | Run Playwright browser tests with its own local server on port 41753. Install Chromium first as described below; set `PLAYWRIGHT_PORT` to choose another free port. |
| `npm run test:e2e:production` | Build and preview the production frontend, then run the Chromium suite including missing stylesheet and script checks. |
| `npm run test:e2e:native` | Run native PDF command smoke workflows against real PDF fixtures |
| `npm run guardrails` | Run runtime, release-workflow, and dependency budget guardrails |
| `npm run guardrails:runtime` | Check runtime compatibility targets |
| `npm run guardrails:release` | Check release workflow signing, smoke-test, and checksum requirements |
| `npm run guardrails:deps` | Check dependency budget constraints |
| `npm run guardrails:bundle` | Check local build artifact budget |
| `npm run guardrails:bundle:ci` | Enforce build artifact budget in CI mode |
| `npm run tauri` | Pass-through to Tauri CLI |
| `npm run tauri:dev` | Run desktop app in development mode |
| `npm run tauri:build` | Build desktop app bundles |

Before running browser tests for the first time, install Playwright's Chromium:

```bash
npx playwright install chromium
```

On Linux, install the browser's system dependencies too (this may request administrator access):

```bash
npx playwright install --with-deps chromium
```

Run `npm run test:e2e` and `npm run test:e2e:production` after installation. Both use a simulated desktop bridge. Run `npm run test:e2e:native` after PDFium setup to exercise the native commands.

---

## Project Structure

```
900pdf/
├── src/                        # SvelteKit frontend source
│   ├── lib/
│   │   ├── components/         # Reusable Svelte components
│   │   │   ├── Toolbar.svelte
│   │   │   ├── Sidebar.svelte
│   │   │   ├── Viewer.svelte
│   │   │   ├── MergeSplit.svelte
│   │   │   ├── PageReorder.svelte
│   │   │   ├── BatchQueue.svelte
│   │   │   ├── PasswordPrompt.svelte
│   │   │   ├── WelcomeScreen.svelte
│   │   │   ├── operationWorkflow.ts   # Multi-step operation orchestration
│   │   │   ├── print-events.ts        # Print event wiring
│   │   │   ├── sidebar/
│   │   │   │   ├── SearchPanel.svelte
│   │   │   │   ├── Thumbnails.svelte
│   │   │   │   └── data.ts
│   │   │   ├── toolbar/
│   │   │   │   ├── actions.ts
│   │   │   │   └── controls.ts
│   │   │   └── viewer/
│   │   │       ├── AnnotationLayer.svelte
│   │   │       ├── FormLayer.svelte
│   │   │       ├── TextLayer.svelte
│   │   │       ├── pan.ts
│   │   │       └── search.ts
│   │   ├── api/                # Typed frontend wrappers for Tauri IPC commands
│   │   │   ├── annotations/    bookmarks/  contracts/  core/
│   │   │   ├── pdf/            policy/     protocol/   settings/
│   │   ├── contracts/          # Shared result/failure types and governance
│   │   ├── domain/             # Document and settings domain models
│   │   ├── signatures/         # Signature flattening and local library
│   │   ├── state/              # Reactive primitives and transition machine/policy
│   │   ├── stores/             # Svelte 5 rune-based state stores
│   │   │   ├── annotations/    core/  document/  forms/  settings/  ui/
│   │   ├── i18n/               # Internationalisation strings
│   │   │   ├── en.json         # English (base language)
│   │   │   ├── fr.json         # French
│   │   │   ├── es.json         # Spanish
│   │   │   ├── ar.json         # Arabic
│   │   │   ├── sw.json         # Swahili
│   │   │   ├── hi.json         # Hindi
│   │   │   └── ...             # More languages welcome!
│   │   └── utils/              # Shared helper functions (color, format, core)
│   └── routes/                 # SvelteKit routes (main app shell + shortcuts)
├── src-tauri/                  # Tauri / Rust backend
│   ├── src/
│   │   ├── main.rs             # Binary entry point
│   │   ├── lib.rs              # Application bootstrap and command wiring
│   │   ├── commands/           # Tauri IPC command handlers
│   │   │   ├── accessibility.rs
│   │   │   ├── annotate.rs
│   │   │   ├── batch.rs
│   │   │   ├── bookmarks.rs
│   │   │   ├── compare.rs
│   │   │   ├── edit.rs
│   │   │   ├── export.rs
│   │   │   ├── file.rs
│   │   │   ├── forms.rs
│   │   │   ├── ocr.rs
│   │   │   ├── path_validation.rs
│   │   │   ├── policy.rs
│   │   │   ├── protect.rs
│   │   │   ├── render.rs
│   │   │   ├── search.rs
│   │   │   ├── settings.rs
│   │   │   └── signatures.rs
│   │   ├── pdf_engine/         # PDFium-backed rendering, text, forms, metadata
│   │   ├── storage/            # SQLite storage layer (annotations, bookmarks, settings)
│   │   └── utils/              # Rust error (AppError/AppResult) and support utilities
│   ├── icons/                  # Application icons (all sizes)
│   └── tauri.conf.json         # Tauri build configuration
├── plugins/                    # Community plugin directory
├── .github/
│   ├── workflows/
│   │   ├── ci.yml              # Continuous integration
│   │   ├── installer-checks.yml # Optimized test packages with no uploads
│   │   └── release.yml         # Verified installer drafts
│   ├── CODEOWNERS              # Contract and source-area ownership map
│   ├── ISSUE_TEMPLATE/
│   │   ├── bug_report.md
│   │   └── feature_request.md
│   └── PULL_REQUEST_TEMPLATE.md
├── CHANGELOG.md
├── CODE_OF_CONDUCT.md
├── CONTRIBUTING.md
├── LICENSE
├── README.md                   # You are here
├── SECURITY.md
├── .editorconfig
├── .gitignore
├── .prettierrc
└── package.json
```

---

## Architecture Overview

900PDF uses a **two-process model** inherited from Tauri:

```
┌─────────────────────────────────────────────────────┐
│                  Operating System                    │
│                                                     │
│  ┌──────────────────────┐  ┌────────────────────┐  │
│  │   Rust Backend        │  │  WebView (UI)       │  │
│  │  (src-tauri/src/)     │◄─┤  (SvelteKit/Svelte5)│  │
│  │                      │  │                    │  │
│  │  • File I/O           │  │  • Toolbar         │  │
│  │  • PDFium rendering   │  │  • Sidebar panels  │  │
│  │  • SQLite (annotations│  │  • PDF canvas      │  │
│  │    & settings)        │  │  • Dialogs         │  │
│  │  • IPC command server │  │  • State (runes)   │  │
│  └──────────────────────┘  └────────────────────┘  │
│           ▲                         │               │
│           └─── Tauri IPC bridge ────┘               │
└─────────────────────────────────────────────────────┘
```

### PDFium Rendering Pipeline

1. User opens a PDF file (via file dialog or drag-and-drop)
2. The Svelte frontend invokes a Tauri command: `open_file(path, password?)`
3. The Rust backend loads the file into PDFium, extracts metadata, and returns page count and dimensions
4. When a page needs to be displayed, the frontend calls `render_page(doc_id, page_index, dpi)`
5. Rust renders the page to a bitmap using PDFium and returns base64-encoded PNG data
6. The Svelte component displays the bitmap in an `<img>` element
7. Annotation overlays (SVG/HTML) are layered on top of the rendered page image

### Local Storage with SQLite

900PDF keeps its working annotations, bookmarks and settings in `900pdf.db`. The default locations are:

- **Windows:** `%APPDATA%\org.ninehundredlabs.ninehundredpdf\900pdf.db`
- **macOS:** `~/Library/Application Support/org.ninehundredlabs.ninehundredpdf/900pdf.db`
- **Linux:** `$XDG_DATA_HOME/org.ninehundredlabs.ninehundredpdf/900pdf.db` (`XDG_DATA_HOME` defaults to `~/.local/share`)

The database stores:
- Annotations (highlights, notes, drawings) keyed by a content hash of the PDF
- User preferences (theme, language, recent files)
- Bookmarks added by the user

The content hash lets local annotations follow a PDF when you move it. Opening identical copies from different paths creates separate tabs. The copies initially share local notes and bookmarks. If you switch tabs during Undo or Redo, the new tab loads its annotations after the edit finishes. If Save or Reorder changes one file while both are open, each keeps its own notes, replies and bookmarks.
Use **Save As** to embed supported annotations in the PDF for other readers. Choosing the open file updates its working annotations and bookmarks to the new content hash. If another application has changed the file, choose a separate destination or reopen the newer version.

Typed signatures, initials, stamps and watermarks use the PDF WinAnsi character set. If Save As reports an unsupported character, it identifies the page and annotation. To preserve the lettering, replace that annotation with a PNG or JPEG using **Signatures → Source → Image**.

Form entries stay in their open tab when you switch documents, save in place or reorder pages. Use **Save Filled Copy** in the Forms panel to write those entries into a PDF. If you change tabs or edit the form while choosing a path, select the intended tab and start the save again.

Closing a tab with unsaved form entries offers **Save Filled Copy**, **Discard** and **Cancel**. When you quit, the app checks each edited form. Cancelling leaves the tabs open. Force quitting can still lose entries. If the app cannot start this protection, it leaves form editing disabled and displays a warning.

Password fields and multiple-selection lists keep their native appearance and cannot be edited in 900PDF. **Print** stops if the selected pages would expose the full value of a partly cropped field or cover a signature or other unsupported control. Choose a page range that excludes those pages.

**Duplicate** creates separate fields for simple text, choice and checkbox widgets in flat PDF forms. A copied field gets a name such as `City (copy 1)`. The command refuses unsupported forms, including nested fields and signatures on a page being copied, before writing the destination.

**Crop** trims the edges as you see them, including on rotated pages. If conflicting page settings make the visible area or rotation ambiguous, the affected edit stops before writing. Cropping leaves the original page content in the PDF. For permanent removal on supported documents, use **Apply Redactions** and check the exported copy.

New non-ASCII form values use UTF-16BE. If an older alpha saved text without an encoding marker, check the text and re-enter any garbled values before saving a new copy. The font in the recipient’s reader can affect how a field looks.

Metadata edits preserve Unicode text in the saved copy. **Inspect Metadata** reads the standard PDF modification date from the open revision. For encrypted files or files the secondary reader cannot parse, the date may be unavailable.

When a command needs to read an open PDF from disk again, it checks that the bytes still match the open revision. If another program replaces the source, preserve pending work with **Save As** to a new name, then close and reopen the source. If the source changed, record unsaved form entries separately before closing. If another program changes a destination during export, check that file before retrying or choose another name.

In the Annotations panel, **Export Annotations** saves a plain JSON array. Use **Import Annotations** to read that format. For a versioned package with comments and replies, use **Export Review** and **Import Review**. Both formats use the `.json` extension, so select the matching import action.

New freehand drawings retain the pen path in local storage and review packages. Save As writes PDF ink that other readers can display. Earlier alpha drawings contain only their bounding rectangle and keep that appearance. Ink-only flattening supports rotated pages. If the rotated page also needs other overlays, Flatten reports the unsupported combination before writing.

**Apply Redactions** writes a separate PDF. It burns the visible marks into page images, removes selectable text on marked pages and drops the PDF outline (bookmarks). Unmarked pages keep their contents. Apply refuses encrypted files, interactive forms, tagged PDFs and files with attachments, associated files or alternate presentations. Apply also refuses the export if a retained object still references a marked page’s original content, artwork or annotation appearance. Independent copies of the same words on unmarked pages can remain. Review the saved copy before sharing. Recreate search-generated marks made in an older build on rotated or cropped pages. Ordinary Save As preserves pending marks as annotations. The source PDF and other copies retain their original contents.

**Save As** and **Reorder** can update the active file. For Rotate, Delete, Extract, Duplicate, Crop, Insert or Replace, choose a separate output PDF. Generated split parts and numbered page images need unused names. Exports also protect their inputs and other PDFs open in the app. Save As preserves encryption when copying a PDF with no local annotations. Operations that rewrite its PDF structure, including Merge, Optimize, form edits and Apply Redactions, refuse encrypted inputs. This includes files that open without prompting because their user password is empty. Ordinary opens stream the PDF from disk. When you supply a password, the PDF engine keeps a copy of the input bytes in memory until the document closes.

---

## Contract Governance

Shared TypeScript contracts and wrappers with high fan-in (for example `src/lib/api/**`, `src/lib/i18n/**`, and store/public model boundaries) are treated as public interfaces inside this repository.

### Ownership

- Every shared contract module must have an explicit owner in `CODEOWNERS` or maintainers listed in the pull request.
- Contract changes must include reviewer approval from at least one owner of each affected boundary.

### Compatibility Rules

- Additive changes (new optional fields, new non-breaking exports) are preferred and should preserve existing call sites.
- Breaking changes (removed/renamed exports, stricter required fields, changed runtime semantics) must be explicitly marked in pull requests.
- Boundary metadata comes from one registry: `CONTRACT_BOUNDARY_REGISTRY` in `src/lib/contracts/governance/versions.ts`.
- Public boundary modules should read marker values from `BOUNDARY_CONTRACT_VERSIONS`, which is derived from that registry (for example `API_PROTOCOL_BOUNDARY_CONTRACT_VERSION`, `PDF_IPC_CONTRACT_VERSION`, and i18n boundary markers).
- Public TypeScript contracts follow semantic versioning intent:
  - Patch: no public contract changes.
  - Minor: backward-compatible additions only.
  - Major: intentional breaking contract changes.

### Deprecation Flow

- Do not remove shared contracts immediately. First mark them as deprecated with replacement guidance.
- Keep deprecated surfaces available for at least one release cycle before removal.
- Removals must reference the deprecation note and migration path.

### Required Checks for Contract Changes

- Validate contract governance registry consistency in `src/lib/contracts/governance/versions.ts` (manifest + boundary registry + flat marker map).
- Validate API boundary contracts at runtime:
  - `src/lib/api/protocol/invoke.ts` is the thin public invoker.
  - `src/lib/api/protocol/transport.ts` owns transport invocation.
  - `src/lib/api/protocol/handshake.ts` owns the backend wire-manifest handshake (`get_api_contract_manifest`).
  - `src/lib/api/core/runtime-contracts/protocol/envelope.ts` owns request/response envelope assertions.
  - `src/lib/api/core/runtime-contracts/validation/schema-registry.ts` owns command runtime schema validation.
- Validate i18n/store boundary compatibility at ingress:
  - `src/lib/i18n/contracts/governance.ts` (`assertI18nContractVersion`) called from `src/lib/i18n/bootstrap/locale-boundary.ts`.
- Keep boundary modules aligned with `CONTRACT_BOUNDARY_REGISTRY`/`BOUNDARY_CONTRACT_VERSIONS`; avoid local ad hoc version constants.
- Add or update cross-module tests that exercise both producer and consumer sides of the boundary.
- Run `npm run check` and `npm test` before merge.
- Record breaking or migration-relevant contract changes in `CHANGELOG.md`.

---

## Performance & Compatibility Budget

900PDF is intentionally optimized for older hardware and software environments. Guardrails and thresholds are documented in [PERFORMANCE_BUDGET.md](./PERFORMANCE_BUDGET.md) and enforced in CI (`npm run guardrails`, `npm run guardrails:bundle:ci`).

The Rust runtime dependency budget is capped at 15 direct crates. File writers use the previously locked `same-file` crate to recognize when two paths point to the same file. The PDF structure editor uses `lopdf` with default features disabled to edit pages without rasterizing documents. Redaction searches use bounded Rust regular expressions and run locally.

The installer checks build test packages for Linux x64, Windows x64, Intel Macs and Apple Silicon Macs. These builds stay on the test runners. A release draft can include Linux, Windows, both, or all platforms including macOS. Each selected installer must pass signature and package verification. See the [installer guide](./docs/RELEASE.md) for signing and installed tests.

The baseline compatibility policy is documented in [COMPATIBILITY_MATRIX.md](./COMPATIBILITY_MATRIX.md). Current release verification should target macOS 12+ (Intel and Apple Silicon), Windows 10/11 x86_64, Ubuntu 24.04/22.04 LTS, and Debian 12 before those platforms are advertised on a release.

Managed deployments can enforce local-only behavior with a local admin policy file. The current policy surface locks network access off, disables automatic update checks, enforces allowed paths for native open/save and OCR export paths, blocks OCR when policy disables it, records signing/update policy, and blocks plugin runtime execution. Allowlisted plugin manifests are still validation-only because signed-plugin verification and runtime execution are not implemented. See [ADMIN_POLICY.md](./docs/ADMIN_POLICY.md).

---

## Internationalization

Use **Language** in the toolbar on the welcome screen or while reading. The app remembers your choice locally. English, French, Spanish, Arabic, Swahili and Hindi are available. Arabic switches the interface to right-to-left layout.

The six catalogs under `src/lib/i18n/` share the same message keys and placeholders. Some interface labels, native errors and document content can still appear in another language. Adding a locale requires a source change.
The i18n internals are split by responsibility:
- Locale contracts: `src/lib/i18n/contracts/locales.ts` (governed locale identity + translation key refs)
- Registry/loaders: `src/lib/i18n/registry/` (catalog importer wiring)
- Catalog processing: `src/lib/i18n/catalog-processing/` (normalization + diagnostics)
- Application orchestration: `src/lib/i18n/application/` (locale session + controller)
- Workflow support: `src/lib/i18n/workflow/` (policy + side effects + catalog workflow + key alias normalization)
- Runtime/state: `src/lib/i18n/core/`
- Type contracts: `src/lib/i18n/contracts/`

### Adding a New Language

1. Copy the English base file:
   ```bash
   cp src/lib/i18n/en.json src/lib/i18n/LANGUAGE_CODE.json
   ```
   Replace `LANGUAGE_CODE` with an [IETF language tag](https://www.iana.org/assignments/language-subtag-registry) (e.g., `pt` for Portuguese, `hi` for Hindi, `ar` for Arabic).

2. Translate all the values in the new JSON file. Do not change the keys — only the values.

3. Add `settings.languageOption.pt` and `settings.languageNative.pt` to **every** catalog, including the new one. Translate the first value for each catalog's language and use the native language name for the second. Add both keys to `src/lib/i18n/contracts/schema.ts` as well. Replace `pt` with your chosen code.

4. Register the new language metadata in `src/lib/i18n/contracts/locales.ts` by adding an entry to `LOCALE_INFOS`:
   ```typescript
   // Add your locale metadata entry with externalized display refs:
   defineLocaleInfo({
     code: 'pt',
     nameKey: 'settings.languageOption.pt',
     nativeNameKey: 'settings.languageNative.pt',
     direction: 'ltr',
   }),
   ```

5. Add a loader entry in `src/lib/i18n/registry/catalog-loaders.ts`:
   ```typescript
   pt: () => import('../pt.json')
   ```

6. For **right-to-left (RTL) languages** (Arabic, Hebrew, Urdu, etc.), set `direction: 'rtl'` in `contracts/locales.ts`. DOM direction is applied from locale contract metadata.

7. Run i18n-focused checks to catch normalization and loader diagnostics regressions:
   ```bash
   npm run check
   npm test -- --run src/lib/i18n
   ```

8. Submit a pull request! Translations are one of the most valuable contributions you can make.

---

## Plugin System

> **Status:** Manifest-only proof of concept. Plugin JavaScript is not executed.

900PDF aims to support community-built plugins that extend functionality without requiring core forks. The Sprint 12 runtime can inspect local plugin manifests under the app data directory and report whether the active admin policy would otherwise allow them. It is disabled by default, capability-gated, and intentionally does not execute plugin bundles. Signed-plugin verification is not implemented, so even allowlisted manifests remain blocked.

See the [Plugin Development Guide](plugins/README.md) for the full specification.

---

## Contributing

We welcome contributions from everyone — whether you are fixing a typo, translating the app, writing a test, or building a new feature.

Please read [CONTRIBUTING.md](CONTRIBUTING.md) for full details on how to get started. If you are brand new to open source, that document is written for you too.

**Good First Issues:** Look for issues tagged [`good first issue`](https://github.com/900Labs/900pdf/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22) on the issue tracker. These are tasks that are well-scoped and don't require deep knowledge of the codebase.

---

## Roadmap

### Alpha — Current and Targeted Features
- [x] Open and render PDF files (PDFium)
- [x] Zoom, pan/scroll, and page navigation
- [x] Full-text search over selectable text
- [x] Thumbnail, outline, bookmark, and annotation panels
- [x] Highlight, text note, and freehand drawing annotations
- [x] JSON annotation export/import
- [x] Offline review packages, comment statuses/replies, and local PDF compare
- [x] Accessibility checks, tag-tree inspection, page-box inspection, and
      measurement tools
- [x] Page management (reorder, rotate, delete)
- [x] Merge and split PDFs
- [x] Page image export (PNG/JPEG), page image batch export, and full-text export
- [x] TXT/RTF/HTML/XML selectable-text export
- [x] Best-effort CSV table extraction from selectable text
- [x] PNG/JPEG images to simple PDF
- [x] TXT/Markdown/HTML files to simple text PDF
- [x] Lossless PDF optimization copy
- [x] Local batch queue, reusable local presets, and headless batch-plan CLI
- [x] Password-aware encrypted PDF backend/API support
- [x] Dark mode
- [x] Multi-document tab strip
- [x] Toolbar language selection for English, French, Spanish, Arabic, Swahili and Hindi
- [x] Windows, macOS, and Linux installer configuration
- [x] Password prompt UI for encrypted PDF open flows
- [ ] Verify signed installers and target-platform installation before release

### v1.1.0 — Planned
- [x] Insert blank pages, insert/replace pages from PDFs, duplicate/extract
      selected pages, and crop margins
- [x] Print via the platform print flow with page ranges and fit/scale options
- [ ] Password and permission writing for saved PDFs
- [ ] TIFF image export, CSV annotation summaries, and high-fidelity Office conversion
- [x] Flatten annotations into non-editable exported PDF page content
- [x] Form filling UI for AcroForms
- [x] OCR availability, scanned-page analysis, page OCR, and OCR text export with an optional local Tesseract CLI install
- [x] Local visible signatures/initials/stamps and digital signature-field inspection
- [ ] Packaged OCR engine/tessdata and searchable OCR PDF text-layer output
- [ ] Cryptographic digital signature creation and certificate validation
- [ ] Plugin system (community extensions)
- [ ] Additional languages (Portuguese, Amharic, Bengali, and more)
- [ ] Export to PDF/A for long-term archival

### v2.0.0 — Planned (Long-term)
- [ ] Local-network collaboration — share annotations with colleagues on the same Wi-Fi without internet
- [x] Document comparison (diff two versions of a PDF)
- [x] Burn visible redactions into a separate PDF on supported documents
- [x] Advanced redaction with pattern matching (auto-detect phone numbers, emails, and custom bounded regexes)
- [ ] Scripting API for power users

---

## Community

- **Issue Tracker:** [github.com/900Labs/900pdf/issues](https://github.com/900Labs/900pdf/issues) — report bugs, request features
- **Security:** See [SECURITY.md](SECURITY.md) for how to report security vulnerabilities privately

---

## License

900PDF is licensed under the **Apache License, Version 2.0**.

See [LICENSE](LICENSE) for the terms and [NOTICE](NOTICE) for project attribution.

---

## Acknowledgments

900PDF stands on the shoulders of outstanding open-source projects:

- **[PDFium](https://pdfium.googlesource.com/pdfium/)** — the PDF rendering engine used by Google Chrome. The bundled distribution includes PDFium’s BSD-style license, the binary packager’s MIT notice and the original third-party licenses. See the [bundled notices](src-tauri/resources/pdfium/README.md).
- **[Tauri](https://tauri.app/)** — the framework that makes small, fast, secure desktop apps with web frontends possible
- **[Svelte](https://svelte.dev/)** and **[SvelteKit](https://kit.svelte.dev/)** — a frontend framework that respects the user's hardware
- **[SQLite](https://www.sqlite.org/)** — the world's most deployed database, public domain, the right choice for local-first software
- **[Rust](https://www.rust-lang.org/)** — a language that makes systems programming safe and accessible
- **[rustup](https://rustup.rs/)** and the Rust community for making it straightforward to get started

Most importantly, this project is dedicated to the students, teachers, doctors, lawyers, journalists, researchers, and civil servants in communities with limited connectivity who deserve the same quality tools as anyone else. You are not an afterthought — you are the reason this exists.
