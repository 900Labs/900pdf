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


def require(condition, message):
    if not condition:
        raise ValueError(message)


def check_package(path, ocr=False):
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
                require(b"Hidden crop marker" not in data, "Cropped text leaked into DOCX")
                parts[entry.filename] = ET.fromstring(data)
    except (BadZipFile, ET.ParseError) as error:
        raise ValueError("Malformed DOCX package") from error

    for name, target in (("_rels/.rels", "word/document.xml"),
                         ("word/_rels/document.xml.rels", "styles.xml")):
        links = list(parts[name])
        require(len(links) == 1 and links[0].get("Target") == target
                and links[0].get("TargetMode", "Internal") == "Internal",
                "Unexpected DOCX relationship")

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


def check_docx(directory):
    path = (directory / "docx-editable.docx").resolve(strict=True)
    check_package(path)
    if (directory / "ocr-searchable.pdf").is_file() or os.environ.get("NINEHUNDREDPDF_REQUIRE_ENGLISH_OCR"):
        check_package(directory / "docx-ocr.docx", ocr=True)
    reader = shutil.which("libreoffice") or shutil.which("soffice")
    if reader:
        check_writer(path, reader)
    else:
        require(os.environ.get("NINEHUNDREDPDF_REQUIRE_DOCX_READER") != "1",
                "LibreOffice is required to verify DOCX rendering")
        print("LibreOffice not available, DOCX reader check skipped")
