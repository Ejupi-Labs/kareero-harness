#!/usr/bin/env python3
"""Pair or unpair the Kareero listing host for one Linux desktop browser."""

import argparse
import contextlib
import fcntl
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import stat
import sys
import uuid

HOST_NAME = "com.ejupilabs.kareero.listing"
FIREFOX_ID = "listing-inbox@kareero.org"
FIREFOX_PRINCIPAL = "firefox-addon:" + FIREFOX_ID
BROWSERS = {
    "chrome": Path("google-chrome/NativeMessagingHosts"),
    "chromium": Path("chromium/NativeMessagingHosts"),
    "edge": Path("microsoft-edge/NativeMessagingHosts"),
    "firefox": Path(".mozilla/native-messaging-hosts"),
}
MODES = {"executable": 0o700, "pairing": 0o600, "manifest": 0o600}
MAX_BINARY = 128 * 1024 * 1024


class RegistrationError(ValueError):
    pass


def json_bytes(value):
    return (json.dumps(value, sort_keys=True, indent=2) + "\n").encode()


def absolute(value):
    path = Path(value)
    if not path.is_absolute() or ".." in path.parts:
        raise RegistrationError("Expected an absolute local path.")
    return path


def ensure_directory(path):
    # Accept a user's normal home, system ancestors, and sticky temp roots used
    # by isolated profiles. Nothing writable by another user may parent a file.
    for directory in (*reversed(path.parents), path):
        try:
            directory.mkdir(mode=0o700)
        except FileExistsError:
            pass
        metadata = directory.lstat()
        sticky_root = metadata.st_uid == 0 and bool(metadata.st_mode & stat.S_ISVTX)
        if (
            not stat.S_ISDIR(metadata.st_mode)
            or metadata.st_uid not in (0, os.getuid())
            or (metadata.st_mode & 0o022 and not sticky_root)
        ):
            raise RegistrationError(f"Untrusted directory: {directory}")
    if path.lstat().st_uid != os.getuid() or path.lstat().st_mode & 0o022:
        raise RegistrationError(f"A user-owned directory is required: {path}")


def read_file(path, limit, mode=None):
    flags = os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK
    with os.fdopen(os.open(path, flags), "rb") as stream:
        metadata = os.fstat(stream.fileno())
        if not stat.S_ISREG(metadata.st_mode) or metadata.st_size > limit:
            raise RegistrationError(f"Expected a bounded regular file: {path}")
        if mode is not None and (
            metadata.st_uid != os.getuid() or stat.S_IMODE(metadata.st_mode) != mode
        ):
            raise RegistrationError(f"File ownership or permissions changed: {path}")
        data = stream.read(limit + 1)
        if len(data) != metadata.st_size:
            raise RegistrationError(f"File size changed: {path}")
        return data, metadata


def binary_bytes(path):
    binary, metadata = read_file(path, MAX_BINARY)
    machine = {"x86_64": 62, "aarch64": 183}.get(platform.machine())
    if (
        path.name != "kareero-listing-host"
        or metadata.st_uid not in (0, os.getuid())
        or metadata.st_mode & 0o022
        or not os.access(path, os.X_OK)
        or binary[:6] != b"\x7fELF\x02\x01"
        or len(binary) < 20
        or int.from_bytes(binary[18:20], "little") != machine
    ):
        raise RegistrationError(
            "Select the trusted native kareero-listing-host executable for this Linux architecture."
        )
    return binary


def flush_directory(path):
    fd = os.open(path, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


def write_new(path, data, mode):
    with os.fdopen(
        os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, mode), "wb"
    ) as stream:
        stream.write(data)
        stream.flush()
        os.fchmod(stream.fileno(), mode)
        os.fsync(stream.fileno())
        metadata = os.fstat(stream.fileno())
    flush_directory(path.parent)
    return [metadata.st_dev, metadata.st_ino, hashlib.sha256(data).hexdigest()]


def valid_principal(browser, value):
    if browser == "firefox":
        return value == FIREFOX_PRINCIPAL
    return isinstance(value, str) and re.fullmatch(r"chrome-extension://[a-p]{32}/", value) is not None


def read_record(path):
    try:
        data, _ = read_file(path, 8192, 0o600)
    except FileNotFoundError:
        return None
    record = json.loads(data)
    if (
        not isinstance(record, dict)
        or set(record)
        != {"version", "id", "browser", "origin", "manifestPath", "files"}
        or record["version"] != 1
    ):
        raise RegistrationError("Unknown installation record.")
    if (
        str(uuid.UUID(record["id"])) != record["id"]
        or record["browser"] not in BROWSERS
        or not valid_principal(record["browser"], record["origin"])
    ):
        raise RegistrationError("Invalid installation identity.")
    files = record["files"]
    if not isinstance(files, dict) or set(files) != set(MODES):
        raise RegistrationError("Invalid installation inventory.")
    for identity in files.values():
        if (
            not isinstance(identity, list)
            or len(identity) != 3
            or any(type(n) is not int or n < 0 for n in identity[:2])
            or not re.fullmatch("[0-9a-f]{64}", identity[2])
        ):
            raise RegistrationError("Invalid installed file identity.")
    return record


def paths_for(app, config, browser):
    return {
        "executable": app / "native-messaging" / "kareero-listing-host",
        "pairing": app / "listing-companion.origin",
        "manifest": config / BROWSERS[browser] / (HOST_NAME + ".json"),
    }


def staged(path, transaction):
    return path.with_name("." + path.name + ".install-" + transaction)


def matches(path, identity, mode):
    try:
        data, _ = read_file(path, MAX_BINARY if mode == 0o700 else 8192, mode)
    except FileNotFoundError:
        return False
    # The record also holds the device and inode written at installation. A
    # restart can renumber the disk, so only path, owner, mode and bytes decide.
    if hashlib.sha256(data).hexdigest() != identity[2]:
        raise RegistrationError(
            f"An installed path was replaced or changed; leaving it untouched: {path}"
        )
    return True


def check_inventory(paths, record):
    inventory = {}
    for kind, path in paths.items():
        identity, mode = record["files"][kind], MODES[kind]
        inventory[kind] = (
            matches(path, identity, mode),
            matches(staged(path, record["id"]), identity, mode),
        )
    return inventory


def payloads(paths, binary, origin):
    allowed = (
        {"allowed_extensions": [FIREFOX_ID]}
        if origin == FIREFOX_PRINCIPAL
        else {"allowed_origins": [origin]}
    )
    return {
        "executable": binary,
        "pairing": (origin + "\n").encode(),
        "manifest": json_bytes(
            {
                "name": HOST_NAME,
                "description": "Review a browser listing in Kareero",
                "path": str(paths["executable"]),
                "type": "stdio",
                **allowed,
            }
        ),
    }


def prepare(record_path, paths, data, browser, origin):
    if any(os.path.lexists(path) for path in paths.values()):
        raise RegistrationError(
            "An unmanaged destination already exists. Nothing was replaced."
        )
    transaction = str(uuid.uuid4())
    record = {
        "version": 1,
        "id": transaction,
        "browser": browser,
        "origin": origin,
        "manifestPath": str(paths["manifest"]),
        "files": {},
    }
    created = []
    published = False
    try:
        for kind, path in paths.items():
            temporary = staged(path, transaction)
            record["files"][kind] = write_new(temporary, data[kind], MODES[kind])
            created.append(temporary)
        temporary = staged(record_path, transaction)
        write_new(temporary, json_bytes(record), 0o600)
        # Exclusive publication. The staged inode identities in this record
        # let an interrupted install resume without adopting a foreign file.
        try:
            os.link(temporary, record_path)
            published = True
            flush_directory(record_path.parent)
        finally:
            temporary.unlink()
        return record
    finally:
        if not published:
            for path in created:
                path.unlink()


def install(record_path, paths, record, browser, origin, binary):
    data = payloads(paths, binary, origin)
    if record is None:
        record = prepare(record_path, paths, data, browser, origin)
    expected = record["files"]
    if record["origin"] != origin or any(
        hashlib.sha256(value).hexdigest() != expected[kind][2]
        for kind, value in data.items()
    ):
        raise RegistrationError(
            "A different installation is already recorded. Unpair it explicitly before changing it."
        )
    current = check_inventory(paths, record)
    if any(
        not current_path and not stage_path
        for current_path, stage_path in current.values()
    ):
        raise RegistrationError(
            "An installation file is missing. Unpair the recorded installation before reinstalling."
        )
    # Publish the manifest last, after executable and caller authorization exist.
    for kind, path in paths.items():
        installed, pending = current[kind]
        temporary = staged(path, record["id"])
        if not installed:
            os.link(temporary, path)
            flush_directory(path.parent)
        if pending:
            temporary.unlink()
            flush_directory(path.parent)
    return paths["manifest"]


def uninstall(record_path, paths, record):
    if record is None:
        raise RegistrationError("No matching managed installation was found.")
    # Check all managed objects before changing any of them. A completed
    # removal or an interrupted install can legitimately leave a path absent.
    current = check_inventory(paths, record)
    for kind, path in reversed(tuple(paths.items())):
        installed, pending = current[kind]
        if installed:
            path.unlink()
        if pending:
            staged(path, record["id"]).unlink()
        if installed or pending:
            flush_directory(path.parent)
    record_path.unlink()
    flush_directory(record_path.parent)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="action", required=True)
    pair = commands.add_parser("install")
    pair.add_argument("--browser", choices=BROWSERS, required=True)
    pair.add_argument("--extension-origin", help="Exact installed Chrome, Chromium, or Edge extension origin")
    pair.add_argument("--host", required=True, type=absolute)
    unpair = commands.add_parser("uninstall")
    unpair.add_argument("--browser", choices=BROWSERS, required=True)
    args = parser.parse_args()
    if sys.platform != "linux" or os.getuid() == 0 or os.getuid() != os.geteuid():
        raise RegistrationError("Run as the normal Linux desktop user.")
    if args.action == "install":
        if args.browser == "firefox":
            if args.extension_origin is not None:
                raise RegistrationError("Firefox uses the fixed paired add-on ID.")
            principal = FIREFOX_PRINCIPAL
        else:
            principal = args.extension_origin
            if not valid_principal(args.browser, principal):
                raise RegistrationError(
                    "Use the exact origin of your installed extension, including the final slash."
                )
    home = absolute(os.environ["HOME"])
    app = (
        absolute(os.getenv("XDG_DATA_HOME") or home / ".local" / "share")
        / "com.ejupilabs.kareero"
    )
    config = home if args.browser == "firefox" else absolute(
        os.getenv("CHROME_CONFIG_HOME")
        or os.getenv("XDG_CONFIG_HOME")
        or home / ".config"
    )
    if args.browser != "firefox" and os.getenv("CHROME_USER_DATA_DIR"):
        raise RegistrationError(
            "Use a standard user-data directory for this installation."
        )
    paths = paths_for(app, config, args.browser)
    if args.action == "uninstall" and not app.is_dir():
        raise RegistrationError("No matching managed installation was found.")
    ensure_directory(app)
    record_path = app / "listing-host-install.json"
    with contextlib.ExitStack() as stack:
        # Firefox discovers the same manifest from every XDG data root sharing
        # this home. Serialize that destination before the per-app transaction.
        if args.browser == "firefox":
            registry = paths["manifest"].parent
            ensure_directory(registry)
            shared = os.open(registry, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
            stack.callback(os.close, shared)
            fcntl.flock(shared, fcntl.LOCK_EX)
        lock = os.open(app, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
        stack.callback(os.close, lock)
        fcntl.flock(lock, fcntl.LOCK_EX)
        record = read_record(record_path)
        if record and record["browser"] != args.browser:
            raise RegistrationError(
                "A different browser owns the recorded installation."
            )
        if record and record["manifestPath"] != str(paths["manifest"]):
            raise RegistrationError(
                "The browser configuration directory differs from the original installation."
            )
        if args.action == "install":
            binary = binary_bytes(args.host)
            for path in paths.values():
                ensure_directory(path.parent)
            print(
                install(
                    record_path,
                    paths,
                    record,
                    args.browser,
                    principal,
                    binary,
                )
            )
        else:
            if record is None:
                raise RegistrationError("No matching managed installation was found.")
            for path in paths.values():
                if path.parent.exists():
                    ensure_directory(path.parent)
            uninstall(record_path, paths, record)
            print("Removed the managed listing host registration and pairing.")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, TypeError, KeyError) as error:
        print(str(error), file=sys.stderr)
        sys.exit(1)
