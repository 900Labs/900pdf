"""Exercise the rotated Word checker with synthetic XML and raster mutations."""

import unittest
import xml.etree.ElementTree as ET

from check_docx import (
    DRAW, LAYOUT_TABLE, REL, ROTATION_ANGLES, ROTATION_SWATCHES, W, WP,
    check_rotation_colors, check_rotations_document,
)


def fixture():
    root = ET.Element(W + "document")
    body = ET.SubElement(root, W + "body")
    images = {f"rId{index}": f"word/media/image{index}.png" for index in range(1, 5)}

    def paragraph(text, page_break=False, parent=body):
        item = ET.SubElement(parent, W + "p")
        if page_break:
            ET.SubElement(ET.SubElement(item, W + "pPr"), W + "pageBreakBefore")
        ET.SubElement(ET.SubElement(item, W + "r"), W + "t").text = text
        return item

    def table():
        block = ET.SubElement(body, W + "tbl")
        for row in LAYOUT_TABLE:
            tr = ET.SubElement(block, W + "tr")
            for value in row:
                paragraph(value, parent=ET.SubElement(tr, W + "tc"))

    for index, angle in enumerate(ROTATION_ANGLES):
        paragraph(f"Displayed columns {angle}", page_break=index > 0)
        for value in ("ALPHA LEFT", "BRAVO LEFT", "CHARLIE LEFT", "DELTA RIGHT", "ECHO RIGHT", "FOXTROT RIGHT", f"End columns {angle}"):
            paragraph(value)
        paragraph(f"Displayed table {angle}", page_break=True)
        table()
        paragraph(f"Table notes {angle}.")
        paragraph(f"Displayed picture {angle}", page_break=True)
        paragraph("Text above picture.")
        item = paragraph("")
        drawing = ET.SubElement(ET.SubElement(item, W + "r"), W + "drawing")
        inline = ET.SubElement(drawing, WP + "inline")
        ET.SubElement(inline, WP + "extent", cx=str(132 * 12700), cy=str(72 * 12700))
        ET.SubElement(inline, WP + "docPr", id=str(index + 1))
        ET.SubElement(inline, DRAW + "blip", {REL + "embed": f"rId{index + 1}"})
        paragraph("Text below picture.")
    paragraph("SIDE ONE Sideways fallback SIDE TWO SIDE THREE SIDE FOUR SIDE FIVE "
              "SIDE SIX SIDE SEVEN SIDE EIGHT SIDE NINE", page_break=True)
    return root, images


def raster(mirrored=False, width=132):
    height = 72
    colors = list(ROTATION_SWATCHES)
    if mirrored:
        colors[0], colors[1] = colors[1], colors[0]
    pixels = bytearray()
    for y in range(height):
        for x in range(width):
            pixels.extend(colors[(y >= 36) * 2 + (x >= width // 2)])
    return width, height, bytes(pixels)


class RotationsCheckTest(unittest.TestCase):
    def test_accepts_all_four_orientations(self):
        check_rotations_document(*fixture())
        check_rotation_colors(raster())

    def test_rejects_wrong_column_order(self):
        doc, images = fixture()
        text = list(doc.iter(W + "t"))
        text[1].text, text[4].text = text[4].text, text[1].text
        with self.assertRaises(ValueError):
            check_rotations_document(doc, images)

    def test_rejects_changed_cell_and_page_break(self):
        doc, images = fixture()
        next(doc.iter(W + "tbl")).find(".//" + W + "t").text = "Changed"
        with self.assertRaises(ValueError):
            check_rotations_document(doc, images)
        doc, images = fixture()
        marker = next(doc.iter(W + "pageBreakBefore"))
        parent = next(node for node in doc.iter() if marker in list(node))
        parent.remove(marker)
        with self.assertRaises(ValueError):
            check_rotations_document(doc, images)

    def test_rejects_picture_moved_out_of_reading_order(self):
        doc, images = fixture()
        body = doc.find(W + "body")
        image = next(p for p in body if p.find(".//" + W + "drawing") is not None)
        index = list(body).index(image)
        body.remove(image)
        body.insert(index - 2, image)
        with self.assertRaises(ValueError):
            check_rotations_document(doc, images)

    def test_rejects_missing_image_or_mirrored_colors(self):
        doc, images = fixture()
        next(doc.iter(DRAW + "blip")).set(REL + "embed", "missing")
        with self.assertRaises(ValueError):
            check_rotations_document(doc, images)
        with self.assertRaises(ValueError):
            check_rotation_colors(raster(mirrored=True))
        with self.assertRaises(ValueError):
            check_rotation_colors(raster(width=96))


if __name__ == "__main__":
    unittest.main()
