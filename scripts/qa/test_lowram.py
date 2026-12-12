"""Exercise the viewport checker without launching a desktop app."""

import unittest

from lowram import (
    COLORS, HEIGHT, MARKER_LEFT, MARKER_TOP, SCAN_HEIGHT, SCAN_WIDTH, TILE_SIZE, WIDTH,
    page_code, scan_tiles, visible_page,
)


def capture(page, *, thumbnail=False, scan=None, panels=False):
    frame = bytearray(b"\xff" * (WIDTH * HEIGHT * 3))
    x = 420
    scale = 0.2 if thumbnail else 1
    for symbol in page_code(page):
        points = 74 if symbol == "start" else 42 if symbol == "end" else 36
        width = round(points * scale)
        for y in range(120, 180):
            start = (y * WIDTH + x) * 3
            frame[start:start + width * 3] = COLORS[symbol] * width
        x += width + round(7 * scale)
    if scan is not None:
        left, top = 420 - MARKER_LEFT, 120 - MARKER_TOP
        for x, y, bright in scan_tiles(scan):
            cx = round(left + 72 + (x + TILE_SIZE / 2) * 468 / SCAN_WIDTH)
            cy = round(top + 145 + (y + TILE_SIZE / 2) * 617 / SCAN_HEIGHT)
            stripe = bytes([238 if bright else 17]) * 30
            for y in range(cy - 5, cy + 6):
                start = (y * WIDTH + cx - 5) * 3
                frame[start:start + len(stripe)] = stripe
    if panels:
        for y in range(340, 570):
            row = (y * WIDTH + 550) * 3
            frame[row:row + 900] = b"\x11" * 450 + b"\xee" * 450
    return frame


class VisiblePageTests(unittest.TestCase):
    def test_requires_the_requested_page_and_viewer_scale(self):
        marker = page_code(1000)
        self.assertTrue(visible_page(capture(1000), marker))
        self.assertFalse(visible_page(capture(500), marker))
        self.assertFalse(visible_page(capture(1000, thumbnail=True), marker))

    def test_scan_requires_its_page_code_inside_the_jpeg(self):
        marker = page_code(120)
        self.assertFalse(visible_page(capture(120), marker, scan_page=120))
        self.assertFalse(visible_page(capture(120, panels=True), marker, scan_page=120))
        self.assertFalse(visible_page(capture(120, scan=60), marker, scan_page=120))
        self.assertTrue(visible_page(capture(120, scan=120), marker, scan_page=120))
