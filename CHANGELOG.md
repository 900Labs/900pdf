# Changelog

All notable changes to 900PDF are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

---

## [Unreleased]

### Added

- Regression checks for saving form drafts across tabs, reopening complex
  page edits, preserving reviewed exports and navigating long documents.

- Keep standalone Helvetica-Bold and Times-Bold headings selectable above
  regular text on supported PDF/A copies without running OCR.

- Save reviewed tables as an Excel workbook. Each sheet identifies the
  source page and table. Text cells preserve identifiers and keep
  formula-like values literal. Yellow cells need review.

- Preview table rows beside the source page before saving CSV. Optional
  offline OCR can find scanned rows directly and flag uncertain cells.

- Edit simple scanned invoice tables as Word cells. Uncertain layouts
  still export as paragraphs.

- Recognize a scanned body below a selectable heading directly in Word
  export. Including an existing invisible text layer remains optional.

- Choose Swedish (Svenska) for the interface and keep OCR language
  selection independent. All ten languages load locally.

- Keep original text selectable in eligible PDF/A copies of rotated
  pages when the lines read upright inside the displayed crop.

- Recognize scanned pages directly during Word export. Choose installed
  languages in order, follow progress and cancel before saving.

- Export simple aligned tables to CSV even when the cells have no
  delimiters. Check the export result for pages without detected tables.

- Choose whether to include invisible text layers in TXT, RTF, HTML,
  XML and table CSV exports. The default excludes them, including in
  existing batch plans that omit the new option. With no eligible text,
  these exports now stop and preserve the destination.

- Choose one or more installed OCR languages for a searchable PDF/A-2b
  copy. Recognition runs offline. Changing languages clears the previous
  acknowledgement.
- Preserve selectable text on eligible Courier and Times-Roman pages
  in PDF/A-2b copies, including separate lines in different supported
  fonts. The conversion checks the original letters without OCR.
- Keep clear columns, editable tables and separate pictures in Word copies
  when a cropped or rotated PDF page displays the text upright.
- Skip invisible text by default in Word copies. Choose whether to include
  an existing hidden layer, such as text recognized on a scanned page.
- Protect signed originals during Save As and Reorder. Clean copies keep
  the signed bytes. Review a warning before writing edits to a separate file.
- Check supported digital PDF signatures offline with an optional local
  verifier. Inspect signed bytes, later changes, certificate dates and a
  configured certificate fingerprint separately.
- Keep verified visible text selectable in eligible PDF/A-2b copies
  without running OCR. Page artwork stays rasterized.
- Include isolated logos and figures from supported PDF pages in editable
  Word copies. See how many pictures were included after saving.
- Save visible signatures, initials, stamps and watermarks together with
  ink on cropped and rotated pages. Headers, footers, page numbers and
  Bates labels also follow the displayed page. Labels that share a corner
  use separate lines.
- Keep accented labels readable in flattened copies. Signature and stamp
  previews now fit the available space and scale with the page.
- Position new text boxes, pictures, shapes and links on cropped and rotated
  pages. Use the visible page dimensions to set placement and size.
- Recognize scanned content on selected pages with existing text. An
  optional mask keeps selectable headers and page numbers out of the
  recognition image. Whole-page skipping remains the default.
- Check saved files against PDF/A-2b offline using an optional, pinned
  veraPDF installation. Create image-only or searchable copies of supported
  PDFs with explicit confirmation and independent validation before saving.
  Optional English OCR reads only the visible page images.
- Export selectable PDF text to an editable Word document with headings,
  paragraphs and page breaks. Read simple two-column layouts in sequence
  and export regularly aligned rows as editable table cells. Show the
  number of pages without text.
  The direct Rust dependency budget increases from 18 to 19 for the
  DOCX container writer, `zip` with default features disabled.
- Edit supported existing objects on cropped pages at 90°, 180° and 270°.
  Positions and sizes follow the visible page after rotation.
- Replace supported text runs with accented text using a local embeddable
  TrueType font. Each queued replacement keeps its own font selection.
- Queue changes to supported objects across pages, undo or redo them and
  save one new PDF. The writer checks each selection against the original
  revision and rejects the whole set if any change fails.
- Include Tesseract, English and the searchable PDF font in production
  packages. Add optional local recognition models without a network request.
  Installer rehearsals check a scanned page with system OCR paths isolated.
  Packaged builds accept LSTM models and exclude orientation detection
  modes 0, 1 and 12. Source development keeps the system engine.
- Watch page progress and cancel a searchable PDF export before publication.
  The recognition step now renders directly to grayscale. A Linux regression
  checks 128 distinct scans under a 4 GiB memory limit with swap disabled.
- Select a local TrueType font when adding a Unicode text box. The Rust
  dependency budget increases from 16 to 18 for `rustybuzz` and `unicode-script`.
- Move, resize or delete supported page objects and replace simple text
  in a separate copy. Complex objects remain read-only.
- Choose Brazilian Portuguese, Amharic or Bengali in the language picker.
- Protect PDF copies with separate opening and owner passwords. Change
  permissions or remove protection on supported files with the owner password.
  Save As preserves the exact encrypted bytes on copies without local edits.
  The Rust dependency budget increases from 15 to 16 to use the already
  locked `getrandom` crate directly.
- Save a searchable PDF copy using installed Tesseract languages. Choose pages
  to recognize while preserving the original page artwork and existing text.
- Export local annotations, comments and threaded replies as CSV from the
  Annotations panel. Spreadsheet formula prefixes are escaped as text.
- Export TIFF files from the current page, a page batch or the command line.
  PNG and JPEG remain available.

- Poppler checks saved documents and printed pages independently, including page
  order, crops, annotations, rotated form text and redaction. Batch tests check
  output files and input preservation on both error paths.
- Installer rehearsals exercise the packaged Windows and Mac executables,
  Linux compatibility, direct AppImage startup where FUSE is available and
  large documents in a constrained offline viewer.

- Release operators can select Linux, Windows, both, or all platforms including
  macOS. Every selected installer still requires its production signature.
- Installer rehearsals exercise Linux and Windows signing and installation
  with disposable keys and check both Mac disk images without publishing them.

### Compatibility

- Rebuild the desktop backend and frontend together. The command, PDF and
  localization contracts now use revisions 11, 12 and 13. The runtime protocol
  remains at 1. Earlier desktop manifests are rejected. The new font path
  and object identifier fields are optional.

### Fixed

- Prevent long OCR language lists from stalling discovery on systems
  with many installed models.

- Use the visible page bounds for plain text extraction so a shifted crop
  keeps text at the far edge and excludes words fully outside the crop.
- Parallel policy tests now use separate temporary directories even when they start on the same clock tick.
- Release AppImages use system GTK 3 and WebKitGTK 4.1 to stay within the
  installer size limit. Install these dependencies before offline use.

- The toolbar and keyboard now support annotation Undo and Redo in all six
  languages. When you switch tabs during Undo or Redo, the viewer waits for
  the change before loading annotations, including on an identical copy.
- Ctrl+Z on AZERTY now undoes an annotation without closing the tab.
  Ctrl+Y on QWERTZ correctly selects Redo.
- Language changes and annotation history work on WebViews without
  `Array.prototype.at`. Missing startup assets show an error message
  in production builds without exposing a file path.
- **Compatibility change.** The app requires macOS 12 or later, matching
  both pinned PDFium builds. Upgrade macOS before installing on an older Mac.
  The build now checks deployment targets during staging and packaging.
- Optimized macOS builds preserve symbols to keep Rust build helpers and the
  application loadable. Package checks reject malformed Mach-O binaries.
- The release workflow can use an RSA certificate in Azure Key Vault for
  Windows signing. Password-protected PFX files remain the default.

- Crop respects the visible page boundary and the displayed edges of rotated
  pages. Rotate now uses the angle inherited from the PDF page tree, including
  when the new angle is zero. Conflicting inherited page settings stop the
  affected edits before a file is replaced.
- Closing a tab or quitting asks about unsaved form entries. Save Filled Copy
  checks the originating document and entries again after path selection.
  Exported entries survive in-place reordering. If desktop close protection
  cannot start, form and page object editing stay disabled.
- Duplicated pages have independent fields for supported flat PDF forms.
  Checkboxes retain indirect appearance states. Unsupported widget structures
  leave the destination untouched.
- Printing a filled form replaces the saved appearance of supported fields
  with their current values, including when print backgrounds are disabled.
  A covered window no longer blocks print preparation while WebKit pauses
  frame callbacks. Print stops when a replacement field is partly cropped
  or overlaps a signature or other unsupported widget. Password fields and
  multiple-selection lists keep their native appearance.
- Inspect Metadata accepts the native response and saved metadata preserves
  Unicode. Inspection now reads the standard PDF modification date on
  unencrypted files. Simple text conversion writes supported accented letters and
  rejects unsupported characters before creating or replacing a PDF.

- Desktop commands that return no data now report success correctly. Changing
  the language updates the interface immediately and survives a restart.
- Commands that reopen an active PDF now check its revision before using it.
  Filled forms preserve Unicode values in other PDF readers. PDF 2.0 forms
  match field names and choices across marked UTF-8 and UTF-16BE strings.
- Search, text selection and form controls follow cropped and rotated pages.
  Save As and Flatten keep annotations aligned when the crop extends
  beyond the page or the PDF stores the crop and rotation indirectly.
  Printing includes offscreen pages and respects selected ranges. Long jobs
  continue while pages are rendering and can be canceled during preparation.
- The toolbar offers six languages with matching message catalogs. The
  Annotations panel can import and export plain JSON backups alongside
  review packages. Imported notes appear when you switch away and return
  to the same tab while the import is running.
- Undo and redo keep annotation replies and follow recreated annotations.
  Creating or undoing multiple marks now succeeds or rolls back as a group.
- Closing and reopening a PDF invalidates pending edits from the old tab.
  Changing tabs while searching cancels placement of pending redaction results.
- Saves and exports check for changes to the destination while writing.
  Batch jobs protect existing inputs and outputs from earlier jobs.
- Escape closes Print and Signing as soon as the dialog opens and returns
  keyboard focus to the menu button.

- PDFium runs on one worker thread. Closing a tab during an active render or
  search keeps its document alive until the operation finishes.
- A frontend error after startup keeps open tabs and edits on screen. Pending
  annotation placements stay with the tab where the user started them.
- PDF structure edits refuse encrypted inputs, including PDFs that open with
  an empty user password. An ordinary Save As can still copy an encrypted
  document with no local annotations.
- Apply Redactions strips the PDF outline and refuses attachments or associated
  files that could preserve a second copy of the marked material. It also
  refuses an export when an object in the output would retain a marked page’s
  original content, artwork or annotation appearance.

- Applying redactions burns marked areas into a separate PDF at the displayed
  position on rotated and cropped pages. Search results and marks stay with
  their source tab. Encrypted, tagged and interactive-form PDFs are refused.
- Export, batch, form and page-edit operations protect source and open PDFs,
  including file aliases. Split and numbered image exports preserve existing
  parts and stage the full set before publishing.
- Byte-identical files at separate paths now have independent tabs. An in-place
  save or reorder keeps annotations, replies and bookmarks with both open
  copies as their contents diverge.
- Freehand drawings retain their stroke through local storage, review packages,
  PDF ink export and flattening. Older bounds-only drawings keep their rectangle.
- Desktop PDF opens and native file drops reach the viewer. Multiple opens wait
  for password prompts, and dropping a PDF in Merge adds it to the merge list.

- Save As can overwrite the open PDF safely. Failed replacements preserve the
  original, and successful in-place saves retain the document's annotations and
  bookmarks when it is reopened.
- Save As embeds supported annotations into the PDF for other readers. Saving
  an edit or deletion updates 900PDF's annotations and preserves annotations
  from other applications. A redaction mark still requires Apply Redactions
  to remove the underlying content.
- Merge and Reorder preserve inherited artwork, rotation and page geometry.
  Internal links follow their retained pages, including repeated inputs.
  Merges with incompatible form fields or layer configurations report an error
  before replacing the output.
- Reordering the open file updates its tab and keeps the selected physical
  page, zoom, notes and bookmarks. The Merge and Reorder dialogs protect other
  open files from accidental replacement.
- Opening the first document initializes the viewer and enables page navigation.
- Reordering, extracting and merging pages preserve their explicit PDF page
  labels. Documents without labels keep automatic page numbering.
- Form drafts follow their open tab through in-place saves and page reorders.
  An open search refreshes when the active document changes.
- Printing a page at low screen zoom now prepares a print-quality image.
- Save As identifies the page if a typed signature, stamp or watermark contains
  characters its PDF font cannot display.

### Changed

- Issue and pull request templates ask for synthetic examples and explain
  how to report document loss or data exposure privately. The contribution
  guide lists checks to run from the project root. Plugin questions go to Issues.
- Updated Tauri to 2.13 for the Windows origin checks and the GTK3 GLib fix.
  The source build now needs Rust 1.94 for the matching native file picker.
- Updated the frontend build and test dependencies. Contributors can build with
  Node 22.17 or later in the 22.x series, or Node 24.x. CI audits development
  packages alongside the desktop app’s npm dependencies.

- Desktop bundles include only the selected target’s PDFium library and its
  notices. Release drafts require verified platform signatures, package contents
  and checksums for every installer.
- Updated the PDF parser and bundled SQLite dependencies and added an
  advisory check for the Rust lockfile to CI.

- The direct Rust dependency budget is now 15. File output checks use
  `same-file`, already in the lockfile, to protect source PDFs across file aliases.
- Distant page jumps take priority over background measurements. The viewer
  releases off-screen images and text, and superseded searches stop between pages.
- The source setup guide includes the verified Rust minimum, PDFium installation
  and supported development commands. Bundles include the upstream notices for
  the pinned PDFium archives.
- The PDF IPC contract is version 2. `save_file` returns the document ID to use
  after a save, including when overwriting a file changes its content hash.
- Corrected README feature status for print, password/security commands, OCR text
  export versus searchable OCR PDF output, and remaining plugin runtime
  boundaries.
- Aligned `PERFORMANCE_BUDGET.md` with the package Node engine policy
  (`^22.17.0 || ^24.0.0`) and the Rust runtime dependency
  budget.
- Added CI gates for `npm run lint:format` and
  `npm audit --include=dev --audit-level=high` immediately after the deterministic
  npm install step.
- Added `.gitattributes` line-ending normalization so the new Prettier CI gate
  behaves consistently across Windows, macOS, and Linux checkouts.

### Security

- CI pins the Rust setup action to a specific commit and still installs stable
  Rust. The workflow checks now verify pins on `uses` lines in CI and Release.
- Updated cross-spawn and Vitest and removed Tinypool from the dependency
  graph. The full npm audit reports zero findings for the new lockfile.
- The application Rust lockfile clears the reported Tauri, GLib, rand and
  serde_with affected ranges. RustSec still lists chrono as unmaintained.

### Sprint Chronology

#### Sprint: Post-MVP Plan and Text Selection Workflow 1 (2026-07-02)

##### Product Planning
- Added a benchmarked post-MVP roadmap covering 12 implementation sprints across text selection, page workspace, forms, signing, redaction/security, OCR, conversion, direct editing, review/compare, accessibility, batch workflows, and plugin/admin policy
- Added a post-MVP sprint ledger recording scope, progress, review findings, and verification results

##### Frontend (Viewer and Annotation Workflow)
- Added text-span-based highlight geometry so highlight drags can snap to selectable PDF text bounds, including multi-line selections
- Added an interactive text layer path for select mode while preserving annotation shape selection above the page
- Added local annotation undo/redo support for create, delete, update, and multi-annotation create batches
- Kept continuous annotation tools active after annotation creation instead of forcing the toolbar back to select
- Added viewer-shell Delete/Backspace handling for selected annotations and deduplicated concurrent deletes across nested key handlers

##### Validation
- Added focused coverage for highlight geometry, continuous annotation creation, annotation undo/redo, batch highlight history, and duplicate delete deduplication
- Revalidated Sprint 1 with formatting, ESLint, Svelte, Vitest, production build, release guardrails, Rust compile/smoke tests, and Playwright app-shell e2e coverage

#### Sprint: Post-MVP Page Workspace Completion 2 (2026-07)

- Completed selected-page extraction and duplication, blank-page insertion,
  insert/replace-from-PDF, crop-by-margin, and page organizer action wiring.
- Replaced one-click print with a page-range and fit/scale print options flow
  plus a viewer preparation handshake for virtualized pages.

#### Sprint: Post-MVP Forms Fill and Save 3 (2026-07)

- Added AcroForm field discovery, typed command contracts, viewer overlays,
  Forms sidebar workflows, validation/reset behavior, and filled-copy export.
- Expanded native smoke coverage for parsing, filling, saving, reopening, and
  verifying filled form values.

#### Sprint: Post-MVP Signatures, Stamps, and Flattening 4 (2026-07)

- Added local signature/initials presets, signature and stamp placements,
  header/footer/page-number/Bates workflows, and flattened signed-copy export.
- Hardened flattening around page boxes, resource collisions, image alpha, text
  font parity, and rotated-page unsupported boundaries.

#### Sprint: Post-MVP Redaction and Document Security 5 (2026-07)

- Added redaction marks, search-and-mark workflows, irreversible rasterized
  redaction export, metadata inspect/update/scrub, and explicit unsupported
  password/security write commands.
- Documented that password protection and permission writing require a
  writer-capable encrypted-PDF implementation before the UI can claim support.

#### Sprint: Post-MVP OCR and Scanned PDF Support 6 (2026-07)

- Added optional local Tesseract detection, scanned-page analysis, page OCR,
  selected/full-document OCR text export, and OCR policy enforcement.
- Kept searchable OCR PDF output as an explicit unsupported result until the app
  has a safe text-layer writer and packaged engine/tessdata strategy.

#### Sprint: Post-MVP Conversion and Import/Export Breadth 7 (2026-07)

- Added deterministic local conversions for page image batches, selectable text
  formats, CSV table extraction, images-to-PDF, text-like files-to-PDF, and
  lossless PDF optimization.
- Kept high-fidelity Office reconstruction explicit unsupported output instead
  of generating placeholder files.

#### Sprint: Post-MVP Direct Content Editing and Objects 8 (2026-07)

- Added additive text boxes, PNG/JPEG image placement, basic shapes, link
  annotations, link deletion by bounds/URL, and simple page-object inspection.
- Kept arbitrary existing text replacement and Unicode direct text boxes
  explicitly unsupported until safe parser/font support exists.

#### Sprint: Post-MVP Review, Comments, and Compare 9 (2026-07)

- Added review statuses, threaded replies, sidebar filters, local JSON review
  package import/export, and local PDF compare by rendered page and text hashes.
- Kept XFDF/FDF round-trip unsupported in the lightweight offline build.

#### Sprint: Post-MVP Accessibility, Compliance, and Navigation Tools 10 (2026-07)

- Added accessibility inspection, tag-tree inspection, page-box inspection, link
  counts, bookmark editing, and PDF-point measurement tools.
- Kept structure repair/tag rewriting read-only pending a safer PDF-native write
  path for public-sector documents.

#### Sprint: Post-MVP Batch and CLI Workflows 11 (2026-07)

- Added local batch queue jobs, reusable local presets, stop-after-current
  cancellation, retry/clear controls, and the headless
  `900PDF batch --plan /path/to/plan.json [--json]` workflow.
- Reused the same native validation and saved-copy paths as individual merge,
  split, export, OCR, optimization, and redaction actions.

#### Sprint: Post-MVP Plugin/Admin Policy and Release Hardening 12 (2026-07)

- Added local admin policy loading, locked local-only defaults, managed allowed
  paths, OCR disablement enforcement, update/signing policy reporting, and
  release-hardening guardrails.
- Added manifest-only plugin inspection while keeping signed-plugin verification
  and JavaScript runtime execution disabled.

#### Sprint: v1.0.0 Release Closeout 1 (2026-05-22)

##### Release Engineering
- Added release workflow guardrails that fail CI if the tagged-release workflow stops enforcing platform PDFium installation, native PDF command smoke tests, Windows signing, macOS signing identity/notarization, Linux AppImage signing, or checksum publication
- Added Linux AppImage GPG key import and signature verification to tagged release builds so Linux release artifacts have the same signed-release gate as Windows and macOS packages

##### Documentation
- Documented the signed-installer checks for v1.0.0. Signed installation on target systems remains an open release task.

#### Sprint: Release Verification 1 (2026-05-19)

##### Release Engineering
- Added platform-targeted PDFium installation to release builds so Windows, Linux, Intel macOS, and Apple Silicon macOS packages include the native PDF engine required for offline PDF workflows
- Added native PDF command smoke coverage to release builds before packaging artifacts
- Required macOS signing/notarization secrets and Windows signing certificate import for tagged release builds
- Added post-build checksum publication so draft releases include the documented `checksums.txt` verification file

##### Frontend Runtime Fixes
- Prevented PDF-open layout resize notifications from being treated as fatal startup crashes in packaged desktop builds
- Deferred viewer resize recalculation out of the `ResizeObserver` delivery cycle to avoid loop-limit errors while fitting and rendering pages
- Limited the fatal startup error screen to pre-mount failures so post-startup browser notifications cannot replace the running app
- Deferred and serialized sidebar thumbnail rendering so preview generation cannot starve the main visible-page renderer
- Capped interactive viewer render DPI to keep large-window and high-quality renders responsive
- Moved PDF page rendering, thumbnail generation, and dimension lookup onto blocking worker tasks so native PDFium work does not freeze the desktop UI
- Delayed full-page viewer renders until page dimensions are known and capped oversized PDF pages by pixel budget so large-format documents cannot force massive preview PNGs
- Switched the interactive main viewer to the width-constrained PDF preview renderer so documents that thumbnail correctly are not blocked by the full-page render path

#### Sprint: Password Prompt UI 1 (2026-05-19)

##### Frontend (Encrypted PDF Open Flow)
- Added an app-shell password prompt for encrypted PDF open failures so dialog, drop, and recent-file open flows can retry `open_file` with a user-supplied password
- Kept incorrect-password retries inside the prompt instead of falling back to a generic open-failure toast

##### Documentation
- Marked the encrypted PDF password prompt UI as complete in the README v1.0 checklist and current feature status

#### Sprint: Native Command Coverage 1 (2026-05-19)

##### Backend (Native PDF Editing)
- Rebuilt merge, split, delete, rotate, and reorder outputs with pure PDF object graph rewrites so edit commands avoid PDFium mutation hangs while preserving vector content and selectable text
- Added `lopdf` with default features disabled and raised the direct Rust runtime dependency budget to 13 for the PDF structure editing exception

##### Validation
- Expanded native command smoke coverage across real PDF open/render/search/export, image export, merge/split/delete/rotate/reorder, annotation import/export, and bookmark persistence workflows

#### Sprint: Objective Smells 1 (2026-05-13)

##### Frontend Code Quality
- Removed detector-sensitive async wrapper smells from modal operation and settings initialization workflows while preserving their Promise-based public contracts
- Made toolbar API error reporting return immediately after structured logging and translated toast publication

##### Validation
- Cleared the remaining open `smells` findings in Desloppify and raised objective/verified score to 99.7

#### Sprint: App Shell Structure 1 (2026-05-13)

##### Frontend Architecture
- Extracted viewer geometry calculations into tested runtime helpers for page sizing, visible-page selection, fit zoom, and page scroll targeting
- Moved viewer search execution and match navigation into a tested workflow helper with stale-result protection for overlapping searches
- Delegated sidebar annotation grouping, outline flattening, and stale request gating into tested sidebar data helpers
- Moved app-shell shortcut registration out of the route component into a dedicated app-shell helper

##### Validation
- Replaced timeout-based route integration test settling with deterministic Svelte tick/flush settling

#### Sprint: Native Path And Tests 1 (2026-05-13)

##### Backend (Native Command Boundary Hardening)
- Added shared command-boundary path validation for existing PDF source files, annotation JSON import/export files, output parent directories, and output directories
- Routed open/save, PDF merge/split/edit, annotation file import/export, and text/image export commands through the shared validation helpers before filesystem or Pdfium work
- Hardened recent-file filtering so stale entries only remain visible when they still point to valid PDF files

##### Validation
- Added Rust unit coverage for shared path validation and PDF merge/split preflight validation before Pdfium loading
- Documented the desktop PDF workflow validation gate for native command, IPC contract, and release smoke-test changes

#### Sprint: API Boundary Coherence 1 (2026-05-13)

##### Frontend API Boundary Cleanup
- Standardized annotations and settings on injectable command-client facades matching the PDF and bookmark API client shape
- Moved bookmark DTO ownership into the public API contracts package while keeping the feature-local type entrypoint as a compatibility re-export
- Split shared runtime validator types and guards out of the protocol package so validation code no longer imports through protocol internals
- Renamed runtime handshake APIs and diagnostics around compatibility manifests instead of wire-manifest terminology

##### Documentation
- Updated the contributor API command workflow to require contract DTO ownership, command manifest registration, runtime schema validation, Rust handler registration, and injected-runner client tests

#### Sprint: UI Operation Workflows 1 (2026-05-12)

##### Frontend (Operation Workflow Cleanup)
- Added a shared modal operation runner for merge/split and page reorder workflows so operation state, reset, error, and cleanup behavior follow one path
- Moved contiguous page-index grouping into the page range utility module and reused it for split previews and backend split ranges
- Removed keyboard-event-to-mouse-event casts in page reorder and annotation selection by splitting keyboard handlers from mouse handlers
- Narrowed toolbar action contexts, shared the export dialog/loading workflow, and preserved structured `ApiError` code feedback in toolbar export and rotate failures
- Removed scoped operation-component comments that only restated surrounding structure

##### Validation
- Added focused unit coverage for the modal operation runner, contiguous page range grouping, and toolbar export/rotate error paths

#### Sprint: Settings Startup Lifecycle 1 (2026-05-12)

##### Frontend (Settings Startup Hardening)
- Converted settings init setup exceptions into the store's typed `OperationResult` failure path, including phase metadata for startup diagnostics
- Added an app-shell settings startup boundary so recent-file loading, shortcut registration, and first render continue after settings initialization failures
- Ensured resetting the default settings singleton disposes the previous system-theme listener before replacing the store instance
- Reduced local persisted-settings descriptor repetition in the settings store without changing public settings behavior

##### Validation
- Added focused coverage for synchronous settings init failures, singleton listener disposal, and app-shell startup continuation after settings errors

#### Sprint: Dependency Hygiene 1 (2026-05-12)

##### Build / Dependency Ownership
- Removed direct Rollup platform optional-dependency pins so native Rollup packages remain owned by Rollup's dependency metadata
- Removed the app's direct Rust `base64` dependency and replaced the narrow PNG IPC use case with an internal standard Base64 helper
- Added a dependency-budget guardrail that rejects direct optional pins for toolchain-owned Rollup platform packages

##### Validation
- Added focused Rust unit coverage for the internal Base64 encoder/decoder, including invalid padding handling

#### Sprint: Runtime Feature Parity 1 (2026-05-12)

##### Frontend (README Feature Completion)
- Added sidebar actions for exporting annotations to a user-selected JSON file and importing annotation JSON backups back into the active document
- Wired the toolbar hand tool to real viewer panning instead of cursor-only state

##### Backend / IPC Contracts
- Added file-backed annotation backup commands (`export_annotations_to_file`, `import_annotations_from_file`) alongside the existing JSON-string annotation commands
- Switched open-document identifiers to stable SHA-256-derived UUIDs so SQLite-backed annotations and bookmarks persist across reopen and file moves

##### Documentation
- Aligned the unreleased 1.0.0 feature list with the implemented alpha runtime surface and kept planned features out of release claims

##### Validation
- Added unit coverage for viewer pan deltas, annotation backup command contracts, annotation store backup flows, and stable document IDs

#### Sprint: Stabilization Sprint 10 (2026-03-05)

##### Test Coverage (Frontend + Backend)
- Added comprehensive Vitest unit tests for `src/lib/utils/helpers.ts` covering range parsing/formatting, debounce/throttle timing behavior, date formatting, and keyboard shortcut helpers
- Added Rust unit tests for `parse_doc_id()` validation behavior in `src-tauri/src/commands/file.rs`
- Added Rust unit tests for Adobe date normalization logic in `src-tauri/src/pdf_engine/metadata.rs`

##### CI / Quality Gates
- Added a frontend unit-test step to CI (`npm test -- --run`) so new Vitest coverage runs on macOS, Ubuntu, and Windows pull-request checks

##### Validation
- Verified local quality gates: `npm run lint`, `npm run check`, `npm run build`, `npm test -- --run`, `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test`

#### Sprint: Stabilization Sprint 9 (2026-03-05)

##### Frontend (Sidebar + Toolbar Contract Completion)
- Replaced Sidebar outline placeholder with live data loading from a new `get_outline` backend command, including clickable page navigation entries
- Replaced Sidebar bookmarks placeholder with full CRUD wiring (`add/get/delete`) and interactive bookmark list navigation
- Implemented toolbar rotate-CW action for the active page using `rotate_pages` with save destination selection
- Implemented annotation color swatch popover in the toolbar using the shared annotation color palette

##### Backend (Rust / Tauri)
- Added new `get_outline` command for open documents and registered it in the Tauri invoke handler
- Added new bookmark commands (`add_bookmark`, `get_bookmarks`, `delete_bookmark`) backed by existing SQLite bookmark storage
- Normalized outline/bookmark IPC payload casing to camelCase for TypeScript contract consistency

##### Validation
- Verified local quality gates: `npm run lint`, `npm run check`, `npm run build`, `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test`

#### Sprint: Stabilization Sprint 8 (2026-03-05)

##### Frontend (Settings Lifecycle Hardening)
- Added an initialization lock in `settingsStore` to prevent duplicate concurrent `init()` executions
- Refactored settings startup flow into an internal guarded initializer to keep side effects deterministic
- Added idempotent OS dark-mode listener management so repeated init/reset cycles never accumulate duplicate `matchMedia` listeners
- Ensured `resetAll()` waits for in-flight initialization and cleanly detaches/rebinds the system-theme listener before re-initialization

##### Validation
- Verified local quality gates: `npm run lint`, `npm run check`, `npm run build`, `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test`

#### Sprint: Stabilization Sprint 7 (2026-03-05)

##### Frontend (Theme + UX Stability)
- Fixed runtime theme resolution so `<html data-theme="...">` is always set to an effective `light|dark` value while preserving the user preference in `data-theme-preference`
- Added reactive OS dark-mode tracking for `system` theme selection, ensuring live theme updates stay synchronized with toolbar toggle labels and icon state
- Removed `@ts-ignore` from dropped-file handling and added a safe guard for environments where dropped files do not expose a native absolute path

##### Frontend (Build Reliability)
- Corrected invalid CSS selector/media-query composition in `src/app.css` that produced esbuild CSS warnings during `vite build`
- Simplified dark token application to a valid `[data-theme="dark"]` block driven by resolved theme attributes

##### Validation
- Verified local quality gates: `npm run lint`, `npm run check`, `npm run build`, `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test`

#### Sprint: Stabilization Sprint 6 (2026-03-05)

##### CI / Tooling
- Added ESLint v9 flat configuration (`eslint.config.js`) with Svelte and TypeScript support
- Replaced CI frontend lint placeholder with real lint execution (`npm run lint`)
- Split lint scripts into `lint:eslint` (enforced in CI) and `lint:format` (Prettier debt tracked separately)

##### Frontend Quality
- Added practical baseline lint rules for current Svelte 5 runes code paths and existing component patterns
- Scoped linting to frontend/workspace code while excluding generated/build and `src-tauri` backend directories

##### Validation
- Verified local quality gates: `npm run lint`, `npm run check`, `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test`

#### Sprint: Stabilization Sprint 5 (2026-03-05)

##### CI / Tooling
- Added missing Windows icon resource file at `src-tauri/icons/icon.ico` to satisfy `tauri-build` during Windows clippy/build-script execution
- Removed the final Windows-only CI blocker after macOS and Ubuntu had already stabilized

##### Validation
- Re-ran local Rust lint/test gates and frontend check successfully after icon resource fix

#### Sprint: Stabilization Sprint 4 (2026-03-05)

##### CI / Tooling
- Added explicit Rollup platform binary packages to `optionalDependencies` (`darwin`, `linux`, `win32`) to avoid runner-specific missing-module failures during `npm run check`
- Regenerated `package-lock.json` so GitHub Actions resolves platform-native Rollup packages deterministically across Ubuntu, Windows, and macOS

##### Build Validation
- Revalidated frontend checks with clean `npm ci` installation and `npm run check`
- Kept CI workflow aligned to deterministic install strategy (`npm ci`)

#### Sprint: Stabilization Sprint 3 (2026-03-05)

##### CI / Tooling
- Switched CI dependency install back to `npm ci` with optional dependency inclusion to prevent missing platform-specific Rollup packages on Linux and Windows
- Restored deterministic package installation behavior for cross-platform runners

##### Backend (Rust / Tauri)
- Resolved clippy `-D warnings` failures across command, renderer, text, and storage modules
- Fixed explicit auto-deref and manual clamp lints in page editing/rendering paths
- Updated annotation type parsing helper naming to avoid trait-method ambiguity lint

##### Documentation
- Marked non-runnable Rust doc examples as `ignore` to prevent doctest compile failures in CI
- Kept sprint chronology updated in strict chronological order for stabilization work

#### Sprint: Stabilization Sprint 2 (2026-03-05)

##### CI / Tooling
- Added `package-lock.json` so Node dependency caching is valid in GitHub Actions
- Resolved npm peer-dependency conflicts between Vite and the Svelte Vite plugin
- Updated CI install step to use `npm install --no-audit --no-fund` for stable cross-platform dependency resolution
- Temporarily made lint step non-blocking in CI to prevent false negatives during stabilization

##### Backend (Rust / Tauri)
- Applied repository-wide Rust formatting under `src-tauri` so `cargo fmt --check` passes on macOS, Ubuntu, and Windows runners
- Revalidated backend compile health with `cargo check --manifest-path src-tauri/Cargo.toml`

##### Frontend
- Revalidated frontend type/runtime contract health with `npm run check` (0 errors, 0 warnings)

#### Sprint: Stabilization Sprint 1 (2026-03-05)

##### Frontend
- Fixed page shell wiring to align component contracts (`Toolbar`, `Sidebar`, `Viewer`, `WelcomeScreen`, `MergeSplit`, `PageReorder`)
- Added resilient open-file/open-path handlers and active-document annotation synchronization
- Fixed annotation import IPC payload shape and backend-search integration for viewer search flow
- Resolved Svelte/TypeScript contract issues in settings and annotation derived state usage

##### Backend (Rust / Tauri)
- Added settings command module and registered settings IPC handlers in Tauri invoke router
- Fixed SQLite annotation query lifetime issues and page-editing borrow conflicts
- Updated PDF edit operations for current `pdfium-render` APIs (delete and rotation behavior)
- Reworked metadata extraction against current `pdfium-render` metadata/permissions APIs
- Stabilized `cargo check` startup context requirements (frontend dist path guard and icon availability)
- Updated Tauri event listener usage for v2 event payload APIs

##### Build / Tooling
- Resolved Tauri config key drift and context-generation blockers for local compile checks
- `cargo check` now completes successfully (warnings remain)
- `npm run check` remains at 0 errors (warnings remain)

### Remaining Planned Work
- Packaged OCR engine/tessdata, searchable OCR PDF output, and PDF/A export.
- Cryptographic digital signature creation and certificate validation.
- Signed-plugin verification and runtime plugin execution.

---

## 1.0.0 — Unreleased

### Summary

The initial release of 900PDF — a free, open-source, offline-first PDF viewer and editor built with Tauri v2 (Rust), SvelteKit (Svelte 5), PDFium, and SQLite. Designed for low-bandwidth environments and users who need reliable document tooling without cloud dependencies.

---

### Added

#### Document Viewing
- Open and render PDF files using the PDFium rendering engine
- Smooth page navigation with keyboard shortcuts (arrow keys, Page Up/Down, Home/End)
- Continuous virtual scrolling with hand-tool panning
- Zoom in, zoom out, and fit-to-page / fit-to-width controls
- Full-text search within documents with highlighted matches and result navigation
- Thumbnail panel for visual page overview and fast navigation
- Document outline/table-of-contents panel when the PDF provides one
- Local user bookmark panel backed by SQLite
- Multi-tab support — open multiple documents simultaneously
- Light and dark themes

#### Annotation
- Highlight annotations with toolbar colour selection
- Text-note markers attached to page positions
- Freehand drawing annotations
- All annotations stored non-destructively in a local SQLite database
- Annotations and bookmarks are keyed by a SHA-256-derived document identity so they follow the file if it is moved
- Annotation panel showing all annotations across the document
- Export all annotations to a JSON backup file
- Import annotation JSON backup files

#### Editing
- Reorder pages via drag-and-drop in the page management dialog
- Rotate the current page or selected pages to a user-selected output copy
- Delete pages
- Extract a page range to a new PDF file
- Merge two or more PDF files into one
- Split a PDF into separate files by page range

#### Security
- Password-aware backend/API support for encrypted PDF open flows
- Local-only document handling with no accounts, telemetry, cloud sync, or remote document upload

#### Export
- Export the current page as PNG or JPEG
- Export selectable document text to a plain-text file
- Export annotation backups as JSON

#### Internationalisation
- Full i18n support with language switching in settings
- English (en), French (fr), Spanish (es), Arabic (ar), Swahili (sw), and Hindi (hi) locale catalogs
- Right-to-left (RTL) layout support

#### Performance and Compatibility
- Page rendering optimised for low-end hardware (2015-era dual-core, 4 GB RAM)
- Lazy rendering — only visible pages are rendered at full quality
- Runtime and dependency budget guardrails in CI

#### Platform Support
- Windows, macOS, and Linux installer configuration
- CI coverage for Ubuntu, Windows, and macOS

#### Developer / Community
- Full source code under Apache License 2.0
- Rust backend (`src-tauri/`) with complete doc comments
- SvelteKit + Svelte 5 runes frontend
- CI pipeline (GitHub Actions) running on Ubuntu, Windows, macOS
- Community issue templates (bug report, feature request)
- Contributor guide ([CONTRIBUTING.md](CONTRIBUTING.md))
- Plugin system architecture documented as planned work

---

## Version History Format

This project uses [Semantic Versioning](https://semver.org/):

- **MAJOR** version (1.x.x → 2.x.x): incompatible changes such as database schema migrations that cannot be done automatically, or major UI redesigns
- **MINOR** version (x.1.x → x.2.x): new features added in a backwards-compatible manner
- **PATCH** version (x.x.1 → x.x.2): backwards-compatible bug fixes

Use a single numeric prerelease suffix such as `1.1.0-1` for installer tags. See the [WiX version limits](docs/RELEASE.md).

[Unreleased]: https://github.com/900Labs/900pdf/commits/main/
