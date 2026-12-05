"""Exercise the installed sign-in worker after default Setup or the completed UI journey."""
import argparse
import csv
import ctypes
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import time

from run_installed_documents import two_closed_payloads
from worker_registration_diagnostics import NATIVE_ERRORS


class ObservationError(Exception):
    def __init__(self, reason, exit_code=None, native_status=None):
        super().__init__(reason)
        self.exit_code = exit_code
        self.native_status = native_status


def failure(phase, exc):
    if not isinstance(exc, ObservationError):
        return {"phase":phase, "reason":"malformed_observation"}
    row = {"phase":phase, "reason":str(exc)}
    if exc.exit_code is not None:
        row["exitCode"] = exc.exit_code
    if exc.native_status is not None:
        row["nativeStatus"] = exc.native_status
    return row


def check(condition, reason):
    if not condition:
        raise ObservationError(reason)


def hash_file(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def local_app_data():
    # CSIDL_LOCAL_APPDATA is the current user's redirected LocalAppData known folder.
    buffer = ctypes.create_unicode_buffer(260)
    check(ctypes.windll.shell32.SHGetFolderPathW(None, 0x1C, None, 0, buffer) == 0 and buffer.value,
          "known_folder_unavailable")
    return Path(buffer.value)


def stock_setup_binding(receipt, revision, archive_sha):
    check(receipt.get("schema") == "stock-windows-document-import-adapter-v1"
          and receipt.get("archiveIntegrity") == "PASS" and receipt.get("defaultInstallation") == "PASS"
          and receipt.get("documentImport") == "NOT_RUN" and receipt.get("stage") == "setup_complete"
          and receipt.get("sourceRevision") == revision and re.fullmatch("[a-f0-9]{64}", archive_sha or "")
          and receipt.get("archiveSha256") == archive_sha, "verified_stock_setup_receipt_required")
    check(all(re.fullmatch("[a-f0-9]{64}", receipt.get(key, "")) for key in
              ("setupSha256", "desktopSha256", "cliSha256", "manifestSha256")), "missing_package_digest")
    return {"sourceRevision":revision, "archiveSha256":archive_sha, "desktopSha256":receipt["desktopSha256"],
            "cliSha256":receipt["cliSha256"], "launcherSha256":receipt["setupSha256"]}


def confirm_default_setup(root, local, first):
    profile = local / "com.ejupilabs.kareero"
    setup = root / "Kareero Setup.exe"
    check(root == local / "Programs" / "Kareero" and not os.path.lexists(profile)
          and hash_file(setup) == first["launcherSha256"], "fresh_default_installation_required")
    state = json_command([setup, "status"])
    check(state.get("state") == "ready" and state.get("revision") == first["sourceRevision"]
          and state["previousRevision"] is None and Path(state["desktop"]) == root / "Kareero.exe"
          and Path(state["cli"]) == root / "kareero-cli.exe" and Path(state["applicationData"]) == profile
          and not os.path.lexists(profile), "default_setup_readback_mismatch")


def json_command(args, payload=None, *, timeout=16, creationflags=0, startupinfo=None):
    try:
        with subprocess.Popen(args, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              stderr=subprocess.DEVNULL, text=True, creationflags=creationflags,
                              startupinfo=startupinfo) as process:
            try:
                stdout, _ = process.communicate(json.dumps(payload) if payload is not None else "", timeout=timeout)
            except subprocess.TimeoutExpired:
                # The stable launcher waits for a versioned child; bound both.
                try:
                    subprocess.run(["taskkill", "/pid", str(process.pid), "/t", "/f"],
                                   capture_output=True, check=True, timeout=8)
                finally:
                    if process.poll() is None:
                        process.kill()
                raise
            if process.returncode:
                try:
                    reply = json.loads(stdout)
                except ValueError:
                    reply = None
                status = None
                if isinstance(reply, dict) and set(reply) == {"version","status"} and reply["version"] == 1:
                    if isinstance(reply["status"], str) and reply["status"] in NATIVE_ERRORS:
                        status = reply["status"]
                raise ObservationError("subprocess_failed", process.returncode, status)
        try:
            return json.loads(stdout)
        except ValueError as exc:
            raise ObservationError("invalid_subprocess_json", 0) from exc
    except subprocess.TimeoutExpired as exc:
        raise ObservationError("subprocess_timeout") from exc
    except (subprocess.SubprocessError, OSError, UnicodeError, ValueError) as error:
        raise ObservationError("subprocess_unavailable") from error


class Installed:
    def __init__(self, args, first):
        root = args.installed_root.resolve(strict=True)
        release = root / "releases" / args.source_revision
        self.payload = release / "kareero.exe"
        self.cli = root / "kareero-cli.exe"
        self.worker_cli = release / "kareero-cli.exe"
        self.worker_cli_sha256 = first["cliSha256"]
        check(all(hash_file(file) == first[digest] for file, digest in (
            (self.cli, "launcherSha256"), (root / "Kareero.exe", "launcherSha256"),
            (self.payload, "desktopSha256"), (release / "kareero-cli.exe", "cliSha256"))), "installation_hash_mismatch")
        self.sid = args.disposable_sid
        name_hash = hashlib.sha256((self.sid + "/com.ejupilabs.kareero").encode()).hexdigest().upper()[:24]
        self.name = "Kareero Campaign Worker " + name_hash
        self.shell = shutil.which("pwsh") or "powershell.exe"

    def witness(self, *options, timeout=16):
        return json_command([self.shell, "-NoProfile", "-NonInteractive", "-File",
                             str(Path(__file__).with_name("observe_installed_worker.ps1")), "-Payload",
                             str(self.payload), "-TaskName", self.name, "-ExpectedSid", self.sid, *options], timeout=timeout)

    def registration_probe(self):
        return self.witness("-RegistrationOnly")

    def start_events(self, started):
        return self.witness("-StartEventsSince", str(started))

    def command(self, verb, *, timeout=16, **fields):
        return json_command([self.cli, "campaign", verb], {"version":1, **fields}, timeout=timeout)


    def limited_readback(self, revision):
        return json_command([self.shell, "-NoProfile", "-NonInteractive", "-File",
                             str(Path(__file__).with_name("worker-limited-readback.ps1")),
                             "-Cli", str(self.cli), "-Payload", str(self.payload), "-ExpectedSid", self.sid,
                             "-TaskName", self.name, "-Revision", str(revision)], timeout=58)


    def manual_console(self):
        startup = subprocess.STARTUPINFO()
        startup.dwFlags |= subprocess.STARTF_USESHOWWINDOW
        startup.wShowWindow = subprocess.SW_HIDE
        return json_command([sys.executable, "-B", str(Path(__file__).with_name("worker_manual_console.py")),
                             "--cli", str(self.cli), "--worker-cli", str(self.worker_cli),
                             "--worker-sha256", self.worker_cli_sha256, "--desktop", str(self.payload), "--shell", self.shell, "--sid", self.sid,
                             "--task-name", self.name], timeout=49,
                            creationflags=subprocess.CREATE_NEW_CONSOLE, startupinfo=startup)


def scoped_empty(api, goal_id):
    data = api.command("status", includeChoices=True)
    choices = data.get("choices", {})
    check(data.get("status") == "ok" and data.get("campaigns") == [] and choices.get("connections") == []
          and choices["nextGoalId"] is None and [g["id"] for g in choices["goals"]] == ([] if goal_id is None else [goal_id]),
          "unexpected_goals_campaigns_or_connections")


def action(api, name, *, timeout=None, **fields):
    budget = {} if timeout is None else {"timeout":timeout}
    reply = api.command("launcher", action=name, **budget, **fields)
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


def start_sample(stage, state, witness, baseline_run, started, sampled):
    sample = {"stage":stage, "elapsedMs":max(0, sampled-started), "lease":state["running"]}
    activity = state["activity"]
    for field in ("lastStart","lastStop"):
        sample[field+"Observed"] = isinstance(activity.get(field), int) and activity[field] >= started // 1000
    if witness is not None:
        properties = (witness["task"] or {}).get("startSample", {})
        sample.update({k:v for k,v in properties.items() if k != "lastRunMs"})
        sample["payloadCount"] = len(witness["processes"])
        last_run = properties.get("lastRunMs")
        if isinstance(last_run, int) and isinstance(baseline_run, int):
            sample["lastRunChanged"] = last_run != baseline_run
            sample["lastRunInWindow"] = last_run // 1000 >= started // 1000
    return sample


def qualify(api, first, pause=time.sleep, now=time.time, *, before_window=False,
            quiet_bootstrap=False, limited_readback=False, manual_console=False,
            monotonic=time.monotonic):
    qualification = "installed_worker_before_first_window" if before_window else "installed_worker_after_window_close"
    if limited_readback:
        qualification = "installed_worker_limited_readback"
    if manual_console:
        qualification = "installed_worker_manual_console"
    report = {"qualification":qualification, "actualSignIn":"NOT_RUN",
              "observed":{}, "cleanup":"NOT_RUN", "sourceRevision":first["sourceRevision"],
              "desktopSha256":first["desktopSha256"], "outcome":"INCOMPLETE"}
    observed = report["observed"]
    owned = None
    enable_attempted = False
    goal = None
    windows = []
    started = None
    phase = "baseline"
    try:
        if before_window:
            report["archiveSha256"] = first["archiveSha256"]
        else:
            windows = first["payloads"]
            hosted_uia = first.get("launchDiagnostics", {}).get("seat", {}).get("hostedUia") is True
            check(first.get("qualification") == "installed_documents" and first.get("outcome") == "PASS"
                  and two_closed_payloads(windows, allow_visible_uia=hosted_uia), "two_normal_closes_required")
            goal = first["snapshot"]["goalId"]
            check(isinstance(goal, str) and bool(goal), "missing_ui_goal")
        scoped_empty(api, goal)
        initial = action(api, "status")
        witness = api.witness()
        check(initial["intent"] == "disabled" and initial["revision"] == 0 and initial["registration"] == "missing"
              and initial["running"] is False and all(initial["activity"][k] is None for k in ("lastStart","lastStop","lastExecution"))
              and witness == {"task":None, "processes":[]}, "worker_or_task_preexists")
        observed["desktopAbsentAfterSetup" if before_window else "desktopClosed"] = "PASS"
        if manual_console:
            phase = "manual_console"
            probe = api.manual_console()
            check(isinstance(probe, dict), "manual_console_incomplete")
            report.setdefault("diagnostics", {})["manualConsole"] = probe
            report["cleanup"] = "PASS" if probe.get("cleanup") == "PASS" else "INCOMPLETE"
            check(probe.get("outcome") == "PASS" and report["cleanup"] == "PASS"
                  and probe.get("point") == "complete" and type(probe.get("aliveIntervals")) is int
                  and probe["aliveIntervals"] == 2 and type(probe.get("elapsedMs")) is int
                  and 4000 <= probe["elapsedMs"] <= 45_000 and probe.get("ctrlCReturned") is True
                  and probe.get("payloadBound") is True and probe.get("desktopAndTaskAbsent") is True
                  and probe.get("nativeStopped") is True and type(probe.get("exitCode")) is int and probe["exitCode"] == 0,
                  "manual_console_incomplete")
            observed["manualWorkerTwoIntervalsAndNormalExit"] = "PASS"
            scoped_empty(api, goal)
            state = action(api, "status")
            check(state == initial and api.witness() == {"task":None,"processes":[]},
                  "manual_console_final_state_changed")
            observed["zeroCampaignsAndExecutions"] = "PASS"
            report["outcome"] = "PASS"
            return report
        phase = "review"
        review = action(api, "review", pollSeconds=2)
        check(review["expectedRevision"] == initial["revision"] and review["installedRevision"] == first["sourceRevision"]
              and review["pollSeconds"] == 2 and re.fullmatch("[a-f0-9]{64}", review["reviewDigest"]), "review_mismatch")
        enable_attempted = True
        phase = "enable"
        state = action(api, "enable", expectedRevision=review["expectedRevision"], reviewDigest=review["reviewDigest"], pollSeconds=2)
        phase = "enable_state"
        check(state["configured"] is True and state["intent"] == "enabled" and state["registration"] == "owned"
              and state["installedReleaseCurrent"] is True and state["running"] is False, "enable_not_observed")
        phase = "task_definition"
        witness = api.witness()
        properties = (witness["task"] or {}).get("properties")
        if isinstance(properties, dict):
            report.setdefault("diagnostics", {})["configuredTask"] = properties
        owned = task_marker(witness)
        check(witness["processes"] == [], "process_before_explicit_start")
        observed["configuredLogonTrigger"] = "PASS"
        if limited_readback:
            phase = "limited_readback"
            probe = api.limited_readback(state["revision"])
            report.setdefault("diagnostics", {})["limitedReadback"] = probe
            check(isinstance(probe, dict), "limited_readback_incomplete")
            child = probe.get("child")
            check(isinstance(child, dict) and probe.get("outcome") == "observed" and probe.get("cleanup") == "PASS"
                  and child.get("sameUser") is True and child.get("sameSession") is True
                  and child.get("elevated") is False and child.get("integrityRid") == 8192
                  and all(isinstance(child.get(key), dict) for key in ("review", "status", "task")),
                  "limited_readback_incomplete")
            observed["sameUserLimitedReadback"] = "PASS"
            return report
        started = int(now() * 1000)
        baseline_run = witness["task"].get("startSample", {}).get("lastRunMs")
        samples = [start_sample("before", state, witness, baseline_run, started, started)]
        report.setdefault("diagnostics", {})["startSamples"] = samples
        phase = "start"
        acknowledged = action(api, "start", expectedRevision=state["revision"])
        acknowledged_at = monotonic()
        samples.append(start_sample("acknowledged", acknowledged, None, baseline_run, started, int(now()*1000)))
        phase = "running"
        scans, spacing = (3, 4) if quiet_bootstrap else (8, 0.5)
        deadline = acknowledged_at + 55
        observed_in_window = not quiet_bootstrap
        if quiet_bootstrap:
            report["diagnostics"]["startupObservation"] = {
                "quietSeconds":30, "observationLimitSeconds":55, "betweenSamplesSeconds":spacing, "maxSamples":scans,
            }
            pause(30)
        for scan in range(scans):
            remaining = deadline - monotonic() if quiet_bootstrap else 16
            if remaining <= 0:
                break
            state = action(api, "status", timeout=min(16, remaining) if quiet_bootstrap else None)
            remaining = deadline - monotonic() if quiet_bootstrap else 16
            if remaining <= 0:
                break
            witness = api.witness(timeout=min(16, remaining)) if quiet_bootstrap else api.witness()
            sample = start_sample("poll", state, witness, baseline_run, started, int(now()*1000))
            remaining = deadline - monotonic()
            if quiet_bootstrap:
                sample["afterAcknowledgedMs"] = int(1000 * (55 - remaining))
            samples.append(sample)
            check(task_marker(witness) == owned, "registration_changed")
            if state["running"] and witness["processes"]:
                observed_in_window = not quiet_bootstrap or remaining >= 0
                break
            if not quiet_bootstrap or scan + 1 < scans:
                pause(min(spacing, max(0, remaining)) if quiet_bootstrap else spacing)
        check(observed_in_window and state["running"] is True and state["configured"] is True and state["intent"] == "enabled"
              and len(witness["processes"]) == 1, "running_lease_or_process_missing")
        process = witness["processes"][0]
        activity = state["activity"]
        check(all(process[k] is True for k in ("sameSession","sameUser","payload","workerArgument"))
              and process["startedMs"] >= started and process["pid"] not in [p["desktopPid"] for p in windows]
              and process["sha256"] == first["desktopSha256"] and process["visibleWindows"] == 0
              and all(p["desktopSession"] == process["session"] for p in windows)
              and isinstance(activity["lastStart"], int) and activity["lastStart"] >= started // 1000 and activity["lastStop"] is None
              and activity["lastExecution"] is None, "running_process_mismatch")
        report["process"] = process
        observed["explicitStartBeforeFirstWindow" if before_window else "explicitStartWithWindowClosed"] = "PASS"
        phase = "stop"
        paused = action(api, "stop", expectedRevision=state["revision"])
        check(paused["intent"] == "paused", "stop_not_observed")
        phase = "drain"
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
        diagnostics = report.setdefault("diagnostics", {})
        diagnostics["failure"] = failure(phase, exc)
        if started is not None and phase in ("start", "running"):
            try:
                diagnostics["startEvents"] = api.start_events(started)
            except (ObservationError, KeyError, TypeError, ValueError):
                diagnostics["startEvents"] = {"channel":"unknown"}
        if enable_attempted:
            try:
                state = action(api, "status")
                diagnostics["nativeState"] = {k:state[k] for k in
                    ("revision","intent","registration","configured","running","installedReleaseCurrent")}
            except (ObservationError, KeyError, TypeError, ValueError) as probe_error:
                diagnostics["nativeProbeFailure"] = failure("native_probe", probe_error)
            try:
                diagnostics["task"] = api.registration_probe()
            except (ObservationError, KeyError, TypeError, ValueError) as probe_error:
                diagnostics["taskProbeFailure"] = failure("task_probe", probe_error)
    finally:
        if enable_attempted:
            report["cleanup"] = "INCOMPLETE"
            phase = "cleanup_status"
            try:
                state = action(api, "status")
                phase = "cleanup_definition"
                witness = api.witness()
                disabled_own_task = False
                if state["registration"] == "owned":
                    marker = task_marker(witness)
                    check(owned is None or marker == owned, "registration_replaced")
                    phase = "disable"
                    action(api, "disable", expectedRevision=state["revision"])
                    disabled_own_task = True
                phase = "cleanup_check"
                for _ in range(6):
                    state = action(api, "status")
                    witness = api.witness()
                    if not state["running"] and not witness["processes"]:
                        break
                    pause(0.5)
                check(state["registration"] == "missing" and state["intent"] == "disabled" and state["running"] is False
                      and witness == {"task":None, "processes":[]}, "cleanup_unconfirmed")
                report["cleanup"] = "PASS"
                if limited_readback and observed.get("sameUserLimitedReadback") == "PASS":
                    check(disabled_own_task, "removal_not_attributed_to_disable")
                    observed["removedOwnedTask"] = "PASS"
                    scoped_empty(api, goal)
                    check(all(state["activity"][key] is None for key in ("lastStart", "lastStop", "lastExecution")),
                          "unexpected_campaign_execution")
                    observed["zeroCampaignsAndExecutions"] = "PASS"
                    report["outcome"] = "PASS"
                if observed.get("stoppedAndDrained") == "PASS":
                    check(disabled_own_task, "removal_not_attributed_to_disable")
                    observed["removedOwnedTask"] = "PASS"
                    scoped_empty(api, goal)
                    check(state["activity"]["lastExecution"] is None, "unexpected_campaign_execution")
                    observed["zeroCampaignsAndExecutions"] = "PASS"
                    report["outcome"] = "PASS"
            except (ObservationError, KeyError, TypeError, ValueError) as exc:
                report["cleanupReason"] = str(exc) if isinstance(exc, ObservationError) else "malformed_observation"
                report.setdefault("diagnostics", {})["cleanupFailure"] = failure(phase, exc)
    return report


def main(args):
    check(os.name == "nt" and os.environ.get("RUNNER_ENVIRONMENT") == "github-hosted"
          and os.environ.get("RUNNER_OS") == "Windows" and os.environ.get("RUNNER_ARCH") == "ARM64", "hosted_windows_arm64_required")
    sid_rows = list(csv.reader(subprocess.check_output(["whoami","/user","/fo","csv","/nh"], text=True, timeout=8).splitlines()))
    check(len(sid_rows) == 1 and sid_rows[0][1] == args.disposable_sid, "wrong_disposable_user")
    check(re.fullmatch("[a-f0-9]{40}", args.source_revision), "source_mismatch")
    if args.limited_readback or args.manual_console:
        check(args.setup_receipt, "diagnostic_requires_setup_receipt")
    if args.setup_receipt:
        first = stock_setup_binding(json.loads(args.setup_receipt.read_bytes()), args.source_revision, args.archive_sha256)
        confirm_default_setup(args.installed_root.resolve(strict=True), local_app_data(), first)
    else:
        check(args.archive_sha256 is None, "archive_digest_requires_setup_receipt")
        first = json.loads(args.first_run_receipt.read_bytes())
        check(args.source_revision == first["sourceRevision"], "source_mismatch")
    with args.evidence.open("x", encoding="utf-8") as file:
        report = qualify(Installed(args, first), first, before_window=bool(args.setup_receipt),
                         quiet_bootstrap=args.quiet_bootstrap, limited_readback=args.limited_readback,
                         manual_console=args.manual_console)
        json.dump(report, file)
    print(json.dumps(report))
    return 0 if report["outcome"] == "PASS" else 2


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for arg in ("installed-root", "evidence"):
        parser.add_argument("--" + arg, type=Path, required=True)
    receipt = parser.add_mutually_exclusive_group(required=True)
    receipt.add_argument("--first-run-receipt", type=Path)
    receipt.add_argument("--setup-receipt", type=Path)
    parser.add_argument("--archive-sha256")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--quiet-bootstrap", action="store_true")
    mode.add_argument("--limited-readback", action="store_true")
    mode.add_argument("--manual-console", action="store_true")
    for arg in ("source-revision", "disposable-sid"):
        parser.add_argument("--" + arg, required=True)
    raise SystemExit(main(parser.parse_args()))
