#!/usr/bin/env python3
"""Follow the focused wording control through one installed order save and cold reopening."""

import argparse
import installed_order_evidence as evidence
import hashlib
import json
import os
from pathlib import Path
import stat
import sys
import time

from installed_desktop_package import (
    APPLICATION, MAX_MEMBER, MAX_OUTPUT, CheckFailure, account_preflight, archive_identity,
    bounded_bytes, exact_hex, file_identity, install_package, private_object, read_json,
    read_private_result, registered_home, require, sha, write_private_result,
)
from installed_desktop_resources import RESOURCE_FAILURES, ResourceFailure, observe_resources
from installed_sourced_cv_phases import DIRECT_STEPS, REOPEN_STEPS, FAILURES as WINDOW_FAILURES
from installed_sourced_cv_producer import PRODUCER_FAILURES, ProducerFailure, image_digest, produce
from installed_sourced_cv_records import RECORD_FAILURES, RecordsFailure, read_seed, read_direct, read_cold


SCHEMA = 'installed-order-check-v1'
PIN_LENGTHS = {'workflowRevision': 40, 'workflowTree': 40, 'sourceRevision': 40, 'tree': 40, 'archiveSha256': 64, 'desktopSha256': 64,
               'receiverSha256': 64, 'producerSha256': 64, 'driverSha256': 64, 'fixtureSha256': 64}
SOURCES = (
    'installed_desktop_package.py', 'installed_desktop_resources.py', 'installed_desktop_window.py',
    'installed_sourced_cv_check.py', 'installed_sourced_cv_phases.py', 'installed_sourced_cv_producer.py',
    'installed_sourced_cv_records.py', 'installed_sourced_cv_window.py',
    'installed_order_evidence.py', 'installed_order_focus.py', 'installed_order_frames.py',
    'linux_installed.py', 'linux_package_smoke.py', 'run_installed_sourced_cv.sh',
)
FIXTURES = ('src-tauri/src/campaign/draft_order_fixture.rs', 'src-tauri/src/campaign_materials/draft_order_tests.rs')
DESKTOP = {'width': 960, 'height': 480}
STEPS = (
    'ordinary-account', 'installed-package', 'empty-workspace', 'producer-retired', 'seed-verified',
    'direct-window', *DIRECT_STEPS, 'frames-verified', 'direct-window-closed', 'direct-records-verified',
    'cold-window', *REOPEN_STEPS, 'cold-window-closed', 'cold-records-unchanged',
    'installed-identities-verified', 'scope-retired',
)
DIGESTS = {'frames-verified': 'focusSha256', 'seed-verified': 'seedSha256', 'direct-records-verified': 'directSha256',
           'cold-records-unchanged': 'coldSha256'}
FAILURES = WINDOW_FAILURES | PRODUCER_FAILURES | RECORD_FAILURES | RESOURCE_FAILURES | {
    'account-preflight', 'package-verification', 'occupied-workspace', 'unexpected-failure',
    'session-start', 'window-start', 'window-identity', 'accessibility-unavailable', 'control-unavailable',
    'native-state', 'window-close', 'scope-retirement', 'driver-verification', 'sourced-cv-drift',
}


def input_digest(directory, names, *, staged=False):
    digest = hashlib.sha256()
    for name in names:
        path = directory / name
        if staged:
            info = path.lstat()
            require(info.st_uid == 0 and stat.S_IMODE(info.st_mode) == 0o440, 'driver-verification')
        digest.update(name.encode('ascii') + b'\0')
        digest.update(hashlib.sha256(bounded_bytes(path, 2 * 1024 * 1024)).digest())
    return digest.hexdigest()


def new_receipt(pins, scale):
    return {'schema': SCHEMA, 'platform': 'linux-x86_64', 'package': dict(pins),
            'outcome': 'INCOMPLETE', 'reason': 'unexpected-failure', 'observations': [], 'viewports': [],
            'scale': scale, **dict.fromkeys(DIGESTS.values())}


def checked_result(data, pins, status, scale):
    if (type(status) is not int or status != 0 or not isinstance(data, dict)
            or set(data) != set(new_receipt(pins, scale)) or data['schema'] != SCHEMA
            or data['platform'] != 'linux-x86_64' or set(pins) != set(PIN_LENGTHS)
            or not all(exact_hex(pins[k], length) for k, length in PIN_LENGTHS.items())
            or type(scale) is not int or scale not in (1, 2)
            or type(data['scale']) is not int or data['scale'] != scale
            or data['package'] != pins):
        return None
    steps, views = data['observations'], data['viewports']
    if (not isinstance(steps, list) or steps != list(STEPS[:len(steps)]) or not isinstance(views, list)
            or len(views) != sum(name in steps for name in ('direct-window', 'cold-window'))
            or any(view != DESKTOP or any(type(n) is not int for n in view.values()) for view in views)):
        return None
    for name, key in DIGESTS.items():
        if not (exact_hex(data[key], 64) if name in steps else data[key] is None):
            return None
    if data['directSha256'] and data['directSha256'] == data['seedSha256']:
        return None
    if data['coldSha256'] and data['coldSha256'] != data['directSha256']:
        return None
    if data['outcome'] == 'PASS':
        return data if steps == list(STEPS) and data['reason'] == 'complete' else None
    if (data['outcome'] == 'INCOMPLETE' and len(steps) < len(STEPS)
            and isinstance(data['reason'], str) and data['reason'] in FAILURES):
        return data
    return None


def current_grant(seed, minimum=1):
    require(seed.receipt['validUntil'] > time.time() + minimum, 'sourced-cv-grant')


def desktop_preferences(scale):
    from installed_desktop_window import input_command
    for key, value in (('color-scheme', 'prefer-light'), ('text-scaling-factor', f'{scale}.0')):
        fixed = ('org.gnome.desktop.interface', key)
        input_command('gsettings', 'set', *fixed, value, reason='session-start')
        observed = input_command('gsettings', 'get', *fixed, reason='session-start').strip()
        require(observed == (repr(value) if key == 'color-scheme' else value), 'session-start')


def size_client(window):
    from installed_desktop_window import input_command
    window.active()
    input_command('xdotool', 'windowsize', '--sync', window.window, '960', '480', reason='window-identity')
    deadline = time.monotonic() + 4
    while time.monotonic() < deadline:
        window.active()
        x, y, width, height = window.client()
        if (width, height) == (960, 480) and 0 <= x <= 320 and 0 <= y <= 320:
            time.sleep(0.1)
            if window.client() == (x, y, width, height):
                window.viewport = {'width': width, 'height': height}
                return
        time.sleep(0.05)
    raise CheckFailure('window-identity')


def installed_identity(launcher, receiver, archive, producer, pins):
    image = launcher.resolve(strict=True)
    require(receiver.resolve(strict=True) == receiver
            and sha(bounded_bytes(image, MAX_MEMBER)) == pins['desktopSha256']
            and sha(bounded_bytes(receiver, MAX_MEMBER)) == pins['receiverSha256']
            and archive_identity(archive)['sha256'] == pins['archiveSha256']
            and image_digest(producer, staged=True) == pins['producerSha256'], 'package-verification')
    return tuple(file_identity(path.lstat()) for path in (launcher, image, receiver, archive, producer))


def prove_route(args, pins, receipt):
    from installed_desktop_window import Desktop
    from installed_order_focus import Sampler
    from installed_sourced_cv_window import prepare, reopen

    steps = receipt['observations']

    def mark(name, *, view=None, **values):
        sample()
        require(STEPS[len(steps)] == name)
        if view is not None:
            require(view == DESKTOP, 'window-identity')
            receipt['viewports'].append(dict(view))
        receipt.update(values)
        steps.append(name)

    home = account_preflight()
    stage = home.parent
    producer = stage / 'seed-producer'
    require(Path(__file__).resolve() == stage / 'installed_sourced_cv_check.py'
            and args.archive.parent == stage and args.package_receipt == stage / 'package.json'
            and not any(name.startswith('KAREERO_') for name in os.environ), 'account-preflight')
    with observe_resources() as sample:
        require(input_digest(stage, SOURCES, staged=True) == pins['driverSha256'], 'driver-verification')
        mark('ordinary-account')
        launcher, receiver = install_package(args, home, pins)
        original = installed_identity(launcher, receiver, args.archive, producer, pins)
        mark('installed-package')
        root = Path(os.environ['XDG_DATA_HOME']) / APPLICATION
        config = Path(os.environ['XDG_CONFIG_HOME']) / APPLICATION
        require(not os.path.lexists(root) and not os.path.lexists(config), 'occupied-workspace')
        root.mkdir(mode=0o700)
        private_object(root, True)
        mark('empty-workspace')
        raw = produce(producer, pins['producerSha256'], root)
        mark('producer-retired')
        seed = read_seed(root, raw)
        mark('seed-verified', seedSha256=seed.digest)
        desktop_preferences(args.scale)
        sampler = Sampler(root, seed, home / 'order-focus', args.scale)
        with Desktop(launcher, pins['desktopSha256'], sample) as desktop:
            current_grant(seed, 386)
            with desktop.launch() as first:
                size_client(first)
                mark('direct-window', view=first.viewport)
                prepare(first, seed, mark, sampler)
                mark('frames-verified', focusSha256=evidence.bind(home, sampler, args.scale))
                current_grant(seed)
                first.close()
            mark('direct-window-closed')
            direct = read_direct(root, seed)
            require(direct.digest != seed.digest, 'sourced-cv-drift')
            mark('direct-records-verified', directSha256=direct.digest)
            current_grant(seed, 172)
            with desktop.launch() as second:
                require(len(desktop.past_processes) == 2, 'window-identity')
                size_client(second)
                mark('cold-window', view=second.viewport)
                reopen(second, seed, mark)
                current_grant(seed)
                second.close()
            mark('cold-window-closed')
        digest = read_cold(root, direct)
        require(digest == direct.digest, 'sourced-cv-drift')
        mark('cold-records-unchanged', coldSha256=digest)
        require(installed_identity(launcher, receiver, args.archive, producer, pins) == original,
                'package-verification')
        require(input_digest(stage, SOURCES, staged=True) == pins['driverSha256'], 'driver-verification')
        mark('installed-identities-verified')
    # The summary also requires a zero exit from the independent service and
    # account cleanup. No interactive check is accepted on its own.
    steps.append('scope-retired')
    receipt.update(outcome='PASS', reason='complete')


def compare(directory, pins):
    from installed_order_focus import compare_scales

    require({p.name for p in directory.iterdir()} == {'regular', 'doubled'})
    reports = []
    for scale, name in enumerate(('regular', 'doubled'), 1):
        destination = directory / name
        private_object(destination, True)
        require({p.name for p in destination.iterdir()} == {evidence.REPORT, 'receipt.json', 'order-focus'})
        raw = evidence.get(destination / 'receipt.json', MAX_OUTPUT)
        receipt = checked_result(read_json(raw), pins, 0, scale)
        require(receipt is not None and receipt['outcome'] == 'PASS' and evidence.encode(receipt) == raw)
        reports.append(evidence.inspect(destination, receipt))
    compare_scales(*reports)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in PIN_LENGTHS:
        parser.add_argument('--' + name, required=True)
    parser.add_argument('--scale', type=int, choices=(1, 2), required=True)
    sub = parser.add_subparsers(dest='action', required=True)
    run = sub.add_parser('run')
    run.add_argument('archive', type=Path)
    run.add_argument('package_receipt', type=Path)
    sub.add_parser('recover')
    report = sub.add_parser('summarize')
    report.add_argument('result', type=Path)
    report.add_argument('status', type=int)
    report.add_argument('output', type=Path)
    pair = sub.add_parser('compare')
    pair.add_argument('directory', type=Path)
    args = parser.parse_args()
    pins = {name: getattr(args, name) for name in PIN_LENGTHS}
    if not all(exact_hex(pins[name], length) for name, length in PIN_LENGTHS.items()):
        return 2
    from installed_order_focus import FAILURES as FOCUS_FAILURES
    FAILURES.update(FOCUS_FAILURES)
    if args.action == 'compare':
        try:
            compare(args.directory, pins)
        except Exception:
            print('Unable to verify two independent text scales')
            return 1
        return 0
    if args.action == 'summarize':
        result = None
        try:
            require(args.status == 0)
            result = evidence.unpack(bounded_bytes(args.result, evidence.TRANSFER_LIMIT), args.output,
                                     lambda value: checked_result(value, pins, args.status, args.scale))
        except (ValueError, KeyError, TypeError, OSError, AssertionError, RuntimeError, CheckFailure):
            pass
        print(json.dumps(result or {'outcome': 'INCOMPLETE', 'reason': 'carrier-incomplete'}, sort_keys=True))
        return 0 if result is not None and result['outcome'] == 'PASS' else 1
    if args.action == 'recover':
        try:
            home = registered_home()
            result = checked_result(read_private_result(home), pins, 0, args.scale)
            require(result is not None)
            sys.stdout.buffer.write(evidence.transfer(home, result))
            return 0
        except Exception:
            return 2
    receipt = new_receipt(pins, args.scale)
    try:
        prove_route(args, pins, receipt)
    except (CheckFailure, ResourceFailure, ProducerFailure, RecordsFailure) as failed:
        if isinstance(failed.reason, str) and failed.reason in FAILURES:
            receipt['reason'] = failed.reason
    except Exception:
        receipt['reason'] = 'unexpected-failure'
    try:
        require(checked_result(receipt, pins, 0, args.scale) is not None)
        write_private_result(registered_home(), receipt)
    except Exception:
        return 2
    return 0


if __name__ == '__main__':
    sys.exit(main())
