#!/usr/bin/env python3
"""
Cat S22 Flip Dual-Camera App (GTK3 / Wayland) for:
  - Rear 5 MP GalaxyCore GC5035 (1296x972 SRGGB10P -> 486x648 RGB24)
  - Front 2 MP GalaxyCore GC02M2 (1280x720 SRGGB10P -> 360x640 RGB24)

Routes the active sensor through msm_csid1 -> msm_ispif0 -> msm_vfe0_rdi0
(/dev/video0) for clean rear/front switching, displays a live viewfinder via
cat-s22flip-camcap, and saves JPEG photos to ~/Pictures/.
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

VIEW_W = 360
VIEW_H = 390
TORCH = "/sys/class/leds/white:torch/brightness"

CAMERAS = {
    "rear": {
        "prefix": "gc5035",
        "label": "Rear 5MP",
        "csiphy": "msm_csiphy0",
        "src_fmt": "SRGGB10_1X10/1296x972",
        "frame_w": 486,
        "frame_h": 648,
        "view_w": 292,
        "view_h": 390,
    },
    "front": {
        "prefix": "gc02m2",
        "label": "Front 2MP",
        "csiphy": "msm_csiphy1",
        "src_fmt": "SRGGB10_1X10/1280x720",
        "frame_w": 360,
        "frame_h": 640,
        "view_w": 220,
        "view_h": 390,
    },
}

CSS = b"""
window {
    background-color: #000000;
    color: #ffffff;
    font-family: "DejaVu Sans", sans-serif;
}
.cam-bar {
    background-color: #0d1117;
    border-top: 2px solid #ffb300;
    padding: 8px 8px;
}
.status-lbl {
    background-color: rgba(11, 14, 20, 0.82);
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
    padding: 10px 6px;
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


def find_sensor_subdev(prefix):
    for path in sorted(glob.glob("/sys/class/video4linux/v4l-subdev*/name")):
        try:
            name = open(path).read().strip()
        except OSError:
            continue
        if name.startswith(prefix):
            dev = "/dev/" + os.path.basename(os.path.dirname(path))
            return dev, name
    return None, None


def setup_pipeline(mode, sensor_name):
    cfg = CAMERAS[mode]
    csiphy = cfg["csiphy"]
    fmt = cfg["src_fmt"]
    cmds = [
        ["media-ctl", "-d", "/dev/media0", "-r"],
        [
            "media-ctl",
            "-d",
            "/dev/media0",
            "-l",
            f'"{csiphy}":1->"msm_csid1":0[1],"msm_csid1":1->"msm_ispif0":0[1],"msm_ispif0":1->"msm_vfe0_rdi0":0[1]',
        ],
        [
            "media-ctl",
            "-d",
            "/dev/media0",
            "-V",
            f'"{sensor_name}":0[fmt:{fmt}],"{csiphy}":0[fmt:{fmt}],"msm_csid1":0[fmt:{fmt}],"msm_ispif0":0[fmt:{fmt}],"msm_vfe0_rdi0":0[fmt:{fmt}]',
        ],
    ]
    for c in cmds:
        subprocess.run(c, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


class CameraWindow(Gtk.ApplicationWindow):
    def __init__(self, app):
        super().__init__(application=app, title="Camera")
        self.set_default_size(384, 480)
        self.set_decorated(False)

        provider = Gtk.CssProvider()
        provider.load_from_data(CSS)
        Gtk.StyleContext.add_provider_for_screen(
            Gdk.Screen.get_default(),
            provider,
            Gtk.STYLE_PROVIDER_PRIORITY_APPLICATION,
        )

        self.mode = "rear"
        self.proc = None
        self.worker = None
        self.stop_event = threading.Event()
        self.last_pixbuf = None
        self.frame_lock = threading.Lock()
        self.pending_frame = None
        self.pending_mode = "rear"

        root = Gtk.Box(orientation=Gtk.Orientation.VERTICAL, spacing=0)
        self.add(root)

        self.status = Gtk.Label(label="Starting Rear 5MP camera...")
        self.status.get_style_context().add_class("status-lbl")
        root.pack_start(self.status, False, False, 0)

        self.image = Gtk.Image()
        self.image.set_size_request(VIEW_W, VIEW_H)
        root.pack_start(self.image, True, True, 0)

        bar = Gtk.Box(orientation=Gtk.Orientation.HORIZONTAL, spacing=6)
        bar.get_style_context().add_class("cam-bar")

        self.btn_switch = Gtk.Button(label="Front")
        self.btn_switch.connect("clicked", self.on_switch)

        self.btn_torch = Gtk.Button(label="Flash")
        self.btn_torch.connect("clicked", self.on_torch)

        self.btn_shutter = Gtk.Button(label="SHOOT")
        self.btn_shutter.get_style_context().add_class("shutter")
        self.btn_shutter.connect("clicked", self.on_shutter)

        btn_gal = Gtk.Button(label="Photos")
        btn_gal.connect("clicked", self.on_gallery)

        bar.pack_start(self.btn_switch, False, False, 0)
        bar.pack_start(self.btn_torch, False, False, 0)
        bar.pack_start(self.btn_shutter, True, True, 0)
        bar.pack_start(btn_gal, False, False, 0)
        root.pack_end(bar, False, False, 0)

        self.connect("key-press-event", self.on_key)
        self.connect("destroy", self.on_destroy)
        self.update_torch_btn()
        self.show_all()
        self.btn_shutter.grab_focus()

        self.start_camera("rear")

    def on_key(self, _w, ev):
        if ev.keyval in (Gdk.KEY_Return, Gdk.KEY_KP_Enter, Gdk.KEY_space):
            self.on_shutter()
            return True
        if ev.keyval in (Gdk.KEY_f, Gdk.KEY_F, Gdk.KEY_s, Gdk.KEY_S, Gdk.KEY_Up, Gdk.KEY_Down):
            self.on_switch()
            return True
        if ev.keyval == Gdk.KEY_Escape:
            self.close()
            return True
        return False

    def stop_camera(self):
        self.stop_event.set()
        proc = self.proc
        self.proc = None
        if proc:
            try:
                proc.terminate()
                proc.wait(timeout=1.5)
            except Exception:
                try:
                    proc.kill()
                except Exception:
                    pass
        if self.worker and self.worker.is_alive():
            self.worker.join(timeout=2.0)
        self.worker = None

    def start_camera(self, mode):
        self.stop_camera()
        self.mode = mode
        self.stop_event.clear()
        with self.frame_lock:
            self.pending_frame = None
        self.btn_switch.set_label("Rear" if mode == "front" else "Front")
        self.status.set_text(f"Starting {CAMERAS[mode]['label']}...")
        self.worker = threading.Thread(
            target=self.capture_loop, args=(mode,), daemon=True
        )
        self.worker.start()

    def on_switch(self, _w=None):
        next_mode = "front" if self.mode == "rear" else "rear"
        self.start_camera(next_mode)

    def capture_loop(self, mode):
        cfg = CAMERAS[mode]
        subdev, sname = find_sensor_subdev(cfg["prefix"])
        if not subdev:
            GLib.idle_add(self.status.set_text, f"{cfg['label']} not found")
            return

        setup_pipeline(mode, sname)
        frame_bytes = cfg["frame_w"] * cfg["frame_h"] * 3

        try:
            proc = subprocess.Popen(
                ["/usr/local/bin/cat-s22flip-camcap", mode, "/dev/video0", subdev],
                stdout=subprocess.PIPE,
                stderr=subprocess.DEVNULL,
                bufsize=frame_bytes,
            )
            self.proc = proc
        except OSError as e:
            GLib.idle_add(self.status.set_text, f"Camera error: {e}")
            return

        GLib.idle_add(self.status.set_text, f"{cfg['label']}  |  OK: shoot  F: switch")
        stream = proc.stdout
        while not self.stop_event.is_set():
            buf = bytearray(frame_bytes)
            view = memoryview(buf)
            got = 0
            while got < frame_bytes and not self.stop_event.is_set():
                n = stream.readinto(view[got:])
                if not n:
                    break
                got += n
            if got < frame_bytes or self.stop_event.is_set():
                break
            raw = bytes(buf)
            with self.frame_lock:
                had = self.pending_frame is not None
                self.pending_frame = raw
                self.pending_mode = mode
            if not had:
                GLib.idle_add(self.draw_latest)

    def draw_latest(self):
        if self.stop_event.is_set():
            return False
        with self.frame_lock:
            raw = self.pending_frame
            mode = self.pending_mode
            self.pending_frame = None
        if raw is None or mode != self.mode:
            return False
        cfg = CAMERAS[mode]
        pb = GdkPixbuf.Pixbuf.new_from_bytes(
            GLib.Bytes.new(raw),
            GdkPixbuf.Colorspace.RGB,
            False,
            8,
            cfg["frame_w"],
            cfg["frame_h"],
            cfg["frame_w"] * 3,
        )
        self.last_pixbuf = pb
        scaled = pb.scale_simple(
            cfg["view_w"], cfg["view_h"], GdkPixbuf.InterpType.NEAREST
        )
        self.image.set_from_pixbuf(scaled)
        return False

    def on_shutter(self, _w=None):
        if not self.last_pixbuf:
            self.status.set_text("Waiting for frame...")
            return
        pics = os.path.expanduser("~/Pictures")
        os.makedirs(pics, exist_ok=True)
        ts = datetime.datetime.now().strftime("%Y%m%d_%H%M%S")
        out = os.path.join(pics, f"IMG_{ts}_{self.mode}.jpg")
        try:
            self.last_pixbuf.savev(out, "jpeg", ["quality"], ["92"])
            self.status.set_text(f"Saved: {os.path.basename(out)}")
            subprocess.Popen(
                ["dunstify", "-t", "1500", "Camera", f"Saved {os.path.basename(out)}"],
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
            )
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
        self.stop_camera()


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
