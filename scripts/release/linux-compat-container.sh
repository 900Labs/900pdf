#!/usr/bin/env bash
set -euo pipefail
umask 022

[[ $# == 4 || ( $# == 5 && $5 == --unsigned ) ]] || { echo 'Unexpected delivery arguments' >&2; exit 1; }
base=$1 format=$2 version=$3 checksums_sha256=$4
shift 4
delivery_options=("$@")
. /etc/os-release
[[ "$ID:$VERSION_ID" == "$base" && $(dpkg --print-architecture) == amd64 ]] || {
    echo "Expected $base amd64, got $ID:$VERSION_ID $(dpkg --print-architecture)" >&2
    exit 1
}
check_deb_absent() {
    local path
    if dpkg-query -W 900pdf >/dev/null 2>&1; then
        echo 'Found an unexpected Debian package registration' >&2
        exit 1
    fi
    for path in /usr/bin/ninehundredpdf /usr/bin/900pdf-ocr /usr/lib/900PDF "$@"; do
        if [[ -e $path || -L $path ]]; then
            echo 'Found an unexpected installed 900PDF file' >&2
            exit 1
        fi
    done
}
[[ $EUID == 0 ]] || { echo 'Need a disposable runtime container' >&2; exit 1; }
check_deb_absent
if command -v tesseract >/dev/null || [[ -e /usr/share/tessdata || -e /usr/share/tesseract-ocr ]]; then
    echo 'The compatibility container must start without system Tesseract or tessdata' >&2
    exit 1
fi
echo "$PRETTY_NAME $(dpkg --print-architecture)"
getconf GNU_LIBC_VERSION
if [[ $base == ubuntu:24.04 ]]; then
    dpkg-query -W libwebkit2gtk-4.1-0 libgtk-3-0t64 libssl3t64
else
    dpkg-query -W libwebkit2gtk-4.1-0 libgtk-3-0 libssl3
fi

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
# Neither the expected version nor the manifest digest comes from the mounted files.
check_delivery() {
    python3 -B /probe/check_linux_delivery.py /probe/collected "$version" "$checksums_sha256" "${delivery_options[@]}"
}
check_delivery
sha256sum /probe/rehearsal.pdf > "$scratch/fixture.sha256"
stem="/probe/collected/900PDF_${version}_linux-x64"
case "$format" in
    deb)
        installer="$stem.deb"
        package=$(dpkg-deb -f "$installer" Package)
        [[ $package == 900pdf && $(dpkg-deb -f "$installer" Version) == "$version" &&
            $(dpkg-deb -f "$installer" Architecture) == amd64 ]] || {
            echo 'Unexpected Debian package name, version or architecture' >&2
            exit 1
        }
        echo 'Debian package Depends:'
        dpkg-deb -f "$installer" Depends
        if ! dpkg --install "$installer"; then
            dpkg-deb -x "$installer" "$scratch/failed-package"
            loader_diagnostics "$scratch/failed-package/usr/bin/ninehundredpdf" \
                "$scratch/failed-package/usr/lib/900PDF/pdfium/linux-x86_64/libpdfium.so"
            exit 1
        fi
        [[ $(dpkg-query -W -f='${db:Status-Status}|${Version}|${Architecture}' "$package") == \
            "installed|$version|amd64" ]] || { echo 'Unexpected Debian package status' >&2; exit 1; }
        verification=$(dpkg --verify "$package")
        [[ -z $verification ]] || { echo 'Installed Debian files failed verification' >&2; exit 1; }
        # Remember every installed file and symlink, including desktop entries
        # and icons under shared directories that must survive package removal.
        dpkg-query -L "$package" > "$scratch/installed.list"
        payload=()
        while IFS= read -r path; do
            if [[ -L $path || ! -d $path ]]; then
                payload+=("$path")
            fi
        done < "$scratch/installed.list"
        (( ${#payload[@]} > 0 )) || { echo 'Empty Debian file list' >&2; exit 1; }
        launcher=/usr/bin/ninehundredpdf
        library=/usr/lib/900PDF/pdfium/linux-x86_64/libpdfium.so
        ;;
    appimage)
        installer="$stem.AppImage"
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
"${viewer[@]}" grep -Fq "900PDF v$version starting (release)" "$scratch/profile/gui.log" || {
    echo 'Unexpected running application version' >&2
    exit 1
}
if [[ $format == deb ]]; then
    dpkg --purge "$package"
    check_deb_absent "${payload[@]}"
    echo 'Debian package registration and files removed.'
fi
sha256sum --check --status "$scratch/fixture.sha256"
check_delivery
echo "$base $format offline checks passed."
