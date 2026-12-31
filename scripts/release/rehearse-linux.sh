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
step='disposable signing setup'
cleanup() {
    local status=$?
    if (( status != 0 )) && [[ -n $step ]]; then
        echo "Linux rehearsal failed during $step (exit $status)." >&2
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

bash scripts/release/linux-install-smoke.sh "$collected" "${RELEASE_TAG#v}" "$checksums_sha256" "$scratch"
