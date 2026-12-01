#!/usr/bin/env python3
"""
Cat S22 Flip Home Screen & 3x3 App Launcher (GTK3 / Wayland).

Designed for 480x640 2.8" display with both D-pad (Up/Down/Left/Right/Enter)
and touch navigation, plus 1-9 direct keypad shortcuts.
"""

import datetime
import glob
import os
import subprocess
import sys

import gi

gi.require_version("Gtk", "3.0")
from gi.repository import Gdk, GLib, Gtk

TORCH_PATH = "/sys/class/leds/white:torch/brightness"
BAT_DIR = "/sys/class/power_supply/pm8916-bms-vm"

CSS = b"""
window {
    background-color: #0b0e14;
    color: #f0f4f8;
    font-family: "DejaVu Sans", sans-serif;
}
.hero-box {
    background-color: #111620;
    border-bottom: 2px solid #ffb300;
    padding: 10px 14px 8px 14px;
}
.hero-clock {
    font-size: 42px;
    font-weight: 800;
    color: #ffffff;
    letter-spacing: 2px;
}
.hero-date {
    font-size: 14px;
    font-weight: 600;
    color: #ffb300;
}
.hero-sub {
    font-size: 12px;
    color: #94a3b8;
    margin-top: 2px;
}
.grid-wrap {
    padding: 10px 10px 6px 10px;
}
button.tile {
    background-image: none;
    background-color: #161b24;
    border: 2px solid #242c3a;
    border-radius: 12px;
    padding: 8px 4px;
    color: #e2e8f0;
    box-shadow: none;
}
button.tile:focus, button.tile:hover {
    background-color: #222938;
    border-color: #ffb300;
    color: #ffffff;
}
button.tile:active {
    background-color: #ffb300;
    color: #0b0e14;
}
button.tile-active {
    background-color: #2f2509;
    border-color: #fde047;
    color: #fde047;
}
.tile-icon {
    font-size: 28px;
}
.tile-label {
    font-size: 13px;
    font-weight: 700;
    margin-top: 4px;
}
.tile-num {
    font-size: 10px;
    color: #64748b;
}
.softkey-bar {
    background-color: #0d1117;
    border-top: 1px solid #1e293b;
    padding: 5px 12px;
    font-size: 11px;
    font-weight: 700;
    color: #94a3b8;
}
.softkey-accent {
    color: #ffb300;
}
"""


def read_text(path, default=""):
    try:
        with open(path) as f:
            return f.read().strip()
    except OSError:
        return default


def launch_cmd(cmd):
    subprocess.Popen(
        cmd,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        start_new_session=True,
    )


class HomeWindow(Gtk.ApplicationWindow):
    def __init__(self, app):
        super().__init__(application=app, title="Cat S22 Flip")
        self.set_default_size(480, 610)
        self.set_decorated(False)

        provider = Gtk.CssProvider()
        provider.load_from_data(CSS)
        Gtk.StyleContext.add_provider_for_screen(
            Gdk.Screen.get_default(),
            provider,
            Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION,
        )

        root = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=0)
        self.add(root)

        # Hero clock & status header
        hero = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=0)
        hero.get_style_context().add_class("hero-box")
        self.lbl_clock = Gtk.Label()
        self.lbl_clock.get_style_context().add_class("hero-clock")
        self.lbl_date = Gtk.Label()
        self.lbl_date.get_style_context().add_class("hero-date")
        self.lbl_sub = Gtk.Label()
        self.lbl_sub.get_style_context().add_class("hero-sub")
        hero.pack_start(self.lbl_clock, False, False, 0)
        hero.pack_start(self.lbl_date, False, False, 0)
        hero.pack_start(self.lbl_sub, False, False, 0)
        root.pack_start(hero, False, False, 0)

        # 3x3 App Grid
        grid = Gtk.Grid(row_spacing=10, column_spacing=10)
        grid.set_row_homogeneous(True)
        grid.set_column_homogeneous(True)
        grid.get_style_context().add_class("grid-wrap")
        root.pack_start(grid, True, True, 0)

        self.apps = [
            ("1", "\U0001F4F7", "Camera", self.open_camera),
            ("2", "\U0001F4DE", "Phone", self.open_dialer),
            ("3", "\u2699", "Settings", self.open_settings),
            ("4", "\U0001F310", "Browser", self.open_browser),
            ("5", "\U0001F4C1", "Files", self.open_files),
            ("6", "\U0001F5BC", "Gallery", self.open_gallery),
            ("7", ">_", "Terminal", self.open_terminal),
            ("8", "\u00B1", "Calc", self.open_calc),
            ("9", "\U0001F526", "Torch", self.toggle_torch),
        ]

        self.buttons = []
        self.torch_btn = None
        self.torch_lbl = None

        for idx, (num, icon, label, cb) in enumerate(self.apps):
            btn = Gtk.Button()
            btn.get_style_context().add_class("tile")
            vbox = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=0)
            vbox.set_valign(Gtk.Align.CENTER)
            lbl_icon = Gtk.Label(label=icon)
            lbl_icon.get_style_context().add_class("tile-icon")
            lbl_name = Gtk.Label(label=label)
            lbl_name.get_style_context().add_class("tile-label")
            lbl_num = Gtk.Label(label=num)
            lbl_num.get_style_context().add_class("tile-num")
            vbox.pack_start(lbl_icon, False, False, 0)
            vbox.pack_start(lbl_name, False, False, 0)
            vbox.pack_start(lbl_num, False, False, 0)
            btn.add(vbox)
            btn.connect("clicked", lambda _w, f=cb: f())
            grid.attach(btn, idx % 3, idx // 3, 1, 1)
            self.buttons.append(btn)
            if label == "Torch":
                self.torch_btn = btn
                self.torch_lbl = lbl_name

        # Bottom softkey bar
        soft = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL)
        soft.get_style_context().add_class("softkey-bar")
        l_left = Gtk.Label(label="[A] Settings")
        l_mid = Gtk.Label(label="[OK] Open")
        l_mid.get_style_context().add_class("softkey-accent")
        l_right = Gtk.Label(label="[B] Kbd")
        soft.pack_start(l_left, True, True, 0)
        soft.pack_start(l_mid, True, True, 0)
        soft.pack_start(l_right, True, True, 0)
        root.pack_end(soft, False, False, 0)

        self.connect("key-press-event", self.on_key_press)
        self.update_status()
        GLib.timeout_add_seconds(2, self.update_status)
        self.show_all()
        self.buttons[0].grab_focus()

    def on_key_press(self, _win, ev):
        keyval = ev.keyval
        # Direct 1-9 launch shortcuts
        if Gdk.KEY_1 <= keyval <= Gdk.KEY_9:
            idx = keyval - Gdk.KEY_1
            if 0 <= idx < len(self.apps):
                self.buttons[idx].grab_focus()
                self.apps[idx][3]()
                return True
        return False

    def update_status(self):
        now = datetime.datetime.now()
        self.lbl_clock.set_text(now.strftime("%H:%M"))
        self.lbl_date.set_text(now.strftime("%a, %d %b %Y").upper())

        cap = read_text(os.path.join(BAT_DIR, "capacity"), "--")
        st = read_text(os.path.join(BAT_DIR, "status"), "")
        wifi_up = read_text("/sys/class/net/wlan0/operstate") == "up"
        mode = read_text("/run/cat-s22flip-input-mode", "abc")
        parts = [
            f"BAT {cap}% ({st})" if st else f"BAT {cap}%",
            "Wi-Fi ON" if wifi_up else "Wi-Fi OFF",
            f"KEY [{mode}]",
        ]
        self.lbl_sub.set_text("  |  ".join(parts))

        torch_on = read_text(TORCH_PATH, "0") not in ("", "0")
        if self.torch_btn:
            ctx = self.torch_btn.get_style_context()
            if torch_on:
                ctx.add_class("tile-active")
                self.torch_lbl.set_text("Torch ON")
            else:
                ctx.remove_class("tile-active")
                self.torch_lbl.set_text("Torch")
        return True

    def open_camera(self):
        launch_cmd(["/usr/local/bin/cat-s22flip-osd", "camera"])

    def open_dialer(self):
        launch_cmd(["/usr/local/bin/cat-s22flip-osd", "dialer"])

    def open_settings(self):
        launch_cmd(["/usr/local/bin/cat-s22flip-osd", "settings"])

    def open_browser(self):
        launch_cmd(["netsurf"])

    def open_files(self):
        pics = os.path.expanduser("~/Pictures")
        os.makedirs(pics, exist_ok=True)
        launch_cmd(["pcmanfm", os.path.expanduser("~")])

    def open_gallery(self):
        pics = os.path.expanduser("~/Pictures")
        os.makedirs(pics, exist_ok=True)
        imgs = sorted(
            glob.glob(os.path.join(pics, "*.jpg"))
            + glob.glob(os.path.join(pics, "*.png"))
            + glob.glob(os.path.join(pics, "*.ppm")),
            reverse=True,
        )
        if imgs:
            launch_cmd(["imv-wayland"] + imgs)
        else:
            launch_cmd(["dunstify", "-t", "2000", "Gallery", "No photos yet — open Camera!"])

    def open_terminal(self):
        launch_cmd(["foot", "-c", "/etc/cat-s22flip/foot.ini"])

    def open_calc(self):
        launch_cmd(["galculator"])

    def toggle_torch(self):
        launch_cmd(["/usr/local/bin/cat-s22flip-osd", "torch"])
        GLib.timeout_add(150, self.update_status)


class HomeApp(Gtk.Application):
    def __init__(self):
        super().__init__(application_id="cat-s22flip-home")
        self.win = None

    def do_activate(self):
        if not self.win:
            self.win = HomeWindow(self)
        self.win.present()


if __name__ == "__main__":
    app = HomeApp()
    sys.exit(app.run(sys.argv))
