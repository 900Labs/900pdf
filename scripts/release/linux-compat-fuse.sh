#!/usr/bin/env bash
# Caller supplies the same offline namespace and user as the extracted smoke.
set -euo pipefail
umask 077
profile=$1 appimage=$2 fixture=$3
script_dir=$(cd -- "$(dirname -- "$0")" && pwd -P)

fuse_status=0
python3 -B - <<'PY' || fuse_status=$?
import errno
import os
import stat

try:
    if not stat.S_ISCHR(os.stat('/dev/fuse').st_mode):
        raise OSError(errno.ENODEV, 'Not a character device')
    os.close(os.open('/dev/fuse', os.O_RDWR))
except OSError as error:
    if error.errno not in (errno.ENOENT, errno.EACCES, errno.EPERM, errno.ENODEV, errno.ENXIO):
        raise
    print(f'Ubuntu 24.04 AppImage FUSE mount untested: /dev/fuse unavailable ({error.strerror}).')
    raise SystemExit(2)
PY
if [[ $fuse_status == 2 ]]; then exit 0; fi
(( fuse_status == 0 )) || exit "$fuse_status"

# Run the AppImage itself. The shared viewer probe checks the live mount
# containing the loaded renderer, so extraction fallback cannot pass as FUSE.
if bash "$script_dir/linux-compat-smoke.sh" "$profile" "$appimage" fuse "$fixture"; then
    echo 'Launched the AppImage directly via FUSE and verified the document on Ubuntu 24.04.'
elif [[ -f "$profile/gui.log" ]] && grep -Eq \
    '^fusermount(3)?: (mount failed|failed to open /dev/fuse): (Operation not permitted|Permission denied)|^fuse: device not found' \
    "$profile/gui.log"; then
    echo 'Ubuntu 24.04 AppImage FUSE mount untested: the runner does not allow mounting.'
else
    exit 1
fi
