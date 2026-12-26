#!/usr/bin/env python3
"""Server Nextcloud tiruan untuk uji GoShell (hanya 127.0.0.1):
Login Flow v2 + WebDAV multi-user + OCS Share API + pencabutan app password.

    python scripts/test-nextcloud-mock.py <port> <folder-data> <log>

- Akun bawaan: `uji` / `app-pw-uji` (untuk tes sync_nextcloud.rs yang ada; folder `GoShell/vault.goshell`
  tetap disimpan di `<folder-data>/vault.goshell` demi kompatibilitas).
- Akun tambahan untuk tes Team: `master` / `pw-master`, `member1` / `pw-member1`, `member2` / `pw-member2`, `member3` / `pw-member3`
  (disimpan per user di `<folder-data>/users/<user>/...`).
- OCS Share API: POST /ocs/v2.php/apps/files_sharing/api/v1/shares (shareType=0, permissions=1),
  GET ?shared_with_me=true, DELETE /shares/<id>.
- Gangguan buatan: berkas `<folder-data>/gangguan.json` = daftar `{"cocok": "<regex terhadap 'METODE /jalur'>", "kode": 503,
  "isi": "<badan opsional>"}`; dibaca ulang pada setiap permintaan, hapus berkasnya untuk kembali normal. Tambahan
  `"jalankan": true` = permintaan tetap dikerjakan server, hanya jawabannya yang diganti (jawaban hilang di jalan).
"""
import base64
import hashlib
import json
import os
import re
import shutil
import sys
import urllib.parse
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

PORT, DATA, LOG = int(sys.argv[1]), sys.argv[2], sys.argv[3]
BASE = f"http://127.0.0.1:{PORT}"
USERS = {
    "uji": "app-pw-uji",
    "master": "pw-master",
    "member1": "pw-member1",
    "member2": "pw-member2",
    "member3": "pw-member3",
}
USER_EMAILS = {
    "master": "master@contoh.go.id",
    "member1": "member1@contoh.go.id",
    "member2": "member2@contoh.go.id",
    "member3": "member3@contoh.go.id",
}
state = {"granted": False, "revoked": set(), "shares": {}, "next_share_id": 1}
os.makedirs(DATA, exist_ok=True)


def log(s):
    with open(LOG, "a", encoding="utf-8") as f:
        f.write(s + "\n")


def etag(b):
    return '"' + hashlib.sha1(b).hexdigest() + '"'


def user_root(user):
    if user == "uji":
        return DATA
    p = os.path.join(DATA, "users", user)
    os.makedirs(p, exist_ok=True)
    return p


def resolve_user_path(user, rel):
    rel = urllib.parse.unquote(rel).strip("/")
    # Kompatibilitas tes lama: /remote.php/dav/files/uji/GoShell/vault.goshell -> DATA/vault.goshell
    if user == "uji" and rel == "GoShell/vault.goshell":
        return os.path.join(DATA, "vault.goshell")
    if user == "uji" and rel == "GoShell":
        return DATA
    # Cek apakah path mengarah ke share yang diterima user ini
    for sh in state["shares"].values():
        if sh["share_with"] == user:
            target = sh["file_target"].strip("/")
            if rel == target or rel.startswith(target + "/"):
                rest = rel[len(target):].lstrip("/")
                owner_base = os.path.join(user_root(sh["uid_owner"]), *sh["owner_path"].strip("/").split("/"))
                return os.path.join(owner_base, *rest.split("/")) if rest else owner_base
    return os.path.join(user_root(user), *rel.split("/")) if rel else user_root(user)


class H(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def parse_request(self):
        """Gangguan buatan: jawab permintaan yang cocok dengan kode/isi yang diminta tes, tanpa menjalankannya."""
        if not super().parse_request():
            return False
        try:
            with open(os.path.join(DATA, "gangguan.json"), encoding="utf-8") as f:
                rules = json.load(f)
        except (OSError, ValueError):
            return True
        for r in rules:
            if re.search(r["cocok"], f"{self.command} {self.path}"):
                if r.get("jalankan"):
                    self.ganti_jawaban = (r["kode"], r.get("isi", "").encode())
                    return True
                self.rfile.read(int(self.headers.get("Content-Length") or 0))
                log(f"GANGGUAN {r['kode']}: {self.command} {self.path}")
                self.send(r["kode"], r.get("isi", "").encode(), "application/json")
                return False
        return True

    ganti_jawaban = None

    def send(self, code, body=b"", ctype="text/plain", headers=None):
        if self.ganti_jawaban:
            code, body = self.ganti_jawaban
            self.ganti_jawaban = None
        self.send_response(code)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(body)))
        for k, v in (headers or {}).items():
            self.send_header(k, v)
        self.end_headers()
        if self.command != "HEAD":
            self.wfile.write(body)

    def auth_user(self):
        h = self.headers.get("Authorization", "")
        if not h.startswith("Basic "):
            self.send(401)
            return None
        try:
            raw = base64.b64decode(h[6:]).decode()
            u, pw = raw.split(":", 1)
        except Exception:
            self.send(401)
            return None
        if USERS.get(u) != pw or u in state["revoked"]:
            self.send(401)
            return None
        return u

    def parse_dav(self):
        path = urllib.parse.urlsplit(self.path).path
        prefix = "/remote.php/dav/files/"
        if not path.startswith(prefix):
            return None, None
        rest = path[len(prefix):]
        parts = rest.split("/", 1)
        dav_user = urllib.parse.unquote(parts[0])
        rel = parts[1] if len(parts) > 1 else ""
        return dav_user, rel

    def do_POST(self):
        n = int(self.headers.get("Content-Length") or 0)
        body = self.rfile.read(n)
        u_path = urllib.parse.urlsplit(self.path).path
        if u_path == "/index.php/login/v2":
            log(f"login/v2 mulai, UA={self.headers.get('User-Agent')}")
            return self.send(200, json.dumps({"poll": {"token": "tok123", "endpoint": BASE + "/login/v2/poll"},
                                              "login": BASE + "/login/v2/flow/tok123"}).encode(), "application/json")
        if u_path == "/login/v2/poll":
            if b"token=tok123" not in body or not state["granted"]:
                return self.send(404)
            log("login/v2 poll: diberikan")
            state["revoked"].discard("uji")
            return self.send(200, json.dumps({"server": BASE, "loginName": "uji", "appPassword": USERS["uji"]}).encode(), "application/json")
        if u_path == "/ocs/v2.php/apps/files_sharing/api/v1/shares":
            user = self.auth_user()
            if not user:
                return
            if self.headers.get("OCS-APIRequest") != "true":
                return self.send(400)
            q = urllib.parse.parse_qs(body.decode())
            owner_path = (q.get("path") or [""])[0].strip("/")
            share_with = (q.get("shareWith") or [""])[0].strip()
            if share_with not in USERS:
                return self.send(404, json.dumps({"ocs": {"meta": {"statuscode": 404, "message": "User not found"}}}).encode(), "application/json")
            if any(sh["uid_owner"] == user and sh["owner_path"] == owner_path and sh["share_with"] == share_with for sh in state["shares"].values()):
                return self.send(403, json.dumps({"ocs": {"meta": {"statuscode": 403, "message": "Path already shared with this user"}}}).encode(), "application/json")
            sid = str(state["next_share_id"])
            state["next_share_id"] += 1
            base_name = owner_path.split("/")[-1]
            state["shares"][sid] = {
                "id": sid,
                "uid_owner": user,
                "share_with": share_with,
                "owner_path": owner_path,
                "file_target": "/" + base_name,
                "permissions": int((q.get("permissions") or ["1"])[0]),
                "state": 0,
            }
            log(f"OCS share #{sid}: {user}:/{owner_path} -> {share_with}")
            return self.send(200, json.dumps({"ocs": {"meta": {"statuscode": 200}, "data": {"id": sid}}}).encode(), "application/json")
        self.send(404)

    def do_GET(self):
        parsed = urllib.parse.urlsplit(self.path)
        u_path = parsed.path
        if u_path.startswith("/login/v2/flow/"):
            state["granted"] = True
            log("browser membuka halaman login -> grant")
            return self.send(200, "<h3>Login uji GoShell berhasil - kembali ke aplikasi.</h3>".encode(), "text/html")
        if u_path == "/ocs/v2.php/cloud/user":
            user = self.auth_user()
            if not user:
                return
            data = {"id": user, "display-name": user.capitalize(), "email": USER_EMAILS.get(user, "")}
            return self.send(200, json.dumps({"ocs": {"meta": {"statuscode": 200}, "data": data}}).encode(), "application/json")
        if u_path == "/ocs/v2.php/apps/files_sharing/api/v1/sharees":
            user = self.auth_user()
            if not user:
                return
            qs = urllib.parse.parse_qs(parsed.query)
            q = (qs.get("search") or [""])[0].strip().lower()
            exact, partial = [], []
            for uname in USERS:
                email = USER_EMAILS.get(uname, "")
                entry = {"label": uname, "value": {"shareType": 0, "shareWith": uname, "shareWithAdditionalInfo": email}}
                if q == uname.lower() or (email and q == email.lower()):
                    exact.append(entry)
                elif q and (q in uname.lower() or (email and q in email.lower())):
                    partial.append(entry)
            return self.send(200, json.dumps({"ocs": {"meta": {"statuscode": 200}, "data": {"exact": {"users": exact}, "users": partial}}}).encode(), "application/json")
        if u_path == "/ocs/v2.php/apps/files_sharing/api/v1/shares":
            user = self.auth_user()
            if not user:
                return
            qs = urllib.parse.parse_qs(parsed.query)
            if qs.get("shared_with_me") == ["true"]:
                items = [sh for sh in state["shares"].values() if sh["share_with"] == user]
            else:
                path = (qs.get("path") or [None])[0]
                items = [sh for sh in state["shares"].values() if sh["uid_owner"] == user and (path is None or sh["owner_path"] == path.strip("/"))]
            return self.send(200, json.dumps({"ocs": {"meta": {"statuscode": 200}, "data": items}}).encode(), "application/json")
        dav_user, rel = self.parse_dav()
        if dav_user is not None:
            user = self.auth_user()
            if not user:
                return
            if user != dav_user:
                return self.send(403)
            p = resolve_user_path(user, rel)
            if not os.path.isfile(p):
                return self.send(404)
            b = open(p, "rb").read()
            log(f"GET {user}/{rel} ({len(b)} B)")
            return self.send(200, b, "application/octet-stream", {"ETag": etag(b)})
        self.send(404)

    def do_HEAD(self):
        dav_user, rel = self.parse_dav()
        if dav_user is not None:
            user = self.auth_user()
            if not user:
                return
            if user != dav_user:
                return self.send(403)
            p = resolve_user_path(user, rel)
            if not os.path.isfile(p):
                return self.send(404)
            b = open(p, "rb").read()
            self.send_response(200)
            self.send_header("ETag", etag(b))
            self.send_header("Content-Length", str(len(b)))
            self.end_headers()
            return
        self.send(404)

    def do_PROPFIND(self):
        dav_user, rel = self.parse_dav()
        if dav_user is None:
            return self.send(404)
        user = self.auth_user()
        if not user:
            return
        if user != dav_user:
            return self.send(403)
        p = resolve_user_path(user, rel)
        if not os.path.isdir(p):
            return self.send(404)
        entries = [f"<d:response><d:href>/remote.php/dav/files/{user}/{rel.strip('/')}/{urllib.parse.quote(name)}</d:href></d:response>" for name in os.listdir(p)]
        xml = '<?xml version="1.0"?><d:multistatus xmlns:d="DAV:">' + "".join(entries) + "</d:multistatus>"
        self.send(207, xml.encode(), "application/xml")

    def do_MKCOL(self):
        dav_user, rel = self.parse_dav()
        if dav_user is None:
            return self.send(404)
        user = self.auth_user()
        if not user:
            return
        if user != dav_user:
            return self.send(403)
        p = resolve_user_path(user, rel)
        if os.path.exists(p):
            return self.send(405)
        os.makedirs(p, exist_ok=True)
        self.send(201)

    def do_PUT(self):
        dav_user, rel = self.parse_dav()
        if dav_user is None:
            return self.send(404)
        user = self.auth_user()
        if not user:
            return
        if user != dav_user:
            return self.send(403)
        b = self.rfile.read(int(self.headers.get("Content-Length") or 0))
        p = resolve_user_path(user, rel)
        if not os.path.isdir(os.path.dirname(p)):
            return self.send(409)
        cur = open(p, "rb").read() if os.path.isfile(p) else None
        im, inm = self.headers.get("If-Match"), self.headers.get("If-None-Match")
        if (im and (cur is None or etag(cur) != im)) or (inm == "*" and cur is not None):
            log(f"PUT ditolak 412 (If-Match={im}, If-None-Match={inm})")
            return self.send(412)
        open(p, "wb").write(b)
        log(f"PUT {user}/{rel} ({len(b)} B)")
        self.send(201 if cur is None else 204, headers={"ETag": etag(b)})

    def do_DELETE(self):
        u_path = urllib.parse.urlsplit(self.path).path
        if u_path == "/ocs/v2.php/core/apppassword":
            user = self.auth_user()
            if not user or self.headers.get("OCS-APIRequest") != "true":
                return self.send(401)
            state["revoked"].add(user)
            log(f"app password {user} dicabut")
            return self.send(200, b'{"ocs":{"meta":{"status":"ok"}}}', "application/json")
        prefix = "/ocs/v2.php/apps/files_sharing/api/v1/shares/"
        if u_path.startswith(prefix):
            user = self.auth_user()
            if not user:
                return
            sid = u_path[len(prefix):]
            sh = state["shares"].get(sid)
            if not sh or sh["uid_owner"] != user:
                return self.send(404, b'{"ocs":{"meta":{"statuscode":404}}}', "application/json")
            del state["shares"][sid]
            log(f"OCS share #{sid} dicabut oleh {user}")
            return self.send(200, b'{"ocs":{"meta":{"statuscode":200}}}', "application/json")
        dav_user, rel = self.parse_dav()
        if dav_user is not None:
            user = self.auth_user()
            if not user:
                return
            if user != dav_user:
                return self.send(403)
            p = resolve_user_path(user, rel)
            if os.path.isdir(p):
                shutil.rmtree(p, ignore_errors=True)
            elif os.path.isfile(p):
                os.remove(p)
            else:
                return self.send(404)
            return self.send(204)
        self.send(404)


ThreadingHTTPServer(("127.0.0.1", PORT), H).serve_forever()
