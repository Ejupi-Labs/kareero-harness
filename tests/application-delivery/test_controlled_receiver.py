"""Behavioral checks for the separate synthetic portal process."""
from contextlib import closing
import base64
import hashlib
import http.client
import json
import os
from pathlib import Path
import shutil
import socket
import sqlite3
import ssl
import subprocess
import sys
import tempfile
import unittest
import uuid

TOOLS = Path(__file__).resolve().parents[2] / "tools"
sys.path.insert(0, str(TOOLS))
import controlled_application_portal as portal


class ApplicationDelivery(unittest.TestCase):
    def setUp(self):
        self.work = tempfile.TemporaryDirectory()
        self.addCleanup(self.work.cleanup)
        home = Path(self.work.name)
        self.state = home / "receiver"
        profile = home / "profile"
        profile.mkdir()
        openssl = shutil.which("openssl") or (Path(os.environ.get("ProgramFiles", "")) / "Git/usr/bin/openssl.exe")
        if not Path(openssl).is_file():
            self.skipTest("local TLS fixture requires OpenSSL")
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            self.port = sock.getsockname()[1]
        subprocess.run([sys.executable, "-B", str(TOOLS / "controlled_application_portal.py"), "pair",
                        "--state", str(self.state), "--profile", str(profile), "--openssl", str(openssl),
                        "--port", str(self.port)], check=True, capture_output=True, timeout=40)
        self.pairing = json.loads((profile / portal.PAIRING_NAME).read_text(encoding="utf-8"))
        self.tls = ssl.create_default_context(cadata=self.pairing["certificate"])
        self.server = None
        self.addCleanup(self.stop)
        self.start()

    def start(self, drop_reply=False):
        command = ([sys.executable, "-B", __file__, "--drop-test-reply", str(self.state)] if drop_reply else
                   [sys.executable, "-B", str(TOOLS / "controlled_application_portal.py"), "serve", "--state", str(self.state)])
        self.server = subprocess.Popen(command, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                       text=True, encoding="utf-8")
        self.request("GET", "/applications/" + str(uuid.uuid4()), wait_for_start=True)

    def stop(self):
        if self.server:
            self.server.terminate()
            self.server.communicate(timeout=10)
            self.server = None

    def request(self, method, path, body=None, wait_for_start=False, auth=True):
        import time
        deadline = time.monotonic() + 10
        while True:
            conn = http.client.HTTPSConnection("127.0.0.1", self.port, context=self.tls, timeout=4)
            try:
                headers = {"Authorization": "Bearer " + self.pairing["token"]} if auth else {}
                conn.request(method, path, None if body is None else portal.encoded(body), headers)
                reply = conn.getresponse()
                return reply.status, json.loads(reply.read(8192))
            except ConnectionRefusedError:
                if not wait_for_start or time.monotonic() >= deadline:
                    raise
                time.sleep(0.05)
            finally:
                conn.close()

    def envelope(self):
        files = []
        for name in portal.DOCUMENT_NAMES:
            data = ("Approved synthetic document " + name).encode()
            files.append({"filename": name, "sha256": hashlib.sha256(data).hexdigest(),
                          "content": base64.b64encode(data).decode()})
        payload = portal.encoded({"destinationId": self.pairing["destinationId"],
                                  "form": {"name": "Example Applicant", "replyAddress": "demo@example.invalid", "message": ""},
                                  "documents": files})
        return {"generation": 0, "attemptId": str(uuid.uuid4()), "previewId": str(uuid.uuid4()),
                "payloadSha256": hashlib.sha256(payload).hexdigest(), "payload": base64.b64encode(payload).decode()}

    def test_exact_delivery_survives_receiver_restart_and_duplicate_approval(self):
        item = self.envelope()
        status_path = "/applications/" + item["attemptId"]
        self.assertEqual(self.request("GET", status_path)[1]["state"], "unconfirmed")
        self.assertEqual(self.request("POST", "/applications", item, auth=False)[0], 403)
        self.assertEqual(self.request("POST", "/applications", {**item, "payloadSha256": "0"*64})[0], 400)
        status, receipt = self.request("POST", "/applications", item)
        self.assertEqual((status, receipt["state"], receipt["payloadSha256"]), (200, "received", item["payloadSha256"]))
        self.stop()
        self.start()
        self.assertEqual(self.request("GET", status_path), (200, receipt))
        self.assertEqual(self.request("POST", "/applications", item), (200, receipt))
        self.assertEqual(self.request("POST", "/applications", {**item, "previewId": str(uuid.uuid4())})[0], 409)
        with closing(sqlite3.connect(self.state / "applications.sqlite3")) as db:
            rows = db.execute("SELECT payload FROM received").fetchall()
        self.assertEqual(rows, [(base64.b64decode(item["payload"]),)])

    def test_confirmed_barrier_refuses_late_delivery_and_accepts_one_reapproved_generation(self):
        item = self.envelope()
        path = "/applications/" + item["attemptId"] + "/fence"
        barrier = {key: item[key] for key in ("previewId","payloadSha256","generation")}
        status, fence = self.request("POST", path, barrier)
        self.assertEqual((status, fence["state"], fence["generation"]), (200, "fenced", 1))
        self.assertEqual(self.request("POST", path, barrier), (200, fence))
        self.stop()
        self.start()
        self.assertEqual(self.request("POST", "/applications", item)[0], 409)
        retry = {**item, "generation": 1}
        status, receipt = self.request("POST", "/applications", retry)
        self.assertEqual((status, receipt["state"]), (200, "received"))
        self.assertEqual(self.request("POST", path, barrier), (status, receipt))
        self.assertEqual(self.request("POST", "/applications", retry), (status, receipt))

    @unittest.skipUnless(os.environ.get("KAREERO_TEST_PACKET_BINARY"), "requires the built native library test executable")
    def test_native_approved_packet_matches_receiver_documents_and_receipt(self):
        self.check_packet(False)

    @unittest.skipUnless(os.environ.get("KAREERO_TEST_PACKET_BINARY"), "requires the built native library test executable")
    def test_new_native_process_recovers_receipt_after_committed_response_is_lost(self):
        self.stop()
        self.start(drop_reply=True)
        self.check_packet(True)

    def check_packet(self, drop_reply):
        import io
        import zipfile
        from xml.etree import ElementTree
        home = Path(self.work.name)
        result = home / "application-result.json"
        env = dict(os.environ, KAREERO_TEST_PORTAL_PAIRING=str(home / "profile" / portal.PAIRING_NAME),
                   KAREERO_TEST_PORTAL_RESULT=str(result))
        env.pop("KAREERO_TEST_LOST_RECEIPT", None)
        if drop_reply:
            env["KAREERO_TEST_LOST_RECEIPT"] = "1"
        binary = Path(os.environ["KAREERO_TEST_PACKET_BINARY"]).resolve(strict=True)
        run = subprocess.run([str(binary), "deliver_saved_word_packet_to_paired_receiver", "--ignored"],
                             env=env, capture_output=True, timeout=90, text=True)
        self.assertEqual(run.returncode, 0, run.stdout + run.stderr)
        self.assertIn("1 passed", run.stdout)
        expected = json.loads(result.read_text(encoding="utf-8"))
        summary = expected["summary"]
        self.stop()
        self.start()
        self.assertEqual(summary["state"], "unconfirmed" if drop_reply else "sent")
        if drop_reply:
            self.assertIsNone(summary["receipt"])
        profile_root = home / "profile"
        persisted = (profile_root / expected["profile"]).resolve(strict=True)
        self.assertEqual(persisted.parent, profile_root.resolve(strict=True))
        cold_path = home / "cold-receipt.json"
        cold = subprocess.run([str(binary), "check_saved_word_delivery_after_restart", "--ignored"],
                              env=dict(env, KAREERO_TEST_REOPEN_PROFILE=str(persisted),
                                       KAREERO_TEST_ORIGINAL_ATTEMPT=summary["attemptId"],
                                       KAREERO_TEST_ORIGINAL_PREVIEW=summary["previewId"],
                                       KAREERO_TEST_COLD_RECEIPT=str(cold_path)), capture_output=True, timeout=30, text=True)
        self.assertEqual(cold.returncode, 0, cold.stdout + cold.stderr)
        self.assertIn("1 passed", cold.stdout)
        saved_receipt = json.loads(cold_path.read_text(encoding="utf-8"))
        self.assertEqual(self.request("GET", "/applications/" + summary["attemptId"]), (200, saved_receipt))
        if not drop_reply:
            self.assertEqual(saved_receipt, summary["receipt"])
        with closing(sqlite3.connect(self.state / "applications.sqlite3")) as db:
            rows = db.execute("SELECT digest,payload FROM received").fetchall()
        self.assertEqual(len(rows), 1)
        digest, raw = rows[0]
        self.assertEqual(digest, hashlib.sha256(raw).hexdigest())
        self.assertEqual(digest, summary["payloadSha256"])
        data = json.loads(raw)
        self.assertEqual(data["form"]["replyAddress"], "alex@example.invalid")
        self.assertEqual(data["destinationId"], summary["destinationId"])
        self.assertEqual(len(data["documents"]), 2)
        word = {"w":"http://schemas.openxmlformats.org/wordprocessingml/2006/main"}
        for incoming, approved in zip(data["documents"], expected["documents"], strict=True):
            self.assertEqual(incoming["filename"], approved["filename"])
            content = base64.b64decode(incoming["content"], validate=True)
            self.assertEqual(hashlib.sha256(content).hexdigest(), approved["sha256"])
            with zipfile.ZipFile(io.BytesIO(content)) as archive:
                xml = ElementTree.fromstring(archive.read("word/document.xml"))
            paragraphs = ["".join(t.text or "" for t in p.findall(".//w:t", word))
                          for p in xml.findall(".//w:body/w:p", word)]
            self.assertEqual(paragraphs, approved["paragraphs"])
            self.assertFalse(any("Private field notebook" in p for p in paragraphs))


class DropCommittedResponse(portal.Handler):
    def send_response(self, code, message=None):
        if self.command == "POST" and self.path == "/applications" and code == 200:
            # Handler has already durably accepted the request. Close before the first response byte.
            self.connection.shutdown(socket.SHUT_RDWR)
            raise ConnectionAbortedError("Withheld the committed receipt for this test")
        return super().send_response(code, message)


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] == "--drop-test-reply":
        portal.Handler = DropCommittedResponse
        portal.serve(Path(sys.argv[2]))
    else:
        unittest.main()
