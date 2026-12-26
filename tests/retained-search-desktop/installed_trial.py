"""Inner entry for one isolated installed retained-search qualification."""

from contextlib import contextmanager, closing
from dataclasses import dataclass
import hashlib
import json
import os
from pathlib import Path
import pwd
import re
import selectors
import signal
import socket
import stat
import subprocess
import sys
import tempfile
from time import monotonic, sleep


COUNTS = {"windows": 4, "charges": 1, "polls": 1, "arrivals": 1, "effects": 2, "references": 1}
PHASE_REASONS = {
    "arguments": "invalid-input",
    "account": "account-unavailable",
    "archive": "archive-unverified",
    "install": "install-refused",
    "installed-identity": "installed-identity-unverified",
    "fresh-profile": "occupied-profile",
    "desktop": "desktop-unavailable",
    "journey": "journey-unconfirmed",
    "retirement": "shutdown-unconfirmed",
}
_ORIGINS = frozenset({"opportunities", "agent"})
_APPLICATION = "com.ejupilabs.kareero"
_VERSION = r"[0-9]+\.[0-9]+\.[0-9]+(?:[-+][0-9A-Za-z.-]+)?"
_OUTPUT_LIMIT = 16384
_MEMBER_LIMIT = 160 * 1024 * 1024
_ARCHIVE_LIMIT = 640 * 1024 * 1024


@dataclass(frozen=True, repr=False)
class Pins:
    origin: str
    archive: Path
    revision: str
    tree: str
    archive_sha256: str
    binary_sha256: str


class TrialFailure(RuntimeError):
    def __init__(self, phase, reason=None):
        self.phase = phase
        self.reason = reason if reason is not None else PHASE_REASONS[phase]
        super().__init__(self.phase, self.reason)


def accepts_failure(phase, reason, *, origin=None):
    """Pure check of the inner and installed-session closed failure vocabulary."""
    if type(phase) is not str or type(reason) is not str:
        return False
    if phase in PHASE_REASONS:
        return PHASE_REASONS[phase] == reason
    try:
        from installed_session import _PHASE_TAGS, _REASONS
        from journey_protocol import accepts_diagnostic
    except Exception:
        return False
    return phase in _PHASE_TAGS and (reason in _REASONS or accepts_diagnostic(phase, reason, origin))


def _need(condition, phase):
    if not condition:
        raise TrialFailure(phase)


@contextmanager
def _guard(phase):
    try:
        yield
    except TrialFailure:
        raise
    except Exception:
        raise TrialFailure(phase) from None


def _hex(value, size):
    return type(value) is str and re.fullmatch(rf"[0-9a-f]{{{size}}}", value) is not None


def _archive_name(revision, version):
    return f"Kareero-{version}-linux-x86_64-{revision[:12]}.tar.gz"


def _pins(argv):
    _need(len(argv) == 6 and all(type(value) is str for value in argv), "arguments")
    origin, archive, revision, tree, archive_sha256, binary_sha256 = argv
    _need(
        origin in _ORIGINS and _hex(revision, 40) and _hex(tree, 40)
        and _hex(archive_sha256, 64) and _hex(binary_sha256, 64)
        and 0 < len(archive) <= 4096,
        "arguments",
    )
    path = Path(archive)
    _need(
        path.is_absolute() and ".." not in path.parts
        and re.fullmatch(rf"Kareero-{_VERSION}-linux-x86_64-{revision[:12]}\.tar\.gz", path.name),
        "arguments",
    )
    return Pins(origin, path, revision, tree, archive_sha256, binary_sha256)


def _paths(home):
    return {
        "XDG_DATA_HOME": home / ".local/share",
        "XDG_CONFIG_HOME": home / "config",
        "XDG_CACHE_HOME": home / "cache",
        "XDG_STATE_HOME": home / "state",
        "XDG_RUNTIME_DIR": home / "runtime",
    }


def _private_directory(path, owner):
    info = path.lstat()
    _need(
        path.resolve(strict=True) == path and stat.S_ISDIR(info.st_mode)
        and info.st_uid == owner and stat.S_IMODE(info.st_mode) == 0o700,
        "account",
    )


def _stage_scripts(stage):
    required = {"installed_trial.py", "installed_session.py", "linux_installed.py", "linux_package_smoke.py"}
    found = set()
    with os.scandir(stage) as entries:
        for index, entry in enumerate(entries):
            _need(index < 64, "account")
            if entry.name.endswith(".py"):
                info = entry.stat(follow_symlinks=False)
                _need(stat.S_ISREG(info.st_mode) and info.st_uid == 0 and info.st_nlink == 1
                      and info.st_mode & 0o022 == 0, "account")
                found.add(entry.name)
    _need(required <= found, "account")


def require_private_services():
    # A read-only view of host services could still expose Unix sockets.
    _need(not os.listdir("/run"), "account")


def _preflight(stage):
    with _guard("account"):
        uid = os.geteuid()
        account = pwd.getpwuid(uid)
        home = stage / "home"
        _need(uid == os.getuid() != 0 and account.pw_gid == os.getgid() == os.getegid()
              and str(home) == account.pw_dir == os.environ.get("HOME") and Path.cwd() == home, "account")
        _need(stage.resolve(strict=True) == stage, "account")
        for ancestor in (stage, *stage.parents):
            info = ancestor.lstat()
            _need(stat.S_ISDIR(info.st_mode) and info.st_uid == 0 and info.st_mode & 0o022 == 0, "account")
        _stage_scripts(stage)
        _private_directory(home, uid)
        _private_directory(home / ".local", uid)
        for key, path in _paths(home).items():
            _need(os.environ.get(key) == str(path), "account")
            _private_directory(path, uid)
        with open("/proc/self/status", encoding="ascii") as stream:
            status = stream.read(16385)
        _need(len(status) <= 16384 and all(
            len(re.findall(rf"(?m)^{field}:[ \t]+0{{16}}$", status)) == 1 for field in ("CapEff", "CapPrm")
        ), "account")
        _need(socket.if_nameindex() == [(1, "lo")], "account")
        for key, value in {
            "PATH": "/usr/bin:/bin", "LANG": "C.UTF-8", "GDK_BACKEND": "x11", "GTK_MODULES": "atk-bridge",
        }.items():
            _need(os.environ.get(key) == value, "account")
        _need(re.fullmatch(r":[0-9]{1,6}(?:\.0)?", os.environ.get("DISPLAY", "")), "account")
        require_private_services()
        path = home / "runtime/bus"
        bus = os.environ.get("DBUS_SESSION_BUS_ADDRESS", "")
        _need(re.fullmatch(re.escape("unix:path=" + str(path)) + r"(?:,guid=[0-9a-f]{32})?", bus), "account")
        info = path.lstat()
        _need(stat.S_ISSOCK(info.st_mode) and info.st_uid == uid, "account")
        _need(Path(os.environ["XAUTHORITY"]).is_file(), "account")
        _need(not any(key.startswith(("WEBKIT_DISABLE_", "LD_")) for key in os.environ), "account")
        _need(not any(key in os.environ for key in ("CHROME_CONFIG_HOME", "CHROME_USER_DATA_DIR", "GTK_PATH")), "account")
        return home


def _fingerprint(info):
    return (info.st_dev, info.st_ino, info.st_uid, info.st_mode, info.st_nlink, info.st_size,
            info.st_ctime_ns, info.st_mtime_ns)


@contextmanager
def _bounded(path, limit, *, rooted=False, phase="archive"):
    with os.fdopen(os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK), "rb") as stream:
        original = os.fstat(stream.fileno())
        _need(stat.S_ISREG(original.st_mode) and original.st_nlink == 1
              and 0 < original.st_size <= limit, phase)
        if rooted:
            _need(original.st_uid == 0 and original.st_mode & 0o022 == 0, phase)
        yield stream, original
        _need(
            _fingerprint(original) == _fingerprint(os.fstat(stream.fileno())) == _fingerprint(path.lstat()),
            phase,
        )


def _digest(path, limit, *, rooted=False, phase="archive"):
    with _bounded(path, limit, rooted=rooted, phase=phase) as (stream, original):
        digest = hashlib.sha256()
        count = 0
        for block in iter(lambda: stream.read(1024 * 1024), b""):
            count += len(block)
            _need(count <= original.st_size, phase)
            digest.update(block)
        _need(count == original.st_size, phase)
        return _fingerprint(original), digest.hexdigest()


def _member(path, limit):
    with _bounded(path, limit) as (stream, original):
        data = stream.read(limit + 1)
        _need(len(data) == original.st_size, "archive")
        return data


def _archive_contents(directory, pins, ordinary):
    raw = {name: _member(directory / name, 16384 if name in {"SOURCE.json", "release.json"} else _MEMBER_LIMIT)
           for name in ordinary.MEMBERS}
    manifest = ordinary.read_json(raw["release.json"])
    _need(set(manifest) == {"format", "revision", "version", "architecture", "files"} and
          type(manifest["format"]) is int and manifest["format"] == 3 and
          manifest["architecture"] == "x86_64" and manifest["revision"] == pins.revision, "archive")
    version = manifest["version"]
    _need(type(version) is str and re.fullmatch(_VERSION, version) and
          pins.archive.name == _archive_name(pins.revision, version), "archive")
    _need(manifest["files"] == {name: ordinary.identity(data) for name, data in raw.items()
                               if name != "release.json"}, "archive")
    source = ordinary.read_json(raw["SOURCE.json"])
    inputs = source["inputs"]
    _need(type(inputs) is dict and set(inputs) in
          (set(ordinary.INPUTS), set(ordinary.INPUTS) | {ordinary.OVERLAY}), "archive")
    for record in inputs.values():
        _need(type(record) is dict and set(record) == {"bytes", "sha256"} and
              type(record["bytes"]) is int and 0 < record["bytes"] <= _MEMBER_LIMIT
              and _hex(record["sha256"], 64), "archive")
    for name, path in ordinary.COPIED.items():
        _need(inputs[path] == ordinary.identity(raw[name]), "archive")
    # The outer ordinary verifier compares source inputs with Git. The inner
    # account compares the canonical derivative record against the pinned archive.
    expected = ordinary.source_record(pins.revision, pins.tree, version, {}, raw["INSTALL.txt"])
    expected["inputs"] = inputs
    ordinary.check_record(source, expected)
    _need(raw["SOURCE.json"] == (json.dumps(expected, indent=2, sort_keys=True) + "\n").encode(), "archive")
    for name in ordinary.NATIVE:
        ordinary.check_native(raw[name], name)
    _need(hashlib.sha256(raw["kareero"]).hexdigest() == pins.binary_sha256, "archive")
    return raw


def _group_absent(pid):
    try:
        os.killpg(pid, 0)
    except ProcessLookupError:
        return True
    except PermissionError:
        return False
    return False


def _signal_group(process, signum):
    try:
        os.killpg(process.pid, signum)
    except ProcessLookupError:
        pass


def _command(argv, phase, limit_seconds=30):
    deadline = monotonic() + limit_seconds
    process = subprocess.Popen(
        argv, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL, start_new_session=True,
    )
    try:
        with closing(process.stdout), selectors.DefaultSelector() as selector:
            selector.register(process.stdout, selectors.EVENT_READ)
            result = bytearray()
            while True:
                left = deadline - monotonic()
                _need(left > 0 and selector.select(left) and monotonic() < deadline, phase)
                block = os.read(process.stdout.fileno(), min(4096, _OUTPUT_LIMIT + 1 - len(result)))
                if not block:
                    break
                result.extend(block)
                _need(len(result) <= _OUTPUT_LIMIT, phase)
        left = deadline - monotonic()
        _need(left > 0 and process.wait(timeout=left) == 0 and monotonic() < deadline
              and _group_absent(process.pid), phase)
        return bytes(result)
    finally:
        if process.poll() is None or not _group_absent(process.pid):
            with _guard("retirement"):
                _signal_group(process, signal.SIGKILL)
                process.wait(timeout=3)
                _need(_group_absent(process.pid), "retirement")


def _install(pins, home):
    with _guard("archive"):
        from linux_installed import unpack
        import linux_package_smoke as ordinary

        _need(pins.archive.parent == home.parent and pins.archive.resolve(strict=True) == pins.archive, "archive")
        archive = _digest(pins.archive, _ARCHIVE_LIMIT, rooted=True)
        _need(archive[1] == pins.archive_sha256, "archive")
    with tempfile.TemporaryDirectory(prefix="ordinary-extraction-", dir=home) as work:
        extracted = Path(work) / "package"
        with _guard("archive"):
            _need(unpack(pins.archive, extracted) == pins.revision, "archive")
            _need(_digest(pins.archive, _ARCHIVE_LIMIT, rooted=True) == archive, "archive")
            raw = _archive_contents(extracted, pins, ordinary)
        with _guard("install"):
            installed = ordinary.read_json(_command([extracted / "linux_install.py", "install"], "install"))
            before = ordinary.inspect_install(installed, home, pins.revision, raw)
    # The actual active programs must resolve to the installed release only.
    with _guard("installed-identity"):
        _need(not extracted.exists(), "installed-identity")
        bin_dir, releases, _ = ordinary.installed_paths(home)
        manager = bin_dir / "kareero-distribution"
        launcher = bin_dir / "kareero"
        image = releases / "releases" / pins.revision / "kareero"
        status = ordinary.read_json(_command([manager, "status"], "installed-identity"))
        _need(status == installed and ordinary.inspect_install(status, home, pins.revision, raw) == before,
              "installed-identity")
        _need(launcher.resolve(strict=True) == image and image.resolve(strict=True) == image, "installed-identity")
        _need(_command([launcher, "--check-linux-package"], "installed-identity") ==
              (pins.revision + " default\n").encode("ascii"), "installed-identity")
        _need(_digest(image, _MEMBER_LIMIT, phase="installed-identity")[1] == pins.binary_sha256, "installed-identity")
        return launcher, image


def _fresh_profile(home):
    _need(not any(os.path.lexists(path / _APPLICATION) for path in _paths(home).values()), "fresh-profile")
    return _paths(home)["XDG_DATA_HOME"] / _APPLICATION


def _retire_manager(manager):
    with _guard("retirement"):
        if manager.poll() is not None:
            _signal_group(manager, signal.SIGKILL)
            raise TrialFailure("retirement")
        _signal_group(manager, signal.SIGTERM)
        try:
            status = manager.wait(timeout=4)
        except subprocess.TimeoutExpired:
            _signal_group(manager, signal.SIGKILL)
            manager.wait(timeout=3)
            raise TrialFailure("retirement") from None
        if status not in (0, -signal.SIGTERM) or not _group_absent(manager.pid):
            _signal_group(manager, signal.SIGKILL)
            raise TrialFailure("retirement")


@contextmanager
def _desktop():
    with _guard("desktop"):
        _command(["dbus-update-activation-environment", "DISPLAY", "XAUTHORITY"], "desktop", 4)
        keys = _command(["gsettings", "list-keys", "org.gnome.desktop.interface"], "desktop", 4)
        if b"toolkit-accessibility" in keys.splitlines():
            _command(["gsettings", "set", "org.gnome.desktop.interface", "toolkit-accessibility", "true"],
                     "desktop", 4)
        _command(["gdbus", "call", "--session", "--dest", "org.a11y.Bus",
                  "--object-path", "/org/a11y/bus", "--method", "org.a11y.Bus.GetAddress"], "desktop", 4)
        manager = subprocess.Popen(["openbox"], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                                   stderr=subprocess.DEVNULL, start_new_session=True)
    try:
        with _guard("desktop"):
            deadline = monotonic() + 6
            while True:
                left = deadline - monotonic()
                _need(left > 0 and manager.poll() is None, "desktop")
                try:
                    details = _command(["wmctrl", "-m"], "desktop", min(left, 1))
                except TrialFailure as error:
                    if error.phase != "desktop":
                        raise
                else:
                    if b"Name: Openbox" in details.splitlines():
                        break
                sleep(0.06)
            _need(monotonic() < deadline and manager.poll() is None and os.getsid(manager.pid) == manager.pid, "desktop")
        yield
    finally:
        _retire_manager(manager)


def run_trial(pins, stage):
    home = _preflight(stage)
    root = _fresh_profile(home)
    data = _paths(home)["XDG_DATA_HOME"]
    programs = home / ".local/bin"
    previous = [
        data / "kareero-programs", data / "applications/com.ejupilabs.kareero.desktop",
        *(programs / name for name in (
            "kareero", "kareero-cli", "kareero-distribution", "kareero-connection-secret",
        )),
    ]
    _need(not any(os.path.lexists(path) for path in previous), "fresh-profile")
    launcher, image = _install(pins, home)
    _need(_fresh_profile(home) == root, "fresh-profile")
    with _desktop():
        from installed_session import run_session
        return run_session(launcher, image, pins.binary_sha256, root, pins.origin)


def _session_failure(error, origin):
    try:
        from installed_session import SessionFailure
    except Exception:
        return "journey", PHASE_REASONS["journey"]
    if isinstance(error, SessionFailure) and accepts_failure(error.phase, error.reason, origin=origin):
        return error.phase, error.reason
    return "journey", PHASE_REASONS["journey"]


def main(argv=None, *, trial=None, output=None):
    if output is None:
        output = sys.stdout
    args = list(sys.argv[1:] if argv is None else argv)
    origin = args[0] if args and type(args[0]) is str and args[0] in _ORIGINS else "unknown"
    run = run_trial if trial is None else trial
    try:
        pins = _pins(args)
        counts = run(pins, Path(__file__).absolute().parent)
        _need(type(counts) is dict and set(counts) == COUNTS.keys() and
              all(type(counts[key]) is int and counts[key] == value for key, value in COUNTS.items()), "journey")
        result = {"origin": origin, "outcome": "PASS", "counts": dict(COUNTS)}
        code = 0
    except Exception as error:
        if isinstance(error, TrialFailure) and accepts_failure(error.phase, error.reason, origin=origin):
            phase, reason = error.phase, error.reason
        else:
            phase, reason = _session_failure(error, origin)
        result = {"origin": origin, "outcome": "INCOMPLETE", "phase": phase, "reason": reason}
        code = 1
    print(json.dumps(result, separators=(",", ":"), ensure_ascii=True), file=output)
    return code


if __name__ == "__main__":
    sys.exit(main())
