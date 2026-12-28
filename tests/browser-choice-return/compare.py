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
SUBJECTS = {
    'original': ('1e1c0283c384a00a813aca289fb4168a376cd324', '6363ddf0d722a6a7175f5ceda8b26fda1deaf633', {
        'assets/index-BQgV2_dc.css': 'a38363430c7e78a7e875b52334f238c9389db8126279536e30e42384951ff1d5',
        'assets/index-CX8JyXa6.js': '688d877bfa245d8a0c7369f8b624deeaecd1cd1919ba7d668bfc46c4322aece5',
        'assets/kareero-mark-B3JJ36A4.png': '7993ea922d81d30207e4cabc1f02d8937a5308b2165f12fc4fbed5b737f56633',
        'assets/vortex-TZ2F-ThR.png': 'ba8861e982324c7c5d2bde8c4a10d7dee36da909b778016f1b29cf69008ce02d',
        'assets/vortex-static-CXf2UleK.png': 'ee9d35ab4f01d9f27343c6e225657431e66125d1dd1b48540f354246dddcba20',
        'index.html': '2168824c2aad19225b30fce6286fbeba7500bcc8f8d74e17aa4e3fdd3d7a662e',
    }),
    'changed': ('16b0799b8f3df094d38d64bc4377297421a1d770', 'f17882639d37baf1ff246930edad780f8cb619be', {
        'assets/index-BWu8hfDt.js': 'c817503fb994517cf3be1b9fef2abfe12c750f3e3c671f3b56b2011d52387fac',
        'assets/index-DoDaC9Qc.css': 'bc8059892b53c3a9733d2a6dc350afecbb0d8757daa7afbc9f2638c9c49292f7',
        'assets/kareero-mark-B3JJ36A4.png': '7993ea922d81d30207e4cabc1f02d8937a5308b2165f12fc4fbed5b737f56633',
        'assets/vortex-TZ2F-ThR.png': 'ba8861e982324c7c5d2bde8c4a10d7dee36da909b778016f1b29cf69008ce02d',
        'assets/vortex-static-CXf2UleK.png': 'ee9d35ab4f01d9f27343c6e225657431e66125d1dd1b48540f354246dddcba20',
        'index.html': '3288506bbef66b25486955f51035ca775217178b95de5ea594a627dde5644278',
    }),
}
LOCK = '32228a5f0997d72b23543b94922e51f639bc07ab99fa3fa5d302a0d4f2447c3c'
BRANCH = 'inspect-the-selected-agent-paragraph-at-the-open-button'
JOBS = ('regular', 'compact')
METHODS = ('keyboard', 'pointer')
REPLIES = ('changed', 'same')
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
            and os.environ.get('GITHUB_WORKFLOW_SHA') == head == os.environ.get('CHOICE_VERIFIER_REVISION')
            and re.fullmatch('[a-f0-9]{40}', head) and head == git(REPO, 'rev-parse', 'HEAD')
            and git(REPO, 'status', '--porcelain', '--ignored') == '')
    for revision, tree, _ in SUBJECTS.values():
        require(git(REPO, 'rev-parse', revision + '^{tree}') == tree)
        git(REPO, 'merge-base', '--is-ancestor', revision, head)
    require(git(REPO, 'rev-parse', 'refs/remotes/origin/main') == SUBJECTS['original'][0])
    require(git(REPO, 'rev-parse', 'refs/remotes/origin/feature/keep-the-chosen-application-through-settings')
            == SUBJECTS['changed'][0])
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
            require(clean.keys() == receipt.files_for(product) - {'status', 'result.json'})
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
    proof = {
        'schema': 'settings-return-input-v2', 'subject': source, 'tree': tree, 'verifier': revision,
        'product': product, 'method': method,
        'size': size, 'renderer': inventory, 'lock': LOCK, 'visits': outcome,
        'frames': {name: sha256(data).hexdigest() for name, data in files.items()},
    }
    expected_frames = 20 if product == 'changed' else 16
    require(len(files) == expected_frames and tuple(outcome) == tuple(method + '-' + reply for reply in REPLIES))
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
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            build(folder, args[0])
            require(identity() == revision)
            stage = 'window'
            files = verify_run(*args, folder, revision)
        stage = 'export'
        require(identity() == revision)
        publish(destination, files)
        print('Both isolated Settings replies verified for ' + args[2] + ' input')
        return 0
    except Stopped as error:
        stage = str(error) if stage == 'window' else stage
    except (OSError, KeyError, ValueError, UnicodeError, subprocess.SubprocessError):
        pass
    print('Settings check stopped at ' + stage)
    return 1


if __name__ == '__main__':
    sys.exit(main(sys.argv[1:]))
