"""Verify the synthetic editable export with ZIP/XML and an independent writer."""

import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import xml.etree.ElementTree as ET
from zipfile import BadZipFile, ZipFile, ZIP_STORED

W = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"
EXPECTED = [
    ["Export sample", "Résumé Ångström & <tag>.", "First page paragraph."],
    [],
    ["Final page", "Second text page."],
]
LAYOUT_TABLE = [
    ["Item", "Region", "Count"],
    ["Résumé", "Ångström", "12"],
    ["Paper & ink", "<North>", "7"],
    ["Folder", "South", "3"],
]
LAYOUT_PAGES = [
    "Layout field report and notes ALPHA LEFT BRAVO LEFT CHARLIE LEFT "
    "DELTA RIGHT ECHO RIGHT FOXTROT RIGHT End of the layout field report",
    "Item Region Count Résumé Ångström 12 Paper & ink <North> 7 Folder South 3 "
    "Table notes remain editable.",
    "Ambiguous lead. One staggered phrase. Another shifted phrase. Plain final sentence.",
    "",
]
LAYOUT_BEFORE = "Paper & ink"
LAYOUT_AFTER = "Paper & ink UPDATED"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def paragraph_text(paragraph):
    return "".join(
        (part.text or "") if part.tag == W + "t" else " "
        for part in paragraph.iter() if part.tag in {W + "t", W + "br", W + "tab"}
    )


def table_cells(table):
    return [
        [" ".join(paragraph_text(p).strip() for p in cell.findall(W + "p")).strip()
         for cell in row.findall(W + "tc")]
        for row in table.findall(W + "tr")
    ]


def check_layout(document):
    body = document.find(W + "body")
    require(body is not None, "Missing DOCX document body")
    pages = [[]]
    tables = []
    for block in body:
        if block.tag == W + "p":
            if block.find(f"{W}pPr/{W}pageBreakBefore") is not None:
                pages.append([])
            text = paragraph_text(block).strip()
            if text:
                pages[-1].append(text)
        elif block.tag == W + "tbl":
            rows = table_cells(block)
            tables.append((len(pages), rows))
            pages[-1].extend(" ".join(row) for row in rows)
    actual = [" ".join(" ".join(page).split()) for page in pages]
    require(actual == LAYOUT_PAGES, "DOCX layout reading order or page breaks changed")
    require(tables == [(2, LAYOUT_TABLE)], "DOCX table structure or cell contents changed")
    print("DOCX columns, fallback text, editable table and four page boundaries verified")


def check_package(path, ocr=False, layout=False):
    names = {"[Content_Types].xml", "_rels/.rels", "word/document.xml",
             "word/styles.xml", "word/_rels/document.xml.rels"}
    try:
        with ZipFile(path) as archive:
            require(set(archive.namelist()) == names and len(archive.infolist()) == len(names),
                    "Unexpected DOCX parts")
            require(not archive.comment and archive.testzip() is None, "DOCX comment or damaged part")
            parts = {}
            for entry in archive.infolist():
                require(entry.compress_type == ZIP_STORED and not entry.comment,
                        "Unexpected DOCX encoding or metadata")
                data = archive.read(entry)
                require(b"Hidden crop marker" not in data and b"Hidden layout marker" not in data,
                        "Cropped text leaked into DOCX")
                parts[entry.filename] = ET.fromstring(data)
    except (BadZipFile, ET.ParseError) as error:
        raise ValueError("Malformed DOCX package") from error

    for name, target in (("_rels/.rels", "word/document.xml"),
                         ("word/_rels/document.xml.rels", "styles.xml")):
        links = list(parts[name])
        require(len(links) == 1 and links[0].get("Target") == target
                and links[0].get("TargetMode", "Internal") == "Internal",
                "Unexpected DOCX relationship")

    if layout:
        check_layout(parts["word/document.xml"])
        return

    pages = [[]]
    headings = []
    for p in parts["word/document.xml"].iter(W + "p"):
        if p.find(f"{W}pPr/{W}pageBreakBefore") is not None:
            pages.append([])
        text = "".join(
            (part.text or "") if part.tag == W + "t" else " "
            for part in p.iter() if part.tag in {W + "t", W + "br", W + "tab"}
        )
        if text:
            pages[-1].append(text)
        style = p.find(f"{W}pPr/{W}pStyle")
        if style is not None and style.get(W + "val") == "Heading1":
            headings.append(text)
    if ocr:
        actual = [" ".join(" ".join(page).split()) for page in pages]
        require(actual == ["ON FILE", *(["OFFLINE READING TEST"] * 4), ""],
                "Missing, misplaced or changed OCR words on the rotated pages")
        print("DOCX retained the selectable layer on four rotated scans and a blank page")
        return
    require(pages == EXPECTED, "DOCX text, order, paragraphs or page breaks changed")
    require(headings == ["Export sample", "Final page"], "DOCX headings were lost")
    print("DOCX parts, relationships, headings, paragraphs, accents and page boundaries verified")


def convert(reader, source, extension, workspace):
    output = workspace / f"{source.stem}.{extension}"
    require(not output.exists(), f"Refusing a stale {extension} result")
    profile = (workspace / "reader-profile").resolve().as_uri()
    result = subprocess.run(
        [reader, "-env:UserInstallation=" + profile, "--headless", "--norestore",
         "--convert-to", extension, "--outdir", workspace, source],
        stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=60, stdin=subprocess.DEVNULL,
    )
    require(result.returncode == 0 and output.is_file() and output.stat().st_size,
            f"LibreOffice failed to create the {extension} copy")
    return output


def verify_render(pdf, replacement):
    result = subprocess.run(["pdftotext", "-enc", "UTF-8", pdf, "-"], capture_output=True, timeout=30)
    require(result.returncode == 0, "Could not read the Writer PDF")
    pages = result.stdout.decode("utf-8").split("\f")
    expected = [" ".join(parts) for parts in EXPECTED]
    expected[-1] = expected[-1].replace("Second text page.", replacement)
    require(pages[-1] == "" and [" ".join(p.split()) for p in pages[:-1]] == expected,
            "Writer changed the exported text, reading order or blank middle page")


def check_writer(path, reader):
    # Reopen the original. Edit a paragraph in Writer's own format and
    # render it again to prove that editable text survived the import.
    with tempfile.TemporaryDirectory(prefix="docx-check-") as directory:
        work = Path(directory)
        verify_render(convert(reader, path, "pdf", work), "Second text page.")
        odt = convert(reader, path, "odt", work)
        edited = work / "edited.odt"
        with ZipFile(odt) as source, ZipFile(edited, "w") as target:
            for info in source.infolist():
                data = source.read(info)
                if info.filename == "content.xml":
                    require(data.count(b"Second text page.") == 1, "Missing editable Writer paragraph")
                    data = data.replace(b"Second text page.", b"Updated text page.")
                target.writestr(info, data)
        verify_render(convert(reader, edited, "pdf", work), "Updated text page.")
    print("LibreOffice reopened and rendered the DOCX and the edited Writer copy")


def verify_layout_render(pdf, edited=False):
    result = subprocess.run(["pdftotext", "-layout", "-enc", "UTF-8", pdf, "-"],
                            capture_output=True, timeout=30)
    require(result.returncode == 0, "Could not read the Writer layout PDF")
    pages = result.stdout.decode("utf-8").split("\f")
    expected = LAYOUT_PAGES.copy()
    if edited:
        expected[1] = expected[1].replace(LAYOUT_BEFORE, LAYOUT_AFTER)
    require(pages[-1] == "" and [" ".join(page.split()) for page in pages[:-1]] == expected,
            "Writer changed layout text, page order, or page breaks")


def check_layout_writer(path, reader):
    with tempfile.TemporaryDirectory(prefix="docx-layout-check-") as directory:
        work = Path(directory)
        verify_layout_render(convert(reader, path, "pdf", work))
        writer_copy = convert(reader, path, "odt", work)
        edited = work / "edited-layout.odt"
        with ZipFile(writer_copy) as source, ZipFile(edited, "w") as target:
            for entry in source.infolist():
                data = source.read(entry)
                if entry.filename == "content.xml":
                    before = b"Paper &amp; ink"
                    after = b"Paper &amp; ink UPDATED"
                    require(data.count(before) == 1, "Missing unique editable Writer table cell")
                    data = data.replace(before, after)
                target.writestr(entry, data)

        edited_docx = convert(reader, edited, "docx", work)
        with ZipFile(edited_docx) as archive:
            document = ET.fromstring(archive.read("word/document.xml"))
        tables = [table_cells(table) for table in document.iter(W + "tbl")]
        expected_table = [row.copy() for row in LAYOUT_TABLE]
        expected_table[2][0] = LAYOUT_AFTER
        require(tables == [expected_table], "Edited Writer DOCX lost or changed table cells")
        # A separate render of Writer's saved DOCX verifies the edit survives a
        # second open and that no other text or page boundary changed.
        verify_layout_render(convert(reader, edited_docx, "pdf", work), edited=True)
    print("LibreOffice reopened the one-cell edit in the Writer copy; the saved DOCX rendered unchanged pages")


def check_docx(directory):
    path = (directory / "docx-editable.docx").resolve(strict=True)
    check_package(path)
    layout = (directory / "docx-layout.docx").resolve(strict=True)
    check_package(layout, layout=True)
    if (directory / "ocr-searchable.pdf").is_file() or os.environ.get("NINEHUNDREDPDF_REQUIRE_ENGLISH_OCR"):
        check_package(directory / "docx-ocr.docx", ocr=True)
    reader = shutil.which("libreoffice") or shutil.which("soffice")
    if reader:
        check_writer(path, reader)
        check_layout_writer(layout, reader)
    else:
        require(os.environ.get("NINEHUNDREDPDF_REQUIRE_DOCX_READER") != "1",
                "LibreOffice is required to verify DOCX rendering")
        print("LibreOffice not available, DOCX reader check skipped")
