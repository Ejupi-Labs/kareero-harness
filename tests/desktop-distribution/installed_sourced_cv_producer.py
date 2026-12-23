#!/usr/bin/env python3
"""Select the measured native libtest and run its one disposable CV seed."""

import hashlib
from contextlib import contextmanager
import json
import os
from pathlib import Path
import re
import selectors
import signal
import stat
import subprocess
import sys
import time
import tomllib

from installed_sourced_cv_records import RecordsFailure, checked_seed_receipt, decode


TEST_NAME = 'campaign_materials::draft_order::tests::campaign_order_subprocess'
ACTION = 'seed-disposable-sourced-cv'
SCHEMA = 'installed-sourced-cv-seed-v1'
APPLICATION = 'com.ejupilabs.kareero'
MAX_METADATA = 16 * 1024 * 1024
MAX_RECORDS = 100000
MAX_LINE = 16 * 1024 * 1024
MAX_MESSAGES = 128 * 1024 * 1024
MAX_IMAGE = 3 * 1024 * 1024 * 1024
MAX_OUTPUT = 512 * 1024
PRODUCER_FAILURES = {'sourced-cv-producer-source', 'sourced-cv-producer-artifact', 'sourced-cv-producer-profile',
                     'sourced-cv-producer-run', 'sourced-cv-producer-output', 'sourced-cv-producer-retirement'}


class ProducerFailure(Exception):
    def __init__(self, reason):
        super().__init__(reason)
        self.reason = reason


def require(condition, reason):
    if not condition:
        raise ProducerFailure(reason)


def unique(pairs):
    value = {}
    for key, item in pairs:
        require(key not in value, 'sourced-cv-producer-artifact')
        value[key] = item
    return value


def json_record(raw):
    value = json.loads(raw, object_pairs_hook=unique)
    require(type(value) is dict, 'sourced-cv-producer-artifact')
    return value


def file_identity(info):
    return (info.st_dev, info.st_ino, info.st_mode, info.st_uid, info.st_gid, info.st_nlink, info.st_size,
            info.st_mtime_ns, info.st_ctime_ns)


@contextmanager
def build_input(path, maximum):
    reason = 'sourced-cv-producer-source'
    require(path.is_absolute() and path.resolve(strict=True) == path, reason)
    with os.fdopen(os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK), 'rb') as stream:
        info = os.fstat(stream.fileno())
        require(stat.S_ISREG(info.st_mode) and info.st_uid == os.geteuid() and info.st_nlink == 1
                and not info.st_mode & 0o022 and 0 < info.st_size <= maximum, reason)
        yield stream
        require(file_identity(info) == file_identity(os.fstat(stream.fileno())) == file_identity(path.lstat()), reason)


def image_digest(path: Path, staged=False):
    reason = 'sourced-cv-producer-artifact'
    try:
        require(path.is_absolute() and path.resolve(strict=True) == path, reason)
        with os.fdopen(os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK), 'rb') as image:
            info = os.fstat(image.fileno())
            require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1 and 64 <= info.st_size <= MAX_IMAGE
                    and not info.st_mode & 0o022 and os.access(path, os.X_OK), reason)
            if staged:
                require(info.st_uid == 0 and stat.S_IMODE(info.st_mode) == 0o550, reason)
            else:
                require(info.st_uid == os.geteuid() and bool(info.st_mode & stat.S_IXUSR), reason)
            header = image.read(64)
            require(len(header) == 64 and header[:7] == b'\x7fELF\x02\x01\x01'
                    and int.from_bytes(header[16:18], 'little') in (2, 3)
                    and int.from_bytes(header[18:20], 'little') == 62
                    and header[20:24] == b'\x01\x00\x00\x00'
                    and int.from_bytes(header[52:54], 'little') == 64, reason)
            digest = hashlib.sha256(header)
            count = len(header)
            for block in iter(lambda: image.read(1024 * 1024), b''):
                count += len(block)
                require(count <= info.st_size, reason)
                digest.update(block)
            require(count == info.st_size and file_identity(info) == file_identity(os.fstat(image.fileno()))
                    == file_identity(path.lstat()), reason)
            return digest.hexdigest()
    except (OSError, ValueError, RuntimeError):
        raise ProducerFailure(reason) from None


def select_artifact(metadata, records, manifest: Path, target_dir: Path):
    """Use Cargo's authoritative artifact messages, never a filesystem search."""
    reason = 'sourced-cv-producer-artifact'
    try:
        manifest, target_dir = manifest.resolve(), target_dir.resolve()
        require(metadata['target_directory'] == str(target_dir) and metadata['workspace_root'] == str(manifest.parent)
                and metadata.get('resolve') is None, reason)
        packages = [entry for entry in metadata['packages'] if entry['manifest_path'] == str(manifest)]
        require(len(packages) == 1, reason)
        package = packages[0]
        expected_package = package['id']
        require(package['name'] == 'kareero' and package['source'] is None
                and expected_package in metadata['workspace_members']
                and metadata['workspace_default_members'] == [expected_package], reason)
        expected_kind = {'staticlib', 'cdylib', 'rlib'}
        libraries = [entry for entry in package['targets'] if entry['name'] == 'kareero_lib']
        require(len(libraries) == 1, reason)
        library = libraries[0]
        require(set(library['kind']) in ({'lib'}, expected_kind)
                and set(library['crate_types']) == expected_kind and library['test'] is True
                and library['edition'] == '2024' and library['src_path'] == str(manifest.parent / 'src/lib.rs'), reason)
        matches = []
        finished = False
        size = 0
        for number, line in enumerate(records, 1):
            size += len(line)
            require(not finished and number <= MAX_RECORDS and 0 < len(line) <= MAX_LINE and size <= MAX_MESSAGES, reason)
            entry = json_record(line)
            event = entry['reason']
            require(type(event) is str, reason)
            if event == 'build-finished':
                require(entry.get('success') is True, reason)
                finished = True
            if event != 'compiler-artifact' or entry.get('profile', {}).get('test') is not True:
                continue
            target = entry['target']
            path = Path(entry['executable'] or '')
            require(entry['package_id'] == expected_package and entry['manifest_path'] == str(manifest)
                    and target['name'] == 'kareero_lib' and target['test'] is True and target['edition'] == '2024'
                    and set(target['kind']) == set(library['kind']) and set(target['crate_types']) == expected_kind
                    and target['src_path'] == library['src_path'] and entry['features'] == []
                    and entry['fresh'] is False and path.parent == target_dir / 'debug/deps'
                    and re.fullmatch(r'kareero_lib-[0-9a-f]{16}', path.name)
                    and str(path) in entry['filenames'] and path.resolve(strict=True) == path
                    and re.search(r'\s', str(path)) is None, reason)
            matches.append(path)
        require(finished and len(matches) == 1, reason)
        return matches[0], image_digest(matches[0])
    except (ValueError, KeyError, TypeError, OSError, AttributeError, RuntimeError):
        raise ProducerFailure(reason) from None


def git_source(product, *args):
    env = {key: value for key, value in os.environ.items() if not key.startswith('GIT_')}
    env.update(GIT_CONFIG_NOSYSTEM='1', GIT_CONFIG_GLOBAL=os.devnull, GIT_NO_REPLACE_OBJECTS='1', GIT_NO_LAZY_FETCH='1')
    return subprocess.run(['/usr/bin/git', '--no-replace-objects', '-c', 'core.fsmonitor=false', '-c',
                           'core.untrackedCache=false', '-C', product, *args], env=env, check=True,
                          stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, timeout=30).stdout


def verify_product(product, revision, tree):
    reason = 'sourced-cv-producer-source'
    require(product.is_absolute() and product.resolve(strict=True) == product
            and re.fullmatch(r'[0-9a-f]{40}', revision) and re.fullmatch(r'[0-9a-f]{40}', tree), reason)
    require(git_source(product, 'rev-parse', '--show-toplevel').decode().strip() == str(product)
            and git_source(product, 'rev-parse', 'HEAD').decode().strip() == revision
            and git_source(product, 'rev-parse', 'HEAD^{tree}').decode().strip() == tree
            and not git_source(product, 'status', '--porcelain', '--untracked-files=all')
            and all(row.startswith('H ') for row in git_source(product, 'ls-files', '-v').decode().splitlines()), reason)
    for relative in ('src-tauri/Cargo.toml', 'src-tauri/Cargo.lock', 'src-tauri/src/lib.rs'):
        path = product / relative
        require(path.resolve(strict=True) == path and path.is_file() and
                path.read_bytes() == git_source(product, 'show', revision + ':' + relative), reason)


def private_directory(path):
    reason = 'sourced-cv-producer-profile'
    info = path.lstat()
    require(path.is_absolute() and path.resolve(strict=True) == path and stat.S_ISDIR(info.st_mode)
            and info.st_uid == os.geteuid() and stat.S_IMODE(info.st_mode) == 0o700, reason)


def private_environment(root):
    reason = 'sourced-cv-producer-profile'
    try:
        home = Path(os.environ['HOME'])
        private_directory(home)
        env = {'HOME': str(home), 'PATH': '/usr/bin:/bin', 'LANG': 'C.UTF-8', 'LC_ALL': 'C.UTF-8'}
        for name in ('XDG_DATA_HOME', 'XDG_CONFIG_HOME', 'XDG_CACHE_HOME', 'XDG_STATE_HOME', 'XDG_RUNTIME_DIR'):
            directory = Path(os.environ[name])
            private_directory(directory)
            require(directory != home and directory.is_relative_to(home), reason)
            env[name] = str(directory)
        require(root == Path(env['XDG_DATA_HOME']) / APPLICATION, reason)
        private_directory(root)
        require(not any(root.iterdir()), reason)
        env.update(KAREERO_CAMPAIGN_ORDER_TEST_ROOT=str(root), KAREERO_CAMPAIGN_ORDER_TEST_ACTION=ACTION,
                   TMPDIR=env['XDG_RUNTIME_DIR'])
        return env
    except (KeyError, OSError, ValueError, RuntimeError):
        raise ProducerFailure(reason) from None


def _parse_output(raw, schema, checker):
    reason = 'sourced-cv-producer-output'
    try:
        require(type(raw) is bytes and 0 < len(raw) <= MAX_OUTPUT, reason)
        lines = [line for line in raw.decode('utf-8').splitlines() if line.strip()]
        require(len(lines) in (4, 5) and lines[0].strip() == 'running 1 test', reason)
        require(re.fullmatch(r'test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; [0-9]+ filtered out; finished in [0-9]+(?:\.[0-9]+)?s',
                             lines[-1].strip()), reason)
        middle = lines[1:-1]
        receipts = [line for line in middle if line.startswith('{')]
        require(len(receipts) == 1, reason)
        receipt = decode(receipts[0])
        require(type(receipt) is dict and receipt.get('schema') == schema, reason)
        status = [line.strip() for line in middle if line != receipts[0]]
        expected = 'test ' + TEST_NAME + ' ...'
        require(status in ([expected + ' ok'], [expected, 'ok']), reason)
        checker(receipt)
        return receipt
    except (RecordsFailure, UnicodeError, KeyError, TypeError, ValueError, RecursionError):
        raise ProducerFailure(reason) from None


def parse_output(raw):
    return _parse_output(raw, SCHEMA, checked_seed_receipt)


def generation(pid):
    try:
        proc = Path('/proc') / str(pid)
        require(proc.stat().st_uid == os.geteuid(), 'sourced-cv-producer-retirement')
        fields = (proc / 'stat').read_text().rsplit(')', 1)[1].split()
        return fields[19]
    except FileNotFoundError:
        return None


def observe_children(pid, observed):
    """Inspect only the producer's own process generations and their descendants."""
    pending = [pid]
    visited = set()
    while pending:
        current = pending.pop()
        identity = generation(current)
        if identity is None:
            continue
        known = (current, identity)
        if known in visited:
            continue
        visited.add(known)
        if current != pid:
            observed.add(known)
            require(len(observed) <= 64, 'sourced-cv-producer-retirement')
        try:
            for task in (Path('/proc') / str(current) / 'task').iterdir():
                try:
                    pending.extend(int(child) for child in (task / 'children').read_text().split())
                except FileNotFoundError:
                    continue
        except FileNotFoundError:
            continue


def group_gone(pid):
    try:
        os.killpg(pid, 0)
        return False
    except ProcessLookupError:
        return True


def retired(process, observed):
    return (process.poll() is not None and group_gone(process.pid)
            and all(generation(pid) != identity for pid, identity in observed))


def wait_retired(process, observed, timeout=4):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if retired(process, observed):
            return
        time.sleep(0.05)
    require(retired(process, observed), 'sourced-cv-producer-retirement')


def stop_producer(process, observed):
    # The process group was made for this one child. Never kill other groups.
    for sig in (signal.SIGTERM, signal.SIGKILL):
        if retired(process, observed):
            return
        if not group_gone(process.pid):
            try:
                os.killpg(process.pid, sig)
            except ProcessLookupError:
                pass
        try:
            process.wait(timeout=2)
        except subprocess.TimeoutExpired:
            pass
        try:
            wait_retired(process, observed, timeout=2)
            return
        except ProducerFailure:
            continue
    wait_retired(process, observed)


def read_process(process, observed):
    reason = 'sourced-cv-producer-run'
    buffers = {'stdout': bytearray(), 'stderr': bytearray()}
    deadline = time.monotonic() + 60
    with selectors.DefaultSelector() as selector:
        selector.register(process.stdout, selectors.EVENT_READ, 'stdout')
        selector.register(process.stderr, selectors.EVENT_READ, 'stderr')
        while selector.get_map() or process.poll() is None:
            require(time.monotonic() < deadline, reason)
            if process.poll() is None:
                observe_children(process.pid, observed)
            if not selector.get_map():
                time.sleep(0.05)
                continue
            for key, _ in selector.select(timeout=0.1):
                block = os.read(key.fileobj.fileno(), min(65536, MAX_OUTPUT + 1 - len(buffers[key.data])))
                if not block:
                    selector.unregister(key.fileobj)
                else:
                    buffers[key.data].extend(block)
                    require(len(buffers[key.data]) <= MAX_OUTPUT, reason)
    require(process.wait(timeout=2) == 0, reason)
    wait_retired(process, observed)
    return bytes(buffers['stdout'])


def _produce(executable: Path, expected_digest: str, root: Path, environment, parse) -> dict:
    """Generate and retire one test-only seed in the already isolated ordinary account."""
    reason = 'sourced-cv-producer-run'
    process = None
    observed = set()
    try:
        require(os.getuid() == os.geteuid() != 0, 'sourced-cv-producer-profile')
        require(executable.parent.resolve(strict=True) == executable.parent
                and executable.parent.stat().st_uid == 0 and not executable.parent.stat().st_mode & 0o022,
                'sourced-cv-producer-artifact')
        identity = file_identity(executable.lstat())
        require(re.fullmatch(r'[a-f0-9]{64}', expected_digest) is not None
                and image_digest(executable, staged=True) == expected_digest, 'sourced-cv-producer-artifact')
        env = environment(root)
        process = subprocess.Popen([executable, '--exact', TEST_NAME, '--nocapture', '--test-threads=1'],
                                   env=env, cwd=env['HOME'], stdin=subprocess.DEVNULL, stdout=subprocess.PIPE,
                                   stderr=subprocess.PIPE, start_new_session=True)
        raw = read_process(process, observed)
        require(identity == file_identity(executable.lstat()) and image_digest(executable, staged=True) == expected_digest,
                'sourced-cv-producer-artifact')
        return parse(raw)
    except (OSError, ValueError, TypeError, RuntimeError, subprocess.SubprocessError):
        raise ProducerFailure(reason) from None
    finally:
        if process is not None:
            try:
                if not retired(process, observed):
                    stop_producer(process, observed)
            except (OSError, ValueError, RuntimeError, subprocess.SubprocessError):
                raise ProducerFailure('sourced-cv-producer-retirement') from None
            finally:
                process.stdout.close()
                process.stderr.close()


def produce(executable: Path, expected_digest: str, root: Path) -> dict:
    return _produce(executable, expected_digest, root, private_environment, parse_output)


def main(argv):
    reason = 'sourced-cv-producer-source'
    try:
        require(len(argv) == 6, reason)
        product, metadata_path, messages_path, target = map(Path, argv[:4])
        revision, tree = argv[4:]
        verify_product(product, revision, tree)
        require(all(path.is_absolute() and path.resolve(strict=True) == path for path in (metadata_path, messages_path, target))
                and not target.is_relative_to(product), reason)
        with build_input(metadata_path, MAX_METADATA) as stream:
            raw_metadata = stream.read(MAX_METADATA + 1)
            require(len(raw_metadata) <= MAX_METADATA, reason)
            metadata = json_record(raw_metadata)
        manifest = product / 'src-tauri/Cargo.toml'
        package = next(entry for entry in metadata['packages'] if entry['manifest_path'] == str(manifest))
        require(package['version'] == tomllib.loads(manifest.read_text())['package']['version'], reason)
        with build_input(messages_path, MAX_MESSAGES) as stream:
            messages = iter(lambda: stream.readline(MAX_LINE + 1), b'')
            artifact, digest = select_artifact(metadata, messages, manifest, target)
        verify_product(product, revision, tree)
        print(artifact, digest)
        return 0
    except (ProducerFailure, ValueError, KeyError, TypeError, OSError, StopIteration, RuntimeError,
            subprocess.SubprocessError):
        print(reason, file=sys.stderr)
        return 1


if __name__ == '__main__':
    raise SystemExit(main(sys.argv[1:]))
