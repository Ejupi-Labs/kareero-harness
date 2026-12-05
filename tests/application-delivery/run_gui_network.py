"""Use the real Windows GUI and ordinary commands with three synthetic, loopback-only provider transports."""
import argparse
import base64
import collections
import csv
import hashlib
import json
import os
import pathlib
import shutil
import subprocess
import tempfile
import threading
import uuid
from http.server import ThreadingHTTPServer

from installed_documents import NAMES, create_originals
from installed_mail_acceptance import check_recipient, expected_case, projected_checkpoint, read_application, require
from run_campaign_network import OFFER, SOURCE, SUBMIT, Receiver
from run_installed_documents import CONTROL_STAGES, launch_diagnostics, load_optional, run_driver, two_closed_payloads
import stage_gui_image


HERE = pathlib.Path(__file__).resolve().parent


class GuiReceiver(Receiver):
    def serve(self):
        state = self.server
        ui = state.work / "ui"
        require(not (ui / "sent.json").exists(), "unexpected network after delivery")
        route = (self.command, self.path)
        if route == ("GET", OFFER):
            posting = super().serve()
            posting["content"] = ("<h2>Requirements</h2><p>Experience with sourdough baking is required.</p>"
                                  "<h2>How to apply</h2><p>To apply, send your CV to hiring@example.invalid.</p>")
            return posting
        if route != ("POST", SUBMIT):
            result = super().serve()
            if route == ("POST", "/token"):
                require(result == {"access_token":"synthetic-access"}, "unexpected synthetic token")
                state.access_issued = True
            if route == ("GET", "/userinfo"):
                require(state.access_issued, "unissued synthetic credential")
                require(result == {"sub":"synthetic-subject", "email":"sender@example.invalid", "email_verified":True}, "wrong synthetic userinfo")
                state.authenticated = (result["sub"], result["email"])
            return result

        state.counts[route] += 1
        require(state.counts[route] == 1 and self.headers.get("Authorization") == "Bearer synthetic-access", "unexpected Gmail POST")
        require(state.authenticated == ("synthetic-subject", "sender@example.invalid"), "unverified synthetic sender")
        length = int(self.headers["Content-Length"])
        require(0 < length < 256 * 1024, "unexpected MIME length")
        payload = json.loads(self.rfile.read(length))
        require(set(payload) == {"raw"} and isinstance(payload["raw"], str), "unexpected Gmail envelope")
        raw = base64.b64decode(payload["raw"] + "=" * (-len(payload["raw"]) % 4), altchars=b"-_", validate=True)
        case, originals, case_digest = expected_case(ui / "reviewed-case.json", state.work)
        approved = json.loads((ui / "approved.json").read_bytes())
        require(approved["stage"] == "approved" and approved["caseDigest"] == case_digest and
                approved["receivedMessageSha256"] is None, "missing individual approval")
        app = read_application(state.profile / "goal-agent.sqlite3", case)
        require(app["status"] == "uncertain" and app["receipt"] is None and app["attemptId"] and
                all(app[key] == approved["application"][key] for key in ("id", "reviewDigest", "mandateId")), "missing durable send claim")
        maildir = state.work / "mail"
        with (maildir / "new" / "received.eml").open("xb") as file:
            file.write(raw)
            file.flush()
            os.fsync(file.fileno())
        subject, sender = state.authenticated
        envelope = maildir / "authenticated-envelope.json"
        with envelope.open("x", encoding="utf-8") as file:
            json.dump({"boundary":"synthetic_gmail_api", "subject":subject, "sender":sender, "attemptId":app["attemptId"],
                       "sha256":hashlib.sha256(raw).hexdigest()}, file)
            file.flush()
            os.fsync(file.fileno())
        state.mime_digest = check_recipient(maildir, case, originals, app["attemptId"], envelope)
        state.provider_ref = "gui-" + uuid.uuid4().hex
        return {"id":state.provider_ref}


DOM_PAGES = ("today", "loading", "missing", "unavailable", "detail-ready")
DOM_ACTIONS = ("press", "heading", "goal_detail", "text", "check", "choice", "select", "fill", "candidate")
DOM_STATUSES = ("requested", "done", "ambiguous", "invalid", "uncertain", "unavailable")


def dom_rows(rows):
    if not isinstance(rows, list) or len(rows) > 512:
        return []
    seen = {"first": 0, "cold": 0}
    result = []
    for row in rows:
        if not isinstance(row, dict):
            break
        phase, seq, stage, action, status = (row.get(k) for k in ("instance", "seq", "stage", "action", "status"))
        if (phase not in ("first", "cold") or (phase == "first" and seen["cold"]) or type(seq) is not int or
                seq != seen[phase] + 1 or seq > 256 or not isinstance(stage, str) or stage not in CONTROL_STAGES or
                action not in DOM_ACTIONS or status not in DOM_STATUSES):
            break
        item = {"instance": phase, "seq": seq, "stage": stage, "action": action, "status": status}
        if action == "goal_detail" and row.get("page") in DOM_PAGES:
            item["page"] = row["page"]
        if action == "choice" and status == "done" and type(row.get("choice")) is int and row["choice"] in (1, 2):
            item["choice"] = row["choice"]
        result.append(item)
        seen[phase] = seq
    return result


def read_checkpoint(path):
    try:
        if path.is_file() and path.stat().st_size <= 200_000:
            return load_optional(path)
    except (OSError, ValueError):
        pass
    return None


def last_dom_checkpoint(final, ui):
    traces = [dom_rows(rows) for rows in (final.get("domControls"), read_checkpoint(ui / "dom-checkpoint.json"))]
    latest = max(traces, key=lambda t: (len(t), bool(t and t[-1]["status"] != "requested")))
    if not latest:
        return None
    item = latest[-1]
    if item["action"] == "goal_detail" and "page" not in item:
        seen = read_checkpoint(ui.parent / ("dom-" + item["instance"]) / f"page-{item['seq']}.json")
        if isinstance(seen, dict) and type(seen.get("seq")) is int and seen["seq"] == item["seq"] and seen.get("page") in DOM_PAGES:
            item["page"] = seen["page"]
    return item


def completed_dom_phases(receipt):
    rows = receipt.get("domControls") or []
    if receipt.get("controlMode") != "uia_then_dom" or not isinstance(rows, list) or not rows:
        return False
    projected = dom_rows(rows)
    if len(projected) != len(rows) or any(row["status"] != "done" for row in projected):
        return False
    def actions(phase, stage):
        return [r.get("action") for r in rows if r["instance"] == phase and r.get("stage") == stage]
    cold = [(r["stage"], r["action"]) for r in rows if r["instance"] == "cold"]
    verified = [(r["instance"], r["stage"]) for r in rows
                if r["action"] == "goal_detail" and r.get("page") == "detail-ready"]
    return (cold == [("cold_today", "heading"), ("cold_open_goal", "press"), ("cold_open_goal", "goal_detail"),
                     ("cold_open_agent", "press"), ("cold_open_agent", "heading"), ("cold_readback", "text")] and
            verified == [("first", "research_open_goal"), ("cold", "cold_open_goal")] and
            actions("first", "research_open_goal") == ["press", "goal_detail"] and
            actions("first", "return_to_today") == ["press"] and
            actions("first", "run_search_once") == ["press", "heading"] and
            actions("first", "send_once") == ["press", "text"])


def run(args):
    require(os.name == "nt" and os.environ.get("RUNNER_ENVIRONMENT") == "github-hosted", "fresh hosted Windows required")
    manifest = json.loads(args.release_manifest.read_bytes())
    require(manifest["revision"] == args.source_revision and manifest["platform"] == "windows-arm64", "wrong standard release")
    with args.gui_test_image.open("rb") as file:
        require(hashlib.file_digest(file, "sha256").hexdigest() == args.gui_test_sha256.lower(), "wrong test image")
    staged = json.loads((args.gui_test_image.parent / "gui-image.json").read_bytes())
    require(staged["sourceRevision"] == args.source_revision and staged["stagedSha256"] == args.gui_test_sha256.lower() and
            staged["manifestSha256"] == stage_gui_image.sha(stage_gui_image.MANIFEST) and staged["resourceId"] == 1 and
            staged["listedTest"] == stage_gui_image.TEST and stage_gui_image.has_manifest(args.gui_test_image.resolve()),
            "expected the pinned opt-in test image with its embedded Common Controls manifest")
    sid_rows = list(csv.reader(subprocess.check_output(["whoami", "/user", "/fo", "csv", "/nh"], text=True, timeout=10).splitlines()))
    require(len(sid_rows) == 1 and sid_rows[0][1] == args.disposable_sid, "wrong disposable user")
    shell = shutil.which("pwsh") or "powershell.exe"
    local = subprocess.check_output([shell, "-NoProfile", "-NonInteractive", "-Command",
                                     "[Environment]::GetFolderPath('LocalApplicationData')"], text=True, timeout=15).strip()
    profile = pathlib.Path(local) / "com.ejupilabs.kareero"
    require(not profile.exists(), "require empty disposable application profile")
    require(args.evidence.is_absolute() and not args.evidence.exists(), "new evidence directory required")
    args.evidence.mkdir()
    with tempfile.TemporaryDirectory(dir=os.environ["RUNNER_TEMP"], prefix="kareero-gui-network-") as directory, \
            ThreadingHTTPServer(("127.0.0.1", 0), GuiReceiver) as server:
        work = pathlib.Path(directory)
        create_originals(work)
        for folder in ("new", "cur"):
            (work / "mail" / folder).mkdir(parents=True)
        case = {"sourceRevision":args.source_revision, "launcherSha256":args.launcher_sha256,
                "desktopSha256":manifest["desktop"]["sha256"], "cliSha256":manifest["cli"]["sha256"],
                "disposableUserSid":args.disposable_sid, "controlledPosting":True, "controlledRecipient":True,
                "sourceUrl":SOURCE, "pickerLabel":"Synthetic bakery posting", "model":"gpt-6.2-sol", "query":"part-time bakery",
                "skill":"sourdough baking", "skillSource":"Synthetic baking course", "goalTitle":"Synthetic bakery goal",
                "aim":"Part-time bakery work", "recipient":"hiring@example.invalid", "sender":"sender@example.invalid",
                "subject":"Synthetic GUI application", "body":"This application belongs to the isolated receiver.", "documents":NAMES}
        case_file = work / "case.json"
        case_file.write_text(json.dumps(case), encoding="utf-8")
        server.work, server.profile = work, profile
        server.errors, server.counts, server.provider_ref, server.mime_digest, server.authenticated = [], collections.Counter(), None, None, None
        server.access_issued = False
        thread = threading.Thread(target=server.serve_forever)
        thread.start()
        try:
            env = os.environ | {"KAREERO_QA_GUI_WORK":str(work), "KAREERO_QA_NETWORK_PORT":str(server.server_port),
                                "KAREERO_QA_GUI_EXPECT_REVISION":args.source_revision}
            command = [shell, "-NoProfile", "-NonInteractive", "-File", str(HERE / "installed-ui.ps1"),
                       "-InstalledRoot", str(args.installed_root.resolve()), "-CaseFile", str(case_file), "-Evidence", str(work / "ui"),
                       "-Maildir", str(work / "mail"), "-GuiTestImage", str(args.gui_test_image.resolve()),
                       "-GuiTestSha256", args.gui_test_sha256, "-SendToOwnedReceiver"]
            if args.dom_controls:
                command.append("-DomControls")
            code, timed_out = run_driver(command, args.evidence / "driver.log", 300, env)
        finally:
            server.shutdown()
            thread.join()
        ui = work / "ui"
        if ui.exists():
            shutil.copytree(ui, args.evidence / "ui")
        shutil.copytree(work / "mail", args.evidence / "receiver-maildir")
        try:
            final = load_optional(ui / "installed-ui.json")
            if not isinstance(final, dict):
                final = {}
        except (OSError, ValueError):
            final = {}
        observed = final or read_checkpoint(ui / "last-checkpoint.json") or {}
        diagnostics = launch_diagnostics(final, ui)
        controls = diagnostics["controls"]
        dom_checkpoint = last_dom_checkpoint(final, ui) if args.dom_controls else None
        stage = final.get("stage")
        if stage not in (*CONTROL_STAGES, "first_launch", "close_delivery_window", "launch_cold"):
            stage = dom_checkpoint["stage"] if dom_checkpoint else controls[-1]["stage"] if controls else None
        expected = {("POST","/v1/responses"):1, ("GET",OFFER):1, ("POST","/token"):2, ("GET","/userinfo"):2, ("POST",SUBMIT):1}
        mode = "uia_then_dom" if args.dom_controls else "uia"
        complete = not timed_out and code == 0 and not server.errors and final.get("outcome") == "PASS" and server.counts == expected
        if args.dom_controls:
            complete = complete and completed_dom_phases(final)
        if complete:
            cold = json.loads((ui / "cold.json").read_bytes())
            complete = (cold["application"]["receipt"]["providerRef"] == server.provider_ref and
                        cold["receivedMessageSha256"] == server.mime_digest and
                        two_closed_payloads(final["processes"], diagnostics["seat"].get("hostedUia") is True))
        receipt = {"qualification":"gui_with_synthetic_transport", "controlMode":mode, "outcome":"PASS" if complete else "INCOMPLETE",
                   "sourceRevision":args.source_revision,"guiImageSha256":args.gui_test_sha256,"guiImage":staged,
                   "driverExitCode":code, "driverTimeout":timed_out, "stage":stage, "observed":observed.get("observed",{}),
                   "launchDiagnostics":diagnostics, "domCheckpoint":dom_checkpoint,
                   "mailComparison":projected_checkpoint(read_checkpoint(ui / "mail-comparison.json")),
                   "errors":server.errors,
                   "requests":{" ".join(key):value for key,value in server.counts.items()}, "receivedMimeSha256":server.mime_digest,
                   "receiverRef":server.provider_ref}
        (args.evidence / "gui-network.json").write_text(json.dumps(receipt), encoding="utf-8")
        print(json.dumps(receipt))
        return 0 if complete else 2


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--dom-controls", action="store_true", help="use rendered HTML controls after the native imports")
    for arg in ("installed-root", "release-manifest", "gui-test-image", "evidence"):
        parser.add_argument("--" + arg, type=pathlib.Path, required=True)
    for arg in ("source-revision", "launcher-sha256", "disposable-sid", "gui-test-sha256"):
        parser.add_argument("--" + arg, required=True)
    raise SystemExit(run(parser.parse_args()))
