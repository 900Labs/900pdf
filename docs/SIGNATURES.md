# Check digital PDF signatures offline

Open a saved PDF and choose **Protect → Check digital PDF signatures**. The check is read-only. It examines the file on disk. Local notes, form drafts and other unsaved work are outside its scope. If the file changed on disk, reopen it and run the check again.

A name, stamp or image added with **Insert → Sign / initials** is a visible mark. Anyone can put such a mark on a page. This tool checks supported digital signatures already embedded in the PDF. It cannot create a digital signature or establish who signed a document.

## Keep the original signature

The **Possible digital signature** notice warns that editing or rewriting the file could invalidate a signature. The notice works without the optional checker. It can also appear when an earlier revision was signed or when 900PDF cannot rule out a signature. A blank field or a drawn name alone is no proof of signing. Use **Check digital PDF signatures** for a separate integrity check.

- To preserve the signed bytes, use **Save As** without local annotation changes and choose a new file. Reopen the copy and check the signature.
- To include annotation changes or reorder pages, review the warning before continuing and use a separate destination. You can cancel to leave both files untouched. You cannot replace the signed original in place.
- Keep the original for verification. A signature graphic or field can still appear in an edited copy even when the signature no longer covers that copy. Other operations that rewrite a PDF can also invalidate signatures.

## Read the result

Check **Coverage** and **Integrity** together for each entry.

| What you see | What it means |
| --- | --- |
| Valid for the signed revision · Entire saved file | The signature matches the signed bytes of the saved file. |
| Valid for the signed revision · Earlier revision | The saved PDF contains later changes. This signature covers an earlier version only. The check does not evaluate what changed or whether it was allowed. |
| Invalid | The signature failed verification. Ask for the original signed file before relying on it. |
| Cannot check this PDF or signature format, unsupported or failed | No verdict is available. The file or signature may be outside the supported format. |
| No signed fields found in the saved PDF | The current form has no signed fields. Empty fields and visible marks alone do not count. A signature field removed by an earlier edit may be absent. |

**Certificate dates** compares the embedded certificate’s validity dates with your computer’s clock at the time of the check. A signature can still match the signed bytes after a certificate expires. This check cannot establish when a signature was made.

**Trust** normally shows **Not checked**. An administrator can set `NINEHUNDREDPDF_TRUSTED_SIGNER_SHA256` to the SHA-256 fingerprint of one independently obtained, trusted DER certificate. Use 64 hexadecimal digits without spaces or separators. Restart the app after configuring it. The checker compares certificates only when the signature matches the signed bytes. The result says whether the embedded certificate matches that exact fingerprint. Never use a fingerprint taken only from the file being evaluated as evidence of trust.

The checker does not use a system trust store, build certificate chains, contact revocation services or verify trusted timestamps. A match alone cannot establish identity or legal validity.

## Set up the optional checker

1. Install a trusted Java Development Kit (JDK) version 17 or newer. On Windows you must set `JAVA_HOME` to its absolute local installation directory. On macOS and Linux the app uses the system Java executable when `JAVA_HOME` is unset. The checker uses source-file execution, which requires a full JDK.
2. With Python 3, run the following command from the project root. It downloads only the three pinned [Bouncy Castle](https://www.bouncycastle.org/download/bouncy-castle-java/) 1.87 Java libraries from Maven Central. The desktop app does not download them.

```sh
python3 scripts/qa/prepare_signature_checker.py --install
```

3. Reopen the app and check a supported signed PDF. If the checker is unavailable, confirm that the app can access the JDK, all three matching JARs and the configured fingerprint, if any.

For offline setup, put `bcprov-jdk18on-1.87.jar`, `bcpkix-jdk18on-1.87.jar` and `bcutil-jdk18on-1.87.jar` together in a separate folder. Add `--from-dir "../signature-libraries"` to the command, replacing the example folder with that folder. Existing files are checked and left in place. Move mismatched files aside before trying again.

The setup script checks sizes and SHA-256 digests before installing the files under `validators` in the app data directory. Administrators can instead set `NINEHUNDREDPDF_SIGNATURE_DIR` to an absolute local directory containing the same three files. The app verifies the libraries again before each run. Keep the JDK and app data on a trusted local volume. See [temporary files](../SECURITY.md#local-data-and-temporary-files).

## Supported files

- Unencrypted PDFs up to 128 MiB with conventional cross-reference tables, up to eight signed form fields and a clear revision history. The byte ranges must cover the entire signed revision except the signature contents.
- Adobe detached signatures (`adbe.pkcs7.detached`) with a DER-encoded CMS message, one signer, a unique matching embedded X.509 certificate and RSA PKCS#1 v1.5 with SHA-256. Supported RSA keys are 2048 through 8192 bits.
- The verifier uses [Bouncy Castle CMS](https://downloads.bouncycastle.org/java/docs/bcpkix-jdk18on-javadoc/org/bouncycastle/cms/CMSSignedData.html). It declines ambiguous structures, CAdES, embedded revocation lists, unsigned timestamp attributes and countersignatures. Limits on revision count, parsing work, signature size and runtime can also prevent a verdict.
