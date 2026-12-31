"""The application and modified windowing library notices ship together."""
import json
from pathlib import Path
import tempfile
import unittest

from notices import FILES, ROOT, stage_notices, verify_notices


class NoticeTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)

    def test_tauri_and_appimage_use_identical_notice_sources_and_names(self):
        native = ROOT / "src-tauri"
        config = json.loads((native / "tauri.conf.json").read_text(encoding="utf-8"))
        resources = config["bundle"]["resources"]
        entries = {target.removeprefix("licenses/"): (native / source).resolve()
                   for source, target in resources.items() if target.startswith("licenses/")}
        self.assertEqual(entries, FILES)
        self.assertEqual(set(entries), {"LICENSE", "NOTICE", "TAO-LICENSE", "TAO-NOTICE.txt"})
        stage_notices(self.root)
        verify_notices(self.root)
        for name, source in entries.items():
            self.assertTrue(source.stat().st_size)
            self.assertEqual((self.root / "licenses" / name).read_bytes(), source.read_bytes())

    def test_missing_extra_or_corrupt_notices_fail(self):
        with self.assertRaises(ValueError):
            verify_notices(self.root)
        stage_notices(self.root)
        extra = self.root / "licenses" / "extra"
        extra.mkdir()
        with self.assertRaises(ValueError):
            verify_notices(self.root)
        extra.rmdir()
        for name in FILES:
            with self.subTest(name=name):
                path = self.root / "licenses" / name
                original = path.read_bytes()
                path.write_bytes(b"!" + original[1:])
                with self.assertRaises(ValueError):
                    verify_notices(self.root)
                path.unlink()
                with self.assertRaises(ValueError):
                    verify_notices(self.root)
                path.write_bytes(original)

    def test_matching_content_behind_a_link_is_refused(self):
        stage_notices(self.root)
        path = self.root / "licenses/NOTICE"
        path.unlink()
        try:
            path.symlink_to(FILES["NOTICE"])
        except OSError:
            self.skipTest("Symlinks are unavailable")
        with self.assertRaises(ValueError):
            verify_notices(self.root)
