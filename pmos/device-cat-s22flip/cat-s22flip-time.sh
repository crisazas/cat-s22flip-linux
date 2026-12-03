#!/bin/sh
# Cat S22 Flip date, time & timezone helper (run via sudo -n from native shell).
# Subcommands:
#   tz <Region/City>           Set timezone from /usr/share/zoneinfo
#   auto <on|off>              Enable/disable automatic NTP sync (chronyd)
#   sync                       Force immediate NTP clock step
#   set "YYYY-MM-DD HH:MM:SS"  Set manual local date/time + write RTC
#   geoip                      Auto-detect timezone by IP and apply it

set -eu

apply_tz() {
	tz="$1"
	case "$tz" in
		""|*..*|/*|*[^A-Za-z0-9_/+.-]*)
			echo "Invalid timezone" >&2
			exit 1
			;;
	esac
	if [ ! -f "/usr/share/zoneinfo/$tz" ]; then
		echo "Timezone not found: $tz" >&2
		exit 1
	fi
	ln -sfn "/usr/share/zoneinfo/$tz" /etc/localtime
	printf '%s\n' "$tz" > /etc/timezone
	# Step NTP clock immediately if chronyd is active and re-arm RTC alarms in the new TZ
	chronyc makestep >/dev/null 2>&1 || true
	[ -x /usr/local/bin/cat-s22flip-alarm ] && /usr/local/bin/cat-s22flip-alarm sync >/dev/null 2>&1 || true
	echo "$tz"
}

case "${1:-}" in
	tz)
		apply_tz "${2:-}"
		;;
	auto)
		case "${2:-}" in
			on|1|true)
				rc-update add chronyd default >/dev/null 2>&1 || true
				rc-service chronyd start >/dev/null 2>&1 || true
				chronyc makestep >/dev/null 2>&1 || true
				echo "Auto NTP ON"
				;;
			off|0|false)
				rc-service chronyd stop >/dev/null 2>&1 || true
				rc-update del chronyd default >/dev/null 2>&1 || true
				echo "Auto NTP OFF"
				;;
			*)
				echo "Usage: $0 auto <on|off>" >&2
				exit 1
				;;
		esac
		;;
	sync)
		rc-service chronyd start >/dev/null 2>&1 || true
		chronyc makestep >/dev/null 2>&1 || true
		date "+%Y-%m-%d %H:%M %Z"
		;;
	set)
		dt="${2:-}"
		case "$dt" in
			[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]\ [0-9][0-9]:[0-9][0-9]:[0-9][0-9]) ;;
			*)
				echo "Invalid datetime format (expected YYYY-MM-DD HH:MM:SS)" >&2
				exit 1
				;;
		esac
		rc-service chronyd stop >/dev/null 2>&1 || true
		rc-update del chronyd default >/dev/null 2>&1 || true
		date -s "$dt" >/dev/null
		hwclock -w >/dev/null 2>&1 || true
		[ -x /usr/local/bin/cat-s22flip-alarm ] && /usr/local/bin/cat-s22flip-alarm sync >/dev/null 2>&1 || true
		date "+%Y-%m-%d %H:%M %Z"
		;;
	geoip)
		tz=""
		if command -v curl >/dev/null 2>&1; then
			tz=$(curl -4 -fsS --max-time 6 "http://ip-api.com/line/?fields=timezone" 2>/dev/null | head -n 1 | tr -d '\r\n' || true)
			if [ -z "$tz" ] || [ ! -f "/usr/share/zoneinfo/$tz" ]; then
				tz=$(curl -4 -fsS --max-time 6 "https://ipapi.co/timezone/" 2>/dev/null | head -n 1 | tr -d '\r\n' || true)
			fi
			if [ -z "$tz" ] || [ ! -f "/usr/share/zoneinfo/$tz" ]; then
				tz=$(curl -fsS --max-time 6 "https://ipapi.co/timezone/" 2>/dev/null | head -n 1 | tr -d '\r\n' || true)
			fi
		elif command -v wget >/dev/null 2>&1; then
			tz=$(wget -qO- -T 6 "http://ip-api.com/line/?fields=timezone" 2>/dev/null | head -n 1 | tr -d '\r\n' || true)
		fi
		if [ -z "$tz" ] || [ ! -f "/usr/share/zoneinfo/$tz" ]; then
			echo "Could not auto-detect timezone (offline?)" >&2
			exit 1
		fi
		apply_tz "$tz"
		;;
	*)
		echo "Usage: $0 {tz <Zone>|auto <on|off>|sync|set \"YYYY-MM-DD HH:MM:SS\"|geoip}" >&2
		exit 1
		;;
esac
