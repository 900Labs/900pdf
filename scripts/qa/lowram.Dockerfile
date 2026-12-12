FROM debian:12-slim
RUN apt-get update \
 && apt-get install -y --no-install-recommends \
    dbus-x11 fonts-dejavu-core imagemagick libgl1-mesa-dri libgtk-3-0 libwebkit2gtk-4.1-0 \
    python3 tesseract-ocr util-linux xdotool xvfb \
 && rm -rf /var/lib/apt/lists/*
