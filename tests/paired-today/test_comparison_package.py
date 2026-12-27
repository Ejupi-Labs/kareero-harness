"""Offline controls for the separated Firefox comparison package proof."""

import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import comparison_package as package


CONTROLS = {
    'testsRun': 5, 'skipped': 0, 'failures': 0, 'errors': 0,
    'expectedFailures': 0, 'unexpectedSuccesses': 0,
}
POSITIVES = ('wrong-revision', 'stale-input', 'wrong-variant', 'wrong-machine',
             'changed-instructions', 'rehashed-wrong-license', 'wrong-active-program', 'positive-control')


def git(directory, *args):
    env = {key: value for key, value in os.environ.items() if not key.startswith('GIT_')}
    env.update(GIT_CONFIG_NOSYSTEM='1', GIT_CONFIG_GLOBAL=os.devnull)
    return subprocess.run(['git', '-C', directory, *args], env=env, check=True, capture_output=True,
                          text=True, timeout=5).stdout.strip()


def repository(path):
    path.mkdir()
    git(path, 'init', '-q')
    (path / 'source').write_text(path.name, encoding='utf-8')
    git(path, 'add', 'source')
    git(path, '-c', 'user.name=Fixture', '-c', 'user.email=fixture@example.test',
        '-c', 'commit.gpgsign=false', 'commit', '-qm', 'Initialize synthetic checkout')
    return git(path, 'rev-parse', 'HEAD'), git(path, 'rev-parse', 'HEAD^{tree}')


class PackageComparison(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        root = Path(temporary.name).resolve()
        self.product, self.comparison, self.output = (root / name for name in ('product', 'comparison', 'output'))
        self.product_revision, self.product_tree = repository(self.product)
        self.comparison_revision, self.comparison_tree = repository(self.comparison)
        self.output.mkdir()
        self.event = root / 'event.json'
        self.event.write_text(json.dumps({'ref': 'feature/follow-the-original-browser-disclosure-in-the-selected-goal'}), encoding='utf-8')
        self.env = {
            'GITHUB_EVENT_NAME': 'workflow_dispatch', 'GITHUB_EVENT_PATH': str(self.event),
            'GITHUB_SHA': self.comparison_revision, 'GITHUB_REPOSITORY': 'Ejupi-Labs/kareero-harness',
            'GITHUB_REF': 'refs/heads/feature/follow-the-original-browser-disclosure-in-the-selected-goal', 'GITHUB_RUN_ATTEMPT': '1',
        }
        self.enterContext(patch.dict(os.environ, self.env))
        self.enterContext(patch.object(package, 'PRODUCT_REVISION', self.product_revision))
        self.enterContext(patch.object(package, 'PRODUCT_TREE', self.product_tree))
        self.archive_name = f'Kareero-1.0.0-linux-x86_64-{self.product_revision[:12]}.tar.gz'
        self.builder = self.enterContext(patch.object(package, 'build_archive', side_effect=self.build))
        self.smoke = SimpleNamespace(
            provenance=None, source_identity=lambda path, revision: (self.product_tree, {}),
            run_verification=self.verify_original, CONTROL_NAMES=POSITIVES, CONTROL_COUNTS=tuple(CONTROLS),
        )
        self.loader = self.enterContext(patch.object(package, 'load_smoke', return_value=self.smoke))
        self.control_run = CONTROLS.copy()
        self.steps = []

    def build(self, product, output):
        self.assertEqual(product, self.product)
        self.steps.append('archive')
        (output / self.archive_name).write_bytes(b'synthetic archive for smoke boundary')

    def verify_original(self, arguments):
        self.assertEqual((arguments.product, arguments.revision), (self.product, self.product_revision))
        event, workflow, tree, _ = self.smoke.provenance(arguments.product, arguments.revision)
        self.assertEqual((event, workflow, tree), ('workflow_dispatch', self.comparison_revision, self.product_tree))
        self.assertEqual({key: os.environ[key] for key in self.env}, self.env)
        if arguments.archive is None:
            self.steps.append('preflight')
            return 0, None
        self.steps.append('original smoke')
        archive = arguments.archive.read_bytes()
        return 0, {
            'schema': 'current-linux-package-v1', 'outcome': 'PASS', 'phase': 'complete',
            'platform': 'linux-x86_64', 'variant': 'default', 'sourceRevision': self.product_revision,
            'tree': self.product_tree, 'workflowRevision': workflow, 'event': event,
            'archive': {'bytes': len(archive), 'sha256': hashlib.sha256(archive).hexdigest()},
            'controlRun': self.control_run, 'negativeControls': dict.fromkeys(POSITIVES, 'PASS'),
        }

    def run_package(self):
        return package.run_comparison(self.product, self.output, self.comparison)

    def test_runs_product_checks_and_binds_the_original_receipt_to_the_real_comparison(self):
        self.run_package()
        self.loader.assert_called_once_with(self.product)
        self.assertEqual(self.steps, ['preflight', 'archive', 'original smoke'])
        self.assertEqual({path.name for path in self.output.iterdir()},
                         {self.archive_name, 'package.json', 'comparison-package.json'})
        original = (self.output / 'package.json').read_bytes()
        smoke = json.loads(original)
        self.assertEqual(smoke['controlRun'], CONTROLS)
        self.assertEqual(smoke['sourceRevision'], self.product_revision)
        self.assertEqual(smoke['workflowRevision'], self.comparison_revision)
        comparison = json.loads((self.output / 'comparison-package.json').read_bytes())
        self.assertEqual(comparison['schema'], 'paired-today-comparison-package-v1')
        self.assertEqual(comparison['comparisonRevision'], self.comparison_revision)
        self.assertEqual(comparison['comparisonTree'], self.comparison_tree)
        self.assertEqual(comparison['productRevision'], self.product_revision)
        self.assertEqual(comparison['productTree'], self.product_tree)
        self.assertEqual(comparison['packageSha256'], hashlib.sha256(original).hexdigest())

    def test_prior_terminal_comparison_cannot_start_another_package(self):
        prior = 'feature/verify-a-listing-from-firefox-on-today'
        self.event.write_text(json.dumps({'ref': prior}), encoding='utf-8')
        with patch.dict(os.environ, GITHUB_REF='refs/heads/' + prior), self.assertRaises(package.PackageFailure):
            self.run_package()
        self.loader.assert_not_called()
        self.builder.assert_not_called()

    def test_refuses_wrong_or_dirty_inputs_before_loading_or_building(self):
        for fault in ('comparison revision', 'product tree', 'extra output', 'dirty product', 'dirty comparison'):
            with self.subTest(fault=fault):
                if fault == 'comparison revision':
                    change = patch.dict(os.environ, GITHUB_SHA=self.product_revision)
                elif fault == 'product tree':
                    change = patch.object(package, 'PRODUCT_TREE', self.comparison_tree)
                else:
                    directory = {'extra output': self.output, 'dirty product': self.product,
                                 'dirty comparison': self.comparison}[fault]
                    (directory / 'unclaimed').touch()
                    change = patch.dict(os.environ)
                try:
                    with change, self.assertRaises(package.PackageFailure):
                        self.run_package()
                finally:
                    if fault not in ('comparison revision', 'product tree'):
                        (directory / 'unclaimed').unlink()
                self.loader.assert_not_called()
                self.builder.assert_not_called()

    def test_refuses_old_or_missing_control_counts_without_comparison_credit(self):
        for counts in (None, CONTROLS | {'testsRun': 4}, CONTROLS | {'failures': False},
                       CONTROLS | {'skipped': 1}):
            with self.subTest(counts=counts):
                self.control_run = counts
                with self.assertRaises(package.PackageFailure):
                    self.run_package()
                self.assertFalse((self.output / 'comparison-package.json').exists())
                self.assertFalse((self.output / 'package.json').exists())
                for child in self.output.iterdir():
                    child.unlink()

    def test_duplicate_archive_stops_before_installation_proof(self):
        def duplicate(product, output):
            self.build(product, output)
            (output / 'second.tar.gz').write_bytes(b'other synthetic output')

        self.builder.side_effect = duplicate
        with self.assertRaises(package.PackageFailure):
            self.run_package()
        self.assertEqual(self.steps, ['preflight', 'archive'])
        self.assertFalse((self.output / 'comparison-package.json').exists())



    def test_observer_binds_generated_proof_to_exact_receipt_and_archive_bytes(self):
        import paired_observer

        outer = self.output
        self.output = outer / 'package'
        self.output.mkdir()
        self.run_package()
        archive = self.output / self.archive_name
        receipt = self.output / 'package.json'
        proof = self.output / 'comparison-package.json'
        original = {path: path.read_bytes() for path in (archive, receipt, proof)}
        identity = (self.comparison_revision, self.comparison_tree)

        def verify(expected=identity):
            return paired_observer.verify_package(outer, archive, receipt, expected)

        with (patch.object(paired_observer, 'PRODUCT_REVISION', self.product_revision),
              patch.object(paired_observer, 'PRODUCT_TREE', self.product_tree)):
            self.assertEqual(verify(), json.loads(original[proof]))
            with self.assertRaisesRegex(package.PackageFailure, '^comparison-package$'):
                verify((self.product_revision, self.comparison_tree))
            for fault, reason in (
                ('wrong product', 'comparison-package'), ('changed receipt bytes', 'comparison-package'),
                ('crossed receipt with new digest', 'product-package'), ('extra output', 'package-paths'),
                ('swapped archive', 'comparison-package'),
            ):
                with self.subTest(fault=fault):
                    extra = self.output / 'unclaimed'
                    if fault == 'wrong product':
                        proof.write_text(json.dumps(json.loads(original[proof]) |
                                                    {'productRevision': self.comparison_revision}))
                    elif fault == 'changed receipt bytes':
                        receipt.write_bytes(original[receipt] + b' ')
                    elif fault == 'crossed receipt with new digest':
                        raw = json.dumps(json.loads(original[receipt]) | {'tree': self.comparison_tree}).encode()
                        receipt.write_bytes(raw)
                        proof.write_text(json.dumps(json.loads(original[proof]) |
                                                    {'packageSha256': hashlib.sha256(raw).hexdigest()}))
                    elif fault == 'extra output':
                        extra.touch()
                    elif fault == 'swapped archive':
                        archive.write_bytes(b'!' + original[archive][1:])
                    try:
                        with self.assertRaisesRegex(package.PackageFailure, '^' + reason + '$'):
                            verify()
                    finally:
                        extra.unlink(missing_ok=True)
                        for path, data in original.items():
                            path.write_bytes(data)

    def test_refuses_wrong_control_dispositions_and_checkout_changed_after_smoke(self):
        for fault in ('missing disposition', 'failed disposition', 'extra disposition', 'late dirty product',
                      'late dirty comparison'):
            with self.subTest(fault=fault):
                def incomplete(arguments):
                    code, receipt = self.verify_original(arguments)
                    if arguments.archive is None:
                        return code, receipt
                    controls = receipt['negativeControls']
                    if fault == 'missing disposition':
                        del controls['positive-control']
                    elif fault == 'failed disposition':
                        controls['wrong-variant'] = 'FAIL'
                    elif fault == 'extra disposition':
                        controls['unsupported'] = 'PASS'
                    elif fault == 'late dirty product':
                        (self.product / 'late').touch()
                    else:
                        (self.comparison / 'late').touch()
                    return code, receipt

                self.smoke.run_verification = incomplete
                try:
                    expected = 'dirty-checkout' if fault.startswith('late') else 'smoke-controls'
                    with self.assertRaisesRegex(package.PackageFailure, '^' + expected + '$'):
                        self.run_package()
                    self.assertFalse((self.output / 'comparison-package.json').exists())
                    self.assertFalse((self.output / 'package.json').exists())
                finally:
                    (self.product / 'late').unlink(missing_ok=True)
                    (self.comparison / 'late').unlink(missing_ok=True)
                    for child in self.output.iterdir():
                        child.unlink()

if __name__ == '__main__':
    unittest.main()
