#!/bin/sh
# Cat S22 Flip web browser launcher: Chromium on native Wayland with
# --enable-spatial-navigation (D-pad arrow key navigation between links,
# buttons, and inputs) and Adreno 308 / Linux 7.0 tuned flags.

export XDG_CURRENT_DESKTOP=sway
export FD_MESA_DEBUG=inorder
export MESA_GLES_VERSION_OVERRIDE=3.0

if command -v chromium >/dev/null 2>&1 || command -v chromium-browser >/dev/null 2>&1; then
	BIN=$(command -v chromium 2>/dev/null || command -v chromium-browser)
	exec "$BIN" \
		--ozone-platform=wayland \
		--use-gl=angle \
		--use-angle=gles \
		--enable-gpu-rasterization \
		--ignore-gpu-blocklist \
		--enable-spatial-navigation \
		--enable-smooth-scrolling \
		--disable-seccomp-filter-sandbox \
		--disable-gpu-sandbox \
		--force-device-scale-factor=1.0 \
		--disable-dev-shm-usage \
		--no-first-run \
		--no-default-browser-check \
		--user-agent="Mozilla/5.0 (Linux; Android 13; Mobile) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Mobile Safari/537.36" \
		"${1:-https://duckduckgo.com}"
elif command -v firefox-esr >/dev/null 2>&1; then
	export MOZ_ENABLE_WAYLAND=1
	exec firefox-esr "${1:-https://duckduckgo.com}"
else
	exec badwolf "${1:-https://duckduckgo.com}"
fi
