"""Run accepted and lost-response application journeys against an independent IPv4-loopback receiver."""
import argparse
import base64
import collections
import contextlib
import hashlib
import json
import os
import pathlib
import shutil
import socket
import sqlite3
import subprocess
import sys
import tempfile
import threading
import time
import uuid
from email import policy
from email.parser import BytesParser
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs

from installed_documents import NAMES, create_originals

AFTER_MESSAGE_CONTROLS = ("message-before-pause", "message-before-revoke", "message-before-generation")
BEFORE_MESSAGE_CONTROLS = ("pause-first", "resume-before-message", "revoke-first", "generation-first")

SOURCE = "https://boards.greenhouse.io/synthetic/jobs/42"
OFFER = "/v1/boards/synthetic/jobs/42"
SUBMIT = "/gmail/v1/users/me/messages/send"
FIRST = "campaign::tests::network_journey::submit"
COLD = "goal_agent::tests::network_mail_journey::cold"
CONTENT = ("<p>Weekly hours: 20 hours</p><h2>Requirements</h2><p>None</p>"
           "<h2>How to apply</h2><p>To apply, send your CV to hiring@example.invalid.</p>")
NARROW_RECIPIENT = "hiring@example.invalid"
FUTURE_RECIPIENT = "recruiting@breadworks.example.invalid"
PORTRAIT_RECIPIENT = "portraits@breadworks.example.invalid"
PORTRAIT_HOURS = "Weekly hours: 20 hours (include a recent portrait with your CV)"


def fixture_ids(delegated, future):
    if future:
        return ("40", "41", "44", "45", "46", "47", "43")
    return ("40", "41", "43") if delegated else ("42",)


def board(posting, future):
    return "breadworks" if future and posting == "43" else "synthetic"


def require(ok, message):
    if not ok:
        raise ValueError(message)


def read(path):
    return json.loads(path.read_bytes())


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
    review = app["review"]
    require(review["campaignMail"]["sourceUrl"] == SOURCE and review["recipient"] == NARROW_RECIPIENT and review["recipient"] in review["campaignMail"]["excerpt"], "source missing")
    return receive_message(work, payload, attempt, review, NAMES)


def receive_message(work, payload, attempt, review, names):
    raw = base64.b64decode(payload["raw"] + "=" * (-len(payload["raw"]) % 4), altchars=b"-_", validate=True)
    msg = BytesParser(policy=policy.default).parsebytes(raw)
    require(msg.get_all("From") == ["sender@example.invalid"], "wrong authenticated sender in MIME")
    dates = msg.get_all("Date", [])
    require(len(dates) == 1 and not dates[0].defects and dates[0].datetime is not None
            and dates[0].datetime.utcoffset() is not None, "missing or invalid origination date")
    require(msg.get_all("To") == [review["recipient"]]
            and not any(msg.get_all(k) for k in ("Cc", "Bcc")), "wrong addressee")
    require(msg["Message-ID"] == "<" + attempt + "@application.kareero.local>", "wrong message ID")
    require(str(msg["Subject"]) == review["subject"] and msg.get_body(("plain",)).get_content().rstrip("\r\n") == review["body"], "text differs")
    attachments = list(msg.iter_attachments())
    require([part.get_filename() for part in attachments] == list(names), "wrong attachment selection")
    require(len(review["attachments"]) == len(names), "wrong attachment count in review")
    for filename, part, expected in zip(names, attachments, review["attachments"]):
        data = part.get_payload(decode=True)
        require(data == (work / filename).read_bytes(), "attachment differs from original")
        require(expected == {"name": filename, "bytes": len(data), "sha256": hashlib.sha256(data).hexdigest()}, "attachment differs from review")
    reference = uuid.uuid4().hex
    with (work / "received.eml").open("xb") as file:
        file.write(raw)
        file.flush()
        os.fsync(file.fileno())
    return reference


def profile_db(work, name):
    return contextlib.closing(sqlite3.connect((work / "app-profile" / name).as_uri() + "?mode=ro", uri=True))


def discovered_assessments(work, campaign):
    with profile_db(work, "campaigns.sqlite3") as db:
        assessments = [json.loads(row[0])["assessment"] for row in db.execute(
            "SELECT receipt FROM requests WHERE json_extract(receipt,'$.kind')='vacancy_assessment'")]
        rows = db.execute("SELECT id,evidence FROM attempts WHERE campaign=? AND status='completed'", (campaign,)).fetchall()
    require(len(rows) == 1 and assessments, "missing discovery or native assessments")
    saved_postings = json.loads(rows[0][1])["postings"]
    postings = {row["id"]: row for row in saved_postings}
    by_post = {postings[a["binding"]["verificationId"]]["observation"]["identity"]["postingId"]: a for a in assessments}
    require(len(saved_postings) == len(postings) == len(assessments) == len(by_post) and
            {a["binding"]["verificationId"] for a in assessments} == set(postings),
            "expected one source receipt and one assessment per distinct posting")
    return rows[0][0], postings, by_post


def delegated_delivery(work, payload, future=False):
    scope = read(work / "delegation.json")
    goal, campaign = scope["goalId"], scope["campaignId"]
    grant = scope["grant"]["mandate"]["id"]
    with profile_db(work, "goal-agent.sqlite3") as db:
        records = db.execute("SELECT id,mandate,record FROM gmail_mandate_attempts").fetchall()
        current = json.loads(db.execute("SELECT record FROM gmail_mandates WHERE id=? AND goal=? AND campaign=?",
                                        (grant, goal, campaign)).fetchone()[0])
        shared = db.execute("SELECT attempt,goal,channel,settled FROM submission_sources").fetchall()
        approvals = db.execute("SELECT json_extract(receipt,'$.status') FROM gmail_mandate_requests ORDER BY rowid").fetchall()
        personal = db.execute("SELECT state FROM sessions WHERE goal_id=?", (goal,)).fetchall()
    require(approvals == [("review",), ("authorized",)] and all(not json.loads(row[0])["applications"] for row in personal),
            "expected one class approval and no individual applications")
    require(len(records) == 1 and records[0][1] == grant, "expected one delegated claim")
    attempt, receipt = records[0][0], json.loads(records[0][2])
    require(receipt["attemptId"] == attempt and receipt["status"] == "uncertain" and receipt["providerReference"] is None,
            "delegated claim was not durable before HTTP")
    require(shared == [(attempt, goal, "mail", 0)], "expected one unsettled shared claim")
    review = current["review"]
    draft = review["draft"]
    require(current["used"] == 1 and current["reviewDigest"] == scope["review"]["reviewDigest"]
            and review == scope["review"]["review"] and current["state"] == "active", "delegated approval changed")
    operation, postings, by_post = discovered_assessments(work, campaign)
    expected_ids = set(fixture_ids(True, future))
    require(set(by_post) == expected_ids and by_post["40"]["status"] != "eligible" and
            all(by_post[i]["status"] == "eligible" for i in expected_ids - {"40"}), "unexpected fit decisions")
    decision = by_post["43"]
    source = postings[receipt["verificationId"]]["observation"]
    recipient = FUTURE_RECIPIENT if future else NARROW_RECIPIENT
    tenant = board("43", future)
    official = f"https://boards.greenhouse.io/{tenant}/jobs/43"
    require(decision["assessmentId"] == receipt["assessmentId"] and decision["binding"]["operationId"] == operation
            and decision["binding"]["verificationId"] == receipt["verificationId"] and decision["binding"]["goalId"] == goal
            and source["identity"] == {"authority":"greenhouse","tenant":tenant,"postingId":"43"} and source["sourceUrl"] == official
            and source["applicationEmail"]["mailbox"] == recipient and source["textComplete"], "delivery not bound to accepted source")
    doc = draft["document"]
    require(doc["filename"] == "synthetic.pdf" and not draft.get("instructionAssessmentId"), "unexpected document or instruction")
    if future:
        require(draft["tenant"] == draft["mailbox"] == "" and draft["futureEmployers"] == {"domains":["breadworks.example.invalid"]},
                "expected future-domain approval without a named recipient")
        held = postings[by_post["41"]["binding"]["verificationId"]]["observation"]
        require(held["applicationEmail"]["mailbox"] == "recruiting@outsidescope.example.invalid", "missing out-of-domain case")
    else:
        require(draft["tenant"] == tenant and draft["mailbox"] == recipient and not draft.get("futureEmployers"),
                "unexpected single-employer scope")
    require(receipt["snapshot"] == {
        "title": source["title"], "officialIdentity": source["identity"],
        "organization": source.get("organization"), "recipient": recipient, "document": doc,
    }, "claimed publication or approved document differs from source")
    disclosed = dict(recipient=recipient, subject=draft["subject"], body=draft["body"],
                     attachments=[dict(name=doc["filename"],sha256=doc["contentDigest"],bytes=review["documentBytes"])])
    return receive_message(work, payload, attempt, disclosed, ("synthetic.pdf",))


def discovery_response(delegated, model, future=False):
    ids = fixture_ids(delegated, future)
    sites = [f"https://boards.greenhouse.io/{board(i, future)}/jobs/{i}" for i in ids]
    titles = [f"Synthetic bakery posting {i}" if delegated else "Synthetic bakery posting" for i in ids]
    return cited_discovery_response(sites, titles, model)


def cited_discovery_response(sites, titles, model):
    notes, pos = [], 0
    for url, title in zip(sites,titles):
        notes.append(dict(type="url_citation",url=url,title=title,start_index=pos,end_index=pos+len(title)))
        pos += len(title) + 1
    output = [{"type":"web_search_call","status":"completed","action":{"type":"search","sources":[{"url":u} for u in sites]}},
              {"type":"message","role":"assistant","status":"completed","content":[{"type":"output_text","text":"\n".join(titles),"annotations":notes}]}]
    return {"status":"completed","error":None,"incomplete_details":None,"output":output,"model":model,
            "usage":{"input_tokens":20,"output_tokens":10,"total_tokens":30}}


class Receiver(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def hold_for_native_control(self, phase):
        state = self.server
        scope = read(state.work / "delegation.json")
        mandate_id = scope["grant"]["mandate"]["id"]
        cutoff = scope["review"]["review"]["draft"]["expiresAt"]
        with profile_db(state.work, "goal-agent.sqlite3") as db:
            mandate = json.loads(db.execute("SELECT record FROM gmail_mandates WHERE id=?", (mandate_id,)).fetchone()[0])
            records = db.execute("SELECT record FROM gmail_mandate_attempts WHERE mandate=?", (mandate_id,)).fetchall()
            require(len(records) == 1 and mandate["state"] == "active" and mandate["revision"] == 1 and mandate["used"] == 1,
                    "receiver could not join the original admitted mandate")
            original = json.loads(records[0][0])
            reservation = db.execute("SELECT channel,settled FROM submission_sources WHERE attempt=? AND goal=?",
                                     (original["attemptId"], scope["goalId"])).fetchone()
            require(original["status"] == "uncertain" and reservation == ("mail", 0), "original attempt was not pending")
        held_at = time.time_ns()
        require(held_at < cutoff * 1_000_000_000, "receiver did not reach the control before cutoff")
        request = {"control": state.control, "phase": phase, "attemptId": original["attemptId"], "heldUnixNs": held_at}
        pending = state.work / "mail-control-request.tmp"
        pending.write_text(json.dumps(request), encoding="utf-8")
        pending.rename(state.work / "mail-control-request.json")
        receipt_path = state.work / "mail-control-receipt.json"
        limit = time.monotonic() + 8
        while not receipt_path.exists():
            require(time.monotonic() < limit, "native control receipt was not published")
            time.sleep(0.002)
        receipt = read(receipt_path)
        require(receipt["attemptId"] == request["attemptId"] and receipt["control"] == request["control"],
                "the request and committed control did not join")
        require(held_at <= receipt["observedUnixNs"] < cutoff * 1_000_000_000,
                "the competing authority did not commit while the original response was held")
        with profile_db(state.work, "goal-agent.sqlite3") as db:
            after = json.loads(db.execute("SELECT record FROM gmail_mandates WHERE id=?", (mandate_id,)).fetchone()[0])
            require(after["used"] == 1 and after["revision"] == receipt["mandateRevision"], "wrong authorized debit or control revision")
            expected = {"pause-first": "paused", "message-before-pause": "paused",
                        "revoke-first": "revoked", "message-before-revoke": "revoked"}
            require(after["state"] == expected.get(state.control, "active"), "wrong stored control state")
        if state.control in ("generation-first", "message-before-generation"):
            draft = scope["review"]["review"]["draft"]
            with profile_db(state.work, "provider-connections.sqlite3") as db:
                row = db.execute("SELECT active,generation FROM gmail_connections WHERE id=?", (draft["accountId"],)).fetchone()
                require(row and row[0] == 1 and row[1] != draft["accountGeneration"], "replacement generation was not committed")
        state.control_interval = {"request": request, "receipt": receipt, "cutoffUnixSeconds": cutoff}

    def serve(self):
        state = self.server
        delegated = getattr(state, "delegated", False)
        future = getattr(state, "future", False)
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
            if delegated:
                scope = read(state.work / "delegation.json")
                require(scope["review"]["status"] == "review" and scope["grant"]["status"] == "authorized", "scope not approved before discovery")
                with profile_db(state.work,"goal-agent.sqlite3") as db:
                    require(db.execute("SELECT count(*) FROM gmail_mandates WHERE id=?", (scope["grant"]["mandate"]["id"],)).fetchone() == (1,), "missing durable mandate")
            return discovery_response(delegated, data["model"], future)
        ids = fixture_ids(delegated, future)
        offers = {f"/v1/boards/{board(i, future)}/jobs/{i}":i for i in ids}
        if self.command == "GET" and path in offers:
            require(auth is None, "credential on public posting")
            i = offers[path]
            html = CONTENT
            if delegated:
                html = html.replace("send your CV","email your CV")
                if i == "40":
                    html = html.replace("20 hours","40 hours")
                if future:
                    email = "recruiting@outsidescope.example.invalid" if i == "41" else FUTURE_RECIPIENT
                    if i == "47":
                        email = PORTRAIT_RECIPIENT
                        html = html.replace("Weekly hours: 20 hours", PORTRAIT_HOURS)
                    html = html.replace(NARROW_RECIPIENT, email)
                    if i in ("44","45"):
                        tag = "del" if i == "44" else "s"
                        line = f"To apply, email your CV to {email}."
                        html = html.replace(f"<p>{line}</p>", f"<p><{tag}>{line}</{tag}></p>")
                    elif i == "46":
                        html = "<p>Include a recent photo with your CV.</p>" + html
                elif i == "41":
                    html += "<p>Please include a cover letter.</p>"
            return {"title":f"Synthetic bakery posting {i}" if delegated else "Synthetic bakery posting","id":int(i),"content":html,
                    "absolute_url":f"https://boards.greenhouse.io/{board(i, future)}/jobs/{i}"}
        if (self.command, path) == ("POST", "/token"):
            require(parse_qs(body.decode()) == {"refresh_token":["synthetic-refresh"],"client_id":["synthetic.apps.googleusercontent.com"],"grant_type":["refresh_token"]}, "unexpected token request")
            return {"access_token":"synthetic-access"}
        require(auth == "Bearer synthetic-access","missing synthetic sender credential")
        if (self.command, path) == ("GET", "/userinfo"):
            if state.admission_cut == "catalogue-replaced-during-preflight" and state.counts[("GET", "/userinfo")] == 1:
                catalog = state.work / "app-profile" / "provider-connections.sqlite3"
                original = state.work / "original-provider-catalogue"
                catalog.rename(original)
                shutil.copy2(original, catalog)
                same_bytes = original.read_bytes() == catalog.read_bytes()
                original_inode = original.stat().st_ino
                replacement_inode = catalog.stat().st_ino
                require(same_bytes and original_inode != replacement_inode, "catalogue substitution did not retain equal bytes on a distinct inode")
                state.catalogue_substitution = {"originalInode": original_inode, "replacementInode": replacement_inode,
                                                "equalBytes": same_bytes, "observedUnixNs": time.time_ns()}
            if state.expire and state.counts[("GET", "/userinfo")] == 2:
                scope = read(state.work / "delegation.json")
                cutoff = scope["review"]["review"]["draft"]["expiresAt"]
                arrival = time.time_ns()
                require(arrival < cutoff * 1_000_000_000, "final identity did not arrive before the immutable cutoff")
                state.identity_interval = {"cutoffUnixSeconds": cutoff, "arrivalUnixNs": arrival}
                time.sleep(max(0, cutoff + 0.075 - time.time()))
                state.identity_interval["replyReadyUnixNs"] = time.time_ns()
            if state.control in BEFORE_MESSAGE_CONTROLS and state.counts[("GET", "/userinfo")] == 2:
                self.hold_for_native_control("final_identity")
            return {"sub":"synthetic-subject","email":"sender@example.invalid","email_verified":True}
        if (self.command, path) == ("POST", SUBMIT):
            require(not state.expire, "a send reached the expired authority receiver")
            require(state.admission_cut is None, "a send reached the initial admission receiver")
            require(state.control is None or state.control in AFTER_MESSAGE_CONTROLS, "a send reached the control-first receiver")
            payload = json.loads(body)
            state.provider_ref = delegated_delivery(state.work, payload, future) if delegated else delivery(state.work, payload)
            if state.control in AFTER_MESSAGE_CONTROLS:
                self.hold_for_native_control("validated_complete_message")
            if state.lost:
                if state.control_interval:
                    state.control_interval["sameSocketCloseStartedUnixNs"] = time.time_ns()
                self.connection.shutdown(socket.SHUT_RDWR)
                if state.control_interval:
                    state.control_interval["sameSocketClosedUnixNs"] = time.time_ns()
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
            control_response = self.server.control_interval and (
                (self.path == "/userinfo" and self.server.control_interval["request"]["phase"] == "final_identity")
                or (self.path == SUBMIT and self.server.control_interval["request"]["phase"] == "validated_complete_message")
            )
            if control_response:
                self.server.control_interval["replyWriteStartedUnixNs"] = time.time_ns()
            self.send_response(200)
            self.send_header("Content-Type","application/json")
            self.send_header("Content-Length",str(len(data)))
            self.end_headers()
            self.wfile.write(data)
            if self.server.expire and self.path == "/userinfo" and self.server.identity_interval:
                self.server.identity_interval["replyWriteCompletedUnixNs"] = time.time_ns()
            if control_response:
                self.server.control_interval["replyWriteCompletedUnixNs"] = time.time_ns()

    do_GET = handle_request
    do_POST = handle_request


def native(binary, name, env):
    completed = subprocess.run([binary, "--ignored", "--exact", name, "--test-threads=1", "--nocapture"],
                               env=env, capture_output=True, text=True, timeout=100)
    if completed.returncode or "1 passed; 0 failed" not in completed.stdout:
        raise RuntimeError(f"{name} failed\n{completed.stdout[-2800:]}\n{completed.stderr[-2800:]}")


def configure_campaign_receiver(server, work, *, lost, delegated=False, future=False, expire=False, control=None, admission_cut=None):
    server.work, server.lost, server.delegated, server.future = work, lost, delegated, future
    server.expire, server.identity_interval = expire, None
    server.control, server.control_interval = control, None
    server.admission_cut, server.catalogue_substitution = admission_cut, None
    server.errors, server.counts, server.provider_ref = [], collections.Counter(), None


def ordinary_finite_receipt(work, server, cold, receiver_mode):
    require(cold["hold"] == {"status": "held", "reason": "mail_authority_unavailable"},
            "ordinary finite delivery did not fail closed before connector access")
    scope = read(work / "delegation.json")
    original = cold["stored"]
    mandate = original["mandate"]
    require(mandate["review"] == scope["review"]["review"] and mandate["id"] == scope["grant"]["mandate"]["id"]
            and mandate["status"] == "cannot_send" and mandate["used"] == 0 and mandate["attempts"] == [],
            "the ordinary finite mandate changed or charged an attempt")
    require(all(original[key] == 0 for key in ("attemptCount", "historyClaimCount", "deliveryClaimCount")),
            "the native cold read found a delivery claim")
    with profile_db(work, "goal-agent.sqlite3") as db:
        durable = json.loads(db.execute("SELECT record FROM gmail_mandates WHERE id=?", (mandate["id"],)).fetchone()[0])
        require(durable["state"] == "active" and durable["review"] == mandate["review"] and
                all(durable[key] == mandate[key] for key in ("revision", "used", "nextAt", "lastCheck")),
                "the stored mandate diverged from native readback")
        require(all(db.execute(f"SELECT count(*) FROM {table}").fetchone()[0] == 0
                    for table in ("gmail_mandate_attempts", "submission_sources", "delivery_claims")),
                "the independent cold read found a delivery claim")
    expected_files = {"campaigns.sqlite3", "career-documents.sqlite3",
                      "goal-agent.sqlite3", "provider-connections.sqlite3"}
    require(set(original["storeDigests"]) == expected_files and all(
        hashlib.sha256((work / "app-profile" / name).read_bytes()).hexdigest() == digest
        for name, digest in original["storeDigests"].items()), "original stored work changed across reopen")
    _, _, assessments = discovered_assessments(work, scope["campaignId"])
    require(set(assessments) == set(fixture_ids(True, False)) and assessments["40"]["status"] != "eligible" and
            all(assessments[posting]["status"] == "eligible" for posting in ("41", "43")),
            "the original fixed-employer shortlist was not established")
    require(server.provider_ref is None and not (work / "received.eml").exists(),
            "a held ordinary mandate reached the receiver")
    print(f"delegated / {receiver_mode}: mail authority unavailable, zero mail requests and unchanged cold readback")
    return {"journey": "delegated", "receiverMode": receiver_mode,
            "result": cold["hold"]["status"], "reason": cold["hold"]["reason"],
            "used": mandate["used"], "attemptCount": original["attemptCount"],
            "historyClaimCount": original["historyClaimCount"], "deliveryClaimCount": original["deliveryClaimCount"],
            "mailRequestCount": 0, "coldRequestCount": 0, "storeDigests": original["storeDigests"],
            "requestCounts": {method + " " + path: count for (method, path), count in sorted(server.counts.items())}}


def run(binary, lost, journey="individual", control=None, admission_cut=None):
    ordinary_finite = journey == "delegated"
    expire = journey == "delegated-expiry"
    delegated = journey in ("delegated", "delegated-legacy", "future", "delegated-expiry",
                            "delegated-admission-cutoff", "delegated-catalogue-custody")
    future = journey == "future"
    receiver_mode = "lost" if lost else "accepted"
    with tempfile.TemporaryDirectory(prefix="kareero-network-") as directory, ThreadingHTTPServer(("127.0.0.1",0),Receiver) as server:
        work = pathlib.Path(directory).resolve()
        create_originals(work)
        configure_campaign_receiver(server, work, lost=lost, delegated=delegated, future=future,
                                    expire=expire, control=control, admission_cut=admission_cut)
        control_first = control in BEFORE_MESSAGE_CONTROLS
        thread = threading.Thread(target=server.serve_forever)
        thread.start()
        env = os.environ | {"KAREERO_QA_NETWORK_PORT":str(server.server_port),"KAREERO_QA_NETWORK_WORK":str(work),
                            "KAREERO_QA_NETWORK_SCOPE":journey,"KAREERO_QA_NETWORK_MODE":receiver_mode}
        if control:
            env["KAREERO_QA_MAIL_CONTROL"] = control
        if admission_cut:
            env["KAREERO_QA_MAIL_ADMISSION_CUT"] = admission_cut
        try:
            try:
                native(binary, FIRST.replace("::submit","::delegated") if delegated else FIRST, env)
            finally:
                require(not server.errors, str(server.errors))
            expected = {("POST", "/v1/responses"): 1}
            if not ordinary_finite:
                probes = 1 if admission_cut else 2
                expected.update({("POST", "/token"): probes, ("GET", "/userinfo"): probes})
                if not (expire or control_first or admission_cut):
                    expected[("POST", SUBMIT)] = 1
            expected.update({("GET",f"/v1/boards/{board(i, future)}/jobs/{i}"):1 for i in fixture_ids(delegated, future)})
            require(server.counts == expected, "wrong network counts " + str(server.counts))
            native(binary, FIRST.replace("::submit","::delegated_cold") if delegated else COLD, env)
            require(server.counts == expected, "cold read created traffic")
        finally:
            server.shutdown()
            thread.join()
        accepted, cold = read(work/"terminal.json"), read(work/"cold.json")
        require(accepted == cold, "cold attempt or receipt changed")
        if ordinary_finite:
            return ordinary_finite_receipt(work, server, cold, receiver_mode)
        if admission_cut:
            require(cold["cut"] == admission_cut and cold["used"] == int(admission_cut == "after-journal-unlink"),
                    "cold durable admission did not preserve the expected count")
            print(f"delegated / {admission_cut}: only original preflight, one exact durable state and quiet cold readback")
            receipt = {"journey": journey, "cut": admission_cut, "original": cold, "coldRequestCount": 0,
                       "requestCounts": {method + " " + path: count for (method, path), count in sorted(server.counts.items())}}
            if admission_cut == "catalogue-replaced-during-preflight":
                require(server.catalogue_substitution, "independent catalogue substitution was not observed")
                receipt["catalogueSubstitution"] = server.catalogue_substitution
            return receipt
        if delegated and not future and (control or expire):
            observations = read(work / "mail-handoff-observations.json")
            require(len(observations) == 1 and observations[0]["attemptId"] == cold["attemptId"],
                    "native first-write observations do not join the original attempt")
            wire = observations[0]
            require(isinstance(wire["identityAcceptedUnixNs"], int), "missing observed native identity write")
        if control:
            interval = server.control_interval
            native_result = read(work / "mail-control-native-result.json")
            require(interval and interval["request"]["attemptId"] == cold["attemptId"] and native_result["attempt"] == cold,
                    "receiver, committed control, native result and cold attempt did not join")
            require(not cold.get("expiryBeforeHandoff"), "a competing control was classified as expiry")
            expected_status = "uncertain" if control_first or lost else "connector_accepted"
            require(cold["status"] == expected_status, "wrong cold control result")
            if control_first:
                require(native_result.get("handoffRefusal") == "authority_ended_before_first_write" and not server.provider_ref,
                        "missing positive refusal at the guarded boundary")
            if lost and not control_first:
                start_key, end_key = "sameSocketCloseStartedUnixNs", "sameSocketClosedUnixNs"
            else:
                start_key, end_key = "replyWriteStartedUnixNs", "replyWriteCompletedUnixNs"
            require(interval.get(end_key, 0) >= interval.get(start_key, 0) >= interval["receipt"]["observedUnixNs"],
                    "no ordered reply or close")
            require(wire["connectorCompletedUnixNs"] >= interval[start_key], "native completion preceded the independent disposition")
            interval["connectorCompletionAfterReceiverUpperBound"] = wire["connectorCompletedUnixNs"] >= interval[end_key]
            if control_first:
                require(wire["messageAcceptedUnixNs"] is None and wire["identityAcceptedUnixNs"] <= interval["request"]["heldUnixNs"],
                        "a refused first message was observed natively or the final identity order disagreed")
            else:
                require(wire["identityAcceptedUnixNs"] <= wire["messageAcceptedUnixNs"] <= interval["request"]["heldUnixNs"],
                        "the original native first message did not precede the validated body and control")
            scope = read(work / "delegation.json")
            with profile_db(work, "goal-agent.sqlite3") as db:
                mandate = json.loads(db.execute("SELECT record FROM gmail_mandates WHERE id=?", (scope["grant"]["mandate"]["id"],)).fetchone()[0])
                reserved = db.execute("SELECT channel,settled FROM submission_sources WHERE attempt=? AND goal=?",
                                      (cold["attemptId"], scope["goalId"])).fetchone()
                require(mandate["used"] == 1 and reserved == ("mail", int(expected_status == "connector_accepted")),
                        "cold charge or exact original reservation changed")
            if control_first:
                print(f"delegated / {control}: authoritative refusal, zero Send and exact charged cold attempt")
                return {"journey": journey, "control": control, "result": expected_status, "controlInterval": interval,
                        "attemptId": cold["attemptId"], "coldRequestCount": 0, "nativeHandoff": wire,
                        "requestCounts": {method + " " + path: count for (method, path), count in sorted(server.counts.items())}}
        if expire:
            closure = cold["expiryBeforeHandoff"]
            require(cold["status"] == "not_sent" and not cold.get("providerReference") and not server.provider_ref,
                    "wrong terminal expiry or receiver reference")
            require(closure["attemptId"] == cold["attemptId"] and server.identity_interval,
                    "missing joined claimed expiry or independent receiver interval")
            require(server.identity_interval["replyReadyUnixNs"] >= server.identity_interval["cutoffUnixSeconds"] * 1_000_000_000,
                    "identity reply was ready before cutoff")
            require(server.identity_interval.get("replyWriteCompletedUnixNs", 0) >= server.identity_interval["replyReadyUnixNs"],
                    "receiver could not prove the original identity reply write completed")
            require(wire["identityAcceptedUnixNs"] <= server.identity_interval["arrivalUnixNs"] and wire["messageAcceptedUnixNs"] is None,
                    "native final identity or refused first message disagreed with the receiver")
            print("delegated expiry: entered identity, zero Send, one retained debit and exact cold closure")
            return {"journey": journey, "result": cold["status"], "attemptId": cold["attemptId"],
                    "identityInterval": server.identity_interval, "closure": closure, "nativeHandoff": wire,
                    "requestCounts": {method + " " + path: count for (method, path), count in sorted(server.counts.items())},
                    "coldRequestCount": 0}
        require(bool(server.provider_ref) and (work/"received.eml").stat().st_size > 0, "missing external receipt")
        if delegated:
            provider = cold["providerReference"]
            scope = read(work / "delegation.json")
            _, postings, assessments = discovered_assessments(work, scope["campaignId"])
            holds = read(work / "held.json")
            withheld = {
                i: {"assessmentId": assessments[i]["assessmentId"], "verificationId": assessments[i]["binding"]["verificationId"]}
                for i in fixture_ids(True, future) if i != "43"
            }
            require(len(holds) == len(withheld) and {h["assessmentId"] for h in holds} ==
                    {item["assessmentId"] for item in withheld.values()} and
                    all(h["reason"] == "candidate_outside_class" for h in holds), "wrong held candidates")
            if future:
                source = postings[withheld["47"]["verificationId"]]["observation"]
                require(source["identity"] == {"authority":"greenhouse","tenant":"synthetic","postingId":"47"} and
                        PORTRAIT_HOURS in source["text"].splitlines() and source["applicationEmail"]["mailbox"] == PORTRAIT_RECIPIENT,
                        "held portrait request or published recipient differs from source")
                received = BytesParser(policy=policy.default).parsebytes((work / "received.eml").read_bytes())
                recipients = [str(address) for address in received.get_all("To", [])]
                # All POSTs have been counted and only one MIME was received.
                require(recipients == [FUTURE_RECIPIENT] and recipients.count(PORTRAIT_RECIPIENT) == 0,
                        "a held work-hours instruction received a delivery")
                withheld["47"].update(publishedRecipient=PORTRAIT_RECIPIENT, receivedMessages=recipients.count(PORTRAIT_RECIPIENT))
            expected_status = "uncertain" if lost else "connector_accepted"
            review = read(work / "delegation.json")["review"]["review"]
            doc = review["draft"]["document"]
            attachments = [dict(name=doc["filename"],bytes=review["documentBytes"],sha256=doc["contentDigest"])]
        else:
            provider = cold["receipt"]["providerRef"] if cold["receipt"] is not None else None
            expected_status = "uncertain" if lost else "sent"
            attachments = cold["review"]["attachments"]
        require(cold["status"] == expected_status and provider == (None if lost else server.provider_ref), "wrong terminal acknowledgement")
        print(f"{journey} / {expected_status}: one POST, exact packet, persisted attempt and zero replay traffic")
        return {"journey":journey,"receiverMode":receiver_mode,"result":cold["status"],"attemptId":cold["attemptId"],"providerRefAtReceiver":server.provider_ref,
                "providerRefOnColdRead":provider,
                "requestCounts":{method+" "+path:count for (method,path),count in sorted(server.counts.items())},
                "receivedMimeSha256":hashlib.sha256((work/"received.eml").read_bytes()).hexdigest(),
                "deliveredAttachments":attachments,"coldRequestCount":0, **({"heldCandidates":len(withheld), "heldPostings":withheld, "publication":cold["snapshot"]} if delegated else {}),
                **({"control":control,"controlInterval":server.control_interval,"nativeHandoff":wire} if control else {})}



if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True, type=pathlib.Path, help="exact kareero_lib test executable")
    parser.add_argument("--evidence",type=pathlib.Path,help="new local file for the synthetic receipt and request counts")
    parser.add_argument("--journey", choices=("individual", "delegated", "delegated-legacy", "delegated-expiry",
                                               "delegated-admission-cutoff", "delegated-catalogue-custody",
                                               "future", "both", "all"), default="individual",
                        help="delegated checks the ordinary hold; delegated-legacy is the Linux-only transport comparison")
    parser.add_argument("--control", choices=BEFORE_MESSAGE_CONTROLS + AFTER_MESSAGE_CONTROLS,
                        help="order an actual committed authority change against the fixed-employer handoff")
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    require(args.evidence is None or not args.evidence.exists(),"evidence file already exists")
    require(not args.control or args.journey in ("delegated", "delegated-legacy"),
            "the control requires the Linux fixed-employer comparison")
    journey = "delegated-legacy" if args.control else args.journey
    if journey in ("delegated-legacy", "delegated-expiry", "delegated-admission-cutoff", "delegated-catalogue-custody"):
        require(sys.platform.startswith("linux"), "the controlled finite mandate comparison requires Linux")
    journeys = {"all": ("individual", "delegated", "future"),
                "both": ("individual", "delegated")}.get(journey, (journey,))
    if args.journey == "delegated-admission-cutoff":
        results = [run(binary, False, args.journey, admission_cut=cut)
                   for cut in ("before-finalization", "after-journal-unlink")]
    elif args.journey == "delegated-catalogue-custody":
        results = [run(binary, False, args.journey, admission_cut="catalogue-replaced-during-preflight")]
    else:
        results = [run(binary, lost_response, selection, args.control)
                   for selection in journeys
                   for lost_response in ((False,) if selection == "delegated-expiry" or args.control in BEFORE_MESSAGE_CONTROLS else (False, True))]
    if args.evidence:
        with binary.open("rb") as file:
            binary_digest = hashlib.file_digest(file,"sha256").hexdigest()
        with args.evidence.open("x", encoding="utf-8") as file:
            json.dump({"binarySha256":binary_digest,"profiles":results},file,indent=2)
