#!/usr/bin/env bash
# Caller supplies the offline network namespace and runs this as an ordinary user.
set -euo pipefail
umask 077

profile=$1 launcher=$2 library=$3 fixture=$4
render_check=$(realpath -e -- "$(dirname -- "$0")/check_linux_render.py")
ocr_check=$(realpath -e -- "$(dirname -- "$0")/smoke_packaged_ocr.py")
workflow_check=$(realpath -e -- "$(dirname -- "$0")/smoke_packaged_workflow.py")
if [[ $library != fuse ]]; then library=$(realpath -e -- "$library"); fi
(( EUID != 0 )) || { echo 'Run the viewer as an unprivileged user' >&2; exit 1; }
mkdir -p -- "$profile"/{home,cache,config,data,runtime,tmp}
export LC_ALL=C.UTF-8 GDK_BACKEND=x11 LIBGL_ALWAYS_SOFTWARE=1
export WEBKIT_DISABLE_DMABUF_RENDERER=1 RUST_LOG=info
export HOME="$profile/home" TMPDIR="$profile/tmp" XDG_CONFIG_HOME="$profile/config"
export XDG_CACHE_HOME="$profile/cache" XDG_DATA_HOME="$profile/data" XDG_RUNTIME_DIR="$profile/runtime"

if ! timeout --kill-after=5s 90s \
    xvfb-run -a -s '-screen 0 1280x900x24 -nolisten tcp' dbus-run-session -- \
    bash -s -- "$profile" "$launcher" "$library" "$fixture" "$render_check" 2>"$profile/smoke.log" <<'SMOKE'
set -euo pipefail
profile=$1 launcher=$2 library=$3 fixture=$4 render_check=$5
cd "$profile"
"$launcher" "$fixture" >gui.log 2>&1 &
app=$!
trap 'kill "$app" 2>/dev/null || true; wait "$app" 2>/dev/null || true' EXIT
check_renderer() {
    if [[ $library == fuse ]]; then
        local loaded
        loaded=$(sed -n 's/^.*pdfium library loaded from //p' gui.log | head -1)
        [[ $loaded == /*/usr/lib/900PDF/pdfium/linux-x86_64/libpdfium.so && -f $loaded ]] &&
            [[ $(findmnt -rn -o FSTYPE --target "$loaded") == fuse* ]]
    else
        grep -Fq "pdfium library loaded from $library" gui.log
    fi
}

deadline=$((SECONDS + 60))
until xdotool search --onlyvisible --name '900PDF' >/dev/null 2>&1 &&
    check_renderer &&
    grep -Fq "pages=1, title='900PDF offline rehearsal'" gui.log &&
    import -window root -depth 8 rgb:- | python3 -B "$render_check"; do
    kill -0 "$app" && ((SECONDS < deadline)) || exit 1
    sleep 0.5
done
python3 - "$fixture" "$profile" <<'PY'
import json
from pathlib import Path
import sys

fixture, profile = sys.argv[1], Path(sys.argv[2])
operation = {"kind": "exportText", "inputPath": fixture, "format": "txt", "outputPath": str(profile / "export.txt")}
(profile / "plan.json").write_text(json.dumps({"jobs": [{"id": "offline", "operation": operation}]}))
PY
"$launcher" batch --plan "$profile/plan.json" --json >export.log 2>&1
grep -Fq '900PDF offline rehearsal' export.txt
SMOKE
then
    # Keep paths and native diagnostics inside the temporary profile.
    if [[ -f "$profile/export.log" ]]; then
        echo 'Offline text export failed' >&2
    else
        echo 'Offline window or viewer pixel check failed' >&2
    fi
    exit 1
fi
echo 'Displayed the PDF marker at viewer scale and exported the expected text offline.'
python3 -B "$ocr_check" "$launcher"
timeout --signal=INT --kill-after=5s 60s python3 -B "$workflow_check" "$launcher"
