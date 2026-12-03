#!/bin/sh
# Cat S22 Flip hardware RTC wake-alarm & customizable ring engine.
# Arms /sys/class/rtc/rtc0/wakealarm (PM8916 RTC) so alarms wake the phone
# even when the lid is closed and the device is suspended in mem/s2idle.
#
# Subcommands:
#   sync                       Compute next enabled alarm & arm rtc0 wakealarm
#   status                     Print next alarm & hardware rtc0 wakealarm info
#   check-due                  Check if an alarm (or snooze) is due now & ring it
#   ring <label> <mode> <tone> Start ringing (sound/vibrate/cover) until stopped
#   preview <mode> <tone>      Play a 3-second preview of mode + tone
#   snooze [mins]              Stop current ring and snooze for N minutes (default 5)
#   stop                       Stop any active ring and re-sync next RTC alarm

set -u

USER_NAME="cat"
USER_UID="10000"
HOME_DIR="/home/cat"
CFG_DIR="$HOME_DIR/.config/cat-s22flip"
ALARMS_TSV="$CFG_DIR/alarms.tsv"
NEXT_TSV="/tmp/cat-s22flip-alarm-next.tsv"
SNOOZE_FILE="/tmp/cat-s22flip-alarm-snooze.tsv"
RING_FILE="/tmp/cat-s22flip-alarm-ringing"
RING_PID="/tmp/cat-s22flip-alarm-ring.pid"
LAST_FIRED="/tmp/cat-s22flip-alarm-lastfired"
TONE_DIR="/tmp/cat-s22flip-tones"
RTC_WAKE="/sys/class/rtc/rtc0/wakealarm"
VIB_DEV="/sys/class/leds/vibrator"

ensure_tone_wav() {
	tone="$1"
	mkdir -p "$TONE_DIR"
	wav="$TONE_DIR/${tone}.wav"
	[ -s "$wav" ] && { printf '%s' "$wav"; return 0; }
	python3 - "$tone" "$wav" <<'PYEOF'
import math, struct, sys, wave

tone, out_path = sys.argv[1], sys.argv[2]
sr = 22050
samples = []

def add_note(freqs, dur, amp=0.55, decay=2.5, sq=False):
    n = int(sr * dur)
    for i in range(n):
        t = i / sr
        env = math.exp(-decay * t / max(dur, 0.05))
        if i < 200:
            env *= i / 200.0
        if i > n - 200:
            env *= max(0.0, (n - i) / 200.0)
        val = 0.0
        for f in freqs:
            if f <= 0:
                continue
            s = math.sin(2.0 * math.pi * f * t)
            if sq:
                s = 0.65 if s >= 0 else -0.65
            val += s
        if freqs:
            val /= len(freqs)
        samples.append(max(-1.0, min(1.0, val * amp * env)))

def add_sil(dur):
    samples.extend([0.0] * int(sr * dur))

if tone == "digital":
    for _ in range(4):
        add_note([2400], 0.08, 0.65, 0.5, sq=True)
        add_sil(0.06)
    add_sil(0.45)
elif tone == "chime":
    for f in (523.25, 659.25, 783.99, 1046.5):
        add_note([f, f * 2.0], 0.28, 0.50, 3.0)
    add_note([523.25, 659.25, 783.99, 1046.5], 0.65, 0.55, 2.2)
    add_sil(0.50)
elif tone == "retro":
    mel = [(659,0.12),(784,0.12),(1318,0.14),(1046,0.12),(1174,0.12),(1568,0.22)]
    for f, d in mel:
        add_note([f], d, 0.55, 0.8, sq=True)
        add_sil(0.03)
    add_sil(0.40)
elif tone == "radar":
    for _ in range(3):
        add_note([880, 1760], 0.14, 0.60, 1.5)
        add_sil(0.08)
        add_note([1175, 2350], 0.18, 0.60, 1.5)
        add_sil(0.18)
    add_sil(0.35)
else:  # classic bell
    for _ in range(2):
        for _ in range(6):
            add_note([1046, 1318, 2093], 0.065, 0.60, 1.8)
            add_sil(0.02)
        add_sil(0.38)

with wave.open(out_path, "wb") as wf:
    wf.setnchannels(1)
    wf.setsampwidth(2)
    wf.setframerate(sr)
    buf = bytearray()
    for s in samples:
        buf += struct.pack("<h", int(s * 32000))
    wf.writeframes(buf)
PYEOF
	chmod 644 "$wav" 2>/dev/null || true
	printf '%s' "$wav"
}

pulse_vibrator() {
	ms="${1:-350}"
	if [ -w "$VIB_DEV/duration" ] && [ -w "$VIB_DEV/activate" ]; then
		printf '%s' "$ms" > "$VIB_DEV/duration" 2>/dev/null || true
		printf '1' > "$VIB_DEV/activate" 2>/dev/null || true
	elif [ -w "$VIB_DEV/brightness" ]; then
		printf '1' > "$VIB_DEV/brightness" 2>/dev/null || true
		sleep 0.35
		printf '0' > "$VIB_DEV/brightness" 2>/dev/null || true
	fi
}

resolve_audio_file() {
	tone="$1"
	case "$tone" in
		file:*)
			fp="${tone#file:}"
			if [ -f "$fp" ]; then
				printf '%s' "$fp"
				return 0
			fi
			ensure_tone_wav "classic"
			;;
		digital|chime|retro|radar|classic)
			ensure_tone_wav "$tone"
			;;
		*)
			if [ -f "$tone" ]; then
				printf '%s' "$tone"
			else
				ensure_tone_wav "classic"
			fi
			;;
	esac
}

play_as_user() {
	audio_path="$1"
	loop_flag="$2" # "loop" or "once"
	# Run audio playback inside user cat's PipeWire session
	su -s /bin/sh "$USER_NAME" -c "
		export XDG_RUNTIME_DIR=/run/user/$USER_UID
		export DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/$USER_UID/bus
		wpctl set-mute @DEFAULT_AUDIO_SINK@ 0 >/dev/null 2>&1 || true
		if [ \"$loop_flag\" = \"loop\" ]; then
			if command -v mpv >/dev/null 2>&1; then
				exec mpv --no-video --really-quiet --loop-file=inf --volume=100 \"$audio_path\"
			else
				while true; do
					pw-play \"$audio_path\" >/dev/null 2>&1 || aplay -q \"$audio_path\" >/dev/null 2>&1 || sleep 1
				done
			fi
		else
			if command -v mpv >/dev/null 2>&1; then
				timeout 3.2 mpv --no-video --really-quiet --volume=95 \"$audio_path\" >/dev/null 2>&1 || true
			else
				timeout 3.2 pw-play \"$audio_path\" >/dev/null 2>&1 || timeout 3.2 aplay -q \"$audio_path\" >/dev/null 2>&1 || true
			fi
		fi
	" >/dev/null 2>&1
}

cmd_sync() {
	# Compute next upcoming enabled alarm (or snooze) in local timezone and arm rtc0
	next_line=$(python3 - "$ALARMS_TSV" "$SNOOZE_FILE" <<'PYEOF'
import os, sys, time

alarms_path, snooze_path = sys.argv[1], sys.argv[2]
now = int(time.time())
best = None  # (epoch, label, mode, tone, hm_str)

if os.path.exists(snooze_path):
    try:
        parts = open(snooze_path, "r", encoding="utf-8").read().strip().split("\t")
        ep = int(parts[0])
        if ep > now - 15:
            lt = time.localtime(ep)
            best = (
                ep,
                parts[1] if len(parts) > 1 else "Snooze",
                parts[2] if len(parts) > 2 else "both",
                parts[3] if len(parts) > 3 else "classic",
                f"{lt.tm_hour:02d}:{lt.tm_min:02d}",
            )
    except Exception:
        pass

if os.path.exists(alarms_path):
    lt_now = time.localtime(now)
    for line in open(alarms_path, "r", encoding="utf-8"):
        p = line.rstrip("\n").split("\t")
        if len(p) < 4 or p[2] != "1":
            continue
        try:
            ah = int(p[0]) % 24
            am = int(p[1]) % 60
        except ValueError:
            continue
        label = p[3] or "Alarm"
        mode = p[4] if len(p) > 4 and p[4] else "both"
        tone = p[5] if len(p) > 5 and p[5] else "classic"
        # Construct today's timestamp for (ah, am, 00) in local TZ
        cand = int(time.mktime((lt_now.tm_year, lt_now.tm_mon, lt_now.tm_mday, ah, am, 0, -1, -1, -1)))
        if cand <= now + 5:
            # Schedule for tomorrow (DST-safe via calendar day + 1)
            cand = int(time.mktime((lt_now.tm_year, lt_now.tm_mon, lt_now.tm_mday + 1, ah, am, 0, -1, -1, -1)))
        if best is None or cand < best[0]:
            best = (cand, label, mode, tone, f"{ah:02d}:{am:02d}")

if best is not None:
    print(f"{best[0]}\t{best[1]}\t{best[2]}\t{best[3]}\t{best[4]}")
PYEOF
)

	if [ -w "$RTC_WAKE" ]; then
		echo 0 > "$RTC_WAKE" 2>/dev/null || true
	fi

	if [ -n "$next_line" ]; then
		ep=$(printf '%s' "$next_line" | cut -f1)
		hm=$(printf '%s' "$next_line" | cut -f5)
		now_wall=$(date +%s)
		delta=$((ep - now_wall))
		[ "$delta" -lt 5 ] && delta=5
		# PM8916 RTC hardware clock (/sys/class/rtc/rtc0/since_epoch) counts
		# from 1970 independently of NTP wall-clock time; convert via delta!
		rtc_now=$(cat /sys/class/rtc/rtc0/since_epoch 2>/dev/null | tr -cd '0-9')
		if [ -n "$rtc_now" ]; then
			rtc_target=$((rtc_now + delta))
		else
			rtc_target="$ep"
		fi
		if [ -w "$RTC_WAKE" ]; then
			printf '%s\n' "$rtc_target" > "$RTC_WAKE" 2>/dev/null || true
		fi
		printf '%s\n' "$next_line" > "$NEXT_TSV"
		chmod 644 "$NEXT_TSV" 2>/dev/null || true
		echo "RTC wake armed for $hm (in ${delta}s, rtc0=${rtc_target})"
	else
		rm -f "$NEXT_TSV" 2>/dev/null || true
		echo "RTC wake cleared (no enabled alarms)"
	fi
}

cmd_status() {
	rtc_val=$(cat "$RTC_WAKE" 2>/dev/null || true)
	[ -n "$rtc_val" ] || rtc_val="0"
	next_hm=""
	next_label=""
	if [ -f "$NEXT_TSV" ]; then
		next_hm=$(cut -f5 "$NEXT_TSV" 2>/dev/null || true)
		next_label=$(cut -f2 "$NEXT_TSV" 2>/dev/null || true)
	fi
	ringing="0"
	[ -f "$RING_FILE" ] && ringing="1"
	printf 'rtc_epoch=%s\nnext_hm=%s\nnext_label=%s\nringing=%s\n' "$rtc_val" "$next_hm" "$next_label" "$ringing"
}

cmd_stop() {
	if [ -f "$RING_PID" ]; then
		rpid=$(cat "$RING_PID" 2>/dev/null | tr -cd '0-9')
		if [ -n "$rpid" ]; then
			pkill -TERM -P "$rpid" 2>/dev/null || true
			kill -TERM "$rpid" 2>/dev/null || true
			sleep 0.1
			pkill -KILL -P "$rpid" 2>/dev/null || true
			kill -KILL "$rpid" 2>/dev/null || true
		fi
		rm -f "$RING_PID"
	fi
	# Stop any stray alarm mpv/pw-play from our tone dir
	pkill -f "cat-s22flip-tones" 2>/dev/null || true
	rm -f "$RING_FILE" "$SNOOZE_FILE"
	cmd_sync >/dev/null 2>&1 || true
	echo "Alarm stopped"
}

cmd_ring() {
	label="${1:-Alarm}"
	mode="${2:-both}"
	tone="${3:-classic}"

	# Stop any prior ring cleanly (without clearing snooze yet)
	if [ -f "$RING_PID" ]; then
		rpid=$(cat "$RING_PID" 2>/dev/null | tr -cd '0-9')
		[ -n "$rpid" ] && { pkill -TERM -P "$rpid" 2>/dev/null || true; kill -TERM "$rpid" 2>/dev/null || true; }
		rm -f "$RING_PID"
	fi

	hm=$(date +%H:%M)
	printf '%s\t%s\t%s\t%s\n' "$hm" "$label" "$mode" "$tone" > "$RING_FILE"
	chmod 644 "$RING_FILE" 2>/dev/null || true

	audio_path=""
	if [ "$mode" != "vibrate" ]; then
		audio_path=$(resolve_audio_file "$tone")
	fi

	# Notify user UI & wake outer cover screen (works even when lid is closed!)
	su -s /bin/sh "$USER_NAME" -c "
		export XDG_RUNTIME_DIR=/run/user/$USER_UID
		export DBUS_SESSION_BUS_ADDRESS=unix:path=/run/user/$USER_UID/bus
		for s in /run/user/$USER_UID/sway-ipc.*.sock; do [ -S \"\$s\" ] && export SWAYSOCK=\"\$s\" && break; done
		for w in /run/user/$USER_UID/wayland-*; do [ -S \"\$w\" ] && export WAYLAND_DISPLAY=\$(basename \"\$w\") && break; done
		dunstify -u critical -a Clock 'Alarm!' '$hm — $label' >/dev/null 2>&1 || true
		if [ -f /tmp/cat-s22flip-screen-off ]; then
			/usr/local/bin/cat-s22flip-shell --cover show 30 >/dev/null 2>&1 &
		else
			/usr/local/bin/cat-s22flip-shell --clock >/dev/null 2>&1 &
		fi
	" >/dev/null 2>&1 &

	# Background ring loop (sound + vibrator, auto-stops after 180s if untouched)
	(
		if [ -n "$audio_path" ] && [ "$mode" != "vibrate" ]; then
			play_as_user "$audio_path" "loop" &
			audio_pid=$!
		else
			audio_pid=""
		fi

		t=0
		while [ "$t" -lt 180 ] && [ -f "$RING_FILE" ]; do
			if [ "$mode" = "both" ] || [ "$mode" = "vibrate" ]; then
				pulse_vibrator 450
				sleep 0.55
				pulse_vibrator 450
				sleep 0.85
			else
				sleep 1.4
			fi
			t=$((t + 1))
		done

		[ -n "$audio_pid" ] && kill -TERM "$audio_pid" 2>/dev/null || true
		pkill -f "cat-s22flip-tones" 2>/dev/null || true
		rm -f "$RING_FILE" "$RING_PID"
	) </dev/null >/dev/null 2>&1 &
	printf '%s\n' "$!" > "$RING_PID"
	chmod 644 "$RING_PID" 2>/dev/null || true
	echo "Ringing: $label ($mode / $tone)"
}

cmd_snooze() {
	mins="${1:-5}"
	label="Snooze"
	mode="both"
	tone="classic"
	if [ -f "$RING_FILE" ]; then
		label=$(cut -f2 "$RING_FILE" 2>/dev/null || echo "Snooze")
		mode=$(cut -f3 "$RING_FILE" 2>/dev/null || echo "both")
		tone=$(cut -f4 "$RING_FILE" 2>/dev/null || echo "classic")
	fi
	cmd_stop >/dev/null 2>&1 || true
	now=$(date +%s)
	target=$((now + mins * 60))
	printf '%s\t%s\t%s\t%s\n' "$target" "$label" "$mode" "$tone" > "$SNOOZE_FILE"
	chmod 644 "$SNOOZE_FILE" 2>/dev/null || true
	cmd_sync
}

cmd_check_due() {
	# Already ringing?
	[ -f "$RING_FILE" ] && exit 0

	due=$(python3 - "$ALARMS_TSV" "$SNOOZE_FILE" "$NEXT_TSV" "$LAST_FIRED" <<'PYEOF'
import os, sys, time

alarms_path, snooze_path, next_path, last_path = sys.argv[1:5]
now = int(time.time())
lt = time.localtime(now)
cur_key = f"{lt.tm_year}-{lt.tm_mon}-{lt.tm_mday}-{lt.tm_hour:02d}:{lt.tm_min:02d}"
last_key = ""
if os.path.exists(last_path):
    last_key = open(last_path, "r", encoding="utf-8").read().strip()

# 1. Check pending snooze first
if os.path.exists(snooze_path):
    try:
        p = open(snooze_path, "r", encoding="utf-8").read().strip().split("\t")
        ep = int(p[0])
        if now >= ep - 3 and now <= ep + 120:
            os.remove(snooze_path)
            print(f"SNOOZE\t{p[1] if len(p)>1 else 'Snooze'}\t{p[2] if len(p)>2 else 'both'}\t{p[3] if len(p)>3 else 'classic'}")
            sys.exit(0)
    except Exception:
        pass

# 2. Check scheduled next_tsv (handles waking right on RTC epoch even if +15s drift)
if os.path.exists(next_path):
    try:
        p = open(next_path, "r", encoding="utf-8").read().strip().split("\t")
        ep = int(p[0])
        key = f"ep:{ep}"
        if now >= ep - 3 and now <= ep + 90 and last_key != key and last_key != cur_key:
            open(last_path, "w", encoding="utf-8").write(cur_key)
            print(f"DUE\t{p[1]}\t{p[2]}\t{p[3]}")
            sys.exit(0)
    except Exception:
        pass

# 3. Direct HH:MM check against alarms.tsv
if last_key != cur_key and os.path.exists(alarms_path):
    for line in open(alarms_path, "r", encoding="utf-8"):
        p = line.rstrip("\n").split("\t")
        if len(p) >= 4 and p[2] == "1":
            try:
                ah = int(p[0]) % 24
                am = int(p[1]) % 60
            except ValueError:
                continue
            if ah == lt.tm_hour and am == lt.tm_min:
                open(last_path, "w", encoding="utf-8").write(cur_key)
                label = p[3] or "Alarm"
                mode = p[4] if len(p) > 4 and p[4] else "both"
                tone = p[5] if len(p) > 5 and p[5] else "classic"
                print(f"DUE\t{label}\t{mode}\t{tone}")
                sys.exit(0)
PYEOF
)
	if [ -n "$due" ]; then
		label=$(printf '%s' "$due" | cut -f2)
		mode=$(printf '%s' "$due" | cut -f3)
		tone=$(printf '%s' "$due" | cut -f4)
		cmd_ring "$label" "$mode" "$tone"
		cmd_sync >/dev/null 2>&1 || true
	fi
}

cmd_preview() {
	mode="${1:-both}"
	tone="${2:-classic}"
	if [ "$mode" = "both" ] || [ "$mode" = "vibrate" ]; then
		(
			pulse_vibrator 300
			sleep 0.45
			pulse_vibrator 300
		) >/dev/null 2>&1 &
	fi
	if [ "$mode" != "vibrate" ]; then
		wav=$(resolve_audio_file "$tone")
		play_as_user "$wav" "once"
	else
		sleep 1.0
	fi
}

case "${1:-status}" in
	sync) cmd_sync ;;
	status) cmd_status ;;
	check-due) cmd_check_due ;;
	ring) cmd_ring "${2:-Alarm}" "${3:-both}" "${4:-classic}" ;;
	preview) cmd_preview "${2:-both}" "${3:-classic}" ;;
	snooze) cmd_snooze "${2:-5}" ;;
	stop) cmd_stop ;;
	*)
		echo "Usage: $0 {sync|status|check-due|ring <label> <mode> <tone>|preview <mode> <tone>|snooze [mins]|stop}" >&2
		exit 1
		;;
esac
