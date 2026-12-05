"""Drive the stock document-import UI in a fresh disposable Windows user or hosted runner."""
import argparse
import csv
import json
import os
import pathlib
import re
import shutil
import subprocess
import tempfile
import uuid

from installed_documents import NAMES, create_originals, require


HERE = pathlib.Path(__file__).resolve().parent
REQUIRED = {"firstLaunchAndGoal", "cancelledEmpty", "imported_PDF", "imported_DOCX", "saved-originals",
            "firstProcessExited", "reopenedGoal", "cold-originals"}


def load_optional(path):
    return json.loads(path.read_bytes()) if path.is_file() else {}


def two_closed_payloads(processes, allow_visible_uia=False):
    return (len(processes) == 2 and len({p["desktopPid"] for p in processes}) == 2 and
            all((p["foregroundOwner"] is True or (allow_visible_uia and p.get("visibleUiaBound") is True)) and
                p["sameUser"] is True and
                p.get("normalClose") == {"requested":True,"exitCode":0,"windowReleased":True} for p in processes))


CONTROL_STAGES = {
    "first_goal_controls", "open_library", "cancel_picker", "reopen_goal", "reopen_library",
    "confirm_contribution", "import_originals", "choose_PDF", "choose_DOCX", "review_PDF", "review_DOCX",
    "import_PDF", "import_DOCX", "open_connection_settings", "leave_connection_settings", "return_to_today",
    "research_today", "research_open_goal", "research_open_agent", "choose_search_source", "open_online_search",
    "campaign_search", "review_search", "authorize_search", "run_search_once", "campaign_packet",
    "select_packet_originals", "review_packet", "save_packet", "application_channels", "gmail_form",
    "review_application", "individual_approval", "send_once", "cold_today", "cold_open_goal",
    "cold_open_agent", "cold_readback",
}
CONTROL_PATTERNS = {
    "FIND": {"Text": {"NONE"}, "Heading": {"NONE"}, "Button": {"NONE"}},
    "PRESS": {"Button": {"INVOKE"}},
    "CANDIDATE_ACTION": {"Button": {"INVOKE"}},
    "PACKET_ACTION": {"Button": {"INVOKE"}},
    "FILL": {"Edit": {"VALUE"}, "Spinner": {"VALUE", "RANGE_VALUE"}},
    "CHECK": {"CheckBox": {"TOGGLE"}},
    "EXPAND": {"ComboBox": {"EXPAND_COLLAPSE"}},
    "SELECT": {"Option": {"SELECTION_ITEM"}},
}


def control_diagnostics(rows):
    if not isinstance(rows, list) or len(rows) > 160:
        return []
    projected = []
    for ordinal, row in enumerate(rows, 1):
        keys = ("stage", "operation", "kind", "pattern", "point")
        if not isinstance(row, dict) or any(type(row.get(key)) is not str for key in keys):
            break
        stage, operation, kind, pattern, point = (row[key] for key in keys)
        count = row.get("enabledMatches")
        if (type(row.get("ordinal")) is not int or row["ordinal"] != ordinal or stage not in CONTROL_STAGES or
                pattern not in CONTROL_PATTERNS.get(operation, {}).get(kind, ()) or
                point not in ("lookup", "found", "requested", "returned")):
            break
        if count is None:
            if point != "lookup":
                break
        elif type(count) is not int or not 0 <= count < 2**31:
            break
        if (point == "found" and not count) or (point in ("requested", "returned") and
                                                (count != 1 or operation == "FIND")):
            break
        projected.append({key: row[key] for key in keys} | {"ordinal": ordinal, "enabledMatches": count})
    return projected


def launch_diagnostics(final, evidence):
    try:
        retained = load_optional(evidence / "launch-checkpoint.json")
    except (OSError, ValueError):
        retained = {}
    source = final if "launches" in final else retained if isinstance(retained, dict) else {}
    seat = source.get("seat", {})
    launches = source.get("launches", [])
    try:
        choosers = final.get("choosers") if "choosers" in final else load_optional(evidence / "chooser-checkpoint.json")
    except (OSError, ValueError):
        choosers = []
    try:
        imports = final.get("imports") if "imports" in final else load_optional(evidence / "import-checkpoint.json")
    except (OSError, ValueError):
        imports = []
    try:
        controls = final.get("controls") if "controls" in final else load_optional(evidence / "control-checkpoint.json")
    except (OSError, ValueError):
        controls = []
    facts = lambda row, keys: {key:row[key] for key in keys if isinstance(row, dict) and type(row.get(key)) is bool}
    seat = facts(seat, ("sessionKnown", "sameActiveConsole", "inputDesktopOpened", "inputDesktopDefault", "sameThreadDesktop",
                        "webViewRegistered", "hostedUia"))
    reasons = {"process_start", "child_enumeration", "multiple_payloads", "process_binding", "payload_lifetime",
               "payload_exited_early", "payload_token", "window_observation", "window_automation_binding",
               "exact_payload_missing", "foreground_not_observed", "visible_window_not_observed", "launcher_exit"}
    values = {"instance":{"first", "cold"}, "mode":{"installed_launcher", "gui_image"},
              "point":{"start", "process_started", "child_observed", "process_identity", "process_bound", "window_observed",
                       "focus_requested", "window_bound", "launch_failed"}, "failure":reasons,
              "candidate":{"NOT_SEEN", "OTHER_CHILD_ONLY", "ONE_EXPECTED", "MULTIPLE_EXPECTED"},
              "focusRequest":{"NOT_RUN", "RETURNED", "UNAVAILABLE"}, "binding":{"FOREGROUND", "VISIBLE_UIA"}}
    projected = []
    for row in (launches[:2] if isinstance(launches, list) else []):
        if not isinstance(row, dict):
            continue
        item = {key:row[key] for key, allowed in values.items() if isinstance(row.get(key), str) and row[key] in allowed}
        item.update(facts(row, ("sameUser", "sameSession", "foregroundAtBind")))
        for field in ("launcherExitCode", "payloadExitCode"):
            if type(row.get(field)) is int and -(2**31) <= row[field] < 2**31:
                item[field] = row[field]
        token = row.get("token")
        if isinstance(token, dict) and type(token.get("integrityRid")) is int and 0 <= token["integrityRid"] <= 0xFFFF:
            item["token"] = facts(token, ("elevated",)) | {"integrityRid":token["integrityRid"]}
        window = row.get("window")
        if isinstance(window, dict):
            item["window"] = facts(window, ("handle", "owned", "visible", "minimized", "topLevel", "monitor",
                                             "dwmRead", "cloaked", "foreground"))
            if window.get("title") in ("MATCH", "OTHER", "UNAVAILABLE"):
                item["window"]["title"] = window["title"]
        projected.append(item)
    chooser_values = {
        "point":("choose_invocation", "choose_returned", "native_window_observed", "dialog_unavailable", "dialog_bound",
                 "filename_observed", "filename_write_requested", "filename_verified", "button_observed", "action_requested",
                 "cancel_returned", "open_returned"),
        "failure":("choose_invocation", "native_dialog_enumeration", "multiple_visible_dialogs", "dialog_foreground_not_observed",
                   "dialog_uia_not_bound", "dialog_not_visible", "expected_native_dialog_missing", "dialog_binding_changed",
                   "dialog_control", "filename_control", "filename_lookup", "filename_write_unconfirmed",
                   "dialog_control_lookup", "dialog_action_unconfirmed",
                   "dialog_dismissal_not_observed"),
        "feedback":("NOT_READ", "APP_WINDOW_UNAVAILABLE", "CANCELLED_OR_UNAVAILABLE", "CANCELLED", "INSPECTION_UNAVAILABLE",
                    "CHOICE_PENDING", "NO_KNOWN_FEEDBACK"),
        "uia":("NOT_SEEN", "UNAVAILABLE", "BOUND"),
        "action":("UIA_INVOKE", "WIN32_BUTTON", "UNAVAILABLE"),
        "filenameMethod":("UIA_NAMED_EDIT", "UIA_FILENAME_HOST", "WIN32_EDIT", "UNAVAILABLE"),
    }
    dialogs = []
    for row in (choosers[:3] if isinstance(choosers, list) else []):
        if not isinstance(row, dict) or row.get("stage") not in ("cancel_picker", "choose_PDF", "choose_DOCX", "import_originals"):
            continue
        dialog = {"stage":row["stage"]} | facts(row, ("visibleOwned", "foreground", "ownedWindow", "dialogClass", "caption",
                                                      "recognizedDialog", "nativeButton", "uiaButtonUnavailable", "dismissalObserved",
                                                      "uiaFilenameUnavailable"))
        dialog.update({key:row[key] for key, allowed in chooser_values.items() if row.get(key) in allowed})
        for field in ("eligibleWindows", "uiaButtonCount"):
            if type(row.get(field)) is int and 0 <= row[field] <= 2:
                dialog[field] = row[field]
        dialogs.append(dialog)
    import_values = {
        "format":("PDF", "DOCX"), "point":("import_requested", "import_returned", "check_requested", "check_returned"),
        "feedback":("NOT_SEEN", "SAVED", "UNCONFIRMED", "CONFLICT", "START_UNAVAILABLE", "CHECK_UNAVAILABLE"),
        "store":("NOT_READ", "EXACT", "ABSENT", "MISMATCH", "UNAVAILABLE"),
    }
    documents = [
        {key:row[key] for key, allowed in import_values.items() if row.get(key) in allowed} |
        facts(row, ("savedRow", "checkRequested"))
        for row in (imports[:2] if isinstance(imports, list) else []) if isinstance(row, dict)
    ]
    cleanup = final.get("cleanup")
    return {"seat":seat, "launches":projected, "choosers":dialogs, "imports":documents,
            "controls":control_diagnostics(controls),
            "cleanup":cleanup if cleanup in ("NOT_RUN", "NORMAL_CLOSE", "NO_BOUND_WINDOW", "CLOSE_UNCONFIRMED") else "UNMEASURED"}


def run_driver(command, logfile, timeout, env=None):
    with logfile.open("xb") as log, subprocess.Popen(command, env=env, stdout=log, stderr=subprocess.STDOUT) as driver:
        try:
            return driver.wait(timeout=timeout), False
        except subprocess.TimeoutExpired:
            try:
                subprocess.run(["taskkill", "/pid", str(driver.pid), "/t", "/f"], capture_output=True, timeout=10)
            except (OSError, subprocess.SubprocessError):
                pass
            finally:
                if driver.poll() is None:
                    driver.kill()
            return driver.wait(timeout=10), True


def result(evidence, exit_code, timeout):
    last = load_optional(evidence / "last-checkpoint.json")
    try:
        final = load_optional(evidence / "installed-ui.json")
        require(isinstance(final, dict), "invalid_final_receipt")
    except (OSError, ValueError):
        final = {}
        missing_reason = "invalid_final_receipt"
    else:
        missing_reason = "ui_incomplete"
    checks = final.get("observed", last.get("observed", {}))
    require(isinstance(checks, dict) and checks.keys() <= REQUIRED and
            all(value == "PASS" for value in checks.values()), "invalid_ui_checkpoints")
    complete = not timeout and exit_code == 0 and final.get("outcome") == "PASS" and checks.keys() == REQUIRED
    diagnostics = launch_diagnostics(final, evidence)
    recorded = load_optional(evidence / "cold-originals.json")
    first = load_optional(evidence / "saved-originals.json")
    reason = "observed" if complete else "driver_timeout" if timeout else missing_reason
    if complete:
        if first != recorded or len(recorded.get("documents", [])) != 2:
            complete, reason = False, "cold_evidence_missing"
        elif not two_closed_payloads(final.get("processes", []), diagnostics["seat"].get("hostedUia") is True):
            complete, reason = False, "bound_payloads_or_normal_close_missing"
    processes = final.get("processes", [])
    return {"qualification":"installed_documents", "outcome":"PASS" if complete else "INCOMPLETE",
            "stage":final.get("stage", last.get("stage", "preflight")), "observed":checks,
            "reason":reason,
            "driverExitCode":exit_code, "snapshot":recorded or first or None, "payloads":processes,
            "runnerToken":final.get("runnerToken"), "launchDiagnostics":diagnostics, "mediumUnelevatedPayloads":
                len(processes) == 2 and all(p["elevated"] is False and p["integrityRid"] == 8192 for p in processes)}


def run(args):
    require(os.name == "nt" and args.evidence.is_absolute() and not args.evidence.exists(), "fresh_windows_evidence_required")
    manifest = json.loads(args.release_manifest.read_bytes())
    require(manifest["revision"] == args.source_revision and re.fullmatch("[0-9a-f]{40}", args.source_revision) and
            manifest["platform"] == "windows-arm64" and manifest["format"] == 1, "wrong_release")
    sid_rows = list(csv.reader(subprocess.check_output(["whoami", "/user", "/fo", "csv", "/nh"], text=True, timeout=10).splitlines()))
    require(len(sid_rows) == 1 and sid_rows[0][1] == args.disposable_sid, "wrong_disposable_user")
    paths = (args.installed_root / "releases" / args.source_revision).resolve()
    require(paths.is_dir() and re.fullmatch("[a-fA-F0-9]{64}", args.launcher_sha256), "wrong_installation")
    args.evidence.mkdir()
    with tempfile.TemporaryDirectory(prefix="kareero-import-originals-") as temporary:
        directory = pathlib.Path(temporary)
        create_originals(directory)
        case = {"goalTitle":"Synthetic document import " + str(uuid.uuid4()), "aim":"Qualify local document custody",
                "documents":NAMES, "disposableUserSid":args.disposable_sid, "launcherSha256":args.launcher_sha256,
                "sourceRevision":args.source_revision, "desktopSha256":manifest["desktop"]["sha256"],
                "cliSha256":manifest["cli"]["sha256"]}
        case_file = directory / "case.json"
        case_file.write_text(json.dumps(case), encoding="utf-8")
        child_evidence = args.evidence / "ui"
        command = [shutil.which("pwsh") or "powershell.exe", "-NoProfile", "-NonInteractive", "-File", str(HERE / "installed-ui.ps1"),
                   "-InstalledRoot", str(args.installed_root.resolve()), "-CaseFile", str(case_file),
                   "-Evidence", str(child_evidence), "-FirstRunWithDocuments"]
        code, timed_out = run_driver(command, args.evidence / "driver.log", 180)
        receipt = result(child_evidence, code, timed_out)
    receipt.update(sourceRevision=args.source_revision, desktopSha256=case["desktopSha256"], cliSha256=case["cliSha256"],
                   launcherSha256=args.launcher_sha256, userTokenQualification="separate", providerDelivery="NOT_RUN")
    with (args.evidence / "installed-documents.json").open("x", encoding="utf-8") as file:
        json.dump(receipt, file)
    print(json.dumps(receipt))
    return 0 if receipt["outcome"] == "PASS" else 2


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("installed-root", "release-manifest", "evidence"):
        parser.add_argument("--" + arg, type=pathlib.Path, required=True)
    for arg in ("source-revision", "launcher-sha256", "disposable-sid"):
        parser.add_argument("--" + arg, required=True)
    raise SystemExit(run(parser.parse_args()))
