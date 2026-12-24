#!/usr/bin/env python3
"""Check and install the measured Linux desktop in a clean ordinary account."""

from contextlib import contextmanager, closing
import hashlib
import json
import os
from pathlib import Path
import pwd
import re
import selectors
import shutil
import socket
import stat
import subprocess
import time

from linux_installed import unpack
from linux_package_smoke import MEMBERS, identity, inspect_install, read_json


APPLICATION = 'com.ejupilabs.kareero'
MAX_OUTPUT = 16384
MAX_MEMBER = 160 * 1024 * 1024
MAX_ARCHIVE = 640 * 1024 * 1024
RESULT_NAME = 'installed-sourced-cv-result.json'


class CheckFailure(Exception):
    def __init__(self, reason):
        super().__init__(reason)
        self.reason = reason


def require(condition, reason='native-state'):
    if not condition:
        raise CheckFailure(reason)


def exact_hex(value, length):
    return isinstance(value, str) and re.fullmatch(rf'[a-f0-9]{{{length}}}', value) is not None


def sha(data):
    return hashlib.sha256(data).hexdigest()


def private_object(path, directory):
    info = path.lstat()
    require(info.st_uid == os.geteuid() and stat.S_IMODE(info.st_mode) == (0o700 if directory else 0o600))
    if directory:
        require(stat.S_ISDIR(info.st_mode))
    else:
        require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1 and info.st_size <= 32 * 1024 * 1024)
    return info


def registered_home():
    account = pwd.getpwuid(os.geteuid())
    home = Path(account.pw_dir)
    require(os.getuid() == os.geteuid() != 0 and os.getegid() == account.pw_gid
            and account.pw_name == 'kareero-cv-check' and account.pw_shell == '/usr/sbin/nologin'
            and str(home) == os.environ.get('HOME'), 'account-preflight')
    require(home.name == 'home' and home.parent.parent == Path('/var/lib')
            and re.fullmatch(r'kareero-cv\.[a-zA-Z0-9]{10}', home.parent.name), 'account-preflight')
    require(home.resolve() == home and private_object(home, True), 'account-preflight')
    for ancestor in home.parents:
        info = ancestor.lstat()
        require(stat.S_ISDIR(info.st_mode) and info.st_uid == 0 and not info.st_mode & 0o022
                and os.access(ancestor, os.R_OK | os.X_OK), 'account-preflight')
    return home


def account_preflight():
    home = registered_home()
    require(socket.if_nameindex() == [(1, 'lo')] and not any(key.startswith('WEBKIT_DISABLE_') for key in os.environ),
            'account-preflight')
    paths = {'XDG_DATA_HOME': home / '.local/share', 'XDG_CONFIG_HOME': home / 'config',
             'XDG_CACHE_HOME': home / 'cache', 'XDG_STATE_HOME': home / 'state', 'XDG_RUNTIME_DIR': home / 'runtime'}
    for key, path in paths.items():
        require(os.environ.get(key) == str(path) and path.resolve() == path, 'account-preflight')
        private_object(path, True)
    require('CHROME_CONFIG_HOME' not in os.environ and 'CHROME_USER_DATA_DIR' not in os.environ, 'account-preflight')
    return home


def command(args):
    """The known package's short diagnostics never enter the public result."""
    deadline = time.monotonic() + 30
    process = subprocess.Popen(args, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
    try:
        with closing(process.stdout), selectors.DefaultSelector() as selector:
            selector.register(process.stdout, selectors.EVENT_READ)
            result = bytearray()
            while True:
                remaining = deadline - time.monotonic()
                require(remaining > 0 and selector.select(remaining), 'package-verification')
                block = os.read(process.stdout.fileno(), min(4096, MAX_OUTPUT + 1 - len(result)))
                if not block:
                    break
                result.extend(block)
                require(len(result) <= MAX_OUTPUT, 'package-verification')
            require(process.wait(timeout=max(0.01, deadline - time.monotonic())) == 0, 'package-verification')
            return bytes(result)
    finally:
        if process.poll() is None:
            process.kill()
            process.wait(timeout=3)


def file_identity(info):
    return (info.st_dev, info.st_ino, info.st_mode, info.st_uid, info.st_nlink, info.st_size,
            info.st_mtime_ns, info.st_ctime_ns)


@contextmanager
def bound_file(path, limit):
    with os.fdopen(os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK), 'rb') as stream:
        before = os.fstat(stream.fileno())
        require(stat.S_ISREG(before.st_mode) and before.st_nlink == 1 and 0 < before.st_size <= limit,
                'package-verification')
        yield stream, before
        require(file_identity(before) == file_identity(os.fstat(stream.fileno())) == file_identity(path.lstat()),
                'package-verification')


def bounded_bytes(path, limit):
    with bound_file(path, limit) as (stream, info):
        data = stream.read(limit + 1)
        require(len(data) == info.st_size, 'package-verification')
        return data


def archive_identity(path):
    with bound_file(path, MAX_ARCHIVE) as (stream, info):
        digest = hashlib.sha256()
        count = 0
        for block in iter(lambda: stream.read(1024 * 1024), b''):
            count += len(block)
            require(count <= info.st_size, 'package-verification')
            digest.update(block)
        require(count == info.st_size, 'package-verification')
        return {'sha256': digest.hexdigest(), 'bytes': count}


def install_package(args, home, pins):
    package = args.archive
    receipt = read_json(bounded_bytes(args.package_receipt, 256 * 1024))
    require(receipt['schema'] == 'current-linux-package-v1' and receipt['outcome'] == 'PASS'
            and receipt['sourceRevision'] == pins['sourceRevision'] and receipt['tree'] == pins['tree']
            and receipt['platform'] == 'linux-x86_64' and receipt['variant'] == 'default', 'package-verification')
    require(archive_identity(package) == receipt['archive'] and receipt['archive']['sha256'] == pins['archiveSha256'],
            'package-verification')
    extracted = home / 'extracted'
    require(unpack(package, extracted) == pins['sourceRevision'] and archive_identity(package) == receipt['archive'],
            'package-verification')
    raw = {name: bounded_bytes(extracted / name, MAX_MEMBER) for name in MEMBERS}
    require(read_json(raw['SOURCE.json'])['tree'] == pins['tree'], 'package-verification')
    require(all(identity(raw[name]) == {key: receipt['members'][name][key] for key in ('bytes', 'sha256')}
                for name in MEMBERS) and sha(raw['kareero']) == pins['desktopSha256']
            and sha(raw['kareero-listing-host']) == pins['receiverSha256'], 'package-verification')
    status = read_json(command([extracted / 'linux_install.py', 'install']))
    observed = inspect_install(status, home, pins['sourceRevision'], raw)
    shutil.rmtree(extracted)
    manager = home / '.local/bin/kareero-distribution'
    launcher = home / '.local/bin/kareero'
    require(read_json(command([manager, 'status'])) == status and
            inspect_install(status, home, pins['sourceRevision'], raw) == observed, 'package-verification')
    require(command([launcher, '--check-linux-package']).decode().strip() == pins['sourceRevision'] + ' default',
            'package-verification')
    receiver = Path(status['receiver'])
    require(receiver.resolve(strict=True) == receiver and sha(bounded_bytes(receiver, MAX_MEMBER)) == pins['receiverSha256']
            and sha(bounded_bytes(launcher.resolve(strict=True), MAX_MEMBER)) == pins['desktopSha256'], 'package-verification')
    return launcher, receiver


@contextmanager
def result_directory(home):
    fd = os.open(home, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        info = os.fstat(fd)
        require(info.st_uid == os.geteuid() and stat.S_IMODE(info.st_mode) == 0o700, 'account-preflight')
        yield fd
    finally:
        os.close(fd)


def write_private_result(home, receipt):
    data = json.dumps(receipt, sort_keys=True).encode('utf-8') + b'\n'
    require(len(data) <= MAX_OUTPUT)
    with result_directory(home) as directory:
        fd = os.open(RESULT_NAME, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600, dir_fd=directory)
        with os.fdopen(fd, 'wb') as file:
            file.write(data)
            file.flush()
            os.fsync(file.fileno())
        os.fsync(directory)


def read_private_result(home):
    with result_directory(home) as directory:
        fd = os.open(RESULT_NAME, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=directory)
        with os.fdopen(fd, 'rb') as file:
            before = os.fstat(file.fileno())
            require(stat.S_ISREG(before.st_mode) and before.st_uid == os.geteuid()
                    and stat.S_IMODE(before.st_mode) == 0o600 and before.st_nlink == 1
                    and 0 < before.st_size <= MAX_OUTPUT)
            data = file.read(MAX_OUTPUT + 1)
            named = os.stat(RESULT_NAME, dir_fd=directory, follow_symlinks=False)
            require(len(data) == before.st_size and file_identity(before) == file_identity(os.fstat(file.fileno()))
                    == file_identity(named))
        return read_json(data)
