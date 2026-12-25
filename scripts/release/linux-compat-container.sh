#!/usr/bin/env bash
set -euo pipefail
umask 022

base=$1 format=$2
. /etc/os-release
[[ "$ID:$VERSION_ID" == "$base" && $(dpkg --print-architecture) == amd64 ]] || {
    echo "Expected $base amd64, got $ID:$VERSION_ID $(dpkg --print-architecture)" >&2
    exit 1
}
[[ $EUID == 0 && ! -e /usr/bin/ninehundredpdf && ! -e /usr/lib/900PDF ]] || {
    echo 'Need a clean disposable runtime container' >&2
    exit 1
}
if command -v tesseract >/dev/null || [[ -e /usr/share/tessdata || -e /usr/share/tesseract-ocr ]]; then
    echo 'The compatibility container must start without system Tesseract or tessdata' >&2
    exit 1
fi
echo "$PRETTY_NAME $(dpkg --print-architecture)"
getconf GNU_LIBC_VERSION
dpkg-query -W libwebkit2gtk-4.1-0 libssl3

loader_diagnostics() {
    local binary
    for binary in "$@"; do
        echo "Loader diagnostics for $binary:" >&2
        ldd "$binary" >&2 || true
        readelf --version-info "$binary" | awk '/Name: GLIBC_/ { print $3 }' | sort -Vu | tail -n 8 >&2 || true
    done
}

scratch=$(mktemp -d)
chmod 0755 "$scratch"
viewer=(setpriv --reuid 65534 --regid 65534 --clear-groups env -i PATH=/usr/bin:/bin)
case "$format" in
    deb)
        installer=/probe/900PDF.deb
        sha256sum -- "$installer"
        echo 'Debian package Depends:'
        dpkg-deb -f "$installer" Depends
        if ! dpkg --install "$installer"; then
            dpkg-deb -x "$installer" "$scratch/failed-package"
            loader_diagnostics "$scratch/failed-package/usr/bin/ninehundredpdf" \
                "$scratch/failed-package/usr/lib/900PDF/pdfium/linux-x86_64/libpdfium.so"
            exit 1
        fi
        package=$(dpkg-deb -f "$installer" Package)
        version=$(dpkg-deb -f "$installer" Version)
        [[ $package == 900pdf && $(dpkg-query -W -f='${db:Status-Status}|${Version}|${Architecture}' "$package") == \
            "installed|$version|amd64" ]] || { echo 'Unexpected Debian package status' >&2; exit 1; }
        [[ -z $(dpkg --verify "$package") ]] || { echo 'Installed Debian files failed verification' >&2; exit 1; }
        launcher=/usr/bin/ninehundredpdf
        library=/usr/lib/900PDF/pdfium/linux-x86_64/libpdfium.so
        ;;
    appimage)
        installer=/probe/900PDF.AppImage
        sha256sum -- "$installer"
        # AppImage extraction can create owner-only directories. The desktop
        # user must own the extracted tree just as it would on a real machine.
        install -d -o 65534 -g 65534 -m 0700 "$scratch/appimage"
        (cd "$scratch/appimage" && "${viewer[@]}" "$installer" --appimage-extract >/dev/null)
        launcher="$scratch/appimage/squashfs-root/AppRun"
        library="$scratch/appimage/squashfs-root/usr/lib/900PDF/pdfium/linux-x86_64/libpdfium.so"
        "${viewer[@]}" test -x "$launcher"
        "${viewer[@]}" test -r "$library"
        ;;
    *)
        echo "Unknown installer format: $format" >&2
        exit 1
        ;;
esac

install -d -o 65534 -g 65534 -m 0700 "$scratch/profile"
# Docker's default isolation blocks the nested WebKit sandbox. The synthetic
# viewer runs as nobody with no network, credentials or writable host mounts.
if ! "${viewer[@]}" \
    WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS=1 bash /probe/linux-compat-smoke.sh \
    "$scratch/profile" "$launcher" "$library" /probe/rehearsal.pdf; then
    loader_diagnostics "$launcher" "$library"
    exit 1
fi
echo "$base $format offline checks passed."
