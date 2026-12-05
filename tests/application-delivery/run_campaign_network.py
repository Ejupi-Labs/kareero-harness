"""Run accepted and lost-response application journeys against an independent IPv4-loopback receiver."""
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
from email import policy
from email.parser import BytesParser
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs

from installed_campaign_case import finish_case
from installed_documents import NAMES, create_originals
from installed_mail_acceptance import check_recipient, expected_case, native_snapshot, read_application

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
            return {"sub":"synthetic-subject","email":"sender@example.invalid","email_verified":True}
        if (self.command, path) == ("POST", SUBMIT):
            payload = json.loads(body)
            state.provider_ref = delegated_delivery(state.work, payload, future) if delegated else delivery(state.work, payload)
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


def compare_installed_observer(work):
    """Replay the installed comparator on the four native receipts and the receiver's original MIME."""
    profile = work / "app-profile"
    reviewed = read(work / "review.json")["review"]
    packet = reviewed["campaignMail"]["packet"]
    binding = {"goalId":read(work / "send-request.json")["goalId"], "campaignId":packet["campaignId"],
               "assessmentId":packet["assessmentId"], "verificationId":reviewed["campaignMail"]["verificationId"]}
    case = {"sourceUrl":SOURCE, "sender":"sender@example.invalid", "recipient":NARROW_RECIPIENT,
            "subject":"Synthetic bakery application", "body":"Please find my two reviewed documents.",
            "documents":list(reversed(NAMES))}
    resolved = finish_case(case, binding, profile / "campaign-document-packets.sqlite3", work)
    require(resolved["documents"] == list(NAMES), "installed comparator retained input order instead of packet order")
    case_path = work / "installed-reviewed-case.json"
    case_path.write_text(json.dumps(resolved), encoding="utf-8")
    case, docs, _ = expected_case(case_path)
    for stage, filename in (("review","review"), ("approved","approved"), ("sent","terminal"), ("cold","cold")):
        app = native_snapshot(read(work / (filename + ".json")), case, docs, stage)
    require(native_snapshot(read_application(profile / "goal-agent.sqlite3", case), case, docs, "cold") == app,
            "installed observer did not reopen the same receipt")
    maildir = work / "installed-mail"
    for folder in ("new", "cur"):
        (maildir / folder).mkdir(parents=True)
    raw = (work / "received.eml").read_bytes()
    (maildir / "new" / "received.eml").write_bytes(raw)
    require(check_recipient(maildir, case, docs, app["attemptId"]) == hashlib.sha256(raw).hexdigest(),
            "installed observer rejected the native message")


def run(binary, lost, journey="individual"):
    delegated = journey in ("delegated", "future")
    future = journey == "future"
    with tempfile.TemporaryDirectory(prefix="kareero-network-") as directory, ThreadingHTTPServer(("127.0.0.1",0),Receiver) as server:
        work = pathlib.Path(directory).resolve()
        create_originals(work)
        server.work, server.lost, server.delegated, server.future = work, lost, delegated, future
        server.errors, server.counts, server.provider_ref = [], collections.Counter(), None
        thread = threading.Thread(target=server.serve_forever)
        thread.start()
        env = os.environ | {"KAREERO_QA_NETWORK_PORT":str(server.server_port),"KAREERO_QA_NETWORK_WORK":str(work),
                            "KAREERO_QA_NETWORK_SCOPE":journey,"KAREERO_QA_NETWORK_MODE":"lost" if lost else "accepted"}
        try:
            try:
                native(binary, FIRST.replace("::submit","::delegated") if delegated else FIRST, env)
            finally:
                require(not server.errors, str(server.errors))
            expected = {("POST","/v1/responses"):1, ("POST","/token"):2, ("GET","/userinfo"):2, ("POST",SUBMIT):1}
            expected.update({("GET",f"/v1/boards/{board(i, future)}/jobs/{i}"):1 for i in fixture_ids(delegated, future)})
            require(server.counts == expected, "wrong network counts " + str(server.counts))
            native(binary, FIRST.replace("::submit","::delegated_cold") if delegated else COLD, env)
            require(server.counts == expected, "cold read created traffic")
        finally:
            server.shutdown()
            thread.join()
        accepted, cold = read(work/"terminal.json"), read(work/"cold.json")
        require(accepted == cold, "cold attempt or receipt changed")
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
            if not lost:
                compare_installed_observer(work)
        require(cold["status"] == expected_status and provider == (None if lost else server.provider_ref), "wrong terminal acknowledgement")
        print(f"{journey} / {expected_status}: one POST, exact packet, persisted attempt and zero replay traffic")
        return {"journey":journey,"result":cold["status"],"attemptId":cold["attemptId"],"providerRefAtReceiver":server.provider_ref,
                "providerRefOnColdRead":provider,
                "requestCounts":{method+" "+path:count for (method,path),count in sorted(server.counts.items())},
                "receivedMimeSha256":hashlib.sha256((work/"received.eml").read_bytes()).hexdigest(),
                "deliveredAttachments":attachments,"coldRequestCount":0, **({"heldCandidates":len(withheld), "heldPostings":withheld, "publication":cold["snapshot"]} if delegated else {})}



if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", required=True, type=pathlib.Path, help="exact kareero_lib test executable")
    parser.add_argument("--evidence",type=pathlib.Path,help="new local file for the synthetic receipt and request counts")
    parser.add_argument("--journey", choices=("individual","delegated","future","both","all"), default="individual")
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    require(args.evidence is None or not args.evidence.exists(),"evidence file already exists")
    journeys = {"all":("individual","delegated","future"), "both":("individual","delegated")}.get(args.journey, (args.journey,))
    results = [run(binary, lost_response, selection)
               for selection in journeys
               for lost_response in (False, True)]
    if args.evidence:
        with binary.open("rb") as file:
            binary_digest = hashlib.file_digest(file,"sha256").hexdigest()
        with args.evidence.open("x", encoding="utf-8") as file:
            json.dump({"binarySha256":binary_digest,"profiles":results},file,indent=2)
