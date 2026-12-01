#!/usr/bin/env python3
"""
Cat S22 Flip top status bar generator for swaybar (i3bar JSON + Pango).

Displays time, physical keypad input mode [abc|ABC|123], flashlight torch state,
Wi-Fi, Bluetooth, PipeWire volume, and battery percentage/status.
"""

import json
import os
import subprocess
import sys
import time

MODE_FILE = "/run/cat-s22flip-input-mode"
BAT_DIR = "/sys/class/power_supply/pm8916-bms-vm"
TORCH_FILE = "/sys/class/leds/white:torch/brightness"


def read_text(path, default=""):
    try:
        with open(path) as f:
            return f.read().strip()
    except OSError:
        return default


def get_volume():
    try:
        out = subprocess.check_output(
            ["wpctl", "get-volume", "@DEFAULT_AUDIO_SINK@"],
            stderr=subprocess.DEVNULL,
            timeout=1,
            text=True,
        ).strip()
        # Format: "Volume: 0.65" or "Volume: 0.65 [MUTED]"
        parts = out.split()
        val = int(round(float(parts[1]) * 100)) if len(parts) >= 2 else 0
        muted = "[MUTED]" in out
        return val, muted
    except Exception:
        return None, False


def get_wifi():
    oper = read_text("/sys/class/net/wlan0/operstate")
    if oper == "up":
        return "WiFi", "#4ade80"
    if os.path.exists("/sys/class/net/wlan0"):
        return "WiFi", "#64748b"
    return "", "#64748b"


def get_battery():
    cap_s = read_text(os.path.join(BAT_DIR, "capacity"))
    st = read_text(os.path.join(BAT_DIR, "status")).lower()
    if not cap_s:
        return "--%", "#94a3b8"
    try:
        cap = int(cap_s)
    except ValueError:
        return "--%", "#94a3b8"
    if st in ("charging", "full"):
        return f"+{cap}%", "#38bdf8"
    if cap <= 20:
        return f"{cap}%", "#f87171"
    if cap <= 45:
        return f"{cap}%", "#fbbf24"
    return f"{cap}%", "#4ade80"


def main():
    print(json.dumps({"version": 1}), flush=True)
    print("[", flush=True)

    last_slow = 0.0
    vol_val, vol_muted = None, False
    wifi_txt, wifi_col = "", "#64748b"
    bat_txt, bat_col = "--%", "#94a3b8"

    while True:
        now = time.monotonic()
        mode = read_text(MODE_FILE, "abc")
        torch_on = read_text(TORCH_FILE, "0") not in ("", "0")

        if now - last_slow >= 2.0:
            vol_val, vol_muted = get_volume()
            wifi_txt, wifi_col = get_wifi()
            bat_txt, bat_col = get_battery()
            last_slow = now

        blocks = []

        # Input mode pill (highlighted in Cat amber)
        mode_col = "#ffb300" if mode != "123" else "#38bdf8"
        blocks.append({
            "full_text": f"[{mode}]",
            "color": mode_col,
            "separator": False,
            "separator_block_width": 10,
        })

        # Flashlight indicator (only when ON)
        if torch_on:
            blocks.append({
                "full_text": "FL",
                "color": "#fde047",
                "separator": False,
                "separator_block_width": 10,
            })

        # Wi-Fi status
        if wifi_txt:
            blocks.append({
                "full_text": wifi_txt,
                "color": wifi_col,
                "separator": False,
                "separator_block_width": 10,
            })

        # Volume
        if vol_val is not None:
            v_txt = "MUTE" if vol_muted else f"V{vol_val}%"
            v_col = "#f87171" if vol_muted else "#cbd5e1"
            blocks.append({
                "full_text": v_txt,
                "color": v_col,
                "separator": False,
                "separator_block_width": 10,
            })

        # Battery
        blocks.append({
            "full_text": bat_txt,
            "color": bat_col,
            "separator": False,
            "separator_block_width": 12,
        })

        # Clock
        blocks.append({
            "full_text": time.strftime("%H:%M"),
            "color": "#ffffff",
            "separator": False,
            "separator_block_width": 6,
        })

        print(json.dumps(blocks) + ",", flush=True)
        time.sleep(0.5)


if __name__ == "__main__":
    sys.exit(main())
