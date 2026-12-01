#!/usr/bin/env python3
"""
Cat S22 Flip Quick Settings & System Control Panel (GTK3 / Wayland).

Full D-pad + Touch control over Brightness, Volume, Audio Output routing,
Flashlight Torch, Keypad Backlight, Wi-Fi scan/connect, Bluetooth, Cover Clock,
and Power (Suspend / Reboot / Power Off).
"""

import os
import subprocess
import sys
import threading

import gi

gi.require_version("Gtk", "3.0")
from gi.repository import Gdk, GLib, Gtk

BL_CUR = "/sys/class/backlight/backlight/brightness"
BL_MAX = "/sys/class/backlight/backlight/max_brightness"
TORCH = "/sys/class/leds/white:torch/brightness"
KBD_BL = "/sys/class/leds/white:kbd_backlight/brightness"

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
.card {
    background-color: #161b24;
    border: 1px solid #242c3a;
    border-radius: 10px;
    padding: 10px 12px;
    margin: 6px 10px;
}
.card-title {
    font-size: 14px;
    font-weight: 700;
    color: #f8fafc;
}
.card-sub {
    font-size: 12px;
    color: #94a3b8;
}
button {
    background-image: none;
    background-color: #1f2735;
    border: 2px solid #2e384b;
    border-radius: 8px;
    color: #f8fafc;
    font-weight: 700;
    padding: 8px 10px;
    box-shadow: none;
}
button:focus, button:hover {
    border-color: #ffb300;
    background-color: #293346;
}
button.accent {
    background-color: #ffb300;
    border-color: #ffb300;
    color: #0b0e14;
}
button.danger {
    background-color: #451a1d;
    border-color: #ef4444;
    color: #fecaca;
}
entry {
    background-color: #0d1117;
    color: #ffffff;
    border: 2px solid #334155;
    border-radius: 8px;
    padding: 8px;
    font-size: 14px;
}
entry:focus {
    border-color: #ffb300;
}
"""


def read_int(path, default=0):
    try:
        return int(open(path).read().strip())
    except (OSError, ValueError):
        return default


def write_val(path, val):
    try:
        with open(path, "w") as f:
            f.write(f"{val}\n")
        return True
    except OSError:
        return False


def run_out(cmd, timeout=5):
    try:
        return subprocess.check_output(cmd, stderr=subprocess.DEVNULL, timeout=timeout, text=True).strip()
    except Exception:
        return ""


class SettingsWindow(Gtk.ApplicationWindow):
    def __init__(self, app):
        super().__init__(application=app, title="Settings")
        self.set_default_size(480, 610)
        self.set_decorated(False)

        provider = Gtk.CssProvider()
        provider.load_from_data(CSS)
        Gtk.StyleContext.add_provider_for_screen(
            Gdk.Screen.get_default(),
            provider,
            Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION,
        )

        outer = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=0)
        self.add(outer)

        # Header
        hdr = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
        hdr.get_style_context().add_class("hdr")
        lbl = Gtk.Label(label="Quick Settings")
        lbl.get_style_context().add_class("hdr-title")
        lbl.set_xalign(0)
        btn_close = Gtk.Button(label="Home")
        btn_close.connect("clicked", lambda _w: self.close())
        hdr.pack_start(lbl, True, True, 0)
        hdr.pack_end(btn_close, False, False, 0)
        outer.pack_start(hdr, False, False, 0)

        sc = Gtk.ScrolledWindow()
        sc.set_policy(Gtk.PolicyType.NEVER, Gtk.PolicyType.AUTOMATIC)
        outer.pack_start(sc, True, True, 0)

        body = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=2)
        sc.add(body)

        # 1. Brightness
        self.bl_max = max(1, read_int(BL_MAX, 255))
        c_bl = self.make_card(body, "Screen Brightness")
        row_bl = Gtk.Box(spacing=6)
        b_bl_dn = Gtk.Button(label=" - ")
        b_bl_up = Gtk.Button(label=" + ")
        self.bl_scale = Gtk.Scale.new_with_range(Gtk.Orientation.HORIZONTAL, 10, self.bl_max, 15)
        self.bl_scale.set_draw_value(False)
        self.bl_scale.set_value(read_int(BL_CUR, 200))
        self.bl_scale.connect("value-changed", self.on_bl_changed)
        b_bl_dn.connect("clicked", lambda _w: self.step_bl(-25))
        b_bl_up.connect("clicked", lambda _w: self.step_bl(25))
        row_bl.pack_start(b_bl_dn, False, False, 0)
        row_bl.pack_start(self.bl_scale, True, True, 0)
        row_bl.pack_start(b_bl_up, False, False, 0)
        c_bl.pack_start(row_bl, False, False, 4)

        # 2. Volume & Audio Output
        c_vol = self.make_card(body, "Audio & Volume")
        row_vol = Gtk.Box(spacing=6)
        b_v_dn = Gtk.Button(label=" - ")
        b_v_up = Gtk.Button(label=" + ")
        self.vol_lbl = Gtk.Label(label="--%")
        self.vol_lbl.get_style_context().add_class("card-title")
        b_v_dn.connect("clicked", lambda _w: self.adj_vol("5%-"))
        b_v_up.connect("clicked", lambda _w: self.adj_vol("5%+"))
        row_vol.pack_start(b_v_dn, True, True, 0)
        row_vol.pack_start(self.vol_lbl, True, True, 0)
        row_vol.pack_start(b_v_up, True, True, 0)
        c_vol.pack_start(row_vol, False, False, 4)

        row_sink = Gtk.Box(spacing=6)
        for label, key in [("Speaker", "Speaker"), ("Earpiece", "Earpiece"), ("Headset", "Headphones")]:
            b = Gtk.Button(label=label)
            b.connect("clicked", lambda _w, k=key: self.select_sink(k))
            row_sink.pack_start(b, True, True, 0)
        c_vol.pack_start(row_sink, False, False, 2)

        # 3. Hardware toggles (Torch, Keypad light, Cover clock)
        c_hw = self.make_card(body, "Hardware")
        row_hw = Gtk.Box(spacing=6)
        self.btn_torch = Gtk.Button(label="Torch")
        self.btn_torch.connect("clicked", self.on_toggle_torch)
        self.btn_kbd = Gtk.Button(label="Kbd Light")
        self.btn_kbd.connect("clicked", self.on_toggle_kbd)
        btn_cov = Gtk.Button(label="Cover Clock")
        btn_cov.connect("clicked", lambda _w: subprocess.Popen(["/usr/local/bin/cat-s22flip-cover-clock", "show", "8"]))
        row_hw.pack_start(self.btn_torch, True, True, 0)
        row_hw.pack_start(self.btn_kbd, True, True, 0)
        row_hw.pack_start(btn_cov, True, True, 0)
        c_hw.pack_start(row_hw, False, False, 4)

        # 4. Wi-Fi & Bluetooth
        c_net = self.make_card(body, "Wi-Fi & Bluetooth")
        self.lbl_net = Gtk.Label(label="Checking network...")
        self.lbl_net.set_xalign(0)
        self.lbl_net.get_style_context().add_class("card-sub")
        c_net.pack_start(self.lbl_net, False, False, 2)

        row_net = Gtk.Box(spacing=6)
        self.btn_wifi = Gtk.Button(label="Wi-Fi Toggle")
        self.btn_wifi.connect("clicked", self.on_toggle_wifi)
        btn_scan = Gtk.Button(label="Scan Wi-Fi")
        btn_scan.connect("clicked", self.on_scan_wifi)
        self.btn_bt = Gtk.Button(label="BT Toggle")
        self.btn_bt.connect("clicked", self.on_toggle_bt)
        row_net.pack_start(self.btn_wifi, True, True, 0)
        row_net.pack_start(btn_scan, True, True, 0)
        row_net.pack_start(self.btn_bt, True, True, 0)
        c_net.pack_start(row_net, False, False, 4)

        self.wifi_list = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=4)
        c_net.pack_start(self.wifi_list, False, False, 4)

        # 5. Power actions
        c_pwr = self.make_card(body, "Power")
        row_pwr = Gtk.Box(spacing=6)
        b_susp = Gtk.Button(label="Suspend")
        b_susp.connect("clicked", lambda _w: subprocess.Popen(["loginctl", "suspend"]))
        b_reb = Gtk.Button(label="Reboot")
        b_reb.get_style_context().add_class("danger")
        b_reb.connect("clicked", lambda _w: subprocess.Popen(["loginctl", "reboot"]))
        b_off = Gtk.Button(label="Power Off")
        b_off.get_style_context().add_class("danger")
        b_off.connect("clicked", lambda _w: subprocess.Popen(["loginctl", "poweroff"]))
        row_pwr.pack_start(b_susp, True, True, 0)
        row_pwr.pack_start(b_reb, True, True, 0)
        row_pwr.pack_start(b_off, True, True, 0)
        c_pwr.pack_start(row_pwr, False, False, 4)

        self.refresh_state()
        self.show_all()

    def make_card(self, parent, title):
        box = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=4)
        box.get_style_context().add_class("card")
        lbl = Gtk.Label(label=title)
        lbl.set_xalign(0)
        lbl.get_style_context().add_class("card-title")
        box.pack_start(lbl, False, False, 0)
        parent.pack_start(box, False, False, 2)
        return box

    def on_bl_changed(self, scale):
        write_val(BL_CUR, int(scale.get_value()))

    def step_bl(self, delta):
        val = max(10, min(self.bl_max, int(self.bl_scale.get_value()) + delta))
        self.bl_scale.set_value(val)

    def adj_vol(self, delta):
        subprocess.run(["wpctl", "set-mute", "@DEFAULT_AUDIO_SINK@", "0"], stderr=subprocess.DEVNULL)
        subprocess.run(["wpctl", "set-volume", "-l", "1.0", "@DEFAULT_AUDIO_SINK@", delta], stderr=subprocess.DEVNULL)
        self.refresh_state()

    def select_sink(self, keyword):
        out = run_out(["wpctl", "status"])
        in_sinks = False
        for line in out.splitlines():
            if "Sinks:" in line:
                in_sinks = True
                continue
            if in_sinks and ("Sources:" in line or "Filters:" in line or line.strip() == "│"):
                break
            if in_sinks and keyword.lower() in line.lower():
                toks = line.replace("*", "").replace("│", "").strip().split(".")
                if toks and toks[0].strip().isdigit():
                    subprocess.run(["wpctl", "set-default", toks[0].strip()], stderr=subprocess.DEVNULL)
                    subprocess.Popen(["dunstify", "-t", "1500", "Audio Output", keyword])
                    break

    def on_toggle_torch(self, _w):
        cur = read_int(TORCH, 0)
        write_val(TORCH, 0 if cur else 1)
        self.refresh_state()

    def on_toggle_kbd(self, _w):
        cur = read_int(KBD_BL, 0)
        write_val(KBD_BL, 0 if cur else 1)
        self.refresh_state()

    def on_toggle_wifi(self, _w):
        st = run_out(["nmcli", "radio", "wifi"])
        nxt = "off" if st == "enabled" else "on"
        subprocess.run(["nmcli", "radio", "wifi", nxt], stderr=subprocess.DEVNULL)
        GLib.timeout_add(800, self.refresh_state)

    def on_toggle_bt(self, _w):
        info = run_out(["bluetoothctl", "show"])
        nxt = "off" if "Powered: yes" in info else "on"
        subprocess.run(["bluetoothctl", "power", nxt], stderr=subprocess.DEVNULL)
        GLib.timeout_add(500, self.refresh_state)

    def on_scan_wifi(self, _w):
        for child in self.wifi_list.get_children():
            self.wifi_list.remove(child)
        lbl = Gtk.Label(label="Scanning Wi-Fi networks...")
        self.wifi_list.pack_start(lbl, False, False, 2)
        self.wifi_list.show_all()

        def worker():
            run_out(["nmcli", "device", "wifi", "rescan"], timeout=8)
            raw = run_out(["nmcli", "-t", "-f", "SSID,SIGNAL,SECURITY", "device", "wifi", "list"], timeout=8)
            nets = []
            seen = set()
            for line in raw.splitlines():
                parts = line.split(":")
                if len(parts) >= 3 and parts[0] and parts[0] not in seen:
                    seen.add(parts[0])
                    nets.append((parts[0], parts[1], parts[2]))
            GLib.idle_add(self.populate_wifi, nets[:8])

        threading.Thread(target=worker, daemon=True).start()

    def populate_wifi(self, nets):
        for child in self.wifi_list.get_children():
            self.wifi_list.remove(child)
        if not nets:
            self.wifi_list.pack_start(Gtk.Label(label="No networks found"), False, False, 2)
        else:
            for ssid, sig, sec in nets:
                lock = " [WPA]" if sec else ""
                b = Gtk.Button(label=f"{ssid}  ({sig}%){lock}")
                b.connect("clicked", lambda _w, s=ssid, sc=sec: self.connect_wifi_dialog(s, sc))
                self.wifi_list.pack_start(b, False, False, 2)
        self.wifi_list.show_all()
        return False

    def connect_wifi_dialog(self, ssid, sec):
        if not sec:
            subprocess.Popen(["nmcli", "device", "wifi", "connect", ssid])
            subprocess.Popen(["dunstify", "-t", "2000", "Wi-Fi", f"Connecting to {ssid}..."])
            return
        dlg = Gtk.Dialog(title=f"Wi-Fi: {ssid}", transient_for=self, flags=0)
        dlg.add_buttons("Cancel", Gtk.ResponseType.CANCEL, "Connect", Gtk.ResponseType.OK)
        box = dlg.get_content_area()
        box.set_spacing(8)
        box.pack_start(Gtk.Label(label=f"Password for {ssid}\n(# cycles abc/ABC/123, [B] for touch kbd):"), False, False, 4)
        ent = Gtk.Entry()
        ent.set_visibility(True)
        ent.set_activates_default(True)
        box.pack_start(ent, False, False, 4)
        dlg.set_default_response(Gtk.ResponseType.OK)
        dlg.show_all()
        resp = dlg.run()
        pwd = ent.get_text()
        dlg.destroy()
        if resp == Gtk.ResponseType.OK and pwd:
            def conn():
                r = subprocess.run(
                    ["nmcli", "device", "wifi", "connect", ssid, "password", pwd],
                    capture_output=True, text=True,
                )
                msg = f"Connected to {ssid}" if r.returncode == 0 else (r.stderr.strip() or "Failed")
                subprocess.Popen(["dunstify", "-t", "3000", "Wi-Fi", msg])
                GLib.idle_add(self.refresh_state)
            threading.Thread(target=conn, daemon=True).start()

    def refresh_state(self):
        # Volume
        vout = run_out(["wpctl", "get-volume", "@DEFAULT_AUDIO_SINK@"])
        parts = vout.split()
        if len(parts) >= 2:
            try:
                pct = int(round(float(parts[1]) * 100))
                self.vol_lbl.set_text(f"{pct}% (MUTED)" if "[MUTED]" in vout else f"{pct}%")
            except ValueError:
                pass

        # Torch / Kbd buttons
        t_on = read_int(TORCH, 0) > 0
        k_on = read_int(KBD_BL, 0) > 0
        self.btn_torch.set_label("Torch: ON" if t_on else "Torch: OFF")
        self.btn_kbd.set_label("Kbd: ON" if k_on else "Kbd: OFF")
        for btn, active in ((self.btn_torch, t_on), (self.btn_kbd, k_on)):
            ctx = btn.get_style_context()
            if active:
                ctx.add_class("accent")
            else:
                ctx.remove_class("accent")

        # Network / BT summary
        wifi_st = run_out(["nmcli", "radio", "wifi"]) or "unknown"
        ssid = run_out(["nmcli", "-t", "-f", "ACTIVE,SSID", "dev", "wifi"])
        cur_ssid = ""
        for line in ssid.splitlines():
            if line.startswith("yes:"):
                cur_ssid = line.split(":", 1)[1]
                break
        bt_on = "Powered: yes" in run_out(["bluetoothctl", "show"])
        self.lbl_net.set_text(
            f"Wi-Fi: {cur_ssid or wifi_st}  |  BT: {'ON' if bt_on else 'OFF'}"
        )
        return False


class SettingsApp(Gtk.Application):
    def __init__(self):
        super().__init__(application_id="cat-s22flip-settings")
        self.win = None

    def do_activate(self):
        if not self.win:
            self.win = SettingsWindow(self)
        else:
            self.win.refresh_state()
        self.win.present()


if __name__ == "__main__":
    app = SettingsApp()
    sys.exit(app.run(sys.argv))
