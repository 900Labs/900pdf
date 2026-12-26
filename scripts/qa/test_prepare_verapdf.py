"""Only synthetic validator bytes are used here."""

import hashlib
import io
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import urllib.error

import prepare_verapdf as setup
import validator_files


class PinnedValidatorTest(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.directory = Path(folder.name)
        self.source = self.directory / "fixture.jar"
        self.output = self.directory / "validators"
        self.source.write_bytes(b"fixture")
        self.enterContext(patch.object(setup, "SIZE", 7))
        self.enterContext(patch.object(setup, "SHA256", hashlib.sha256(b"fixture").hexdigest()))

    def test_offline_install_is_repeatable_and_keeps_mismatched_destination(self):
        with patch.object(validator_files, "download", side_effect=AssertionError("network used")):
            jar = setup.install(self.output, self.source)
            self.assertEqual(jar.read_bytes(), self.source.read_bytes())
            self.assertEqual(setup.install(self.output), jar)
            jar.write_bytes(b"changed")
            with self.assertRaises(ValueError):
                setup.install(self.output, self.source)
            self.assertEqual(jar.read_bytes(), b"changed")

    def test_bad_body_never_installed_or_retried(self):
        with patch.object(validator_files.urllib.request, "urlopen", return_value=io.BytesIO(b"changed")) as fetch:
            with self.assertRaises(ValueError):
                setup.install(self.output)
            self.assertFalse(self.output.exists())
            self.assertEqual(fetch.call_count, 1)

    def test_retry_temporary_failure(self):
        busy = urllib.error.HTTPError(setup.URL, 503, "busy", {}, None)
        with patch.object(validator_files.urllib.request, "urlopen", side_effect=[busy, io.BytesIO(b"fixture")]), \
                patch.object(validator_files.time, "sleep") as pause:
            self.assertEqual(setup.install(self.output).read_bytes(), b"fixture")
            pause.assert_called_once_with(1)


if __name__ == "__main__":
    unittest.main()
