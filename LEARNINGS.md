# Learnings

## PDFium render scheduling

- PDFium access is serialized through the shared backend engine mutex. Treat all page dimensions, page renders, thumbnails, search extraction, and export renders as one shared lane.
- The visible page render must be scheduled before background work. Full-document dimension scans or thumbnail sweeps can make the main viewer look permanently stuck because they queue ahead of the page the user is trying to read.
- Sidebar thumbnails should load a small useful window first, then continue slowly in the background. Avoid rendering every page preview immediately on document open.
- Metadata scans should yield after the first page dimensions are available. That gives the viewer enough information to render page 1 and compute fit-width zoom before background dimension loading continues.
- In Svelte runes, an effect tracks synchronous state reads inside helper calls. Do not call `updateVisiblePages()` directly from a zoom/cache invalidation effect unless it is wrapped in `untrack()`, or the effect can subscribe to `pageRenders`, clear the cache after each completed render, and loop forever as "loading".
- Keep thumbnail render requests deduplicated with an in-flight set. Checking only whether a thumbnail has finished is not enough; two effects can request the same page while the first render is still pending.
- Do not background-render every thumbnail in a large document. Load the current page window and the visible sidebar range first; render more only when the user scrolls the thumbnail pane.
- Bound the main page render cache. A Map keyed by page and DPI will otherwise grow to one base64 image per visited page at the current zoom, which is expensive on older machines and large PDFs.
- Guard asynchronous dimension and page render completions with a document/generation token. Closing, switching documents, or changing zoom must invalidate older promises so stale work cannot overwrite current viewer state.
- For nested grid/flex app shells, every ancestor of an internal scroll pane must allow shrinking with `min-height: 0`. If a viewer or sidebar has `overflow: hidden` above it and a flex child keeps its automatic min-content height, the content can render but the intended scroll pane will not scroll.
- `flex: 1` on a component root is not enough unless its direct parent is a flex/grid container that constrains it. The main viewer root also needs `height: 100%` inside the fixed-height app viewer region so its internal `.viewer-scroll` element gets a real viewport height instead of expanding to full document content.
- SVG annotation overlays can be unreliable wheel targets in Tauri/WebKit. Keep an explicit wheel bridge on the main viewer scroll pane so trackpad/mouse wheel deltas always update the intended scroller.
- Do not let current-page synchronization fight user scrolling. Page changes derived from `onscroll` should be marked and ignored by the programmatic "scroll to current page" effect; otherwise the viewer can snap back while the user is trying to scroll.
- Any future render feature should be checked against the same rule: interactive viewport work has priority; full-document work must be throttled or explicitly user-triggered.

## PDF text selection and highlighting

- The main page is rendered as an image, so native browser text selection cannot work until a selectable text layer is positioned above the image.
- Text highlight tools must be driven from text-layer selection geometry, not raw drag rectangles. A yellow drag rectangle only marks an area; it does not prove the selected text was found.
- Annotation SVG overlays sit above the page image and can accidentally intercept selection gestures. In select/highlight modes, pass pointer events through to the text layer; reserve SVG pointer handling for pan, drawing, notes, and shape tools.
- Load text geometry lazily for visible pages and only when select/highlight is active. Text-layer extraction uses the same PDFium/document access lane as rendering, so it should not compete with first-page render work on document open.
- WebKit can visibly paint selected glyphs even when the text layer uses transparent text. Hide native `::selection` glyph paint and draw our own translucent selection rectangles from text geometry so selection looks like a normal app instead of blue duplicate outlines.
- Do not represent text-layer extraction as a visible per-page `loading` state. Keep an in-flight set internally and only publish final text geometry or an error; switching tools should never swap the page image subtree or make the PDF look like it is reloading.
- `annotationStore.createAnnotation()` selects the new annotation and switches the active tool back to `select`. Text highlight creation must capture selected line bounds and the active color before creating annotations so that store side effect cannot interrupt multi-line highlights.
- Continuous tools must opt out of auto-selection after creation. If highlight or freehand drawing selects the created annotation, `syncSelection()` changes the active tool to `select`, so the next drag looks like text selection instead of creating another annotation.
- Annotation undo belongs in the annotation store, not in individual tools. Record create/update/delete mutations there so Cmd+Z works whether the action came from text highlighting, freehand drawing, note editing, moving, or deletion.
- Delete should be handled at the page/document keydown level as well as the SVG layer. SVG focus is fragile in WebKit, so selected annotations should still be removable with Delete/Backspace even if focus sits on the viewer shell.
- Moving freehand annotations must translate the stored PDF-space path points as well as the annotation bounds. Moving only the bounds makes the hitbox move while the visible stroke snaps back on the next render.
- Selection updates should first prove the browser range intersects the current page layer, then scan glyph spans. Scanning every visible page on each `selectionchange` event can make text selection feel slow on large PDFs.
- Annotation IPC structs must use the same camelCase contract as the TypeScript API (`docId`, `pageIndex`, `annotationType`, `createdAt`, `updatedAt`). If Rust structs serialize as snake_case, annotation tools appear to work while dragging but fail on mouse-up because create/update responses fail runtime validation or nested inputs fail deserialization.
- Freehand drawings need durable path geometry, not just a bounding box. Store PDF-space path points in the annotation `content` payload and render from those points so drawings survive mouse-up, zoom changes, and reloads.
- Text notes should support click placement with a default note rectangle. Requiring a drag box makes the comment tool look broken because a normal click creates a tiny zero-size annotation that gets discarded.
- Review metadata belongs on the annotation record, not encoded into note text. Store status as a bounded enum and replies as child rows so sidebar filters, undo/redo, and JSON review packages can round-trip without parsing prose.
- Review packages should be explicit 900PDF JSON with format/version metadata. Do not claim XFDF/FDF support until PDF-native comment semantics, coordinate transforms, and external-reader compatibility are covered by focused import/export tests.
- Keep CI's native PDF smoke gate explicit by platform. GitHub's Windows runner can compile and run Rust unit/bin tests, but the bundled PDFium DLL can fail at process launch with `STATUS_ENTRYPOINT_NOT_FOUND` before the native smoke harness starts; Linux and macOS should carry the real PDFium smoke test until the Windows bundle/runtime is replaced.

## Merge and split workflows

- Tauri 2 native file drops are delivered through `getCurrentWebview().onDragDropEvent()` / `tauri://drag-drop`, not the old `tauri://file-drop` event. If Finder drag-and-drop appears dead in the packaged app while browser-style DOM tests pass, verify the Tauri event path first.
- App-wide PDF drag-and-drop needs the same Tauri webview event path as modal drops. Browser `ondrop` handlers are useful for tests and browser preview, but they are not sufficient evidence that packaged macOS Finder drops work.
- Merge ordering must have explicit controls in addition to drag-reorder. HTML5 drag gestures are not discoverable and can be inconsistent in desktop webviews, so up/down controls are the reliable fallback before calling `mergePdfs()`.
- When lopdf is used to write selected pages, repeated source pages must receive distinct output page object IDs before building the `Kids` array. Referencing the same page object twice can produce invalid or reader-dependent duplicate-page output.
- Page organizer edits should stay non-destructive and reopen-verified. For extract, duplicate, insert, replace, and crop operations, the useful acceptance signal is a saved output that `open_file` can load with the expected page count/order.
- Do not let original-order edit commands run against a visually reordered workspace unless the backend receives a complete mixed page plan. Disable those actions until the reorder is applied, or the saved output can silently fall back to original document order.
- Replacement actions should accept one contiguous target range or reject the request. Non-contiguous replacement can collapse imported pages into the first selected position and produce surprising output order.
- Print options must map to concrete print state and CSS. A page-range dialog is not enough if fit-page, fit-width, actual-size, and custom-scale all resolve to the same printed layout.
- The viewer is virtualized, so print cannot simply unhide requested wrappers and call `window.print()`. Any all-page or ranged print flow must first ask the viewer to render the requested offscreen pages, wait for readiness, and only then invoke the browser print path.

## AcroForm fill workflows

- `pdfium-render` 0.8.x exposes form widgets through page annotations, but it does not provide the mutable document-level AcroForm API needed for reliable filled-copy writes. Use `lopdf` for AcroForm field traversal and object updates, while keeping Pdfium responsible for rendering/open smoke coverage.
- AcroForm field properties are inherited. Form parsing must walk `/Fields` and `/Kids` while carrying `/T`, `/TU`, `/FT`, `/Ff`, `/V`, `/Opt`, and `/MaxLen`; widget rectangles come from page `/Annots` so overlay controls can be positioned in page coordinates.
- Saving checkbox and radio values requires both the field `/V` and each widget `/AS` to be updated. Set `/NeedAppearances true` on the AcroForm so external readers can regenerate appearances when embedded appearance streams are absent or stale.
- After a successful filled-copy save, promote the submitted draft values into the form store's field state before clearing drafts. Otherwise the UI snaps back to the original PDF values even though the output file was written correctly.
- Form features need both contract tests and a native smoke PDF. A small hand-written AcroForm fixture is enough to verify parse, fill, save, reopen, and value round-trip without adding a fixture generator dependency.

## Signatures, stamps, and flattening

- Local signatures and initials are intentionally saved in browser `localStorage`, not a remote account or document upload path. Treat the library as a local convenience cache and keep image data private to the machine.
- Signature, initials, stamp, and watermark placements are represented as encoded `Stamp` annotations until export. That keeps move, resize, delete, selection, undo history, and sidebar annotation behavior on the existing annotation path.
- Flattening must use PDF-space bounds with the same bottom-left origin as the viewer annotation layer. Native drawing offsets bounds by the page CropBox/MediaBox so documents with non-zero page boxes do not shift header/footer or placements.
- Image signatures should match the SVG preview: preserve aspect ratio inside the placement rectangle and preserve PNG alpha through a soft mask instead of blending transparent pixels against white.
- Text signatures and stamps should use PDF base fonts that the viewer also previews. Generic browser fonts such as `cursive` are not a stable export target; use Times Italic for text signatures/initials, Helvetica Bold for stamps/watermarks, and Helvetica for headers, footers, Bates, and normal text.
- Opacity has to be applied through PDF ExtGState resources for both fill and stroke operations. Passing an opacity argument to a helper is not enough if the content stream never emits `/GS... gs`.
- Flattening must never blindly reuse resource names. Source PDFs can already define names like `F900PDFRegular`, `GS900PDF700`, or `Im900PDF1`; the exporter must preserve those references and register new resources under collision-safe suffixed names.
- Rotated page flattening needs an explicit coordinate transform before it is safe. Until that exists, reject non-zero `/Rotate` pages before writing output rather than silently placing signatures, stamps, headers, footers, or Bates labels in unrotated page space.
- Shape flattening needs fill and stroke parity with the SVG annotation layer. Rectangles and circles use separate translucent fill and outline opacity, so exporting only the outline is not visually equivalent.
- Text-note flattening should mirror the compact note icon, not the selected popup. The popup is transient UI state, so writing it as visible page content changes the external-reader appearance.
- Freehand annotations currently preview as a dashed bounding rectangle, so flattening must use the same dash pattern and opacity until durable freehand path geometry is available.
- Signature/initials opacity defaults are separate from stamp opacity. Encoded local signature payloads with no explicit opacity should preview and export at full opacity; stamps can keep the lower annotation opacity.
- Annotation resize modes should parse the corner suffix after `resize-`; checking `mode.includes('s')` matches the prefix and makes north handles move the south edge too. Cursor styling should use explicit handle classes because SVG `nth-of-type` counts all sibling rects.
- Resize clamping must keep the opposite edge anchored. Move operations can slide a box back inside the page, but resize operations should clamp the dragged edge before width/height are computed.
- Keep flatten export as an explicit Save Copy flow. It should append normal page content to a new PDF, then reopen/render/search in native smoke coverage so external-reader fidelity is tested.

## Redaction and document security

- Redaction marks are not normal annotations at export time. Keep them excluded from regular flattening paths; otherwise "flatten annotations" can create a dangerous cosmetic black-box PDF that still contains selectable sensitive text.
- Secure redaction output needs a destructive saved-copy path. Rasterizing redacted pages to image-only page content is an acceptable local baseline when arbitrary PDF content-stream surgery would be riskier, but native smoke must prove the secret is not searchable, not extractable, and absent from raw saved bytes.
- Page boxes matter for redaction burn-in. Search and annotation bounds are page-local, while PDF content can live under a non-zero CropBox/MediaBox origin; replacement image content must draw at the page box `left`/`bottom` origin and tests should include non-zero CropBox pages plus rendered-pixel checks.
- Be explicit about PDF security limits. Current `lopdf` support can read/decrypt some existing encrypted PDFs, but this build cannot write newly encrypted password-protected PDFs; the UI and API must surface unsupported security output rather than pretending permission flags are enforceable security.

## OCR and scanned PDFs

- Keep OCR optional and local unless Tesseract plus tessdata are packaged intentionally. Detect the engine and fail clearly instead of implying built-in OCR on machines that only have the base app installed.
- Use bounded DPI, explicit timeouts, and strict CLI option validation before invoking OCR. Language codes, page segmentation modes, page ranges, and output paths are all command boundaries.
- Searchable OCR PDF output needs a real text-layer writer. Do not claim searchable-PDF export when the implementation only extracts plain text or calls an external recognizer.

## Conversion and import/export breadth

- Treat conversion labels as contracts. Page image batch export, selectable-text TXT/RTF/HTML/XML export, image-to-PDF, text-like-to-PDF, CSV table extraction, and lossless PDF optimization are local deterministic workflows; high-fidelity PDF-to-DOCX/XLSX/PPTX reconstruction is not.
- Do not write placeholder Office files. If a real layout reconstruction engine is absent, the API should return an explicit unsupported result and the UI should say that the lightweight build cannot create DOCX output.
- Table extraction from PDF text is best effort unless the PDF contains real table structure. The current CSV export only promotes selectable text lines with pipe, tab, or repeated-space delimiters, and includes page/table/row metadata so users can audit the heuristic.
- HTML and Markdown imports are converted to simple text PDFs. CSS, images, links, and layout are intentionally stripped until a safe local renderer is added and covered by native smoke tests.
- Lossless optimization must save a separate copy and reject overwriting the open PDF path. It can prune, renumber, and compress PDF objects, but it must not imply visual-quality changes, image downsampling, or guaranteed size reduction.
- PDF compare should be deterministic and local: validate both PDF paths, compare page count first, then per-page rendered image hashes and normalized selectable-text hashes. Avoid writing diff artifacts unless the user selects an output path.

## Batch and CLI workflows

- Batch jobs should call the same native helpers as individual menu actions. A
  batch queue is orchestration, not a second PDF engine; merge, split,
  optimization, export, OCR, and redaction must keep their existing validation
  and saved-copy behavior.
- Cancellation is reliable between jobs, not in the middle of a PDF write. UI
  copy and status handling should say "stop after current" rather than imply a
  partially written native operation can be interrupted safely.
- Batch presets are local workflow templates. Store them in browser
  `localStorage` without document contents, and regenerate job IDs when loading
  a preset into the active queue.
- When the system temp volume is full, run Rust and Node verification with
  `TMPDIR` pointed at a writable directory on a volume with free space. If the
  checkout has room, create `.tmp` with `mkdir -p .tmp` from its root and run
  the command with `TMPDIR="$PWD/.tmp"`.

## Admin policy and plugins

- Treat plugin support as a policy boundary before treating it as an extension
  runtime. The safe first step is local manifest discovery, capability
  validation, and blocked load results; do not execute plugin JavaScript until
  the host sandbox and admin allowlist are both explicit.
- Managed policy files must not weaken the app's offline-first promise. Reject
  local policy files that enable network access or automatic update checks, and
  keep plugin capabilities free of any network/system-resource grants.
- Admin policy should be enforced at native command boundaries, not only exposed
  as status. For Sprint 12, open/save paths and OCR export paths check the
  managed allowlist, and OCR commands stop before engine discovery or rendering
  when policy disables OCR.
- Do not report an allowlisted plugin manifest as executable or explicitly
  allowed while signed-plugin verification is unimplemented. The honest proof of
  concept state is validated manifest metadata with a blocked load result.

## Direct content editing

- Direct editing is additive PDF overlay work, not Word-like reflow. Text boxes, images, shapes, and link annotations can be appended to saved copies in page coordinates; arbitrary deletion or replacement of existing text/image/shape stream operators remains unsupported unless the original operator structure can be rewritten safely.
- Link annotations need `/URI` stored as a literal PDF string. In `lopdf`, bare Rust strings in `dictionary!` become PDF names, which makes external URI inspection and URL-based deletion unreliable.
- Direct-edit smoke tests should inspect saved PDF objects externally: page content must include the new text/shape/image draw operators, resources must include the image XObject, and page annotations must include the link action.
- Direct-edit commands must reject existing output paths, not just the open source PDF. The API is a saved-copy workflow and must not silently clobber unrelated PDFs selected by accident.
- Base-font text boxes are ASCII-only until an embedded-font/Unicode text path exists. Reject non-ASCII at both UI and native boundaries instead of writing text that external readers may render incorrectly.

## Accessibility and navigation inspection

- Accessibility checks should report native PDF facts separately from best-effort warnings. `MarkInfo`, `StructTreeRoot`, catalog language, title metadata, link annotations, image XObjects, and page boxes are inspectable; real WCAG contrast and image alt-text association remain best-effort unless structure-tree mappings and rendered-background sampling are added.
- Page-box inspection should show inherited boxes explicitly. Missing CropBox/BleedBox/TrimBox/ArtBox is not inherently corrupt, but users need to see which geometry viewers and print workflows will fall back to.
- Measurement tools should stay in PDF points at the native boundary and derive inches/millimeters from 72 points per inch in the client-facing result, so downstream UI can format without changing geometry semantics.

## Sidebar layout

- The four sidebar tabs need a practical minimum width of about 300 px. A persisted 260 px sidebar can clip "Annotations", so normalize older narrow widths upward and allow tab-strip horizontal scrolling for narrower edge cases.
