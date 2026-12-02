#!/bin/sh
# Cat S22 Flip native launcher for ytc (christopher-roelofs/ytc).
# Uses SDL2 on native Wayland + Adreno 308 GLES2 + libmpv playback.
# Automatically switches physical keypad to raw `dial` (0-9, *, #) mode for 1-key controls:
#   * = Main Menu | # = Video Options | 0 = Search | 1/3 = Prev/Next Tab | 2/4/6/8/5 = D-pad/OK

export SDL_VIDEODRIVER=wayland
export SDL_AUDIODRIVER=pipewire,pulseaudio,alsa
export FD_MESA_DEBUG=inorder
export YTC_WINSIZE=480x640
export YTC_CONFIG=/usr/local/lib/ytc/config/clients.json
export YTC_LANGDIR=/usr/local/lib/ytc/data

printf 'dial\n' > /run/cat-s22flip-mode-req 2>/dev/null || true
trap 'printf "abc\n" > /run/cat-s22flip-mode-req 2>/dev/null || true' EXIT INT TERM

mkdir -p "$HOME/.local/share/ytc"
cd /usr/local/lib/ytc
/usr/local/lib/ytc/yt_ui "$@"
