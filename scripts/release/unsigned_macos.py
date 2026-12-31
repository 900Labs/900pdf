#!/usr/bin/env python3
"""Stage a tested ad hoc macOS disk image without asserting publisher identity."""

import os
from pathlib import Path
import shutil
import tempfile

from rehearse_macos import verified_image
from unsigned_assets import TAG
from verify import check_size, require, sha256


def main():
    require(os.environ["RELEASE_TAG"] == TAG, "Unexpected release tag")
    destination = Path("staged")
    require(not os.path.lexists(destination), "Expected a fresh macOS staging directory")
    installer, label, version, digest = verified_image()
    with tempfile.TemporaryDirectory(dir=destination.parent) as directory:
        staging = Path(directory) / "verified"
        staging.mkdir()
        copy = staging / f"900PDF_{version}_{label}.dmg"
        shutil.copyfile(installer, copy)
        check_size(copy)
        require(sha256(copy) == digest, "Disk image changed during staging")
        staging.rename(destination)
    print(f"Staged verified {label} disk image, SHA-256 {digest}")


if __name__ == "__main__":
    try:
        main()
    except Exception:
        raise SystemExit("macOS disk image inspection or staging failed.") from None
