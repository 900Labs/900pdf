# Post-MVP Sprint Ledger

This ledger records implementation, review and verification of the
[post-MVP plan](POST_MVP_PLAN.md). Test results refer to the sprint under
which they are recorded.

The commit IDs, pull requests, issues and CI runs in this ledger belong to
the private development repository that preceded this source snapshot.

## Progress Formula

- Implementation sprint denominator is 12.
- Planning, benchmark research, branch administration, and release chores do not
  count toward product completion.
- Progress after sprint `N` is `N / 12`.

## Verification

Run the verification commands from the repository root. If the system temp
volume is full and the checkout has space, run `mkdir -p .tmp` and prefix the
test command with `TMPDIR="$PWD/.tmp"`.

## Sprint Records

### Planning Checkpoint: Post-MVP Plan

- Status: complete
- Scope: persist benchmarked post-MVP plan and sprint ledger.
- Verification: `npm run lint:format`.
- Completion percentage: 0 / 12 = 0%.

### Sprint 1: Text Selection and Annotation Workflow

- Status: complete; merged to `main` in PR #36
- Scope:
  - text selection/copy behavior
  - text-selection-based highlights
  - annotation undo/redo
  - continuous annotation tools
  - viewer-level delete/backspace
- Implementation output:
  - added highlight geometry helpers and tests
  - wired text-layer-aware highlight bounds into the annotation layer
  - added annotation create/update/delete undo and redo
  - added batch create history so multi-line highlights undo as one user action
  - added delete deduplication for concurrent key handlers
  - kept continuous tools active after creating annotations
- Reviewer pass 1:
  - requested fix for Delete/Backspace propagation from SVG to viewer shell
  - requested improvement for multi-line highlight undo grouping
- Review fixes:
  - stopped propagation in SVG Delete/Backspace handler
  - added `createAnnotations(...)` and `createBatch` history support
  - added focused tests for batch undo/redo and duplicate delete dedupe
- Reviewer pass 2:
  - no findings
  - approved Sprint 1 for integration verification
- Integration fixes:
  - replaced the continuous-tool `Set` with an immutable tuple lookup so the
    Sprint 1 helper passes the repository Svelte reactivity lint gate
  - normalized release-workflow guardrail line endings before exact workflow
    checks so Windows CI does not fail on CRLF checkout text
  - added bundled PDFium installation to CI before Rust checks so `cargo test`
    can run the native PDF smoke fixture on clean GitHub runners
- Required gates:
  - `npm run check`
  - focused annotation/viewer tests
  - full `npm run test -- --run` before PR if changed surface is broad
- Gates already run:
  - `git fetch --prune origin`: passed; branch remained at upstream parity
    `0 0`
  - `git diff --check`: passed
  - `npm run lint:format`: passed
  - `npm run lint`: passed
  - `npm run check`: passed
  - `npm run test -- --run src/lib/components/viewer/highlight-geometry.test.ts src/lib/stores/annotations/index.test.ts src/lib/stores/annotations/annotationToolStore.test.ts`: passed, 17 tests
  - `npm run test -- --run`: passed, 98 files and 353 tests
  - `npm run build`: passed
  - `npm run guardrails`: passed
  - `cargo fmt --manifest-path src-tauri/Cargo.toml --check`: passed
  - `cargo check --manifest-path src-tauri/Cargo.toml`: passed with vendored
    `tao` warnings only
  - `cargo test --manifest-path src-tauri/Cargo.toml --test native_pdf_smoke -- --test-threads=1`: passed, 1 test
  - `PLAYWRIGHT_PORT=5174 npm run test:e2e`: passed with local server
    permission; 1 Chromium app-shell test passed and the native PDF browser
    test remained skipped as configured
- Remote CI:
  - PR #36 first run failed on Windows in the release guardrail block before
    TypeScript. The follow-up normalized CRLF in the release guardrail script.
  - PR #36 second run passed macOS but failed Ubuntu `cargo test` because
    clean CI runners lacked `libpdfium.so`. The CI workflow now installs PDFium
    before Rust checks.
  - PR #36 third run passed macOS and Ubuntu, including native PDF smoke tests,
    but Windows failed while launching `native_pdf_smoke.exe` with
    `STATUS_ENTRYPOINT_NOT_FOUND` before the Rust test harness started. At
    that point Windows ran unit and binary tests while macOS and Ubuntu also
    ran native PDF smoke tests.
- Completion percentage when done: 1 / 12 = 8.3%.

### Sprint 2: Page Workspace Completion

- Status: complete; merged to `main` in PR #37
- Started from latest main commit `2e773c3` per sprint handoff.
- Scope:
  - selected-page extraction and duplication
  - blank page insertion
  - insert/replace pages from another PDF
  - crop selected pages by margins
  - print options flow with page ranges and fit/scale state
- Implementation output:
  - extended TypeScript command contracts, runtime validators, and PDF API client
  - added Rust edit commands and registration for extract, duplicate, insert blank,
    insert PDF pages, replace pages from PDF, and crop pages
  - added a page-sequence lopdf writer for mixed current/imported/blank pages
  - ensured repeated source pages are written as distinct page objects in output
  - expanded `PageReorder.svelte` into the page organizer action surface
  - replaced one-click toolbar print with a print options modal
  - added focused API/schema/action tests and native PDF reopen smoke coverage
- Integration fixes:
  - formatted Svelte files and fixed strict all-targets Rust clippy issues
  - blocked original-order page mutations after a drag-reorder until the reorder
    is applied, while leaving extraction available for visible selected pages
  - rejected non-contiguous replace selections in both the page-organizer UI and
    Rust validation helper
  - made print fit modes map to actual print state and CSS scaling instead of
    exposing inert options
  - added a print-prepare handshake so the toolbar waits for the virtualized
    viewer to render requested offscreen pages before invoking browser print
- Reviewer pass 1:
  - found that page actions after drag-reorder discarded the visible workspace
    order
  - found that replace silently collapsed non-contiguous selected targets
  - found that print fit options were mostly no-ops
- Reviewer pass 2:
  - confirmed the first three fixes were present
  - found that all/ranged print could still include virtualized skeleton pages
    for offscreen pages
- Final review:
  - rechecked the settled diff across page-order mutations, replacement
    validation, virtualized print preparation, and native edit commands
  - found no new blocker after the print-prepare fix and final gate reruns
- Gates run:
  - `git diff --check`: passed
  - `npm run lint:format`: passed
  - `npm run lint`: passed
  - `npm run check`: passed, 0 errors and 0 warnings
  - `npm test -- --run src/lib/components/PageReorder.test.ts src/lib/components/toolbar/actions.test.ts src/lib/api/pdf/client.test.ts src/lib/api/core/runtime-contracts/validation/command-schemas/pdf.test.ts src/lib/api/contracts/commands/contracts.test.ts`: passed, 5 files and 22 tests
  - `npm run test -- --run`: passed, 99 files and 360 tests
  - `npm run guardrails`: passed
  - `npm run build`: passed
  - `npm run guardrails:bundle`: passed, total build size 401.2 KiB,
    JavaScript 340.8 KiB, largest chunk 182.9 KiB, CSS 53.2 KiB, HTML 7.3 KiB
  - `cargo fmt --manifest-path src-tauri/Cargo.toml --check`: passed
  - `cargo test --manifest-path src-tauri/Cargo.toml --lib --bins`: passed, 35 lib tests and 0 bin tests
  - `cargo test --manifest-path src-tauri/Cargo.toml --lib commands::edit::tests`: passed, 6 tests
  - `cargo clippy --manifest-path src-tauri/Cargo.toml -- -D warnings`: passed
  - `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`: passed
  - `cargo test --manifest-path src-tauri/Cargo.toml --test native_pdf_smoke native_pdf_command_smoke_opens_renders_searches_and_exports_real_pdf -- --test-threads=1`: passed, 1 test; vendored `tao` warnings only
  - `PLAYWRIGHT_PORT=5174 npm run test:e2e`: passed, 1 Chromium app-shell test and 1 configured skip
- Known follow-up:
  - source-page import controls use pragmatic dialogs/prompts for this sprint; a
    richer in-app source page picker would improve polish later.
- Remote CI:
  - PR #37 passed macOS, Ubuntu, and Windows checks in run `28614776538`.
  - Squash merge landed on `main` as `e3a60e1`:
    `Post-MVP Sprint 2: complete page workspace`.
- Completion percentage when done: 2 / 12 = 16.7%.

### Sprint 3: Forms Fill and Save

- Status: complete; merged to `main` in PR #38
- Started from latest `main` commit `e3a60e1` after `git fetch --prune origin`;
  refreshed `origin/main` had no commits ahead of the branch.
- Scope:
  - AcroForm field detection and typed command contracts
  - viewer/page overlay controls for text, checkbox, radio, and choice fields
  - Forms sidebar tab with field list, validation, reset, and Save Filled Copy
  - filled-copy save path using local PDF object updates
  - native smoke fixture for parse, fill, save, reopen, and value verification
- Implementation output:
  - added `get_form_fields` and `save_filled_form` Tauri commands backed by
    `lopdf` AcroForm traversal and object updates
  - registered new commands through the TypeScript API contracts, runtime
    validators, PDF API client, and Tauri handler table
  - added a synchronized form store bound to the active document session
  - added `FormLayer.svelte` for positioned page controls using PDF-space widget
    rectangles and page dimensions
  - added a Forms sidebar tab with validation summary, field jump controls,
    reset, and filled-copy save
  - localized new forms labels across all shipped locale catalogs
  - expanded native PDF smoke coverage with a hand-written AcroForm fixture
- Integration fixes:
  - replaced a plain derived `Map` with `SvelteMap` to satisfy Svelte
    reactivity lint rules
  - removed unsupported `aria-invalid` from radio inputs while preserving
    invalid styling
  - promoted saved draft values into form field state after a successful save so
    the UI does not snap back to original PDF values
  - added a real-page integration assertion for the new Forms tab in the sidebar
- Gates run:
  - `git fetch --prune origin`: passed; branch base remained current with
    `origin/main`
  - `git diff --check`: passed
  - `npm run lint:format`: passed
  - `npm run lint`: passed
  - `npm run check`: passed, 0 errors and 0 warnings
  - `npm run test -- --run src/lib/api/pdf/client.test.ts src/lib/api/core/runtime-contracts/validation/command-schemas/pdf.test.ts src/lib/stores/app.test.ts src/lib/stores/forms/index.test.ts src/lib/stores/forms/document-sync.test.ts`: passed, 5 files and 11 tests
  - `npm run test -- --run src/routes/page.real.integration.test.ts`: passed, 1
    test
  - `npm run test -- --run`: passed, 101 files and 366 tests
  - `npm run guardrails`: passed
  - `npm run build`: passed
  - `npm run guardrails:bundle`: passed, total build size 424.2 KiB, JavaScript
    360.9 KiB, largest chunk 200.0 KiB, CSS 56.0 KiB, HTML 7.3 KiB
  - `cargo fmt --manifest-path src-tauri/Cargo.toml --check`: passed
  - `cargo check --manifest-path src-tauri/Cargo.toml`: passed with vendored
    `tao` warnings only
  - `cargo test --manifest-path src-tauri/Cargo.toml --lib --bins`: passed, 37
    lib tests and 0 bin tests
  - `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`: passed
  - `cargo test --manifest-path src-tauri/Cargo.toml --test native_pdf_smoke -- --test-threads=1`: passed, 1 test; vendored `tao` warnings only
  - `PLAYWRIGHT_PORT=5174 npm run test:e2e`: passed with local server
    permission after sandbox `EPERM`; 1 Chromium app-shell test passed and 1
    configured native browser test remained skipped
- Known follow-up:
  - Field appearance generation relies on `/NeedAppearances true`; a later
    flattening sprint should add embedded appearance streams or flatten filled
    fields into page content.
  - Complex XFA forms remain out of scope for this AcroForm sprint.
- Remote CI:
  - PR #38 run `28616919371` passed macOS in 1m58s, Ubuntu in 3m58s, and
    Windows in 8m11s.
- Completion percentage when done: 3 / 12 = 25.0%.

### Sprint 4: Signatures, Stamps, and Flattening

- Status: complete; merged to `main` in PR #39.
- Scope:
  - saved local signature and initials library
  - signature text/image placement, reuse, resize, delete, and flatten export
  - stamps and watermarks represented as local annotations until export
  - header/footer, page numbers, and Bates numbering
  - flatten selected/all/no regular annotations plus signature placements into a
    saved PDF copy
- Implementation output:
  - hardened native `flatten_pdf` validation for request size, colors, text
    lengths, page indices, page-box bounds, Bates options, and image size
  - aligned flatten drawing with page CropBox/MediaBox coordinates while keeping
    the frontend annotation model in PDF-space page coordinates
  - applied opacity through PDF ExtGState resources for fills, strokes, stamps,
    arrows, ellipses, text, and image placements
  - fixed oval/circle annotation flattening to preserve the viewer's translucent
    fill plus stroked outline instead of exporting outline-only circles
  - aligned text preview/export fonts to PDF base fonts: Times Italic for text
    signatures/initials, Helvetica Bold for stamps/watermarks, and Helvetica for
    headers, footers, Bates, and normal text
  - made page resource insertion collision-safe so source PDFs that already use
    `F900PDF...`, `GS900PDF...`, or `Im900PDF...` names keep their original
    resources and flattened content gets a suffixed resource name
  - initially restricted flattening to unrotated pages. Later work added
    support for all four rotations using the displayed crop.
  - changed text-note annotation flattening to export the compact note icon
    shown in the viewer instead of flattening the selected popup text into a
    full annotation-sized rectangle
  - aligned signature/initials preview opacity with native full-opacity export
    while keeping stamp and watermark opacity defaults unchanged
  - changed freehand annotation flattening to export the viewer's dashed 1.5pt
    rectangle at 0.5 opacity instead of a solid rectangle
  - fixed annotation resize handles so north handles no longer also move the
    south edge, and assigned explicit cursor classes instead of brittle SVG
    `nth-of-type` selectors
  - fixed resize clamping so dragging a handle past the page boundary clamps the
    dragged edge rather than sliding the opposite edge
  - preserved signature image aspect ratio and PNG alpha through soft masks
    instead of stretching or blending transparent pixels against white
  - kept signatures, initials, stamps, and watermarks as encoded `Stamp`
    annotations so existing select/move/resize/delete behavior works
  - added signing workflow coverage for saving presets, placing signatures,
    configuring header/footer/page numbers/Bates, and calling `flattenPdf`
  - expanded native smoke coverage to flatten a text signature, transparent
    image initials, a stamp, header/footer, page number, and Bates label, then
    reopen/render/search the saved output
- Gates run:
  - `npm run check`: passed, 0 errors and 0 warnings
  - `npm run test -- --run src/lib/signatures/flattening.test.ts src/lib/signatures/local-library.test.ts src/lib/api/pdf/client.test.ts src/lib/components/Toolbar.test.ts`:
    passed, 4 files and 7 tests
  - `cargo fmt --manifest-path src-tauri/Cargo.toml`: passed
  - `cargo test --manifest-path src-tauri/Cargo.toml signatures -- --test-threads=1`:
    passed, 15 signature tests after reviewer fixes; vendored `tao` warnings
    only
  - `cargo test --manifest-path src-tauri/Cargo.toml --test native_pdf_smoke -- --test-threads=1`:
    passed, 1 test; vendored `tao` warnings only
- Reviewer findings addressed:
  - first reviewer rejected the patch for text font visual parity, rotated-page
    handling, and fixed resource-name collisions
  - second reviewer rejected the patch for text-note visual parity
  - final reviewer rejected the patch for signature/initials opacity parity and
    freehand annotation visual parity
  - follow-up reviewer rejected the patch for resize-handle geometry/cursor
    regressions
  - narrow reviewer rejected the patch for resize edge clamping that moved the
    opposite edge when dragging past page boundaries
  - fixes added native/unit coverage for PDF base-font selection, resource
    collision preservation, rotated-page rejection, and compact text-note icon
    flattening, plus freehand dashed-box flattening
- Remote CI:
  - PR #39 run `28622351973` passed macOS in 3m04s, Ubuntu in 4m22s, and
    Windows in 7m47s.
  - Squash merge landed on `main` as `c2f6ae7`:
    `Post-MVP Sprint 4: add signatures and flatten export`.
- Completion percentage when done: 4 / 12 = 33.3%.

### Sprint 5: Redaction and Document Security

- Status: complete; merged to `main` in PR #40.
- Review notes:
  - The initial review found a CropBox redaction-alignment blocker.
  - Follow-up review confirmed the CropBox fix and found no remaining blocker.
- Started from `main` commit `c2f6ae7`.
- Scope:
  - redaction annotation marks and Protect menu actions
  - search-and-mark redactions for exact text, email, phone-like, and custom
    regex patterns
  - irreversible redaction export that removes selectable/searchable content
  - metadata inspect, Info dictionary update, and metadata/XMP scrub
  - password/security command boundaries without claiming unsupported encryption
- Implementation output:
  - added `Redaction` as a first-class annotation type across Rust storage,
    TypeScript contracts, runtime validators, sidebar labels, annotation tool
    mapping, and the viewer annotation layer
  - added native `protect` commands for `apply_redactions`,
    `search_redaction_targets`, `inspect_document_metadata`,
    `update_document_metadata`, `scrub_document_metadata`, and explicit
    unsupported password/security operations
  - implemented secure redaction export by rasterizing redacted pages, burning
    black rectangles into the bitmap, replacing original page contents/resources,
    and scrubbing metadata in the saved copy
  - mapped replacement raster content to the page box origin so non-zero CropBox
    pages do not shift or expose sensitive pixels
  - added regex-backed redaction searches with pattern validation and bounded
    regex size
  - excluded `Redaction` annotations from regular signature/annotation
    flattening so a normal flatten export cannot turn a redaction mark into a
    cosmetic overlay
  - kept password protection and permission changes honest: current `lopdf`
    stack can decrypt/remove existing encryption in limited cases but does not
    provide an encryption writer, so the product surfaces unsupported output
    instead of a placebo
- Reviewer findings addressed:
  - first reviewer rejected the patch because redacted image replacement was
    drawn at `0 0` for pages with non-zero CropBox origins
  - the fix placed the replacement image at the page box `left`/`bottom`
    origin and added unit and native smoke coverage for non-zero CropBox
    redaction
  - narrow reviewer confirmed the CropBox issue was fixed
- Gates run:
  - `git diff --check`: passed
  - `npm run lint:format`: passed
  - `npm run lint`: passed
  - `npm run check`: passed, 0 errors and 0 warnings
  - `npm run test -- --run src/lib/components/Toolbar.test.ts src/lib/api/pdf/client.test.ts src/lib/api/core/runtime-contracts/validation/command-schemas/pdf.test.ts`:
    passed, 3 files and 8 tests
  - `npm run test -- --run`: passed, 104 files and 373 tests
  - `npm run guardrails`: passed, including Rust runtime dependency budget
    14/14 with `regex` allowlisted for bounded redaction search
  - `npm run build`: passed
  - `npm run guardrails:bundle`: passed, total build size 455.1 KiB,
    JavaScript 389.2 KiB, largest chunk 227.9 KiB, CSS 58.6 KiB, HTML 7.3 KiB
  - `cargo fmt --manifest-path src-tauri/Cargo.toml --check`: passed
  - `cargo check --manifest-path src-tauri/Cargo.toml`: passed with vendored
    `tao` warnings only
  - `cargo test --manifest-path src-tauri/Cargo.toml protect -- --test-threads=1`:
    passed, 3 protect tests
  - `cargo test --manifest-path src-tauri/Cargo.toml --lib --bins`: passed,
    55 lib tests and 0 bin tests
  - `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`:
    passed with vendored `tao` warnings only
  - `cargo test --manifest-path src-tauri/Cargo.toml --test native_pdf_smoke native_pdf_command_smoke_opens_renders_searches_and_exports_real_pdf -- --test-threads=1`:
    passed, including redacted output reopen/search/text/raw-byte checks and
    visible redaction pixel checks for regular and non-zero CropBox pages
  - `PLAYWRIGHT_PORT=5174 npm run test:e2e`: passed with local server
    permission; 1 Chromium app-shell test passed and the native PDF browser
    test remained skipped as configured
- Known follow-up:
  - Protect menu uses prompts/alerts for search and metadata workflows; a later
    polish sprint should replace these with dedicated panels.
  - Real password encryption and permission writing require a writer-capable PDF
    security implementation before the UI can claim support.
- Remote CI:
  - PR #40 run `28624586197` passed macOS in 3m42s, Ubuntu in 4m54s, and
    Windows in 11m15s.
  - Squash merge landed on `main` as `4401c25`:
    `Post-MVP Sprint 5: add redaction security`.
- Completion percentage when done: 5 / 12 = 41.7%.

### Sprint 6: OCR and Scanned PDF Support

- Status: complete; merged to `main` in PR #41.
- Review notes:
  - Review found that the new OCR module was untracked and that the app could
    report OCR support when Tesseract's tessdata was missing or broken.
- Started from `main` commit `4401c25`.
- Benchmark inputs:
  - Acrobat treats scanned-document OCR as a first-class workflow alongside
    scan enhancement, text recognition, and scanned-document editing.
  - PDFgear exposes free OCR for scanned PDFs, multi-language text extraction,
    and acknowledges direct searchable/editable scanned-PDF output as a
    separate capability.
  - ABBYY FineReader positions OCR as a conversion and review workflow with
    one-click text/table extraction, OCR result correction, and visual-quality
    improvement.
  - Tesseract and OCRmyPDF are the practical offline references: Tesseract
    provides the local recognition engine and OCRmyPDF demonstrates the
    searchable-PDF pipeline shape plus performance safeguards.
- Scope:
  - optional local Tesseract CLI detection with version and language reporting
  - scanned/low-selectable-text page analysis
  - OCR current page to text with language, page-segmentation mode, and DPI
    controls
  - full-document or selected-page OCR text export
  - explicit searchable-OCR-PDF unsupported boundary until a safe text-layer PDF
    writer exists
  - OCR menu surface in the app toolbar
- Implementation output:
  - added native `ocr` commands for OCR engine inspection, selectable-text page
    analysis, current-page OCR text recognition, OCR text export, and an
    explicit searchable-PDF unsupported result
  - kept OCR engine integration optional by detecting `tesseract` on `PATH`,
    reporting version/language availability, and failing clearly when the local
    engine or tessdata is unavailable
  - rendered OCR input through the existing PDF engine at bounded DPI, wrote
    short-lived PNG and Tesseract output files into app OCR cache storage,
    invoked Tesseract with a timeout, and parsed TSV word boxes/confidence when
    available
  - added strict native validation for language codes, page segmentation modes,
    DPI, text thresholds, page ranges, and output paths before invoking OCR or
    writing files
  - requires Tesseract language listing to return at least one tessdata language
    before OCR is marked supported
  - extended the typed API command map, runtime contract schemas, PDF client,
    and module exports for OCR commands and result shapes
  - added an OCR toolbar menu with engine availability, scanned-page analysis,
    current-page OCR, OCR text export, and searchable-PDF support check actions
  - updated README capability status and `LEARNINGS.md` so optional OCR and
    searchable-PDF boundaries are documented
- Reviewer findings addressed:
  - staged the new native OCR module so the commit/PR includes the module that
    command registration references
  - changed Tesseract readiness so failed or empty language listing is
    unsupported, with user-facing tessdata repair guidance
  - updated the OCR availability menu alert to include any supported-state note
    if future partial-ready states need to surface one
  - added fake-Tesseract unit coverage for successful text/TSV output-file
    handling and cleanup without requiring a real engine install
- Gates run:
  - `git diff --check`: passed
  - `npm run lint:format`: passed
  - `npm run lint`: passed
  - `npm run check`: passed, 0 errors and 0 warnings
  - `npm run test -- --run src/lib/api/pdf/client.test.ts src/lib/api/pdf-modules.test.ts src/lib/api/core/runtime-contracts/validation/command-schemas/pdf.test.ts`:
    passed, 3 files and 9 tests
  - `npm run test -- --run`: passed, 104 files and 374 tests
  - `npm run guardrails`: passed, including Rust runtime dependency budget
    14/14 with no new OCR runtime dependency
  - `npm run build`: passed
  - `npm run guardrails:bundle`: passed, total build size 461.6 KiB,
    JavaScript 395.7 KiB, largest chunk 234.5 KiB, CSS 58.6 KiB, HTML 7.3 KiB
  - `cargo fmt --manifest-path src-tauri/Cargo.toml --check`: passed
  - `cargo check --manifest-path src-tauri/Cargo.toml`: passed with vendored
    `tao` warnings only
  - `cargo test --manifest-path src-tauri/Cargo.toml ocr -- --test-threads=1`:
    passed, 8 OCR tests
  - `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`:
    passed with vendored `tao` warnings only
  - `cargo test --manifest-path src-tauri/Cargo.toml --test native_pdf_smoke native_pdf_command_smoke_opens_renders_searches_and_exports_real_pdf -- --test-threads=1`:
    passed in 3.68s, including OCR availability, zero-selectable-text analysis,
    searchable-PDF unsupported boundary, and missing-engine error handling
  - Local `tesseract` check: `which tesseract` returned not found, so OCR text
    recognition with an installed engine is not covered on this machine.
- Known follow-up:
  - Package or configure a durable OCR engine/tessdata story before claiming
    built-in OCR on machines without Tesseract already installed.
  - Build a true searchable PDF writer that merges OCR text layers into the
    source PDF without leaking layout, breaking page boxes, or exceeding
    installer/runtime budgets.
  - Add image preprocessing controls such as deskew, contrast cleanup, rotation,
    and scan cropping after the engine path is stable.
- Remote CI:
  - PR #41 run `28626943760` passed macOS in 2m11s, Ubuntu in 4m10s, and
    Windows in 8m51s.
  - Squash merge landed on `main` as `498e09f`:
    `Post-MVP Sprint 6: add OCR support`.
- Completion percentage when done: 6 / 12 = 50.0%.

### Sprint 7: Conversion and Import/Export Breadth

- The team merged PR #42 and completed this sprint.
- Started from latest `main` commit `498e09f`.
- Scope:
  - PDF to DOCX, HTML, image batch, and improved TXT/RTF/XML
  - table extraction to CSV where feasible
  - image files to PDF
  - text/HTML/Markdown to PDF where feasible
  - PDF compression/optimization with clear quality controls
- Benchmark notes:
  - Acrobat, Foxit, PDFgear, and PDF Expert all treat conversion as a core PDF
    editor workflow, but high-fidelity Office reconstruction is a dedicated
    conversion-engine capability.
  - Sprint 7 should prioritize deterministic local conversions the current
    dependency budget can support, and make unsupported Office reconstruction
    explicit instead of presenting placeholder outputs as real DOCX/XLSX/PPTX.
- Review notes:
  - Table CSV export used full-document text joined with `\n\n`. The parser
    split on form feed, so it could include later-page tables in page-one
    exports or miss selected later pages.
  - Fixed by extracting table candidates with `text::extract_text()` per
    selected page, preserving real page indices; native smoke now asserts page 1
    excludes page 2 table rows and page 2 exports with page metadata `2`.
- Implementation output:
  - added local native conversion/export commands for full/selected page image
    batches, best-effort selectable-text table CSV extraction, PNG/JPEG images
    to simple PDFs, TXT/Markdown/HTML files to simple text PDFs, lossless PDF
    optimization copies, and an explicit unsupported PDF-to-DOCX result
  - kept all new workflows local/offline and dependency-light by using existing
    PDFium rendering plus `lopdf`, `image`, and `regex`; no new runtime
    conversion service or heavy Office dependency was introduced
  - wired conversion commands through typed TypeScript command contracts,
    runtime validators, PDF client exports, and toolbar actions
  - replaced the Export menu's generic optional-backend placeholders with
    concrete local workflows: current page image, page image batch, TXT/RTF/HTML
    text/XML, CSV tables, lossless optimize, images to PDF, TXT/Markdown/HTML to
    PDF, and a DOCX unsupported boundary
  - added focused API/client/schema/domain-validator/toolbar tests plus native
    smoke coverage for image batch export, table CSV extraction, images to PDF,
    text/Markdown/HTML to PDF, lossless optimization, and unsupported DOCX
  - fixed reviewed multi-page table CSV selection so selected pages are
    extracted independently and CSV page metadata remains accurate
  - updated README capability status and `LEARNINGS.md` with conversion
    boundaries, best-effort table extraction, simple text-like PDF creation, and
    lossless optimization constraints
- Gates run:
  - `cargo test --manifest-path src-tauri/Cargo.toml export:: --lib -- --test-threads=1`:
    passed, 7 export helper tests; vendored `tao` warnings only
  - `npm run check`: passed, 0 Svelte diagnostics
  - `npx vitest run src/lib/api/pdf/client.test.ts src/lib/api/pdf-modules.test.ts src/lib/api/core/runtime-contracts/validation/command-schemas/pdf.test.ts src/lib/api/core/runtime-contracts/validation/shared/domain-validators.test.ts src/lib/components/toolbar/actions.test.ts src/lib/components/Toolbar.test.ts`:
    passed, 34 tests
  - `npm run test:e2e:native`: passed, 1 native smoke test including Sprint 7
    conversion workflows; vendored `tao` warnings only
  - `npm run lint`: passed
  - `cargo test --manifest-path src-tauri/Cargo.toml --lib -- --test-threads=1`:
    passed, 70 tests; vendored `tao` warnings only
  - `npm test -- --run`: passed, 104 files / 381 tests
  - `npm run build`: passed
  - `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`:
    passed after replacing a needless character iteration; vendored `tao`
    warnings only
- Remote CI:
  - PR #42 run `28628783399` passed macOS in 2m7s, Ubuntu in 5m42s, and
    Windows in 7m44s.
  - Squash merge landed on `main` as `3617428`:
    `Post-MVP Sprint 7: add conversion workflows`.
- Completion percentage when accepted: 7 / 12 = 58.3%.

### Sprint 8: Direct Content Editing and Objects

- Status at handoff: local verification complete. PR checks and merge were pending.
- Started from latest `main` commit `3617428`.
- Scope:
  - add text boxes as real PDF content overlays
  - insert PNG/JPEG images as page XObject resources
  - add basic shape objects as flattened content
  - add link annotations and delete matching link annotations by bounds/URL
  - inspect simple direct page objects
  - keep arbitrary existing text replacement explicitly unsupported
  - inspector for fonts, colors, and object bounds
- Design constraints:
  - keep the feature honest and practical; no full Word-like text reflow claims
  - prefer deterministic overlay/object operations that persist into the PDF
    content stream and can be verified by external readers
  - expose constrained or unsupported paths explicitly instead of silently
    producing misleading outputs
- Review notes:
  - The writer could overwrite unrelated output PDFs. Link-only edits were
    allowed on rotated pages, and text boxes accepted characters the base PDF
    font could not reliably display.
  - Fixed by rejecting any existing output path for direct edits, applying the
    rotated-page rejection to link add/delete operations too, and enforcing
    ASCII-only direct text at both native and toolbar boundaries until embedded
    font support exists.
- Implementation output:
  - hardened `apply_direct_content_edits` for additive text boxes, image XObject
    placement, rectangle/ellipse/line shapes, link annotation add/delete, and a
    direct-page object inspector
  - made direct-edit output strictly new-file only, rejecting both the open
    source path and unrelated existing output paths to avoid accidental
    clobbering
  - kept `replace_direct_text` as an explicit unsupported result because safe
    arbitrary PDF text replacement requires parsing and rewriting original text
    operators
  - limited direct text boxes to ASCII for the current base-font path, with
    Unicode/embedded-font support left as future work
  - fixed link URI persistence by writing `/URI` as a literal PDF string rather
    than a PDF name, so external inspection and URL-matched deletion work
  - wired direct edit commands through TypeScript contracts, runtime validators,
    PDF client exports, toolbar actions, and clear Insert menu labels
  - added Rust unit coverage and native smoke coverage that externally inspects
    saved content streams, image XObjects/resources, shape operators, and link
    annotations
  - updated README, post-MVP plan scope, and `LEARNINGS.md` with the additive
    editing boundary and current limitations
- Gates run:
  - `cargo fmt --manifest-path src-tauri/Cargo.toml --check`: passed
  - `npm run check`: passed, 0 Svelte diagnostics
  - `npm run lint`: passed
  - `npx vitest run src/lib/components/toolbar/actions.test.ts src/lib/api/core/runtime-contracts/validation/command-schemas/pdf.test.ts src/lib/api/pdf/client.test.ts`:
    passed, 3 files / 33 tests
  - `npm test -- --run`: passed, 104 files / 388 tests
  - `cargo test --manifest-path src-tauri/Cargo.toml edit:: --lib -- --test-threads=1`:
    passed, 12 focused Rust edit tests; vendored `tao` warnings only
  - `cargo test --manifest-path src-tauri/Cargo.toml --lib -- --test-threads=1`:
    passed, 76 Rust library tests including focused direct-edit coverage;
    vendored `tao` warnings only
  - `cargo test --manifest-path src-tauri/Cargo.toml --test native_pdf_smoke -- --test-threads=1`:
    passed, 1 native smoke test including Sprint 8 direct-edit persistence;
    vendored `tao` warnings only
  - `npm run test:e2e:native`: passed, 1 native smoke test through the npm
    wrapper; vendored `tao` warnings only
  - `npm run build`: passed
  - `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`:
    passed; vendored `tao` warnings only
  - `git diff --check`: passed
- Completion percentage when accepted: 8 / 12 = 66.7%.

### Sprint 9: Review, Comments, and Compare

- Status at handoff: local verification complete. PR checks and merge were pending.
- Started from latest `main` commit `e08e356`.
- Scope:
  - comments panel filters by page/type/status
  - annotation replies and statuses: open, resolved, accepted, rejected
  - review package export/import as a local JSON file
  - compare two PDFs locally by page rendered-image hash, then selectable-text
    hash
  - document XFDF/FDF as unsupported for this sprint
- Implementation output:
  - migrated annotation storage to include review status and child reply rows
  - added review comment filtering, reply, and review-package Tauri commands
  - added `compare_pdfs` native command for local path-based PDF comparison
  - wired TypeScript command contracts, runtime validators, client APIs, and
    store methods
  - extended the existing annotations sidebar with review package import/export,
    page/type/status filters, status controls, reply entry, and compare action
  - updated README, post-MVP plan, and `LEARNINGS.md` with the supported JSON
    review boundary and XFDF/FDF limitation
- Review notes:
  - Reply inputs and status selects were nested inside a row-level Enter/Space
    handler and did not stop `keydown` propagation.
  - Fixed by stopping keydown propagation on nested annotation controls and
    adding a Sidebar regression test for reply typing/status selection.
  - Reviewer also requested deeper native coverage. Fixed by extending native
    smoke coverage for review package status/reply round-trip and real
    `compare_pdfs` page-count/image/text diff behavior, plus adding a v1-to-v2
    database migration unit test.
  - Removed reply-add undo recording because the update command cannot delete
    replies. Reply additions update local state directly.
- Gates run:
  - `cargo fmt --manifest-path src-tauri/Cargo.toml --check`: passed
  - `cargo test --manifest-path src-tauri/Cargo.toml storage::db::tests::migration_v2_adds_review_columns_and_replies_to_v1_database --lib -- --test-threads=1`:
    passed, v1-to-v2 migration test; vendored `tao` warnings only
  - `cargo test --manifest-path src-tauri/Cargo.toml compare:: --lib -- --test-threads=1`:
    passed, 2 focused compare tests; vendored `tao` warnings only
  - `cargo test --manifest-path src-tauri/Cargo.toml annotate:: --lib -- --test-threads=1`:
    passed, 2 focused annotation command tests; vendored `tao` warnings only
  - `npm run check`: passed, 0 Svelte diagnostics
  - `npm run lint`: passed
  - `npx vitest run src/lib/components/Sidebar.test.ts src/lib/components/sidebar/data.test.ts src/lib/stores/annotations/index.test.ts`:
    passed, 3 files / 16 tests after reviewer fixes
  - `npm test -- --run`: passed, 105 files / 391 tests
  - `cargo test --manifest-path src-tauri/Cargo.toml --lib -- --test-threads=1`:
    passed, 79 Rust library tests; vendored `tao` warnings only
  - `cargo test --manifest-path src-tauri/Cargo.toml --test native_pdf_smoke -- --test-threads=1`:
    passed, 1 native smoke test including review package and compare coverage;
    vendored `tao` warnings only
  - `npm run test:e2e:native`: passed, 1 native smoke test through the npm
    wrapper; vendored `tao` warnings only
  - `npm run build`: passed
  - `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`:
    passed; vendored `tao` warnings only
  - `git diff --check`: passed
- Completion percentage when accepted: 9 / 12 = 75.0%.

### Sprint 10: Accessibility, Compliance, and Navigation Tools

- Status at handoff: local verification complete. PR checks and merge were pending.
- Started from latest `main` commit `158c8ba`.
- Scope:
  - accessibility checker for tagged/untagged PDFs, missing document language,
    missing title metadata, image alt-text best-effort checks, reading-order
    warnings, and lightweight contrast warnings where text color is inspectable
  - basic tag tree inspection from `/StructTreeRoot`
  - editable local bookmarks and current-page navigation inspection
  - link presence inspection alongside existing direct link add/delete PDF
    commands
  - page box inspector for MediaBox, CropBox, BleedBox, TrimBox, and ArtBox
  - measurement tools for distance, area, and perimeter in PDF points with
    inches/millimeters conversion
- Implementation output:
  - added `commands::accessibility` with `inspect_pdf_accessibility`,
    `inspect_pdf_tag_tree`, `inspect_page_boxes`, and `measure_pdf_geometry`
  - inspects catalog `MarkInfo`, `StructTreeRoot`, language/title metadata,
    page resources, image XObjects, link annotations, page boxes, inherited
    boxes, and simple text/image content operators through `lopdf`
  - wired the new commands through TypeScript contracts, runtime validators,
    PDF API client exports, schema tests, and module tests
  - added an Accessibility sidebar tab with summary metrics, issue list,
    page-box details, tag-tree rows, current-page link counts, and measurement
    controls
  - added bookmark label editing through the existing SQLite-backed
    `add_bookmark` update path
  - documented best-effort accessibility boundaries in README and
    `LEARNINGS.md`
- Review notes:
  - Kept the Sprint 10 inspection commands read-only. PDF-native tag repair and
    structure-tree/outline rewriting remain future work because unsafe writes
    could create invalid public-sector documents.
  - Kept measurement coordinates in PDF points at the command boundary and
    derived inches/millimeters in the returned DTO.
- Gates run:
  - `cargo fmt --manifest-path src-tauri/Cargo.toml --check`: passed
  - `npx prettier --check src/lib/components/Sidebar.svelte src/lib/components/Sidebar.test.ts src/lib/api/contracts/pdf/types.ts src/lib/api/contracts/commands/pdf.ts src/lib/api/core/runtime-contracts/validation/shared/domain-validators.ts src/lib/api/core/runtime-contracts/validation/command-schemas/pdf.ts src/lib/api/pdf/client.ts src/lib/api/pdf/index.ts src/lib/api/pdf/types.ts src/lib/api/pdf-modules.test.ts src/lib/i18n/en.json src/lib/i18n/contracts/schema.ts`:
    passed
  - `npx vitest run src/lib/components/Sidebar.test.ts src/lib/api/pdf/client.test.ts src/lib/api/pdf-modules.test.ts src/lib/api/core/runtime-contracts/validation/command-schemas/pdf.test.ts src/lib/api/contracts/commands/contracts.test.ts`:
    passed, 5 files / 18 tests
  - `npm run check`: passed, 0 Svelte diagnostics
  - `cargo test --manifest-path src-tauri/Cargo.toml accessibility:: --lib -- --test-threads=1`:
    passed, 4 focused accessibility/measurement tests; vendored `tao`
    warnings only
  - `cargo test --manifest-path src-tauri/Cargo.toml --test native_pdf_smoke -- --test-threads=1`:
    passed, 1 native smoke test including accessibility inspection, tag tree,
    page boxes, and measurement coverage; vendored `tao` warnings only
  - `npm run lint`: passed
  - `npm test -- --run`: passed, 105 files / 394 tests
  - `cargo test --manifest-path src-tauri/Cargo.toml --lib -- --test-threads=1`:
    passed, 83 Rust library tests; vendored `tao` warnings only
  - `npm run build`: passed
  - `npm run test:e2e:native`: passed, 1 native smoke test through the npm
    wrapper; vendored `tao` warnings only
  - `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`:
    passed; vendored `tao` warnings only
  - `git diff --check`: passed
- Completion percentage when accepted: 10 / 12 = 83.3%.

### Sprint 11: Batch and CLI Workflows

- Status at handoff: local verification complete and PR #46 open.
- Started from latest `main` commit `92cebbc`.
- Scope:
  - local batch queue UI for merge, split, compress, OCR, redact, and export
  - CLI command for headless batch-plan execution
  - local presets for repeatable batch workflows
  - cancellation, retry, and resumable output behavior
- Implementation output:
  - added `commands::batch` with `run_batch_job`, `run_batch_plan`, and
    `900PDF batch --plan /path/to/plan.json [--json] [--continue-on-error]`
  - refactored existing merge, split, export, OCR, optimization, and redaction
    commands behind shared native helpers so batch jobs use the same validation
    and saved-copy paths as individual menu actions
  - added typed TypeScript batch DTOs, command-map entries, runtime validators,
    client methods, module exports, and schema/client tests
  - added a Batch Queue modal with current-document jobs, merge file selection,
    split ranges, page-range export options, OCR settings, redaction from
    existing redaction annotations, local presets, retry failed, clear queue,
    and stop-after-current cancellation
  - documented the batch CLI and local preset boundary in README and
    `LEARNINGS.md`
- Review notes:
  - Cancellation is intentionally stop-between-jobs. Native PDF writes are kept
    atomic at the job level instead of exposing unsafe mid-write cancellation.
  - Batch presets are workflow templates in localStorage; they do not persist
    document contents and regenerate job IDs when loaded into a queue.
- Gates run:
  - `cargo test --manifest-path src-tauri/Cargo.toml batch:: --lib -- --test-threads=1`:
    passed, 2 focused batch DTO/validation tests; vendored `tao` warnings only
  - `npx vitest run src/lib/api/pdf/client.test.ts src/lib/api/pdf-modules.test.ts src/lib/api/core/runtime-contracts/validation/command-schemas/pdf.test.ts src/lib/api/contracts/commands/contracts.test.ts`:
    passed, 4 files / 18 tests
  - `npm run check`:
    passed, 0 Svelte diagnostics
  - `cargo fmt --manifest-path src-tauri/Cargo.toml --check`: passed
  - `npm run lint`:
    passed
  - `npm test -- --run`:
    passed, 105 files / 397 tests
  - `cargo test --manifest-path src-tauri/Cargo.toml --lib -- --test-threads=1`:
    passed, 85 tests; vendored `tao` warnings only
  - `cargo test --manifest-path src-tauri/Cargo.toml --test native_pdf_smoke -- --test-threads=1`:
    passed, 1 native PDF smoke test; vendored `tao` warnings only
  - `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`:
    passed; vendored `tao` warnings only
  - `npm run build`:
    passed
  - `PLAYWRIGHT_PORT=5173 npm run test:e2e`:
    passed, 1 Chromium app-shell test and 1 configured native-browser skip
  - `npm run test:e2e:native`:
    passed
  - `npx prettier --check src/lib/components/BatchQueue.svelte src/lib/components/Toolbar.svelte src/routes/+page.svelte src/lib/api/contracts/pdf/types.ts src/lib/api/contracts/commands/pdf.ts src/lib/api/core/runtime-contracts/validation/shared/domain-validators.ts src/lib/api/core/runtime-contracts/validation/command-schemas/pdf.ts src/lib/api/pdf/client.ts src/lib/api/pdf/index.ts src/lib/api/pdf/types.ts src/lib/api/pdf/client.test.ts src/lib/api/pdf-modules.test.ts src/lib/api/core/runtime-contracts/validation/command-schemas/pdf.test.ts README.md LEARNINGS.md docs/POST_MVP_SPRINT_LEDGER.md`:
    passed
  - `git diff --check`: passed
- Remote CI:
  - The team opened PR #46 for review.
  - GitHub Actions run `28634349081` was retried three times on July 3,
    2026. The Ubuntu, Windows, and macOS jobs failed before checkout with no
    runner assigned and no workflow steps recorded.
  - Hosted runner provisioning prevented CI verification. The local gate
    results above were recorded on PR #46 as the acceptance evidence.
- Completion percentage when accepted: 11 / 12 = 91.7%.

### Sprint 12: Plugin/Admin Policy and Release Hardening

- Status: complete; PR #47 merged to `main`.
- Scope:
  - local admin policy file for managed installs
  - locked local-only defaults for network, allowed paths, OCR, signing, update,
    and plugin policy
  - disabled-by-default plugin manifest discovery proof of concept
  - TypeScript command contracts, runtime validators, client methods, and Rust
    handler registration for policy inspection
  - release hardening and compatibility matrix documentation/guardrail updates
- Implementation output:
  - added `commands::policy` with `get_admin_policy_status` and
    `inspect_plugin_runtime`
  - added local `admin-policy.json` loading from the app data directory with
    built-in locked defaults when no file exists
  - enforced managed `allowedPaths` for native file open/save and OCR export
    output paths
  - enforced managed `ocrAvailability.enabled=false` before OCR analysis,
    page OCR, text export, and searchable-PDF export
  - rejected policy files that try to enable network access or automatic update
    checks
  - added local plugin `manifest.json` validation for identity, main path, API
    version fields, and supported capabilities
  - kept plugin execution disabled: allowlisted plugins are reported as
    `validatedManifestBlocked`, `explicitlyAllowed=false`, and
    `willExecute=false` because signed-plugin verification/runtime execution are
    not implemented
  - added `docs/ADMIN_POLICY.md`, `docs/admin-policy.example.json`, README
    updates, compatibility matrix release targets, and a policy hardening
    guardrail
- Reviewer notes:
  - The initial review requested fixes because the first patch exposed
    policy status without enforcing managed allowed paths or OCR availability,
    treated allowlisted unsigned plugin manifests too optimistically, and left
    `plugins/README.md` describing an unavailable JavaScript runtime.
  - The fixes enforced managed open/save and OCR paths, stopped OCR when
    disabled, reported allowlisted plugin manifests as
    `validatedManifestBlocked`, and documented manifest-only inspection.
  - Reviewer pass 2 approved the sprint with no blocking findings.
  - Formatting fixes restored a passing repository-wide `npm run lint:format`.
- Gates run:
  - `npm run check`: passed,
    0 Svelte diagnostics
  - `npm run lint`: passed
  - `npm run lint:format`:
    passed after mechanical Prettier cleanup of three pre-existing files
  - `npm run guardrails`:
    passed, including new `guardrails:policy`
  - `npm test -- --run`:
    passed, 108 files / 402 tests
  - `npm run build`: passed
  - `PLAYWRIGHT_PORT=5173 npm run test:e2e`:
    passed, 1 Chromium app-shell test and 1 configured native-browser skip
  - `cargo fmt --manifest-path src-tauri/Cargo.toml --check`: passed
  - `cargo test --manifest-path src-tauri/Cargo.toml --lib -- --test-threads=1`:
    passed, 92 tests; vendored `tao` warnings only
  - `cargo test --manifest-path src-tauri/Cargo.toml --test native_pdf_smoke -- --test-threads=1`:
    passed, 1 native PDF smoke test; vendored `tao` warnings only
  - `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`:
    passed; vendored `tao` warnings only
  - `git diff --check`: passed
  - `git fsck --no-dangling`: passed
- Remote CI:
  - The team opened PR #47 for review.
  - GitHub Actions run `28635358248` failed before checkout on Ubuntu,
    Windows, and macOS with no workflow steps recorded.
  - Hosted runner provisioning prevented CI verification. The local gate
    results above were recorded on PR #47 as the acceptance evidence.
  - Squash merge landed on `main` as `e767323`:
    `Post-MVP Sprint 12: add admin policy hardening`.
- Completion percentage when accepted: 12 / 12 = 100%.

### Audit Remediation: Public Docs, CI Gates, and Audit Hygiene

- Prepared the remediation patch from `main` commit `988cb4a9`.
- Scope:
  - correct public README feature-status drift for print, password/security
    commands, OCR text export versus searchable OCR PDF output, and plugin
    runtime boundaries
  - add missing high-level Post-MVP Sprint 2-12 public changelog chronology
  - align `PERFORMANCE_BUDGET.md` with the Node engine and 14/14 Rust runtime
    dependency guardrails
  - add CI gates for Prettier format checking and high-severity runtime npm
    audit
  - add `.gitattributes` LF normalization so the Prettier gate is stable across
    Windows, macOS, and Linux checkouts
  - run non-force npm audit remediation only
- Dependency audit outcome:
  - `npm audit fix`: attempted without `--force`; updated `package-lock.json`
    but exited nonzero because remaining fixes require force.
  - `npm audit --audit-level=high`: failed with 8 vulnerabilities
    (3 low, 3 moderate, 1 high, 1 critical).
  - The high/critical residual is `cookie <0.7.0` through SvelteKit; registry
    metadata showed latest SvelteKit 2.69.2 still depends on `cookie ^0.6.0`,
    and npm's forced remediation proposes a breaking SvelteKit downgrade.
  - The remaining moderate esbuild advisory is behind broader Vite/Vitest
    toolchain churn, so no `--force` remediation was applied in this pass.
- Gates run:
  - `npm audit --audit-level=high --omit=dev`: passed, 0 runtime dependency
    vulnerabilities
  - `npm audit --audit-level=high`: failed with the residual audit state above
  - `npm run lint:format`: passed
  - `npm run check`: passed, 0 Svelte diagnostics
  - `npm run lint`: passed
  - `npm run guardrails`: passed, including Node engine and Rust dependency
    budget checks
  - `npm test -- --run`: passed, 108 files and 402 tests
  - `npm run build`: passed
  - `npm ci --include=optional --no-audit --no-fund --dry-run`: passed with the
    existing Vite/Vitest peer warning
  - `git diff --check`: passed
- Independent reviewer:
  - no blocking findings
  - reviewer P3 on Windows line-ending portability was addressed by adding
    `.gitattributes`
- Completion percentage remains: 12 / 12 = 100%.

### Private alpha repair sprint (December 2026)

- Save As stages a complete output before replacing an existing PDF. In-place
  saves preserve local annotation and bookmark identity, check for external
  changes, and restore the original if the database commit fails.
- Save As embeds supported PDF-native annotations. The native smoke opens a
  copy with a fresh recipient database, edits and deletes notes on reopening,
  and checks that encrypted inputs retain their protection.
- Page edits materialize inherited page resources and geometry before changing
  the page tree. Native regression tests cover artwork, reordered destinations,
  repeated inputs, form widgets and optional layers. Conflicting form or layer
  configurations fail before the destination is replaced.
- The viewer measures and renders requested pages before continuing its
  background scan. It releases off-screen images and text. Explicit print jobs
  retain their selected images until cleanup. Search cancellation is checked
  between pages.
- The contributor setup uses the canonical repository and locked desktop CLI.
  The locked application built with Rust 1.88.0 on Apple Silicon. All five
  PDFium archives were verified against pinned digests and their upstream
  notices. An installed-layout Debian 12 arm64 build loaded its bundled PDFium
  in both the desktop process and the batch CLI.
- The browser workflow targets Ubuntu 24.04. Platform CI runs both native
  suites, including the Windows ordinary-save regression. Signed installers
  and the physical 4 GB hardware target have separate acceptance checks.
- Testing the real welcome screen exposed a first-open exception caused by
  initializing synchronized stores while Svelte was rendering. A Chromium
  regression now opens a 1,000-page IPC fixture, uses the toolbar to jump to
  the last page and back, and checks that off-screen previews leave the DOM.
- A real Linux WebKit run found that measuring two pages above a distant
  target could shift it by 196 pixels. The viewer now compensates for those
  height changes. The Chromium regression checks the page position after both
  measurements, and the Linux PDFium run showed the printed page number.
- In-place Reorder refreshes the source tab and keeps the selected physical
  page, zoom, annotations and bookmarks. A copy directed at another open tab
  fails before replacement.
- Final review of PR #49 added regressions for a simultaneous Open and Save As,
  rollback after another writer changes the destination, and Windows backup
  creation on a volume where hard links are unavailable.
- Structural edits remap explicit page labels, including prefixes and Roman
  numerals. Save As reports the page of a typed annotation whose text the
  chosen PDF font cannot display.
- Tab changes preserve form drafts and reset in-flight search work. Printing
  prepares its selected pages independently of the screen zoom.

### Source-alpha document preservation and desktop opening

- Apply Redactions creates a separate copy. Real PDF tests check manual and
  search marks at four rotations with an offset crop, untouched page text,
  independent Poppler readback, open-source protection and a changed source.
  Interactive forms, tagged documents and encrypted PDFs are refused.
- Single-output writers check source and open-file aliases. Numbered split and
  image exports stage all parts, refuse collisions and roll back untouched
  outputs when a later part fails. Real command tests cover the GUI and CLI.
- Save and Reorder support an in-place update. Other page edits require a
  separate output. Identical PDFs opened from different paths get independent
  tabs, with tests for metadata, divergent content, later saves and reopen.
- The SQLite upgrade stores optional freehand points. Browser and native tests
  cover a bent stroke, review-package round trips, standard PDF ink, appearance
  streams, and flattened page content. Bounds-only records keep their prior
  appearance. External renders checked four rotations with an offset crop.
- Native desktop opening accepts PDF paths from the OS and routes drops to the
  active viewer or Merge dialog. Verification included macOS cold and warm
  Open With, a native GTK drag into Linux WebKit, repeat drops into Merge, and
  opening a PDF through the GTK file picker.
- Installer signing, full Windows Explorer integration and physical low-memory
  hardware measurements remain separate release checks.

### External audit repairs

- One worker owns PDFium and its open documents. Native regressions exercise
  concurrent rendering and search while closing a tab, outstanding work during
  application teardown, and opening another document after worker shutdown.
- The PDF writer refuses protected input before replacing a destination,
  including files with an empty user password. Apply Redactions removes PDF
  outlines and refuses attachments or shared artwork it cannot safely remove.
- Chromium exercises both a failed startup and a later runtime error with a
  document open. Frontend tests also cover tab switches during annotation placement.
- The Rust 1.89 build includes the updated PDF parser and bundled SQLite.
  Linux CI audits the Rust lockfile and exercises installer verification.
- Target-specific PDFium staging and installer signer requirements are documented
  in [the release guide](RELEASE.md). The signing workflow requires production
  credentials before a distributable installer can be verified.

### Desktop and development dependency repairs

- Tauri 2.13 includes the Windows origin and inter-webview IPC fixes and
  updated GTK3 bindings. The GTK file picker, native PDF commands and ordinary
  macOS application quit were exercised on the updated desktop stack.
- The Rust 1.94 build retains the local macOS event-handler fix on Tao 0.38.
  The source archive checksum and local differences are recorded in the
  [vendor note](../src-tauri/vendor/tao/LOCAL_PATCH.md).
- SvelteKit 3, Vite 8 and Vitest 4 replace the affected build and test graph.
  The updated static app keeps version polling disabled and preserves the
  original startup error if subsequent module loads fail.
- The full npm audit now includes development tools in CI. RustSec reports
  zero vulnerabilities and still identifies chrono as unmaintained.

### Final review of the source alpha repairs

- Each open session has its own identity. Reopening the same PDF restores
  stored notes while rejecting late requests from the closed tab.
- Undo and redo follow recreated annotations and preserve replies. Bulk
  creation, deletion and import use SQLite transactions. Native tests exercise
  rollback after a later row fails.
- Apply Redactions checks shared glyph programs, shadings and gradient functions.
  The viewer drops pending search results if the user switches tabs.
- Single-file writers check the destination before processing and again at
  replacement. Queue and CLI tests cover input aliases, previous outputs,
  retries and jobs that read generated files.
- Browser tests use an isolated Vite server and verify Escape and keyboard
  focus in Print and Signing. See the [release guide](RELEASE.md) for checks
  that require the actual installers.

## Source alpha verification after PR #50

- Native regressions check replaced source files, PDF text strings, cropped
  and rotated pages, and a 120-page edit workflow that saves 112 pages.
- Apple PDFKit read the saved Unicode fields and verified all 112 page labels
  and crops. Poppler independently confirmed the labels.
- Chromium printed the 112 native rasters through the application with a
  simulated desktop bridge. The printed images matched in order. A browser
  regression checks a non-contiguous print selection.
- Locale tests require matching keys and interpolation placeholders. Browser
  tests cover language persistence and right-to-left layout. Sidebar tests
  distinguish plain annotation backups from versioned review packages.
- An instrumented macOS WKWebView bundle verified language changes across a
  restart, the position of a rotated form input and saved Unicode field values.
  Native unit responses were confirmed to be JSON null. Protocol tests ensure
  only those results become undefined and nullable values stay intact.
- The native macOS debug app restored a JSON annotation on page 112,
  canceled a pending print and prepared all 112 pages on retry. The observer
  intercepted the system print call. Progress now renews the stall timeout.
- Store regressions cover returning to a document before its import finishes.
  The latest load for that tab wins, even if an earlier load finishes last.
  Switching to a different tab or closing the document leaves it alone.
- The PDF 2.0 form fixture combines UTF-8 and UTF-16BE encodings and checks
  that an encoding marker does not become part of a field name or choice.
  Unchanged field values retain their original bytes.
- A rotated page with a crop extending beyond its media box exposed a
  shifted highlight in Save As. The test reopens the saved PDF and checks
  the highlight pixels. Flatten uses the same visible bounds and rotation
  for stroke validation and drawing.
- System print dialogs, physical printers and installed builds still need
  platform checks. See the [release guide](RELEASE.md).

### Document integrity and installer checks (December 2026)

- Native tests verify clipped and rotated crops, inherited rotation, explicit
  zero rotation and preservation of existing outputs on invalid input.
  Direct and indirect null entries that leave readers disagreeing about the
  angle or crop now stop the affected edits before replacement.
- Flat form duplication gives supported fields independent names, widgets
  and appearances. Reopening and editing both pages checks their values.
  The original and duplicate checkboxes keep valid appearance states even
  when the source uses indirect dictionaries. Unsupported form structures
  fail before replacement.
- Tab close and desktop quit check unsaved entries. A cancelled save keeps the
  draft and a changed tab or form invalidates an outstanding path selection.
  Reordering preserves previously exported entries and newer drafts separately.
  Two browser tests simulate failed startup of the desktop close guard and
  check that form edits stay disabled. The macOS test used a separate
  instrumented app and ordinary system quit requests with a synthetic form.
  The Linux app also preserved both original files through a cancelled GTK
  chooser and a successful Save Filled Copy. Apple PDFKit read the new entry.
- Rotated print tests check that current values replace saved appearances.
  PDFium restores preprinted lines under transparent widgets. The print
  layer leaves signatures and unsupported widgets in the page image and
  fits long entries to their bounds. Print-to-PDF was checked with
  backgrounds on and off. A paused frame callback no longer holds the
  print queue after cancellation. A file-only check rejected partly cropped
  fields and overlaps with retained widgets, then printed an unaffected page.
- The optimized Linux app navigated 1,000 text pages and a 120-page scan
  in separate runs under a 4 GiB container limit with two virtual CPUs and
  no swap. In two runs, peak container memory ranged from 598 to 604 MiB
  for the text document and 449 to 586 MiB for the scan.
  Physical low-memory hardware still needs a separate check.
- PDFium and Poppler checked Unicode metadata and WinAnsi text conversion.
  Unsupported text and malformed input leave the output untouched. The
  native suite checks the standard modification date before and after the
  form reader has parsed the open revision.
- A fresh checkout verified the contributor setup. Ubuntu CI exercises real
  English OCR. Desktop jobs check locally bundled PDFium and notices.
  Signed installation and physical device checks remain separate steps
  in the [release guide](RELEASE.md).

### Desktop release preparation

- The toolbar and keyboard exercise annotation history across six locales.
  Browser regressions cover concurrent edits, switching between identical
  copies during Undo, AZERTY and QWERTZ shortcuts, text fields, failed
  operations and older WebViews without `Array.prototype.at`.
- Chromium checks the development server and the built frontend. The production
  tests also block generated JavaScript and CSS separately during startup.
- Staging checks the pinned Intel and Apple Silicon libraries against macOS
  12. An unsigned Apple Silicon debug package passed the local bundle check.
- The [release guide](RELEASE.md) covers Windows signing with a PFX or Azure
  Key Vault. Signed installers, oldest target systems and physical low-memory
  devices still need verification before distribution.

### Candidate workflow audit

- Use two tabs with separate form drafts. Confirm that a successful Save As
  leaves both drafts pending. Save a filled copy from the inactive tab and
  cancel the next prompt. Change an entry during a delayed save and verify
  that the newer entry survives switching tabs and cancelling quit.
- Duplicate a rotated body page, turn and crop just the duplicate, move it
  to the front and save a copy. Reopen it and compare pixels, labels,
  bookmarks and link destinations. Check each input file byte for byte.
- After reviewing a table, simulate a source change, a new redaction mark
  or a competing destination during the second extraction. Check that the
  reviewed export stops and preserves any competing file.
- Jump between distant pages of a 1,000-page document and revisit earlier
  pages. Compare the visible pixels with the page number and check that
  distant page images leave the viewer. Use the separate constrained
  viewer run in [the release guide](RELEASE.md#constrained-viewer-test)
  to measure memory.

- Repeat a long jump, then change zoom and resize the window as page
  sizes arrive. Match the displayed page to the counter. Manually scroll
  to confirm that navigation still follows the user.
- Fill a form with a date in local format and a character outside the
  Basic Multilingual Plane. Check both editors and the saved value.
- Insert a blank page next to a rotated crop. Check its displayed size
  and repeat with explicit dimensions. Duplicate a page with annotations,
  extract the duplicate and verify the owner references.
- Apply redactions before sharing. Test text, CSV, OCR text and image
  exports in the app and in a batch with a marked PDF and an existing output.
  Check that a refusal leaves the prior output intact. Apply a mix of local
  and embedded marks on rotated pages and inspect the saved pixels.
  Check that incomplete coverage stops the operation.

### Installer verification

- [Desktop downloads for 1.0.0](RELEASE.md#desktop-downloads-for-100) build
  unsigned Windows and Linux packages and ad hoc signed Mac apps. Verify
  installed files and bundled notices, run offline document checks and
  compare the five downloads with the hashes from the reviewed build.
  Keep signing rehearsals separate from these checks.

- The [installer workflow](../.github/workflows/installer-checks.yml) exercises
  optimized builds on all four runners. Disposable keys test Linux signatures
  and Windows packaging. The Mac jobs check disk images without Developer ID.
- Test the [Linux delivery](RELEASE.md#linux-package-rehearsal) against the original
  verification record on Ubuntu 22.04, Ubuntu 24.04 and Debian 12 x64. Each
  format gets a clean offline container. Verify the running version, bundled
  OCR, viewer pixels and a 112-page split and merge in two readers. Check
  that conflicts leave previous files intact and that Debian removal succeeds.
- The [release guide](RELEASE.md) lists the supported platform selections.
  Regression tests require the exact downloads and signatures for each one.
  Keep trusted publisher signing and installed tests on target operating systems
  open until a production candidate passes them.

## Offline document workflows

### Sprint 1 · Review and image exports

- Use **Export Review CSV** to read each annotation and reply as a row. Page
  numbers start at one. Thread numbers link replies inside this export. The
  parent row has no author field value. Only JSON supports reimport.
- Choose **Image format** under Export to save single pages or whole documents
  as TIFF, JPEG or PNG. Image batches produce one file per page.
- The native tests cover review data, output conflicts and TIFF decoding. The
  browser tests exercise the menus and cancellation with simulated file dialogs.

### Text and table exports

- Save multiple reviewed tables as an Excel workbook and open it in
  LibreOffice Calc. Check sheet names, literal text, leading zeros and
  formula-like strings. Edit a cell, save and reopen the workbook to
  confirm the other values stay intact.

- Compare the reviewed CSV with the preview, including cells flagged by OCR.
  Check missing tables, retries, stale results and redactions. Cancel both
  steps and confirm that no existing destination changes.

- Compare aligned invoice rows with the Word export at each quarter turn
  on cropped pages. Check leading zeros, quoted decimal commas and totals.
  Include a separate delimited table and check that each row appears once.
  Verify the reported page numbers for ordinary prose and selected pages.

- Use visible, invisible and out-of-crop markers in TXT, RTF, HTML, XML
  and table CSV. Check both choices and confirm search still finds the
  OCR layer when the export excludes it.
- Recheck the option after switching tabs, cancelling, adding a new job
  and loading a preset. Run old CLI plans and test explicit inclusion on
  one job alongside a default job. Check existing files after failures.

### Editable Word copies

- Verify recognized invoice rows as real Word table cells on scans and
  pages with selectable headings. Check amounts, leading zeros and an
  edited cell in Writer. Check that aligned prose stays in paragraphs.

- For mixed scans, compare the default and opt-in Word copies. Check
  cropped and rotated pages for one header, the scanned body and one
  footer in order. Verify invisible text permission independently and
  check that cancellation preserves an existing destination.

- [Recognize scanned pages](OCR.md#editable-word-copies) in Word export.
  Check Swedish and English text after reopening in LibreOffice. Check
  that existing text stays single and invisible layers require consent.
  Stop during recognition and test missing languages. Check the original
  and confirm no partial copy remains.

- Exclude invisible text by default. Offer a separate choice for each
  export to include an existing hidden layer, including OCR. Test the
  entire package and the text reopened in LibreOffice.

- Retain paragraphs, headings, simple tables and isolated pictures on
  supported pages. Report the included picture count and pages without
  exported text. Review the [export limits](../README.md#exporting-an-editable-word-document).
- Use the displayed crop and orientation for upright text and isolated
  pictures. Test all four quarter turns in Writer and Poppler. Keep the
  simpler paragraph fallback when the displayed text is sideways.
- Embed only freshly rendered, opaque PNGs from fully visible regions.
  Skip uncertain layouts. Limit the document to 128 pictures, each up to
  8 MiB, with up to 32 MiB of pictures in total.
- Verify internal media relationships and picture order in the DOCX.
  Reopen it in LibreOffice, edit a table cell and check the saved Word
  document in Writer and Poppler.

### Sprint 2 · Searchable scans

- Use **OCR → Save searchable PDF** with a local Tesseract installation that
  includes PDF support and trained data. The selection controls which pages
  receive recognition. The copy keeps the full document.
- Existing selectable text skips the entire page by default.
  For a caption above a scan, try [mixed-page recognition](OCR.md#scans-with-existing-text).
  Apply pending redactions and reopen the resulting PDF before running OCR.
- Recognition renders one page at a time at 200 dpi, up to 16 million pixels
  and 16,384 pixels per side. The engine timeout is 25 seconds per page.
  A failed job leaves prior output intact.
- Native and independent reader tests cover cropped and rotated scans, mixed
  content, text selection and unchanged page appearance. Browser tests cover
  language selection, page ranges, cancellation and no new text.

### Selectable archival copies

- For searchable PDF/A copies, offer installed OCR languages and require
  consent again if the selection changes. Exercise English, Swedish and
  bilingual scans offline. Missing models must leave no new file.

- With OCR off, exercise upright text on offset crops at all four quarter
  turns. Compare words, highlight positions and pixels with PDFium and
  Poppler. Check refusal of clipped, sideways and ambiguous lines.
- For eligible digital text, verify the visible characters and reconstruct
  their positions over the same page image used for image-only export.
  Require the reopened text check and veraPDF before publication.
- Check standalone Helvetica-Bold and Times-Bold headings above regular
  text on cropped pages at all four rotations. Verify the last letter
  in each highlighted word. Refuse mixed styles on one line, hidden text
  and clipped headings without writing a copy.
- Keep character widths separate across regular Helvetica, Courier and
  Times-Roman with explicit WinAnsi encoding. Check a mixed-font page
  alongside pages using each new face alone.
- Test exact amounts, accented words and search positions with recognition
  disabled. If a page cannot be verified, keep [the alternative conversion
  methods](PDFA.md#save-a-new-copy) explicit.

### Sprint 3 · Passwords and permissions

- Save protected copies with distinct opening and owner passwords. The
  permission choices cover printing, copying and changes. The owner password
  is required to change these settings or remove protection.
- Use standard AES-256 revision 6 for new files. Decline changes when owner
  authentication or the encryption format cannot be verified. Ordinary
  Save As preserves the exact encrypted file without local edits.
- The native suite opens protected outputs with PDFium and checks changed
  credentials, aliases, prior destinations, redactions and source revisions.
  Poppler checks visible pages, text and permission flags independently.

### Offline digital signature inspection

- Check the signed bytes of supported saved PDFs and flag later revisions.
  Report current certificate dates and any local fingerprint match separately.
  See [signature setup and limitations](SIGNATURES.md).
- Test against generated signatures, changed content, later revisions,
  malformed ranges, expired certificates and matching or unrelated pins.
  Confirm the source remains unchanged and stale results stay hidden.
- Keep clean signed copies byte-identical. Protect the original even
  without the optional checker. Require acknowledgement before writing
  a reordered or annotated copy. Use Poppler to verify the signature
  on the clean copy and compare the artwork on changed copies.

### Sprint 4 · Page edits, Unicode text and languages

- Use the Insert menu to inspect a page and edit supported simple objects.
  Transformations and full-run text replacements write a new PDF. The editor
  refuses ambiguous operations. Deleting content is unsuitable for redaction.
- On cropped and rotated pages, use the lower left of the displayed page
  for existing object positions. Verify saved copies at all four page angles
  in PDFium and Poppler. Insertions also follow the visible crop. Test
  upright text and images, shape placement and link destinations at every
  quarter turn. Check the original document after any refused edit.
- Flatten signatures, initials, stamps and watermarks alongside ink on
  cropped and rotated pages. Check orientation and opacity after reopening.
  Headers, footers, page numbers and Bates labels use the displayed edges.
- To replace a supported run with accented text, [select an embeddable
  TrueType font](../README.md#editing-a-page) for that change. A missing
  glyph or a line extending outside the crop stops the save.
- Choose a local static TrueType font with embedding permission to add a line
  of Unicode text. The full font travels with the copy. Missing glyphs and
  unsupported combinations of writing systems are refused.
- The language picker includes Portuguese (Brazil), Amharic, Bengali and
  Swedish. All ten catalogs load locally. Switch from Arabic and check
  direction and the saved language after reloading. Check the Swedish
  Word export warnings in a compact window and choose OCR languages
  independently. Native-speaker review remains a separate check.
- Native and independent reader tests cover changed object placement, page
  content, text extraction and refusal cases using generated PDFs.
