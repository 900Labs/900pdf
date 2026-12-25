#!/usr/bin/env python3
"""Build the bundled OCR command from pinned upstream source archives."""

import argparse
import hashlib
import http.client
import os
import platform
import shutil
import subprocess
import sys
import tarfile
import tempfile
import time
import urllib.error
import urllib.request
from pathlib import Path


SOURCES = {
    "zlib-1.4": (
        "https://codeload.github.com/madler/zlib/tar.gz/refs/tags/v1.4",
        "4331355048e286908260fdbeaa0b8cf75ceaf2907c75855a093a6487c7032aaa",
        {"LICENSE": "zlib-LICENSE"},
    ),
    "libpng-1.6.59": (
        "https://codeload.github.com/pnggroup/libpng/tar.gz/refs/tags/v1.6.59",
        "2540302a1844ad2b2b501977abecfa850f265f97b78f065a712ab4074a89f5b5",
        {"LICENSE": "libpng-LICENSE"},
    ),
    "leptonica-1.87.0": (
        "https://codeload.github.com/DanBloomberg/leptonica/tar.gz/refs/tags/1.87.0",
        "fa2b40c5caea96d1bb93a97486262aed8731b69ce25a84a6bf5d25323e33f631",
        {"leptonica-license.txt": "leptonica-LICENSE"},
    ),
    "tesseract-5.5.6": (
        "https://codeload.github.com/tesseract-ocr/tesseract/tar.gz/refs/tags/5.5.6",
        "0344a7f4dee60cb59aa3898537db71e704657e7ed5d1ab3d4abf21f15c8a6cdd",
        {"LICENSE": "tesseract-LICENSE", "AUTHORS": "tesseract-AUTHORS"},
    ),
}


def download_archive(url: str, target: Path) -> None:
    for attempt in range(3):
        try:
            with urllib.request.urlopen(url, timeout=60) as response, target.open("wb") as archive:
                shutil.copyfileobj(response, archive)
            return
        except (urllib.error.URLError, ConnectionError, TimeoutError, http.client.IncompleteRead) as error:
            if isinstance(error, urllib.error.HTTPError) and error.code not in {408, 429, 500, 502, 503, 504}:
                raise
            if attempt == 2:
                raise
            print(f"Retrying download of {target.name}", flush=True)
            time.sleep(2**attempt)


def unpack_sources(work: Path, archives: Path | None) -> list[Path]:
    roots = []
    for name, (url, digest, _) in SOURCES.items():
        filename = f"{name}.tar.gz"
        if archives is None:
            archive = work / filename
            print(f"Downloading {filename}", flush=True)
            download_archive(url, archive)
        else:
            archive = archives / filename
        if hashlib.sha256(archive.read_bytes()).hexdigest() != digest:
            raise ValueError(f"SHA-256 mismatch for {filename}")
        with tarfile.open(archive, "r:gz") as source:
            source.extractall(work, filter="data")
        roots.append(work / name)
    return roots


def generator_args(system: str) -> list[str]:
    if system == "Windows":
        # CMake chooses the installed Visual Studio version on the runner.
        return ["-A", "x64"]
    return ["-G", "Ninja"] if shutil.which("ninja") else []


def build_libraries(
    work: Path, sources: list[Path], system: str, machine: str, jobs: int, static_gcc: bool
) -> Path:
    prefix = work / "install"
    generator = generator_args(system)
    common = {
        "CMAKE_INSTALL_PREFIX": prefix.as_posix(),
        "CMAKE_INSTALL_LIBDIR": "lib",
        "CMAKE_BUILD_TYPE": "Release",
        "CMAKE_FIND_USE_PACKAGE_REGISTRY": "OFF",
        "CMAKE_FIND_USE_SYSTEM_PACKAGE_REGISTRY": "OFF",
        "BUILD_SHARED_LIBS": "OFF",
    }
    environment = None
    if system == "Windows":
        # libpng writes CMake compiler flags into a script, so keep native
        # backslashes and the mapping's equals sign in an MSVC response file.
        response = work / "msvc-pathmap.rsp"
        response.write_text(
            f'/experimental:deterministic\n/pathmap:"{work}"=ocr-source\n', encoding="utf-16"
        )
        environment = os.environ.copy()
        environment["CL"] = f'{environment.get("CL", "")} @"{response}"'.strip()
        common.update(
            CMAKE_POLICY_DEFAULT_CMP0091="NEW",
            CMAKE_MSVC_RUNTIME_LIBRARY="MultiThreaded",
        )
    else:
        prefix_map = f'-ffile-prefix-map="{work}"=ocr-source'
        common.update(CMAKE_C_FLAGS=prefix_map, CMAKE_CXX_FLAGS=prefix_map)
        if system == "Darwin":
            common.update(CMAKE_OSX_ARCHITECTURES=machine, CMAKE_OSX_DEPLOYMENT_TARGET="12.0")
        elif static_gcc:
            common["CMAKE_EXE_LINKER_FLAGS"] = "-static-libstdc++ -static-libgcc"

    zlib_library = "libzs.lib" if system == "Windows" else "libz.a"
    png_library = "libpng16_static.lib" if system == "Windows" else "libpng16.a"
    zlib = {
        "ZLIB_LIBRARY": (prefix / "lib" / zlib_library).as_posix(),
        "ZLIB_INCLUDE_DIR": (prefix / "include").as_posix(),
        "ZLIB_USE_STATIC_LIBS": "ON",
    }
    settings = [
        {"ZLIB_BUILD_SHARED": "OFF", "ZLIB_BUILD_TESTING": "OFF"},
        {
            **zlib,
            "PNG_SHARED": "OFF",
            "PNG_FRAMEWORK": "OFF",
            "PNG_TOOLS": "OFF",
            "PNG_TESTS": "OFF",
        },
        {
            **zlib,
            "PNG_LIBRARY": (prefix / "lib" / png_library).as_posix(),
            "PNG_PNG_INCLUDE_DIR": (prefix / "include").as_posix(),
            "SW_BUILD": "OFF",
            "STRICT_CONF": "ON",
            "ENABLE_GIF": "OFF",
            "ENABLE_JPEG": "OFF",
            "ENABLE_TIFF": "OFF",
            "ENABLE_WEBP": "OFF",
            "ENABLE_OPENJPEG": "OFF",
        },
        {
            "Leptonica_DIR": (prefix / "lib/cmake/leptonica").as_posix(),
            "CMAKE_DISABLE_FIND_PACKAGE_PkgConfig": "ON",
            # This upstream define omits the TIFF-encoded font for debug images.
            "CMAKE_CXX_FLAGS": (
                common.get("CMAKE_CXX_FLAGS", "") + " -DTESSERACT_DISABLE_DEBUG_FONTS"
            ).strip(),
            "BUILD_TRAINING_TOOLS": "OFF",
            "DISABLED_LEGACY_ENGINE": "ON",
            "DISABLE_ARCHIVE": "ON",
            "DISABLE_CURL": "ON",
            "DISABLE_TIFF": "ON",
            "ENABLE_CCACHE": "OFF",
            "ENABLE_NATIVE": "OFF",
            "GRAPHICS_DISABLED": "ON",
            "INSTALL_CONFIGS": "OFF",
            "OPENMP_BUILD": "OFF",
        },
    ]

    if system == "Windows":
        manifest = Path(__file__).with_name("windows.manifest").resolve().as_posix()
        settings[-1]["CMAKE_EXE_LINKER_FLAGS"] = f'/MANIFEST:EMBED /MANIFESTINPUT:"{manifest}"'

    for source, options in zip(sources, settings, strict=True):
        build = work / (source.name + "-build")
        definitions = [f"-D{key}={value}" for key, value in (common | options).items()]
        subprocess.run(
            ["cmake", "-S", str(source), "-B", str(build), *generator, *definitions],
            check=True,
            env=environment,
        )
        subprocess.run(
            ["cmake", "--build", str(build), "--config", "Release", "--parallel", str(jobs)],
            check=True,
            env=environment,
        )
        install = ["cmake", "--install", str(build), "--config", "Release"]
        if system != "Windows" and source == sources[-1]:
            install.append("--strip")
        subprocess.run(install, check=True, env=environment)
    return prefix / "bin" / ("tesseract.exe" if system == "Windows" else "tesseract")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--archives", type=Path, help="Use these local source archives offline")
    parser.add_argument("--jobs", type=int, default=min(4, os.cpu_count() or 1))
    parser.add_argument("--static-gcc-runtime", action="store_true", help="Link GCC runtime for the Linux installer")
    args = parser.parse_args()
    if args.jobs < 1:
        parser.error("--jobs must be positive")
    if not hasattr(tarfile, "data_filter"):
        parser.error("Python with tarfile extraction filters is required")

    system, machine = platform.system(), platform.machine().lower()
    if system == "Darwin" and machine not in {"x86_64", "arm64"}:
        parser.error("macOS requires a native Intel or Apple Silicon compiler")
    if system == "Windows" and machine not in {"x86_64", "amd64"}:
        parser.error("Windows builds require x64")
    if system == "Linux" and machine not in {"x86_64", "amd64", "aarch64", "arm64"}:
        parser.error("Linux builds require x64 or arm64")
    if system not in {"Darwin", "Linux", "Windows"}:
        parser.error("Unsupported build platform")
    if args.static_gcc_runtime and system != "Linux":
        parser.error("--static-gcc-runtime is only available on Linux")

    try:
        runtime_notices = {}
        if args.static_gcc_runtime:
            gcc = subprocess.check_output(["g++", "-dumpversion"], text=True).strip().split(".")[0]
            runtime_notices = {
                "gcc-runtime-COPYRIGHT": Path(f"/usr/share/doc/gcc-{gcc}-base/copyright"),
                "gcc-runtime-GPL-3": Path("/usr/share/common-licenses/GPL-3"),
            }
            for notice in runtime_notices.values():
                if not notice.is_file():
                    raise ValueError(f"Static GCC linkage requires its runtime notice: {notice}")
        with tempfile.TemporaryDirectory(prefix="900pdf-ocr-") as temporary:
            work = Path(temporary).resolve()
            sources = unpack_sources(work, args.archives)
            executable = build_libraries(
                work, sources, system, machine, args.jobs, args.static_gcc_runtime
            )
            notices = args.output / "notices"
            notices.mkdir(parents=True, exist_ok=True)
            for source in sources:
                for name, notice in SOURCES[source.name][2].items():
                    shutil.copyfile(source / name, notices / notice)
            for name, notice in runtime_notices.items():
                shutil.copyfile(notice, notices / name)
            target = args.output / ("900pdf-ocr" + executable.suffix)
            shutil.copyfile(executable, target)
            target.chmod(0o755)
    except (OSError, ValueError, tarfile.TarError, subprocess.CalledProcessError) as error:
        sys.exit(f"OCR build failed: {error}")


if __name__ == "__main__":
    main()
