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
EDITS = (("BLÅBÄR", "RÖDA VINBÄR", 1), ("OFFLINE", "EDITED", 1))


def edit_writer_copy(reader, source, workspace, edits):
    original = convert(reader, source, "odt", workspace)
    edited = workspace / "edited-scan-ocr.odt"
    with ZipFile(original) as incoming, ZipFile(edited, "w") as outgoing:
        for entry in incoming.infolist():
            data = incoming.read(entry)
            if entry.filename == "content.xml":
                for before, after, count in edits:
                    marker = before.encode("utf-8")
                    require(data.count(marker) == count, "Unexpected number of editable OCR words in Writer")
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
        for index, (before, after, _) in enumerate(EDITS):
            edited_pages[index] = edited_pages[index].replace(before, after)
        verify_visibility_render(edit_writer_copy(reader, enabled, workspace, EDITS), edited_pages)
    print("LibreOffice saved and reopened the edited Swedish and English text with Poppler agreement")


def check_mixed_ocr(directory):
    body = "OFFLINE READING TEST"
    nearby = "NEARBY WORD"
    hidden = "HIDDEN TEXT LAYER"
    cropped = "CROP HIDDEN MARKER"
    visual = [
        f"SECTION ALPHA {body} FOOTER ALPHA",
        f"SECTION BETA {body} {nearby} FOOTER BETA",
        "ORDINARY RECORD",
    ]
    included = visual.copy()
    included[1] = included[1].replace(nearby, f"{nearby} {hidden}")
    scan_only = [page.replace(f" {body}", "").replace(f" {nearby}", "") for page in visual]
    outputs = (
        ("scan-only", scan_only, (body, nearby, hidden, cropped)),
        ("default", visual, (hidden, cropped)),
        ("opt-in", included, (cropped,)),
    )
    reader = shutil.which("libreoffice") or shutil.which("soffice")
    require(reader or os.environ.get("NINEHUNDREDPDF_REQUIRE_DOCX_READER") != "1",
            "LibreOffice is required to verify mixed-page Word export")

    with tempfile.TemporaryDirectory(prefix="docx-mixed-ocr-") as temporary:
        workspace = Path(temporary)
        for mode, pages, excluded in outputs:
            path = (directory / f"docx-mixed-ocr-{mode}.docx").resolve(strict=True)
            check_package(path, expected_pages=pages, forbidden_markers=excluded)
            if reader:
                verify_visibility_render(convert(reader, path, "pdf", workspace), pages)
                if mode == "opt-in":
                    edited = edit_writer_copy(reader, path, workspace, (("OFFLINE", "EDITED", 2),))
                    verify_visibility_render(edited, [page.replace("OFFLINE", "EDITED") for page in pages])
    print("Mixed-page Word text order, page breaks and invisible text choices verified")
    if reader:
        print("LibreOffice saved and reopened both edited scanned passages in display order")


if __name__ == "__main__":
    mixed = sys.argv[2:] == ["--mixed-only"]
    if len(sys.argv) != 2 and not mixed:
        sys.exit("Usage: check_docx_scan_ocr.py OUTPUT_DIRECTORY [--mixed-only]")
    try:
        checker = check_mixed_ocr if mixed else check_scan_ocr
        checker(Path(sys.argv[1]))
    except (OSError, ValueError, subprocess.TimeoutExpired):
        sys.exit("Scan-to-Word outputs: verification failed.")
