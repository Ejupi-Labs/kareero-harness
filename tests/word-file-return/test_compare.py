"""Offline controls for source binding, isolated retirement and export."""
from hashlib import sha256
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
                    self.assertEqual(args[-4:], ('campaign', 'regular', 'keyboard', 'direct'))
                    (root / 'result' / 'status').write_bytes(
                        b'{"phase":"load-first-asset","reason":"pending"}\n')
                    raise subprocess.CalledProcessError(52, args)

                with (patch.object(compare, 'command', side_effect=command),
                      patch.object(Path, 'is_mount', return_value=mounted),
                      self.assertRaises(compare.Stopped) as stopped):
                    compare.run_private(root, root / 'renderer', ('campaign', 'regular', 'keyboard', 'direct'))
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
                       'GITHUB_RUN_ATTEMPT': '1', 'WORD_FILE_VERIFIER_REVISION': head,
                       'GITHUB_WORKFLOW_SHA': head, 'GITHUB_WORKFLOW_REF':
                       'Ejupi-Labs/kareero-harness/.github/workflows/check.yml@refs/heads/' + compare.BRANCH}
        campaign = compare.SUBJECTS['campaign']
        def git(_folder, *args):
            if args == ('rev-parse', 'HEAD'): return head
            if args == ('status', '--porcelain', '--ignored'): return ''
            if args == ('rev-parse', campaign[0] + '^{tree}'): return campaign[1]
            if args == ('rev-parse', 'refs/remotes/origin/main'): return compare.MAIN
            if args == ('rev-parse', 'refs/remotes/origin/recover-wording-when-the-saved-cv-changes'): return campaign[0]
            if args[:2] == ('merge-base', '--is-ancestor'): return ''
            raise AssertionError(args)
        with patch.dict(compare.os.environ, environment, clear=True), patch.object(compare, 'git', side_effect=git):
            self.assertEqual(compare.identity(), head)
            for field, value in (('GITHUB_SHA', 'b' * 40), ('GITHUB_REF', 'refs/heads/main'),
                                 ('GITHUB_WORKFLOW_SHA', 'e' * 40), ('WORD_FILE_VERIFIER_REVISION', 'f' * 40),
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
                        compare.run_private(Path(temporary), Path('/synthetic'), ('campaign', 'regular', 'keyboard', 'agent'))
                    if expected:
                        self.assertEqual(str(caught.exception), expected)
                    read.assert_not_called()
        with tempfile.TemporaryDirectory() as temporary, patch.object(compare, 'command'), \
             patch.object(Path, 'is_mount', return_value=True), patch.object(compare.receipt, 'read_case') as read:
            with self.assertRaises(compare.Stopped):
                compare.run_private(Path(temporary), Path('/synthetic'), ('campaign', 'regular', 'keyboard', 'agent'))
            read.assert_not_called()

    def test_failed_or_wrong_case_is_never_exported(self):
        for failure in (compare.Stopped('keyboard-direct-refused'), compare.receipt.ReceiptError('unconfirmed')):
            with self.subTest(failure=type(failure)), tempfile.TemporaryDirectory() as temporary:
                root = Path(temporary)
                with patch.object(compare, 'REPO', root), patch.object(compare, 'identity', return_value='a' * 40), \
                     patch.object(compare, 'build'), patch.object(compare, 'verify_run', side_effect=failure), \
                     patch('builtins.print'):
                    self.assertEqual(compare.main(['campaign', 'regular', 'keyboard']), 1)
                self.assertFalse((root / 'checked-frames').exists())
                self.assertFalse((root / 'checked-direct-only').exists())

    def test_require_both_replies_for_the_same_method_and_fresh_frames(self):
        versions = {'gtk': '3.24.0', 'webkit': '2.46.0'}

        def run(_root, _app, args):
            product, size, method, reply = args
            from test_receipt import bridge
            return ({'versions': versions, 'product': product, 'size': size, 'method': method, 'reply': reply,
                     'bridge': bridge(reply), 'outcome': compare.receipt.visit.OUTCOMES[reply]},
                    {name: (method + reply + name).encode()
                     for name in compare.receipt.files_for(reply) if name.endswith('.png')})

        for method in ('keyboard', 'pointer'):
            with (self.subTest(method=method), tempfile.TemporaryDirectory() as temporary,
                  patch.object(compare, 'check_app') as check,
                  patch.object(compare, 'run_private', side_effect=run) as private):
                files = compare.verify_run('campaign', 'compact', method, Path(temporary), 'a' * 40)
                self.assertEqual(private.call_count, 2)
                self.assertEqual([call.args[-1] for call in private.call_args_list],
                                 [('campaign', 'compact', method, reply) for reply in ('direct', 'agent')])
                self.assertNotEqual(private.call_args_list[0].args[0], private.call_args_list[1].args[0])
                self.assertEqual(check.call_count, 3)
                self.assertEqual(len(files), 9)
                for reply in ('direct', 'agent'):
                    for frame in compare.receipt.visit.FRAMES[reply]:
                        self.assertIn(f'{method}-{reply}-{frame}.png', files)
                report = json.loads(files['report.json'])
                self.assertEqual(report['schema'], 'word-file-return-input-v1')
                self.assertEqual(report['subject'], compare.SUBJECTS['campaign'][0])
                self.assertEqual((report['product'], report['size'], report['method']), ('campaign', 'compact', method))
                self.assertEqual(set(report['visits']), {method + '-direct', method + '-agent'})
                self.assertEqual(report['frames'],
                                 {name: digest(raw) for name, raw in files.items() if name != 'report.json'})

        def refuse_agent(case, app, args):
            if args[-1] == 'direct':
                return run(case, app, args)
            verified = case.parent / 'verified-direct'
            self.assertTrue((verified / 'report.json').is_file())
            raise compare.Stopped('refused')

        with (tempfile.TemporaryDirectory() as temporary,
              patch.object(compare, 'REPO', Path(temporary)),
              patch.object(compare, 'identity', return_value='a' * 40),
              patch.object(compare, 'build'), patch.object(compare, 'check_app'),
              patch.object(compare, 'run_private', side_effect=refuse_agent),
              patch('builtins.print') as output):
            self.assertEqual(compare.main(['campaign', 'regular', 'keyboard']), 1)
            output.assert_called_once_with('Word file check stopped at keyboard-agent-refused')
            self.assertFalse((Path(temporary) / 'checked-frames').exists())
            saved = Path(temporary) / 'checked-direct-only'
            record = json.loads((saved / 'report.json').read_bytes())
            self.assertEqual(record['schema'], 'word-file-direct-only-v1')
            self.assertIs(record['complete'], False)
            self.assertEqual((record['phase'], record['outcome']), ('direct', 'save-unknown'))
            self.assertEqual(set(record['visits']), {'keyboard-direct'})
            expected = {'keyboard-direct-' + n + '.png' for n in compare.receipt.visit.FRAMES['direct']}
            self.assertEqual({p.name for p in saved.iterdir()}, expected | {'report.json'})
            self.assertEqual(record['frames'], {n: digest((saved / n).read_bytes()) for n in expected})

        def crossed(*args):
            report, files = run(*args)
            if report['reply'] == 'agent':
                if field == 'identity':
                    report['bridge']['identity']['fileVersionId'] = 'another-file'
                elif field == 'save':
                    report['bridge']['saves'] = 1
                elif field == 'frame':
                    files['other.png'] = files.pop('confirmed.png')
                elif field == 'absent':
                    files.pop('confirmed.png')
                else:
                    report[field] = replacement
            return report, files

        for field, replacement in (('method', 'pointer'), ('size', 'compact'), ('product', 'original'),
                                   ('reply', 'direct'), ('frame', None), ('absent', None),
                                   ('identity', None), ('save', None), ('outcome', 'save-unknown'),
                                   ('versions', {'gtk': '3.25.0', 'webkit': '2.46.0'})):
            with (self.subTest(field=field), tempfile.TemporaryDirectory() as temporary,
                  patch.object(compare, 'check_app'), patch.object(compare, 'run_private', side_effect=crossed),
                  self.assertRaises(compare.Stopped)):
                compare.verify_run('campaign', 'regular', 'keyboard', Path(temporary), 'a' * 40)

        with patch.object(compare, 'run_private') as private, self.assertRaises(compare.Stopped):
            compare.verify_run('campaign', 'regular', 'unknown', Path('.'), 'a' * 40)
        private.assert_not_called()
