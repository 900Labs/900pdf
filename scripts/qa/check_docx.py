"""Verify the synthetic editable export with ZIP/XML and an independent writer."""

import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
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
PRIVATE_LAYER_MARKERS = ("HIDDENOCRALPHA", "HIDDENOCRBRAVO")
INELIGIBLE_LAYER_MARKERS = (
    "CROPVISIBLEMARKER", "CROPHIDDENMARKER", "CROSSCROPMARKER",
    "TRANSPARENTMARKER", "CLIPMODEMARKER",
)
VISIBILITY_CASES = (
    ("docx-visibility-default.docx",
     ["Visible first paragraph. Visible final paragraph.", "", "Visible final page. Stroke remains visible."],
     PRIVATE_LAYER_MARKERS),
    ("docx-visibility-opt-in.docx",
     ["Visible first paragraph. HIDDENOCRALPHA Visible final paragraph.",
      "HIDDENOCRBRAVO", "Visible final page. Stroke remains visible."], ()),
    ("docx-visibility-hidden-only.docx", ["HIDDENOCRBRAVO"], (PRIVATE_LAYER_MARKERS[0],)),
)


class VerificationError(ValueError):
    """Fixed, non-sensitive checker failure message."""


def require(condition, message):
    if not condition:
        raise VerificationError(message)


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


def check_package(path, ocr=False, layout=False, *, expected_pages=None, forbidden_markers=()):
    names = {"[Content_Types].xml", "_rels/.rels", "word/document.xml",
             "word/styles.xml", "word/_rels/document.xml.rels"}
    encoded_markers = tuple(marker.encode("utf-8") for marker in forbidden_markers)
    if encoded_markers:
        raw = path.read_bytes()
        require(not any(marker in raw for marker in encoded_markers), "Excluded synthetic text leaked into DOCX bytes")
    try:
        with ZipFile(path) as archive:
            require(set(archive.namelist()) == names and len(archive.infolist()) == len(names),
                    "Unexpected DOCX parts")
            require(not archive.comment and archive.testzip() is None, "DOCX comment or damaged part")
            parts = {}
            for entry in archive.infolist():
                require(entry.compress_type == ZIP_STORED and not entry.comment and not entry.extra,
                        "Unexpected DOCX encoding or metadata")
                data = archive.read(entry)
                require(b"Hidden crop marker" not in data and b"Hidden layout marker" not in data,
                        "Cropped text leaked into DOCX")
                for marker in encoded_markers:
                    require(marker not in entry.filename.encode("utf-8") and marker not in data,
                            f"Excluded synthetic text leaked into {entry.filename}")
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
    if expected_pages is not None:
        actual = [" ".join(" ".join(page).split()) for page in pages]
        require(actual == expected_pages, "DOCX visible or opted-in text, order, or page breaks changed")
        return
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


RELATIONSHIPS = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
REL = "{" + RELATIONSHIPS + "}"
WP = "{http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing}"
DRAW = "{http://schemas.openxmlformats.org/drawingml/2006/main}"
PICTURE_FLOW = [
    "Illustrated sample", "[logo]", "Paragraph before the figure.", "[figure]",
    "Paragraph after the figure.", "[table]", "Table tail stays editable.",
    "Background check", "Background paragraph stays editable.",
    "Overlap and crop check", "Text stays over artwork.", "Excluded artwork leaves this paragraph.",
]


def check_picture_png(data):
    require(data.startswith(b"\x89PNG\r\n\x1a\n"), "Expected new PNG data")
    offset = 8
    types = []
    while offset + 12 <= len(data):
        size = int.from_bytes(data[offset:offset + 4], "big")
        kind = data[offset + 4:offset + 8]
        types.append(kind)
        if kind == b"IHDR":
            require(size == 13 and data[offset + 16:offset + 18] == b"\x08\x02",
                    "Expected opaque eight-bit RGB")
        offset += size + 12
    require(offset == len(data) and len(types) >= 3 and types[0] == b"IHDR"
            and types[-1] == b"IEND" and set(types[1:-1]) == {b"IDAT"},
            "Unexpected PNG metadata, trailing data or damaged picture")


def check_picture_package(path):
    static = {"[Content_Types].xml", "_rels/.rels", "word/document.xml",
              "word/styles.xml", "word/_rels/document.xml.rels"}
    with ZipFile(path) as archive:
        media = {name for name in archive.namelist() if name.startswith("word/media/")}
        require(len(media) == 2 and len(archive.infolist()) == len(static) + 2
                and set(archive.namelist()) == static | media,
                "Unexpected media or package parts in illustrated DOCX")
        require(not archive.comment and archive.testzip() is None, "Damaged illustrated DOCX")
        for entry in archive.infolist():
            require(not entry.comment and not entry.extra, "Unexpected DOCX metadata")
        for name in media:
            require(re.fullmatch(r"word/media/[a-zA-Z]+[0-9]+\.png", name), "Unexpected media name")
            check_picture_png(archive.read(name))
        types = ET.fromstring(archive.read("[Content_Types].xml"))
        require(any(t.get("Extension") == "png" and t.get("ContentType") == "image/png"
                    for t in types), "Missing PNG content type")
        root = list(ET.fromstring(archive.read("_rels/.rels")))
        links = list(ET.fromstring(archive.read("word/_rels/document.xml.rels")))
        require(len(root) == 1 and root[0].get("Target") == "word/document.xml"
                and root[0].get("Type") == RELATIONSHIPS + "/officeDocument"
                and len(links) == 3 and all(link.get("TargetMode", "Internal") == "Internal"
                                            for link in root + links),
                "Unexpected DOCX relationship")
        images = {link.get("Id"): "word/" + link.get("Target", "") for link in links
                  if link.get("Type") == RELATIONSHIPS + "/image"}
        require(len({link.get("Id") for link in links}) == 3 and set(images.values()) == media
                and any(link.get("Target") == "styles.xml"
                        and link.get("Type") == RELATIONSHIPS + "/styles" for link in links),
                "Invalid internal image links")
        document = ET.fromstring(archive.read("word/document.xml"))

    body = document.find(W + "body")
    require(body is not None, "Missing illustrated DOCX body")
    ids = [node.get("id") for node in document.iter(WP + "docPr")]
    require(len(ids) == 2 and len(set(ids)) == 2 and all(ids), "Duplicate drawing IDs")
    flow, breaks, used = [], [], set()
    for block in body:
        if block.find(f"{W}pPr/{W}pageBreakBefore") is not None:
            breaks.append(len(flow))
        if block.tag == W + "tbl":
            require(table_cells(block) == LAYOUT_TABLE, "Pictures changed table structure")
            flow.append("[table]")
        if block.tag != W + "p":
            continue
        inline = block.find(".//" + WP + "inline")
        if inline is None:
            text = paragraph_text(block).strip()
            if text:
                flow.append(text)
            continue
        blip = inline.find(".//" + DRAW + "blip")
        extent = inline.find(WP + "extent")
        require(blip is not None and blip.get(REL + "embed") in images
                and not blip.get(REL + "link") and extent is not None, "Missing embedded picture")
        width, height = (int(extent.get(k, "0")) / 12700 for k in ("cx", "cy"))
        expected = (120, 54) if not used else (208, 100)
        require(abs(width - expected[0]) <= 2 and abs(height - expected[1]) <= 2,
                "Incorrect picture dimensions")
        flow.append("[logo]" if not used else "[figure]")
        used.add(blip.get(REL + "embed"))
    require(used == set(images) and len(list(document.iter(W + "drawing"))) == 2
            and flow == PICTURE_FLOW and breaks == [7, 9],
            "Missing pictures or incorrect illustrated reading order or page breaks")
    print("Verified DOCX inline pictures, internal media and editable table order")


def verify_picture_render(pdf, edited, raster):
    text = subprocess.run(["pdftotext", "-layout", "-enc", "UTF-8", pdf, "-"],
                          capture_output=True, timeout=30, check=True).stdout.decode("utf-8")
    rows = " ".join(cell for row in LAYOUT_TABLE for cell in row)
    first = " ".join(s for s in PICTURE_FLOW[:7] if not s.startswith("[") or s == "[table]")
    first = first.replace("[table]", rows)
    if edited:
        first = first.replace(LAYOUT_BEFORE, LAYOUT_AFTER)
    expected = [first, " ".join(PICTURE_FLOW[7:9]), " ".join(PICTURE_FLOW[9:]), ""]
    require([" ".join(page.split()) for page in text.split("\f")] == expected,
            "Picture import changed the reading order, visible text or page breaks")
    width, _, rgb = raster(pdf, 1)
    # Check each color in its own part of the rendered artwork. Use a small
    # channel tolerance for image resampling and Writer's PDF recompression.
    def region(target, minimum):
        candidates = [i for i, (red, green, blue) in enumerate(zip(rgb[0::3], rgb[1::3], rgb[2::3]))
                      if abs(red - target[0]) <= 24 and abs(green - target[1]) <= 24
                      and abs(blue - target[2]) <= 24]
        require(len(candidates) >= minimum, "Picture colors did not survive the Writer round trip")
        # A recompressed boundary can resemble a different swatch. Measure
        # the central 98% of each axis so a stray pixel cannot move the box.
        xs = sorted(i % width for i in candidates)
        trim = len(xs) // 100
        return xs[trim], candidates[trim] // width, xs[-1 - trim], candidates[-1 - trim] // width

    red, yellow, blue, cyan = [region(color, 900) for color in
                               ((220, 30, 30), (244, 220, 35), (30, 60, 220), (35, 220, 225))]
    orange, teal = [region(color, 6500) for color in ((246, 116, 24), (16, 157, 122))]
    require(red[2] <= yellow[0] and blue[2] <= cyan[0] and red[3] <= blue[1]
            and yellow[3] <= cyan[1] and max(blue[3], cyan[3]) < min(orange[1], teal[1])
            and orange[2] <= teal[0], "Writer moved or reflected a picture")
    boxes = subprocess.run(["pdftotext", "-f", "1", "-l", "1", "-bbox", pdf, "-"],
                           capture_output=True, timeout=30, check=True).stdout
    words = {word.text: float(word.get("yMin")) for word in ET.fromstring(boxes).iter()
             if word.tag.endswith("}word")}
    require(words.get("Illustrated", float("inf")) < red[1] < blue[3]
            < words.get("before", -1) < orange[1] < orange[3]
            < words.get("after", -1) < words.get("Item", -1),
            "Picture no longer appears between the expected text blocks")


def check_layout_writer(path, reader, raster=None):
    def verify(path, edited=False):
        if raster:
            verify_picture_render(path, edited, raster)
        else:
            verify_layout_render(path, edited)

    with tempfile.TemporaryDirectory(prefix="docx-layout-check-") as directory:
        work = Path(directory)
        verify(convert(reader, path, "pdf", work))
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
        verify(convert(reader, edited_docx, "pdf", work), edited=True)
    print("LibreOffice reopened the one-cell edit in the Writer copy; the saved DOCX rendered unchanged pages")


def check_docx(directory, raster):
    pictures = (directory / "docx-pictures.docx").resolve(strict=True)
    check_picture_package(pictures)
    path = (directory / "docx-editable.docx").resolve(strict=True)
    check_package(path)
    layout = (directory / "docx-layout.docx").resolve(strict=True)
    check_package(layout, layout=True)
    if (directory / "ocr-searchable.pdf").is_file() or os.environ.get("NINEHUNDREDPDF_REQUIRE_ENGLISH_OCR"):
        check_package(directory / "docx-ocr-default.docx", expected_pages=["ON FILE", "", "", "", "", ""],
                      forbidden_markers=("OFFLINE", "READING TEST"))
        check_package(directory / "docx-ocr.docx", ocr=True)
    reader = shutil.which("libreoffice") or shutil.which("soffice")
    if reader:
        check_writer(path, reader)
        check_layout_writer(layout, reader)
        check_layout_writer(pictures, reader, raster)
    else:
        require(os.environ.get("NINEHUNDREDPDF_REQUIRE_DOCX_READER") != "1",
                "LibreOffice is required to verify DOCX rendering")
        print("LibreOffice not available, DOCX reader check skipped")


def check_visibility(directory):
    reader = shutil.which("libreoffice") or shutil.which("soffice")
    require(reader or os.environ.get("NINEHUNDREDPDF_REQUIRE_DOCX_READER") != "1",
            "LibreOffice is required to verify the Word visibility options")
    for name, pages, excluded in VISIBILITY_CASES:
        path = (directory / name).resolve(strict=True)
        check_package(path, expected_pages=pages, forbidden_markers=excluded + INELIGIBLE_LAYER_MARKERS)
        if reader:
            with tempfile.TemporaryDirectory(prefix="docx-visibility-") as temporary:
                work = Path(temporary)
                verify_visibility_render(convert(reader, path, "pdf", work), pages)
                if len(pages) > 1:
                    saved = convert(reader, path, "docx", work)
                    reopened = work / "reopened"
                    reopened.mkdir()
                    verify_visibility_render(convert(reader, saved, "pdf", reopened), pages)
    print("Checked all Word package parts for hidden and ineligible synthetic text")
    if reader:
        print("LibreOffice and Poppler agreed on default and opt-in Word copies after reopening and saving")


def verify_visibility_render(pdf, expected):
    result = subprocess.run(["pdftotext", "-layout", "-enc", "UTF-8", pdf, "-"],
                            capture_output=True, timeout=30)
    require(result.returncode == 0, "Could not read the Writer visibility PDF")
    extracted = result.stdout.decode("utf-8").split("\f")
    require(extracted[-1] == "" and [" ".join(page.split()) for page in extracted[:-1]] == expected,
            "Writer changed visibility choices, text, or page boundaries")


ROTATION_ANGLES = (0, 90, 180, 270)
ROTATION_FORBIDDEN = (b"ROTATEDHIDDENMARKER", b"ROTATEDCROPMARKER", b"ROTATEDCLIPMARKER",
                      b"ROTATEDCROSSMARKER")
ROTATION_SWATCHES = ((220, 30, 30), (244, 220, 35), (30, 60, 220), (35, 220, 225))


def rotation_pages(edited=False):
    pages = []
    for angle in ROTATION_ANGLES:
        pages.append(f"Displayed columns {angle} ALPHA LEFT BRAVO LEFT CHARLIE LEFT "
                     f"DELTA RIGHT ECHO RIGHT FOXTROT RIGHT End columns {angle}")
        rows = [row.copy() for row in LAYOUT_TABLE]
        if edited:
            rows[2][0] += f" R{angle}"
        pages.append(f"Displayed table {angle} " + " ".join(cell for row in rows for cell in row)
                     + f" Table notes {angle}.")
        pages.append(f"Displayed picture {angle} Text above picture. Text below picture.")
    pages.append("SIDE ONE Sideways fallback SIDE TWO SIDE THREE SIDE FOUR SIDE FIVE "
                 "SIDE SIX SIDE SEVEN SIDE EIGHT SIDE NINE")
    return pages


def check_rotations_document(document, images):
    body = document.find(W + "body")
    require(body is not None, "Missing rotated DOCX body")
    pages, tables, used = [[]], [], []
    for block in body:
        if block.tag == W + "p":
            if block.find(f"{W}pPr/{W}pageBreakBefore") is not None:
                pages.append([])
            text = paragraph_text(block).strip()
            if text:
                pages[-1].append(text)
            for inline in block.iter(WP + "inline"):
                blip = inline.find(".//" + DRAW + "blip")
                extent = inline.find(WP + "extent")
                require(blip is not None and blip.get(REL + "embed") in images
                        and not blip.get(REL + "link") and extent is not None,
                        "Rotated picture is not internally embedded")
                width, height = (int(extent.get(k, "0")) / 12700 for k in ("cx", "cy"))
                require(abs(width - 132) <= 2 and abs(height - 72) <= 2,
                        "Rotated picture dimensions changed")
                used.append((len(pages), blip.get(REL + "embed")))
                pages[-1].append("[picture]")
        elif block.tag == W + "tbl":
            rows = table_cells(block)
            tables.append((len(pages), rows))
            pages[-1].extend(" ".join(row) for row in rows)
    for index in (2, 5, 8, 11):
        require(len(pages) > index and pages[index][1:] == ["Text above picture.", "[picture]", "Text below picture."],
                "Rotated picture changed reading order")
    actual = [" ".join(" ".join(item for item in page if item != "[picture]").split()) for page in pages]
    require(actual == rotation_pages(), "Rotated DOCX reading order, crop or page breaks changed")
    require(tables == [(2, LAYOUT_TABLE), (5, LAYOUT_TABLE), (8, LAYOUT_TABLE), (11, LAYOUT_TABLE)],
            "Rotated DOCX tables lost editable cells")
    require([page for page, _ in used] == [3, 6, 9, 12]
            and {link for _, link in used} == set(images) and len(used) == 4,
            "Rotated pictures are missing, duplicated or on wrong pages")
    require(len(list(document.iter(W + "drawing"))) == 4,
            "Unexpected rotated drawings")
    ids = [node.get("id") for node in document.iter(WP + "docPr")]
    require(len(ids) == 4 and len(set(ids)) == 4 and all(ids), "Duplicate drawing IDs")


def check_rotations_package(path):
    static = {"[Content_Types].xml", "_rels/.rels", "word/document.xml",
              "word/styles.xml", "word/_rels/document.xml.rels"}
    raw = path.read_bytes()
    require(not any(marker in raw for marker in ROTATION_FORBIDDEN), "Cropped text leaked into rotated DOCX")
    with ZipFile(path) as archive:
        media = {name for name in archive.namelist() if name.startswith("word/media/")}
        require(len(media) == 4 and len(archive.infolist()) == len(static) + 4
                and set(archive.namelist()) == static | media and not archive.comment
                and archive.testzip() is None, "Unexpected rotated DOCX parts")
        for entry in archive.infolist():
            data = archive.read(entry)
            require(not entry.comment and not entry.extra
                    and not any(marker in data or marker in entry.filename.encode("utf-8")
                                for marker in ROTATION_FORBIDDEN),
                    "Unexpected metadata or cropped text in rotated DOCX")
            if entry.filename in media:
                require(re.fullmatch(r"word/media/[a-zA-Z]+[0-9]+\.png", entry.filename),
                        "Unexpected rotated media name")
                check_picture_png(data)
        content_types = ET.fromstring(archive.read("[Content_Types].xml"))
        require(any(node.get("Extension") == "png" and node.get("ContentType") == "image/png"
                    for node in content_types), "Missing rotated PNG content type")
        roots = list(ET.fromstring(archive.read("_rels/.rels")))
        links = list(ET.fromstring(archive.read("word/_rels/document.xml.rels")))
        require(len(roots) == 1 and roots[0].get("Target") == "word/document.xml"
                and roots[0].get("Type") == RELATIONSHIPS + "/officeDocument"
                and len(links) == 5
                and all(link.get("TargetMode", "Internal") == "Internal" for link in roots + links),
                "Unexpected rotated DOCX relationships")
        images = {link.get("Id"): "word/" + link.get("Target", "") for link in links
                  if link.get("Type") == RELATIONSHIPS + "/image"}
        require(len({link.get("Id") for link in links}) == 5 and set(images.values()) == media
                and any(link.get("Target") == "styles.xml" and link.get("Type") == RELATIONSHIPS + "/styles"
                        for link in links), "Invalid rotated image links")
        document = ET.fromstring(archive.read("word/document.xml"))
    check_rotations_document(document, images)


def rotation_raster(path, page):
    result = subprocess.run(["pdftoppm", "-f", str(page), "-l", str(page), "-singlefile", "-r", "72", "-cropbox", path],
                            capture_output=True, timeout=30, check=True)
    header = re.match(rb"P6\n(\d+) (\d+)\n255\n", result.stdout)
    require(header is not None, "Unexpected rotated Writer raster header")
    width, height = map(int, header.groups())
    rgb = result.stdout[header.end():]
    require(len(rgb) == width * height * 3, "Incomplete rotated Writer raster")
    return width, height, rgb


def check_rotation_colors(image):
    width, _, rgb = image
    colors = list(zip(rgb[0::3], rgb[1::3], rgb[2::3]))
    boxes = []
    for target in ROTATION_SWATCHES:
        positions = [index for index, color in enumerate(colors)
                     if all(abs(a - b) <= 24 for a, b in zip(color, target))]
        require(len(positions) >= 1200, "Rotated picture lost a color quadrant")
        xs = sorted(index % width for index in positions)
        ys = sorted(index // width for index in positions)
        trim = len(positions) // 100
        boxes.append((xs[trim], ys[trim], xs[-1 - trim], ys[-1 - trim]))
    red, yellow, blue, cyan = boxes
    require(red[2] <= yellow[0] and blue[2] <= cyan[0]
            and red[3] <= blue[1] and yellow[3] <= cyan[1],
            "Rotated picture was mirrored or turned")
    left, top = min(box[0] for box in boxes), min(box[1] for box in boxes)
    right, bottom = max(box[2] for box in boxes), max(box[3] for box in boxes)
    require(abs((right - left + 1) - 132) <= 6 and abs((bottom - top + 1) - 72) <= 6,
            "Rotated picture size or visible area changed")
    return top, bottom


def verify_rotations_render(pdf, edited=False):
    result = subprocess.run(["pdftotext", "-layout", "-enc", "UTF-8", pdf, "-"],
                            capture_output=True, timeout=30, check=True)
    pages = result.stdout.decode("utf-8").split("\f")
    actual = [" ".join(page.split()) for page in pages[:-1]]
    require(pages[-1] == "" and actual == rotation_pages(edited),
            "Writer changed rotated text, reading order or page breaks")
    for page in (3, 6, 9, 12):
        top, bottom = check_rotation_colors(rotation_raster(pdf, page))
        result = subprocess.run(["pdftotext", "-f", str(page), "-l", str(page), "-bbox", pdf, "-"],
                                capture_output=True, timeout=30, check=True)
        words = {word.text: float(word.get("yMin")) for word in ET.fromstring(result.stdout).iter()
                 if word.tag.endswith("}word")}
        require(words.get("above", float("inf")) < top < bottom < words.get("below", -1),
                "Rotated picture no longer appears between its text blocks")


def check_rotations_writer(path, reader):
    with tempfile.TemporaryDirectory(prefix="docx-rotations-") as temporary:
        work = Path(temporary)
        verify_rotations_render(convert(reader, path, "pdf", work))
        writer_copy = convert(reader, path, "odt", work)
        edited = work / "edited-rotations.odt"
        with ZipFile(writer_copy) as source, ZipFile(edited, "w") as target:
            for entry in source.infolist():
                data = source.read(entry)
                if entry.filename == "content.xml":
                    before = b"Paper &amp; ink"
                    require(data.count(before) == 4, "Missing rotated Writer table cells")
                    angles = iter(ROTATION_ANGLES)
                    data = re.sub(re.escape(before),
                                  lambda match: match.group() + f" R{next(angles)}".encode(), data)
                target.writestr(entry, data)
        saved = convert(reader, edited, "docx", work)
        with ZipFile(saved) as archive:
            document = ET.fromstring(archive.read("word/document.xml"))
        expected = []
        for angle in ROTATION_ANGLES:
            rows = [row.copy() for row in LAYOUT_TABLE]
            rows[2][0] += f" R{angle}"
            expected.append(rows)
        require([table_cells(table) for table in document.iter(W + "tbl")] == expected,
                "Edited rotated Writer tables changed or ceased to be editable")
        verify_rotations_render(convert(reader, saved, "pdf", work), edited=True)


def check_rotation_source(path):
    info = subprocess.run(["pdfinfo", "-f", "1", "-l", "13", "-box", path],
                          capture_output=True, timeout=30, check=True).stdout.decode("utf-8")
    rotations = {int(page): int(angle) for page, angle in
                 re.findall(r"^Page\s+(\d+)\s+rot:\s+(\d+)\s*$", info, re.MULTILINE)}
    crops = {int(page): tuple(map(float, (x0, y0, x1, y1)))
             for page, x0, y0, x1, y1 in re.findall(
                 r"^Page\s+(\d+)\s+CropBox:\s+([-\d.]+)\s+([-\d.]+)\s+([-\d.]+)\s+([-\d.]+)\s*$",
                 info, re.MULTILINE)}
    expected_angles = [angle for angle in ROTATION_ANGLES for _ in range(3)] + [90]
    require(rotations == dict(enumerate(expected_angles, 1)) and set(crops) == set(rotations),
            "Rotation source pages or angles changed")
    for page, angle in rotations.items():
        x0, y0, x1, y1 = crops[page]
        width, height = ((510, 690) if angle in (0, 180) else (690, 510))
        require((x0, y0, x1 - x0, y1 - y0) == (43, 47, width, height),
                "Rotation source crop offsets or visible size changed")


def check_rotations(directory):
    check_rotation_source((directory / "docx-rotations-source.pdf").resolve(strict=True))
    path = (directory / "docx-rotations.docx").resolve(strict=True)
    check_rotations_package(path)
    reader = shutil.which("libreoffice") or shutil.which("soffice")
    if reader:
        check_rotations_writer(path, reader)
        print("Rotated Word pages, pictures and edited cells passed LibreOffice and Poppler")
    else:
        require(os.environ.get("NINEHUNDREDPDF_REQUIRE_DOCX_READER") != "1",
                "LibreOffice is required to verify rotated Word pages")
        print("LibreOffice not available, rotated DOCX reader check skipped")


if __name__ == "__main__":
    if len(sys.argv) != 3 or sys.argv[1] not in {"--visibility-only", "--rotations-only"}:
        sys.exit("Usage: check_docx.py (--visibility-only|--rotations-only) OUTPUT_DIRECTORY")
    try:
        if sys.argv[1] == "--rotations-only":
            check_rotations(Path(sys.argv[2]))
        else:
            check_visibility(Path(sys.argv[2]))
    except (OSError, ValueError, subprocess.TimeoutExpired, subprocess.CalledProcessError, BadZipFile, ET.ParseError) as error:
        if sys.argv[1] == "--rotations-only":
            detail = str(error) if isinstance(error, VerificationError) else "reader or package error"
            sys.exit(f"Word rotation outputs: {detail}")
        sys.exit(f"Word visibility outputs: {error}")
