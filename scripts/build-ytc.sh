#!/bin/sh
# Reproducibly build and install christopher-roelofs/ytc (PolyForm Noncommercial 1.0.0,
# Required Notice: Copyright (c) 2026 Christopher Roelofs) natively on a connected
# Cat S22 Flip against Alpine's system SDL2, Adreno 308 GLES2, libmpv, and FFmpeg.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
src="$root/out/src/ytc"
host="${CATS22_HOST:-cat@172.16.42.1}"
pass="${CATS22_PASS:-147147}"

if [ ! -d "$src/.git" ]; then
	mkdir -p "$root/out/src"
	git clone --depth 1 https://github.com/christopher-roelofs/ytc.git "$src"
fi
if [ -f "$root/pmos/device-cat-s22flip/patches/ytc-cats22-keypad.patch" ]; then
	git -C "$src" apply --check "$root/pmos/device-cat-s22flip/patches/ytc-cats22-keypad.patch" 2>/dev/null \
		&& git -C "$src" apply "$root/pmos/device-cat-s22flip/patches/ytc-cats22-keypad.patch" || true
fi

tar -C "$root/out/src" --exclude=.git -czf /tmp/ytc-src.tar.gz ytc
sshpass -p "$pass" scp -o StrictHostKeyChecking=no /tmp/ytc-src.tar.gz "$host:/tmp/"
rm -f /tmp/ytc-src.tar.gz

sshpass -p "$pass" ssh -o StrictHostKeyChecking=no "$host" "
set -e
sudo -n /sbin/apk add sdl2 sdl2-dev mpv-libs mpv-dev ffmpeg-dev curl-dev mesa-dev cmake g++ make pkgconf
rm -rf /tmp/ytc-build && mkdir -p /tmp/ytc-build
tar -xzf /tmp/ytc-src.tar.gz -C /tmp/ytc-build && rm -f /tmp/ytc-src.tar.gz
cd /tmp/ytc-build/ytc
cmake -B build -DCMAKE_BUILD_TYPE=Release -DBUILD_UI=ON -DBUILD_PLAYER=OFF -DYTC_GL_DESKTOP=OFF
cmake --build build --target yt_ui -j4
echo '$pass' | sudo -S sh -c '
  mkdir -p /usr/local/lib/ytc
  install -m 0755 /tmp/ytc-build/ytc/build/yt_ui /usr/local/lib/ytc/yt_ui
  rm -rf /usr/local/lib/ytc/config /usr/local/lib/ytc/data
  cp -a /tmp/ytc-build/ytc/config /usr/local/lib/ytc/config
  cp -a /tmp/ytc-build/ytc/data /usr/local/lib/ytc/data
  install -m 0644 /tmp/ytc-build/ytc/LICENSE /usr/local/lib/ytc/LICENSE
'
rm -rf /tmp/ytc-build
sudo -n /sbin/apk del sdl2-dev mpv-dev ffmpeg-dev curl-dev mesa-dev cmake g++ make 2>/dev/null || true
sudo -n /sbin/apk add mpv-libs
"
echo "OK: ytc built and installed to /usr/local/lib/ytc/yt_ui on $host"
