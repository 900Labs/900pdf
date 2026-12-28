"""Check reviewed table workbooks and an edited cell reopened through Calc."""

import os
from pathlib import Path, PurePosixPath
import re
import shutil
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
from zipfile import BadZipFile, ZipFile

from check_docx import convert, require

S = "{http://schemas.openxmlformats.org/spreadsheetml/2006/main}"
CT = "{http://schemas.openxmlformats.org/package/2006/content-types}"
REL_TYPE = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/"
REL_ID = "{" + REL_TYPE.rstrip("/") + "}id"
ODT_TABLE = "{urn:oasis:names:tc:opendocument:xmlns:table:1.0}"
ODT_OFFICE = "{urn:oasis:names:tc:opendocument:xmlns:office:1.0}"

INVOICE = [
    ["ITEM CODE", "QTY", "AMOUNT"],
    ["0042 PAPER", "120", "24.50"],
    ["0017 INK", "210", "18.75"],
    ["0093 LABELS", "310", "41.20"],
    ["TOTAL", "640", "84.45"],
]
LITERALS = [
    ["Item", "Quantity", "Amount"],
    ['Paper "A" & ink', "00042", "24,50"],
    ["=1+1", "+0012", "18,75"],
    ["@label", "-09", "0,00"],
    ["Total", "00045", "43,25"],
]
SECOND = [
    ["Code", "Qty", "Amount"],
    ["008", "001", "0,10"],
    ["_x0041_", "002", "12,25"],
]
CASES = {
    "scan": ([("Page 1 Table 1", INVOICE), ("Page 2 Table 1", INVOICE)], "84.46"),
    "literal": ([("Page 1 Table 1", LITERALS), ("Page 1 Table 2", SECOND)], "43,26"),
}


def spreadsheet_text(element):
    value = "".join(t.text or "" for t in element.iter(S + "t"))
    return re.sub(r"_x([0-9a-fA-F]{4})_", lambda match: chr(int(match[1], 16)), value)


def read_cell(cell, shared):
    cell_type = cell.get("t")
    if cell_type == "inlineStr":
        return spreadsheet_text(cell)
    require(cell_type == "s", "Workbook changed a literal cell to another value type")
    index = int(cell.findtext(S + "v"))
    require(0 <= index < len(shared), "Workbook has an invalid shared string reference")
    return shared[index]


def read_sheet(sheet, shared, formats):
    require(not list(sheet.iter(S + "f")), "Workbook contains an active formula")
    values = []
    for index, row in enumerate(sheet.findall(f"{S}sheetData/{S}row"), 1):
        cells = row.findall(S + "c")
        require([cell.get("r") for cell in cells] == [f"A{index}", f"B{index}", f"C{index}"],
                "Unexpected workbook cell addresses")
        if formats is not None:
            for cell in cells:
                style = int(cell.get("s", "0"))
                require(0 <= style < len(formats) and formats[style] == "49",
                        "Reviewed workbook cell lacks the literal text number format")
        values.append([read_cell(cell, shared) for cell in cells])
    return values


def read_book(path, original=False):
    with ZipFile(path) as archive:
        def xml(name):
            return ET.fromstring(archive.read(name))

        names = archive.namelist()
        require(len(names) == len(set(names)) and archive.testzip() is None,
                "Invalid or duplicated workbook package parts")
        workbook = xml("xl/workbook.xml")
        relationships = xml("xl/_rels/workbook.xml.rels")
        shared = []
        if "xl/sharedStrings.xml" in names:
            shared = [spreadsheet_text(item) for item in xml("xl/sharedStrings.xml").findall(S + "si")]
        formats = None
        if original:
            formats = [style.get("numFmtId") for style in xml("xl/styles.xml").findall(f"{S}cellXfs/{S}xf")]
        targets = {link.get("Id"): link for link in relationships}
        sheets = workbook.findall(f"{S}sheets/{S}sheet")
        sheet_ids = [sheet.get("sheetId") for sheet in sheets]
        require(None not in sheet_ids and len(set(sheet_ids)) == len(sheets),
                "Missing or duplicate worksheet identifiers")

        entries = []
        used = set()
        for sheet in sheets:
            link = targets[sheet.attrib[REL_ID]]
            require(link.get("Type") == REL_TYPE + "worksheet"
                    and link.get("TargetMode", "Internal") == "Internal",
                    "Expected an internal worksheet relationship")
            target = link.attrib["Target"]
            part = PurePosixPath(target[1:] if target.startswith("/") else "xl/" + target)
            require(part.parent == PurePosixPath("xl/worksheets") and part.name.endswith(".xml")
                    and part not in used, "Invalid worksheet relationship target")
            used.add(part)
            entries.append((sheet.attrib["name"], read_sheet(xml(str(part)), shared, formats)))

        if original:
            roots = list(xml("_rels/.rels"))
            require(len(roots) == 1 and roots[0].get("Type") == REL_TYPE + "officeDocument"
                    and roots[0].get("Target") in ("xl/workbook.xml", "/xl/workbook.xml")
                    and roots[0].get("TargetMode", "Internal") == "Internal",
                    "Invalid workbook root relationship")
            require(all(link.get("TargetMode", "Internal") == "Internal" for link in relationships),
                    "Workbook includes an external relationship")
            allowed = {"[Content_Types].xml", "_rels/.rels", "xl/workbook.xml",
                       "xl/_rels/workbook.xml.rels", "xl/sharedStrings.xml", "xl/styles.xml"}
            require(set(names) <= allowed | {str(part) for part in used},
                    "Workbook contains unexpected package parts")
            content_types = {part.get("PartName"): part.get("ContentType")
                             for part in xml("[Content_Types].xml").findall(CT + "Override")}
            mime = "application/vnd.openxmlformats-officedocument.spreadsheetml."
            require(content_types.get("/xl/workbook.xml") == mime + "sheet.main+xml"
                    and all(content_types.get("/" + str(part)) == mime + "worksheet+xml"
                            for part in used), "Invalid workbook content types")
        return entries


def calc_cells(document, sheet_name, value):
    sheets = [table for table in document.iter(ODT_TABLE + "table")
              if table.get(ODT_TABLE + "name") == sheet_name]
    require(len(sheets) == 1, "Calc changed the target worksheet identity")
    return [(cell, node) for cell in sheets[0].iter(ODT_TABLE + "table-cell")
            for node in cell.iter() if node.text == value]


def calc_literal_cell(document, sheet_name, value):
    found = calc_cells(document, sheet_name, value)
    require(len(found) == 1, "Calc did not preserve the selected total")
    cell, node = found[0]
    require(cell.get(ODT_OFFICE + "value-type") == "string"
            and cell.get(ODT_TABLE + "formula") is None, "Calc converted the total to a non-text cell")
    return cell, node


def edit_and_reopen(reader, path, expected, updated_total, workspace):
    before = expected[0][1][-1][-1]
    sheet_name = expected[0][0]
    imported = convert(reader, path, "ods", workspace)
    edited = workspace / "edited-reviewed-tables.ods"
    with ZipFile(imported) as incoming, ZipFile(edited, "w") as outgoing:
        for entry in incoming.infolist():
            data = incoming.read(entry)
            if entry.filename == "content.xml":
                document = ET.fromstring(data)
                cell, node = calc_literal_cell(document, sheet_name, before)
                node.text = updated_total
                if cell.get(ODT_OFFICE + "string-value") == before:
                    cell.set(ODT_OFFICE + "string-value", updated_total)
                data = ET.tostring(document, encoding="utf-8", xml_declaration=True)
            outgoing.writestr(entry, data)

    saved = convert(reader, edited, "xlsx", workspace)
    expected_edit = [(name, [row.copy() for row in rows]) for name, rows in expected]
    expected_edit[0][1][-1][-1] = updated_total
    require(read_book(saved) == expected_edit, "Calc changed another cell or worksheet when saving")
    reopened = workspace / "reopened"
    reopened.mkdir()
    with ZipFile(convert(reader, saved, "ods", reopened)) as archive:
        document = ET.fromstring(archive.read("content.xml"))
    calc_literal_cell(document, sheet_name, updated_total)
    require(not calc_cells(document, sheet_name, before), "Calc reopened the old total")


def check_workbook(mode, path):
    expected, updated_total = CASES[mode]
    require(read_book(path, original=True) == expected,
            "Workbook worksheet names or reviewed literal cells differ from the fixture")
    print("Reviewed workbook contains the expected sheets, addresses and literal cells")
    reader = shutil.which("libreoffice") or shutil.which("soffice")
    if not reader:
        require(os.environ.get("NINEHUNDREDPDF_REQUIRE_CALC_READER") != "1",
                "LibreOffice Calc is required for workbook verification")
        print("LibreOffice Calc unavailable, reader round trip skipped")
        return
    with tempfile.TemporaryDirectory(prefix="900pdf-reviewed-book-") as temporary:
        edit_and_reopen(reader, path, expected, updated_total, Path(temporary))
    print("LibreOffice Calc saved and reopened the single edited total as literal text")


if __name__ == "__main__":
    if len(sys.argv) != 3 or sys.argv[1] not in CASES:
        sys.exit("Usage: check_reviewed_workbook.py (scan|literal) WORKBOOK")
    try:
        check_workbook(sys.argv[1], Path(sys.argv[2]).resolve(strict=True))
    except (OSError, ValueError, TypeError, BadZipFile, KeyError, ET.ParseError,
            subprocess.TimeoutExpired):
        sys.exit("Reviewed workbook outputs: verification failed.")
