#!/usr/bin/env python3
"""Check an optimized macOS disk image in a disposable, uncredentialed run."""

from contextlib import suppress
import os
from pathlib import Path
import plistlib
import subprocess
import tempfile
import time

from notices import verify_notices
from smoke_packaged_export import smoke_export
from verify import (
    BUILD_TARGETS,
    check_size,
    files_below,
    release_version,
    require,
    require_binary_arch,
    run,
    sha256,
    verify_macos_minimum,
    verify_ocr,
    verify_pdfium,
)


def check_signature(path, *, app=False, optional=False):
    result = subprocess.run(
        ["codesign", "--display", "--verbose=4", path],
        env={**os.environ, "LC_ALL": "C"}, capture_output=True, text=True, timeout=30,
    )
    # The pinned Intel library and the disk image need not have signatures.
    # Treat a corrupt or unreadable signature differently from an absent one.
    if optional and result.returncode == 1 and result.stderr.rstrip().endswith(": code object is not signed at all"):
        return
    require(result.returncode == 0, "Unreadable code signature")
    if not optional:
        require("Signature=adhoc" in result.stderr.splitlines(), "Expected an ad hoc code signature")
    if app:
        require(not any("runtime" in line for line in result.stderr.splitlines() if line.startswith("CodeDirectory ")),
                "Ad hoc app cannot use Hardened Runtime with the bundled renderer")
    flags = ["--deep"] if app else []
    run("codesign", "--verify", "--strict", *flags, path, capture_output=True, timeout=60)


def inspect_app(app, label, version):
    contents = app / "Contents"
    files = files_below(app)
    require({path for path in files if path.startswith("Contents/MacOS/")} == {
        "Contents/MacOS/ninehundredpdf", "Contents/MacOS/900pdf-ocr",
    }, "Unexpected macOS executables")
    with (contents / "Info.plist").open("rb") as info_file:
        info = plistlib.load(info_file)
    require(info["CFBundleShortVersionString"] == info["CFBundleVersion"] == version,
            "Incorrect macOS app version")
    require(info["CFBundleIdentifier"] == "org.ninehundredlabs.ninehundredpdf"
            and info["CFBundleName"] == "900PDF" and info["CFBundlePackageType"] == "APPL"
            and info["CFBundleExecutable"] == "ninehundredpdf", "Incorrect macOS bundle identity")
    require(any("pdf" in doc.get("CFBundleTypeExtensions", [])
                and doc.get("CFBundleTypeRole") == "Editor" and doc.get("LSHandlerRank") == "Alternate"
                for doc in info.get("CFBundleDocumentTypes", [])), "Missing macOS PDF association")
    executable = contents / "MacOS" / "ninehundredpdf"
    require(os.access(executable, os.X_OK), "Missing app executable permission")
    require_binary_arch(executable, label)
    resources = contents / "Resources"
    verify_notices(resources)
    library = verify_pdfium(resources / "pdfium", label)
    require_binary_arch(library, label)
    sidecar = verify_ocr(executable, resources / "ocr", label)
    verify_macos_minimum(info, executable, library, sidecar)
    check_signature(library, optional=label == "macos-x64")
    check_signature(sidecar)
    check_signature(app, app=True)
    smoke_export(executable, label)


def detach(mount):
    # Finder or Spotlight can briefly hold the read-only volume. Never force it.
    for attempt in range(4):
        try:
            run("hdiutil", "detach", mount, capture_output=True, timeout=30)
            return
        except subprocess.CalledProcessError as error:
            if attempt == 3 or (error.returncode != 16 and b"busy" not in (error.stderr or b"").lower()):
                raise
            time.sleep(0.5 * (2 ** attempt))


def inspect_image(installer, label, version):
    run("hdiutil", "verify", installer, capture_output=True, timeout=120)
    check_signature(installer, optional=True)
    with tempfile.TemporaryDirectory(prefix="900pdf-macos-install-") as directory:
        installed = Path(directory) / "900PDF.app"
        # Do not recursively clean a mount point if detaching fails.
        mount = Path(tempfile.mkdtemp(prefix="900pdf-macos-volume-"))
        try:
            run("hdiutil", "attach", "-readonly", "-nobrowse", "-noautoopen", "-mountpoint", mount, installer,
                capture_output=True, timeout=120)
            try:
                app = mount / "900PDF.app"
                require(mount.is_mount() and list(mount.glob("*.app")) == [app] and not app.is_symlink(),
                        "Unexpected macOS disk image layout")
                check_signature(app, app=True)
                run("ditto", app, installed, capture_output=True, timeout=90)
            finally:
                detach(mount)
        finally:
            with suppress(FileNotFoundError):
                if not mount.is_mount():
                    mount.rmdir()
        # Exercise a relocated copy without the disk image available as a fallback.
        inspect_app(installed, label, version)


def verified_image():
    label = os.environ["RELEASE_TARGET"]
    triple = os.environ["TAURI_TARGET"]
    require(label in {"macos-arm64", "macos-x64"} and triple == BUILD_TARGETS[label][1],
            "Unexpected macOS target")
    require(os.environ.get("APPLE_SIGNING_IDENTITY") == "-", "Expected ad hoc signing")
    version = release_version(os.environ["RELEASE_TAG"])
    packages = list((Path("src-tauri/target") / triple / "release/bundle/dmg").glob("*.dmg"))
    require(len(packages) == 1, "Expected exactly one DMG")
    installer = packages[0]
    require(installer.name.startswith(f"900PDF_{version}_"), "Unexpected macOS installer filename")
    check_size(installer)
    digest = sha256(installer)
    inspect_image(installer, label, version)
    check_size(installer)
    require(sha256(installer) == digest, "Disk image changed during inspection")
    return installer, label, version, digest


def main():
    installer, label, _, digest = verified_image()
    print(f"Verified local {label} disk image, {installer.stat().st_size} bytes, SHA-256 {digest}")


if __name__ == "__main__":
    try:
        main()
    except Exception:
        # Native errors can contain private paths, app output or signing details.
        raise SystemExit("macOS disk image rehearsal failed.") from None
