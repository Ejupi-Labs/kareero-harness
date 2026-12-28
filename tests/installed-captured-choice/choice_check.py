#!/usr/bin/env python3
"""Check one chosen application after three normal installed desktop visits."""

import argparse
from hashlib import sha256
import json
import os
from pathlib import Path
import sys

from choice_inputs import SOURCE, TREE, inventory
from choice_receiver import FAILURES as RECEIVER_FAILURES, FIRST, SECOND, RecordedPair
from choice_records import FAILURES as RECORD_FAILURES, read_original, read_selection, read_final
from choice_stages import COLD_STEPS, FAILURES as PACKET_FAILURES, ORIGINAL_STEPS, REVISION_STEPS, SELECTED_STEPS
import installed_inbox_check as package
from installed_inbox_check import CheckFailure, require
from installed_inbox_receipts import VerificationError


SCHEMA = 'installed-application-choice-v1'
PINS = package.PIN_LENGTHS | {'driverSha256': 64, 'workflowRevision': 40, 'workflowTree': 40}
WINDOWS = ('original-window', 'selection-window', 'cold-window')
DIGESTS = {'original-records': 'originalSha256', 'selected-records': 'selectedSha256',
           'unchanged-records': 'finalSha256'}
STEPS = (
    'ordinary-account', 'installed-package', 'empty-workspace', 'paired-original-receiver',
    'original-window', 'confirmed-fact', 'saved-goals', 'linked-first', 'linked-second', 'saved-assessment',
    *ORIGINAL_STEPS, 'original-closed', 'original-records',
    'selection-window', 'other-goal-empty', 'original-goal', 'original-agent-listing', 'original-assessment',
    *REVISION_STEPS, 'settings-opened', 'same-agent-choice-restored', *SELECTED_STEPS,
    'selection-closed', 'selected-records', 'cold-window', 'cold-other-goal-empty', 'cold-original-goal',
    *COLD_STEPS, 'cold-closed', 'unchanged-records', 'original-package-verified', 'scope-retired',
)
FAILURES = package.DOCUMENT_FAILURES | package.CLOSE_FAILURES | RECEIVER_FAILURES | RECORD_FAILURES | PACKET_FAILURES | {
    'choice-settings-open', 'choice-settings-return', 'choice-record-change', 'driver-verification',
    'choice-window-order', 'choice-identity-changed', 'unexpected-failure',
}


def new_receipt(pins):
    return {'schema': SCHEMA, 'platform': 'linux-x86_64', 'package': dict(pins),
            'outcome': 'INCOMPLETE', 'reason': 'unexpected-failure', 'observations': [], 'viewports': [],
            **dict.fromkeys(DIGESTS.values())}


def exact_pins(pins):
    return (type(pins) is dict and set(pins) == set(PINS) and pins['sourceRevision'] == SOURCE and pins['tree'] == TREE
            and pins['workflowRevision'] != SOURCE and pins['workflowTree'] != TREE
            and all(package.exact_hex(pins[k], length) for k, length in PINS.items()))


def valid_view(view):
    return (type(view) is dict and set(view) == {'width', 'height'} and all(type(n) is int for n in view.values())
            and 600 <= view['width'] <= 1280 and 480 <= view['height'] <= 800)


def checked_result(report, pins, status):
    if (type(status) is not int or status != 0 or not exact_pins(pins) or type(report) is not dict
            or set(report) != set(new_receipt(pins)) or report['schema'] != SCHEMA or report['package'] != pins
            or report['platform'] != 'linux-x86_64'):
        return None
    steps, views = report['observations'], report['viewports']
    if (type(steps) is not list or steps != list(STEPS[:len(steps)]) or type(views) is not list
            or len(views) != sum(phase in steps for phase in WINDOWS) or not all(valid_view(v) for v in views)):
        return None
    for step, field in DIGESTS.items():
        if not (package.exact_hex(report[field], 64) if step in steps else report[field] is None):
            return None
    if report['selectedSha256'] and report['selectedSha256'] == report['originalSha256']:
        return None
    if report['finalSha256'] and report['finalSha256'] != report['selectedSha256']:
        return None
    if (report['outcome'] == 'INCOMPLETE' and len(steps) < len(STEPS)
            and type(report['reason']) is str and report['reason'] in FAILURES):
        return report
    if report['outcome'] == 'PASS' and report['reason'] == 'complete' and steps == list(STEPS):
        return report
    return None


def record(report, phase, *, viewport=None, digest=None):
    observed = report['observations']
    require(len(observed) < len(STEPS) and phase == STEPS[len(observed)], 'choice-window-order')
    require(valid_view(viewport) if phase in WINDOWS else viewport is None, 'window-identity')
    require(package.exact_hex(digest, 64) if phase in DIGESTS else digest is None, 'choice-record-change')
    if phase in WINDOWS:
        report['viewports'].append(dict(viewport))
    if phase in DIGESTS:
        report[DIGESTS[phase]] = digest
    observed.append(phase)


def visits(desktop, receiver, root, mark):
    from installed_capture_window import confirm_fact
    from choice_listing import (
        GOAL, OTHER_GOAL, agent_open, create_goal, deliver_and_link, earlier_goal, later_goal_empty,
        reopen_saved_assessment, save_direct_assessment, select_for_agent,
    )
    from choice_packet import save_original, revise_and_choose, read_selected, read_both
    from choice_settings import settings_return

    with desktop.launch() as window:
        require(len(desktop.past_processes) == 1, 'choice-window-order')
        mark('original-window', viewport=window.viewport)
        confirm_fact(window)
        mark('confirmed-fact')
        create_goal(window, GOAL)
        create_goal(window, OTHER_GOAL)
        mark('saved-goals')
        first = deliver_and_link(window, receiver, FIRST)
        mark('linked-first')
        second = deliver_and_link(window, receiver, SECOND, first)
        checks = receiver.finished(first, second)
        mark('linked-second')
        earlier_goal(window)
        assessment_at = save_direct_assessment(window, first, second)
        mark('saved-assessment')
        first_at = save_original(window, first, second, mark)
        window.close(qualified=True)
    mark('original-closed')
    original = read_original(root, first, second, checks, assessment_at, first_at)
    mark('original-records', digest=original.digest)

    with desktop.launch() as window:
        require(len(desktop.past_processes) == 2, 'choice-window-order')
        mark('selection-window', viewport=window.viewport)
        later_goal_empty(window)
        mark('other-goal-empty')
        earlier_goal(window)
        mark('original-goal')
        agent_open(window)
        select_for_agent(window, first, second)
        mark('original-agent-listing')
        require(reopen_saved_assessment(window, first, second, assessment_at) == assessment_at,
                'agent-assessment-history')
        mark('original-assessment')
        second_at = revise_and_choose(window, first, second, first_at, mark)
        settings_return(window, first, second, mark)
        read_selected(window, first, second, first_at, second_at, mark)
        window.close(qualified=True)
    mark('selection-closed')
    selected = read_selection(root, first, second, checks, original, second_at)
    require(selected.digest != original.digest, 'choice-record-change')
    mark('selected-records', digest=selected.digest)

    with desktop.launch() as window:
        require(len(desktop.past_processes) == 3, 'choice-window-order')
        mark('cold-window', viewport=window.viewport)
        later_goal_empty(window)
        mark('cold-other-goal-empty')
        earlier_goal(window)
        mark('cold-original-goal')
        read_both(window, first, second, first_at, second_at, mark)
        window.close(qualified=True)
    mark('cold-closed')
    require(receiver.finished(first, second) == checks, 'choice-receipt')
    final = read_final(root, first, second, checks, selected)
    require(final.digest == selected.digest, 'choice-record-change')
    mark('unchanged-records', digest=final.digest)


def identity(launcher, host, archive, pins):
    def installed_file(path, digest):
        target = path.resolve(strict=True)
        before = target.lstat()
        require(sha256(package.bounded_bytes(target, package.MAX_MEMBER)).hexdigest() == digest
                and path.resolve(strict=True) == target and os.path.samestat(before, target.lstat()),
                'choice-identity-changed')
        return target, before.st_dev, before.st_ino, before.st_size, before.st_mtime_ns, before.st_ctime_ns

    current = package.archive_identity(archive)
    require(current['sha256'] == pins['archiveSha256'], 'package-verification')
    return (installed_file(launcher, pins['desktopSha256']), installed_file(host, pins['receiverSha256']), current)


def prove(args, pins, report):
    def mark(name, **details):
        record(report, name, **details)

    home = package.account_preflight()
    stage = home.parent
    require(Path(__file__).resolve() == stage / 'choice_check.py' and args.archive.parent == stage
            and args.package_receipt == stage / 'package.json'
            and not any(name.startswith('KAREERO_') for name in os.environ), 'account-preflight')
    require(inventory(stage, staged=True) == pins['driverSha256'], 'driver-verification')
    mark('ordinary-account')
    issued = package.read_json(package.bounded_bytes(args.package_receipt, 256 * 1024))
    require(issued['event'] == 'workflow_dispatch' and issued['workflowRevision'] == pins['workflowRevision']
            and issued['workflowTree'] == pins['workflowTree'], 'package-verification')
    launcher, host = package.install_package(args, home, pins)
    original = identity(launcher, host, args.archive, pins)
    mark('installed-package')
    root = Path(os.environ['XDG_DATA_HOME']) / package.APPLICATION
    config = Path(os.environ['XDG_CONFIG_HOME']) / package.APPLICATION
    require(not os.path.lexists(root) and not os.path.lexists(config), 'occupied-workspace')
    mark('empty-workspace')
    receiver = RecordedPair(host, os.environ)
    require(receiver.data == root, 'native-pairing')
    receiver.pair(pins['receiverSha256'])
    mark('paired-original-receiver')
    try:
        from installed_desktop_window import Desktop
        with Desktop(launcher, pins['desktopSha256']) as desktop:
            visits(desktop, receiver, root, mark)
    finally:
        receiver.verify_pair(pins['receiverSha256'])
        require(identity(launcher, host, args.archive, pins) == original, 'choice-identity-changed')
        require(inventory(stage, staged=True) == pins['driverSha256'], 'driver-verification')
    mark('original-package-verified')
    # The outer carrier must still positively retire the account before this
    # provisional receipt can be summarized with a successful exit status.
    mark('scope-retired')
    report.update(outcome='PASS', reason='complete')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in PINS:
        parser.add_argument('--' + name, required=True)
    actions = parser.add_subparsers(dest='action', required=True)
    run = actions.add_parser('run')
    run.add_argument('archive', type=Path)
    run.add_argument('package_receipt', type=Path)
    actions.add_parser('recover')
    summary = actions.add_parser('summarize')
    summary.add_argument('result', type=Path)
    summary.add_argument('status', type=int)
    args = parser.parse_args()
    pins = {name: getattr(args, name) for name in PINS}
    if not exact_pins(pins):
        return 2
    if args.action == 'summarize':
        result = None
        try:
            candidate = package.read_json(package.bounded_bytes(args.result, package.MAX_OUTPUT))
            result = checked_result(candidate, pins, args.status)
        except Exception:
            pass
        print(json.dumps(result or {'outcome': 'INCOMPLETE', 'reason': 'carrier-incomplete'}, sort_keys=True))
        return 0 if result is not None and result['outcome'] == 'PASS' else 1
    if args.action == 'recover':
        try:
            result = checked_result(package.read_private_result(package.registered_home()), pins, 0)
            require(result is not None)
            print(json.dumps(result, sort_keys=True))
            return 0
        except Exception:
            return 2

    report = new_receipt(pins)
    try:
        prove(args, pins, report)
    except (CheckFailure, VerificationError) as failure:
        name = failure.args[0] if len(failure.args) == 1 else None
        if type(name) is str and name in FAILURES:
            report['reason'] = name
        elif isinstance(failure, VerificationError):
            report['reason'] = 'native-admission'
    except Exception:
        report['reason'] = 'unexpected-failure'
    try:
        require(checked_result(report, pins, 0) is not None)
        package.write_private_result(package.registered_home(), report)
    except Exception:
        return 2
    return 0


if __name__ == '__main__':
    sys.exit(main())
