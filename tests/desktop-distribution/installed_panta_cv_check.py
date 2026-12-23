#!/usr/bin/env python3
"""Save an edited Word CV from retained Panta and reopen the same earlier file after another draft edit."""

import argparse
import json
import os
from pathlib import Path
import sys

from installed_desktop_package import (
    APPLICATION, MAX_OUTPUT, CheckFailure, account_preflight, bounded_bytes, exact_hex, install_package,
    private_object, read_json, read_private_result, registered_home, require, write_private_result,
)
from installed_desktop_resources import RESOURCE_FAILURES, ResourceFailure, observe_resources
from installed_sourced_cv_check import (
    DESKTOP, FIXTURES, PIN_LENGTHS, SOURCES as CAMPAIGN_SOURCES, current_grant, desktop_preferences,
    input_digest, installed_identity,
)
from installed_panta_cv_phases import PREPARE_STEPS, REOPEN_STEPS, FAILURES as WINDOW_FAILURES
from installed_panta_cv_producer import PRODUCER_FAILURES, ProducerFailure, produce
from installed_panta_cv_records import RECORD_FAILURES, RecordsFailure, read_seed, read_confirmed, read_history


SCHEMA = 'installed-panta-cv-v1'
SOURCES = CAMPAIGN_SOURCES + (
    'installed_panta_cv_check.py', 'installed_panta_cv_producer.py', 'installed_panta_cv_records.py',
    'installed_panta_cv_publications.py', 'installed_panta_cv_window.py', 'installed_panta_cv_history.py',
    'installed_panta_cv_phases.py',
)
WINDOWS = ('agent-prepare-window', 'direct-history-window')
STEPS = (
    'ordinary-account', 'installed-package', 'empty-workspace', 'producer-retired', 'seed-verified',
    'agent-prepare-window', *PREPARE_STEPS, 'agent-prepare-window-closed', 'confirmed-records-verified',
    'direct-history-window', *REOPEN_STEPS, 'direct-history-window-closed', 'history-records-unchanged',
    'installed-identities-verified', 'scope-retired',
)
DIGESTS = {'seed-verified': 'seedSha256', 'confirmed-records-verified': 'confirmedSha256',
           'history-records-unchanged': 'historySha256'}
FAILURES = WINDOW_FAILURES | PRODUCER_FAILURES | RECORD_FAILURES | RESOURCE_FAILURES | {
    'account-preflight', 'package-verification', 'occupied-workspace', 'unexpected-failure', 'sourced-cv-grant',
    'session-start', 'window-start', 'window-identity', 'accessibility-unavailable', 'control-unavailable',
    'native-state', 'window-close', 'scope-retirement', 'driver-verification', 'sourced-cv-drift',
}


def new_receipt(pins):
    return {'schema': SCHEMA, 'platform': 'linux-x86_64', 'package': dict(pins),
            'outcome': 'INCOMPLETE', 'reason': 'unexpected-failure', 'observations': [], 'viewports': [],
            **dict.fromkeys(DIGESTS.values())}


def exact_view(view):
    return type(view) is dict and view == DESKTOP and all(type(value) is int for value in view.values())


def checked_result(data, pins, status):
    if (type(status) is not int or status != 0 or type(data) is not dict or type(pins) is not dict
            or set(data) != set(new_receipt(pins)) or data['schema'] != SCHEMA
            or data['platform'] != 'linux-x86_64' or set(pins) != set(PIN_LENGTHS)
            or not all(exact_hex(pins[key], length) for key, length in PIN_LENGTHS.items())
            or data['package'] != pins):
        return None
    steps, views = data['observations'], data['viewports']
    if (type(steps) is not list or steps != list(STEPS[:len(steps)]) or type(views) is not list
            or len(views) != sum(name in steps for name in WINDOWS) or not all(exact_view(view) for view in views)):
        return None
    for step, key in DIGESTS.items():
        if not (exact_hex(data[key], 64) if step in steps else data[key] is None):
            return None
    if data['confirmedSha256'] and data['confirmedSha256'] == data['seedSha256']:
        return None
    if data['historySha256'] and data['historySha256'] != data['confirmedSha256']:
        return None
    if data['outcome'] == 'PASS':
        return data if steps == list(STEPS) and data['reason'] == 'complete' else None
    if (data['outcome'] == 'INCOMPLETE' and len(steps) < len(STEPS)
            and type(data['reason']) is str and data['reason'] in FAILURES):
        return data
    return None


def prove_route(args, pins, receipt):
    steps = receipt['observations']

    def mark(name, *, view=None, digest=None):
        sample()
        require(len(steps) < len(STEPS) and STEPS[len(steps)] == name)
        require(exact_view(view) if name in WINDOWS else view is None, 'window-identity')
        require(exact_hex(digest, 64) if name in DIGESTS else digest is None)
        if view is not None:
            receipt['viewports'].append(dict(view))
        if digest is not None:
            receipt[DIGESTS[name]] = digest
        steps.append(name)

    home = account_preflight()
    stage = home.parent
    producer = stage / 'seed-producer'
    require(Path(__file__).resolve() == stage / 'installed_panta_cv_check.py'
            and args.archive.parent == stage and args.package_receipt == stage / 'package.json'
            and not any(name.startswith('KAREERO_') for name in os.environ), 'account-preflight')
    with observe_resources() as sample:
        require(input_digest(stage, SOURCES, staged=True) == pins['driverSha256'], 'driver-verification')
        mark('ordinary-account')
        launcher, receiver = install_package(args, home, pins)
        original = installed_identity(launcher, receiver, args.archive, producer, pins)
        try:
            mark('installed-package')
            root = Path(os.environ['XDG_DATA_HOME']) / APPLICATION
            config = Path(os.environ['XDG_CONFIG_HOME']) / APPLICATION
            require(not os.path.lexists(root) and not os.path.lexists(config), 'occupied-workspace')
            root.mkdir(mode=0o700)
            private_object(root, True)
            mark('empty-workspace')
            raw = produce(producer, pins['producerSha256'], root)
            mark('producer-retired')
            # This independent reader reopens the seven closed private stores, rechecks
            # both retained Panta authorities, and refuses any prior CV write or file.
            seed = read_seed(root, raw)
            mark('seed-verified', digest=seed.digest)

            from installed_desktop_window import Desktop
            from installed_panta_cv_window import prepare, reopen

            desktop_preferences()
            with Desktop(launcher, pins['desktopSha256'], sample) as desktop:
                current_grant(seed, 386)
                with desktop.launch() as first:
                    mark('agent-prepare-window', view=first.viewport)
                    file_version, file_bytes = prepare(first, seed.receipt, mark)
                    current_grant(seed)
                    first.close()
                mark('agent-prepare-window-closed')
                confirmed = read_confirmed(root, seed, file_version, file_bytes)
                require(confirmed.digest != seed.digest, 'sourced-cv-drift')
                mark('confirmed-records-verified', digest=confirmed.digest)
                current_grant(seed, 172)
                with desktop.launch() as second:
                    require(len(desktop.past_processes) == 2, 'window-identity')
                    mark('direct-history-window', view=second.viewport)
                    reopen(second, seed.receipt, confirmed, mark)
                    current_grant(seed)
                    second.close()
                mark('direct-history-window-closed')
            digest = read_history(root, confirmed)
            require(digest == confirmed.digest, 'sourced-cv-drift')
            mark('history-records-unchanged', digest=digest)
        finally:
            # Recheck the measured launch, receiver, source archive, native producer
            # and staged driver even if the UI or a cold check refuses the journey.
            require(installed_identity(launcher, receiver, args.archive, producer, pins) == original,
                    'package-verification')
            require(input_digest(stage, SOURCES, staged=True) == pins['driverSha256'], 'driver-verification')
        mark('installed-identities-verified')
    # The independent carrier must still positively retire the service and its
    # disposable account before this bounded result can be accepted.
    require(len(steps) < len(STEPS) and STEPS[len(steps)] == 'scope-retired')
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
        if type(failed.reason) is str and failed.reason in FAILURES:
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
