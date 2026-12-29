#!/usr/bin/env python3
"""Check an offline installed split, reorder, reopen and rejected overwrite."""

from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

from smoke_packaged_ocr import clean_appimage_temp, isolated_environment, pdf_bytes, run_plan


PAGES = 112
HALF = PAGES // 2


class WorkflowError(Exception):
    """Fixed diagnostics that are safe to show in public logs."""


def marker(number):
    return f"SHEET-{number:03d}"


def numbered_pdf():
    kids = " ".join(f"{4 + 2 * index} 0 R" for index in range(PAGES))
    objects = [
        b"<< /Type /Catalog /Pages 2 0 R >>",
        f"<< /Type /Pages /Kids [{kids}] /Count {PAGES} >>".encode("ascii"),
        b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    ]
    for number in range(1, PAGES + 1):
        content = f"BT /F1 24 Tf 72 650 Td ({marker(number)}) Tj ET\n".encode("ascii")
        objects.extend([
            b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >>"
            + f" /Contents {len(objects) + 2} 0 R >>".encode("ascii"),
            f"<< /Length {len(content)} >>\nstream\n".encode("ascii") + content + b"endstream",
        ])
    return pdf_bytes(objects)


def check_pdf(path):
    if path.is_symlink() or not path.is_file():
        raise WorkflowError("Missing or linked PDF")
    data = path.read_bytes()
    if not data.startswith(b"%PDF-") or not data.rstrip().endswith(b"%%EOF"):
        raise WorkflowError("Incomplete PDF")
    return data


def check_poppler(pdf, expected, env):
    reader = shutil.which("pdftotext")
    if not reader:
        raise WorkflowError("Missing Poppler reader")
    result = subprocess.run(
        [reader, "-enc", "UTF-8", pdf, "-"], cwd=pdf.parent, env=env,
        stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=15,
    )
    # Keep page boundaries, including blank pages and the final form feed.
    pages = result.stdout.decode("utf-8").split("\f")
    if result.returncode or [text.strip() for text in pages] != [*expected, ""]:
        raise WorkflowError("Poppler page verification failed")


def probe(launcher, profile, appimage_tmp=None):
    env = isolated_environment(profile, appimage_tmp)
    source = profile / "numbered.pdf"
    first, second = (profile / f"numbered_part_{i}.pdf" for i in (1, 2))
    copy = profile / "reordered.pdf"
    text = profile / "reopened.txt"
    original = numbered_pdf()
    source.write_bytes(original)
    split = {
        "kind": "split", "path": str(source), "outputDir": str(profile),
        "ranges": [{"start": 0, "end": HALF - 1}, {"start": HALF, "end": PAGES - 1}],
    }
    code, report, actual = run_plan(launcher, profile, env, [
        ("split", split),
        ("merge", {"kind": "merge", "paths": [str(second), str(first)], "outputPath": str(copy)}),
    ])
    if (code or actual != [("split", "succeeded"), ("merge", "succeeded")]
            or report.get("outputPaths") != [str(first), str(second), str(copy)]):
        raise WorkflowError("Split or merge failed")
    protected = {path: check_pdf(path) for path in (source, first, second, copy)}
    if protected[source] != original:
        raise WorkflowError("Source changed")

    # A new process must read the persisted document, with no editor state.
    code, report, actual = run_plan(launcher, profile, env, [
        ("reopen", {"kind": "exportText", "inputPath": str(copy), "format": "txt", "outputPath": str(text)}),
    ])
    if (code or actual != [("reopen", "succeeded")] or report.get("outputPaths") != [str(text)]
            or text.is_symlink() or not text.is_file()):
        raise WorkflowError("Reopen failed")
    labels = [marker(n) for n in range(1, PAGES + 1)]
    expected = labels[HALF:] + labels[:HALF]
    lines = [line.strip() for line in text.read_text(encoding="utf-8").splitlines() if line.strip()]
    if lines != expected:
        raise WorkflowError("Reopened pages differ")
    check_poppler(copy, expected, env)

    # Ask for different content at an existing split destination.
    collision = {**split, "ranges": [{"start": PAGES - 1, "end": PAGES - 1}]}
    code, report, actual = run_plan(launcher, profile, env, [("collision", collision)])
    if (code != 1 or actual != [("collision", "failed")] or report.get("failed") != 1
            or report.get("outputPaths") != [] or report["jobs"][0].get("outputPaths") != []
            or report["jobs"][0].get("kind") != "split"
            or report["jobs"][0].get("message") != f"Invalid input: Split output already exists: '{first}'"):
        raise WorkflowError("Expected output collision was not reported")
    if any(check_pdf(path) != data for path, data in protected.items()):
        raise WorkflowError("A protected PDF changed")


def smoke_workflow(launcher):
    with tempfile.TemporaryDirectory(prefix="900pdf-workflow-") as directory:
        profile = Path(directory).resolve(strict=True)
        if sys.platform == "linux" and launcher.suffix.casefold() == ".appimage":
            # The FUSE runtime can outlive its child. Keep mounts outside the profile.
            mounts = Path(tempfile.mkdtemp(prefix="900pdf-workflow-mounts-", dir=profile.parent))
            try:
                probe(launcher.absolute(), profile, mounts)
            finally:
                clean_appimage_temp(mounts, profile / "commands")
        else:
            probe(launcher.absolute(), profile)


if __name__ == "__main__":
    try:
        smoke_workflow(Path(sys.argv[1]))
    except WorkflowError as error:
        sys.exit(str(error))
    except (OSError, ValueError, subprocess.SubprocessError, KeyboardInterrupt):
        # Do not publish native errors, document paths or command output.
        sys.exit("Offline split, merge, reopen, Poppler or collision check failed.")
    print("900PDF and Poppler verified all 112 reordered pages. The original and conflicting output were preserved.")
