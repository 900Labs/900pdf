#!/usr/bin/env python3
"""Verify the exact installer bytes that will be attached to a draft."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import plistlib
import re
import shutil
import stat
import subprocess
import tempfile
import tomllib

PDFIUM = Path("src-tauri/resources/pdfium")
STAGED_PDFIUM = Path(os.environ.get("PDFIUM_STAGING_DIR", "src-tauri/resources/pdfium-bundle"))
STAGED_OCR = Path("src-tauri/resources/ocr-bundle")
OCR_BINARIES = Path("src-tauri/binaries")
GCC_RUNTIME_NOTICES = {"notices/gcc-runtime-COPYRIGHT", "notices/gcc-runtime-GPL-3"}
MAX_INSTALLER = 60 * 1024 * 1024
TARGETS = {
    "linux-x64": ("linux-x86_64", "linux", "libpdfium.so", ("deb", "AppImage")),
    "windows-x64": ("windows-x86_64", "windows", "pdfium.dll", ("msi",)),
    "macos-x64": ("macos-x86_64", "macos", "libpdfium.dylib", ("dmg",)),
    "macos-arm64": ("macos-aarch64", "macos", "libpdfium.dylib", ("dmg",)),
}
BUILD_TARGETS = {
    "linux-x64": ("ubuntu-24.04", "x86_64-unknown-linux-gnu"),
    "windows-x64": ("windows-latest", "x86_64-pc-windows-msvc"),
    "macos-x64": ("macos-15-intel", "x86_64-apple-darwin"),
    "macos-arm64": ("macos-latest", "aarch64-apple-darwin"),
}
PROFILES = {
    "all": tuple(TARGETS),
    "linux-windows": ("linux-x64", "windows-x64"),
    "linux-only": ("linux-x64",),
    "windows-only": ("windows-x64",),
}


def require(condition, message):
    if not condition:
        raise ValueError(message)


def profile_labels(profile):
    require(profile in PROFILES, f"Unknown release profile: {profile!r}")
    return PROFILES[profile]


def release_matrix(profile):
    include = []
    for label in profile_labels(profile):
        runner, target = BUILD_TARGETS[label]
        include.append({"platform": runner, "target": target, "label": label, "pdfium_target": TARGETS[label][0]})
    return {"include": include}


def run(*command, **kwargs):
    return subprocess.run(command, check=True, **kwargs)


def output(*command):
    return run(*command, capture_output=True, text=True).stdout.strip()


def sha256(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def release_version(tag):
    # WiX accepts only a numeric fourth component for a prerelease or build.
    match = re.fullmatch(r"v(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)(?:[-+](0|[1-9][0-9]*))?", tag)
    require(match, "Expected vMAJOR.MINOR.PATCH with an optional numeric prerelease or build")
    for value, maximum in zip(match.groups(), (255, 255, 65535, 65535), strict=True):
        require(value is None or int(value) <= maximum, "Version exceeds Windows MSI limits")
    version = tag[1:]
    npm = json.loads(Path("package.json").read_text(encoding="utf-8"))
    npm_lock = json.loads(Path("package-lock.json").read_text(encoding="utf-8"))
    tauri = json.loads(Path("src-tauri/tauri.conf.json").read_text(encoding="utf-8"))
    cargo = tomllib.loads(Path("src-tauri/Cargo.toml").read_text(encoding="utf-8"))["package"]
    cargo_lock = tomllib.loads(Path("src-tauri/Cargo.lock").read_text(encoding="utf-8"))
    cargo_locked = [p["version"] for p in cargo_lock["package"] if p["name"] == cargo["name"] and "source" not in p]
    versions = {
        "package.json": npm["version"],
        "package-lock.json": npm_lock["version"],
        "package-lock.json root": npm_lock["packages"][""]["version"],
        "Cargo.toml": cargo["version"],
        "Cargo.lock": " ".join(cargo_locked),
        "tauri.conf.json": tauri["version"],
    }
    for source, value in versions.items():
        require(value == version, f"{source} has version {value!r} but {tag} requires {version!r}")
    return version


def files_below(root):
    require(root.is_dir() and not root.is_symlink(), f"Missing or symlinked directory: {root}")
    files = {}
    for entry in root.rglob("*"):
        mode = entry.lstat().st_mode
        if stat.S_ISREG(mode):
            files[entry.relative_to(root).as_posix()] = entry
        else:
            require(stat.S_ISDIR(mode), f"Unexpected non-regular entry: {entry}")
    return files


def verify_pdfium(root, label, *, signed=False):
    target, platform, library, _ = TARGETS[label]
    library_name = f"{target}/{library}"
    # Windows and macOS sign the archive-verified staging copy before packaging.
    expected = {library_name: (STAGED_PDFIUM if signed else PDFIUM) / library_name}
    notices = files_below(PDFIUM / "notices" / platform)
    require("LICENSE" in notices and any(name.startswith("licenses/") for name in notices), "Reference notices missing")
    expected.update({f"notices/{platform}/{name}": path for name, path in notices.items()})
    actual = files_below(root)
    require(actual.keys() == expected.keys(), f"Unexpected PDFium paths at {root}: {sorted(actual.keys() ^ expected.keys())}")
    for name in sorted(expected):
        require(sha256(actual[name]) == sha256(expected[name]), f"PDFium checksum mismatch: {name}")
    return actual[library_name]


def staged_ocr_sidecar(label):
    _, triple = BUILD_TARGETS[label]
    extension = ".exe" if label == "windows-x64" else ""
    return OCR_BINARIES / f"900pdf-ocr-{triple}{extension}"


def ocr_resource_files(root, label):
    files = files_below(root)
    models = {name for name in files if name.startswith("tessdata/")}
    notices = {name for name in files if name.startswith("notices/")}
    require(models == {"tessdata/eng.traineddata", "tessdata/pdf.ttf"} and notices
            and files.keys() == models | notices, "Missing or unexpected OCR model, font or notices")
    expected_gcc_notices = GCC_RUNTIME_NOTICES if label == "linux-x64" else set()
    require(notices & GCC_RUNTIME_NOTICES == expected_gcc_notices, "Missing or unexpected OCR GCC runtime notices")
    return files


def verify_ocr(executable, resources, label):
    expected = ocr_resource_files(STAGED_OCR, label)
    actual = files_below(resources)
    require(actual.keys() == expected.keys(), f"Unexpected OCR paths: {sorted(actual.keys() ^ expected.keys())}")
    for name in sorted(expected):
        require(sha256(actual[name]) == sha256(expected[name]), f"OCR checksum mismatch: {name}")
    sidecar = executable.with_name("900pdf-ocr.exe" if label == "windows-x64" else "900pdf-ocr")
    require(sidecar.is_file() and not sidecar.is_symlink(), "Missing regular packaged OCR executable")
    require_binary_arch(sidecar, label)
    if label != "windows-x64":
        require(os.access(sidecar, os.X_OK), "Missing packaged OCR executable permission")
    # Tauri signs the staged Windows external binary before copying it into the MSI.
    # The macOS bundler signs the nested copy after placing it inside the app.
    if label in {"linux-x64", "windows-x64"}:
        staged_sidecar = staged_ocr_sidecar(label)
        require(staged_sidecar.is_file() and not staged_sidecar.is_symlink(), "Missing regular staged OCR executable")
        require(sha256(sidecar) == sha256(staged_sidecar), "Packaged OCR executable checksum mismatch")
    return sidecar


def require_binary_arch(path, label):
    with path.open("rb") as binary:
        header = binary.read(64)
        if label == "linux-x64":
            matches = header[:6] == b"\x7fELF\x02\x01" and header[18:20] == b"\x3e\x00"
        elif label == "windows-x64":
            binary.seek(int.from_bytes(header[60:64], "little"))
            matches = header[:2] == b"MZ" and binary.read(6) == b"PE\0\0\x64\x86"
        else:
            cpu = 0x0100000C if label == "macos-arm64" else 0x01000007
            matches = header[:4] == b"\xcf\xfa\xed\xfe" and int.from_bytes(header[4:8], "little") == cpu
    require(matches, f"{path} does not match the binary architecture for {label}")


def check_size(path):
    require(path.is_file() and not path.is_symlink(), f"Missing regular installer: {path}")
    require(0 < path.stat().st_size <= MAX_INSTALLER, f"{path} is empty or over the 60 MiB budget")


def check_fingerprint(value, lengths):
    require(re.fullmatch(r"[0-9a-fA-F]+", value) and len(value) in lengths, "Missing or malformed signer fingerprint")
    return value.upper()


def gpg(*args, **kwargs):
    return run("gpg", "--no-options", "--batch", "--no-auto-key-retrieve", *args, **kwargs)


def verify_gpg(data, signature, fingerprint):
    fingerprint = check_fingerprint(fingerprint, (40, 64))
    status = gpg("--status-fd", "1", "--verify", signature, data, capture_output=True, text=True).stdout
    valid = [line.split()[2:] for line in status.splitlines() if line.startswith("[GNUPG:] VALIDSIG ")]
    # VALIDSIG provides the signing fingerprint first and the primary fingerprint last.
    invalid = ("BADSIG", "ERRSIG", "EXPSIG", "EXPKEYSIG", "REVKEYSIG", "KEYEXPIRED", "SIGEXPIRED")
    require(
        len(valid) == 1 and len(valid[0]) >= 10 and valid[0][-1] == fingerprint
        and not any(line.startswith(tuple(f"[GNUPG:] {word}" for word in invalid)) for line in status.splitlines()),
        "GPG signature is not valid for the pinned primary key",
    )


def gpg_sign(data, signature, fingerprint):
    passphrase = os.environ.get("LINUX_GPG_PASSPHRASE")
    require(passphrase, "LINUX_GPG_PASSPHRASE is required")
    gpg(
        "--yes", "--pinentry-mode", "loopback", "--passphrase-fd", "0",
        "--local-user", fingerprint, "--armor", "--detach-sign", "--output", signature, data,
        input=passphrase + "\n", text=True,
    )


def appimage_sections(path, size):
    sections = {}
    for line in output("objdump", "-h", path).splitlines():
        columns = line.split()
        if len(columns) >= 7 and columns[1] in (".sha256_sig", ".sig_key"):
            name = columns[1]
            offset, length = int(columns[5], 16), int(columns[2], 16)
            require(name not in sections and offset >= 64 and 0 < length <= 65536 and offset + length <= size,
                    f"Malformed AppImage section {name}")
            sections[name] = (offset, offset + length)
    require(sections.keys() == {".sha256_sig", ".sig_key"}, "AppImage signing sections are missing")
    first, second = sorted(sections.values())
    require(first[1] <= second[0], "AppImage signing sections overlap")
    return sections


def embedded_appimage_signature(path, scratch, fingerprint, sign):
    image = bytearray(path.read_bytes())
    require(image[:4] == b"\x7fELF" and image[8:11] == b"AI\x02", "Expected an AppImage Type 2 runtime")
    sections = appimage_sections(path, len(image))
    contents = {}
    for name, (start, end) in sections.items():
        contents[name] = bytes(image[start:end]).rstrip(b"\0")
        image[start:end] = bytes(end - start)
    digest_path = scratch / "appimage.digest"
    digest_path.write_text(hashlib.sha256(image).hexdigest(), encoding="ascii")
    signature_path = scratch / "appimage.digest.asc"
    if sign:
        require(not any(contents.values()), "AppImage signing sections must initially be empty")
        gpg_sign(digest_path, signature_path, fingerprint)
        contents[".sha256_sig"] = signature_path.read_bytes()
        contents[".sig_key"] = gpg("--armor", "--export", fingerprint, capture_output=True).stdout
        for name, (start, end) in sections.items():
            value = contents[name]
            require(0 < len(value) <= end - start, f"Signature or public key does not fit AppImage section {name}")
            image[start:start + len(value)] = value
        path.write_bytes(image)
    else:
        signature_path.write_bytes(contents[".sha256_sig"])
        public_key = gpg("--armor", "--export", fingerprint, capture_output=True).stdout
        require(public_key and contents[".sig_key"] == public_key, "Embedded AppImage public key does not match the pinned key")
        verify_gpg(digest_path, signature_path, fingerprint)


def macos_signature(path, scratch):
    expected_sha = check_fingerprint(os.environ.get("APPLE_CERTIFICATE_SHA256", ""), (64,))
    team = os.environ.get("APPLE_TEAM_ID", "")
    require(re.fullmatch(r"[A-Z0-9]{10}", team), "Missing or malformed APPLE_TEAM_ID")
    # Use Apple's Developer ID chain requirement as well as a pinned leaf certificate.
    requirement = f'anchor apple generic and certificate leaf[subject.OU] = "{team}" and certificate leaf[field.1.2.840.113635.100.6.1.13] exists'
    run("codesign", "--verify", "--deep", "--strict", "-R=" + requirement, path)
    prefix = Path(tempfile.mkdtemp(dir=scratch)) / "certificate"
    run("codesign", "--display", "--extract-certificates=" + str(prefix), path)
    require(sha256(Path(str(prefix) + "0")).upper() == expected_sha, f"Incorrect Developer ID certificate on {path}")


def verify_linux(installer, scratch, version):
    fingerprint = check_fingerprint(os.environ.get("LINUX_GPG_FINGERPRINT", ""), (40, 64))
    if installer.suffix == ".deb":
        require(output("dpkg-deb", "-f", installer, "Version") == version, "Incorrect Debian package version")
        require(output("dpkg-deb", "-f", installer, "Architecture") == "amd64", "Incorrect Debian package architecture")
        extracted = scratch / "deb"
        run("dpkg-deb", "-x", installer, extracted)
    else:
        require_binary_arch(installer, "linux-x64")
        embedded_appimage_signature(installer, scratch, fingerprint, sign=True)
        embedded_appimage_signature(installer, scratch, fingerprint, sign=False)
        # Extract the just-verified locally built runtime in an empty directory.
        run(installer, "--appimage-extract", cwd=scratch, stdout=subprocess.DEVNULL)
        extracted = scratch / "squashfs-root"
    app_path = extracted / "usr/bin/ninehundredpdf"
    require_binary_arch(app_path, "linux-x64")
    library = verify_pdfium(extracted / "usr/lib/900PDF/pdfium", "linux-x64")
    require_binary_arch(library, "linux-x64")
    verify_ocr(app_path, extracted / "usr/lib/900PDF/ocr", "linux-x64")
    signature = installer.with_suffix(installer.suffix + ".asc")
    gpg_sign(installer, signature, fingerprint)
    verify_gpg(installer, signature, fingerprint)


def verify_macos_minimum(info, executable, library, *additional_binaries):
    """Check the deployment target in the final package."""
    config = json.loads(Path("src-tauri/tauri.conf.json").read_text(encoding="utf-8"))
    minimum = config["bundle"]["macOS"]["minimumSystemVersion"]
    require(info.get("LSMinimumSystemVersion") == minimum, "Incorrect macOS app minimum")

    def components(value):
        parts = [int(component) for component in value.split(".")]
        return parts + [0] * (3 - len(parts))

    binaries = (executable, library, *additional_binaries)
    for binary in binaries:
        commands = output("xcrun", "vtool", "-show-build", binary)
        # LC_BUILD_VERSION also prints each build tool's version. Only minos is the OS.
        field = "version" if "cmd LC_VERSION_MIN_MACOSX" in commands else "minos"
        versions = re.findall(rf"^\s*{field}\s+(\d+(?:\.\d+){{0,2}})\s*$", commands, re.M)
        require(len(versions) == 1 and components(versions[0]) <= components(minimum),
                f"Missing or incompatible macOS deployment target on {binary.name}")

    # A compatible minimum alone cannot detect an invalid Mach-O link-edit layout.
    run("xcrun", "dyld_info", "-validate_only", *binaries, capture_output=True)


def verify_macos(installer, scratch, label, version):
    macos_signature(installer, scratch)
    # Tauri signs the DMG but notarizes and staples the .app. Submit the DMG too.
    credentials = [os.environ.get(name) for name in ("APPLE_ID", "APPLE_PASSWORD", "APPLE_TEAM_ID")]
    require(all(credentials), "Apple notarization credentials are required")
    notarized = json.loads(output(
        "xcrun", "notarytool", "submit", installer, "--wait", "--timeout", "30m", "--output-format", "json",
        "--apple-id", credentials[0], "--password", credentials[1], "--team-id", credentials[2],
    ))
    require(notarized.get("status") == "Accepted", f"DMG notarization rejected: {notarized.get('id')}")
    run("xcrun", "stapler", "staple", installer)
    run("xcrun", "stapler", "validate", installer)
    macos_signature(installer, scratch)
    mount = scratch / "mount"
    mount.mkdir()
    run("hdiutil", "attach", "-readonly", "-nobrowse", "-mountpoint", mount, installer)
    try:
        app = mount / "900PDF.app"
        macos_signature(app, scratch)
        run("xcrun", "stapler", "validate", app)
        with (app / "Contents/Info.plist").open("rb") as info_file:
            info = plistlib.load(info_file)
        require(info["CFBundleShortVersionString"] == info["CFBundleVersion"] == version,
                "Incorrect macOS app version")
        require(info["CFBundleIdentifier"] == "org.ninehundredlabs.ninehundredpdf", "Incorrect macOS bundle identifier")
        executable = app / "Contents/MacOS" / info["CFBundleExecutable"]
        require_binary_arch(executable, label)
        library = verify_pdfium(app / "Contents/Resources/pdfium", label, signed=True)
        require_binary_arch(library, label)
        sidecar = verify_ocr(executable, app / "Contents/Resources/ocr", label)
        verify_macos_minimum(info, executable, library, sidecar)
        macos_signature(library, scratch)
        macos_signature(sidecar, scratch)
    finally:
        run("hdiutil", "detach", mount)


def asset_names(label, version):
    result = []
    for extension in TARGETS[label][3]:
        name = f"900PDF_{version}_{label}.{extension}"
        result.append(name)
        if label == "linux-x64":
            result.append(name + ".asc")
    return sorted(result)


def verify_packages(bundle, label, tag, destination, commit):
    version = release_version(tag)
    destination = destination.resolve()
    destination.mkdir()
    for extension in TARGETS[label][3]:
        bundle_type = "appimage" if extension == "AppImage" else extension
        packages = list((bundle / bundle_type).glob("*." + extension))
        require(len(packages) == 1, f"Expected exactly one {extension} package, found {len(packages)}")
        original = packages[0]
        file_version = re.sub(r"[-+]", ".", version) if extension == "msi" else version
        require(original.name.startswith((f"900PDF_{version}_", f"900PDF_{file_version}_")),
                f"Wrong installer filename version: {original.name}")
        check_size(original)
        installer = destination / f"900PDF_{version}_{label}.{extension}"
        shutil.copy2(original, installer)
        with tempfile.TemporaryDirectory(prefix="verify-release-") as directory:
            scratch = Path(directory)
            if label == "linux-x64":
                verify_linux(installer, scratch, version)
            elif label == "windows-x64":
                run("pwsh", "-NoProfile", "-File", "scripts/release/windows.ps1", "verify", installer, scratch, version)
                app, = (scratch / "app").rglob("ninehundredpdf.exe")
                require_binary_arch(app, label)
                library = verify_pdfium(app.parent / "pdfium", label, signed=True)
                require_binary_arch(library, label)
                verify_ocr(app, app.parent / "ocr", label)
            else:
                verify_macos(installer, scratch, label, version)
        check_size(installer)
        print(f"Verified {installer.name} ({installer.stat().st_size:,} bytes)")
    names = asset_names(label, version)
    require(sorted(files_below(destination)) == names, "Unexpected verified asset inventory")
    manifest = {"commit": commit, "tag": tag, "sha256": {name: sha256(destination / name) for name in names}}
    (destination / "verified.json").write_text(json.dumps(manifest), encoding="utf-8")


def collect_assets(downloads, destination, tag, commit, *, profile="all"):
    labels = profile_labels(profile)
    version = release_version(tag)
    # download-artifact v8 flattens a single match, even with a pattern.
    # Only a one-platform profile may put its manifest at the download root.
    entries = {entry.name for entry in downloads.iterdir()}
    flat = len(labels) == 1 and "verified.json" in entries
    if flat:
        expected_entries = set(asset_names(labels[0], version)) | {"verified.json"}
    else:
        expected_entries = {f"verified-{label}" for label in labels}
    require(entries == expected_entries, "Incomplete or unexpected platform set")
    assets = {}
    for label in labels:
        directory = downloads if flat else downloads / f"verified-{label}"
        names = asset_names(label, version)
        expected = set(names) | {"verified.json"}
        require(files_below(directory).keys() == expected, f"Wrong downloaded asset set for {label}")
        manifest = json.loads((directory / "verified.json").read_text(encoding="utf-8"))
        require(manifest["commit"] == commit and manifest["tag"] == tag, f"Stale verification for {label}")
        actual = {name: sha256(directory / name) for name in names}
        require(actual == manifest["sha256"], f"Checksum mismatch after transfer for {label}")
        for name in names:
            if not name.endswith(".asc"):
                check_size(directory / name)
            assets[name] = (directory / name, actual[name])
    destination.mkdir()
    for name, (source, digest) in sorted(assets.items()):
        shutil.copyfile(source, destination / name)
        require(sha256(destination / name) == digest, f"Checksum mismatch after copying {name}")
    (destination / "checksums.txt").write_text(
        "".join(f"{digest}  {name}\n" for name, (_, digest) in sorted(assets.items())),
        encoding="ascii",
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    version = commands.add_parser("version")
    version.add_argument("tag")
    matrix = commands.add_parser("matrix")
    matrix.add_argument("profile", choices=PROFILES)
    staged = commands.add_parser("staged-pdfium")
    staged.add_argument("label", choices=TARGETS)
    install = commands.add_parser("verify")
    install.add_argument("bundle", type=Path)
    install.add_argument("label", choices=TARGETS)
    install.add_argument("tag")
    install.add_argument("destination", type=Path)
    install.add_argument("commit")
    collect = commands.add_parser("collect")
    collect.add_argument("downloads", type=Path)
    collect.add_argument("destination", type=Path)
    collect.add_argument("tag")
    collect.add_argument("commit")
    collect.add_argument("--profile", choices=PROFILES, default="all")
    args = parser.parse_args()
    try:
        if args.command == "version":
            print(release_version(args.tag))
        elif args.command == "matrix":
            print(json.dumps(release_matrix(args.profile), separators=(",", ":")))
        elif args.command == "staged-pdfium":
            require_binary_arch(verify_pdfium(STAGED_PDFIUM, args.label), args.label)
        elif args.command == "verify":
            verify_packages(args.bundle, args.label, args.tag, args.destination, args.commit)
        else:
            collect_assets(args.downloads, args.destination, args.tag, args.commit, profile=args.profile)
    except subprocess.CalledProcessError as error:
        # Commands such as notarytool may contain secrets in their arguments.
        parser.exit(1, f"Release check failed: {error.cmd[0]} exited with code {error.returncode}\n")
    except (OSError, ValueError, KeyError) as error:
        parser.exit(1, f"Release check failed: {error}\n")


if __name__ == "__main__":
    main()
