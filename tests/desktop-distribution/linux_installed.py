#!/usr/bin/env python3
"""Exercise two native Kareero packages as an ordinary user in an owned temporary XDG profile."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import shutil
import signal
import stat
import struct
import subprocess
import sys
import tarfile
import tempfile
import time
import uuid

NAMES = {"kareero", "kareero-cli", "kareero-listing-host", "linux_install.py",
         "pair_listing_browser.py", "kareero-mark.png", "release.json", "INSTALL.txt"}
SECRET_HELPER = "kareero-connection-secret"
SOURCE_MEMBERS = {"LICENSE", "SOURCE.json"}
ORIGIN = "chrome-extension://abcdefghijklmnopabcdefghijklmnop/"
WINDOW_TIMEOUT = 40
WINDOW_RESULT_LIMIT = 4096
WINDOW_OBSERVED = {"menuLaunch": "observed", "ownedKareeroWindow": True,
                   "windowManagerClose": "window and executable absent"}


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
        archive_modes = {}
        for item in tar:
            parts = item.name.split("/")
            check(len(parts) == 2 and parts[0] == archive.name[:-7] and parts[1] in NAMES | {SECRET_HELPER} | SOURCE_MEMBERS and
                  parts[1] not in seen and item.isfile() and 0 < item.size <= 160 * 1024 * 1024, "Unexpected archive member.")
            seen.add(parts[1])
            archive_modes[parts[1]] = item.mode
            target = root / parts[1]
            with tar.extractfile(item) as source, target.open("xb") as file:
                shutil.copyfileobj(source, file)
            target.chmod(0o700 if item.mode & 0o111 else 0o600)
        manifest = json.loads((root / "release.json").read_bytes())
        package_format = manifest["format"]
        check(package_format in (1, 2, 3) and seen == (NAMES if package_format == 1 else NAMES | {SECRET_HELPER} | (SOURCE_MEMBERS if package_format == 3 else set())),
              "Unexpected package members for this format.")
        if package_format == 3:
            check(set(manifest["files"]) == seen - {"release.json"}, "Unexpected format-3 manifest members.")
            programs = {"kareero", "kareero-cli", "kareero-listing-host", SECRET_HELPER, "linux_install.py", "pair_listing_browser.py"}
            check(archive_modes == {name: 0o755 if name in programs else 0o644 for name in seen}, "Unexpected format-3 archive modes.")
            for name, pin in manifest["files"].items():
                file = root / name
                check(pin == {"bytes": file.stat().st_size, "sha256": digest(file)}, "Changed format-3 member.")
            license_digest = "0d96a4ff68ad6d4b6f1f30f713b18d5184912ba8dd389f86aa7710db079abcb0"
            check((root / "LICENSE").stat().st_size == 34523 and digest(root / "LICENSE") == license_digest,
                  "Changed code license.")
            source = json.loads((root / "SOURCE.json").read_bytes())
            check(source["revision"] == manifest["revision"] and source["platform"]["architecture"] == manifest["architecture"]
                  and source["platform"]["version"] == manifest["version"]
                  and source["sourceUrl"] == "https://github.com/Ejupi-Labs/kareero-harness/tree/" + manifest["revision"],
                  "Source record identity differs from archive.")
    return manifest["revision"]


def window_child(result_path):
    """Called exclusively under the isolated Xvfb/dbus created by this verifier."""
    env = os.environ.copy()
    runtime = Path(env["XDG_RUNTIME_DIR"])
    executable = Path(env["HOME"]) / ".local/bin/kareero"
    menu = Path(env["XDG_DATA_HOME"]) / "applications/com.ejupilabs.kareero.desktop"
    expected = executable.resolve()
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
            for _ in range(120):
                lines = windows()
                for row in lines:
                    values = row.split(None, 4)
                    if len(values) != 5 or values[-1] != "Kareero" or not values[2].isdigit():
                        continue
                    pid = int(values[2])
                    proc = Path("/proc") / str(pid)
                    if proc.stat().st_uid == os.getuid() and (proc / "exe").resolve() == expected:
                        owner = (values[0], pid)
                        break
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
            command(["wmctrl", "-ic", owner[0]], env)
            for _ in range(100):
                if all(not row.startswith(owner[0] + " ") for row in windows()) and not Path(f"/proc/{owner[1]}/exe").exists():
                    # The launcher streams also carry unrelated desktop service diagnostics.
                    fd = os.open(result_path, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600)
                    with os.fdopen(fd, "wb") as result:
                        result.write(json.dumps(WINDOW_OBSERVED).encode("utf-8"))
                    return
                time.sleep(0.1)
            raise RuntimeError("Normal installed-window closure was unconfirmed.")
        finally:
            wm.terminate()
            try:
                wm.wait(timeout=3)
            except subprocess.TimeoutExpired:
                wm.kill()
                wm.wait(timeout=3)


def read_window_result(path):
    # A missing, non-regular or incomplete dedicated result is never evidence.
    fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    with os.fdopen(fd, "rb") as result:
        info = os.fstat(result.fileno())
        if (not stat.S_ISREG(info.st_mode) or info.st_uid != os.getuid() or info.st_nlink != 1
                or stat.S_IMODE(info.st_mode) != 0o600 or info.st_size > WINDOW_RESULT_LIMIT):
            raise ValueError("Invalid installed-window result file.")
        raw = result.read(WINDOW_RESULT_LIMIT + 1)
    if len(raw) > WINDOW_RESULT_LIMIT:
        raise ValueError("Oversized installed-window result.")

    def unique_fields(pairs):
        fields = {}
        for key, value in pairs:
            if key in fields:
                raise ValueError("Repeated installed-window result field.")
            fields[key] = value
        return fields

    observed = json.loads(raw.decode("utf-8"), object_pairs_hook=unique_fields)
    if (type(observed) is not dict or observed != WINDOW_OBSERVED
            or observed["ownedKareeroWindow"] is not True):
        raise ValueError("Unexpected installed-window result.")
    return observed


def clean_window_group(process):
    # The launcher starts a fresh session. Reap its leader and stop the rest
    # of that process group even when a result has already been written.
    failed = False
    for sig in (signal.SIGTERM, signal.SIGKILL):
        try:
            os.killpg(process.pid, sig)
        except ProcessLookupError:
            pass
        except OSError:
            failed = True
        try:
            process.wait(timeout=3)
        except subprocess.TimeoutExpired:
            continue
        except OSError:
            failed = True
            continue
        deadline = time.monotonic() + 3
        while time.monotonic() < deadline:
            try:
                os.killpg(process.pid, 0)
            except ProcessLookupError:
                return not failed
            except OSError:
                failed = True
                break
            time.sleep(0.05)
    return False


def optional_window(env):
    # Keep launch support separate from the independent installer/data result.
    def unqualified(diagnostic):
        return {"menuLaunch": "unqualified", "diagnostic": diagnostic}

    try:
        with tempfile.TemporaryDirectory(prefix="menu-result-", dir=env["XDG_RUNTIME_DIR"]) as directory:
            path = Path(directory) / "observation.json"
            try:
                process = subprocess.Popen(["xvfb-run", "-a", "dbus-run-session", "--", sys.executable,
                                            __file__, "--window-child", str(path)], env=env,
                                           stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL, start_new_session=True)
            except OSError:
                return unqualified("Installed-window launcher could not start.")
            failure = None
            try:
                if process.wait(timeout=WINDOW_TIMEOUT) != 0:
                    failure = f"Installed-window launcher exited with status {process.returncode}."
            except subprocess.TimeoutExpired:
                failure = "Installed-window launcher timed out."
            except OSError:
                failure = "Installed-window launcher could not be observed."
            finally:
                try:
                    if not clean_window_group(process):
                        failure = "Installed-window process group cleanup was unconfirmed."
                except OSError:
                    failure = "Installed-window process group cleanup failed."
            if failure:
                return unqualified(failure)
            try:
                return read_window_result(path)
            except (OSError, ValueError, RecursionError):
                return unqualified("Dedicated installed-window result was missing or invalid.")
    except OSError:
        return unqualified("Private installed-window result location could not be used or cleaned.")


def verify(earlier, later, window):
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
        def install(pkg):
            return json.loads(command([root / pkg / "linux_install.py", "install"], env))
        def status():
            return json.loads(command(["kareero-distribution", "status"], env))
        def verify_helper(pkg):
            expected = root / pkg / SECRET_HELPER
            installed = shutil.which(SECRET_HELPER, path=env["PATH"])
            if expected.is_file():
                check(installed == str(home / ".local/bin" / SECRET_HELPER) and digest(Path(installed)) == digest(expected),
                      "Credential helper did not resolve to the active release.")
            else:
                check(installed is None, "A credential helper was exposed by a release without it.")
        def verify_metadata(pkg, selected):
            extracted = root / pkg
            version = json.loads((extracted / "release.json").read_bytes())["format"]
            active = Path(selected["cli"]).resolve().parent
            if version == 3:
                for name in ("LICENSE", "SOURCE.json", "INSTALL.txt"):
                    file = active / name
                    check(file.is_file() and not file.is_symlink() and file.stat().st_mode & 0o777 == 0o600
                          and digest(file) == digest(extracted / name), "Installed source metadata differs.")
            else:
                check(not any((active / name).exists() for name in SOURCE_MEMBERS), "Legacy metadata was unexpectedly inserted.")
        def snapshot(path):
            inode = path.stat()
            return (inode.st_dev, inode.st_ino, digest(path))
        prior = install("older")
        verify_helper("older")
        verify_metadata("older", prior)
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
        def follows(selected):
            # Only a manager which renews pairings is asked: the newer one.
            check(digest(Path(paired["path"])) == digest(Path(selected["receiver"])),
                  "The paired receiver is not the one of the selected release.")
        registration = snapshot(manifest)
        across_helper = not (root / "older" / SECRET_HELPER).exists() and (root / "newer" / SECRET_HELPER).exists()
        old_format = json.loads((root / "older/release.json").read_bytes())["format"]
        new_format = json.loads((root / "newer/release.json").read_bytes())["format"]
        across_formats = old_format < new_format
        if across_helper:
            collision = home / ".local/bin" / SECRET_HELPER
            collision.write_bytes(b"foreign program")
            collision.chmod(0o755)
            foreign = snapshot(collision)
            command([root / "newer" / "linux_install.py", "install"], env, ok=False)
            check(snapshot(collision) == foreign and status()["revision"] == old and snapshot(db) == baseline,
                  "A credential helper collision changed the active release or foreign program.")
            collision.unlink()
        next_ = install("newer")
        verify_helper("newer")
        verify_metadata("newer", next_)
        check(next_["previous"]["revision"] == old and status()["revision"] == new and snapshot(db) == baseline and
              registration == snapshot(manifest) and draft() == first, "Upgrade lost program, draft, or pairing identity.")
        follows(next_)
        command(["desktop-file-validate", next_["menu"]], env)
        graphics = optional_window(env) if window else {"menuLaunch": "not requested"}
        receiver()
        if across_formats:
            retained_manager = Path(next_["cli"]).resolve().parent / "linux_install.py"
            check(retained_manager.is_relative_to(home) and retained_manager.parent.name == new,
                  "Recovery target is outside the disposable release.")
            older = json.loads(command(["kareero-distribution", "rollback"], env))
            verify_helper("older")
            verify_metadata("older", older)
            check(older["revision"] == old and older["previous"]["revision"] == new, "Clean rollback lost the retained release.")
            follows(older)
            command(["kareero-distribution", "rollback"], env, ok=False)
            # Use a fresh extraction of the verified newer archive as the recovery entry point.
            check(unpack(later, root / "recovery") == new, "Recovery archive revision changed.")
            recovery = [root / "recovery/linux_install.py", "rollback"]
            original = retained_manager.read_bytes()
            witness = home / "retained-manager-executed"
            retained_manager.write_bytes(b'#!/bin/sh\n: > "$HOME/retained-manager-executed"\nexit 1\n')
            command(recovery, env, ok=False)
            check(not witness.exists() and status()["revision"] == old and snapshot(db) == baseline,
                  "Recovery ran a changed manager or changed the active release.")
            retained_manager.write_bytes(original)
            restored = json.loads(command(recovery, env))
            verify_helper("newer")
            verify_metadata("newer", restored)
            check(restored["revision"] == status()["revision"] == new and snapshot(db) == baseline and
                  registration == snapshot(manifest), "Recovery lost the newer release or user data.")
            follows(restored)
            receiver()
        elif old_format == new_format == 3:
            older = json.loads(command(["kareero-distribution", "rollback"], env))
            verify_metadata("older", older)
            check(older["revision"] == old and status()["revision"] == old and snapshot(db) == baseline,
                  "Format-3 rollback lost the earlier release.")
            follows(older)
            restored = json.loads(command(["kareero-distribution", "rollback"], env))
            verify_metadata("newer", restored)
            check(restored["revision"] == new and status()["revision"] == new and snapshot(db) == baseline
                  and registration == snapshot(manifest), "Format-3 recovery changed selection or data.")
            receiver()
        # Corrupt only the uniquely owned NEW executable, never data or any user's real installation.
        cli = Path(next_["cli"]).resolve(strict=True)
        check(cli.is_relative_to(home) and cli.parent.name == new, "Not an owned disposable release.")
        with cli.open("r+b") as output_file:
            output_file.write(b"BAD!")
        command(["kareero-distribution", "status"], env, ok=False)
        recovered = json.loads(command(["kareero-distribution", "rollback"], env))
        verify_helper("older")
        verify_metadata("older", recovered)
        check(recovered["revision"] == status()["revision"] == old and snapshot(db) == baseline and draft() == first,
              "Rollback did not restore executable or data.")
        follows(recovered)
        receiver()
        command(["kareero-distribution", "unpair", "--browser", "chrome"], env)
        check(not manifest.exists() and not Path(paired["path"]).exists() and snapshot(db) == baseline,
              "Explicit unpair did not preserve the draft.")
        return {"platform": platform.platform(), "architecture": platform.machine(), "earlier": old, "later": new,
                "earlierPackageSha256": digest(earlier), "laterPackageSha256": digest(later),
                "syntheticGoal": first["goalId"], "draftDatabaseIdentityAndBytesRetained": True,
                "desktopMenuAndCliDiscovery": True, "registeredOriginAndFramedReceiver": True,
                "credentialHelperDiscoveryAndRollback": (root / "newer" / SECRET_HELPER).is_file(),
                "retainedReleaseRestoredFromVerifiedArchive": across_formats,
                "actualChromeHandshake": "not measured", "corruptProgramDetectedAndRecovered": True,
                "installedWindow": graphics}


def main(argv=None):
    argv = sys.argv[1:] if argv is None else argv
    if len(argv) == 2 and argv[0] == "--window-child":
        window_child(Path(argv[1]))
        return 0
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("earlier", type=Path)
    parser.add_argument("later", type=Path)
    parser.add_argument("--window", action="store_true", help="Use a new private Xvfb/dbus desktop.")
    args = parser.parse_args(argv)
    result = verify(args.earlier, args.later, args.window)
    print(json.dumps(result, indent=2), flush=True)
    return int(args.window and result["installedWindow"].get("menuLaunch") != "observed")


if __name__ == "__main__":
    sys.exit(main())
