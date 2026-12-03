#!/bin/sh
# Sync versioned postmarketOS packages (pmos/), compiled kernel artifacts
# (out/src/linux + out/kernel-modules), and compiled native Rust shell
# (out/cat-s22flip-shell) into local pmaports and generate sha512sums.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
kd="$root/out/src/linux"
mod_out="$root/out/kernel-modules/lib/modules"
pmaports="$root/out/src/pmaports"
dev_dst="$pmaports/device/testing/device-cat-s22flip"
krn_dst="$pmaports/device/testing/linux-postmarketos-cat-s22flip"

[ -d "$pmaports/device/testing" ] || { echo "missing pmaports in $pmaports" >&2; exit 1; }
[ -f "$kd/arch/arm64/boot/Image.gz" ] || { echo "missing Image.gz (run scripts/build-kernel.sh)" >&2; exit 1; }
[ -f "$kd/arch/arm64/boot/dts/qcom/qm215-cat-s22flip.dtb" ] || { echo "missing qm215-cat-s22flip.dtb" >&2; exit 1; }
[ -f "$kd/include/config/kernel.release" ] || { echo "missing kernel.release" >&2; exit 1; }
[ -d "$mod_out" ] || { echo "missing $mod_out (run scripts/build-kernel.sh)" >&2; exit 1; }

if [ ! -x "$root/out/cat-s22flip-shell" ]; then
	"$root/scripts/build-shell.sh"
fi
if [ ! -x "$root/out/cat-s22flip-camcap" ] && command -v aarch64-linux-gnu-gcc >/dev/null 2>&1; then
	aarch64-linux-gnu-gcc -O3 -static -Wall -Wextra \
		"$root/pmos/device-cat-s22flip/cat-s22flip-camcap.c" -lm \
		-o "$root/out/cat-s22flip-camcap"
fi
if [ ! -f "$root/out/freej2me_plus-lr.jar" ] && [ -x "$root/scripts/build-freej2me.sh" ]; then
	"$root/scripts/build-freej2me.sh"
fi

rm -rf "$dev_dst" "$krn_dst"
mkdir -p "$dev_dst" "$krn_dst"

cp -a "$root/pmos/device-cat-s22flip/"* "$dev_dst/"
cp "$root/out/cat-s22flip-shell" "$dev_dst/cat-s22flip-shell"
[ -x "$root/out/cat-s22flip-camcap" ] && cp "$root/out/cat-s22flip-camcap" "$dev_dst/cat-s22flip-camcap"
[ -f "$root/out/freej2me_plus-lr.jar" ] && cp "$root/out/freej2me_plus-lr.jar" "$dev_dst/freej2me_plus-lr.jar"
[ -f "$root/out/ytc-bundle.tar.gz" ] && cp "$root/out/ytc-bundle.tar.gz" "$dev_dst/ytc-bundle.tar.gz"
[ -f "$root/out/aw881xx_acf.bin" ] && cp "$root/out/aw881xx_acf.bin" "$dev_dst/aw881xx_acf.bin"
cp -a "$root/pmos/linux-postmarketos-cat-s22flip/"* "$krn_dst/"

cp "$kd/arch/arm64/boot/Image.gz" "$krn_dst/vmlinuz"
cp "$kd/arch/arm64/boot/dts/qcom/qm215-cat-s22flip.dtb" "$krn_dst/qm215-cat-s22flip.dtb"
cp "$kd/include/config/kernel.release" "$krn_dst/kernel.release"
tar -C "$mod_out" -czf "$krn_dst/modules.tar.gz" .

# Append sha512sums directly to local APKBUILDs (no chroot required).
# abuild 3.18+ matches checksum entries by basename even for subdirectory sources.
add_sums() {
	dir=$1
	shift
	(
		cd "$dir"
		echo "" >> APKBUILD
		echo 'sha512sums="' >> APKBUILD
		for f in "$@"; do
			printf '%s  %s\n' "$(sha512sum "$f" | awk '{print $1}')" "$(basename "$f")" >> APKBUILD
		done
		echo '"' >> APKBUILD
	)
}

add_sums "$dev_dst" deviceinfo kernel-cmdline.conf sxmo_deviceprofile_cat_s22flip.sh cat-s22flip.conf HiFi.conf \
	cat-s22flip-cover-clock.py cat-s22flip-lid-close cat-s22flip-lid-open \
	50-cat-s22flip-logind.conf 50-cat-s22flip-modem.start 50-cat-s22flip-polkit.rules \
	90-cat-s22flip-adreno.sh 90-cat-s22flip-wifi.conf 99-cat-s22flip.rules cat-s22flip-apk.sudoers \
	cat-s22flip-multitap.py cat-s22flip-multitap.initd \
	cat-s22flip-power.sh cat-s22flip-cellular.sh cat-s22flip-voice-audio.py cat-s22flip-alarm.sh cat-s22flip-charger.py cat-s22flip-charger.initd \
	cat-s22flip-sd-mount.sh cat-s22flip-time.sh \
	sway/sway.conf sway/sway-cat-s22flip-session sway/sway-cat-s22flip.desktop \
	sway/dunstrc sway/cat-s22flip-osd.sh sway/cat-s22flip-shot.sh \
	sway/cat-s22flip-perf.sh sway/cat-s22flip-bt-share.sh \
	sway/cat-s22flip-browser.sh sway/cat-s22flip-retroarch.sh \
	sway/cat-s22flip-usb-share.py sway/cat-s22flip-ytc.sh \
	apps/cat-s22flip-apps.desktop apps/cat-s22flip-browser.desktop apps/cat-s22flip-calc.desktop \
	apps/cat-s22flip-camera.desktop apps/cat-s22flip-clock.desktop apps/cat-s22flip-contacts.desktop apps/cat-s22flip-dialer.desktop apps/cat-s22flip-files.desktop \
	apps/cat-s22flip-gallery.desktop apps/cat-s22flip-games.desktop apps/cat-s22flip-j2me.desktop \
	apps/cat-s22flip-maps.desktop apps/cat-s22flip-messages.desktop apps/cat-s22flip-notes.desktop apps/cat-s22flip-notifs.desktop \
	apps/cat-s22flip-recorder.desktop apps/cat-s22flip-retroarch.desktop apps/cat-s22flip-sensors.desktop \
	apps/cat-s22flip-settings.desktop apps/cat-s22flip-terminal.desktop \
	apps/cat-s22flip-torch.desktop apps/cat-s22flip-ytc.desktop \
	cat-s22flip-shell cat-s22flip-camcap freej2me_plus-lr.jar ytc-bundle.tar.gz aw881xx_acf.bin
add_sums "$krn_dst" vmlinuz qm215-cat-s22flip.dtb kernel.release modules.tar.gz

echo "OK: packages synced to $pmaports/device/testing/"
