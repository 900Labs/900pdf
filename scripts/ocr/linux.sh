#!/usr/bin/env bash
# Build the x64 engine against the Ubuntu 22.04 system library ABI.
set -euo pipefail

if [[ $# -lt 1 || $# -gt 2 ]]; then
    echo "Usage: $0 OUTDIR [SOURCE_ARCHIVE_DIR]" >&2
    exit 2
fi

builder=$(cd "$(dirname "$0")" && pwd -P)
mkdir -p "$1"
output=$(cd "$1" && pwd -P)
image=900pdf-ocr-builder:ubuntu22.04
run_options=(
    --rm --platform linux/amd64 --user "$(id -u):$(id -g)"
    --mount "type=bind,source=${builder},target=/builder,readonly"
    --mount "type=bind,source=${output},target=/output"
)
build_options=(--static-gcc-runtime --output /output)
if [[ $# -eq 2 ]]; then
    archives=$(cd "$2" && pwd -P)
    run_options+=(--network none --mount "type=bind,source=${archives},target=/archives,readonly")
    build_options+=(--archives /archives)
fi

docker build --platform linux/amd64 --tag "$image" - < "$builder/Dockerfile"
docker run "${run_options[@]}" "$image" python3 /builder/build.py "${build_options[@]}"
