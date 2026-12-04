"""Use a temporary file Keychain in one disposable macOS user session."""

import ctypes
import os
import secrets
import shlex
import stat
import subprocess
import tempfile
from contextlib import contextmanager
from pathlib import Path


class CustodyError(RuntimeError):
    """A fixed status safe to include in a qualification receipt."""


def security(*args):
    try:
        result = subprocess.run(
            ["/usr/bin/security", *map(str, args)], stdin=subprocess.DEVNULL,
            capture_output=True, timeout=30, check=True,
        )
        return result.stdout.decode("utf-8")
    except (OSError, UnicodeError, subprocess.SubprocessError):
        raise CustodyError("security operation failed") from None


def preferences():
    try:
        default = shlex.split(security("default-keychain", "-d", "user"))
        search = shlex.split(security("list-keychains", "-d", "user"))
    except ValueError:
        raise CustodyError("user preferences could not be read") from None
    if len(default) != 1 or any(not Path(path).is_absolute() for path in default + search):
        raise CustodyError("user preferences could not be read")
    return default[0], search


def file_identity(path):
    try:
        metadata = path.lstat()
    except OSError:
        raise CustodyError("temporary file identity could not be verified") from None
    if not stat.S_ISREG(metadata.st_mode):
        raise CustodyError("temporary file identity could not be verified")
    return metadata.st_dev, metadata.st_ino


@contextmanager
def create_keychain(path):
    # Keep the temporary Keychain password inside this process, including unlock.
    pointer = ctypes.c_void_p
    uint32 = ctypes.c_uint32
    boolean = ctypes.c_ubyte
    try:
        api = ctypes.CDLL("/System/Library/Frameworks/Security.framework/Security")
        core = ctypes.CDLL("/System/Library/Frameworks/CoreFoundation.framework/CoreFoundation")
        create = api.SecKeychainCreate
        unlock = api.SecKeychainUnlock
        release = core.CFRelease
    except (OSError, AttributeError):
        raise CustodyError("Security framework unavailable") from None
    create.argtypes = [ctypes.c_char_p, uint32, pointer, boolean, pointer, ctypes.POINTER(pointer)]
    create.restype = ctypes.c_int32
    unlock.argtypes = [pointer, uint32, pointer, boolean]
    unlock.restype = ctypes.c_int32
    release.argtypes = [pointer]
    release.restype = None

    password = bytearray(secrets.token_hex(32), "ascii")
    buffer = (ctypes.c_ubyte * len(password)).from_buffer(password)
    keychain = pointer()
    try:
        if create(os.fsencode(path), len(buffer), buffer, 0, None, ctypes.byref(keychain)) != 0:
            raise CustodyError("temporary Keychain creation failed")
        if not keychain:
            raise CustodyError("temporary Keychain creation could not be verified")

        def unlock_created_keychain():
            if unlock(keychain, len(buffer), buffer, 1) != 0:
                raise CustodyError("temporary Keychain unlock failed")

        yield unlock_created_keychain
    finally:
        ctypes.memset(buffer, 0, len(buffer))
        if keychain:
            release(keychain)


def restore(previous):
    default, search = previous
    for operation in (("list-keychains", "-d", "user", "-s", *search),
                      ("default-keychain", "-d", "user", "-s", default)):
        try:
            security(*operation)
        except CustodyError:
            pass
    if preferences() != previous:
        raise CustodyError("original Keychain preferences could not be verified")


@contextmanager
def disposable_keychain(stage):
    previous = preferences()
    directory = Path(tempfile.mkdtemp(prefix="portal-keychain-", dir=stage))
    target = directory / "portal-qualification.keychain-db"
    identity = None
    try:
        with create_keychain(target) as unlock:
            identity = file_identity(target)
            unlock()
            security("list-keychains", "-d", "user", "-s", target)
            security("default-keychain", "-d", "user", "-s", target)
            if preferences() != (str(target), [str(target)]):
                raise CustodyError("temporary Keychain isolation could not be verified")
            yield
    finally:
        # Restore even after a partial setup. Preserve the file if verification fails.
        restore(previous)
        if identity is not None:
            if file_identity(target) != identity:
                raise CustodyError("temporary file identity changed")
            security("delete-keychain", target)
        if os.path.lexists(target):
            raise CustodyError("temporary Keychain file remains")
        try:
            directory.rmdir()
        except OSError:
            raise CustodyError("temporary Keychain directory remains") from None
