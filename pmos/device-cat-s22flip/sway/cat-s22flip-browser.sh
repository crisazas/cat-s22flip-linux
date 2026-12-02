#!/bin/sh
# Cat S22 Flip web browser launcher: Falkon (Qt6 WebEngine) on native Wayland
# with spatial navigation (D-pad arrow key navigation between links, buttons,
# and inputs) and Adreno 308 / Linux 7.0 safe GPU flags (Sway + Qt6 Wayland
# run on Adreno 308 GLES2; WebEngine uses --disable-gpu-compositing to avoid
# the Freedreno a3xx Skia ES3.0 ringbuffer lockup).

export XDG_CURRENT_DESKTOP=sway
export QT_QPA_PLATFORM=wayland
export QT_WAYLAND_DISABLE_WINDOWDECORATION=1
export FD_MESA_DEBUG=inorder

URL="${1:-https://duckduckgo.com}"

if command -v falkon >/dev/null 2>&1; then
	PROF_DIR="${HOME}/.config/falkon/profiles/default"
	SETTINGS="${PROF_DIR}/settings.ini"
	if [ ! -f "$SETTINGS" ]; then
		mkdir -p "$PROF_DIR"
		cat >"$SETTINGS" <<'EOF'
[Browser-View-Settings]
settingsVersion=2
showStatusBar=false
showBookmarksToolbar=false

[Web-Browser-Settings]
SpatialNavigationEnabled=true
ScrollAnimatorEnabled=true
DefaultFontSize=15
MinimumFontSize=11
UserAgent="Mozilla/5.0 (Linux; Android 13; Mobile) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Mobile Safari/537.36"

[Web-URL-Settings]
homepage=https://duckduckgo.com
newTabUrl=https://duckduckgo.com
afterLaunch=1
EOF
	fi
	export QTWEBENGINE_CHROMIUM_FLAGS="--enable-spatial-navigation --enable-smooth-scrolling --disable-seccomp-filter-sandbox --disable-gpu-sandbox --disable-gpu-compositing --disable-dev-shm-usage"
	exec falkon "$URL"
elif command -v chromium >/dev/null 2>&1 || command -v chromium-browser >/dev/null 2>&1; then
	BIN=$(command -v chromium 2>/dev/null || command -v chromium-browser)
	exec "$BIN" \
		--ozone-platform=wayland \
		--enable-spatial-navigation \
		--enable-smooth-scrolling \
		--disable-seccomp-filter-sandbox \
		--disable-gpu-sandbox \
		--disable-gpu-compositing \
		--force-device-scale-factor=1.0 \
		--disable-dev-shm-usage \
		--no-first-run \
		--no-default-browser-check \
		"$URL"
elif command -v firefox-esr >/dev/null 2>&1; then
	export MOZ_ENABLE_WAYLAND=1
	exec firefox-esr "$URL"
else
	exec badwolf "$URL"
fi
