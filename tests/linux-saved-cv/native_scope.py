"""Verify native account, privileges, isolation and handles before any parent."""

import ctypes
import fcntl
import hashlib
import os
from pathlib import Path
import socket
import stat
import struct
import sys


SCOPE = Path("/kareero-cv-scope")
HOME = SCOPE / "home"
GATE = SCOPE / "observation"
IMAGE = SCOPE / "test-image"
ACCOUNT = b"kareero-cv-fixture"
NAMESPACES = ("mnt", "net", "pid", "ipc")


def require(condition):
    if not condition:
        raise ValueError("native scope refused")


class Passwd(ctypes.Structure):
    _fields_ = [
        ("name", ctypes.c_char_p), ("password", ctypes.c_char_p),
        ("uid", ctypes.c_uint), ("gid", ctypes.c_uint),
        ("gecos", ctypes.c_char_p), ("home", ctypes.c_char_p),
        ("shell", ctypes.c_char_p),
    ]


class FileHandle(ctypes.Structure):
    _fields_ = [
        ("length", ctypes.c_uint), ("kind", ctypes.c_int),
        ("data", ctypes.c_ubyte * 128),
    ]


LIBC = ctypes.CDLL(None, use_errno=True)
LIBC.getpwuid_r.argtypes = [
    ctypes.c_uint, ctypes.POINTER(Passwd), ctypes.c_void_p,
    ctypes.c_size_t, ctypes.POINTER(ctypes.POINTER(Passwd)),
]
LIBC.getpwuid_r.restype = ctypes.c_int
LIBC.name_to_handle_at.argtypes = [
    ctypes.c_int, ctypes.c_char_p, ctypes.POINTER(FileHandle),
    ctypes.POINTER(ctypes.c_int), ctypes.c_int,
]
LIBC.name_to_handle_at.restype = ctypes.c_int


def native_home(uid, gid):
    require(Path("/etc/passwd").read_bytes() == (
        b"root:x:0:0:root:/root:/usr/sbin/nologin\n"
        + ACCOUNT + f":x:{uid}:{gid}:fixture:{HOME}:/usr/sbin/nologin\n".encode()
    ))
    require(Path("/etc/group").read_bytes() == b"root:x:0:\n" + ACCOUNT + f":x:{gid}:\n".encode())
    entry = Passwd()
    result = ctypes.POINTER(Passwd)()
    buffer = ctypes.create_string_buffer(65536)
    status = LIBC.getpwuid_r(uid, ctypes.byref(entry), buffer, len(buffer), ctypes.byref(result))
    require(status == 0 and bool(result))
    require(ctypes.addressof(result.contents) == ctypes.addressof(entry))
    require((entry.uid, entry.gid, entry.name, entry.home) == (uid, gid, ACCOUNT, os.fsencode(HOME)))


def native_handle(fd):
    handle = FileHandle(length=128)
    mount_id = ctypes.c_int()
    rc = LIBC.name_to_handle_at(-100, f"/proc/self/fd/{fd}".encode(),
                               ctypes.byref(handle), ctypes.byref(mount_id), 0x400)
    require(rc == 0 and 1 <= handle.length <= 128 and mount_id.value > 0)
    info = os.fstat(fd)
    return (info.st_dev, info.st_ino, handle.kind, bytes(handle.data[:handle.length]))


def private_directory(path, uid, gid):
    info = path.lstat()
    require(stat.S_ISDIR(info.st_mode) and info.st_uid == uid and info.st_gid == gid)
    require(stat.S_IMODE(info.st_mode) == 0o700 and path.resolve() == path)
    require(not any(name.startswith("system.posix_acl_") for name in os.listxattr(path)))


def require_handles(uid, gid):
    for path in (Path("/"), SCOPE):
        info = path.lstat()
        require(stat.S_ISDIR(info.st_mode) and info.st_uid == 0 and not info.st_mode & 0o022)
    for path in (HOME, GATE):
        private_directory(path, uid, gid)
        require(not any(path.iterdir()))
    directory = os.open(HOME, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    token = HOME / ".native-handle-probe"
    probe = None
    try:
        probe = os.open(token, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600)
        os.fsync(probe)
        info = os.fstat(probe)
        require(info.st_uid == uid and info.st_gid == gid and info.st_nlink == 1)
        require(stat.S_ISREG(info.st_mode) and stat.S_IMODE(info.st_mode) == 0o600)
        home_handle = native_handle(directory)
        file_handle = native_handle(probe)
        require(home_handle == native_handle(directory) and file_handle == native_handle(probe))
        require(home_handle[0] == file_handle[0] and home_handle[1] != file_handle[1])
    finally:
        if probe is not None:
            os.close(probe)
            token.unlink()
            os.fsync(directory)
        os.close(directory)
    require(not any(HOME.iterdir()))


def require_credentials(uid, gid):
    require(uid != 0 and gid != 0 and os.getresuid() == (uid,) * 3 and os.getresgid() == (gid,) * 3)
    require(os.getgroups() == [])
    status = dict(line.split(":", 1) for line in Path("/proc/self/status").read_text().splitlines())
    require(status["Uid"].split() == [str(uid)] * 4 and status["Gid"].split() == [str(gid)] * 4)
    require(status["Groups"].strip() == "" and status["NoNewPrivs"].strip() == "1")
    for field in ("CapInh", "CapPrm", "CapEff", "CapBnd", "CapAmb"):
        require(int(status[field].strip(), 16) == 0)
    require(status["TracerPid"].strip() == "0")
    require(os.getpid() == 1 and os.getppid() == 0)
    require(Path("/proc/1/status").stat().st_ino == Path("/proc/self/status").stat().st_ino)


def require_namespaces(outer):
    for name, host in zip(NAMESPACES, outer, strict=True):
        current = os.stat(f"/proc/self/ns/{name}").st_ino
        require(current != host and current == os.stat(f"/proc/1/ns/{name}").st_ino)


def require_private_mounts(mountinfo):
    mounts = {}
    for line in mountinfo.splitlines():
        left, right = line.split(" - ", 1)
        fields = left.split()
        require(len(fields) >= 6 and len(right.split()) >= 3)
        require(not any(field.startswith(("shared:", "master:")) for field in fields[6:]))
        require(fields[4] not in mounts)
        mounts[fields[4]] = (set(fields[5].split(",")), right.split()[0])
    require({"ro", "nosuid", "nodev"} <= mounts["/usr"][0])
    for path, filesystem in (("/proc", "proc"), ("/tmp", "tmpfs"), ("/run", "tmpfs")):
        options, actual = mounts[path]
        require(actual == filesystem and {"nosuid", "nodev", "noexec"} <= options)
    options, actual = mounts["/dev"]
    require(actual == "tmpfs" and {"nosuid", "noexec"} <= options)


def require_mounts():
    require_private_mounts(Path("/proc/self/mountinfo").read_text())


def require_empty_route_table(raw):
    # A new namespace with loopback down can expose no IPv4 bytes at all.
    # Older kernels may retain only the column names. A lone data row is
    # never evidence of isolation, even when it names the loopback device.
    lines = raw.splitlines()
    heading = "Iface Destination Gateway Flags RefCnt Use Metric Mask MTU Window IRTT"
    require(raw == "" or (len(lines) == 1 and lines[0].split() == heading.split()))


def require_network():
    require(socket.if_nameindex() == [(1, "lo")])
    with socket.socket(socket.AF_INET, socket.SOCK_DGRAM) as control:
        flags = fcntl.ioctl(control, 0x8913, struct.pack("16sH22x", b"lo", 0))
        require(not struct.unpack_from("H", flags, 16)[0] & 1)
    require_empty_route_table(Path("/proc/net/route").read_text())
    ipv6 = Path("/proc/net/ipv6_route")
    require(not ipv6.exists() or all(line.split() and line.split()[-1] == "lo"
                                     for line in ipv6.read_text().splitlines()))


def require_private_paths():
    require(Path.cwd() == SCOPE)
    require(not Path("/home").exists() and not Path("/root").exists())


def require_ordinary_marker(path, uid):
    info = path.lstat()
    require(stat.S_ISREG(info.st_mode) and info.st_uid == info.st_gid == 0
            and info.st_nlink == 1 and stat.S_IMODE(info.st_mode) == 0o444)
    expected = f"{uid}\n".encode("ascii")
    require(uid == 61001 and info.st_size == len(expected) and path.read_bytes() == expected)


def require_account_configuration():
    require(Path("/etc/nsswitch.conf").read_text() == "passwd: files\ngroup: files\nshadow: files\n")
    for leaf in ("passwd", "group", "nsswitch.conf"):
        info = Path("/etc", leaf).lstat()
        require(stat.S_ISREG(info.st_mode) and info.st_uid == 0 and info.st_gid == 0
                and stat.S_IMODE(info.st_mode) == 0o644 and info.st_nlink == 1)


def require_image(digest):
    info = IMAGE.lstat()
    require(stat.S_ISREG(info.st_mode) and info.st_uid == 0 and info.st_gid == 0)
    require(info.st_nlink == 1 and stat.S_IMODE(info.st_mode) == 0o555)
    with IMAGE.open("rb") as file:
        require(hashlib.file_digest(file, "sha256").hexdigest() == digest)


def main():
    if len(sys.argv) != 8:
        return 1
    uid, gid = map(int, sys.argv[1:3])
    digest = sys.argv[3]
    outer = list(map(int, sys.argv[4:]))
    try:
        os.chdir(SCOPE)
    except OSError:
        return 98
    os.umask(0o077)
    checks = (
        (90, require_credentials, (uid, gid)),
        (95, require_namespaces, (outer,)),
        (96, require_mounts, ()),
        (97, require_network, ()),
        (98, require_private_paths, ()),
        (99, require_account_configuration, ()),
        (99, require_ordinary_marker, (SCOPE / "ordinary-publication-account", uid)),
        (92, native_home, (uid, gid)),
        (93, require_image, (digest,)),
        (94, require_handles, (uid, gid)),
    )
    for refusal, check, arguments in checks:
        try:
            check(*arguments)
        except (OSError, ValueError, KeyError, TypeError):
            return refusal
    # The unprivileged observer inherits the exact admitted process and private views.
    arguments = [sys.executable, "-ISB", str(SCOPE / "helpers/account_bootstrap.py"),
                 "observe", *sys.argv[1:]]
    os.execv(sys.executable, arguments)


if __name__ == "__main__":
    try:
        raise SystemExit(main())
    except (OSError, ValueError, KeyError, TypeError):
        raise SystemExit(90) from None
