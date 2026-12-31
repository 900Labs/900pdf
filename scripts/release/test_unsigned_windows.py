from pathlib import Path
import shutil
import tempfile
import unittest
from unittest.mock import patch

from notices import stage_notices
from unsigned_windows import expected_msi_sha256, verify_payload
import verify


class UnsignedWindowsTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        root = Path(directory.name)
        self.app = root / "installed" / "ninehundredpdf.exe"
        self.app.parent.mkdir()
        pe = b"MZ" + bytes(58) + (64).to_bytes(4, "little") + b"PE\0\0\x64\x86"
        self.app.write_bytes(pe + b"app")
        self.digest = verify.sha256(self.app)
        self.enterContext(patch.multiple(verify, PDFIUM=root / "pdfium", STAGED_PDFIUM=root / "staged",
                                         STAGED_OCR=root / "ocr", OCR_BINARIES=root))
        sidecar = verify.staged_ocr_sidecar("windows-x64")
        sidecar.write_bytes(pe + b"ocr")
        shutil.copyfile(sidecar, self.app.with_name("900pdf-ocr.exe"))
        for name in ("tessdata/eng.traineddata", "tessdata/pdf.ttf", "notices/LICENSE"):
            path = verify.STAGED_OCR / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(b"synthetic resource")
        shutil.copytree(verify.STAGED_OCR, self.app.parent / "ocr")
        library = Path("windows-x86_64/pdfium.dll")
        for source, data in [(verify.PDFIUM, pe + b"library"), (verify.STAGED_PDFIUM, pe + b"changed")]:
            (source / library).parent.mkdir(parents=True)
            (source / library).write_bytes(data)
        notices = verify.PDFIUM / "notices/windows"
        (notices / "licenses").mkdir(parents=True)
        (notices / "LICENSE").write_bytes(b"synthetic license")
        (notices / "licenses/example").write_bytes(b"synthetic notice")
        shutil.copytree(verify.PDFIUM, self.app.parent / "pdfium")
        stage_notices(self.app.parent)

    def test_only_the_expected_tauri_msi_marker_change_is_accepted(self):
        original = self.app.read_bytes()
        unknown = b"__TAURI_BUNDLE_TYPE_VAR_UNK"
        msi = b"__TAURI_BUNDLE_TYPE_VAR_MSI"
        self.app.write_bytes(original + unknown + msi)
        expected = expected_msi_sha256(self.app)
        self.assertEqual(self.app.read_bytes(), original + unknown + msi)
        with self.assertRaisesRegex(ValueError, "expected MSI build"):
            verify_payload(self.app, expected)
        self.app.write_bytes(original + msi + msi)
        verify_payload(self.app, expected)
        self.app.write_bytes(original + msi + msi + b"changed")
        with self.assertRaisesRegex(ValueError, "expected MSI build"):
            verify_payload(self.app, expected)
        for markers in (b"", unknown * 2):
            self.app.write_bytes(original + markers)
            with self.assertRaisesRegex(ValueError, "unique Tauri bundle marker"):
                expected_msi_sha256(self.app)

    def test_exact_unsigned_payload_and_installed_bytes(self):
        verify_payload(self.app, self.digest)
        for file in list(self.app.parent.rglob("*")):
            if file.is_file():
                with self.subTest(file=file.name):
                    expected = file.read_bytes()
                    file.write_bytes(expected + b"changed")
                    with self.assertRaises(ValueError):
                        verify_payload(self.app, self.digest)
                    file.write_bytes(expected)
        (self.app.parent / "extra.exe").write_bytes(b"unexpected")
        with self.assertRaisesRegex(ValueError, "Unexpected Windows application files"):
            verify_payload(self.app, self.digest)

    def test_only_installed_inventory_requires_the_exact_uninstall_shortcut(self):
        shortcut = self.app.with_name("Uninstall 900PDF.lnk")
        with self.assertRaisesRegex(ValueError, "Missing installed uninstall shortcut"):
            verify_payload(self.app, self.digest, installed=True)
        shortcut.write_bytes(b"synthetic link")
        verify_payload(self.app, self.digest, installed=True)
        with self.assertRaisesRegex(ValueError, "Unexpected Windows application files"):
            verify_payload(self.app, self.digest)
        extra = self.app.with_name("Uninstall Other.lnk")
        extra.write_bytes(b"unexpected")
        with self.assertRaisesRegex(ValueError, "Unexpected Windows application files"):
            verify_payload(self.app, self.digest, installed=True)
        extra.unlink()
        shortcut.write_bytes(b"")
        with self.assertRaisesRegex(ValueError, "Invalid installed uninstall shortcut"):
            verify_payload(self.app, self.digest, installed=True)
        shortcut.unlink()
        shortcut.hardlink_to(self.app)
        with self.assertRaisesRegex(ValueError, "Invalid installed uninstall shortcut"):
            verify_payload(self.app, self.digest, installed=True)

    def test_signed_staging_bytes_cannot_replace_the_unsigned_pdfium(self):
        library = "windows-x86_64/pdfium.dll"
        shutil.copyfile(verify.STAGED_PDFIUM / library, self.app.parent / "pdfium" / library)
        with self.assertRaisesRegex(ValueError, "PDFium checksum mismatch"):
            verify_payload(self.app, self.digest)
