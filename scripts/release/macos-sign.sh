#!/usr/bin/env bash
set -euo pipefail

case "${1:-}" in
  configure)
    for name in APPLE_CERTIFICATE APPLE_CERTIFICATE_PASSWORD APPLE_SIGNING_IDENTITY APPLE_ID APPLE_PASSWORD APPLE_TEAM_ID APPLE_CERTIFICATE_SHA256; do
      if [[ -z "${!name:-}" ]]; then
        echo "$name is required for signed and notarized macOS builds" >&2
        exit 1
      fi
    done
    keychain="$RUNNER_TEMP/900pdf-signing.keychain-db"
    keychain_password="$(openssl rand -hex 32)"
    cert="$(mktemp "$RUNNER_TEMP/900pdf-certificate.XXXXXX")"
    trap 'rm -f "$cert"' EXIT
    chmod 600 "$cert"
    printf '%s' "$APPLE_CERTIFICATE" | base64 --decode > "$cert"
    security create-keychain -p "$keychain_password" "$keychain"
    security set-keychain-settings -l -u -t 7200 "$keychain"
    security unlock-keychain -p "$keychain_password" "$keychain"
    security import "$cert" -k "$keychain" -P "$APPLE_CERTIFICATE_PASSWORD" -T /usr/bin/codesign
    security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$keychain_password" "$keychain"
    security list-keychains -d user -s "$keychain"
    ;;
  pdfium)
    node scripts/stage-pdfium.mjs
    python scripts/release/verify.py staged-pdfium "$RELEASE_TARGET"
    case "$RELEASE_TARGET" in
      macos-x64) target=macos-x86_64 ;;
      macos-arm64) target=macos-aarch64 ;;
      *) exit 1 ;;
    esac
    codesign --force --timestamp --options runtime --sign "$APPLE_SIGNING_IDENTITY" \
      "${PDFIUM_STAGING_DIR:-src-tauri/resources/pdfium-bundle}/$target/libpdfium.dylib"
    ;;
  *) exit 1 ;;
esac
