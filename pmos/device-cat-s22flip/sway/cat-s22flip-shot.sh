#!/bin/sh
# Capture a Wayland screenshot to ~/Pictures/SCR_*.png with haptic + notification.
set -eu
mkdir -p "$HOME/Pictures"
ts=$(date +%Y%m%d_%H%M%S)
name="SCR_${ts}.png"
out="$HOME/Pictures/$name"
if [ "${1:-}" = "--delay" ]; then
	sleep 0.6
fi
grim "$out"
tremor 45 0 1 >/dev/null 2>&1 || true
notify-send -a "Screenshot" "Screenshot Saved" "$name (view in Gallery)" >/dev/null 2>&1 || true
