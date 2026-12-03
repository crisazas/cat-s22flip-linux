#!/bin/sh
# Cat S22 Flip low-power & suspend helper (invoked via passwordless sudo).
# Subcommands:
#   sleep-prep              Drop CPU/GPU to power-saving & enable Wi-Fi power_save
#   wake-restore [perf]     Disable Wi-Fi power_save & restore user perf profile
#   suspend                 Enter kernel suspend (mem/s2idle) if on battery
set -eu

apply_wifi_ps() {
	if command -v iw >/dev/null 2>&1 && [ -d /sys/class/net/wlan0 ]; then
		iw dev wlan0 set power_save "$1" >/dev/null 2>&1 || true
	fi
}

case "${1:-}" in
	sleep-prep)
		for g in /sys/devices/system/cpu/cpu*/cpufreq/scaling_governor; do
			[ -w "$g" ] && echo schedutil > "$g" 2>/dev/null || true
		done
		for g in /sys/class/devfreq/*gpu*/governor; do
			[ -w "$g" ] && echo simple_ondemand > "$g" 2>/dev/null || true
		done
		apply_wifi_ps on
		;;
	wake-restore)
		apply_wifi_ps off
		mode="${2:-balanced}"
		if [ "$mode" = "1" ] || [ "$mode" = "performance" ]; then
			/usr/local/bin/cat-s22flip-perf performance >/dev/null 2>&1 || true
		else
			/usr/local/bin/cat-s22flip-perf balanced >/dev/null 2>&1 || true
		fi
		;;
	suspend)
		# Never auto-suspend while plugged into USB/charger (preserves USB SSH/NCM)
		online=$(cat /sys/class/power_supply/pm8916-lbc-chgr/online 2>/dev/null || echo 0)
		if [ "$online" = "1" ]; then
			exit 0
		fi
		# Abort if user already woke the screen
		[ -f /tmp/cat-s22flip-screen-off ] || exit 0
		apply_wifi_ps on
		echo mem > /sys/power/state 2>/dev/null || true
		;;
	*)
		echo "Usage: $0 {sleep-prep|wake-restore [balanced|performance]|suspend}" >&2
		exit 1
		;;
esac
