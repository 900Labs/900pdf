#!/usr/bin/env python3
"""Check raw RGB pixels from the isolated 1280x900 Linux rehearsal display."""

import re
import sys


# The fixture has adjacent 180-point magenta and green bars. They are only
# 35 pixels wide each in a 120-pixel sidebar thumbnail. Allow for antialiasing
# at the seam, but require 80 solid pixels of each color on the same scanline.
MARKER = re.compile(rb"(?:\xff\x00\xff){80}.{0,24}(?:\x00\xff\x00){80}", re.DOTALL)


def visible_page(rgb, width=1280, height=900):
    stride = 3 * width
    if len(rgb) != height * stride:
        return False
    rows = (rgb[i:i + stride] for i in range(0, len(rgb), stride))
    return sum(1 for row in rows if MARKER.search(row)) >= 12


if __name__ == "__main__":
    sys.exit(0 if visible_page(sys.stdin.buffer.read()) else 1)
