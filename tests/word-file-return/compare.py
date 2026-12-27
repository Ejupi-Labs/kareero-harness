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


HERE = Path(__file__).resolve().parent
REPO = HERE.parent.parent
MAIN = '1e1c0283c384a00a813aca289fb4168a376cd324'
SUBJECTS = {
    'campaign': ('b0923bc4d3466fc42ba2497b202ad586f72aa29a', '3a719fd282fca90380734743ec6b7ba3d26822be', {
        'assets/index-DGx1B9iB.js': '7d53544068cf29cf569ca104e9b12be5bc35b3693170b968e3ce59adceb32482',
        'assets/index-DMUMZe76.css': 'd7dd414ace216885875e11280b5e78873f68b8ae45279751d8706547bef2580b',
        'assets/kareero-mark-B3JJ36A4.png': '7993ea922d81d30207e4cabc1f02d8937a5308b2165f12fc4fbed5b737f56633',
        'assets/vortex-TZ2F-ThR.png': 'ba8861e982324c7c5d2bde8c4a10d7dee36da909b778016f1b29cf69008ce02d',
        'assets/vortex-static-CXf2UleK.png': 'ee9d35ab4f01d9f27343c6e225657431e66125d1dd1b48540f354246dddcba20',
        'index.html': 'de894811a4956d8a920ccd11a884820f6fdd4998ac75b6c1e0146e57ad84e494',
    }),
}
LOCK = '32228a5f0997d72b23543b94922e51f639bc07ab99fa3fa5d302a0d4f2447c3c'
BRANCH = 'inspect-the-returned-word-file-in-the-campaign-editor'
JOBS = ('regular', 'compact')
METHODS = ('keyboard', 'pointer')
REPLIES = ('direct', 'agent')
LIMITS = {31: 'namespace', 32: 'filesystems', 33: 'renderer-mounts',
          34: 'identity', 35: 'output', 36: 'private-root', 37: 'account',
          38: 'session', 39: 'display', 40: 'manager', 42: 'display-retirement',
          43: 'private-system-tree', 44: 'private-display-account', 45: 'sandbox-device-setup'}


class Stopped(Exception):
    pass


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
            and os.environ.get('GITHUB_EVENT_NAME') == 'workflow_dispatch'
            and os.environ.get('GITHUB_REF') == 'refs/heads/' + BRANCH
            and os.environ.get('GITHUB_RUN_ATTEMPT') == '1'
            and os.environ.get('GITHUB_WORKFLOW_REF') ==
            'Ejupi-Labs/kareero-harness/.github/workflows/check.yml@refs/heads/' + BRANCH
            and os.environ.get('GITHUB_WORKFLOW_SHA') == head == os.environ.get('WORD_FILE_VERIFIER_REVISION')
            and re.fullmatch('[a-f0-9]{40}', head) and head == git(REPO, 'rev-parse', 'HEAD')
            and git(REPO, 'status', '--porcelain', '--ignored') == '')
    for revision, tree, _ in SUBJECTS.values():
        require(git(REPO, 'rev-parse', revision + '^{tree}') == tree)
        git(REPO, 'merge-base', '--is-ancestor', revision, head)
    require(git(REPO, 'rev-parse', 'refs/remotes/origin/main') == MAIN)
    require(git(REPO, 'rev-parse', 'refs/remotes/origin/recover-wording-when-the-saved-cv-changes')
            == SUBJECTS['campaign'][0])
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


def build(root, product):
    revision, tree, inventory = SUBJECTS[product]
    subject = root / 'subject'
    git(REPO, 'worktree', 'add', '--detach', '--quiet', str(subject), revision)
    try:
        require(git(subject, 'log', '-1', '--format=%H %T') == revision + ' ' + tree)
        require(not git(subject, 'status', '--porcelain', '--ignored'))
        checked_file(subject / 'package-lock.json', LOCK)
        command(('npm', 'ci', '--no-fund', '--no-audit'), subject, 180)
        command(('npm', 'run', 'build'), subject, 120)
        require(not git(subject, 'status', '--porcelain'))
        checked_file(subject / 'package-lock.json', LOCK)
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
            raise Stopped(receipt.viewer_stop(result, error.returncode)) from None
        raise Stopped(LIMITS.get(error.returncode, 'retirement')) from None
    require(retired())
    return receipt.read_case(result, *args)


def verify_run(product, size, method, folder, revision):
    require(product in SUBJECTS and size in JOBS and method in METHODS)
    app = folder / 'renderer'
    source, tree, inventory = SUBJECTS[product]
    check_app(app, inventory)
    outcome = {}
    files = {}
    versions = None
    for reply in REPLIES:
        args = product, size, method, reply
        with tempfile.TemporaryDirectory(dir=folder) as case:
            try:
                report, clean = run_private(Path(case), app, args)
            except Stopped as error:
                raise Stopped(method + '-' + reply + '-' + str(error)) from None
            require(tuple(report.get(key) for key in ('product', 'size', 'method', 'reply')) == args)
            require(clean.keys() == receipt.files_for(reply) - {'status', 'result.json'})
            require(receipt.valid_bridge(report.get('bridge'), reply))
            require(report.get('outcome') == receipt.visit.OUTCOMES[reply])
            if reply == 'agent':
                producer = outcome[method + '-direct']
                require(producer['outcome'] == 'save-unknown' and
                        producer['bridge']['identity'] == report['bridge']['identity'])
            if versions is None:
                versions = report['versions']
            require(report['versions'] == versions)
            name = method + '-' + reply
            outcome[name] = report
            for key, data in clean.items():
                target = name + '-' + key
                require(target not in files)
                files[target] = data
            check_app(app, inventory)
            if reply == 'direct':
                require(len(files) == 4 and tuple(outcome) == (method + '-direct',))
                direct = {
                    'schema': 'word-file-direct-only-v1', 'complete': False, 'phase': 'direct',
                    'outcome': 'save-unknown', 'subject': source, 'tree': tree, 'verifier': revision,
                    'product': product, 'method': method, 'size': size, 'renderer': inventory,
                    'lock': LOCK, 'visits': outcome,
                    'frames': {key: sha256(value).hexdigest() for key, value in files.items()},
                }
                encoded = (json.dumps(direct, sort_keys=True, separators=(',', ':')) + '\n').encode('ascii')
                publish(folder / 'verified-direct', {**files, 'report.json': encoded})
    proof = {
        'schema': 'word-file-return-input-v1', 'subject': source, 'tree': tree, 'verifier': revision,
        'product': product, 'method': method,
        'size': size, 'renderer': inventory, 'lock': LOCK, 'visits': outcome,
        'frames': {name: sha256(data).hexdigest() for name, data in files.items()},
    }
    require(len(files) == 8 and tuple(outcome) == tuple(method + '-' + reply for reply in REPLIES))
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
            print('Pinned input identities verified')
            return 0
        require(len(args) == 3 and args[0] in SUBJECTS and args[1] in JOBS and args[2] in METHODS)
        destination = REPO / 'checked-frames'
        require(not destination.exists() and not destination.is_symlink())
        stage = 'renderer'
        partial = REPO / 'checked-direct-only'
        require(not partial.exists() and not partial.is_symlink())
        with tempfile.TemporaryDirectory(dir=REPO.parent) as work:
            folder = Path(work)
            build(folder, args[0])
            require(identity() == revision)
            stage = 'window'
            try:
                files = verify_run(*args, folder, revision)
            except (Stopped, OSError, KeyError, ValueError, UnicodeError, subprocess.SubprocessError):
                producer = folder / 'verified-direct'
                if producer.is_dir() and not producer.is_symlink():
                    require(identity() == revision)
                    require(not partial.exists() and not partial.is_symlink())
                    producer.rename(partial)
                raise
        stage = 'export'
        require(identity() == revision)
        publish(destination, files)
        print('Both isolated Word file visits verified for ' + args[2] + ' input')
        return 0
    except Stopped as error:
        stage = str(error) if stage == 'window' else stage
    except (OSError, KeyError, ValueError, UnicodeError, subprocess.SubprocessError):
        pass
    print('Word file check stopped at ' + stage)
    return 1


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
