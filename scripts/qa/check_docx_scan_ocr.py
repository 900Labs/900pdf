"""Verify synthetic direct scan-to-Word output and edit it through Writer."""

import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
from zipfile import ZipFile

from check_docx import check_package, convert, require, verify_visibility_render

PREFIX = [
    "BLÅBÄR OCH RÖDA ÄPPLEN VÄLKOMMEN TILL VÅREN",
    "OFFLINE READING TEST LOCAL ARCHIVE COPY",
    "SEARCHABLE RECORD",
]
HIDDEN = "HIDDEN ORIGINAL LAYER"
FORBIDDEN = ("GRÖNA PÄRON", "CROP HIDDEN LAYER")
EDITS = (("BLÅBÄR", "RÖDA VINBÄR"), ("OFFLINE", "EDITED"))


def edit_writer_copy(reader, source, workspace):
    original = convert(reader, source, "odt", workspace)
    edited = workspace / "edited-scan-ocr.odt"
    with ZipFile(original) as incoming, ZipFile(edited, "w") as outgoing:
        for entry in incoming.infolist():
            data = incoming.read(entry)
            if entry.filename == "content.xml":
                for before, after in EDITS:
                    marker = before.encode("utf-8")
                    require(data.count(marker) == 1, "Expected one editable OCR word in Writer")
                    data = data.replace(marker, after.encode("utf-8"))
            outgoing.writestr(entry, data)
    saved = convert(reader, edited, "docx", workspace)
    return convert(reader, saved, "pdf", workspace)


def check_scan_ocr(directory):
    default = (directory / "docx-scan-ocr-default.docx").resolve(strict=True)
    enabled = (directory / "docx-scan-ocr-opt-in.docx").resolve(strict=True)
    normal_pages = PREFIX + ["", ""]
    included_pages = PREFIX + [HIDDEN, ""]
    check_package(default, expected_pages=normal_pages, forbidden_markers=FORBIDDEN + (HIDDEN,))
    check_package(enabled, expected_pages=included_pages, forbidden_markers=FORBIDDEN)
    print("Scan-to-Word package text, original layers and five page boundaries verified")

    reader = shutil.which("libreoffice") or shutil.which("soffice")
    if not reader:
        require(os.environ.get("NINEHUNDREDPDF_REQUIRE_DOCX_READER") != "1",
                "LibreOffice is required to verify scan-to-Word output")
        print("LibreOffice not available, edited Word reader check skipped")
        return

    with tempfile.TemporaryDirectory(prefix="docx-scan-ocr-") as temporary:
        workspace = Path(temporary)
        verify_visibility_render(convert(reader, default, "pdf", workspace), normal_pages)
        verify_visibility_render(convert(reader, enabled, "pdf", workspace), included_pages)
        edited_pages = included_pages.copy()
        for index, (before, after) in enumerate(EDITS):
            edited_pages[index] = edited_pages[index].replace(before, after)
        verify_visibility_render(edit_writer_copy(reader, enabled, workspace), edited_pages)
    print("LibreOffice saved and reopened the edited Swedish and English text with Poppler agreement")


if __name__ == "__main__":
    if len(sys.argv) != 2:
        sys.exit("Usage: check_docx_scan_ocr.py OUTPUT_DIRECTORY")
    try:
        check_scan_ocr(Path(sys.argv[1]))
    except (OSError, ValueError, subprocess.TimeoutExpired):
        sys.exit("Scan-to-Word outputs: verification failed.")
