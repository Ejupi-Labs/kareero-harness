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
    def test_reads_viewer_failure_only_after_retirement_with_exact_case(self):
        for mounted, expected in ((False, 'load-first-asset-viewer-trap'), (True, 'retirement')):
            with self.subTest(mounted=mounted), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary).resolve()

                def command(args, folder, timeout):
                    self.assertEqual(folder, root)
                    self.assertEqual(timeout, 160)
                    self.assertEqual(args[-3:], ('changed', 'doubled-dark', 'changed'))
                    (root / 'result' / 'status').write_bytes(
                        b'{"phase":"load-first-asset","reason":"pending"}\n')
                    raise subprocess.CalledProcessError(52, args)

                with (patch.object(compare, 'command', side_effect=command),
                      patch.object(Path, 'is_mount', return_value=mounted),
                      self.assertRaises(compare.Stopped) as stopped):
                    compare.run_private(root, root / 'renderer', ('changed', 'doubled-dark', 'changed'))
                self.assertEqual(str(stopped.exception), expected)

    def test_exact_renderer_inventory_rejects_swapped_extra_and_links(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            (root / 'assets').mkdir()
            (root / 'index.html').write_bytes(b'html')
            (root / 'assets' / 'app.js').write_bytes(b'original')
            inventory = {'index.html': digest(b'html'), 'assets/app.js': digest(b'original')}
            compare.check_app(root, inventory)
            with self.assertRaises(compare.Stopped):
                compare.check_app(root, {**inventory, 'assets/app.js': digest(b'changed')})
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
        environment = {'GITHUB_REPOSITORY_OWNER': 'Ejupi-Labs', 'APPLICATION_VERIFIER_WORKFLOW': head,
                       'GITHUB_SHA': head, 'GITHUB_REPOSITORY': 'Ejupi-Labs/kareero-harness',
                       'GITHUB_EVENT_NAME': 'workflow_dispatch', 'GITHUB_REF': 'refs/heads/' + compare.BRANCH,
                       'GITHUB_RUN_ATTEMPT': '1', 'APPLICATION_VERIFIER_REVISION': head,
                       'GITHUB_WORKFLOW_SHA': head, 'GITHUB_WORKFLOW_REF':
                       'Ejupi-Labs/kareero-harness/.github/workflows/check.yml@refs/heads/' + compare.BRANCH}
        orig, changed = compare.SUBJECTS['original'], compare.SUBJECTS['changed']
        def git(_folder, *args):
            if args == ('rev-parse', 'refs/remotes/origin/' + compare.BRANCH): return head
            if args == ('rev-parse', 'HEAD'): return head
            if args == ('status', '--porcelain', '--ignored'): return ''
            if args == ('rev-parse', orig[0] + '^{tree}'): return orig[1]
            if args == ('rev-parse', changed[0] + '^{tree}'): return changed[1]
            if args == ('rev-parse', 'refs/remotes/origin/main'): return '89a8d0e713a95365553cfbf330c43d8ac29a8bdc'
            if args == ('rev-parse', 'refs/remotes/origin/feature/read-the-original-review-from-applications'): return changed[0]
            if args[:2] == ('merge-base', '--is-ancestor'): return ''
            raise AssertionError(args)
        with patch.dict(compare.os.environ, environment, clear=True), patch.object(compare, 'git', side_effect=git):
            self.assertEqual(compare.identity(), head)
            for field, value in (('GITHUB_SHA', 'b' * 40), ('GITHUB_REF', 'refs/heads/main'),
                                 ('GITHUB_WORKFLOW_SHA', 'e' * 40), ('APPLICATION_VERIFIER_REVISION', 'f' * 40),
                                 ('GITHUB_REPOSITORY_OWNER', 'elsewhere'), ('APPLICATION_VERIFIER_WORKFLOW', 'd' * 40),
                                 ('GITHUB_WORKFLOW_REF', 'other'),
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
                        compare.run_private(Path(temporary), Path('/synthetic'), ('original', 'light', 'original'))
                    if expected:
                        self.assertEqual(str(caught.exception), expected)
                    read.assert_not_called()
        with tempfile.TemporaryDirectory() as temporary, patch.object(compare, 'command'), \
             patch.object(Path, 'is_mount', return_value=True), patch.object(compare.receipt, 'read_case') as read:
            with self.assertRaises(compare.Stopped):
                compare.run_private(Path(temporary), Path('/synthetic'), ('original', 'light', 'original'))
            read.assert_not_called()

    def test_inventory_may_build_only_on_its_own_job_and_never_opens_a_display(self):
        rev = 'a' * 40
        inputs = {
            'index.html': '0' * 64, 'assets/index-ABCD1234.js': '1' * 64,
            'assets/index-ABCD1234.css': '2' * 64, 'assets/kareero-mark-ABCD1234.png': '3' * 64,
            'assets/vortex-ABCD1234.png': '4' * 64, 'assets/vortex-static-ABCD1234.png': '5' * 64,
        }
        for product, replica in combinations(compare.SUBJECTS, ('first', 'second')):
            with (self.subTest(product=product, replica=replica), tempfile.TemporaryDirectory() as work,
                  patch.object(compare, 'REPO', Path(work)), patch.object(compare, 'identity', return_value=rev),
                  patch.object(compare, 'build', return_value=inputs) as build,
                  patch.dict(compare.SUBJECTS, {product: (*compare.SUBJECTS[product][:2], {})}),
                  patch.object(compare, 'run_private') as display,
                  patch.dict(compare.os.environ, APPLICATION_MODE='inventory', GITHUB_JOB='original-application-inventory',
                             GITHUB_RUN_ID='12', GITHUB_WORKFLOW_REF='fixture')):
                self.assertEqual(compare.main(['inventory', product, replica]), 0)
                build.assert_called_once()
                self.assertEqual(build.call_args.kwargs, {'discovery': True})
                display.assert_not_called()
                path = Path(work) / 'checked-inventory'
                self.assertEqual([entry.name for entry in path.iterdir()], ['report.json'])
                report = json.loads((path / 'report.json').read_bytes())
                self.assertEqual((report['verifier'], report['subject'], report['tree'], report['replica']),
                                 (rev, *compare.SUBJECTS[product][:2], replica))
                self.assertEqual(report['inventory'], inputs)

    def test_no_visit_without_two_distinct_pins_and_the_specific_job(self):
        revision, tree, _ = compare.SUBJECTS['changed']
        original = {
            'index.html': '0' * 64, 'assets/index-ABCD1234.js': '1' * 64,
            'assets/index-ABCD1234.css': '2' * 64, 'assets/kareero-mark-ABCD1234.png': '3' * 64,
            'assets/vortex-ABCD1234.png': '4' * 64, 'assets/vortex-static-ABCD1234.png': '5' * 64,
        }
        for base, items in (({}, original), (original, {}), (original, original),
                            (original, dict(original, extra='f' * 64)),
                            (original, {**original, 'index.html': 'invalid'})):
            with (self.subTest(size=len(items)), patch.object(compare, 'identity', return_value='b' * 40),
                  patch.dict(compare.SUBJECTS, original=(*compare.SUBJECTS['original'][:2], base),
                             changed=(revision, tree, items)),
                  patch.dict(compare.os.environ, APPLICATION_MODE='visit', GITHUB_JOB='original-application-window'),
                  patch.object(compare, 'build') as build, patch('builtins.print')):
                self.assertEqual(compare.main(['original', 'light', 'original']), 1)
                build.assert_not_called()
        for mode, job, args in (
            ('inventory', 'original-application-window', ['original', 'light', 'original']),
            ('visit', 'original-application-inventory', ['changed', 'light', 'changed']),
            ('visit', 'original-application-window', ['inventory', 'original', 'first']),
            ('inventory', 'original-application-inventory', ['inventory', 'original', 'third']),
            ('inventory', 'original-application-inventory', ['inventory', 'unknown', 'first']),
        ):
            with (self.subTest(args=args), patch.object(compare, 'identity', return_value='b' * 40),
                  patch.object(compare, 'pinned'), patch.dict(compare.os.environ, APPLICATION_MODE=mode, GITHUB_JOB=job),
                  patch.object(compare, 'build') as build, patch('builtins.print')):
                self.assertEqual(compare.main(args), 1)
                build.assert_not_called()

    def test_only_the_four_reviewed_visits_reach_a_pinned_build(self):
        revision, tree, _ = compare.SUBJECTS['changed']
        original = {
            'index.html': '0' * 64, 'assets/index-ABCD1234.js': '1' * 64,
            'assets/index-ABCD1234.css': '2' * 64, 'assets/kareero-mark-ABCD1234.png': '3' * 64,
            'assets/vortex-ABCD1234.png': '4' * 64, 'assets/vortex-static-ABCD1234.png': '5' * 64,
        }
        files = {**original, 'index.html': 'f' * 64}
        for product, appearance, scope in combinations(compare.SUBJECTS, compare.APPEARANCES, compare.SCOPES):
            with (self.subTest(product=product, scope=scope), tempfile.TemporaryDirectory() as work,
                  patch.object(compare, 'REPO', Path(work)), patch.object(compare, 'identity', return_value='a' * 40),
                  patch.dict(compare.SUBJECTS, original=(*compare.SUBJECTS['original'][:2], original),
                             changed=(revision, tree, files)),
                  patch.object(compare, 'build', side_effect=compare.Stopped('fixture')) as build,
                  patch.dict(compare.os.environ, APPLICATION_MODE='visit', GITHUB_JOB='original-application-window'),
                  patch('builtins.print')):
                self.assertEqual(compare.main([product, appearance, scope]), 1)
                self.assertEqual(build.call_count, int(product == scope))

    def test_failed_or_wrong_case_is_never_exported(self):
        for failure in (compare.Stopped('changed-refused'), compare.receipt.ReceiptError('unconfirmed')):
            with self.subTest(failure=type(failure)), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                with patch.object(compare, 'REPO', root), patch.object(compare, 'identity', return_value='a' * 40), \
                     patch.dict(compare.os.environ, APPLICATION_MODE='visit', GITHUB_JOB='original-application-window'), \
                     patch.object(compare, 'pinned'), \
                     patch.object(compare, 'build'), patch.object(compare, 'verify_run', side_effect=failure), \
                     patch('builtins.print'):
                    self.assertEqual(compare.main(['changed', 'light', 'changed']), 1)
                self.assertFalse((root / 'checked-frames').exists())

    def test_bind_each_product_to_its_own_scope_and_appearance(self):
        for product, (revision, tree, inventory) in compare.SUBJECTS.items():
            for appearance in compare.APPEARANCES:
                with self.subTest(product=product, appearance=appearance), tempfile.TemporaryDirectory() as work:
                    folder = Path(work)
                    visit = {'schema': 'original-application-window-v1', 'scope': product,
                             'product': product, 'appearance': appearance,
                             'inventory': inventory, 'outcome': 'observed'}
                    frames = {name: name.encode() for name in compare.receipt.files_for(product) if name.endswith('.png')}
                    self.assertEqual(len(frames), len(compare.visit.SCOPES[product]))
                    with patch.object(compare, 'check_app') as check, \
                         patch.object(compare, 'run_private', return_value=(visit, frames.copy())) as run:
                        result = compare.verify_run(product, appearance, product, folder, 'b' * 40)
                    self.assertEqual(check.call_count, 2)
                    case = run.call_args.args[0]
                    self.assertIsInstance(case, Path)
                    self.assertEqual(case.parent, folder)
                    self.assertFalse(case.exists())
                    run.assert_called_once_with(case, folder / 'renderer', (product, appearance, product))
                    report = json.loads(result.pop('report.json'))
                    self.assertEqual(report['schema'], 'original-application-actions-v1')
                    self.assertEqual(report['frames'], {k: digest(v) for k, v in frames.items()})
                    self.assertEqual((report['subject'], report['tree'], report['scope']), (revision, tree, product))
                    self.assertEqual(report['visit'], visit)
                    self.assertEqual(result, frames)

    def test_never_mix_subject_scope_appearance_or_incomplete_views(self):
        inventory = compare.SUBJECTS['changed'][2]
        visit = {'schema': 'original-application-window-v1', 'scope': 'changed', 'product': 'changed',
                 'appearance': 'light', 'inventory': inventory, 'outcome': 'observed'}
        frames = {name: name.encode() for name in compare.receipt.files_for('changed') if name.endswith('.png')}
        for changes, files in (({'product': 'original'}, frames), ({'scope': 'original'}, frames),
                               ({'schema': 'original-application-window-v0'}, frames), ({'appearance': 'doubled-dark'}, frames),
                               ({'inventory': {'foreign': '1' * 64}}, frames), ({'outcome': 'failed'}, frames),
                               ({}, dict(list(frames.items())[1:])), ({}, {**frames, 'extra.png': b'extra'})):
            with self.subTest(changes=list(changes), length=len(files)), tempfile.TemporaryDirectory() as work, \
                 patch.object(compare, 'check_app'), patch.object(compare, 'run_private', return_value=({**visit, **changes}, files)), \
                 self.assertRaises(compare.Stopped):
                compare.verify_run('changed', 'light', 'changed', Path(work), 'c' * 40)

    def test_rejects_crossed_scopes_before_entering_a_private_visit(self):
        for subject, scope in (('original', 'changed'), ('changed', 'original'), ('changed', 'unexpected')):
            with self.subTest(subject=subject, scope=scope), tempfile.TemporaryDirectory() as work, \
                 patch.object(compare, 'run_private') as acquire, self.assertRaises(compare.Stopped):
                compare.verify_run(subject, 'light', scope, Path(work), 'c' * 40)
            acquire.assert_not_called()


if __name__ == '__main__':
    unittest.main()
