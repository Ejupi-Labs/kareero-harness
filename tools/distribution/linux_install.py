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
import shlex
import subprocess
import stat
import sys
import tempfile
import uuid

sys.dont_write_bytecode = True
from pair_listing_browser import (BROWSERS, RegistrationError, absolute, configuration, ensure_directory,
                                  flush_directory, inspect_pairing, linked_folder, paths_for, read_file, read_record,
                                  paired_sandbox_words, recorded_paths, refuse_linked_folders, renew, sandboxed_browser,
                                  say, shared_directory, write_new)

SECRET_HELPER = "kareero-connection-secret"
LEGACY_FILES = {"kareero": 0o700, "kareero-cli": 0o700, "kareero-listing-host": 0o700,
                "linux_install.py": 0o700, "pair_listing_browser.py": 0o700, "kareero-mark.png": 0o600}
FILES = {**LEGACY_FILES, SECRET_HELPER: 0o700}
SOURCE_FILES = {**FILES, "LICENSE": 0o600, "SOURCE.json": 0o600, "INSTALL.txt": 0o600}
FORMAT_FILES = {1: LEGACY_FILES, 2: FILES, 3: SOURCE_FILES}
SOURCE_LIMITS = {"LICENSE": 34523, "SOURCE.json": 16384, "INSTALL.txt": 65536}
LICENSE_SHA256 = "0d96a4ff68ad6d4b6f1f30f713b18d5184912ba8dd389f86aa7710db079abcb0"
REPOSITORY = "https://github.com/Ejupi-Labs/kareero-harness"
COUNTER_REPOSITORY = "https://github.com/ggml-org/llama.cpp"
COUNTER_REVISION = "44d50873b56b568c28ef2ad8d6445069feaa9fbd"
COUNTER_TREE = "d9a0286da91d6acebcd27f80712561a2ede99699"
COUNTER_DIR = "src-tauri/native/local-letter-counter/"
LINUX_OVERLAY = "src-tauri/tauri.linux.conf.json"
INSPECTION_VARIANT = "cv-inspection-workspace"
INSPECTION_INPUT = "tools/distribution/linux-cv-inspection.txt"
INSPECTION_TITLE = b"Create workspace for CV inspection records"
SOURCE_INPUTS = {
    "LICENSE", "package.json", "package-lock.json", "src-tauri/Cargo.toml",
    "src-tauri/Cargo.lock", "src-tauri/tauri.conf.json",
    "src-tauri/crates/listing-inbox/Cargo.toml",
    "src-tauri/crates/provider-connections/Cargo.toml",
    "tools/distribution/package_unix.py", "tools/distribution/linux_install.py",
    "tools/distribution/linux-install.txt", "tools/pair_listing_browser.py",
    "src/assets/NOTICE.md", "src/assets/kareero-mark.png",
    "src/assets/vortex.png", "src/assets/vortex-static.png", "src-tauri/icons/icon.ico",
}
COUNTER_INPUTS = {COUNTER_DIR + name for name in (
    "NOTICE.txt", "CMakeLists.txt", "assemble_archive.cmake", "letter_counter.cpp", "letter_counter.h",
)}
NATIVE_MEMBERS = {
    "kareero": "src-tauri/Cargo.toml", "kareero-cli": "src-tauri/Cargo.toml",
    "kareero-listing-host": "src-tauri/crates/listing-inbox/Cargo.toml",
    SECRET_HELPER: "src-tauri/crates/provider-connections/Cargo.toml",
}
NATIVE = {"kareero", "kareero-cli", "kareero-listing-host", SECRET_HELPER}
LIMIT = 160 * 1024 * 1024
MAGIC = b"Kareero Linux installation v1\n"


def hashed(data):
    return hashlib.sha256(data).hexdigest()


def read(path, limit=LIMIT):
    return read_file(path, limit)[0]


def unique_object(pairs):
    result = {}
    for key, value in pairs:
        if key in result:
            raise ValueError("Duplicate JSON member.")
        result[key] = value
    return result


def file_identity(data):
    return {"bytes": len(data), "sha256": hashed(data)}


def valid_identity(value):
    return (isinstance(value, dict) and set(value) == {"bytes", "sha256"}
            and type(value["bytes"]) is int and value["bytes"] > 0
            and isinstance(value["sha256"], str)
            and re.fullmatch(r"[a-f0-9]{64}", value["sha256"]) is not None)


def valid_revision(value):
    return isinstance(value, str) and re.fullmatch(r"[a-f0-9]{40}", value) is not None


def remove_notice(body, expected):
    size = expected["bytes"]
    if size >= len(body) or file_identity(body[-size:]) != expected or not body[:-size].endswith(b"\n\n"):
        raise ValueError("The package notice does not match its source record.")
    return body[:-size-2]


def verify_source_record(release, members):
    raw = members["SOURCE.json"]
    source = json.loads(raw.decode("utf-8"), object_pairs_hook=unique_object)
    fields = {"schema", "repository", "revision", "tree", "sourceUrl", "platform",
              "variant", "license", "inputs", "nativeMembers", "install", "counterSource"}
    if (not isinstance(source, dict) or set(source) != fields
            or type(source["schema"]) is not int or source["schema"] != 1
            or raw != (json.dumps(source, indent=2, sort_keys=True) + "\n").encode()
            or source["repository"] != REPOSITORY or source["revision"] != release["revision"]
            or not valid_revision(source["tree"])
            or source["sourceUrl"] != REPOSITORY + "/tree/" + release["revision"]
            or source["platform"] != {"os": "linux", "architecture": release["architecture"], "version": release["version"]}
            or source["variant"] not in ("default", "local-letter-counter", INSPECTION_VARIANT)
            or source["nativeMembers"] != NATIVE_MEMBERS):
        raise ValueError("The Linux source record does not match its package.")
    pinned_license = {"bytes": 34523, "sha256": LICENSE_SHA256}
    if (file_identity(members["LICENSE"]) != pinned_license
            or not isinstance(source["license"], dict)
            or type(source["license"].get("bytes")) is not int
            or source["license"] != {"spdx": "AGPL-3.0-only", "scope": "Kareero Harness first-party code",
                                     "path": "LICENSE", **pinned_license}):
        raise ValueError("The Linux code license does not match its pinned text.")
    counter = source["variant"] == "local-letter-counter"
    inspection = source["variant"] == INSPECTION_VARIANT
    upstream = {"repository": COUNTER_REPOSITORY, "revision": COUNTER_REVISION,
                "tree": COUNTER_TREE, "sourceUrl": COUNTER_REPOSITORY + "/tree/" + COUNTER_REVISION}
    if (counter and (release["architecture"] != "aarch64" or source["counterSource"] != upstream)
            or not counter and source["counterSource"] is not None):
        raise ValueError("The Linux counter source does not match the declared variant.")
    inputs = source["inputs"]
    if not isinstance(inputs, dict):
        raise ValueError("Invalid Linux source inputs.")
    expected_paths = SOURCE_INPUTS | (COUNTER_INPUTS if counter else set())
    if inspection:
        expected_paths.add(INSPECTION_INPUT)
    if set(inputs) not in (expected_paths, expected_paths | {LINUX_OVERLAY}) or not all(
            valid_identity(value) for value in inputs.values()):
        raise ValueError("Invalid Linux source input identities.")
    copies = {"LICENSE": "LICENSE", "linux_install.py": "tools/distribution/linux_install.py",
              "pair_listing_browser.py": "tools/pair_listing_browser.py", "kareero-mark.png": "src/assets/kareero-mark.png"}
    for name, path in copies.items():
        if file_identity(members[name]) != inputs[path]:
            raise ValueError(f"Package member differs from its source record: {name}")
    body = members["INSTALL.txt"]
    if not valid_identity(source["install"]) or source["install"] != file_identity(body):
        raise ValueError("Installation instructions differ from their source record.")
    if body.count(INSPECTION_TITLE) != int(inspection):
        raise ValueError("Unexpected CV inspection workspace installation guidance.")
    counter_heading = b"Local letter counter third-party notices"
    if counter:
        size = inputs[COUNTER_DIR + "NOTICE.txt"]["bytes"]
        if not body[-size:].startswith(counter_heading + b"\n"):
            raise ValueError("The declared counter notice is missing.")
        body = remove_notice(body, inputs[COUNTER_DIR + "NOTICE.txt"])
    if counter_heading in body:
        raise ValueError("Unexpected counter notice in installation instructions.")
    body = remove_notice(body, inputs["src/assets/NOTICE.md"])
    if inspection:
        size = inputs[INSPECTION_INPUT]["bytes"]
        guidance = body[:size]
        if (not guidance.startswith(INSPECTION_TITLE + b"\n")
                or guidance != guidance.rstrip() + b"\n" or body[size:size+1] != b"\n"
                or file_identity(guidance) != inputs[INSPECTION_INPUT]):
            raise ValueError("CV inspection workspace installation guidance differs from its source composition.")
        body = body[size+1:]
    if not body or body != body.rstrip() or file_identity(body + b"\n") != inputs["tools/distribution/linux-install.txt"]:
        raise ValueError("Installation instructions do not match their source composition.")
    return source["variant"]


def file_witness(info):
    return (info.st_dev, info.st_ino, info.st_mode, info.st_uid, info.st_gid,
            info.st_size, info.st_nlink, info.st_mtime_ns, info.st_ctime_ns)


def check_staged_inspection_programs(directory, release, checked):
    expected = f"{release['revision']} {INSPECTION_VARIANT}\n".encode()
    for name in ("kareero", "kareero-cli"):
        path = directory / name
        witness = file_witness(checked[name])
        # Execute the checked file descriptor, keeping argv[0] at the real
        # staged entry point. Never run this diagnostic on a retained release.
        flags = os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK
        with os.fdopen(os.open(path, flags), "rb") as stream:
            fd = stream.fileno()
            if (file_witness(os.fstat(fd)) != witness
                    or file_identity(stream.read(LIMIT + 1)) != release["files"][name]
                    or file_witness(os.fstat(fd)) != witness):
                raise ValueError("The staged CV inspection program changed before verification.")
            result = subprocess.run([path, "--check-linux-package"], executable=f"/proc/self/fd/{fd}",
                                    pass_fds=(fd,), cwd=directory, check=True, stdout=subprocess.PIPE,
                                    stderr=subprocess.PIPE, timeout=10)
            content, info = read_file(path, LIMIT, 0o700)
            if (file_witness(os.fstat(fd)) != witness or file_witness(info) != witness
                    or file_identity(content) != release["files"][name]):
                raise ValueError("The staged CV inspection program changed during verification.")
        if result.stdout != expected or result.stderr != b"":
            raise ValueError(f"{name} did not verify the staged CV inspection workspace package identity.")


def checked_manifest(directory, pin=None, installed=False, *, diagnose_inspection=False):
    if diagnose_inspection and not installed:
        raise ValueError("CV inspection diagnostics require a privately staged installation.")
    raw, manifest_info = read_file(directory / "release.json", 16384, 0o600 if installed else None)
    if pin and hashed(raw) != pin:
        raise ValueError("The installed manifest changed.")
    obj = json.loads(raw, object_pairs_hook=unique_object)
    if (not isinstance(obj, dict) or set(obj) != {"format", "revision", "version", "architecture", "files"}
            or type(obj["format"]) is not int or obj["format"] not in ((1, 2, 3) if installed else (2, 3))
            or not valid_revision(obj["revision"])
            or not isinstance(obj["version"], str) or not re.fullmatch(r"\d+\.\d+\.\d+", obj["version"])
            or obj["architecture"] not in ("x86_64", "aarch64")
            or obj["architecture"] != platform.machine()):
        raise ValueError("The distribution does not match this host or package format.")
    files = FORMAT_FILES[obj["format"]]
    if (not isinstance(obj["files"], dict) or set(obj["files"]) != set(files)
            or (obj["format"] == 1 and os.path.lexists(directory / SECRET_HELPER))):
        raise ValueError("The distribution does not match its package format.")
    modern = obj["format"] == 3
    if modern and {item.name for item in directory.iterdir()} != set(files) | {"release.json"}:
        raise ValueError("Unexpected format-3 package members.")
    if modern and not installed and (manifest_info.st_uid != os.getuid() or stat.S_IMODE(manifest_info.st_mode) & 0o7133):
        raise ValueError("Unsafe format-3 manifest permissions.")
    machine = {"x86_64": 62, "aarch64": 183}[obj["architecture"]]
    source_members = {}
    checked_programs = {}
    for name, mode in files.items():
        content, info = read_file(directory / name, SOURCE_LIMITS.get(name, LIMIT), mode if installed else None)
        expected = obj["files"][name]
        if not valid_identity(expected) or file_identity(content) != expected:
            raise ValueError(f"Changed package component: {name}")
        if modern and not installed and (
                info.st_uid != os.getuid() or stat.S_IMODE(info.st_mode) & 0o7022
                or bool(info.st_mode & stat.S_IXUSR) != bool(mode & stat.S_IXUSR)
                or (not mode & stat.S_IXUSR and info.st_mode & 0o111)):
            raise ValueError(f"Unsafe format-3 package component permissions: {name}")
        if name in NATIVE and (
                content[:6] != b"\x7fELF\x02\x01" or int.from_bytes(content[18:20], "little") != machine):
            raise ValueError(f"Wrong executable architecture: {name}")
        if modern and name not in NATIVE:
            source_members[name] = content
        if diagnose_inspection and name in ("kareero", "kareero-cli"):
            checked_programs[name] = info
    if modern:
        variant = verify_source_record(obj, source_members)
        if diagnose_inspection and variant == INSPECTION_VARIANT:
            check_staged_inspection_programs(directory, obj, checked_programs)
            # Recheck the whole installation after the diagnostic, including
            # components other than those executed above.
            return checked_manifest(directory, hashed(raw), installed=True)
    return {"revision": obj["revision"], "manifest": hashed(raw)}, files


def manifest(directory, pin=None, installed=False):
    return checked_manifest(directory, pin, installed)[0]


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
    elsewhere = {}
    for name, file in links.items():
        path = bin_dir / name
        if os.path.lexists(path) and (not path.is_symlink() or os.readlink(path) != str(payload / file)):
            target = Path(os.readlink(path) if path.is_symlink() else "")
            if not target.is_absolute() or target.parts[-4:] != (root.name, "current", "payload", file):
                raise ValueError(f"A different program owns {path}.")
            elsewhere.setdefault(target.parents[2], []).append(str(path))
    if elsewhere:
        other, found = next(iter(elsewhere.items()))
        raise ValueError("\n".join([
            f"The Kareero installation in {other}, which is in another data folder, owns these links:",
            *("  " + path for path in found),
            "Remove them, then run the installer again. The installer removes none of them.",
            f"If that is the installation you use, set XDG_DATA_HOME to {other.parent} in this terminal instead."]))
    move = "Move it to another folder, then run the installer again."
    try:
        other_entry = os.path.lexists(menu) and read(menu, 8192) != desired
    except RegistrationError as error:
        # A link, a folder or a file too large to be an entry.
        raise ValueError(f"{error}. {move}") from None
    if other_entry:
        raise ValueError(f"A different desktop entry exists: {menu}. {move}")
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
    new, files = checked_manifest(here)
    dest = root / "releases" / new["revision"]
    if not os.path.lexists(dest):
        with tempfile.TemporaryDirectory(prefix=".staged-", dir=dest.parent) as tmp:
            stage = Path(tmp) / "release"
            stage.mkdir(mode=0o700)
            for name, mode in {**files, "release.json": 0o600}.items():
                write_new(stage / name, read(here / name, 16384 if name == "release.json" else SOURCE_LIMITS.get(name, LIMIT)), mode)
            checked_manifest(stage, new["manifest"], installed=True, diagnose_inspection=True)
            flush_directory(stage)
            stage.rename(dest)
            flush_directory(dest.parent)
    checked_release(root, new)
    if old:
        checked_release(root, old["active"])
    entry_points("install", root, bin_dir, apps, secret_helper=True)
    if not old or new != old["active"]:
        activate(root, new, old["active"] if old else None)


def knows(manager, option):
    """Whether this manager, which may be of an earlier release, has the option."""
    with contextlib.suppress(OSError):
        return option.encode() in manager.read_bytes()
    return False


def pairing_commands(record, manager, system):
    """The commands which pair the recorded browser again from any terminal, or
    None when they cannot reach its registration."""
    browser = record["browser"]
    folder = absolute(record["manifestPath"]).parents[2]
    home = absolute(os.environ["HOME"])
    settings, origin = {"XDG_DATA_HOME": os.environ.get("XDG_DATA_HOME")}, ""
    if browser == "firefox":
        if folder != configuration(browser):
            return None
    else:
        # A folder below another home belongs to the browser of that home,
        # unless this person chose it.
        chosen = folder == Path(os.environ.get("CHROME_CONFIG_HOME") or "")
        if not folder.is_dir() or not (folder.is_relative_to(home) or chosen):
            return None
        origin = " --extension-origin " + shlex.quote(record["origin"])
        if (folder != home / ".config"
                or os.environ.get("CHROME_CONFIG_HOME") or os.environ.get("XDG_CONFIG_HOME")):
            settings["CHROME_CONFIG_HOME"] = str(folder)
    run = " ".join([*(f"{name}={shlex.quote(value)}" for name, value in settings.items() if value),
                    shlex.quote(str(manager))])
    found = sandboxed_browser(browser, system)
    if found and found["only"] and knows(manager, "--not-sandboxed"):
        origin += " --not-sandboxed"
    if system != Path("/"):
        origin += " --system-root " + shlex.quote(str(system))
    return [f"{run} unpair --browser {browser}", f"{run} pair --browser {browser}{origin}"]


def refuse_data_folder(app):
    """Refuse a data folder which the receiver of any browser refuses."""
    metadata = app.lstat()
    if stat.S_ISLNK(metadata.st_mode):
        raise linked_folder(app)
    if metadata.st_uid != os.getuid() or metadata.st_mode & 0o002:
        raise shared_directory(app, metadata.st_uid)
    if metadata.st_mode & 0o020:
        raise ValueError(f"Kareero's own folder {app} can be changed by a group. Open Kareero once, "
                         "which makes the folder private again.")


def renew_or_report_pairing(app, receiver, manager, *, change, system=Path("/")):
    """Give a paired browser the receiver of the active release, or say what the
    person can do. Without change, only say it. True when it advised pairing
    again."""
    record_path = app / "listing-host-install.json"
    name, browsers, commands = "Your browser", tuple(BROWSERS), None
    try:
        record = read_record(record_path)
        if record is None:
            return
        name, browsers = record["browser"].capitalize(), (record["browser"],)
        commands = pairing_commands(record, manager, system)
        if not change:
            pairing, _, right = inspect_pairing(app, record, receiver)
            if not right:
                refuse_linked_folders(pairing)
                if not os.path.lexists(pairing["executable"]):
                    raise ValueError(f"A file of the pairing is missing: {pairing['executable']}")
                raise ValueError("The pairing has the receiver of another release.")
        elif renew(app, receiver):
            say(f"Kareero kept the {name} pairing. Its receiver, the program which passes your listings to Kareero, "
                "is now the one of this release.")
        # The copy is right. A receiver also refuses some folders which it reads.
        try:
            # Only Firefox's receiver looks at the folders which lead to these files.
            if record["browser"] == "firefox":
                for path in (record_path, *recorded_paths(app, record).values()):
                    ensure_directory(path.parent, create=False)
            refuse_data_folder(app)
        except (OSError, ValueError) as error:
            # Kareero itself does not use a data folder which is a link.
            ready = "" if app.is_symlink() else ", and Kareero itself is ready to use"
            say(f"{name} cannot send listings to Kareero: its receiver, the program which passes your listings "
                f"to Kareero, refuses a folder of the pairing. The pairing is kept{ready}.", f"Reason: {error}")
    # The release is already selected. No fault of the pairing may undo or hide that.
    except Exception as error:
        if commands:
            advice = f"If a file was changed, move it to another folder first. Then pair {name} again:"
        else:
            advice = "To pair it again, move these files to another folder. Then use the pair command in INSTALL.txt:"
            files = [record_path]
            for browser in browsers:
                with contextlib.suppress(KeyError, ValueError):
                    files.extend(paths_for(app, configuration(browser), browser).values())
            commands = [str(path) for path in dict.fromkeys(files) if os.path.lexists(path)]
        say(f"{name} does not use this release of Kareero yet. Until you pair it again, sending a listing can fail "
            "or show faults of another release. Kareero itself is ready to use.",
            f"Reason: {error}", advice, *("  " + command for command in commands))
        return True


def report_sandboxed_browser(app, system, *, pairing_kept):
    """Tell a person who is paired when the browser is only there in a sandbox.
    Writes no file."""
    # No fault here may undo or hide the installation.
    with contextlib.suppress(Exception):
        record = read_record(app / "listing-host-install.json")
        if record:
            words = paired_sandbox_words(record["browser"], system, pairing_kept=pairing_kept)
            if words:
                say(*words)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    task = parser.add_subparsers(dest="action", required=True)
    releases = [task.add_parser(name) for name in ("install", "status", "rollback")]
    pair = task.add_parser("pair")
    pair.add_argument("--browser", choices=BROWSERS, required=True)
    pair.add_argument("--extension-origin", help="Exact installed Chrome, Chromium or Edge extension origin")
    pair.add_argument("--not-sandboxed", action="store_true",
                      help="Pair although only a Snap or a Flatpak was found: you use another copy of this browser")
    # Only the tests use this: where to look for installed browsers instead of /.
    for command in (*releases, pair):
        command.add_argument("--system-root", default=Path("/"), type=absolute, help=argparse.SUPPRESS)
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
                if args.not_sandboxed:
                    command.append("--not-sandboxed")
                if args.system_root != Path("/"):
                    command.extend(["--system-root", str(args.system_root)])
            # The tool has said why it refused. Python's words about it would come last.
            if subprocess.run(command).returncode:
                sys.exit(1)
        else:
            app = root.parent / "com.ejupilabs.kareero"
            advised = renew_or_report_pairing(app, payload / "kareero-listing-host", bin_dir / "kareero-distribution",
                                              change=args.action != "status", system=args.system_root)
            report_sandboxed_browser(app, args.system_root, pairing_kept=not advised)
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
