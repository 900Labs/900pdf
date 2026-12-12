#!/usr/bin/env python3
"""Exercise synthetic text export through the packaged 900PDF executable."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
from uuid import uuid4

from verify import PDFIUM, TARGETS, require

EXPECTED_TEXT = "900PDF packaged export rehearsal"
EXPORT_TIMEOUT = 30


def fixture_pdf():
    stream = f"BT /F1 24 Tf 72 650 Td ({EXPECTED_TEXT}) Tj ET\n".encode("ascii")
    objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R"
        b" /Resources << /Font << /F1 5 0 R >> >> >>",
        f"<< /Length {len(stream)} >>\nstream\n".encode("ascii") + stream + b"endstream",
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    ]
    pdf = bytearray(b"%PDF-1.4\n")
    offsets = []
    for number, body in enumerate(objects, 1):
        offsets.append(len(pdf))
        pdf.extend(f"{number} 0 obj\n".encode("ascii") + body + b"\nendobj\n")
    xref = len(pdf)
    size = len(objects) + 1
    pdf.extend(f"xref\n0 {size}\n0000000000 65535 f \n".encode("ascii"))
    for offset in offsets:
        pdf.extend(f"{offset:010d} 00000 n \n".encode("ascii"))
    pdf.extend(f"trailer\n<< /Size {size} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n".encode("ascii"))
    return bytes(pdf)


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
        original = fixture_pdf()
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
        finally:
            hidden.rename(reference)

        require(result.returncode == 0, f"Packaged PDF export failed (exit {result.returncode}):\n{result.stdout}")
        require(output.is_file() and output.read_text(encoding="utf-8").strip() == EXPECTED_TEXT,
                "Packaged PDF export did not produce the expected synthetic text")
        require(fixture.read_bytes() == original, "Packaged PDF export changed the input PDF")
    print(f"{label} packaged CLI exported the expected PDF text and preserved the input.")


if __name__ == "__main__":
    smoke_export(Path(sys.argv[1]), sys.argv[2])
