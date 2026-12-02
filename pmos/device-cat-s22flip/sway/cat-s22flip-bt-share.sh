#!/bin/sh
# Share a file over Bluetooth OBEX Object Push (OPP) via bluez-obexd + gdbus.
# Usage: cat-s22flip-bt-share <BT_MAC> <FILE_PATH>
set -eu

mac="${1:-}"
file="${2:-}"

if [ -z "$mac" ] || [ -z "$file" ] || [ ! -f "$file" ]; then
	notify-send -a "Bluetooth" "Share Failed" "Invalid device or file" >/dev/null 2>&1 || true
	exit 1
fi

fname=$(basename "$file")
mkdir -p "$HOME/Downloads"

# Ensure obexd is running on the session bus
if ! pgrep -x obexd >/dev/null 2>&1; then
	/usr/lib/bluetooth/obexd -a -r "$HOME/Downloads" >/dev/null 2>&1 &
	sleep 0.6
fi

notify-send -a "Bluetooth" "Sending via Bluetooth" "$fname -> $mac" >/dev/null 2>&1 || true

# Create OPP session
sess_out=$(gdbus call --session \
	--dest org.bluez.obex \
	--object-path /org/bluez/obex \
	--method org.bluez.obex.Client1.CreateSession \
	"$mac" '{"Target": <"opp">}' 2>&1) || {
	notify-send -a "Bluetooth" "BT Connect Failed" "Ensure device is paired & accepting OBEX" >/dev/null 2>&1 || true
	exit 1
}

sess=$(printf '%s' "$sess_out" | sed -n "s/.*'\(\/org\/bluez\/obex\/client\/session[0-9]*\)'.*/\1/p")
if [ -z "$sess" ]; then
	notify-send -a "Bluetooth" "BT Session Error" "$sess_out" >/dev/null 2>&1 || true
	exit 1
fi

if gdbus call --session \
	--dest org.bluez.obex \
	--object-path "$sess" \
	--method org.bluez.obex.ObjectPush1.SendFile \
	"$file" >/dev/null 2>&1; then
	tremor 35 0 1 >/dev/null 2>&1 || true
	notify-send -a "Bluetooth" "Transfer Started" "Sending $fname to $mac" >/dev/null 2>&1 || true
else
	notify-send -a "Bluetooth" "Send Failed" "Remote device rejected or timed out" >/dev/null 2>&1 || true
	exit 1
fi
