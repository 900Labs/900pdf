#!/usr/bin/env bash
# Run only the compiled native fixture and its children inside a fresh cgroup.
# The build stays outside the measurement. Run from the repository root on Linux.
set -euo pipefail

case "${1:-}" in
    --inside)
        test "$EUID" -ne 0
        group="/sys/fs/cgroup$(awk -F: '$1 == "0" {print $3}' /proc/self/cgroup)"
        test "$(cat "$group/memory.max")" = 4294967296
        test "$(cat "$group/memory.swap.max")" = 0
        read -r quota period < "$group/cpu.max"
        test "$quota" -eq $((2 * period))
        test -r "$group/memory.peak"
        export NINEHUNDREDPDF_REQUIRE_ENGLISH_OCR=1 NINEHUNDREDPDF_CHECK_LARGE_OCR=1
        export NINEHUNDREDPDF_CHECK_OUTPUTS=1
        fixture=large_searchable_ocr_preserves_128_distinct_scan_pages
        "$2" --list --format terse | grep -Fx "$fixture: test"
        "$2" --exact "$fixture" --nocapture
        peak=$(cat "$group/memory.peak")
        test "$peak" -gt 0
        test "$peak" -le 4294967296
        test "$(awk '$1 == "oom_kill" {print $2}' "$group/memory.events")" = 0
        printf '128 distinct scans, peak %s bytes including OCR (4 GiB limit, two CPUs, no swap)\n' "$peak"
        ;;
    "")
        binary=$(cargo test --locked --manifest-path src-tauri/Cargo.toml \
            --config profile.test.package.image.opt-level=2 --config profile.test.package.png.opt-level=2 \
            --test native_pdf_smoke --no-run --message-format=json \
            | jq -ser '[.[] | select(.reason == "compiler-artifact" and .target.name == "native_pdf_smoke") | .executable | strings] | if length == 1 then .[0] else error("Expected one native test binary") end')
        test -x "$binary"
        sudo systemd-run --quiet --wait --pipe --collect --uid="$(id -u)" \
            --working-directory="$PWD" --property=MemoryMax=4G --property=MemorySwapMax=0 \
            --property=CPUQuota=200% --property=PrivateNetwork=yes --property=NoNewPrivileges=yes \
            /bin/bash scripts/qa/measure-ocr.sh --inside "$binary"
        ;;
    *) exit 2 ;;
esac
