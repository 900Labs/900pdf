#!/usr/bin/env python3
"""Check unsigned Linux packages and stage the same bytes after the offline tests."""
import argparse
import configparser
import hashlib
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

import build_privacy
from appimage import unsigned_runtime
from check_linux_delivery import check_delivery, checksum_list, require_inventory, unsigned_names
from notices import verify_notices
from verify import (
    check_size, output, release_version, require, require_binary_arch, run, sha256, verify_ocr, verify_pdfium,
)

LABEL = "linux-x64"


def check_debian(installer, version):
    # Exclude embedded signatures and any extra ar members.
    members = output("ar", "t", installer).splitlines()
    require(len(members) == 3 and members[0] == "debian-binary"
            and re.fullmatch(r"control\.tar(?:\.(?:gz|xz|zst))?", members[1])
            and re.fullmatch(r"data\.tar(?:\.(?:gz|xz|zst|bz2|lzma))?", members[2]),
            "Expected an unsigned Debian archive")
    for field, expected in (("Package", "900pdf"), ("Version", version), ("Architecture", "amd64")):
        require(output("dpkg-deb", "-f", installer, field) == expected, f"Unexpected Debian {field}")


def check_payload(root, *, image):
    executable = root / "usr/bin/ninehundredpdf"
    require(executable.is_file() and not executable.is_symlink() and os.access(executable, os.X_OK),
            "Missing executable Linux viewer")
    require_binary_arch(executable, LABEL)
    build_privacy.check(executable.read_bytes(), build_privacy.roots())
    desktops = list((root / "usr/share/applications").glob("*.desktop"))
    require(len(desktops) == 1 and not desktops[0].is_symlink(), "Expected one Linux desktop entry")
    desktop = configparser.ConfigParser(interpolation=None)
    desktop.optionxform = str
    try:
        desktop.read_string(desktops[0].read_text(encoding="utf-8"))
        entry = desktop["Desktop Entry"]
        require(entry["Type"] == "Application" and entry["Name"] == "900PDF"
                and "application/pdf" in entry["MimeType"].split(";")
                and entry["Exec"] in {"ninehundredpdf %F", "/usr/bin/ninehundredpdf %F",
                                      '"ninehundredpdf" %F', '"/usr/bin/ninehundredpdf" %F'},
                "Incorrect Linux PDF file association")
    except (configparser.Error, KeyError):
        raise ValueError("Invalid Linux desktop entry") from None
    if image:
        require((root / "AppRun").samefile(executable) and (root / "900PDF.desktop").samefile(desktops[0]),
                "Incorrect AppImage launcher")
    else:
        notice = root / "usr/share/doc/900pdf/tauri-gstreamer-plugin.txt"
        require(sha256(notice) == sha256(Path("src-tauri/linux") / notice.name), "Wrong plugin notice")
    resources = root / "usr/lib/900PDF"
    require_binary_arch(verify_pdfium(resources / "pdfium", LABEL), LABEL)
    verify_ocr(executable, resources / "ocr", LABEL)
    verify_notices(resources)


def verify_installer(installer, version):
    with tempfile.TemporaryDirectory(dir=installer.parent.parent) as temp:
        scratch = Path(temp)
        if installer.suffix == ".deb":
            check_debian(installer, version)
            run("dpkg-deb", "-x", installer, scratch)
            check_payload(scratch, image=False)
        else:
            # Also check that the runtime's two reserved signature sections are empty.
            unsigned_runtime(installer)
            run(installer.resolve(), "--appimage-extract", cwd=scratch, stdout=subprocess.DEVNULL)
            check_payload(scratch / "squashfs-root", image=True)


def prepare(bundle, collected, tag):
    version = release_version(tag)
    collected.mkdir()
    digests = {}
    for name in unsigned_names(version):
        installer = collected / name
        directory = bundle / installer.suffix[1:].lower()
        candidates = list(directory.glob("*" + installer.suffix))
        require(len(candidates) == 1 and not directory.is_symlink(), "Expected one installer of each format")
        require(not any(item.suffix in {".asc", ".sig", ".gpg"} for item in directory.iterdir()),
                "Unexpected signature beside an unsigned installer")
        original, = candidates
        require(original.name.startswith(f"900PDF_{version}_"), "Wrong Linux installer version")
        check_size(original)
        digest = sha256(original)
        shutil.copyfile(original, installer)
        installer.chmod(0o755 if installer.suffix == ".AppImage" else 0o644)
        require(sha256(installer) == digest, "Installer changed during collection")
        verify_installer(installer, version)
        digests[name] = digest

    checksums = checksum_list(digests)
    pin = hashlib.sha256(checksums).hexdigest()
    (collected / "checksums.txt").write_bytes(checksums)
    check_delivery(collected, version, pin, unsigned=True)
    return pin


def stage(collected, tag, pin, destination):
    version = release_version(tag)
    require(not destination.exists() and not destination.is_symlink(), "Staging destination already exists")
    check_delivery(collected, version, pin, unsigned=True)
    names = unsigned_names(version)
    # Publish both files together. Never include the scratch checksum list or probe inputs.
    with tempfile.TemporaryDirectory(dir=destination.parent) as temp:
        ready = Path(temp) / "ready"
        ready.mkdir()
        for name in names:
            installer = ready / name
            shutil.copyfile(collected / name, installer)
            installer.chmod(0o755 if installer.suffix == ".AppImage" else 0o644)
        require_inventory(ready, names)
        checksums = checksum_list({name: sha256(ready / name) for name in names})
        require(hashlib.sha256(checksums).hexdigest() == pin, "Staged bytes differ from tested installers")
        ready.rename(destination)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    prepare_command = commands.add_parser("prepare")
    prepare_command.add_argument("bundle", type=Path)
    prepare_command.add_argument("collected", type=Path)
    prepare_command.add_argument("tag")
    stage_command = commands.add_parser("stage")
    stage_command.add_argument("collected", type=Path)
    stage_command.add_argument("tag")
    stage_command.add_argument("pin")
    stage_command.add_argument("destination", type=Path)
    args = parser.parse_args()
    try:
        if args.command == "prepare":
            print(prepare(args.bundle, args.collected, args.tag))
        else:
            stage(args.collected, args.tag, args.pin, args.destination)
    except subprocess.CalledProcessError as error:
        parser.exit(1, f"Unsigned Linux {args.command} failed a package tool check (exit {error.returncode}).\n")
    except (OSError, ValueError, KeyError):
        parser.exit(1, f"Unsigned Linux {args.command} failed package or inventory validation.\n")


if __name__ == "__main__":
    main()
