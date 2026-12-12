#!/usr/bin/env bash
set -euo pipefail

if [[ $# != 4 ]]; then
    echo "Usage: $0 LINUX_RELEASE_BINARY PDFIUM_LIBRARY NEW_RESULTS_DIRECTORY DEBIAN_TEST_IMAGE" >&2
    echo "Build a runtime image with: docker build -t 900pdf-lowram - < scripts/qa/lowram.Dockerfile" >&2
    exit 2
fi

binary=$(realpath "$1")
library=$(realpath "$2")
[[ -f "$binary" && -x "$binary" && -f "$library" ]]
mkdir -- "$3"
output=$(realpath "$3")
harness=$(realpath "$(dirname "$0")/lowram.py")
image=$4
cpus=${LOWRAM_CPUSET:-0,1}
mkdir -- "$output/fixtures" "$output/text" "$output/scan"
common=(--pull=never --rm --network none --volume "$harness:/qa.py:ro" --entrypoint python3)

# Fixture generation gets a separate cgroup so it cannot affect either recorded peak.
docker run "${common[@]}" --volume "$output/fixtures:/fixtures" "$image" /qa.py fixtures /fixtures
status=0
for kind in text scan; do
    docker run "${common[@]}" --cpus 2 --cpuset-cpus "$cpus" --memory 4g --memory-swap 4g \
        --volume "$binary:/qa-app/ninehundredpdf:ro" --volume "$library:/libpdfium.so:ro" \
        --volume "$output/fixtures/$kind.pdf:/sample.pdf:ro" --volume "$output/$kind:/result" \
        "$image" /qa.py test "$kind" /qa-app/ninehundredpdf /libpdfium.so /sample.pdf /result || status=1
done
exit "$status"
