#!/usr/bin/env python3
"""Server Nextcloud tiruan untuk uji GoShell (hanya 127.0.0.1): Login Flow v2 + WebDAV + pencabutan app password.

    python scripts/test-nextcloud-mock.py <port> <folder-data> <log>

- Halaman login (GET /login/v2/flow/<token>) langsung dianggap "Grant access" saat dibuka.
- WebDAV memakai ETag (sha1 isi) dan menghormati If-Match / If-None-Match (412 bila tidak cocok).
"""
import base64
import hashlib
import json
import os
import sys
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

PORT, DATA, LOG = int(sys.argv[1]), sys.argv[2], sys.argv[3]
USER, APP_PW = "uji", "app-pw-uji"
BASE = f"http://127.0.0.1:{PORT}"
DAV = f"/remote.php/dav/files/{USER}/GoShell"
state = {"granted": False, "revoked": False}
os.makedirs(DATA, exist_ok=True)


def log(s):
    with open(LOG, "a", encoding="utf-8") as f:
        f.write(s + "\n")


def etag(b):
    return '"' + hashlib.sha1(b).hexdigest() + '"'


class H(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def send(self, code, body=b"", ctype="text/plain", headers=None):
        self.send_response(code)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(body)))
        for k, v in (headers or {}).items():
            self.send_header(k, v)
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(body)

    def authed(self):
        h = self.headers.get("Authorization", "")
        ok = h == "Basic " + base64.b64encode(f"{USER}:{APP_PW}".encode()).decode() and not state["revoked"]
        if not ok:
            self.send(401)
        return ok

    def path_file(self):
        return os.path.join(DATA, "vault.goshell")

    def do_POST(self):
        n = int(self.headers.get("Content-Length") or 0)
        body = self.rfile.read(n)
        if self.path == "/index.php/login/v2":
            log(f"login/v2 mulai, UA={self.headers.get('User-Agent')}")
            return self.send(200, json.dumps({"poll": {"token": "tok123", "endpoint": BASE + "/login/v2/poll"},
                                              "login": BASE + "/login/v2/flow/tok123"}).encode(), "application/json")
        if self.path == "/login/v2/poll":
            if b"token=tok123" not in body or not state["granted"]:
                return self.send(404)
            log("login/v2 poll: diberikan")
            state["revoked"] = False
            return self.send(200, json.dumps({"server": BASE, "loginName": USER, "appPassword": APP_PW}).encode(), "application/json")
        self.send(404)

    def do_GET(self):
        if self.path.startswith("/login/v2/flow/"):
            state["granted"] = True
            log("browser membuka halaman login → grant")
            return self.send(200, "<h3>Login uji GoShell berhasil — kembali ke aplikasi.</h3>".encode(), "text/html")
        if self.path == DAV + "/vault.goshell":
            if not self.authed():
                return
            p = self.path_file()
            if not os.path.exists(p):
                return self.send(404)
            b = open(p, "rb").read()
            log(f"GET vault ({len(b)} B)")
            return self.send(200, b, "application/octet-stream", {"ETag": etag(b)})
        self.send(404)

    def do_HEAD(self):
        if self.path == DAV + "/vault.goshell":
            if not self.authed():
                return
            p = self.path_file()
            if not os.path.exists(p):
                return self.send(404)
            b = open(p, "rb").read()
            self.send_response(200)
            self.send_header("ETag", etag(b))
            self.send_header("Content-Length", str(len(b)))
            self.end_headers()
            return
        self.send(404)

    def do_MKCOL(self):
        if not self.authed():
            return
        self.send(405 if os.path.exists(DATA) else 201)

    def do_PUT(self):
        if self.path != DAV + "/vault.goshell":
            return self.send(404)
        if not self.authed():
            return
        b = self.rfile.read(int(self.headers.get("Content-Length") or 0))
        p = self.path_file()
        cur = open(p, "rb").read() if os.path.exists(p) else None
        im, inm = self.headers.get("If-Match"), self.headers.get("If-None-Match")
        if (im and (cur is None or etag(cur) != im)) or (inm == "*" and cur is not None):
            log(f"PUT ditolak 412 (If-Match={im}, If-None-Match={inm})")
            return self.send(412)
        open(p, "wb").write(b)
        log(f"PUT vault ({len(b)} B, awal={b[:4]!r})")
        self.send(201 if cur is None else 204, headers={"ETag": etag(b)})

    def do_DELETE(self):
        if self.path == "/ocs/v2.php/core/apppassword":
            if self.headers.get("OCS-APIRequest") != "true" or not self.authed():
                return
            state["revoked"] = True
            log("app password dicabut")
            return self.send(200, b'{"ocs":{"meta":{"status":"ok"}}}', "application/json")
        self.send(404)


ThreadingHTTPServer(("127.0.0.1", PORT), H).serve_forever()
