#!/usr/bin/env python3
"""Exercise the installed terminal helper in a disposable credential-store session."""

import argparse
from contextlib import closing
import errno
import json
import os
from pathlib import Path
import pty
import select
import shlex
import shutil
import signal
import sqlite3
import subprocess
import sys
import termios
import time
import uuid

SERVICE = "com.ejupilabs.kareero.connections"
HELPER = "kareero-connection-secret"
PROMPT = b"OpenAI API key (input hidden): "
SECURITY = "/usr/bin/security"


class Evidence:
    def __init__(self):
        self.phase = "PREFLIGHT"
        self.disconnect = "NOT_ATTEMPTED"

    def refusal(self, error):
        if isinstance(error, CheckFailure):
            reason = error.reason
        elif isinstance(error, (TimeoutError, subprocess.TimeoutExpired)):
            reason = "TIMEOUT"
        elif isinstance(error, (OSError, sqlite3.Error)):
            reason = "UNAVAILABLE"
        elif isinstance(error, (ValueError, KeyError, TypeError)):
            reason = "MALFORMED"
        elif isinstance(error, AssertionError):
            reason = "REFUSED"
        else:
            reason = "UNEXPECTED"
        return {"schema": "installed-connection-secret-v1", "outcome": "INCOMPLETE", "phase": self.phase,
                "reason": reason, "disconnect": self.disconnect}


class CheckFailure(Exception):
    def __init__(self, reason):
        self.reason = reason


def require(condition, reason):
    if not condition:
        raise CheckFailure(reason)


def run(args):
    return subprocess.run(args, stdin=subprocess.DEVNULL, capture_output=True, timeout=15)


def hidden_entry(args, secret, evidence):
    evidence.phase = "PTY_START"
    child, terminal = pty.fork()
    if child == 0:
        try:
            os.execv(args[0], args)
        except OSError:
            os._exit(127)
    evidence.phase = "PROMPT"
    result = bytearray()
    sent = False
    reaped = False
    try:
        deadline = time.monotonic() + 25
        while time.monotonic() < deadline:
            if select.select([terminal], [], [], 0.05)[0]:
                try:
                    chunk = os.read(terminal, 4096)
                except OSError as error:
                    if error.errno != errno.EIO:
                        raise
                    chunk = b""
                if not chunk:
                    break
                result.extend(chunk)
                require(secret not in result, "ECHO_DETECTED")
                require(len(result) <= 8192, "MALFORMED")
            if not sent and PROMPT in result and not (termios.tcgetattr(terminal)[3] & termios.ECHO):
                os.write(terminal, secret + b"\n")
                sent = True
                evidence.phase = "CONFIGURE"
        else:
            raise TimeoutError
        while time.monotonic() < deadline:
            settled, status = os.waitpid(child, os.WNOHANG)
            if settled:
                break
            time.sleep(0.01)
        else:
            raise TimeoutError
        reaped = True
        require(sent and os.waitstatus_to_exitcode(status) == 0, "REFUSED")
        return json.loads(bytes(result).split(PROMPT, 1)[1].strip())
    finally:
        os.close(terminal)
        if not reaped:
            try:
                os.kill(child, signal.SIGKILL)
            except ProcessLookupError:
                pass
            os.waitpid(child, 0)


def default_keychain(keychain, evidence):
    evidence.phase = "KEYCHAIN_DEFAULT"
    found = run([SECURITY, "default-keychain", "-d", "user"])
    require(found.returncode == 0, "REFUSED")
    paths = shlex.split(found.stdout.decode())
    require(len(paths) == 1 and Path(paths[0]).is_absolute(), "MALFORMED")
    require(Path(paths[0]).resolve() == keychain, "MISMATCH")


def lookup(reference, keychain, evidence, phase):
    if keychain is not None:
        default_keychain(keychain, evidence)
    evidence.phase = phase
    if keychain is None:
        owner = run(["gdbus", "call", "--session", "--dest", "org.freedesktop.DBus", "--object-path",
                     "/org/freedesktop/DBus", "--method", "org.freedesktop.DBus.GetNameOwner", "org.freedesktop.secrets"])
        assert owner.returncode == 0, "The isolated Secret Service is unavailable"
        return run(["secret-tool", "lookup", "service", SERVICE, "username", reference])
    command = [SECURITY, "find-generic-password", "-s", SERVICE, "-a", reference]
    if phase == "VAULT_VALUE":
        command.append("-w")
    return run([*command, keychain])


def switch_with_stored_credential(helper, store, reference, secret, recovery_installer, evidence):
    status = run(["kareero-distribution", "status"])
    assert status.returncode == 0
    installed = json.loads(status.stdout)
    assert installed["previous"] and installed["previous"]["revision"] != installed["revision"]
    data = store.read_bytes()
    binary = Path(helper).read_bytes()
    older = run(["kareero-distribution", "rollback"])
    assert older.returncode == 0 and json.loads(older.stdout)["revision"] == installed["previous"]["revision"]
    assert shutil.which(HELPER) is None and store.read_bytes() == data
    found = lookup(reference, None, evidence, "VAULT_VALUE")
    assert found.returncode == 0 and found.stdout.strip() == secret
    restored = run([recovery_installer, "rollback"])
    assert restored.returncode == 0 and json.loads(restored.stdout)["revision"] == installed["revision"]
    assert shutil.which(HELPER) == helper and Path(helper).read_bytes() == binary and store.read_bytes() == data
    found = lookup(reference, None, evidence, "VAULT_VALUE")
    assert found.returncode == 0 and found.stdout.strip() == secret


def verify(helper, store, keychain, recovery_installer, evidence):
    evidence.phase = "PREFLIGHT"
    assert os.getuid() == os.geteuid() != 0 and not store.exists() and store.parent.is_dir()
    secret = ("synthetic-private-fixture-" + uuid.uuid4().hex).encode()
    result = hidden_entry([helper, "add-openai", "--store", store, "--model", "synthetic-model"], secret, evidence)
    evidence.phase = "CONFIGURE"
    require(result["outcome"] == "configured", "REFUSED")
    connection = result["connection"]
    args = [helper, "disconnect", "--store", store, "--id", connection["id"],
            "--generation", connection["generation"]]
    reference = None
    primary = None
    try:
        evidence.phase = "CATALOG"
        with closing(sqlite3.connect(store.as_uri() + "?mode=ro", uri=True)) as db:
            (saved_id, generation, config), = db.execute(
                "SELECT id, generation, config FROM provider_connections WHERE active = 1"
            ).fetchall()
        require((saved_id, generation) == (connection["id"], connection["generation"]), "MISMATCH")
        reference = json.loads(config)["route"]["credential_ref"]
        if keychain is not None:
            metadata = lookup(reference, keychain, evidence, "VAULT_METADATA")
            require(metadata.returncode == 0, "REFUSED")
        found = lookup(reference, keychain, evidence, "VAULT_VALUE")
        require(found.returncode == 0, "REFUSED")
        require(found.stdout.strip() == secret, "MISMATCH")
        if recovery_installer:
            switch_with_stored_credential(helper, store, reference, secret, recovery_installer, evidence)
    except BaseException as failure:
        primary = failure
    primary_phase = evidence.phase
    evidence.phase = "DISCONNECT"
    evidence.disconnect = "INCOMPLETE"
    try:
        removed = run(args)
        require(secret not in removed.stdout + removed.stderr, "ECHO_DETECTED")
        require(removed.returncode == 0 and json.loads(removed.stdout)["outcome"] == "disconnected", "REFUSED")
        if reference is not None:
            missing = lookup(reference, keychain, evidence, "VAULT_ABSENCE")
            require(missing.returncode == (44 if keychain else 1) and not missing.stdout, "REFUSED")
            evidence.disconnect = "PASS"
    except Exception:
        if primary is None:
            raise
    if primary is not None:
        evidence.phase = primary_phase
        raise primary
    evidence.phase = "CATALOG_CLEAN"
    with closing(sqlite3.connect(store.as_uri() + "?mode=ro", uri=True)) as db:
        assert db.execute("SELECT count(*) FROM provider_connections WHERE active = 1").fetchone() == (0,)
    for leaf in store.parent.glob("provider-connections*sqlite3*"):
        assert secret not in leaf.read_bytes(), "Credential appeared in connection storage"
    evidence.phase = "ACTION_STATUS"
    status = run([helper, "status", "--store", store])
    assert status.returncode == 0 and json.loads(status.stdout)["state"] == "none"
    result = {"system": sys.platform, "installedHelper": True, "hiddenInput": True,
              "vaultRoundTrip": True, "removed": True, "catalogSecretAbsent": True}
    if recovery_installer:
        result["credentialRetainedAcrossProgramSwitches"] = True
    print(json.dumps(result))


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--store", type=Path, required=True, help="New catalog in the disposable profile")
    parser.add_argument("--app", type=Path, help="Installed macOS app path")
    parser.add_argument("--keychain", type=Path, help="Disposable macOS default keychain")
    parser.add_argument("--recovery-installer", type=Path, help="Installer from a verified newer Linux archive")
    args = parser.parse_args(argv)
    evidence = Evidence()
    try:
        if sys.platform == "linux" and args.app is None and args.keychain is None:
            assert os.environ.get("DBUS_SESSION_BUS_ADDRESS") and os.environ.get("XDG_DATA_HOME")
            helper = shutil.which(HELPER)
            assert helper and Path(helper) == Path.home() / ".local/bin" / HELPER
            keychain = None
        elif sys.platform == "darwin" and args.app and args.keychain and args.recovery_installer is None:
            app = args.app.resolve(strict=True)
            helper = app / "Contents/MacOS" / HELPER
            keychain = args.keychain.resolve(strict=True)
            require(helper.is_file() and os.access(helper, os.X_OK), "UNAVAILABLE")
            evidence.phase = "BUNDLE_SIGNATURE"
            require(run(["/usr/bin/codesign", "--verify", "--deep", "--strict", app]).returncode == 0, "REFUSED")
            default_keychain(keychain, evidence)
        else:
            raise CheckFailure("REFUSED")
        recovery = args.recovery_installer.resolve(strict=True) if args.recovery_installer else None
        verify(helper, args.store.resolve(), keychain, recovery, evidence)
    except Exception as error:
        print(json.dumps(evidence.refusal(error)))
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
