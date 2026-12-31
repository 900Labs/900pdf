import os
from pathlib import Path
import tempfile
import unittest
from unittest import mock
import json
import shutil
import subprocess
import sys

import smoke_packaged_ocr
import verify


EXPECTED_PROFILES = {
    "all": ("linux-x64", "windows-x64", "macos-x64", "macos-arm64"),
    "linux-windows": ("linux-x64", "windows-x64"),
    "linux-only": ("linux-x64",),
    "windows-only": ("windows-x64",),
}


class ReleaseGateTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.directory = Path(directory.name)

    def run_verify_cli(self, *args):
        return subprocess.run([sys.executable, "-B", "scripts/release/verify.py", *args],
                              capture_output=True, text=True)

    def stage_ocr(self, *, linux=False):
        root = self.directory / "ocr-bundle"
        names = ["tessdata/eng.traineddata", "tessdata/pdf.ttf", "notices/LICENSE"]
        if linux:
            names.extend(["notices/gcc-runtime-COPYRIGHT", "notices/gcc-runtime-GPL-3"])
        for name in names:
            path = root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_bytes(f"synthetic {name}".encode("ascii"))
        return root

    def write_downloads(self, downloads, labels, tag, commit, *, flat=False):
        for label in labels:
            platform = downloads if flat else downloads / f"verified-{label}"
            platform.mkdir(parents=True)
            checksums = {}
            for name in verify.asset_names(label, tag[1:]):
                path = platform / name
                path.write_bytes(b"synthetic verified asset")
                checksums[name] = verify.sha256(path)
            (platform / "verified.json").write_text(
                json.dumps({"commit": commit, "tag": tag, "sha256": checksums}),
                encoding="utf-8",
            )

    def test_release_version_rejects_mismatch_and_invalid_tags(self):
        versions = json.loads(Path("package.json").read_text(encoding="utf-8"))
        self.assertEqual(verify.release_version("v" + versions["version"]), versions["version"])
        for tag in ("v9.0.0", "v01.0.0", "v256.0.0", "v1.0.0-rc.1", "nightly"):
            with self.subTest(tag=tag), self.assertRaises(ValueError):
                verify.release_version(tag)

    def test_release_matrix_emits_exact_runner_entries_for_each_profile(self):
        expected = {
            "linux-x64": ("ubuntu-24.04", "x86_64-unknown-linux-gnu", "linux-x86_64"),
            "windows-x64": ("windows-latest", "x86_64-pc-windows-msvc", "windows-x86_64"),
            "macos-x64": ("macos-15-intel", "x86_64-apple-darwin", "macos-x86_64"),
            "macos-arm64": ("macos-latest", "aarch64-apple-darwin", "macos-aarch64"),
        }
        for profile, labels in EXPECTED_PROFILES.items():
            with self.subTest(profile=profile):
                include = []
                for label in labels:
                    runner, target, pdfium = expected[label]
                    include.append({"platform": runner, "target": target, "label": label, "pdfium_target": pdfium})
                result = self.run_verify_cli("matrix", profile)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual(result.stdout, json.dumps({"include": include}, separators=(",", ":")) + "\n")

    def test_release_cli_rejects_empty_and_unknown_profiles(self):
        for profile in ("", "ALL", "linux", " all", "windows-only "):
            for args in (("matrix", profile), ("collect", "downloads", "draft", "v1.0.0", "1" * 40, "--profile", profile)):
                with self.subTest(command=args[0], profile=profile):
                    result = self.run_verify_cli(*args)
                    self.assertNotEqual(result.returncode, 0)
                    self.assertIn("invalid choice", result.stderr)
                    self.assertEqual(result.stdout, "")

    def test_mac_package_requires_compatible_app_and_renderer(self):
        def check(minimum="12.0"):
            verify.verify_macos_minimum({"LSMinimumSystemVersion": minimum},
                                        Path("ninehundredpdf"), Path("libpdfium.dylib"))

        compatible = "  minos 12.0\n  sdk 27.1\n  tool LD\n  version 27106.1"
        with mock.patch.object(verify, "output", return_value=compatible), mock.patch.object(verify, "run") as run:
            check()
            run.assert_called_once_with("xcrun", "dyld_info", "-validate_only",
                                        Path("ninehundredpdf"), Path("libpdfium.dylib"), capture_output=True)
            run.side_effect = subprocess.CalledProcessError(1, "dyld_info")
            with self.assertRaises(subprocess.CalledProcessError):
                check()
            with self.assertRaisesRegex(ValueError, "app minimum"):
                check("11.0")
        for app, library in [("minos 12.1", "minos 12.0"), ("minos 12.0", "minos 13.0"),
                             ("minos 12.0", "sdk 12.0")]:
            with self.subTest(app=app, library=library), mock.patch.object(
                verify, "output", side_effect=[app, library]
            ), self.assertRaisesRegex(ValueError, "deployment target"):
                check()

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

    def test_windows_package_matches_signed_staging_copy(self):
        version = json.loads(Path("package.json").read_text(encoding="utf-8"))["version"]
        bundle = self.directory / "bundle"
        (bundle / "msi").mkdir(parents=True)
        (bundle / "msi" / f"900PDF_{version}_x64.msi").write_bytes(b"synthetic MSI")

        upstream = self.directory / "upstream"
        staged = self.directory / "staged"
        library = Path("windows-x86_64/pdfium.dll")
        pe_header = b"MZ" + bytes(58) + (64).to_bytes(4, "little") + b"PE\0\0\x64\x86"
        unsigned_bytes = pe_header + b"synthetic PDFium library"
        signed_bytes = unsigned_bytes + b"synthetic Authenticode signature"
        for root, contents in ((upstream, unsigned_bytes), (staged, signed_bytes)):
            (root / library).parent.mkdir(parents=True)
            (root / library).write_bytes(contents)
        notices = upstream / "notices/windows"
        (notices / "licenses").mkdir(parents=True)
        (notices / "LICENSE").write_bytes(b"synthetic license")
        (notices / "licenses/example").write_bytes(b"synthetic notice")
        ocr = self.stage_ocr()
        signed_ocr = pe_header + b"synthetic signed OCR"
        (self.directory / "900pdf-ocr-x86_64-pc-windows-msvc.exe").write_bytes(signed_ocr)

        def verify_fixture(destination, installed_bytes, packaged_ocr=signed_ocr):
            def verify_and_extract_msi(*command):
                self.assertEqual(command[:5], ("pwsh", "-NoProfile", "-File", "scripts/release/windows.ps1", "verify"))
                app = command[-2] / "app" / "900PDF"
                resources = app / "pdfium"
                (resources / library).parent.mkdir(parents=True)
                (resources / library).write_bytes(installed_bytes)
                (app / "ninehundredpdf.exe").write_bytes(pe_header)
                (app / "900pdf-ocr.exe").write_bytes(packaged_ocr)
                shutil.copytree(notices, resources / "notices/windows")
                shutil.copytree(ocr, app / "ocr")

            with mock.patch.object(verify, "run", side_effect=verify_and_extract_msi):
                verify.verify_packages(bundle, "windows-x64", "v" + version,
                                       self.directory / destination, "1" * 40)

        with mock.patch.object(verify, "PDFIUM", upstream), mock.patch.object(verify, "STAGED_PDFIUM", staged), \
                mock.patch.object(verify, "STAGED_OCR", ocr), mock.patch.object(verify, "OCR_BINARIES", self.directory):
            verify_fixture("signed", signed_bytes)
            for name, installed_bytes in (("unsigned", unsigned_bytes), ("changed", signed_bytes + b"changed")):
                with self.subTest(name=name), self.assertRaisesRegex(ValueError, "PDFium checksum mismatch"):
                    verify_fixture(name, installed_bytes)
            with self.assertRaisesRegex(ValueError, "Packaged OCR executable checksum mismatch"):
                verify_fixture("changed-ocr", signed_bytes, pe_header + b"different signed OCR")

    def test_linux_ocr_requires_the_staged_executable_models_and_notices(self):
        staged = self.stage_ocr(linux=True)
        packaged = self.directory / "package" / "ocr"
        shutil.copytree(staged, packaged)
        sidecar = packaged.parent / "900pdf-ocr"
        reference = self.directory / "900pdf-ocr-x86_64-unknown-linux-gnu"
        elf = bytearray(64)
        elf[:6], elf[18:20] = b"\x7fELF\x02\x01", b"\x3e\x00"
        for path in (sidecar, reference):
            path.write_bytes(elf)
            path.chmod(0o755)
        app = sidecar.with_name("ninehundredpdf")
        with mock.patch.object(verify, "STAGED_OCR", staged), mock.patch.object(verify, "OCR_BINARIES", self.directory):
            self.assertEqual(verify.verify_ocr(app, packaged, "linux-x64"), sidecar)
            sidecar.write_bytes(bytes(elf) + b"changed")
            with self.assertRaisesRegex(ValueError, "executable checksum mismatch"):
                verify.verify_ocr(app, packaged, "linux-x64")
            sidecar.write_bytes(elf)
            model = packaged / "tessdata/eng.traineddata"
            model.write_bytes(b"changed")
            with self.assertRaisesRegex(ValueError, "OCR checksum mismatch: tessdata/eng.traineddata"):
                verify.verify_ocr(app, packaged, "linux-x64")
            shutil.copyfile(staged / "tessdata/eng.traineddata", model)
            (packaged / "notices/LICENSE").unlink()
            with self.assertRaisesRegex(ValueError, "Unexpected OCR paths"):
                verify.verify_ocr(app, packaged, "linux-x64")
            (staged / "notices/gcc-runtime-GPL-3").unlink()
            with self.assertRaisesRegex(ValueError, "OCR GCC runtime notices"):
                verify.verify_ocr(app, packaged, "linux-x64")

    def test_windows_ocr_uses_an_isolated_roaming_profile(self):
        with mock.patch.object(smoke_packaged_ocr.sys, "platform", "win32"):
            env = smoke_packaged_ocr.isolated_environment(self.directory)
        for key, folder in (("APPDATA", "Roaming"), ("LOCALAPPDATA", "Local")):
            path = Path(env[key])
            self.assertTrue(path.is_dir())
            self.assertEqual(path, Path(env["USERPROFILE"]) / "AppData" / folder)

    def test_ocr_scan_requires_specific_no_text_result_and_no_output(self):
        message = "Invalid input: No selectable text was found inside the visible pages."
        job = dict(id="selectable", kind="exportText", status="failed", outputPaths=[], message=message)

        def check(code=1, **overrides):
            report = dict(jobs=[{**job, **overrides}], failed=1, outputPaths=[])
            result = mock.Mock(returncode=code, stdout=json.dumps(report), stderr="")
            with mock.patch.object(smoke_packaged_ocr.subprocess, "run", return_value=result):
                smoke_packaged_ocr.require_image_only("app", self.directory, {}, self.directory / "scan.pdf")

        check()
        operation = json.loads((self.directory / "batch plan.json").read_text(encoding="utf-8"))["jobs"][0]["operation"]
        self.assertIs(operation["includeHiddenText"], True)
        for override in (dict(message="PRIVATE"), dict(code=0), dict(status="succeeded"),
                         dict(outputPaths=["PRIVATE"]), dict(id="unexpected"), dict(kind="ocrText")):
            with self.subTest(override=override), self.assertRaisesRegex(ValueError, "image-only") as error:
                check(**override)
            self.assertNotIn("PRIVATE", str(error.exception))
        (self.directory / "selectable text.txt").touch()
        with self.assertRaisesRegex(ValueError, "image-only"):
            check()

    def test_ocr_errors_report_only_the_failing_stage(self):
        jobs = [("recognize", {})]
        for stdout, stderr, expected in (
            ("", "application data directory: PRIVATE", "No valid report for recognize during application data"),
            (json.dumps({"jobs": [{"id": "recognize", "status": "failed",
                                  "message": "Tesseract OCR failed PRIVATE"}]}),
             "PRIVATE", "Packaged recognize failed during engine execution"),
        ):
            result = mock.Mock(returncode=1, stdout=stdout, stderr=stderr)
            with mock.patch.object(smoke_packaged_ocr.subprocess, "run", return_value=result):
                with self.assertRaisesRegex(ValueError, expected) as error:
                    smoke_packaged_ocr.batch("app", self.directory, {}, jobs)
                self.assertNotIn("PRIVATE", str(error.exception))

    def test_direct_appimage_ocr_waits_for_unmount_outside_its_fixture_profile(self):
        scratch = self.directory / "caller temp"
        scratch.mkdir()
        system = self.directory / "system commands"
        system.mkdir()
        for name in ("fusermount", "fusermount3", "umount", "tesseract"):
            (system / name).touch()
            (system / name).chmod(0o755)
        paths = {}

        def exercise(launcher, profile, mount_dir):
            self.assertEqual(launcher.name, "900PDF.AppImage")
            self.assertEqual(mount_dir.parent, scratch.resolve())
            self.assertEqual(profile.parent, mount_dir.parent)
            self.assertNotEqual(profile, mount_dir)
            env = smoke_packaged_ocr.isolated_environment(profile, mount_dir)
            self.assertEqual(env["TMPDIR"], str(mount_dir))
            self.assertEqual({entry.name for entry in Path(env["PATH"]).iterdir()},
                             {"fusermount", "fusermount3", "umount"})
            mount = mount_dir / ".mount_probe"
            mount.mkdir()
            paths.update(profile=profile, mount=mount)

        def mountinfo(path):
            self.assertEqual(path, Path("/proc/self/mountinfo"))
            outside = b"82 24 0:42 / /elsewhere/.mount_other rw - fuse other rw\n"
            if mountinfo.calls == 0:
                mountinfo.calls += 1
                mount = os.fsencode(paths["mount"]).replace(b" ", b"\\040")
                return outside + b"83 24 0:43 / " + mount + b" rw - fuse probe rw\n"
            return outside

        mountinfo.calls = 0
        with mock.patch.object(smoke_packaged_ocr.sys, "platform", "linux"), \
                mock.patch.object(tempfile, "tempdir", str(scratch)), \
                mock.patch.dict(os.environ, {"PATH": str(system)}), \
                mock.patch.object(smoke_packaged_ocr, "probe", side_effect=exercise), \
                mock.patch.object(Path, "read_bytes", autospec=True, side_effect=mountinfo), \
                mock.patch.object(smoke_packaged_ocr.time, "sleep") as wait:
            smoke_packaged_ocr.smoke_ocr(self.directory / "900PDF.AppImage")

        wait.assert_called_once()
        self.assertFalse(paths["profile"].exists())
        self.assertFalse(paths["mount"].parent.exists())

    def test_ocr_fuse_teardown_fails_if_ordinary_unmount_leaves_a_live_mount(self):
        commands = self.directory / "commands"
        commands.mkdir()
        umount = commands / "umount"
        umount.symlink_to(self.directory / "system-umount")
        directory = self.directory / "appimage temp"
        mount = directory / ".mount_probe"
        mount.mkdir(parents=True)
        with mock.patch.object(smoke_packaged_ocr, "wait_for_unmount", return_value=[mount]), \
                mock.patch.object(smoke_packaged_ocr.subprocess, "run", return_value=mock.Mock(returncode=1)) as run:
            with self.assertRaisesRegex(ValueError, "FUSE mounts did not unmount"):
                smoke_packaged_ocr.clean_appimage_temp(directory, commands)
        self.assertEqual(run.call_args.args[0], [umount, "--", mount])
        self.assertTrue(mount.exists())

    def test_draft_requires_all_unchanged_files_from_same_commit_and_tag(self):
        version = json.loads(Path("package.json").read_text(encoding="utf-8"))["version"]
        tag, commit = "v" + version, "1" * 40
        downloads = self.directory / "downloads"
        self.write_downloads(downloads, EXPECTED_PROFILES["all"], tag, commit)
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

    def test_draft_collects_exact_assets_for_each_profile(self):
        version = json.loads(Path("package.json").read_text(encoding="utf-8"))["version"]
        tag, commit = "v" + version, "1" * 40
        extensions = {
            "linux-x64": ("deb", "deb.asc", "AppImage", "AppImage.asc"),
            "windows-x64": ("msi",),
            "macos-x64": ("dmg",),
            "macos-arm64": ("dmg",),
        }
        for profile, labels in EXPECTED_PROFILES.items():
            with self.subTest(profile=profile):
                downloads = self.directory / profile
                destination = self.directory / f"draft-{profile}"
                self.write_downloads(downloads, labels, tag, commit)
                result = self.run_verify_cli("collect", downloads, destination, tag, commit, "--profile", profile)
                self.assertEqual(result.returncode, 0, result.stderr)
                names = {f"900PDF_{version}_{label}.{ext}" for label in labels for ext in extensions[label]}
                self.assertEqual({path.name for path in destination.iterdir()}, names | {"checksums.txt"})
                self.assertEqual((destination / "checksums.txt").read_text(encoding="ascii").splitlines(),
                                 [f"{verify.sha256(destination / name)}  {name}" for name in sorted(names)])

    def test_draft_collects_flat_single_platform_downloads(self):
        version = json.loads(Path("package.json").read_text(encoding="utf-8"))["version"]
        tag, commit = "v" + version, "1" * 40
        for profile in ("linux-only", "windows-only"):
            with self.subTest(profile=profile):
                downloads = self.directory / profile
                destination = self.directory / f"draft-{profile}"
                label, = EXPECTED_PROFILES[profile]
                self.write_downloads(downloads, (label,), tag, commit, flat=True)
                names = set(verify.asset_names(label, version))
                result = self.run_verify_cli("collect", downloads, destination, tag, commit, "--profile", profile)
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertEqual({path.name for path in destination.iterdir()}, names | {"checksums.txt"})
                self.assertEqual((destination / "checksums.txt").read_text(encoding="ascii").splitlines(),
                                 [f"{verify.sha256(downloads / name)}  {name}" for name in sorted(names)])
                for name in names:
                    self.assertEqual((destination / name).read_bytes(), (downloads / name).read_bytes())

    def test_draft_rejects_invalid_flat_single_platform_downloads_without_partial_output(self):
        version = json.loads(Path("package.json").read_text(encoding="utf-8"))["version"]
        tag, commit = "v" + version, "1" * 40
        for profile in ("linux-only", "windows-only"):
            label, = EXPECTED_PROFILES[profile]
            for case in ("wrong-profile", "multiple-profile", "missing", "extra", "tampered", "stale-commit", "stale-tag"):
                with self.subTest(profile=profile, case=case):
                    downloads = self.directory / f"{profile}-{case}"
                    destination = self.directory / f"draft-{profile}-{case}"
                    self.write_downloads(downloads, (label,), tag, commit, flat=True)
                    name = verify.asset_names(label, version)[0]
                    selected = profile
                    if case == "wrong-profile":
                        selected = "windows-only" if profile == "linux-only" else "linux-only"
                    elif case == "multiple-profile":
                        selected = "linux-windows"
                    elif case == "missing":
                        (downloads / name).unlink()
                    elif case == "extra":
                        (downloads / "unexpected.txt").write_text("extra", encoding="utf-8")
                    elif case == "tampered":
                        (downloads / name).write_bytes(b"tampered")
                    else:
                        manifest_path = downloads / "verified.json"
                        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
                        manifest["commit" if case == "stale-commit" else "tag"] = "stale"
                        manifest_path.write_text(json.dumps(manifest), encoding="utf-8")
                    result = self.run_verify_cli("collect", downloads, destination, tag, commit, "--profile", selected)
                    self.assertNotEqual(result.returncode, 0)
                    self.assertFalse(destination.exists(), result.stderr)

    def test_draft_rejects_wrong_platform_set_or_invalid_signature_inventory(self):
        version = json.loads(Path("package.json").read_text(encoding="utf-8"))["version"]
        tag, commit = "v" + version, "1" * 40
        downloads = self.directory / "downloads"
        destination = self.directory / "draft"
        self.write_downloads(downloads, EXPECTED_PROFILES["linux-windows"], tag, commit)
        for profile in ("all", "linux-only", "windows-only"):
            with self.subTest(profile=profile), self.assertRaisesRegex(ValueError, "Incomplete or unexpected platform set"):
                verify.collect_assets(downloads, destination, tag, commit, profile=profile)
        for signature in sorted((downloads / "verified-linux-x64").glob("*.asc")):
            contents = signature.read_bytes()
            with self.subTest(signature=signature.name):
                signature.unlink()
                with self.assertRaisesRegex(ValueError, "Wrong downloaded asset set"):
                    verify.collect_assets(downloads, destination, tag, commit, profile="linux-windows")
                signature.write_bytes(contents + b"changed")
                with self.assertRaisesRegex(ValueError, "Checksum mismatch"):
                    verify.collect_assets(downloads, destination, tag, commit, profile="linux-windows")
                signature.write_bytes(contents)
        (downloads / "verified-linux-x64" / "unexpected.asc").write_bytes(b"extra signature")
        with self.assertRaisesRegex(ValueError, "Wrong downloaded asset set"):
            verify.collect_assets(downloads, destination, tag, commit, profile="linux-windows")
        self.assertFalse(destination.exists())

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
