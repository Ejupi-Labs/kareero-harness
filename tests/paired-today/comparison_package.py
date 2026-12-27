"""Build and prove the original Linux package under a separate comparison dispatch."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import stat
import subprocess
import sys
import types

PRODUCT_REVISION = '9ad59a9a8096bb68375f125e82878dae915fe491'
PRODUCT_TREE = 'd0bb0b4aaec9c61c6e50145b980a37d948da3a80'
BRANCH = 'feature/follow-the-original-browser-disclosure-in-the-selected-goal'
LOCAL_BRANCH = 'feature/read-the-installed-browser-item-under-its-original-goal'
REPOSITORY = 'Ejupi-Labs/kareero-harness'
SHA = re.compile(r'[a-f0-9]{40}')
MAX_ARCHIVE = 1024 * 1024 * 1024


class PackageFailure(Exception):
    """Fixed package qualification failure."""


def need(condition, reason):
    if not condition:
        raise PackageFailure(reason)


def command(arguments, *, cwd=None, env=None, timeout=60):
    return subprocess.run(arguments, cwd=cwd, env=env, stdin=subprocess.DEVNULL,
                          capture_output=True, check=True, timeout=timeout).stdout


def git(root, *arguments):
    env = {key: value for key, value in os.environ.items() if not key.startswith('GIT_')}
    env.update(GIT_NO_REPLACE_OBJECTS='1', GIT_NO_LAZY_FETCH='1', GIT_CONFIG_NOSYSTEM='1',
               GIT_CONFIG_GLOBAL=os.devnull, GIT_OPTIONAL_LOCKS='0')
    return command(['git', '--no-replace-objects', '-c', 'core.fsmonitor=false', '-c', 'core.untrackedCache=false',
                    '-C', root, *arguments], env=env)


def checkout(path):
    need(git(path, 'rev-parse', '--show-toplevel').decode().strip() == str(path), 'checkout')
    need(not git(path, 'status', '--porcelain', '--untracked-files=all'), 'dirty-checkout')
    need(all(row.startswith(b'H ') for row in git(path, 'ls-files', '-v').splitlines()), 'checkout-flags')
    revision = git(path, 'rev-parse', 'HEAD').decode().strip()
    tree = git(path, 'rev-parse', 'HEAD^{tree}').decode().strip()
    need(SHA.fullmatch(revision) and SHA.fullmatch(tree), 'checkout-identity')
    return revision, tree


def regular(path, size_limit):
    info = path.lstat()
    need(stat.S_ISREG(info.st_mode) and info.st_nlink == 1 and 0 < info.st_size <= size_limit, 'file')
    return info


def archive_identity(path):
    before = regular(path, MAX_ARCHIVE)
    digest = hashlib.sha256()
    count = 0
    fd = os.open(path, os.O_RDONLY | os.O_NONBLOCK | os.O_NOFOLLOW)
    with os.fdopen(fd, 'rb') as source:
        need(os.fstat(source.fileno()) == before, 'archive-identity')
        for block in iter(lambda: source.read(1024 * 1024), b''):
            count += len(block)
            need(count <= before.st_size, 'archive-identity')
            digest.update(block)
        current = os.fstat(source.fileno())
    # Access time is allowed to change when the archive is checked.
    stamp = lambda info: (info.st_dev, info.st_ino, info.st_nlink, info.st_size, info.st_mtime_ns, info.st_ctime_ns)
    need(count == before.st_size and stamp(before) == stamp(current) == stamp(path.lstat()), 'archive-identity')
    return {'bytes': count, 'sha256': digest.hexdigest()}


def load_original(product, name, relative):
    path = product / relative
    need(path.resolve() == path, 'original-module')
    regular(path, 512 * 1024)
    raw = path.read_bytes()
    need(raw == git(product, 'show', PRODUCT_REVISION + ':' + relative), 'original-module')
    module = types.ModuleType(name)
    module.__file__ = str(path)
    sys.modules[name] = module
    exec(compile(raw, path, 'exec'), module.__dict__)
    return module


def load_smoke(product):
    need(sys.platform == 'linux' and platform.machine() == 'x86_64', 'native-platform')
    rust = command(['rustc', '-vV']).decode().splitlines()
    node = command(['node', '--version']).decode().strip()
    need(rust and rust[0].startswith('rustc 1.96.0 ') and 'host: x86_64-unknown-linux-gnu' in rust
         and node == 'v24.18.1', 'toolchain')
    base = 'tests/desktop-distribution/'
    load_original(product, 'linux_installed', base + 'linux_installed.py')
    return load_original(product, '_paired_original_smoke', base + 'linux_package_smoke.py')


def build_archive(product, output):
    command([sys.executable, '-IB', product / 'tools/distribution/package_unix.py',
             '--product', product, '--output', output], cwd=product, timeout=2400)


def publish(path, payload):
    raw = (json.dumps(payload, sort_keys=True, separators=(',', ':'), allow_nan=False) + '\n').encode()
    need(len(raw) <= 64 * 1024, 'receipt-size')
    with path.open('xb') as receipt:
        receipt.write(raw)
    return raw


def run_comparison(product, output, comparison, *, local=False):
    try:
        return prove_comparison(product, output, comparison, local=local)
    except PackageFailure:
        raise
    except Exception:
        raise PackageFailure('verification') from None


def prove_comparison(product, output, comparison, *, local=False):
    need(type(local) is bool, 'comparison-route')
    branch = LOCAL_BRANCH if local else BRANCH
    cwd = Path.cwd()
    need(all(path.is_absolute() and path.resolve(strict=True) == path and path.is_dir()
             for path in (product, output, comparison)), 'checkout-path')
    need(product != comparison and not output.is_relative_to(product) and not output.is_relative_to(comparison)
         and not any(output.iterdir()), 'output')
    workflow = os.environ.get('GITHUB_SHA', '')
    need(os.environ.get('GITHUB_EVENT_NAME') == 'workflow_dispatch'
         and os.environ.get('GITHUB_REPOSITORY') == REPOSITORY
         and os.environ.get('GITHUB_REF') == 'refs/heads/' + branch
         and os.environ.get('GITHUB_RUN_ATTEMPT') == '1'
         and SHA.fullmatch(workflow) and workflow != PRODUCT_REVISION, 'dispatch')
    event = Path(os.environ['GITHUB_EVENT_PATH'])
    regular(event, 128 * 1024)
    event_raw = event.read_bytes()
    need(json.loads(event_raw)['ref'] in (branch, 'refs/heads/' + branch), 'dispatch')
    product_pin = (PRODUCT_REVISION, PRODUCT_TREE)
    comparison_pin = checkout(comparison)
    need(comparison_pin[0] == workflow and checkout(product) == product_pin, 'source-identity')
    smoke = load_smoke(product)
    original_provenance = smoke.provenance

    def comparison_provenance(root, revision):
        need(root == product and revision == PRODUCT_REVISION and checkout(comparison) == comparison_pin
             and checkout(product) == product_pin and event.read_bytes() == event_raw, 'source-identity')
        tree, blobs = smoke.source_identity(product, revision)
        need(tree == PRODUCT_TREE, 'product-tree')
        return 'workflow_dispatch', workflow, tree, blobs

    # Only the isolated original smoke module uses this provenance adapter.
    # Its original control execution and archive/install verification remain in use.
    smoke.provenance = comparison_provenance
    try:
        preflight = smoke.run_verification(argparse.Namespace(product=product, revision=PRODUCT_REVISION, archive=None))
        need(preflight == (0, None), 'preflight')
        build_archive(product, output)
        files = list(output.iterdir())
        need(len(files) == 1 and re.fullmatch(r'Kareero-[A-Za-z0-9.+-]+-linux-x86_64-'
                                               + PRODUCT_REVISION[:12] + r'\.tar\.gz', files[0].name), 'archive-output')
        archive = files[0]
        archive_pin = archive_identity(archive)
        status, receipt = smoke.run_verification(argparse.Namespace(product=product, revision=PRODUCT_REVISION, archive=archive))
        need(status == 0 and isinstance(receipt, dict) and receipt.get('schema') == 'current-linux-package-v1'
             and receipt.get('outcome') == 'PASS' and receipt.get('phase') == 'complete'
             and receipt.get('sourceRevision') == PRODUCT_REVISION and receipt.get('tree') == PRODUCT_TREE
             and receipt.get('event') == 'workflow_dispatch' and receipt.get('workflowRevision') == workflow
             and receipt.get('platform') == 'linux-x86_64' and receipt.get('variant') == 'default'
             and receipt.get('archive') == archive_pin, 'smoke-receipt')
        controls = receipt.get('controlRun')
        need(isinstance(controls, dict) and controls.keys() == set(smoke.CONTROL_COUNTS)
             and all(type(value) is int and value == (5 if key == 'testsRun' else 0)
                     for key, value in controls.items())
             and receipt.get('negativeControls') == dict.fromkeys(smoke.CONTROL_NAMES, 'PASS'), 'smoke-controls')
        need(archive_identity(archive) == archive_pin and list(output.iterdir()) == [archive]
             and Path.cwd() == cwd, 'final-identity')
        comparison_provenance(product, PRODUCT_REVISION)
    finally:
        smoke.provenance = original_provenance
    package_raw = publish(output / 'package.json', receipt)
    return publish(output / 'comparison-package.json', {
        'schema': 'paired-today-comparison-package-v1', 'outcome': 'PASS',
        'productRevision': PRODUCT_REVISION, 'productTree': PRODUCT_TREE,
        'comparisonRevision': workflow, 'comparisonTree': comparison_pin[1], 'workflowRevision': workflow,
        'packageSha256': hashlib.sha256(package_raw).hexdigest(), 'archive': archive_pin,
    })


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--product', type=Path, required=True)
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    comparison = Path(__file__).resolve().parents[2]
    try:
        need(Path.cwd() == comparison, 'comparison-working-directory')
        run_comparison(args.product, args.output, comparison)
    except PackageFailure as error:
        print(json.dumps({'outcome': 'FAIL', 'reason': str(error)}, separators=(',', ':')))
        return 1
    print('{"outcome":"PASS"}')
    return 0


if __name__ == '__main__':
    sys.exit(main())
