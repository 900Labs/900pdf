"""Remap Rust source paths and refuse runner directories in the release executable."""
import argparse
import os
from pathlib import Path
import sys


def roots():
    paths = [(Path.home(), "home"), (Path.cwd(), "source")]
    for name in ("CARGO_HOME", "RUSTUP_HOME", "RUNNER_TEMP", "GITHUB_WORKSPACE"):
        if os.environ.get(name):
            paths.append((Path(os.environ[name]), name.lower()))
    result = {}
    for path, label in paths:
        for directory in (path.absolute(), path.resolve()):
            if directory == directory.parent:
                raise ValueError("Unexpected build directory")
            for value in (str(directory), directory.as_posix()):
                if any(c in value for c in "\r\n\x1f"):
                    raise ValueError("Invalid build directory")
                result[value] = label
    return result


def configure():
    # Cargo separates arguments with the unit separator. Rust uses the last matching prefix.
    flags = [f"--remap-path-prefix={path}={label}" for path, label in
             sorted(roots().items(), key=lambda item: len(item[0]))]
    if sys.platform == "darwin":
        # Omit the Apple linker debug map, which can record absolute object
        # paths even with Rust remapping. Keep post-link stripping disabled.
        flags.append("-Clink-arg=-Wl,-S")
    if os.environ.get("CARGO_ENCODED_RUSTFLAGS") or os.environ.get("RUSTFLAGS"):
        raise ValueError("Unexpected compiler flags on the release runner")
    with Path(os.environ["GITHUB_ENV"]).open("a", encoding="utf-8") as env:
        env.write("CARGO_ENCODED_RUSTFLAGS=" + "\x1f".join(flags) + "\n")


def check(data, prefixes):
    folded = data.lower()
    for prefix in prefixes:
        for spelling in (prefix, prefix.replace("\\", "\\\\")):
            for encoding in ("utf-8", "utf-16le"):
                if spelling.encode(encoding).lower() in folded:
                    raise ValueError("Build directory found in release executable")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("command", choices=["configure", "check"])
    args = parser.parse_args()
    if args.command == "configure":
        configure()
    else:
        suffix = ".exe" if os.name == "nt" else ""
        executable = Path("src-tauri/target") / os.environ["TAURI_TARGET"] / "release" / ("ninehundredpdf" + suffix)
        helper = Path("src-tauri/binaries") / ("900pdf-ocr-" + os.environ["TAURI_TARGET"] + suffix)
        for name, path in (("viewer", executable), ("OCR helper", helper)):
            try:
                check(path.read_bytes(), roots())
            except ValueError as error:
                raise ValueError(f"{name} failed the build directory check") from error
        print("Viewer and OCR helper passed the build directory check.")


if __name__ == "__main__":
    try:
        main()
    except ValueError as error:
        sys.exit(str(error))
    except (OSError, KeyError):
        sys.exit("Could not check the release build environment.")
