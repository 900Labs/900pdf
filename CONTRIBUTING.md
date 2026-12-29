# Contributing to 900PDF

900PDF 1.0.0 is a [source release candidate](CHANGELOG.md). Follow the [build instructions](README.md#quick-start) to run it locally. There are no downloadable installers yet.

During the [feature freeze](docs/RELEASE.md#source-candidate), keep changes focused on correctness, compatibility, documentation and release verification. Include a regression test with fixes and list the checks you ran. Track new feature proposals separately for the next milestone.

Use [Issues](https://github.com/900Labs/900pdf/issues) for setup questions, feature requests and reproducible bugs. Include the operating system, commit and steps to reproduce. Use a synthetic PDF and remove personal information and local paths from logs or screenshots.

Report security problems, sensitive data exposure and document loss privately using [SECURITY.md](SECURITY.md). For conduct concerns, follow the [Code of Conduct](CODE_OF_CONDUCT.md).

---

## Table of Contents

- [Code of Conduct](#code-of-conduct)
- [Getting Started](#getting-started)
- [Development Environment](#development-environment)
- [Code Style](#code-style)
- [Commit Messages](#commit-messages)
- [Pull Request Process](#pull-request-process)
- [Types of Contributions](#types-of-contributions)
- [Architecture Guide](#architecture-guide)
- [Testing](#testing)
- [Good First Issues](#good-first-issues)

---

## Code of Conduct

This project follows the [Contributor Covenant Code of Conduct](CODE_OF_CONDUCT.md). By participating, you agree to uphold it. Please read it before contributing. We take it seriously — everyone deserves to feel safe and respected here.

---

## Getting Started

Here is how to go from zero to a running development environment.

### 1. Fork the repository

On GitHub, click the **Fork** button at the top right of the repository page. This creates your own copy of the project under your GitHub account.

### 2. Clone your fork

```bash
git clone https://github.com/YOUR_USERNAME/900pdf.git
cd 900pdf
```

Replace `YOUR_USERNAME` with your GitHub username.

### 3. Add the upstream remote

This lets you pull in future changes from the main repository:

```bash
git remote add upstream https://github.com/900Labs/900pdf.git
```

Verify:

```bash
git remote -v
# You should see both origin (your fork) and upstream (the main repo)
```

### 4. Create a branch

Always work on a branch, never directly on `main`:

```bash
git checkout -b your-branch-name
```

Use a descriptive branch name. Examples:
- `fix/pdf-crash-on-encrypted-file`
- `feature/swahili-translation`
- `docs/fix-typo-in-readme`
- `chore/update-tauri-2.1`

### 5. Install dependencies

Make sure you have all [prerequisites](README.md#prerequisites) installed first, then:

```bash
# Install locked frontend dependencies and the local Tauri CLI
npm ci

# Download the PDFium library matching the host platform
npm run pdfium:install
```

### 6. Run in development mode

```bash
npm run tauri:dev
```

The application should open. You are ready to work!

### 7. Sync with upstream regularly

If you are working on a longer feature, keep your branch up to date:

```bash
git fetch upstream
git rebase upstream/main
```

---

## Development Environment

### Required Tools

| Tool | Version | How to install |
|---|---|---|
| Node.js | 22.17 or later in the 22.x series, or 24.x (see `engines` in `package.json`) | [nodejs.org](https://nodejs.org/) |
| npm | 9 or later | Included with Node.js |
| Rust (stable) | 1.94 or newer for the desktop file-dialog dependencies | [rustup.rs](https://rustup.rs/) |
| Git | Any recent version | [git-scm.com](https://git-scm.com/) |

Platform-specific dependencies are listed in the [README Quick Start section](README.md#quick-start).

### Recommended VS Code Extensions

If you use Visual Studio Code, these extensions may be useful:

| Extension | Purpose |
|---|---|
| `rust-lang.rust-analyzer` | Rust language server — autocomplete, errors, go-to-definition |
| `svelte.svelte-vscode` | Svelte 5 syntax, linting, and component intelligence |
| `bradlc.vscode-tailwindcss` | Tailwind CSS class suggestions |
| `esbenp.prettier-vscode` | Auto-format on save |
| `tauri-apps.tauri-vscode` | Tauri-specific snippets and helpers |
| `EditorConfig.EditorConfig` | Respects `.editorconfig` settings |

### Useful Commands

```bash
# Start development server with hot-reload
npm run tauri:dev

# Type-check the frontend
npm run check

# Lint the frontend with ESLint
npm run lint

# Format all files
npm run format

# Run Rust linting
cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings

# Run Rust tests
cargo test --manifest-path src-tauri/Cargo.toml

# Build for production
npm run tauri:build
```

---

For production builds, install Python 3.12 and CMake with a native C++
compiler. The launcher builds [offline OCR](docs/OCR.md) from verified
sources and stages the English model. Development and debug builds skip
this packaging step. See the OCR guide for offline build inputs.

## Code Style

Consistent code style makes the project easier to read and review for everyone, including people reading it in their second or third language. Please follow these guidelines.

### Rust

- **Formatting:** Run `cargo fmt --manifest-path src-tauri/Cargo.toml` from the repository root before committing. The CI will reject unformatted code.
- **Linting:** Run `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings` from the repository root. Fix all warnings — do not use `#[allow(...)]` unless you add a comment explaining why.
- **Documentation:** All public functions, structs, enums, and traits must have a `///` doc comment. Explain *what* the item does and *why* it exists, not just what its parameters are.

  ```rust
  /// Renders a single PDF page to an RGBA bitmap.
  ///
  /// The bitmap is returned as a `Vec<u8>` in RGBA format, row-major order.
  /// Scale factor `1.0` corresponds to 96 DPI (standard screen resolution).
  /// Use `2.0` for HiDPI/Retina displays.
  ///
  /// Returns an error if the page index is out of bounds or the document
  /// handle has been invalidated.
  pub fn render_page(doc: &PdfDocument, page_index: u32, scale: f32) -> Result<RgbaBitmap> {
      // ...
  }
  ```

- **Error handling:** Use the project's own `AppError`/`AppResult` types (defined in `src-tauri/src/utils/error.rs`) for both Tauri commands and domain-specific errors — do **not** pull in `anyhow` or `thiserror` directly. Do not use `.unwrap()` or `.expect()` in production code paths — use `?` or explicit error handling.
- **No unsafe code** without a prior discussion in an issue. If you believe unsafe is necessary, open an issue explaining why before writing it.

### TypeScript

- **Strict mode:** `tsconfig.json` has `strict: true`. Do not disable it or add exceptions without a very good reason.
- **Explicit types:** Do not rely on inference for function return types in exported functions. Be explicit:

  ```typescript
  // Good
  export function formatPageLabel(pageIndex: number, total: number): string {
    return `${pageIndex + 1} / ${total}`;
  }

  // Avoid — return type inferred
  export function formatPageLabel(pageIndex: number, total: number) {
    return `${pageIndex + 1} / ${total}`;
  }
  ```

- **JSDoc on exports:** All exported functions and types should have JSDoc comments.

  ```typescript
  /**
   * Formats a page number for display in the toolbar.
   * @param pageIndex - Zero-based page index
   * @param total - Total number of pages in the document
   * @returns Human-readable label, e.g. "3 / 47"
   */
  export function formatPageLabel(pageIndex: number, total: number): string {
    // ...
  }
  ```

- **No `any`:** Use `unknown` when the type is genuinely unknown, and narrow it explicitly. Never use `as any`.

### Svelte (Svelte 5)

- **Use runes:** Use `$state`, `$derived`, `$effect`, and `$props` (Svelte 5 runes). Do not use the old `writable`/`readable` store API for new code.
- **Component documentation header:** Every `.svelte` file should start with a comment block:

  ```svelte
  <!--
    @component
    AnnotationToolbar

    Renders the annotation tool selector (highlight, note, draw, etc.)
    shown above the PDF canvas when a document is open.

    Props:
      activeTool: The currently selected annotation tool
      onToolChange: Called when the user selects a different tool
  -->
  ```

- **Props with types:** Always type your props explicitly using the `$props()` rune with a TypeScript interface.

  ```svelte
  <script lang="ts">
    interface Props {
      pageIndex: number;
      scale: number;
      onPageChange: (index: number) => void;
    }
    let { pageIndex, scale, onPageChange }: Props = $props();
  </script>
  ```

- **Accessibility:** All interactive elements must have accessible labels (`aria-label`, visible text, or associated `<label>` elements). Run `npm run check` — Svelte's accessibility warnings are enabled and treated as errors.

### CSS

- **Use custom properties:** All colours, font sizes, spacing values, and border radii must reference CSS custom properties defined in `src/styles/tokens.css`. Do not hardcode values like `color: #333` or `font-size: 14px`.

  ```css
  /* Good */
  .toolbar {
    background-color: var(--color-surface);
    padding: var(--space-2) var(--space-4);
    font-size: var(--text-sm);
  }

  /* Do not do this */
  .toolbar {
    background-color: #f5f5f5;
    padding: 8px 16px;
    font-size: 14px;
  }
  ```

- **No magic numbers:** If you need a value that is not in the design token file, add a new token and explain it in the PR.
- **Mobile/tablet awareness:** The app runs in a WebView on desktop, but the layout should not break if the window is resized to a narrow width (e.g., a small laptop screen).

---

## Commit Messages

We follow the [Conventional Commits](https://www.conventionalcommits.org/) specification. This makes the changelog and release notes much easier to generate and read.

### Format

```
<type>(<scope>): <short description>

[optional body]

[optional footer]
```

### Types

| Type | When to use |
|---|---|
| `feat` | A new feature visible to users |
| `fix` | A bug fix |
| `docs` | Documentation changes only |
| `style` | Formatting, whitespace — no logic change |
| `refactor` | Code restructuring — no feature change, no bug fix |
| `perf` | Performance improvement |
| `test` | Adding or fixing tests |
| `chore` | Build system, dependency updates, CI changes |
| `i18n` | Translation or internationalisation changes |

### Scope (optional but encouraged)

Use the area of the codebase affected: `renderer`, `annotations`, `toolbar`, `db`, `i18n`, `ci`, etc.

### Examples

```
feat(annotations): add strikethrough annotation type

fix(renderer): prevent crash when opening password-protected PDF with wrong password

docs: add Swahili translation guide to CONTRIBUTING.md

chore(deps): update tauri to 2.1.0

i18n(sw): add Swahili translations for annotation toolbar

test(db): add tests for annotation content-hash keying
```

### Breaking Changes

If your change breaks existing behaviour or data formats, add `BREAKING CHANGE:` in the commit footer:

```
feat(db)!: change annotation storage schema to support multi-document sessions

BREAKING CHANGE: The database schema version changes from 2 to 3.
Users upgrading will have their annotations migrated automatically on first launch.
```

---

## Pull Request Process

### Before You Open a PR

1. From the repository root, run `npm test -- --run` and `cargo test --manifest-path src-tauri/Cargo.toml --lib --bins` as applicable. For native PDF changes, follow the [desktop checks](#desktop-pdf-workflow-gate).
2. Check types and lint: `npm run check`, `npm run lint`, and `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings`
3. Check formatting: `npm run lint:format` and `cargo fmt --manifest-path src-tauri/Cargo.toml -- --check`
4. If your change touches the UI, include a screenshot or screen recording using synthetic data, with sensitive information and local paths removed
5. Update relevant documentation (README sections, inline comments, etc.)

### PR Description

Use the [PR template](.github/PULL_REQUEST_TEMPLATE.md) to describe what changed and why. Link the relevant issue, list the platforms and commands you tested, and mention any checks you skipped. Complete the applicable checklist items and include screenshots with synthetic data for UI changes.

### Review Process

1. A maintainer will review your PR, usually within 5 business days. For large PRs, it may take longer.
2. The reviewer may ask for changes. This is normal and not a rejection — it is how we make the code better together.
3. Once approved and CI passes, a maintainer will merge the PR.
4. Your contribution will be listed in the next release's changelog.

### CI Requirements

All PRs must pass the CI pipeline:
- `npm run check` — TypeScript type checking
- `npm run lint` — ESLint
- `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings` — Rust linting
- `npm test -- --run` — frontend unit tests
- `cargo test --manifest-path src-tauri/Cargo.toml --lib --bins` — Rust unit tests
- `npm run test:e2e:native` — native PDF smoke and page-structure tests after PDFium setup
- `npm run test:e2e` checks the development server with Chromium on Ubuntu.
- `npm run test:e2e:production` builds the frontend and runs the same browser workflows against the preview, including failures to load generated JavaScript and CSS.

The desktop jobs check formatting, guardrails and builds on Ubuntu, Windows and macOS.

---

## Types of Contributions

### Bug Reports

Report security problems, sensitive data exposure and document loss privately using [SECURITY.md](SECURITY.md).

For other bugs, [open an issue](https://github.com/900Labs/900pdf/issues/new?template=bug_report.md) and include the following details.

- What you expected to happen
- What actually happened
- Steps to reproduce (be as specific as possible)
- Your operating system, version, architecture and the commit you tested (`git rev-parse --short HEAD`)
- A synthetic PDF that triggers the bug, if applicable
- Sanitized logs or screenshots, with personal information and local paths removed

If you cannot reproduce the problem with a synthetic PDF, describe the document without sharing the original.

### Feature Requests

Have an idea for something 900PDF should do? [Open a feature request](https://github.com/900Labs/900pdf/issues/new?template=feature_request.md). Describe:

- The problem you are trying to solve
- How you imagine the feature working
- Why this would be useful for other people, especially in low-connectivity contexts

We review all feature requests. Even if we cannot implement it immediately, it informs the roadmap.

### Code Contributions

For small fixes (typos, obvious bugs), you can open a PR directly. For larger features or significant refactors, please open an issue first to discuss the approach. This avoids you spending time on work that might not align with the project direction.

### Translations

Translating 900PDF into a new language is one of the most impactful contributions you can make. See the [Internationalization section](README.md#internationalization) in the README for instructions. We welcome native-speaker review of the existing catalogs and new translations into Hausa, Yoruba, Tagalog and Vietnamese.

### Documentation Improvements

Found something confusing in the docs? A command that does not work? A concept that needs a better explanation? Open a PR! Documentation improvements are always welcome and are a great way to make your first contribution.

### Testing

We need more test coverage, particularly for:
- The PDFium integration layer (`src-tauri/src/pdf_engine/`)
- The SQLite storage modules (`src-tauri/src/storage/`)
- Edge cases in page rendering (unusual page sizes, encrypted files, malformed PDFs)

If you enjoy writing tests, there is a lot of valuable work to do here.

---

## Architecture Guide

Understanding how the two parts of 900PDF communicate will help you know where to make changes.

### The Two Processes

900PDF has two separate processes that run together:

1. **Rust backend** (`src-tauri/src/`) — handles all file system access, PDF processing, and database operations. This process has full native OS access.
2. **WebView frontend** (`src/`) — a SvelteKit application running in a sandboxed WebView. It renders the UI and handles user interaction, but cannot access the file system directly.

They communicate via **Tauri IPC** (inter-process communication): the frontend calls named commands, and the backend executes them and returns results.

### Adding a New Feature: Follow an Existing Command

Use the existing `render_page` command as a working example of the path through the app:

1. `src-tauri/src/commands/render.rs` resolves the open document with `get_open_document` and calls `state.engine` directly. `AppState.engine` is a PDFium worker client, not a mutex to lock. The command returns a `PageRender` or an `AppError`.
2. `src-tauri/src/lib.rs` registers the command with `tauri::generate_handler!`.
3. `src/lib/api/contracts/commands/pdf.ts` defines its IPC arguments and result. The PDF command schemas under `src/lib/api/core/runtime-contracts/validation/command-schemas/` validate the boundary, and `src/lib/api/pdf/client.ts` exposes `renderPage` through `createCommandHandler`.
4. Frontend code can import `renderPage` from `$lib/api/pdf/index.js`; it supplies the document ID, zero-based page index and DPI.

For a new command, update the relevant command list, DTOs and runtime schemas, register the Rust handler, and add tests for the producer and consumer boundaries. See [Contract Governance](README.md#contract-governance) for the shared interface rules.

### Where to Add Things

| What you want to add | Where to put it |
|---|---|
| A new PDF operation (render, edit, export, search) | `src-tauri/src/commands/` + `src-tauri/src/pdf_engine/` |
| A new annotation type | `src-tauri/src/commands/annotate.rs` + `src-tauri/src/storage/annotations.rs` |
| A new user preference | `src-tauri/src/commands/settings.rs` + `src-tauri/src/storage/settings.rs` + `src/lib/api/settings/` |
| A new toolbar button or action | `src/lib/components/Toolbar.svelte` |
| A new sidebar panel | `src/lib/components/sidebar/` |
| A new modal dialog | `src/lib/components/` and `src/routes/+page.svelte` modal wiring |
| A new translation string | `src/lib/i18n/*.json` and `src/lib/i18n/contracts/schema.ts` |
| A new reusable UI primitive | `src/lib/components/` |

---

## Testing

### Running Tests

```bash
# Run Rust unit and integration tests from the repository root
cargo test --manifest-path src-tauri/Cargo.toml

# Run a specific existing Rust test
cargo test --manifest-path src-tauri/Cargo.toml interrupted_stroke_migration_rolls_back_and_retries

# Run frontend unit tests once and type-check the frontend
npm test -- --run
npm run check

# Install Chromium once, then run browser tests (see README for Linux dependencies)
npx playwright install chromium
npm run test:e2e
npm run test:e2e:production

# Run native PDF command smoke tests after installing PDFium
npm run test:e2e:native
```

The native suite tests recognition, text export and searchable PDF copies when
Tesseract and its English language data are installed. Ubuntu CI requires
this case. To require it locally, set `NINEHUNDREDPDF_REQUIRE_ENGLISH_OCR=1`
before running the native suite. Linux CI also installs Swedish for
archival OCR. Set `NINEHUNDREDPDF_REQUIRE_SWEDISH_OCR=1` to require both
languages. Other environments can exercise the unavailable-engine path
without installing Tesseract.

The object editor sends `apply_direct_object_edits` one pending change per
object. Test fresh and stale selections and make sure a failed change
leaves no partial copy. Use the independent Poppler check below to verify
the final text and geometry across pages. Keep the frontend and native
command revisions in sync.

For inspection, edits and new objects, measure in points from the
lower left of the displayed crop. At 90° and 270° the displayed width and
height swap. Pass these bounds through the UI unchanged. The native suite
uses synthetic pages at all four orientations. Check the rendered image
orientation, rectangle edges and neighboring text after reopening each copy.
Use the insertion fixture to check upright glyphs, link targets and removal
of selected links without losing existing annotations.
For flattened marks, compare the preview with the saved position. Check
the orientation of each image corner, translucent initials, stamp borders,
watermarks and ink. The untouched page must still render identically.

With English OCR enabled, add `NINEHUNDREDPDF_CHECK_LARGE_OCR=1` for a
128-page synthetic scan with a different image and marker on each page.
The test reopens the copy and checks every marker in page order.
On Ubuntu with systemd, cgroup v2, jq and the CI dependencies, run
`bash scripts/qa/measure-ocr.sh` from the repository root. It uses sudo to
launch the compiled test as the invoking user in a separate service with
two CPUs worth of runtime, a 4 GiB limit, no swap and a private network.
The peak includes fixture generation, OCR subprocesses and readback.
This is a virtual limit. Testing on older physical hardware remains open.

The mixed fixture also exercises combined English and Swedish recognition
when both language models are installed. The independent Poppler check
compares rendered pages, text positions and page geometry before and after OCR.
The mixed-page fixture combines selectable headers and footers with scans
at four rotations. A second export must retain one searchable copy of each
word, including on the page omitted from the first selection.

Set `NINEHUNDREDPDF_TEST_FONT` to an embeddable DejaVu Sans TrueType file
to run the Unicode text-box and replacement round trips. Poppler checks
single and queued replacements for positioning, text, color, unchanged
neighbors and embedded fonts. Set `NINEHUNDREDPDF_TEST_BENGALI`
and `NINEHUNDREDPDF_TEST_ETHIOPIC` to the regular static TrueType files for
Noto Sans Bengali and Noto Sans Ethiopic to exercise those scripts. Ubuntu
CI uses Fontconfig to select the fonts from `fonts-dejavu-core` and
`fonts-noto-core`. The tests verify visible text and extraction after reopening.

### Independent PDF checks

Ubuntu CI installs Poppler and runs the native test suite with an independent reader. To repeat it on Linux or macOS with Python 3, Poppler command-line tools and English Tesseract data installed, run the following from the repository root.

```bash
NINEHUNDREDPDF_REQUIRE_ENGLISH_OCR=1 NINEHUNDREDPDF_CHECK_OUTPUTS=1 npm run test:e2e:native
```

The test checks every page of the office workflow, cropped page boxes, a saved highlight and pen stroke, a rotated filled form and redacted copies. It also runs the batch executable on generated PDFs and checks output contents, input preservation and both queue error modes. Native assertions verify Arabic and Japanese form values. The independent appearance check uses accented Latin text with the fixture's standard font.

The independent checker opens the DOCX package and reads its XML.
Check every member of the default export for hidden test text. Verify
that opting in restores the OCR layer and still excludes out-of-crop text.
Ubuntu CI also requires LibreOffice Writer. It opens the exported file,
renders it and saves a Writer copy. The test edits a paragraph there and
renders again. Poppler checks the page order, accents, changed paragraph
and blank middle page. The layout tests check that two columns read in
sequence and that editing one table cell leaves the other values intact.
For the illustrated sample, verify that each inline picture has an internal
relationship to a new PNG. Check color, orientation and reading order after
a Writer round trip and a cell edit. Cropped and overlapping artwork must
stay out of the package.

Use the rotated sample to check these cases at all four quarter turns
with an offset crop. Verify the four corners of each picture, column
order, and the edited table values in Writer. Sideways text should
still export as paragraphs.

Set `NINEHUNDREDPDF_REQUIRE_DOCX_READER=1` with the
native command above to require this locally. The check looks for
`libreoffice` or `soffice` on the executable search path.

Ubuntu CI also installs LibreOffice Calc and sets
`NINEHUNDREDPDF_REQUIRE_CALC_READER=1` for the native tests. To repeat the
workbook check locally, enable this flag alongside the English OCR and
output checks above. Use synthetic invoices and confirm that the exported
sheets open, a single cell can be edited and the other values stay intact
after saving and reopening. Include leading zeros and formula-like text.

The selectable PDF/A fixtures use regular Helvetica, Courier and
Times-Roman, plus separate Helvetica-Bold and Times-Bold headings above
regular text. Use standard Type 1 fonts with explicit WinAnsi encoding.
With OCR off, check accented words, exact amounts and selection positions
after reopening at all four rotations. Compare the selectable copy with
the image-only rendering in PDFium and Poppler and require veraPDF
validation before saving.

The desktop CI matrix also requires a JDK (17 or newer), [veraPDF](docs/PDFA.md) and the [signature checker libraries](docs/SIGNATURES.md). Set `JAVA_HOME` to the JDK and use a disposable directory outside the checkout. The helpers also accept `--from-file` for veraPDF and `--from-dir` for the signature checker. On Linux or macOS run these commands from the project root.

```sh
validator_dir="$(mktemp -d)"
python3 scripts/qa/prepare_verapdf.py --output-dir "$validator_dir"
python3 scripts/qa/prepare_signature_checker.py --output-dir "$validator_dir"
NINEHUNDREDPDF_SIGNATURE_DIR="$validator_dir" NINEHUNDREDPDF_REQUIRE_SIGNATURES=1 \
NINEHUNDREDPDF_VERAPDF_JAR="$validator_dir/cli-1.30.4.jar" NINEHUNDREDPDF_REQUIRE_PDFA=1 \
NINEHUNDREDPDF_REQUIRE_ENGLISH_OCR=1 NINEHUNDREDPDF_REQUIRE_SWEDISH_OCR=1 \
NINEHUNDREDPDF_CHECK_OUTPUTS=1 npm run test:e2e:native
```

Install Poppler and Tesseract with English and Swedish data for this command. On Ubuntu the model packages are `tesseract-ocr-eng` and `tesseract-ocr-swe`. Verify English, Swedish and bilingual archival copies after reopening and check that a missing model leaves no output. The fixtures check a noncompliant source and all three validated copy modes. Poppler compares the rendered pages and verifies word positions on a rotated scan and a digital document. For original text, check punctuation, accents, identifiers, amounts and line order with OCR disabled. Invisible and cropped-out words must stay out of the copy. Test the UI with synthetic documents and keep validator reports private.

Signature tests generate disposable credentials in memory and exercise signed, changed and expired examples, later revisions and local certificate fingerprint comparisons. With output checks enabled, Poppler's `pdfsig` checks the whole clean copy without certificate validation. Compare the reordered pages and annotated artwork with the original. Do not commit keys, certificates, personal documents or verifier output.

Both Playwright suites use a simulated desktop bridge. The print tests write PDFs through Chromium, then use Poppler to render all 112 sheets and a five-page selection and read text from rotated forms. They never submit a printer job. Install `pdfinfo`, `pdftoppm` and `pdftotext` locally for these checks. Ubuntu CI requires the tools.

See the [constrained viewer test](docs/RELEASE.md#constrained-viewer-test) for offline desktop performance testing.

### Desktop PDF Workflow Gate

Changes that touch native PDF commands, Tauri IPC contracts, or workflow wiring
must pass the desktop workflow gate before review. Run these commands from the
repository root after `npm ci` and `npm run pdfium:install`:

```bash
npm run check
npm run lint:eslint
npm test -- --run
npm run guardrails
npm run build
npm run guardrails:bundle:ci
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo test --manifest-path src-tauri/Cargo.toml --lib --bins
npm run test:e2e:native
cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings
```

This gate keeps the frontend command contracts, production bundle, Rust command
preflight checks, and native PDF command tests moving together. For release or
installer changes, also run `npm run tauri:build` and open the generated desktop
bundle for a manual PDF open/edit/export smoke test on the target platform.

### Writing Rust Tests

Add unit tests in a `#[cfg(test)]` module near the code they exercise. For an existing database migration example, see `src-tauri/src/storage/db.rs`: its tests use an in-memory SQLite connection or a temporary app directory and clean up test files. Use synthetic documents and data in fixtures.

### What Needs Tests

When adding new code, write tests for:
- Any function that transforms or processes data
- Error cases (what happens with an invalid input?)
- Database operations (can you save and retrieve correctly?)
- The boundaries of the PDFium integration (invalid page index, null document, etc.)

You do not need to test Tauri's IPC mechanism itself — that is Tauri's responsibility. Focus on your logic.

---

## Good First Issues

**What makes a good first issue?**

A good first issue:
- Is clearly described with enough context to understand the problem
- Has a limited scope — you can fix it by changing a small area of the codebase
- Does not require deep knowledge of the whole system
- Has been confirmed as a real bug or accepted feature request by a maintainer

**Where to find them:**

Look for the [`good first issue`](https://github.com/900Labs/900pdf/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22) label on the issue tracker.

**Claiming an issue:**

Leave a comment on the issue saying you would like to work on it. A maintainer will assign it to you. This prevents two people from working on the same thing at the same time.

**Do not be afraid to ask:**

If an issue is confusing, ask for clarification in the issue comments. That is what they are for.

---

Thank you for being here. Whatever you contribute, you are helping build tools that matter.

— The 900PDF maintainers
