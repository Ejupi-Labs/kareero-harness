"""Separate qualification receipt for the controlled-source installed Campaign journey."""

from dataclasses import astuple, dataclass
import json
import os
from pathlib import Path
import re
import signal
import stat
import subprocess
import sys
import tempfile
import time

import installed_campaign_cv_records as cv
import installed_campaign_cv_window as actor
import installed_workspace_records as first_records
import installed_workspace_visit as first
import installed_workspace_window as windows
import installed_cv_workspace as passive
import installed_desktop_resources as resources
from linux_package_smoke import check, read_json

SELECTOR = 'campaign::installed_source_input::supply_installed_campaign_source'
NATIVE = 'source-input-native'
MARKER = 'source-input-account'
SCHEMA = 'installed-linux-campaign-cv-v1'
INITIAL_TREE_REASONS = {'campaign-startup-tree', 'campaign-input-tree'}
PHASES = ('birth-verified', 'goal-and-facts-confirmed', 'inputs-cold-verified', 'controlled-source-verified',
          'campaign-publication-selected', 'campaign-draft-created', 'campaign-file-saved', 'campaign-file-bound',
          'live-file-confirmed', 'live-original-text-compared', 'setup-available', 'setup-cancelled', 'setup-confirmed',
          'inspection-uninspected', 'later-draft-saved', 'later-draft-cold-verified', 'cold-original-review-selected',
          'cold-file-confirmed', 'cold-original-text-compared', 'cold-draft-comparison-confirmed',
          'cold-draft-comparison-closed', 'cold-inspection-uninspected', 'cold-retained-verified',
          'all-windows-retired', 'resource-limits')
REASONS = (windows.REASONS | resources.RESOURCE_FAILURES | {'admission', 'passive', 'selection', 'retirement',
           'birth', 'inputs', 'source-input', 'source-records', 'file-records', 'setup-records', 'later-records',
           'cold-records', 'session', 'receipt', 'cleanup'})
EXTRA_SOURCES = tuple('tests/desktop-distribution/' + name for name in (
    'installed_campaign_cv_records.py', 'installed_campaign_cv_window.py', 'installed_campaign_cv_visit.py',
)) + ('tests/linux-saved-cv/published_save_records.py',)
EXTRA_NAMES = tuple(Path(source).name for source in EXTRA_SOURCES)
OUTER_SOURCES = ('tests/desktop-distribution/test_installed_campaign_cv_records.py',
                 'tests/desktop-distribution/test_installed_campaign_cv_window.py',
                 'tests/desktop-distribution/test_installed_campaign_cv_visit.py',
                 'tests/linux-saved-cv/select_artifact.py', 'src-tauri/src/campaign/installed_source_input.rs')
SESSION_SECONDS = 860
NATIVE_OUTPUT = 16384


@dataclass(frozen=True)
class Pins:
    first: first.Pins
    campaign: str
    native: str

    @classmethod
    def parse(cls, values):
        check(len(values) == 11, 'Wrong campaign pins.')
        pins = cls(first.Pins(*values[:9]), *values[9:])
        pins.validate()
        return pins

    def validate(self):
        self.first.validate()
        check(all(re.fullmatch(r'[a-f0-9]{64}', value) for value in (self.campaign, self.native)), 'Invalid campaign pins.')

    def values(self):
        return (*astuple(self.first), self.campaign, self.native)

    def fields(self):
        return {**self.first.fields(), 'campaignVerifierSha256': self.campaign, 'sourceInputExecutableSha256': self.native}


def checkout_pins(product, revision, tree, archive, ordinary, receipt, native):
    base = first.checkout_pins(product, revision, tree, archive, ordinary, receipt)
    inputs = {Path(source).name: first.checkout_source(product, revision, source) for source in EXTRA_SOURCES}
    for source in OUTER_SOURCES:
        first.checkout_source(product, revision, source)
    result = Pins(base, first.source_digest(inputs), windows.file_digest(native))
    result.validate()
    return result


def staged(path, mode):
    info = path.lstat()
    check(path.resolve(strict=True) == path and stat.S_ISREG(info.st_mode) and info.st_uid == 0
          and info.st_gid == os.getegid() and info.st_nlink == 1 and stat.S_IMODE(info.st_mode) == mode,
          'Untrusted campaign input.')


def verify_stage(home, archive, receipt, pins):
    report = first.verify_stage(home, archive, receipt, pins.first, extra_inputs=(*EXTRA_NAMES, NATIVE, MARKER))
    stage = home.parent
    for name in EXTRA_NAMES:
        staged(stage / name, 0o440)
    extra = {name: first.bounded_regular(stage / name, first.MAX_SOURCE) for name in EXTRA_NAMES}
    check(first.source_digest(extra) == pins.campaign, 'Wrong campaign observer identity.')
    binary = stage / NATIVE
    staged(binary, 0o550)
    with binary.open('rb') as image:
        header = image.read(64)
    check(len(header) == 64 and header[:7] == b'\x7fELF\x02\x01\x01' and int.from_bytes(header[18:20], 'little') == 62
          and windows.file_digest(binary) == pins.native, 'Wrong native source image.')
    staged(stage / MARKER, 0o440)
    check(first.bounded_regular(stage / MARKER, 32) == f'{os.geteuid()}\n'.encode(), 'Wrong native source account.')
    return report


def native_reply(raw, code):
    check(code == 0 and 0 < len(raw) <= NATIVE_OUTPUT, 'Native source fixture failed.')
    lines = [line.strip() for line in raw.decode('utf-8').splitlines() if line.strip()]
    check(len(lines) == 5 and lines[0] == 'running 1 test' and lines[1] == f'test {SELECTOR} ...'
          and lines[3] == 'ok' and re.fullmatch(r'test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; [0-9]+ filtered out; finished in [0-9]+\.[0-9]+s', lines[4]), 'Wrong native source execution.')
    result = read_json(lines[2].encode())
    check(type(result) is dict, 'Wrong native source reply.')
    return result


class Progress:
    def __init__(self):
        self.phases = []
        self.reason = 'admission'

    def mark(self, phase):
        check(len(self.phases) < len(PHASES) and PHASES[len(self.phases)] == phase, 'Wrong campaign phase.')
        self.phases.append(phase)


def result(pins, progress, *, passed, outer=False):
    check(tuple(progress.phases) == PHASES[:len(progress.phases)], 'Wrong campaign observations.')
    fields = {'schema': SCHEMA, 'outcome': 'PASS' if passed else 'INCOMPLETE', **pins.fields(), 'observations': list(progress.phases)}
    if passed:
        check(tuple(progress.phases) == PHASES, 'Incomplete campaign journey.')
        if outer:
            fields['observations'] = ['passive-installation', 'extraction-removed', *fields['observations'],
                                      'installation-preserved', 'service-processes-retired']
    else:
        draft_entry = (progress.reason in actor.DRAFT_ENTRY_REASONS
                       and progress.phases[-1:] == ['campaign-publication-selected'])
        original_save = (progress.reason in actor.POST_DRAFT_REASONS
                         and progress.phases[-1:] == ['campaign-draft-created'])
        live_inspect = (progress.reason in actor.LIVE_INSPECT_REASONS
                        and progress.phases[-1:] == ['campaign-file-bound'])
        initial_tree = progress.reason in INITIAL_TREE_REASONS and progress.phases == ['birth-verified']
        fields['reason'] = progress.reason if progress.reason in REASONS or draft_entry or original_save or live_inspect or initial_tree else 'receipt'
    return fields


def validate_result(value, pins, code, *, outer=False):
    check(type(value) is dict, 'Wrong campaign result.')
    progress = Progress()
    if code == 0:
        progress.phases = list(PHASES)
        check(value == result(pins, progress, passed=True, outer=outer), 'Incomplete campaign result.')
    else:
        reason = value.get('reason')
        allowed = REASONS | INITIAL_TREE_REASONS | actor.DRAFT_ENTRY_REASONS | actor.POST_DRAFT_REASONS | actor.LIVE_INSPECT_REASONS
        check(code == 1 and isinstance(reason, str) and reason in allowed
              and type(value.get('observations')) is list, 'Wrong campaign failure.')
        progress.reason = value['reason']
        for phase in value['observations']:
            progress.mark(phase)
        check(value == result(pins, progress, passed=False), 'Unexpected campaign result.')
    return progress


def native_source(home, inputs, pins):
    binary = home.parent / NATIVE
    witness = windows.file_witness(binary)
    check(windows.file_digest(binary) == pins.native, 'Wrong source executable.')
    keys = ('PATH', 'LANG', 'HOME', 'XDG_CONFIG_HOME', 'XDG_DATA_HOME', 'XDG_CACHE_HOME', 'XDG_STATE_HOME', 'XDG_RUNTIME_DIR')
    environment = {key: os.environ[key] for key in keys}
    environment['KAREERO_INSTALLED_SOURCE_GOAL'] = inputs.goal
    with subprocess.Popen([binary, '--ignored', '--exact', SELECTOR, '--nocapture', '--test-threads=1', '--format', 'pretty'],
                          env=environment, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                          start_new_session=True, cwd=home) as process:
        try:
            raw, _ = process.communicate(timeout=30)
            answer = native_reply(raw, process.returncode)
            check(windows.group_gone(process.pid) and windows.file_witness(binary) == witness
                  and windows.file_digest(binary) == pins.native, 'Source executable changed or remained alive.')
            return answer
        finally:
            if not windows.force_group(process):
                raise RuntimeError('Source process did not retire.')


def app_session(launcher, digest, sample, action, *, empty_today=False):
    with windows.Desktop(launcher, digest, sample) as desktop, desktop.launch(prepare_workspace=False) as app:
        try:
            app.ready_ordinary(empty_today=empty_today)
        except windows.WindowFailure as error:
            if empty_today and error.reason == 'campaign-tree':
                raise windows.WindowFailure('campaign-startup-tree') from None
            raise
        try:
            value = action(app)
        except windows.WindowFailure as error:
            if empty_today and error.reason == 'campaign-tree':
                raise windows.WindowFailure('campaign-input-tree') from None
            raise
        app.close()
        return value


def product_inventory(inventory):
    browser = set(first_records.BROWSER) | {first_records.HSTS}
    prefix = cv.observe.WORKSPACE + '/'
    return {name: entry for name, entry in inventory.items()
            if not (name.startswith(prefix) and name[len(prefix):].split('/')[0] in browser)}


def changed_files(before, after, *, added=(), modified=()):
    before, after = product_inventory(before), product_inventory(after)
    check(set(after) == set(before) | set(added), 'Unexpected workspace effects.')
    for name, prior in before.items():
        current = after[name]
        check(cv.publication.identity(prior) == cv.publication.identity(current), 'Changed original object.')
        if name in modified:
            check(not prior.directory and prior != current, 'Missing expected committed write.')
        elif not prior.directory:
            check(prior == current, 'Changed unrelated record.')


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
        app_session(launcher, pins.first.desktop, sample, lambda app: actor.create_inputs(actor.Journey(app, progress.mark)),
                    empty_today=True)
        inputs_snapshot = workspace.snapshot()
        changed_files(original, inputs_snapshot, added=(cv.observe.WORKSPACE + '/' + cv.FACT_DB,),
                      modified=(cv.observe.WORKSPACE + '/' + cv.GOAL_DB,))
        inputs = cv.read_inputs(workspace.root)
        cv.publication.closed_catalogue(workspace.root / cv.publication.DATABASE)
        progress.mark('inputs-cold-verified')

        progress.reason = 'source-input'
        sample()
        seed = native_source(home, inputs, pins)
        sample()
        progress.reason = 'source-records'
        sources = workspace.snapshot()
        cv.source_effects(inputs_snapshot, sources)
        scope, source = cv.verify_source(workspace.root, seed, inputs)
        check(workspace.snapshot() == sources, 'Source qualification wrote to retained state.')
        progress.mark('controlled-source-verified')

        def modern_saved(app):
            journey = actor.Journey(app, progress.mark)
            progress.reason = 'session'
            actor.open_goal(journey)
            actor.choose_publication(journey, scope)
            actor.review_material(journey, inputs)
            check(time.time() < seed['validUntil'], 'Original active source grant expired.')
            version, byte_length = actor.save_original(journey, inputs)
            progress.reason = 'file-records'
            file = cv.read_file(workspace, inputs, scope, source, version, byte_length)
            saved_state = workspace.snapshot()
            operation = file.document.operation
            directory = cv.publication.MATERIALS + '/' + operation
            added = (cv.observe.DOCUMENTS, directory, *[directory + '/' + phase for phase in cv.observe.PHASES])
            changed_files(sources, saved_state, added=added, modified=(cv.observe.MATERIALS,))
            progress.mark('campaign-file-bound')

            def saved_is_current():
                try:
                    return workspace.snapshot() == saved_state
                except cv.observe.Refusal:
                    return False

            actor.inspect_and_compare(journey, file, inputs, 'live', current=saved_is_current)
            check(workspace.snapshot() == saved_state, 'File comparison changed the retained state.')
            progress.reason = 'setup-records'
            generation = actor.setup_record(journey, workspace, file)
            settled = workspace.snapshot()
            check(time.time() < seed['validUntil'], 'Original active source grant expired.')
            progress.reason = 'later-records'
            actor.later_order(journey, file, inputs)
            return file, generation, settled

        file, generation, settled = app_session(launcher, pins.first.desktop, sample, modern_saved)
        later = cv.read_file(workspace, inputs, scope, source, file.document.version, file.document.size, later=True)
        check((later.document, later.lineage, later.original_revision) == (file.document, file.lineage, file.original_revision)
              and later.later_revision is not None, 'Original save or later order is unavailable.')
        before_cold = workspace.snapshot()
        changed_files(settled, before_cold, modified=(cv.observe.MATERIALS,))
        check(cv.observe.canonical_uuid(generation), 'Missing verified generation.')
        progress.mark('later-draft-cold-verified')

        progress.reason = 'cold-records'
        app_session(launcher, pins.first.desktop, sample, lambda app: actor.cold_history(actor.Journey(app, progress.mark), workspace, later, inputs))
        reread = cv.read_file(workspace, inputs, scope, source, file.document.version, file.document.size, later=True)
        check(reread == later, 'Cold original evidence changed.')
        changed_files(before_cold, workspace.snapshot())
        progress.mark('cold-retained-verified')
        progress.mark('all-windows-retired')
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
                    '/usr/bin/python3', '-EsB', str(archive.parent / 'installed_campaign_cv_visit.py'), 'desktop', str(archive),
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


def visit(archive, receipt, pins, progress):
    home = passive.account_home()
    report = verify_stage(home, archive, receipt, pins)
    progress.reason = 'passive'
    passive.only_verifier()
    check(passive.run(archive, receipt, pins.first.revision, pins.first.tree, pins.first.archive, {}) == first.passive_result(pins.first), 'Missing passive installation evidence.')
    passive.only_verifier()
    before = first.snapshot_installation(home, pins.first.revision, report['members'])
    progress.reason = 'session'
    try:
        value, code = run_session(archive, receipt, pins)
    finally:
        progress.reason = 'retirement'
        first.wait_alone()
        progress.reason = 'selection'
        check(passive.account_home() == home and first.snapshot_installation(home, pins.first.revision, report['members']) == before
              and verify_stage(home, archive, receipt, pins) == report, 'Changed installation or account.')
        passive.only_verifier()
    observed = validate_result(value, pins, code)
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
        product, revision, tree, archive, ordinary, receipt, native = args
        pins = checkout_pins(Path(product), revision, tree, Path(archive), Path(ordinary), Path(receipt), Path(native))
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
