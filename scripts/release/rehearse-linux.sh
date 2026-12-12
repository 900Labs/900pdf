#!/usr/bin/env bash
set -euo pipefail
umask 077

fail() {
    echo "$*" >&2
    exit 1
}

[[ ${RUNNER_ENVIRONMENT:-} == github-hosted ]] || fail 'Use a disposable GitHub-hosted runner'
[[ -z ${LINUX_GPG_PRIVATE_KEY:-} && -z ${LINUX_GPG_PASSPHRASE:-} ]] || fail 'Unexpected release credentials'
[[ $(uname -s) == Linux && $(dpkg --print-architecture) == amd64 ]] || fail 'Linux amd64 is required'
[[ ${TAURI_TARGET:?} == x86_64-unknown-linux-gnu ]] || fail 'Unexpected Linux target'
[[ ${RELEASE_COMMIT:?} =~ ^[0-9a-f]{40}$ ]] || fail 'Expected a full release commit SHA'
: "${RELEASE_TAG:?}"
(( EUID != 0 )) || fail 'Run as an ordinary user with passwordless sudo'
sudo -n true

scratch=$(mktemp -d "${RUNNER_TEMP:-/tmp}/900pdf-linux.XXXXXX")
package_to_remove=''
cleanup() {
    local status=$?
    if [[ -n "$package_to_remove" ]] && dpkg-query -W "$package_to_remove" >/dev/null 2>&1; then
        sudo -n dpkg --purge "$package_to_remove" || status=1
    fi
    for keyring in "$scratch"/gpg-*; do
        if [[ -d "$keyring" ]]; then
            gpgconf --homedir "$keyring" --kill gpg-agent || status=1
        fi
    done
    rm -rf -- "$scratch" || status=1
    exit "$status"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

gpg_local() {
    gpg --no-options --batch --no-auto-key-retrieve "$@"
}

export GNUPGHOME="$scratch/gpg-sign"
mkdir -- "$GNUPGHOME" "$scratch/gpg-generate" "$scratch/gpg-public"
export LINUX_GPG_PASSPHRASE
LINUX_GPG_PASSPHRASE=$(python3 -c 'import secrets; print(secrets.token_hex(24))')
printf '%s\n' "$LINUX_GPG_PASSPHRASE" | gpg_local --homedir "$scratch/gpg-generate" \
    --pinentry-mode loopback --passphrase-fd 0 --quick-gen-key \
    '900PDF disposable rehearsal <rehearsal@example.invalid>' ed25519 sign 1d

export LINUX_GPG_FINGERPRINT
LINUX_GPG_FINGERPRINT=$(gpg_local --homedir "$scratch/gpg-generate" --with-colons --list-secret-keys |
    awk -F: '$1 == "fpr" { print $10 }')
[[ $LINUX_GPG_FINGERPRINT =~ ^[0-9A-F]{40}$ ]] || fail 'Expected one temporary signing key'
# Import as in the release job, streaming the encrypted export without writing a key file.
printf '%s\n' "$LINUX_GPG_PASSPHRASE" | gpg_local --homedir "$scratch/gpg-generate" \
    --pinentry-mode loopback --passphrase-fd 0 --armor --export-secret-keys "$LINUX_GPG_FINGERPRINT" |
    gpg --batch --import
gpgconf --homedir "$scratch/gpg-generate" --kill gpg-agent
rm -rf -- "$scratch/gpg-generate"

verified="$scratch/verified"
python3 -B scripts/release/verify.py verify "src-tauri/target/$TAURI_TARGET/release/bundle" \
    linux-x64 "$RELEASE_TAG" "$verified" "$RELEASE_COMMIT"
unset LINUX_GPG_PASSPHRASE
gpg_local --armor --export "$LINUX_GPG_FINGERPRINT" | gpg_local --homedir "$scratch/gpg-public" --import
gpgconf --homedir "$GNUPGHOME" --kill gpg-agent
rm -rf -- "$GNUPGHOME"
export GNUPGHOME="$scratch/gpg-public"

deb="$verified/900PDF_${RELEASE_TAG#v}_linux-x64.deb"
appimage="$verified/900PDF_${RELEASE_TAG#v}_linux-x64.AppImage"
PYTHONPATH=scripts/release python3 -B - "$deb" "$appimage" "$scratch" "$LINUX_GPG_FINGERPRINT" <<'PY'
from pathlib import Path
from shutil import copyfile
from subprocess import CalledProcessError
import sys

from verify import embedded_appimage_signature, require, verify_gpg

deb, appimage, scratch = map(Path, sys.argv[1:4])
fingerprint = sys.argv[4]


def reject_changed(check, *args):
    try:
        check(*args)
    except CalledProcessError as error:
        require("[GNUPG:] BADSIG " in error.stdout, "Expected a changed-byte signature failure")
    else:
        raise ValueError("A changed installer passed signature verification")


for installer in (deb, appimage):
    signature = installer.with_suffix(installer.suffix + ".asc")
    verify_gpg(installer, signature, fingerprint)
    changed = scratch / f"changed{installer.suffix}"
    copyfile(installer, changed)
    with changed.open("ab") as stream:
        stream.write(b"changed\n")
    reject_changed(verify_gpg, changed, signature, fingerprint)
    if installer == appimage:
        embedded_appimage_signature(installer, scratch, fingerprint, sign=False)
        reject_changed(embedded_appimage_signature, changed, scratch, fingerprint, False)
    changed.unlink()
print("Public-key-only detached and embedded checks passed and rejected changed installer bytes.")
PY
sha256sum -- "$deb" "$appimage"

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

offline_smoke() {
    local format=$1 launcher=$2 library=$3 profile="$scratch/$1"
    library=$(realpath -e -- "$library")
    mkdir -p -- "$profile"/{home,cache,config,data,runtime,tmp}
    # Create an empty network namespace as root, then run all GUI work as the runner.
    if ! sudo -n unshare --net -- bash -c '
        set -eu
        ip link set lo up
        exec setpriv --reuid "$1" --regid "$2" --clear-groups env -i \
            PATH=/usr/bin:/bin LC_ALL=C.UTF-8 GDK_BACKEND=x11 LIBGL_ALWAYS_SOFTWARE=1 \
            WEBKIT_DISABLE_DMABUF_RENDERER=1 RUST_LOG=info \
            HOME="$3/home" TMPDIR="$3/tmp" XDG_CONFIG_HOME="$3/config" \
            XDG_CACHE_HOME="$3/cache" XDG_DATA_HOME="$3/data" XDG_RUNTIME_DIR="$3/runtime" \
            timeout --kill-after=5s 90s \
            xvfb-run -a -s "-screen 0 1280x900x24 -nolisten tcp" dbus-run-session -- bash -s -- "$3" "$4" "$5" "$6"
    ' bash "$(id -u)" "$(id -g)" "$profile" "$launcher" "$library" "$fixture" <<'SMOKE'
set -euo pipefail
profile=$1 launcher=$2 library=$3 fixture=$4
render_check="$PWD/scripts/release/check_linux_render.py"
cd "$profile"
"$launcher" "$fixture" >gui.log 2>&1 &
app=$!
trap 'kill "$app" 2>/dev/null || true; wait "$app" 2>/dev/null || true' EXIT
deadline=$((SECONDS + 60))
until xdotool search --onlyvisible --name '900PDF' >/dev/null 2>&1 &&
    grep -Fq "pdfium library loaded from $library" gui.log &&
    grep -Fq "pages=1, title='900PDF offline rehearsal'" gui.log &&
    import -window root -depth 8 rgb:- | python3 -B "$render_check"; do
    kill -0 "$app" && ((SECONDS < deadline)) || exit 1
    sleep 0.5
done
python3 - "$fixture" "$profile" <<'PY'
import json
from pathlib import Path
import sys

fixture, profile = sys.argv[1], Path(sys.argv[2])
operation = {"kind": "exportText", "inputPath": fixture, "format": "txt", "outputPath": str(profile / "export.txt")}
(profile / "plan.json").write_text(json.dumps({"jobs": [{"id": "offline", "operation": operation}]}))
PY
"$launcher" batch --plan "$profile/plan.json" --json >export.log 2>&1
grep -Fq '900PDF offline rehearsal' export.txt
SMOKE
    then
        for log in "$profile/gui.log" "$profile/export.log"; do
            if [[ -f "$log" ]]; then cat "$log" >&2; fi
        done
        fail "$format offline window, render or text export failed"
    fi
    echo "$format displayed the PDF marker at viewer scale and exported the expected text offline."
}

package=$(dpkg-deb --field "$deb" Package)
[[ $package == 900pdf ]] || fail "Unexpected Debian package name: $package"
installed_app=/usr/bin/ninehundredpdf
installed_pdfium=/usr/lib/900PDF/pdfium
if dpkg-query -W "$package" >/dev/null 2>&1 || [[ -e "$installed_app" || -L "$installed_app" ||
    -e /usr/lib/900PDF || -L /usr/lib/900PDF ]]; then
    fail 'The Debian rehearsal needs a clean installation target'
fi
package_to_remove=$package
sudo -n dpkg --install "$deb"
[[ $(dpkg-query -W -f='${db:Status-Status}|${Version}|${Architecture}' "$package") == \
    "installed|${RELEASE_TAG#v}|amd64" ]] || fail 'Unexpected installed package status, version or architecture'
dpkg_verification=$(sudo -n dpkg --verify "$package")
[[ -z $dpkg_verification ]] || fail "Installed Debian files failed dpkg verification: $dpkg_verification"
dpkg-deb -x "$deb" "$scratch/extracted-deb"
cmp "$installed_app" "$scratch/extracted-deb$installed_app"
PYTHONPATH=scripts/release python3 -B - "$installed_pdfium" <<'PY'
from pathlib import Path
import sys

from verify import require_binary_arch, verify_pdfium

require_binary_arch(verify_pdfium(Path(sys.argv[1]), "linux-x64"), "linux-x64")
PY
offline_smoke deb "$installed_app" "$installed_pdfium/linux-x86_64/libpdfium.so"
sudo -n dpkg --purge "$package"
package_to_remove=''
if dpkg-query -W "$package" >/dev/null 2>&1 || [[ -e "$installed_app" || -L "$installed_app" ||
    -e "$installed_pdfium" || -L "$installed_pdfium" ]]; then
    fail 'The Debian package or its files remain after purge'
fi
echo 'Debian package installed bytes verified and package removed.'

# Exercise AppRun without FUSE on a hosted runner, after removing the installed Debian copy.
(cd "$scratch" && "$appimage" --appimage-extract >/dev/null)
offline_smoke appimage "$scratch/squashfs-root/AppRun" \
    "$scratch/squashfs-root/usr/lib/900PDF/pdfium/linux-x86_64/libpdfium.so"
