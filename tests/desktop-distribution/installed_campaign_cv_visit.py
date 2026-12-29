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
WORD_COPY = 'word-copy'
WORD_SCHEMA = 'installed-linux-word-copy-v1'
WORD_INITIAL_TREE_REASONS = {'word-copy-startup-tree', 'word-copy-input-tree'}
WORD_INITIAL_WINDOW_REASONS = {
    (phase, guard): f'word-copy-window-{phase}-{guard}'
    for phase in ('acquisition', 'today', 'inputs')
    for guard in windows.WINDOW_IDENTITY_GUARDS
    if phase != 'acquisition' or guard in ('principal', 'inventory')
}
INITIAL_TREE_REASONS = {'campaign-startup-tree', 'campaign-input-tree'}
PHASES = ('birth-verified', 'goal-and-facts-confirmed', 'inputs-cold-verified', 'controlled-source-verified',
          'campaign-publication-selected', 'campaign-draft-created', 'campaign-file-saved', 'campaign-file-bound',
          'live-file-confirmed', 'live-original-text-compared', 'setup-available', 'setup-cancelled', 'setup-confirmed',
          'inspection-uninspected', 'later-draft-saved', 'later-draft-cold-verified', 'cold-original-review-selected',
          'cold-file-confirmed', 'cold-original-text-compared', 'cold-draft-comparison-confirmed',
          'cold-draft-comparison-closed', 'cold-inspection-uninspected', 'cold-retained-verified',
          'all-windows-retired', 'resource-limits')
WORD_PHASES = PHASES[:PHASES.index('campaign-file-bound') + 1] + (
    'word-copy-packet-bound', 'word-copy-cancelled', 'word-copy-saved-verified',
    'word-copy-writer-retired', 'word-copy-cold-source-verified', 'word-copy-cold-match',
    'word-copy-cold-records-verified', 'all-windows-retired', 'resource-limits',
)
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
WORD_SOURCES = tuple('tests/desktop-distribution/' + name for name in (
    'installed_word_folder.py', 'installed_word_copy_records.py', 'installed_word_copy_window.py',
    'installed_word_copy_visit.py',
))
WORD_CONTROL_SOURCES = tuple('tests/desktop-distribution/test_' + Path(source).name for source in WORD_SOURCES)
WORD_CHOOSER_REASONS = frozenset('word-folder-' + stage for stage in (
    'input', 'owner', 'window', 'focus', 'controls', 'bounds', 'destination', 'timeout', 'retirement',
))
WORD_CHOOSER_ACTOR = frozenset(('word-copy-packet', 'word-copy-reader', 'word-copy-panel', 'word-copy-result')) | WORD_CHOOSER_REASONS
WORD_REASONS = {
    'campaign-file-bound': frozenset(('word-copy-packet-records', 'word-copy-original', 'word-copy-library',
                                     'word-copy-review', 'word-copy-review-unconfirmed', 'word-copy-save', 'word-copy-packet')),
    'word-copy-packet-bound': (WORD_CHOOSER_ACTOR | actor.FIRST_COPY_TREE_REASONS |
                               actor.WORD_CONFIRMATION_REASONS | {'word-copy-cancel-records'}),
    'word-copy-cancelled': WORD_CHOOSER_ACTOR | {'word-copy-save-records'},
    'word-copy-saved-verified': {'word-copy-first-exit', 'word-copy-cold-source'},
    'word-copy-writer-retired': {'word-copy-cold-source'},
    'word-copy-cold-source-verified': WORD_CHOOSER_ACTOR | {'word-copy-check-records', 'word-copy-restart'},
    'word-copy-cold-match': {'word-copy-second-exit', 'word-copy-cold-records'},
}
SESSION_SECONDS = 860
NATIVE_OUTPUT = 16384


@dataclass(frozen=True)
class Pins:
    first: first.Pins
    campaign: str
    native: str
    variant: str | None = None

    @classmethod
    def parse(cls, values):
        check(len(values) == 11 or len(values) == 12 and values[-1] == WORD_COPY, 'Wrong campaign pins.')
        pins = cls(first.Pins(*values[:9]), *values[9:])
        pins.validate()
        return pins

    def validate(self):
        self.first.validate()
        check(self.variant in (None, WORD_COPY)
              and all(re.fullmatch(r'[a-f0-9]{64}', value) for value in (self.campaign, self.native)), 'Invalid campaign pins.')

    def values(self):
        return (*astuple(self.first), self.campaign, self.native, *((self.variant,) if self.variant else ()))

    def fields(self):
        return {**self.first.fields(), 'campaignVerifierSha256': self.campaign, 'sourceInputExecutableSha256': self.native}


def checkout_pins(product, revision, tree, archive, ordinary, receipt, native, variant=None):
    check(variant in (None, WORD_COPY), 'Unknown campaign observer.')
    base = first.checkout_pins(product, revision, tree, archive, ordinary, receipt)
    observers = (*EXTRA_SOURCES, *WORD_SOURCES) if variant == WORD_COPY else EXTRA_SOURCES
    controls = (*OUTER_SOURCES, *WORD_CONTROL_SOURCES) if variant == WORD_COPY else OUTER_SOURCES
    inputs = {Path(source).name: first.checkout_source(product, revision, source) for source in observers}
    for source in controls:
        first.checkout_source(product, revision, source)
    result = Pins(base, first.source_digest(inputs), windows.file_digest(native), variant)
    result.validate()
    return result


def staged(path, mode):
    info = path.lstat()
    check(path.resolve(strict=True) == path and stat.S_ISREG(info.st_mode) and info.st_uid == 0
          and info.st_gid == os.getegid() and info.st_nlink == 1 and stat.S_IMODE(info.st_mode) == mode,
          'Untrusted campaign input.')


def staged_sources(pins):
    return (*EXTRA_NAMES, *(Path(source).name for source in WORD_SOURCES)) if pins.variant == WORD_COPY else EXTRA_NAMES


def verify_stage(home, archive, receipt, pins):
    extra_names = staged_sources(pins)
    report = first.verify_stage(home, archive, receipt, pins.first, extra_inputs=(*extra_names, NATIVE, MARKER))
    stage = home.parent
    for name in extra_names:
        staged(stage / name, 0o440)
    extra = {name: first.bounded_regular(stage / name, first.MAX_SOURCE) for name in extra_names}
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
    def __init__(self, variant=None):
        self.phases = []
        self.reason = 'admission'
        self.expected = WORD_PHASES if variant == WORD_COPY else PHASES

    def mark(self, phase):
        check(len(self.phases) < len(self.expected) and self.expected[len(self.phases)] == phase, 'Wrong campaign phase.')
        self.phases.append(phase)


def result(pins, progress, *, passed, outer=False):
    word_copy = getattr(pins, 'variant', None) == WORD_COPY
    expected = WORD_PHASES if word_copy else PHASES
    check(progress.expected == expected and tuple(progress.phases) == expected[:len(progress.phases)],
          'Wrong campaign observations.')
    fields = {'schema': WORD_SCHEMA if word_copy else SCHEMA, 'outcome': 'PASS' if passed else 'INCOMPLETE',
              **pins.fields(), 'observations': list(progress.phases)}
    if word_copy:
        fields['variant'] = WORD_COPY
    if passed:
        check(tuple(progress.phases) == expected, 'Incomplete campaign journey.')
        if outer:
            fields['observations'] = ['passive-installation', 'extraction-removed', *fields['observations'],
                                      'installation-preserved', 'service-processes-retired']
    else:
        draft_entry = (progress.reason in actor.DRAFT_ENTRY_REASONS
                       and progress.phases[-1:] == ['campaign-publication-selected'])
        original_save = (progress.reason in actor.POST_DRAFT_REASONS
                         and progress.phases[-1:] == ['campaign-draft-created'])
        live_inspect = (not word_copy and progress.reason in actor.LIVE_INSPECT_REASONS
                        and progress.phases[-1:] == ['campaign-file-bound'])
        initial_tree = (not word_copy and progress.phases == ['birth-verified']
                        and progress.reason in INITIAL_TREE_REASONS)
        word_failure = (word_copy and progress.phases
                        and progress.reason in WORD_REASONS.get(progress.phases[-1], ()))
        if word_copy and progress.phases == ['birth-verified']:
            word_failure = (progress.reason in WORD_INITIAL_TREE_REASONS
                            or progress.reason in actor.INPUT_TREE_REASONS
                            or progress.reason in WORD_INITIAL_WINDOW_REASONS.values() or word_failure)
        if word_copy and progress.phases[-1:] == ['campaign-file-bound']:
            from installed_word_copy_window import LIBRARY_REASONS, PRE_PACKET_REASONS
            word_failure = word_failure or progress.reason in PRE_PACKET_REASONS | LIBRARY_REASONS
        fields['reason'] = progress.reason if (progress.reason in REASONS or draft_entry or original_save
                                               or live_inspect or initial_tree or word_failure) else 'receipt'
    return fields


def validate_result(value, pins, code, *, outer=False):
    check(type(value) is dict, 'Wrong campaign result.')
    variant = getattr(pins, 'variant', None)
    progress = Progress(variant)
    if code == 0:
        progress.phases = list(progress.expected)
        check(value == result(pins, progress, passed=True, outer=outer), 'Incomplete campaign result.')
    else:
        reason = value.get('reason')
        # Reconstruct the applicable variant and phase below before admitting its reason.
        check(code == 1 and isinstance(reason, str)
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


class InitialTreeFailure(windows.WindowFailure):
    def __init__(self, *, word_copy, startup):
        route = 'word-copy' if word_copy else 'campaign'
        phase = 'startup' if startup else 'input'
        # This is visit vocabulary. The common constructor deliberately
        # normalizes reasons it does not recognize to window-identity.
        self.reason = f'{route}-{phase}-tree'
        self.identity_guard = None
        Exception.__init__(self, self.reason)


class InitialWordWindowFailure(windows.WindowFailure):
    def __init__(self, phase, guard):
        self.reason = WORD_INITIAL_WINDOW_REASONS[phase, guard]
        self.identity_guard = guard
        Exception.__init__(self, self.reason)


def app_session(launcher, digest, sample, action, *, empty_today=False, word_inputs=False):
    phase = 'acquisition'
    first_copy_tree_failure = None
    try:
        with windows.Desktop(launcher, digest, sample) as desktop, desktop.launch(prepare_workspace=False) as app:
            phase = 'today'
            try:
                app.ready_ordinary(empty_today=empty_today)
            except windows.WindowFailure as error:
                if empty_today and error.reason == 'campaign-tree':
                    raise InitialTreeFailure(word_copy=word_inputs, startup=True) from None
                raise
            phase = 'inputs'
            try:
                value = action(app)
            except actor.FirstCopyTreeFailure as error:
                first_copy_tree_failure = error
                raise
            except windows.WindowFailure as error:
                if empty_today and error.reason == 'campaign-tree':
                    raise InitialTreeFailure(word_copy=word_inputs, startup=False) from None
                raise
            phase = None
            app.close()
            return value
    except Exception as error:
        if first_copy_tree_failure is not None and error is not first_copy_tree_failure:
            raise first_copy_tree_failure from None
        if (word_inputs and isinstance(error, windows.WindowFailure) and error.reason == 'window-identity'
                and (phase, error.identity_guard) in WORD_INITIAL_WINDOW_REASONS):
            raise InitialWordWindowFailure(phase, error.identity_guard) from None
        raise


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
    word_copy = pins.variant == WORD_COPY
    if word_copy:
        from installed_word_copy_visit import WordCopyVisit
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
            journey = actor.Journey(app, progress.mark)
            return actor.create_inputs(journey, word_copy=True) if word_copy else actor.create_inputs(journey)

        app_session(launcher, pins.first.desktop, sample, create_initial_inputs,
                    empty_today=True, word_inputs=word_copy)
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

            if word_copy:
                copy = WordCopyVisit(workspace, inputs, scope, source, file, seed, progress, sample, changed_files)
                copy.live(journey, saved_state)
                return copy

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

        saved = app_session(launcher, pins.first.desktop, sample, modern_saved)
        if word_copy:
            saved.after_writer()
        else:
            file, generation, settled = saved
            later = cv.read_file(workspace, inputs, scope, source, file.document.version, file.document.size, later=True)
            check((later.document, later.lineage, later.original_revision) == (file.document, file.lineage, file.original_revision)
                  and later.later_revision is not None, 'Original save or later order is unavailable.')
            before_cold = workspace.snapshot()
            changed_files(settled, before_cold, modified=(cv.observe.MATERIALS,))
            check(cv.observe.canonical_uuid(generation), 'Missing verified generation.')
            progress.mark('later-draft-cold-verified')
            progress.reason = 'cold-records'

        def reopen(app):
            journey = actor.Journey(app, progress.mark)
            if word_copy:
                saved.cold(journey)
            else:
                actor.cold_history(journey, workspace, later, inputs)

        app_session(launcher, pins.first.desktop, sample, reopen)
        if word_copy:
            saved.after_reader()
        else:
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
    progress = Progress(getattr(pins, 'variant', None))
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
        product, revision, tree, archive, ordinary, receipt, native, *variant = args
        check(not variant or variant == [WORD_COPY], 'Unknown campaign observer.')
        pins = checkout_pins(Path(product), revision, tree, Path(archive), Path(ordinary), Path(receipt), Path(native), *variant)
        print(*pins.values())
        return 0
    result_pipe = None
    if action == 'desktop':
        *args, result_pipe = args
    file, other, *pins_args = args
    pins = Pins.parse(pins_args)
    progress = Progress(pins.variant)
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
