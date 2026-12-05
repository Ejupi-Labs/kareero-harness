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


def two_closed_payloads(processes):
    return (len(processes) == 2 and len({p["desktopPid"] for p in processes}) == 2 and
            all(p["foregroundOwner"] is True and p["sameUser"] is True and
                p.get("normalClose") == {"requested":True,"exitCode":0,"windowReleased":True} for p in processes))


def run_driver(command, logfile, timeout, env=None):
    with logfile.open("xb") as log, subprocess.Popen(command, env=env, stdout=log, stderr=subprocess.STDOUT) as driver:
        try:
            return driver.wait(timeout=timeout), False
        except subprocess.TimeoutExpired:
            try:
                subprocess.run(["taskkill", "/pid", str(driver.pid), "/t", "/f"], capture_output=True, timeout=10)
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
    recorded = load_optional(evidence / "cold-originals.json")
    first = load_optional(evidence / "saved-originals.json")
    reason = "observed" if complete else "driver_timeout" if timeout else missing_reason
    if complete:
        if first != recorded or len(recorded.get("documents", [])) != 2:
            complete, reason = False, "cold_evidence_missing"
        elif not two_closed_payloads(final.get("processes", [])):
            complete, reason = False, "foreground_payloads_or_normal_close_missing"
    processes = final.get("processes", [])
    return {"qualification":"installed_documents", "outcome":"PASS" if complete else "INCOMPLETE",
            "stage":final.get("stage", last.get("stage", "preflight")), "observed":checks,
            "reason":reason,
            "driverExitCode":exit_code, "snapshot":recorded or first or None, "payloads":processes,
            "runnerToken":final.get("runnerToken"), "mediumUnelevatedPayloads":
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
