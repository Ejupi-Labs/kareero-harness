"""Observe the installed CLI in a separate disposable Windows console."""
import argparse
import ctypes
from ctypes import wintypes
import json
import os
from pathlib import Path
import subprocess
import time

from run_installed_worker import ObservationError, check, hash_file, json_command


INTERVAL = 2
POLL_SAMPLES = 2
INTERRUPTED_LAUNCHER = {0, 0xC000013A, -1073741510}
HOSTED = {"RUNNER_ENVIRONMENT":"github-hosted", "RUNNER_OS":"Windows",
          "RUNNER_ARCH":"ARM64", "GITHUB_EVENT_NAME":"workflow_dispatch", "GITHUB_RUN_ATTEMPT":"1"}


def hosted():
    return os.name == "nt" and all(os.environ.get(key) == value for key, value in HOSTED.items())


def observe_intervals(exact_console, witness, signal, *, clock=time.monotonic, delay=time.sleep):
    start = clock()
    for interval in range(1, POLL_SAMPLES + 1):
        delay(max(0, start + INTERVAL * interval - clock()))
        check(exact_console(), "manual_cli_not_alive_or_console_shared")
        check(witness() == {"task":None, "processes":[]}, "manual_worker_unexpected_task_or_desktop")
    check(exact_console(), "manual_cli_not_alive_or_console_shared")
    check(signal(), "manual_console_signal_failed")
    return int(1000 * (clock() - start))


class Console:
    def __init__(self):
        kernel = ctypes.WinDLL("kernel32", use_last_error=True)
        self.kernel = kernel
        signatures = {
            "GetConsoleProcessList": ([ctypes.POINTER(wintypes.DWORD), wintypes.DWORD], wintypes.DWORD),
            "SetConsoleCtrlHandler": ([ctypes.c_void_p, wintypes.BOOL], wintypes.BOOL),
            "GenerateConsoleCtrlEvent": ([wintypes.DWORD, wintypes.DWORD], wintypes.BOOL),
            "OpenProcess": ([wintypes.DWORD,wintypes.BOOL,wintypes.DWORD], wintypes.HANDLE),
            "QueryFullProcessImageNameW": ([wintypes.HANDLE,wintypes.DWORD,wintypes.LPWSTR,
                                           ctypes.POINTER(wintypes.DWORD)], wintypes.BOOL),
            "CloseHandle": ([wintypes.HANDLE], wintypes.BOOL),
            "WaitForSingleObject": ([wintypes.HANDLE,wintypes.DWORD], wintypes.DWORD),
            "GetExitCodeProcess": ([wintypes.HANDLE,ctypes.POINTER(wintypes.DWORD)], wintypes.BOOL),
            "TerminateProcess": ([wintypes.HANDLE,wintypes.UINT], wintypes.BOOL),
        }
        for name, (args, returns) in signatures.items():
            call = getattr(kernel, name)
            call.argtypes, call.restype = args, returns

    def members(self):
        ids = (wintypes.DWORD * 16)()
        count = self.kernel.GetConsoleProcessList(ids, len(ids))
        return set(ids[:count]) if 0 < count <= len(ids) else set()

    def bind_payload(self, pid, path):
        # Wait, query and terminate rights are limited to the exact bound child.
        handle = self.kernel.OpenProcess(0x101001, False, pid)
        if not handle:
            return None
        name = ctypes.create_unicode_buffer(32768)
        size = wintypes.DWORD(len(name))
        if self.kernel.QueryFullProcessImageNameW(handle, 0, name, ctypes.byref(size)) and Path(name.value) == Path(path):
            return handle
        self.kernel.CloseHandle(handle)
        return None

    def exit_code(self, handle):
        code = wintypes.DWORD()
        return code.value if self.kernel.GetExitCodeProcess(handle, ctypes.byref(code)) else None


def supervise(cli, worker_cli, worker_sha256, desktop, shell, sid, task_name):
    check(hosted(), "hosted_windows_arm64_required")
    result = {"point":"console", "outcome":"INCOMPLETE", "cleanup":"NOT_RUN"}
    child = None
    payload = None
    console = None
    try:
        console = Console()
        own = os.getpid()
        check(console.members() == {own}, "manual_console_not_private")
        result["point"] = "run"
        child = subprocess.Popen([cli, "campaign", "worker"], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                 stderr=subprocess.PIPE, text=True, encoding="utf-8")
        child.stdin.write(json.dumps({"version":1,"pollSeconds":INTERVAL}))
        child.stdin.close()
        child.stdin = None
        # The launcher and payload inherit normal control handling. Protect only this supervisor.
        check(console.kernel.SetConsoleCtrlHandler(None, True), "manual_console_handler_unavailable")
        result["point"] = "bind_payload"
        owners = {own,child.pid}
        deadline = time.monotonic() + 5
        while time.monotonic() < deadline:
            members = console.members()
            extra = members - owners
            if len(extra) == 1 and members == owners | extra and child.poll() is None:
                payload_pid = next(iter(extra))
                payload = console.bind_payload(payload_pid, worker_cli)
                if payload:
                    break
            time.sleep(0.1)
        check(payload, "manual_payload_missing")
        check(hash_file(Path(worker_cli)) == worker_sha256, "manual_payload_digest_changed")
        result["payloadBound"] = True
        result["point"] = "observe"

        def exact_console():
            return (child.poll() is None and console.kernel.WaitForSingleObject(payload, 0) == 258 and
                    console.members() == owners | {payload_pid})

        def witness():
            return json_command([shell, "-NoProfile", "-NonInteractive", "-File",
                                 str(Path(__file__).with_name("observe_installed_worker.ps1")),
                                 "-Payload", desktop, "-TaskName", task_name, "-ExpectedSid", sid],
                                creationflags=subprocess.CREATE_NO_WINDOW, timeout=9)

        def stop():
            result["point"] = "ctrl_c"
            returned = bool(console.kernel.GenerateConsoleCtrlEvent(0, 0))
            result["ctrlCReturned"] = returned
            return returned

        result["elapsedMs"] = observe_intervals(exact_console, witness, stop)
        result["aliveIntervals"] = POLL_SAMPLES
        result["desktopAndTaskAbsent"] = True
        result["point"] = "wait_exit"
        stdout, _ = child.communicate(timeout=9)
        result["launcherExitCode"] = child.returncode
        check(console.kernel.WaitForSingleObject(payload, 1000) == 0, "manual_payload_did_not_exit")
        result["exitCode"] = console.exit_code(payload)
        reply = json.loads(stdout) if len(stdout) <= 8192 else None
        check(result["exitCode"] == 0 and child.returncode in INTERRUPTED_LAUNCHER and
              reply == {"version":1,"status":"worker_stopped"}, "manual_native_stop_unconfirmed")
        result["nativeStopped"] = True
        result["point"] = "complete"
        result["outcome"] = "PASS"
    except (ObservationError, OSError, subprocess.SubprocessError, ValueError):
        pass
    finally:
        if child is not None:
            result["cleanup"] = "INCOMPLETE"
            if payload:
                if console.kernel.WaitForSingleObject(payload, 0) == 258:
                    console.kernel.TerminateProcess(payload, 1)
                    console.kernel.WaitForSingleObject(payload, 3000)
                console.kernel.CloseHandle(payload)
            if child.poll() is None:
                try:
                    child.kill()
                    child.communicate(timeout=3)
                except (OSError, subprocess.SubprocessError):
                    pass
            if child.poll() is not None and console.members() == {os.getpid()}:
                result["cleanup"] = "PASS"
    return result


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    for key in ("cli", "worker-cli", "worker-sha256", "desktop", "shell", "sid", "task-name"):
        parser.add_argument("--" + key, required=True)
    print(json.dumps(supervise(**vars(parser.parse_args()))))
