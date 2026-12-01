#!/usr/bin/env python3
"""
Cat S22 Flip Camera App (GTK3 / Wayland) for the 5 MP GalaxyCore GC5035 rear sensor.

Configures the Qualcomm CAMSS media pipeline, displays a live 486x648 RGB
viewfinder via cat-s22flip-camcap, and saves JPEG photos to ~/Pictures/.
"""

import datetime
import glob
import os
import subprocess
import sys
import threading

import gi

gi.require_version("Gtk", "3.0")
from gi.repository import Gdk, GdkPixbuf, GLib, Gtk

FRAME_W = 486
FRAME_H = 648
FRAME_BYTES = FRAME_W * FRAME_H * 3
VIEW_W = 480
VIEW_H = 520
TORCH = "/sys/class/leds/white:torch/brightness"

CSS = b"""
window {
    background-color: #000000;
    color: #ffffff;
    font-family: "DejaVu Sans", sans-serif;
}
.cam-bar {
    background-color: #0d1117;
    border-top: 2px solid #ffb300;
    padding: 8px 10px;
}
.status-lbl {
    background-color: rgba(11, 14, 20, 0.78);
    color: #ffb300;
    font-size: 12px;
    font-weight: 700;
    padding: 4px 10px;
}
button {
    background-image: none;
    background-color: #1c222d;
    border: 2px solid #334155;
    border-radius: 10px;
    color: #f8fafc;
    font-size: 13px;
    font-weight: 800;
    padding: 10px 8px;
    box-shadow: none;
}
button:focus, button:hover {
    border-color: #ffb300;
}
button.shutter {
    background-color: #ffb300;
    border-color: #fde047;
    color: #0b0e14;
    font-size: 15px;
    border-radius: 22px;
}
button.torch-on {
    background-color: #fde047;
    border-color: #ffffff;
    color: #0b0e14;
}
"""


def find_gc5035_subdev():
    for path in sorted(glob.glob("/sys/class/video4linux/v4l-subdev*/name")):
        try:
            name = open(path).read().strip()
        except OSError:
            continue
        if name.startswith("gc5035"):
            dev = "/dev/" + os.path.basename(os.path.dirname(path))
            return dev, name
    return "/dev/v4l-subdev14", "gc5035 2-0037"


def setup_pipeline(sensor_name):
    cmds = [
        ["media-ctl", "-d", "/dev/media0", "-V", f'"{sensor_name}":0[fmt:SRGGB10_1X10/1296x972]'],
        ["media-ctl", "-d", "/dev/media0", "-V", '"msm_csiphy0":0[fmt:SRGGB10_1X10/1296x972]'],
        ["media-ctl", "-d", "/dev/media0", "-V", '"msm_csid0":0[fmt:SRGGB10_1X10/1296x972]'],
        ["media-ctl", "-d", "/dev/media0", "-V", '"msm_ispif0":0[fmt:SRGGB10_1X10/1296x972]'],
        ["media-ctl", "-d", "/dev/media0", "-V", '"msm_vfe0_rdi0":0[fmt:SRGGB10_1X10/1296x972]'],
        ["media-ctl", "-d", "/dev/media0", "-l", '"msm_ispif0":1->"msm_vfe0_rdi0":0[1]'],
    ]
    for c in cmds:
        subprocess.run(c, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


class CameraWindow(Gtk.ApplicationWindow):
    def __init__(self, app):
        super().__init__(application=app, title="Camera")
        self.set_default_size(480, 610)
        self.set_decorated(False)

        provider = Gtk.CssProvider()
        provider.load_from_data(CSS)
        Gtk.StyleContext.add_provider_for_screen(
            Gdk.Screen.get_default(),
            provider,
            Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION,
        )

        self.proc = None
        self.stopping = False
        self.last_pixbuf = None
        self.last_photo = None
        self.frame_lock = threading.Lock()
        self.pending_frame = None

        root = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=0)
        self.add(root)

        self.status = Gtk.Label(label="Starting GC5035 5MP camera...")
        self.status.get_style_context().add_class("status-lbl")
        root.pack_start(self.status, False, False, 0)

        self.image = Gtk.Image()
        self.image.set_size_request(VIEW_W, VIEW_H)
        root.pack_start(self.image, True, True, 0)

        bar = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=8)
        bar.get_style_context().add_class("cam-bar")

        self.btn_torch = Gtk.Button(label="Flash")
        self.btn_torch.connect("clicked", self.on_torch)

        self.btn_shutter = Gtk.Button(label="SHOOT [OK]")
        self.btn_shutter.get_style_context().add_class("shutter")
        self.btn_shutter.connect("clicked", self.on_shutter)

        btn_gal = Gtk.Button(label="Gallery")
        btn_gal.connect("clicked", self.on_gallery)

        btn_home = Gtk.Button(label="Home")
        btn_home.connect("clicked", lambda _w: self.close())

        bar.pack_start(self.btn_torch, False, False, 0)
        bar.pack_start(self.btn_shutter, True, True, 0)
        bar.pack_start(btn_gal, False, False, 0)
        bar.pack_start(btn_home, False, False, 0)
        root.pack_end(bar, False, False, 0)

        self.connect("key-press-event", self.on_key)
        self.connect("destroy", self.on_destroy)
        self.update_torch_btn()
        self.show_all()
        self.btn_shutter.grab_focus()

        threading.Thread(target=self.capture_loop, daemon=True).start()

    def on_key(self, _w, ev):
        if ev.keyval in (Gdk.KEY_Return, Gdk.KEY_KP_Enter, Gdk.KEY_space):
            self.on_shutter()
            return True
        if ev.keyval == Gdk.KEY_Escape:
            self.close()
            return True
        return False

    def capture_loop(self):
        subdev, sname = find_gc5035_subdev()
        setup_pipeline(sname)
        try:
            self.proc = subprocess.Popen(
                ["/usr/local/bin/cat-s22flip-camcap", "/dev/video0", subdev],
                stdout=subprocess.PIPE,
                stderr=subprocess.DEVNULL,
                bufsize=FRAME_BYTES,
            )
        except OSError as e:
            GLib.idle_add(self.status.set_text, f"Camera error: {e}")
            return

        GLib.idle_add(self.status.set_text, "GC5035 Live  |  Press OK to shoot")
        stream = self.proc.stdout
        while not self.stopping:
            buf = bytearray(FRAME_BYTES)
            view = memoryview(buf)
            got = 0
            while got < FRAME_BYTES and not self.stopping:
                n = stream.readinto(view[got:])
                if not n:
                    break
                got += n
            if got < FRAME_BYTES:
                break
            raw = bytes(buf)
            with self.frame_lock:
                had = self.pending_frame is not None
                self.pending_frame = raw
            if not had:
                GLib.idle_add(self.draw_latest)

    def draw_latest(self):
        if self.stopping:
            return False
        with self.frame_lock:
            raw = self.pending_frame
            self.pending_frame = None
        if raw is None:
            return False
        pb = GdkPixbuf.Pixbuf.new_from_bytes(
            GLib.Bytes.new(raw),
            GdkPixbuf.Colorspace.RGB,
            False,
            8,
            FRAME_W,
            FRAME_H,
            FRAME_W * 3,
        )
        self.last_pixbuf = pb
        scaled = pb.scale_simple(400, 520, GdkPixbuf.InterpType.NEAREST)
        self.image.set_from_pixbuf(scaled)
        return False

    def on_shutter(self, _w=None):
        if not self.last_pixbuf:
            self.status.set_text("Waiting for frame...")
            return
        pics = os.path.expanduser("~/Pictures")
        os.makedirs(pics, exist_ok=True)
        ts = datetime.datetime.now().strftime("%Y%m%d_%H%M%S")
        out = os.path.join(pics, f"IMG_{ts}.jpg")
        try:
            self.last_pixbuf.savev(out, "jpeg", ["quality"], ["92"])
            self.last_photo = out
            self.status.set_text(f"Saved: {os.path.basename(out)}")
            subprocess.Popen(["dunstify", "-t", "1500", "Camera", f"Saved {os.path.basename(out)}"])
        except Exception as e:
            self.status.set_text(f"Save error: {e}")

    def on_torch(self, _w=None):
        try:
            cur = int(open(TORCH).read().strip())
        except Exception:
            cur = 0
        try:
            with open(TORCH, "w") as f:
                f.write("0\n" if cur else "1\n")
        except OSError:
            pass
        self.update_torch_btn()

    def update_torch_btn(self):
        try:
            on = int(open(TORCH).read().strip()) > 0
        except Exception:
            on = False
        ctx = self.btn_torch.get_style_context()
        if on:
            ctx.add_class("torch-on")
            self.btn_torch.set_label("Flash ON")
        else:
            ctx.remove_class("torch-on")
            self.btn_torch.set_label("Flash")

    def on_gallery(self, _w=None):
        pics = os.path.expanduser("~/Pictures")
        imgs = sorted(glob.glob(os.path.join(pics, "*.jpg")), reverse=True)
        if imgs:
            subprocess.Popen(["imv-wayland"] + imgs, start_new_session=True)
        else:
            self.status.set_text("No photos saved yet")

    def on_destroy(self, _w=None):
        self.stopping = True
        if self.proc:
            try:
                self.proc.terminate()
                self.proc.wait(timeout=1.5)
            except Exception:
                try:
                    self.proc.kill()
                except Exception:
                    pass


class CameraApp(Gtk.Application):
    def __init__(self):
        super().__init__(application_id="cat-s22flip-camera")
        self.win = None

    def do_activate(self):
        if not self.win:
            self.win = CameraWindow(self)
        self.win.present()


if __name__ == "__main__":
    app = CameraApp()
    sys.exit(app.run(sys.argv))
