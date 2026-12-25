import hashlib
import io
from pathlib import Path
import tempfile
import unittest
import urllib.error
from unittest.mock import patch

import data


class AcquisitionTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.output = self.root / "out"
        self.cache = self.root / "cache"
        self.cache.mkdir()
        self.payloads = {"a.bin": b"model", "license.txt": b"license"}
        self.files = tuple(
            (f"{'tessdata' if name == 'a.bin' else 'notices'}/{name}",
             f"https://example.invalid/{name}", hashlib.sha256(payload).hexdigest())
            for name, payload in self.payloads.items()
        )
        for name, payload in self.payloads.items():
            (self.cache / name).write_bytes(payload)

    def test_verified_cache_is_offline_and_preserves_existing_bundle(self):
        (self.output / "bin").mkdir(parents=True)
        sentinel = self.output / "bin" / "tesseract"
        sentinel.write_bytes(b"engine")
        with patch.object(data, "FILES", self.files), patch.object(
            data.urllib.request, "urlopen", side_effect=AssertionError("network used")
        ):
            data.acquire(self.output, self.cache)
        self.assertEqual((self.output / "tessdata/a.bin").read_bytes(), b"model")
        self.assertEqual((self.output / "notices/license.txt").read_bytes(), b"license")
        self.assertEqual(sentinel.read_bytes(), b"engine")

    def test_corrupt_or_missing_cache_fails_before_writing(self):
        (self.cache / "license.txt").write_bytes(b"corrupt")
        with patch.object(data, "FILES", self.files):
            with self.assertRaisesRegex(ValueError, "Integrity check failed"):
                data.acquire(self.output, self.cache)
            self.assertFalse(self.output.exists())
            (self.cache / "license.txt").unlink()
            with self.assertRaises(FileNotFoundError):
                data.acquire(self.output, self.cache)
            self.assertFalse(self.output.exists())

    def test_downloads_are_verified_before_replacing_existing_output(self):
        (self.output / "tessdata").mkdir(parents=True)
        target = self.output / "tessdata/a.bin"
        target.write_bytes(b"previous")
        responses = [io.BytesIO(b"model"), io.BytesIO(b"tampered")]
        with patch.object(data, "FILES", self.files), patch.object(
            data.urllib.request, "urlopen", side_effect=responses
        ):
            with self.assertRaises(ValueError):
                data.acquire(self.output)
        self.assertEqual(target.read_bytes(), b"previous")

    def test_transient_download_failures_retry_with_a_fixed_limit(self):
        failure = urllib.error.URLError("temporary")
        with patch.object(data.urllib.request, "urlopen", side_effect=[failure, io.BytesIO(b"ok")]) as fetch, patch.object(data.time, "sleep"):
            self.assertEqual(data.download("https://example.invalid/file"), b"ok")
            self.assertEqual(fetch.call_count, 2)
        with patch.object(data.urllib.request, "urlopen", side_effect=failure) as fetch, patch.object(data.time, "sleep"):
            with self.assertRaises(urllib.error.URLError):
                data.download("https://example.invalid/file")
            self.assertEqual(fetch.call_count, 3)

    def test_nontransient_http_error_is_not_retried(self):
        error = urllib.error.HTTPError("https://example.invalid/file", 404, "missing", {}, None)
        self.addCleanup(error.close)
        with patch.object(data.urllib.request, "urlopen", side_effect=error) as fetch:
            with self.assertRaises(urllib.error.HTTPError):
                data.download("https://example.invalid/file")
            self.assertEqual(fetch.call_count, 1)


if __name__ == "__main__":
    unittest.main()
