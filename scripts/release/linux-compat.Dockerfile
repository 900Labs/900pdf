ARG BASE
FROM ${BASE}

RUN apt-get update \
    && DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
        libwebkit2gtk-4.1-0 libgtk-3-0 libssl3 libgl1-mesa-dri fonts-dejavu-core \
        dbus-daemon xvfb xauth xdotool imagemagick python3 util-linux binutils \
    && install -d -o root -g root -m 1777 /tmp/.X11-unix \
    && rm -rf /var/lib/apt/lists/*
