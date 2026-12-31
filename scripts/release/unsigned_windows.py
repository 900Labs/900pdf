"""Check an unsigned Windows app against the original build and resource inputs."""
import hashlib
from pathlib import Path
import stat
import sys

from notices import verify_notices
from verify import files_below, require, require_binary_arch, sha256, verify_ocr, verify_pdfium


def expected_msi_sha256(build):
    # Tauri CLI 2.13.0, tauri-bundler/src/bundle.rs::patch_binary, marks the
    # executable before WiX packages it and restores the original afterwards.
    original = build.read_bytes()
    marker = b"__TAURI_BUNDLE_TYPE_VAR_UNK"
    require(original.count(marker) == 1, "Expected a unique Tauri bundle marker")
    packaged = original.replace(marker, b"__TAURI_BUNDLE_TYPE_VAR_MSI", 1)
    return hashlib.sha256(packaged).hexdigest()


def verify_payload(executable, expected_sha256, *, installed=False, report=lambda message: None):
    root = executable.parent
    label = "windows-x64"
    report("Checking the MSI application hash and architecture.")
    require(executable.name == "ninehundredpdf.exe" and not executable.is_symlink(),
            "Expected the Windows application executable")
    require(sha256(executable) == expected_sha256, "Application differs from the expected MSI build")
    require_binary_arch(executable, label)
    # Compare PDFium to the original archive, never to a possibly signed stage.
    report("Checking the original PDFium bytes, architecture and notices.")
    require_binary_arch(verify_pdfium(root / "pdfium", label), label)
    report("Checking the OCR binary, models and notices.")
    verify_ocr(executable, root / "ocr", label)
    report("Checking application notices.")
    verify_notices(root)
    report("Checking the application file inventory.")
    files = files_below(root)
    expected = {"ninehundredpdf.exe", "900pdf-ocr.exe", "pdfium", "ocr", "licenses"}
    if installed:
        # WiX creates this shortcut during installation only. PowerShell checks
        # its target and arguments against the product code from the MSI.
        shortcut = "Uninstall 900PDF.lnk"
        require(shortcut in files, "Missing installed uninstall shortcut")
        info = files[shortcut].lstat()
        require(info.st_size > 0 and info.st_nlink == 1
                and not getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT,
                "Invalid installed uninstall shortcut")
        expected.add(shortcut)
    require({entry.name for entry in root.iterdir()} == expected, "Unexpected Windows application files")


if __name__ == "__main__":
    if sys.argv[1] == "expected-hash":
        print(expected_msi_sha256(Path(sys.argv[2])))
    else:
        require(sys.argv[3] in ("extracted", "installed"), "Unknown Windows inventory stage")
        verify_payload(Path(sys.argv[1]), sys.argv[2], installed=sys.argv[3] == "installed", report=print)
