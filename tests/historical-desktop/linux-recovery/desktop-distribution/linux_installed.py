#!/usr/bin/env python3
"""Exercise two native Kareero packages as an ordinary user in an owned temporary XDG profile."""

import argparse
from dataclasses import dataclass
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shutil
import signal
import struct
import subprocess
import sys
import tarfile
import tempfile
import time
import uuid

NAMES = {"kareero", "kareero-cli", "kareero-listing-host", "linux_install.py",
         "pair_listing_browser.py", "kareero-mark.png", "release.json", "INSTALL.txt"}
ORIGIN = "chrome-extension://abcdefghijklmnopabcdefghijklmnop/"


def check(ok, message):
    if not ok:
        raise RuntimeError(message)


def digest(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def command(argv, env, data=None, ok=True):
    done = subprocess.run(argv, env=env, input=data, capture_output=True, timeout=30)
    check((done.returncode == 0) == ok, f"{Path(argv[0]).name} exit {done.returncode}: {done.stderr[-400:]!r}")
    return done.stdout


def unpack(archive, root):
    root.mkdir(mode=0o700)
    with tarfile.open(archive, "r:gz") as tar:
        seen = set()
        for item in tar:
            parts = item.name.split("/")
            check(len(parts) == 2 and parts[0] == archive.name[:-7] and parts[1] in NAMES and
                  parts[1] not in seen and item.isfile() and 0 < item.size <= 160 * 1024 * 1024, "Unexpected archive member.")
            seen.add(parts[1])
            target = root / parts[1]
            with tar.extractfile(item) as source, target.open("xb") as file:
                shutil.copyfileobj(source, file)
            target.chmod(0o700 if item.mode & 0o111 else 0o600)
        check(seen == NAMES, "Missing package member.")
    return json.loads((root / "release.json").read_bytes())["revision"]


def matched_library(mappings, library_files):
    for row in mappings:
        fields = row.split(None, 5)
        if len(fields) != 6 or "x" not in fields[1] or Path(fields[5]) not in library_files:
            continue
        major, minor = (int(value, 16) for value in fields[3].split(":"))
        if library_files[Path(fields[5])] == (major, minor, int(fields[4])):
            return Path(fields[5]).name
    raise RuntimeError("The installed process could not be tied to the system WebKitGTK library.")


def stock_webkit(pid, env):
    package = "libwebkit2gtk-4.1-0"
    library_files = {}
    for raw in command(["dpkg-query", "-L", package], env).decode().splitlines():
        path = Path(raw)
        if path.name.startswith("libwebkit2gtk-4.1.so."):
            path = path.resolve(strict=True)
            st = path.stat()
            library_files[path] = (os.major(st.st_dev), os.minor(st.st_dev), st.st_ino)
    mappings = (Path("/proc") / str(pid) / "maps").read_text().splitlines()
    return {"package": package, "version": command(["dpkg-query", "-W", "-f=${Version}", package], env).decode(),
            "library": matched_library(mappings, library_files)}


def visible_geometry(info):
    values = {}
    for row in info.splitlines():
        key, sep, value = row.strip().partition(":")
        if sep:
            values[key] = value.strip()
    check(values.get("Map State") == "IsViewable", "The installed window was not viewable.")
    width, height = (int(values[key]) for key in ("Width", "Height"))
    check(width > 0 and height > 0, "The installed window had an empty visible area.")
    return {"width": width, "height": height}


def adopt_descendants():
    import ctypes
    pr_set_child_subreaper = 36
    check(ctypes.CDLL(None, use_errno=True).prctl(pr_set_child_subreaper, 1, 0, 0, 0) == 0,
          "Could not adopt launched descendants.")


def executable_identity(path):
    resolved = path.resolve(strict=True)
    st = path.stat()
    return resolved, st.st_dev, st.st_ino


@dataclass(frozen=True)
class WindowOwner:
    xid: str
    pid: int
    start_ticks: int
    executable: tuple


def process_start(proc):
    # Field 22 follows the parenthesized process name, which may contain spaces and parentheses.
    return int((proc / "stat").read_text().rsplit(")", 1)[1].split()[19])


def window_owner(rows, executable, expected):
    if executable_identity(executable) != expected:
        return None
    candidates = []
    for row in rows:
        fields = row.split(None, 4)
        if len(fields) != 5 or fields[4] != "Kareero" or not fields[2].isdigit():
            continue
        pid = int(fields[2])
        proc = Path("/proc") / str(pid)
        try:
            start = process_start(proc)
            identity = executable_identity(proc / "exe")
            if proc.stat().st_uid == os.getuid() and identity == expected and process_start(proc) == start:
                candidates.append(WindowOwner(fields[0], pid, start, identity))
        except FileNotFoundError:
            continue
    return candidates[0] if len(candidates) == 1 else None


def xres_client(owner, env):
    helper = Path(__file__).resolve().parents[1] / "linux-desktop/x11-proof.py"
    client = int(command([sys.executable, "-B", helper, str(int(owner.xid, 16)), str(owner.pid), "--client-owner"], env))
    check(client > 0, "The original X11 client could not be verified.")
    return client


def close_original(owner, current, env, original_client=None):
    check(current == owner, "The original window, process generation or installed executable changed.")
    if original_client is not None:
        check(xres_client(owner, env) == original_client, "The original X11 client changed.")
    command(["wmctrl", "-ic", owner.xid], env)


def window_child(receipt_path, require_clean_exit=False):
    """Called exclusively under the isolated Xvfb/dbus created by this verifier."""
    env = os.environ.copy()
    runtime = Path(env["XDG_RUNTIME_DIR"])
    executable = Path(env["HOME"]) / ".local/bin/kareero"
    menu = Path(env["XDG_DATA_HOME"]) / "applications/com.ejupilabs.kareero.desktop"
    expected = executable_identity(executable)
    phases = {}
    def observed(phase, evidence):
        if require_clean_exit:
            phases[phase] = evidence
            staged = runtime / "installed-window.tmp"
            staged.write_text(json.dumps(phases))
            staged.replace(runtime / "installed-window.json")
    if require_clean_exit:
        # Gio may double-fork. Adopt its application so normal close can require its actual exit code.
        adopt_descendants()
    def windows():
        listing = subprocess.run(["wmctrl", "-lp"], env=env, capture_output=True, timeout=3)
        if listing.returncode == 0:
            return listing.stdout.decode().splitlines()
        if listing.returncode == 1 and b"Cannot get client list properties" in listing.stderr:
            return []
        raise RuntimeError("The X11 window list was unavailable.")
    with (runtime / "openbox.log").open("wb") as wm_log, (runtime / "desktop.log").open("wb") as app_log:
        wm = subprocess.Popen(["openbox"], stdout=wm_log, stderr=wm_log)
        owner = None
        try:
            for _ in range(50):
                if subprocess.run(["wmctrl", "-m"], capture_output=True).returncode == 0:
                    break
                time.sleep(0.1)
            else:
                raise RuntimeError("Owned window manager did not start.")
            # Gio launches the installed .desktop menu. It may return before the app starts.
            launch = subprocess.run(["gio", "launch", menu], stdout=app_log, stderr=app_log, timeout=10)
            check(launch.returncode == 0, "Installed desktop menu launch was rejected.")
            observed("gioLaunch", "returned")
            for _ in range(120):
                owner = window_owner(windows(), executable, expected)
                if owner:
                    break
                time.sleep(0.1)
            if not owner:
                with (runtime / "desktop.log").open("rb") as stream:
                    stderr = stream.read(16384).lower()
                diagnostic = next((name for token, name in [(b"creating new namespace", "namespace creation"),
                    (b"bwrap:", "bubblewrap"), (b"dbus-proxy", "D-Bus proxy"), (b"gio:", "Gio")]
                    if token in stderr), "no classified startup diagnostic")
                raise RuntimeError(f"No window bound to the exact installed executable ({diagnostic}).")
            extra = {}
            original_client = None
            if require_clean_exit:
                original_client = xres_client(owner, env)
                extra["viewableGeometry"] = visible_geometry(command(["xwininfo", "-id", owner.xid], env).decode())
                observed("ownedViewableWindow", extra["viewableGeometry"])
                extra["loadedWebKit"] = stock_webkit(owner.pid, env)
                observed("loadedWebKit", extra["loadedWebKit"])
            close_original(owner, window_owner(windows(), executable, expected), env, original_client)
            observed("windowCloseRequest", "returned")
            for _ in range(100):
                if all(not row.startswith(owner.xid + " ") for row in windows()) and not Path(f"/proc/{owner.pid}/exe").exists():
                    if require_clean_exit:
                        joined, status = os.waitpid(owner.pid, os.WNOHANG)
                        if not joined:
                            time.sleep(0.1)
                            continue
                        check(joined == owner.pid and os.waitstatus_to_exitcode(status) == 0,
                              "The installed application did not exit normally.")
                        extra["appExitCode"] = 0
                        observed("appExit", 0)
                        check(wm.poll() is None, "The original window manager exited before its normal close request.")
                        command(["openbox", "--exit"], env)
                        check(wm.wait(timeout=5) == 0, "The window manager did not exit normally.")
                        observed("windowManagerExit", 0)
                    with receipt_path.open("x", encoding="utf-8") as receipt:
                        json.dump({"menuLaunch": "observed", "ownedKareeroWindow": True,
                                   "windowManagerClose": "window and executable absent", **extra}, receipt)
                    return
                time.sleep(0.1)
            raise RuntimeError("Normal installed-window closure was unconfirmed.")
        finally:
            if wm.poll() is None:
                wm.terminate()
                try:
                    wm.wait(timeout=3)
                except subprocess.TimeoutExpired:
                    wm.kill()
                    wm.wait(timeout=3)


def wait_family(timeout):
    deadline = time.monotonic() + timeout
    while True:
        try:
            pid, _ = os.waitpid(-1, os.WNOHANG)
        except ChildProcessError:
            return True
        if time.monotonic() >= deadline:
            return False
        if not pid:
            time.sleep(0.05)


def read_window_receipt(path, require_clean_exit):
    with path.open("rb") as stream:
        raw = stream.read(4097)
    if len(raw) > 4096:
        raise ValueError("Oversized installed-window receipt")
    receipt = json.loads(raw)
    expected = ("menuLaunch", "ownedKareeroWindow", "windowManagerClose")
    if require_clean_exit:
        expected += ("appExitCode", "viewableGeometry", "loadedWebKit")
    if not isinstance(receipt, dict) or set(receipt) != set(expected):
        raise ValueError("Unexpected installed-window receipt fields")
    if (receipt["menuLaunch"] != "observed" or receipt["ownedKareeroWindow"] is not True
            or receipt["windowManagerClose"] != "window and executable absent"):
        raise ValueError("Missing observed window or close")
    if require_clean_exit:
        geometry = receipt["viewableGeometry"]
        webkit = receipt["loadedWebKit"]
        if type(receipt["appExitCode"]) is not int or receipt["appExitCode"] != 0:
            raise ValueError("Missing normal application exit")
        if (not isinstance(geometry, dict) or set(geometry) != {"width", "height"}
                or not all(type(size) is int and size > 0 for size in geometry.values())):
            raise ValueError("Invalid visible window dimensions")
        if not isinstance(webkit, dict) or set(webkit) != {"package", "version", "library"}:
            raise ValueError("Missing mapped WebKit library")
        if (webkit["package"] != "libwebkit2gtk-4.1-0" or not isinstance(webkit["version"], str)
                or not re.fullmatch(r"[0-9][A-Za-z0-9.+:~-]*", webkit["version"])
                or not isinstance(webkit["library"], str)
                or not re.fullmatch(r"libwebkit2gtk-4\.1\.so\.[0-9]+(?:\.[0-9]+)*", webkit["library"])):
            raise ValueError("Invalid mapped WebKit library")
    return {key: receipt[key] for key in expected}


def window_result(p, env, require_clean_exit, receipt_path):
    qualified = False
    family_empty = False
    result = {"menuLaunch": "unqualified"}
    try:
        _, err = p.communicate(timeout=40)
        if require_clean_exit:
            result["wrapperExit"] = p.returncode
        if p.returncode:
            result["diagnostic"] = err[-400:].decode(errors="replace")
        elif require_clean_exit and not wait_family(5):
            result["diagnostic"] = "The wrapper returned with live descendants."
        else:
            family_empty = require_clean_exit
            if family_empty:
                result["familyHandback"] = "empty before recovery"
            result.update(read_window_receipt(receipt_path, require_clean_exit))
            qualified = True
    except (subprocess.TimeoutExpired, OSError, ValueError) as error:
        result["diagnostic"] = type(error).__name__
    finally:
        if not family_empty and (not qualified or not require_clean_exit):
            try:
                os.killpg(p.pid, signal.SIGTERM)
            except ProcessLookupError:
                pass
            try:
                p.communicate(timeout=5)
            except subprocess.TimeoutExpired:
                result["recovery"] = "unconfirmed"
            if require_clean_exit:
                result.setdefault("recovery", "family empty" if wait_family(3) else "unconfirmed")
    if require_clean_exit:
        journal = Path(env["XDG_RUNTIME_DIR"]) / "installed-window.json"
        result["stages"] = json.loads(journal.read_text()) if journal.is_file() else {}
    return result


def optional_window(env, require_clean_exit=False):
    # Keep launch support separate from the independent installer/data result.
    mode = "--installed-window-child" if require_clean_exit else "--window-child"
    if require_clean_exit:
        adopt_descendants()
        check(wait_family(0), "Expected an empty process family before launch.")
    with tempfile.TemporaryDirectory(prefix="window-result-", dir=env["XDG_RUNTIME_DIR"]) as scope:
        receipt_path = Path(scope) / "result.json"
        p = subprocess.Popen(["xvfb-run", "-a", "dbus-run-session", "--", sys.executable, __file__, mode, receipt_path],
                             env=env, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, start_new_session=True)
        return window_result(p, env, require_clean_exit, receipt_path)


def verify(earlier, later, window, *, expected_revisions=None, require_clean_exit=False):
    check(sys.platform == "linux" and os.getuid() == os.geteuid() != 0, "Expected ordinary Linux user.")
    with tempfile.TemporaryDirectory(prefix="kareero-installed-") as tmp:
        root = Path(tmp)
        home = root / "Home for an installed user"
        env = {k: v for k, v in os.environ.items() if not k.startswith(("XDG_", "CHROME_", "WEBKIT_", "LD_"))}
        env.update(HOME=str(home), XDG_DATA_HOME=str(home / ".local/share"), XDG_CONFIG_HOME=str(home / ".config"),
                   XDG_RUNTIME_DIR=str(root / "runtime"), PATH=str(home / ".local/bin") + ":" + env["PATH"])
        home.mkdir(mode=0o700)
        Path(env["XDG_RUNTIME_DIR"]).mkdir(mode=0o700)
        old = unpack(earlier, root / "older")
        new = unpack(later, root / "newer")
        check(old != new, "Two product revisions are required.")
        if expected_revisions is not None:
            check((old, new) == expected_revisions, "Archive revisions differ from the selected package pair.")
            for package in ("older", "newer"):
                manifest = json.loads((root / package / "release.json").read_bytes())
                check(manifest["architecture"] == platform.machine(), "Package does not target this machine.")
        def install(pkg):
            return json.loads(command([root / pkg / "linux_install.py", "install"], env))
        def status():
            return json.loads(command(["kareero-distribution", "status"], env))
        def snapshot(path):
            inode = path.stat()
            return (inode.st_dev, inode.st_ino, digest(path))
        prior = install("older")
        check(status()["revision"] == prior["revision"] == old, "Earlier release selection failed.")
        command(["desktop-file-validate", prior["menu"]], env)
        for name, key in [("kareero", "desktop"), ("kareero-cli", "cli")]:
            check(shutil.which(name, path=env["PATH"]) == prior[key], "Installed path did not resolve.")
        proposal = {"version": 1, "requestId": str(uuid.uuid4()), "title": "Synthetic installation goal",
                    "aim": "Verify this local draft survives a program upgrade."}
        def draft():
            return json.loads(command(["kareero-cli", "setup", "draft-goal"], env, json.dumps(proposal).encode()))
        first = draft()
        check(first["status"] == "pending" and first["title"] == proposal["title"] and first["aim"] == proposal["aim"]
              and first["requestId"] == proposal["requestId"] and uuid.UUID(first["goalId"]), "Unexpected CLI draft.")
        db = Path(env["XDG_DATA_HOME"]) / "com.ejupilabs.kareero/goal-drafts.sqlite3"
        baseline = snapshot(db)
        args = ["kareero-distribution", "pair", "--browser", "chrome", "--extension-origin", ORIGIN]
        manifest = Path(env["XDG_CONFIG_HOME"]) / "google-chrome/NativeMessagingHosts/com.ejupilabs.kareero.listing.json"
        check(not manifest.exists(), "Implicit registration on install.")
        command(args, env)
        paired = json.loads(manifest.read_bytes())
        check(paired["allowed_origins"] == [ORIGIN] and paired["type"] == "stdio" and
              digest(Path(paired["path"])) == digest(Path(prior["receiver"])), "Receiver registration mismatch.")
        # Exercise the actual installed receiver stdio protocol without impersonating browser interaction.
        listing = {"schemaVersion": 1, "source": {"kind": "odoo-recruitment", "origin": "http://127.0.0.1:18669",
                   "listingId": "1", "originalUrl": "http://127.0.0.1:18669/jobs/kareero-fixture-synthetic-research-associate-1"},
                   "title": "Kareero Fixture — Synthetic Research Associate", "employer": None,
                   "excerpt": "Synthetic vacancy for the local Kareero recruitment fixture.", "observedAt": "2026-11-30T12:00:00Z"}
        base = {"version": 1, "operationId": str(uuid.uuid4()),
                "payloadSha256": "77c8c396f7c2bdffacaaa768f783eb828466be43522b6c434c34debd6f0be55e"}
        def exchange(request):
            wire = json.dumps(request).encode()
            out = command([paired["path"], ORIGIN], env, struct.pack("=I", len(wire)) + wire)
            check(len(out) >= 4 and len(out) - 4 == struct.unpack("=I", out[:4])[0], "Bad host frame.")
            answer = json.loads(out[4:])
            check(all(answer[k] == request[k] for k in ("exchangeId", "operationId", "payloadSha256")),
                  "Uncorrelated receiver response.")
            return answer
        sent = exchange({**base, "kind": "SUBMIT", "exchangeId": str(uuid.uuid4()), "payload": listing})
        check(sent["outcome"] == "COMMITTED" and uuid.UUID(sent["commitReceiptId"]), "Synthetic local listing was not retained.")
        def receiver():
            answer = exchange({**base, "kind": "STATUS", "exchangeId": str(uuid.uuid4())})
            check(answer["outcome"] == "RECORDED_FOR_THIS_SEND" and answer["currentSlot"]["state"] == "MATCHING_CURRENT"
                  and answer["commitReceiptId"] == sent["commitReceiptId"], "The same listing receipt was not retained.")
        receiver()
        registration = snapshot(manifest)
        next_ = install("newer")
        check(next_["previous"]["revision"] == old and status()["revision"] == new and snapshot(db) == baseline and
              registration == snapshot(manifest) and draft() == first, "Upgrade lost program, draft, or pairing identity.")
        command(["desktop-file-validate", next_["menu"]], env)
        graphics = optional_window(env, require_clean_exit=require_clean_exit) if window else {"menuLaunch": "not requested"}
        if require_clean_exit:
            print(json.dumps({"installedWindow": graphics}), flush=True)
            check(graphics.get("menuLaunch") == "observed" and graphics.get("ownedKareeroWindow") is True
                  and graphics.get("wrapperExit") == 0 and graphics.get("familyHandback") == "empty before recovery"
                  and graphics.get("appExitCode") == 0, "The installed window did not close normally.")
            check(draft() == first, "Opening the installed window changed the draft receipt.")
        receiver()
        # Corrupt only the uniquely owned NEW executable, never data or any user's real installation.
        cli = Path(next_["cli"]).resolve(strict=True)
        check(cli.is_relative_to(home) and cli.parent.name == new, "Not an owned disposable release.")
        with cli.open("r+b") as output_file:
            output_file.write(b"BAD!")
        command(["kareero-distribution", "status"], env, ok=False)
        recovered = json.loads(command(["kareero-distribution", "rollback"], env))
        check(recovered["revision"] == status()["revision"] == old and snapshot(db) == baseline and draft() == first,
              "Rollback did not restore executable or data.")
        receiver()
        command(["kareero-distribution", "unpair", "--browser", "chrome"], env)
        check(not manifest.exists() and not Path(paired["path"]).exists() and snapshot(db) == baseline,
              "Explicit unpair did not preserve the draft.")
        return {"platform": platform.platform(), "architecture": platform.machine(), "earlier": old, "later": new,
                "earlierPackageSha256": digest(earlier), "laterPackageSha256": digest(later),
                "syntheticGoal": first["goalId"], "draftDatabaseIdentityAndBytesRetained": True,
                "desktopMenuAndCliDiscovery": True, "registeredOriginAndFramedReceiver": True,
                "actualChromeHandshake": "not measured", "corruptProgramDetectedAndRecovered": True,
                "installedWindow": graphics}


if __name__ == "__main__":
    if len(sys.argv) == 3 and sys.argv[1] in ("--window-child", "--installed-window-child"):
        window_child(Path(sys.argv[2]), require_clean_exit=sys.argv[1] == "--installed-window-child")
    else:
        parser = argparse.ArgumentParser(description=__doc__)
        parser.add_argument("earlier", type=Path)
        parser.add_argument("later", type=Path)
        parser.add_argument("--window", action="store_true", help="Use a new private Xvfb/dbus desktop.")
        args = parser.parse_args()
        result = verify(args.earlier, args.later, args.window)
        print(json.dumps(result, indent=2), flush=True)
        if args.window and result["installedWindow"].get("menuLaunch") != "observed":
            sys.exit(1)
