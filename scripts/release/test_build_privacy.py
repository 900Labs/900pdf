import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from build_privacy import check, configure


class BuildPrivacyTests(unittest.TestCase):
    def test_build_paths_are_refused_without_printing_them(self):
        for prefix in ("runner/build tree", "runner\\workspace"):
            for value in (prefix, prefix.swapcase(), prefix.replace("\\", "\\\\")):
                for encoding in ("utf-8", "utf-16le"):
                    with self.subTest(encoding=encoding):
                        with self.assertRaises(ValueError) as caught:
                            check(b"data" + value.encode(encoding) + b"more", [prefix])
                        self.assertEqual(str(caught.exception), "Build directory found in release executable")

    def test_relative_source_names_are_allowed(self):
        check(b"source/src-tauri/src/main.rs", ["runner/build tree"])

    def test_remaps_the_longest_matching_path_last_and_rejects_inherited_flags(self):
        with tempfile.TemporaryDirectory() as root:
            env = Path(root) / "build.env"
            with patch.dict(os.environ, {"GITHUB_ENV": str(env)}, clear=True), patch(
                "build_privacy.roots", return_value={"runner/project folder": "source", "runner": "home"}
            ):
                with patch("build_privacy.sys.platform", "linux"):
                    configure()
                recorded = env.read_text().split("=", 1)[1].strip()
                self.assertEqual(recorded.split("\x1f"), [
                    "--remap-path-prefix=runner=home",
                    "--remap-path-prefix=runner/project folder=source",
                ])
                for name in ("RUSTFLAGS", "CARGO_ENCODED_RUSTFLAGS"):
                    with patch.dict(os.environ, {name: "unexpected"}), self.assertRaises(ValueError):
                        configure()

    def test_only_apple_linker_omits_absolute_debug_map_paths(self):
        with tempfile.TemporaryDirectory() as root:
            env = Path(root) / "build.env"
            for platform in ("darwin", "win32", "linux"):
                with self.subTest(platform=platform), patch("build_privacy.sys.platform", platform), patch.dict(
                    os.environ, {"GITHUB_ENV": str(env)}, clear=True
                ), patch("build_privacy.roots", return_value={"runner": "home"}):
                    env.write_text("")
                    configure()
                    flags = env.read_text().split("=", 1)[1].strip().split("\x1f")
                    self.assertTrue(any(f.startswith("--remap-path-prefix=") for f in flags))
                    self.assertEqual("-Clink-arg=-Wl,-S" in flags, platform == "darwin")
