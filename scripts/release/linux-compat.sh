#!/usr/bin/env bash
# Test the already verified packages without rebuilding them for either distro.
set -euo pipefail

[[ ${RUNNER_ENVIRONMENT:-} == github-hosted ]] || { echo 'Use a disposable hosted runner' >&2; exit 1; }
deb=$1 appimage=$2 fixture=$3 scratch=$4
script_dir=$(cd -- "$(dirname -- "$0")" && pwd -P)
probe="$scratch/container-probe"
context="$scratch/container-build"
install -d -m 0755 "$probe" "$context"
install -m 0644 "$deb" "$probe/900PDF.deb"
install -m 0755 "$appimage" "$probe/900PDF.AppImage"
install -m 0644 "$fixture" "$probe/rehearsal.pdf"
install -m 0644 "$script_dir"/{linux-compat-container.sh,linux-compat-smoke.sh,check_linux_render.py,smoke_packaged_ocr.py} "$probe/"

images=()
cleanup() {
    local status=$?
    local image
    for image in "${images[@]}"; do
        docker image rm "$image" >/dev/null || status=1
    done
    exit "$status"
}
trap cleanup EXIT

rehearse_base() {
    local base=$1 label=$2 format
    local image="900pdf-compat:$label-$$"
    local status=0
    echo "Preparing $base amd64 runtime before taking the test offline."
    if ! timeout --kill-after=15s 8m docker build --platform linux/amd64 \
        --build-arg "BASE=$base" --file "$script_dir/linux-compat.Dockerfile" --tag "$image" "$context"; then
        echo "Could not prepare $base runtime" >&2
        return 1
    fi
    images+=("$image")
    for format in deb appimage; do
        echo "Testing $format from Ubuntu 24.04 on $base amd64 with networking disabled."
        if ! timeout --kill-after=15s 4m docker run --rm --init --platform linux/amd64 \
            --network none --security-opt no-new-privileges --shm-size=256m \
            --mount "type=bind,src=$probe,dst=/probe,readonly" "$image" \
            bash /probe/linux-compat-container.sh "$base" "$format"; then
            echo "$base $format failed compatibility verification." >&2
            status=1
        fi
    done
    return "$status"
}

status=0
rehearse_base ubuntu:22.04 ubuntu-22.04 || status=1
rehearse_base debian:12 debian-12 || status=1
exit "$status"
