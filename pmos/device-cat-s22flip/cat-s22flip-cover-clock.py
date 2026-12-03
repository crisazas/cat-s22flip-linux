#!/usr/bin/env python3
"""
Cat S22 Flip 128x128 SPI outer cover display clock & status renderer.

Renders current time (HH:MM), date, and battery percentage/status directly
to the cat-s22flip-cover RGB565 framebuffer without external dependencies.
"""

import datetime
import glob
import os
import signal
import struct
import sys
import time

WIDTH = 128
HEIGHT = 128
PID_FILE = "/tmp/cat-s22flip-cover-clock.pid"
EXT_BL = "/sys/class/leds/white:ext_backlight/brightness"
BAT_DIR = "/sys/class/power_supply/pm8916-bms-vm"

# 5x7 pixel font (each char is 7 rows of 5-bit masks, MSB on the left)
FONT_5X7 = {
    "0": [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
    "1": [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
    "2": [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
    "3": [0x1F, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0E],
    "4": [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
    "5": [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
    "6": [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
    "7": [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
    "8": [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
    "9": [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
    ":": [0x00, 0x04, 0x04, 0x00, 0x04, 0x04, 0x00],
    "%": [0x18, 0x19, 0x02, 0x04, 0x08, 0x13, 0x03],
    "-": [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
    "/": [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
    "+": [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
    " ": [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
    "A": [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
    "B": [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
    "C": [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
    "D": [0x1C, 0x12, 0x11, 0x11, 0x11, 0x12, 0x1C],
    "E": [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
    "F": [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
    "G": [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
    "H": [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
    "I": [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
    "J": [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0C],
    "K": [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
    "L": [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
    "M": [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
    "N": [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
    "O": [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
    "P": [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
    "Q": [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
    "R": [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
    "S": [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
    "T": [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
    "U": [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
    "V": [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
    "W": [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
    "X": [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
    "Y": [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
    "Z": [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
}


def rgb565(r, g, b):
    return ((r & 0xF8) << 8) | ((g & 0xFC) << 3) | (b >> 3)


def find_cover_fb():
    for name_path in sorted(glob.glob("/sys/class/graphics/fb*/name")):
        try:
            name = open(name_path).read().strip()
        except OSError:
            continue
        if "cover" in name or "cat-s22flip-cov" in name:
            fb_name = os.path.basename(os.path.dirname(name_path))
            fb_dev = "/dev/" + fb_name
            if os.path.exists(fb_dev):
                try:
                    with open(f"/sys/class/graphics/{fb_name}/blank", "w") as bf:
                        bf.write("0\n")
                except OSError:
                    pass
                return fb_dev
    return None


def set_backlight(on):
    try:
        with open(EXT_BL, "w") as f:
            f.write("1\n" if on else "0\n")
    except OSError:
        pass


def read_battery():
    cap = None
    status = ""
    try:
        cap = int(open(os.path.join(BAT_DIR, "capacity")).read().strip())
    except (OSError, ValueError):
        pass
    try:
        status = open(os.path.join(BAT_DIR, "status")).read().strip()
    except OSError:
        pass
    return cap, status


def kill_existing():
    try:
        pid = int(open(PID_FILE).read().strip())
        if pid != os.getpid():
            os.kill(pid, signal.SIGTERM)
            time.sleep(0.05)
    except (OSError, ValueError):
        pass
    try:
        os.remove(PID_FILE)
    except OSError:
        pass


def draw_rect(buf, x0, y0, w, h, color):
    lo = color & 0xFF
    hi = (color >> 8) & 0xFF
    for y in range(max(0, y0), min(HEIGHT, y0 + h)):
        row_off = y * WIDTH * 2
        for x in range(max(0, x0), min(WIDTH, x0 + w)):
            idx = row_off + x * 2
            buf[idx] = lo
            buf[idx + 1] = hi


def draw_text(buf, x0, y0, text, color, scale=1, spacing=1):
    cursor = x0
    for ch in text.upper():
        glyph = FONT_5X7.get(ch, FONT_5X7[" "])
        for row_idx, bits in enumerate(glyph):
            for col_idx in range(5):
                if bits & (1 << (4 - col_idx)):
                    draw_rect(
                        buf,
                        cursor + col_idx * scale,
                        y0 + row_idx * scale,
                        scale,
                        scale,
                        color,
                    )
        cursor += (5 + spacing) * scale


def text_width(text, scale=1, spacing=1):
    if not text:
        return 0
    return (len(text) * (5 + spacing) - spacing) * scale


def render_clock(fb_dev):
    buf = bytearray(WIDTH * HEIGHT * 2)
    now = datetime.datetime.now()
    cap, status = read_battery()

    c_white = rgb565(255, 255, 255)
    c_cyan = rgb565(96, 220, 255)
    c_muted = rgb565(150, 165, 185)
    c_amber = rgb565(255, 196, 48)
    c_line = rgb565(40, 60, 80)

    # Top accent bar + CAT S22 header
    draw_rect(buf, 0, 0, WIDTH, 3, c_amber)
    hdr = "CAT S22"
    draw_text(buf, (WIDTH - text_width(hdr, 1, 1)) // 2, 10, hdr, c_amber, scale=1)
    draw_rect(buf, 12, 22, WIDTH - 24, 1, c_line)

    # Big HH:MM time (scale 3 -> 15x21 px per char, ~93 px wide)
    t_str = now.strftime("%H:%M")
    tw = text_width(t_str, scale=3, spacing=1)
    draw_text(buf, (WIDTH - tw) // 2, 34, t_str, c_white, scale=3, spacing=1)

    # Date line (e.g. "TUE 01 DEC")
    d_str = now.strftime("%a %d %b")
    dw = text_width(d_str, scale=1, spacing=1)
    draw_text(buf, (WIDTH - dw) // 2, 66, d_str, c_muted, scale=1, spacing=1)

    draw_rect(buf, 12, 82, WIDTH - 24, 1, c_line)

    # Battery bar and label
    if cap is not None:
        charging = status.lower() in ("charging", "full")
        if charging:
            c_bat = c_cyan
            b_str = f"CHG {cap}%"
        elif cap <= 20:
            c_bat = rgb565(255, 72, 72)
            b_str = f"BAT {cap}%"
        elif cap <= 45:
            c_bat = c_amber
            b_str = f"BAT {cap}%"
        else:
            c_bat = rgb565(80, 235, 120)
            b_str = f"BAT {cap}%"

        # Battery gauge bar (100x10)
        bx, by, bw, bh = 14, 92, 100, 10
        draw_rect(buf, bx, by, bw, 1, c_muted)
        draw_rect(buf, bx, by + bh - 1, bw, 1, c_muted)
        draw_rect(buf, bx, by, 1, bh, c_muted)
        draw_rect(buf, bx + bw - 1, by, 1, bh, c_muted)
        fill_w = max(0, min(bw - 4, int((bw - 4) * cap / 100)))
        if fill_w > 0:
            draw_rect(buf, bx + 2, by + 2, fill_w, bh - 4, c_bat)

        bw_txt = text_width(b_str, scale=1, spacing=1)
        draw_text(buf, (WIDTH - bw_txt) // 2, 109, b_str, c_bat, scale=1, spacing=1)

    with open(fb_dev, "wb") as f:
        f.write(buf)


def clear_fb(fb_dev):
    if not fb_dev:
        return
    try:
        with open(fb_dev, "wb") as f:
            f.write(bytes(WIDTH * HEIGHT * 2))
    except OSError:
        pass


def main():
    cmd = sys.argv[1] if len(sys.argv) > 1 else "show"
    fb_dev = find_cover_fb()

    if cmd == "off":
        kill_existing()
        set_backlight(False)
        clear_fb(fb_dev)
        return 0

    if cmd == "show":
        duration = float(sys.argv[2]) if len(sys.argv) > 2 else 8.0
        kill_existing()
        if not fb_dev:
            return 1

        # Handle SIGTERM cleanly so lid-open cancels the sleep immediately
        cancelled = False

        def on_term(_sig, _frame):
            nonlocal cancelled
            cancelled = True

        signal.signal(signal.SIGTERM, on_term)
        with open(PID_FILE, "w") as f:
            f.write(f"{os.getpid()}\n")

        try:
            render_clock(fb_dev)
            set_backlight(True)
            if duration > 0:
                end = time.monotonic() + duration
                while not cancelled and time.monotonic() < end:
                    time.sleep(0.1)
                if not cancelled:
                    set_backlight(False)
        finally:
            try:
                if open(PID_FILE).read().strip() == str(os.getpid()):
                    os.remove(PID_FILE)
            except OSError:
                pass
        return 0

    print(f"Usage: {sys.argv[0]} [show [seconds]|off]", file=sys.stderr)
    return 2


if __name__ == "__main__":
    sys.exit(main())
