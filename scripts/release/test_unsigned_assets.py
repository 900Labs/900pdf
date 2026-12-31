"""Synthetic fixtures for the four-platform release without publisher credentials."""
import contextlib
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

import unsigned_assets as assets


SCRIPT = Path(__file__).with_name("unsigned_assets.py").resolve()
TAG = "v1.0.0"
COMMIT = "a" * 40
DEB = "900PDF_1.0.0_linux-x64.deb"
FILES = {
    "linux-x64": [DEB, "900PDF_1.0.0_linux-x64.AppImage"],
    "windows-x64": ["900PDF_1.0.0_windows-x64.msi"],
    "macos-x64": ["900PDF_1.0.0_macos-x64.dmg"],
    "macos-arm64": ["900PDF_1.0.0_macos-arm64.dmg"],
}


class UnsignedAssetTests(unittest.TestCase):
    def setUp(self):
        # Keep the v1.0.0 fixture independent of later repository version bumps.
        self.enterContext(contextlib.chdir(self.enterContext(tempfile.TemporaryDirectory())))
        Path("src-tauri").mkdir()
        version = {"version": "1.0.0"}
        Path("package.json").write_text(json.dumps(version))
        Path("package-lock.json").write_text(json.dumps({**version, "packages": {"": version}}))
        Path("src-tauri/tauri.conf.json").write_text(json.dumps(version))
        package = 'name = "fixture"\nversion = "1.0.0"\n'
        Path("src-tauri/Cargo.toml").write_text("[package]\n" + package)
        Path("src-tauri/Cargo.lock").write_text("[[package]]\n" + package)
        self.downloads = Path("downloads")
        self.output = Path("release")
        self.linux = self.downloads / "unsigned-linux-x64"
        for label, names in FILES.items():
            directory = self.downloads / f"unsigned-{label}"
            directory.mkdir(parents=True)
            for name in names:
                (directory / name).write_bytes(name.encode("ascii"))

    def record_all(self):
        for label in FILES:
            assets.record(self.downloads / f"unsigned-{label}", label, TAG, COMMIT)

    def collect(self):
        assets.collect(self.downloads, self.output, TAG, COMMIT)

    def reject_collection(self):
        with self.assertRaises(ValueError):
            self.collect()
        self.assertFalse(self.output.exists())

    def cli(self, *args):
        return subprocess.run([sys.executable, "-B", SCRIPT, *args], capture_output=True, text=True)

    def test_round_trip_cli_has_exactly_five_installers_and_sorted_checksums(self):
        names = sorted(name for files in FILES.values() for name in files)
        for label in FILES:
            result = self.cli("record", self.downloads / f"unsigned-{label}", label, TAG, COMMIT)
            self.assertEqual(result.returncode, 0, result.stderr)
        result = self.cli("collect", self.downloads, self.output, TAG, COMMIT)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual({p.name for p in self.output.iterdir()}, set(names) | {"checksums.txt"})
        expected = b""
        for name in names:
            content = name.encode("ascii")
            self.assertEqual((self.output / name).read_bytes(), content)
            expected += hashlib.sha256(content).hexdigest().encode("ascii") + b"  " + content + b"\n"
        self.assertEqual((self.output / "checksums.txt").read_bytes(), expected)
        result = self.cli("verify", self.output, TAG)
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_record_rejects_wrong_label_tag_commit_and_project_version(self):
        for label, tag, commit in [
            ("linux", TAG, COMMIT), ("windows-x64", TAG, COMMIT),
            ("linux-x64", "v1.0.1", COMMIT), ("linux-x64", TAG, "abcdef0"),
            ("linux-x64", TAG, "x" * 40),
        ]:
            with self.subTest(label=label, tag=tag, commit=commit), self.assertRaises(ValueError):
                assets.record(self.linux, label, tag, commit)
        Path("package.json").write_text('{"version":"1.0.1"}')
        with self.assertRaisesRegex(ValueError, "versions"):
            assets.record(self.linux, "linux-x64", TAG, COMMIT)
        self.assertFalse((self.linux / "verified.json").exists())

    def test_record_requires_only_expected_files_and_refuses_a_second_manifest(self):
        for entry in ("verified.json", DEB + ".asc", ".hidden"):
            extra = self.linux / entry
            extra.write_bytes(b"existing")
            with self.subTest(entry=entry), self.assertRaises(ValueError):
                assets.record(self.linux, "linux-x64", TAG, COMMIT)
            self.assertEqual(extra.read_bytes(), b"existing")
            extra.unlink()
        (self.linux / DEB).unlink()
        with self.assertRaises(ValueError):
            assets.record(self.linux, "linux-x64", TAG, COMMIT)

    def test_size_cap_is_inclusive_and_empty_files_fail(self):
        limit = 60 * 1024 * 1024
        with (self.linux / DEB).open("wb") as stream:
            for size in (0, limit + 1):
                stream.truncate(size)
                with self.subTest(size=size), self.assertRaisesRegex(ValueError, "60 MiB"):
                    assets.record(self.linux, "linux-x64", TAG, COMMIT)
            stream.truncate(limit)
        assets.record(self.linux, "linux-x64", TAG, COMMIT)

    def test_rejects_hardlinked_installer(self):
        Path("alias").hardlink_to(self.linux / DEB)
        with self.assertRaises(ValueError):
            self.record_all()

    @unittest.skipIf(os.name == "nt", "Creating symbolic links may require elevation")
    def test_rejects_links_even_when_target_contents_are_correct(self):
        self.record_all()
        for path in [self.downloads, self.linux, self.linux / DEB, self.linux / "verified.json"]:
            with self.subTest(path=path):
                original = path.rename("original")
                path.symlink_to(original.absolute(), target_is_directory=original.is_dir())
                self.reject_collection()
                path.unlink()
                original.rename(path)

    def test_flat_single_artifact_and_incomplete_nested_downloads_fail(self):
        self.record_all()
        with self.assertRaises(ValueError):
            assets.collect(self.linux, self.output, TAG, COMMIT)
        extra = self.downloads / "unsigned-extra"
        extra.mkdir()
        self.reject_collection()
        extra.rmdir()
        self.linux.rename("missing")
        self.reject_collection()

    def test_rejects_stale_extra_duplicate_or_missing_manifest_data(self):
        self.record_all()
        path = self.linux / "verified.json"
        original = path.read_bytes()
        manifest = json.loads(original)
        for change in [
            {"tag": "v1.0.1"}, {"commit": "b" * 40}, {"label": "macos-x64"},
            {"extra": True}, {"sha256": {}}, {"sha256": {**manifest["sha256"], "extra": "0" * 64}},
        ]:
            with self.subTest(change=change):
                path.write_bytes(json.dumps({**manifest, **change}, sort_keys=True).encode("ascii"))
                self.reject_collection()
        path.write_bytes(b'{"tag":"v1.0.0",' + original[1:])
        self.reject_collection()
        path.unlink()
        self.reject_collection()

    def test_rejects_changed_installers_and_unexpected_subdirectories(self):
        self.record_all()
        extra = self.linux / "empty"
        extra.mkdir()
        self.reject_collection()
        extra.rmdir()
        (self.linux / DEB).write_bytes(b"changed")
        self.reject_collection()
        (self.linux / DEB).unlink()
        self.reject_collection()

    def test_failed_copy_does_not_expose_a_partial_release(self):
        self.record_all()
        copyfile = shutil.copyfile

        def corrupt(source, destination):
            copyfile(source, destination)
            if source.name == DEB:
                destination.write_bytes(b"changed")

        with mock.patch.object(shutil, "copyfile", side_effect=corrupt):
            self.reject_collection()

    def test_existing_destination_is_untouched(self):
        self.record_all()
        self.output.mkdir()
        existing = self.output / DEB
        existing.write_bytes(b"existing")
        with self.assertRaises(ValueError):
            self.collect()
        self.assertEqual(existing.read_bytes(), b"existing")

    def test_release_requires_exact_checksums_inventory_tag_and_bytes(self):
        self.record_all()
        self.collect()
        with self.assertRaises(ValueError):
            assets.verify_download(self.output, "v1.0.1")
        path = self.output / "checksums.txt"
        original = path.read_bytes()
        lines = original.splitlines(keepends=True)
        for content in [b"".join(lines[1:]), original + lines[0], b"".join(reversed(lines)),
                        original.replace(b"  ", b" "), original.upper()]:
            path.write_bytes(content)
            with self.assertRaises(ValueError):
                assets.verify_download(self.output, TAG)
        path.write_bytes(original)
        (self.output / "verified.json").touch()
        with self.assertRaises(ValueError):
            assets.verify_download(self.output, TAG)
        (self.output / "verified.json").unlink()
        (self.output / DEB).write_bytes(b"changed")
        with self.assertRaises(ValueError):
            assets.verify_download(self.output, TAG)

    def test_failure_does_not_print_input_paths_or_unexpected_names(self):
        extra = self.linux / "unexpected-entry"
        extra.touch()
        for path in [self.linux.absolute(), Path("absent").absolute()]:
            result = self.cli("record", path, "linux-x64", TAG, COMMIT)
            self.assertNotEqual(result.returncode, 0)
            self.assertNotIn(str(path), result.stdout + result.stderr)
            self.assertNotIn(extra.name, result.stdout + result.stderr)


if __name__ == "__main__":
    unittest.main()
