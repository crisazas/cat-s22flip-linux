#!/usr/bin/env python3
"""
Cat S22 Flip Phone Dialer & Cellular Modem Status (GTK3 / Wayland).
"""

import subprocess
import sys

import gi

gi.require_version("Gtk", "3.0")
from gi.repository import Gdk, GLib, Gtk

CSS = b"""
window {
    background-color: #0b0e14;
    color: #f0f4f8;
    font-family: "DejaVu Sans", sans-serif;
}
.hdr {
    background-color: #111620;
    border-bottom: 2px solid #ffb300;
    padding: 8px 12px;
}
.hdr-title {
    font-size: 18px;
    font-weight: 800;
    color: #ffb300;
}
.num-box {
    background-color: #111620;
    border: 2px solid #242c3a;
    border-radius: 10px;
    padding: 12px;
    margin: 10px 12px 6px 12px;
    font-size: 28px;
    font-weight: 800;
    color: #ffffff;
}
.info-card {
    background-color: #161b24;
    border: 1px solid #242c3a;
    border-radius: 10px;
    padding: 8px 12px;
    margin: 4px 12px 8px 12px;
    font-family: "DejaVu Sans Mono", monospace;
    font-size: 11px;
    color: #cbd5e1;
}
button.dial {
    background-image: none;
    background-color: #161b24;
    border: 2px solid #242c3a;
    border-radius: 10px;
    color: #ffffff;
    font-size: 20px;
    font-weight: 800;
    box-shadow: none;
}
button.dial:focus, button.dial:hover {
    border-color: #ffb300;
    background-color: #222938;
}
button.call-btn {
    background-color: #15803d;
    border-color: #22c55e;
    color: #ffffff;
    font-size: 16px;
    font-weight: 800;
    border-radius: 10px;
    padding: 10px;
}
button.del-btn {
    background-color: #3f1d22;
    border-color: #ef4444;
    color: #fecaca;
    font-size: 15px;
    font-weight: 800;
    border-radius: 10px;
    padding: 10px;
}
"""


def run_out(cmd):
    try:
        return subprocess.check_output(cmd, stderr=subprocess.DEVNULL, timeout=3, text=True).strip()
    except Exception:
        return ""


class DialerWindow(Gtk.ApplicationWindow):
    def __init__(self, app):
        super().__init__(application=app, title="Phone")
        self.set_default_size(480, 610)
        self.set_decorated(False)
        self.number = ""

        provider = Gtk.CssProvider()
        provider.load_from_data(CSS)
        Gtk.StyleContext.add_provider_for_screen(
            Gdk.Screen.get_default(),
            provider,
            Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION,
        )

        root = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=0)
        self.add(root)

        hdr = Gtk.Box(spacing=8)
        hdr.get_style_context().add_class("hdr")
        lbl = Gtk.Label(label="Phone & Modem")
        lbl.set_xalign(0)
        lbl.get_style_context().add_class("hdr-title")
        btn_home = Gtk.Button(label="Home")
        btn_home.connect("clicked", lambda _w: self.close())
        hdr.pack_start(lbl, True, True, 0)
        hdr.pack_end(btn_home, False, False, 0)
        root.pack_start(hdr, False, False, 0)

        self.lbl_num = Gtk.Label(label="Enter number")
        self.lbl_num.get_style_context().add_class("num-box")
        root.pack_start(self.lbl_num, False, False, 0)

        self.lbl_info = Gtk.Label(label="Querying ModemManager...")
        self.lbl_info.set_xalign(0)
        self.lbl_info.get_style_context().add_class("info-card")
        root.pack_start(self.lbl_info, False, False, 0)

        grid = Gtk.Grid(row_spacing=8, column_spacing=8)
        grid.set_row_homogeneous(True)
        grid.set_column_homogeneous(True)
        grid.set_margin_start(12)
        grid.set_margin_end(12)
        grid.set_margin_bottom(8)
        keys = ["1", "2", "3", "4", "5", "6", "7", "8", "9", "*", "0", "#"]
        for i, k in enumerate(keys):
            b = Gtk.Button(label=k)
            b.get_style_context().add_class("dial")
            b.connect("clicked", lambda _w, ch=k: self.add_char(ch))
            grid.attach(b, i % 3, i // 3, 1, 1)
        root.pack_start(grid, True, True, 0)

        act = Gtk.Box(spacing=8)
        act.set_margin_start(12)
        act.set_margin_end(12)
        act.set_margin_bottom(10)
        b_call = Gtk.Button(label="Call")
        b_call.get_style_context().add_class("call-btn")
        b_call.connect("clicked", self.on_call)
        b_del = Gtk.Button(label="Delete")
        b_del.get_style_context().add_class("del-btn")
        b_del.connect("clicked", self.on_del)
        act.pack_start(b_call, True, True, 0)
        act.pack_start(b_del, False, False, 0)
        root.pack_end(act, False, False, 0)

        self.connect("key-press-event", self.on_key)
        self.refresh_modem()
        GLib.timeout_add_seconds(5, self.refresh_modem)
        self.show_all()

    def add_char(self, ch):
        if len(self.number) < 20:
            self.number += ch
            self.lbl_num.set_text(self.number)

    def on_del(self, _w=None):
        self.number = self.number[:-1]
        self.lbl_num.set_text(self.number or "Enter number")

    def on_key(self, _w, ev):
        if ev.keyval == Gdk.KEY_BackSpace:
            self.on_del()
            return True
        if ev.keyval in (Gdk.KEY_Return, Gdk.KEY_KP_Enter):
            self.on_call()
            return True
        ch = ev.string
        if ch and ch in "0123456789*#+":
            self.add_char(ch)
            return True
        return False

    def on_call(self, _w=None):
        if not self.number:
            return
        out = run_out(["mmcli", "-m", "any", f"--voice-create-call=number={self.number}"])
        msg = out or "No active SIM / call failed"
        subprocess.Popen(["dunstify", "-t", "2500", "Phone", msg[:120]])

    def refresh_modem(self):
        out = run_out(["mmcli", "-m", "any"])
        if not out:
            self.lbl_info.set_text("Modem: offline / starting...")
            return True
        lines = []
        for k in ("state:", "failed reason:", "carrier config:", "imei:", "signal quality:"):
            for line in out.splitlines():
                if k in line:
                    lines.append(line.split("|", 1)[-1].strip())
                    break
        self.lbl_info.set_text("\n".join(lines[:4]) if lines else "Modem detected")
        return True


class DialerApp(Gtk.Application):
    def __init__(self):
        super().__init__(application_id="cat-s22flip-dialer")
        self.win = None

    def do_activate(self):
        if not self.win:
            self.win = DialerWindow(self)
        self.win.present()


if __name__ == "__main__":
    app = DialerApp()
    sys.exit(app.run(sys.argv))
