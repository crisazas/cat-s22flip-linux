#!/bin/sh
# Cat S22 Flip root cellular/SIM management helper (QMI QRTR + ModemManager/NM).
# Called passwordless via sudo from the native Rust shell Cellular & SIM panel.

set -u

CFG_DIR="/home/cat/.config/cat-s22flip"
APN_FILE="$CFG_DIR/apn.conf"
PREF_FILE="$CFG_DIR/cell_mode.conf"

read_apn() {
	if [ -f "$APN_FILE" ]; then
		v=$(head -n 1 "$APN_FILE" 2>/dev/null | tr -cd 'A-Za-z0-9._-')
		[ -n "$v" ] && { printf '%s' "$v"; return; }
	fi
	# Auto-detect carrier APN from serving PLMN when no custom APN is saved
	srv=$(qmicli -d qrtr://0 --nas-get-serving-system 2>/dev/null || true)
	m_cc=$(printf '%s\n' "$srv" | sed -n "s/.*MCC: '\([^']*\)'.*/\1/p" | head -n 1)
	m_nc=$(printf '%s\n' "$srv" | sed -n "s/.*MNC: '\([^']*\)'.*/\1/p" | head -n 1)
	case "${m_cc}-${m_nc}" in
		334-50|334-050|334-90|334-090) printf 'internet.attmex.mx' ;;
		334-20|334-020) printf 'internet.itelcel.com' ;;
		334-3|334-03|334-030) printf 'internet.movistar.mx' ;;
		334-140) printf 'internet.wm.com' ;;
		*) printf '' ;;
	esac
}

read_pref() {
	if [ -f "$PREF_FILE" ]; then
		v=$(head -n 1 "$PREF_FILE" 2>/dev/null | tr -cd 'a-z0-9')
		[ -n "$v" ] && { printf '%s' "$v"; return; }
	fi
	printf 'auto'
}

plmn_name() {
	case "$1-$2" in
		334-20|334-020) printf 'Telcel' ;;
		334-03|334-030) printf 'Movistar' ;;
		334-50|334-050|334-090) printf 'AT&T MX' ;;
		334-140) printf 'Altan Redes' ;;
		310-260|310-240) printf 'T-Mobile' ;;
		310-410) printf 'AT&T' ;;
		311-480) printf 'Verizon' ;;
		*) printf 'PLMN %s-%s' "$1" "$2" ;;
	esac
}

cmd_status() {
	mode=$(qmicli -d qrtr://0 --dms-get-operating-mode 2>/dev/null | sed -n "s/.*Mode: '\([^']*\)'.*/\1/p" | head -n 1)
	[ -n "$mode" ] || mode="unknown"

	imei=$(qmicli -d qrtr://0 --dms-get-ids 2>/dev/null | sed -n "s/.*IMEI: '\([^']*\)'.*/\1/p" | head -n 1)
	[ -n "$imei" ] || imei="--"

	card_out=$(qmicli -d qrtr://0 --uim-get-card-status 2>/dev/null || true)
	card_raw=$(printf '%s\n' "$card_out" | sed -n "s/.*Card state: '\([^']*\)'.*/\1/p" | head -n 1)
	pin_raw=$(printf '%s\n' "$card_out" | sed -n "s/.*PIN1 state: '\([^']*\)'.*/\1/p" | head -n 1)
	case "$card_raw" in
		present)
			case "$pin_raw" in
				enabled-not-verified) sim_state="pin-required" ;;
				blocked) sim_state="puk-blocked" ;;
				*) sim_state="ready" ;;
			esac
			;;
		*no-atr*) sim_state="no-atr" ;;
		*power-down*) sim_state="power-down" ;;
		absent|"") sim_state="absent" ;;
		*) sim_state="$card_raw" ;;
	esac

	srv_out=$(qmicli -d qrtr://0 --nas-get-serving-system 2>/dev/null || true)
	reg=$(printf '%s\n' "$srv_out" | sed -n "s/.*Registration state: '\([^']*\)'.*/\1/p" | head -n 1)
	[ -n "$reg" ] || reg="unknown"
	det=$(printf '%s\n' "$srv_out" | sed -n "s/.*Status: '\([^']*\)'.*/\1/p" | head -n 1)
	[ "$det" = "limited" ] && [ "$reg" != "registered" ] && reg="limited"

	tech=$(printf '%s\n' "$srv_out" | sed -n "s/.*\[0\]: '\([^']*\)'.*/\1/p" | head -n 1)
	case "$tech" in
		lte) tech="4G LTE" ;;
		umts|hsdpa|hsupa|hspa*) tech="3G UMTS" ;;
		gsm|gprs|edge) tech="2G GSM" ;;
		""|none) tech="None" ;;
	esac

	mcc=$(printf '%s\n' "$srv_out" | sed -n "s/.*MCC: '\([^']*\)'.*/\1/p" | head -n 1)
	mnc=$(printf '%s\n' "$srv_out" | sed -n "s/.*MNC: '\([^']*\)'.*/\1/p" | head -n 1)
	desc=$(printf '%s\n' "$srv_out" | sed -n "s/.*Description: '\([^']*\)'.*/\1/p" | head -n 1)
	if [ -n "$desc" ]; then
		oper="$desc"
	elif [ -n "$mcc" ] && [ -n "$mnc" ]; then
		oper=$(plmn_name "$mcc" "$mnc")
	else
		oper="No Signal"
	fi

	sig_out=$(qmicli -d qrtr://0 --nas-get-signal-strength 2>/dev/null || true)
	dbm=$(printf '%s\n' "$sig_out" | sed -n "s/.*Network '[^']*': '\(-*[0-9]*\) dBm'.*/\1/p" | head -n 1)
	if [ -n "$dbm" ]; then
		# Map -115..-55 dBm -> 0..100%
		pct=$(( (dbm + 115) * 100 / 60 ))
		[ "$pct" -lt 0 ] && pct=0
		[ "$pct" -gt 100 ] && pct=100
	else
		dbm="0"
		pct="0"
	fi

	data_state="off"
	if [ "$(nmcli radio wwan 2>/dev/null || echo enabled)" = "disabled" ]; then
		data_state="off"
	elif nmcli -t -f TYPE,STATE dev 2>/dev/null | grep -qE '^gsm:(connected|connecting)'; then
		data_state="connected"
	elif ip -o addr show dev wwan0 2>/dev/null | grep -qE 'inet |scope global'; then
		data_state="connected"
	elif qmicli -d qrtr://0 --wds-get-packet-service-status 2>/dev/null | grep -qi "'connected'"; then
		data_state="connected"
	fi

	mm_state="no-modem"
	if mmcli -L 2>/dev/null | grep -q "/Modem/"; then
		mm_state="ok"
	fi

	printf 'mode=%s\n' "$mode"
	printf 'imei=%s\n' "$imei"
	printf 'sim=%s\n' "$sim_state"
	printf 'reg=%s\n' "$reg"
	printf 'tech=%s\n' "$tech"
	printf 'oper=%s\n' "$oper"
	printf 'dbm=%s\n' "$dbm"
	printf 'pct=%s\n' "$pct"
	printf 'data=%s\n' "$data_state"
	printf 'apn=%s\n' "$(read_apn)"
	printf 'pref=%s\n' "$(read_pref)"
	printf 'mm=%s\n' "$mm_state"
}

case "${1:-status}" in
	status)
		cmd_status
		;;
	radio)
		case "${2:-on}" in
			on)
				qmicli -d qrtr://0 --dms-set-operating-mode=online >/dev/null 2>&1 || true
				nmcli radio wwan on >/dev/null 2>&1 || true
				echo "Modem radio ON"
				;;
			off)
				qmicli -d qrtr://0 --dms-set-operating-mode=low-power >/dev/null 2>&1 || true
				nmcli radio wwan off >/dev/null 2>&1 || true
				echo "Modem radio OFF (Airplane)"
				;;
		esac
		;;
	sim-reset)
		if [ ! -d /sys/class/net/wwan0 ] && [ -e /sys/bus/platform/devices/4080000.remoteproc:bam-dmux ]; then
			echo 4080000.remoteproc:bam-dmux > /sys/bus/platform/drivers/bam-dmux/unbind 2>/dev/null || true
			echo smsm > /sys/bus/platform/drivers/qcom-smsm/unbind 2>/dev/null || true
			sleep 0.3
			echo smsm > /sys/bus/platform/drivers/qcom-smsm/bind 2>/dev/null || true
			sleep 0.5
			echo auto > /sys/bus/platform/devices/4080000.remoteproc:bam-dmux/power/control 2>/dev/null || true
			sleep 0.2
			echo on > /sys/bus/platform/devices/4080000.remoteproc:bam-dmux/power/control 2>/dev/null || true
			sleep 0.8
			echo auto > /sys/bus/platform/devices/4080000.remoteproc:bam-dmux/power/control 2>/dev/null || true
		fi
		qmicli -d qrtr://0 --dms-set-operating-mode=online >/dev/null 2>&1 || true
		qmicli -d qrtr://0 --uim-sim-power-off=1 >/dev/null 2>&1 || true
		sleep 0.6
		qmicli -d qrtr://0 --uim-sim-power-on=1 >/dev/null 2>&1 || true
		sleep 1.2
		qmicli -d qrtr://0 --uim-reset >/dev/null 2>&1 || true
		[ -x /usr/libexec/msm-modem-uim-selection ] && /usr/libexec/msm-modem-uim-selection >/dev/null 2>&1 || true
		qmicli -d qrtr://0 --dpm-open-port=hw-data-ep-type=bam-dmux,hw-data-ep-iface-number=1,hw-data-rx-id=1,hw-data-tx-id=1 >/dev/null 2>&1 || true
		rc-service modemmanager restart >/dev/null 2>&1 || true
		echo "SIM & modem refreshed"
		;;
	pin)
		pin_code=$(printf '%s' "${2:-}" | tr -cd '0-9')
		[ -n "$pin_code" ] || { echo "Empty PIN" >&2; exit 1; }
		if qmicli -d qrtr://0 --uim-verify-pin="PIN1,${pin_code}" >/dev/null 2>&1; then
			echo "SIM PIN unlocked"
		else
			mmcli -i any --pin="$pin_code" >/dev/null 2>&1 && echo "SIM PIN unlocked" || { echo "Wrong SIM PIN" >&2; exit 1; }
		fi
		;;
	mode)
		m="${2:-auto}"
		mkdir -p "$CFG_DIR"
		printf '%s\n' "$m" > "$PREF_FILE"
		chown -R 10000:10000 "$CFG_DIR" 2>/dev/null || true
		case "$m" in
			lte)  qmicli -d qrtr://0 --nas-set-system-selection-preference="lte" >/dev/null 2>&1 || true ;;
			3g)   qmicli -d qrtr://0 --nas-set-system-selection-preference="umts" >/dev/null 2>&1 || true ;;
			2g)   qmicli -d qrtr://0 --nas-set-system-selection-preference="gsm" >/dev/null 2>&1 || true ;;
			*)    qmicli -d qrtr://0 --nas-set-system-selection-preference="gsm|umts|lte" >/dev/null 2>&1 || true ;;
		esac
		echo "Preferred mode: $m"
		;;
	apn)
		apn_val=$(printf '%s' "${2:-}" | tr -cd 'A-Za-z0-9._-')
		[ -n "$apn_val" ] || { echo "Invalid APN" >&2; exit 1; }
		mkdir -p "$CFG_DIR"
		printf '%s\n' "$apn_val" > "$APN_FILE"
		chown -R 10000:10000 "$CFG_DIR" 2>/dev/null || true
		if nmcli con show cellular >/dev/null 2>&1; then
			nmcli con mod cellular gsm.apn "$apn_val" >/dev/null 2>&1 || true
		fi
		echo "APN saved: $apn_val"
		;;
	data)
		apn_val=$(read_apn)
		case "${2:-on}" in
			on)
				qmicli -d qrtr://0 --dms-set-operating-mode=online >/dev/null 2>&1 || true
				nmcli radio wwan on >/dev/null 2>&1 || true
				if mmcli -L 2>/dev/null | grep -q "/Modem/"; then
					if ! nmcli con show cellular >/dev/null 2>&1; then
						if [ -n "$apn_val" ]; then
							nmcli con add type gsm ifname "*" con-name cellular apn "$apn_val" >/dev/null 2>&1 || true
						else
							nmcli con add type gsm ifname "*" con-name cellular >/dev/null 2>&1 || true
						fi
					elif [ -n "$apn_val" ]; then
						nmcli con mod cellular gsm.apn "$apn_val" >/dev/null 2>&1 || true
					fi
					nmcli con mod cellular connection.autoconnect yes >/dev/null 2>&1 || true
					nmcli con up cellular >/dev/null 2>&1 && echo "Mobile data connected" || echo "Data connect pending (check SIM)"
				else
					qmicli -d qrtr://0 --wds-start-network="apn=${apn_val:-internet}" --client-no-release-cid >/dev/null 2>&1 && echo "WDS data started" || echo "SIM required for Mobile Data"
				fi
				;;
			off)
				nmcli con mod cellular connection.autoconnect no >/dev/null 2>&1 || true
				nmcli con down cellular >/dev/null 2>&1 || true
				nmcli radio wwan off >/dev/null 2>&1 || true
				qmicli -d qrtr://0 --wds-stop-network=disable-autoconnect >/dev/null 2>&1 || true
				echo "Mobile data OFF"
				;;
		esac
		;;
	*)
		echo "Usage: $0 {status|radio on|off|sim-reset|pin <PIN>|mode auto|lte|3g|2g|apn <apn>|data on|off}" >&2
		exit 1
		;;
esac
