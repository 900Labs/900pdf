import json
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

import check_linux_delivery as delivery
from notices import stage_notices
import unsigned_linux as linux
import verify


VERSION = json.loads(Path("package.json").read_text(encoding="utf-8"))["version"]
TAG = "v" + VERSION


class UnsignedLinuxTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.bundle = self.root / "bundle"
        self.collected = self.root / "collected"
        self.staged = self.root / "staged"
        self.names = [f"900PDF_{VERSION}_linux-x64.{ext}" for ext in ("AppImage", "deb")]
        for ext in ("deb", "AppImage"):
            folder = self.bundle / ext.lower()
            folder.mkdir(parents=True)
            (folder / f"900PDF_{VERSION}_amd64.{ext}").write_bytes(f"synthetic {ext}".encode())

    def prepare(self):
        with patch.object(linux, "verify_installer") as inspect:
            pin = linux.prepare(self.bundle, self.collected, TAG)
            self.assertCountEqual([call.args for call in inspect.call_args_list],
                                  [(self.collected / name, VERSION) for name in self.names])
        return pin

    def test_cli_errors_do_not_expose_input_paths(self):
        missing = self.root / "private-fixture-location"
        result = subprocess.run([sys.executable, "-B", "scripts/release/unsigned_linux.py", "stage",
                                 missing, TAG, "0" * 64, self.staged], capture_output=True, text=True)
        self.assertEqual(result.returncode, 1)
        self.assertIn("Unsigned Linux stage failed", result.stderr)
        self.assertNotIn(missing.name, result.stderr)
        self.assertFalse(self.staged.exists())

    def test_only_the_tested_installers_reach_staging(self):
        pin = self.prepare()
        self.assertFalse(self.staged.exists())
        for original in self.bundle.glob("*/*"):
            original.write_bytes(b"later build")
        linux.stage(self.collected, TAG, pin, self.staged)
        delivery.require_inventory(self.staged, self.names)
        for name in self.names:
            self.assertEqual((self.staged / name).read_bytes(), b"synthetic " + Path(name).suffix[1:].encode())
        self.assertTrue((self.staged / self.names[0]).stat().st_mode & 0o100)
        with self.assertRaisesRegex(ValueError, "already exists"):
            linux.stage(self.collected, TAG, pin, self.staged)

    def test_unsigned_inventory_is_never_an_implicit_fallback(self):
        pin = self.prepare()
        cli = [sys.executable, "-B", "scripts/release/check_linux_delivery.py", self.collected, VERSION, pin]
        self.assertEqual(subprocess.run(cli, capture_output=True).returncode, 1)
        self.assertEqual(subprocess.run([*cli, "--unsigned"], capture_output=True).returncode, 0)
        for name in self.names:
            (self.collected / (name + ".asc")).write_bytes(b"unexpected")
        with self.assertRaisesRegex(ValueError, "inventory"):
            linux.stage(self.collected, TAG, pin, self.staged)
        self.assertFalse(self.staged.exists())

    def test_changed_bytes_and_rewritten_checksums_do_not_reach_staging(self):
        pin = self.prepare()
        (self.collected / self.names[0]).write_bytes(b"changed")
        with self.assertRaises(ValueError):
            linux.stage(self.collected, TAG, pin, self.staged)
        digests = {name: verify.sha256(self.collected / name) for name in self.names}
        (self.collected / "checksums.txt").write_bytes(delivery.checksum_list(digests))
        with self.assertRaises(ValueError):
            linux.stage(self.collected, TAG, pin, self.staged)
        self.assertFalse(self.staged.exists())

    def test_corruption_while_copying_leaves_no_partial_downloads(self):
        pin = self.prepare()
        with patch.object(linux.shutil, "copyfile", side_effect=lambda _, path: path.write_bytes(b"changed")):
            with self.assertRaisesRegex(ValueError, "differ"):
                linux.stage(self.collected, TAG, pin, self.staged)
        self.assertFalse(self.staged.exists())

    def test_rejects_signed_appimage_and_detached_files_before_smoke(self):
        image, = (self.bundle / "appimage").iterdir()
        with patch.object(linux, "unsigned_runtime", side_effect=ValueError("signed image")):
            with self.assertRaisesRegex(ValueError, "signed image"):
                linux.prepare(self.bundle, self.collected, TAG)
        image.with_suffix(".AppImage.asc").write_bytes(b"unexpected")
        with self.assertRaisesRegex(ValueError, "signature"):
            linux.prepare(self.bundle, self.root / "unexpected", TAG)

    def test_debian_archive_rejects_signatures_wrong_versions_and_wrong_architecture(self):
        archive = "debian-binary\ncontrol.tar.gz\ndata.tar.gz"
        with patch.object(linux, "output", side_effect=[archive, "900pdf", VERSION, "amd64"]):
            linux.check_debian(Path("fixture.deb"), VERSION)
        for records in ([archive + "\n_gpgorigin"], [archive, "other"],
                        [archive, "900pdf", VERSION + "0"], [archive, "900pdf", VERSION, "arm64"]):
            with self.subTest(records=records), patch.object(linux, "output", side_effect=records):
                with self.assertRaises(ValueError):
                    linux.check_debian(Path("fixture.deb"), VERSION)

    def test_extracted_payload_checks_architecture_resources_and_build_privacy(self):
        root = self.root / "extracted"
        viewer = root / "usr/bin/ninehundredpdf"
        viewer.parent.mkdir(parents=True)
        elf = bytearray(64)
        elf[:6], elf[18:20] = b"\x7fELF\x02\x01", b"\x3e\x00"
        viewer.write_bytes(elf)
        viewer.chmod(0o755)
        desktop = root / "usr/share/applications/900PDF.desktop"
        desktop.parent.mkdir(parents=True)
        entry = "[Desktop Entry]\nType=Application\nName=900PDF\nMimeType=application/pdf;\nExec=ninehundredpdf %F\n"
        desktop.write_text(entry)
        (root / "AppRun").symlink_to(viewer)
        (root / "900PDF.desktop").symlink_to(desktop)
        plugin = root / "usr/share/doc/900pdf/tauri-gstreamer-plugin.txt"
        plugin.parent.mkdir(parents=True)
        shutil.copyfile(Path("src-tauri/linux") / plugin.name, plugin)
        resources = root / "usr/lib/900PDF"
        stage_notices(resources)
        with patch.object(linux, "verify_pdfium", return_value=viewer) as renderer, \
                patch.object(linux, "verify_ocr") as ocr, \
                patch.object(linux.build_privacy, "roots", return_value=["synthetic build marker"]):
            for image in (True, False):
                linux.check_payload(root, image=image)
                renderer.assert_called_with(resources / "pdfium", "linux-x64")
                ocr.assert_called_with(viewer, resources / "ocr", "linux-x64")
            for invalid in (entry.replace("ninehundredpdf", "wrong-app"), entry + "Exec=wrong-app %F\n"):
                desktop.write_text(invalid)
                with self.assertRaises(ValueError):
                    linux.check_payload(root, image=True)
            desktop.write_text(entry)
            viewer.write_bytes(elf + b"synthetic build marker")
            with self.assertRaisesRegex(ValueError, "Build directory"):
                linux.check_payload(root, image=True)
            viewer.write_bytes(elf)
            (resources / "licenses/NOTICE").unlink()
            with self.assertRaisesRegex(ValueError, "notices"):
                linux.check_payload(root, image=False)
            viewer.write_bytes(b"wrong architecture")
            with self.assertRaisesRegex(ValueError, "architecture"):
                linux.check_payload(root, image=True)
