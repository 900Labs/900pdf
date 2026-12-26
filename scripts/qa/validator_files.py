"""Shared file checks for optional local validators."""

import hashlib
import os
from pathlib import Path
import sys
import tempfile
import time
import urllib.error
import urllib.request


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


def download(url, size):
    for attempt in range(4):
        try:
            with urllib.request.urlopen(url, timeout=60) as response:
                return response.read(size + 1)
        except urllib.error.HTTPError as error:
            if error.code not in (429, 500, 502, 503, 504) or attempt == 3:
                raise
        except (urllib.error.URLError, TimeoutError, ConnectionError):
            if attempt == 3:
                raise
        time.sleep(2**attempt)


def read_file(source, size):
    if source.is_symlink() or not source.is_file():
        raise ValueError("Expected a regular validator file")
    with source.open("rb") as stream:
        return stream.read(size + 1)


def verified(directory, name, size, digest, url, source=None):
    target = directory / name
    existing = target.is_symlink() or target.exists()
    if existing:
        data = read_file(target, size)
    elif source is not None:
        data = read_file(source, size)
    else:
        data = download(url, size)
    if len(data) != size or hashlib.sha256(data).hexdigest() != digest:
        raise ValueError("Unexpected validator contents")
    return target, None if existing else data


def publish(target, data):
    if data is None:
        return
    target.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
    # Publish a complete file without replacing a concurrent installation.
    with tempfile.TemporaryDirectory(dir=target.parent) as stage:
        ready = Path(stage) / target.name
        with ready.open("xb") as stream:
            stream.write(data)
        os.link(ready, target)
