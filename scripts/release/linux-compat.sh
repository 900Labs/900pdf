#!/usr/bin/env bash
# Test the already verified packages without rebuilding them for either distro.
set -euo pipefail

[[ ${RUNNER_ENVIRONMENT:-} == github-hosted ]] || { echo 'Use a disposable hosted runner' >&2; exit 1; }
[[ $# == 5 || ( $# == 6 && $6 == --unsigned ) ]] || { echo 'Unexpected delivery arguments' >&2; exit 1; }
collected=$1 version=$2 checksums_sha256=$3 fixture=$4 scratch=$5
shift 5
delivery_options=("$@")
script_dir=$(cd -- "$(dirname -- "$0")" && pwd -P)
python3 -B "$script_dir/check_linux_delivery.py" "$collected" "$version" "$checksums_sha256" "${delivery_options[@]}"
probe="$scratch/container-probe"
context="$scratch/container-build"
install -d -m 0755 "$probe" "$probe/collected" "$context"
# Copy only the verified download files. Keep the fixture and probe code
# outside the exact download inventory and the Docker build context empty.
stem="900PDF_${version}_linux-x64"
install -m 0644 "$collected/checksums.txt" "$collected/$stem.deb" "$probe/collected/"
if (( ${#delivery_options[@]} == 0 )); then
    install -m 0644 "$collected/$stem".{deb.asc,AppImage.asc} "$probe/collected/"
fi
install -m 0755 "$collected/$stem.AppImage" "$probe/collected/"
install -m 0644 "$fixture" "$probe/rehearsal.pdf"
install -m 0644 "$script_dir"/{linux-compat-container.sh,linux-compat-smoke.sh,check_linux_delivery.py} \
    "$script_dir"/{check_linux_render.py,smoke_packaged_ocr.py,smoke_packaged_workflow.py} "$probe/"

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
            bash /probe/linux-compat-container.sh "$base" "$format" "$version" \
                "$checksums_sha256" "${delivery_options[@]}"; then
            echo "$base $format failed compatibility verification." >&2
            status=1
        fi
    done
    return "$status"
}

status=0
rehearse_base ubuntu:24.04 ubuntu-24.04 || status=1
rehearse_base ubuntu:22.04 ubuntu-22.04 || status=1
rehearse_base debian:12 debian-12 || status=1
exit "$status"
