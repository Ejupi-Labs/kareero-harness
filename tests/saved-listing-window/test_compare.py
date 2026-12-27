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
                    self.assertEqual(args[-3:], ('changed', 'doubled-dark', 'complete'))
                    (root / 'result' / 'status').write_bytes(
                        b'{"phase":"load-first-asset","reason":"pending"}\n')
                    raise subprocess.CalledProcessError(52, args)

                with (patch.object(compare, 'command', side_effect=command),
                      patch.object(Path, 'is_mount', return_value=mounted),
                      self.assertRaises(compare.Stopped) as stopped):
                    compare.run_private(root, root / 'renderer', ('changed', 'doubled-dark', 'complete'))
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
        environment = {'GITHUB_SHA': head, 'GITHUB_REPOSITORY': 'Ejupi-Labs/kareero-harness',
                       'GITHUB_EVENT_NAME': 'workflow_dispatch', 'GITHUB_REF': 'refs/heads/' + compare.BRANCH,
                       'GITHUB_RUN_ATTEMPT': '1', 'LISTING_VERIFIER_REVISION': head,
                       'GITHUB_WORKFLOW_SHA': head, 'GITHUB_WORKFLOW_REF':
                       'Ejupi-Labs/kareero-harness/.github/workflows/check.yml@refs/heads/' + compare.BRANCH}
        orig, changed = compare.SUBJECTS['original'], compare.SUBJECTS['changed']
        def git(_folder, *args):
            if args == ('rev-parse', 'HEAD'): return head
            if args == ('status', '--porcelain', '--ignored'): return ''
            if args == ('rev-parse', orig[0] + '^{tree}'): return orig[1]
            if args == ('rev-parse', changed[0] + '^{tree}'): return changed[1]
            if args == ('rev-parse', 'refs/remotes/origin/main'): return '1e1c0283c384a00a813aca289fb4168a376cd324'
            if args == ('rev-parse', 'refs/remotes/origin/resume-a-goal-or-review-a-browser-listing'): return changed[0]
            if args[:2] == ('merge-base', '--is-ancestor'): return ''
            raise AssertionError(args)
        with patch.dict(compare.os.environ, environment, clear=True), patch.object(compare, 'git', side_effect=git):
            self.assertEqual(compare.identity(), head)
            for field, value in (('GITHUB_SHA', 'b' * 40), ('GITHUB_REF', 'refs/heads/main'),
                                 ('GITHUB_WORKFLOW_SHA', 'e' * 40), ('LISTING_VERIFIER_REVISION', 'f' * 40),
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
                        compare.run_private(Path(temporary), Path('/synthetic'), ('original', 'light', 'forward'))
                    if expected:
                        self.assertEqual(str(caught.exception), expected)
                    read.assert_not_called()
        with tempfile.TemporaryDirectory() as temporary, patch.object(compare, 'command'), \
             patch.object(Path, 'is_mount', return_value=True), patch.object(compare.receipt, 'read_case') as read:
            with self.assertRaises(compare.Stopped):
                compare.run_private(Path(temporary), Path('/synthetic'), ('original', 'light', 'forward'))
            read.assert_not_called()

    def test_failed_or_wrong_case_is_never_exported(self):
        for failure in (compare.Stopped('changed-refused'), compare.receipt.ReceiptError('unconfirmed')):
            with self.subTest(failure=type(failure)), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                with patch.object(compare, 'REPO', root), patch.object(compare, 'identity', return_value='a' * 40), \
                     patch.object(compare, 'build'), patch.object(compare, 'verify_run', side_effect=failure), \
                     patch('builtins.print'):
                    self.assertEqual(compare.main(['changed', 'light', 'complete']), 1)
                self.assertFalse((root / 'checked-frames').exists())

    def test_bind_each_scope_to_the_selected_asset_inventory_and_appearance(self):
        for product, (revision, tree, inventory) in compare.SUBJECTS.items():
            for appearance, scope in combinations(compare.APPEARANCES, compare.SCOPES):
                with self.subTest(product=product, appearance=appearance, scope=scope), tempfile.TemporaryDirectory() as work:
                    folder = Path(work)
                    visit = {'schema': 'saved-listing-window-v3', 'scope': scope,
                             'product': product, 'appearance': appearance,
                             'inventory': inventory, 'outcome': 'observed'}
                    frames = {name: name.encode() for name in compare.receipt.files_for(scope) if name.endswith('.png')}
                    self.assertEqual(len(frames), 3 if scope == 'forward' else 4)
                    self.assertEqual('reverse-assess.png' in frames, scope == 'complete')
                    with patch.object(compare, 'check_app') as check, \
                         patch.object(compare, 'run_private', return_value=(visit, frames.copy())) as run:
                        result = compare.verify_run(product, appearance, scope, folder, 'b' * 40)
                    check.assert_called_with(folder / 'renderer', inventory)
                    self.assertEqual(check.call_count, 2)
                    run.assert_called_once()
                    self.assertEqual(run.call_args.args[1:], (folder / 'renderer', (product, appearance, scope)))
                    report = json.loads(result.pop('report.json'))
                    self.assertEqual(report['frames'], {k: digest(v) for k, v in frames.items()})
                    self.assertEqual(report['subject'], revision)
                    self.assertEqual(report['tree'], tree)
                    self.assertEqual(report['scope'], scope)
                    self.assertEqual(report['visit'], visit)
                    self.assertEqual(result, frames)

    def test_never_mix_the_other_title_appearance_or_incomplete_views(self):
        inventory = compare.SUBJECTS['changed'][2]
        visit = {'schema': 'saved-listing-window-v3', 'scope': 'complete',
                 'product': 'changed', 'appearance': 'light', 'inventory': inventory, 'outcome': 'observed'}
        frames = {name: name.encode() for name in compare.receipt.files_for('complete') if name.endswith('.png')}
        for changes, files in (({'product': 'original'}, frames),
                               ({'scope': 'forward'}, frames),
                               ({'schema': 'saved-listing-window-v2'}, frames),
                               ({'appearance': 'doubled-dark'}, frames),
                               ({'inventory': compare.SUBJECTS['original'][2]}, frames),
                               ({'outcome': 'failed'}, frames),
                               ({}, dict(list(frames.items())[1:])),
                               ({}, {**frames, 'extra.png': b'extra'})):
            with self.subTest(changes=list(changes), length=len(files)), \
                 tempfile.TemporaryDirectory() as work, patch.object(compare, 'check_app'), \
                 patch.object(compare, 'run_private', return_value=({**visit, **changes}, files)), \
                 self.assertRaises(compare.Stopped):
                compare.verify_run('changed', 'light', 'complete', Path(work), 'c' * 40)


    def test_require_the_exact_forward_end_even_with_a_valid_longer_visit(self):
        visit = {'schema': 'saved-listing-window-v3', 'scope': 'forward', 'product': 'changed',
                 'appearance': 'light', 'inventory': compare.SUBJECTS['changed'][2], 'outcome': 'observed'}
        completed = {name: b'frame' for name in compare.receipt.files_for('complete') if name.endswith('.png')}
        for scope in ('forward', 'unexpected'):
            with self.subTest(scope=scope), tempfile.TemporaryDirectory() as work, \
                 patch.object(compare, 'check_app'), \
                 patch.object(compare, 'run_private', return_value=(visit, completed)) as acquire, \
                 self.assertRaises(compare.Stopped):
                compare.verify_run('changed', 'light', scope, Path(work), 'c' * 40)
            self.assertEqual(acquire.call_count, int(scope == 'forward'))


if __name__ == '__main__':
    unittest.main()
