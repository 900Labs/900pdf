# Checking and saving PDF/A-2b

Use **Export → Check PDF/A-2b** to check the saved PDF in the active tab. Save your changes, apply any redactions and reopen that file first. The check reads the saved pages. Local notes, form drafts and other unsaved work are outside its scope.

900PDF uses the [veraPDF 2b validation profile](https://docs.verapdf.org/cli/validation/). It runs locally. Neither checking nor saving sends your document to a service. The validator and Java are optional and installed separately.

## Set up the validator once

1. Install a supported Java runtime or JDK, version 17 or newer. Set `JAVA_HOME` to the trusted Java installation, especially on Windows. The app can also use the system Java launcher on macOS and Linux. Restart the app after changing its environment.
2. Open a terminal at the root of the 900PDF source tree. With Python 3.12 or newer, run the command below. On Windows, use `py -3` in place of `python3`.
3. Reopen **Export → Check PDF/A-2b**. A verdict or a list of failed checks confirms the validator ran.

```sh
python3 scripts/qa/prepare_verapdf.py --install
```

The helper downloads the [standalone veraPDF CLI 1.30.4](https://repo.maven.apache.org/maven2/org/verapdf/apps/cli/1.30.4/) from Maven Central. It places only the verified JAR in the app data directory under `validators`. To install offline, keep the JAR outside the source tree. Replace the example filename in the command below with its location on your device.

```sh
python3 scripts/qa/prepare_verapdf.py --install --from-file "../cli-1.30.4.jar"
```

The expected SHA-256 is `f00c4d2a18dd3af7e9450bc9ac6688726fc4acf1a9d97d52e3e992021e84f93e`. The helper leaves an existing file in place. If verification fails, check the source and move any mismatched file aside before trying again. Administrators may set `NINEHUNDREDPDF_VERAPDF_JAR` to an absolute path to the same verified file. The app checks its contents before use.

## Read the result

- **Compliant** means the saved document passed this profile. Keep the original. Other archival or accessibility requirements may still apply.
- **Not compliant** shows up to 12 rule identifiers. The final number after the hyphen is the test within a clause. For example, `6.1.3-1` checks the document identifier, `6.2.11.4.1-1` checks embedded fonts and `6.6.2.1-1` checks the metadata stream. To retain document structure and tags, fix the source in its authoring app and export again.
- **Validator unavailable** means the app needs a working Java installation and the pinned JAR. A missing validator never counts as a pass.
- **Unsupported or failed** means the app could not complete the operation. Check the limits below, the saved revision and file permissions. A timeout or unreadable report cannot approve a copy.

## Save a new copy

Choose a copy type after validation.

- **Preserve original selectable text** keeps the verified words and numbers on supported digital pages. It requires no OCR engine. Choose **Create copy with original text** after reviewing the warning.
- **Make searchable with OCR** runs [local recognition](OCR.md) on the visible page images. Select one or more installed languages for the whole document. Choose the main language first. For example, on a mostly Swedish document with some English text, select `swe` and then `eng`. Check the displayed order and review the accents and numbers in the result. Choose **Create searchable PDF/A copy** after confirming the warning.
- **Image-only copy** leaves out selectable text. Choose **Create image-only copy** when the original fails validation and you only need the page appearance.

Acknowledge the changes, choose a new PDF filename and wait for conversion. You can cancel at the file picker. Switching methods or changing languages clears the acknowledgement. The app runs veraPDF on the proposed file before saving it.

**All three methods render each page as a 150 dpi image.** A searchable copy adds a new selection layer over that image. Original fonts, vector artwork, tags, links, outlines and interactive features are lost. Fine details may change. Apply redactions first. Keep the original and inspect the copy before sharing it.

### When original text can be preserved

Look for text-only pages with clearly separated lines of dark text that read upright on screen. Pages rotated by 90°, 180° or 270° can qualify when the text orientation compensates for that rotation. A crop can start away from the original page corner. All characters must fit inside the displayed crop. Sideways lines and skewed text are unsupported.

Use regular **Helvetica**, **Courier** or **Times-Roman** for the body. A page can start with one or more **Helvetica-Bold** or **Times-Bold** headings on separate lines above the regular text. For example, an invoice can have a bold title followed by a regular invoice number and amount. Use font sizes from 8 to 120 points and standard Type 1 definitions with explicit WinAnsi encoding.

Keep each line in one font. This method cannot preserve a bold label and regular amount on the same line, bold text after the body starts, or pages with only bold text. Embedded fonts, other font variants, custom encodings and images are unsupported. Unusual spacing or very dense text may also require another method.

900PDF checks the source characters, positions and visible ink. It then reopens the proposed copy and compares the text and placement before validation. Search for an identifier, an accented word and a number with punctuation in your PDF reader. Check that the highlights sit over the visible letters and digits, especially near cropped edges.

If a page has hidden text, clipped words, uncertain character mappings or unsupported artwork, this method can stop the whole conversion. No copy is saved. To proceed, select a different method and confirm the warning again. The app never starts OCR automatically.

### Check the search results

Try finding a few words, names and numbers, then compare the matches with the page images. The PDF/A verdict covers file conformance. OCR can miss words or read them incorrectly. A page with no recognized words stays image-only.

If a selected language is unavailable or no words are recognized anywhere in the document, no searchable copy is saved. 900PDF does not download language files or substitute English. Check the [installed models](OCR.md), choose **Check installed languages** and select the languages again. If the original failed validation, you can also choose image-only conversion.

### Limits

- Use simple unencrypted PDFs up to 128 MiB and 256 pages. Apply redactions first. Files with forms, annotations, attachments or signatures cannot be converted.
- Each rendered page is limited to 16 million pixels and 16,384 pixels on either edge. The copy may be larger than its source and is limited to 128 MiB.
- A document that changes during processing must be reopened. An existing destination is never replaced.
- Use private storage for the input and destination. Temporary copies may remain after an interruption. See [local data and temporary files](../SECURITY.md#local-data-and-temporary-files).

The writer embeds the [Compact ICC Profiles sRGB color profile](https://github.com/saucecontrol/Compact-ICC-Profiles/blob/bdd84663061bc4ae95ca70decff54f581e27f702/profiles/sRGB-v2-magic.icc) under [CC0](https://github.com/saucecontrol/Compact-ICC-Profiles/blob/bdd84663061bc4ae95ca70decff54f581e27f702/license). The [source bytes](../src-tauri/src/commands/pdfa/srgb.rs) include the upstream revision and checksum.
