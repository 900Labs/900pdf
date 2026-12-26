"""Exercise the DOCX layout checker without a native runtime or office suite."""

import unittest
import xml.etree.ElementTree as ET

from check_docx import LAYOUT_TABLE, W, check_layout


def fixture():
    root = ET.Element(W + "document")
    body = ET.SubElement(root, W + "body")

    def paragraph(text, page_break=False, parent=body):
        item = ET.SubElement(parent, W + "p")
        if page_break:
            ET.SubElement(ET.SubElement(item, W + "pPr"), W + "pageBreakBefore")
        ET.SubElement(ET.SubElement(item, W + "r"), W + "t").text = text
        return item

    for text in ["Layout field report and notes", "ALPHA LEFT", "BRAVO LEFT", "CHARLIE LEFT",
                 "DELTA RIGHT", "ECHO RIGHT", "FOXTROT RIGHT", "End of the layout field report"]:
        paragraph(text)
    paragraph("", page_break=True)
    table = ET.SubElement(body, W + "tbl")
    for row in LAYOUT_TABLE:
        tr = ET.SubElement(table, W + "tr")
        for value in row:
            paragraph(value, parent=ET.SubElement(tr, W + "tc"))
    paragraph("Table notes remain editable.")
    paragraph("Ambiguous lead. One staggered phrase. Another shifted phrase. Plain final sentence.",
              page_break=True)
    paragraph("", page_break=True)
    return root


class LayoutCheckTest(unittest.TestCase):
    def test_accepts_valid_pages_and_table(self):
        check_layout(fixture())

    def test_rejects_interleaved_columns(self):
        doc = fixture()
        body = doc.find(W + "body")
        left = body[2]
        body.remove(left)
        body.insert(4, left)
        with self.assertRaises(ValueError):
            check_layout(doc)

    def test_rejects_flattened_or_changed_table(self):
        doc = fixture()
        doc.find(".//" + W + "tbl/" + W + "tr/" + W + "tc/" + W + "p/" + W + "r/" + W + "t").text = "Changed"
        with self.assertRaises(ValueError):
            check_layout(doc)
        doc = fixture()
        body = doc.find(W + "body")
        body.remove(body.find(W + "tbl"))
        with self.assertRaises(ValueError):
            check_layout(doc)

    def test_rejects_lost_page_break(self):
        doc = fixture()
        body = doc.find(W + "body")
        marker = next(p for p in body if p.find(W + "pPr/" + W + "pageBreakBefore") is not None)
        body.remove(marker)
        with self.assertRaises(ValueError):
            check_layout(doc)


if __name__ == "__main__":
    unittest.main()
