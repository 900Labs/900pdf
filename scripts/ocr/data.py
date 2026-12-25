#!/usr/bin/env python3
"""Acquire pinned OCR data for an offline Tesseract bundle.

With --cache, read all inputs from that directory without using the network.
Each cache file uses the basename of its destination under --output.
"""

from __future__ import annotations

import argparse
import hashlib
import os
from pathlib import Path
import tempfile
import time
import urllib.error
import urllib.request

FAST = "87416418657359cb625c412a48b6e1d6d41c29bd"
TESSERACT = "0142c03a6f4e6cc14f3548163a598d189c3f7a6e"
ROOT = "https://raw.githubusercontent.com/tesseract-ocr"
MAX_BYTES = 16 * 1024 * 1024

# Destination, immutable upstream path, SHA256. The README documents the model.
FILES = (
    ("tessdata/eng.traineddata", f"{ROOT}/tessdata_fast/{FAST}/eng.traineddata", "7d4322bd2a7749724879683fc3912cb542f19906c83bcc1a52132556427170b2"),
    ("tessdata/pdf.ttf", f"{ROOT}/tesseract/{TESSERACT}/tessdata/pdf.ttf", "c7845420925a23d88ed830a63957b8af85a66a8daf8d9fc90e843673b2ef1a59"),
    ("notices/data-tessdata-fast-LICENSE", f"{ROOT}/tessdata_fast/{FAST}/LICENSE", "cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30"),
    ("notices/data-tessdata-fast-README.md", f"{ROOT}/tessdata_fast/{FAST}/README.md", "22fee9835bff02fb7013aa9786a2144ae3d4c219083089375985a62808e7215e"),
    ("notices/data-tesseract-LICENSE", f"{ROOT}/tesseract/{TESSERACT}/LICENSE", "cfc7749b96f63bd31c3c42b5c471bf756814053e847c10f3eb003417bc523d30"),
)


def download(url: str) -> bytes:
    """Retry transient transport and server failures, but not integrity failures."""
    for attempt in range(3):
        try:
            with urllib.request.urlopen(url, timeout=60) as response:
                return response.read(MAX_BYTES + 1)
        except urllib.error.HTTPError as error:
            if error.code not in (429, 500, 502, 503, 504) or attempt == 2:
                raise
        except (urllib.error.URLError, TimeoutError, ConnectionError):
            if attempt == 2:
                raise
        time.sleep(0.25 * (attempt + 1))
    raise RuntimeError("unreachable")


def acquire(output: Path, cache: Path | None = None) -> None:
    """Verify every input before writing any output; preserve unrelated files."""
    verified = []
    for destination, url, expected in FILES:
        if cache is None:
            data = download(url)
        else:
            with (cache / Path(destination).name).open("rb") as source:
                data = source.read(MAX_BYTES + 1)
        if len(data) > MAX_BYTES or hashlib.sha256(data).hexdigest() != expected:
            raise ValueError(f"Integrity check failed for {destination}")
        verified.append((destination, data))

    for destination, data in verified:
        target = output / destination
        target.parent.mkdir(parents=True, exist_ok=True)
        temp_name = None
        try:
            with tempfile.NamedTemporaryFile(dir=target.parent, delete=False) as temp:
                temp_name = temp.name
                temp.write(data)
            os.replace(temp_name, target)
            temp_name = None
        finally:
            if temp_name is not None:
                Path(temp_name).unlink(missing_ok=True)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--cache", type=Path, help="directory containing all pinned input files (no network)")
    args = parser.parse_args()
    acquire(args.output, args.cache)


if __name__ == "__main__":
    main()
