"""Offline controls for source binding, isolated retirement and export."""
from hashlib import sha256
from itertools import product as combinations
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import compare


def digest(value):
    return sha256(value).hexdigest()


class ComparisonTests(unittest.TestCase):
    def test_only_the_eight_reviewed_scope_selectors(self):
        lines = (compare.HERE / 'scope.sh').read_text().splitlines()
        start = lines.index('[[ $files == /* && $app == /* && $case_root == /* ]]') + 1
        selector = lines[start:start + 3]
        # Exercise only these literal predicates, never the privileged runner.
        self.assertEqual(selector, ['[[ $1 == before || $1 == current ]]',
                                    '[[ $2 == light || $2 == doubled-dark ]]',
                                    '[[ $3 == campaign || $3 == panta ]]'])
        matrix = set(combinations(('before', 'current'), ('light', 'doubled-dark'), ('campaign', 'panta')))
        for case in combinations(('before', 'current', 'other'), ('light', 'doubled-dark', 'dark'),
                                 ('campaign', 'panta', '')):
            result = subprocess.run(['/bin/bash', '-euc', '\n'.join(selector), '--', *case], env={})
            self.assertEqual(result.returncode, 0 if case in matrix else 1, case)

    def test_reads_viewer_failure_only_after_retirement_with_exact_case(self):
        for mounted, expected in ((False, 'load-first-asset-viewer-trap'), (True, 'retirement')):
            with self.subTest(mounted=mounted), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary).resolve()

                def command(args, folder, timeout):
                    self.assertEqual(folder, root)
                    self.assertEqual(timeout, 160)
                    self.assertEqual(args[-3:], ('current', 'doubled-dark', 'panta'))
                    (root / 'result' / 'status').write_bytes(
                        b'{"phase":"load-first-asset","reason":"pending"}\n')
                    raise subprocess.CalledProcessError(52, args)

                with (patch.object(compare, 'command', side_effect=command),
                      patch.object(Path, 'is_mount', return_value=mounted),
                      self.assertRaises(compare.Stopped) as stopped):
                    compare.run_private(root, root / 'renderer', ('current', 'doubled-dark', 'panta'))
                self.assertEqual(str(stopped.exception), expected)

    def test_exact_renderer_inventory_rejects_swapped_extra_and_links(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / 'assets').mkdir()
            (root / 'index.html').write_bytes(b'html')
            (root / 'assets' / 'app.js').write_bytes(b'before')
            inventory = {'index.html': digest(b'html'), 'assets/app.js': digest(b'before')}
            compare.check_app(root, inventory)
            with self.assertRaises(compare.Stopped):
                compare.check_app(root, {**inventory, 'assets/app.js': digest(b'current')})
            (root / 'assets' / 'extra').write_bytes(b'extra')
            with self.assertRaises(compare.Stopped):
                compare.check_app(root, inventory)
            (root / 'assets' / 'extra').unlink()
            (root / 'assets' / 'app.js').unlink()
            (root / 'assets' / 'app.js').symlink_to(root / 'index.html')
            with self.assertRaises(compare.Stopped):
                compare.check_app(root, inventory)

    def test_identity_rejects_wrong_event_head_tree_ancestry_or_branch(self):
        head = 'a' * 40
        environment = {'GITHUB_REPOSITORY_OWNER': 'Ejupi-Labs',
                       'GITHUB_SHA': head, 'GITHUB_REPOSITORY': 'Ejupi-Labs/kareero-harness',
                       'GITHUB_EVENT_NAME': 'workflow_dispatch', 'GITHUB_REF': 'refs/heads/' + compare.BRANCH,
                       'GITHUB_RUN_ATTEMPT': '1', 'LETTER_VERIFIER_REVISION': head,
                       'GITHUB_WORKFLOW_SHA': head, 'LETTER_VERIFIER_WORKFLOW': head, 'GITHUB_WORKFLOW_REF':
                       'Ejupi-Labs/kareero-harness/.github/workflows/check.yml@refs/heads/' + compare.BRANCH}
        orig, changed = compare.SUBJECTS['before'], compare.SUBJECTS['current']
        def git(_folder, *args):
            if args == ('rev-parse', 'HEAD'): return head
            if args == ('status', '--porcelain', '--ignored'): return ''
            if args == ('rev-parse', orig[0] + '^{tree}'): return orig[1]
            if args == ('rev-parse', changed[0] + '^{tree}'): return changed[1]
            if args == ('rev-parse', 'refs/remotes/origin/main'): return '1e1c0283c384a00a813aca289fb4168a376cd324'
            if args == ('rev-parse', 'refs/remotes/origin/feature/check-the-letter-sources-under-the-current-applicant'): return changed[0]
            if args == ('rev-parse', 'refs/remotes/origin/' + compare.BRANCH): return head
            if args[:2] == ('merge-base', '--is-ancestor'): return ''
            raise AssertionError(args)
        with patch.dict(compare.os.environ, environment, clear=True), patch.object(compare, 'git', side_effect=git):
            self.assertEqual(compare.identity(), head)
            for field, value in (('GITHUB_SHA', 'b' * 40), ('GITHUB_REF', 'refs/heads/main'),
                                 ('GITHUB_WORKFLOW_SHA', 'e' * 40), ('LETTER_VERIFIER_REVISION', 'f' * 40),
                                 ('GITHUB_WORKFLOW_REF', 'other'), ('GITHUB_REPOSITORY_OWNER', 'elsewhere'),
                                 ('GITHUB_RUN_ATTEMPT', '2'), ('GITHUB_EVENT_NAME', 'push')):
                with self.subTest(field=field), patch.dict(compare.os.environ, {field: value}), self.assertRaises(compare.Stopped):
                    compare.identity()
            with patch.object(compare, 'git', side_effect=subprocess.CalledProcessError(1, 'git')):
                with self.assertRaises(subprocess.CalledProcessError):
                    compare.identity()

    def test_only_a_complete_export_becomes_visible(self):
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work)
            out = folder / 'checked-frames'
            with self.assertRaises(compare.Stopped):
                compare.publish(out, {'report.json': b'{}', '../outside.png': b'invalid'})
            self.assertFalse(list(folder.iterdir()))
            compare.publish(out, {'report.json': b'{}', 'pending.png': b'example'})
            self.assertEqual({p.name for p in out.iterdir()}, {'report.json', 'pending.png'})
            with self.assertRaises(compare.Stopped):
                compare.publish(out, {'report.json': b'other'})
            self.assertEqual((out / 'report.json').read_bytes(), b'{}')

    def test_timeout_failed_scope_and_unretired_root_never_read_result(self):
        for failure, expected in ((subprocess.CalledProcessError(42, 'scope'), 'display-retirement'),
                                  (subprocess.CalledProcessError(99, 'scope'), 'retirement'),
                                  (subprocess.TimeoutExpired('scope', 160), None)):
            with self.subTest(failure=failure), tempfile.TemporaryDirectory() as temporary:
                with patch.object(compare, 'command', side_effect=failure), \
                     patch.object(compare.receipt, 'read_case') as read:
                    with self.assertRaises(compare.Stopped if expected else subprocess.TimeoutExpired) as caught:
                        compare.run_private(Path(temporary), Path('/synthetic'), ('before', 'light', 'campaign'))
                    if expected:
                        self.assertEqual(str(caught.exception), expected)
                    read.assert_not_called()
        with tempfile.TemporaryDirectory() as temporary, patch.object(compare, 'command'), \
             patch.object(Path, 'is_mount', return_value=True), patch.object(compare.receipt, 'read_case') as read:
            with self.assertRaises(compare.Stopped):
                compare.run_private(Path(temporary), Path('/synthetic'), ('before', 'light', 'campaign'))
            read.assert_not_called()

    def test_failed_or_wrong_case_is_never_exported(self):
        for failure in (compare.Stopped('changed-refused'), compare.receipt.ReceiptError('unconfirmed')):
            with self.subTest(failure=type(failure)), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                with patch.object(compare, 'REPO', root), patch.object(compare, 'identity', return_value='a' * 40), \
                     patch.object(compare, 'build'), patch.object(compare, 'verify_run', side_effect=failure) as run, \
                     patch.object(compare, 'pinned'), patch.dict(compare.os.environ, {
                         'LETTER_MODE': 'visit', 'GITHUB_JOB': 'letter-source-window'}), patch('builtins.print'):
                    self.assertEqual(compare.main(['current', 'doubled-dark', 'campaign']), 1)
                run.assert_called_once()
                self.assertFalse((root / 'checked-frames').exists())

    def test_all_eight_valid_visits_can_reach_a_build_with_reviewed_pins(self):
        revision, tree, _ = compare.SUBJECTS['current']
        files = {**compare.SUBJECTS['before'][2], 'index.html': 'f' * 64}
        for case in combinations(compare.SUBJECTS, compare.APPEARANCES, compare.SCOPES):
            with (self.subTest(case=case), tempfile.TemporaryDirectory() as work,
                  patch.object(compare, 'REPO', Path(work)), patch.object(compare, 'identity', return_value='a' * 40),
                  patch.dict(compare.SUBJECTS, current=(revision, tree, files)),
                  patch.object(compare, 'build', side_effect=compare.Stopped('fixture')) as build,
                  patch.dict(compare.os.environ, LETTER_MODE='visit', GITHUB_JOB='letter-source-window'),
                  patch('builtins.print')):
                self.assertEqual(compare.main(list(case)), 1)
                build.assert_called_once()

    def test_all_eight_visits_bind_distinct_subject_source_and_appearance(self):
        for product, appearance, source in combinations(compare.SUBJECTS, compare.APPEARANCES, compare.SCOPES):
            with self.subTest(product=product, appearance=appearance, source=source), tempfile.TemporaryDirectory() as work:
                revision, tree, inventory = compare.SUBJECTS[product]
                folder = Path(work)
                visit = {'schema': 'letter-source-window-v1', 'scope': source, 'product': product,
                         'appearance': appearance, 'inventory': inventory, 'outcome': 'observed'}
                frames = {name: name.encode() for name in compare.receipt.files_for(product, source) if name.endswith('.png')}
                with patch.object(compare, 'check_app') as check, \
                     patch.object(compare, 'run_private', return_value=(visit, frames.copy())) as run:
                    result = compare.verify_run(product, appearance, source, folder, 'b' * 40)
                self.assertEqual(check.call_count, 2)
                case = run.call_args.args[0]
                self.assertFalse(case.exists())
                run.assert_called_once_with(case, folder / 'renderer', (product, appearance, source))
                report = json.loads(result.pop('report.json'))
                self.assertEqual(report['frames'], {k: digest(v) for k, v in frames.items()})
                self.assertEqual((report['subject'], report['tree'], report['scope']), (revision, tree, source))
                self.assertEqual(result, frames)

    def test_never_mix_subject_source_appearance_or_incomplete_views(self):
        inventory = compare.SUBJECTS['current'][2]
        visit = {'schema': 'letter-source-window-v1', 'scope': 'campaign', 'product': 'current',
                 'appearance': 'light', 'inventory': inventory, 'outcome': 'observed'}
        frames = {name: name.encode() for name in compare.receipt.files_for('current', 'campaign') if name.endswith('.png')}
        for changes, files in (({'product': 'before'},frames), ({'scope': 'panta'},frames),
                               ({'appearance': 'doubled-dark'},frames), ({},dict(list(frames.items())[1:]))):
            with tempfile.TemporaryDirectory() as work, patch.object(compare,'check_app'), \
                 patch.object(compare,'run_private',return_value=({**visit,**changes},files)), self.assertRaises(compare.Stopped):
                compare.verify_run('current','light','campaign',Path(work),'c'*40)
        with patch.object(compare,'run_private') as enter, self.assertRaises(compare.Stopped):
            compare.verify_run('current','light','unknown',Path('/unused'),'c'*40)
        enter.assert_not_called()


if __name__ == '__main__':
    unittest.main()
