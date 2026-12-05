"""Verify the installed sign-in worker in the same disposable hosted job as the first-run UI."""
import argparse
import csv
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import time

from run_installed_documents import two_closed_payloads


class ObservationError(Exception):
    pass


def check(condition, reason):
    if not condition:
        raise ObservationError(reason)


def hash_file(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def json_command(args, payload=None):
    try:
        with subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              stderr=subprocess.DEVNULL, text=True) as process:
            try:
                stdout, _ = process.communicate(json.dumps(payload) if payload is not None else "", timeout=16)
            except subprocess.TimeoutExpired:
                # The stable launcher waits for a versioned child; bound both.
                try:
                    subprocess.run(["taskkill", "/pid", str(process.pid), "/t", "/f"],
                                   capture_output=True, check=True, timeout=8)
                finally:
                    if process.poll() is None:
                        process.kill()
                raise
            check(process.returncode == 0, "subprocess_failed")
        return json.loads(stdout)
    except (subprocess.SubprocessError, OSError, UnicodeError, ValueError) as error:
        raise ObservationError("subprocess_unavailable") from error


class Installed:
    def __init__(self, args, first):
        root = args.installed_root.resolve(strict=True)
        release = root / "releases" / args.source_revision
        self.payload = release / "kareero.exe"
        self.cli = root / "kareero-cli.exe"
        check(all(hash_file(file) == first[digest] for file, digest in (
            (self.cli, "launcherSha256"), (root / "Kareero.exe", "launcherSha256"),
            (self.payload, "desktopSha256"), (release / "kareero-cli.exe", "cliSha256"))), "installation_hash_mismatch")
        self.sid = args.disposable_sid
        name_hash = hashlib.sha256((self.sid + "/com.ejupilabs.kareero").encode()).hexdigest().upper()[:24]
        self.name = "Kareero Campaign Worker " + name_hash
        self.shell = shutil.which("pwsh") or "powershell.exe"

    def witness(self):
        return json_command([self.shell, "-NoProfile", "-NonInteractive", "-File",
                             str(Path(__file__).with_name("observe_installed_worker.ps1")), "-Payload",
                             str(self.payload), "-TaskName", self.name, "-ExpectedSid", self.sid])

    def command(self, verb, **fields):
        return json_command([self.cli, "campaign", verb], {"version":1, **fields})


def scoped_empty(api, goal_id):
    data = api.command("status", includeChoices=True)
    choices = data.get("choices", {})
    check(data.get("status") == "ok" and data.get("campaigns") == [] and choices.get("connections") == []
          and choices.get("nextGoalId") is None and [g["id"] for g in choices.get("goals", [])] == [goal_id],
          "expected_only_the_empty_first_run_goal")


def action(api, name, **fields):
    reply = api.command("launcher", action=name, **fields)
    check(reply.get("version") == 1, "launcher_protocol")
    if name == "review":
        check(reply.get("status") == "reviewed", "missing_review")
        return reply["review"]
    check(reply.get("status") == "state" and isinstance(reply.get("launcher"), dict), "missing_state")
    return reply["launcher"]


def task_marker(witness):
    task = witness["task"]
    check(task and all(task.get(k) is True for k in ("principal", "settings", "action", "atLogon"))
          and re.fullmatch(r"urn:kareero:campaign-worker:[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}", task["marker"]),
          "scheduler_properties_mismatch")
    return task["marker"]


def qualify(api, first, pause=time.sleep, now=time.time):
    report = {"qualification":"installed_worker_after_window_close", "actualSignIn":"NOT_RUN",
              "observed":{}, "cleanup":"NOT_RUN", "sourceRevision":first["sourceRevision"],
              "desktopSha256":first["desktopSha256"], "outcome":"INCOMPLETE"}
    observed = report["observed"]
    owned = None
    enable_attempted = False
    goal = first["snapshot"]["goalId"]
    try:
        check(first.get("qualification") == "installed_documents" and first.get("outcome") == "PASS"
              and two_closed_payloads(first["payloads"]), "two_normal_closes_required")
        scoped_empty(api, goal)
        initial = action(api, "status")
        witness = api.witness()
        check(initial["intent"] == "disabled" and initial["revision"] == 0 and initial["registration"] == "missing"
              and initial["running"] is False and all(initial["activity"][k] is None for k in ("lastStart","lastStop","lastExecution"))
              and witness == {"task":None, "processes":[]}, "worker_or_task_preexists")
        observed["desktopClosed"] = "PASS"
        review = action(api, "review", pollSeconds=2)
        check(review["expectedRevision"] == initial["revision"] and review["installedRevision"] == first["sourceRevision"]
              and review["pollSeconds"] == 2 and re.fullmatch("[a-f0-9]{64}", review["reviewDigest"]), "review_mismatch")
        enable_attempted = True
        state = action(api, "enable", expectedRevision=review["expectedRevision"], reviewDigest=review["reviewDigest"], pollSeconds=2)
        check(state["configured"] is True and state["intent"] == "enabled" and state["registration"] == "owned"
              and state["installedReleaseCurrent"] is True and state["running"] is False, "enable_not_observed")
        witness = api.witness()
        owned = task_marker(witness)
        check(witness["processes"] == [], "process_before_explicit_start")
        observed["configuredLogonTrigger"] = "PASS"
        started = int(now() * 1000)
        action(api, "start", expectedRevision=state["revision"])
        for _ in range(8):
            state = action(api, "status")
            witness = api.witness()
            check(task_marker(witness) == owned, "registration_changed")
            if state["running"] and witness["processes"]:
                break
            pause(0.5)
        check(state["running"] is True and state["configured"] is True and state["intent"] == "enabled"
              and len(witness["processes"]) == 1, "running_lease_or_process_missing")
        process = witness["processes"][0]
        activity = state["activity"]
        check(all(process[k] is True for k in ("sameSession","sameUser","payload","workerArgument"))
              and process["startedMs"] >= started and process["pid"] not in [p["desktopPid"] for p in first["payloads"]]
              and process["sha256"] == first["desktopSha256"] and process["visibleWindows"] == 0
              and all(p["desktopSession"] == process["session"] for p in first["payloads"])
              and isinstance(activity["lastStart"], int) and activity["lastStart"] >= started // 1000 and activity["lastStop"] is None
              and activity["lastExecution"] is None, "running_process_mismatch")
        report["process"] = process
        observed["explicitStartWithWindowClosed"] = "PASS"
        paused = action(api, "stop", expectedRevision=state["revision"])
        check(paused["intent"] == "paused", "stop_not_observed")
        for _ in range(8):
            state = action(api, "status")
            witness = api.witness()
            check(task_marker(witness) == owned, "registration_changed")
            if not state["running"] and not witness["processes"]:
                break
            pause(0.5)
        check(state["running"] is False and witness["processes"] == [] and state["intent"] == "paused"
              and state["activity"]["lastStart"] == activity["lastStart"] and isinstance(state["activity"]["lastStop"], int)
              and state["activity"]["lastStop"] >= activity["lastStart"] and state["activity"]["lastExecution"] is None,
              "normal_drain_not_observed")
        observed["stoppedAndDrained"] = "PASS"
    except (ObservationError, KeyError, TypeError, ValueError) as exc:
        report["reason"] = str(exc) if isinstance(exc, ObservationError) else "malformed_observation"
    finally:
        if enable_attempted:
            report["cleanup"] = "INCOMPLETE"
            try:
                state = action(api, "status")
                witness = api.witness()
                disabled_own_task = False
                if state["registration"] == "owned":
                    marker = task_marker(witness)
                    check(owned is None or marker == owned, "registration_replaced")
                    action(api, "disable", expectedRevision=state["revision"])
                    disabled_own_task = True
                for _ in range(6):
                    state = action(api, "status")
                    witness = api.witness()
                    if not state["running"] and not witness["processes"]:
                        break
                    pause(0.5)
                check(state["registration"] == "missing" and state["intent"] == "disabled" and state["running"] is False
                      and witness == {"task":None, "processes":[]}, "cleanup_unconfirmed")
                report["cleanup"] = "PASS"
                if observed.get("stoppedAndDrained") == "PASS":
                    check(disabled_own_task, "removal_not_attributed_to_disable")
                    observed["removedOwnedTask"] = "PASS"
                    scoped_empty(api, goal)
                    check(state["activity"]["lastExecution"] is None, "unexpected_campaign_execution")
                    observed["zeroCampaignsAndExecutions"] = "PASS"
                    report["outcome"] = "PASS"
            except (ObservationError, KeyError, TypeError, ValueError) as exc:
                report["cleanupReason"] = str(exc) if isinstance(exc, ObservationError) else "malformed_observation"
    return report


def main(args):
    check(os.name == "nt" and os.environ.get("RUNNER_ENVIRONMENT") == "github-hosted"
          and os.environ.get("RUNNER_OS") == "Windows" and os.environ.get("RUNNER_ARCH") == "ARM64", "hosted_windows_arm64_required")
    sid_rows = list(csv.reader(subprocess.check_output(["whoami","/user","/fo","csv","/nh"], text=True, timeout=8).splitlines()))
    check(len(sid_rows) == 1 and sid_rows[0][1] == args.disposable_sid, "wrong_disposable_user")
    first = json.loads(args.first_run_receipt.read_bytes())
    check(re.fullmatch("[a-f0-9]{40}", args.source_revision) and args.source_revision == first["sourceRevision"], "source_mismatch")
    with args.evidence.open("x", encoding="utf-8") as file:
        report = qualify(Installed(args, first), first)
        json.dump(report, file)
    print(json.dumps(report))
    return 0 if report["outcome"] == "PASS" else 2


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("installed-root", "first-run-receipt", "evidence"):
        parser.add_argument("--" + arg, type=Path, required=True)
    for arg in ("source-revision", "disposable-sid"):
        parser.add_argument("--" + arg, required=True)
    raise SystemExit(main(parser.parse_args()))
