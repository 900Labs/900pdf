"""Exercise the independent multilingual OCR PDF/A evidence checks."""

from pathlib import Path
import unittest
from unittest.mock import patch
import xml.etree.ElementTree as ET

from check_native_outputs import (
    OCR_LANGUAGE_SIZE, OcrLanguagesError, check_ocr_languages, compare_ocr_language_words,
)


def word(text, left, right, top=83, bottom=105):
    node = ET.Element("word", xMin=str(left), yMin=str(top), xMax=str(right), yMax=str(bottom))
    node.text = text
    return node


def scan():
    width, height = OCR_LANGUAGE_SIZE
    pixels = bytearray(b"\xff" * (width * height * 3))
    for start, end in [(41, 90), (104, 151)]:
        for y in range(87, 100):
            for x in range(start, end):
                offset = 3 * (y * width + x)
                pixels[offset:offset + 3] = b"\0\0\0"
    return width, height, bytes(pixels)


class OcrLanguageChecks(unittest.TestCase):
    def test_accepts_unicode_composition_and_case_while_preserving_accents(self):
        words = [word("bla\u030aba\u0308r", 40, 91), word("PÄRON.", 103, 152)]
        compare_ocr_language_words(words, scan(), ("BLÅBÄR PÄRON", None), "Synthetic scan")

    def test_rejects_missing_accents_duplicates_and_misplaced_word_boxes(self):
        first = word("BLÅBÄR", 40, 91)
        second = word("PÄRON", 103, 152)
        for words in (
            [word("BLABAR", 40, 91), second],
            [first, second, second],
            [second, first],
            [word("BLÅBÄR", 40, 42), word("PÄRON", 150, 152)],
            [word("BLÅBÄR", 40, 70), word("PÄRON", 122, 152)],
            [first, word("PÄRON", 103, 152, top=132, bottom=155)],
            [first, word("PÄRON", 137, 186)],
            [first, word("PÄRON", 500, 530)],
        ):
            with self.subTest(words=words), self.assertRaises(OcrLanguagesError):
                compare_ocr_language_words(words, scan(), ("BLÅBÄR PÄRON", None), "Synthetic scan")

    def test_checks_every_language_page(self):
        image = scan()
        xml = b"<html><page/><page/><page/></html>"
        with (
            patch("check_native_outputs.page_text", return_value=["", "", ""]),
            patch("check_native_outputs.raster", return_value=image),
            patch("check_native_outputs.poppler", return_value=xml),
            patch("check_native_outputs.compare_ocr_language_words") as compare,
            patch("builtins.print"),
        ):
            check_ocr_languages(Path("synthetic-fixtures"))
        expected = [call.args[2] for call in compare.call_args_list]
        self.assertEqual(len(expected), 9)
        self.assertEqual(expected[2], ["GRÖNA PÄRON", None])
        self.assertEqual(expected[5], [None, "SEARCHABLE RECORD"])
        self.assertEqual(expected[8], ["GRÖNA PÄRON", "SEARCHABLE RECORD"])

    def test_rejects_extra_pages_or_a_visible_pixel_change(self):
        image = scan()
        changed = (image[0], image[1], b"\x00" + image[2][1:])
        for xml, mutated, diagnostic in (
            (b"<html><page/><page/><page/><page/></html>", False, "page count"),
            (b"<html><page/><page/><page/></html>", True, "visible pixels"),
        ):
            def render(path, _):
                return changed if mutated and path.stem.endswith("-swedish") else image

            with (
                self.subTest(mutated=mutated),
                patch("check_native_outputs.page_text", return_value=["", "", ""]),
                patch("check_native_outputs.raster", side_effect=render),
                patch("check_native_outputs.poppler", return_value=xml),
                self.assertRaisesRegex(OcrLanguagesError, diagnostic),
            ):
                check_ocr_languages(Path("synthetic-fixtures"))

    def test_rejects_lost_ink_even_when_mean_pixel_error_is_small(self):
        image = scan()
        sparse = (image[0], image[1], b"\xff" * len(image[2]))
        with (
            patch("check_native_outputs.page_text", return_value=["", "", ""]),
            patch("check_native_outputs.raster", side_effect=[image, sparse]),
            self.assertRaisesRegex(OcrLanguagesError, "visible scan changed"),
        ):
            check_ocr_languages(Path("synthetic-fixtures"))

    def test_omits_paths_and_tool_diagnostics(self):
        marker = "synthetic-private-marker"
        with (
            patch("check_native_outputs.page_text", side_effect=ValueError(marker)),
            self.assertRaises(OcrLanguagesError) as error,
        ):
            check_ocr_languages(Path(marker))
        self.assertNotIn(marker, str(error.exception))


if __name__ == "__main__":
    unittest.main()
