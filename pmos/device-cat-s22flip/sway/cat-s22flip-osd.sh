#!/bin/sh
# Cat S22 Flip hardware button & OSD action dispatcher.

TORCH="/sys/class/leds/white:torch/brightness"
KBD_BL="/sys/class/leds/white:kbd_backlight/brightness"

osd() {
	# $1=tag $2=title $3=percent(optional)
	# Always mark transient + appname=OSD so volume/torch OSD never lingers in Notification history.
	if [ -n "${3:-}" ]; then
		dunstify -a "OSD" -t 1400 -h int:transient:1 -h string:x-dunst-stack-tag:"$1" -h int:value:"$3" "$2" >/dev/null 2>&1 &
	else
		dunstify -a "OSD" -t 1400 -h int:transient:1 -h string:x-dunst-stack-tag:"$1" "$2" >/dev/null 2>&1 &
	fi
}

CALL_ROUTE_FILE="/tmp/cat-s22flip-call-route"
CALL_VOL_FILE="${HOME:-/home/cat}/.config/cat-s22flip/call_vol"

call_audio_active() {
	[ -f "$CALL_ROUTE_FILE" ] && pgrep -f "cat-s22flip-voice-audio" >/dev/null 2>&1
}

get_call_vol_pct() {
	if [ -f "$CALL_VOL_FILE" ]; then
		v=$(awk '{print int($1)}' "$CALL_VOL_FILE" 2>/dev/null || echo 65)
		[ "$v" -lt 0 ] && v=0
		[ "$v" -gt 100 ] && v=100
		echo "$v"
	else
		echo 65
	fi
}

apply_call_vol_pct() {
	pct="$1"
	mkdir -p "$(dirname "$CALL_VOL_FILE")" 2>/dev/null || true
	printf '%s\n' "$pct" > "$CALL_VOL_FILE" 2>/dev/null || true
	route=$(cat "$CALL_ROUTE_FILE" 2>/dev/null || echo "earpiece")
	if [ "$route" = "speaker" ]; then
		val=$((40 + (pct * 60) / 100))
		amixer -c 0 -q cset name="Speaker Playback Volume" "$val" >/dev/null 2>&1 || true
		osd vol "Call Speaker ${pct}%" "$pct"
	else
		val=$((52 + (pct * 36) / 100))
		amixer -c 0 -q cset name="RX1 Digital Volume" "$val" >/dev/null 2>&1 || true
		osd vol "Call Earpiece ${pct}%" "$pct"
	fi
}

get_vol_pct() {
	if call_audio_active; then
		get_call_vol_pct
		return
	fi
	if command -v pactl >/dev/null 2>&1; then
		pactl get-sink-volume @DEFAULT_SINK@ 2>/dev/null | awk '{for(i=1;i<=NF;i++) if($i ~ /%$/){gsub(/%/,"",$i); print $i; exit}}'
	else
		wpctl get-volume @DEFAULT_AUDIO_SINK@ 2>/dev/null | awk '{printf "%d", $2 * 100 + 0.5}'
	fi
}

focus_or_launch() {
	# $1=app_id $2=command
	if swaymsg -t get_tree 2>/dev/null | grep -q "\"app_id\": \"$1\""; then
		swaymsg "[app_id=\"$1\"] focus" >/dev/null 2>&1
	else
		nohup "$2" >/dev/null 2>&1 &
	fi
}

VOL_UP_FLAG="/tmp/cat-s22flip-vol-up.held"
VOL_DN_FLAG="/tmp/cat-s22flip-vol-dn.held"
VOL_CHORD_FLAG="/tmp/cat-s22flip-vol-chord.flag"
VOL_RPT_FLAG="/tmp/cat-s22flip-vol-rpt.flag"

flag_fresh() {
	# True if flag file exists and was written within the last 3 seconds
	[ -f "$1" ] || return 1
	now=$(date +%s)
	ts=$(awk '{print $1}' "$1" 2>/dev/null || echo 0)
	[ $((now - ts)) -le 3 ]
}

step_vol_up() {
	step="${1:-5}"
	if call_audio_active; then
		cur=$(get_call_vol_pct)
		cstep="${1:-10}"
		nxt=$(( ${cur:-65} + cstep ))
		[ "$nxt" -gt 100 ] && nxt=100
		apply_call_vol_pct "$nxt"
		return
	fi
	if command -v pactl >/dev/null 2>&1; then
		pactl set-sink-mute @DEFAULT_SINK@ 0 >/dev/null 2>&1 || true
		cur=$(get_vol_pct)
		nxt=$(( ${cur:-0} + step ))
		[ "$nxt" -gt 100 ] && nxt=100
		pactl set-sink-volume @DEFAULT_SINK@ "${nxt}%" >/dev/null 2>&1 || true
		osd vol "Volume ${nxt}%" "$nxt"
	else
		wpctl set-mute @DEFAULT_AUDIO_SINK@ 0 >/dev/null 2>&1 || true
		wpctl set-volume -l 1.0 @DEFAULT_AUDIO_SINK@ "${step}%+" >/dev/null 2>&1 || true
		pct=$(get_vol_pct)
		osd vol "Volume ${pct}%" "$pct"
	fi
}

step_vol_down() {
	step="${1:-5}"
	if call_audio_active; then
		cur=$(get_call_vol_pct)
		cstep="${1:-10}"
		nxt=$(( ${cur:-65} - cstep ))
		[ "$nxt" -lt 0 ] && nxt=0
		apply_call_vol_pct "$nxt"
		return
	fi
	if command -v pactl >/dev/null 2>&1; then
		cur=$(get_vol_pct)
		nxt=$(( ${cur:-0} - step ))
		[ "$nxt" -lt 0 ] && nxt=0
		pactl set-sink-volume @DEFAULT_SINK@ "${nxt}%" >/dev/null 2>&1 || true
		osd vol "Volume ${nxt}%" "$nxt"
	else
		wpctl set-volume @DEFAULT_AUDIO_SINK@ "${step}%-" >/dev/null 2>&1 || true
		pct=$(get_vol_pct)
		osd vol "Volume ${pct}%" "$pct"
	fi
}

spawn_vol_repeater() {
	# $1=flag_file $2=token $3=up|down
	# Cap to 22 steps (~1.4s) and stop at 0%/100% so a missed key-release can NEVER spin forever!
	flag="$1"
	tok="$2"
	dir="$3"
	(
		sleep 0.20
		i=0
		while [ "$i" -lt 22 ] && [ -f "$flag" ] && [ "$(cat "$flag" 2>/dev/null)" = "$tok" ]; do
			[ -f "$VOL_CHORD_FLAG" ] && exit 0
			date +%s > "$VOL_RPT_FLAG"
			if [ "$dir" = "up" ]; then
				step_vol_up 7
				[ "$(get_vol_pct)" -ge 100 ] 2>/dev/null && break
			else
				step_vol_down 7
				[ "$(get_vol_pct)" -le 0 ] 2>/dev/null && break
			fi
			i=$((i + 1))
			sleep 0.06
		done
		rm -f "$flag"
	) </dev/null >/dev/null 2>&1 &
}

case "${1:-}" in
	vol-up-press)
		tok="$(date +%s) $$"
		rm -f "$VOL_RPT_FLAG"
		printf '%s\n' "$tok" > "$VOL_UP_FLAG"
		if flag_fresh "$VOL_DN_FLAG"; then
			date +%s > "$VOL_CHORD_FLAG"
			/usr/local/bin/cat-s22flip-shot &
		else
			spawn_vol_repeater "$VOL_UP_FLAG" "$tok" up
		fi
		;;
	vol-down-press)
		tok="$(date +%s) $$"
		rm -f "$VOL_RPT_FLAG"
		printf '%s\n' "$tok" > "$VOL_DN_FLAG"
		if flag_fresh "$VOL_UP_FLAG"; then
			date +%s > "$VOL_CHORD_FLAG"
			/usr/local/bin/cat-s22flip-shot &
		else
			spawn_vol_repeater "$VOL_DN_FLAG" "$tok" down
		fi
		;;
	vol-up-release)
		rm -f "$VOL_UP_FLAG"
		if flag_fresh "$VOL_CHORD_FLAG"; then
			[ ! -f "$VOL_DN_FLAG" ] && rm -f "$VOL_CHORD_FLAG"
			exit 0
		fi
		rm -f "$VOL_CHORD_FLAG"
		if [ -f "$VOL_RPT_FLAG" ]; then
			rm -f "$VOL_RPT_FLAG"
			exit 0
		fi
		step_vol_up
		;;
	vol-down-release)
		rm -f "$VOL_DN_FLAG"
		if flag_fresh "$VOL_CHORD_FLAG"; then
			[ ! -f "$VOL_UP_FLAG" ] && rm -f "$VOL_CHORD_FLAG"
			exit 0
		fi
		rm -f "$VOL_CHORD_FLAG"
		if [ -f "$VOL_RPT_FLAG" ]; then
			rm -f "$VOL_RPT_FLAG"
			exit 0
		fi
		step_vol_down
		;;
	vol-up)
		step_vol_up
		;;
	vol-down)
		step_vol_down
		;;
	torch)
		cur=$(cat "$TORCH" 2>/dev/null || echo 0)
		if [ "$cur" = "0" ]; then
			echo 1 > "$TORCH" 2>/dev/null || true
			osd torch "Flashlight: ON"
		else
			echo 0 > "$TORCH" 2>/dev/null || true
			osd torch "Flashlight: OFF"
		fi
		;;
	home)
		pkill -x wvkbd-mobintl 2>/dev/null || true
		focus_or_launch "cat-s22flip-home" "/usr/local/bin/cat-s22flip-home"
		;;
	back)
		# Close on-screen keyboard first if open
		if pkill -x wvkbd-mobintl 2>/dev/null; then
			exit 0
		fi
		focused=$(swaymsg -t get_tree 2>/dev/null | python3 -c '
import json, sys
def find(n):
    if n.get("focused"):
        return n.get("app_id") or n.get("window_properties", {}).get("class") or ""
    for c in n.get("nodes", []) + n.get("floating_nodes", []):
        r = find(c)
        if r is not None:
            return r
    return None
try:
    print(find(json.load(sys.stdin)) or "")
except Exception:
    print("")
')
		if [ -n "$focused" ] && [ "$focused" != "cat-s22flip-home" ]; then
			swaymsg kill >/dev/null 2>&1
		fi
		;;
	settings)
		focus_or_launch "cat-s22flip-settings" "/usr/local/bin/cat-s22flip-settings"
		;;
	dialer)
		focus_or_launch "cat-s22flip-dialer" "/usr/local/bin/cat-s22flip-dialer"
		;;
	camera)
		focus_or_launch "cat-s22flip-camera" "/usr/local/bin/cat-s22flip-camera"
		;;
	osk)
		if ! pkill -x wvkbd-mobintl 2>/dev/null; then
			nohup wvkbd-mobintl -L 220 --bg 11161f --fg 1e2633 --fg-sp 2a3444 --press ffb300 --text ffffff --text-sp ffb300 >/dev/null 2>&1 &
		fi
		;;
	power-toggle)
		state=$(wlopm 2>/dev/null | awk '/DSI-1/{print $2}')
		if [ "$state" = "off" ]; then
			echo 1 > "$KBD_BL" 2>/dev/null || true
			wlopm --on DSI-1 >/dev/null 2>&1 || true
			swaymsg input type:touch events enabled >/dev/null 2>&1 || true
		else
			echo 0 > "$KBD_BL" 2>/dev/null || true
			wlopm --off DSI-1 >/dev/null 2>&1 || true
		fi
		;;
esac
