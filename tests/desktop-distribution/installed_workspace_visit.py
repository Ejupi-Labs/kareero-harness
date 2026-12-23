#!/usr/bin/env python3
"""Join passive installation, a single installed choice, and independent records."""

from dataclasses import astuple, dataclass
import hashlib
import json
import os
from pathlib import Path
import re
import selectors
import signal
import stat
import subprocess
import sys
import tempfile
import time

import cv_workspace_archive as archives
import installed_cv_workspace as passive
import installed_desktop_resources as resources
import installed_workspace_records as records
import installed_workspace_window as windows
from linux_package_smoke import MEMBERS, check, git, installed_paths, read_json, source_identity


SCHEMA = 'installed-linux-first-workspace-visit-v1'
CASES = ('create-workspace', 'continue-to-today')
MAX_OUTPUT = 16384
MAX_SOURCE = 1024 * 1024
SESSION_SECONDS = 180
SOURCES = tuple('tests/desktop-distribution/' + name for name in (
    'installed_cv_workspace.py', 'cv_workspace_archive.py', 'linux_package_smoke.py', 'linux_installed.py',
    'installed_workspace_visit.py', 'installed_desktop_resources.py', 'installed_workspace_records.py',
    'installed_workspace_window.py', 'installed_webkit_bridge.py',
)) + tuple('tests/linux-saved-cv/' + name for name in (
    'ordinary_publication.py', 'ordinary_publication_records.py', 'case_results.py', 'native_scope.py', 'observe.py',
))
OUTER_SOURCES = (
    'tests/desktop-distribution/run_installed_cv_workspace.sh',
    'tests/desktop-distribution/test_cv_workspace_archive.py',
    'tests/desktop-distribution/test_installed_cv_workspace.py',
    'tests/desktop-distribution/test_installed_desktop_resources.py',
    'tests/desktop-distribution/test_installed_workspace_records.py',
    'tests/desktop-distribution/test_installed_workspace_window.py',
    'tests/desktop-distribution/test_installed_workspace_visit.py',
    '.github/workflows/linux-desktop.yml',
)
FLAT_SOURCES = tuple(Path(source).name for source in SOURCES)
PROGRAMS = ('kareero', 'kareero-cli', 'kareero-listing-host', 'kareero-connection-secret')
DESKTOP_REASONS = frozenset({'admission', 'session', 'records'}) | windows.REASONS | resources.RESOURCE_FAILURES
REASONS = DESKTOP_REASONS | {'passive', 'selection', 'retirement', 'receipt', 'cleanup'}


@dataclass(frozen=True)
class Pins:
    revision: str
    tree: str
    archive: str
    ordinary: str
    desktop: str
    cli: str
    receiver: str
    connection_secret: str
    driver: str

    def validate(self):
        check(all(re.fullmatch(r'[a-f0-9]{40}', value) for value in (self.revision, self.tree))
              and all(re.fullmatch(r'[a-f0-9]{64}', value) for value in astuple(self)[2:])
              and self.archive != self.ordinary, 'Invalid visit pins.')

    def fields(self):
        return {'sourceRevision': self.revision, 'tree': self.tree, 'archiveSha256': self.archive,
                'ordinaryArchiveSha256': self.ordinary, 'desktopSha256': self.desktop, 'cliSha256': self.cli,
                'receiverSha256': self.receiver, 'connectionSecretSha256': self.connection_secret,
                'driverSha256': self.driver}


def passive_result(pins):
    return {'schema': passive.SCHEMA, 'outcome': 'PASS', 'sourceRevision': pins.revision,
            'tree': pins.tree, 'archiveSha256': pins.archive, 'observations': list(passive.OBSERVATIONS)}


def window_observations(case):
    check(case in CASES, 'Unknown choice.')
    return ('dialog-verified', 'initial-focus', case, 'today-ready', 'window-closed')


def desktop_result(pins, case):
    evidence = 'original-records-verified' if case == CASES[0] else 'original-records-absent'
    return {'schema': SCHEMA, 'outcome': 'PASS', 'choice': case, **pins.fields(),
            'observations': ['pre-activation-absence', *window_observations(case), evidence, 'resource-limits']}


def expected_result(pins, case):
    result = desktop_result(pins, case)
    result['observations'] = ['passive-installation', 'extraction-removed', *result['observations'],
                              'installation-preserved', 'service-processes-retired']
    return result


def failure_result(pins, case, reason):
    return {'schema': SCHEMA, 'outcome': 'INCOMPLETE', 'choice': case, **pins.fields(),
            'reason': reason if reason in REASONS else 'receipt'}


def known_failure(item, pins, case):
    if isinstance(item, dict):
        reason = item.get('reason')
        if isinstance(reason, str) and reason in REASONS and item == failure_result(pins, case, reason):
            return reason
    return None


def summarize(path, code, pins, case):
    if code == 97:
        return failure_result(pins, case, 'cleanup')
    try:
        item = read_json(bounded_regular(path, MAX_OUTPUT))
        if code == 0 and item == expected_result(pins, case):
            item['observations'].append('account-retired')
            return item
        if code != 0:
            reason = known_failure(item, pins, case)
            if reason and reason != 'cleanup':
                return failure_result(pins, case, reason)
    except (OSError, ValueError, RuntimeError, TypeError):
        pass
    return failure_result(pins, case, 'receipt')


def witness(info):
    return (info.st_dev, info.st_ino, info.st_mode, info.st_uid, info.st_gid,
            info.st_nlink, info.st_size, info.st_mtime_ns, info.st_ctime_ns)


def bounded_regular(path, limit):
    with os.fdopen(os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK), 'rb') as stream:
        before = os.fstat(stream.fileno())
        check(stat.S_ISREG(before.st_mode) and before.st_nlink == 1 and 0 < before.st_size <= limit,
              'Unexpected observation input.')
        raw = stream.read(limit + 1)
        check(len(raw) == before.st_size and witness(before) == witness(os.fstat(stream.fileno()))
              == witness(path.lstat()), 'Changed observation input.')
    return raw


def source_digest(sources):
    digest = hashlib.sha256()
    for name in sorted(sources):
        raw = sources[name]
        key = name.encode('ascii')
        digest.update(len(key).to_bytes(4, 'big') + key + len(raw).to_bytes(8, 'big') + raw)
    return digest.hexdigest()


def checkout_source(product, revision, source):
    item = git(product, 'ls-tree', revision, '--', source).decode().strip()
    check(re.fullmatch(r'100(?:644|755) blob [a-f0-9]{40}\t' + re.escape(source), item), 'Untracked input.')
    path = product / source
    check(path.resolve(strict=True) == path, 'Redirected observation input.')
    actual = bounded_regular(path, MAX_SOURCE)
    check(actual == git(product, 'show', revision + ':' + source), 'Changed observation input.')
    return actual


def package_report(receipt, revision, tree, measured):
    report = read_json(bounded_regular(receipt, MAX_OUTPUT))
    passive.check_receipt(report, revision, tree, measured)
    return report


def checkout_pins(product, revision, tree, archive, ordinary, receipt):
    actual_tree, blobs = source_identity(product, revision)
    check(actual_tree == tree and len(FLAT_SOURCES) == len(set(FLAT_SOURCES)), 'Changed checkout.')
    archives.inspection_inputs(product, revision, blobs)
    report = package_report(receipt, revision, tree, archives.archive_identity(archive))
    check(report['ordinary'] == archives.archive_identity(ordinary), 'Wrong ordinary archive.')
    inputs = {Path(source).name: checkout_source(product, revision, source) for source in SOURCES}
    for source in OUTER_SOURCES:
        checkout_source(product, revision, source)
    pins = Pins(revision, tree, report['archive']['sha256'], report['ordinary']['sha256'],
                *[report['members'][name]['sha256'] for name in PROGRAMS], source_digest(inputs))
    pins.validate()
    return pins


def verify_stage(home, archive, receipt, pins, *, extra_inputs=()):
    stage = home.parent
    info = stage.lstat()
    check(stage.resolve(strict=True) == stage and info.st_uid == 0 and info.st_gid == os.getegid()
          and stat.S_ISDIR(info.st_mode) and stat.S_IMODE(info.st_mode) == 0o750,
          'Unexpected observation stage.')
    check(archive.parent == receipt.parent == stage and receipt.name == 'package.json'
          and re.fullmatch(r'Kareero-[A-Za-z0-9.+-]+-linux-x86_64-[a-f0-9]{12}-cv-inspection-workspace\.tar\.gz',
                           archive.name), 'Unexpected package stage.')
    check({path.name for path in stage.iterdir()} == set(FLAT_SOURCES) | {archive.name, receipt.name, home.name} | set(extra_inputs),
          'Unexpected staged input.')
    for path in (archive, receipt, *[stage / name for name in FLAT_SOURCES]):
        info = path.lstat()
        check(path.resolve(strict=True) == path and stat.S_ISREG(info.st_mode) and info.st_uid == 0
              and info.st_gid == os.getegid() and info.st_nlink == 1 and stat.S_IMODE(info.st_mode) == 0o440,
              'Untrusted observation input.')
    files = {name: bounded_regular(stage / name, MAX_SOURCE) for name in FLAT_SOURCES}
    check(source_digest(files) == pins.driver, 'Wrong observation source identity.')
    report = package_report(receipt, pins.revision, pins.tree, archives.archive_identity(archive))
    check(report['archive']['sha256'] == pins.archive and report['ordinary']['sha256'] == pins.ordinary
          and tuple(report['members'][name]['sha256'] for name in PROGRAMS) == astuple(pins)[4:8],
          'Wrong package transfer.')
    return report


def snapshot_installation(home, revision, members):
    """Retain every installation entry and the exact installed payload across Today."""
    names = passive.installation_names(home, revision) - set(passive.INITIAL)
    check(set(members) == MEMBERS, 'Incomplete installed member identities.')
    _, root, _ = installed_paths(home)
    payload = root / 'releases' / revision
    signatures = {}
    for name in sorted(names):
        path = home / name
        before = path.lstat()
        mode = before.st_mode
        check(before.st_uid == os.getuid() and before.st_gid == os.getgid(), 'Changed installation owner.')
        if stat.S_ISDIR(mode):
            check(path.resolve(strict=True) == path and stat.S_IMODE(mode) == 0o700,
                  'Changed installation directory.')
            expected = {key for key in names if (home / key).parent == path}
            seen = set()
            for leaf in path.iterdir():
                relative = str(leaf.relative_to(home))
                check(relative in expected, 'Unexpected installation entry.')
                seen.add(relative)
            check(seen == expected, 'Missing installation entry.')
            content = None
        elif stat.S_ISLNK(mode):
            check(path.parent.resolve(strict=True) == path.parent and path.resolve(strict=True).is_relative_to(root),
                  'Changed installation link.')
            content = os.readlink(path)
        else:
            check(stat.S_ISREG(mode) and before.st_nlink == 1 and stat.S_IMODE(mode) in (0o600, 0o700),
                  'Changed installation file.')
            digest = archives.archive_identity(path)
            if path.parent == payload:
                check(digest == members[path.name], 'Wrong installed payload bytes.')
            content = (digest['bytes'], digest['sha256'])
        check(witness(before) == witness(path.lstat()), 'Changed installation observation.')
        signatures[name] = (witness(before), content)
    return signatures


def wait_alone():
    deadline = time.monotonic() + 8
    while True:
        try:
            passive.only_verifier()
            return
        except RuntimeError:
            if time.monotonic() >= deadline:
                raise
            time.sleep(0.1)


def pipe_identity(info):
    check(stat.S_ISFIFO(info.st_mode) and stat.S_IMODE(info.st_mode) == 0o600
          and (info.st_uid, info.st_gid, info.st_nlink) == (os.getuid(), os.getgid(), 1),
          'Untrusted result pipe.')
    return info.st_dev, info.st_ino, info.st_mode, info.st_uid, info.st_gid, info.st_nlink


def write_pipe(path, runtime, result):
    raw = json.dumps(result, sort_keys=True).encode('ascii') + b'\n'
    check(len(raw) <= MAX_OUTPUT and path.name == 'result' and path.parent.parent == runtime
          and re.fullmatch(r'kareero-first-visit-[a-z0-9_]{8}', path.parent.name), 'Wrong private result path.')
    for directory in (runtime, path.parent):
        info = directory.lstat()
        check(directory.resolve(strict=True) == directory and stat.S_ISDIR(info.st_mode)
              and stat.S_IMODE(info.st_mode) == 0o700 and (info.st_uid, info.st_gid) == (os.getuid(), os.getgid()),
              'Wrong private result directory.')
    expected = pipe_identity(path.lstat())
    fd = os.open(path, os.O_WRONLY | os.O_NONBLOCK | os.O_NOFOLLOW)
    try:
        check(pipe_identity(os.fstat(fd)) == expected == pipe_identity(path.lstat())
              and len(raw) <= os.fpathconf(fd, 'PC_PIPE_BUF'), 'Wrong result pipe identity or bound.')
        check(os.write(fd, raw) == len(raw), 'Partial session result.')
    finally:
        os.close(fd)


def receive_pipe(fd, process, deadline):
    """Accept one bounded completed receipt and reject every trailing byte."""
    raw = bytearray()
    with selectors.DefaultSelector() as selector:
        selector.register(fd, selectors.EVENT_READ)
        while b'\n' not in raw:
            remaining = deadline - time.monotonic()
            check(remaining > 0, 'Session observation expired.')
            if not selector.select(min(0.1, remaining)):
                check(process.poll() is None, 'Missing session observation.')
                continue
            block = os.read(fd, min(MAX_OUTPUT + 1 - len(raw), 4096))
            check(block, 'Missing session observation.')
            raw.extend(block)
            check(len(raw) <= MAX_OUTPUT, 'Oversized session observation.')
    code = process.wait(timeout=max(0.01, deadline - time.monotonic()))
    try:
        trailing = os.read(fd, 1)
    except BlockingIOError:
        trailing = b''
    check(raw.endswith(b'\n') and raw.count(b'\n') == 1 and not trailing, 'Ambiguous session observation.')
    return read_json(raw), code


def run_session(archive, receipt, pins, case):
    """Observe the child over a private FIFO independent of the session's output."""
    stage = archive.parent
    keys = ('PATH', 'LANG', 'HOME', 'XDG_CONFIG_HOME', 'XDG_DATA_HOME',
            'XDG_CACHE_HOME', 'XDG_STATE_HOME', 'XDG_RUNTIME_DIR')
    environment = {key: os.environ[key] for key in keys}
    environment.update(GTK_MODULES='atk-bridge', GDK_BACKEND='x11')
    runtime = Path(environment['XDG_RUNTIME_DIR'])
    deadline = time.monotonic() + SESSION_SECONDS
    with tempfile.TemporaryDirectory(prefix='kareero-first-visit-', dir=runtime) as temporary:
        pipe = Path(temporary) / 'result'
        os.mkfifo(pipe, 0o600)
        fd = os.open(pipe, os.O_RDWR | os.O_NONBLOCK | os.O_NOFOLLOW)
        try:
            expected = pipe_identity(os.fstat(fd))
            check(expected == pipe_identity(pipe.lstat()), 'Wrong session result pipe.')
            argv = ['/usr/bin/dbus-run-session', '--', '/usr/bin/xvfb-run', '-a', '-s',
                    '-screen 0 1280x800x24 -nolisten tcp', '/usr/bin/python3', '-EsB',
                    str(stage / 'installed_workspace_visit.py'), 'desktop', str(archive), str(receipt),
                    *astuple(pins), case, str(pipe)]
            with subprocess.Popen(argv, env=environment, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                                  stderr=subprocess.DEVNULL, start_new_session=True) as process:
                try:
                    result, code = receive_pipe(fd, process, deadline)
                    check(expected == pipe_identity(pipe.lstat()) == pipe_identity(os.fstat(fd)),
                          'Changed session result pipe.')
                    check((code == 0 and result == desktop_result(pins, case))
                          or (code == 1 and known_failure(result, pins, case) in DESKTOP_REASONS),
                          'Invalid session observation.')
                    return result
                finally:
                    if process.poll() is None:
                        try:
                            os.killpg(process.pid, signal.SIGKILL)
                        except ProcessLookupError:
                            pass
                        process.wait(timeout=5)
        finally:
            os.close(fd)


def run_desktop(archive, receipt, pins, case, progress):
    progress['reason'] = 'admission'
    home = passive.account_home()
    verify_stage(home, archive, receipt, pins)
    progress['reason'] = 'resource-accounting'
    with resources.observe_resources() as sample:
        progress['reason'] = 'records'
        with records.FirstWorkspace(home) as observation:
            progress['reason'] = 'session'
            try:
                result = windows.visit(home / '.local/bin/kareero', pins.desktop, case == CASES[0],
                                       observation.before_activation, sample)
            except windows.WindowFailure as error:
                if error.reason == 'supervisor':
                    sample()  # Recover the latched accounting reason from the shared monitor.
                progress['reason'] = error.reason
                raise
            check(result == window_observations(case), 'Wrong first window observation.')
            progress['reason'] = 'records'
            observation.after_exit(case == CASES[0])
        progress['reason'] = 'resource-accounting'
    return desktop_result(pins, case)


def run_visit(archive, receipt, pins, case, progress):
    progress['reason'] = 'admission'
    home = passive.account_home()
    report = verify_stage(home, archive, receipt, pins)
    progress['reason'] = 'passive'
    passive.only_verifier()
    evidence = passive.run(archive, receipt, pins.revision, pins.tree, pins.archive, {})
    check(evidence == passive_result(pins), 'Missing passive installation evidence.')
    passive.only_verifier()
    progress['reason'] = 'selection'
    before = snapshot_installation(home, pins.revision, report['members'])
    progress['reason'] = 'session'
    try:
        result = run_session(archive, receipt, pins, case)
    finally:
        previous = progress['reason']
        progress['reason'] = 'retirement'
        wait_alone()
        progress['reason'] = 'selection'
        check(passive.account_home() == home, 'Changed verification principal.')
        check(snapshot_installation(home, pins.revision, report['members']) == before, 'Changed installation.')
        check(verify_stage(home, archive, receipt, pins) == report, 'Changed observation stage.')
        progress['reason'] = 'retirement'
        passive.only_verifier()
        progress['reason'] = previous
    reason = known_failure(result, pins, case)
    if reason in DESKTOP_REASONS:
        progress['reason'] = reason
    check(result == desktop_result(pins, case), 'Missing first choice evidence.')
    return expected_result(pins, case)


def main():
    action, *args = sys.argv[1:]
    if action == 'bindings':
        product, revision, tree, archive, ordinary, receipt = args
        pins = checkout_pins(Path(product), revision, tree, Path(archive), Path(ordinary), Path(receipt))
        print(*astuple(pins))
        return 0
    result_pipe = None
    if action == 'desktop':
        *args, result_pipe = args
    file, other, *pins_args, case = args
    pins = Pins(*pins_args)
    pins.validate()
    check(case in CASES, 'Unknown choice.')
    progress = {'reason': 'admission'}
    try:
        if action == 'summarize':
            item = summarize(Path(file), int(other), pins, case)
        elif action == 'run':
            item = run_visit(Path(file), Path(other), pins, case, progress)
        elif action == 'desktop':
            item = run_desktop(Path(file), Path(other), pins, case, progress)
        else:
            raise RuntimeError('Unknown visit action.')
    except resources.ResourceFailure as error:
        item = failure_result(pins, case, error.reason)
    except Exception:
        item = failure_result(pins, case, progress['reason'])
    if result_pipe is None:
        print(json.dumps(item, sort_keys=True))
    else:
        write_pipe(Path(result_pipe), Path(os.environ['XDG_RUNTIME_DIR']), item)
    return 0 if item['outcome'] == 'PASS' else 1


if __name__ == '__main__':
    try:
        sys.exit(main())
    except Exception:
        sys.exit(1)
