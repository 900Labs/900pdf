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

If the original fails validation, choose either option below. If it already passes, you can still choose the searchable option. For example, reopen an image-only archive to add search.

- **Image only** is the default. Choose this for pages that do not need text search.
- **Make searchable with English OCR** runs [local recognition](OCR.md) on the visible page images, including any printed text. The copy gets an invisible text layer for search and selection. Hidden text in the source and text outside the visible crop are excluded.

Review the warning, select the acknowledgement and choose **Create image-only copy** or **Create searchable PDF/A copy**. Pick a new PDF filename. Changing the option clears the acknowledgement. You can cancel at the file picker. After you choose a filename, wait for the copy to finish. Recognition runs on every page and can take time. 900PDF checks the proposed file with veraPDF before saving it.

**Both modes turn each page into a 150 dpi image.** The original text layer, reading order, accessibility tags, links, outlines and interactive features are lost. Fine detail may change. Apply redactions before converting. Keep the original and inspect the copy page by page.

### Check the search results

Try finding a few words, names and numbers, then compare the matches with the page images. The PDF/A verdict covers file conformance. OCR can miss words or read them incorrectly. A page with no recognized words stays image-only.

If English recognition is unavailable or no words are recognized anywhere in the document, no searchable copy is saved. Check that [Tesseract and English](OCR.md) are available. If the original failed validation, you can also choose image-only conversion.

### Limits

- Use simple unencrypted PDFs up to 128 MiB and 256 pages. Apply redactions first. Files with forms, annotations, attachments or signatures cannot be converted.
- Each rendered page is limited to 16 million pixels and 16,384 pixels on either edge. The copy may be larger than its source and is limited to 128 MiB.
- A document that changes during processing must be reopened. An existing destination is never replaced.
- Use private storage for the input and destination. Temporary copies may remain after an interruption. See [local data and temporary files](../SECURITY.md#local-data-and-temporary-files).

The writer embeds the [Compact ICC Profiles sRGB color profile](https://github.com/saucecontrol/Compact-ICC-Profiles/blob/bdd84663061bc4ae95ca70decff54f581e27f702/profiles/sRGB-v2-magic.icc) under [CC0](https://github.com/saucecontrol/Compact-ICC-Profiles/blob/bdd84663061bc4ae95ca70decff54f581e27f702/license). The [source bytes](../src-tauri/src/commands/pdfa/srgb.rs) include the upstream revision and checksum.
