# 900PDF

900PDF is a free, open source PDF viewer and editor for the desktop. Read a document, fill in a form, mark up a draft or combine several PDFs offline. You don’t need an account or a subscription.

> **[1.0.0 source release candidate](CHANGELOG.md)** · The feature set is frozen for testing. [Build from source](#quick-start) on Windows, macOS or Linux. There are no published installers yet. Work on copies of important documents and check the result in another reader before sharing.

## Why we built it

A school may need to print one page of a workbook. A small business may need to fill in a supplier’s form and send it back. Both should be able to do that on an ordinary laptop, even when the internet is down.

[900 Labs](https://github.com/900Labs) builds open source tools for people and communities priced out of subscription software. We designed 900PDF to keep everyday PDF work on your computer.

## What works today

| Task | What you can do |
| --- | --- |
| Read | Open PDFs in tabs, search selectable text, follow the document outline and add bookmarks. Use thumbnails, zoom and light or dark mode. |
| Review | Highlight text, draw freehand, add notes and reply to comments. Compare two versions page by page using rendered images and selectable text. |
| Organize | Merge or split files. Reorder, rotate, crop, duplicate, extract or delete pages. Insert blank pages or insert and replace pages from another PDF. |
| Fill and mark | Fill supported PDF forms. Add visible signatures, initials, stamps and watermarks. Inspect signature fields. |
| Edit | Add text boxes, images, shapes and links over existing pages. Move, resize or delete supported objects and replace simple text. Inspect page boundaries, tags and document metadata. Measure distances and areas. Edit or scrub metadata in a copy. |
| Export | Save one page or a batch as PNG, JPEG or TIFF. Export editable DOCX from text or scanned pages, or save text as TXT, RTF, HTML or XML. Review simple tables and export them as CSV or Excel workbooks. Save an optimized copy without downsampling images. |
| Create | Turn PNG or JPEG files into a PDF, one image per page. Convert TXT, Markdown or HTML to a simple text PDF. |
| Protect | Set or change PDF passwords and choose whether readers may print, copy or modify a document. Save a protected or unprotected copy. [Check digital PDF signatures offline](./docs/SIGNATURES.md). |
| Print | Choose page ranges and scaling, then print through your system dialog. Cancel while pages are being prepared. |

Production builds include **Tesseract** and English for offline recognition. You can [add other languages](./docs/OCR.md) locally. Development builds use a system installation of Tesseract with PDF support. Use **OCR → Save searchable PDF** to select one or more installed languages and, optionally, a page range. The new copy keeps every page and adds invisible text to recognized scans. Pages with selectable text are skipped by default. You can also export plain text.

For a scan with a selectable header or page number, choose **Recognize scans on pages with text**. The app masks existing text in a temporary image before recognition. The original page remains visible in the copy. Review words close to existing text because the mask can hide part of a nearby word.

Watch the page counter while the copy is prepared. Choose **Cancel** to stop before the new file is put in place. If cancellation succeeds, an existing destination stays intact. The original PDF still needs to fit in memory. Review the result before relying on it. Recognition can misread words, and no copy is written if OCR finds no new text. Use an unencrypted PDF and apply any pending redactions first.

### Exporting text and tables

TXT, RTF, HTML, XML and table CSV exports skip invisible text layers by default. To export words recognized on a searchable scan, choose to include invisible text for that export. This can include other invisible text too. You can still search the PDF without changing this setting.

Choose **Export → Review tables (CSV or Excel)** to compare detected rows with the original pages before saving. For scanned invoices, enable [offline OCR](./docs/OCR.md#reviewing-tables) and select the installed languages. Check flagged cells, identifiers, totals and pages without tables. Review can miss errors. Saving checks the rows again and requires a new file.

Choose **Save Excel workbook** for an editable `.xlsx` file. Each table goes on a separate sheet named for its page and table number. Yellow cells mark uncertain recognition. All values are text, including amounts, leading zeros and entries starting with `=`. Check amounts and convert them to numbers in your spreadsheet before calculating totals. The workbook supports up to 256 tables.

The quick CSV and batch commands use existing text. For an image-only document, [create a searchable PDF](./docs/OCR.md) before using those commands. With no eligible text, they stop and leave the destination untouched. A quick CSV export can still contain only a header when there is text but no table.

Table CSV uses the same alignment checks as [Word export](#exporting-an-editable-word-document) for simple tables. It also looks for pipes, tabs or repeated spaces between cells. The first three columns identify the original page, table and row. Check the reported pages without tables and compare totals against the PDF. CSV preserves the source values. Import columns as text to keep leading zeros in identifiers such as `0017` and avoid interpreting values as formulas.

When a page mixes visible and invisible text, only visible text supplies the column positions. Opting in can still include delimited rows from the invisible layer. Check for duplicate values if the two layers overlap. On a page with only invisible text, opting in also enables alignment checks.

The filter cannot remove sensitive information reliably. For example, text behind a picture or a white rectangle can still appear in the export. [Apply redactions](#redaction-limits) first and check the exported file before sharing it.

### Exporting an editable Word document

Choose **Export → Word document (.docx)** and save to a new file. 900PDF turns selectable text into editable paragraphs, estimates headings and inserts page breaks. 900PDF uses the displayed page orientation, including quarter-turn rotations and crops. Column and table detection works when the text appears upright and reads left to right in Latin, Greek or Cyrillic script.

- Two clear columns become a single flow of text, left column first.
- Regularly aligned rows can become a table with editable cells. Detection covers 3 to 128 rows and 2 to 12 columns. In a two-column table, the right column needs numbers below the first row.
- On simple pages with upright selectable text, 900PDF can place separate logos and figures between paragraphs as inline pictures. It uses pixels from the displayed page. Pictures that overlap text, extend beyond the crop or serve as backgrounds are skipped.

Check the picture count after saving. The export can include up to 128 pictures, with a limit of 8 MiB per picture and 32 MiB in total. Large or complex pages can reach the processing limits earlier. Compare the reading order, picture placement and cell values with the original. Word may reflow the text. Sideways and right-to-left text use the simpler paragraph export. Uneven rows, merged cells and complex layouts can become ordinary paragraphs. Complex artwork may be omitted.

For scanned pages, turn on **Recognize scan pages with OCR** and [select the installed languages](./docs/OCR.md#editable-word-copies) in order, starting with the main language. The app recognizes text offline. Clearly aligned invoice rows can become editable table cells. Check quantities, decimal separators and totals against the original. Uncertain layouts stay in paragraphs. You can follow the page counter and cancel before the new file is saved.

By default, Word OCR skips any page that already has text. If a scanned invoice has a selectable header or page number, turn on **Recognize scans on pages with text**. The app masks existing text in a temporary image and adds newly recognized words directly to the Word copy. Check words near the masked areas because recognition can miss them.

To use an existing OCR layer, choose **Include existing invisible text layers (such as OCR)**. This separate option starts off. Recognizing mixed pages does not turn it on.

Even with invisible layers excluded, text covered by other artwork or hidden by a clipping path may appear in Word. Apply redactions to the PDF first and review the Word file before sharing it.

Use an unencrypted PDF with at most 1,000 pages and a file size of up to 256 MiB. Pages without exported text stay blank. If every page is blank after extraction and any requested OCR, 900PDF saves no Word file. Check recognized names, accents and amounts against the scan.

### Checking an archival PDF

Choose **Export → Check PDF/A-2b** to check the saved file offline with [Java and veraPDF](./docs/PDFA.md). Try **Preserve original selectable text** on simple pages with regular Helvetica, Courier or Times-Roman. A page may start with separate Helvetica-Bold or Times-Bold headings above the regular text. All fonts must use standard Type 1 definitions with explicit WinAnsi encoding. Cropped pages and quarter-turn rotations can qualify when the lines read upright on screen. The app checks visible text and its position, builds a new selection layer without OCR and reopens the copy to verify it. If that check fails, you can choose a different method.

For a scan, choose **Make searchable with OCR** and select one or more [installed languages](./docs/OCR.md). Pick the main language first, such as `swe` followed by `eng` for a mostly Swedish document with some English text. Review the recognized words and numbers after saving. Choose **Image-only copy** if you do not need search. All three methods turn the page artwork into 150 dpi images. They lose original fonts, links and accessibility tags. The app saves a new file only after it passes validation.

### Editing a page

Open **Insert → Inspect objects** to select a text run, picture or shape. When the editor recognizes the object, you can move it, resize it or delete it. For one edit, choose **Save copy**.

You can edit supported objects on cropped pages and pages rotated by 90°, 180° or 270°. Measure from the lower left of the page as you see it. X increases to the right and Y increases upward, in PDF points. To move an object 12 points to the right, add 12 to X and leave Y unchanged. Leave some space at the edges for thick strokes and letters that extend below the baseline.

Use **Insert → Replace text** to replace one complete, unique run of printable ASCII in standard Helvetica or Courier. For accented text such as **Ångström** or **café**, choose a local static TrueType font that covers the new text. Use one script per replacement, either Latin, Greek or Cyrillic. A selected font requires an unscaled text run of 6 to 240 points. The app keeps the original baseline, size and color. A missing glyph or text extending beyond the visible page stops the save. Longer replacements can overlap nearby objects because the surrounding text stays in place. Check the result before sharing. After you reopen the copy, the new embedded text no longer qualifies for standard-font replacement.

For several edits, choose **Add change** after each one. Switch pages inside the editor to continue. You can undo and redo changes before saving. Changing the same object again replaces its previous entry. Review the list and choose **Save copy** with a new file name. This also includes a valid change you are still editing. The editor saves up to 512 objects in one copy. If the original has changed or any edit cannot be applied, the app leaves the files untouched.

For new text in other scripts, choose **Insert → Text box** and select a local static TrueType font that covers the characters. Use one line and one writing direction per box. Text boxes and replacements embed the full selected fonts, up to 16 MiB each and 32 MiB in total. Check the font licenses before sharing the PDF.

Use **Insert** to add a text box, image, shape or link. Check its position and size before saving the copy. These controls use the same visible page coordinates on cropped and rotated pages. Text and pictures appear upright as you view the page.

**Deleting an object is not secure redaction.** Use the [redaction workflow](#redaction-limits) to remove sensitive information.

### Passwords and permissions

Protection works on the saved file in the active tab. Save form entries and annotations, apply redactions and reopen the resulting PDF first.

Choose **Protect → Password Protect** and enter two different passwords. Share the opening password with the reader and keep the owner password for future changes. Select the permissions to grant, then save a copy. Anyone who can read the original still has access to it.

Open the protected copy and use **Protect → Change Password and Permissions** or **Remove Password**. Both require the current owner password and write a separate file. These actions support standard AES-256 revision 6 PDFs with a nonempty opening password, including copies created here. Digitally signed files and PDFs with pending redactions are refused. For protected originals, remove protection before marking the copy for redaction.

Readers vary in how they honor permission requests. Keep sensitive content out of any document you share.

## Quick Start

### Prerequisites

Install Git, [Node.js](https://nodejs.org/) 22.17 or newer in the 22.x series or Node.js 24.x, npm 9 or newer and [Rust](https://rustup.rs/) 1.94 or newer.

- **Windows x64** requires the Visual Studio **Desktop development with C++** workload and Microsoft Edge WebView2 Runtime. Use Git Bash from Git for Windows for the commands below.
- **macOS** requires macOS 12 or later on Intel or Apple Silicon. Install the Xcode Command Line Tools with `xcode-select --install`.
- **Linux** requires GTK 3 and WebKitGTK 4.1. On Ubuntu or Debian, install the development packages below.

```bash
sudo apt update
sudo apt install -y build-essential curl wget file libssl-dev \
  libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev
```

### Run the desktop app

The first build normally needs internet access to download dependencies. The [PDFium installer](src-tauri/resources/pdfium/README.md) checks the renderer and its license files for your platform.

```bash
git clone https://github.com/900Labs/900pdf.git
cd 900pdf
npm ci
npm run pdfium:install
npm run tauri:dev
```

When the window opens, drag in a copy of a PDF or use the file picker. Try highlighting a sentence, choose **Save As** and give the copy a new name. Open the copy in another reader to check the highlight.

## Saving and sharing

Your working annotations stay in a local database until you embed them in a PDF or export them. Your personal bookmarks stay local.

| If you want to… | Use |
| --- | --- |
| Share annotations with another PDF reader | **Save As** to embed supported annotations, or **Flatten Copy** to make them part of the page. |
| Send back a completed form | **Forms → Save Filled Copy**. Regular **Save As** does not write your form entries. Force quitting can lose drafts. |
| Make a spreadsheet of comments | **Annotations → Export Review CSV** lists all local annotations and replies, including threads hidden by filters. Use the thread number to group replies. |
| Back up annotations | **Export Annotations** and **Import Annotations** for a plain JSON array. |
| Exchange comments and replies | **Export Review** and **Import Review** for a review package. Both export formats use `.json`, so match the import command to the export. |
| Remove sensitive content | Mark the areas, then use **Apply Redactions** and inspect the new PDF. See [redaction limits](#redaction-limits) before sharing. |

**Save As** and **Reorder** can change an ordinary unsigned PDF if you select its path. For [digitally signed files](./docs/SIGNATURES.md#keep-the-original-signature), choose a separate file. A clean Save As copies the signed bytes exactly. Reordering pages or embedding annotations can invalidate signatures in the new copy.

For other page edits, choose a separate file. Split parts and numbered page images need unused names. If another program replaces the original, export your annotations and record form entries separately before reopening it. For an unsigned, unencrypted PDF, you can also try Save As with a new filename to recover the open version. If the destination changes during export, check that file before retrying.

### Redaction limits

**Cropping leaves the underlying content in the file.** Ordinary **Save As** keeps pending redaction marks as annotations. Search for words, email addresses or phone numbers, or use a custom regular expression. Check each mark before applying it.

Apply pending redactions and reopen the saved copy before exporting. The desktop app checks local marks and marks in the PDF for text, OCR text, table and image exports. A command-line batch reads the PDF on disk and cannot see marks that exist only in the desktop app. Always give it the redacted copy.

**Apply Redactions** uses the marks in your local list. Each mark saved in the PDF needs one local rectangle that fully covers it. If a thin mark is refused, enlarge the rectangle and check its placement. If the PDF contains other pending marks, ask its creator for a permanently redacted copy or apply them in the editor that created them. Reopen and check the result.

Applying redactions creates a separate PDF. It turns marked pages into images with the marks burned in, removes selectable text on those pages and drops the document outline. Other pages can still contain the same information. Check every page and review the metadata before sharing. The original file retains its contents.

The app refuses redaction on encrypted or tagged PDFs, interactive forms, files with attachments, associated files or alternate presentations, and documents that retain references to the original marked content. Recreate search marks from older builds on rotated or cropped pages.

<details>
<summary>Forms, signatures and editing limits</summary>

- Form drafts stay in their tab. When you close a tab, save a filled copy, discard the edits or cancel. If you change tabs or edit the form while choosing a path, start the save again. Password fields and multi-select lists are read-only. Printing stops if it would expose part of a cropped value or cover an unsupported control.
- Simple text, choice and checkbox fields in flat forms can be duplicated independently. Nested fields and signature widgets can prevent duplication. Check non-ASCII values in the recipient’s reader and re-enter garbled values from older builds.
- To include ink with visible signatures, initials, stamps and watermarks, open **Insert → Sign / initials**. Under **Flatten Copy**, choose **All markups**, then **Save flattened copy**. Check their positions on the page as displayed, including cropped pages at 90°, 180° and 270°. Signature and stamp text shrink to fit. Enlarge the box if the text looks too small.
- Page numbers, headers, footers and Bates labels follow the displayed edges. When two of these labels would overlap, the next moves inward. If they cannot fit, saving stops. Try shorter labels or turn off numbering. Check the copy for overlap with the original page content.
- With the [optional local checker](./docs/SIGNATURES.md), choose **Protect → Check digital PDF signatures** to see whether a signature matches the saved bytes, whether later changes exist and whether the certificate is within its validity dates. A match cannot establish who signed the document.
- A visible signature is a graphic or text. 900PDF cannot create digital signatures. For lettering outside WinAnsi, use **Signatures → Source → Image** with a PNG or JPEG. Text-to-PDF conversion also requires WinAnsi characters.
- If the app cannot protect unsaved changes on close, form and page object editing stay disabled. You can still read and search.
- New text and images are overlays. Editing existing content is limited to [simple objects](#editing-a-page). Objects with complex transformations can remain read-only. Early alpha drawings stored only as rectangles retain that appearance.
- Use Undo and Redo for annotations in the active tab. Switching documents clears the undo history. On Windows and Linux use Ctrl+Z and Ctrl+Shift+Z. On macOS use Command+Z and Command+Shift+Z.
- Open password-protected PDFs with the document password. When you enter a password, the renderer holds the file in memory until you close it. **Save As** preserves encryption when copying without local annotations. Other operations that rewrite encrypted PDFs, including merging, optimizing and filling forms, remain blocked even if the file opens with an empty password.

</details>

## Privacy and local data

900PDF processes documents on your computer. It has no telemetry, cloud sync or document upload service. Printing uses your system’s print service. Check the selected printer and any synced destination folders before handling sensitive files.

Annotations and bookmarks follow the PDF’s content hash. Identical copies open in separate tabs but initially share local notes and bookmarks. The app also keeps settings and recent file details locally. Saved signature presets use the desktop webview’s local storage. Diagnostic output can include file names and paths. See [local data and temporary files](SECURITY.md#local-data-and-temporary-files) for details.

<details>
<summary>Where to find the SQLite database</summary>

- Windows · `%APPDATA%\org.ninehundredlabs.ninehundredpdf\900pdf.db`
- macOS · `~/Library/Application Support/org.ninehundredlabs.ninehundredpdf/900pdf.db`
- Linux · `$XDG_DATA_HOME/org.ninehundredlabs.ninehundredpdf/900pdf.db`, typically under `~/.local/share`

</details>

Administrators can restrict file locations and OCR with a local [admin policy](./docs/ADMIN_POLICY.md). The app can inspect [plugin manifests](plugins/README.md). It does not execute plugin code.

## Batch processing

Queue merges, splits, lossless optimization, page images, text or CSV exports, OCR and redaction. Select **TIFF** under **Export → Image format** or in the batch queue for a lossless image per page. The command-line `exportImages` job accepts `tiff` and `tif`. Save a preset to repeat a workflow. Later jobs can read earlier outputs. Give each job a distinct output path.

Set the invisible text option separately for each text or table CSV job. Loading a desktop preset or retrying after a failure or stop leaves this option off. Check old workflows that depend on a scan’s existing OCR layer.

In a command-line plan, add `"includeHiddenText": true` inside the `operation` of an `exportText` or `exportTables` job to include the layer. Omitting the option excludes it, including in older plans. A saved plan containing `true` includes the layer each time you run it.

With the desktop executable on your path, run `ninehundredpdf batch --plan plan.json --json`. This example exports selectable text. Replace the sample paths with absolute paths on your computer and use an unused output name.

```json
{
  "jobs": [
    {
      "id": "extract",
      "operation": {
        "kind": "exportText",
        "inputPath": "/data/sample.pdf",
        "format": "txt",
        "outputPath": "/data/sample.txt"
      }
    }
  ]
}
```

## Roadmap

### Before the first release

The [1.0.0 candidate](docs/RELEASE.md#source-candidate) is open for testing. We are focusing on fixes, compatibility and packaging. The [installer rehearsal](https://github.com/900Labs/900pdf/actions/runs/52524274577) tested all four build targets. Linux and Windows used temporary signing credentials. The Mac checks ran without a Developer ID.

- **Linux** · Both Linux packages rendered a PDF and exported text offline on Ubuntu 24.04 x64. The [Linux rehearsal](docs/RELEASE.md#linux-package-rehearsal) checks the transferred files, installed Debian package and extracted AppImage in clean offline containers on Ubuntu 22.04, Ubuntu 24.04 and Debian 12. It also checks page order in a second reader.
- **Windows** · On the hosted Windows x64 runner, the checks signed the MSI with a temporary certificate, installed the app, verified the files and uninstalled it.
- **macOS** · On Intel and Apple Silicon Macs, the checks mounted the disk images read-only and inspected the app and renderer.

Before offering downloads, we still need production signatures and installed tests for each platform we ship, including notarization for macOS. Target systems include Windows 10 and 11, macOS 12 and newer, Ubuntu 22.04 and 24.04, and Debian 12. Older systems, low-memory hardware and physical printing still need testing. See the [release checklist](docs/RELEASE.md) and [compatibility matrix](COMPATIBILITY_MATRIX.md#900pdf-release-targets).

### Planned for 1.1

- Improve Office layout conversion and support more fonts and layouts in selectable archival copies.
- Create digital PDF signatures and validate certificate chains.
- Add plugin support and extend language coverage.

### Longer term

The 2.0 roadmap includes sharing annotations over a local network and a scripting API. Future editing work includes complex text layouts and additional font formats.

## Development

The desktop app uses Tauri 2 and Rust, with a SvelteKit and TypeScript interface. PDFium renders pages, `lopdf` handles structural edits and SQLite stores local working data. See the [architecture guide](CONTRIBUTING.md#architecture-guide) and [performance budget](PERFORMANCE_BUDGET.md).

The direct Rust dependency limit increased from 18 to 19 to package editable Word documents locally with `zip`. Excel export uses the same package. Default features are disabled. LibreOffice is used only for testing.

After [setup](#quick-start), run the core checks from the repository root.

```bash
npm run check
npm run lint
npm run guardrails
npm test -- --run
cargo test --manifest-path src-tauri/Cargo.toml --lib --bins
npm run test:e2e:native
```

For browser tests, install Chromium with `npx playwright install --with-deps chromium` on Ubuntu, then run `npm run test:e2e` and `npm run test:e2e:production`. See the [testing guide](CONTRIBUTING.md#testing) for details. Use `npm run tauri:build` for an optimized local build.

### Internationalization

Choose **Language** in the toolbar for English, French, Spanish, Arabic, Swahili, Hindi, Brazilian Portuguese, Amharic, Bengali or Swedish (**Svenska**). The app saves your choice. Arabic switches the interface to right-to-left. Some labels and native errors may appear in another language.

The interface and [OCR languages](./docs/OCR.md) are independent. Choosing Swedish (`sv`) leaves the OCR settings alone. To read Swedish scans, install the `swe` model and select it when running OCR.

<details>
<summary>Add a language</summary>

1. Copy [en.json](src/lib/i18n/en.json) to a new catalog such as `vi.json`. Translate values and preserve keys and placeholders.
2. Add `settings.languageOption.vi` and `settings.languageNative.vi` to every catalog and the [schema](src/lib/i18n/contracts/schema.ts). Use the new language code in place of `vi`.
3. Register the name keys and text direction in [LOCALE_INFOS](src/lib/i18n/contracts/locales.ts) and add a [catalog loader](src/lib/i18n/registry/catalog-loaders.ts).
4. Run `npm run check`, `npm test -- --run src/lib/i18n`, `npm run build` and `npm run guardrails:bundle:ci`. Production builds share one set of translation keys and verify that each local catalog can be reconstructed exactly.

</details>

### Contract governance

Identify the owners of shared API, localization and store interfaces in [CODEOWNERS](.github/CODEOWNERS) or name the maintainers in the pull request. Get approval from at least one owner of each affected interface. Keep public version markers aligned with the [boundary registry](src/lib/contracts/governance/versions.ts). Use patch versions for unchanged interfaces, minor versions for compatible additions and major versions for breaking changes.

Flag breaking changes in the pull request and document migration steps in the [changelog](CHANGELOG.md). Deprecate an interface for at least one release cycle before removing it. Update runtime validation and tests for both sides of each changed interface, then run the checks above.

## Contributing and support

**Report security problems, sensitive data exposure and document loss privately** using [SECURITY.md](SECURITY.md).

Use [GitHub Issues](https://github.com/900Labs/900pdf/issues) for setup questions, feature requests and other bugs. For bugs, include your operating system, the commit, steps to reproduce the problem and a small sample made with invented data. Remove private details from screenshots and logs.

Translations, compatibility tests and focused fixes are welcome. Read the [contribution guide](CONTRIBUTING.md) and [code of conduct](CODE_OF_CONDUCT.md).

## License

900PDF is licensed under the [Apache License 2.0](LICENSE). See [NOTICE](NOTICE) for attribution and the [PDFium notices](src-tauri/resources/pdfium/README.md) for bundled third-party licenses.
