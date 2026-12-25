import hashlib
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import build as engine_build
import prepare


HOST = "x86_64-unknown-linux-gnu"
build_helper = prepare.build


class WindowsBuildArgumentsTest(unittest.TestCase):
    def test_native_mapping_stays_out_of_generated_cmake_scripts(self):
        with (
            tempfile.TemporaryDirectory() as temporary,
            patch.dict(engine_build.os.environ, CL="/W4"),
            patch.object(engine_build.subprocess, "run") as run,
        ):
            work = Path(temporary) / r"build with spaces\workspace"
            work.mkdir(parents=True)
            sources = [work / name for name in engine_build.SOURCES]
            output = engine_build.build_libraries(work, sources, "Windows", "amd64", 2, False)
            response = work / "msvc-pathmap.rsp"
            self.assertEqual(output, work / "install/bin/tesseract.exe")
            self.assertEqual(
                response.read_text(encoding="utf-16").splitlines(),
                ["/experimental:deterministic", f'/pathmap:"{work}"=ocr-source'],
            )
            self.assertEqual(run.call_count, 3 * len(sources))
            for call in run.call_args_list:
                args = call.args[0]
                self.assertEqual(call.kwargs["env"]["CL"], f'/W4 @"{response}"')
                self.assertFalse(any("/pathmap:" in arg for arg in args))
                if "-S" in args:
                    self.assertIn("-DCMAKE_MSVC_RUNTIME_LIBRARY=MultiThreaded", args)
            self.assertEqual(engine_build.os.environ["CL"], "/W4")
            tesseract_configure = run.call_args_list[-3].args[0]
            self.assertIn("-DCMAKE_CXX_FLAGS=-DTESSERACT_DISABLE_DEBUG_FONTS", tesseract_configure)


class StagingTest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        root = Path(temp.name)
        self.stage = root / "resources/ocr-bundle"
        self.engine = root / "binaries" / ("900pdf-ocr-" + HOST)
        self.receipt = self.engine.parent / "ocr-stage.json"
        state = patch.multiple(prepare, NATIVE=root, STAGE=self.stage,
                               BIN=self.engine.parent, RECEIPT=self.receipt,
                               host_target=lambda: HOST, build=self.fake_build)
        state.start()
        self.addCleanup(state.stop)
        files = patch.object(prepare.data, "FILES", [
            ("tessdata/eng.traineddata", "", hashlib.sha256(b"test").hexdigest())])
        files.start()
        self.addCleanup(files.stop)

    def fake_build(self, work, extension):
        for name in prepare.resource_names():
            path = work / name
            path.parent.mkdir(exist_ok=True)
            path.write_bytes(b"test")
        engine = work / ("900pdf-ocr" + extension)
        engine.write_bytes(b"test engine")
        engine.chmod(0o755)
        return engine

    def test_native_target_only(self):
        win = "x86_64-pc-windows-msvc"
        arm = "aarch64-unknown-linux-gnu"
        self.assertEqual(prepare.check_target(win, win), ".exe")
        self.assertEqual(prepare.check_target(arm, arm), "")
        with self.assertRaises(ValueError):
            prepare.check_target(arm, HOST)
        with patch.object(prepare, "host_target", return_value=arm), \
                patch.dict(prepare.os.environ, OCR_LINUX_BASELINE="1"):
            with self.assertRaisesRegex(ValueError, "Linux x64"):
                build_helper(self.stage, "")
        with self.assertRaises(ValueError):
            prepare.prepare(win, False)
        with self.assertRaises(ValueError):
            prepare.check_target("unsupported", "unsupported")

    def test_verify_requires_original_build(self):
        with self.assertRaises(FileNotFoundError):
            prepare.prepare(HOST, True)
        prepare.prepare(None, False)
        prepare.prepare(HOST, True)
        for file in (self.engine, self.stage / "tessdata/eng.traineddata",
                     next((self.stage / "notices").iterdir())):
            file.write_bytes(b"changed")
            with self.assertRaises(ValueError):
                prepare.prepare(HOST, True)
            prepare.prepare(HOST, False)
        next((self.stage / "notices").iterdir()).unlink()
        with self.assertRaises(ValueError):
            prepare.prepare(HOST, True)

    def test_failed_build_invalidates_receipt(self):
        prepare.prepare(None, False)
        with patch.object(prepare, "build", side_effect=ValueError("build failed")):
            with self.assertRaises(ValueError):
                prepare.prepare(None, False)
        self.assertFalse(self.receipt.exists())

    def test_preserves_unexpected_content_and_rejects_links(self):
        prepare.prepare(None, False)
        extra = self.stage / "personal-file"
        extra.write_bytes(b"keep")
        for verify in (True, False):
            with self.assertRaises(ValueError):
                prepare.prepare(None, verify)
        self.assertEqual(extra.read_bytes(), b"keep")
        extra.unlink()
        try:
            extra.symlink_to(self.engine)
        except OSError:
            self.skipTest("symlinks unavailable")
        with self.assertRaisesRegex(ValueError, "links"):
            prepare.prepare(None, False)
        self.assertTrue(extra.is_symlink())
