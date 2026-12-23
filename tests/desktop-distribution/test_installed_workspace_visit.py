"""Controls for admitting and reporting two independent installed first choices."""

from contextlib import contextmanager
from dataclasses import replace
import json
import os
import shutil
import subprocess
from pathlib import Path
import tempfile
import time
import unittest
from unittest.mock import Mock, patch

import installed_workspace_visit as visit
from linux_package_smoke import EXECUTABLES, MEMBERS, identity, installed_paths


PINS = visit.Pins('1' * 40, '2' * 40, *[str(n) * 64 for n in range(3, 10)])
HOME = Path('/isolated/home')
ARCHIVE = Path('/isolated/archive.tar.gz')
RECEIPT = Path('/isolated/package.json')


class Receipts(unittest.TestCase):
    def test_exact_independent_receipts_and_cleanup(self):
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / 'receipt.json'
            for case in visit.CASES:
                with self.subTest(case=case):
                    result = visit.expected_result(PINS, case)
                    path.write_text(json.dumps(result))
                    ready = visit.summarize(path, 0, PINS, case)
                    self.assertEqual(ready['outcome'], 'PASS')
                    self.assertEqual(ready['observations'][-1], 'account-retired')
                    other = next(choice for choice in visit.CASES if choice != case)
                    self.assertNotEqual(visit.summarize(path, 0, PINS, other)['outcome'], 'PASS')
                    for code in (1, 97):
                        self.assertNotEqual(visit.summarize(path, code, PINS, case)['outcome'], 'PASS')
                    for key, value in result.items():
                        path.write_text(json.dumps({**result, key: 'different'}))
                        self.assertNotEqual(visit.summarize(path, 0, PINS, case)['outcome'], 'PASS', key)
                    path.write_text(json.dumps({**result, 'extra': '/private/path'}))
                    signal = visit.summarize(path, 0, PINS, case)
                    self.assertNotEqual(signal['outcome'], 'PASS')
                    self.assertNotIn('/private/path', json.dumps(signal))
                    path.write_text(json.dumps(result) + ' {}')
                    self.assertNotEqual(visit.summarize(path, 0, PINS, case)['outcome'], 'PASS')
                    path.write_bytes(b' ' * (visit.MAX_OUTPUT + 1))
                    self.assertNotEqual(visit.summarize(path, 0, PINS, case)['outcome'], 'PASS')

    def test_fixed_failures_are_bound_to_case_and_pins_and_cleanup_takes_precedence(self):
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / 'receipt.json'
            case = visit.CASES[0]
            for reason in ('passive', 'resource-oom', 'dialog-focus', 'records', 'selection', 'retirement'):
                result = visit.failure_result(PINS, case, reason)
                path.write_text(json.dumps(result))
                self.assertEqual(visit.summarize(path, 1, PINS, case)['reason'], reason)
                self.assertEqual(visit.summarize(path, 97, PINS, case)['reason'], 'cleanup')
                self.assertNotEqual(visit.summarize(path, 0, PINS, case)['outcome'], 'PASS')
            bad = {**result, 'reason': '/private/path'}
            path.write_text(json.dumps(bad))
            self.assertNotIn('/private/path', json.dumps(visit.summarize(path, 1, PINS, case)))

    def test_source_digest_binds_each_name_and_all_bytes(self):
        self.assertNotEqual(visit.source_digest({'a': b'a', 'b': b'b'}),
                            visit.source_digest({'a': b'b', 'b': b'a'}))
        self.assertNotEqual(visit.source_digest({'a': b'ab'}), visit.source_digest({'aa': b'b'}))
        self.assertEqual(visit.source_digest({'a': b'a', 'b': b'b'}),
                         visit.source_digest({'b': b'b', 'a': b'a'}))


@unittest.skipUnless(os.name == 'posix' and Path('/bin/bash').is_file(), 'Requires Bash')
class ShellRetirement(unittest.TestCase):
    # Run only the real account function and case driver with a disposable PATH.
    # The substitutes deliberately never execute a command forwarded to sudo.
    SUDO = r"""
set -euo pipefail
[[ $1 == -n ]]; shift
case $1 in
    mktemp)
        n=1
        if [[ -f $TEST_ROOT/count ]]; then read -r n <"$TEST_ROOT/count"; ((n+=1)); fi
        printf '%s\n' "$n" >"$TEST_ROOT/count"
        printf '/var/lib/kareero-cv.%010d\n' "$n" >"$TEST_ROOT/stage"
        read -r stage <"$TEST_ROOT/stage"
        printf '%s\n' "$stage"
        ;;
    systemctl)
        if [[ $2 == show ]]; then printf '%s\n' not-found; else [[ $2 == stop ]]; fi
        ;;
    /usr/sbin/useradd)
        read -r stage <"$TEST_ROOT/stage"
        printf '%s/home\n' "$stage" >"$TEST_ROOT/account"
        printf 'account\n' >>"$TEST_ROOT/events"
        ;;
    /usr/sbin/userdel)
        read -r n <"$TEST_ROOT/count"
        [[ $SCENARIO != cleanup-fails || $n != 2 ]] || exit 1
        : >"$TEST_ROOT/account"
        printf 'deleted\n' >>"$TEST_ROOT/events"
        ;;
    pgrep) exit 1 ;;
    install)
        read -r n <"$TEST_ROOT/count"
        [[ $SCENARIO != early-fails || $n != 2 ]] || exit 23
        ;;
    chgrp|chmod|test|cmp|rm) : ;;
    stat)
        if [[ $3 == '%u:%g:%a' ]]; then printf '%s\n' '0:131:750';
        elif [[ $3 == '%u:%g:%a:%h' ]]; then printf '%s\n' '0:131:440:1';
        else exit 99; fi
        ;;
    systemd-run)
        read -r n <"$TEST_ROOT/count"
        printf 'launch-%s\n' "$n" >>"$TEST_ROOT/events"
        [[ $SCENARIO != launch-fails || $n != 2 ]] || exit 42
        ;;
    *) exit 99 ;;
esac
"""
    GETENT = r"""
if [[ ! -s $TEST_ROOT/account ]]; then exit 2; fi
read -r home <"$TEST_ROOT/account"
if [[ $1 == passwd ]]; then printf 'kareero-cv-check:x:130:131::%s:/synthetic\n' "$home";
else printf 'kareero-cv-check:x:131:\n'; fi
"""
    SUMMARY = r"""
[[ $1 == -B && $3 == summarize ]] || exit 99
case=${4##*/}; case=${case%.result.json}
printf '%s:%s\n' "$case" "$5" >>"$TEST_ROOT/summaries"
[[ $5 == 0 ]]
"""

    def run_case_driver(self, scenario, substitute_retirement=None):
        source = Path(__file__).with_name('run_installed_cv_workspace.sh').read_text()
        tail = source[source.index('\nverify_account() (') + 1:]
        if substitute_retirement is not None:
            # Replace only the carrier to simulate a missing or corrupted proof.
            # The actual shell driver still decides which cases to admit.
            point = tail.index('\nset +e\nverify_account passive')
            replacement = r"""
verify_account() (
    printf '%s\n' "$1" >>"$TEST_ROOT/events"
    if [[ $1 == create-workspace ]]; then
        """ + substitute_retirement + r"""
    else
        printf '%s %s\n' "$1" 0 >"$workspace/$1.retired"
    fi
)
"""
            tail = tail[:point] + replacement + tail[point:]
        with tempfile.TemporaryDirectory() as temporary:
            private = Path(temporary)
            bin_dir = private / 'bin'
            bin_dir.mkdir()
            for name, body in (('sudo', self.SUDO), ('getent', self.GETENT), ('python3', self.SUMMARY),
                               ('id', 'if [[ $1 == -u ]]; then echo 130; else echo 131; fi'),
                               ('sleep', ':')):
                path = bin_dir / name
                path.write_text('#!/bin/bash\n' + body + '\n')
                path.chmod(0o700)
            for name in ('cut', 'cmp', 'stat'):
                executable = shutil.which(name)
                if executable is None:
                    self.skipTest(f'Requires {name}')
                (bin_dir / name).symlink_to(executable)
            prefix = r"""
set -euo pipefail
umask 077
workspace=$TEST_ROOT
sources=(synthetic.py)
archive=/synthetic/archive
name=archive.tar.gz
receipt=/synthetic/receipt
revision=synthetic
tree=synthetic
digest=synthetic
pins=(synthetic)
driver=/synthetic
verify_sources() { :; }
if [[ $SCENARIO == stale-proof ]]; then
    printf '%s %s\n' create-workspace 0 >"$workspace/create-workspace.retired"
fi
"""
            result = subprocess.run(['/bin/bash', '-c', prefix + tail],
                                    env={'PATH': str(bin_dir), 'TEST_ROOT': temporary, 'SCENARIO': scenario},
                                    stdin=subprocess.DEVNULL, capture_output=True, timeout=15)
            events = (private / 'events').read_text().splitlines()
            summaries = (private / 'summaries').read_text().splitlines()
            proofs = {path.stem: path.read_bytes() for path in private.glob('*.retired')}
            return result.returncode, events, summaries, proofs

    def test_external_success_and_failure_retire_the_account_before_the_next_case(self):
        for scenario, code, launches, visit_status in (
                ('success', 0, ['launch-1', 'launch-2', 'launch-3'], '0'),
                ('launch-fails', 1, ['launch-1', 'launch-2', 'launch-3'], '42'),
                ('early-fails', 1, ['launch-1', 'launch-3'], '23')):
            with self.subTest(scenario=scenario):
                status, events, summaries, proofs = self.run_case_driver(scenario)
                self.assertEqual(status, code)
                self.assertEqual([event for event in events if event.startswith('launch-')], launches)
                self.assertEqual([event for event in events if event in ('account', 'deleted')],
                                 ['account', 'deleted'] * 3)
                self.assertEqual(summaries, ['passive:0', 'create-workspace:' + visit_status, 'continue-to-today:0'])
                self.assertEqual(proofs, {'passive': b'passive 0\n',
                                          'create-workspace': f'create-workspace {visit_status}\n'.encode(),
                                          'continue-to-today': b'continue-to-today 0\n'})

    def test_failed_cleanup_refuses_the_next_case(self):
        status, events, summaries, proofs = self.run_case_driver('cleanup-fails')
        self.assertEqual(status, 97)
        self.assertEqual(events, ['account', 'launch-1', 'deleted', 'account', 'launch-2'])
        self.assertEqual(proofs, {'passive': b'passive 0\n'})
        self.assertEqual(summaries, ['passive:0', 'create-workspace:97', 'continue-to-today:97'])

    def test_stale_proof_is_refused_before_opening_that_case(self):
        status, events, summaries, _ = self.run_case_driver('stale-proof')
        self.assertEqual(status, 97)
        self.assertEqual(events, ['account', 'launch-1', 'deleted'])
        self.assertEqual(summaries, ['passive:0', 'create-workspace:97', 'continue-to-today:97'])

    def test_apparent_success_or_failure_without_exact_unique_proof_refuses_next_case(self):
        for replacement in (
                'exit 0', 'exit 42',
                'printf "continue-to-today 0\\n" >"$workspace/$1.retired"',
                'printf "create-workspace 42\\n" >"$workspace/$1.retired"',
                'printf "create-workspace 0\\ncreate-workspace 0\\n" >"$workspace/$1.retired"',
                'printf "create-workspace 0" >"$workspace/$1.retired"'):
            with self.subTest(replacement=replacement):
                status, events, summaries, _ = self.run_case_driver('synthetic-carrier', replacement)
                self.assertEqual(status, 97)
                self.assertEqual(events, ['passive', 'create-workspace'])
                self.assertEqual(summaries, ['passive:0', 'create-workspace:97', 'continue-to-today:97'])


class PrivateCarrier(unittest.TestCase):
    def test_only_the_bounded_private_pipe_supplies_the_child_receipt(self):
        case = visit.CASES[0]
        result = visit.desktop_result(PINS, case)
        with tempfile.TemporaryDirectory() as runtime:
            with tempfile.TemporaryDirectory(prefix='kareero-first-visit-', dir=runtime) as private:
                pipe = Path(private) / 'result'
                os.mkfifo(pipe, 0o600)
                descriptor = os.open(pipe, os.O_RDWR | os.O_NONBLOCK | os.O_NOFOLLOW)
                try:
                    process = Mock()
                    process.poll.return_value = 0
                    process.wait.return_value = 0
                    visit.write_pipe(pipe, Path(runtime), result)
                    self.assertEqual(visit.receive_pipe(descriptor, process, time.monotonic() + 1), (result, 0))
                    for raw in (b'diagnostic\n' + json.dumps(result).encode() + b'\n',
                                json.dumps(result).encode() + b'\nextra',
                                json.dumps(result).encode(), b''):
                        if raw:
                            os.write(descriptor, raw)
                        with self.subTest(raw=raw[:12]), self.assertRaises((ValueError, RuntimeError)):
                            visit.receive_pipe(descriptor, process, time.monotonic() + 1)
                    oversized = {**result, 'extra': 'a' * visit.MAX_OUTPUT}
                    with self.assertRaises(RuntimeError):
                        visit.write_pipe(pipe, Path(runtime), oversized)
                finally:
                    os.close(descriptor)

    def test_result_pipe_must_be_private_and_below_the_session_runtime(self):
        with tempfile.TemporaryDirectory() as runtime:
            with tempfile.TemporaryDirectory(prefix='kareero-first-visit-', dir=runtime) as private:
                pipe = Path(private) / 'result'
                pipe.write_text('substitute')
                with self.assertRaises(RuntimeError):
                    visit.write_pipe(pipe, Path(runtime), {})
                pipe.unlink()
                os.mkfifo(pipe, 0o600)
                pipe.chmod(0o644)
                with self.assertRaises(RuntimeError):
                    visit.write_pipe(pipe, Path(runtime), {})


class PhysicalInputs(unittest.TestCase):
    def test_exact_stage_and_each_source_byte_are_required(self):
        with tempfile.TemporaryDirectory() as temporary:
            stage = Path(temporary)
            stage.chmod(0o750)
            home = stage / 'home'
            home.mkdir(mode=0o700)
            archive = stage / ('Kareero-0.1.0-linux-x86_64-' + PINS.revision[:12] + '-cv-inspection-workspace.tar.gz')
            receipt = stage / 'package.json'
            files = {name: name.encode() for name in visit.FLAT_SOURCES}
            members = {name: identity(name.encode()) for name in MEMBERS}
            package = {'schema': visit.archives.SCHEMA, 'outcome': 'PASS', 'sourceRevision': PINS.revision,
                       'tree': PINS.tree, 'variant': visit.archives.VARIANT, 'archive': identity(b'optional'),
                       'ordinary': identity(b'ordinary'), 'members': members,
                       'crossChecks': list(visit.archives.CROSS_CHECKS)}
            pins = replace(PINS, archive=package['archive']['sha256'], ordinary=package['ordinary']['sha256'],
                           desktop=members['kareero']['sha256'], cli=members['kareero-cli']['sha256'],
                           receiver=members['kareero-listing-host']['sha256'],
                           connection_secret=members['kareero-connection-secret']['sha256'],
                           driver=visit.source_digest(files))
            archive.write_bytes(b'optional')
            receipt.write_text(json.dumps(package))
            for name, raw in files.items():
                (stage / name).write_bytes(raw)
            for leaf in stage.iterdir():
                if leaf != home:
                    leaf.chmod(0o440)
            # The sealed stage is root-owned in the actual service. This test
            # uses the current synthetic owner when run in CI or a test sandbox.
            owner = stage.stat().st_uid
            with patch.object(visit, 'witness', wraps=visit.witness), \
                 patch.object(visit.os, 'getegid', return_value=stage.stat().st_gid):
                if owner != 0:
                    with self.assertRaises(RuntimeError):
                        visit.verify_stage(home, archive, receipt, pins)
                    return
                self.assertEqual(visit.verify_stage(home, archive, receipt, pins), package)
                original = stage / visit.FLAT_SOURCES[0]
                original.chmod(0o640)
                with self.assertRaises(RuntimeError):
                    visit.verify_stage(home, archive, receipt, pins)
                original.write_bytes(b'changed source')
                original.chmod(0o440)
                with self.assertRaises(RuntimeError):
                    visit.verify_stage(home, archive, receipt, pins)
                original.chmod(0o640)
                original.write_bytes(files[original.name])
                original.chmod(0o440)
                extra = stage / 'unexpected'
                extra.write_text('extra')
                with self.assertRaises(RuntimeError):
                    visit.verify_stage(home, archive, receipt, pins)

    def test_changed_installation_is_distinct_from_ordinary_today_data(self):
        with tempfile.TemporaryDirectory() as temporary:
            home = Path(temporary)
            bin_dir, root, apps = installed_paths(home)
            activation = root / 'activations' / ('a' * 32)
            payload = root / 'releases' / PINS.revision
            old_umask = os.umask(0o077)
            try:
                for directory in (bin_dir, apps, activation, payload):
                    directory.mkdir(mode=0o700, parents=True, exist_ok=True)
                (root / '.installation').write_text('owner')
                (activation / 'selection.json').write_text('selection')
                (root / 'current').symlink_to('activations/' + activation.name)
                (activation / 'payload').symlink_to(payload)
                (apps / 'com.ejupilabs.kareero.desktop').write_text('menu')
                for name in MEMBERS:
                    member = payload / name
                    member.write_bytes(name.encode())
                    if name in EXECUTABLES:
                        member.chmod(0o700)
                for name, target in {'kareero': 'kareero', 'kareero-cli': 'kareero-cli',
                                     'kareero-distribution': 'linux_install.py',
                                     'kareero-connection-secret': 'kareero-connection-secret'}.items():
                    (bin_dir / name).symlink_to(root / 'current' / 'payload' / target)
            finally:
                os.umask(old_umask)
            members = {name: identity(name.encode()) for name in MEMBERS}
            before = visit.snapshot_installation(home, PINS.revision, members)
            workspace = home / '.local/share/com.ejupilabs.kareero'
            workspace.mkdir(mode=0o700)
            (workspace / 'goals.sqlite3').write_text('today')
            self.assertEqual(visit.snapshot_installation(home, PINS.revision, members), before)
            stray = root / 'stray'
            stray.touch()
            with self.assertRaises(RuntimeError):
                visit.snapshot_installation(home, PINS.revision, members)
            stray.unlink()
            with (payload / 'kareero').open('wb') as stream:
                stream.write(b'changed')
            with self.assertRaises(RuntimeError):
                visit.snapshot_installation(home, PINS.revision, members)


class Orchestration(unittest.TestCase):
    def test_passive_success_precedes_the_one_graphical_child_and_retirement(self):
        case = visit.CASES[0]
        progress = {}
        report = {'members': {}}
        exact = visit.passive_result(PINS)
        order = []
        with patch.object(visit.passive, 'account_home', return_value=HOME), \
             patch.object(visit.passive, 'run', side_effect=lambda *args: order.append('passive') or exact), \
             patch.object(visit.passive, 'only_verifier', side_effect=lambda: order.append('alone')), \
             patch.object(visit, 'verify_stage', return_value=report), \
             patch.object(visit, 'snapshot_installation', side_effect=lambda *args: order.append('snapshot') or {}), \
             patch.object(visit, 'run_session', side_effect=lambda *args: order.append('graphics') or
                          visit.desktop_result(PINS, case)) as child:
            result = visit.run_visit(ARCHIVE, RECEIPT, PINS, case, progress)
            self.assertEqual(result, visit.expected_result(PINS, case))
            child.assert_called_once()
        self.assertLess(order.index('passive'), order.index('graphics'))
        self.assertEqual(order.count('snapshot'), 2)
        self.assertEqual(order[-1], 'alone')

    def test_passive_incomplete_or_wrong_receipt_cannot_open_a_desktop(self):
        for invalid in ({}, {**visit.passive_result(PINS), 'outcome': 'INCOMPLETE'}):
            with patch.object(visit.passive, 'account_home', return_value=HOME), \
                 patch.object(visit.passive, 'run', return_value=invalid), \
                 patch.object(visit.passive, 'only_verifier'), \
                 patch.object(visit, 'verify_stage', return_value={'members': {}}), \
                 patch.object(visit, 'run_session') as child, self.assertRaises(RuntimeError):
                visit.run_visit(ARCHIVE, RECEIPT, PINS, visit.CASES[0], {})
            child.assert_not_called()

    def test_graphical_receipt_and_original_installation_are_both_required(self):
        case = visit.CASES[0]
        for child_result, after in ((visit.desktop_result(PINS, visit.CASES[1]), {}),
                                    (visit.desktop_result(PINS, case), {'changed': True})):
            with patch.object(visit.passive, 'account_home', return_value=HOME), \
                 patch.object(visit.passive, 'run', return_value=visit.passive_result(PINS)), \
                 patch.object(visit.passive, 'only_verifier'), \
                 patch.object(visit, 'verify_stage', return_value={'members': {}}), \
                 patch.object(visit, 'snapshot_installation', side_effect=({}, after)), \
                 patch.object(visit, 'run_session', return_value=child_result), self.assertRaises(RuntimeError):
                visit.run_visit(ARCHIVE, RECEIPT, PINS, case, {})

    def test_desktop_observation_wraps_the_single_visit_and_cold_record_check(self):
        for case in visit.CASES:
            create = case == 'create-workspace'
            marked = []
            sample = Mock()
            observer = Mock()
            observer.before_activation.side_effect = lambda: marked.append('choice')
            observer.after_exit.side_effect = lambda flag: marked.append(('records', flag))

            @contextmanager
            def observation(home):
                self.assertEqual(home, HOME)
                marked.append('watch')
                yield observer
                marked.append('watch-closed')

            @contextmanager
            def resources():
                yield sample

            def window(launcher, digest, selected, before, mark):
                self.assertEqual(launcher, HOME / '.local/bin/kareero')
                self.assertEqual(digest, PINS.desktop)
                self.assertIs(selected, create)
                self.assertIs(mark, sample)
                before()
                marked.append('desktop-closed')
                return visit.window_observations(case)

            with patch.object(visit.passive, 'account_home', return_value=HOME), \
                 patch.object(visit, 'verify_stage', return_value={'members': {}}), \
                 patch.object(visit.records, 'FirstWorkspace', side_effect=observation), \
                 patch.object(visit.resources, 'observe_resources', side_effect=resources), \
                 patch.object(visit.windows, 'visit', side_effect=window) as launch:
                result = visit.run_desktop(ARCHIVE, RECEIPT, PINS, case, {})
            self.assertEqual(result, visit.desktop_result(PINS, case))
            launch.assert_called_once()
            self.assertEqual(marked, ['watch', 'choice', 'desktop-closed', ('records', create), 'watch-closed'])


if __name__ == '__main__':
    unittest.main()
