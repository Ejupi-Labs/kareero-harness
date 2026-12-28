"""Verify the exact production renderer, isolate each visit and publish only closed reports."""
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import tempfile

import receipt
import visit
from inventory import SUBJECTS


HERE = Path(__file__).resolve().parent
REPO = HERE.parent.parent
LOCK = '32228a5f0997d72b23543b94922e51f639bc07ab99fa3fa5d302a0d4f2447c3c'
BRANCH = 'check-the-letter-source-count-in-both-draft-editors'
APPEARANCES = ('light', 'doubled-dark')
SCOPES = ('campaign', 'panta')
REVISIONS = {'before': 'f19d8c27a2ebb9db4aed451399d590b00e6f868b',
             'current': '5df0eb0daa49cf489e6d47b5795ac47f45273d46'}
LIMITS = {31: 'namespace', 32: 'filesystems', 33: 'renderer-mounts',
          34: 'identity', 35: 'output', 36: 'private-root', 37: 'account',
          38: 'session', 39: 'display', 40: 'manager', 42: 'display-retirement',
          43: 'private-system-tree', 44: 'private-display-account', 45: 'sandbox-device-setup'}


class Stopped(Exception):
    def __init__(self, label, partial=None):
        super().__init__(label)
        self.partial = partial


def require(condition):
    if not condition:
        raise Stopped('identity')


def command(args, folder, timeout, read=False):
    return subprocess.run(args, cwd=folder, check=True, stdin=subprocess.DEVNULL,
                          stdout=subprocess.PIPE if read else subprocess.DEVNULL,
                          stderr=subprocess.DEVNULL, timeout=timeout, close_fds=True).stdout


def git(folder, *args):
    return command(('git', *args), folder, 60, True).decode('ascii').strip()


def identity():
    head = os.environ.get('GITHUB_SHA', '')
    require(os.environ.get('GITHUB_REPOSITORY') == 'Ejupi-Labs/kareero-harness'
            and os.environ.get('GITHUB_REPOSITORY_OWNER') == 'Ejupi-Labs'
            and os.environ.get('GITHUB_EVENT_NAME') == 'workflow_dispatch'
            and os.environ.get('GITHUB_REF') == 'refs/heads/' + BRANCH
            and os.environ.get('GITHUB_RUN_ATTEMPT') == '1'
            and os.environ.get('GITHUB_WORKFLOW_REF') ==
            'Ejupi-Labs/kareero-harness/.github/workflows/check.yml@refs/heads/' + BRANCH
            and os.environ.get('GITHUB_WORKFLOW_SHA') == os.environ.get('LETTER_VERIFIER_WORKFLOW') == head
            and head == os.environ.get('LETTER_VERIFIER_REVISION')
            and re.fullmatch('[a-f0-9]{40}', head) and head == git(REPO, 'rev-parse', 'HEAD')
            and git(REPO, 'status', '--porcelain', '--ignored') == '')
    require(set(SUBJECTS) == set(REVISIONS) and
            all(SUBJECTS[name][0] == revision for name, revision in REVISIONS.items()))
    for revision, tree, _ in SUBJECTS.values():
        require(git(REPO, 'rev-parse', revision + '^{tree}') == tree)
        git(REPO, 'merge-base', '--is-ancestor', revision, head)
    require(git(REPO, 'rev-parse', 'refs/remotes/origin/main') == '1e1c0283c384a00a813aca289fb4168a376cd324')
    git(REPO, 'merge-base', '--is-ancestor', SUBJECTS['before'][0], SUBJECTS['current'][0])
    require(git(REPO, 'rev-parse', 'refs/remotes/origin/feature/check-the-letter-sources-under-the-current-applicant')
            == SUBJECTS['current'][0])
    require(git(REPO, 'rev-parse', 'refs/remotes/origin/' + BRANCH) == head)
    return head


def checked_file(path, digest):
    info = path.lstat()
    require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1
            and 0 < info.st_size <= 16 * 1024 * 1024 and sha256(path.read_bytes()).hexdigest() == digest)


def check_app(directory, inventory):
    require(stat.S_ISDIR(directory.lstat().st_mode) and {f.name for f in directory.iterdir()} == {'index.html', 'assets'})
    assets = directory / 'assets'
    require(stat.S_ISDIR(assets.lstat().st_mode)
            and {'index.html'} | {'assets/' + f.name for f in assets.iterdir()} == set(inventory))
    for name, digest in inventory.items():
        checked_file(directory / name, digest)


def validate_manifest(items):
    require(type(items) is dict and len(items) == 6 and 'index.html' in items)
    require(all(type(key) is str and type(digest) is str and re.fullmatch('[a-f0-9]{64}', digest)
                for key, digest in items.items()))
    patterns = [r'index-[a-zA-Z0-9_-]{8}\.js', r'index-[a-zA-Z0-9_-]{8}\.css',
                r'kareero-mark-[a-zA-Z0-9_-]{8}\.png', r'vortex-[a-zA-Z0-9_-]{8}\.png',
                r'vortex-static-[a-zA-Z0-9_-]{8}\.png']
    for pattern in patterns:
        require(sum(bool(re.fullmatch('assets/' + pattern, key)) for key in items) == 1)


def pinned():
    for _, _, inventory in SUBJECTS.values():
        validate_manifest(inventory)
    require(SUBJECTS['before'][2] != SUBJECTS['current'][2])


def discover(directory):
    require(stat.S_ISDIR(directory.lstat().st_mode) and stat.S_ISDIR((directory / 'assets').lstat().st_mode))
    files = ['index.html'] + ['assets/' + f.name for f in (directory / 'assets').iterdir()]
    names = dict.fromkeys(files, '0' * 64)
    validate_manifest(names)
    for name in names:
        file = directory / name
        info = file.lstat()
        require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1 and 0 < info.st_size <= 16 * 1024 * 1024)
        names[name] = sha256(file.read_bytes()).hexdigest()
    check_app(directory, names)
    return names


def identify(product, replica, revision):
    require(os.environ.get('LETTER_MODE') == 'inventory' and os.environ.get('GITHUB_JOB') == 'letter-source-inventory')
    require(product in SUBJECTS and replica in ('first', 'second'))
    run = os.environ.get('GITHUB_RUN_ID', '')
    require(re.fullmatch('[1-9][0-9]{0,20}', run))
    with tempfile.TemporaryDirectory() as work:
        inventory = build(Path(work), product, discovery=True)
    validate_manifest(inventory)
    if product == 'before':
        require(inventory == SUBJECTS['before'][2])
    require(identity() == revision)
    report = {'schema': 'letter-source-inventory-v1', 'subject': SUBJECTS[product][0], 'tree': SUBJECTS[product][1],
              'product': product, 'replica': replica, 'run': run, 'attempt': 1, 'job': os.environ['GITHUB_JOB'],
              'workflow': os.environ['GITHUB_WORKFLOW_REF'], 'workflowSha': revision, 'verifier': revision,
              'node': '24.18.1', 'lock': LOCK, 'inventory': inventory}
    publish(REPO / 'checked-inventory', {'report.json': (json.dumps(report, sort_keys=True) + chr(10)).encode('ascii')})


def build(root, product, *, discovery=False):
    revision, tree, inventory = SUBJECTS[product]
    subject = root / 'subject'
    git(REPO, 'worktree', 'add', '--detach', '--quiet', str(subject), revision)
    try:
        require(git(subject, 'log', '-1', '--format=%H %T') == revision + ' ' + tree)
        require(not git(subject, 'status', '--porcelain', '--ignored'))
        checked_file(subject / 'package-lock.json', LOCK)
        require(command(('node', '--version'), subject, 10, True).strip() == b'v24.18.1')
        command(('npm', 'ci', '--cache', str(root / 'empty-cache'), '--no-fund', '--no-audit'), subject, 180)
        command(('npm', 'run', 'build'), subject, 120)
        require(not git(subject, 'status', '--porcelain'))
        checked_file(subject / 'package-lock.json', LOCK)
        if discovery:
            return discover(subject / 'dist')
        check_app(subject / 'dist', inventory)
        (subject / 'dist').rename(root / 'renderer')
    finally:
        git(REPO, 'worktree', 'remove', '--force', str(subject))
    check_app(root / 'renderer', inventory)


def run_private(root, app, args):
    jail = root / 'root'
    result = root / 'result'
    jail.mkdir(mode=0o700)
    result.mkdir(mode=0o700)
    original = jail.stat()
    child = (
        '/usr/bin/sudo', '-n', '/usr/bin/env', '-i', 'PATH=/usr/bin:/bin', 'LC_ALL=C',
        '/usr/bin/timeout', '--kill-after=5', '145', '/usr/bin/unshare', '--mount',
        '--propagation', 'private', '--mount-proc', '--ipc', '--uts', '--pid', '--net', '--fork',
        '--kill-child', '--', '/usr/bin/bash', str(HERE / 'scope.sh'), str(HERE), str(app), str(root), *args,
    )
    # The unshare parent waits for namespace PID 1, whose exit retires all its children.
    # An unconfirmed parent exit, deadline or changed mount is never a successful visit.
    def retired():
        try:
            return os.path.samestat(jail.lstat(), original) and not jail.is_mount() and not list(jail.iterdir())
        except OSError:
            return False

    try:
        command(child, root, 160)
    except subprocess.CalledProcessError as error:
        if error.returncode == receipt.VIEWER_REFUSAL or error.returncode in receipt.VIEWER_EXIT:
            if not retired():
                raise Stopped('retirement') from None
            partial = None
            if error.returncode == receipt.VIEWER_REFUSAL:
                try:
                    partial = receipt.read_partial(result, *args)
                except (OSError, ValueError, RecursionError, RuntimeError, TypeError, KeyError, IndexError):
                    if (result / 'partial.json').exists():
                        raise Stopped(receipt.viewer_stop(result, error.returncode) + '-prefix-refused') from None
            raise Stopped(receipt.viewer_stop(result, error.returncode), partial) from None
        raise Stopped(LIMITS.get(error.returncode, 'retirement')) from None
    require(retired())
    return receipt.read_case(result, *args)


def verify_run(product, appearance, scope, folder, revision):
    require(product in SUBJECTS and appearance in APPEARANCES and scope in SCOPES)
    app = folder / 'renderer'
    source, tree, inventory = SUBJECTS[product]
    check_app(app, inventory)
    with tempfile.TemporaryDirectory(dir=folder) as case:
        try:
            report, files = run_private(Path(case), app, (product, appearance, scope))
            require(report.get('product') == product and report.get('appearance') == appearance
                    and report.get('schema') == 'letter-source-window-v1' and report.get('scope') == scope
                    and report.get('inventory') == inventory and report.get('outcome') == 'observed')
            require(files.keys() == receipt.files_for(product, scope) - {'status', 'result.json'}
                    and len(files) == len(visit.frame_names(product, scope)))
        except Stopped as error:
            if error.partial is None:
                raise
            report, files = error.partial
            check_app(app, inventory)
            proof = {
                'schema': 'letter-source-stopped-v1', 'scope': scope, 'subject': source, 'tree': tree,
                'verifier': revision, 'product': product, 'appearance': appearance, 'renderer': inventory,
                'lock': LOCK, 'outcome': 'stopped', 'visit': report,
                'frames': {name: sha256(data).hexdigest() for name, data in files.items()},
            }
            files['report.json'] = (json.dumps(proof, sort_keys=True, separators=(',', ':')) + '\n').encode('ascii')
            raise Stopped(str(error), files) from None
        check_app(app, inventory)
    proof = {
        'schema': 'letter-source-actions-v1', 'scope': scope, 'subject': source, 'tree': tree, 'verifier': revision,
        'product': product, 'appearance': appearance, 'renderer': inventory, 'lock': LOCK,
        'visit': report, 'frames': {name: sha256(data).hexdigest() for name, data in files.items()},
    }
    files['report.json'] = (json.dumps(proof, sort_keys=True, separators=(',', ':')) + '\n').encode('ascii')
    return files


def publish(destination, files):
    require(not destination.exists() and not destination.is_symlink())
    with tempfile.TemporaryDirectory(dir=destination.parent) as stage:
        complete = Path(stage) / 'complete'
        complete.mkdir(mode=0o700)
        for name, data in files.items():
            require(re.fullmatch(r'(?:report\.json|[a-z-]+\.png)', name) and type(data) is bytes)
            with (complete / name).open('xb') as output:
                require(output.write(data) == len(data))
        require(not destination.exists() and not destination.is_symlink())
        complete.rename(destination)


def main(args):
    stage = 'sources'
    try:
        revision = identity()
        if args == ['check']:
            require(os.environ.get('LETTER_MODE') in ('inventory', 'visit'))
            if os.environ['LETTER_MODE'] == 'visit':
                pinned()
            print('Source identities verified')
            return 0
        if len(args) == 3 and args[0] == 'inventory':
            identify(args[1], args[2], revision)
            return 0
        require(os.environ.get('LETTER_MODE') == 'visit' and os.environ.get('GITHUB_JOB') == 'letter-source-window')
        require(len(args) == 3 and args[0] in SUBJECTS and args[1] in APPEARANCES and args[2] in SCOPES)
        pinned()
        destination = REPO / 'checked-frames'
        require(not destination.exists() and not destination.is_symlink())
        stage = 'renderer'
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            build(folder, args[0])
            require(identity() == revision)
            stage = 'window'
            files = verify_run(*args, folder, revision)
        stage = 'export'
        require(identity() == revision)
        publish(destination, files)
        print('Verified the ' + args[2] + ' letter source visit in ' + args[1] + ' appearance')
        return 0
    except Stopped as error:
        if stage == 'window' and error.partial:
            try:
                require(identity() == revision)
                publish(destination, error.partial)
            except (OSError, ValueError, subprocess.SubprocessError, Stopped):
                print('Stopped prefix could not be published')
        stage = str(error) if stage == 'window' else stage
    except (OSError, KeyError, ValueError, UnicodeError, subprocess.SubprocessError):
        pass
    print('Letter source check stopped at ' + stage)
    return 1


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
