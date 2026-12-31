"""AppImage packaging must retain the unsigned runtime and Tauri's app payload."""

from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import appimage


class AppImageTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)

    def test_only_unsigned_type2_runtime_is_reusable(self):
        image = self.root / "fixture.AppImage"
        runtime = bytearray(256)
        runtime[:6] = b"\x7fELF\x02\x01"
        runtime[8:11] = b"AI\x02"
        runtime[18:20] = b"\x3e\x00"
        sections = {".sha256_sig": (80, 120), ".sig_key": (120, 160)}
        with patch.object(appimage, "output", return_value="256"), \
                patch.object(appimage, "appimage_sections", return_value=sections):
            image.write_bytes(runtime + b"hsqsfixture")
            self.assertEqual(appimage.unsigned_runtime(image), runtime)
            for start, _ in sections.values():
                changed = runtime.copy()
                changed[start] = 1
                image.write_bytes(changed + b"hsqsfixture")
                with self.assertRaisesRegex(ValueError, "signed"):
                    appimage.unsigned_runtime(image)
            image.write_bytes(runtime + b"wrong offset")
            with self.assertRaisesRegex(ValueError, "SquashFS"):
                appimage.unsigned_runtime(image)

    def test_retains_appimage_binary_and_pinned_renderer_without_host_libraries(self):
        source = self.root / "squashfs-root/usr"
        (source / "share/applications").mkdir(parents=True)
        (source / "share/applications/900PDF.desktop").write_text(
            "Icon=ninehundredpdf\nMimeType=application/pdf;\nExec=ninehundredpdf %F\n", encoding="utf-8")
        (source / "bin").mkdir()
        (source / "bin/ninehundredpdf").write_bytes(b"fixture")
        (source / "bin/ninehundredpdf").chmod(0o755)
        (source / "bin/900pdf-ocr").write_bytes(b"rewritten by AppImage bundler")
        (source / "lib").mkdir()
        (source / "lib/libwebkit.so").write_bytes(b"system")
        staged = self.root / "pdfium"
        staged.mkdir()
        (staged / "LICENSE").write_bytes(b"notice")
        ocr = self.root / "ocr"
        (ocr / "tessdata").mkdir(parents=True)
        (ocr / "notices").mkdir()
        (ocr / "tessdata/eng.traineddata").write_bytes(b"model")
        (ocr / "tessdata/pdf.ttf").write_bytes(b"font")
        (ocr / "notices/LICENSE").write_bytes(b"notice")
        (ocr / "notices/gcc-runtime-COPYRIGHT").write_bytes(b"copyright")
        (ocr / "notices/gcc-runtime-GPL-3").write_bytes(b"license")
        sidecar = self.root / "900pdf-ocr-staged"
        sidecar.write_bytes(b"pinned executable")
        sidecar.chmod(0o755)
        root = self.root / "AppDir"
        with patch.object(appimage, "require_binary_arch"), patch.object(appimage, "verify_pdfium") as verify, \
                patch.object(appimage, "STAGED_PDFIUM", staged), patch.object(appimage, "STAGED_OCR", ocr), \
                patch.object(appimage, "staged_ocr_sidecar", return_value=sidecar):
            appimage.prepare_appdir(source.parent, root)
            verify.assert_called_once_with(staged, "linux-x64")
        appimage.verify_notices(root / "usr/lib/900PDF")
        self.assertEqual((root / "usr/lib/900PDF/pdfium/LICENSE").read_bytes(), b"notice")
        self.assertEqual((root / "usr/bin/900pdf-ocr").read_bytes(), b"pinned executable")
        self.assertEqual((root / "usr/lib/900PDF/ocr/tessdata/eng.traineddata").read_bytes(), b"model")
        self.assertEqual((root / "usr/lib/900PDF/ocr/notices/LICENSE").read_bytes(), b"notice")
        self.assertEqual((root / "usr/lib/900PDF/ocr/notices/gcc-runtime-COPYRIGHT").read_bytes(), b"copyright")
        self.assertEqual((root / "usr/lib/900PDF/ocr/notices/gcc-runtime-GPL-3").read_bytes(), b"license")
        self.assertEqual((root / "AppRun").read_bytes(), b"fixture")
        self.assertTrue((root / "900PDF.desktop").is_file())
        self.assertTrue((root / ".DirIcon").samefile(root / "ninehundredpdf.png"))
        self.assertFalse((root / "usr/lib/libwebkit.so").exists())

    def test_incompatible_payload_does_not_replace_original(self):
        image = self.root / "appimage/900PDF.AppImage"
        image.parent.mkdir()
        image.write_bytes(b"original")
        commands = []

        def run(*args, **kwargs):
            commands.append(args)
            if args[0] == "mksquashfs":
                args[2].write_bytes(b"fixture")
            elif args[0] != image.resolve():
                raise subprocess.CalledProcessError(1, args)

        with patch.object(appimage, "unsigned_runtime", return_value=b"runtime"), \
                patch.object(appimage, "prepare_appdir"), patch.object(appimage, "run", run), \
                self.assertRaises(subprocess.CalledProcessError):
            appimage.package(self.root)
        self.assertIn("zstd", commands[1])
        self.assertEqual(commands[2][1], "--appimage-extract")
        self.assertEqual(image.read_bytes(), b"original")
