#!/usr/bin/env python3
"""Check v1.0.0 installer delivery without asserting publisher identity."""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import stat
import tempfile

import verify
from verify import require


TAG = "v1.0.0"
LABELS = verify.profile_labels("all")
MANIFEST = "verified.json"
CHECKSUMS = "checksums.txt"


def installer_names(label):
    require(label in LABELS, "Unknown installer platform")
    return {name for name in verify.asset_names(label, TAG[1:]) if not name.endswith(".asc")}


def check_build(tag, commit):
    require(tag == TAG, "Expected the v1.0.0 release tag")
    require(re.fullmatch(r"[a-f0-9]{40}", commit), "Expected a full commit SHA")
    try:
        verify.release_version(tag)
    except (ValueError, KeyError, TypeError):
        raise ValueError("Project versions do not match the release tag") from None


def entry_info(path):
    info = path.lstat()
    require(not getattr(info, "st_file_attributes", 0) & stat.FILE_ATTRIBUTE_REPARSE_POINT,
            "Linked release entries are forbidden")
    return info


def check_inventory(directory, names):
    require(stat.S_ISDIR(entry_info(directory).st_mode), "Expected a regular directory")
    require({p.name for p in directory.iterdir()} == set(names), "Missing or unexpected release entries")


def file_size(path):
    info = entry_info(path)
    require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1, "Expected a regular, unlinked file")
    return info.st_size


def hash_installers(directory, names):
    digests = {}
    for name in sorted(names):
        path = directory / name
        require(0 < file_size(path) <= verify.MAX_INSTALLER, f"{name} is empty or over 60 MiB")
        digests[name] = verify.sha256(path)
    return digests


def manifest(label, commit, digests):
    data = {"tag": TAG, "commit": commit, "label": label, "sha256": digests}
    return json.dumps(data, sort_keys=True).encode("ascii")


def checksums(digests):
    return "".join(f"{digest}  {name}\n" for name, digest in sorted(digests.items())).encode("ascii")


def check_contents(path, expected):
    # Compare canonical bytes, rejecting duplicate fields and oversized inputs before parsing.
    require(file_size(path) == len(expected) and path.read_bytes() == expected,
            f"Missing or mismatched {path.name}")


def record(directory, label, tag, commit):
    """Run after native checks on the final staged installers."""
    check_build(tag, commit)
    names = installer_names(label)
    check_inventory(directory, names)
    digests = hash_installers(directory, names)
    with (directory / MANIFEST).open("xb") as stream:
        stream.write(manifest(label, commit, digests))


def collect(downloads, destination, tag, commit):
    check_build(tag, commit)
    # This release always requires four artifacts. A flat download is incomplete.
    check_inventory(downloads, {f"unsigned-{label}" for label in LABELS})
    require(not os.path.lexists(destination) and not destination.resolve().is_relative_to(downloads.resolve()),
            "Use a new output directory outside the downloads")
    assets = {}
    for label in LABELS:
        directory = downloads / f"unsigned-{label}"
        names = installer_names(label)
        check_inventory(directory, names | {MANIFEST})
        digests = hash_installers(directory, names)
        check_contents(directory / MANIFEST, manifest(label, commit, digests))
        assets.update({name: (directory / name, digest) for name, digest in digests.items()})

    with tempfile.TemporaryDirectory(dir=destination.parent) as scratch:
        staging = Path(scratch) / "release"
        staging.mkdir()
        for name, (source, _) in assets.items():
            shutil.copyfile(source, staging / name)
        check_inventory(staging, assets)
        copied = hash_installers(staging, assets)
        require(copied == {name: digest for name, (_, digest) in assets.items()}, "Installer changed during copy")
        (staging / CHECKSUMS).write_bytes(checksums(copied))
        staging.rename(destination)


def verify_download(directory, tag):
    require(tag == TAG, "Expected the v1.0.0 release tag")
    names = {name for label in LABELS for name in installer_names(label)}
    check_inventory(directory, names | {CHECKSUMS})
    check_contents(directory / CHECKSUMS, checksums(hash_installers(directory, names)))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    for command in ("record", "collect", "verify"):
        sub = commands.add_parser(command)
        sub.add_argument("directory", type=Path)
        if command == "record":
            sub.add_argument("label")
        if command == "collect":
            sub.add_argument("destination", type=Path)
        sub.add_argument("tag")
        if command != "verify":
            sub.add_argument("commit")
    args = parser.parse_args()
    try:
        if args.command == "record":
            record(args.directory, args.label, args.tag, args.commit)
        elif args.command == "collect":
            collect(args.directory, args.destination, args.tag, args.commit)
        else:
            verify_download(args.directory, args.tag)
    except ValueError as error:
        parser.exit(1, f"Installer validation failed: {error}\n")
    except OSError:
        parser.exit(1, "Cannot access release files\n")


if __name__ == "__main__":
    main()
