"""Orchestrate one direction of the cold installed retained-search proof."""

from contextlib import contextmanager, nullcontext
import fcntl
import os
from pathlib import Path
import re
import signal
import socket
import stat
import struct
import subprocess
from time import monotonic, sleep

from closed_profile import read_cut
from closed_storage import PROVIDER_DIR
from controlled_receiver import ControlledReceiver, Counts
from first_poll import FirstPoll
from installed_journey import run_visit
from installed_window import InstalledWindow, WindowFailure, _installed_image
from journey_protocol import CommandFailure, JourneyFailure, accepts_diagnostic
from keyboard_window import KeyboardWindow


_PHASES = ("preview", "kept", "forgotten", "acknowledged")
_PHASE_TAGS = frozenset(("setup", *_PHASES, "finalize"))
_REASONS = frozenset({
    "scope", "network", "profile", "launcher", "launch", "receiver", "poll", "driver",
    "confirmation", "cold-cut", "retirement", "image", "process", "window", "foreground",
    "geometry", "native", "input", "command", "control", "observation", "cut", "phase", "references",
})


class SessionFailure(JourneyFailure):
    def __init__(self, phase: str, reason: str, *, origin: str | None = None):
        self.phase = phase if phase in _PHASE_TAGS else "setup"
        self.reason = reason if reason in _REASONS or accepts_diagnostic(self.phase, reason, origin) else "driver"
        RuntimeError.__init__(self, self.phase, self.reason)


@contextmanager
def _step(phase, reason, *, origin=None):
    try:
        yield
    except SessionFailure:
        raise
    except CommandFailure as error:
        boundary = {"window": "ready", "retirement": "retirement"}.get(reason)
        label = f"{boundary}-{error.reason}" if boundary and error.operation is not None else error.reason
        raise SessionFailure(phase, label, origin=origin) from None
    except (WindowFailure, JourneyFailure) as error:
        raise SessionFailure(phase, error.reason, origin=origin) from None
    except Exception:
        raise SessionFailure(phase, reason) from None


def _need(condition, phase, reason):
    if not condition:
        raise SessionFailure(phase, reason)


def _identity(meta):
    return meta.st_dev, meta.st_ino


def _read_kernel(path: str) -> str:
    with open(path, encoding="ascii") as stream:
        text = stream.read(16385)
    if len(text) > 16384:
        raise ValueError
    return text


def _network_stamp():
    # /proc/net follows the caller's network namespace. An inherited sysfs
    # mount can still present the parent namespace's interface inventory.
    status = _read_kernel("/proc/self/status")
    if os.getuid() != os.geteuid() or os.getuid() == 0:
        raise ValueError
    for field in ("CapEff", "CapPrm"):
        if len(re.findall(rf"(?m)^{field}:[ \t]+0{{16}}$", status)) != 1:
            raise ValueError
    original = _identity(Path("/proc/self/ns/net").stat())
    interfaces = _read_kernel("/proc/net/dev").splitlines()[2:]
    if len(interfaces) != 1 or interfaces[0].partition(":")[0].strip() != "lo":
        raise ValueError
    routes = _read_kernel("/proc/net/route").splitlines()[1:]
    if any(not row.split() or row.split()[0] != "lo" for row in routes):
        raise ValueError
    try:
        routes6 = _read_kernel("/proc/net/ipv6_route").splitlines()
    except FileNotFoundError:
        routes6 = ()
    if any(not row.split() or row.split()[-1] != "lo" for row in routes6):
        raise ValueError
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as control:
        flags = fcntl.ioctl(control.fileno(), 0x8913, struct.pack("256s", b"lo"))  # SIOCGIFFLAGS
    if struct.unpack_from("H", flags, 16)[0] & 0x9 != 0x9:  # IFF_UP | IFF_LOOPBACK
        raise ValueError
    if _identity(Path("/proc/self/ns/net").stat()) != original:
        raise ValueError
    return original


def _initial_profile(root: Path):
    if not isinstance(root, Path) or not root.is_absolute() or root == Path("/") or root.resolve() != root:
        raise ValueError
    if root.parent.resolve(strict=True) != root.parent or not root.parent.is_dir():
        raise ValueError
    try:
        fd = os.open(root, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC)
    except FileNotFoundError:
        return
    try:
        meta = os.fstat(fd)
        if meta.st_uid != os.getuid() or meta.st_mode & 0o022:
            raise ValueError
        with os.scandir(fd) as entries:
            if next(entries, None) is not None:
                raise ValueError
    finally:
        os.close(fd)


def _launcher_identity(launcher: Path, image: Path, digest: str):
    if not isinstance(launcher, Path) or not launcher.is_absolute():
        raise ValueError
    target, physical = _installed_image(image, digest)
    original = launcher.lstat()
    if launcher.resolve(strict=True) != target or not (stat.S_ISLNK(original.st_mode) or stat.S_ISREG(original.st_mode)):
        raise ValueError
    latest = launcher.lstat()
    pin = (_identity(original), original.st_mode, original.st_uid, original.st_mtime_ns, original.st_ctime_ns)
    if pin != (_identity(latest), latest.st_mode, latest.st_uid, latest.st_mtime_ns, latest.st_ctime_ns):
        raise ValueError
    return target, physical, pin


@contextmanager
def _hidden_history(root: Path):
    flags = os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC | os.O_NOATIME
    profile = os.open(root, flags)
    try:
        provider = os.open(PROVIDER_DIR, flags, dir_fd=profile)
        try:
            original = os.fstat(provider)
            profile_id = _identity(os.fstat(profile))
            if original.st_uid != os.getuid() or stat.S_IMODE(original.st_mode) != 0o700:
                raise ValueError

            def check(mode):
                current = os.fstat(provider)
                named = os.stat(PROVIDER_DIR, dir_fd=profile, follow_symlinks=False)
                if (root.resolve(strict=True) != root or _identity(root.lstat()) != profile_id
                        or _identity(current) != _identity(original) or _identity(named) != _identity(original)
                        or current.st_uid != original.st_uid or named.st_uid != original.st_uid
                        or stat.S_IMODE(current.st_mode) != mode or stat.S_IMODE(named.st_mode) != mode):
                    raise ValueError

            check(0o700)
            os.fchmod(provider, 0)
            try:
                check(0)
                yield
            finally:
                # Restore the open original even if its name was disputed
                # during the visit. Never change a replacement directory.
                os.fchmod(provider, 0o700)
                check(0o700)
        finally:
            os.close(provider)
    finally:
        os.close(profile)


def _group_absent(pid: int) -> bool:
    try:
        os.killpg(pid, 0)
    except ProcessLookupError:
        return True
    return False


def _retire_failed(process) -> bool:
    # Only signal the directly owned, still-running session leader's group.
    # A disputed or escaped group remains a failure for the outer supervisor.
    try:
        pid = process.pid
        for signum in (signal.SIGTERM, signal.SIGKILL):
            if process.poll() is not None:
                return _group_absent(pid)
            if type(pid) is not int or pid <= 1 or os.getsid(pid) != pid or os.getpgid(pid) != pid:
                return False
            os.killpg(pid, signum)
            try:
                process.wait(timeout=2)
            except subprocess.TimeoutExpired:
                continue
            deadline = monotonic() + 2
            while monotonic() < deadline:
                if _group_absent(pid):
                    return True
                sleep(0.05)
            return False
        return _group_absent(pid) and process.poll() is not None
    except OSError:
        return False


def _finish_interval(receiver, expected, phase):
    with _step(phase, "receiver"):
        measured = receiver.finish()
        _need(measured == Counts(expected, expected, expected, expected, 0), phase, "receiver")


def _visit(launcher, image, digest, phase, origin, previous, receiver):
    process = None
    counter = None
    counter_pending = False
    retired = False
    armed = False
    try:
        with _step(phase, "receiver"):
            receiver.begin(0)
        with _step(phase, "poll"):
            counter = FirstPoll()
            counter_pending = True
        with _step(phase, "launch"):
            process = subprocess.Popen([launcher], stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                                       stderr=counter.writer, start_new_session=True)
        with _step(phase, "poll"):
            counter.attach(process)
        with _step(phase, "window", origin=origin):
            desktop = InstalledWindow(process, image, digest)
            desktop.ready()

        def before_confirm():
            nonlocal armed
            _need(phase == "kept" and not armed, phase, "confirmation")
            _finish_interval(receiver, 0, phase)
            with _step(phase, "poll"):
                counter.before_confirm()
            with _step(phase, "receiver"):
                receiver.begin(1)
            armed = True

        with _step(phase, "driver", origin=origin):
            visible_references = run_visit(KeyboardWindow(desktop, before_confirm), phase, origin, previous)
        _need(armed == (phase == "kept"), phase, "confirmation")
        with _step(phase, "retirement", origin=origin):
            desktop.close()
            retired = True
        _finish_interval(receiver, int(armed), phase)
        with _step(phase, "poll"):
            counter_pending = False  # finish owns its shutdown even on refusal
            observed = counter.finish()
            _need(type(observed) is int and observed == int(armed), phase, "poll")
        return visible_references
    finally:
        try:
            if process is not None and not retired:
                with _step(phase, "retirement"):
                    _need(_retire_failed(process), phase, "retirement")
        finally:
            if counter_pending:
                with _step(phase, "poll"):
                    counter.abort()


def run_session(launcher: Path, image: Path, binary_sha256: str, root: Path, origin: str) -> dict[str, int]:
    """Return fixed qualification counts after all cold and process proofs."""
    _need(origin in ("opportunities", "agent"), "setup", "scope")
    with _step("setup", "network"):
        namespace = _network_stamp()
    with _step("setup", "profile"):
        _initial_profile(root)
    with _step("setup", "launcher"):
        installed = _launcher_identity(launcher, image, binary_sha256)
    with _step("setup", "receiver"):
        receiver = ControlledReceiver()
    previous = None
    receiver_pending = True
    phase = "setup"
    try:
        for phase in _PHASES:
            with _step(phase, "network"):
                _need(_network_stamp() == namespace, phase, "network")
            with _step(phase, "launcher"):
                _need(_launcher_identity(launcher, image, binary_sha256) == installed, phase, "launcher")
            with _step(phase, "profile"):
                history = _hidden_history(root) if phase == "acknowledged" else nullcontext()
                with history:
                    seen = _visit(launcher, image, binary_sha256, phase, origin, previous, receiver)
            with _step(phase, "cold-cut"):
                current = read_cut(root, phase, origin, previous)
                _need(current.phase == phase and current.origin == origin, phase, "cold-cut")
                if phase == "kept":
                    references = (current.saved_operation, current.source_operation)
                    _need(all(isinstance(value, str) for value in references)
                          and type(seen) is tuple and seen == references, phase, "references")
                else:
                    _need(seen is None, phase, "references")
                previous = current
        phase = "finalize"
        with _step(phase, "network"):
            _need(_network_stamp() == namespace, phase, "network")
        with _step(phase, "launcher"):
            _need(_launcher_identity(launcher, image, binary_sha256) == installed, phase, "launcher")
        with _step(phase, "receiver"):
            receiver_pending = False  # close always shuts down the worker
            _need(receiver.close() == Counts(1, 1, 1, 1, 0), phase, "receiver")
    finally:
        if receiver_pending:
            with _step(phase, "receiver"):
                receiver.abort()
    return dict(windows=4, charges=1, polls=1, arrivals=1, effects=2, references=1)
