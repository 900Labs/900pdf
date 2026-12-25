"""Exercise the position check independently of Poppler's reading order."""

import unittest
import xml.etree.ElementTree as ET

from check_native_outputs import check_scan_marker


def make_page(number="1001", top="54"):
    return ET.fromstring(f"""
        <page>
          <word xMin="211" yMin="{top}">{number}</word>
          <word xMin="72" yMin="103">Warehouse</word>
          <word xMin="73" yMin="54">SCAN</word>
          <word xMin="128" yMin="54">MARKER</word>
        </page>
    """)


class MarkerTests(unittest.TestCase):
    def test_reads_words_in_visual_order(self):
        check_scan_marker(make_page(), 1)

    def test_rejects_wrong_page_or_misplaced_number(self):
        for page in [make_page("1002"), make_page(top="104"), make_page("")]:
            with self.assertRaises(ValueError):
                check_scan_marker(page, 1)
