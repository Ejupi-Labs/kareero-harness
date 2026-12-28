"""Offline checks for independent renderer inventories and visit admission."""
from hashlib import sha256
from itertools import product
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import compare


HEAD = 'a' * 40
WORKFLOW = 'Ejupi-Labs/kareero-harness/.github/workflows/check.yml@refs/heads/' + compare.BRANCH
ENV = {'GITHUB_WORKFLOW_REF': WORKFLOW, 'GITHUB_JOB': 'letter-source-inventory',
       'GITHUB_RUN_ID': '123', 'LETTER_MODE': 'inventory'}


class InventoryTests(unittest.TestCase):
    def test_only_regular_bounded_renderer_members(self):
        with tempfile.TemporaryDirectory() as work:
            root = Path(work)
            (root / 'assets').mkdir()
            expected = {}
            for name in compare.SUBJECTS['before'][2]:
                (root / name).write_bytes(name.encode())
                expected[name] = sha256(name.encode()).hexdigest()
            self.assertEqual(compare.discover(root), expected)
            extra = root / 'extra'
            extra.write_bytes(b'unknown')
            with self.assertRaises(compare.Stopped):
                compare.discover(root)
            extra.unlink()
            script = next((root / 'assets').glob('*.js'))
            script.rename(root / 'assets' / 'unknown.js')
            with self.assertRaises(compare.Stopped):
                compare.discover(root)
            (root / 'assets' / 'unknown.js').rename(script)
            script.write_bytes(b'')
            with self.assertRaises(compare.Stopped):
                compare.discover(root)
            script.unlink()
            script.symlink_to(root / 'index.html')
            with self.assertRaises(compare.Stopped):
                compare.discover(root)

    def test_only_the_bounded_report_for_each_job(self):
        for subject, replica in product(compare.SUBJECTS, ('first', 'second')):
            with self.subTest(subject=subject, replica=replica), tempfile.TemporaryDirectory() as work:
                source, tree, _ = compare.SUBJECTS[subject]
                files = compare.SUBJECTS['before'][2].copy()
                if subject == 'current':
                    files['index.html'] = 'f' * 64
                with (patch.dict(compare.os.environ, ENV, clear=True), patch.object(compare, 'REPO', Path(work)),
                      patch.object(compare, 'identity', return_value=HEAD) as identity,
                      patch.object(compare, 'build', return_value=files) as build,
                      patch.object(compare, 'run_private') as enter):
                    self.assertEqual(compare.main(['inventory', subject, replica]), 0)
                    self.assertEqual(identity.call_count, 2)
                    build.assert_called_once_with(build.call_args.args[0], subject, discovery=True)
                    enter.assert_not_called()
                path = Path(work) / 'checked-inventory' / 'report.json'
                self.assertEqual(list(Path(work).rglob('*')), [path.parent, path])
                self.assertEqual(json.loads(path.read_bytes()), {
                    'schema': 'letter-source-inventory-v1', 'subject': source, 'tree': tree,
                    'product': subject, 'replica': replica, 'run': '123', 'attempt': 1,
                    'job': 'letter-source-inventory', 'workflow': WORKFLOW, 'workflowSha': HEAD,
                    'verifier': HEAD, 'node': '24.18.1', 'lock': compare.LOCK, 'inventory': files})

    def test_no_report_on_changed_original_invalid_hash_or_changed_head(self):
        original = compare.SUBJECTS['before'][2]
        for subject, inventory, end in (
                ('before', {**original, 'index.html': '0' * 64}, HEAD),
                ('current', {**original, 'index.html': 'bad'}, HEAD),
                ('current', original, 'b' * 40)):
            with (patch.dict(compare.os.environ, ENV, clear=True), patch.object(compare, 'publish') as publish,
                  patch.object(compare, 'identity', return_value=end),
                  patch.object(compare, 'build', return_value=inventory), self.assertRaises(compare.Stopped)):
                compare.identify(subject, 'first', HEAD)
            publish.assert_not_called()

    def test_reject_crossed_modes_jobs_run_and_replica_before_build(self):
        for change, args in (
                ({'LETTER_MODE': 'visit'}, ['inventory', 'before', 'first']),
                ({'GITHUB_JOB': 'letter-source-window'}, ['inventory', 'before', 'first']),
                ({'GITHUB_RUN_ID': '0'}, ['inventory', 'current', 'first']),
                ({}, ['inventory', 'current', 'third']),
                ({}, ['before', 'light', 'campaign']),
                ({'LETTER_MODE': 'visit'}, ['before', 'light', 'campaign']),
                ({'LETTER_MODE': 'other'}, ['check'])):
            with (patch.dict(compare.os.environ, {**ENV, **change}, clear=True), patch('builtins.print'),
                  patch.object(compare, 'identity', return_value=HEAD), patch.object(compare, 'pinned'),
                  patch.object(compare, 'build') as build):
                self.assertEqual(compare.main(args), 1)
                build.assert_not_called()

    def test_only_distinct_complete_pins_admit_visit_controls(self):
        revision, tree, _ = compare.SUBJECTS['current']
        files = {**compare.SUBJECTS['before'][2], 'index.html': 'f' * 64}
        with (patch.dict(compare.SUBJECTS, current=(revision, tree, files)), patch('builtins.print'),
              patch.dict(compare.os.environ, LETTER_MODE='visit'), patch.object(compare, 'identity', return_value=HEAD)):
            self.assertEqual(compare.main(['check']), 0)
            files['index.html'] = None
            self.assertEqual(compare.main(['check']), 1)

    def test_missing_or_reused_pins_block_every_visit_before_build(self):
        revision, tree, _ = compare.SUBJECTS['current']
        for manifest in ({}, compare.SUBJECTS['before'][2]):
            with (patch.dict(compare.SUBJECTS, current=(revision, tree, manifest)), patch('builtins.print'),
                  patch.dict(compare.os.environ, LETTER_MODE='visit', GITHUB_JOB='letter-source-window'),
                  patch.object(compare, 'identity', return_value=HEAD), patch.object(compare, 'build') as build):
                self.assertEqual(compare.main(['check']), 1)
                for case in product(compare.SUBJECTS, compare.APPEARANCES, compare.SCOPES):
                    self.assertEqual(compare.main(list(case)), 1)
                build.assert_not_called()
