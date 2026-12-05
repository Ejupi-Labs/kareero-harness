"""Run two native application profiles against a separate, IPv4-loopback HTTP receiver."""
import argparse
import base64
import collections
import contextlib
import hashlib
import json
import os
import pathlib
import socket
import sqlite3
import subprocess
import tempfile
import threading
import uuid
import zipfile
from email import policy
from email.parser import BytesParser
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs

SOURCE = "https://boards.greenhouse.io/synthetic/jobs/42"
OFFER = "/v1/boards/synthetic/jobs/42"
SUBMIT = "/gmail/v1/users/me/messages/send"
FIRST = "campaign::tests::network_journey::submit"
COLD = "goal_agent::tests::network_mail_journey::cold"
CONTENT = ("<p>Weekly hours: 20 hours</p><h2>Requirements</h2><p>None</p>"
           "<h2>How to apply</h2><p>To apply, send your CV to hiring@example.invalid.</p>")
NAMES = ("synthetic.pdf", "letter.docx")


def require(ok, message):
    if not ok:
        raise ValueError(message)


def read(path):
    return json.loads(path.read_bytes())


def fixture_files(work):
    (work / NAMES[0]).write_bytes(b"%PDF-1.7\nSynthetic bakery applicant.\n%%EOF\n")
    with zipfile.ZipFile(work / NAMES[1], "x") as archive:
        archive.writestr("[Content_Types].xml", '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>')
        archive.writestr("word/document.xml", '<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>Synthetic letter</w:t></w:r></w:p></w:body></w:document>')


def delivery(work, payload):
    """Observe the native claim and unaltered packet at the actual HTTP receiving boundary."""
    job = read(work / "send-request.json")
    approved = read(work / "approved.json")
    reviewed = read(work / "review.json")
    require(reviewed["status"] == "review" and approved["status"] == "approved", "approval missing")
    require(job["mandateId"] == approved["mandateId"] and approved["reviewDigest"] == reviewed["reviewDigest"], "approval differs from review")
    require(reviewed["review"] == approved["review"], "review changed")
    db = (work / "app-profile" / "goal-agent.sqlite3").as_uri() + "?mode=ro"
    with contextlib.closing(sqlite3.connect(db, uri=True)) as conn:
        claims = conn.execute("SELECT attempt_id FROM delivery_claims WHERE goal_id=?", (job["goalId"],)).fetchall()
        app_state = json.loads(conn.execute("SELECT state FROM sessions WHERE goal_id=?", (job["goalId"],)).fetchone()[0])
    require(len(claims) == 1 and len(app_state["applications"]) == 1, "wrong number of claims")
    attempt = claims[0][0]
    app = app_state["applications"][0]
    require(app["status"] == "uncertain" and app["receipt"] is None and app["attemptId"] == attempt
            and app["id"] == approved["id"] and app["mandateId"] == approved["mandateId"]
            and app["review"] == approved["review"], "durable claim differs from individual approval")
    raw = base64.b64decode(payload["raw"] + "=" * (-len(payload["raw"]) % 4), altchars=b"-_", validate=True)
    msg = BytesParser(policy=policy.default).parsebytes(raw)
    require(msg.get_all("To") == ["hiring@example.invalid"] and not any(msg.get_all(k) for k in ("Cc", "Bcc")), "wrong addressee")
    require(msg["Message-ID"] == "<" + attempt + "@application.kareero.local>", "wrong message ID")
    review = app["review"]
    require(review["campaignMail"]["sourceUrl"] == SOURCE and review["recipient"] in review["campaignMail"]["excerpt"], "source missing")
    require(str(msg["Subject"]) == review["subject"] and msg.get_body(("plain",)).get_content().rstrip("\r\n") == review["body"], "text differs")
    attachments = list(msg.iter_attachments())
    require([part.get_filename() for part in attachments] == list(NAMES), "wrong attachment selection")
    require(len(review["attachments"]) == len(NAMES), "wrong attachment count in review")
    for filename, part, expected in zip(NAMES, attachments, review["attachments"]):
        data = part.get_payload(decode=True)
        require(data == (work / filename).read_bytes(), "attachment differs from original")
        require(expected == {"name": filename, "bytes": len(data), "sha256": hashlib.sha256(data).hexdigest()}, "attachment differs from review")
    reference = uuid.uuid4().hex
    with (work / "received.eml").open("xb") as file:
        file.write(raw)
        file.flush()
        os.fsync(file.fileno())
    return reference


class Receiver(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def serve(self):
        state = self.server
        path = self.path
        state.counts[(self.command, path)] += 1
        length = int(self.headers.get("Content-Length", 0))
        require(0 <= length <= 256 * 1024, "unbounded request")
        body = self.rfile.read(length)
        auth = self.headers.get("Authorization")
        if (self.command, path) == ("POST", "/v1/responses"):
            data = json.loads(body)
            require(auth == "Bearer synthetic-discovery-key" and data["model"] == "gpt-6.2-sol", "unexpected model or credential")
            require("part-time bakery" in json.dumps(data["input"]), "missing search criteria")
            title = "Synthetic bakery posting"
            output = [{"type":"web_search_call", "status":"completed", "action":{"type":"search","sources":[{"url":SOURCE}]}},
                      {"type":"message","role":"assistant","status":"completed","content":[{"type":"output_text","text":title,
                       "annotations":[{"type":"url_citation","url":SOURCE,"title":title,"start_index":0,"end_index":len(title)}]}]}]
            return {"status":"completed","error":None,"incomplete_details":None,"output":output,
                    "model":data["model"],"usage":{"input_tokens":20,"output_tokens":10,"total_tokens":30}}
        if (self.command, path) == ("GET", OFFER):
            require(auth is None, "credential on public posting")
            return {"title":"Synthetic bakery posting", "id":42, "content":CONTENT, "absolute_url":SOURCE}
        if (self.command, path) == ("POST", "/token"):
            require(parse_qs(body.decode()) == {"refresh_token":["synthetic-refresh"],"client_id":["synthetic.apps.googleusercontent.com"],"grant_type":["refresh_token"]}, "unexpected token request")
            return {"access_token":"synthetic-access"}
        require(auth == "Bearer synthetic-access","missing synthetic sender credential")
        if (self.command, path) == ("GET", "/userinfo"):
            return {"sub":"synthetic-subject","email":"sender@example.invalid","email_verified":True}
        if (self.command, path) == ("POST", SUBMIT):
            state.provider_ref = delivery(state.work, json.loads(body))
            if state.lost:
                self.connection.shutdown(socket.SHUT_RDWR)
                return None
            return {"id":state.provider_ref}
        raise ValueError("unexpected route")

    def handle_request(self):
        try:
            response = self.serve()
        except Exception as error:
            self.server.errors.append(str(error))
            self.send_error(400)
            return
        if response is not None:
            data = json.dumps(response).encode()
            self.send_response(200)
            self.send_header("Content-Type","application/json")
            self.send_header("Content-Length",str(len(data)))
            self.end_headers()
            self.wfile.write(data)

    do_GET = handle_request
    do_POST = handle_request


def native(binary, name, env):
    completed = subprocess.run([binary, "--ignored", "--exact", name, "--test-threads=1", "--nocapture"],
                               env=env, capture_output=True, text=True, timeout=100)
    if completed.returncode or "1 passed; 0 failed" not in completed.stdout:
        raise RuntimeError(f"{name} failed\n{completed.stdout[-2800:]}\n{completed.stderr[-2800:]}")


def run(binary, lost):
    with tempfile.TemporaryDirectory(prefix="kareero-network-") as directory, ThreadingHTTPServer(("127.0.0.1",0),Receiver) as server:
        work = pathlib.Path(directory).resolve()
        fixture_files(work)
        server.work, server.lost = work, lost
        server.errors, server.counts, server.provider_ref = [], collections.Counter(), None
        thread = threading.Thread(target=server.serve_forever)
        thread.start()
        env = os.environ | {"KAREERO_QA_NETWORK_PORT":str(server.server_port),"KAREERO_QA_NETWORK_WORK":str(work),
                            "KAREERO_QA_NETWORK_MODE":"lost" if lost else "accepted"}
        try:
            try:
                native(binary, FIRST, env)
            finally:
                require(not server.errors, str(server.errors))
            expected = {("POST","/v1/responses"):1, ("GET",OFFER):1, ("POST","/token"):2,
                        ("GET","/userinfo"):2, ("POST",SUBMIT):1}
            require(server.counts == expected, "wrong network counts " + str(server.counts))
            native(binary, COLD, env)
            require(server.counts == expected, "cold read created traffic")
        finally:
            server.shutdown()
            thread.join()
        accepted, cold = read(work/"terminal.json"), read(work/"cold.json")
        require(accepted == cold, "cold attempt or receipt changed")
        require(bool(server.provider_ref) and (work/"received.eml").stat().st_size > 0, "missing external receipt")
        if lost:
            require(cold["status"] == "uncertain" and cold["receipt"] is None, "unacknowledged receipt became confirmed")
        else:
            require(cold["status"] == "sent" and cold["receipt"]["providerRef"] == server.provider_ref, "provider reference differs")
        print(("lost response" if lost else "accepted") + ": observed one POST, exact packet, persisted attempt and zero replay traffic")
        return {"result":cold["status"],"attemptId":cold["attemptId"],"providerRefAtReceiver":server.provider_ref,
                "providerRefOnColdRead":None if lost else cold["receipt"]["providerRef"],
                "requestCounts":{method+" "+path:count for (method,path),count in sorted(server.counts.items())},
                "receivedMimeSha256":hashlib.sha256((work/"received.eml").read_bytes()).hexdigest(),
                "deliveredAttachments":cold["review"]["attachments"],"coldRequestCount":0}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True, type=pathlib.Path, help="exact kareero_lib test executable")
    parser.add_argument("--evidence",type=pathlib.Path,help="new local file for the synthetic receipt and request counts")
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    require(args.evidence is None or not args.evidence.exists(),"evidence file already exists")
    results = [run(binary, lost_response) for lost_response in (False, True)]
    if args.evidence:
        with binary.open("rb") as file:
            binary_digest = hashlib.file_digest(file,"sha256").hexdigest()
        with args.evidence.open("x", encoding="utf-8") as file:
            json.dump({"binarySha256":binary_digest,"profiles":results},file,indent=2)
