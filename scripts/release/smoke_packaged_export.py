#!/usr/bin/env python3
"""Exercise synthetic text export and OCR through the packaged 900PDF executable."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from uuid import uuid4

from smoke_packaged_ocr import smoke_ocr, text_fixture
from verify import PDFIUM, TARGETS, require

EXPECTED_TEXT = "900PDF packaged export rehearsal"
EXPORT_TIMEOUT = 30


def smoke_export(executable, label):
    executable = executable.resolve(strict=True)
    platform, _, library, _ = TARGETS[label]
    reference = PDFIUM / platform / library
    require(reference.is_file() and not reference.is_symlink(), f"Missing generated PDFium reference: {reference}")
    hidden = reference.with_name(f".{reference.name}.{uuid4().hex}")
    with tempfile.TemporaryDirectory(prefix="900pdf-export-") as directory:
        profile = Path(directory).resolve()
        fixture = profile / "synthetic input.pdf"
        output = profile / "exported text.txt"
        plan = profile / "export plan.json"
        original = text_fixture(EXPECTED_TEXT)
        fixture.write_bytes(original)
        operation = {
            "kind": "exportText",
            "format": "txt",
            "inputPath": str(fixture),
            "outputPath": str(output),
        }
        plan.write_text(json.dumps({"jobs": [{"id": "export", "operation": operation}]}), encoding="utf-8")
        env = os.environ.copy()
        for key in ("NINEHUNDREDPDF_PDFIUM_PATH", "PDFIUM_LIBRARY_PATH", "PDFIUM_DYNAMIC_LIB_PATH"):
            env.pop(key, None)
        for key in ("HOME", "USERPROFILE", "APPDATA", "LOCALAPPDATA", "TEMP", "TMP", "TMPDIR"):
            env[key] = str(profile)

        # The app can fall back to the PDFium downloaded into the build checkout.
        # Hide that generated copy after package verification so it cannot mask a bad bundle.
        reference.rename(hidden)
        try:
            result = subprocess.run(
                [executable, "batch", "--plan", plan, "--json"],
                cwd=profile, env=env, stdin=subprocess.DEVNULL,
                stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                encoding="utf-8", errors="replace", timeout=EXPORT_TIMEOUT,
            )
            require(result.returncode == 0, f"Packaged PDF export failed (exit {result.returncode}):\n{result.stdout}")
            require(output.is_file() and output.read_text(encoding="utf-8").strip() == EXPECTED_TEXT,
                    "Packaged PDF export did not produce the expected synthetic text")
            require(fixture.read_bytes() == original, "Packaged PDF export changed the input PDF")
            print(f"{label} packaged CLI exported the expected PDF text and preserved the input.")
            smoke_ocr(executable)
        finally:
            hidden.rename(reference)


if __name__ == "__main__":
    smoke_export(Path(sys.argv[1]), sys.argv[2])
