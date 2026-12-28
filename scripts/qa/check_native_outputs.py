#!/usr/bin/env python3
"""Read the native suite's synthetic PDFs independently with Poppler."""

import json
import os
from pathlib import Path
import re
import subprocess
import sys
import unicodedata
import xml.etree.ElementTree as ET

from check_docx import check_docx


def require(condition, message):
    if not condition:
        raise ValueError(message)


def poppler(*args):
    # Keep command arguments out of diagnostics, including synthetic access labels.
    try:
        result = subprocess.run(
            args, capture_output=True, timeout=30, env={**os.environ, "LC_ALL": "C"}
        )
    except subprocess.TimeoutExpired:
        raise ValueError(f"{args[0]} timed out") from None
    except OSError:
        raise ValueError(f"Could not run {args[0]}") from None
    if result.returncode:
        sensitive = args[0] == "pdfsig" or "-opw" in args or "-upw" in args
        detail = "" if sensitive else result.stderr.decode("utf-8", errors="replace").strip()
        raise ValueError(f"{args[0]} failed ({result.returncode}) {detail}".rstrip())
    return result.stdout


def page_text(path, *options):
    text = poppler("pdftotext", *options, "-enc", "UTF-8", path, "-").decode("utf-8")
    pages = text.split("\f")
    require(pages[-1] == "", f"{path.name}: missing final Poppler page boundary")
    return [page.strip() for page in pages[:-1]]


def raster(path, page, *options):
    number = str(page)
    ppm = poppler("pdftoppm", *options, "-f", number, "-l", number, "-singlefile", "-r", "72", "-cropbox", path)
    header = re.match(rb"P6\n(\d+) (\d+)\n255\n", ppm)
    require(header, f"{path.name} page {page}: unexpected Poppler raster header")
    width, height = (int(value) for value in header.groups())
    rgb = ppm[header.end():]
    require(len(rgb) == width * height * 3, f"{path.name} page {page}: incomplete Poppler raster")
    return width, height, rgb


def color_positions(image, matches):
    width, _, rgb = image
    colors = zip(rgb[0::3], rgb[1::3], rgb[2::3])
    return [
        (index % width, index // width)
        for index, (red, green, blue) in enumerate(colors)
        if matches(red, green, blue)
    ]


def bounds(positions):
    xs, ys = zip(*positions)
    return min(xs), min(ys), max(xs), max(ys)


def check_signed_copies(directory):
    source = directory / "signature-save-source.pdf"
    clean = directory / "signature-save-clean.pdf"
    annotated = directory / "signature-save-annotated.pdf"
    reordered = directory / "signature-save-reordered.pdf"
    require(source.read_bytes() == clean.read_bytes(), "Clean copy changed signed bytes")
    # Verify the generated signature offline. Keep certificate details out of diagnostics.
    report = poppler("pdfsig", "-nocert", "-nssdir", directory, clean)
    require(b"Signature Validation: Signature is Valid" in report and b"Total document signed" in report,
            "The original signature no longer covers the entire clean copy")
    labels = ["Signed first page", "Signed second page"]
    require(page_text(source) == labels, "Signed fixture page text changed")
    require(page_text(annotated) == labels, "Annotation changed the signed page text")
    require(page_text(reordered) == labels[::-1], "Reordered pages lost their text or order")
    for page in (1, 2):
        before = raster(source, page)
        require(raster(reordered, 3 - page) == before, "Reordered page artwork changed")
        require(raster(annotated, page, "-hide-annotations") == before,
                "Adding a note changed underlying page artwork")
    print("Signed copy integrity, page order and artwork verified")


def check_pdfa(directory):
    source = directory / "pdfa-source.pdf"
    copy = directory / "pdfa-archive.pdf"
    if not copy.exists() and os.environ.get("NINEHUNDREDPDF_REQUIRE_PDFA") != "1":
        return
    require(page_text(source) == ["Archive landscape", "Archive portrait"],
            "PDF/A source text or order changed")
    require(page_text(copy) == ["", ""], "Archival copy has unexpected text or page count")
    colors = [
        (lambda r, g, b: r > 210 and g < 45 and b < 45,
         lambda r, g, b: r < 45 and g > 210 and b < 45),
        (lambda r, g, b: r < 45 and g < 45 and b > 210,
         lambda r, g, b: r > 210 and g < 45 and b > 210),
    ]
    for page, size in enumerate([(240, 180), (180, 240)], start=1):
        original = raster(source, page)
        saved = raster(copy, page)
        require(original[:2] == saved[:2] == size, "PDF/A page size or rotation changed")
        require(not color_positions(saved, lambda r, g, b: r > 210 and g > 210 and b < 45),
                "Cropped yellow landmark leaked into PDF/A output")
        for color in colors[page - 1]:
            before = color_positions(original, color)
            after = color_positions(saved, color)
            require(len(before) > 1000 and len(after) > 1000, "Missing PDF/A color landmark")
            require(all(abs(a - b) <= 2 for a, b in zip(bounds(before), bounds(after))),
                    "PDF/A color landmark moved or changed shape")
        # Independent renderers can anti-alias glyphs and edges differently.
        difference = sum(abs(a - b) for a, b in zip(original[2], saved[2]))
        require(difference <= 5 * len(original[2]), "Visible PDF/A content changed")
        require(len(color_positions(saved, lambda r, g, b: max(r, g, b) < 120)) > 40,
                "Rasterized label missing from PDF/A copy")
    print("Poppler verified image-only PDF/A page order, crop, rotation, colors and labels")
    check_searchable_pdfa(directory)
    check_preserved_pdfa(directory)


def check_preserved_pdfa(directory):
    source = directory / "pdfa-preserve-source.pdf"
    image_only = directory / "pdfa-preserve-image-only.pdf"
    archive = directory / "pdfa-preserve-selectable.pdf"
    expected = [
        ["Archive record", "Résumé Ångström", "ID INV-0427", "Total 1,234.50"],
        ["Quarter report", "Café 17 / Qty 208", "Balance -0.75", "Ref ZX-090"],
    ]
    require(page_text(image_only) == ["", ""], "Unexpected text in PDF/A image reference")
    for path in (source, archive):
        lines = [text.splitlines() for text in page_text(path, "-cropbox", "-raw")]
        require(lines == expected, "PDF/A changed digital text, accents, numbers or line order")

    def read_words(path):
        tree = ET.fromstring(poppler("pdftotext", "-cropbox", "-bbox", path, "-"))
        pages = tree.findall(".//{*}page")
        require(len(pages) == 2, "PDF/A changed digital page count")
        return [page.findall(".//{*}word") for page in pages]

    def word_box(word):
        return tuple(float(word.attrib[key]) for key in ("xMin", "yMin", "xMax", "yMax"))

    for page, (before, after) in enumerate(zip(read_words(source), read_words(archive)), 1):
        words = " ".join(expected[page - 1]).split()
        require([w.text for w in before] == [w.text for w in after] == words,
                f"Wrong selectable words on PDF/A page {page}")
        original = raster(source, page)
        saved = raster(archive, page)
        require(saved[:2] == original[:2] == (430, 280), "PDF/A visible dimensions changed")
        require(saved == raster(image_only, page), "Digital selection layer changed visible pixels")
        ink = color_positions(saved, lambda r, g, b: max(r, g, b) < 150)
        for old, new in zip(before, after):
            x0, y0, x1, y1 = word_box(new)
            left, top, right, bottom = word_box(old)
            require(abs(x0 - left) <= 2 and abs(x1 - right) <= 2
                    and abs(y0 + y1 - top - bottom) <= 6 and 8 <= y1 - y0 <= 24,
                    f"Misplaced digital PDF/A selection on page {page}")
            require(any(x0 <= x <= x1 and y0 <= y <= y1 for x, y in ink),
                    f"Digital PDF/A word away from printed ink on page {page}")
        difference = sum(abs(a - b) for a, b in zip(original[2], saved[2]))
        require(difference <= 5 * len(original[2]), "Digital page appearance changed")
    print("Poppler verified exact digital PDF/A text, word positions, amounts and image agreement")


STANDARD_FONT_TEXT = [
    ["Courier ledger", "Résumé Ångström", "Invoice CN-0417", "Total 1,234.50"],
    ["Times summary", "Café déjà vu", "Ref TS-090", "Balance -0.75"],
    ["Mixed font ledger", "Réf MIX-208", "Total 9,876.10", "Charge 17.30"],
]
STANDARD_SOURCE_FONTS = (("Courier",), ("Times-Roman",), ("Courier", "Times-Roman", "Helvetica"))


class StandardFontError(ValueError):
    """Fixed, path-free failure in the standard-font QA checks."""


def standard_require(condition, message):
    if not condition:
        raise StandardFontError(message)


def standard_font_poppler(*args):
    # The CLI can contain paths. Keep subprocess diagnostics out of errors.
    try:
        result = subprocess.run(args, capture_output=True, timeout=30, env={**os.environ, "LC_ALL": "C"})
    except (OSError, subprocess.TimeoutExpired):
        raise StandardFontError("Standard-font reader could not run") from None
    standard_require(result.returncode == 0, "Standard-font reader failed")
    return result.stdout


def standard_font_lines(path):
    pages = standard_font_poppler("pdftotext", "-cropbox", "-raw", "-enc", "UTF-8", path, "-").decode("utf-8").split("\f")
    standard_require(pages[-1] == "" and len(pages) == 4, "Standard-font page boundaries changed")
    return [page.strip().splitlines() for page in pages[:-1]]


def standard_font_words(path):
    tree = ET.fromstring(standard_font_poppler("pdftotext", "-cropbox", "-bbox", path, "-"))
    pages = tree.findall(".//{*}page")
    standard_require(len(pages) == 3, "Standard-font page count changed")
    return [page.findall(".//{*}word") for page in pages]


def validate_standard_font_listing(report, expected):
    lines = report.decode("utf-8").splitlines()
    standard_require(len(lines) >= 2, "Missing standard-font inventory")
    records = lines[2:]
    names = []
    for line in records:
        match = re.match(r"^\s*(\S+)\s+Type 1\s+WinAnsi\s+", line)
        standard_require(match is not None, "Source does not use explicit Type 1 WinAnsi fonts")
        names.append(match.group(1))
    standard_require(sorted(names) == sorted(expected), "Source font families changed")


def validate_archival_font_listing(report, count=3):
    lines = report.decode("utf-8").splitlines()
    fonts = lines[2:]
    standard_require(len(fonts) == count and all(
        re.search(r"\bType 3\s+\S+\s+yes\s+\S+\s+yes\b", line) for line in fonts
    ), "PDF/A selectable fonts or embedded Unicode mappings changed")
    object_ids = [re.search(r"\s(\d+)\s+(\d+)\s*$", line) for line in fonts]
    standard_require(all(object_ids) and len({match.groups() for match in object_ids}) == count,
                     "PDF/A selectable font objects are not distinct")


def standard_font_raster(path, page, dpi=72):
    ppm = standard_font_poppler("pdftoppm", "-f", str(page), "-l", str(page),
                                "-singlefile", "-r", str(dpi), "-cropbox", path)
    header = re.match(rb"P6\n(\d+) (\d+)\n255\n", ppm)
    standard_require(header is not None, "Unexpected standard-font raster")
    width, height = map(int, header.groups())
    rgb = ppm[header.end():]
    standard_require(len(rgb) == width * height * 3, "Incomplete standard-font raster")
    return width, height, rgb


def compare_standard_font_page(before, after, original, saved, image_only, expected, *, appearance=None):
    words = " ".join(expected).split()
    standard_require([word.text for word in before] == [word.text for word in after] == words,
            "Standard-font selectable words or order changed")
    standard_require(original[:2] == saved[:2] == image_only[:2] == (430, 280),
            "Standard-font visible page dimensions changed")
    standard_require(saved == image_only, "Standard-font text layer changed visible pixels")
    ink = color_positions(saved, lambda r, g, b: max(r, g, b) < 150)
    for old, new in zip(before, after):
        left, top, right, bottom = (float(old.attrib[key]) for key in ("xMin", "yMin", "xMax", "yMax"))
        x0, y0, x1, y1 = (float(new.attrib[key]) for key in ("xMin", "yMin", "xMax", "yMax"))
        standard_require(abs(x0 - left) <= 2 and abs(x1 - right) <= 2
                and abs(y0 + y1 - top - bottom) <= 6
                and 8 <= y1 - y0 <= min(30, 2 * (bottom - top) + 1),
                "Standard-font selectable word position changed")
        word_ink = [(x, y) for x, y in ink if x0 <= x <= x1 and y0 <= y <= y1]
        standard_require(bool(word_ink), "Standard-font selectable word misses visible ink")
        ink_width = max(x for x, _ in word_ink) - min(x for x, _ in word_ink) + 1
        standard_require(ink_width >= max(1, (x1 - x0) * 0.45 - 2)
                         and len(word_ink) >= max(1, int((x1 - x0) * 0.25)),
                         "Standard-font visible word ink is incomplete")
    source_pixels, archive_pixels = appearance if appearance is not None else (original[2], saved[2])
    difference = sum(abs(a - b) for a, b in zip(source_pixels, archive_pixels))
    standard_require(difference <= 5 * len(source_pixels), "Standard-font page appearance changed")


def check_standard_fonts(directory):
    source = directory / "pdfa-standard-fonts-source.pdf"
    image_only = directory / "pdfa-standard-fonts-image-only.pdf"
    archive = directory / "pdfa-standard-fonts-selectable.pdf"
    standard_require(standard_font_lines(source) == STANDARD_FONT_TEXT, "Source standard-font text changed")
    standard_require(standard_font_lines(archive) == STANDARD_FONT_TEXT, "PDF/A standard-font text changed")
    standard_require(standard_font_lines(image_only) == [[], [], []], "Image-only reference contains selectable text")
    for page, families in enumerate(STANDARD_SOURCE_FONTS, 1):
        validate_standard_font_listing(standard_font_poppler("pdffonts", "-f", str(page), "-l", str(page), source), families)
    reference_fonts = standard_font_poppler("pdffonts", image_only).decode("utf-8").splitlines()
    standard_require(len(reference_fonts) == 2, "Image-only reference unexpectedly contains fonts")
    validate_archival_font_listing(standard_font_poppler("pdffonts", archive))
    for page, (before, after) in enumerate(zip(standard_font_words(source), standard_font_words(archive)), 1):
        compare_standard_font_page(before, after, standard_font_raster(source, page),
                                   standard_font_raster(archive, page), standard_font_raster(image_only, page),
                                   STANDARD_FONT_TEXT[page - 1])
    print("Poppler verified standard-font PDF/A text, word positions, font mappings and pixels")


ROTATED_SELECTABLE_LINES = [
    "Faktura / Invoice 00042",
    "Résumé Ångström",
    "Antal / Qty 007",
    "Totalt / Total 1 234,50",
]
ROTATED_SELECTABLE_STARTS = ((34, 52), (43, 99), (38, 147), (47, 197))
BOLD_SELECTABLE_LINES = [
    "Faktura / Årsöversikt 00042",
    "Résumé Ångström",
    "Antal / Qty 007",
    "Totalt / Total 1 234,50",
    "Referens REF-0042",
]
BOLD_SELECTABLE_STARTS = (*ROTATED_SELECTABLE_STARTS, (53, 239))


def check_rotated_source_geometry(info):
    rows = re.findall(r"^Page\s+(\d+) (rot|CropBox):[ \t]+([^\n]+)$", info, re.MULTILINE)
    standard_require(len(rows) == 8, "Rotated source page geometry is incomplete")
    parsed = {(int(page), kind): value.split() for page, kind, value in rows}
    standard_require(len(parsed) == 8, "Rotated source page geometry is duplicated")
    for number, angle in enumerate((0, 90, 180, 270), 1):
        expected = [35, 30, 465, 310] if angle in (0, 180) else [35, 30, 315, 460]
        standard_require(parsed.get((number, "rot")) == [str(angle)] and
                         list(map(float, parsed.get((number, "CropBox"), []))) == expected,
                         "Rotated source crop or rotation changed")


def check_rotated_source_positions(words, lines=ROTATED_SELECTABLE_LINES, starts=ROTATED_SELECTABLE_STARTS):
    index = 0
    for line, (x, baseline) in zip(lines, starts):
        first = words[index]
        left = float(first.attrib["xMin"])
        top = float(first.attrib["yMin"])
        bottom = float(first.attrib["yMax"])
        standard_require(abs(left - x) <= 2 and abs((top + bottom) / 2 - baseline) <= 15,
                         "Rotated source word placement changed")
        index += len(line.split())


def check_bold_word_ends(before, after, original, saved):
    probes = {"Faktura", "Årsöversikt", "Résumé"}
    source_ink = color_positions(original, lambda r, g, b: max(r, g, b) < 150)
    archive_ink = color_positions(saved, lambda r, g, b: max(r, g, b) < 150)
    checked = set()
    for old, new in zip(before, after):
        if old.text not in probes:
            continue
        x0, y0, x1, y1 = (float(old.attrib[key]) for key in ("xMin", "yMin", "xMax", "yMax"))
        visible = [x + 0.5 for x, y in source_ink
                   if x0 - 1 <= x + 0.5 <= x1 + 1 and y0 - 1 <= y + 0.5 <= y1 + 1]
        standard_require(bool(visible), "A bold heading word is missing its source ink")
        rightmost = max(visible)
        left, top, right, bottom = (float(new.attrib[key]) for key in ("xMin", "yMin", "xMax", "yMax"))
        standard_require(rightmost <= right + 1 and any(
            max(left, rightmost - 1.5) <= x + 0.5 <= right + 1
            and top <= y + 0.5 <= bottom for x, y in archive_ink
        ), "A selectable bold word misses the final printed letter before a space")
        checked.add(old.text)
    standard_require(checked == probes, "Bold heading word-end probes are incomplete")


def check_rotated_selectable(directory, *, bold=False):
    prefix = "pdfa-bold-text" if bold else "pdfa-rotated-text"
    source = directory / f"{prefix}-source.pdf"
    image_only = directory / f"{prefix}-image-only.pdf"
    archive = directory / f"{prefix}-selectable.pdf"
    expected = BOLD_SELECTABLE_LINES if bold else ROTATED_SELECTABLE_LINES
    starts = BOLD_SELECTABLE_STARTS if bold else ROTATED_SELECTABLE_STARTS
    families = ("Helvetica", "Times-Roman", "Courier")
    if bold:
        families += ("Helvetica-Bold", "Times-Bold")

    def lines(path):
        result = standard_font_poppler("pdftotext", "-cropbox", "-raw", "-enc", "UTF-8", path, "-").decode("utf-8").split("\f")
        standard_require(len(result) == 5 and result[-1] == "", "Rotated selectable page boundaries changed")
        return [page.strip().splitlines() for page in result[:-1]]

    def words(path):
        tree = ET.fromstring(standard_font_poppler("pdftotext", "-cropbox", "-bbox", path, "-"))
        pages = tree.findall(".//{*}page")
        standard_require(len(pages) == 4, "Rotated selectable page count changed")
        return [page.findall(".//{*}word") for page in pages]

    check_rotated_source_geometry(standard_font_poppler("pdfinfo", "-box", "-f", "1", "-l", "4", source).decode("utf-8"))
    standard_require(lines(source) == [expected] * 4, "Rotated source text or order changed")
    standard_require(lines(archive) == [expected] * 4, "Rotated selectable text or order changed")
    standard_require(lines(image_only) == [[]] * 4, "Rotated image-only reference contains text")
    for number in range(1, 5):
        validate_standard_font_listing(
            standard_font_poppler("pdffonts", "-f", str(number), "-l", str(number), source), families
        )
    validate_archival_font_listing(standard_font_poppler("pdffonts", archive), len(families))
    standard_require(len(standard_font_poppler("pdffonts", image_only).decode("utf-8").splitlines()) == 2,
                     "Rotated image-only reference unexpectedly contains fonts")
    for number, (before, after) in enumerate(zip(words(source), words(archive)), 1):
        check_rotated_source_positions(before, expected, starts)
        original = standard_font_raster(source, number)
        saved = standard_font_raster(archive, number)
        appearance = None
        if bold:
            # At 72 dpi, Poppler hints the original vector headings and downsamples the
            # 150 dpi archive image differently. Compare appearance at the export resolution.
            source_150 = standard_font_raster(source, number, dpi=150)
            archive_150 = standard_font_raster(archive, number, dpi=150)
            reference_150 = standard_font_raster(image_only, number, dpi=150)
            standard_require(source_150[:2] == archive_150[:2] == reference_150[:2] == (896, 584),
                             "Bold archive raster dimensions changed at export resolution")
            standard_require(archive_150 == reference_150,
                             "Bold selection changed archival pixels at export resolution")
            appearance = (source_150[2], archive_150[2])
        compare_standard_font_page(before, after, original, saved,
                                   standard_font_raster(image_only, number), expected, appearance=appearance)
        if bold:
            check_bold_word_ends(before, after, original, saved)
    if bold:
        print("Poppler verified rotated bold headings, word endings, font mappings and unchanged archival pixels")
    else:
        print("Poppler verified rotated PDF/A text, word positions, font mappings and pixels")


def check_searchable_pdfa(directory):
    source = directory / "pdfa-searchable-source.pdf"
    image_only = directory / "pdfa-searchable-image-only.pdf"
    archive = directory / "pdfa-searchable-archive.pdf"
    if not archive.exists() and "NINEHUNDREDPDF_REQUIRE_ENGLISH_OCR" not in os.environ:
        return
    require(page_text(image_only) == ["", ""], "Image-only PDF/A contains selectable text")
    from_archive = directory / "pdfa-searchable-from-archive.pdf"
    require([" ".join(page.split()) for page in page_text(from_archive)]
            == ["OFFLINE READING TEST", ""], "Prior PDF/A did not become searchable")
    pages = ET.fromstring(poppler("pdftotext", "-bbox", archive, "-")).findall(".//{*}page")
    require(len(pages) == 2, "Searchable PDF/A changed the page count")
    for number, size in enumerate([(400, 230), (240, 180)], start=1):
        before = raster(source, number)
        saved = raster(archive, number)
        require(saved[:2] == before[:2] == size, "Searchable PDF/A changed page geometry")
        require(raster(image_only, number) == saved, "PDF/A text layer changed visible pixels")
        for actual in (saved, raster(from_archive, number)):
            require(actual[:2] == size, "PDF/A conversion changed page dimensions")
            difference = sum(abs(a - b) for a, b in zip(before[2], actual[2]))
            require(difference <= 5 * len(before[2]), "Searchable PDF/A changed the page image")
            original_ink, actual_ink = (
                color_positions(image, lambda r, g, b: max(r, g, b) < 120)
                for image in (before, actual)
            )
            if number == 1:
                require(0 < 0.8 * len(original_ink) <= len(actual_ink) <= 1.2 * len(original_ink),
                        "Searchable PDF/A changed the amount of visible ink")
                require(all(abs(a - b) <= 2 for a, b in zip(bounds(original_ink), bounds(actual_ink))),
                        "Searchable PDF/A moved the scan")
            else:
                require(not original_ink and not actual_ink, "Expected a blank PDF/A page")
        words = pages[number - 1].findall(".//{*}word")
        expected = ["OFFLINE", "READING", "TEST"] if number == 1 else []
        require([word.text for word in words] == expected,
                "PDF/A search text missing, duplicated or copied from hidden or cropped content")
        ink = color_positions(saved, lambda r, g, b: max(r, g, b) < 120)
        require(bool(ink) == bool(expected), "Searchable PDF/A lost the scan or added visible ink")
        for word, center in zip(words, (122, 232, 330)):
            left, top, right, bottom = (
                float(word.attrib[key]) for key in ("xMin", "yMin", "xMax", "yMax")
            )
            require(abs((left + right) / 2 - center) <= 16 and 96 <= (top + bottom) / 2 <= 129,
                    "Searchable PDF/A word in the wrong position")
            require(30 <= right - left <= 120 and 8 <= bottom - top <= 35,
                    "Unexpected searchable PDF/A word size")
            require(sum(left <= x <= right and top <= y <= bottom for x, y in ink) > 100,
                    "Searchable PDF/A word does not overlap its printed letters")
    print("Poppler verified PDF/A OCR positions, unchanged pixels and a blank second page")


OCR_LANGUAGE_SIZE = (480, 250)
OCR_LANGUAGE_LINES = (
    ("BLÅBÄR OCH RÖDA ÄPPLEN", "VÄLKOMMEN TILL VÅREN"),
    ("OFFLINE READING TEST", "LOCAL ARCHIVE COPY"),
    ("GRÖNA PÄRON", "SEARCHABLE RECORD"),
)
OCR_LANGUAGE_ROWS = {
    "swedish": ((True, True), (False, False), (True, False)),
    "english": ((False, False), (True, True), (False, True)),
    "combined": ((True, True), (True, True), (True, True)),
}


class OcrLanguagesError(ValueError):
    """Fixed, path-free failure in the OCR language QA checks."""


def ocr_language_require(condition, message):
    if not condition:
        raise OcrLanguagesError(message)


def ocr_word(text):
    # Poppler and OCR versions can vary case, composition and punctuation.
    return unicodedata.normalize("NFC", text).casefold().strip(".,:;!?")


def compare_ocr_language_words(words, reference, expected, label):
    width, height, _ = reference
    # The synthetic lines have top-down baselines at 100 and 154 points.
    row_bands = ((72, 114), (126, 168))
    ink = color_positions(reference, lambda r, g, b: max(r, g, b) < 120)
    rows = [[], []]
    previous_row = 0
    check_line_order = all(phrase is not None for phrase in expected)
    for word in words:
        box = tuple(float(word.attrib[key]) for key in ("xMin", "yMin", "xMax", "yMax"))
        left, top, right, bottom = box
        ocr_language_require(0 <= left < right <= width and 0 <= top < bottom <= height,
                             f"{label}: selectable word is outside the page")
        center = (top + bottom) / 2
        row = 0 if center < 120 else 1
        low, high = row_bands[row]
        ocr_language_require(low <= center <= high, f"{label}: selectable word is off its scan line")
        ocr_language_require(not check_line_order or row >= previous_row,
                             f"{label}: selectable lines are out of order")
        previous_row = row
        token = ocr_word(word.text or "")
        overlap = [x for x, y in ink if left <= x + 0.5 <= right and top <= y + 0.5 <= bottom]
        ocr_language_require(bool(overlap), f"{label}: selectable word misses the printed ink")
        if expected[row] is not None:
            span = max(overlap) - min(overlap) + 1
            ocr_language_require(7 <= bottom - top <= 42 and right - left >= 2.5 * len(token)
                                 and span >= 0.55 * (right - left) - 2
                                 and len(overlap) >= max(10, 0.45 * (right - left)),
                                 f"{label}: selectable word does not cover its printed letters")
        rows[row].append((box, token))

    for row, phrase in enumerate(expected):
        if phrase is None:
            continue
        boxes = [box for box, _ in rows[row]]
        ocr_language_require([text for _, text in rows[row]] == ocr_word(phrase).split(),
                             f"{label}: scan line {row + 1} has missing, changed or reordered words")
        low, high = row_bands[row]
        line_ink = [(x + 0.5, y + 0.5) for x, y in ink if low <= y <= high]
        covered = sum(any(left <= x <= right and top <= y <= bottom
                          for left, top, right, bottom in boxes) for x, y in line_ink)
        ocr_language_require(
            bool(line_ink) and covered >= 0.85 * len(line_ink)
            and all(box[2] <= following[0] + 2 for box, following in zip(boxes, boxes[1:]))
            and abs(boxes[0][0] - min(x for x, _ in line_ink)) <= 7
            and abs(boxes[-1][2] - max(x for x, _ in line_ink)) <= 7,
            f"{label}: selectable words do not cover the scan line"
        )


def check_ocr_languages(directory):
    prefix = "pdfa-ocr-languages-"
    source = directory / f"{prefix}source.pdf"
    image_only = directory / f"{prefix}image-only.pdf"
    count = len(OCR_LANGUAGE_LINES)
    try:
        for path in (source, image_only):
            ocr_language_require(page_text(path) == [""] * count,
                                 "Expected three source and reference pages with no selectable text")
        reference = []
        for number in range(1, count + 1):
            original = raster(source, number)
            saved = raster(image_only, number)
            ocr_language_require(original[:2] == saved[:2] == OCR_LANGUAGE_SIZE,
                                 f"Reference page {number}: visible dimensions changed")
            difference = sum(abs(a - b) for a, b in zip(original[2], saved[2]))
            original_ink, saved_ink = (
                color_positions(image, lambda r, g, b: max(r, g, b) < 120)
                for image in (original, saved)
            )
            ocr_language_require(
                difference <= 5 * len(original[2])
                and 0 < 0.75 * len(original_ink) <= len(saved_ink) <= 1.25 * len(original_ink)
                and all(abs(a - b) <= 2 for a, b in zip(bounds(original_ink), bounds(saved_ink))),
                f"Reference page {number}: visible scan changed"
            )
            reference.append(saved)
        for mode, required_rows in OCR_LANGUAGE_ROWS.items():
            archive = directory / f"{prefix}{mode}.pdf"
            tree = ET.fromstring(poppler("pdftotext", "-cropbox", "-bbox", archive, "-"))
            pages = tree.findall(".//{*}page")
            ocr_language_require(len(pages) == count, f"{mode} PDF/A: page count changed")
            for number, (page, artwork, phrases, required) in enumerate(
                zip(pages, reference, OCR_LANGUAGE_LINES, required_rows, strict=True), start=1
            ):
                label = f"{mode} PDF/A page {number}"
                ocr_language_require(raster(archive, number) == artwork,
                                     f"{label}: OCR changed the visible pixels")
                expected = [phrase if enabled else None for phrase, enabled in zip(phrases, required)]
                compare_ocr_language_words(page.findall(".//{*}word"), artwork, expected, label)
    except OcrLanguagesError:
        raise
    except (OSError, ValueError, KeyError, ET.ParseError):
        # Paths and tool output can appear in filesystem, XML or Poppler errors.
        raise OcrLanguagesError("Could not read the OCR language fixtures") from None
    print("Poppler verified English, Swedish and bilingual PDF/A text, word positions and unchanged pixels")


def check_office_workflow(directory):
    extracted = list(range(115, 5, -1))
    duplicated = [115, *extracted, 6]
    for stage, order in [
        ("source", range(1, 121)),
        ("reversed", range(120, 0, -1)),
        ("extracted", extracted),
        ("duplicated", duplicated),
        ("cropped", duplicated),
        ("saved", duplicated),
    ]:
        actual = page_text(directory / f"office-{stage}.pdf")
        require(len(actual) == len(order), f"office-{stage}: expected {len(order)} pages, got {len(actual)}")
        for page, (label, text) in enumerate(zip(order, actual), start=1):
            expected = f"Page {label:03}"
            require(text == expected, f"office-{stage} page {page}: expected {expected}, got {text!r}")

    for stage in ("cropped", "saved"):
        path = directory / f"office-{stage}.pdf"
        info = poppler("pdfinfo", "-box", "-f", "1", "-l", "112", path).decode("utf-8")
        crop_rows = re.findall(r"^Page\s+(\d+) CropBox:[ \t]+([^\n]+)$", info, re.MULTILINE)
        require(len(crop_rows) == 112, f"{path.name}: expected all 112 CropBox entries")
        for page, (index, coordinates) in enumerate(crop_rows, start=1):
            crop_box = [float(value) for value in coordinates.split()]
            require(
                int(index) == page and crop_box == [18, 12, 594, 780],
                f"{path.name} page {page}: unexpected CropBox {coordinates}",
            )
    print("Poppler checked 120-page office workflow order and all 112 final CropBoxes")


def check_direct_objects(directory):
    reference = raster(directory / "objects-source.pdf", 2)
    original_ink = replaced_ink = None
    for stage in ("source", "text-moved", "text-deleted", "replaced", "moved", "deleted"):
        path = directory / f"objects-{stage}.pdf"
        label = {"source": "Original", "text-moved": "Original", "text-deleted": ""}.get(stage, "Edited")
        require(page_text(path) == [label, "Untouched"], f"{path.name}: wrong text after editing")
        require(raster(path, 2) == reference, f"{path.name}: editing changed a shared image on page two")
        image = raster(path, 1)
        require(image[:2] == (260, 200), f"{path.name}: lost the crop")
        red = color_positions(image, lambda r, g, b: r > 200 and max(g, b) < 60)
        green = color_positions(image, lambda r, g, b: g > 200 and max(r, b) < 60)

        black = color_positions(image, lambda r, g, b: max(r, g, b) < 70)
        if stage == "source":
            original_ink = black
        elif stage == "replaced":
            require(black and black != original_ink, "Replacement did not change visible text")
            replaced_ink = black
        elif stage in ("moved", "deleted"):
            require(black == replaced_ink, "Moving or deleting an object altered the replacement text")
        elif stage == "text-deleted":
            require(not black, "Deleted text is still visible")
        elif stage == "text-moved":
            require(black, "Moved text is missing")
            x0, y0, x1, y1 = bounds((x, image[1] - y - 1) for x, y in black)
            require(119 <= x0 < x1 <= 220 and 100 <= y0 < y1 <= 140 and x1 - x0 > 60,
                    f"Misplaced text after move and resize: {(x0, y0, x1, y1)}")

        def check_bounds(ink, expected, label):
            require(ink, f"{path.name}: missing {label}")
            actual = bounds((x, image[1] - y - 1) for x, y in ink)
            require(all(abs(a - b) <= 1 for a, b in zip(actual, expected)),
                    f"{path.name}: {label} at {actual}, expected {expected}")

        target = (160, 100, 234, 137) if stage in ("moved", "deleted") else (110, 50, 159, 74)
        check_bounds(red, target, "image")
        if stage == "deleted":
            require(not green, "Deleted rectangle is still visible")
        else:
            check_bounds(green, (20, 35, 79, 74), "rectangle")
    print("Poppler verified text replacement, image position and size, shape deletion and shared resources")


def check_object_batch(directory):
    source = directory / "objects-batch-source.pdf"
    edited = directory / "objects-batch-edited.pdf"
    require(page_text(source) == ["Original", "Untouched"], "Unexpected original page text")
    require(page_text(edited) == ["Original", "Revised"], "Wrong text after multi-page edit")

    def layers(path, page):
        image = raster(path, page)
        require(image[:2] == (260, 200), f"{path.name}: page {page} lost its crop")
        return (
            color_positions(image, lambda r, g, b: r > 200 and max(g, b) < 60),
            color_positions(image, lambda r, g, b: g > 200 and max(r, b) < 60),
            color_positions(image, lambda r, g, b: b > 200 and max(r, g) < 60),
            color_positions(image, lambda r, g, b: max(r, g, b) < 70),
        )

    def check_position(pixels, expected):
        require(pixels, "Missing object in multi-page edit")
        actual = bounds((x, 199 - y) for x, y in pixels)
        require(all(abs(a - b) <= 1 for a, b in zip(actual, expected)),
                f"Unexpected object bounds in multi-page edit: {actual}")

    red, green, blue, text = layers(source, 1)
    check_position(red, (110, 50, 159, 74))
    check_position(green, (20, 35, 79, 74))
    check_position(blue, (20, 85, 79, 112))
    moved, green, blue, unchanged = layers(edited, 1)
    check_position(moved, (160, 100, 234, 137))
    require(not green and not blue, "A removed shape is still visible on page one")
    require(unchanged and text == unchanged, "The first page text changed")
    before = layers(source, 2)
    after = layers(edited, 2)
    require(before[0] == red and before[:3] == after[:3], "Page two shared artwork changed")
    require(after[3] and before[3] != after[3], "Page two replacement is not visible")
    print("Poppler verified a multi-page copy with shared artwork, two deletions and new text")


def check_rotated_insertions(directory):
    def fixture(stage):
        return directory / f"rotated-insertions-{stage}.pdf"

    source = fixture("source")
    added = fixture("added")
    removed = fixture("links-deleted")
    font = fixture("font") if "NINEHUNDREDPDF_TEST_FONT" in os.environ else None
    paths = [source, added, removed] + ([font] if font else [])
    labels = {path: page_text(path, "-cropbox", "-raw") for path in paths}
    require(all(len(pages) == 5 for pages in labels.values()), "Insertion changed page count")

    def check_box(points, target, name, tolerance=1):
        require(points, f"Missing {name}")
        actual = bounds(points)
        require(all(abs(a - b) <= tolerance for a, b in zip(actual, target)),
                f"{name} at {actual}, expected {target}")

    for page, rotation in enumerate((0, 90, 180, 270, 90), 1):
        original = raster(source, page)
        width, height = original[:2]
        require((width, height) == ((210, 310) if rotation % 180 else (310, 210)),
                "Wrong visible page size")
        images = {path: raster(path, page) for path in paths[1:]}
        for path, image in images.items():
            require(image[:2] == original[:2], "Insertion changed the visible page size")
            urls = poppler("pdfinfo", "-url", "-f", str(page), "-l", str(page), path).decode("utf-8")
            expected = ["https://example.test/keep"]
            if page < 5 and not (path == removed and page in (2, 4)):
                expected.append(f"https://example.test/inserted-{rotation}")
            require(sorted(re.findall(r"https://\S+", urls)) == sorted(expected),
                    f"Unexpected link targets on page {page} of {path.name}")
            words = " ".join(labels[path][page - 1].split())
            expected_words = "KEEP INSERTION"
            if page == 5:
                require(image == original, "Untouched page changed during insertion")
            else:
                expected_words += " Upright insert"
                if path == font:
                    expected_words += " ÅÄÖ café ü"
            require(words == expected_words, f"Unexpected text on page {page} of {path.name}")
        if page == 5:
            continue
        image = images[added]
        require(images[removed] == image, "Removing links changed the page artwork")

        # Examine the rendered copy in display coordinates at one pixel per point.
        def displayed(matches):
            return [(x, height - 1 - y) for x, y in color_positions(image, matches)]

        green = displayed(lambda r, g, b: g > 200 and max(r, b) < 60)
        check_box(green, (121, 95, 166, 124), "rectangle")
        ink = displayed(lambda r, g, b: max(r, g, b) < 100)
        check_box([(x, y) for x, y in ink if 148 <= y < 188 and 34 <= x < 176],
                  (39, 159, 143, 175), "upright text", 4)
        line = [(x, y) for x, y in displayed(lambda r, g, b: r > 200 and max(g, b) < 60) if y >= 130]
        check_box(line, (24, 131, 96, 143), "line")
        require(any(x < 30 and y < 135 for x, y in line) and any(x > 91 and y > 140 for x, y in line),
                "Inserted line was reflected")
        picture = [(x, y) for x, y in displayed(lambda r, g, b: max(r, g, b) - min(r, g, b) > 180)
                   if x < 110 and y < 130]
        check_box(picture, (28, 94, 91, 125), "picture")
        for x, y, color in [(44, 118, (255, 0, 0)), (76, 118, (255, 255, 0)),
                            (44, 102, (0, 0, 255)), (76, 102, (0, 255, 255))]:
            offset = ((height - 1 - y) * width + x) * 3
            require(tuple(image[2][offset:offset + 3]) == color, "Inserted picture orientation changed")
        def unchanged_outside(before, after, areas):
            for index, (a, b) in enumerate(zip(before[2], after[2])):
                if a != b:
                    row, x = divmod(index // 3, width)
                    y = height - row - 1
                    require(any(left <= x <= right and bottom <= y <= top
                                for left, bottom, right, top in areas),
                            f"Unrelated pixels changed at {x}, {y} on page {page}")

        unchanged_outside(original, image, [(27, 93, 93, 127), (120, 94, 168, 126),
                                            (22, 130, 99, 145), (34, 148, 176, 188)])
        if font:
            unchanged_outside(image, images[font], [(34, 44, 176, 84)])
            blue = color_positions(images[font], lambda r, g, b: b > 170 and max(r, g) < 90)
            glyphs = [(x, height - 1 - y) for x, y in blue if 44 <= height - 1 - y < 84]
            require(len(glyphs) > 160, "Missing embedded glyphs")
            check_box(glyphs, (38, 55, 136, 72), "upright embedded text", 3)
    print("Poppler verified rotated insertions, image orientation, text and link targets")


def check_rotated_overlays(directory):
    source = directory / "rotated-overlays-source.pdf"
    output = directory / "rotated-overlays-flattened.pdf"
    labels = page_text(output, "-cropbox", "-raw")
    require(len(labels) == 5, "Flatten changed page count")
    for page, rotation in enumerate((0, 90, 180, 270, 90), 1):
        before = raster(source, page)
        image = raster(output, page)
        w, h, rgb = image
        require(before[:2] == (w, h) == ((210, 310) if rotation % 180 else (310, 210)),
                f"Wrong flattened crop on page {page}")
        label = " ".join(labels[page - 1].split())
        require("KEEP OVERLAY" in label, "Missing source text after flatten")
        if page == 5:
            require(before == image and label == "KEEP OVERLAY", "Untouched page changed")
            continue
        for expected in ("Démo Sign", "XZ", "MARKED", "LOCAL COPY"):
            require(label.count(expected) == 1, f"Missing or repeated {expected} on page {page}")

        # Read in displayed PDF points with the origin at the lower left.
        def pixel(x, y):
            index = 3 * ((h - 1 - y) * w + x)
            return tuple(rgb[index:index + 3])

        corners = [(255, 0, 0), (255, 255, 0), (0, 0, 255), (0, 255, 255)]
        for left, bottom, width, height, opacity in ((28, 152, 64, 32, 1), (28, 66, 34, 17, .5)):
            for corner, color in enumerate(corners):
                x = left + width * (1 if corner % 2 == 0 else 3) // 4
                y = bottom + height * (3 if corner < 2 else 1) // 4
                expected = [255 - (255 - c) * opacity for c in color]
                require(all(abs(a - b) <= 3 for a, b in zip(pixel(x, y), expected)),
                        f"Image orientation or opacity at {rotation} degrees, point {(x, y)}")

        def check_ink(name, matches, box, tolerance=2):
            points = [(x, h - 1 - y) for x, y in color_positions(image, matches)]
            require(points, f"Missing {name} on page {page}")
            actual = bounds(points)
            require(all(abs(a - b) <= tolerance for a, b in zip(actual, box)),
                    f"Misplaced {name} at {rotation} degrees: {actual}")
            return points

        check_ink("signature", lambda r, g, b: b > r + 30 and r > g + 40 and r < 190,
                  (115, 162, 181, 175), 3)
        check_ink("initials", lambda r, g, b: g > r + 40 and abs(r - b) < 3 and r < 95,
                  (48, 114, 62, 122), 3)
        stamp = check_ink("stamp", lambda r, g, b: 170 < r < 234 and r > g + 100 and abs(g - b) < 4,
                          (100, 101, 189, 134))
        text = [(x, y) for x, y in stamp if 104 <= x <= 186 and 105 <= y <= 131]
        require(text and all(abs(a - b) <= 3 for a, b in zip(bounds(text), (119, 115, 170, 123))),
                f"Stamp lettering moved on page {page}")
        check_ink("watermark", lambda r, g, b: abs(r - g) < 4 and 155 < r < 195 and b > r + 25,
                  (67, 70, 182, 82), 3)
        check_ink("highlight", lambda r, g, b: r > 248 and 210 < g < 235 and 150 < b < 182,
                  (24, 25, 89, 36))
        stroke = check_ink("pen", lambda r, g, b: abs(2 * g - r - 255) <= 5 and abs(r - b) < 3 and 115 < r < 172,
                           (108, 18, 171, 37))
        for x, y in ((108, 18), (130, 33), (151, 22), (171, 37)):
            require(any(abs(px - x) <= 2 and abs(py - y) <= 2 for px, py in stroke),
                    f"Missing ink vertex on page {page}")
        def black(r, g, b):
            return max(r, g, b) < 60
        require(color_positions(before, black) == color_positions(image, black),
                f"Source text moved on page {page}")
    numbered = directory / "rotated-overlays-numbered.pdf"
    pages = page_text(numbered, "-cropbox", "-raw")
    require(len(pages) == 5, "Numbering changed page count")
    for page, words in enumerate(pages, 1):
        label = " ".join(words.split())
        require(all(label.count(text) == 1 for text in ("VIEW HEADER", "VIEW FOOTER", "KEEP OVERLAY")),
                f"Wrong header or footer on page {page}")
        require(re.findall(r"ROT-\d+", label) == ([f"ROT-{page:04d}"] if page < 5 else []),
                f"Wrong Bates label on page {page}")
        original = raster(source, page)
        numbered_page = raster(numbered, page)
        w, h = numbered_page[:2]
        require(original[:2] == (w, h), "Numbering changed the crop")
        def dark(r, g, b):
            return max(r, g, b) < 150
        existing = set(color_positions(original, dark))
        marked = set(color_positions(numbered_page, dark))
        require(existing <= marked, "Numbering changed original artwork")
        added = marked - existing
        for name, left, top, right in (
            ("header", 26, 26, 104),
            ("footer", w - 105, h - 36, w - 26),
            ("Bates", w - 83, 26, w - 26),
        ):
            points = {(x, y) for x, y in added if left - 2 <= x <= right + 2 and top - 2 <= y <= top + 12}
            if name == "Bates" and page == 5:
                continue
            require(points, f"Missing {name} on page {page}")
            x0, y0, x1, y1 = bounds(points)
            require(x1 - x0 > 35 and 5 <= y1 - y0 <= 10,
                    f"Misplaced {name} on page {page}")
            added -= points
        require(not added, f"Unexpected numbering outside margins on page {page}")
    print("Verified rotated signature artwork, initials, stamp, watermark, ink and numbering in Poppler.")


def check_rotated_objects(directory):
    source = directory / "rotated-objects-source.pdf"
    direct = directory / "rotated-objects-direct.pdf"
    queued = directory / "rotated-objects-queued.pdf"
    font = directory / "rotated-objects-font.pdf"
    originals = [raster(source, page) for page in range(1, 5)]

    # Undo the display rotation on pixel centers to check absolute PDF positions
    # against the fixture, independent of the editor's coordinate conversion.
    def pdf_pixel(page, col, row):
        if page == 1:
            return 40 + col, 264 - row
        if page == 2:
            return 40 + row, 55 + col
        if page == 3:
            return 349 - col, 55 + row
        return 349 - row, 264 - col

    def artwork(image, page, moved, deleted, accented=False):
        width, height, rgb = image
        expected = (310, 210) if page in (1, 3) else (210, 310)
        require((width, height) == expected, "Unexpected rotated crop size")
        green, picture, text = [], {}, {}
        for index, color in enumerate(zip(rgb[0::3], rgb[1::3], rgb[2::3])):
            if min(color) > 245:
                continue
            point = pdf_pixel(page, index % width, index // width)
            r, g, b = color
            if g > 200 and max(r, b) < 45:
                green.append(point)
            elif max(color) - min(color) > 180:
                picture[point] = color
            elif max(color) < 120:
                text[point] = color

        def check_edges(points, target, label):
            require(points, f"Missing {label} on page {page}")
            actual = bounds(points)
            require(all(abs(a - b) <= 1 for a, b in zip(actual, target)),
                    f"Page {page} {label} at {actual}, expected {target}")

        if deleted:
            require(not green, "Deleted rectangle is still visible on a rotated page")
        else:
            check_edges(green, (90, 130, 133, 156) if moved else (200, 125, 235, 148), "shape")
        x, y, w, h = (240, 90, 64, 36) if moved else (70, 80, 48, 30)
        check_edges(picture, (x, y, x + w - 1, y + h - 1), "image")
        for dx, dy, color in ((1, 3, (255, 0, 0)), (3, 3, (255, 255, 0)),
                              (1, 1, (0, 0, 255)), (3, 1, (0, 255, 255))):
            require(picture.get((x + w * dx // 4, y + h * dy // 4)) == color,
                    "The image was reflected or rotated within its bounds")
        neighbor = {p: ink for p, ink in text.items() if p[1] < 198}
        line = {p: ink for p, ink in text.items() if p[1] >= 198}
        require(neighbor and line, "Missing visible text on a rotated page")
        left, bottom, right, top = bounds(line)
        # Expected right edges from the two Helvetica advances and DejaVu Sans.
        edge = 215 if accented else 279 if moved else 318
        require(114 <= left <= 118 and 205 <= bottom <= 211 and abs(right - edge) <= 5
                and 220 <= top <= 229, "Incorrect rotated text width, baseline or position")
        return neighbor, line

    originals_ink = [artwork(image, page, False, False) for page, image in enumerate(originals, 1)]
    outputs = [direct, queued]
    if "NINEHUNDREDPDF_TEST_FONT" in os.environ:
        outputs.append(font)
    for path in outputs:
        pages = page_text(path, "-cropbox", "-raw")
        require(len(pages) == 4, "Rotated object edits changed the page count")
        for page, text in enumerate(pages, 1):
            moved = path == queued or (path == direct and page == 2)
            accented = path == font and page == 4
            label = "Revised rotation text" if moved else "Wide original rotation test"
            if accented:
                label = "ÅÄÖ café ü"
            require(" ".join(text.split()) == f"{label} KEEP ROTATED",
                    f"Incorrect text in {path.name} on page {page}")
            image = raster(path, page)
            if not (moved or accented):
                require(image == originals[page - 1], "A shared untouched page changed")
                continue
            before, original = originals_ink[page - 1]
            after, replacement = artwork(image, page, moved, moved and page >= 3, accented)
            require(before == after and original != replacement, "Incorrect rotated text change")
    require(raster(direct, 2) == raster(queued, 2), "Direct and queued rotation results disagree")
    resized = raster(directory / "rotated-objects-text-resized.pdf", 2)
    require(resized[:2] == (210, 310), "Text resize changed page dimensions")
    ink = color_positions(resized, lambda r, g, b: max(r, g, b) < 120)
    points = (pdf_pixel(2, col, row) for col, row in ink)
    line = [(x, y) for x, y in points if y >= 198]
    require(line, "Missing resized text")
    left, bottom, right, top = bounds(line)
    require(124 <= left <= 128 and 228 <= bottom <= 235 and 250 <= right <= 257
            and 249 <= top <= 256, "The resized text moved or stretched on the wrong axis")
    print("Poppler verified rotated crops, image orientation, deletions, text and unchanged neighbors")


def check_unicode_replacements(directory):
    if "NINEHUNDREDPDF_TEST_FONT" not in os.environ:
        return
    source, direct, queued = (
        directory / f"unicode-direct-{suffix}.pdf" for suffix in ("source", "replaced", "queued")
    )
    before = [raster(source, n) for n in (1, 2)]
    after = [raster(queued, n) for n in (1, 2)]
    single = raster(direct, 1)
    require(raster(direct, 2) == before[1], "Single replacement changed another page")
    require(all(image[:2] == (380, 280) for image in [*before, *after, single]),
            "Unicode replacement lost the page crop")
    for path in (direct, queued):
        fonts = poppler("pdffonts", path).decode("utf-8")
        require(re.search(r"CID TrueType\s+Identity-H\s+yes\s+(?:yes|no)\s+yes\b", fonts),
                "Missing embedded TrueType font with Unicode mapping in replacement")
        lines = [" ".join(text.split()) for text in page_text(path, "-cropbox", "-layout")]
        bravo = "café déjà ü" if path == queued else "Wide original sample Bravo"
        charlie = "Zürich ÅÄÖ" if path == queued else "Wide original sample Charlie"
        require(lines == [f"ÅÄÖ café ü KEEP RIGHT {bravo} KEEP LOWER", charlie],
                "Incorrect Unicode replacement, missing neighbor or duplicated original text")

    def only_changes(original, changed, regions):
        for index, (old, new) in enumerate(zip(original[2], changed[2])):
            if old == new:
                continue
            y, x = divmod(index // 3, 380)
            require(any(left <= x < right and top <= y < bottom
                        for left, top, right, bottom in regions),
                    "A replacement affected pixels outside its intended area")

    neighbor = directory / "unicode-direct-neighbor.pdf"
    edited = raster(neighbor, 1)
    require(edited[:2] == single[:2] and raster(neighbor, 2) == before[1],
            "Reopening a replacement changed the crop or an untouched page")
    require(" ".join(page_text(neighbor, "-cropbox", "-layout")[0].split())
            == "ÅÄÖ café ü KEEP RIGHT Wide original sample Bravo NEIGHBOR EDIT",
            "A later edit changed or lost the Unicode replacement")
    only_changes(single, edited, [(32, 182, 152, 205)])
    only_changes(before[0], single, [(32, 54, 272, 86)])
    only_changes(single, after[0], [(32, 108, 272, 140), (35, 229, 67, 251)])
    only_changes(before[1], after[1], [(32, 54, 272, 86)])
    green = lambda r, g, b: g > 120 and max(r, b) < 70
    require(len(color_positions(single, green)) > 500 and not color_positions(after[0], green),
            "Queued shape deletion missing or applied to single replacement")
    for image, baseline, color in (
        (single, 78, lambda r, g, b: r > 165 and max(g, b) < 100),
        (after[0], 132, lambda r, g, b: b > 165 and max(r, g) < 110),
        (after[1], 78, lambda r, g, b: max(r, g, b) < 95),
    ):
        ink = color_positions(image, color)
        require(len(ink) > 160, "Missing glyph ink or changed text color")
        left, top, right, bottom = bounds(ink)
        require(35 <= left <= 39 and 110 <= right <= 166
                and 13 <= baseline - top <= 21 and -1 <= bottom - baseline <= 4,
                "Unicode replacement changed origin, baseline or type size")
    print("Poppler verified Unicode replacement text, embedded fonts, placement, color and neighbors")


def check_unicode_boxes(directory):
    for variable, name, expected in (
        ("NINEHUNDREDPDF_TEST_FONT", "box-unicode.pdf", "Ångström Ωμέγα Привет"),
        ("NINEHUNDREDPDF_TEST_BENGALI", "box-bengali.pdf", "বাংলা"),
        ("NINEHUNDREDPDF_TEST_ETHIOPIC", "box-ethiopic.pdf", "አማርኛ"),
    ):
        if variable not in os.environ:
            continue
        path = directory / name
        text = " ".join(page_text(path)[0].split())
        require(text == f"Anchor text {expected}", f"{name}: unexpected embedded text {text!r}")
        fonts = poppler("pdffonts", path).decode("utf-8")
        require(re.search(r"CID TrueType\s+Identity-H\s+yes\s+(?:yes|no)\s+yes\b", fonts),
                f"{name}: missing embedded TrueType font with Unicode mapping")
        image = raster(path, 1)
        blue = color_positions(image, lambda r, g, b: b > 150 and b - max(r, g) > 80)
        require(len(blue) > 5 * len(expected), f"{name}: missing visible text in the Unicode box")
        x0, y0, x1, y1 = bounds((x, image[1] - y - 1) for x, y in blue)
        require(71 <= x0 < x1 <= 423 and 199 <= y0 < y1 <= 241, f"{name}: shifted box on the cropped page")
        print(f"Poppler verified embedded TrueType, searchable text and visible ink in {name}")


def check_password_copies(directory):
    source = directory / "password-source.pdf"
    restored = directory / "password-removed.pdf"
    expected = page_text(source)
    require(expected == ["Printed invoice", "Second sheet"], "Invalid password fixture")
    originals = [raster(source, page) for page in (1, 2)]
    for revision, flags in enumerate([
        "print:yes copy:no change:no addNotes:no",
        "print:no copy:yes change:no addNotes:no",
        "print:no copy:no change:yes addNotes:yes",
    ], start=1):
        path = directory / f"password-copy-{revision}.pdf"
        # Only the generated labels from the synthetic Rust fixture are accepted here.
        info = poppler("pdfinfo", "-upw", f"reader fixture {revision}", path).decode("utf-8")
        require(re.search(r"^Encrypted:\s+yes\s+", info, re.MULTILINE), f"{path.name}: missing encryption")
        require(flags in info and "algorithm:AES-256" in info, f"{path.name}: unexpected permissions or cipher")
        owner = ("-opw", f"owner fixture {revision}")
        require(page_text(path, *owner) == expected, f"{path.name}: changed encrypted text")
        for page, before in enumerate(originals, start=1):
            require(raster(path, page, *owner) == before, f"{path.name}: changed pixels on page {page}")

    info = poppler("pdfinfo", restored).decode("utf-8")
    require(re.search(r"^Encrypted:\s+no\s*$", info, re.MULTILINE), "Restored copy is still encrypted")
    require(page_text(restored) == expected, "Removing protection changed text")
    for page, before in enumerate(originals, start=1):
        require(raster(restored, page) == before, f"Removing protection changed pixels on page {page}")
    print("Poppler verified three AES-256 copies, permissions, text and pixels through password removal")


def check_mixed_page_ocr(directory):
    def load(kind):
        path = directory / f"ocr-mixed-opt-in-{kind}.pdf"
        xml = ET.fromstring(poppler("pdftotext", "-cropbox", "-bbox", path, "-"))
        pages = xml.findall(".//{*}page")
        require(len(pages) == 5, "Mixed OCR changed the page count")
        return path, pages

    source, first, second = (load(kind) for kind in ("source", "copy", "second"))
    labels = ["NATIVE", "HEADING", "NATIVE", "FOOTER"]
    phrase = ["OFFLINE", "READING", "TEST"]
    for index in range(5):
        number = index + 1
        original = raster(source[0], number)
        require(original[:2] == (400, 230), "Unexpected mixed scan crop")
        ink = color_positions(original, lambda r, g, b: max(r, g, b) < 100)
        prior = None
        for (path, pages), recognized in ((source, False), (first, number < 5), (second, True)):
            require(raster(path, number) == original,
                    f"Mixed OCR changed visible pixels on page {number}")
            words = pages[index].findall(".//{*}word")
            expected = labels + (phrase if recognized else [])
            require(sorted(w.text for w in words) == sorted(expected),
                    f"Duplicate, missing or unexpected text on mixed page {number}")
            positions = []
            for word in words:
                bounds = tuple(float(word.attrib[k]) for k in ("xMin", "yMin", "xMax", "yMax"))
                if word.text in labels:
                    positions.append((word.text, bounds))
                else:
                    left, top, right, bottom = bounds
                    # Distinguish the three words on the scan from the selectable
                    # heading and footer and from each other, even on rotated pages.
                    x = {"OFFLINE": 122, "READING": 232, "TEST": 330}[word.text]
                    require(abs((left + right) / 2 - x) <= 16 and 100 <= (top + bottom) / 2 <= 124,
                            f"Wrong mixed OCR word position on page {number}")
                    require(30 <= right - left <= 120 and 8 <= bottom - top <= 35,
                            f"Unexpected mixed OCR word size on page {number}")
                    overlap = sum(left <= x <= right and top <= y <= bottom for x, y in ink)
                    require(overlap > 100, f"Misplaced searchable word on mixed page {number}")
            if prior is not None:
                require(prior == sorted(positions), "Mixed OCR moved existing text")
            prior = sorted(positions)
    print("Poppler verified mixed OCR selection, text positions, unchanged pixels and repeat export")


def check_searchable_ocr(directory):
    source = directory / "ocr-mixed.pdf"
    copy = directory / "ocr-searchable.pdf"
    if not source.exists():
        require("NINEHUNDREDPDF_REQUIRE_ENGLISH_OCR" not in os.environ, "Missing mixed OCR fixture")
        return

    require(page_text(source) == ["ON FILE", "", "", "", "", ""], "Unexpected text in source scan")
    expected = ["ON FILE", *(["OFFLINE READING TEST"] * 4), ""]
    actual = [" ".join(text.split()) for text in page_text(copy)]
    require(actual == expected, f"OCR changed, repeated or omitted text: {actual!r}")

    def geometry(path):
        info = poppler("pdfinfo", "-box", "-f", "1", "-l", "6", path).decode("utf-8")
        rows = re.findall(r"^Page\s+(\d+) (rot|MediaBox|CropBox):[ \t]+([^\n]+)$", info, re.MULTILINE)
        require(len(rows) == 18, f"{path.name}: incomplete page geometry")
        return rows

    require(geometry(source) == geometry(copy), "OCR changed page boxes or rotation")
    xml = ET.fromstring(poppler("pdftotext", "-cropbox", "-bbox", copy, "-"))
    pages = xml.findall(".//{*}page")
    require(len(pages) == 6, "Missing pages in OCR text layer")
    for number, page in enumerate(pages, start=1):
        before = raster(source, number)
        require(before == raster(copy, number), f"OCR changed visible pixels on page {number}")
        if 2 <= number <= 5:
            require(before[:2] == (400, 130), f"Incorrect scan dimensions on page {number}")
            ink = color_positions(before, lambda r, g, b: max(r, g, b) < 100)
            words = page.findall(".//{*}word")
            require([w.text for w in words] == expected[number - 1].split(), f"OCR words on page {number}")
            for word in words:
                left, top, right, bottom = (float(word.attrib[key]) for key in ("xMin", "yMin", "xMax", "yMax"))
                overlap = sum(left <= x <= right and top <= y <= bottom for x, y in ink)
                require(overlap > 100, f"OCR word {word.text!r} off the scan on page {number}")
    print("Poppler checked searchable text, OCR word placement, page geometry and identical visible pixels")
    check_mixed_page_ocr(directory)


def check_scan_marker(page, number):
    # This fixture prints a single heading at a 72 pt baseline. Check the
    # words at that position, independent of Poppler's paragraph grouping.
    words = page.findall(".//{*}word")
    row = sorted((float(word.attrib["xMin"]), word.text or "") for word in words
                 if 45 <= float(word.attrib["yMin"]) <= 78)
    heading = " ".join(" ".join(text for _, text in row).split())
    expected = f"SCAN MARKER {1000 + number}"
    require(heading == expected, f"Expected {expected!r} in the heading on page {number}, got {heading!r}")


def check_large_searchable_ocr(directory):
    source = directory / "ocr-long.pdf"
    copy = directory / "ocr-long-copy.pdf"
    require(page_text(source) == [""] * 128, "Expected 128 image-only pages in the source")
    images = poppler("pdfimages", "-list", source).decode("utf-8").splitlines()[2:]
    rows = [row.split() for row in images]
    require([int(row[0]) for row in rows] == list(range(1, 129)), "Expected one image on each scan page")
    require(all(row[3:9] == ["1700", "2200", "gray", "1", "8", "jpeg"] for row in rows),
            "Expected full letter-size 200 dpi grayscale scans")
    require(len({tuple(row[10:12]) for row in rows}) == 128, "Scan pages share image objects")

    xml = ET.fromstring(poppler("pdftotext", "-bbox", copy, "-"))
    pages = xml.findall(".//{*}page")
    require(len(pages) == 128, f"Expected 128 reopened OCR pages, got {len(pages)}")
    for number, page in enumerate(pages, start=1):
        check_scan_marker(page, number)
    for number in (1, 64, 128):
        require(raster(source, number) == raster(copy, number), f"OCR changed visible pixels on page {number}")
    print("Poppler verified 128 separate scan images, 128 unique searchable markers and three unchanged page rasters")


def check_annotation(directory):
    source = raster(directory / "display-geometry-extended-crop.pdf", 2)
    path = directory / "display-geometry-annotation.pdf"
    image = raster(path, 2)
    require(image[:2] == source[:2] and image[0] == 95, f"{path.name}: changed rotated crop size {image[:2]}")

    def highlight_blue(r, g, b):
        return b - max(r, g) > 60

    require(not color_positions(source, highlight_blue), "highlight source already has blue pixels")
    ink = color_positions(image, highlight_blue)
    require(len(ink) > 100, f"{path.name}: the saved blue highlight is missing")
    # Compare in bottom-left coordinates. Readers can normalize the fixture's
    # reversed, out-of-media CropBox to different heights.
    x0, y0, x1, y1 = bounds((x, image[1] - y - 1) for x, y in ink)
    require(x0 >= 64 and x1 <= 84 and y0 >= 79 and y1 <= 116, f"{path.name}: misplaced highlight {(x0, y0, x1, y1)}")

    def ink_blue(r, g, b):
        return b - r > 20

    before = raster(directory / "freehand-source.pdf", 1)
    after = raster(directory / "freehand-export.pdf", 1)
    require(before[:2] == after[:2] == (612, 792), "freehand-export.pdf: wrong page size")
    require(not color_positions(before, ink_blue), "freehand source already has blue pixels")
    stroke = color_positions(after, ink_blue)
    require(len(stroke) > 30, "freehand-export.pdf: the saved stroke is missing")
    x0, y0, x1, y1 = bounds(stroke)
    require(
        abs(x0 - 20) <= 2 and abs(x1 - 50) <= 2 and abs(y0 - 732) <= 2 and abs(y1 - 762) <= 2,
        f"freehand-export.pdf: misplaced stroke {(x0, y0, x1, y1)}",
    )
    print("Poppler rendered the saved rotated highlight and freehand stroke in place")


def check_form(directory):
    path = directory / "filled-form-unicode.pdf"
    info = poppler("pdfinfo", "-f", "1", "-l", "1", path).decode("utf-8")
    require(re.search(r"^Form:\s+AcroForm$", info, re.MULTILINE), f"{path.name}: AcroForm is missing")
    require(re.search(r"^Page\s+1 rot:\s+90$", info, re.MULTILINE), f"{path.name}: rotation was not retained")
    pages = page_text(path)
    require(len(pages) == 1 and "900PDF AcroForm smoke" in pages[0], f"{path.name}: form page text is missing")
    # The fixture has a standard Helvetica font, so only check the appearance
    # of the accented Latin widget here. The native tests check all field values.
    require("Åsa" in pages[0], f"{path.name}: Poppler did not read the filled Åsa widget")
    image = raster(path, 1)
    require(image[:2] == (792, 612), f"{path.name}: wrong rotated raster size {image[:2]}")
    # The widget's PDF rectangle rotates to x=650..674, y=72..260 in the raster.
    text_ink = color_positions(image, lambda r, g, b: max(r, g, b) < 200)
    widget_ink = sum(650 <= x < 674 and 72 <= y < 260 for x, y in text_ink)
    require(widget_ink > 20, f"{path.name}: no visible ink in the rotated Åsa widget")
    print("Poppler read the filled Åsa widget in a 90° AcroForm")


def check_redaction(directory):
    # The native smoke replaces the source path later to exercise stale-source
    # refusal. The hard link retains the original PDF and its painted artwork.
    source = directory / "redaction-source-alias.pdf"
    output = directory / "redaction-geometry-copy.pdf"
    saved = directory / "redaction-copy-saved-again.pdf"
    source_pages = page_text(source)
    require(len(source_pages) == 5, f"{source.name}: expected five source pages")
    for page, text in enumerate(source_pages[:4], start=1):
        require("GREENMARK" in text and "PURPLE42" in text, f"{source.name} page {page}: missing marked source labels")
    for path in (output, saved):
        require(page_text(path) == ["", "", "", "", "Selectable unmarked page"], f"{path.name}: wrong text after redaction")

    redaction_targets = [
        ("red", lambda r, g, b: r > 190 and g < 40 and b < 40),
        ("green", lambda r, g, b: r < 65 and g > 175 and b < 65),
        ("purple", lambda r, g, b: r > 175 and g < 65 and b > 175),
    ]

    def blue(r, g, b):
        return r < 40 and g < 40 and b > 190

    for page, dimensions in enumerate(((160, 95), (95, 160), (160, 95), (95, 160)), start=1):
        before = raster(source, page)
        after = raster(saved, page)
        require(before[:2] == after[:2] == dimensions, f"redaction page {page}: rotated crop size changed")
        removed = {}
        for color, matches in redaction_targets:
            removed[color] = color_positions(before, matches)
            require(removed[color], f"redaction page {page}: source {color} ink missing")
            require(not color_positions(after, matches), f"redaction page {page}: retained {color} ink")
        x0, y0, x1, y1 = bounds(removed["red"])
        center = (((y0 + y1) // 2) * after[0] + (x0 + x1) // 2) * 3
        require(after[2][center:center + 3] == b"\x00\x00\x00", f"redaction page {page}: marked region is not black")
        before_blue = color_positions(before, blue)
        after_blue = color_positions(after, blue)
        require(before_blue and after_blue, f"redaction page {page}: unrelated blue artwork missing")
        require(
            all(abs(a - b) <= 1 for a, b in zip(bounds(before_blue), bounds(after_blue))),
            f"redaction page {page}: unrelated blue artwork moved",
        )
    print("Poppler confirmed redacted text and ink are gone at four rotations and unmarked content remains")


def check_batch(directory, executable):
    """Run a real CLI queue on native fixtures and independently reopen its outputs."""
    root = directory / "Åsa batch"
    root.mkdir()
    plan = root / "plan.json"
    source = directory / "conversion-source.pdf"
    attachment = directory / "ocr-image-only.pdf"
    use_ocr = attachment.exists()
    if not use_ocr:
        require("NINEHUNDREDPDF_REQUIRE_ENGLISH_OCR" not in os.environ, "Missing OCR fixture")
        attachment = directory / "office-source.pdf"
    inputs = {path: path.read_bytes() for path in (source, attachment)}

    def execute(operations, expected, *flags):
        jobs = [{"id": str(i), "operation": op} for i, op in enumerate(operations)]
        original_plan = json.dumps({"jobs": jobs}, default=str).encode()
        plan.write_bytes(original_plan)
        result = subprocess.run(
            [executable, "batch", "--plan", plan, "--json", *flags],
            capture_output=True, timeout=90, cwd=root,
        )
        require(plan.read_bytes() == original_plan, "CLI changed its input plan")
        require(all(p.read_bytes() == data for p, data in inputs.items()), "CLI changed a source")
        require(result.returncode == int("failed" in expected), f"Unexpected CLI result: {result!r}")
        report = json.loads(result.stdout)
        actual = [job["status"] for job in report["jobs"]]
        require(actual == expected, f"Unexpected CLI job results: {report}")
        return report["jobs"]

    combined = root / "combined.pdf"
    optimized = root / "optimized.pdf"
    redacted = root / "redacted.pdf"
    text = root / "text.txt"
    table = root / "table.csv"
    ocr = root / "scan.txt"
    tiff_dir = root / "TIFF"
    tiff_dir.mkdir()
    operations = [
        dict(kind="merge", paths=[source, attachment], outputPath=combined),
        dict(kind="optimize", inputPath=combined, outputPath=optimized),
        dict(kind="split", path=optimized, ranges=[dict(start=0, end=1), dict(start=2, end=2)], outputDir=root),
        dict(kind="exportText", inputPath=optimized, outputPath=text),
        dict(kind="exportTables", inputPath=source, outputPath=table, pageIndices=[0]),
        dict(kind="exportImages", inputPath=optimized, pageIndices=[0, 2], dpi=144, format="png", outputDir=root),
        dict(kind="exportImages", inputPath=optimized, pageIndices=[0, 2], dpi=144, format="tiff",
             outputDir=tiff_dir, filePrefix="scan"),
        dict(kind="redact", inputPath=optimized, outputPath=redacted,
             marks=[dict(pageIndex=0, bounds=dict(x=68, y=664, width=220, height=28))]),
    ]
    if use_ocr:
        operations.append(dict(kind="ocrText", inputPath=attachment, language="eng", dpi=150, outputPath=ocr))
    jobs = execute(operations, ["succeeded"] * len(operations))
    pages = page_text(source) + page_text(attachment)
    for path in (combined, optimized):
        require(page_text(path) == pages, f"{path.name}: merge or optimization changed page text")
    for idx, part in enumerate([pages[:2], pages[2:3]], start=1):
        require(page_text(root / f"optimized_part_{idx}.pdf") == part, f"Split part {idx} changed")
    require("Rice" in text.read_text(encoding="utf-8"), "Missing selectable text")
    require("1,1,2,Rice,2,10" in table.read_text(encoding="utf-8"), "Missing table row")
    for job, extension in ((jobs[5], "png"), (jobs[6], "tiff")):
        images = [Path(path) for path in job["outputPaths"]]
        require(len(images) == 2, f"Expected two {extension} images")
        if extension == "tiff":
            expected = [tiff_dir.resolve() / f"scan_page_{page:03}.tiff" for page in (1, 3)]
            require(images == expected, "TIFF filenames do not match page numbers")
        for image, phrase in zip(images, ("Rice", "OFFLINE READING TEST")):
            with image.open("rb") as stream:
                header = stream.read(8)
            if extension == "png":
                require(header == b"\x89PNG\r\n\x1a\n", "Expected PNG output")
            else:
                require(header[:4] in (b"II*\0", b"MM\0*"), "Expected TIFF output")
            if use_ocr:
                # Decode each image independently and check the requested pages, in order.
                recognized = subprocess.check_output(
                    ["tesseract", image, "stdout", "-l", "eng", "--psm", "6"], timeout=30
                ).decode("utf-8")
                require(phrase in " ".join(recognized.split()), f"Expected {phrase!r} in {image.name}")
    require(page_text(redacted) == ["", *pages[1:]], "Unexpected text in redacted file")
    width, _, pixels = raster(redacted, 1)
    center = (width * (792 - 678) + 145) * 3
    require(pixels[center:center + 3] == bytes(3), "Expected redaction on the selected row")
    if use_ocr:
        require("OFFLINE READING TEST" in " ".join(ocr.read_text(encoding="utf-8").split()), "Missing OCR output")

    # The next job needs the source. Stop or continue as requested, but never overwrite it.
    alias = root / "existing.txt"
    os.link(source, alias)
    later = root / "later.txt"
    conflict = [
        dict(kind="exportText", inputPath=attachment, outputPath=alias),
        dict(kind="exportText", inputPath=source, outputPath=later),
    ]
    stopped = execute(conflict, ["failed", "skipped"])
    require("conflicts with an input" in stopped[0]["message"], "First job failed for an unrelated reason")
    require(not later.exists() and os.path.samefile(alias, source), "Stop-on-error changed files")
    resumed = execute(conflict, ["failed", "succeeded"], "--continue-on-error")
    require("conflicts with an input" in resumed[0]["message"], "Retry missed the input conflict")
    require("Rice" in later.read_text(encoding="utf-8") and os.path.samefile(alias, source),
            "Continue-on-error changed the wrong file")
    print(f"Checked {len(operations)} CLI operations, protected inputs and both queue error modes")


if __name__ == "__main__":
    try:
        directory = Path(sys.argv[1])
        if sys.argv[2] == "--rotated-selectable-only":
            check_rotated_selectable(directory)
        elif sys.argv[2] == "--bold-selectable-only":
            check_rotated_selectable(directory, bold=True)
        elif sys.argv[2] == "--standard-fonts-only":
            check_standard_fonts(directory)
        elif sys.argv[2] == "--signed-copies-only":
            check_signed_copies(directory)
        elif sys.argv[2] == "--large-ocr-only":
            check_large_searchable_ocr(directory)
        elif sys.argv[2] == "--ocr-languages-only":
            check_ocr_languages(directory)
        else:
            for check in (
                check_office_workflow, check_password_copies, check_direct_objects, check_object_batch, check_unicode_boxes,
                check_unicode_replacements, check_rotated_objects, check_rotated_insertions, check_rotated_overlays,
                check_searchable_ocr, check_annotation, check_form, check_redaction, check_pdfa,
            ):
                check(directory)
            check_docx(directory, raster)
            check_batch(directory, Path(sys.argv[2]).resolve(strict=True))
    except (OSError, ValueError, KeyError, IndexError, subprocess.TimeoutExpired, ET.ParseError) as error:
        if len(sys.argv) > 2 and sys.argv[2] == "--rotated-selectable-only":
            detail = str(error) if isinstance(error, StandardFontError) else "verification failed"
            sys.exit(f"Rotated selectable outputs: {detail}")
        if len(sys.argv) > 2 and sys.argv[2] == "--bold-selectable-only":
            detail = str(error) if isinstance(error, StandardFontError) else "verification failed"
            sys.exit(f"Bold selectable outputs: {detail}")
        if len(sys.argv) > 2 and sys.argv[2] == "--standard-fonts-only":
            detail = str(error) if isinstance(error, StandardFontError) else "verification failed"
            sys.exit(f"Standard-font outputs: {detail}")
        sys.exit(f"Native PDF outputs: {error}")
