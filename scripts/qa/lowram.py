#!/usr/bin/env python3
"""Generate synthetic PDFs and measure the native viewer in an offline Linux container."""

import argparse
from contextlib import suppress
import csv
import hashlib
import io
import json
import os
from pathlib import Path
from random import Random
import re
import shutil
import subprocess
import time


WIDTH, HEIGHT = 1280, 900
PAGE_COUNTS = {"text": 1000, "scan": 120}
SCAN_WIDTH, SCAN_HEIGHT = 1100, 1450
TILE_FIRST, TILE_SIZE = 320, 62
MARKER_LEFT, MARKER_TOP, MARKER_WIDTH = 35, 72, 553
CGROUP = Path("/sys/fs/cgroup")
COLORS = {
    "start": bytes((255, 0, 255)),
    "0": bytes((0, 255, 0)),
    "1": bytes((0, 0, 255)),
    "end": bytes((0, 255, 255)),
}


def run(*args, **kwargs):
    return subprocess.run(args, check=True, timeout=15, **kwargs).stdout


def cgroup_value(name):
    return (CGROUP / name).read_text().strip()


def cgroup_stats(name):
    return {key: int(value) for key, value in (line.split() for line in cgroup_value(name).splitlines())}


def sha256(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def elapsed_ms(start):
    return round((time.monotonic() - start) * 1000)


def page_code(page):
    return ["start", *f"{page:010b}", "end"]


def page_marker(page):
    x = MARKER_LEFT
    commands = []
    for symbol in page_code(page):
        width = 74 if symbol == "start" else 42 if symbol == "end" else 36
        red, green, blue = (channel // 255 for channel in COLORS[symbol])
        commands.append(f"{red} {green} {blue} rg {x} 664 {width} 56 re f")
        x += width + 7
    return "\n".join(commands)


def scan_tiles(page):
    # Put the page number in the JPEG, independently of the visible vector marker.
    for index, bit in enumerate(f"0110{page:010b}01"):
        column, row = index % 4, index // 4
        yield TILE_FIRST + column * TILE_SIZE, TILE_FIRST + row * TILE_SIZE, bit == "1"


def scan_image(page, random):
    pixels = bytearray(random.randbytes(SCAN_WIDTH * SCAN_HEIGHT))
    for x, y, bright in scan_tiles(page):
        stripe = bytes([238 if bright else 17]) * TILE_SIZE
        for row in range(y, y + TILE_SIZE):
            start = row * SCAN_WIDTH + x
            pixels[start:start + TILE_SIZE] = stripe
    return run("convert", "-size", f"{SCAN_WIDTH}x{SCAN_HEIGHT}", "-depth", "8", "gray:-", "-quality", "55", "jpg:-",
               input=pixels, capture_output=True)


def pdf_stream(data, attrs=""):
    return f"<< {attrs}/Length {len(data)} >>\nstream\n".encode() + data + b"\nendstream"


def pdf_objects(kind, count):
    raster = kind == "scan"
    step = 3 if raster else 2
    kids = " ".join(f"{4 + index * step} 0 R" for index in range(count))
    yield b"<< /Type /Catalog /Pages 2 0 R >>"
    yield f"<< /Type /Pages /Count {count} /Kids [{kids}] >>".encode()
    yield b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>"
    random = Random(900)
    for page in range(1, count + 1):
        number = 4 + (page - 1) * step
        image_ref = f" /XObject << /Im {number + 2} 0 R >>" if raster else ""
        yield ("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] "
               f"/Resources << /Font << /F1 3 0 R >>{image_ref} >> /Contents {number + 1} 0 R >>").encode()
        marker = page_marker(page)
        if raster:
            yield pdf_stream(f"q 468 0 0 617 72 30 cm /Im Do Q\n{marker}".encode())
            yield pdf_stream(scan_image(page, random), f"/Type /XObject /Subtype /Image /Width {SCAN_WIDTH} "
                             f"/Height {SCAN_HEIGHT} /ColorSpace /DeviceGray /BitsPerComponent 8 /Filter /DCTDecode ")
        else:
            yield pdf_stream(f"{marker}\n0 0 0 rg BT /F1 30 Tf 50 612 Td (Text page {page} of {count}) Tj ET".encode())


def write_fixture(path, kind, pages):
    offsets = []
    with path.open("xb") as output:
        output.write(b"%PDF-1.7\n%\xd3\xf4\xcc\xe1\n")
        for index, obj in enumerate(pdf_objects(kind, pages), 1):
            offsets.append(output.tell())
            output.write(f"{index} 0 obj\n".encode() + obj + b"\nendobj\n")
        xref = output.tell()
        count = len(offsets) + 1
        output.write(f"xref\n0 {count}\n0000000000 65535 f \n".encode())
        for offset in offsets:
            output.write(f"{offset:010d} 00000 n \n".encode())
        output.write(f"trailer\n<< /Size {count} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n".encode())
        os.fchmod(output.fileno(), 0o644)


def screenshot(*args):
    return run("import", "-window", "root", *args, capture_output=True)


def find_page_input():
    # Locate the real toolbar rather than assuming it fits on the first row.
    png = screenshot("-crop", f"{WIDTH}x110+0+0", "-resize", "200%", "png:-")
    tsv = run("tesseract", "stdin", "stdout", "--psm", "11", "tsv", input=png, capture_output=True).decode()
    for label in csv.DictReader(io.StringIO(tsv), delimiter="\t", quoting=csv.QUOTE_NONE):
        if label["text"].strip().lower() == "next":
            # The total page count sits between Next and the 44-pixel page input.
            return int(label["left"]) // 2 - 64, (int(label["top"]) + int(label["height"]) // 2) // 2
    raise RuntimeError("could not find Next in the native toolbar")


def marker_bounds(row, pattern):
    prefix = COLORS["start"] * 50
    start = row.find(prefix)
    while start >= 0 and start % 3:
        start = row.find(prefix, start + 1)
    if start < 0:
        return None

    end = start
    for symbol in pattern:
        color = COLORS[symbol]
        if symbol != "start":
            # At screen scale neighboring bars are separated by a white gap.
            # Advance only in complete RGB pixels, then consume the whole bar.
            run = color * 23
            offset = next((pixels * 3 for pixels in range(2, 22) if row.startswith(run, end + pixels * 3)), None)
            if offset is None:
                return None
            end += offset
        while row.startswith(color, end):
            end += 3
    return start // 3, end // 3


def visible_scan(pixels, page, y_marker, bounds):
    marker_left, marker_right = bounds
    scale = (marker_right - marker_left) / MARKER_WIDTH
    left = marker_left - MARKER_LEFT * scale
    top = y_marker - MARKER_TOP * scale
    for x, y, bright in scan_tiles(page):
        # Map JPEG pixel centers to the PDF's 468×617-point image rectangle.
        col = round(left + (72 + (x + TILE_SIZE / 2) * 468 / SCAN_WIDTH) * scale)
        row = round(top + (145 + (y + TILE_SIZE / 2) * 617 / SCAN_HEIGHT) * scale)
        if not (2 <= col < WIDTH - 2 and 2 <= row < HEIGHT - 2):
            return False
        sample = [pixels[(cy * WIDTH + cx) * 3] for cy in range(row - 2, row + 3) for cx in range(col - 2, col + 3)]
        accepted = range(207, 256) if bright else range(0, 49)
        if any(value not in accepted for value in sample):
            return False
    return True


def visible_page(pixels, pattern, scan_page=None):
    stride = 3 * WIDTH
    if len(pixels) != stride * HEIGHT:
        raise RuntimeError("invalid display capture")
    # A sidebar thumbnail is too narrow to contain these minimum solid runs.
    hits = []
    for y in range(82, 280, 5):
        row = pixels[y * stride:(y + 1) * stride]
        bounds = marker_bounds(row, pattern)
        if bounds is not None:
            hits.append((y, bounds))
    if len(hits) < 3:
        return False
    return scan_page is None or visible_scan(pixels, scan_page, *hits[0])


def wait_for_page(page, start, app, raster):
    marker = page_code(page)
    first = None
    while elapsed_ms(start) < 30_000 and app.poll() is None:
        if visible_page(screenshot("-depth", "8", "rgb:-"), marker, page if raster else None):
            # Report first observation only after a later capture confirms it.
            if first is not None:
                return first
            first = elapsed_ms(start)
        else:
            first = None
        time.sleep(0.15)
    raise RuntimeError(f"page {page} did not remain visible at viewer scale within 30 seconds")


def stop(process):
    if process is not None and process.poll() is None:
        process.terminate()
        try:
            process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            process.kill()
            process.wait(timeout=5)


def test_viewer(kind, binary, library, fixture, output):
    limits = {name: cgroup_value(name) for name in ("memory.max", "memory.swap.max", "cpu.max", "cpuset.cpus.effective")}
    if (limits["memory.max"], limits["memory.swap.max"], limits["cpu.max"]) != ("4294967296", "0", "200000 100000"):
        raise RuntimeError(f"unexpected runtime limits: {limits}")
    cpus = re.fullmatch(r"(\d+)([,-])(\d+)", limits["cpuset.cpus.effective"])
    if cpus is None or (cpus[2] == "-" and int(cpus[3]) != int(cpus[1]) + 1):
        raise RuntimeError(f"expected exactly two available CPUs: {limits}")
    # Some kernels expose inactive tunnel devices in an otherwise empty namespace.
    active_interfaces = sorted(path.parent.name for path in Path("/sys/class/net").glob("*/flags")
                               if int(path.read_text().strip(), 16) & 1)
    if active_interfaces != ["lo"]:
        raise RuntimeError(f"expected only an active loopback interface, got {active_interfaces}")

    count = PAGE_COUNTS[kind]
    machine = os.uname().machine
    target = {"aarch64": "linux-arm64", "x86_64": "linux-x86_64"}[machine]
    resources = Path("/usr/lib/900PDF/pdfium") / target
    resources.mkdir(parents=True, exist_ok=True)
    installed = resources / "libpdfium.so"
    shutil.copyfile(library, installed)
    os.chmod(installed, 0o644)
    report = {
        "case": kind, "architecture": machine, "distribution": Path("/etc/debian_version").read_text().strip(),
        "kernel": os.uname().release, "active_network_interfaces": active_interfaces,
        "webkitgtk": run("dpkg-query", "-W", "-f=${Version}", "libwebkit2gtk-4.1-0", text=True, capture_output=True),
        "limits": limits, "binary_sha256": sha256(binary), "pdfium_sha256": sha256(library),
        "fixture_sha256": sha256(fixture), "fixture_bytes": fixture.stat().st_size, "pages": count, "checks": [],
    }
    os.environ["DISPLAY"] = ":77"
    os.environ["LC_ALL"] = "C.UTF-8"
    app = display = None
    scenario_start = time.monotonic()
    try:
        with (output / "display.log").open("w") as display_log, (output / "native.log").open("w") as native_log:
            display = subprocess.Popen(["Xvfb", ":77", "-screen", "0", f"{WIDTH}x{HEIGHT}x24", "-nolisten", "tcp", "-ac"],
                                       stdout=display_log, stderr=subprocess.STDOUT)
            for attempt in range(60):
                if Path("/tmp/.X11-unix/X77").is_socket():
                    break
                if display.poll() is not None or attempt == 59:
                    raise RuntimeError("isolated Xvfb did not start")
                time.sleep(0.1)

            profile = Path("/tmp/900pdf-qa-profile")
            profile.mkdir(mode=0o700)
            shutil.chown(profile, user="nobody", group="nogroup")
            report["memory_before_app_bytes"] = int(cgroup_value("memory.current"))
            start = time.monotonic()
            app = subprocess.Popen([
                "runuser", "-u", "nobody", "--", "env", "-i", "PATH=/usr/bin:/bin", "DISPLAY=:77", "LC_ALL=C.UTF-8",
                f"HOME={profile}", f"XDG_DATA_HOME={profile}/data", f"XDG_CACHE_HOME={profile}/cache",
                "GDK_BACKEND=x11", "LIBGL_ALWAYS_SOFTWARE=1", "WEBKIT_DISABLE_DMABUF_RENDERER=1",
                "RUST_LOG=info", "timeout", "150s", binary, fixture,
            ], stdout=native_log, stderr=subprocess.STDOUT)
            for index, page in enumerate((1, count, count // 2, 1, count, 1)):
                if index:
                    if index == 1:
                        x, y = find_page_input()
                    run("xdotool", "mousemove", str(x), str(y), "click", "1", "key", "--clearmodifiers", "ctrl+a")
                    run("xdotool", "type", "--clearmodifiers", str(page))
                    start = time.monotonic()
                    run("xdotool", "key", "--clearmodifiers", "Return")
                duration = wait_for_page(page, start, app, kind == "scan")
                report["checks"].append({"page": page, "visible_ms": duration, "memory_bytes": int(cgroup_value("memory.current"))})
                print(f"{kind} page {page} verified at viewer scale after {duration} ms", flush=True)
            if sha256(fixture) != report["fixture_sha256"]:
                raise RuntimeError("fixture bytes changed")
            if f"pdfium library loaded from {installed}" not in (output / "native.log").read_text():
                raise RuntimeError("app did not report loading the intended PDFium library")
            if any(value for name, value in cgroup_stats("memory.events").items() if name.startswith("oom")):
                raise RuntimeError("an out-of-memory event occurred")
            report["passed"] = True
    except Exception:
        report["passed"] = False
        if display is not None and display.poll() is None:
            with suppress(subprocess.SubprocessError):
                screenshot(str(output / "failure.png"))
        raise
    finally:
        report["total_ms"] = elapsed_ms(scenario_start)
        report["memory_peak_bytes"] = int(cgroup_value("memory.peak"))
        report["memory_events"] = cgroup_stats("memory.events")
        report["cpu_stats"] = cgroup_stats("cpu.stat")
        stop(app)
        stop(display)
        (output / "report.json").write_text(json.dumps(report, indent=2) + "\n")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    steps = parser.add_subparsers(dest="step", required=True)
    fixtures = steps.add_parser("fixtures", help="make the two synthetic PDFs outside the measured containers")
    fixtures.add_argument("destination", type=Path)
    test = steps.add_parser("test", help="exercise one fixture in a fresh constrained container")
    test.add_argument("kind", choices=PAGE_COUNTS)
    for arg in ("binary", "library", "fixture", "destination"):
        test.add_argument(arg, type=Path)
    args = parser.parse_args()
    if args.step == "fixtures":
        for kind, pages in PAGE_COUNTS.items():
            write_fixture(args.destination / f"{kind}.pdf", kind, pages)
    else:
        test_viewer(args.kind, args.binary, args.library, args.fixture, args.destination)


if __name__ == "__main__":
    main()
