#!/usr/bin/env python3
"""
Cat S22 Flip physical 5x5 keypad multitap (abc / ABC / 123) uinput daemon.

Grabs the hardware cat-s22flip-keypad evdev node and emits standard Linux
key events via /dev/uinput so users can type lowercase letters, uppercase
letters, symbols, and digits in any Wayland/Sway/Sxmo application.

Controls:
  - Short press '#': cycle input mode: abc -> ABC -> 123
  - Long press '#' (>= 500 ms): type '#'
  - Long press '0'-'9' in abc/ABC mode (>= 500 ms): type the digit directly
  - Short press '2'-'9', '1', '0', '*' in abc/ABC mode: multitap within 800 ms
  - Press RIGHT while an uncommitted multitap char is active: commit immediately
  - Navigation/control keys (arrows, ENTER, BACKSPACE, BACK, HOME, etc.):
    passed through immediately with full press/release fidelity.
"""

import fcntl
import glob
import os
import select
import signal
import struct
import sys
import time

# Linux input constants (aarch64)
EV_SYN = 0x00
EV_KEY = 0x01
SYN_REPORT = 0

EVIOCGRAB = 0x40044590
UI_SET_EVBIT = 0x40045564
UI_SET_KEYBIT = 0x40045565
UI_DEV_SETUP = 0x405C5503
UI_DEV_CREATE = 0x5501
UI_DEV_DESTROY = 0x5502
BUS_VIRTUAL = 0x06

INPUT_EVENT_FMT = "llHHi"
INPUT_EVENT_SIZE = struct.calcsize(INPUT_EVENT_FMT)

# Linux keycodes (include/uapi/linux/input-event-codes.h)
KEY_ESC = 1
KEY_1, KEY_2, KEY_3, KEY_4, KEY_5 = 2, 3, 4, 5, 6
KEY_6, KEY_7, KEY_8, KEY_9, KEY_0 = 7, 8, 9, 10, 11
KEY_MINUS = 12
KEY_EQUAL = 13
KEY_BACKSPACE = 14
KEY_TAB = 15
KEY_Q, KEY_W, KEY_E, KEY_R, KEY_T, KEY_Y, KEY_U, KEY_I, KEY_O, KEY_P = (
    16, 17, 18, 19, 20, 21, 22, 23, 24, 25
)
KEY_ENTER = 28
KEY_A, KEY_S, KEY_D, KEY_F, KEY_G, KEY_H, KEY_J, KEY_K, KEY_L = (
    30, 31, 32, 33, 34, 35, 36, 37, 38
)
KEY_SEMICOLON = 39
KEY_APOSTROPHE = 40
KEY_LEFTSHIFT = 42
KEY_Z, KEY_X, KEY_C, KEY_V, KEY_B, KEY_N, KEY_M = 44, 45, 46, 47, 48, 49, 50
KEY_COMMA = 51
KEY_DOT = 52
KEY_SLASH = 53
KEY_LEFTALT = 56
KEY_SPACE = 57
KEY_UP = 103
KEY_LEFT = 105
KEY_RIGHT = 106
KEY_DOWN = 108
KEY_BACK = 158
KEY_PHONE = 169
KEY_HOMEPAGE = 172
KEY_MICMUTE = 248
KEY_NUMERIC_STAR = 522
KEY_NUMERIC_POUND = 523
KEY_NUMERIC_A = 524
KEY_NUMERIC_B = 525
KEY_APPSELECT = 580

# (keycode, needs_shift) tuples for US QWERTY layout
CHAR_MAP = {
    "a": (KEY_A, False), "b": (KEY_B, False), "c": (KEY_C, False),
    "d": (KEY_D, False), "e": (KEY_E, False), "f": (KEY_F, False),
    "g": (KEY_G, False), "h": (KEY_H, False), "i": (KEY_I, False),
    "j": (KEY_J, False), "k": (KEY_K, False), "l": (KEY_L, False),
    "m": (KEY_M, False), "n": (KEY_N, False), "o": (KEY_O, False),
    "p": (KEY_P, False), "q": (KEY_Q, False), "r": (KEY_R, False),
    "s": (KEY_S, False), "t": (KEY_T, False), "u": (KEY_U, False),
    "v": (KEY_V, False), "w": (KEY_W, False), "x": (KEY_X, False),
    "y": (KEY_Y, False), "z": (KEY_Z, False),
    "0": (KEY_0, False), "1": (KEY_1, False), "2": (KEY_2, False),
    "3": (KEY_3, False), "4": (KEY_4, False), "5": (KEY_5, False),
    "6": (KEY_6, False), "7": (KEY_7, False), "8": (KEY_8, False),
    "9": (KEY_9, False),
    " ": (KEY_SPACE, False),
    ".": (KEY_DOT, False),
    ",": (KEY_COMMA, False),
    "?": (KEY_SLASH, True),
    "!": (KEY_1, True),
    "-": (KEY_MINUS, False),
    "_": (KEY_MINUS, True),
    "/": (KEY_SLASH, False),
    "@": (KEY_2, True),
    ":": (KEY_SEMICOLON, True),
    ";": (KEY_SEMICOLON, False),
    "'": (KEY_APOSTROPHE, False),
    '"': (KEY_APOSTROPHE, True),
    "*": (KEY_8, True),
    "+": (KEY_EQUAL, True),
    "=": (KEY_EQUAL, False),
    "#": (KEY_3, True),
    "(": (KEY_9, True),
    ")": (KEY_0, True),
}

MULTITAP_LOWER = {
    KEY_1: [".", ",", "?", "!", "1", "-", "_", "/", "@", ":"],
    KEY_2: ["a", "b", "c", "2"],
    KEY_3: ["d", "e", "f", "3"],
    KEY_4: ["g", "h", "i", "4"],
    KEY_5: ["j", "k", "l", "5"],
    KEY_6: ["m", "n", "o", "6"],
    KEY_7: ["p", "q", "r", "s", "7"],
    KEY_8: ["t", "u", "v", "8"],
    KEY_9: ["w", "x", "y", "z", "9"],
    KEY_0: [" ", "0"],
    KEY_NUMERIC_STAR: ["*", "+", "=", ";", "'", "(", ")", "#"],
}

DIGIT_CHAR = {
    KEY_0: "0", KEY_1: "1", KEY_2: "2", KEY_3: "3", KEY_4: "4",
    KEY_5: "5", KEY_6: "6", KEY_7: "7", KEY_8: "8", KEY_9: "9",
    KEY_NUMERIC_STAR: "*",
}

MODES = ("abc", "ABC", "123")
MODE_FILE = "/run/cat-s22flip-input-mode"
MODE_REQ_FILE = "/run/cat-s22flip-mode-req"
INJECT_REQ_FILE = "/run/cat-s22flip-inject"
COMMIT_TIMEOUT = 0.90
LONG_PRESS_SEC = 0.50


def find_keypad_event():
    for name_path in sorted(glob.glob("/sys/class/input/event*/device/name")):
        try:
            name = open(name_path).read().strip()
        except OSError:
            continue
        if name in ("Cat S22 Flip Keypad", "cat-s22flip-keypad"):
            ev = os.path.basename(os.path.dirname(os.path.dirname(name_path)))
            dev = f"/dev/input/{ev}"
            if os.path.exists(dev):
                return dev
    return None


def create_uinput():
    fd = os.open("/dev/uinput", os.O_WRONLY | os.O_NONBLOCK)
    fcntl.ioctl(fd, UI_SET_EVBIT, EV_KEY)
    keys = set()
    for code, _ in CHAR_MAP.values():
        keys.add(code)
    keys.update([
        KEY_LEFTSHIFT, KEY_LEFTALT, KEY_BACKSPACE, KEY_ENTER, KEY_TAB, KEY_ESC,
        KEY_UP, KEY_DOWN, KEY_LEFT, KEY_RIGHT,
        KEY_BACK, KEY_HOMEPAGE, KEY_APPSELECT, KEY_PHONE, KEY_MICMUTE,
        KEY_NUMERIC_A, KEY_NUMERIC_B, KEY_NUMERIC_STAR, KEY_NUMERIC_POUND,
    ])
    for code in sorted(keys):
        fcntl.ioctl(fd, UI_SET_KEYBIT, code)

    setup = struct.pack(
        "HHHH80sI",
        BUS_VIRTUAL, 0x1234, 0x5678, 1,
        b"Cat S22 Flip Multitap Keypad",
        0,
    )
    fcntl.ioctl(fd, UI_DEV_SETUP, setup)
    fcntl.ioctl(fd, UI_DEV_CREATE)
    return fd


def emit_event(ufd, ev_type, code, value):
    os.write(ufd, struct.pack(INPUT_EVENT_FMT, 0, 0, ev_type, code, value))


def emit_syn(ufd):
    emit_event(ufd, EV_SYN, SYN_REPORT, 0)


def tap_key(ufd, code, shift=False):
    if shift:
        emit_event(ufd, EV_KEY, KEY_LEFTSHIFT, 1)
        emit_syn(ufd)
    emit_event(ufd, EV_KEY, code, 1)
    emit_syn(ufd)
    time.sleep(0.002)
    emit_event(ufd, EV_KEY, code, 0)
    emit_syn(ufd)
    if shift:
        emit_event(ufd, EV_KEY, KEY_LEFTSHIFT, 0)
        emit_syn(ufd)


def emit_char(ufd, ch, upper=False):
    if upper and ch.isalpha():
        code, _ = CHAR_MAP[ch.lower()]
        tap_key(ufd, code, shift=True)
    else:
        code, shift = CHAR_MAP[ch]
        tap_key(ufd, code, shift=shift)


def write_mode(mode):
    try:
        with open(MODE_FILE, "w") as f:
            f.write(mode + "\n")
        os.chmod(MODE_FILE, 0o644)
    except OSError:
        pass


def run():
    running = True

    def on_stop(_sig, _frame):
        nonlocal running
        running = False

    signal.signal(signal.SIGTERM, on_stop)
    signal.signal(signal.SIGINT, on_stop)

    # Wait up to 15 s for keypad module to finish probing at boot
    ev_path = None
    for _ in range(30):
        ev_path = find_keypad_event()
        if ev_path:
            break
        time.sleep(0.5)
    if not ev_path:
        print("cat-s22flip-keypad input device not found", file=sys.stderr)
        return 1

    kfd = os.open(ev_path, os.O_RDONLY | os.O_NONBLOCK)
    ufd = create_uinput()
    fcntl.ioctl(kfd, EVIOCGRAB, 1)

    mode_idx = 0  # start in 'abc'
    dial_mode = False
    game_mode = False
    write_mode(MODES[mode_idx])
    for req_path in (MODE_REQ_FILE, INJECT_REQ_FILE):
        try:
            with open(req_path, "w") as f:
                f.write("")
            os.chmod(req_path, 0o666)
        except OSError:
            pass

    def poll_inject_req():
        try:
            with open(INJECT_REQ_FILE, "r+") as f:
                req = f.read().strip()
                if not req:
                    return
                f.seek(0)
                f.truncate()
        except OSError:
            return
        if req == "alt-left":
            emit_event(ufd, EV_KEY, KEY_LEFTALT, 1)
            emit_syn(ufd)
            tap_key(ufd, KEY_LEFT)
            emit_event(ufd, EV_KEY, KEY_LEFTALT, 0)
            emit_syn(ufd)
        elif req == "esc":
            tap_key(ufd, KEY_ESC)
        elif req == "backspace":
            tap_key(ufd, KEY_BACKSPACE)

    def poll_mode_req():
        nonlocal mode_idx, dial_mode, game_mode
        try:
            with open(MODE_REQ_FILE, "r+") as f:
                req = f.read().strip()
                if not req:
                    return
                f.seek(0)
                f.truncate()
        except OSError:
            return
        if req == "game":
            if not game_mode:
                reset_multitap()
                dial_mode = False
                game_mode = True
                write_mode("123")
        elif req == "dial":
            if not dial_mode or game_mode:
                reset_multitap()
                game_mode = False
                dial_mode = True
                write_mode("123")
        elif req in MODES:
            # Never wipe an active multitap sequence or clobber user's '#' mode
            # when an app re-asserts 'abc' while already in normal text mode!
            if dial_mode or game_mode:
                reset_multitap()
                dial_mode = False
                game_mode = False
                mode_idx = MODES.index(req)
                write_mode(MODES[mode_idx])
            elif req != "abc" and MODES[mode_idx] != req:
                reset_multitap()
                mode_idx = MODES.index(req)
                write_mode(MODES[mode_idx])

    # Multitap state
    mt_key = None
    mt_idx = 0
    mt_deadline = 0.0

    # Long-press tracking for digits / '#'
    held_code = None
    held_since = 0.0
    held_triggered = False

    def reset_multitap():
        nonlocal mt_key, mt_idx, mt_deadline
        mt_key = None
        mt_idx = 0
        mt_deadline = 0.0

    try:
        while running:
            now = time.monotonic()
            timeout = 0.04
            if mt_key is not None:
                rem = mt_deadline - now
                if rem <= 0:
                    reset_multitap()
                else:
                    timeout = min(timeout, rem)
            if held_code is not None and not held_triggered:
                rem = (held_since + LONG_PRESS_SEC) - now
                if rem <= 0:
                    # Trigger long-press action while key is still held
                    held_triggered = True
                    if held_code == KEY_NUMERIC_POUND:
                        reset_multitap()
                        if dial_mode:
                            # Long-press '#' in dial mode always escapes back to abc multitap!
                            dial_mode = False
                            mode_idx = 0
                            write_mode(MODES[mode_idx])
                        else:
                            emit_char(ufd, "#")
                    elif held_code in DIGIT_CHAR:
                        # Replace the character emitted on initial press with digit
                        if mt_key == held_code:
                            tap_key(ufd, KEY_BACKSPACE)
                            reset_multitap()
                        emit_char(ufd, DIGIT_CHAR[held_code])
                else:
                    timeout = min(timeout, rem)

            rlist, _, _ = select.select([kfd], [], [], max(0.01, timeout))
            poll_mode_req()
            poll_inject_req()
            if not rlist:
                continue

            try:
                data = os.read(kfd, INPUT_EVENT_SIZE * 16)
            except BlockingIOError:
                continue
            if not data:
                break

            poll_mode_req()
            for off in range(0, len(data) - INPUT_EVENT_SIZE + 1, INPUT_EVENT_SIZE):
                _sec, _usec, ev_type, code, value = struct.unpack_from(
                    INPUT_EVENT_FMT, data, off
                )
                if ev_type != EV_KEY:
                    continue
                # Ignore kernel autorepeat for multitap/mode keys
                if value == 2 and (code in MULTITAP_LOWER or code == KEY_NUMERIC_POUND):
                    continue

                # Raw 1:1 game passthrough (FreeJ2ME): full press + hold + release for
                # 0-9, *, #, C (BACKSPACE), D-pad, and OK without multitap or Shift glitches.
                if game_mode:
                    emit_event(ufd, EV_KEY, code, value)
                    emit_syn(ufd)
                    continue

                now = time.monotonic()
                mode = "123" if dial_mode else MODES[mode_idx]

                # '#' key:
                #  - In normal mode: short press cycles abc -> ABC -> 123, long press types '#'
                #  - In dial mode:   short press emits '#', long press escapes back to abc!
                if code == KEY_NUMERIC_POUND:
                    if value == 1:
                        held_code = code
                        held_since = now
                        held_triggered = False
                    elif value == 0:
                        if held_code == code and not held_triggered:
                            reset_multitap()
                            if dial_mode:
                                emit_char(ufd, "#")
                            else:
                                mode_idx = (mode_idx + 1) % len(MODES)
                                write_mode(MODES[mode_idx])
                        held_code = None
                        held_triggered = False
                    continue

                # Multitap keys (0-9 and *)
                if code in MULTITAP_LOWER:
                    if mode == "123":
                        reset_multitap()
                        if value == 1:
                            emit_char(ufd, DIGIT_CHAR[code])
                        continue

                    if value == 1:
                        held_code = code
                        held_since = now
                        held_triggered = False
                        chars = MULTITAP_LOWER[code]
                        upper = (mode == "ABC")
                        if mt_key == code and now < mt_deadline:
                            mt_idx = (mt_idx + 1) % len(chars)
                            tap_key(ufd, KEY_BACKSPACE)
                            time.sleep(0.008)
                        else:
                            mt_key = code
                            mt_idx = 0
                        emit_char(ufd, chars[mt_idx], upper=upper)
                        mt_deadline = now + COMMIT_TIMEOUT
                    elif value == 0:
                        if held_code == code:
                            held_code = None
                            held_triggered = False
                    continue

                # RIGHT arrow commits active multitap char without moving cursor
                if code == KEY_RIGHT and mt_key is not None:
                    if value == 1:
                        reset_multitap()
                    continue

                # Any other key commits multitap and passes straight through
                if value == 1:
                    reset_multitap()
                emit_event(ufd, EV_KEY, code, value)
                emit_syn(ufd)
    finally:
        try:
            fcntl.ioctl(kfd, EVIOCGRAB, 0)
        except OSError:
            pass
        os.close(kfd)
        try:
            fcntl.ioctl(ufd, UI_DEV_DESTROY)
        except OSError:
            pass
        os.close(ufd)
    return 0


if __name__ == "__main__":
    sys.exit(run())
