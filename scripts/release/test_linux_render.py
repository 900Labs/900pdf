import unittest

from check_linux_render import visible_page


class LinuxRenderTests(unittest.TestCase):
    def marker(self, size, gap=0):
        row = b"\xff\x00\xff" * size + b"\x80\x80\x80" * gap + b"\x00\xff\x00" * size
        return visible_page(row * 20, width=size * 2 + gap, height=20)

    def test_viewer_scale_with_antialiased_seam(self):
        self.assertTrue(self.marker(165, gap=2))

    def test_sidebar_alone_and_incomplete_frames_fail(self):
        self.assertFalse(self.marker(35))
        self.assertFalse(self.marker(165, gap=20))
        self.assertFalse(visible_page(bytes(900 * 1280 * 3)))
        self.assertFalse(visible_page(b""))

    def test_colors_must_be_on_the_same_row(self):
        colors = b"\xff\x00\xff" * 100 + b"\x00\xff\x00" * 100
        self.assertFalse(visible_page(colors * 30, width=100, height=60))
