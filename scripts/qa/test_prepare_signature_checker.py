"""Exercise setup offline without loading external libraries."""

import hashlib
from pathlib import Path
import re
import tempfile
import unittest
from unittest.mock import patch

import prepare_signature_checker as setup
import validator_files


class SignatureCheckerTest(unittest.TestCase):
    def test_pins_match_desktop_app(self):
        root = Path(__file__).resolve().parents[2]
        runner = root / "src-tauri/src/commands/signature_check/runner.rs"
        pins = re.findall(
            r'name:\s*"([^"]+\.jar)",\s*size:\s*([\d_]+),\s*sha256:\s*"([a-f0-9]{64})"',
            runner.read_text(encoding="utf-8").split("#[cfg(test)]", 1)[0],
        )
        self.assertEqual(len(pins), 3)
        self.assertEqual(
            {name: (int(size), digest) for name, size, digest in pins},
            {f"{artifact}-{setup.VERSION}.jar": spec for artifact, spec in setup.JARS.items()},
        )

    def fixtures(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        source = Path(folder.name)
        pins = {}
        jars = []
        for artifact in setup.JARS:
            data = artifact.encode("ascii")
            pins[artifact] = len(data), hashlib.sha256(data).hexdigest()
            jars.append(source / f"{artifact}-{setup.VERSION}.jar")
            jars[-1].write_bytes(data)
        self.enterContext(patch.object(setup, "JARS", pins))
        self.enterContext(patch.object(validator_files, "download", side_effect=AssertionError))
        return source / "validators", source, jars

    def test_repeated_offline_install_does_not_replace_existing_files(self):
        target, source, jars = self.fixtures()
        setup.install(target, source)
        setup.install(target)
        self.assertEqual(sorted(target.iterdir()), sorted(target / jar.name for jar in jars))
        for jar in jars:
            self.assertEqual((target / jar.name).read_bytes(), jar.read_bytes())
        existing = target / jars[-1].name
        existing.write_bytes(b"changed")
        with self.assertRaises(ValueError):
            setup.install(target, source)
        self.assertEqual(existing.read_bytes(), b"changed")

    def test_missing_oversized_or_invalid_last_file_prevents_install(self):
        target, source, jars = self.fixtures()
        last = jars[-1]
        size = last.stat().st_size
        last.unlink()
        with self.assertRaises(ValueError):
            setup.install(target, source)
        for length in (size, size + 1):
            last.write_bytes(b"x" * length)
            with self.assertRaises(ValueError):
                setup.install(target, source)
        self.assertFalse(target.exists())

    def test_publish_refuses_a_late_conflict(self):
        target, source, jars = self.fixtures()
        target.mkdir()
        existing = target / jars[0].name
        existing.write_bytes(b"keep")
        with self.assertRaises(FileExistsError):
            validator_files.publish(existing, b"other")
        self.assertEqual(list(target.iterdir()), [existing])
        self.assertEqual(existing.read_bytes(), b"keep")


if __name__ == "__main__":
    unittest.main()
