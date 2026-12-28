"""Bound an empty writer reservation to one existing synthetic Documents file."""

from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import select
import sqlite3
import stat
import subprocess
import sys
import time


DOCUMENTS = 'career-documents.sqlite3'
ACQUIRE = 'pending-documents-reservation'
RELEASE = 'pending-documents-retirement'
CHANGED = 'pending-documents-changed'
FAILURES = {ACQUIRE, RELEASE, CHANGED}
MAX_HOLD = 8


def identity(path):
    info = path.lstat()
    return [info.st_dev, info.st_ino, info.st_mode, info.st_uid, info.st_nlink, info.st_size,
            info.st_mtime_ns, info.st_ctime_ns]


def unchanged(root, pinned):
    directory, original, _ = pinned
    return (directory == identity(root)[:4] and stat.S_ISDIR(directory[2]) and directory[3] == os.geteuid()
            and stat.S_IMODE(directory[2]) == 0o700 and original == identity(root / DOCUMENTS)
            and original[3] == os.geteuid() and stat.S_ISREG(original[2]) and stat.S_IMODE(original[2]) == 0o600
            and original[4] == 1 and 100 <= original[5] <= 32 * 1024 * 1024 and not any(
                entry.name.startswith(DOCUMENTS + '-') for entry in root.iterdir()))


def original_database(root, pinned):
    if not unchanged(root, pinned):
        return False
    with os.fdopen(os.open(root / DOCUMENTS, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK), 'rb') as stream:
        raw = stream.read(pinned[1][5] + 1)
    return (len(raw) == pinned[1][5] and raw[:16] == b'SQLite format 3\0' and raw[18:20] == b'\x01\x01'
            and hashlib.sha256(raw).hexdigest() == pinned[2] and unchanged(root, pinned))


def hold_one_writer():
    # The child has no app handles or path arguments. A lost parent closes the
    # input pipe. This independent deadline also covers a stalled UI observer.
    if len(sys.argv) != 1 or not select.select([0], [], [], 3)[0]:
        return 2
    pinned = json.loads(os.read(0, 1024))
    root = Path.cwd()
    if not original_database(root, pinned):
        return 2
    db = sqlite3.connect((root / DOCUMENTS).as_uri() + '?mode=rw', uri=True, timeout=0, isolation_level=None)
    try:
        if (db.execute('PRAGMA journal_mode').fetchall() != [('delete',)]
                or db.execute('PRAGMA locking_mode').fetchall() != [('normal',)]):
            return 2
        db.execute('BEGIN IMMEDIATE')
        deadline = time.monotonic() + MAX_HOLD
        try:
            # Never open a second file descriptor here. Closing it can release
            # POSIX record locks held by this process on the same inode.
            if not db.in_transaction or not unchanged(root, pinned):
                return 2
            os.write(1, b'R')
            if (not select.select([0], [], [], max(0, deadline - time.monotonic()))[0]
                    or os.read(0, 2) != b'X' or time.monotonic() >= deadline or not db.in_transaction
                    or db.total_changes or not unchanged(root, pinned)):
                return 2
        finally:
            db.rollback()
        if db.in_transaction or db.total_changes:
            return 2
    finally:
        db.close()
    if not original_database(root, pinned):
        return 2
    os.write(1, b'C')
    return 0


@contextmanager
def empty_writer(root, pinned):
    from installed_desktop_package import CheckFailure, require

    process = None
    try:
        try:
            # Let the child verify bytes. Opening and closing the same file here
            # would silently release an existing writer owned by this process.
            require(root.is_absolute() and root.resolve(strict=True) == root and unchanged(root, pinned), CHANGED)
            packet = json.dumps(pinned, separators=(',', ':')).encode('ascii')
            require(len(packet) < 1024, ACQUIRE)
            process = subprocess.Popen(
                [sys.executable, '-I', '-B', '-S', str(Path(__file__).resolve(strict=True))],
                cwd=root, env={'LC_ALL': 'C'}, close_fds=True, bufsize=0,
                stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
            require(process.stdin.write(packet) == len(packet)
                    and select.select([process.stdout], [], [], 4)[0]
                    and process.stdout.read(1) == b'R' and process.poll() is None, ACQUIRE)
            require(unchanged(root, pinned), CHANGED)
        except (OSError, sqlite3.Error, ValueError, subprocess.SubprocessError):
            raise CheckFailure(ACQUIRE) from None
        try:
            yield
        finally:
            try:
                require(process.poll() is None and process.stdin.write(b'X') == 1, RELEASE)
                process.stdin.close()
                require(process.wait(timeout=3) == 0 and process.stdout.read(2) == b'C', RELEASE)
                require(original_database(root, pinned), CHANGED)
            except (OSError, ValueError, subprocess.SubprocessError):
                raise CheckFailure(RELEASE) from None
    finally:
        if process is not None:
            process.stdin.close()
            try:
                process.wait(timeout=2)
            except subprocess.TimeoutExpired:
                process.kill()
                process.wait(timeout=2)
                raise CheckFailure(RELEASE) from None
            finally:
                process.stdout.close()


@contextmanager
def reserve_documents(root, seed):
    from installed_desktop_package import APPLICATION, account_preflight, require
    from installed_sourced_cv_records import root_identity, sha

    home = account_preflight()
    require(root == home / '.local/share' / APPLICATION and root_identity(root) == seed.root_id, ACQUIRE)
    stored = seed.files[DOCUMENTS]
    with empty_writer(root, [list(seed.root_id), list(stored.identity), sha(stored.data)]):
        yield


if __name__ == '__main__':
    try:
        status = hold_one_writer()
    except Exception:
        status = 2
    sys.exit(status)
