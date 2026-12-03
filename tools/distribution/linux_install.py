#!/usr/bin/env python3
"""Install and switch per-user Kareero Linux releases without moving app data."""
import argparse
import contextlib
import fcntl
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import subprocess
import sys
import tempfile
import uuid

sys.dont_write_bytecode = True
from pair_listing_browser import BROWSERS, absolute, ensure_directory, flush_directory, read_file, write_new

SECRET_HELPER = "kareero-connection-secret"
LEGACY_FILES = {"kareero": 0o700, "kareero-cli": 0o700, "kareero-listing-host": 0o700,
                "linux_install.py": 0o700, "pair_listing_browser.py": 0o700, "kareero-mark.png": 0o600}
FILES = {**LEGACY_FILES, SECRET_HELPER: 0o700}
NATIVE = {"kareero", "kareero-cli", "kareero-listing-host", SECRET_HELPER}
LIMIT = 160 * 1024 * 1024
MAGIC = b"Kareero Linux installation v1\n"


def hashed(data):
    return hashlib.sha256(data).hexdigest()


def read(path, limit=LIMIT):
    return read_file(path, limit)[0]


def manifest(directory, pin=None, installed=False):
    raw = read_file(directory / "release.json", 16384, 0o600 if installed else None)[0]
    if pin and hashed(raw) != pin:
        raise ValueError("The installed manifest changed.")
    obj = json.loads(raw)
    if (set(obj) != {"format", "revision", "version", "architecture", "files"}
            or type(obj["format"]) is not int or obj["format"] not in ((1, 2) if installed else (2,))
            or not re.fullmatch(r"[a-f0-9]{40}", obj["revision"])
            or not re.fullmatch(r"\d+\.\d+\.\d+", obj["version"])
            or obj["architecture"] != platform.machine()):
        raise ValueError("The distribution does not match this host or package format.")
    files = LEGACY_FILES if obj["format"] == 1 else FILES
    if set(obj["files"]) != set(files) or (obj["format"] == 1 and os.path.lexists(directory / SECRET_HELPER)):
        raise ValueError("The distribution does not match its package format.")
    machine = {"x86_64": 62, "aarch64": 183}.get(obj["architecture"])
    for name, mode in files.items():
        content = read_file(directory / name, LIMIT, mode if installed else None)[0]
        expected = obj["files"][name]
        if (set(expected) != {"sha256", "bytes"} or len(content) != expected["bytes"]
                or hashed(content) != expected["sha256"]):
            raise ValueError(f"Changed package component: {name}")
        if name in NATIVE and (
                content[:6] != b"\x7fELF\x02\x01" or int.from_bytes(content[18:20], "little") != machine):
            raise ValueError(f"Wrong executable architecture: {name}")
    return {"revision": obj["revision"], "manifest": hashed(raw)}


def checked_release(root, ref):
    if (not isinstance(ref, dict) or set(ref) != {"revision", "manifest"}
            or not re.fullmatch(r"[a-f0-9]{40}", ref["revision"])
            or not re.fullmatch(r"[a-f0-9]{64}", ref["manifest"])):
        raise ValueError("Invalid retained release.")
    directory = root / "releases" / ref["revision"]
    if directory.is_symlink() or manifest(directory, ref["manifest"], installed=True) != ref:
        raise ValueError("Retained payload does not match.")
    return directory


def state(root):
    current = root / "current"
    if not os.path.lexists(current):
        return None
    target = os.readlink(current)
    if not re.fullmatch(r"activations/[a-f0-9]{32}", target):
        raise ValueError("Unknown active selection.")
    generation = root / target
    if generation.is_symlink():
        raise ValueError("Unexpected activation directory.")
    value = json.loads(read(generation / "selection.json", 4096))
    if (set(value) != {"active", "previous"} or not isinstance(value["active"], dict)
            or not re.fullmatch(r"[a-f0-9]{40}", value["active"].get("revision", ""))
            or os.readlink(generation / "payload") != "../../releases/" + value["active"]["revision"]):
        raise ValueError("Invalid active selection.")
    return value


def activate(root, active, previous):
    path = root / "activations" / uuid.uuid4().hex
    path.mkdir(mode=0o700)
    # The previous selection and the complete payload become current in one rename.
    write_new(path / "selection.json", json.dumps({"active": active, "previous": previous}).encode(), 0o600)
    os.symlink("../../releases/" + active["revision"], path / "payload")
    flush_directory(path)
    flush_directory(path.parent)
    link = root / (".activate-" + path.name)
    os.symlink(str(path.relative_to(root)), link)
    os.replace(link, root / "current")
    flush_directory(root)


def desktop_entry(executable, icon):
    value = str(executable)
    if any(ord(c) < 32 for c in value + str(icon)) or "=" in value:
        raise ValueError("This path cannot be represented in a desktop menu.")
    quoted = "".join(("\\\\" + c if c in '"$\x60' else "\\\\\\\\" if c == "\\" else "%%" if c == "%" else c)
                     for c in value)
    icon_value = str(icon).replace("\\", "\\\\")
    return (f"[Desktop Entry]\nType=Application\nName=Kareero\nComment=Your local career workspace\n"
            f'Exec="{quoted}"\nIcon={icon_value}\nTerminal=false\nCategories=Office;\n').encode()


def entry_points(q, root, bin_dir, apps, secret_helper):
    payload = root / "current" / "payload"
    links = {"kareero": "kareero", "kareero-cli": "kareero-cli", "kareero-distribution": "linux_install.py"}
    if secret_helper:
        links[SECRET_HELPER] = SECRET_HELPER
    menu = apps / "com.ejupilabs.kareero.desktop"
    desired = desktop_entry(bin_dir / "kareero", payload / "kareero-mark.png")
    # Check every collision before creating any shared user entry.
    for name, file in links.items():
        path = bin_dir / name
        if os.path.lexists(path) and (not path.is_symlink() or os.readlink(path) != str(payload / file)):
            raise ValueError(f"A different program owns {path}.")
    if os.path.lexists(menu) and read(menu, 8192) != desired:
        raise ValueError(f"A different desktop entry exists: {menu}")
    if q == "verify":
        if not menu.is_file() or any(not (bin_dir / n).is_symlink() for n in links):
            raise ValueError("Installed entry points are incomplete.")
        return
    for name, file in links.items():
        if not os.path.lexists(bin_dir / name):
            os.symlink(str(payload / file), bin_dir / name)
    if not os.path.lexists(menu):
        write_new(menu, desired, 0o600)
    flush_directory(apps)
    flush_directory(bin_dir)


def paths():
    home = absolute(os.environ["HOME"])
    data = absolute(os.environ.get("XDG_DATA_HOME") or home / ".local/share")
    return data / "kareero-programs", home / ".local/bin", data / "applications"


def install(root, here, old, bin_dir, apps):
    new = manifest(here)
    dest = root / "releases" / new["revision"]
    if not os.path.lexists(dest):
        with tempfile.TemporaryDirectory(prefix=".staged-", dir=dest.parent) as tmp:
            stage = Path(tmp) / "release"
            stage.mkdir(mode=0o700)
            for name, mode in {**FILES, "release.json": 0o600}.items():
                write_new(stage / name, read(here / name), mode)
            manifest(stage, new["manifest"], installed=True)
            flush_directory(stage)
            stage.rename(dest)
            flush_directory(dest.parent)
    checked_release(root, new)
    if old:
        checked_release(root, old["active"])
    entry_points("install", root, bin_dir, apps, secret_helper=True)
    if not old or new != old["active"]:
        activate(root, new, old["active"] if old else None)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    task = parser.add_subparsers(dest="action", required=True)
    for name in ("install", "status", "rollback"):
        task.add_parser(name)
    pair = task.add_parser("pair")
    pair.add_argument("--browser", choices=BROWSERS, required=True)
    pair.add_argument("--extension-origin", help="Exact installed Chrome, Chromium or Edge extension origin")
    unpair = task.add_parser("unpair")
    unpair.add_argument("--browser", choices=BROWSERS, required=True)
    args = parser.parse_args()
    if args.action == "pair":
        if args.browser == "firefox" and args.extension_origin is not None:
            parser.error("Firefox pairing uses the fixed Kareero Listing Inbox add-on ID.")
        if args.browser != "firefox" and not args.extension_origin:
            parser.error("The selected browser requires --extension-origin.")
    if sys.platform != "linux" or os.getuid() == 0 or os.getuid() != os.geteuid():
        raise ValueError("Run as your ordinary Linux desktop user.")
    root, bin_dir, apps = paths()
    if not root.is_dir() and args.action != "install":
        raise ValueError("No current-user Kareero installation.")
    ensure_directory(root)
    with contextlib.ExitStack() as stack:
        lock = os.open(root, os.O_DIRECTORY | os.O_NOFOLLOW)
        stack.callback(os.close, lock)
        fcntl.flock(lock, fcntl.LOCK_EX)
        owner = root / ".installation"
        if not owner.exists() and args.action == "install" and not any(root.iterdir()):
            write_new(owner, MAGIC, 0o600)
        if read(owner, 128) != MAGIC:
            raise ValueError("Unrecognized program directory.")
        old = state(root)
        if args.action == "install":
            for p in (root / "releases", root / "activations", bin_dir, apps):
                ensure_directory(p)
            install(root, Path(__file__).resolve().parent, old, bin_dir, apps)
        elif not old:
            raise ValueError("No active release.")
        elif args.action == "rollback":
            prior = old["previous"]
            if not prior:
                raise ValueError("No retained earlier release.")
            previous_payload = checked_release(root, prior)
            try:
                checked_release(root, old["active"])
                previous = old["active"]
            except (OSError, ValueError):
                previous = None
            if (previous_payload / SECRET_HELPER).is_file():
                entry_points("install", root, bin_dir, apps, secret_helper=True)
            activate(root, prior, previous)
        active = state(root)
        payload = checked_release(root, active["active"])
        entry_points("verify", root, bin_dir, apps, secret_helper=(payload / SECRET_HELPER).is_file())
        if args.action in ("pair", "unpair"):
            command = [sys.executable, "-B", str(payload / "pair_listing_browser.py"),
                       "install" if args.action == "pair" else "uninstall", "--browser", args.browser]
            if args.action == "pair":
                command.extend(["--host", str(payload / "kareero-listing-host")])
                if args.extension_origin is not None:
                    command.extend(["--extension-origin", args.extension_origin])
            subprocess.run(command, check=True)
        print(json.dumps({"revision": active["active"]["revision"], "previous": active["previous"],
                          "desktop": str(bin_dir / "kareero"), "cli": str(bin_dir / "kareero-cli"),
                          "menu": str(apps / "com.ejupilabs.kareero.desktop"),
                          "receiver": str(payload / "kareero-listing-host")}))


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, TypeError, KeyError, subprocess.SubprocessError) as error:
        print(str(error), file=sys.stderr)
        sys.exit(1)
