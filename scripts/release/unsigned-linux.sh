#!/usr/bin/env bash
# Verify and test the unsigned downloads without invoking a signing rehearsal.
set -euo pipefail
umask 077

fail() {
    echo "$*" >&2
    exit 1
}

[[ ${RUNNER_ENVIRONMENT:-} == github-hosted ]] || fail 'Use a disposable GitHub-hosted runner'
[[ -z ${LINUX_GPG_PRIVATE_KEY:-} && -z ${LINUX_GPG_PASSPHRASE:-} && -z ${LINUX_GPG_FINGERPRINT:-} ]] ||
    fail 'Unsigned Linux downloads must not receive signing configuration'
[[ $(uname -s) == Linux && $(dpkg --print-architecture) == amd64 ]] || fail 'Linux amd64 is required'
[[ ${TAURI_TARGET:?} == x86_64-unknown-linux-gnu ]] || fail 'Unexpected Linux target'
[[ ${RELEASE_COMMIT:?} =~ ^[0-9a-f]{40}$ ]] || fail 'Expected a full release commit SHA'
: "${RELEASE_TAG:?}"
[[ ! -e staged && ! -L staged ]] || fail 'The staging destination already exists'
(( EUID != 0 )) || fail 'Run as an ordinary user with passwordless sudo'
sudo -n true

scratch=$(mktemp -d "${RUNNER_TEMP:?}/900pdf-linux.XXXXXX")
trap 'rm -rf -- "$scratch"' EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
collected="$scratch/collected"
bundle="src-tauri/target/$TAURI_TARGET/release/bundle"
checksums_sha256=$(python3 -B scripts/release/unsigned_linux.py prepare "$bundle" "$collected" "$RELEASE_TAG")
bash scripts/release/linux-install-smoke.sh "$collected" "${RELEASE_TAG#v}" "$checksums_sha256" "$scratch" --unsigned
python3 -B scripts/release/unsigned_linux.py stage "$collected" "$RELEASE_TAG" "$checksums_sha256" staged
