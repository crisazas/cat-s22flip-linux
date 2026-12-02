#!/bin/sh
# Deploy the native Rust shell, Sway 1.12 session, multitap daemon, lid handlers,
# and .desktop files from this repository onto a connected Cat S22 Flip over USB SSH.
set -eu

root=$(cd "$(dirname "$0")/.." && pwd)
host="${CATS22_HOST:-cat@172.16.42.1}"
pass="${CATS22_PASS:-147147}"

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
	"$root/pmos/device-cat-s22flip/sway/sway.conf" \
	"$root/pmos/device-cat-s22flip/sway/sway-cat-s22flip-session" \
	"$root/pmos/device-cat-s22flip/sway/sway-cat-s22flip.desktop" \
	"$root/pmos/device-cat-s22flip/cat-s22flip-multitap.py" \
	"$root/pmos/device-cat-s22flip/cat-s22flip-lid-close" \
	"$root/pmos/device-cat-s22flip/cat-s22flip-lid-open" \
	"$root/pmos/device-cat-s22flip/99-cat-s22flip.rules" \
	"$root/pmos/device-cat-s22flip/catacomb/apps/cat-s22flip-camera.desktop" \
	"$root/pmos/device-cat-s22flip/catacomb/apps/cat-s22flip-settings.desktop" \
	"$root/pmos/device-cat-s22flip/catacomb/apps/cat-s22flip-dialer.desktop" \
	"$host:/tmp/"

ssh_cmd "echo '$pass' | sudo -S sh -c '
mkdir -p /etc/cat-s22flip /usr/share/wayland-sessions /usr/share/applications
install -m 0755 /tmp/cat-s22flip-shell /usr/local/bin/cat-s22flip-shell
install -m 0644 /tmp/sway.conf /etc/cat-s22flip/sway.conf
install -m 0755 /tmp/sway-cat-s22flip-session /usr/local/bin/sway-cat-s22flip-session
install -m 0644 /tmp/sway-cat-s22flip.desktop /usr/share/wayland-sessions/sway-cat-s22flip.desktop
install -m 0755 /tmp/cat-s22flip-multitap.py /usr/local/bin/cat-s22flip-multitap
install -m 0755 /tmp/cat-s22flip-lid-close /usr/local/bin/cat-s22flip-lid-close
install -m 0755 /tmp/cat-s22flip-lid-open /usr/local/bin/cat-s22flip-lid-open
install -m 0644 /tmp/99-cat-s22flip.rules /etc/udev/rules.d/99-cat-s22flip.rules
install -m 0644 /tmp/cat-s22flip-camera.desktop /tmp/cat-s22flip-settings.desktop /tmp/cat-s22flip-dialer.desktop /usr/share/applications/
rm -f /tmp/cat-s22flip-shell /tmp/sway.conf /tmp/sway-cat-s22flip-session /tmp/sway-cat-s22flip.desktop \
	/tmp/cat-s22flip-multitap.py /tmp/cat-s22flip-lid-close /tmp/cat-s22flip-lid-open \
	/tmp/99-cat-s22flip.rules /tmp/cat-s22flip-*.desktop /tmp/cat-s22flip-*.pid /tmp/cat-s22flip-*.ipc /tmp/cat-s22flip-*.tab
ln -sf /usr/share/wayland-sessions/sway-cat-s22flip.desktop /var/lib/tinydm/default-session.desktop
udevadm control --reload-rules || true
rc-service cat-s22flip-multitap restart
rc-service tinydm stop || true
# Graceful SIGTERM first so Adreno 308 GPU ringbuffer drains cleanly before restart
for p in sway catacomb cat-s22flip-she dunst wvkbd-mobintl swayidle initrc; do
	pkill -TERM -x \"\$p\" 2>/dev/null || true
done
sleep 1.2
for p in sway catacomb cat-s22flip-she dunst wvkbd-mobintl swayidle initrc; do
	pkill -9 -x \"\$p\" 2>/dev/null || true
done
pkill -9 -f \"[c]at-s22flip-lid-watch\" 2>/dev/null || true
sleep 0.5
rc-service tinydm start
'"

echo "OK: deployed Sway 1.12 + cat-s22flip-shell to $host"
