# Offline text recognition

Production builds include Tesseract, the English recognition model and the
font used for searchable PDF text. The application runs recognition locally.
It never downloads language files. Development builds use an installed
Tesseract and its own language data.

## Editable Word copies

In **Export → Word document (.docx)**, enable **Recognize scan pages with OCR** for scanned
pages without a text layer. Select the main language first, for example
`swe` followed by `eng`. To put a language last, clear it and select it
again. Apply pending redactions and reopen the resulting PDF first.

The app writes editable paragraphs and simple tables to a new Word file. It
creates no intermediate searchable PDF. The progress counter includes
pages that already have text. The completion report counts pages where
OCR added text. Review spelling, accents and numbers before sharing.

A scan of a simple invoice can produce editable cells when the columns
line up with clear gaps and a consistent column of numbers. Detection
looks for 3 to 128 rows and 2 to 12 columns. Check each amount and
identifier against the scan. A misread digit can still look plausible.
Uneven rows and ambiguous columns can appear as paragraphs. Pay close
attention to narrow columns of single digits. OCR can mistake a vertical
stack of quantities for one word.

By default, a page with any text is skipped during recognition. For a
scan with a selectable heading or page number, also choose **Recognize
scans on pages with text**. The app masks existing text on a temporary
image. Review words close to the mask and check the reading order.

To export an existing invisible layer, choose **Include existing invisible
text layers (such as OCR)** separately. The mixed-page option does not
grant that permission. Check both choices again after cancelling.

## Reviewing tables

Open **Export → Review tables (CSV or Excel)**. To include scanned pages, choose
**Recognize scan pages with OCR** and select the installed languages.
Enable **Recognize scans on pages with text** for scans with selectable
headings. Including an existing invisible layer is a separate choice.

Preview the results and compare each row with the page image. Review flags
draw attention to uncertain words, especially those containing digits.
An unmarked cell can still contain a mistake. Check the original totals
and any pages where the app found no tables.

Review supports unencrypted PDFs up to 256 MiB and 1,000 pages. The
preview holds up to 5,000 rows, 128 columns and 2 MiB of text, with at
most 4,096 bytes per cell. Split larger documents before reviewing.

Choose **Save reviewed CSV** or **Save Excel workbook**. In the workbook,
each table has a sheet named for the source page and table number.
Yellow cells mark uncertain recognition. Check these values and convert
any amounts needed for calculations from text to numbers. Split documents
with more than 256 tables before saving a workbook.

Save to a new file. The app extracts the rows again, including a second
OCR pass if enabled. If the results differ, preview again. An empty
review cannot be saved. Import CSV columns as text in a spreadsheet to
keep identifiers intact and prevent values from being read as formulas.

## Searchable archival copies

Choose **Export → Check PDF/A-2b**. Once validation finishes, choose
**Make searchable with OCR** and select one or more installed languages.
Choose the main language first. For example, if the document is mostly
Swedish with some English, select `swe` and then `eng`. Check the
displayed order. To move a language to the end of the list, clear
and reselect it. The order can affect how well OCR recognizes accents
and words. This choice applies to every page in the new
[archival copy](PDFA.md#save-a-new-copy). Changing it clears your
confirmation. If a language is missing, install the model locally
and check the list again.

## Scans with existing text

In **OCR → Save searchable PDF**, choose **Recognize scans on pages with text**
if selected pages contain a scanned image and selectable text. For example,
a report might have a selectable page number above a scanned invoice.
The default setting skips a whole page if it has selectable text.

With the option enabled, existing letters and their immediate surroundings
are masked only in the recognition image. The searchable copy keeps the
original page artwork and text. Check the result, especially where text is
close together. Leave the option off for pages with a complete text layer.
If no additional text is found, the app leaves the destination unchanged.
Mixed-page recognition stops if text bounds are unreliable, for example
with outlined letters, or if a page exceeds the masking limits of 32,768
characters or 64 million pixel writes. Try a smaller page selection or
disable the option on these pages.

## Add a language

1. Get a trusted Tesseract 5 LSTM model, for example
   [Swedish from tessdata_fast](https://github.com/tesseract-ocr/tessdata_fast/blob/87416418657359cb625c412a48b6e1d6d41c29bd/swe.traineddata).
   Use the raw file. Check its source and license before copying it to an
   offline computer.
2. Quit 900PDF. Open the application data directory below and create
   `ocr/languages` inside it if necessary.
3. Copy the file there under its lowercase code, such as
   `swe.traineddata`. Use a regular file. Keep the application bundle intact.
4. Open 900PDF, choose **OCR → Save searchable PDF** and select the language.
   Try one page first. To remove an extra language, quit and remove its file.

| System | Application data directory |
| --- | --- |
| macOS | The user Library, then `Application Support/org.ninehundredlabs.ninehundredpdf` |
| Windows | `%APPDATA%\org.ninehundredlabs.ninehundredpdf` |
| Linux | `$XDG_DATA_HOME/org.ninehundredlabs.ninehundredpdf` or the same folder under `.local/share` in the home directory |

English comes from the package and takes priority. Each model can occupy up
to 128 MiB, with up to 256 MiB in a selection. The bundled build supports
LSTM recognition. Use upright pages. Legacy models and automatic orientation
detection are outside this build. For both desktop and batch work, omit
page segmentation modes 0, 1 and 12 and the `osd` model. A listed file can still be incompatible.
Check the words and their positions before sharing a copy.

## Build and verification

Use Python 3.12, CMake, a native C++ compiler and the normal 900PDF
[build prerequisites](../CONTRIBUTING.md). Use a native shell on Apple
Silicon. Run `npm run tauri:build`. The first step builds a helper for the
host target from [pinned sources](../scripts/ocr/build.py) and checks the
[model and font](../scripts/ocr/data.py). Debug and development builds skip
this step. When building and bundling separately, keep the same target and
staged files. If verification fails, rebuild before bundling.

The build fetches upstream files. To supply the OCR inputs offline, set
`OCR_ARCHIVES` to the directory of source archives named by the source keys
with a `.tar.gz` suffix. Set `OCR_DATA_CACHE` to a directory containing each
data and notice file under its destination basename. The same SHA-256 checks
apply. Linux installer CI sets `OCR_LINUX_BASELINE=1` to build the x64 helper
in an Ubuntu 22.04 Docker image. Set that flag for both the build and bundle
steps to reproduce the installer. Native Linux builds use the system GCC
runtime by default and support x64 and ARM64.

The helper links Tesseract, Leptonica, libpng and zlib. It accepts PNG
rasters from 900PDF. The package carries their notices with the English
model and PDF font notices under `ocr/notices`. The Linux x64 installer also
includes the GCC runtime notices for its static build. The model comes from
tessdata_fast and the font from Tesseract. Check each notice when updating
these inputs.

Run `python3 -B -m unittest discover -s scripts/ocr` for staging tests.
For an installed application, run
`python3 -B scripts/release/smoke_packaged_ocr.py <executable>`.
The check creates an image-only PDF, isolates engine and language lookup,
verifies recognized words and checks that the original bytes survived.
