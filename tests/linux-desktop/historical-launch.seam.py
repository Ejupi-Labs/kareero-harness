"""Exercise distinct event and historical checkout provenance using real Git."""
import importlib.util
from pathlib import Path
import subprocess
import tempfile
import unittest


def load(name, path):
    spec = importlib.util.spec_from_file_location(name, path)
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


here = Path(__file__).parent
launcher = load('historical_launch', here / 'historical-launch.py')
baseline = load('historical_baseline', here / 'baseline.py')


def git(root, *args):
    return subprocess.check_output(['git', '-C', str(root), *args], stderr=subprocess.DEVNULL).decode().strip()


def commit(root, message):
    git(root, 'add', '--all')
    git(root, '-c', 'user.name=Test', '-c', 'user.email=test@example.invalid', 'commit', '-qm', message)
    return git(root, 'rev-parse', 'HEAD')


class CheckoutProvenanceTests(unittest.TestCase):
    def test_build_and_supervisor_use_the_pinned_verifier_environment(self):
        workflow = '      SNAPSHOT_BUILD_MODE: stock26-product\n'
        inputs = ('BUILD_MODE', 'SCOPE_MODE', 'ARTIFACT', 'ARTIFACT_SHA', 'ARTIFACT_BYTES',
                  'SOURCE', 'DRIVER', 'DRIVER_SHA', 'NATIVE_DRIVER_SHA')
        env = {f'KAREERO_DESKTOP_{name}': name for name in inputs}
        for command, expected in [('build', inputs[:2]), ('supervisor', inputs)]:
            self.assertEqual(launcher.historical_inputs(workflow, command, env),
                             {f'SNAPSHOT_{name}': name for name in expected})
        for invalid in ['', workflow * 2]:
            with self.assertRaises(ValueError):
                launcher.historical_inputs(invalid, 'build', env)

    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.history, self.candidate = self.root / 'historical', self.root / 'candidate'
        for root in (self.history, self.candidate):
            root.mkdir()
            git(root, 'init', '-q')
            git(root, 'config', 'core.autocrlf', 'false')
            (root / '.github/workflows').mkdir(parents=True)
            (root / 'tests/linux-desktop').mkdir(parents=True)
            (root / '.github/workflows/linux-desktop.yml').write_text('workflow\n')
        (self.history / 'tests/linux-desktop/verifier.py').write_text('historical\n')
        self.historical_head = commit(self.history, 'historical')
        (self.candidate / 'tests/linux-desktop/historical-launch.py').write_text('wrapper\n')
        self.reviewed = commit(self.candidate, 'reviewed')
        (self.candidate / 'product.txt').write_text('merged product\n')
        self.event = commit(self.candidate, 'event')

    def verify(self, *, event=None, reviewed=None, historical=None):
        return launcher.verify_checkouts(baseline, self.history, self.candidate,
            event or self.event, reviewed or self.reviewed, historical or self.historical_head)

    def test_two_distinct_clean_checkouts_keep_event_and_historical_identity(self):
        self.assertEqual(self.verify(), (self.historical_head, self.event))

    def test_wrong_event_or_historical_identity_refuses(self):
        for kwargs in ({'event':'0'*40}, {'historical':'0'*40}):
            with self.subTest(kwargs=kwargs), self.assertRaises(baseline.GuardError):
                self.verify(**kwargs)

    def test_historical_verifier_drift_and_untracked_members_refuse(self):
        path = self.history / 'tests/linux-desktop/verifier.py'
        path.write_text('changed\n')
        with self.assertRaises(baseline.GuardError): self.verify()
        path.write_text('historical\n')
        (self.history / 'tests/linux-desktop/extra.py').write_text('extra\n')
        with self.assertRaises(baseline.GuardError): self.verify()

    def test_candidate_workflow_or_wrapper_changes_refuse(self):
        path = self.candidate / 'tests/linux-desktop/historical-launch.py'
        path.write_text('modified\n')
        with self.assertRaises(baseline.GuardError): self.verify()
        commit(self.candidate, 'changed wrapper')
        self.event = git(self.candidate, 'rev-parse', 'HEAD')
        with self.assertRaises(baseline.GuardError): self.verify()


if __name__ == '__main__':
    unittest.main()
