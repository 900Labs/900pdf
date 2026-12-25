"""Stage the host OCR helper and verified data for a Tauri release build."""

from __future__ import annotations

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import subprocess
import sys
import tempfile

import data
from build import SOURCES


ROOT = Path(__file__).resolve().parents[2]
NATIVE = ROOT / "src-tauri"
STAGE = NATIVE / "resources/ocr-bundle"
BIN = NATIVE / "binaries"
RECEIPT = BIN / "ocr-stage.json"


def host_target():
    info = subprocess.check_output(["rustc", "-vV"], text=True)
    return next(row.removeprefix("host: ") for row in info.splitlines() if row.startswith("host: "))


def check_target(target, host):
    """The C++ build is native. Never label a host binary as a different target."""
    if target != host or target not in (
        "aarch64-apple-darwin", "x86_64-apple-darwin", "x86_64-pc-windows-msvc",
        "x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu",
    ):
        raise ValueError("Build the OCR helper on a matching supported target")
    return ".exe" if target.endswith("-msvc") else ""


def reject_links(root, directory):
    for part in directory.relative_to(root).parts:
        root = root / part
        if root.is_symlink() or (hasattr(root, "is_junction") and root.is_junction()):
            raise ValueError("OCR staging must not use links")


def resource_names():
    expected = {entry[0] for entry in data.FILES} | {
        "notices/" + name for _, _, notices in SOURCES.values() for name in notices.values()
    }
    if os.environ.get("OCR_LINUX_BASELINE") == "1":
        expected.update(("notices/gcc-runtime-COPYRIGHT", "notices/gcc-runtime-GPL-3"))
    return expected


def check_contents(resources):
    expected = resource_names()
    for path in resources.rglob("*"):
        reject_links(resources, path)
        name = path.relative_to(resources).as_posix()
        if path.is_dir() and name in ("tessdata", "notices"):
            continue
        if name not in expected or not path.is_file():
            raise ValueError(f"Unexpected OCR resource: {name}")


def fingerprint(executable, resources):
    if executable.is_symlink() or not executable.is_file() or not os.access(executable, os.X_OK):
        raise ValueError("Missing or invalid OCR executable")
    check_contents(resources)
    files = {"engine": executable}
    for name in resource_names():
        path = resources / name
        if not path.is_file() or not path.stat().st_size:
            raise ValueError(f"Missing OCR resource: {name}")
        files[name] = path
    result = {name: hashlib.sha256(path.read_bytes()).hexdigest() for name, path in files.items()}
    for name, _, expected in data.FILES:
        if result[name] != expected:
            raise ValueError(f"OCR resource does not match the pinned input: {name}")
    return result


def build(destination, extension):
    scripts = ROOT / "scripts/ocr"
    cache = os.environ.get("OCR_ARCHIVES")
    if os.environ.get("OCR_LINUX_BASELINE") == "1":
        if platform.system() != "Linux" or host_target() != "x86_64-unknown-linux-gnu":
            raise ValueError("The Ubuntu baseline build requires Linux x64")
        command = ["bash", scripts / "linux.sh", destination]
        if cache:
            command.append(Path(cache).resolve())
    else:
        command = [sys.executable, "-B", scripts / "build.py", "--output", destination]
        if cache:
            command.extend(["--archives", Path(cache).resolve()])
    subprocess.run(command, cwd=ROOT, check=True)
    cached_data = os.environ.get("OCR_DATA_CACHE")
    data.acquire(destination, Path(cached_data) if cached_data else None)
    helper = destination / ("900pdf-ocr" + extension)
    reject_links(destination, helper)
    helper.chmod(0o755)
    for folder in ("tessdata", "notices"):
        path = destination / folder
        reject_links(destination, path)
        path.chmod(0o755)
        for file in path.rglob("*"):
            reject_links(destination, file)
            file.chmod(0o755 if file.is_dir() else 0o644)
    env = {**os.environ, "TESSDATA_PREFIX": str(destination / "tessdata")}
    result = subprocess.run([helper, "--list-langs"], check=True, env=env, text=True,
                            capture_output=True, timeout=15)
    if "eng" not in result.stdout.splitlines():
        raise ValueError("OCR helper did not list bundled English")
    return helper


def prepare(target, verify):
    host = host_target()
    target = target or host
    extension = check_target(target, host)
    executable = BIN / ("900pdf-ocr-" + target + extension)
    for path in (STAGE, executable, RECEIPT):
        reject_links(NATIVE, path)
    if verify:
        receipt = json.loads(RECEIPT.read_text(encoding="utf-8"))
        if receipt != {"target": target, "files": fingerprint(executable, STAGE)}:
            raise ValueError("OCR staging changed since the last build")
        return

    check_contents(STAGE)
    STAGE.parent.mkdir(exist_ok=True)
    BIN.mkdir(exist_ok=True)
    RECEIPT.unlink(missing_ok=True)
    with tempfile.TemporaryDirectory(dir=NATIVE, prefix="ocr-stage-") as name:
        work = Path(name)
        helper = build(work, extension)
        resources = work / "package"
        resources.mkdir()
        for folder in ("tessdata", "notices"):
            (work / folder).rename(resources / folder)
        receipt = {"target": target, "files": fingerprint(helper, resources)}
        if STAGE.exists():
            check_contents(STAGE)
            for filename in resource_names():
                (STAGE / filename).unlink(missing_ok=True)
            for name in ("tessdata", "notices"):
                if (STAGE / name).exists():
                    (STAGE / name).rmdir()
            STAGE.rmdir()
        resources.rename(STAGE)
        helper.replace(executable)
        RECEIPT.write_text(json.dumps(receipt, sort_keys=True), encoding="utf-8")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target")
    parser.add_argument("--verify", action="store_true")
    args = parser.parse_args()
    prepare(args.target, args.verify)
