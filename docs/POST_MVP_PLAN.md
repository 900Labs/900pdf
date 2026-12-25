# 900PDF Post-MVP Plan

This plan covers the work after the current alpha/MVP surface. It is intentionally
benchmarked against mainstream PDF apps while preserving 900PDF's core product
constraints: offline-first, no accounts, no telemetry, no document uploads, and
low-resource desktop support.

## Current Baseline

The current app already covers the first usable PDF workstation layer:

- Open, render, search, zoom, pan, and navigate PDFs.
- Sidebar thumbnails, outlines, bookmarks, and local tabs.
- Local annotations, basic annotation import/export, and annotation embedding.
- Merge, split, reorder, rotate, and delete pages.
- Password-aware encrypted-open flow.
- Page image export and selectable-text export.
- Signed-release and native-command smoke-test guardrails.

## Benchmark Summary

The durable competitive gaps are not obscure. Major PDF apps converge around the
same clusters:

- Adobe Acrobat markets edit text/images, page organization, merge/split,
  markup, crop, conversion, forms, signing, redaction, password protection, and
  collaboration/review as core feature families:
  https://www.adobe.com/acrobat/features.html
- Foxit positions its editor around create/edit/convert/organize/protect,
  fill/sign/share, OCR, and enterprise security/compliance:
  https://www.foxit.com/pdf-editor/
- PDF Expert emphasizes editing, reading, annotating, filling forms, combining,
  signing, OCR/enhance, crop, and scan cleanup:
  https://pdfexpert.com/features
- PDFgear stresses offline direct text editing, markup, signing, OCR conversion,
  object/image insertion, page organization, forms, and no-watermark export:
  https://www.pdfgear.com/pdf-editor-reader/

900PDF should compete by being the trustworthy offline alternative, not by
copying cloud sync, account systems, remote AI, or signature-tracking services.

## Non-Negotiable Product Constraints

- No default network access.
- No telemetry, analytics, crash upload, or document upload.
- All user document content remains local unless a future plugin explicitly
  changes that and is disabled by default.
- Every native command has a TypeScript command contract, runtime validator,
  Rust handler registration, native smoke coverage where practical, and docs.
- Full-document work is explicit, cancellable where possible, and lower priority
  than visible-page rendering.
- New heavy dependencies require an explicit performance-budget exception.

## Sprint Sequence

Progress percentage is based on 12 implementation sprints. Planning and release
administration are not counted as product completion.

### Sprint 1: Text Selection and Annotation Workflow

Goal: make reading, selecting, copying, highlighting, drawing, and undoing
annotations feel like a real PDF app.

Scope:

- Native text selection/copy behavior from the overlay text layer.
- Highlight from selected text geometry, including multi-line selections.
- Annotation undo/redo for create, update, and delete.
- Continuous tools should not bounce back to select after every action.
- Delete/Backspace works from viewer focus, not only SVG focus.
- Durable freehand path behavior and note placement fixes where feasible.

Acceptance:

- A selectable-text PDF supports copy, highlight, undo, redo, delete, and
  repeated highlighting without losing tool state.
- Focused unit tests and `npm run check` pass.

### Sprint 2: Page Workspace Completion

Goal: make page operations complete enough for office/admin workflows.

Scope:

- Thumbnail multi-select and selected-page operations.
- Extract selected pages.
- Duplicate pages.
- Insert blank pages.
- Insert/replace pages from another PDF.
- Crop margins.
- Real print flow with page range and fit/scale options.

Acceptance:

- A 100+ page PDF can be rearranged, extracted, duplicated, cropped, printed,
  saved, and reopened in another PDF app with expected page count/order.

### Sprint 3: Forms Fill and Save

Goal: support common government, school, clinic, and business forms.

Scope:

- Detect AcroForm fields and expose them in the viewer/sidebar.
- Fill text, checkbox, radio, combo/list, and date-like fields where supported.
- Save filled copies.
- Form validation/error states.
- Native smoke fixtures for filled output.

Acceptance:

- A representative fillable form can be completed, saved, reopened, and verified
  in Acrobat/Foxit/Preview.

### Sprint 4: Signatures, Stamps, and Flattening

Goal: provide practical local signing without cloud e-signature dependency.

Scope:

- Saved local signature/initials library.
- Signature image/text placement, resize, delete, and reuse.
- Flatten signatures, stamps, watermarks, and selected annotations into output.
- Header/footer and page numbers.
- Bates numbering for legal/admin workflows.

Acceptance:

- A user can sign and stamp a PDF, flatten it, and send a copy that looks the
  same in external PDF readers.

### Sprint 5: Redaction and Document Security

Goal: protect sensitive information correctly, not cosmetically.

Scope:

- Mark text/area redactions.
- Apply irreversible redaction that removes underlying text/content.
- Search-and-redact for exact text, emails, phone-like numbers, and custom
  patterns.
- Password protect, remove password, change password.
- Permission flags where the PDF standard supports them.
- Metadata inspector/editor and metadata scrub.

Acceptance:

- Redacted content is not searchable, selectable, or exported as text.
- Password/security output opens correctly in external PDF apps.

### Sprint 6: OCR and Scanned PDF Support

Goal: make image-only PDFs searchable and useful offline.

Scope:

- Offline OCR engine evaluation and dependency-budget decision.
- OCR visible page first; full-document OCR as explicit background job.
- Searchable PDF output.
- OCR text export.
- Deskew, rotate detection, contrast cleanup, crop margins, and split double-page
  scans where practical.
- OCR language selection.

Acceptance:

- A scanned fixture becomes searchable offline without violating performance and
  installer-size budgets.

### Sprint 7: Conversion and Import/Export Breadth

Goal: cover the document conversion workflows users expect from PDF editors.

Scope:

- PDF to DOCX, HTML, image batch, and improved TXT/RTF/XML.
- Table extraction to CSV where feasible.
- Image files to PDF.
- Text/HTML/Markdown to PDF where feasible.
- PDF compression/optimization with clear quality controls.

Acceptance:

- Conversions are honest, deterministic, documented as best-effort where needed,
  and covered by fixtures for simple and moderately complex documents.

### Sprint 8: Direct Content Editing and Objects

Goal: support practical in-place edits without overclaiming Word-like reflow.

Scope:

- Add text boxes as real PDF content overlays.
- Insert PNG/JPEG images into page resources as XObjects.
- Add basic shape objects as flattened page content.
- Add and delete matching link annotations.
- Keep arbitrary existing text replacement explicitly unsupported unless the
  original text operators can be rewritten safely.
- Save direct edits only to new output files; do not overwrite existing PDFs.
- Inspector for fonts, colors, and object bounds.
- Queue supported changes across pages and undo or redo before one save.
  Verify the original document revision and every selection before writing.

Acceptance:

- Simple text, image, shape, and link edits persist into a PDF copy and are
  visible or inspectable in external PDF readers/tools.

### Sprint 9: Review, Comments, and Compare

Goal: support offline review loops by email, USB, or shared folders.

Scope:

- Comments panel with filters by page/type/status.
- Annotation replies and status: open, resolved, accepted, rejected.
- Review package export/import as a local JSON file.
- XFDF/FDF import/export may be documented unsupported when PDF-native
  comment round-trip is unsafe or too large for the sprint.
- Compare two PDFs by page image diff, then text diff.

Acceptance:

- A reviewer can send comments back as a file and the author can import,
  resolve, and compare revisions without accounts.

### Sprint 10: Accessibility, Compliance, and Navigation Tools

Goal: support public-sector and education document quality.

Scope:

- Accessibility checker for tagged/untagged PDFs, missing alt text, reading-order
  warnings, and contrast warnings where feasible.
- Basic tag tree inspection.
- Create/edit bookmarks and table-of-contents entries.
- Link creation/editing.
- Page box inspector: media, crop, bleed, trim, art.
- Measurement tools: distance, area, perimeter.

Acceptance:

- The app can identify common accessibility/compliance problems and create
  navigable PDFs with bookmarks and links.

### Sprint 11: Batch and CLI Workflows

Goal: make 900PDF useful for offices processing many documents.

Scope:

- Local batch queue UI for merge, split, compress, OCR, redact, and export.
- CLI commands for core batch operations.
- Presets stored locally.
- Cancellation, retry, and resumable output behavior.

Acceptance:

- A folder of PDFs can be processed locally with clear progress, failures, and
  reproducible command-line equivalents.

### Sprint 12: Plugin/Admin Policy and Release Hardening

Goal: support controlled deployments and future extension without weakening the
core app.

Scope:

- Local plugin manifest and capability boundary.
- Disabled-by-default plugin runtime proof of concept.
- Admin policy file for schools/governments.
- Locked defaults: network disabled, allowed paths, OCR availability, signing
  policy, and update policy.
- Platform release hardening and compatibility matrix verification.

Acceptance:

- A managed install can enforce local-only behavior and load no plugin unless
  explicitly allowed.

## Completion Definition

A sprint is done only when all are true:

- Code is implemented and verified locally.
- Relevant docs and changelog entries are updated.
- Tests/gates pass or any skipped gate has a documented reason and owner.
- An independent reviewer checked the implementation and verified any requested
  fixes.
- The final diff and verification results were reviewed.
- The sprint is committed, pushed, opened as a PR, squash-merged, and the local
  checkout is advanced to the merged main state.
