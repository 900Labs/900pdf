#!/usr/bin/env python3
"""Check an optimized macOS disk image in a disposable, uncredentialed run."""

import os
from pathlib import Path
import plistlib
import tempfile

from smoke_packaged_export import smoke_export
from verify import (
    check_size,
    release_version,
    require,
    require_binary_arch,
    run,
    sha256,
    verify_macos_minimum,
    verify_ocr,
    verify_pdfium,
)


def inspect_image(installer, label, version, mount):
    check_size(installer)
    run("hdiutil", "verify", installer)
    run("hdiutil", "attach", "-readonly", "-nobrowse", "-noautoopen", "-mountpoint", mount, installer)
    try:
        contents = mount / "900PDF.app" / "Contents"
        with (contents / "Info.plist").open("rb") as info_file:
            info = plistlib.load(info_file)
        require(info["CFBundleShortVersionString"] == info["CFBundleVersion"] == version,
                "Incorrect macOS app version")
        require(info["CFBundleIdentifier"] == "org.ninehundredlabs.ninehundredpdf",
                "Incorrect macOS bundle identifier")
        require(any("pdf" in doc.get("CFBundleTypeExtensions", [])
                    for doc in info.get("CFBundleDocumentTypes", [])), "Missing macOS PDF association")
        executable = contents / "MacOS" / info["CFBundleExecutable"]
        require_binary_arch(executable, label)
        library = verify_pdfium(contents / "Resources" / "pdfium", label)
        require_binary_arch(library, label)
        sidecar = verify_ocr(executable, contents / "Resources" / "ocr", label)
        verify_macos_minimum(info, executable, library, sidecar)
        run("codesign", "--verify", "--strict", sidecar)
        run("codesign", "--verify", "--deep", "--strict", contents.parent)
        smoke_export(executable, label)
    finally:
        run("hdiutil", "detach", mount)


def main():
    label = os.environ["RELEASE_TARGET"]
    triple = os.environ["TAURI_TARGET"]
    require((label, triple) in {
        ("macos-arm64", "aarch64-apple-darwin"),
        ("macos-x64", "x86_64-apple-darwin"),
    }, f"Unexpected macOS target: {label} ({triple})")
    version = release_version(os.environ["RELEASE_TAG"])
    packages = list((Path("src-tauri/target") / triple / "release/bundle/dmg").glob("*.dmg"))
    require(len(packages) == 1, f"Expected exactly one DMG for {triple}, found {len(packages)}")
    installer = packages[0]
    require(installer.name.startswith(f"900PDF_{version}_"), "Unexpected macOS installer filename")
    with tempfile.TemporaryDirectory(prefix="900pdf-macos-rehearsal-") as directory:
        inspect_image(installer, label, version, Path(directory))
    print(f"Verified local {installer.name} ({label}), {installer.stat().st_size} bytes, SHA-256 {sha256(installer)}")


if __name__ == "__main__":
    main()
