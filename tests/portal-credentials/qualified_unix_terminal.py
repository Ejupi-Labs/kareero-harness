"""Exercise the Unix CLI through a PTY and a uniquely scoped OS-store build."""

import argparse
import errno
import json
import os
import pty
import secrets
import select
import signal
import subprocess
import sys
import termios
import time
import uuid
from pathlib import Path


class Terminal:
    def __init__(self, executable, verb, scope):
        self.transcript = bytearray()
        self.scope = scope
        self.pid, self.fd = pty.fork()
        if self.pid == 0:
            try:
                os.execv(str(executable), [str(executable), "portal-passwords", verb])
            finally:
                os._exit(127)

    def receive(self, deadline):
        remaining = deadline - time.monotonic()
        if remaining <= 0 or not select.select([self.fd], [], [], remaining)[0]:
            raise RuntimeError("portal terminal response timed out")
        try:
            chunk = os.read(self.fd, 4096)
        except OSError as error:
            if error.errno != errno.EIO:
                raise
            chunk = b""
        self.transcript.extend(chunk)
        return bool(chunk)

    def expect(self, text):
        expected = text.encode("ascii")
        deadline = time.monotonic() + 8
        while expected not in self.transcript:
            if not self.receive(deadline):
                raise RuntimeError("portal terminal exited before the expected prompt")

    def send(self, value):
        os.write(self.fd, value + b"\n")

    def hidden(self, canary):
        deadline = time.monotonic() + 5
        while termios.tcgetattr(self.fd)[3] & termios.ECHO:
            if time.monotonic() >= deadline:
                raise RuntimeError("password prompt left terminal echo enabled")
            time.sleep(0.01)
        self.send(canary)

    def wait(self):
        deadline = time.monotonic() + 10
        while self.receive(deadline):
            pass
        _, status = os.waitpid(self.pid, 0)
        self.pid = None
        if status != 0:
            raise RuntimeError("portal terminal returned a failure")
        if any(value in self.transcript for value in self.scope):
            raise RuntimeError("a synthetic password reached the terminal transcript")
        self.transcript[:] = b"\x00" * len(self.transcript)

    def __enter__(self):
        return self

    def __exit__(self, *_):
        try:
            if self.pid is not None:
                try:
                    os.kill(self.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
                os.waitpid(self.pid, 0)
        finally:
            os.close(self.fd)
            self.transcript[:] = b"\x00" * len(self.transcript)


def identify(terminal):
    terminal.expect("Portal HTTPS origin:")
    terminal.send(b"https://careers.example.test")
    terminal.expect("Tenant key")
    terminal.send(b"north")
    terminal.expect("Exact account:")
    terminal.send(b"Candidate")


def select_account(terminal):
    terminal.expect("Search by site")
    terminal.send(b"Candidate")
    terminal.expect("Select a number")
    terminal.send(b"1")


def check_present(executable, canaries):
    with Terminal(executable, "check", canaries) as terminal:
        select_account(terminal)
        terminal.expect("Password available in the system credential store.")
        terminal.wait()


def manage(executable):
    canaries = [secrets.token_urlsafe(24).encode("ascii") for _ in range(2)]
    try:
        with Terminal(executable, "add", canaries) as terminal:
            identify(terminal)
            terminal.expect("Portal password (input hidden):")
            terminal.hidden(canaries[0])
            terminal.expect("Password available in the system credential store.")
            terminal.wait()

        check_present(executable, canaries)
        for verb, status in (
            ("disable", "Local sign-in disabled."),
            ("enable", "Local sign-in enabled."),
            ("replace", "Password available in the system credential store."),
        ):
            with Terminal(executable, verb, canaries) as terminal:
                select_account(terminal)
                if verb == "replace":
                    terminal.expect("Portal password (input hidden):")
                    terminal.hidden(canaries[1])
                terminal.expect(status)
                terminal.wait()

        # A check reports cleanup pending unless the retired password is absent.
        check_present(executable, canaries)
        for answer in (b"no", b"yes"):
            with Terminal(executable, "remove", canaries) as terminal:
                select_account(terminal)
                terminal.expect("Type yes to confirm:")
                terminal.send(answer)
                if answer == b"yes":
                    terminal.expect("Local sign-in removed.")
                terminal.wait()
            if answer == b"no":
                check_present(executable, canaries)
        with Terminal(executable, "list", canaries) as terminal:
            terminal.expect("Search by site")
            terminal.send(b"")
            terminal.expect("No portal accounts match this page.")
            terminal.wait()

        piped = subprocess.run(
            [str(executable), "portal-passwords", "add"],
            input=canaries[0], capture_output=True, timeout=5, check=False,
        )
        if piped.returncode == 0 or b"interactive terminal" not in piped.stderr:
            raise RuntimeError("redirected portal input was not refused")
        if any(value in piped.stdout or value in piped.stderr for value in canaries):
            raise RuntimeError("a synthetic password reached redirected output")
    except Exception:
        # Only the single synthetic entry in the isolated build may be present.
        try:
            with Terminal(executable, "remove", canaries) as terminal:
                select_account(terminal)
                terminal.expect("Type yes to confirm:")
                terminal.send(b"yes")
                terminal.wait()
        except RuntimeError:
            pass
        raise


def verify_source(root, expected):
    def git(*args):
        return subprocess.check_output(["git", *args], cwd=root, text=True).strip()

    if expected != git("rev-parse", "HEAD") or git("status", "--porcelain"):
        raise RuntimeError("qualification needs a clean checkout of the exact source pin")


def verify_macos(executable, target):
    from macos_keychain import CustodyError, disposable_keychain

    lifecycle = "not run"
    try:
        with disposable_keychain(target):
            try:
                manage(executable)
            except (OSError, RuntimeError, subprocess.SubprocessError):
                lifecycle = "failed"
            else:
                lifecycle = "passed"
    except CustodyError as error:
        print(f"Portal terminal lifecycle {lifecycle}.", file=sys.stderr)
        raise SystemExit(f"Temporary Keychain custody failed. {error}.") from None
    except OSError:
        raise SystemExit("Temporary Keychain custody unavailable.") from None

    print("Temporary Keychain preferences restored and temporary file removed.")
    if lifecycle != "passed":
        raise SystemExit(f"Portal terminal lifecycle {lifecycle}.")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--target-dir", type=Path, required=True,
                        help="external Cargo build directory")
    parser.add_argument("--expected-commit", help="full commit ID of the clean checkout")
    parser.add_argument("--disposable-macos-session", action="store_true",
                        help="allow temporary changes to a disposable user's Keychain preferences")
    args = parser.parse_args()
    if not sys.platform.startswith("linux") and sys.platform != "darwin":
        raise RuntimeError("this verifier needs Linux or macOS")
    root = Path(__file__).resolve().parents[2]
    target = args.target_dir.resolve()
    if target.is_relative_to(root) or not (root / "dist/index.html").is_file():
        raise RuntimeError("use an external target directory and build the frontend first")
    if sys.platform == "darwin" and not (args.disposable_macos_session and args.expected_commit):
        parser.error("macOS requires --expected-commit and --disposable-macos-session")
    if args.expected_commit:
        verify_source(root, args.expected_commit)
    identifier = "com.ejupilabs.kareero.portal-qualification." + str(uuid.uuid4())
    build_env = dict(os.environ, TAURI_CONFIG=json.dumps({"identifier": identifier}))
    subprocess.run(
        ["cargo", "build", "--locked", "--manifest-path", str(root / "src-tauri/Cargo.toml"),
         "--target-dir", str(target), "--bin", "kareero-cli", "--features", "owned-portal-qualification"],
        cwd=root, env=build_env, check=True,
    )
    executable = target / "debug/kareero-cli"
    if sys.platform == "darwin":
        verify_macos(executable, target)
    else:
        manage(executable)
    print("Portal terminal lifecycle passed with protected input and isolated OS storage.")


if __name__ == "__main__":
    main()
