"""Synthetic mutation checks for rotated selectable PDF/A evidence."""

import unittest
import xml.etree.ElementTree as ET

from check_native_outputs import (
    BOLD_SELECTABLE_LINES,
    BOLD_SELECTABLE_STARTS,
    check_bold_word_ends,
    ROTATED_SELECTABLE_LINES,
    ROTATED_SELECTABLE_STARTS,
    check_rotated_source_geometry,
    check_rotated_source_positions,
    compare_standard_font_page,
)


def fixture(lines=ROTATED_SELECTABLE_LINES, starts=ROTATED_SELECTABLE_STARTS):
    width, height = 430, 280
    rgb = bytearray([255] * (width * height * 3))
    words = []
    for line, (x, baseline) in zip(lines, starts):
        for text in line.split():
            right = x + max(8, len(text) * 6)
            top = baseline - 12
            node = ET.Element("word", xMin=str(x), yMin=str(top), xMax=str(right), yMax=str(top + 14))
            node.text = text
            words.append(node)
            for px in range(x + 1, right - 1):
                offset = ((top + 6) * width + px) * 3
                rgb[offset:offset + 3] = b"\x00\x00\x00"
            x = right + 4
    return words, (width, height, bytes(rgb))


class RotatedSelectableTests(unittest.TestCase):
    def test_requires_all_four_real_rotations_and_offset_crops(self):
        rows = []
        for page, angle in enumerate((0, 90, 180, 270), 1):
            crop = "35 30 465 310" if angle in (0, 180) else "35 30 315 460"
            rows.extend((f"Page {page} rot: {angle}", f"Page {page} CropBox: {crop}"))
        report = "\n".join(rows)
        check_rotated_source_geometry(report)
        with self.assertRaises(ValueError):
            check_rotated_source_geometry(report.replace("Page 2 rot: 90", "Page 2 rot: 0"))
        with self.assertRaises(ValueError):
            check_rotated_source_geometry(report.replace("Page 4 CropBox: 35 30 315 460", "Page 4 CropBox: 0 0 280 430"))

    def test_accepts_matching_words_and_ink(self):
        words, image = fixture()
        check_rotated_source_positions(words)
        compare_standard_font_page(words, words, image, image, image, ROTATED_SELECTABLE_LINES)

    def test_bold_highlights_must_reach_the_last_printed_letter(self):
        words, image = fixture(BOLD_SELECTABLE_LINES, BOLD_SELECTABLE_STARTS)
        check_rotated_source_positions(words, BOLD_SELECTABLE_LINES, BOLD_SELECTABLE_STARTS)
        check_bold_word_ends(words, words, image, image)
        for text in ("Faktura", "Årsöversikt", "Résumé"):
            with self.subTest(word=text):
                changed = [ET.fromstring(ET.tostring(word)) for word in words]
                target = next(word for word in changed if word.text == text)
                target.set("xMax", str(int(target.get("xMax")) - 5))
                with self.assertRaisesRegex(ValueError, "final printed letter"):
                    check_bold_word_ends(words, changed, image, image)

    def test_rejects_rotated_position_accent_order_and_visual_mutations(self):
        words, image = fixture()
        shifted_source = [ET.fromstring(ET.tostring(word)) for word in words]
        shifted_source[0].set("xMin", "50")
        with self.assertRaises(ValueError):
            check_rotated_source_positions(shifted_source)
        changed = [ET.fromstring(ET.tostring(word)) for word in words]
        changed[4].text = "Resume"
        with self.assertRaises(ValueError):
            compare_standard_font_page(words, changed, image, image, image, ROTATED_SELECTABLE_LINES)
        changed = [ET.fromstring(ET.tostring(word)) for word in words]
        changed[3].text = "42"
        with self.assertRaises(ValueError):
            compare_standard_font_page(words, changed, image, image, image, ROTATED_SELECTABLE_LINES)
        changed = [ET.fromstring(ET.tostring(word)) for word in words]
        changed[0].set("xMin", "42")
        with self.assertRaises(ValueError):
            compare_standard_font_page(words, changed, image, image, image, ROTATED_SELECTABLE_LINES)
        changed = list(words)
        changed[0], changed[1] = changed[1], changed[0]
        with self.assertRaises(ValueError):
            compare_standard_font_page(words, changed, image, image, image, ROTATED_SELECTABLE_LINES)
        empty = (image[0], image[1], bytes([255]) * len(image[2]))
        with self.assertRaises(ValueError):
            compare_standard_font_page(words, words, empty, empty, empty, ROTATED_SELECTABLE_LINES)
        altered = (image[0], image[1], b"\x00" + image[2][1:])
        with self.assertRaises(ValueError):
            compare_standard_font_page(words, words, image, altered, image, ROTATED_SELECTABLE_LINES)


if __name__ == "__main__":
    unittest.main()
