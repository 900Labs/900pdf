# Changelog

## 1.0.0

The first desktop release includes a Windows x64 MSI, disk images for both
Mac architectures, and Linux x64 Debian and AppImage packages.
[Download 1.0.0](https://github.com/900Labs/900pdf/releases/tag/v1.0.0)
and [verify your file](docs/INSTALL.md) before opening it.
Windows and Linux packages are unsigned. Mac apps use ad hoc signatures
without Developer ID or notarization. Some systems may block these downloads.

### What you can do

- Open PDFs in tabs, search and select text, navigate by thumbnail, outline
  or bookmark, and print a page range. The viewer renders nearby pages on
  demand and releases distant page images.
- Compare documents, highlight text, draw, and exchange annotations and
  replies. Use **Save As** to embed supported annotations and
  **Save Filled Copy** for form entries.
- Merge, split, extract, insert, duplicate, delete, reorder, rotate and crop
  pages. Add images, text and links, edit supported objects, and flatten
  visible signatures, stamps or watermarks into a copy.
- Protect copies with passwords, apply redactions and inspect saved
  [digital signatures](docs/SIGNATURES.md) offline. Signature checking
  covers supported signed revisions. Trust in a signer and certificate
  chain verification remain outside this version.
- [Recognize scans](docs/OCR.md) locally, including scans with selectable
  headings. Save searchable PDFs, export editable Word documents and
  review table cells beside the original before saving CSV or Excel.
  Check uncertain cells and amounts, especially single digits. All Excel
  cells are text and each workbook supports up to 256 tables.
- Export text, PNG, JPEG or TIFF, run batches, and create PDFs from
  images or simple text. Convert eligible documents to
  [PDF/A-2b](docs/PDFA.md) using the optional local validator.
- Choose from ten interface languages. The interface language and OCR
  models are independent. Packaged builds include English recognition.
  Additional models can be installed locally.

### Fixes during the release audit

- Keep the page in view when zooming or resizing a long document.
- Show existing date text even if it uses a local format. Count supplementary
  Unicode characters consistently when editing and saving limited fields.
- Size automatic blank pages to the visible crop and rotation of the
  reference page. Keep copied annotations attached to their own page.
- Verify coverage of saved redaction marks when applying them. Check for
  pending marks before writing text, table and image exports.
  [Apply redactions](README.md#redaction-limits) and reopen the saved copy
  before sharing it or running a batch.

### Installer testing

- [Desktop download checks](docs/RELEASE.md#desktop-downloads-for-100) cover
  the actual five packages. The release includes SHA-256 checksums.
  The bundled license files include the 900PDF and Tao notices.

- [Linux rehearsals](docs/RELEASE.md#linux-package-rehearsal) verify package
  signatures on the build runner. Offline containers check the hashes of
  both packages and their signatures before use. The packaged app and
  Poppler check a reordered 112-page document.
  These test builds use temporary signing keys and stay on the runners.

### Compatibility and upgrade notes

- Build the backend and frontend from the same commit. The command, PDF
  and localization revisions are 21, 22 and 24. The runtime protocol and
  document store remain at revision 1. Mismatched manifests are rejected.
- Use the document ID returned by `save_file`. Saving over a file can
  change its identity. Export local annotations before reopening a file
  replaced by another application.
- Text, table and Word exports exclude invisible text by default. Review
  existing [batch plans](README.md#batch-processing) before reusing them.
  The command line reads the input file independently of local drafts.
- Recreate search-based redaction marks made by earlier builds on rotated
  or cropped pages. Cropping and ordinary Save As retain underlying text.
- Platform targets and the tests needed to claim support are in the
  [compatibility matrix](COMPATIBILITY_MATRIX.md#900pdf-release-targets).
  Physical low-memory hardware, older desktops and physical printing
  still need separate testing.

### Development history

The [pre-freeze changelog](https://github.com/900Labs/900pdf/blob/f69ad7197da0aac1e5bd97d56013b9648aecd59e/CHANGELOG.md)
preserves the development entries leading up to 1.0.0. See the
[workflow ledger](docs/POST_MVP_SPRINT_LEDGER.md) for detailed checks and
the [roadmap](README.md#roadmap) for later work.

Future releases follow [Semantic Versioning](https://semver.org/).
Installer tags must meet the [WiX version limits](docs/RELEASE.md).
