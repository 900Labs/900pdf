#!/usr/bin/env python3
"""Inspect a local debug package. Never sign, install or publish it."""
import platform
import plistlib
import sys
import tempfile
from pathlib import Path

from notices import verify_notices
from verify import output, require, require_binary_arch, run, sha256, verify_macos_minimum, verify_pdfium


def only(directory, pattern):
    matches = list(directory.rglob(pattern))
    require(len(matches) == 1, f"Expected one {pattern} under {directory}, found {len(matches)}")
    return matches[0]


def inspect_bundle(bundle, scratch):
    if sys.platform == "win32":
        label = "windows-x64"
        package = only(bundle / "msi", "*.msi")
        # Administrative extraction creates a file tree without registering the app.
        root = scratch / "app"
        run("msiexec.exe", "/a", package, "/qn", f"TARGETDIR={root}", "/log", scratch / "msi.log")
        executable = only(root, "ninehundredpdf.exe")
        resources = executable.parent / "pdfium"
    elif sys.platform == "darwin":
        label = {"arm64": "macos-arm64", "x86_64": "macos-x64"}[platform.machine()]
        package = bundle / "macos" / "900PDF.app"
        root = package / "Contents"
        info = plistlib.loads((root / "Info.plist").read_bytes())
        require(any("pdf" in doc.get("CFBundleTypeExtensions", [])
                    for doc in info["CFBundleDocumentTypes"]), "Missing macOS PDF association")
        executable = root / "MacOS" / info["CFBundleExecutable"]
        resources = root / "Resources" / "pdfium"
    elif sys.platform == "linux":
        label = "linux-x64"
        package = only(bundle / "deb", "*.deb")
        require(output("dpkg-deb", "-f", package, "Architecture") == "amd64", "Wrong Debian architecture")
        run("dpkg-deb", "-x", package, scratch)
        root = scratch / "usr"
        desktop = only(root / "share/applications", "*.desktop").read_text(encoding="utf-8")
        require("MimeType=application/pdf;" in desktop and " %F" in desktop, "Missing PDF file handling")
        notice = root / "share/doc/900pdf/tauri-gstreamer-plugin.txt"
        require(sha256(notice) == sha256(Path("src-tauri/linux") / notice.name), "Wrong plugin notice")
        executable = root / "bin/ninehundredpdf"
        resources = root / "lib/900PDF/pdfium"
    else:
        raise ValueError(f"Unsupported package host: {sys.platform}")

    require_binary_arch(executable, label)
    verify_notices(resources.parent)
    library = verify_pdfium(resources, label)
    require_binary_arch(library, label)
    if sys.platform == "darwin":
        verify_macos_minimum(info, executable, library)
    print(f"Checked {package.name} ({label}), application, PDFium and notices")


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="900pdf-smoke-") as directory:
        inspect_bundle(Path("src-tauri/target/debug/bundle").resolve(), Path(directory))
