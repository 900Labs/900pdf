"""Verify synthetic direct scan-to-Word output and edit it through Writer."""

import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
from zipfile import BadZipFile, ZipFile

from check_docx import (W, check_package, convert, paragraph_text, require, table_cells,
                        verify_visibility_render)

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


INVOICE = [
    ["ITEM CODE", "QTY", "AMOUNT"],
    ["0042 PAPER", "120", "24.50"],
    ["0017 INK", "210", "18.75"],
    ["0093 LABELS", "310", "41.20"],
    ["TOTAL", "640", "84.45"],
]
PROSE = ("PACKING GUIDANCE", "Use paper sleeves", "Keep labels dry",
         "Check parcel seals", "Avoid folded edges", "Close the carton")
ODT_TABLE = "{urn:oasis:names:tc:opendocument:xmlns:table:1.0}"
ODT_OFFICE_VALUE = "{urn:oasis:names:tc:opendocument:xmlns:office:1.0}value"


def check_invoice_package(path, mixed):
    with ZipFile(path) as archive:
        document = ET.fromstring(archive.read("word/document.xml"))
    tables = [table_cells(table) for table in document.iter(W + "tbl")]
    require(tables == [INVOICE] * (2 if mixed else 1), "Scanned Word table cells differ from the invoice")
    pages = [[]]
    for paragraph in document.iter(W + "p"):
        if paragraph.find(f"{W}pPr/{W}pageBreakBefore") is not None:
            pages.append([])
        pages[-1].append(paragraph_text(paragraph))
    require(len(pages) == 3, "Scanned invoice export changed the page boundaries")
    prose = " ".join(" ".join(pages[2]).split())
    require(prose.startswith(PROSE[0]) and all(prose.count(phrase) == 1 for phrase in PROSE),
            "Invoice prose fallback moved the heading or changed a phrase")
    require(sorted(prose.split()) == sorted(" ".join(PROSE).split()),
            "Invoice prose fallback lost or duplicated words")

    cells = " ".join(" ".join(row) for row in INVOICE)
    expected = [
        f"SCANNED INVOICE {cells} AMOUNTS IN SEK SCAN FOOTER",
        f"MIXED INVOICE {cells} AMOUNTS IN SEK MIXED FOOTER" if mixed else "MIXED INVOICE MIXED FOOTER",
        prose,
    ]
    check_package(path, expected_pages=expected)
    return expected


def edit_invoice_total(reader, path, workspace):
    before, after = "84.45", "84.46"
    source = convert(reader, path, "odt", workspace)
    edited = workspace / "edited-invoice-total.odt"
    with ZipFile(source) as incoming, ZipFile(edited, "w") as outgoing:
        for entry in incoming.infolist():
            data = incoming.read(entry)
            if entry.filename == "content.xml":
                document = ET.fromstring(data)
                tables = list(document.iter(ODT_TABLE + "table"))
                require(len(tables) == 2, "Writer did not retain both invoice tables")
                rows = list(tables[0].iter(ODT_TABLE + "table-row"))
                require(len(rows) == len(INVOICE), "Writer did not retain the invoice rows")
                total_cells = rows[-1].findall(ODT_TABLE + "table-cell")
                require(len(total_cells) == 3, "Writer did not retain the total row's cells")
                total = total_cells[-1]
                nodes = [node for node in total.iter() if node.text == before]
                require(len(nodes) == 1, "The original total could not be edited in a Writer cell")
                nodes[0].text = after
                if total.get(ODT_OFFICE_VALUE) == before:
                    total.set(ODT_OFFICE_VALUE, after)
                data = ET.tostring(document, encoding="utf-8", xml_declaration=True)
            outgoing.writestr(entry, data)
    saved = convert(reader, edited, "docx", workspace)
    with ZipFile(saved) as archive:
        document = ET.fromstring(archive.read("word/document.xml"))
    changed = INVOICE[:-1] + [INVOICE[-1][:-1] + [after]]
    require([table_cells(table) for table in document.iter(W + "tbl")] == [changed, INVOICE],
            "Writer changed another invoice cell or lost a table on save")
    return convert(reader, saved, "pdf", workspace)


def check_invoice_ocr(directory):
    scans = (directory / "docx-ocr-tables-scans.docx").resolve(strict=True)
    mixed = (directory / "docx-ocr-tables-mixed.docx").resolve(strict=True)
    scan_pages = check_invoice_package(scans, False)
    mixed_pages = check_invoice_package(mixed, True)
    print("Scanned invoice cells, leading zeros, totals and prose fallback verified")

    reader = shutil.which("libreoffice") or shutil.which("soffice")
    if not reader:
        require(os.environ.get("NINEHUNDREDPDF_REQUIRE_DOCX_READER") != "1",
                "LibreOffice is required to verify OCR invoice cells")
        return

    with tempfile.TemporaryDirectory(prefix="docx-invoice-ocr-") as directory:
        workspace = Path(directory)
        verify_visibility_render(convert(reader, scans, "pdf", workspace), scan_pages)
        verify_visibility_render(convert(reader, mixed, "pdf", workspace), mixed_pages)
        changed = [mixed_pages[0].replace("84.45", "84.46"), *mixed_pages[1:]]
        verify_visibility_render(edit_invoice_total(reader, mixed, workspace), changed)
    print("LibreOffice saved and reopened the edited total cell with Poppler agreement")


if __name__ == "__main__":
    checkers = {(): check_scan_ocr, ("--mixed-only",): check_mixed_ocr,
                ("--tables-only",): check_invoice_ocr}
    checker = checkers.get(tuple(sys.argv[2:]))
    if len(sys.argv) < 2 or checker is None:
        sys.exit("Usage: check_docx_scan_ocr.py OUTPUT_DIRECTORY [--mixed-only|--tables-only]")
    try:
        checker(Path(sys.argv[1]))
    except (OSError, ValueError, BadZipFile, KeyError, ET.ParseError, subprocess.TimeoutExpired):
        sys.exit("Scan-to-Word outputs: verification failed.")
