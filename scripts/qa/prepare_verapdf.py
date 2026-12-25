#!/usr/bin/env python3
"""Install the pinned standalone validator separately from the desktop app."""

import argparse
import hashlib
from pathlib import Path
import os
import sys
import time
import urllib.error
import urllib.request


NAME = "cli-1.30.4.jar"
URL = f"https://repo.maven.apache.org/maven2/org/verapdf/apps/cli/1.30.4/{NAME}"
SHA256 = "f00c4d2a18dd3af7e9450bc9ac6688726fc4acf1a9d97d52e3e992021e84f93e"
SIZE = 16_057_024
APP_ID = "org.ninehundredlabs.ninehundredpdf"


def validators():
    if sys.platform == "win32":
        root = Path(os.environ["APPDATA"])
    elif sys.platform == "darwin":
        root = Path.home() / "Library" / "Application Support"
    else:
        root = Path(os.getenv("XDG_DATA_HOME") or Path.home() / ".local" / "share")
    if not root.is_absolute():
        raise ValueError("Invalid application data directory")
    return root / APP_ID / "validators"


def download():
    for attempt in range(4):
        try:
            with urllib.request.urlopen(URL, timeout=60) as response:
                return response.read(SIZE + 1)
        except urllib.error.HTTPError as error:
            if error.code not in (429, 500, 502, 503, 504) or attempt == 3:
                raise
        except (urllib.error.URLError, TimeoutError, ConnectionError):
            if attempt == 3:
                raise
        time.sleep(2**attempt)


def read_file(source):
    if source.is_symlink() or not source.is_file():
        raise ValueError("Expected a regular validator file")
    with source.open("rb") as stream:
        return stream.read(SIZE + 1)


def install(directory, source=None):
    target = directory / NAME
    existing = target.is_symlink() or target.exists()
    if existing:
        data = read_file(target)
    else:
        data = read_file(source) if source else download()
    if len(data) != SIZE or hashlib.sha256(data).hexdigest() != SHA256:
        raise ValueError("Unexpected validator contents")
    if not existing:
        directory.mkdir(mode=0o700, parents=True, exist_ok=True)
        with target.open("xb") as stream:
            stream.write(data)
    return target


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    destination = parser.add_mutually_exclusive_group(required=True)
    destination.add_argument("--install", action="store_true", help="use the app data directory")
    destination.add_argument("--output-dir", type=Path, help="use an isolated directory for tests")
    parser.add_argument("--from-file", type=Path, help="use an existing JAR without downloading")
    args = parser.parse_args()
    try:
        install(validators() if args.install else args.output_dir, args.from_file)
    except (OSError, KeyError, ValueError):
        sys.exit("Could not verify or install veraPDF. Check the source, destination and checksum.")
    print("Verified veraPDF CLI 1.30.4 is ready.")


if __name__ == "__main__":
    main()
