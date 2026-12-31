#!/usr/bin/env python3
"""Verify a flat Linux delivery against an independently supplied checksum-list digest."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import stat


def asset_names(version):
    # The offline guest has neither the source tree nor the release toolchain.
    small = r"(0|[1-9][0-9]{0,2})"
    large = r"(0|[1-9][0-9]{0,4})"
    match = re.fullmatch(rf"{small}\.{small}\.{large}(?:[-+]{large})?", version)
    if not match or any(value and int(value) > limit
                        for value, limit in zip(match.groups(), (255, 255, 65535, 65535))):
        raise ValueError("Invalid Linux delivery version")
    return [f"900PDF_{version}_linux-x64.{ext}" for ext in ("AppImage", "AppImage.asc", "deb", "deb.asc")]


def require_inventory(directory, names):
    if not stat.S_ISDIR(directory.lstat().st_mode) or {p.name for p in directory.iterdir()} != set(names):
        raise ValueError("Expected the exact flat Linux inventory")
    for name in names:
        metadata = (directory / name).lstat()
        if not stat.S_ISREG(metadata.st_mode) or metadata.st_nlink != 1 or not metadata.st_size:
            raise ValueError("Expected nonempty regular files without links")


def checksum_list(digests):
    return "".join(f"{digests[name]}  {name}\n" for name in sorted(digests)).encode("ascii")


def unique_fields(pairs):
    result = dict(pairs)
    if len(result) != len(pairs):
        raise ValueError("Duplicate verification field")
    return result


def manifest_pin(verified, tag, commit):
    """Derive the pin from the verified manifest before collection or guest transfer."""
    if not tag.startswith("v") or not re.fullmatch(r"[a-f0-9]{40}", commit):
        raise ValueError("Invalid release identity")
    names = asset_names(tag[1:])
    require_inventory(verified, [*names, "verified.json"])
    manifest = json.loads((verified / "verified.json").read_bytes(), object_pairs_hook=unique_fields)
    if (not isinstance(manifest, dict) or manifest.keys() != {"tag", "commit", "sha256"}
            or manifest["tag"] != tag or manifest["commit"] != commit):
        raise ValueError("Unexpected Linux verification identity")
    digests = manifest["sha256"]
    if (not isinstance(digests, dict) or digests.keys() != set(names)
            or not all(isinstance(d, str) and re.fullmatch(r"[a-f0-9]{64}", d) for d in digests.values())):
        raise ValueError("Unexpected Linux verification digests")
    return hashlib.sha256(checksum_list(digests)).hexdigest()


def sha256(path):
    # Ubuntu 22.04 ships Python 3.10, before hashlib.file_digest.
    digest = hashlib.sha256()
    with path.open("rb") as stream:
        while block := stream.read(1024 * 1024):
            digest.update(block)
    return digest.hexdigest()


def unsigned_names(version):
    return [name for name in asset_names(version) if not name.endswith(".asc")]


def check_delivery(directory, version, pin, *, unsigned=False):
    # The caller explicitly selects the unsigned inventory. Never infer it from missing signatures.
    names = unsigned_names(version) if unsigned else asset_names(version)
    require_inventory(directory, [*names, "checksums.txt"])
    checksums = directory / "checksums.txt"
    if not re.fullmatch(r"[a-f0-9]{64}", pin) or sha256(checksums) != pin:
        raise ValueError("Linux checksum list differs from the verified manifest")
    expected = checksum_list({name: sha256(directory / name) for name in names})
    with checksums.open("rb") as stream:
        if stream.read(len(expected) + 1) != expected:
            raise ValueError("Linux bytes or checksum format changed")


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("directory", type=Path)
    parser.add_argument("version")
    parser.add_argument("checksums_sha256")
    parser.add_argument("--unsigned", action="store_true")
    args = parser.parse_args()
    try:
        check_delivery(args.directory, args.version, args.checksums_sha256, unsigned=args.unsigned)
    except ValueError as error:
        parser.exit(1, f"Linux delivery check failed: {error}\n")
    except OSError:
        parser.exit(1, "Could not read the Linux delivery files.\n")
    if args.unsigned:
        print(f"Verified both unsigned Linux {args.version} packages against checksums.txt.")
    else:
        print(f"Verified both Linux {args.version} packages and both detached signature files against checksums.txt.")


if __name__ == "__main__":
    main()
