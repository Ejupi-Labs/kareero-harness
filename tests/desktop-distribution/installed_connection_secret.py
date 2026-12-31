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
CATALOG = "provider-connections.sqlite3"


def run(args):
    return subprocess.run(args, stdin=subprocess.DEVNULL, capture_output=True, timeout=15)


def hidden_entry(args, secret, expected_exit=0):
    """Type one value at the hidden prompt. Return the JSON result and the sentence after it."""
    child, terminal = pty.fork()
    if child == 0:
        os.execv(args[0], args)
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
                assert len(result) <= 8192 and secret not in result, "Unexpected terminal output"
            if not sent and PROMPT in result and not (termios.tcgetattr(terminal)[3] & termios.ECHO):
                os.write(terminal, secret + b"\n")
                sent = True
        else:
            raise RuntimeError("Installed hidden prompt did not settle")
        while time.monotonic() < deadline:
            settled, status = os.waitpid(child, os.WNOHANG)
            if settled:
                break
            time.sleep(0.01)
        else:
            raise RuntimeError("Installed helper did not exit")
        reaped = True
        assert sent and os.waitstatus_to_exitcode(status) == expected_exit, "Unexpected installed setup exit"
        printed = [line.strip() for line in bytes(result).split(PROMPT, 1)[1].splitlines() if line.strip()]
        assert len(printed) == 2 and printed[0].startswith(b"{"), "Expected one result and one sentence"
        return json.loads(printed[0]), printed[1]
    finally:
        os.close(terminal)
        if not reaped:
            try:
                os.kill(child, signal.SIGKILL)
            except ProcessLookupError:
                pass
            os.waitpid(child, 0)


def lookup(reference, keychain):
    if keychain is None:
        owner = run(["gdbus", "call", "--session", "--dest", "org.freedesktop.DBus", "--object-path",
                     "/org/freedesktop/DBus", "--method", "org.freedesktop.DBus.GetNameOwner", "org.freedesktop.secrets"])
        assert owner.returncode == 0, "The isolated Secret Service is unavailable"
        return run(["secret-tool", "lookup", "service", SERVICE, "username", reference])
    default = run(["security", "default-keychain"])
    assert default.returncode == 0 and Path(default.stdout.decode().strip().strip('"')).resolve() == keychain
    return run(["security", "find-generic-password", "-s", SERVICE, "-a", reference, "-w", keychain])


def switch_with_stored_credential(helper, store, reference, secret, recovery_installer):
    status = run(["kareero-distribution", "status"])
    assert status.returncode == 0
    installed = json.loads(status.stdout)
    assert installed["previous"] and installed["previous"]["revision"] != installed["revision"]
    data = store.read_bytes()
    binary = Path(helper).read_bytes()
    older = run(["kareero-distribution", "rollback"])
    assert older.returncode == 0 and json.loads(older.stdout)["revision"] == installed["previous"]["revision"]
    assert shutil.which(HELPER) is None and store.read_bytes() == data
    found = lookup(reference, None)
    assert found.returncode == 0 and found.stdout.strip() == secret
    restored = run([recovery_installer, "rollback"])
    assert restored.returncode == 0 and json.loads(restored.stdout)["revision"] == installed["revision"]
    assert shutil.which(HELPER) == helper and Path(helper).read_bytes() == binary and store.read_bytes() == data
    found = lookup(reference, None)
    assert found.returncode == 0 and found.stdout.strip() == secret


def refused_stores(helper, store):
    """Another folder or file name is refused before any prompt, with nothing created."""
    for path, start in ((store.parent / "absent-folder" / CATALOG, b"Kareero has no data folder at "),
                        (store.parent / "another-name.sqlite3", b"The store must be the file ")):
        refused = run([helper, "add-openai", "--store", path, "--model", "synthetic-model"])
        assert refused.returncode != 0 and not refused.stdout, "Unusable store was accepted"
        assert refused.stderr.startswith(start) and PROMPT not in refused.stderr, "Unexpected refusal"
        assert not path.exists() and path.parent.exists() == (path.parent == store.parent)


def unusable_key(helper, store):
    """A key with a space is refused, leaves nothing to review and does not block a retry."""
    value = ("synthetic unusable " + uuid.uuid4().hex).encode()
    result, sentence = hidden_entry([helper, "add-openai", "--store", store, "--model", "synthetic-model"],
                                    value, expected_exit=1)
    assert result["outcome"] == "secret_unusable" and result["connection"] is None
    assert sentence.startswith(b"The key was empty"), "Unexpected sentence"
    status = run([helper, "status", "--store", store])
    assert status.returncode == 0 and json.loads(status.stdout)["state"] == "none"


def verify(helper, store, keychain, recovery_installer):
    assert os.getuid() == os.geteuid() != 0 and not store.exists() and store.parent.is_dir()
    refused_stores(helper, store)
    unusable_key(helper, store)
    secret = ("synthetic-private-fixture-" + uuid.uuid4().hex).encode()
    result, sentence = hidden_entry([helper, "add-openai", "--store", store, "--model", "synthetic-model"], secret)
    assert result["outcome"] == "configured" and sentence.startswith(b"Connected. ")
    connection = result["connection"]
    args = [helper, "disconnect", "--store", store, "--id", connection["id"],
            "--generation", connection["generation"]]
    try:
        with closing(sqlite3.connect(store.as_uri() + "?mode=ro", uri=True)) as db:
            (saved_id, generation, config), = db.execute(
                "SELECT id, generation, config FROM provider_connections WHERE active = 1"
            ).fetchall()
        assert (saved_id, generation) == (connection["id"], connection["generation"])
        reference = json.loads(config)["route"]["credential_ref"]
        found = lookup(reference, keychain)
        assert found.returncode == 0 and found.stdout.strip() == secret, "Vault entry did not match"
        if recovery_installer:
            switch_with_stored_credential(helper, store, reference, secret, recovery_installer)
    finally:
        removed = run(args)
        assert secret not in removed.stdout + removed.stderr
        assert removed.returncode == 0 and json.loads(removed.stdout)["outcome"] == "disconnected"
    missing = lookup(reference, keychain)
    assert missing.returncode == (44 if keychain else 1) and not missing.stdout, "Vault entry still accessible"
    with closing(sqlite3.connect(store.as_uri() + "?mode=ro", uri=True)) as db:
        assert db.execute("SELECT count(*) FROM provider_connections WHERE active = 1").fetchone() == (0,)
    for leaf in store.parent.glob("provider-connections*sqlite3*"):
        assert secret not in leaf.read_bytes(), "Credential appeared in connection storage"
    status = run([helper, "status", "--store", store])
    assert status.returncode == 0 and json.loads(status.stdout)["state"] == "none"
    result = {"system": sys.platform, "installedHelper": True, "hiddenInput": True,
              "vaultRoundTrip": True, "removed": True, "catalogSecretAbsent": True,
              "refusedStore": True, "retryAfterFailure": True}
    if recovery_installer:
        result["credentialRetainedAcrossProgramSwitches"] = True
    print(json.dumps(result))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--store", type=Path, required=True, help="New catalog in the disposable profile")
    parser.add_argument("--app", type=Path, help="Installed macOS app path")
    parser.add_argument("--keychain", type=Path, help="Disposable macOS default keychain")
    parser.add_argument("--recovery-installer", type=Path, help="Installer from a verified newer Linux archive")
    args = parser.parse_args()
    if sys.platform == "linux" and args.app is None and args.keychain is None:
        assert os.environ.get("DBUS_SESSION_BUS_ADDRESS") and os.environ.get("XDG_DATA_HOME")
        helper = shutil.which(HELPER)
        assert helper and Path(helper) == Path.home() / ".local/bin" / HELPER
        keychain = None
    elif sys.platform == "darwin" and args.app and args.keychain and args.recovery_installer is None:
        app = args.app.resolve(strict=True)
        helper = app / "Contents/MacOS" / HELPER
        keychain = args.keychain.resolve(strict=True)
        assert run(["codesign", "--verify", "--deep", "--strict", app]).returncode == 0
        assert Path(run(["security", "default-keychain"]).stdout.decode().strip().strip('"')).resolve() == keychain
    else:
        parser.error("Use an isolated Linux Secret Service or supply the installed app and disposable default Keychain.")
    recovery = args.recovery_installer.resolve(strict=True) if args.recovery_installer else None
    verify(helper, args.store.resolve(), keychain, recovery)
