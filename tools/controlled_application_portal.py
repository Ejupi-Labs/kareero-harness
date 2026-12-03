"""Dedicated loopback receiver for explicitly reviewed synthetic applications."""

import argparse
import base64
import hashlib
import hmac
import json
import os
from pathlib import Path
import secrets
import shutil
import sqlite3
import ssl
import subprocess
import sys
import uuid
from contextlib import closing
from datetime import datetime, timezone
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

PAIRING_NAME = "controlled-portal.json"
MAX_BODY = 8 * 1024 * 1024
DOCUMENT_NAMES = ("CV.docx", "Cover letter.docx")


def encoded(data):
    return json.dumps(data, ensure_ascii=False, separators=(",", ":")).encode("utf-8")


def read_object(raw):
    def unique(pairs):
        obj = {}
        for key, value in pairs:
            if key in obj:
                raise ValueError("duplicate key")
            obj[key] = value
        return obj
    obj = json.loads(raw.decode("utf-8"), object_pairs_hook=unique)
    if not isinstance(obj, dict):
        raise ValueError("object required")
    return obj


def exact_keys(obj, names):
    return isinstance(obj, dict) and obj.keys() == set(names)


def uuid4(value):
    if not isinstance(value, str) or len(value) != 36:
        return False
    try:
        parsed = uuid.UUID(value)
        return parsed.version == 4 and str(parsed) == value
    except ValueError:
        return False


def checked_payload(request, destination_id):
    keys = ("attemptId", "previewId", "payloadSha256", "payload", "generation")
    if not exact_keys(request, keys) or not all(uuid4(request[k]) for k in keys[:2]):
        raise ValueError("invalid application")
    if type(request["generation"]) is not int or not 0 <= request["generation"] <= 1_000_000:
        raise ValueError("invalid generation")
    raw = base64.b64decode(request["payload"], validate=True)
    if not hmac.compare_digest(hashlib.sha256(raw).hexdigest(), request["payloadSha256"]):
        raise ValueError("digest mismatch")
    payload = read_object(raw)
    if not exact_keys(payload, ("destinationId", "form", "documents")) or payload["destinationId"] != destination_id:
        raise ValueError("unrecognized destination")
    form = payload["form"]
    if not exact_keys(form, ("name", "replyAddress", "message")):
        raise ValueError("unrecognized form")
    for field, limit in (("name", 160), ("replyAddress", 320), ("message", 4000)):
        v = form[field]
        if not isinstance(v, str) or len(v) > limit or "\0" in v:
            raise ValueError("invalid form")
    docs = payload["documents"]
    if not isinstance(docs, list) or len(docs) != 2:
        raise ValueError("two documents required")
    for doc, expected in zip(docs, DOCUMENT_NAMES):
        if not exact_keys(doc, ("filename", "sha256", "content")) or doc["filename"] != expected:
            raise ValueError("unexpected document")
        content = base64.b64decode(doc["content"], validate=True)
        if not content or not hmac.compare_digest(hashlib.sha256(content).hexdigest(), doc["sha256"]):
            raise ValueError("invalid document")
    return raw


class ControlledReceiver:
    def __init__(self, state):
        self.state = Path(state)
        self.settings = read_object((self.state / "receiver.json").read_bytes())
        self.db_path = self.state / "applications.sqlite3"
        self.checkpoints = None
        if self.settings["requireCheckpoint"]:
            from controlled_portal_checkpoints import initialize_portal, handle_portal
            self.checkpoints = handle_portal
        with closing(sqlite3.connect(self.db_path)) as db:
            db.execute("""CREATE TABLE IF NOT EXISTS received(
                attempt TEXT PRIMARY KEY, preview TEXT NOT NULL, digest TEXT NOT NULL,
                receipt TEXT NOT NULL UNIQUE, received_at TEXT NOT NULL, payload BLOB NOT NULL)""")
            db.execute("""CREATE TABLE IF NOT EXISTS fences(
                attempt TEXT PRIMARY KEY, preview TEXT NOT NULL, digest TEXT NOT NULL, generation INTEGER NOT NULL)""")
            if self.checkpoints:
                initialize_portal(db)
            db.commit()

    def status(self, attempt):
        if not uuid4(attempt):
            return 404, {"state": "unavailable"}
        with closing(sqlite3.connect(self.db_path)) as db:
            row = db.execute("SELECT preview,digest,receipt,received_at FROM received WHERE attempt=?", (attempt,)).fetchone()
        if row is None:
            return 200, {"state": "unconfirmed", "attemptId": attempt, "destinationId": self.settings["destinationId"]}
        return 200, {"state": "received", "attemptId": attempt, "previewId": row[0],
                     "payloadSha256": row[1], "receiptId": row[2], "receivedAt": row[3],
                     "destinationId": self.settings["destinationId"]}

    def accept(self, request):
        raw = checked_payload(request, self.settings["destinationId"])
        attempt, preview, digest = (request[key] for key in ("attemptId", "previewId", "payloadSha256"))
        with closing(sqlite3.connect(self.db_path, timeout=1)) as db:
            db.execute("BEGIN IMMEDIATE")
            prior = db.execute("SELECT preview,digest FROM received WHERE attempt=?", (attempt,)).fetchone()
            if prior and prior != (preview, digest):
                return 409, {"state": "conflict"}
            if not prior:
                fence = db.execute("SELECT preview,digest,generation FROM fences WHERE attempt=?", (attempt,)).fetchone()
                if (fence and fence != (preview, digest, request["generation"])) or (not fence and request["generation"] != 0):
                    return 409, {"state": "fenced"}
                if self.checkpoints:
                    response = self.checkpoints(db, "GET", f"/attempts/{attempt}/portal/status", {})
                    if not response or response[0] != 200:
                        return 409, {"state": "checkpointRequired"}
                    checkpoint = response[1]
                    if (checkpoint.get("state"), checkpoint.get("attemptId"), checkpoint.get("previewId"),
                            checkpoint.get("payloadSha256")) != ("ready", attempt, preview, digest):
                        return 409, {"state": "checkpointRequired"}
                db.execute("INSERT INTO received VALUES(?,?,?,?,?,?)",
                           (attempt, preview, digest, str(uuid.uuid4()), datetime.now(timezone.utc).isoformat(), raw))
            db.commit()
        return self.status(attempt)

    def fence(self, attempt, request):
        if not exact_keys(request, ("previewId","payloadSha256","generation")) or not uuid4(attempt) or not uuid4(request["previewId"]):
            raise ValueError("invalid fence")
        preview, digest, generation = request["previewId"], request["payloadSha256"], request["generation"]
        if not isinstance(digest, str) or len(digest) != 64 or any(c not in "0123456789abcdef" for c in digest):
            raise ValueError("invalid digest")
        if type(generation) is not int or not 0 <= generation < 1_000_000:
            raise ValueError("invalid generation")
        with closing(sqlite3.connect(self.db_path, timeout=1)) as db:
            db.execute("BEGIN IMMEDIATE")
            prior = db.execute("SELECT preview,digest FROM received WHERE attempt=?", (attempt,)).fetchone()
            if prior:
                if prior != (preview, digest):
                    return 409, {"state": "conflict"}
                return self.status(attempt)
            row = db.execute("SELECT preview,digest,generation FROM fences WHERE attempt=?", (attempt,)).fetchone()
            if not row and generation == 0:
                db.execute("INSERT INTO fences VALUES(?,?,?,1)", (attempt, preview, digest))
            elif row == (preview, digest, generation):
                db.execute("UPDATE fences SET generation=generation+1 WHERE attempt=?", (attempt,))
            elif row != (preview, digest, generation+1):
                return 409, {"state": "conflict"}
            db.commit()
        return 200, {"state":"fenced", "attemptId":attempt, "previewId":preview, "payloadSha256":digest,
                     "destinationId":self.settings["destinationId"], "generation":generation+1}

    def route(self, method, path, body):
        if method == "POST" and path.startswith("/applications/") and path.endswith("/fence"):
            return self.fence(path[len("/applications/"):-len("/fence")], body)
        if method == "POST" and path == "/applications":
            return self.accept(body)
        if method == "GET" and path.startswith("/applications/"):
            return self.status(path.removeprefix("/applications/"))
        if self.checkpoints and path.startswith("/attempts/"):
            with closing(sqlite3.connect(self.db_path, timeout=1)) as db:
                result = self.checkpoints(db, method, path, body)
                db.commit()
                if result:
                    return result
        return 404, {"state": "unavailable"}


class Handler(BaseHTTPRequestHandler):
    def log_message(self, fmt, *args):
        pass

    def setup(self):
        super().setup()
        self.connection.settimeout(8)

    def handle_action(self):
        receiver = self.server.receiver
        try:
            if self.headers.get("Origin") is not None or not hmac.compare_digest(
                    self.headers.get("Authorization", ""), "Bearer " + receiver.settings["token"]):
                status, result = 403, {"state": "unavailable"}
            elif self.headers.get("Transfer-Encoding") or len(self.headers.get_all("Content-Length", [])) > 1:
                status, result = 400, {"state": "invalid"}
            else:
                size = int(self.headers.get("Content-Length", 0))
                if not 0 <= size <= MAX_BODY:
                    raise ValueError("size")
                if self.command == "GET" and size != 0:
                    raise ValueError("unexpected body")
                body = read_object(self.rfile.read(size)) if size else {}
                status, result = receiver.route(self.command, self.path, body)
        except (ValueError, KeyError, TypeError, UnicodeError, RecursionError):
            status, result = 400, {"state": "invalid"}
        except (sqlite3.Error, OSError):
            status, result = 503, {"state": "unavailable"}
        output = encoded(result)
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(output)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(output)

    do_GET = handle_action
    do_POST = handle_action
    do_PUT = handle_action


def exclusive(path, data):
    with open(path, "xb", opener=lambda name, flags: os.open(name, flags, 0o600)) as stream:
        stream.write(data)


def setup(args):
    state = args.state
    pairing_file = args.profile / PAIRING_NAME
    if not args.profile.is_dir() or pairing_file.exists():
        raise ValueError("a profile with no previous pairing is required")
    state.mkdir(mode=0o700, parents=False, exist_ok=False)
    openssl = args.openssl or shutil.which("openssl")
    if not openssl:
        raise ValueError("OpenSSL is required for pairing")
    subprocess.run([openssl, "req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "30",
                    "-subj", "/CN=Kareero controlled test portal", "-addext", "subjectAltName=IP:127.0.0.1",
                    "-addext", "extendedKeyUsage=serverAuth", "-keyout", str(state / "private.pem"),
                    "-out", str(state / "certificate.pem")], check=True, timeout=30, stdout=subprocess.DEVNULL,
                   stderr=subprocess.DEVNULL)
    if not 1024 <= args.port <= 65535:
        raise ValueError("invalid local port")
    config = {"version": 1, "destinationId": str(uuid.uuid4()), "token": secrets.token_hex(32),
              "port": args.port, "certificate": (state / "certificate.pem").read_text("ascii"),
              "requireCheckpoint": args.require_checkpoint}
    exclusive(state / "receiver.json", encoded(config))
    exclusive(pairing_file, encoded(config))
    print("Paired this profile with the controlled test portal.")


def serve(state):
    receiver = ControlledReceiver(state)
    tls = ssl.SSLContext(ssl.PROTOCOL_TLS_SERVER)
    tls.minimum_version = ssl.TLSVersion.TLSv1_2
    tls.load_cert_chain(state / "certificate.pem", state / "private.pem")
    with ThreadingHTTPServer(("127.0.0.1", receiver.settings["port"]), Handler) as server:
        server.receiver = receiver
        server.socket = tls.wrap_socket(server.socket, server_side=True)
        print("Controlled test portal ready", flush=True)
        server.serve_forever()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest="action", required=True)
    init = sub.add_parser("pair", help="pair one owned test profile with a new receiver")
    init.add_argument("--state", type=Path, required=True)
    init.add_argument("--profile", type=Path, required=True)
    init.add_argument("--openssl")
    init.add_argument("--port", type=int, default=18761)
    init.add_argument("--require-checkpoint", action="store_true")
    sub.add_parser("serve").add_argument("--state", type=Path, required=True)
    args = parser.parse_args()
    if args.action == "pair":
        setup(args)
    else:
        serve(args.state)


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, sqlite3.Error, subprocess.SubprocessError) as error:
        sys.exit("Controlled portal unavailable (" + type(error).__name__ + ")")
