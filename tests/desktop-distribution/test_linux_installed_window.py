"""Exercise the installed-window verifier with synthetic launcher processes, without a desktop."""

import contextlib
import importlib.util
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

SPEC = importlib.util.spec_from_file_location("linux_installed", Path(__file__).with_name("linux_installed.py"))
installed = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(installed)

EXPECTED = {"menuLaunch": "observed", "ownedKareeroWindow": True,
            "windowManagerClose": "window and executable absent"}
PAYLOAD = json.dumps(EXPECTED).encode()
SYNTHETIC_LAUNCHER = r"""
import os, signal, sys, time
result, payload, output, error, status, delay, ignore_term = sys.argv[1:]
if ignore_term == "yes":
    signal.signal(signal.SIGTERM, signal.SIG_IGN)
if result != '--window-child' and payload != '-':
    fd = os.open(result, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600)
    with os.fdopen(fd, 'wb') as stream:
        stream.write(bytes.fromhex(payload))
os.write(1, bytes.fromhex(output))
os.write(2, bytes.fromhex(error))
time.sleep(float(delay))
sys.exit(int(status))
"""


class InstalledWindowTests(unittest.TestCase):
    def setUp(self):
        self.home = tempfile.TemporaryDirectory()
        self.addCleanup(self.home.cleanup)
        self.env = dict(os.environ, XDG_RUNTIME_DIR=self.home.name)
        self.paths = []
        self.processes = []

    def launch(self, payload=PAYLOAD, stdout=b'', stderr=b'', status=0, delay=0, ignore_term=False):
        popen = subprocess.Popen

        def start(argv, **kwargs):
            self.assertEqual(argv[:5], ['xvfb-run', '-a', 'dbus-run-session', '--', sys.executable])
            self.assertTrue(kwargs['start_new_session'])
            result = argv[-1]
            if result != '--window-child':
                path = Path(result)
                self.assertEqual(path.parent.parent, Path(self.home.name))
                self.assertEqual(path.parent.stat().st_mode & 0o777, 0o700)
                self.assertFalse(path.exists())
                self.paths.append(path)
            process = popen([sys.executable, '-IBc', SYNTHETIC_LAUNCHER, result,
                             '-' if payload is None else payload.hex(), stdout.hex(), stderr.hex(),
                             str(status), str(delay), "yes" if ignore_term else "no"], **kwargs)
            self.processes.append(process)
            return process

        with patch.object(installed.subprocess, 'Popen', side_effect=start), \
             patch.object(installed, 'WINDOW_TIMEOUT', 0.7 if delay else 5, create=True):
            result = installed.optional_window(self.env)
        self.assertEqual(list(Path(self.home.name).iterdir()), [])
        for process in self.processes:
            self.assertIsNotNone(process.poll(), 'launcher was not reaped')
            with self.assertRaises(ProcessLookupError):
                os.killpg(process.pid, 0)
        return result

    def unqualified(self, **kwargs):
        result = self.launch(**kwargs)
        self.assertEqual(result['menuLaunch'], 'unqualified')
        self.assertTrue(0 < len(result['diagnostic']) <= 400)

    def test_exact_dedicated_record_can_pass_despite_adjacent_diagnostics(self):
        self.assertEqual(self.launch(stdout=b'service stopped code 1' + PAYLOAD,
                                     stderr=PAYLOAD), EXPECTED)
        self.assertEqual(self.launch(), EXPECTED)
        self.assertEqual(len(set(self.paths)), 2, 'result location was reused')

    def test_diagnostic_only_success_and_silence_are_unqualified(self):
        self.unqualified(payload=None, stdout=PAYLOAD, stderr=PAYLOAD)
        self.unqualified(payload=None)

    def test_invalid_results_are_unqualified(self):
        for invalid in (b'', b'{', PAYLOAD+b'{}', PAYLOAD+b'x', PAYLOAD+b' '*4096,
                        PAYLOAD.replace(b'true', b'1'), PAYLOAD.replace(b'true', b'"true"'),
                        PAYLOAD.replace(b'true', b'false'), PAYLOAD.replace(b'observed', b'unknown'),
                        PAYLOAD.replace(b'window and executable absent', b'window absent'),
                        PAYLOAD.replace(b'{', b'{"menuLaunch":"observed",', 1),
                        PAYLOAD.replace(b'{', b'{"other":1,', 1), b'[]', b'\xff'):
            with self.subTest(payload=invalid[:100]):
                self.unqualified(payload=invalid)

    def test_exit_failure_and_timeout_cannot_qualify_even_with_valid_result(self):
        self.unqualified(status=3)
        self.unqualified(delay=10)
        self.unqualified(delay=10, ignore_term=True)
        self.assertEqual(self.processes[-1].returncode, -9)

    def test_startup_error_is_unqualified(self):
        with patch.object(installed.subprocess, 'Popen', side_effect=FileNotFoundError()):
            result = installed.optional_window(self.env)
        self.assertEqual(result['menuLaunch'], 'unqualified')
        self.assertTrue(result['diagnostic'])
        self.assertEqual(list(Path(self.home.name).iterdir()), [])

    def test_file_shape_and_cleanup_failures_are_unqualified(self):
        directory = Path(self.home.name)
        result = directory / 'observation.json'
        target = directory / 'target.json'
        target.write_bytes(PAYLOAD)
        target.chmod(0o600)
        result.symlink_to(target)
        with self.assertRaises((OSError, ValueError)):
            installed.read_window_result(result)
        result.unlink()
        os.mkfifo(result, 0o600)
        with self.assertRaises(ValueError):
            installed.read_window_result(result)
        result.unlink()
        target.chmod(0o644)
        with self.assertRaises(ValueError):
            installed.read_window_result(target)
        target.unlink()
        with patch.object(installed, 'clean_window_group', return_value=False):
            self.unqualified()

    def test_parent_verification_failure_is_not_concealed(self):
        output = io.StringIO()
        with patch.object(installed, 'verify', side_effect=RuntimeError('independent mismatch')):
            with contextlib.redirect_stdout(output), self.assertRaisesRegex(RuntimeError, 'independent mismatch'):
                installed.main(['prior.tar.gz', 'current.tar.gz', '--window'])
        self.assertEqual(output.getvalue(), '')

    def test_requested_failure_reports_parent_result_and_fails(self):
        for requested, observation, status in ((True, {'menuLaunch':'unqualified'}, 1),
                                                 (True, EXPECTED, 0),
                                                 (False, {'menuLaunch':'not requested'}, 0)):
            report = {'draftDatabaseIdentityAndBytesRetained': True, 'installedWindow': observation}
            output = io.StringIO()
            with patch.object(installed, 'verify', return_value=report) as verify, contextlib.redirect_stdout(output):
                argv = ['prior.tar.gz', 'current.tar.gz'] + (['--window'] if requested else [])
                self.assertEqual(installed.main(argv), status)
                verify.assert_called_once_with(Path('prior.tar.gz'), Path('current.tar.gz'), requested)
            self.assertEqual(json.loads(output.getvalue()), report)


if __name__ == '__main__':
    unittest.main()
