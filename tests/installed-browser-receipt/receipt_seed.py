"""Select the verifier's library test image and seed one isolated application."""
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import pwd
import re
import selectors
import signal
import stat
import subprocess
import sys
import time


TEST = 'campaign::verify::application_channel::tests::seed_unconfirmed_browser_application'
ACTION = 'prepare-one-unconfirmed-attempt'
ACCOUNT = 'kareero-inbox-check'
APP = 'com.ejupilabs.kareero'
MAX_IMAGE = 3 * 1024**3
MAX_LINE = 16 * 1024**2
MAX_OUTPUT = 4096
ARTIFACT = 'receipt-seed-artifact'
PROFILE = 'receipt-seed-profile'
RUN = 'receipt-seed-run'
OUTPUT = 'receipt-seed-output'
RETIRE = 'receipt-seed-retirement'
FAILURES = (ARTIFACT, PROFILE, RUN, OUTPUT, RETIRE)


class SeedFailure(Exception):
    def __init__(self, reason):
        self.reason = reason if reason in FAILURES else RUN
        super().__init__(self.reason)


def require(condition, reason=ARTIFACT):
    if not condition:
        raise SeedFailure(reason)


@contextmanager
def closed(reason):
    try:
        yield
    except SeedFailure:
        raise
    except (OSError, ValueError, KeyError, TypeError, AttributeError,
            RuntimeError, OverflowError, subprocess.SubprocessError):
        raise SeedFailure(reason) from None


def identity(info):
    return (info.st_dev, info.st_ino, info.st_mode, info.st_uid, info.st_gid,
            info.st_nlink, info.st_size, info.st_mtime_ns, info.st_ctime_ns)


@contextmanager
def held(path, limit, *, staged=False):
    require(path.is_absolute() and path.resolve(strict=True) == path)
    with os.fdopen(os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK), 'rb') as stream:
        info = os.fstat(stream.fileno())
        require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1 and 0 < info.st_size <= limit)
        if staged:
            require(info.st_uid == 0 and info.st_gid == os.getegid() and stat.S_IMODE(info.st_mode) == 0o550)
        else:
            require(info.st_uid == os.geteuid() and not info.st_mode & 0o7022)
        yield stream
        require(identity(info) == identity(os.fstat(stream.fileno())) == identity(path.lstat()))


def measure(path, *, staged=False, copy=None):
    with held(path, MAX_IMAGE, staged=staged) as image:
        info = os.fstat(image.fileno())
        require(os.access(path, os.X_OK))
        header = image.read(64)
        require(len(header) == 64 and header[:7] == b'\x7fELF\x02\x01\x01'
                and int.from_bytes(header[16:18], 'little') in (2, 3)
                and header[18:24] == b'\x3e\x00\x01\x00\x00\x00' and header[52:54] == b'\x40\x00')
        image.seek(0)
        digest, total = hashlib.sha256(), 0
        for block in iter(lambda: image.read(1024**2), b''):
            total += len(block)
            require(total <= info.st_size)
            digest.update(block)
            if copy is not None:
                require(copy.write(block) == len(block))
        require(total == info.st_size)
        return digest.hexdigest()


def unique(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result)
        result[key] = value
    return result


def artifact(verifier, output):
    workspace = verifier / 'src-tauri'
    manifest = str(workspace / 'Cargo.toml')
    source = str(workspace / 'src/lib.rs')
    target = output / 'target'
    with held(output / 'native-metadata.json', MAX_LINE) as stream:
        metadata = json.loads(stream.read(MAX_LINE + 1), object_pairs_hook=unique)
    require(metadata['workspace_root'] == str(workspace) and metadata['target_directory'] == str(target)
            and metadata['resolve'] is None and metadata['version'] == 1)
    package_id = 'path+' + workspace.as_uri() + '#kareero@0.1.0'
    require(metadata['workspace_default_members'] == [package_id] and package_id in metadata['workspace_members'])
    package, = [item for item in metadata['packages'] if item['manifest_path'] == manifest]
    require(package['name'] == 'kareero' and package['version'] == '0.1.0'
            and package['id'] == package_id and package['source'] is None)
    library, = [item for item in package['targets'] if item['name'] == 'kareero_lib']
    kinds = {'staticlib', 'cdylib', 'rlib'}
    require(library['src_path'] == source and library['edition'] == '2024' and library['test'] is True
            and set(library['kind']) in ({'lib'}, kinds) and set(library['crate_types']) == kinds)
    found, finished = None, False
    with held(output / 'native.json', 128 * 1024**2) as stream:
        for index, line in enumerate(iter(lambda: stream.readline(MAX_LINE + 1), b'')):
            require(index < 100000 and not finished and len(line) <= MAX_LINE and line.endswith(b'\n'))
            row = json.loads(line, object_pairs_hook=unique)
            event = row['reason']
            require(event in ('compiler-artifact', 'compiler-message', 'build-script-executed', 'build-finished'))
            if event == 'build-finished':
                require(row['success'] is True)
                finished = True
            elif event == 'compiler-artifact' and (row['profile']['test'] is True or row['executable'] is not None):
                require(found is None and row['profile']['test'] is True and row['fresh'] is False
                        and row['manifest_path'] == manifest and row['package_id'] == package_id
                        and row['features'] == [] and row['target'] == library)
                found = Path(row['executable'])
                require(found.parent == target / 'debug/deps' and re.fullmatch(r'kareero_lib-[0-9a-f]{16}', found.name)
                        and row['executable'] == str(found) and row['filenames'] == [str(found)])
    require(finished and found is not None)
    return found


def select(verifier, messages, destination):
    # No command, test name or output path comes from Cargo messages.
    with closed(ARTIFACT):
        output = destination.parent
        require(output.is_absolute() and output.resolve(strict=True) == output
                and output.stat().st_uid == os.geteuid() and stat.S_IMODE(output.stat().st_mode) == 0o700
                and messages == output / 'native.json' and destination.name == 'seed-producer'
                and verifier.is_absolute() and verifier.resolve(strict=True) == verifier
                and not output.is_relative_to(verifier))
        for name in ('Cargo.toml', 'Cargo.lock', 'src/lib.rs', 'src/campaign/verify/application_channel.rs'):
            path = verifier / 'src-tauri' / name
            require(path.resolve(strict=True) == path and path.is_file())
        image = artifact(verifier, output)
        with destination.open('xb') as copy:
            os.fchmod(copy.fileno(), 0o600)
            digest = measure(image, copy=copy)
            copy.flush()
            os.fchmod(copy.fileno(), 0o500)
            written = identity(os.fstat(copy.fileno()))
        require(identity(destination.lstat()) == written and measure(destination) == digest)
        return digest


def private_environment(root):
    uid, gid = os.geteuid(), os.getegid()
    require(os.getuid() == uid != 0 and os.getgid() == gid != 0, PROFILE)
    account = pwd.getpwuid(uid)
    home = Path.home()
    stage = home.parent
    require(account.pw_name == ACCOUNT and account.pw_gid == gid and account.pw_dir == str(home)
            and os.environ['HOME'] == str(home) and home.name == 'home'
            and re.fullmatch(r'/var/lib/kareero-inbox\.[a-zA-Z0-9]{10}', str(stage)), PROFILE)
    paths = {'XDG_DATA_HOME':home/'.local/share', 'XDG_CONFIG_HOME':home/'config',
             'XDG_CACHE_HOME':home/'cache', 'XDG_STATE_HOME':home/'state', 'XDG_RUNTIME_DIR':home/'runtime'}
    for path in (stage, home, home/'.local', *paths.values()):
        info = path.lstat()
        require(path.resolve(strict=True) == path and stat.S_ISDIR(info.st_mode) and info.st_gid == gid
                and (info.st_uid,stat.S_IMODE(info.st_mode)) == ((0,0o750) if path == stage else (uid,0o700)), PROFILE)
    require(all(os.environ[name] == str(path) for name,path in paths.items()), PROFILE)
    require(root == paths['XDG_DATA_HOME']/APP and not os.path.lexists(root)
            and not os.path.lexists(paths['XDG_CONFIG_HOME']/APP), PROFILE)
    return {'HOME':str(home), 'PATH':'/usr/bin:/bin', 'LANG':'C.UTF-8', 'LC_ALL':'C.UTF-8',
            'KAREERO_RECEIPT_SEED':ACTION, 'TMPDIR':str(paths['XDG_RUNTIME_DIR']),
            **{name:str(path) for name,path in paths.items()}}


def validate_output(raw):
    require(type(raw) is bytes and 0 < len(raw) <= MAX_OUTPUT, OUTPUT)
    expected = (rb'\n?running 1 test\ntest ' + re.escape(TEST.encode()) +
                rb' \.\.\. ok\n\ntest result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; '
                rb'[1-9][0-9]* filtered out; finished in [0-9]+(?:\.[0-9]+)?s\n\n?')
    require(re.fullmatch(expected, raw), OUTPUT)


def group_gone(pid):
    try:
        os.killpg(pid, 0)
    except ProcessLookupError:
        return True
    return False


def check_threads(pid):
    # This one libtest may create runtime threads, never another program.
    try:
        for task in (Path('/proc') / str(pid) / 'task').iterdir():
            try:
                require(not (task/'children').read_bytes().strip(), RETIRE)
            except FileNotFoundError:
                continue
    except FileNotFoundError:
        pass


def retire(process):
    with closed(RETIRE):
        for action in (signal.SIGTERM, signal.SIGKILL):
            if process.poll() is not None and group_gone(process.pid):
                return
            try:
                os.killpg(process.pid, action)
            except ProcessLookupError:
                pass
            until = time.monotonic() + 2
            while time.monotonic() < until:
                if process.poll() is not None and group_gone(process.pid):
                    return
                time.sleep(.05)
        raise SeedFailure(RETIRE)


def read_process(process):
    deadline = time.monotonic() + 60
    result = bytearray()
    with selectors.DefaultSelector() as selector:
        for pipe in (process.stdout, process.stderr):
            selector.register(pipe, selectors.EVENT_READ)
        while selector.get_map() or process.poll() is None:
            require(time.monotonic() < deadline, RUN)
            if process.poll() is None:
                check_threads(process.pid)
            if not selector.get_map():
                time.sleep(.05)
                continue
            for key, _ in selector.select(.1):
                block = os.read(key.fd, MAX_OUTPUT+1)
                if not block:
                    selector.unregister(key.fileobj)
                else:
                    require(key.fileobj is process.stdout and len(result)+len(block) <= MAX_OUTPUT, OUTPUT)
                    result.extend(block)
    require(process.returncode == 0, RUN)
    require(group_gone(process.pid), RETIRE)
    validate_output(bytes(result))


def run_seed(root: Path, seed_sha256: str):
    with closed(PROFILE):
        env = private_environment(root)
        executable = Path.home().parent / 'seed-producer'
    with closed(ARTIFACT):
        require(type(seed_sha256) is str and re.fullmatch('[a-f0-9]{64}', seed_sha256))
        pin = identity(executable.lstat())
        require(measure(executable, staged=True) == seed_sha256)
    with closed(PROFILE):
        root.mkdir(mode=0o700)
        directory = root.lstat()
        require(root.resolve(strict=True) == root and stat.S_IMODE(directory.st_mode) == 0o700
                and directory.st_uid == os.geteuid() and not any(root.iterdir()), PROFILE)
    with closed(RUN):
        process = subprocess.Popen([executable, '--ignored', '--exact', TEST, '--test-threads=1'],
                                   env=env, cwd=env['HOME'], stdin=subprocess.DEVNULL,
                                   stdout=subprocess.PIPE, stderr=subprocess.PIPE, start_new_session=True)
        try:
            read_process(process)
        finally:
            try:
                retire(process)
            finally:
                process.stdout.close()
                process.stderr.close()
    with closed(ARTIFACT):
        require(identity(executable.lstat()) == pin and measure(executable, staged=True) == seed_sha256)
    with closed(PROFILE):
        current = root.lstat()
        require((directory.st_dev,directory.st_ino) == (current.st_dev,current.st_ino)
                and root.resolve(strict=True) == root and any(root.iterdir()), PROFILE)


if __name__ == '__main__':
    try:
        require(len(sys.argv) == 5 and sys.argv[1] == 'select')
        print(select(*map(Path,sys.argv[2:])))
    except SeedFailure as error:
        sys.exit(error.reason)
