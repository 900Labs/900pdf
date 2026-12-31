from contextlib import chdir
import os
from pathlib import Path
import plistlib
import shutil
import subprocess
import tempfile
import unittest
from unittest.mock import patch

from notices import stage_notices
import rehearse_macos as mac
import unsigned_macos
import verify


class MacInstallerTests(unittest.TestCase):
    def setUp(self):
        self.enterContext(chdir(self.enterContext(tempfile.TemporaryDirectory())))
        self.enterContext(patch.dict(os.environ, {
            "RELEASE_TARGET": "macos-arm64", "TAURI_TARGET": "aarch64-apple-darwin",
            "RELEASE_TAG": "v1.0.0", "APPLE_SIGNING_IDENTITY": "-",
        }))
        self.enterContext(patch.object(mac, "release_version", return_value="1.0.0"))
        self.image = Path("src-tauri/target/aarch64-apple-darwin/release/bundle/dmg/900PDF_1.0.0_aarch64.dmg")
        self.image.parent.mkdir(parents=True)
        self.image.write_bytes(b"synthetic disk image")

    def test_only_inspected_bytes_reach_staging(self):
        with patch.object(mac, "inspect_image") as inspect:
            unsigned_macos.main()
            inspect.assert_called_once_with(self.image, "macos-arm64", "1.0.0")
        destination = Path("staged/900PDF_1.0.0_macos-arm64.dmg")
        self.assertEqual(list(destination.parent.iterdir()), [destination])
        self.assertEqual(destination.read_bytes(), self.image.read_bytes())
        with self.assertRaises(ValueError):
            unsigned_macos.main()

    def test_refuse_wrong_target_identity_and_version_before_inspection(self):
        for key, value in (("TAURI_TARGET", "x86_64-apple-darwin"), ("RELEASE_TARGET", "windows-x64"),
                           ("APPLE_SIGNING_IDENTITY", ""), ("RELEASE_TAG", "v2.0.0")):
            with self.subTest(key=key), patch.dict(os.environ, {key: value}), patch.object(mac, "inspect_image") as inspect:
                with self.assertRaises(ValueError):
                    unsigned_macos.main()
                inspect.assert_not_called()
        self.assertFalse(Path("staged").exists())

    def test_no_staging_after_failed_inspection_or_changed_bytes(self):
        for problem in ("failed", "modified", "copied"):
            def inspect(image, *_):
                if problem == "failed":
                    raise ValueError("Failed packaged export")
                if problem == "modified":
                    image.write_bytes(b"changed")
            with self.subTest(problem=problem), patch.object(mac, "inspect_image", side_effect=inspect), \
                    patch.object(shutil, "copyfile", side_effect=lambda _, target: target.write_bytes(b"corrupt")) as copy:
                with self.assertRaises(ValueError):
                    unsigned_macos.main()
                self.assertEqual(copy.call_count, int(problem == "copied"))
                self.assertFalse(Path("staged").exists())

    def test_signature_must_be_valid_and_ad_hoc(self):
        with patch.object(mac.subprocess, "run") as display, patch.object(mac, "run") as verify_command:
            display.return_value = subprocess.CompletedProcess([], 0, stderr="Signature=adhoc\n")
            mac.check_signature(self.image, app=True)
            verify_command.assert_called_once_with(
                "codesign", "--verify", "--strict", "--deep", self.image, capture_output=True, timeout=60)
            display.return_value = subprocess.CompletedProcess([], 0, stderr="Authority=another signer")
            with self.assertRaises(ValueError):
                mac.check_signature(self.image)
            display.return_value = subprocess.CompletedProcess([], 0, stderr="Signature=adhoc\nCodeDirectory (runtime)")
            with self.assertRaises(ValueError):
                mac.check_signature(self.image, app=True)
            display.return_value = subprocess.CompletedProcess([], 1, stderr="DMG: code object is not signed at all\n")
            mac.check_signature(self.image, optional=True)
            with self.assertRaises(ValueError):
                mac.check_signature(self.image)
            display.return_value = subprocess.CompletedProcess([], 1, stderr="invalid signature")
            with self.assertRaises(ValueError):
                mac.check_signature(self.image, optional=True)

    def test_only_transient_busy_detach_is_retried(self):
        busy = subprocess.CalledProcessError(1, "hdiutil", stderr=b"Resource busy")
        with patch.object(mac.time, "sleep"), patch.object(mac, "run") as run:
            run.side_effect = [busy, None]
            mac.detach(Path("volume"))
            self.assertEqual(run.call_count, 2)
            run.reset_mock()
            run.side_effect = busy
            with self.assertRaises(subprocess.CalledProcessError):
                mac.detach(Path("volume"))
            self.assertEqual(run.call_count, 4)
            run.reset_mock()
            run.side_effect = subprocess.CalledProcessError(1, "hdiutil", stderr=b"invalid command")
            with self.assertRaises(subprocess.CalledProcessError):
                mac.detach(Path("volume"))
            self.assertEqual(run.call_count, 1)

    def test_relocation_ejects_the_disk_before_launch_and_after_copy_errors(self):
        for fail_copy in (False, True):
            events = []

            def command(*args, **kwargs):
                if args[:2] == ("hdiutil", "attach"):
                    self.assertIn("-readonly", args)
                    (args[-2] / "900PDF.app").mkdir()
                elif args[0] == "ditto":
                    events.append("copy")
                    if fail_copy:
                        raise OSError("copy failed")
                    args[-1].mkdir()

            def detach(mount):
                events.append("detach")
                (mount / "900PDF.app").rmdir()

            with self.subTest(fail_copy=fail_copy), patch.object(mac, "run", side_effect=command), \
                    patch.object(mac, "check_signature"), patch.object(mac, "detach", side_effect=detach), \
                    patch.object(Path, "is_mount", side_effect=[True, False]), \
                    patch.object(mac, "inspect_app", side_effect=lambda *_: events.append("check")):
                if fail_copy:
                    with self.assertRaises(OSError):
                        mac.inspect_image(self.image, "macos-arm64", "1.0.0")
                    self.assertEqual(events, ["copy", "detach"])
                else:
                    mac.inspect_image(self.image, "macos-arm64", "1.0.0")
                    self.assertEqual(events, ["copy", "detach", "check"])

    def test_relocated_app_must_pass_payload_and_export_checks(self):
        app = Path("900PDF.app")
        contents = app / "Contents"
        resources = contents / "Resources"
        executable = contents / "MacOS/ninehundredpdf"
        sidecar = executable.with_name("900pdf-ocr")
        executable.parent.mkdir(parents=True)
        info = {
            "CFBundleShortVersionString": "1.0.0", "CFBundleVersion": "1.0.0",
            "CFBundleIdentifier": "org.ninehundredlabs.ninehundredpdf", "CFBundleName": "900PDF",
            "CFBundlePackageType": "APPL", "CFBundleExecutable": "ninehundredpdf",
            "CFBundleDocumentTypes": [{"CFBundleTypeExtensions": ["pdf"], "CFBundleTypeRole": "Editor",
                                       "LSHandlerRank": "Alternate"}],
        }
        plist = contents / "Info.plist"
        plist.write_bytes(plistlib.dumps(info))
        arm64 = bytes.fromhex("cffaedfe0c000001")
        for binary in (executable, sidecar):
            binary.write_bytes(arm64)
            binary.chmod(0o755)
        library = Path("macos-aarch64/libpdfium.dylib")
        for name in (library, "notices/macos/LICENSE", "notices/macos/licenses/notice"):
            path = verify.PDFIUM / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(arm64 if name == library else b"notice")
        shutil.copytree(verify.PDFIUM, resources / "pdfium")
        for name in ("tessdata/eng.traineddata", "tessdata/pdf.ttf", "notices/LICENSE"):
            path = verify.STAGED_OCR / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(b"synthetic resource")
        shutil.copytree(verify.STAGED_OCR, resources / "ocr")
        stage_notices(resources)

        with patch.object(mac, "verify_macos_minimum") as minimum, patch.object(mac, "check_signature") as signature, \
                patch.object(mac, "smoke_export") as smoke:
            mac.inspect_app(app, "macos-arm64", "1.0.0")
            minimum.assert_called_once_with(info, executable, resources / "pdfium" / library, sidecar)
            self.assertEqual([call.args[0] for call in signature.call_args_list],
                             [resources / "pdfium" / library, sidecar, app])
            smoke.assert_called_once_with(executable, "macos-arm64")
            for file in (sidecar, resources / "pdfium" / library, resources / "ocr/tessdata/eng.traineddata",
                         resources / "licenses/NOTICE", executable):
                with self.subTest(file=file.name):
                    original = file.read_bytes()
                    file.write_bytes(b"changed")
                    with self.assertRaises(ValueError):
                        mac.inspect_app(app, "macos-arm64", "1.0.0")
                    file.write_bytes(original)
            for key, value in (("CFBundleExecutable", "../other"), ("CFBundleVersion", "2.0.0"),
                               ("CFBundleDocumentTypes", [])):
                plist.write_bytes(plistlib.dumps({**info, key: value}))
                with self.assertRaises(ValueError):
                    mac.inspect_app(app, "macos-arm64", "1.0.0")
            self.assertEqual(smoke.call_count, 1)
