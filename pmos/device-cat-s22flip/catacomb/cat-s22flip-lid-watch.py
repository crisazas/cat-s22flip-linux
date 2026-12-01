#!/usr/bin/env python3
"""
Cat S22 Flip Hall-effect flip-lid watcher for Catacomb Wayland sessions.
Listens for SW_LID (EV_SW=5, code=0) on the gpio-keys input device and invokes
cat-s22flip-lid-close / cat-s22flip-lid-open cleanly.
"""

import glob
import os
import struct
import subprocess
import time

EV_SW = 0x05
SW_LID = 0x00
EV_FMT = "llHHI"
EV_SZ = struct.calcsize(EV_FMT)


def find_lid_device():
    for path in sorted(glob.glob("/sys/class/input/event*/device/name")):
        try:
            name = open(path).read().strip().lower()
        except OSError:
            continue
        if "gpio-keys" in name or "hall" in name or "lid" in name:
            ev = os.path.basename(os.path.dirname(os.path.dirname(path)))
            dev = f"/dev/input/{ev}"
            if os.path.exists(dev):
                return dev
    return None


def main():
    while True:
        dev = find_lid_device()
        if not dev:
            time.sleep(2)
            continue
        try:
            with open(dev, "rb") as f:
                while True:
                    raw = f.read(EV_SZ)
                    if not raw or len(raw) < EV_SZ:
                        break
                    _s, _us, etype, code, val = struct.unpack(EV_FMT, raw)
                    if etype == EV_SW and code == SW_LID:
                        cmd = (
                            "/usr/local/bin/cat-s22flip-lid-close"
                            if val
                            else "/usr/local/bin/cat-s22flip-lid-open"
                        )
                        subprocess.Popen(
                            [cmd],
                            stdout=subprocess.DEVNULL,
                            stderr=subprocess.DEVNULL,
                        )
        except OSError:
            time.sleep(2)


if __name__ == "__main__":
    main()
