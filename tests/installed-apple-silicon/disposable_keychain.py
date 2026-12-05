"""Temporarily use one owned Keychain in a disposable hosted user session."""

from contextlib import contextmanager
import os
from pathlib import Path
import shlex
import subprocess
import tempfile
import uuid


class KeychainCleanupError(RuntimeError):
    def __init__(self, code, message):
        super().__init__(message)
        self.code = code


def security(*args):
    try:
        result = subprocess.run(["security", *map(str, args)], stdin=subprocess.DEVNULL,
                                capture_output=True, timeout=30)
    except (OSError, subprocess.SubprocessError):
        raise RuntimeError("Keychain operation unavailable") from None
    if result.returncode:
        raise RuntimeError("Keychain operation unavailable")
    return result.stdout.decode("utf-8", errors="strict")


def paths(output):
    result = shlex.split(output)
    if not result or len(set(result)) != len(result) or any(not Path(p).is_absolute() for p in result):
        raise RuntimeError("Keychain state unavailable")
    return result


def state():
    default = paths(security("default-keychain", "-d", "user"))
    search = paths(security("list-keychains", "-d", "user"))
    if len(default) != 1:
        raise RuntimeError("Keychain state unavailable")
    return default[0], search


@contextmanager
def disposable_keychain(stage):
    """Restore the prior default/search list even when the exercise fails."""
    stage = Path(stage).resolve(strict=True)
    if not stage.is_dir():
        raise RuntimeError("Keychain destination unavailable")
    previous_default, previous_search = state()
    directory = Path(tempfile.mkdtemp(prefix=".kareero-keychain-", dir=stage.parent))
    target = directory / "secure-entry.keychain-db"
    password = uuid.uuid4().hex + uuid.uuid4().hex
    identity = None
    attempted = False
    try:
        attempted = True
        security("create-keychain", "-p", password, target)
        if target.is_symlink() or not target.is_file():
            raise RuntimeError("Keychain creation unavailable")
        identity = (target.stat().st_dev, target.stat().st_ino)
        security("unlock-keychain", "-p", password, target)
        security("list-keychains", "-d", "user", "-s", target)
        security("default-keychain", "-d", "user", "-s", target)
        if state() != (str(target), [str(target)]):
            raise RuntimeError("Isolated Keychain unavailable")
        yield target
    finally:
        if attempted:
            restored = True
            for operation in (("list-keychains", "-d", "user", "-s", *previous_search),
                              ("default-keychain", "-d", "user", "-s", previous_default)):
                try:
                    security(*operation)
                except (OSError, RuntimeError, UnicodeError, subprocess.SubprocessError):
                    restored = False
            try:
                restored = restored and state() == (previous_default, previous_search)
            except (OSError, RuntimeError, UnicodeError, subprocess.SubprocessError):
                restored = False
            if not restored:
                raise KeychainCleanupError("RESTORE_UNAVAILABLE", "Keychain restoration unavailable")
            if identity is not None:
                try:
                    same = (not target.is_symlink() and target.is_file() and
                            (target.stat().st_dev, target.stat().st_ino) == identity)
                except OSError:
                    same = False
                if not same:
                    raise KeychainCleanupError("IDENTITY_UNVERIFIED", "Owned Keychain changed")
                try:
                    security("delete-keychain", target)
                except (OSError, RuntimeError, UnicodeError, subprocess.SubprocessError):
                    raise KeychainCleanupError("DELETE_UNAVAILABLE", "Keychain cleanup unavailable") from None
                if os.path.lexists(target):
                    raise KeychainCleanupError("DELETE_UNAVAILABLE", "Keychain cleanup unavailable")
            if identity is not None or not os.path.lexists(target):
                try:
                    directory.rmdir()
                except OSError:
                    raise KeychainCleanupError("DELETE_UNAVAILABLE", "Keychain cleanup unavailable") from None
