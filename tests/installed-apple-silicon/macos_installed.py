#!/usr/bin/env python3
"""Check Finder-style package adoption, CLI persistence and program recovery on a fresh hosted Apple Silicon user."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import plistlib
import stat
import subprocess
import sys
import tempfile
import time
import uuid
import zipfile

from disposable_keychain import disposable_keychain, KeychainCleanupError


class SecureEntryError(RuntimeError):
    def __init__(self, functional, cleanup):
        super().__init__("Installed secure-entry verification unavailable")
        self.functional = functional
        self.cleanup = cleanup
        self.rollback = "NOT_ATTEMPTED"


def recover_after_secure_entry(failure, recovery):
    if failure and (failure.functional["phase"] == "KEYCHAIN_SETUP" or
                    failure.cleanup not in {"RESTORED_AND_REMOVED", "IDENTITY_UNVERIFIED", "DELETE_UNAVAILABLE"}):
        raise failure from None
    try:
        result = recovery()
    except Exception:
        if failure:
            failure.rollback = "INCOMPLETE"
            raise failure from None
        raise
    if failure:
        failure.rollback = "PASS"
        raise failure from None
    return result


def parse_diagnostic(data):
    invalid = {"phase": "VERIFIER_RECEIPT", "result": "INVALID"}
    if not isinstance(data, bytes) or len(data) > 4096:
        return invalid
    def unique_pairs(pairs):
        value = {}
        for key, item in pairs:
            if key in value:
                raise ValueError("duplicate key")
            value[key] = item
        return value
    try:
        value = json.loads(data, object_pairs_hook=unique_pairs)
    except (ValueError, UnicodeError):
        return invalid
    phases = {"PREFLIGHT", "BUNDLE_SIGNATURE", "KEYCHAIN_DEFAULT", "PTY_START", "PROMPT", "CONFIGURE",
              "CATALOG", "VAULT_METADATA", "VAULT_VALUE", "DISCONNECT", "VAULT_ABSENCE", "CATALOG_CLEAN", "ACTION_STATUS"}
    reasons = {"UNAVAILABLE", "TIMEOUT", "REFUSED", "MALFORMED", "MISMATCH", "ECHO_DETECTED", "UNEXPECTED"}
    if (not isinstance(value, dict) or set(value) != {"schema", "outcome", "phase", "reason", "disconnect"}
            or any(not isinstance(item, str) for item in value.values())
            or value["schema"] != "installed-connection-secret-v1" or value["outcome"] != "INCOMPLETE"
            or value["phase"] not in phases or value["reason"] not in reasons
            or value["disconnect"] not in {"NOT_ATTEMPTED", "PASS", "INCOMPLETE"}):
        return invalid
    return {"phase": value["phase"], "result": value["reason"], "disconnect": value["disconnect"]}


def check(ok, why):
    if not ok:
        raise RuntimeError(why)


def cmd(*args, data=None, ok=True, timeout=30):
    result = subprocess.run(args, input=data, capture_output=True, timeout=timeout)
    if ok:
        check(result.returncode == 0, f"{Path(args[0]).name} exit {result.returncode}: {result.stderr[-300:]!r}")
    return result


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def extract(archive, expected, target):
    check(sha(archive) == expected, "The builder's exact archive digest is required.")
    with zipfile.ZipFile(archive) as z:
        entries = z.infolist()
        check(0 < len(entries) < 1000 and sum(f.file_size for f in entries) < 256 * 1024 * 1024, "Unexpected archive size.")
        for item in entries:
            p = Path(item.filename)
            check(not p.is_absolute() and ".." not in p.parts and p.parts[0] in ("Kareero.app", "__MACOSX")
                  and not stat.S_ISLNK(item.external_attr >> 16), "Unexpected app archive layout.")
    cmd("ditto", "-x", "-k", archive, target)
    app = target / "Kareero.app"
    check(app.is_dir() and not app.is_symlink(), "Kareero.app missing.")
    info = plistlib.loads((app / "Contents/Info.plist").read_bytes())
    check(info["CFBundleIdentifier"] == "com.ejupilabs.kareero" and info["CFBundleExecutable"] == "kareero",
          "Unexpected application identity.")
    for name in ("kareero", "kareero-cli"):
        exe = app / "Contents/MacOS" / name
        check(exe.is_file() and not exe.is_symlink() and cmd("lipo", "-archs", exe).stdout.strip() == b"arm64",
              "Expected exact native programs.")
    cmd("codesign", "--verify", "--deep", "--strict", app)
    return app


def wait_for(probe, bundle, mode, seconds=15):
    until = time.monotonic() + seconds
    while time.monotonic() < until:
        result = cmd(probe, mode, bundle, ok=False)
        if result.returncode == 0:
            return result.stdout.strip()
        time.sleep(0.2)
    raise RuntimeError(f"Native {mode} observation did not qualify.")


def open_and_close(probe, bundle):
    cmd(probe, "ready", bundle)
    cmd("open", "-n", bundle)
    identity = wait_for(probe, bundle, "window").split()
    check(len(identity) == 2 and all(value.isdigit() for value in identity), "Invalid window process identity.")
    pid, launch_time_bits = map(int, identity)
    check(0 < pid < 2**31 and 0 < launch_time_bits < 2**64, "Invalid window process identity.")
    cmd(probe, "quit", bundle, str(pid), str(launch_time_bits))
    wait_for(probe, bundle, "ready")
    check(cmd("ps", "-p", str(pid), "-o", "pid=", ok=False).returncode == 1, "Original process is still present.")
    return {"pid": pid, "windowObserved": True, "sameProcessGeneration": True, "normalQuitAndOriginalProcessAbsent": True}


def verify_secure_entry(app, stage, verifier):
    helper = app / "Contents/MacOS/kareero-connection-secret"
    check(helper.is_file() and not helper.is_symlink(), "Installed helper is not native Apple Silicon.")
    try:
        architecture = cmd("lipo", "-archs", helper, ok=False)
    except (OSError, subprocess.SubprocessError):
        raise RuntimeError("Installed helper architecture unavailable.") from None
    check(architecture.returncode == 0 and architecture.stdout.strip() == b"arm64",
          "Installed helper is not native Apple Silicon.")
    check(verifier.is_file() and not verifier.is_symlink(), "Installed helper verifier unavailable.")
    profile = stage / "secure-profile"
    profile.mkdir(mode=0o700)
    functional = {"phase": "KEYCHAIN_SETUP", "result": "UNAVAILABLE"}
    cleanup = "RESTORED_AND_REMOVED"
    receipt = None
    try:
        with disposable_keychain(stage) as keychain:
            try:
                checked = subprocess.run([sys.executable, verifier, "--app", app, "--keychain", keychain,
                                          "--store", profile / "provider-connections.sqlite3"],
                                         stdin=subprocess.DEVNULL, capture_output=True, timeout=120)
                if checked.returncode == 1:
                    functional = parse_diagnostic(checked.stdout)
                elif checked.returncode != 0:
                    functional = {"phase": "VERIFIER", "result": "UNAVAILABLE"}
                else:
                    receipt = json.loads(checked.stdout)
                    facts = ("installedHelper", "hiddenInput", "vaultRoundTrip", "removed", "catalogSecretAbsent")
                    if not (isinstance(receipt, dict) and set(receipt) == {"system", *facts} and
                            receipt["system"] == "darwin" and all(receipt[name] is True for name in facts)):
                        functional = {"phase": "VERIFIER_RECEIPT", "result": "INVALID"}
                    else:
                        functional = {"phase": "VERIFIER", "result": "PASS"}
            except subprocess.TimeoutExpired:
                functional = {"phase": "VERIFIER", "result": "TIMEOUT"}
            except (OSError, subprocess.SubprocessError, ValueError, UnicodeError):
                functional = {"phase": "VERIFIER", "result": "UNAVAILABLE"}
            except Exception:
                functional = {"phase": "VERIFIER", "result": "UNEXPECTED"}
    except KeychainCleanupError as error:
        cleanup = (error.code if isinstance(error.code, str) and error.code in
                   {"RESTORE_UNAVAILABLE", "IDENTITY_UNVERIFIED", "DELETE_UNAVAILABLE"} else "CLEANUP_UNAVAILABLE")
    except Exception:
        cleanup = "SETUP_UNAVAILABLE"
    if functional["result"] != "PASS" or cleanup != "RESTORED_AND_REMOVED":
        raise SecureEntryError(functional, cleanup) from None
    return receipt


def verify(args):
    check(sys.platform == "darwin" and platform.machine() == "arm64" and os.getuid() == os.geteuid() != 0
          and os.environ.get("RUNNER_ENVIRONMENT") == "github-hosted" and os.environ.get("GITHUB_ACTIONS") == "true",
          "Run only in a fresh standard hosted Apple Silicon user account.")
    import pwd

    home = Path.home()
    check(home == Path(pwd.getpwuid(os.getuid()).pw_dir) and home.is_dir() and not home.is_symlink(),
          "HOME must be the real disposable account's home.")
    ident = "com.ejupilabs.kareero"
    data = home / "Library/Application Support" / ident
    apps = home / "Applications"
    if not apps.exists():
        apps.mkdir(mode=0o700)
    check(apps.is_dir() and apps.stat().st_uid == os.getuid() and not apps.is_symlink(), "Unowned Applications.")
    app = apps / "Kareero.app"
    check(not os.path.lexists(data) and not os.path.lexists(app), "Expected absent app and data on this disposable user.")
    with tempfile.TemporaryDirectory(prefix=".kareero-owned-", dir=apps) as tmp:
        stage = Path(tmp)
        stage.chmod(0o700)
        probe = stage / "installed-window"
        cmd("swiftc", Path(__file__).with_name("installed_window.swift"), "-o", probe, timeout=120)
        cmd(probe, "ready", app)
        src = []
        for pos, archive, pin in (("earlier", args.earlier, args.earlier_sha256), ("later", args.later, args.later_sha256)):
            folder = stage / pos
            folder.mkdir(mode=0o700)
            src.append(extract(archive, pin, folder))
        before, after = src
        check(sha(before / "Contents/MacOS/kareero") != sha(after / "Contents/MacOS/kareero"), "Expected distinct programs.")
        before.rename(app)
        owned = {app.stat().st_ino, after.stat().st_ino}
        saved = stage / "Previous.app"
        broken = stage / "Damaged.app"
        try:
            first_window = open_and_close(probe, app)
            proposal = {"version": 1, "requestId": str(uuid.uuid4()), "title": "Synthetic Apple upgrade",
                        "aim": "Keep this local draft while switching application versions."}
            def draft():
                return json.loads(cmd(app / "Contents/MacOS/kareero-cli", "setup", "draft-goal",
                                      data=json.dumps(proposal).encode()).stdout)
            receipt = draft()
            check(receipt["requestId"] == proposal["requestId"] and receipt["status"] == "pending" and
                  receipt["title"] == proposal["title"] and receipt["aim"] == proposal["aim"] and
                  uuid.UUID(receipt["goalId"]), "Unexpected draft receipt.")
            db = data / "goal-drafts.sqlite3"
            def snapshot():
                return db.stat().st_dev, db.stat().st_ino, sha(db)
            captured = snapshot()
            app.rename(saved)
            try:
                after.rename(app)
            except OSError:
                saved.rename(app)
                raise
            check(snapshot() == captured and draft() == receipt, "Upgrade lost draft identity.")
            next_window = open_and_close(probe, app)
            secure_failure = None
            try:
                secure_entry = verify_secure_entry(app, stage, args.helper_verifier)
            except SecureEntryError as error:
                secure_failure = error
            def rollback():
                # Damage only the disposable candidate bundle to exercise explicit recovery.
                cli = app / "Contents/MacOS/kareero-cli"
                with cli.open("r+b") as f:
                    f.write(b"BAD!")
                check(cmd("codesign", "--verify", "--strict", cli, ok=False).returncode != 0, "Damage was missed.")
                app.rename(broken)
                saved.rename(app)
                cmd("codesign", "--verify", "--deep", "--strict", app)
                check(snapshot() == captured and draft() == receipt, "Restored program does not see the original draft.")
                return open_and_close(probe, app)
            final_window = recover_after_secure_entry(secure_failure, rollback)
            return {"platform": platform.platform(), "earlier": args.earlier_sha256, "later": args.later_sha256,
                    "finderBundleId": ident, "originalDataAndCliReceipt": "retained", "damagedProgramRecovery": True,
                    "installedWindows": [first_window, next_window, final_window], "signature": "local ad hoc",
                    "secureEntry": secure_entry, "notarization": "not performed",
                    "browserPairing": "not available in this package"}
        finally:
            # Remove only the exact bundle adopted from these owned archives.
            if (app.is_dir() and not app.is_symlink() and app.stat().st_ino in owned
                    and cmd(probe, "ready", app, ok=False).returncode == 0):
                app.rename(stage / "Installed-at-handback.app")
            # Leave synthetic default-user data to disposable-runner reclamation.


if __name__ == "__main__":
    p = argparse.ArgumentParser(description=__doc__)
    for name in ("earlier", "later"):
        p.add_argument("--" + name, type=Path, required=True)
        p.add_argument("--" + name + "-sha256", required=True)
    p.add_argument("--helper-verifier", type=Path, required=True)
    try:
        print(json.dumps(verify(p.parse_args()), indent=2))
    except SecureEntryError as error:
        print(json.dumps({"schema": "installed-macos-secure-entry-diagnostic-v1",
                          "functional": error.functional, "cleanup": error.cleanup, "rollback": error.rollback}))
        raise SystemExit(1) from None
    except Exception:
        print(json.dumps({"schema": "installed-macos-secure-entry-diagnostic-v1",
                          "functional": {"phase": "CARRIER", "result": "UNAVAILABLE"},
                          "cleanup": "UNKNOWN", "rollback": "NOT_ATTEMPTED"}))
        raise SystemExit(1) from None
