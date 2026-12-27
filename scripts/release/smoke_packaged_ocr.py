#!/usr/bin/env python3
"""Exercise offline OCR through a packaged 900PDF app and its own engine."""

import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time

EXPECTED_TEXT = "OFFLINE READING TEST"
FUSE_HELPERS = ("fusermount3", "fusermount", "umount")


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


def isolated_environment(profile, appimage_tmp=None):
    commands = profile / "commands"
    tessdata = profile / "empty tessdata"
    commands.mkdir()
    tessdata.mkdir()
    # The Type 2 AppImage runtime may need a FUSE helper on its direct-mount path.
    if sys.platform == "linux" and appimage_tmp is not None:
        for name in FUSE_HELPERS:
            if executable := shutil.which(name):
                (commands / name).symlink_to(Path(executable).resolve(strict=True))
    env = {key: os.environ[key] for key in ("SYSTEMROOT", "SYSTEMDRIVE", "WINDIR") if key in os.environ}
    for key in ("HOME", "USERPROFILE", "APPDATA", "LOCALAPPDATA", "TEMP", "TMP", "TMPDIR",
                "XDG_CACHE_HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_STATE_HOME"):
        env[key] = str(profile)
    if sys.platform == "win32":
        # The Windows shell may expand these known folders from USERPROFILE.
        for key, name in (("APPDATA", "Roaming"), ("LOCALAPPDATA", "Local")):
            folder = profile / "AppData" / name
            folder.mkdir(parents=True)
            env[key] = str(folder)
    if appimage_tmp is not None:
        env["TMPDIR"] = str(appimage_tmp)
    env.update(PATH=str(commands), TESSDATA_PREFIX=str(tessdata))
    return env


def appimage_mounts(directory):
    # mountinfo remains readable after the FUSE server disconnects. Avoid
    # stat or traversal of a dying mount, which can fail with ENOTCONN.
    mounts = []
    for line in Path("/proc/self/mountinfo").read_bytes().splitlines():
        fields, _, filesystem = line.partition(b" - ")
        if not filesystem.startswith(b"fuse"):
            continue
        escaped = fields.split()[4]
        path = Path(os.fsdecode(re.sub(rb"\\([0-7]{3})", lambda m: bytes([int(m[1], 8)]), escaped)))
        if path.parent == directory and path.name.startswith(".mount_"):
            mounts.append(path)
    return mounts


def wait_for_unmount(directory):
    deadline = time.monotonic() + 2
    while mounts := appimage_mounts(directory):
        if time.monotonic() >= deadline:
            return mounts
        time.sleep(0.05)
    return []


def clean_appimage_temp(directory, commands):
    for mount in wait_for_unmount(directory):
        for name in FUSE_HELPERS:
            helper = commands / name
            if not helper.is_symlink():
                continue
            args = [helper] if name == "umount" else [helper, "-u"]
            try:
                result = subprocess.run([*args, "--", mount], env={"PATH": str(commands)},
                                        stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                                        stderr=subprocess.DEVNULL, timeout=2)
            except subprocess.TimeoutExpired:
                continue
            if result.returncode == 0:
                break
    if wait_for_unmount(directory):
        raise ValueError("Packaged OCR AppImage FUSE mounts did not unmount")
    shutil.rmtree(directory)


def failure_stage(message):
    # Native errors can contain private paths. Only expose constant labels.
    for marker, label in (
        ("application data directory", "application data"),
        ("version check", "engine version"),
        ("could not be listed", "language query"),
        ("no OCR languages", "missing languages"),
        ("bundled OCR engine", "OCR resources"),
        ("OCR engine unavailable", "engine discovery"),
        ("Failed to run Tesseract", "engine launch"),
        ("Tesseract OCR failed", "engine execution"),
        ("could not load every selected language", "language loading"),
        ("Tesseract output", "output readback"),
        ("policy", "policy check"),
    ):
        if marker in message:
            return label
    return "batch execution"


def run_plan(launcher, profile, env, jobs):
    plan = profile / "batch plan.json"
    plan.write_text(json.dumps({"jobs": [{"id": job_id, "operation": op} for job_id, op in jobs]}),
                    encoding="utf-8")
    job_names = ", ".join(job_id for job_id, _ in jobs)
    try:
        result = subprocess.run(
            [launcher, "batch", "--plan", plan, "--json"], cwd=profile, env=env,
            stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
            encoding="utf-8", errors="replace", timeout=60,
        )
    except subprocess.TimeoutExpired:
        raise ValueError(f"Packaged batch timed out during {job_names}") from None
    try:
        report = json.loads(result.stdout)
        actual = [(job["id"], job["status"]) for job in report["jobs"]]
    except (ValueError, KeyError, TypeError):
        stage = failure_stage(result.stderr)
        raise ValueError(f"No valid report for {job_names} during {stage} (exit {result.returncode})") from None
    return result.returncode, report, actual


def batch(launcher, profile, env, jobs):
    code, report, actual = run_plan(launcher, profile, env, jobs)
    job_names = ", ".join(job_id for job_id, _ in jobs)
    for job, (job_id, _) in zip(report["jobs"], jobs):
        if job["id"] == job_id and job["status"] == "failed":
            stage = failure_stage(str(job.get("message", "")))
            raise ValueError(f"Packaged {job_id} failed during {stage}")
    if code or actual != [(job_id, "succeeded") for job_id, _ in jobs]:
        raise ValueError(f"Packaged batch did not complete {job_names}")


def require_image_only(launcher, profile, env, scan):
    # Include any invisible layer too. The recognition test must start with
    # a scan that has no exportable text, even when OCR text is requested.
    output = profile / "selectable text.txt"
    code, report, actual = run_plan(launcher, profile, env, [
        ("selectable", {"kind": "exportText", "inputPath": str(scan), "outputPath": str(output),
                        "includeHiddenText": True}),
    ])
    if (code != 1 or actual != [("selectable", "failed")] or report.get("failed") != 1
            or report.get("outputPaths") != [] or report["jobs"][0].get("outputPaths") != []
            or report["jobs"][0].get("kind") != "exportText"
            or report["jobs"][0].get("message") != "Invalid input: No selectable text was found inside the visible pages."
            or os.path.lexists(output)):
        raise ValueError("Packaged export did not confirm an image-only scan without writing a file")


def smoke_ocr(launcher):
    try:
        with tempfile.TemporaryDirectory(prefix="900pdf-offline-ÅÄÖ-") as directory:
            profile = Path(directory).resolve(strict=True)
            if sys.platform == "linux" and launcher.suffix.casefold() == ".appimage":
                # The runtime can outlive the batch child. Keep its mount
                # points out of the directory that holds the OCR fixture.
                appimage_tmp = Path(tempfile.mkdtemp(prefix="900pdf-ocr-mounts-", dir=profile.parent))
                try:
                    probe(launcher.absolute(), profile, appimage_tmp)
                finally:
                    earlier = sys.exc_info()[1]
                    try:
                        clean_appimage_temp(appimage_tmp, profile / "commands")
                    except (OSError, ValueError):
                        if isinstance(earlier, ValueError):
                            raise ValueError(f"{earlier}. AppImage FUSE cleanup also failed") from None
                        if isinstance(earlier, OSError):
                            raise ValueError(f"Packaged OCR file operation failed (errno {earlier.errno})"
                                             ". AppImage FUSE cleanup also failed") from None
                        raise
            else:
                probe(launcher.absolute(), profile)
    except OSError as error:
        raise ValueError(f"Packaged OCR probe file operation failed (errno {error.errno})") from None
    print("Packaged 900PDF recognized the image-only PDF with isolated Tesseract paths and preserved the input.")


def probe(launcher, profile, appimage_tmp=None):
    env = isolated_environment(profile, appimage_tmp)
    layout = profile / "printed layout.pdf"
    layout.write_bytes(text_fixture(EXPECTED_TEXT))
    batch(launcher, profile, env, [("raster", {
        "kind": "exportImages", "inputPath": str(layout), "outputDir": str(profile),
        "filePrefix": "scan", "pageIndices": [0], "format": "jpeg", "dpi": 144,
    })])
    scan = profile / "image only.pdf"
    original = scanned_fixture((profile / "scan_page_001.jpg").read_bytes())
    scan.write_bytes(original)
    require_image_only(launcher, profile, env, scan)
    recognized = profile / "recognized text.txt"
    batch(launcher, profile, env, [
        ("recognize", {"kind": "ocrText", "inputPath": str(scan), "outputPath": str(recognized),
                       "language": "eng"}),
    ])
    if " ".join(recognized.read_text(encoding="utf-8").split()) != f"Page 1 {EXPECTED_TEXT}":
        raise ValueError("Packaged OCR did not recognize the expected text")
    if scan.read_bytes() != original:
        raise ValueError("Packaged OCR changed the image-only PDF")


if __name__ == "__main__":
    try:
        smoke_ocr(Path(sys.argv[1]))
    except ValueError as error:
        sys.exit(str(error))
