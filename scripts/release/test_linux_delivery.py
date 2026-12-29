import hashlib
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

import check_linux_delivery as delivery
import verify


class LinuxDeliveryTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.version = json.loads(Path("package.json").read_text(encoding="utf-8"))["version"]
        self.tag, self.commit = "v" + self.version, "1" * 40
        self.verified = self.root / "verified"
        self.collected = self.root / "collected"
        self.verified.mkdir()
        self.names = verify.asset_names("linux-x64", self.version)
        digests = {}
        for name in self.names:
            asset = self.verified / name
            asset.write_bytes(f"Synthetic bytes for {name}".encode("ascii"))
            digests[name] = verify.sha256(asset)
        self.manifest = {"tag": self.tag, "commit": self.commit, "sha256": digests}
        self.manifest_path = self.verified / "verified.json"
        self.manifest_path.write_text(json.dumps(self.manifest), encoding="utf-8")
        self.pin = delivery.manifest_pin(self.verified, self.tag, self.commit)
        self.checksums = self.collected / "checksums.txt"
        verify.collect_assets(self.verified, self.collected, self.tag, self.commit, profile="linux-only")

    def test_real_collector_and_guest_cli_accept_flat_and_nested_downloads(self):
        nested = self.root / "nested"
        nested.mkdir()
        for layout, downloads in (("flat", self.verified), ("nested", nested)):
            with self.subTest(layout=layout):
                if layout == "nested":
                    self.verified.rename(nested / "verified-linux-x64")
                output = self.root / f"collected-{layout}"
                subprocess.run([sys.executable, "-B", "scripts/release/verify.py", "collect", downloads, output,
                                self.tag, self.commit, "--profile", "linux-only"], check=True)
                self.assertEqual(verify.sha256(output / "checksums.txt"), self.pin)
                result = self.check_cli(output, self.version, self.pin)
                self.assertEqual(result.returncode, 0, result.stderr)

    def check_cli(self, directory, version, pin):
        return subprocess.run([sys.executable, "-I", "-B", "scripts/release/check_linux_delivery.py",
                               directory, version, pin], capture_output=True, text=True)

    def test_changed_packages_and_signatures_fail_even_with_rewritten_checksums(self):
        original = self.checksums.read_bytes()
        for name in self.names:
            with self.subTest(asset=name):
                asset = self.collected / name
                before = asset.read_bytes()
                old_digest = verify.sha256(asset)
                asset.write_bytes(before + b"changed")
                with self.assertRaisesRegex(ValueError, "bytes"):
                    delivery.check_delivery(self.collected, self.version, self.pin)
                self.checksums.write_bytes(original.replace(old_digest.encode(), verify.sha256(asset).encode()))
                with self.assertRaisesRegex(ValueError, "manifest"):
                    delivery.check_delivery(self.collected, self.version, self.pin)
                asset.write_bytes(before)
                self.checksums.write_bytes(original)

    def test_checksum_bytes_must_be_canonical_even_with_matching_pin(self):
        original = self.checksums.read_bytes()
        lines = original.splitlines(keepends=True)
        for malformed in (original.rstrip(), original.replace(b"\n", b"\r\n"), original.replace(b"  ", b" "),
                          b"".join(reversed(lines)), original + lines[0], b"".join(lines[1:]),
                          original.replace(b"  900PDF", b"  ../900PDF")):
            with self.subTest(checksums=malformed):
                self.checksums.write_bytes(malformed)
                pin = hashlib.sha256(malformed).hexdigest()
                with self.assertRaisesRegex(ValueError, "format"):
                    delivery.check_delivery(self.collected, self.version, pin)

    def test_extra_missing_or_empty_files_and_nonregular_entries_fail(self):
        extra = self.collected / "verified.json"
        extra.write_bytes(b"unexpected")
        self.refused()
        extra.unlink()
        for name in [*self.names, "checksums.txt"]:
            with self.subTest(asset=name):
                path = self.collected / name
                original = path.read_bytes()
                path.unlink()
                self.refused()
                path.mkdir()
                self.refused()
                path.rmdir()
                path.touch()
                self.refused()
                path.write_bytes(original)

    def test_links_are_rejected_even_with_matching_bytes(self):
        alias = self.root / "alias"
        alias.symlink_to(self.collected, target_is_directory=True)
        with self.assertRaises(ValueError):
            delivery.check_delivery(alias, self.version, self.pin)
        for name in [*self.names, "checksums.txt"]:
            with self.subTest(asset=name):
                path = self.collected / name
                external = path.rename(self.root / name)
                path.symlink_to(external)
                self.refused()
                path.unlink()
                path.hardlink_to(external)
                self.refused()
                path.unlink()
                external.rename(path)

    def refused(self):
        with self.assertRaises(ValueError):
            delivery.check_delivery(self.collected, self.version, self.pin)

    def test_wrong_version_or_pin_fails_in_guest_cli(self):
        for version, pin in ((self.version + "0", self.pin), (self.tag, self.pin), ("../1.0.0", self.pin),
                             (self.version, "0" * 64), (self.version, self.pin + "\n")):
            with self.subTest(version=version, pin=pin):
                result = self.check_cli(self.collected, version, pin)
                self.assertEqual(result.returncode, 1)
                self.assertIn("Linux delivery check failed", result.stderr)

    def test_duplicate_manifest_fields_are_rejected(self):
        manifest = self.manifest_path.read_text(encoding="utf-8")
        self.manifest_path.write_text('{"tag": "stale", ' + manifest[1:], encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "Duplicate"):
            delivery.manifest_pin(self.verified, self.tag, self.commit)

    def test_pin_requires_exact_manifest_identity_and_inventory(self):
        hashes = self.manifest["sha256"]
        for change in ({"tag": self.tag + "0"}, {"commit": "2" * 40}, {"extra": True},
                       {"sha256": {}}, {"sha256": {**hashes, "unexpected": "0" * 64}},
                       {"sha256": {**hashes, self.names[0]: "not a digest"}}):
            with self.subTest(change=change):
                self.manifest_path.write_text(json.dumps({**self.manifest, **change}), encoding="utf-8")
                with self.assertRaises(ValueError):
                    delivery.manifest_pin(self.verified, self.tag, self.commit)
