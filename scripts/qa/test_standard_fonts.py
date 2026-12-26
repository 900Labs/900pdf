"""Exercise the independent standard-font PDF/A evidence checks."""

import unittest
from unittest.mock import patch
import xml.etree.ElementTree as ET

from check_native_outputs import (
    compare_standard_font_page, standard_font_poppler, validate_archival_font_listing, validate_standard_font_listing,
)


def word(text="Résumé", x=10):
    node = ET.Element("word", xMin=str(x), yMin="10", xMax=str(x + 40), yMax="25")
    node.text = text
    return node


def page():
    width, height = 430, 280
    data = bytearray([255] * (width * height * 3))
    for x in range(12, 49):
        offset = (15 * width + x) * 3
        data[offset:offset + 3] = b"\x00\x00\x00"
    return width, height, bytes(data)


class StandardFontChecksTest(unittest.TestCase):
    def test_accepts_type1_winansi_font_inventory(self):
        report = b"name type encoding emb sub uni object ID\n-----\nCourier Type 1 WinAnsi no no no 1 0\n"
        validate_standard_font_listing(report, ("Courier",))
        for bad in (report.replace(b"WinAnsi", b"Custom"), report.replace(b"Type 1", b"Type 3"),
                    report.replace(b"Courier", b"Helvetica")):
            with self.assertRaises(ValueError):
                validate_standard_font_listing(bad, ("Courier",))

    def test_rejects_collapsed_archival_font_inventory(self):
        rows = [f"Font Type 3 Custom yes no yes {number} 0\n".encode() for number in (1, 2, 3)]
        report = b"name type encoding emb sub uni object ID\n-----\n" + b"".join(rows)
        validate_archival_font_listing(report)
        with self.assertRaises(ValueError):
            validate_archival_font_listing(report[:-len(rows[-1])])
        with self.assertRaises(ValueError):
            validate_archival_font_listing(report.replace(rows[-1], rows[0]))
        with self.assertRaises(ValueError):
            validate_archival_font_listing(report.replace(b"yes no yes", b"yes no no", 1))

    def test_accepts_matching_words_and_visible_ink(self):
        image = page()
        compare_standard_font_page([word()], [word()], image, image, image, ["Résumé"])

    def test_rejects_text_position_and_pixel_mutations(self):
        image = page()
        with self.assertRaises(ValueError):
            compare_standard_font_page([word()], [word("Resume")], image, image, image, ["Résumé"])
        with self.assertRaises(ValueError):
            compare_standard_font_page([word()], [word(x=14)], image, image, image, ["Résumé"])
        too_tall = word()
        too_tall.set("yMin", "-2.5")
        too_tall.set("yMax", "37.5")
        with self.assertRaises(ValueError):
            compare_standard_font_page([word()], [too_tall], image, image, image, ["Résumé"])
        sparse = bytearray([255] * len(image[2]))
        offset = (15 * image[0] + 15) * 3
        sparse[offset:offset + 3] = b"\x00\x00\x00"
        sparse_image = (image[0], image[1], bytes(sparse))
        with self.assertRaises(ValueError):
            compare_standard_font_page([word()], [word()], sparse_image, sparse_image, sparse_image, ["Résumé"])
        changed = (image[0], image[1], bytes([255]) + image[2][1:])
        # Alter a pixel from white to black in the supposed invisible layer.
        changed = (changed[0], changed[1], b"\x00" + changed[2][1:])
        with self.assertRaises(ValueError):
            compare_standard_font_page([word()], [word()], image, changed, image, ["Résumé"])

    def test_subprocess_failure_does_not_disclose_arguments(self):
        class Failed:
            returncode = 1
            stdout = b""
            stderr = b"synthetic-private-marker"
        with patch("check_native_outputs.subprocess.run", return_value=Failed()):
            with self.assertRaises(ValueError) as error:
                standard_font_poppler("pdftotext", "synthetic-private-marker")
        self.assertNotIn("synthetic-private-marker", str(error.exception))


if __name__ == "__main__":
    unittest.main()
