import os
from pathlib import Path
import tempfile
import unittest
from unittest import mock
import json
import shutil
import subprocess
import sys

import verify


class ReleaseGateTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.directory = Path(directory.name)

    def test_release_version_rejects_mismatch_and_invalid_tags(self):
        versions = json.loads(Path("package.json").read_text(encoding="utf-8"))
        self.assertEqual(verify.release_version("v" + versions["version"]), versions["version"])
        for tag in ("v9.0.0", "v01.0.0", "v256.0.0", "v1.0.0-rc.1", "nightly"):
            with self.subTest(tag=tag), self.assertRaises(ValueError):
                verify.release_version(tag)

    def test_pdfium_requires_exact_file_set_and_bytes(self):
        expected = self.directory / "upstream"
        actual = self.directory / "extracted"
        for root in (expected, actual):
            (root / "linux-x86_64").mkdir(parents=True)
            (root / "linux-x86_64/libpdfium.so").write_bytes(b"synthetic pdfium library")
            (root / "notices/linux/licenses").mkdir(parents=True)
            (root / "notices/linux/LICENSE").write_text("synthetic license", encoding="ascii")
            (root / "notices/linux/licenses/example").write_text("synthetic notice", encoding="ascii")
        with mock.patch.object(verify, "PDFIUM", expected):
            verify.verify_pdfium(actual, "linux-x64")
            library = actual / "linux-x86_64/libpdfium.so"
            original = library.read_bytes()
            library.write_bytes(b"changed")
            with self.assertRaisesRegex(ValueError, "checksum mismatch"):
                verify.verify_pdfium(actual, "linux-x64")
            library.write_bytes(original)
            unexpected = actual / "pdfium.dll"
            unexpected.touch()
            with self.assertRaisesRegex(ValueError, "Unexpected PDFium paths"):
                verify.verify_pdfium(actual, "linux-x64")
            unexpected.unlink()
            (actual / "notices/linux/licenses/example").unlink()
            with self.assertRaisesRegex(ValueError, "Unexpected PDFium paths"):
                verify.verify_pdfium(actual, "linux-x64")

    def test_draft_requires_all_unchanged_files_from_same_commit_and_tag(self):
        version = json.loads(Path("package.json").read_text(encoding="utf-8"))["version"]
        tag, commit = "v" + version, "1" * 40
        downloads = self.directory / "downloads"
        for label in verify.TARGETS:
            platform = downloads / f"verified-{label}"
            platform.mkdir(parents=True)
            checksums = {}
            for name in verify.asset_names(label, version):
                path = platform / name
                path.write_bytes(b"synthetic verified asset")
                checksums[name] = verify.sha256(path)
            (platform / "verified.json").write_text(
                json.dumps({"commit": commit, "tag": tag, "sha256": checksums}),
                encoding="utf-8",
            )
        destination = self.directory / "draft"
        verify.collect_assets(downloads, destination, tag, commit)
        checksums = (destination / "checksums.txt").read_text(encoding="ascii").splitlines()
        self.assertEqual(len(checksums), 7)
        self.assertFalse((destination / "verified.json").exists())
        with self.assertRaisesRegex(ValueError, "Stale verification"):
            verify.collect_assets(downloads, self.directory / "stale", tag, "2" * 40)
        mac = downloads / "verified-macos-x64"
        path = next(mac.glob("*.dmg"))
        before = path.read_bytes()
        path.write_bytes(b"changed")
        with self.assertRaisesRegex(ValueError, "Checksum mismatch"):
            verify.collect_assets(downloads, self.directory / "changed", tag, commit)
        path.write_bytes(before)
        path.unlink()
        with self.assertRaisesRegex(ValueError, "Wrong downloaded asset set"):
            verify.collect_assets(downloads, self.directory / "missing", tag, commit)

    def test_size_ceiling(self):
        path = self.directory / "oversized.dmg"
        with path.open("wb") as stream:
            stream.truncate(verify.MAX_INSTALLER + 1)
        with self.assertRaisesRegex(ValueError, "over the 60 MiB"):
            verify.check_size(path)
        with path.open("r+b") as stream:
            stream.truncate(verify.MAX_INSTALLER)
        verify.check_size(path)


@unittest.skipUnless(shutil.which("gpg"), "requires GnuPG")
class LinuxSigningTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.directory = Path(directory.name)
        home = self.directory / "gnupg"
        home.mkdir(mode=0o700)
        env = mock.patch.dict(os.environ, {"GNUPGHOME": str(home), "LINUX_GPG_PASSPHRASE": "fixture-only"})
        env.start()
        self.addCleanup(env.stop)
        self.addCleanup(subprocess.run, ["gpgconf", "--kill", "gpg-agent"], check=True)
        for name in ("Release", "Other"):
            verify.gpg(
                "--pinentry-mode", "loopback", "--passphrase", "fixture-only",
                "--quick-gen-key", f"{name} <{name.lower()}@example.invalid>", "ed25519", "sign", "1d",
                capture_output=True,
            )
        self.fingerprints = {}
        for role in ("Release", "Other"):
            records = verify.gpg("--with-colons", "--list-secret-keys", role, capture_output=True, text=True).stdout
            self.fingerprints[role] = next(record.split(":")[9] for record in records.splitlines() if record.startswith("fpr:"))

    def test_detached_signature_rejects_wrong_signer_and_modified_bytes(self):
        artifact = self.directory / "fixture.deb"
        signature = self.directory / "fixture.deb.asc"
        artifact.write_bytes(b"synthetic package")
        verify.gpg_sign(artifact, signature, self.fingerprints["Release"])
        verify.verify_gpg(artifact, signature, self.fingerprints["Release"])
        with self.assertRaisesRegex(ValueError, "pinned primary key"):
            verify.verify_gpg(artifact, signature, self.fingerprints["Other"])
        artifact.write_bytes(b"changed package")
        with self.assertRaises(subprocess.CalledProcessError):
            verify.verify_gpg(artifact, signature, self.fingerprints["Release"])

    @unittest.skipUnless(sys.platform.startswith("linux") and shutil.which("objcopy"), "requires Linux binutils")
    def test_embedded_signature_covers_type2_image_and_rejects_tampering(self):
        section = self.directory / "placeholder"
        section.write_bytes(bytes(1024))
        artifact = self.directory / "fixture.AppImage"
        subprocess.run(
            ["objcopy", "--add-section", f".sha256_sig={section}", "--add-section", f".sig_key={section}",
             "/usr/bin/true", artifact],
            check=True,
        )
        with artifact.open("r+b") as stream:
            stream.seek(8)
            stream.write(b"AI\x02")
        with artifact.open("ab") as stream:
            stream.write(b"synthetic filesystem bytes")
        verify.embedded_appimage_signature(artifact, self.directory, self.fingerprints["Release"], sign=True)
        verify.embedded_appimage_signature(artifact, self.directory, self.fingerprints["Release"], sign=False)
        with self.assertRaisesRegex(ValueError, "pinned key"):
            verify.embedded_appimage_signature(artifact, self.directory, self.fingerprints["Other"], sign=False)
        with artifact.open("r+b") as stream:
            stream.seek(-1, os.SEEK_END)
            stream.write(b"!")
        with self.assertRaises(subprocess.CalledProcessError):
            verify.embedded_appimage_signature(artifact, self.directory, self.fingerprints["Release"], sign=False)


if __name__ == "__main__":
    unittest.main()
