#!/usr/bin/env python3
"""Cat S22 Flip powered-off charging mode daemon.

Runs early in OpenRC (before tinydm, NetworkManager, ModemManager, Bluetooth).
Activates ONLY when the phone booted purely because a USB charger was plugged in
while powered off:
  1. `androidboot.mode=charger` in /proc/cmdline, OR
  2. PM8916 PON_REASON1 (reg 0x0808) has USB_CHG (0x10) set, KPDPWR_N (0x80)
     clear, HARD_RESET/SMPL (0x03) clear, WARM_RESET_REASON1/2 (0x080a/0x080b)
     zero, AND pm8916-lbc-chgr/online == 1.

While in off-mode charging:
  - Keeps CPUs in powersave, main backlight & keypad LED off, no GUI/radios.
  - Shows current battery % on the 1.44" outer cover screen on plug-in, short
    Power tap, or flip-lid open/close.
  - Hold Power >= 1.5s -> exits cleanly so normal OS boot continues.
  - Unplug USB charger -> cleanly runs `poweroff -f` (no reboot/brownout).
"""

import glob
import os
import select
import struct
import subprocess
import sys
import time

EV_FMT = "llHHI"
EV_SIZE = struct.calcsize(EV_FMT)
EV_KEY = 0x01
EV_SW = 0x05
KEY_POWER = 116
SW_LID = 0

CHARGER_ONLINE = "/sys/class/power_supply/pm8916-lbc-chgr/online"
MAIN_BL = "/sys/class/backlight/backlight/brightness"
KBD_BL = "/sys/class/leds/white:kbd_backlight/brightness"
PON_REGMAP = "/sys/kernel/debug/regmap/0-00/registers"


def read_str(path, default=""):
    try:
        with open(path, "r", encoding="utf-8", errors="ignore") as f:
            return f.read().strip()
    except OSError:
        return default


def write_str(path, val):
    try:
        with open(path, "w", encoding="utf-8") as f:
            f.write(val)
    except OSError:
        pass


def read_pon_regs():
    regs = {}
    if not os.path.exists(PON_REGMAP):
        subprocess.run(["mount", "-t", "debugfs", "none", "/sys/kernel/debug"],
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        with open(PON_REGMAP, "r", encoding="utf-8", errors="ignore") as f:
            for line in f:
                if line.startswith(("0808:", "0809:", "080a:", "080b:")):
                    k, v = line.split(":", 1)
                    regs[int(k, 16)] = int(v.strip(), 16)
    except (OSError, ValueError):
        pass
    return regs


def is_charger_boot():
    cmdline = read_str("/proc/cmdline")
    if "androidboot.mode=charger" in cmdline.split():
        return True, "cmdline"

    online = read_str(CHARGER_ONLINE, "0")
    if online != "1":
        return False, "charger_offline"

    regs = read_pon_regs()
    pon1 = regs.get(0x0808, 0)
    warm1 = regs.get(0x080A, 0)
    warm2 = regs.get(0x080B, 0)

    # Pure USB_CHG cold power-on: USB_CHG (0x10) set, no KPDPWR_N (0x80),
    # no HARD_RESET/SMPL (0x03), no warm software reboot.
    if (pon1 & 0x10) and not (pon1 & 0x83) and warm1 == 0 and warm2 == 0:
        return True, f"pon1=0x{pon1:02x}"

    return False, f"normal(pon1=0x{pon1:02x},w1=0x{warm1:02x},w2=0x{warm2:02x})"


def show_cover_battery(secs=6):
    if os.path.isfile("/usr/local/bin/cat-s22flip-shell"):
        subprocess.Popen(
            ["/usr/local/bin/cat-s22flip-shell", "--cover", "show", str(secs)],
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        )
    elif os.path.isfile("/usr/local/bin/cat-s22flip-cover-clock"):
        subprocess.Popen(
            ["/usr/local/bin/cat-s22flip-cover-clock", "show", str(secs)],
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        )


def hide_cover():
    if os.path.isfile("/usr/local/bin/cat-s22flip-shell"):
        subprocess.run(["/usr/local/bin/cat-s22flip-shell", "--cover", "off"],
                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def open_key_fds():
    fds = []
    for p in sorted(glob.glob("/sys/class/input/event*/device/name")):
        name = read_str(p).lower()
        if any(k in name for k in ("pwrkey", "gpio-keys", "pon")):
            ev = "/dev/input/" + p.split("/")[4]
            try:
                fds.append(os.open(ev, os.O_RDONLY | os.O_NONBLOCK))
            except OSError:
                pass
    return fds


def pulse_haptic(ms=70):
    try:
        subprocess.Popen(
            ["/usr/local/bin/cat-s22flip-shell", "--haptic", str(ms)],
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
        )
    except OSError:
        pass


def enter_charger_mode():
    # Minimal power footprint while charging
    for g in glob.glob("/sys/devices/system/cpu/cpu*/cpufreq/scaling_governor"):
        write_str(g, "powersave\n")
    write_str(MAIN_BL, "0\n")
    write_str(KBD_BL, "0\n")

    show_cover_battery(6)
    fds = open_key_fds()
    pwr_down_ts = None
    offline_ticks = 0

    try:
        while True:
            # Check charger presence
            if read_str(CHARGER_ONLINE, "0") != "1":
                offline_ticks += 1
                if offline_ticks >= 2:
                    hide_cover()
                    write_str(MAIN_BL, "0\n")
                    write_str(KBD_BL, "0\n")
                    os.sync()
                    subprocess.run(["poweroff", "-f"])
                    return 0
            else:
                offline_ticks = 0

            # If Power key is held >= 0.8s, vibrate + light keypad/main screen & boot normal OS immediately!
            if pwr_down_ts is not None and (time.monotonic() - pwr_down_ts) >= 0.8:
                hide_cover()
                pulse_haptic(85)
                for g in glob.glob("/sys/devices/system/cpu/cpu*/cpufreq/scaling_governor"):
                    write_str(g, "schedutil\n")
                saved_bl = read_str("/home/cat/.config/cat-s22flip/brightness", "140")
                if not saved_bl.isdigit() or int(saved_bl) < 20:
                    saved_bl = "140"
                write_str(MAIN_BL, f"{saved_bl}\n")
                write_str(KBD_BL, "1\n")
                return 0

            timeout = 0.15 if pwr_down_ts is not None else 1.0
            if fds:
                rlist, _, _ = select.select(fds, [], [], timeout)
                for fd in rlist:
                    try:
                        buf = os.read(fd, EV_SIZE * 16)
                    except OSError:
                        continue
                    for off in range(0, len(buf) - EV_SIZE + 1, EV_SIZE):
                        _, _, etype, code, val = struct.unpack_from(EV_FMT, buf, off)
                        if etype == EV_KEY and code == KEY_POWER:
                            if val == 1:
                                pwr_down_ts = time.monotonic()
                                # Immediate tactile/LED acknowledgement so user knows Power was detected
                                write_str(KBD_BL, "1\n")
                            elif val == 0:
                                if pwr_down_ts is not None and (time.monotonic() - pwr_down_ts) < 0.8:
                                    write_str(KBD_BL, "0\n")
                                    show_cover_battery(6)
                                pwr_down_ts = None
                        elif etype == EV_SW and code == SW_LID:
                            show_cover_battery(6)
            else:
                time.sleep(timeout)
    finally:
        for fd in fds:
            try:
                os.close(fd)
            except OSError:
                pass


def main():
    active, reason = is_charger_boot()
    if len(sys.argv) > 1 and sys.argv[1] == "--status":
        print(f"charger_boot={int(active)} reason={reason}")
        return 0
    if not active:
        return 0
    return enter_charger_mode()


if __name__ == "__main__":
    sys.exit(main())
