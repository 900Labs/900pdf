#!/usr/bin/env python3
"""Install the optional, pinned dependencies for offline PDF signature checks."""

import argparse
from pathlib import Path
import sys

from validator_files import publish, validators, verified


VERSION = "1.87"
JARS = {
    "bcprov-jdk18on": (7_337_657, "12d2d3dd82a9ec15e92ec7c7943ee64f6097c6dc12c07e984f1693b77565b9aa"),
    "bcpkix-jdk18on": (1_381_169, "a44be2660d72ed88673372b8cc2d53a25a5aaf27122fb803ed93f07147536aa1"),
    "bcutil-jdk18on": (804_361, "af46dd381553fdc466cd0c18f8bf2144c7dbcb7337eee3e16cab15e96613ddf0"),
}


def install(directory, source=None):
    pending = []
    for artifact, (size, digest) in JARS.items():
        name = f"{artifact}-{VERSION}.jar"
        url = f"https://repo.maven.apache.org/maven2/org/bouncycastle/{artifact}/{VERSION}/{name}"
        path = source / name if source is not None else None
        pending.append(verified(directory, name, size, digest, url, path))
    # Verify the full set before publishing any file.
    for target, data in pending:
        publish(target, data)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    destination = parser.add_mutually_exclusive_group(required=True)
    destination.add_argument("--install", action="store_true", help="use the app data directory")
    destination.add_argument("--output-dir", type=Path, help="use an isolated directory for tests")
    parser.add_argument("--from-dir", type=Path, help="use existing JARs without downloading")
    args = parser.parse_args()
    try:
        install(validators() if args.install else args.output_dir, args.from_dir)
    except (OSError, KeyError, ValueError):
        sys.exit("Could not verify or install the signature checker. Check the files and destination.")
    print(f"Verified Bouncy Castle {VERSION} libraries are ready.")


if __name__ == "__main__":
    main()
