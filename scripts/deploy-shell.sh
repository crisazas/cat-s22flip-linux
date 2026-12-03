#!/bin/sh
# Deploy the native Rust shell + app suite, Sway 1.12 session, Adreno 308 Mesa quirks,
# multitap daemon, lid handlers, and .desktop files onto a connected Cat S22 Flip.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
host="${CATS22_HOST:-cat@172.16.42.1}"
pass="${CATS22_PASS:-}"

if [ ! -x "$root/out/cat-s22flip-shell" ]; then
	"$root/scripts/build-shell.sh"
fi

ssh_cmd() {
	if [ -n "$pass" ] && command -v sshpass >/dev/null 2>&1; then
		sshpass -p "$pass" ssh -o StrictHostKeyChecking=no "$host" "$@"
	else
		ssh -o StrictHostKeyChecking=no "$host" "$@"
	fi
}

scp_cmd() {
	if [ -n "$pass" ] && command -v sshpass >/dev/null 2>&1; then
		sshpass -p "$pass" scp -o StrictHostKeyChecking=no "$@"
	else
		scp -o StrictHostKeyChecking=no "$@"
	fi
}

scp_cmd \
	"$root/out/cat-s22flip-shell" \
	"$root/out/cat-s22flip-camcap" \
	"$root/pmos/device-cat-s22flip/sway/sway.conf" \
	"$root/pmos/device-cat-s22flip/sway/sway-cat-s22flip-session" \
	"$root/pmos/device-cat-s22flip/sway/sway-cat-s22flip.desktop" \
	"$root/pmos/device-cat-s22flip/sway/dunstrc" \
	"$root/pmos/device-cat-s22flip/sway/cat-s22flip-osd.sh" \
	"$root/pmos/device-cat-s22flip/sway/cat-s22flip-shot.sh" \
	"$root/pmos/device-cat-s22flip/sway/cat-s22flip-perf.sh" \
	"$root/pmos/device-cat-s22flip/sway/cat-s22flip-bt-share.sh" \
	"$root/pmos/device-cat-s22flip/sway/cat-s22flip-browser.sh" \
	"$root/pmos/device-cat-s22flip/sway/cat-s22flip-retroarch.sh" \
	"$root/pmos/device-cat-s22flip/sway/cat-s22flip-usb-share.py" \
	"$root/pmos/device-cat-s22flip/sway/cat-s22flip-ytc.sh" \
	"$root/pmos/device-cat-s22flip/90-cat-s22flip-adreno.sh" \
	"$root/pmos/device-cat-s22flip/90-cat-s22flip-wifi.conf" \
	"$root/pmos/device-cat-s22flip/cat-s22flip-apk.sudoers" \
	"$root/pmos/device-cat-s22flip/cat-s22flip-multitap.py" \
	"$root/pmos/device-cat-s22flip/cat-s22flip-power.sh" \
	"$root/pmos/device-cat-s22flip/cat-s22flip-cellular.sh" \
	"$root/pmos/device-cat-s22flip/cat-s22flip-voice-audio.py" \
	"$root/pmos/device-cat-s22flip/cat-s22flip-alarm.sh" \
	"$root/pmos/device-cat-s22flip/50-cat-s22flip-modem.start" \
	"$root/pmos/device-cat-s22flip/cat-s22flip-charger.py" \
	"$root/pmos/device-cat-s22flip/cat-s22flip-charger.initd" \
	"$root/pmos/device-cat-s22flip/cat-s22flip-sd-mount.sh" \
	"$root/pmos/device-cat-s22flip/cat-s22flip-time.sh" \
	"$root/pmos/device-cat-s22flip/cat-s22flip-lid-close" \
	"$root/pmos/device-cat-s22flip/cat-s22flip-lid-open" \
	"$root/pmos/device-cat-s22flip/99-cat-s22flip.rules" \
	"$root/pmos/device-cat-s22flip/apps/"*.desktop \
	"$host:/tmp/"

ssh_cmd "echo '$pass' | sudo -S sh -c '
mkdir -p /etc/cat-s22flip /etc/profile.d /etc/sudoers.d /etc/NetworkManager/conf.d /usr/share/wayland-sessions /usr/share/applications
install -m 0755 /tmp/cat-s22flip-shell /usr/local/bin/cat-s22flip-shell
install -m 0755 /tmp/cat-s22flip-camcap /usr/local/bin/cat-s22flip-camcap
install -m 0644 /tmp/sway.conf /etc/cat-s22flip/sway.conf
install -m 0644 /tmp/dunstrc /etc/cat-s22flip/dunstrc
install -m 0755 /tmp/cat-s22flip-osd.sh /usr/local/bin/cat-s22flip-osd
install -m 0755 /tmp/cat-s22flip-shot.sh /usr/local/bin/cat-s22flip-shot
install -m 0755 /tmp/cat-s22flip-perf.sh /usr/local/bin/cat-s22flip-perf
install -m 0755 /tmp/cat-s22flip-bt-share.sh /usr/local/bin/cat-s22flip-bt-share
install -m 0755 /tmp/cat-s22flip-browser.sh /usr/local/bin/cat-s22flip-browser
install -m 0755 /tmp/cat-s22flip-retroarch.sh /usr/local/bin/cat-s22flip-retroarch
install -m 0755 /tmp/cat-s22flip-usb-share.py /usr/local/bin/cat-s22flip-usb-share
install -m 0755 /tmp/cat-s22flip-ytc.sh /usr/local/bin/cat-s22flip-ytc
install -m 0755 /tmp/sway-cat-s22flip-session /usr/local/bin/sway-cat-s22flip-session
install -m 0644 /tmp/sway-cat-s22flip.desktop /usr/share/wayland-sessions/sway-cat-s22flip.desktop
install -m 0644 /tmp/90-cat-s22flip-adreno.sh /etc/profile.d/90-cat-s22flip-adreno.sh
install -m 0644 /tmp/90-cat-s22flip-wifi.conf /etc/NetworkManager/conf.d/90-cat-s22flip-wifi.conf
install -m 0440 /tmp/cat-s22flip-apk.sudoers /etc/sudoers.d/cat-s22flip-apk
install -m 0755 /tmp/cat-s22flip-multitap.py /usr/local/bin/cat-s22flip-multitap
install -m 0755 /tmp/cat-s22flip-power.sh /usr/local/bin/cat-s22flip-power
install -m 0755 /tmp/cat-s22flip-cellular.sh /usr/local/bin/cat-s22flip-cellular
install -m 0755 /tmp/cat-s22flip-voice-audio.py /usr/local/bin/cat-s22flip-voice-audio
install -m 0755 /tmp/cat-s22flip-alarm.sh /usr/local/bin/cat-s22flip-alarm
install -m 0755 /tmp/50-cat-s22flip-modem.start /etc/local.d/50-cat-s22flip-modem.start
install -m 0755 /tmp/cat-s22flip-charger.py /usr/local/bin/cat-s22flip-charger
install -m 0755 /tmp/cat-s22flip-charger.initd /etc/init.d/cat-s22flip-charger
install -m 0755 /tmp/cat-s22flip-sd-mount.sh /usr/local/bin/cat-s22flip-sd-mount
install -m 0755 /tmp/cat-s22flip-time.sh /usr/local/bin/cat-s22flip-time
install -m 0755 /tmp/cat-s22flip-lid-close /usr/local/bin/cat-s22flip-lid-close
install -m 0755 /tmp/cat-s22flip-lid-open /usr/local/bin/cat-s22flip-lid-open
install -m 0644 /tmp/99-cat-s22flip.rules /etc/udev/rules.d/99-cat-s22flip.rules
install -m 0644 /tmp/cat-s22flip-*.desktop /usr/share/applications/
rm -f /tmp/cat-s22flip-shell /tmp/cat-s22flip-camcap /tmp/sway.conf /tmp/sway-cat-s22flip-session /tmp/sway-cat-s22flip.desktop \
	/tmp/dunstrc /tmp/cat-s22flip-osd.sh /tmp/cat-s22flip-shot.sh /tmp/cat-s22flip-perf.sh \
	/tmp/cat-s22flip-bt-share.sh /tmp/cat-s22flip-browser.sh /tmp/cat-s22flip-retroarch.sh \
	/tmp/cat-s22flip-usb-share.py /tmp/cat-s22flip-ytc.sh \
	/tmp/90-cat-s22flip-adreno.sh /tmp/90-cat-s22flip-wifi.conf /tmp/cat-s22flip-apk.sudoers \
	/tmp/cat-s22flip-multitap.py /tmp/cat-s22flip-power.sh /tmp/cat-s22flip-cellular.sh /tmp/cat-s22flip-voice-audio.py /tmp/cat-s22flip-alarm.sh /tmp/50-cat-s22flip-modem.start /tmp/cat-s22flip-charger.py /tmp/cat-s22flip-charger.initd \
	/tmp/cat-s22flip-sd-mount.sh /tmp/cat-s22flip-time.sh \
	/tmp/cat-s22flip-lid-close /tmp/cat-s22flip-lid-open \
	/tmp/99-cat-s22flip.rules /tmp/cat-s22flip-*.desktop /tmp/cat-s22flip-*.pid /tmp/cat-s22flip-*.ipc /tmp/cat-s22flip-*.tab /tmp/cat-s22flip-vol-*
pkill -9 -x cat-s22flip-osd 2>/dev/null || true
pkill -9 -x dunstify 2>/dev/null || true
ln -sf /usr/share/wayland-sessions/sway-cat-s22flip.desktop /var/lib/tinydm/default-session.desktop
rc-update add cat-s22flip-charger default >/dev/null 2>&1 || true
iw dev wlan0 set power_save off 2>/dev/null || true
udevadm control --reload-rules || true
/usr/local/bin/cat-s22flip-sd-mount scan 2>/dev/null || true
rc-service cat-s22flip-multitap restart
rc-service tinydm stop || true
# Graceful SIGTERM first so Adreno 308 GPU ringbuffer drains cleanly before restart
for p in sway cat-s22flip-she dunst wvkbd-mobintl swayidle pipewire pipewire-pulse wireplumber; do
	pkill -TERM -x \"\$p\" 2>/dev/null || true
done
sleep 1.2
for p in sway cat-s22flip-she dunst wvkbd-mobintl swayidle pipewire pipewire-pulse wireplumber; do
	pkill -9 -x \"\$p\" 2>/dev/null || true
done
sleep 0.5
rc-service tinydm start
'"

echo "OK: deployed Sway 1.12 + cat-s22flip-shell suite to $host"
