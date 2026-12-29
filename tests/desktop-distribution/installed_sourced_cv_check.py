#!/usr/bin/env python3
"""Compare the saved wording in Direct with the reordered CV in a fresh Agent session."""

import argparse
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
from installed_sourced_cv_records import RECORD_FAILURES, RecordsFailure, read_seed, read_direct, read_agent


SCHEMA = 'installed-sourced-cv-v1'
PIN_LENGTHS = {'sourceRevision': 40, 'tree': 40, 'archiveSha256': 64, 'desktopSha256': 64,
               'receiverSha256': 64, 'producerSha256': 64, 'driverSha256': 64, 'fixtureSha256': 64}
SOURCES = (
    'installed_desktop_package.py', 'installed_desktop_resources.py', 'installed_desktop_window.py',
    'installed_sourced_cv_check.py', 'installed_sourced_cv_phases.py', 'installed_sourced_cv_producer.py',
    'installed_sourced_cv_records.py', 'installed_sourced_cv_window.py',
    'linux_installed.py', 'linux_package_smoke.py', 'run_installed_sourced_cv.sh',
    'installed_form_reader.py', 'installed_packet_question.py', 'installed_webkit_bridge.py',
)
FIXTURES = ('src-tauri/src/campaign/draft_order_fixture.rs', 'src-tauri/src/campaign_materials/draft_order_tests.rs')
DESKTOP = {'width': 960, 'height': 700}
STEPS = (
    'ordinary-account', 'installed-package', 'empty-workspace', 'producer-retired', 'seed-verified',
    'direct-window', *DIRECT_STEPS, 'direct-window-closed', 'direct-records-verified',
    'agent-window', *REOPEN_STEPS, 'agent-window-closed', 'agent-records-unchanged',
    'installed-identities-verified', 'scope-retired',
)
DIGESTS = {'seed-verified': 'seedSha256', 'direct-records-verified': 'directSha256',
           'agent-records-unchanged': 'agentSha256'}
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


def new_receipt(pins):
    return {'schema': SCHEMA, 'platform': 'linux-x86_64', 'package': dict(pins),
            'outcome': 'INCOMPLETE', 'reason': 'unexpected-failure', 'observations': [], 'viewports': [],
            'pendingObserved': None, **dict.fromkeys(DIGESTS.values())}


def checked_result(data, pins, status):
    if (type(status) is not int or status != 0 or not isinstance(data, dict)
            or set(data) != set(new_receipt(pins)) or data['schema'] != SCHEMA
            or data['platform'] != 'linux-x86_64' or set(pins) != set(PIN_LENGTHS)
            or not all(exact_hex(pins[k], length) for k, length in PIN_LENGTHS.items())
            or data['package'] != pins):
        return None
    steps, views = data['observations'], data['viewports']
    if (not isinstance(steps, list) or steps != list(STEPS[:len(steps)]) or not isinstance(views, list)
            or len(views) != sum(name in steps for name in ('direct-window', 'agent-window'))
            or any(view != DESKTOP or any(type(n) is not int for n in view.values()) for view in views)):
        return None
    for name, key in DIGESTS.items():
        if not (exact_hex(data[key], 64) if name in steps else data[key] is None):
            return None
    if data['directSha256'] and data['directSha256'] == data['seedSha256']:
        return None
    if data['agentSha256'] and data['agentSha256'] != data['directSha256']:
        return None
    pending = data['pendingObserved']
    if not (type(pending) is bool if 'agent-window-closed' in steps else pending is None):
        return None
    if data['outcome'] == 'PASS':
        return data if steps == list(STEPS) and data['reason'] == 'complete' else None
    if (data['outcome'] == 'INCOMPLETE' and len(steps) < len(STEPS)
            and isinstance(data['reason'], str) and data['reason'] in FAILURES):
        return data
    return None


def current_grant(seed, minimum=1):
    require(seed.receipt['validUntil'] > time.time() + minimum, 'sourced-cv-grant')


def desktop_preferences():
    from installed_desktop_window import input_command
    for key, value in (('color-scheme', 'prefer-light'), ('text-scaling-factor', '1.0')):
        fixed = ('org.gnome.desktop.interface', key)
        input_command('gsettings', 'set', *fixed, value, reason='session-start')
        observed = input_command('gsettings', 'get', *fixed, reason='session-start').strip()
        require(observed == (repr(value) if key == 'color-scheme' else value), 'session-start')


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
        desktop_preferences()
        with Desktop(launcher, pins['desktopSha256'], sample) as desktop:
            current_grant(seed, 386)
            with desktop.launch() as first:
                mark('direct-window', view=first.viewport)
                prepare(first, seed.receipt, mark)
                current_grant(seed)
                first.close()
            mark('direct-window-closed')
            direct = read_direct(root, seed)
            require(direct.digest != seed.digest, 'sourced-cv-drift')
            mark('direct-records-verified', directSha256=direct.digest)
            current_grant(seed, 172)
            with desktop.launch() as second:
                require(len(desktop.past_processes) == 2, 'window-identity')
                mark('agent-window', view=second.viewport)
                pending = reopen(second, seed.receipt, direct, mark)
                current_grant(seed)
                second.close()
            mark('agent-window-closed', pendingObserved=pending)
        digest = read_agent(root, direct)
        require(digest == direct.digest, 'sourced-cv-drift')
        mark('agent-records-unchanged', agentSha256=digest)
        require(installed_identity(launcher, receiver, args.archive, producer, pins) == original,
                'package-verification')
        require(input_digest(stage, SOURCES, staged=True) == pins['driverSha256'], 'driver-verification')
        mark('installed-identities-verified')
    # The summary also requires a zero exit from the independent service and
    # account cleanup. No interactive check is accepted on its own.
    steps.append('scope-retired')
    receipt.update(outcome='PASS', reason='complete')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in PIN_LENGTHS:
        parser.add_argument('--' + name, required=True)
    sub = parser.add_subparsers(dest='action', required=True)
    run = sub.add_parser('run')
    run.add_argument('archive', type=Path)
    run.add_argument('package_receipt', type=Path)
    sub.add_parser('recover')
    report = sub.add_parser('summarize')
    report.add_argument('result', type=Path)
    report.add_argument('status', type=int)
    args = parser.parse_args()
    pins = {name: getattr(args, name) for name in PIN_LENGTHS}
    if not all(exact_hex(pins[name], length) for name, length in PIN_LENGTHS.items()):
        return 2
    if args.action == 'summarize':
        result = None
        try:
            result = checked_result(read_json(bounded_bytes(args.result, MAX_OUTPUT)), pins, args.status)
        except (ValueError, KeyError, TypeError, OSError, AssertionError, RuntimeError, CheckFailure):
            pass
        print(json.dumps(result or {'outcome': 'INCOMPLETE', 'reason': 'carrier-incomplete'}, sort_keys=True))
        return 0 if result is not None and result['outcome'] == 'PASS' else 1
    if args.action == 'recover':
        try:
            result = checked_result(read_private_result(registered_home()), pins, 0)
            require(result is not None)
            print(json.dumps(result, sort_keys=True))
            return 0
        except Exception:
            return 2
    receipt = new_receipt(pins)
    try:
        prove_route(args, pins, receipt)
    except (CheckFailure, ResourceFailure, ProducerFailure, RecordsFailure) as failed:
        if isinstance(failed.reason, str) and failed.reason in FAILURES:
            receipt['reason'] = failed.reason
    except Exception:
        receipt['reason'] = 'unexpected-failure'
    try:
        require(checked_result(receipt, pins, 0) is not None)
        write_private_result(registered_home(), receipt)
    except Exception:
        return 2
    return 0


if __name__ == '__main__':
    sys.exit(main())
