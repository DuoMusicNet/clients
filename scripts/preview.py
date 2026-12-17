#!/usr/bin/env python3
"""Local preview of the public website. Serve an explicit set of static files only."""
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import argparse
import json
import mimetypes
from pathlib import Path
import re
from urllib.parse import urlsplit

ROOT = Path(__file__).resolve().parents[1]
SITE = ROOT / "site"
CONTRACTS = ROOT / "docs" / "contracts"
PAGES = {"/": "index.html", "/server/es": "server/es.html", "/server/en": "server/en.html",
         "/downloads": "downloads/index.html", "/desarrolladores": "desarrolladores.html",
         "/robots.txt": "robots.txt", "/sitemap.xml": "sitemap.xml"}
FILES = {path: SITE / src for path, src in PAGES.items()}
for name in ("openapi.json", "module-openapi.json", "accounts-openapi.json"):
    FILES["/assets/api/" + name] = CONTRACTS / name
FILES["/releases/server.json"] = CONTRACTS / "server.json"
for item in (SITE / "assets").rglob("*"):
    if (item.is_file() and item.suffix in {".js", ".css", ".png", ".webp", ".woff2", ".mp3", ".txt"}
            and not item.is_symlink() and item.resolve().is_relative_to(SITE)):
        FILES["/" + item.relative_to(SITE).as_posix()] = item
LINKS = {
    "/app": "https://web.duomusic.net/", "/comunidad": "https://web.duomusic.net/comunidad",
    "/registro": "https://web.duomusic.net/", "/directo": "https://web.duomusic.net/",
    "/assets/api/duomusic-sdk-node.zip": "https://duomusic.net/assets/api/duomusic-sdk-node.zip",
}
for release in json.loads(FILES["/releases/server.json"].read_text())["assets"]:
    src = release["browser_download_url"]
    if re.fullmatch(r"https://duomusic\.net/releases/server/(?:SHA256SUMS|DuoMusic-Server-[0-9.]+-linux-(?:amd64|arm64)\.tar\.gz)",src):
        LINKS[urlsplit(src).path] = src


class Preview(BaseHTTPRequestHandler):
    def do_GET(self):
        path = urlsplit(self.path).path
        if path in LINKS:
            self.send_response(302)
            self.send_header("Location", LINKS[path])
            self.end_headers()
            return
        if path == "/server":
            lang = self.headers.get("Accept-Language","").split(",",1)[0].split(";",1)[0].lower()
            path = "/server/es" if lang.split("-")[0]=="es" else "/server/en"
        file = FILES.get(path)
        if file is None or file.is_symlink() or not file.is_file():
            self.send_error(404)
            return
        data = file.read_bytes()
        total = len(data)
        offset, end = 0, total - 1
        part = self.headers.get("Range") if file.suffix == ".mp3" else ""
        if part:
            match = re.fullmatch(r"bytes=([0-9]{1,14})-([0-9]{0,14})",part)
            if match:
                offset = int(match[1])
                end = min(end, int(match[2] or end))
            if not match or offset > end:
                self.send_response(416)
                self.send_header("Content-Range", f"bytes */{total}")
                self.end_headers()
                return
        self.send_response(206 if part else 200)
        self.send_header("Content-Type",mimetypes.guess_type(file)[0] or "application/octet-stream")
        self.send_header("Cache-Control", "no-store")
        self.send_header("Vary", "Accept-Language")
        if file.suffix == ".mp3":
            self.send_header("Accept-Ranges", "bytes")
        if part:
            self.send_header("Content-Range",f"bytes {offset}-{end}/{total}")
        self.send_header("Content-Length", str(end-offset+1))
        self.end_headers()
        if self.command=="GET":
            self.wfile.write(data[offset:end+1])

    do_HEAD = do_GET

    def log_message(self, fmt, *args):
        pass


if __name__ == "__main__":
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--port",type=int,default=4180)
    args=parser.parse_args()
    with ThreadingHTTPServer(("127.0.0.1",args.port),Preview) as httpd:
        print(f"http://127.0.0.1:{httpd.server_port}",flush=True)
        try:
            httpd.serve_forever()
        except KeyboardInterrupt:
            pass
