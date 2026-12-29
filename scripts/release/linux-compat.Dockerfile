ARG BASE
FROM ${BASE}

RUN . /etc/os-release \
    && case "$ID:$VERSION_ID" in \
        ubuntu:24.04) suffix=t64 ;; \
        ubuntu:22.04|debian:12) suffix= ;; \
        *) exit 1 ;; \
    esac \
    && apt-get update \
    && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
        libwebkit2gtk-4.1-0 "libgtk-3-0${suffix}" "libssl3${suffix}" libgl1-mesa-dri fonts-dejavu-core \
        dbus-daemon xvfb xauth xdotool imagemagick python3 util-linux binutils poppler-utils \
    && for tool in getconf setpriv dbus-run-session xvfb-run xdotool import pdftotext pdfinfo pdftoppm; do \
        command -v "$tool" >/dev/null || exit 1; \
    done \
    && install -d -o root -g root -m 1777 /tmp/.X11-unix \
    && rm -rf /var/lib/apt/lists/*
