#!/usr/bin/env python3
"""Pair or unpair the Kareero listing host for one Linux desktop browser."""

import argparse
import contextlib
import errno
import fcntl
import grp
import hashlib
import json
import os
from pathlib import Path
import platform
import pwd
import re
import shlex
import shutil
import stat
import struct
import sys
import time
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
# A Snap or a Flatpak runs a browser in a sandbox, which does not look at this
# registration or cannot start the receiver. One entry for each package: its name
# there, and whether Kareero supports it.
SANDBOXED_PACKAGES = {
    ("chrome", "Flatpak"): ("com.google.Chrome", False),
    ("chromium", "Snap"): ("chromium", False),
    ("chromium", "Flatpak"): ("org.chromium.Chromium", False),
    ("edge", "Flatpak"): ("com.microsoft.Edge", False),
    ("firefox", "Snap"): ("firefox", False),
    ("firefox", "Flatpak"): ("org.mozilla.firefox", False),
}
# The programs of an ordinary copy. A command of PATH is not enough: Ubuntu's only
# starts the Snap.
CHROMIUM_PROGRAMS = {
    "chrome": ("opt/google/chrome/chrome",),
    "chromium": ("usr/lib/chromium/chromium", "usr/lib64/chromium/chromium",
                 "usr/lib64/chromium-browser/chromium-browser"),
    "edge": ("opt/microsoft/msedge/msedge",),
}
FIREFOX_COMMANDS = ("firefox", "firefox-esr", "firefox-beta", "firefox-devedition", "firefox-nightly")
# The oldest Firefox which the add-on accepts.
OLDEST_FIREFOX = 153
INSTALL_BROWSER = {
    "chrome": "Install Google Chrome from https://www.google.com/chrome/ as a deb or rpm package, not the Flatpak.",
    "edge": "Install Microsoft Edge from https://www.microsoft.com/edge as a deb or rpm package, not the Flatpak.",
    "firefox": f"Install Firefox {OLDEST_FIREFOX} or newer as Mozilla's own package (deb or rpm), not the Snap "
               "or the Flatpak, as https://support.mozilla.org/kb/install-firefox-linux explains.",
}
MODES = {"executable": 0o700, "pairing": 0o600, "manifest": 0o600}
MAX_BINARY = 128 * 1024 * 1024
# Linux takes no longer path, its closing zero byte included.
PATH_BYTES = 4096


class RegistrationError(ValueError):
    pass


def json_bytes(value):
    return (json.dumps(value, sort_keys=True, indent=2) + "\n").encode()


def absolute(value):
    path = Path(value)
    if not path.is_absolute() or ".." in path.parts:
        raise RegistrationError("Expected an absolute local path.")
    return path


# The file systems of this computer. A network file system asks another computer
# who belongs to a group.
LOCAL_FILE_SYSTEMS = {"ext2", "ext3", "ext4", "btrfs", "xfs", "tmpfs", "f2fs", "zfs", "bcachefs", "ecryptfs"}


USER_RECORD_FOLDERS = (
    "/etc/userdb",
    "/run/userdb",
    "/run/host/userdb",
    "/usr/local/lib/userdb",
    "/usr/lib/userdb",
)


def list_which_may_be_absent(path):
    """A list which is not there adds no entry; any other failure tells nothing."""
    try:
        return Path(path).read_text()
    except FileNotFoundError:
        return ""
    except (OSError, UnicodeError):
        return None


def user_records(folders, administrator):
    """The names of the files in systemd's user record folders. A folder which
    only its administrator may open is left unseen, as the contract says. Any
    other which cannot be read tells nothing."""
    names = []
    for folder in folders:
        try:
            names.extend(os.listdir(folder))
        except FileNotFoundError:
            continue
        except PermissionError:
            try:
                found = os.stat(folder)
            except OSError:
                return None
            if found.st_uid != administrator or found.st_mode & 0o022:
                return None
        except OSError:
            return None
    return names


def account_lists(user, group):
    """What this computer says about one account and one group. A test replaces it."""
    lists = {}
    for name, path in (
        ("name_services", "/etc/nsswitch.conf"),
        ("accounts", "/etc/passwd"),
        ("groups", "/etc/group"),
    ):
        try:
            lists[name] = Path(path).read_text()
        except (OSError, UnicodeError):
            lists[name] = None
    lists["alternate_accounts"] = list_which_may_be_absent("/usr/lib/passwd")
    lists["alternate_groups"] = list_which_may_be_absent("/usr/lib/group")
    lists["user_records"] = user_records(USER_RECORD_FOLDERS, 0)
    try:
        os.lstat("/var/lib/sss/pipes/nss")
        lists["directory_service_running"] = True
    except FileNotFoundError:
        lists["directory_service_running"] = False
    except OSError:
        lists["directory_service_running"] = True
    try:
        lists["account_name"] = pwd.getpwuid(user).pw_name
    except (KeyError, OSError):
        lists["account_name"] = None
    try:
        found = grp.getgrgid(group)
        lists["group"] = (found.gr_name, list(found.gr_mem))
    except (KeyError, OSError):
        lists["group"] = None
    return lists


def local_sources(services, directory_service_running):
    """The sources of accounts and groups, or None unless every one of them is of
    this computer."""
    named, found = set(), set()
    for line in services.splitlines():
        database, colon, sources = line.split("#", 1)[0].partition(":")
        database = database.strip()
        if not colon or database not in ("passwd", "group", "initgroups"):
            continue
        # An action such as [NOTFOUND=return] names no source.
        for source in re.sub(r"\[[^\]]*(\]|$)", " ", sources).split():
            local = source in ("files", "compat", "systemd", "altfiles", "mymachines")
            if not local and not (source == "sss" and not directory_service_running):
                return None
            named.add(database)
            found.add(source)
    return found if {"passwd", "group"} <= named else None


def entries(text, fields):
    """Every entry, or None when a line cannot be understood. A line which
    starts with + or - asks a directory service."""
    found = [line.split(":") for line in text.split("\n") if line and not line.startswith("#")]
    if any(len(entry) != fields or entry[0].startswith(("+", "-")) for entry in found):
        return None
    return found


def group_is_theirs_alone(user, group, lists):
    name, resolved = lists["account_name"], lists["group"]
    if (
        name is None
        or resolved is None
        or resolved[0] != name
        or any(member != name for member in resolved[1])
        or any(lists[key] is None for key in ("name_services", "accounts", "groups"))
    ):
        return False
    sources = local_sources(lists["name_services"], lists["directory_service_running"])
    if sources is None:
        return False
    account_list, group_list = lists["accounts"], lists["groups"]
    if "altfiles" in sources:
        if lists["alternate_accounts"] is None or lists["alternate_groups"] is None:
            return False
        account_list += "\n" + lists["alternate_accounts"]
        group_list += "\n" + lists["alternate_groups"]
    if "systemd" in sources:
        theirs = {name, str(user), str(group)}
        records = lists["user_records"]
        if records is None or any(theirs & set(record.rsplit(".", 1)[0].split(":")) for record in records):
            return False
    accounts, groups = entries(account_list, 7), entries(group_list, 4)
    if accounts is None or groups is None:
        return False
    number = re.compile("[0-9]+").fullmatch
    if not all(number(entry[2]) and number(entry[3]) for entry in accounts):
        return False
    if not all(number(entry[2]) for entry in groups):
        return False
    own = [entry for entry in accounts if entry[0] == name]
    if not own or any((int(entry[2]), int(entry[3])) != (user, group) for entry in own):
        return False
    if any(entry[0] != name and int(entry[3]) == group for entry in accounts):
        return False
    listed = [entry for entry in groups if int(entry[2]) == group]
    return bool(listed) and all(
        entry[0] == name and set(entry[3].split(",")) <= {"", name} for entry in listed
    )


def on_this_computer(path):
    kind, longest = None, -1
    with open("/proc/self/mountinfo", encoding="utf-8", errors="surrogateescape") as mounts:
        for line in mounts:
            head, _, tail = line.partition(" - ")
            point = re.sub(r"\\([0-7]{3})", lambda code: chr(int(code[1], 8)), head.split()[4])
            # A later mount at the same point hides the earlier one.
            if (path == Path(point) or Path(point) in path.parents) and len(point) >= longest:
                kind, longest = tail.split()[0], len(point)
    return kind in LOCAL_FILE_SYSTEMS


def access_list_adds_nobody(path, user, group):
    """Read the kernel's form of a POSIX access control list."""
    try:
        data = os.getxattr(path, "system.posix_acl_access", follow_symlinks=False)
    except OSError as error:
        return error.errno in (errno.ENODATA, errno.ENOTSUP)
    if len(data) < 4 or (len(data) - 4) % 8 or struct.unpack_from("<I", data)[0] != 2:
        return False
    found = list(struct.iter_unpack("<HHI", data[4:]))
    mask = next((permissions for tag, permissions, _ in found if tag == 0x10), 2)
    for tag, permissions, number in found:
        if tag in (0x02, 0x08):
            if permissions & mask & 2 and number != (user if tag == 0x02 else group):
                return False
        elif tag not in (0x01, 0x04, 0x10, 0x20):
            return False
    return True


def only_owner_writes(path, metadata):
    """Whether the permission bits and access control list let no other account
    write. A group of the user's own with no other member adds nobody."""
    if metadata.st_mode & 0o002:
        return False
    if not metadata.st_mode & 0o020:
        return True
    user, group = os.getuid(), metadata.st_gid
    return (
        group_is_theirs_alone(user, group, account_lists(user, group))
        and on_this_computer(path)
        and access_list_adds_nobody(path, user, group)
    )


def shared_directory(path, owner):
    refused = (
        f"{path} is shared: other accounts can change it, or Kareero could not confirm "
        "that only yours can. It was not used."
    )
    if owner != os.getuid():
        return RegistrationError(
            f"{refused} It belongs to the system, so an administrator has to change it. "
            "You can also use a place which is not below it."
        )
    return RegistrationError(
        f"{refused} Remove write permission for the group and others with: "
        f"chmod go-w {shlex.quote(str(path))}"
    )


def linked_folder(directory):
    return RegistrationError(
        f"{directory} is a link. Kareero does not use a folder which is reached through a link. "
        "Put the real folder there."
    )


def ensure_directory(path, create=True):
    """Make the folder if asked, and refuse one which is linked or shared."""
    # Accept a user's normal home, system ancestors, and sticky temp roots used
    # by isolated profiles. Nothing writable by another user may parent a file.
    for directory in (*reversed(path.parents), path):
        if create:
            with contextlib.suppress(FileExistsError):
                directory.mkdir(mode=0o700)
        metadata = directory.lstat()
        if stat.S_ISLNK(metadata.st_mode):
            raise linked_folder(directory)
        sticky_root = metadata.st_uid == 0 and bool(metadata.st_mode & stat.S_ISVTX)
        if not stat.S_ISDIR(metadata.st_mode) or metadata.st_uid not in (0, os.getuid()):
            raise RegistrationError(f"Untrusted directory: {directory}")
        if not sticky_root and not only_owner_writes(directory, metadata):
            raise shared_directory(directory, metadata.st_uid)
    metadata = path.lstat()
    if metadata.st_uid != os.getuid():
        raise RegistrationError(f"A user-owned directory is required: {path}")
    if not only_owner_writes(path, metadata):
        raise shared_directory(path, metadata.st_uid)


def read_file(path, limit, mode=None):
    flags = os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK
    try:
        descriptor = os.open(path, flags)
    except OSError as error:
        if error.errno == errno.ELOOP and os.path.islink(path):
            raise RegistrationError(f"A link is where a file belongs: {path}") from None
        raise
    # Python would report a folder by the number of the open file, without its path.
    if stat.S_ISDIR(os.fstat(descriptor).st_mode):
        os.close(descriptor)
        raise RegistrationError(f"A folder is where a file belongs: {path}")
    with os.fdopen(descriptor, "rb") as stream:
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
        return parsed_record(path)
    except RegistrationError:
        raise
    except (ValueError, TypeError, RecursionError):
        # What Python says about such bytes helps nobody.
        raise RegistrationError(f"The record of the pairing is damaged: {path}") from None


def parsed_record(path):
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
        any(not isinstance(record[key], str) for key in ("id", "browser", "origin", "manifestPath"))
        or str(uuid.UUID(record["id"])) != record["id"]
        or record["browser"] not in BROWSERS
        or not valid_principal(record["browser"], record["origin"])
        or Path(record["manifestPath"]).parts[-3:] != (*BROWSERS[record["browser"]].parts, HOST_NAME + ".json")
    ):
        raise RegistrationError("Invalid installation identity.")
    registration = record["manifestPath"]
    try:
        encoded = os.fsencode(registration)
        # The hidden file beside the registration has the longest path.
        beside = os.fsencode(staged(Path(registration), record["id"]))
        possible = (b"\0" not in encoded and all(len(part) <= 255 for part in encoded.split(b"/"))
                    and len(beside) < PATH_BYTES)
    except UnicodeError:
        possible = False
    full = os.path.isabs(registration) and ".." not in Path(registration).parts
    fault = None
    if not possible:
        fault = "no file can have"
    elif not full:
        fault = "is not a full path"
    elif any(part in ("", ".") for part in registration.split("/")[1:]):
        # Pairing keeps the two slashes with which a setting may begin.
        written = None
        with contextlib.suppress(KeyError, ValueError):
            written = str(paths_for(path.parent, configuration(record["browser"]), record["browser"])["manifest"])
        if registration != written:
            fault = "is not written in its plain form, with an empty part or a part which is only a dot"
    if fault:
        shown = "".join(c if c.isprintable() else repr(c)[1:-1] for c in registration)
        raise RegistrationError(
            f"The record of the pairing, {path}, names a registration at a path which {fault}: {shown}"
        )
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


def installed_package(kind, name, system):
    if kind == "Snap":
        places = [system / mounted / name for mounted in ("snap", "var/lib/snapd/snap")]
    else:
        data = os.getenv("XDG_DATA_HOME")
        roots = (system / "var/lib/flatpak", Path(os.environ["HOME"], ".local/share/flatpak"),
                 data and Path(data, "flatpak"), os.getenv("FLATPAK_USER_DIR"))
        places = [Path(root, "app", name) for root in roots if root]
    return any(os.path.lexists(place / "current") for place in places)


def firefox_version(folder):
    """The main version number of the Firefox in this folder, or None."""
    with contextlib.suppress(OSError, UnicodeError):
        found = re.search(r"^Milestone=([0-9]+)\.", (folder / "platform.ini").read_text(), re.MULTILINE)
        if found:
            return int(found[1])
    return None


def ordinary_copy(browser, system):
    """The folder of a copy which is not in a sandbox, and the folder of a
    Firefox which is too old for the add-on. Either can be None. A file which
    cannot be looked at is not there: this never stops a command."""
    if browser != "firefox":
        programs = (system / name for name in CHROMIUM_PROGRAMS[browser])
        return next((program.parent for program in programs if os.path.isfile(program)), None), None
    folders = [library.parent for pattern in ("usr/lib*/firefox*/libxul.so", "opt/firefox*/libxul.so")
               for library in sorted(system.glob(pattern))]
    # Mozilla's archive can be anywhere. Its guide links the program into PATH.
    for command in FIREFOX_COMMANDS:
        program = shutil.which(command)
        if program:
            folder = Path(os.path.realpath(program)).parent
            if os.path.isfile(folder / "libxul.so"):
                folders.append(folder)
    old = None
    for folder in folders:
        version = firefox_version(folder)
        if version is None or version >= OLDEST_FIREFOX:
            return folder, None
        old = old or folder
    return None, old


def sandboxed_browser(browser, system):
    """What is installed of a browser of which an unsupported Snap or Flatpak is
    there, or None. "only" says that no copy which works was found."""
    kinds, supported = [], False
    for (named, kind), (package, works) in SANDBOXED_PACKAGES.items():
        if named == browser and installed_package(kind, package, system):
            if works:
                supported = True
            else:
                kinds.append(kind)
    if not kinds:
        return None
    folder, old = ordinary_copy(browser, system)
    return {"kinds": kinds, "folder": folder, "old": old, "only": not (folder or supported)}


def each_of(kinds):
    return " and ".join("a " + kind for kind in kinds)


def why_not_supported(name, found):
    if found["old"]:
        return (f"Kareero does not support {name} installed as {each_of(found['kinds'])} yet, and the {name} in "
                f"{found['old']} is older than {OLDEST_FIREFOX}, which Kareero Listing Inbox needs.")
    only = (f"The only {name} found on this computer is" if len(found["kinds"]) == 1
            else f"The only copies of {name} found on this computer are")
    return f"{only} {each_of(found['kinds'])}, and Kareero does not support browsers installed that way yet."


def next_steps(browser, recorded, *, pairing=False, pairing_kept=True):
    """What to do for a person who has no other copy of the browser. recorded is
    the browser which is paired now, or None. pairing says that this is the
    refusal of the pair command."""
    # Chromium is nowhere offered outside a sandbox for every system, and
    # Microsoft offers no Edge package for ARM64.
    other = browser == "chromium" or (browser == "edge" and platform.machine() == "aarch64")
    advised = "chrome" if other else browser
    steps = []
    firefox_stays = recorded == "firefox" == advised
    if recorded and not firefox_stays:
        steps.append(f"Unpair the paired {recorded.capitalize()} first, with --browser {recorded}.")
    if other:
        steps.append("Use Google Chrome instead.")
    steps.append(INSTALL_BROWSER[advised])
    if advised == "firefox":
        again = " and run this command again" if pairing and not firefox_stays else ""
        steps.append(f"Then add Kareero Listing Inbox to that Firefox{again}.")
        if firefox_stays and pairing_kept:
            steps.append("You do not need to pair again.")
    else:
        option = "--browser chrome and " if other else ""
        steps.append(f"Then add the Kareero extension to it and pair it with {option}the ID shown there.")
    return " ".join(steps)


def another_copy(name, found):
    version = f" {OLDEST_FIREFOX} or newer" if found["old"] else ""
    return f"If you use another {name}{version}, which is neither a Snap nor a Flatpak,"


def refused_words(browser, found, record_path):
    """Why pairing this browser is refused, before anything is written."""
    name, existing = browser.capitalize(), os.path.lexists(record_path)
    recorded = None
    with contextlib.suppress(OSError, ValueError):
        record = read_record(record_path)
        recorded = record and record["browser"]
    start = "The existing pairing was not changed." if existing else "Nothing was paired."
    return "\n".join([
        f"{start} {why_not_supported(name, found)}",
        next_steps(browser, recorded, pairing=True),
        f"{another_copy(name, found)} run this command again with --not-sandboxed.",
    ])


def paired_words(browser, found):
    """What to say after pairing."""
    words = []
    if found:
        name, kinds = browser.capitalize(), found["kinds"]
        if found["folder"]:
            those = "that one" if len(kinds) == 1 else "those"
            words.append(f"{name} in {found['folder']} is paired. This computer also has {name} as {each_of(kinds)}. "
                         f"Kareero does not support {those} yet, so send listings from the {name} in "
                         f"{found['folder']}.")
        elif found["only"]:
            those = " and the ".join(kinds)
            words.append(f"Paired for the {name} you use outside a Snap or Flatpak. Kareero does not support the "
                         f"{those} found on this computer yet.")
    return [*words, "The connection is confirmed when a first listing arrives in the Browser inbox."]


def paired_sandbox_words(browser, system, *, pairing_kept):
    """What a person who is already paired has to know, or nothing."""
    found = sandboxed_browser(browser, system)
    if not found or not found["only"]:
        return []
    name = browser.capitalize()
    return [f"{why_not_supported(name, found)} Listings from it may never arrive.",
            next_steps(browser, browser, pairing_kept=pairing_kept),
            f"{another_copy(name, found)} nothing has to change."]


def say(*lines):
    """Write to standard error. One which is closed, full or no longer read
    changes neither the exit code nor the standard output."""
    # Without a standard error, print would write into the standard output.
    if sys.stderr is None:
        return
    data = "".join(line + "\n" for line in lines).encode(sys.stderr.encoding, "backslashreplace")
    # Nothing stays in a buffer of Python, which would fail again at the exit.
    with contextlib.suppress(OSError):
        while data:
            data = data[os.write(sys.stderr.fileno(), data):]


def configuration(browser):
    """The folder below which this browser looks for its registrations."""
    home = absolute(os.environ["HOME"])
    return home if browser == "firefox" else absolute(
        os.getenv("CHROME_CONFIG_HOME")
        or os.getenv("XDG_CONFIG_HOME")
        or home / ".config"
    )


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
    # The record also holds the device and inode written with each file. A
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


def other_data_folder(registration, app):
    """The other data folder whose receiver this registration names, if it is there."""
    try:
        receiver = Path(json.loads(read_file(registration, 8192)[0])["path"])
        folder = receiver.parents[1]
        if (receiver.is_absolute()
                and receiver == paths_for(folder, folder, "firefox")["executable"]
                and folder.name == app.name
                and receiver.is_file()
                and not os.path.samefile(folder, app)):
            return folder
    except (OSError, ValueError, TypeError, KeyError, IndexError, RecursionError):
        pass
    return None


def prepare(record_path, paths, data, browser, origin):
    for kind, path in paths.items():
        if os.path.lexists(path):
            move = "Move that file to another folder, then pair again."
            other = other_data_folder(path, record_path.parent) if kind == "manifest" else None
            if other:
                move = (
                    f"It is the registration of the Kareero installation whose data folder is {other}. "
                    "Moving it stops that installation from receiving listings from this browser. "
                    "To pair this one, move that file to another folder, then pair again."
                )
            raise RegistrationError(
                f"An unmanaged destination already exists: {path}. Nothing was replaced. {move}"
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
        # Exclusive publication. The content digests in this record let an
        # interrupted install resume without adopting a different file.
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


def lock_for_renewal(descriptor):
    # An open Kareero holds this lock for one operation at a time. An
    # installation waits for that, and never for longer.
    deadline = time.monotonic() + 2
    while True:
        try:
            fcntl.flock(descriptor, fcntl.LOCK_EX | fcntl.LOCK_NB)
            return
        except BlockingIOError:
            if time.monotonic() > deadline:
                raise RegistrationError("Kareero is using its data folder. Close Kareero.") from None
            time.sleep(0.01)


def recorded_paths(app, record):
    # The recorded registration counts, whatever is set for this command.
    return {**paths_for(app, app, record["browser"]), "manifest": absolute(record["manifestPath"])}


def inspect_pairing(app, record, host):
    """Read the recorded pairing against the receiver of a release, and write
    nothing. Returns its paths, what pairing would write now and whether the
    copy already is that receiver. Refuses any other file of the pairing."""
    paths = recorded_paths(app, record)
    data = payloads(paths, binary_bytes(host), record["origin"])
    digests = {kind: hashlib.sha256(value).hexdigest() for kind, value in data.items()}
    current = check_inventory(paths, record)
    for kind in ("pairing", "manifest"):
        if not current[kind][0]:
            raise RegistrationError(f"A file of the pairing is missing: {paths[kind]}")
        # Otherwise the browser may start a copy in another folder.
        if digests[kind] != record["files"][kind][2]:
            raise RegistrationError("The browser's registration does not fit this release and this data folder.")
    right = current["executable"][0] and digests["executable"] == record["files"]["executable"][2]
    return paths, data, right


def refuse_linked_folders(paths):
    for path in paths.values():
        for folder in reversed(path.parents):
            if folder.is_symlink():
                raise linked_folder(folder)


def renew(app, host):
    """Give the recorded pairing the receiver of another release and say whether
    it changed. Only the copy of the receiver and the record are written."""
    record_path = app / "listing-host-install.json"
    if not os.path.lexists(record_path):
        return False
    # A pairing which is right needs nothing, whoever holds its folders. Anything
    # else is looked at again below, which gives the reason.
    with contextlib.suppress(OSError, ValueError):
        record = read_record(record_path)
        if record is None or inspect_pairing(app, record, host)[2]:
            return False
    ensure_directory(app)
    with contextlib.ExitStack() as stack:
        lock = os.open(app, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
        stack.callback(os.close, lock)
        lock_for_renewal(lock)
        record = read_record(record_path)
        if record is None:
            return False
        paths = recorded_paths(app, record)
        target = paths["executable"]
        ensure_directory(target.parent)
        if os.path.lexists(paths["manifest"].parent):
            ensure_directory(paths["manifest"].parent)
        paths, data, right = inspect_pairing(app, record, host)
        if right:
            return False
        for path in paths.values():
            staged(path, record["id"]).unlink(missing_ok=True)
        transaction = str(uuid.uuid4())
        new_receiver, new_record = staged(target, transaction), staged(record_path, transaction)
        try:
            identity = write_new(new_receiver, data["executable"], MODES["executable"])
            files = {**record["files"], "executable": identity}
            write_new(new_record, json_bytes({**record, "id": transaction, "files": files}), 0o600)
        except BaseException:
            new_receiver.unlink(missing_ok=True)
            new_record.unlink(missing_ok=True)
            raise
        # The record never names a file which has other bytes, so that unpairing
        # works after a stop. The old copy has to be gone before the new record.
        target.unlink(missing_ok=True)
        flush_directory(target.parent)
        os.replace(new_record, record_path)
        flush_directory(app)
        os.link(new_receiver, target)
        new_receiver.unlink()
        flush_directory(target.parent)
        return True


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="action", required=True)
    pair = commands.add_parser("install")
    pair.add_argument("--browser", choices=BROWSERS, required=True)
    pair.add_argument("--extension-origin", help="Exact installed Chrome, Chromium, or Edge extension origin")
    pair.add_argument("--host", required=True, type=absolute)
    pair.add_argument("--not-sandboxed", action="store_true",
                      help="Pair although only a Snap or a Flatpak was found: you use another copy of this browser")
    # Only the tests use this: where to look for installed browsers instead of /.
    pair.add_argument("--system-root", default=Path("/"), type=absolute, help=argparse.SUPPRESS)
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
    config = configuration(args.browser)
    if args.browser != "firefox" and os.getenv("CHROME_USER_DATA_DIR"):
        raise RegistrationError(
            "Use a standard user-data directory for this installation."
        )
    paths = paths_for(app, config, args.browser)
    if args.action == "uninstall" and not app.is_dir():
        raise RegistrationError("No matching managed installation was found.")
    record_path = app / "listing-host-install.json"
    if args.action == "install":
        found = sandboxed_browser(args.browser, args.system_root)
        if found and found["only"] and not args.not_sandboxed:
            raise RegistrationError(refused_words(args.browser, found, record_path))
    ensure_directory(app)
    # The receiver reads only a data folder which no group can write to.
    if args.action == "install" and app.lstat().st_mode & 0o022:
        raise RegistrationError(
            f"Kareero's own folder {app} can be changed by a group. Nothing was paired. "
            "Open Kareero once, which makes the folder private again, and run the command again."
        )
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
            say(*paired_words(args.browser, found))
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
