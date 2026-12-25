#!/usr/bin/env python3
"""Exercise offline OCR through a packaged 900PDF app and its own engine."""

import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

EXPECTED_TEXT = "OFFLINE READING TEST"


def pdf_bytes(objects):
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


def text_fixture(text):
    stream = f"BT /F1 24 Tf 72 650 Td ({text}) Tj ET\n".encode("ascii")
    return pdf_bytes([
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R"
        b" /Resources << /Font << /F1 5 0 R >> >> >>",
        f"<< /Length {len(stream)} >>\nstream\n".encode("ascii") + stream + b"endstream",
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    ])


def scanned_fixture(jpeg):
    if not jpeg.startswith(b"\xff\xd8") or not jpeg.endswith(b"\xff\xd9"):
        raise ValueError("Packaged image export did not produce the expected JPEG")
    contents = b"q 612 0 0 792 0 0 cm /Scan Do Q\n"
    return pdf_bytes([
        b"<< /Type /Catalog /Pages 2 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R"
        b" /Resources << /XObject << /Scan 5 0 R >> >> >>",
        f"<< /Length {len(contents)} >>\nstream\n".encode("ascii") + contents + b"endstream",
        # A 612 x 792 point sheet rasterized at 144 dpi gives a 1224 x 1584 RGB JPEG.
        (b"<< /Type /XObject /Subtype /Image /Width 1224 /Height 1584 /ColorSpace /DeviceRGB"
         b" /BitsPerComponent 8 /Filter /DCTDecode "
         + f"/Length {len(jpeg)} >>\nstream\n".encode("ascii") + jpeg + b"\nendstream"),
    ])


def isolated_environment(profile):
    commands = profile / "commands"
    tessdata = profile / "empty tessdata"
    commands.mkdir()
    tessdata.mkdir()
    # The Type 2 AppImage runtime may need a FUSE helper on its direct-mount path.
    if sys.platform == "linux":
        for name in ("fusermount", "fusermount3"):
            if executable := shutil.which(name):
                (commands / name).symlink_to(Path(executable).resolve(strict=True))
    env = {key: os.environ[key] for key in ("SYSTEMROOT", "SYSTEMDRIVE", "WINDIR") if key in os.environ}
    for key in ("HOME", "USERPROFILE", "APPDATA", "LOCALAPPDATA", "TEMP", "TMP", "TMPDIR",
                "XDG_CACHE_HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_STATE_HOME"):
        env[key] = str(profile)
    env.update(PATH=str(commands), TESSDATA_PREFIX=str(tessdata))
    return env


def batch(launcher, profile, env, jobs):
    plan = profile / "batch plan.json"
    plan.write_text(json.dumps({"jobs": [{"id": job_id, "operation": op} for job_id, op in jobs]}),
                    encoding="utf-8")
    job_names = ", ".join(job_id for job_id, _ in jobs)
    try:
        result = subprocess.run(
            [launcher, "batch", "--plan", plan, "--json"], cwd=profile, env=env,
            stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
            encoding="utf-8", errors="replace", timeout=60,
        )
    except subprocess.TimeoutExpired:
        raise ValueError(f"Packaged batch timed out during {job_names}") from None
    if result.returncode != 0:
        raise ValueError(f"Packaged batch exited {result.returncode} during {job_names}")
    try:
        report = json.loads(result.stdout)
        actual = [(job["id"], job["status"]) for job in report["jobs"]]
    except (ValueError, KeyError, TypeError):
        raise ValueError(f"Invalid packaged batch report for {job_names}") from None
    if actual != [(job_id, "succeeded") for job_id, _ in jobs]:
        raise ValueError(f"Packaged batch did not complete {job_names}")


def smoke_ocr(launcher):
    try:
        with tempfile.TemporaryDirectory(prefix="900pdf-offline-ÅÄÖ-") as directory:
            probe(launcher.absolute(), Path(directory).resolve(strict=True))
    except OSError as error:
        raise ValueError(f"Packaged OCR probe file operation failed (errno {error.errno})") from None
    print("Packaged 900PDF recognized the image-only PDF with isolated Tesseract paths and preserved the input.")


def probe(launcher, profile):
    env = isolated_environment(profile)
    layout = profile / "printed layout.pdf"
    layout.write_bytes(text_fixture(EXPECTED_TEXT))
    batch(launcher, profile, env, [("raster", {
        "kind": "exportImages", "inputPath": str(layout), "outputDir": str(profile),
        "filePrefix": "scan", "pageIndices": [0], "format": "jpeg", "dpi": 144,
    })])
    scan = profile / "image only.pdf"
    original = scanned_fixture((profile / "scan_page_001.jpg").read_bytes())
    scan.write_bytes(original)
    selectable = profile / "selectable text.txt"
    recognized = profile / "recognized text.txt"
    batch(launcher, profile, env, [
        ("selectable", {"kind": "exportText", "inputPath": str(scan), "outputPath": str(selectable)}),
        ("recognize", {"kind": "ocrText", "inputPath": str(scan), "outputPath": str(recognized),
                       "language": "eng"}),
    ])
    if selectable.read_text(encoding="utf-8").strip():
        raise ValueError("Synthetic OCR input unexpectedly contains selectable text")
    if " ".join(recognized.read_text(encoding="utf-8").split()) != f"Page 1 {EXPECTED_TEXT}":
        raise ValueError("Packaged OCR did not recognize the expected text")
    if scan.read_bytes() != original:
        raise ValueError("Packaged OCR changed the image-only PDF")


if __name__ == "__main__":
    try:
        smoke_ocr(Path(sys.argv[1]))
    except ValueError as error:
        sys.exit(str(error))
