#!/usr/bin/env python3
"""Package Tauri's AppImage payload with the host's GTK and WebKitGTK."""

import os
from pathlib import Path
import shutil
import subprocess
import tempfile

from notices import stage_notices, verify_notices
from verify import (
    STAGED_OCR, STAGED_PDFIUM, appimage_sections, check_size, ocr_resource_files, output,
    require, require_binary_arch, run, sha256, staged_ocr_sidecar, verify_ocr, verify_pdfium,
)


def unsigned_runtime(installer):
    # Keep Tauri's Type 2 runtime, including its reserved signing sections.
    require_binary_arch(installer, "linux-x64")
    offset = int(output(installer, "--appimage-offset"))
    require(64 < offset < installer.stat().st_size, "Invalid AppImage filesystem offset")
    with installer.open("rb") as stream:
        runtime = stream.read(offset)
        require(runtime[8:11] == b"AI\x02" and stream.read(4) == b"hsqs", "Expected Type 2 with SquashFS")
    for start, end in appimage_sections(installer, offset).values():
        require(not any(runtime[start:end]), "Refusing to repack a signed AppImage")
    return runtime


def prepare_appdir(source, root):
    # Keep the executable patched by Tauri for AppImage. Do not copy the host
    # libraries added by linuxdeploy or any rewritten copy of the renderer.
    binary = Path("usr/bin/ninehundredpdf")
    desktop = Path("usr/share/applications/900PDF.desktop")
    require_binary_arch(source / binary, "linux-x64")
    require(os.access(source / binary, os.X_OK), "Missing executable permission")
    verify_pdfium(STAGED_PDFIUM, "linux-x64")
    sidecar = staged_ocr_sidecar("linux-x64")
    require(sidecar.is_file() and not sidecar.is_symlink() and os.access(sidecar, os.X_OK),
            "Missing regular staged OCR executable")
    require_binary_arch(sidecar, "linux-x64")
    ocr_resource_files(STAGED_OCR, "linux-x64")
    entry = (source / desktop).read_text(encoding="utf-8")
    require("MimeType=application/pdf;" in entry and " %F" in entry, "Missing PDF file handling")
    for path in (binary, desktop):
        (root / path).parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(source / path, root / path)
    shutil.copy2(sidecar, (root / binary).with_name("900pdf-ocr"))
    stage_notices(root / "usr/lib/900PDF")
    shutil.copytree(STAGED_PDFIUM, root / "usr/lib/900PDF/pdfium")
    shutil.copytree(STAGED_OCR, root / "usr/lib/900PDF/ocr")
    icon, = [line.removeprefix("Icon=") for line in entry.splitlines() if line.startswith("Icon=")]
    require(icon in ("900PDF", "ninehundredpdf"), "Unexpected desktop icon")
    shutil.copyfile("src-tauri/icons/icon.png", root / f"{icon}.png")
    (root / "900PDF.desktop").symlink_to(desktop)
    (root / ".DirIcon").symlink_to(f"{icon}.png")
    (root / "AppRun").symlink_to(binary)


def check_payload(installer, scratch, root):
    # The runtime can report a valid offset even for unsupported SquashFS compression.
    scratch.mkdir()
    run(installer, "--appimage-extract", cwd=scratch, stdout=subprocess.DEVNULL)
    extracted = scratch / "squashfs-root"
    executable = extracted / "usr/bin/ninehundredpdf"
    require((extracted / "AppRun").samefile(executable) and os.access(executable, os.X_OK),
            "Wrong AppImage launcher")
    require(sha256(executable) == sha256(root / "AppRun"), "AppImage executable changed")
    verify_notices(extracted / "usr/lib/900PDF")
    verify_pdfium(extracted / "usr/lib/900PDF/pdfium", "linux-x64")
    verify_ocr(executable, extracted / "usr/lib/900PDF/ocr", "linux-x64")


def package(bundle):
    images = list((bundle / "appimage").glob("*.AppImage"))
    require(len(images) == 1, "Expected exactly one newly built AppImage")
    installer = images[0].resolve()
    runtime = unsigned_runtime(installer)
    with tempfile.TemporaryDirectory(dir=bundle) as temp:
        scratch = Path(temp)
        root = scratch / "AppDir"
        run(installer, "--appimage-extract", cwd=scratch, stdout=subprocess.DEVNULL)
        prepare_appdir(scratch / "squashfs-root", root)
        payload = scratch / "payload.squashfs"
        run("mksquashfs", root, payload, "-noappend", "-all-root", "-comp", "zstd", "-no-progress")
        staged = scratch / installer.name
        with staged.open("wb") as stream, payload.open("rb") as data:
            stream.write(runtime)
            shutil.copyfileobj(data, stream)
        staged.chmod(0o755)
        check_size(staged)
        require(unsigned_runtime(staged) == runtime, "AppImage runtime changed")
        check_payload(staged, scratch / "check", root)
        print(f"AppImage with system WebKitGTK: {staged.stat().st_size:,} bytes")
        staged.replace(installer)


if __name__ == "__main__":
    package(Path("src-tauri/target") / os.environ["TAURI_TARGET"] / "release/bundle")
