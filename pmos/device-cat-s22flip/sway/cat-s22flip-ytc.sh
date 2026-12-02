#!/bin/sh
# Cat S22 Flip native launcher for ytc (christopher-roelofs/ytc).
# Uses SDL2 on native Wayland + Adreno 308 GLES2 + libmpv playback.

export SDL_VIDEODRIVER=wayland
export SDL_AUDIODRIVER=pipewire,pulseaudio,alsa
export FD_MESA_DEBUG=inorder
export YTC_WINSIZE=480x640
export YTC_CONFIG=/usr/local/lib/ytc/config/clients.json
export YTC_LANGDIR=/usr/local/lib/ytc/data

mkdir -p "$HOME/.local/share/ytc"
cd /usr/local/lib/ytc
exec /usr/local/lib/ytc/yt_ui "$@"
