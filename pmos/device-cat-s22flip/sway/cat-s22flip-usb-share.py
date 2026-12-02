#!/usr/bin/env python3
"""
Cat S22 Flip USB Cable File Transfer Server (http://172.16.42.1:8080).

Zero-driver, plug-and-play file manager over the standard USB-NCM link
(works on Windows, macOS, and Linux via any web browser without unmounting
Linux partitions or breaking SSH). Supports multi-file upload, download,
folder creation, and deletion across /home/cat and /home/cat/Storage.
"""

import html
import http.server
import os
import pathlib
import shutil
import socketserver
import urllib.parse

HOME = pathlib.Path(os.environ.get("HOME", "/home/cat")).resolve()
SD_ROOT = pathlib.Path("/media/sdcard")
PORT = int(os.environ.get("CATS22_USB_PORT", "8080"))
PID_FILE = "/tmp/cat-s22flip-usb-share.pid"

QUICK_LINKS = [
    ("Home", ""),
    ("microSD", "SDCard"),
    ("Storage (+3.6G)", "Storage"),
    ("Pictures", "Pictures"),
    ("Downloads", "Downloads"),
    ("J2ME Games", "Storage/Games/J2ME"),
    ("RetroArch ROMs", "Storage/Games/ROMs"),
]


def sd_mounted() -> bool:
    try:
        return SD_ROOT.is_dir() and os.path.ismount(str(SD_ROOT))
    except OSError:
        return False


def safe_resolve(rel: str) -> pathlib.Path:
    rel = rel.lstrip("/")
    if rel == "SDCard" or rel.startswith("SDCard/"):
        if sd_mounted():
            sub = rel[6:].lstrip("/")
            p = (SD_ROOT / sub).resolve()
            try:
                p.relative_to(SD_ROOT.resolve())
                return p
            except ValueError:
                return SD_ROOT.resolve()
        return HOME
    p = (HOME / rel).resolve()
    try:
        p.relative_to(HOME)
        return p
    except ValueError:
        return HOME


def rel_from_path(p: pathlib.Path) -> str:
    if sd_mounted():
        try:
            r = p.resolve().relative_to(SD_ROOT.resolve())
            return "SDCard" if str(r) == "." else f"SDCard/{r}"
        except ValueError:
            pass
    try:
        r = p.resolve().relative_to(HOME)
        return "" if str(r) == "." else str(r)
    except ValueError:
        return ""


def fmt_size(n: int) -> str:
    for unit in ("B", "KB", "MB", "GB"):
        if n < 1024 or unit == "GB":
            return f"{n:.1f} {unit}" if unit != "B" else f"{n} B"
        n /= 1024.0
    return f"{n} B"


class Handler(http.server.BaseHTTPRequestHandler):
    def log_message(self, fmt, *args):
        pass

    def send_html(self, body: str, code: int = 200):
        data = body.encode("utf-8")
        self.send_response(code)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        parsed = urllib.parse.urlsplit(self.path)
        qs = urllib.parse.parse_qs(parsed.query)
        rel = urllib.parse.unquote(parsed.path).lstrip("/")
        target = safe_resolve(rel)

        if "del" in qs:
            del_path = safe_resolve(qs["del"][0])
            if del_path != HOME and del_path.exists():
                if del_path.is_dir():
                    shutil.rmtree(del_path, ignore_errors=True)
                else:
                    del_path.unlink(missing_ok=True)
            self.send_response(303)
            self.send_header("Location", "/" + urllib.parse.quote(rel))
            self.end_headers()
            return

        if target.is_file():
            self.send_response(200)
            self.send_header("Content-Type", "application/octet-stream")
            self.send_header(
                "Content-Disposition",
                f'attachment; filename="{target.name}"',
            )
            self.send_header("Content-Length", str(target.stat().st_size))
            self.end_headers()
            with target.open("rb") as f:
                shutil.copyfileobj(f, self.wfile, 65536)
            return

        if not target.is_dir():
            target = HOME
            rel = ""

        nav_html = " ".join(
            f'<a class="pill" href="/{urllib.parse.quote(p)}">{html.escape(lbl)}</a>'
            for lbl, p in QUICK_LINKS
            if (p == "" or (p == "SDCard" and sd_mounted()) or (p != "SDCard" and (HOME / p).exists()))
        )

        rows = []
        sd_root_res = SD_ROOT.resolve() if sd_mounted() else None
        if target != HOME:
            if sd_root_res is not None and target == sd_root_res:
                parent_rel = ""
            else:
                parent_rel = rel_from_path(target.parent)
            rows.append(
                f'<tr><td><a href="/{urllib.parse.quote(parent_rel)}">📁 .. (Parent)</a></td>'
                f"<td>Folder</td><td></td></tr>"
            )

        items = sorted(
            target.iterdir(),
            key=lambda x: (not x.is_dir(), x.name.lower()),
        )
        for item in items:
            if item.name.startswith("."):
                continue
            irel = rel_from_path(item)
            href = "/" + urllib.parse.quote(irel)
            del_href = "/" + urllib.parse.quote(rel) + "?del=" + urllib.parse.quote(irel)
            if item.is_dir():
                rows.append(
                    f'<tr><td><a href="{href}">📁 {html.escape(item.name)}/</a></td>'
                    f'<td>Folder</td><td><a class="del" href="{del_href}" onclick="return confirm(\'Delete folder?\')">Delete</a></td></tr>'
                )
            else:
                sz = fmt_size(item.stat().st_size)
                rows.append(
                    f'<tr><td><a href="{href}">📄 {html.escape(item.name)}</a></td>'
                    f'<td>{sz}</td><td><a class="del" href="{del_href}" onclick="return confirm(\'Delete file?\')">Delete</a></td></tr>'
                )

        cur_disp = "/" + rel if rel else "/home/cat"
        page = f"""<!doctype html><html><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>Cat S22 Flip USB Transfer</title>
<style>
body{{font-family:system-ui,sans-serif;background:#0e1218;color:#eaf0f6;max-width:860px;margin:20px auto;padding:0 16px}}
h1{{color:#ffb300;margin:0 0 8px}} .pills{{display:flex;flex-wrap:wrap;gap:8px;margin:12px 0}}
.pill{{background:#1b2330;color:#eaf0f6;padding:6px 12px;border-radius:8px;text-decoration:none;border:1px solid #2e3b4e}}
.pill:hover{{border-color:#ffb300;color:#ffb300}}
.box{{background:#151b24;border:1px solid #2a3545;border-radius:10px;padding:14px;margin:14px 0}}
table{{width:100%;border-collapse:collapse}} td,th{{padding:9px 8px;border-bottom:1px solid #222c3a;text-align:left}}
a{{color:#63c5ff;text-decoration:none}} a:hover{{text-decoration:underline}}
.del{{color:#ff6b6b;font-size:13px}}
button,input[type=submit]{{background:#ffb300;color:#111;border:none;padding:8px 14px;border-radius:7px;font-weight:700;cursor:pointer}}
input[type=text]{{background:#0b0f16;color:#fff;border:1px solid #303d4f;padding:7px 10px;border-radius:6px}}
</style></head><body>
<h1>Cat S22 Flip — USB File Transfer</h1>
<div class="pills">{nav_html}</div>
<div class="box">
  <b>Path:</b> {html.escape(cur_disp)}<br><br>
  <form method="POST" enctype="multipart/form-data" style="display:inline-block;margin-right:16px">
    <input type="file" name="file" multiple required>
    <input type="submit" value="Upload Files">
  </form>
  <form method="POST" style="display:inline-block">
    <input type="text" name="mkdir" placeholder="New folder name" required>
    <input type="submit" value="+ Folder">
  </form>
</div>
<div class="box"><table><tr><th>Name</th><th>Size</th><th>Action</th></tr>
{''.join(rows) if rows else '<tr><td colspan="3">(Empty folder)</td></tr>'}
</table></div></body></html>"""
        self.send_html(page)

    def do_POST(self):
        parsed = urllib.parse.urlsplit(self.path)
        rel = urllib.parse.unquote(parsed.path).lstrip("/")
        target = safe_resolve(rel)
        if not target.is_dir():
            target = HOME

        ctype = self.headers.get("Content-Type", "")
        clen = int(self.headers.get("Content-Length", "0"))

        if "multipart/form-data" in ctype and "boundary=" in ctype:
            boundary = ctype.split("boundary=", 1)[1].strip().strip('"').encode("utf-8")
            body = self.rfile.read(clen)
            parts = body.split(b"--" + boundary)
            for part in parts[1:]:
                if part.startswith(b"--") or b"\r\n\r\n" not in part:
                    continue
                hdr_raw, content = part.split(b"\r\n\r\n", 1)
                if content.endswith(b"\r\n"):
                    content = content[:-2]
                hdr = hdr_raw.decode("utf-8", errors="ignore")
                if 'filename="' in hdr:
                    fname = hdr.split('filename="', 1)[1].split('"', 1)[0]
                    fname = os.path.basename(fname)
                    if fname:
                        (target / fname).write_bytes(content)
        else:
            raw = self.rfile.read(clen).decode("utf-8", errors="ignore")
            form = urllib.parse.parse_qs(raw)
            if "mkdir" in form:
                dname = os.path.basename(form["mkdir"][0].strip())
                if dname and dname not in (".", ".."):
                    (target / dname).mkdir(parents=True, exist_ok=True)

        self.send_response(303)
        self.send_header("Location", "/" + urllib.parse.quote(rel))
        self.end_headers()


class ThreadingHTTP(socketserver.ThreadingMixIn, http.server.HTTPServer):
    allow_reuse_address = True
    daemon_threads = True


def main():
    pathlib.Path(PID_FILE).write_text(f"{os.getpid()}\n")
    srv = ThreadingHTTP(("0.0.0.0", PORT), Handler)
    try:
        srv.serve_forever()
    finally:
        pathlib.Path(PID_FILE).unlink(missing_ok=True)


if __name__ == "__main__":
    main()
