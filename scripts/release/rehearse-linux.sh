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
step='disposable signing setup'
cleanup() {
    local status=$?
    if (( status != 0 )) && [[ -n $step ]]; then
        echo "Linux rehearsal failed during $step (exit $status)." >&2
    fi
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
    # Do not route generated identities, fingerprints or keyring paths to the job log.
    gpg --no-options --batch --no-auto-key-retrieve "$@" 2>/dev/null
}

export GNUPGHOME="$scratch/gpg-sign"
mkdir -- "$GNUPGHOME" "$scratch/gpg-generate" "$scratch/gpg-public"
export LINUX_GPG_PASSPHRASE
LINUX_GPG_PASSPHRASE=$(python3 -c 'import secrets; print(secrets.token_hex(24))')
printf '%s\n' "$LINUX_GPG_PASSPHRASE" | gpg_local --homedir "$scratch/gpg-generate" >/dev/null \
    --pinentry-mode loopback --passphrase-fd 0 --quick-gen-key \
    '900PDF disposable rehearsal' ed25519 sign 1d

export LINUX_GPG_FINGERPRINT
LINUX_GPG_FINGERPRINT=$(gpg_local --homedir "$scratch/gpg-generate" --with-colons --list-secret-keys |
    awk -F: '$1 == "fpr" { print $10 }')
[[ $LINUX_GPG_FINGERPRINT =~ ^[0-9A-F]{40}$ ]] || fail 'Expected one temporary signing key'
step='disposable signing import'
# Import as in the release job, streaming the encrypted export without writing a key file.
printf '%s\n' "$LINUX_GPG_PASSPHRASE" | gpg_local --homedir "$scratch/gpg-generate" \
    --pinentry-mode loopback --passphrase-fd 0 --armor --export-secret-keys "$LINUX_GPG_FINGERPRINT" |
    gpg_local --import >/dev/null
gpgconf --homedir "$scratch/gpg-generate" --kill gpg-agent
rm -rf -- "$scratch/gpg-generate"

step='package verification and disposable signing'
verified="$scratch/verified"
python3 -B scripts/release/verify.py verify "src-tauri/target/$TAURI_TARGET/release/bundle" \
    linux-x64 "$RELEASE_TAG" "$verified" "$RELEASE_COMMIT" 2>/dev/null
unset LINUX_GPG_PASSPHRASE
step='public key import'
gpg_local --armor --export "$LINUX_GPG_FINGERPRINT" | gpg_local --homedir "$scratch/gpg-public" --import >/dev/null
gpgconf --homedir "$GNUPGHOME" --kill gpg-agent
rm -rf -- "$GNUPGHOME"
export GNUPGHOME="$scratch/gpg-public"

secret_keys=$(gpg_local --with-colons --list-secret-keys | awk -F: '$1 == "sec" || $1 == "ssb" { print $1 }')
[[ -z $secret_keys ]] || fail 'The verification keyring must contain public keys only'
step=''

# Pin the verified manifest before exercising the single-platform download layout.
checksums_sha256=$(PYTHONPATH=scripts/release python3 -B - "$verified" "$RELEASE_TAG" "$RELEASE_COMMIT" <<'PY'
from pathlib import Path
import sys

from check_linux_delivery import manifest_pin

print(manifest_pin(Path(sys.argv[1]), sys.argv[2], sys.argv[3]))
PY
)
collected="$scratch/collected"
python3 -B scripts/release/verify.py collect "$verified" "$collected" "$RELEASE_TAG" "$RELEASE_COMMIT" --profile linux-only
check_delivery() {
    python3 -B scripts/release/check_linux_delivery.py "$collected" "${RELEASE_TAG#v}" "$checksums_sha256"
}
check_delivery
deb="$collected/900PDF_${RELEASE_TAG#v}_linux-x64.deb"
appimage="$collected/900PDF_${RELEASE_TAG#v}_linux-x64.AppImage"
# Collection copies file bytes only. Restore execution for the ordinary runner.
chmod u+x -- "$appimage"
step='public-key-only signature and changed-byte checks'
PYTHONPATH=scripts/release python3 -B - "$deb" "$appimage" "$scratch" "$LINUX_GPG_FINGERPRINT" 2>/dev/null <<'PY'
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
step=''
(cd "$collected" && sha256sum -- "${deb##*/}" "${appimage##*/}")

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
    grep -Fq "900PDF v${RELEASE_TAG#v} starting (release)" "$scratch/$format/gui.log" ||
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
    "installed|${RELEASE_TAG#v}|amd64" ]] || fail 'Unexpected installed package status, version or architecture'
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
bash scripts/release/linux-compat.sh "$collected" "${RELEASE_TAG#v}" "$checksums_sha256" "$fixture" "$scratch" || result=1
check_delivery
exit "$result"
