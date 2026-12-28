"""Verify the same two application files through their receipts and a cold restart."""

import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
import time

import installed_campaign_cv_records as cv
import installed_campaign_cv_visit as campaign
import installed_campaign_cv_window as actor
import installed_cv_workspace as passive
import installed_desktop_resources as resources
import installed_original_files_records as records
import installed_original_files_window as view
import installed_workspace_records as first_records
import installed_workspace_visit as first
import installed_workspace_window as windows
from installed_original_files_check import Pins, checkout, verify_stage
from linux_package_smoke import check, read_json


SCHEMA = 'installed-linux-original-files-v1'
SESSION_SECONDS = campaign.SESSION_SECONDS
STEPS = (*campaign.PHASES[:4], *view.PREPARE_STEPS, 'originals-retired', 'originals-verified',
         *view.REOPEN_STEPS, 'reopened-retired', 'records-unchanged', 'resource-limits')
FAILURES = campaign.REASONS | campaign.INITIAL_TREE_REASONS | view.FAILURES | {
    'originals-window', 'reopened-window', 'originals-projection', 'reopened-projection',
}


class Progress:
    def __init__(self):
        self.phases = []
        self.reason = 'admission'

    def mark(self, phase):
        check(len(self.phases) < len(STEPS) and phase == STEPS[len(self.phases)], 'Unexpected file observation.')
        self.phases.append(phase)


def result(pins, progress, *, passed, outer=False):
    check(tuple(progress.phases) == STEPS[:len(progress.phases)], 'Invalid visit prefix.')
    data = {'schema': SCHEMA, **pins.fields(), 'package': 'cv-inspection-workspace',
            'outcome': 'PASS' if passed else 'INCOMPLETE', 'observations': list(progress.phases)}
    if passed:
        check(tuple(progress.phases) == STEPS, 'Missing installed file observation.')
        if outer:
            data['observations'] = ['passive-installation', 'extraction-removed', *STEPS,
                                    'installation-preserved', 'service-processes-retired']
    else:
        data['reason'] = progress.reason if progress.reason in FAILURES else 'receipt'
    return data


def validate_result(value, pins, code, *, outer=False):
    check(type(value) is dict and type(code) is int and code in (0, 1), 'Wrong file visit result.')
    progress = Progress()
    if code == 0:
        progress.phases = list(STEPS)
    else:
        check(type(value.get('reason')) is str and type(value.get('observations')) is list,
              'Malformed file visit refusal.')
        progress.reason = value['reason']
        for name in value['observations']:
            progress.mark(name)
    check(value == result(pins, progress, passed=code == 0, outer=outer), 'Unconfirmed file visit.')
    return progress


def same_files(observed, pair):
    check(isinstance(pair, tuple) and len(pair) == 2 and tuple(item.kind for item in pair) == ('cv', 'letter')
          and pair[0].version != pair[1].version and pair[0].operation != pair[1].operation
          and observed == tuple(view.Observed(item.operation, item.version, item.filename, item.digest)
                                for item in pair), 'Different saved file.')


def verify_originals(launcher, digest, sample, progress, workspace, inputs, seed, scope, source, sources):
    def session(action, *args):
        view.current(seed['validUntil'])
        return campaign.app_session(launcher, digest, sample, lambda app: action(
            actor.Journey(app, progress.mark), scope, inputs, *args, seed['validUntil']))

    def read_pair():
        sample()
        view.current(seed['validUntil'])
        check(cv.read_inputs(workspace.root) == inputs, 'Confirmed facts changed.')
        return records.read_originals(workspace, inputs, seed, scope, source, sources)

    progress.reason = 'originals-window'
    created = session(view.prepare)
    progress.mark('originals-retired')
    progress.reason = 'file-records'
    preserved = workspace.snapshot()
    pair = read_pair()
    progress.reason = 'originals-projection'
    same_files(created, pair)
    check(workspace.snapshot() == preserved, 'Record verification changed the workspace.')
    progress.mark('originals-verified')
    progress.reason = 'reopened-window'
    returned = session(view.reopen, pair)
    progress.mark('reopened-retired')
    progress.reason = 'cold-records'
    check(read_pair() == pair, 'Reopened evidence changed.')
    progress.reason = 'reopened-projection'
    same_files(returned, pair)
    campaign.changed_files(preserved, workspace.snapshot())
    view.current(seed['validUntil'])
    progress.mark('records-unchanged')


def desktop_visit(archive, receipt, pins, progress):
    home = passive.account_home()
    verify_stage(home, archive, receipt, pins)
    launcher = home / '.local/bin/kareero'
    workspace = cv.Workspace(home)
    with resources.observe_resources() as sample:
        progress.reason = 'birth'
        with first_records.FirstWorkspace(home) as birth:
            observations = windows.visit(launcher, pins.first.desktop, True, birth.before_activation, sample)
            check(observations == first.window_observations(first.CASES[0]), 'Wrong native workspace choice.')
            birth.after_exit(True)
        original = workspace.birth()
        progress.mark('birth-verified')

        progress.reason = 'inputs'

        def create_initial_inputs(app):
            return actor.create_inputs(actor.Journey(app, progress.mark))

        campaign.app_session(launcher, pins.first.desktop, sample, create_initial_inputs, empty_today=True)
        inputs_snapshot = workspace.snapshot()
        campaign.changed_files(original, inputs_snapshot, added=(cv.observe.WORKSPACE + '/' + cv.FACT_DB,),
                               modified=(cv.observe.WORKSPACE + '/' + cv.GOAL_DB,))
        inputs = cv.read_inputs(workspace.root)
        cv.publication.closed_catalogue(workspace.root / cv.publication.DATABASE)
        progress.mark('inputs-cold-verified')

        progress.reason = 'source-input'
        sample()
        seed = campaign.native_source(home, inputs, pins)
        sample()
        progress.reason = 'source-records'
        sources = workspace.snapshot()
        cv.source_effects(inputs_snapshot, sources)
        scope, source = cv.verify_source(workspace.root, seed, inputs)
        check(workspace.snapshot() == sources, 'Source qualification wrote to retained state.')
        progress.mark('controlled-source-verified')
        verify_originals(launcher, pins.first.desktop, sample, progress, workspace, inputs, seed, scope, source, sources)
        verify_stage(home, archive, receipt, pins)
    progress.mark('resource-limits')
    return result(pins, progress, passed=True)


def run_session(archive, receipt, pins):
    keys = ('PATH', 'LANG', 'HOME', 'XDG_CONFIG_HOME', 'XDG_DATA_HOME', 'XDG_CACHE_HOME', 'XDG_STATE_HOME', 'XDG_RUNTIME_DIR')
    environment = {key: os.environ[key] for key in keys}
    environment.update(GTK_MODULES='atk-bridge', GDK_BACKEND='x11')
    runtime = Path(environment['XDG_RUNTIME_DIR'])
    with tempfile.TemporaryDirectory(prefix='kareero-first-visit-', dir=runtime) as temporary:
        pipe = Path(temporary) / 'result'
        os.mkfifo(pipe, 0o600)
        fd = os.open(pipe, os.O_RDWR | os.O_NONBLOCK | os.O_NOFOLLOW)
        try:
            expected = first.pipe_identity(os.fstat(fd))
            check(expected == first.pipe_identity(pipe.lstat()), 'Wrong session pipe.')
            argv = ['/usr/bin/dbus-run-session', '--', '/usr/bin/xvfb-run', '-a', '-s', '-screen 0 1280x800x24 -nolisten tcp',
                    '/usr/bin/python3', '-EsB', str(archive.parent / 'installed_original_files_visit.py'), 'desktop', str(archive),
                    str(receipt), *pins.values(), str(pipe)]
            with subprocess.Popen(argv, env=environment, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL,
                                  stderr=subprocess.DEVNULL, start_new_session=True) as process:
                try:
                    value, code = first.receive_pipe(fd, process, time.monotonic() + SESSION_SECONDS)
                    check(expected == first.pipe_identity(os.fstat(fd)) == first.pipe_identity(pipe.lstat()), 'Wrong session pipe.')
                    validate_result(value, pins, code)
                    return value, code
                finally:
                    if process.poll() is None:
                        try:
                            os.killpg(process.pid, signal.SIGKILL)
                        except ProcessLookupError:
                            pass
                        process.wait(timeout=5)
        finally:
            os.close(fd)


def require_selection(home, revision):
    programs, releases, menus = passive.installed_paths(home)
    selected = read_json(passive.command([programs / 'kareero-distribution', 'status']))
    check(selected == {
        'revision': revision, 'previous': None,
        'desktop': str(programs / 'kareero'), 'cli': str(programs / 'kareero-cli'),
        'menu': str(menus / 'com.ejupilabs.kareero.desktop'),
        'receiver': str(releases / 'releases' / revision / 'kareero-listing-host'),
    }, 'Unexpected active installation.')


def visit(archive, receipt, pins, progress):
    home = passive.account_home()
    report = verify_stage(home, archive, receipt, pins)
    progress.reason = 'passive'
    passive.only_verifier()
    check(passive.run(archive, receipt, pins.first.revision, pins.first.tree, pins.first.archive, {}) == first.passive_result(pins.first), 'Missing passive installation evidence.')
    passive.only_verifier()
    before = first.snapshot_installation(home, pins.first.revision, report['members'])

    def check_installation():
        check(passive.account_home() == home
              and first.snapshot_installation(home, pins.first.revision, report['members']) == before
              and verify_stage(home, archive, receipt, pins) == report, 'Changed installation or account.')
        passive.only_verifier()

    require_selection(home, pins.first.revision)
    progress.reason = 'session'
    try:
        value, code = run_session(archive, receipt, pins)
    finally:
        progress.reason = 'retirement'
        first.wait_alone()
        progress.reason = 'selection'
        check_installation()
    observed = validate_result(value, pins, code)
    if code == 0:
        workspace = cv.Workspace(home)
        saved = workspace.snapshot()

        def confirm_current():
            check_installation()
            require_selection(home, pins.first.revision)
            check(workspace.snapshot() == saved, 'Diagnostics changed the retained workspace.')

        passive.diagnose(home, pins.first.revision, confirm_current)
        check_installation()
    progress.phases = observed.phases
    progress.reason = observed.reason
    return result(pins, progress, passed=code == 0, outer=True)


def summarize(path, code, pins):
    progress = Progress()
    if code == 97:
        progress.reason = 'cleanup'
        return result(pins, progress, passed=False)
    try:
        value = read_json(first.bounded_regular(path, first.MAX_OUTPUT))
        progress = validate_result(value, pins, code, outer=True)
        if code == 0:
            value['observations'].append('account-retired')
        return value
    except (OSError, ValueError, RuntimeError, TypeError):
        progress.reason = 'receipt'
        return result(pins, progress, passed=False)



def main():
    action, *args = sys.argv[1:]
    if action == 'bindings':
        product, verifier, revision, archive, ordinary, receipt, native = args
        pins = checkout(Path(product), Path(verifier), revision, Path(archive), Path(ordinary), Path(receipt), Path(native))
        print(*pins.values())
        return 0
    result_pipe = None
    if action == 'desktop':
        *args, result_pipe = args
    file, other, *pins_args = args
    pins = Pins.parse(pins_args)
    progress = Progress()
    try:
        if action == 'summarize':
            value = summarize(Path(file), int(other), pins)
        elif action == 'run':
            value = visit(Path(file), Path(other), pins, progress)
        elif action == 'desktop':
            value = desktop_visit(Path(file), Path(other), pins, progress)
        else:
            raise RuntimeError('Unknown campaign visit action.')
    except (windows.WindowFailure, resources.ResourceFailure) as error:
        progress.reason = error.reason
        value = result(pins, progress, passed=False)
    except Exception:
        value = result(pins, progress, passed=False)
    if result_pipe is None:
        print(json.dumps(value, sort_keys=True))
    else:
        first.write_pipe(Path(result_pipe), Path(os.environ['XDG_RUNTIME_DIR']), value)
    return 0 if value['outcome'] == 'PASS' else 1


if __name__ == '__main__':
    try:
        sys.exit(main())
    except Exception:
        sys.exit(1)
