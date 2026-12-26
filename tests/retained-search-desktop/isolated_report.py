"""Relay only the retired installed trial's original private receipt."""

from io import StringIO
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import tempfile


_INTERNAL = "--session-report"
_LIMIT = 1024
_TIMEOUT = 615
_UNAVAILABLE = 61
_ABNORMAL = 62
_MISSING = 63
_UNVERIFIED = 64
_TIMED_OUT = 65
_UNRETIRED = 66
# A service failed to start can also return 1. Reserve this code for the
# reader's own negative record, after retirement of the private descriptor.
_READER_REFUSED = 67


class _Refused(Exception):
    def __init__(self, status):
        self.status = status


def _need(condition, status):
    if not condition:
        raise _Refused(status)


def _uid():
    uid = os.getuid()
    _need(uid != 0 and uid == os.geteuid(), _UNAVAILABLE)
    return uid


def _identity(info):
    return info.st_dev, info.st_ino


def _owned(info, uid, identity):
    return (
        _identity(info) == identity
        and stat.S_ISREG(info.st_mode)
        and stat.S_IMODE(info.st_mode) == 0o600
        and info.st_uid == uid
        and info.st_nlink == 1
    )


def _seal(info):
    return (
        _identity(info), info.st_mode, info.st_uid, info.st_gid, info.st_nlink,
        info.st_size, info.st_mtime_ns, info.st_ctime_ns,
    )


def _named(path, fd, uid, identity):
    try:
        held = os.fstat(fd)
        named = path.lstat()
    except OSError:
        raise _Refused(_UNVERIFIED) from None
    _need(_owned(held, uid, identity) and _seal(held) == _seal(named), _UNVERIFIED)
    return held


def _candidate(raw):
    # The outer supervisor still owns the exact receipt schema and status
    # validation. This relay admits only one complete bounded record.
    return (
        0 < len(raw) <= _LIMIT and raw.startswith(b"{") and raw.endswith(b"}\n")
        and all(0x20 <= byte <= 0x7e for byte in raw[:-1])
    )


def _pread(fd):
    try:
        return os.pread(fd, _LIMIT + 1, 0)
    except OSError:
        raise _Refused(_MISSING) from None


def _receipt(path, fd, uid, identity):
    original = _named(path, fd, uid, identity)
    _need(original.st_size != 0, _MISSING)
    _need(original.st_size <= _LIMIT, _UNVERIFIED)
    raw = _pread(fd)
    after = _named(path, fd, uid, identity)
    _need(_seal(after) == _seal(original) and len(raw) == original.st_size and _candidate(raw), _UNVERIFIED)
    return raw, original


def _retire(path, fd, original, receipt):
    # Never unlink a replacement. A second link leaves an unretired report
    # even when the original name could safely be removed.
    held = os.fstat(fd)
    named = path.lstat()
    identity = _identity(original)
    _need(_identity(held) == identity == _identity(named)
          and stat.S_ISREG(named.st_mode) and named.st_uid == original.st_uid, _UNRETIRED)
    if receipt is not None:
        raw, seal = receipt
        if _seal(held) != _seal(seal) or _seal(named) != _seal(seal):
            receipt = None
    os.unlink(path)
    after = os.fstat(fd)
    _need(_identity(after) == identity and after.st_nlink == 0, _UNRETIRED)
    try:
        path.lstat()
    except FileNotFoundError:
        pass
    else:
        raise _Refused(_UNRETIRED)
    if receipt is not None:
        # Unlink legitimately changes link count and ctime, but not contents.
        unchanged = (
            (after.st_mode, after.st_uid, after.st_gid, after.st_size, after.st_mtime_ns)
            == (seal.st_mode, seal.st_uid, seal.st_gid, seal.st_size, seal.st_mtime_ns)
        )
        try:
            if not unchanged or _pread(fd) != raw or _seal(os.fstat(fd)) != _seal(after):
                receipt = None
        except (OSError, _Refused):
            receipt = None
    return receipt


def _command(args, path, original):
    script = Path(__file__).absolute()
    return [
        "/usr/bin/xvfb-run", "-a", "-s", "-screen 0 1280x900x24 -nolisten tcp",
        "/usr/bin/dbus-run-session", f"--dbus-daemon={script.with_name('isolated-bus')}", "--",
        "/usr/bin/python3", "-EsB", str(script), _INTERNAL, *args,
        str(path), str(original.st_dev), str(original.st_ino),
    ]


def _session(args, path, original):
    try:
        process = subprocess.run(
            _command(args, path, original), stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
            stderr=subprocess.DEVNULL, close_fds=True, timeout=_TIMEOUT, check=False,
        )
    except subprocess.TimeoutExpired:
        raise _Refused(_TIMED_OUT) from None
    except Exception:
        raise _Refused(_ABNORMAL) from None
    _need(type(process.returncode) is int, _ABNORMAL)
    if process.returncode in (_UNVERIFIED, _UNRETIRED):
        raise _Refused(process.returncode)
    _need(process.returncode in (0, 1), _ABNORMAL)
    return process.returncode


def _relay(args, output):
    fd = None
    original = None
    receipt = None
    status = _UNAVAILABLE
    try:
        uid = _uid()
        _need(len(args) == 6 and args[0] in ("opportunities", "agent"), _UNAVAILABLE)
        fd, name = tempfile.mkstemp(prefix=".retained-search-receipt-", dir="/tmp")
        path = Path(name)
        original = os.fstat(fd)
        _need(_named(path, fd, uid, _identity(original)).st_size == 0, _UNVERIFIED)
        status = _session(args, path, original)
        receipt = _receipt(path, fd, uid, _identity(original))
    except _Refused as refusal:
        status = refusal.status
    except Exception:
        status = _UNAVAILABLE
    finally:
        if fd is not None:
            try:
                _need(original is not None, _UNRETIRED)
                before = receipt
                receipt = _retire(path, fd, original, receipt)
                if before is not None and receipt is None:
                    status = _UNVERIFIED
            except Exception:
                receipt = None
                status = _UNRETIRED
            finally:
                try:
                    os.close(fd)
                except OSError:
                    receipt = None
                    status = _UNRETIRED
    if receipt is None:
        return status
    try:
        raw, _ = receipt
        _need(output.write(raw) == len(raw), _MISSING)
        output.flush()
    except Exception:
        return _MISSING
    return _READER_REFUSED if status == 1 else 0


class _RecordOutput(StringIO):
    def write(self, text):
        _need(len(text) <= _LIMIT - self.tell(), _UNVERIFIED)
        return super().write(text)


def _inner(args):
    fd = None
    try:
        uid = _uid()
        _need(len(args) == 9, _UNVERIFIED)
        original_args = args[:6]
        name, device, inode = args[6:]
        _need(all(re.fullmatch(r"[0-9]{1,20}", field) for field in (device, inode)), _UNVERIFIED)
        identity = int(device), int(inode)
        path = Path(name)
        _need(path.is_absolute() and path.resolve(strict=True) == path, _UNVERIFIED)
        fd = os.open(path, os.O_WRONLY | os.O_CLOEXEC | os.O_NOFOLLOW | os.O_NONBLOCK)
        empty = _named(path, fd, uid, identity)
        _need(empty.st_size == 0, _UNVERIFIED)
        from installed_trial import main as installed_trial

        output = _RecordOutput()
        status = installed_trial(original_args, output=output)
        raw = output.getvalue().encode("ascii")
        _need(type(status) is int and status in (0, 1) and _candidate(raw), _UNVERIFIED)
        ready = _named(path, fd, uid, identity)
        _need(_seal(ready) == _seal(empty), _UNVERIFIED)
        _need(os.write(fd, raw) == len(raw), _UNVERIFIED)
        os.fsync(fd)
        _need(_named(path, fd, uid, identity).st_size == len(raw), _UNVERIFIED)
    except _Refused as refusal:
        status = refusal.status
    except Exception:
        status = _UNVERIFIED
    finally:
        if fd is not None:
            try:
                os.close(fd)
            except OSError:
                status = _UNRETIRED
    return status


def main(argv=None, *, output=None):
    args = list(sys.argv[1:] if argv is None else argv)
    if args and args[0] == _INTERNAL:
        return _inner(args[1:])
    return _relay(args, sys.stdout.buffer if output is None else output)


if __name__ == "__main__":
    sys.exit(main())
