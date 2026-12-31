#!/usr/bin/env bash
# Test the same pinned bytes on the hosted runner and in clean offline guests.
set -euo pipefail
umask 077

fail() {
    echo "$*" >&2
    exit 1
}

[[ ${RUNNER_ENVIRONMENT:-} == github-hosted && $EUID != 0 ]] || fail 'Use an ordinary user on a disposable hosted runner'
[[ $# == 4 || ( $# == 5 && $5 == --unsigned ) ]] || fail 'Unexpected Linux delivery arguments'
collected=$1 version=$2 checksums_sha256=$3 scratch=$4
shift 4
delivery_options=("$@")
check_delivery() {
    python3 -B scripts/release/check_linux_delivery.py "$collected" "$version" "$checksums_sha256" "${delivery_options[@]}"
}
check_delivery
deb="$collected/900PDF_${version}_linux-x64.deb"
appimage="$collected/900PDF_${version}_linux-x64.AppImage"
package_to_remove=''
cleanup() {
    local status=$?
    if [[ -n "$package_to_remove" ]] && dpkg-query -W "$package_to_remove" >/dev/null 2>&1; then
        sudo -n dpkg --purge "$package_to_remove" || status=1
    fi
    exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

fixture="$scratch/rehearsal.pdf"
python3 -B - "$fixture" <<'PY'
from pathlib import Path
import sys

# Match these bars at viewer scale in check_linux_render.py.
text = (b"BT /F1 24 Tf 72 650 Td (900PDF offline rehearsal) Tj ET\n"
        b"q 1 0 1 rg 72 550 180 60 re f 0 1 0 rg 252 550 180 60 re f Q\n")
objects = [
    b"<< /Type /Catalog /Pages 2 0 R >>",
    b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
    b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Contents 4 0 R"
    b" /Resources << /Font << /F1 5 0 R >> >> >>",
    f"<< /Length {len(text)} >>\nstream\n".encode() + text + b"endstream",
    b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    b"<< /Title (900PDF offline rehearsal) >>",
]
pdf = bytearray(b"%PDF-1.4\n")
offsets = []
for index, entry in enumerate(objects, 1):
    offsets.append(len(pdf))
    pdf.extend(f"{index} 0 obj\n".encode() + entry + b"\nendobj\n")
xref = len(pdf)
pdf.extend(f"xref\n0 {len(objects) + 1}\n0000000000 65535 f \n".encode())
for offset in offsets:
    pdf.extend(f"{offset:010d} 00000 n \n".encode())
pdf.extend(f"trailer\n<< /Size {len(objects) + 1} /Root 1 0 R /Info 6 0 R >>\nstartxref\n{xref}\n%%EOF\n".encode())
Path(sys.argv[1]).write_bytes(pdf)
PY

run_offline() {
    # Create an empty network namespace as root, then return to the runner user.
    sudo -n unshare --net -- bash -c '
        set -eu
        ip link set lo up
        uid=$1 gid=$2
        shift 2
        exec setpriv --reuid "$uid" --regid "$gid" --clear-groups env -i \
            PATH=/usr/bin:/bin bash "$@"
    ' bash "$(id -u)" "$(id -g)" "$@"
}

offline_smoke() {
    local format=$1 launcher=$2 library=$3
    run_offline "$PWD/scripts/release/linux-compat-smoke.sh" "$scratch/$format" "$launcher" "$library" "$fixture"
    grep -Fq "900PDF v$version starting (release)" "$scratch/$format/gui.log" ||
        fail "Unexpected $format version in offline launch"
    echo "$format offline checks passed on Ubuntu 24.04."
}

check_delivery
package=$(dpkg-deb --field "$deb" Package)
[[ $package == 900pdf ]] || fail "Unexpected Debian package name: $package"
installed_app=/usr/bin/ninehundredpdf
installed_ocr=/usr/bin/900pdf-ocr
installed_pdfium=/usr/lib/900PDF/pdfium
if dpkg-query -W "$package" >/dev/null 2>&1 || [[ -e "$installed_app" || -L "$installed_app" ||
    -e "$installed_ocr" || -L "$installed_ocr" ||
    -e /usr/lib/900PDF || -L /usr/lib/900PDF ]]; then
    fail 'The Debian rehearsal needs a clean installation target'
fi
package_to_remove=$package
sudo -n dpkg --install "$deb"
[[ $(dpkg-query -W -f='${db:Status-Status}|${Version}|${Architecture}' "$package") == \
    "installed|$version|amd64" ]] || fail 'Unexpected installed package status, version or architecture'
dpkg_verification=$(sudo -n dpkg --verify "$package")
[[ -z $dpkg_verification ]] || fail "Installed Debian files failed dpkg verification: $dpkg_verification"
dpkg-deb -x "$deb" "$scratch/extracted-deb"
cmp "$installed_app" "$scratch/extracted-deb$installed_app"
PYTHONPATH=scripts/release python3 -B - "$installed_app" "$installed_pdfium" <<'PY'
from pathlib import Path
import sys

from verify import require_binary_arch, verify_ocr, verify_pdfium

app, pdfium = map(Path, sys.argv[1:])
require_binary_arch(verify_pdfium(pdfium, "linux-x64"), "linux-x64")
verify_ocr(app, pdfium.parent / "ocr", "linux-x64")
PY
offline_smoke deb "$installed_app" "$installed_pdfium/linux-x86_64/libpdfium.so"
sudo -n dpkg --purge "$package"
package_to_remove=''
if dpkg-query -W "$package" >/dev/null 2>&1 || [[ -e "$installed_app" || -L "$installed_app" ||
    -e "$installed_ocr" || -L "$installed_ocr" || -e /usr/lib/900PDF/ocr || -L /usr/lib/900PDF/ocr ||
    -e "$installed_pdfium" || -L "$installed_pdfium" ]]; then
    fail 'The Debian package or its files remain after purge'
fi
echo 'Debian package installed bytes verified and package removed.'

# Exercise AppRun without FUSE on a hosted runner, after removing the installed Debian copy.
check_delivery
(cd "$scratch" && "$appimage" --appimage-extract >/dev/null)
offline_smoke appimage "$scratch/squashfs-root/AppRun" \
    "$scratch/squashfs-root/usr/lib/900PDF/pdfium/linux-x86_64/libpdfium.so"

result=0
run_offline "$PWD/scripts/release/linux-compat-fuse.sh" "$scratch/appimage-fuse" "$appimage" "$fixture" || result=1
bash scripts/release/linux-compat.sh "$collected" "$version" "$checksums_sha256" \
    "$fixture" "$scratch" "${delivery_options[@]}" || result=1
check_delivery
exit "$result"
