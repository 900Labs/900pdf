"""Check an unsigned Windows app against the original build and resource inputs."""
from pathlib import Path
import sys

from notices import verify_notices
from verify import files_below, require, require_binary_arch, sha256, verify_ocr, verify_pdfium


def verify_payload(executable, expected_sha256):
    root = executable.parent
    label = "windows-x64"
    require(executable.name == "ninehundredpdf.exe" and not executable.is_symlink(),
            "Expected the Windows application executable")
    require(sha256(executable) == expected_sha256, "Application differs from the original build")
    require_binary_arch(executable, label)
    # Compare PDFium to the original archive, never to a possibly signed stage.
    require_binary_arch(verify_pdfium(root / "pdfium", label), label)
    verify_ocr(executable, root / "ocr", label)
    verify_notices(root)
    require({name.split("/")[0] for name in files_below(root)} == {
        "ninehundredpdf.exe", "900pdf-ocr.exe", "pdfium", "ocr", "licenses",
    }, "Unexpected Windows application files")


if __name__ == "__main__":
    verify_payload(Path(sys.argv[1]), sys.argv[2])
