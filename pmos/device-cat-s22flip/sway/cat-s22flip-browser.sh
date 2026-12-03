#!/bin/sh
# Cat S22 Flip web browser launcher: Falkon (Qt6 WebEngine) on native Wayland
# with comfortable 1.25x mobile scaling, spatial navigation (D-pad arrows),
# built-in AdBlock, and Adreno 308 safe GPU compositing (0 GPU hangs).

export XDG_CURRENT_DESKTOP=sway
export QT_QPA_PLATFORM=wayland
export QT_WAYLAND_DISABLE_WINDOWDECORATION=1
export QT_QUICK_BACKEND=software
export LIBGL_ALWAYS_SOFTWARE=1
export FD_MESA_DEBUG=inorder

# Read user UI Scale & Text Size from shell prefs so Falkon honors Settings live
UI_SCALE=1
TEXT_SCALE=1
PREFS_FILE="${HOME}/.config/cat-s22flip/prefs.conf"
if [ -f "$PREFS_FILE" ]; then
	UI_SCALE=$(awk -F= '$1=="ui_scale"{print $2}' "$PREFS_FILE" 2>/dev/null | tr -dc '0-9')
	TEXT_SCALE=$(awk -F= '$1=="text_scale"{print $2}' "$PREFS_FILE" 2>/dev/null | tr -dc '0-9')
fi
case "${UI_SCALE:-1}" in
	0) FSCALE="1.10" ;;
	2) FSCALE="1.40" ;;
	3) FSCALE="1.55" ;;
	4) FSCALE="1.70" ;;
	*) FSCALE="1.25" ;;
esac
case "${TEXT_SCALE:-1}" in
	0) FFONT="17"; FMIN="13" ;;
	2) FFONT="22"; FMIN="16" ;;
	3) FFONT="25"; FMIN="18" ;;
	4) FFONT="28"; FMIN="20" ;;
	*) FFONT="19"; FMIN="14" ;;
esac
export QT_SCALE_FACTOR="$FSCALE"

# Always restore physical keypad multitap text mode when launching the browser
printf 'abc\n' > /run/cat-s22flip-mode-req 2>/dev/null || true

URL="${1:-https://duckduckgo.com}"

if command -v falkon >/dev/null 2>&1; then
	PROF_DIR="${HOME}/.config/falkon/profiles/default"
	SETTINGS="${PROF_DIR}/settings.ini"
	if [ ! -f "$SETTINGS" ]; then
		mkdir -p "$PROF_DIR"
		cat >"$SETTINGS" <<EOF
[Browser-View-Settings]
settingsVersion=2
showStatusBar=false
showBookmarksToolbar=false

[Web-Browser-Settings]
SpatialNavigationEnabled=true
ScrollAnimatorEnabled=true
DefaultFontSize=${FFONT}
MinimumFontSize=${FMIN}
DefaultZoomLevel=12
UserAgent="Mozilla/5.0 (Linux; Android 13; Mobile) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/130.0.0.0 Mobile Safari/537.36"

[Web-URL-Settings]
homepage=https://duckduckgo.com
newTabUrl=https://duckduckgo.com
afterLaunch=1
EOF
	else
		sed -i "s/^DefaultFontSize=.*/DefaultFontSize=${FFONT}/; s/^MinimumFontSize=.*/MinimumFontSize=${FMIN}/" "$SETTINGS" 2>/dev/null || true
	fi
	export QTWEBENGINE_CHROMIUM_FLAGS="--enable-spatial-navigation --enable-smooth-scrolling --disable-seccomp-filter-sandbox --disable-gpu --disable-gpu-sandbox --disable-gpu-compositing --disable-dev-shm-usage --force-device-scale-factor=${FSCALE}"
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
		--force-device-scale-factor=1.25 \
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
