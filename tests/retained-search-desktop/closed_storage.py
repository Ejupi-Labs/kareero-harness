"""Bounded descriptor custody and immutable SQLite copies for the cold observer."""

from contextlib import ExitStack, contextmanager
from dataclasses import dataclass
import hashlib
import os
from pathlib import Path
import sqlite3
import stat
import tempfile


GOAL = "goals.sqlite3"
PROVIDER_DIR = "swiss-listing-access"
LEDGER = "request-budget-v3.sqlite3"
JOURNAL = "request-budget-v3.sqlite3-journal"
VACANCY = "goal-vacancies.sqlite3"
SOURCE = "pending-panta-sources-v2.sqlite3"
RECOVERY = "retained-row-recovery"
RECORD_SIZE = 281
_RUNTIME_DIRECTORIES = frozenset({"storage", "mediakeys", "WebKitCache", "CacheStorage"})
_RUNTIME_NAMES = _RUNTIME_DIRECTORIES | {"hsts-storage.sqlite"}
_LIMIT = 2 * 1024 * 1024


class ProfileFailure(RuntimeError):
    """Fixed refusal from the closed-profile observer."""


def need(condition, reason):
    if not condition:
        raise ProfileFailure(reason)


def identity(st):
    return st.st_dev, st.st_ino


def fingerprint(st):
    return (*identity(st), st.st_mode, st.st_uid, st.st_nlink, st.st_size, st.st_mtime_ns, st.st_ctime_ns)


def packed_identity(pair):
    return pair[0].to_bytes(8, "big") + pair[1].to_bytes(8, "big")


@dataclass(frozen=True, repr=False)
class File:
    physical: tuple
    data: bytes
    custody: tuple

    @property
    def seal(self):
        return self.physical, self.custody, hashlib.sha256(self.data).digest()


@dataclass(frozen=True, repr=False)
class Snapshot:
    ancestry: tuple
    parent: tuple | None
    recovery: tuple | None
    files: dict


def _directory(stack, name, parent=None, *, read=False):
    flags = os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC
    flags |= (os.O_RDONLY | os.O_NOATIME) if read else os.O_PATH
    fd = os.open(name, flags, dir_fd=parent)
    stack.callback(os.close, fd)
    return fd


def _ancestry(stack, path):
    need(path.is_absolute() and path != Path("/") and ".." not in path.parts, "profile-identity")
    fd = _directory(stack, "/")
    result = [identity(os.fstat(fd))]
    for component in path.parts[1:-1]:
        fd = _directory(stack, component, fd)
        result.append(identity(os.fstat(fd)))
    root = _directory(stack, path.name, fd, read=True)
    return root, tuple(result + [identity(os.fstat(root))])


def _names(fd, limit):
    # scandir, unlike listdir, does not allocate the untrusted full inventory.
    result = set()
    with os.scandir(fd) as entries:
        for entry in entries:
            need(len(result) < limit and entry.name not in result, "unexpected-inventory")
            result.add(entry.name)
    return result


def _file(fd, name, owner, limit):
    flags = os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK | os.O_CLOEXEC | os.O_NOATIME
    with os.fdopen(os.open(name, flags, dir_fd=fd), "rb") as stream:
        before = os.fstat(stream.fileno())
        need(
            stat.S_ISREG(before.st_mode) and before.st_nlink == 1 and before.st_uid == owner
            and stat.S_IMODE(before.st_mode) == 0o600 and 0 < before.st_size <= limit,
            "unsafe-profile-file",
        )
        data = stream.read(limit + 1)
        after = os.fstat(stream.fileno())
    latest = os.stat(name, dir_fd=fd, follow_symlinks=False)
    need(
        len(data) == before.st_size and fingerprint(before) == fingerprint(after) == fingerprint(latest),
        "profile-changed",
    )
    return File(identity(before), data, (before.st_mode, before.st_uid, before.st_nlink)), fingerprint(before)


def _special(stack, fd, name, owner):
    child = _directory(stack, name, fd, read=True)
    original = os.fstat(child)
    need(original.st_uid == owner and stat.S_IMODE(original.st_mode) == 0o700, "unsafe-profile-file")
    return child, original


def _runtime_entry(stack, root, name, root_meta):
    # These are observed WebKit roots, not application stores. Qualify their
    # entries without opening runtime contents or putting them in a cut.
    fd = os.open(name, os.O_PATH | os.O_NOFOLLOW | os.O_CLOEXEC, dir_fd=root)
    stack.callback(os.close, fd)
    original = os.fstat(fd)
    if name in _RUNTIME_DIRECTORIES:
        shape = stat.S_ISDIR(original.st_mode) and original.st_nlink >= 2
        mode = 0o700
    else:
        shape = stat.S_ISREG(original.st_mode) and original.st_nlink == 1
        mode = 0o600
    need(
        shape and original.st_uid == root_meta.st_uid and original.st_dev == root_meta.st_dev
        and stat.S_IMODE(original.st_mode) == mode,
        "unsafe-profile-file",
    )
    return fd, original


def capture(path, phase):
    with ExitStack() as stack:
        root, ancestry = _ancestry(stack, path)
        root_meta = os.fstat(root)
        owner = root_meta.st_uid
        need(root_meta.st_mode & 0o022 == 0, "unsafe-profile-file")
        names = {GOAL} if phase == "preview" else {GOAL, PROVIDER_DIR, RECOVERY, VACANCY, SOURCE}
        found = _names(root, len(names) + len(_RUNTIME_NAMES))
        need(found - _RUNTIME_NAMES == names, "unexpected-inventory")
        runtime = {
            name: _runtime_entry(stack, root, name, root_meta)
            for name in sorted(found & _RUNTIME_NAMES)
        }
        directories = {}
        files = {}
        stamps = {}
        for name in sorted(names):
            if name in (PROVIDER_DIR, RECOVERY):
                child, original = _special(stack, root, name, owner)
                directories[name] = (child, original)
                expect = {LEDGER, JOURNAL} if name == PROVIDER_DIR else None
                members = _names(child, 2)
                if expect is not None:
                    need(members == expect, "unexpected-inventory")
                else:
                    need(len(members) == (1 if phase == "acknowledged" else 2), "unexpected-inventory")
                for member in sorted(members):
                    key = (name, member)
                    files[key], stamps[key] = _file(child, member, owner, RECORD_SIZE if name == RECOVERY else _LIMIT)
            else:
                key = (None, name)
                files[key], stamps[key] = _file(root, name, owner, _LIMIT)
        for (directory, leaf), original in stamps.items():
            parent = root if directory is None else directories[directory][0]
            need(fingerprint(os.stat(leaf, dir_fd=parent, follow_symlinks=False)) == original, "profile-changed")
        for name, (child, original) in (runtime | directories).items():
            latest = os.stat(name, dir_fd=root, follow_symlinks=False)
            need(fingerprint(os.fstat(child)) == fingerprint(original) == fingerprint(latest), "profile-changed")
        _, current = _ancestry(stack, path)
        need(current == ancestry and fingerprint(os.fstat(root)) == fingerprint(root_meta), "profile-changed")
        return Snapshot(
            ancestry,
            identity(directories[PROVIDER_DIR][1]) if directories else None,
            identity(directories[RECOVERY][1]) if directories else None,
            files,
        )


@contextmanager
def database(file, application, version, inventory):
    need(
        len(file.data) >= 100 and file.data.startswith(b"SQLite format 3\0")
        and file.data[18:20] == b"\x01\x01",
        "unsupported-schema",
    )
    with tempfile.TemporaryDirectory(prefix="closed-profile-") as work:
        path = Path(work) / "snapshot.sqlite3"
        fd = os.open(path, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600)
        with os.fdopen(fd, "wb") as stream:
            stream.write(file.data)
        uri = path.as_uri() + "?mode=ro&immutable=1"
        with ExitStack() as stack:
            db = sqlite3.connect(uri, uri=True)
            stack.callback(db.close)
            db.execute("PRAGMA query_only=ON")
            db.execute("PRAGMA trusted_schema=OFF")
            db.setlimit(sqlite3.SQLITE_LIMIT_LENGTH, _LIMIT)
            need(db.execute("PRAGMA application_id").fetchone() == (application,), "unsupported-schema")
            need(db.execute("PRAGMA user_version").fetchone() == (version,), "unsupported-schema")
            schema = db.execute(
                "SELECT type,name,tbl_name,sql FROM sqlite_schema ORDER BY type,name LIMIT ?",
                (len(inventory) + 1,),
            ).fetchall()
            need(tuple(schema) == inventory, "unsupported-schema")
            need(db.execute("PRAGMA quick_check(1)").fetchall() == [("ok",)], "invalid-database")
            need(db.execute("PRAGMA foreign_key_check").fetchone() is None, "invalid-database")
            yield db


def one(db, sql, reason):
    rows = db.execute(sql).fetchmany(2)
    need(len(rows) == 1, reason)
    return rows[0]
