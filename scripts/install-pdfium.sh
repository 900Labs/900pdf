#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
RESOURCES_DIR="$ROOT_DIR/src-tauri/resources/pdfium"
PDFIUM_VERSION_PIN="7543"

if [[ "${PDFIUM_VERSION:-$PDFIUM_VERSION_PIN}" != "$PDFIUM_VERSION_PIN" ]]; then
  echo "Only PDFium $PDFIUM_VERSION_PIN is verified. Update the archive digests and notices to change versions." >&2
  exit 1
fi

os="$(uname -s)"
arch="$(uname -m)"
target="${PDFIUM_TARGET:-}"

if [[ -z "$target" ]]; then
  case "$os/$arch" in
    Darwin/arm64)
      target="macos-aarch64"
      ;;
    Darwin/x86_64)
      target="macos-x86_64"
      ;;
    Linux/x86_64)
      target="linux-x86_64"
      ;;
    Linux/aarch64)
      target="linux-arm64"
      ;;
    MINGW*/x86_64 | MSYS*/x86_64 | CYGWIN*/x86_64)
      target="windows-x86_64"
      ;;
    *)
      echo "Unsupported platform: $os/$arch" >&2
      echo "Set PDFIUM_TARGET to one of: macos-aarch64, macos-x86_64, linux-x86_64, linux-arm64, windows-x86_64" >&2
      exit 1
      ;;
  esac
fi

# Digests for the immutable chromium/7543 GitHub release assets.
case "$target" in
  macos-aarch64)
    asset="pdfium-mac-arm64.tgz"
    archive_sha256="41c269723b4711793de70ff34e65c00fa79907d6c023741837579e906b846faa"
    notice_platform="macos"
    library_path="lib/libpdfium.dylib"
    ;;
  macos-x86_64)
    asset="pdfium-mac-x64.tgz"
    archive_sha256="2510460ac106f14b884598a0da3f53a99e23d79512acf027c5e101c2bb2f26cb"
    notice_platform="macos"
    library_path="lib/libpdfium.dylib"
    ;;
  linux-x86_64)
    asset="pdfium-linux-x64.tgz"
    archive_sha256="9329a3c4b19b3c8d0a93af5440f44be84e4bd879a204e47b1a7a160e96809da4"
    notice_platform="linux"
    library_path="lib/libpdfium.so"
    ;;
  linux-arm64)
    asset="pdfium-linux-arm64.tgz"
    archive_sha256="4965a4c0b64c45b5edefa1072e2b483bf90b4d25d7deec44f104dcbdecf05c3e"
    notice_platform="linux"
    library_path="lib/libpdfium.so"
    ;;
  windows-x86_64)
    asset="pdfium-win-x64.tgz"
    archive_sha256="0b08b606792a6cc593426efdefc6622611bce446d9e0270743846956ea1554ca"
    notice_platform="windows"
    library_path="bin/pdfium.dll"
    ;;
  *)
    echo "Unsupported PDFIUM_TARGET: $target" >&2
    echo "Expected one of: macos-aarch64, macos-x86_64, linux-x86_64, linux-arm64, windows-x86_64" >&2
    exit 1
    ;;
esac

tmp_dir="$(mktemp -d)"
archive_path="$tmp_dir/$asset"
staged_library=""

cleanup() {
  if [[ -n "$staged_library" ]]; then
    rm -f "$staged_library"
  fi
  rm -rf "$tmp_dir"
}
trap cleanup EXIT

if [[ -n "${PDFIUM_ARCHIVE:-}" ]]; then
  cp "$PDFIUM_ARCHIVE" "$archive_path"
else
  archive_url="https://github.com/bblanchon/pdfium-binaries/releases/download/chromium%2F${PDFIUM_VERSION_PIN}/${asset}"
  echo "Downloading $archive_url"
  curl -fL "$archive_url" -o "$archive_path"
fi

if command -v sha256sum >/dev/null 2>&1; then
  actual_sha256="$(sha256sum < "$archive_path")"
else
  actual_sha256="$(shasum -a 256 < "$archive_path")"
fi
if [[ "${actual_sha256%% *}" != "$archive_sha256" ]]; then
  echo "SHA-256 mismatch for $asset (expected $archive_sha256, got ${actual_sha256%% *})." >&2
  exit 1
fi

tar -xzf "$archive_path" -C "$tmp_dir" LICENSE licenses "$library_path"
notices_dir="$RESOURCES_DIR/notices/$notice_platform"
if ! cmp -s "$tmp_dir/LICENSE" "$notices_dir/LICENSE" ||
   ! diff -qr "$tmp_dir/licenses" "$notices_dir/licenses"; then
  echo "Bundled PDFium notices do not match the verified $asset archive." >&2
  exit 1
fi

dest_dir="$RESOURCES_DIR/$target"
installed_library="$dest_dir/${library_path##*/}"
if cmp -s "$tmp_dir/$library_path" "$installed_library"; then
  echo "Verified existing $installed_library and bundled notices"
  exit 0
fi

mkdir -p "$dest_dir"
staged_library="$(mktemp "$dest_dir/.pdfium.XXXXXX")"
cp -p "$tmp_dir/$library_path" "$staged_library"
mv -f "$staged_library" "$installed_library"
echo "Installed verified $installed_library and confirmed bundled notices"
