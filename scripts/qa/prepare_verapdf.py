#!/usr/bin/env python3
"""Install the pinned standalone validator separately from the desktop app."""

import argparse
from pathlib import Path
import sys

from validator_files import publish, validators, verified


NAME = "cli-1.30.4.jar"
URL = f"https://repo.maven.apache.org/maven2/org/verapdf/apps/cli/1.30.4/{NAME}"
SHA256 = "f00c4d2a18dd3af7e9450bc9ac6688726fc4acf1a9d97d52e3e992021e84f93e"
SIZE = 16_057_024


def install(directory, source=None):
    target, data = verified(directory, NAME, SIZE, SHA256, URL, source)
    publish(target, data)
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
