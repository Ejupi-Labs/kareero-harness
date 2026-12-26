"""Controls for the private installed trial receipt relay."""

from io import BytesIO
import os
from pathlib import Path
import subprocess
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import isolated_report


ARGS = ["agent", "/fixture/stage/package.tar.gz", "1" * 40, "2" * 40, "3" * 64, "4" * 64]
PASS = b'{"origin":"agent","outcome":"PASS"}\n'
INCOMPLETE = b'{"origin":"agent","outcome":"INCOMPLETE","phase":"desktop","reason":"desktop"}\n'


class OuterReportTests(unittest.TestCase):
    def setUp(self):
        self.private = tempfile.TemporaryDirectory()
        self.addCleanup(self.private.cleanup)
        self.directory = Path(self.private.name)
        self.output = BytesIO()
        self.real_mkstemp = tempfile.mkstemp

    def mkstemp(self, *args, **kwargs):
        self.assertEqual(kwargs["dir"], "/tmp")
        return self.real_mkstemp(*args, **(kwargs | {"dir": self.directory}))

    def relay(self, session, *, output=None):
        with (patch.object(isolated_report, "_uid", return_value=os.getuid()),
              patch.object(isolated_report.tempfile, "mkstemp", side_effect=self.mkstemp),
              patch.object(isolated_report.subprocess, "run", side_effect=session)):
            return isolated_report.main(ARGS, output=output if output is not None else self.output)

    def report_path(self, command, options):
        self.assertEqual(command[:4], ["/usr/bin/xvfb-run", "-a", "-s", "-screen 0 1280x900x24 -nolisten tcp"])
        self.assertEqual(command[4], "/usr/bin/dbus-run-session")
        self.assertTrue(command[5].endswith("/isolated-bus"))
        self.assertEqual(command[6:9], ["--", "/usr/bin/python3", "-EsB"])
        self.assertTrue(command[9].endswith("/isolated_report.py"))
        self.assertEqual(command[10:17], ["--session-report", *ARGS])
        self.assertEqual(options["stdout"], subprocess.DEVNULL)
        self.assertEqual(options["stderr"], subprocess.DEVNULL)
        self.assertEqual(options["stdin"], subprocess.DEVNULL)
        self.assertLessEqual(options["timeout"], 615)
        self.assertTrue(options["close_fds"])
        path = Path(command[17])
        info = path.stat()
        self.assertEqual(command[18:20], [str(info.st_dev), str(info.st_ino)])
        self.assertEqual((info.st_uid, info.st_mode & 0o777, info.st_nlink, info.st_size),
                         (os.getuid(), 0o600, 1, 0))
        return path

    def test_forwards_exact_original_bytes_once_after_retiring_private_name(self):
        for status, body in ((0, PASS), (1, INCOMPLETE)):
            with self.subTest(status=status):
                relayed = []

                class Output(BytesIO):
                    def write(sink, content):
                        self.assertEqual(list(self.directory.iterdir()), [])
                        relayed.append(content)
                        return super().write(content)

                def session(command, **options):
                    self.report_path(command, options).write_bytes(body)
                    return SimpleNamespace(returncode=status, stdout=b"untrusted desktop output", stderr=b"noise")

                output = Output()
                self.assertEqual(self.relay(session, output=output), 67 if status == 1 else 0)
                self.assertEqual(relayed, [body])
                self.assertEqual(output.getvalue(), body)

    def test_account_distinguishes_reader_refusal_from_missing_service(self):
        # Exercise only the actual exit mapping. No service or account exists here.
        script = Path(__file__).with_name("run_account.sh").read_text()
        start = script.index('case ${pipeline[0]} in')
        mapping = 'phase=74\npipeline=("$1" 0)\n' + script[start:]
        def shell_exit(code):
            return subprocess.run(["bash", "-eu", "-c", mapping, "case", str(code)], timeout=2).returncode

        for code, expected in ((0, 0), (1, 74), (62, 62), (64, 64), (66, 66), (67, 1), (255, 74)):
            with self.subTest(code=code):
                self.assertEqual(shell_exit(code), expected)

        def refusal(command, **options):
            self.report_path(command, options).write_bytes(INCOMPLETE)
            return SimpleNamespace(returncode=1)
        self.assertEqual(shell_exit(self.relay(refusal)), 1)
        self.assertEqual(self.output.getvalue(), INCOMPLETE)

    def test_reader_refuses_a_bad_report_and_unconfirmed_close_even_with_valid_looking_bytes(self):
        for status in (64, 66):
            with self.subTest(status=status):
                def refused(command, **options):
                    self.report_path(command, options).write_bytes(PASS)
                    return SimpleNamespace(returncode=status)

                self.assertEqual(self.relay(refused), status)
                self.assertEqual(self.output.getvalue(), b"")
                self.assertEqual(list(self.directory.iterdir()), [])

    def test_missing_and_invalid_records_never_use_session_output(self):
        for body, expected in ((None, 63), (b'{}', 64), (b'{}\n{}\n', 64), (b'{"x":"\x00"}\n', 64),
                               (b'{"x":"' + b'a' * 1024 + b'"}\n', 64), (b'log line\n', 64)):
            with self.subTest(body=body):
                def session(command, **options):
                    path = self.report_path(command, options)
                    if body is not None:
                        path.write_bytes(body)
                    return SimpleNamespace(returncode=1, stdout=PASS, stderr=PASS)
                self.assertEqual(self.relay(session), expected)
                self.assertEqual(self.output.getvalue(), b"")
                self.assertEqual(list(self.directory.iterdir()), [])

    def test_checks_session_exit_before_believing_an_apparently_valid_record(self):
        for status in (-15, 2, 63):
            with self.subTest(status=status):
                def session(command, **options):
                    self.report_path(command, options).write_bytes(PASS)
                    return SimpleNamespace(returncode=status)
                self.assertEqual(self.relay(session), 62)
                self.assertEqual(self.output.getvalue(), b"")
        def start_failure(command, **options):
            self.report_path(command, options)
            raise OSError("private path")
        self.assertEqual(self.relay(start_failure), 62)
        self.assertEqual(self.output.getvalue(), b"")

    def test_refuses_wrong_mode_and_never_unlinks_a_replacement_or_hides_a_remaining_alias(self):
        for fault, expected in (("mode", 64), ("replace", 66), ("alias", 66)):
            with self.subTest(fault=fault):
                def session(command, **options):
                    path = self.report_path(command, options)
                    path.write_bytes(PASS)
                    if fault == "mode":
                        path.chmod(0o644)
                    elif fault == "replace":
                        path.rename(path.with_suffix(".original"))
                        path.write_bytes(INCOMPLETE)
                    else:
                        os.link(path, path.with_suffix(".alias"))
                    return SimpleNamespace(returncode=0)
                self.assertEqual(self.relay(session), expected)
                self.assertEqual(self.output.getvalue(), b"")
                if fault == "replace":
                    artifacts = list(self.directory.iterdir())
                    self.assertEqual(sorted(path.read_bytes() for path in artifacts), sorted([PASS, INCOMPLETE]))
                for artifact in self.directory.iterdir():
                    artifact.unlink()

    def test_timeout_and_cleanup_failure_have_distinct_status_with_cleanup_priority(self):
        def timeout(command, **options):
            self.report_path(command, options).write_bytes(PASS)
            raise subprocess.TimeoutExpired(command, options["timeout"], output=PASS)
        self.assertEqual(self.relay(timeout), 65)
        self.assertEqual(list(self.directory.iterdir()), [])
        with patch.object(isolated_report.os, "unlink", side_effect=PermissionError("private path")):
            self.assertEqual(self.relay(timeout), 66)
        self.assertEqual(self.output.getvalue(), b"")

    def test_unavailable_supervisor_never_launches_the_session(self):
        with (patch.object(isolated_report, "_uid", side_effect=PermissionError("private context")),
              patch.object(isolated_report.subprocess, "run") as session):
            self.assertEqual(isolated_report.main(ARGS, output=self.output), 61)
        session.assert_not_called()
        self.assertEqual(self.output.getvalue(), b"")


class InnerReportTests(unittest.TestCase):
    def test_calls_installed_trial_with_original_pins_and_writes_only_its_original_line(self):
        with tempfile.TemporaryDirectory() as temporary:
            report = Path(temporary) / "report"
            report.touch(mode=0o600)
            info = report.stat()
            args = ["--session-report", *ARGS, str(report), str(info.st_dev), str(info.st_ino)]
            pipe = BytesIO()

            def trial(argv, *, output):
                self.assertEqual(argv, ARGS)
                output.write(INCOMPLETE.decode().rstrip("\n"))
                output.write("\n")
                return 1

            with (patch.object(isolated_report, "_uid", return_value=os.getuid()),
                  patch("installed_trial.main", side_effect=trial) as invoke):
                self.assertEqual(isolated_report.main(args, output=pipe), 1)
            invoke.assert_called_once()
            self.assertEqual((report.read_bytes(), pipe.getvalue()), (INCOMPLETE, b""))

    def test_wrong_inner_identity_or_alias_refuses_before_invoking_reader(self):
        with tempfile.TemporaryDirectory() as temporary:
            report = Path(temporary) / "report"
            report.touch(mode=0o600)
            info = report.stat()
            pipe = BytesIO()
            args = ["--session-report", *ARGS, str(report), str(info.st_dev), str(info.st_ino)]
            with (patch.object(isolated_report, "_uid", return_value=os.getuid()),
                  patch("installed_trial.main") as invoke):
                self.assertEqual(isolated_report.main([*args[:-1], str(info.st_ino + 1)], output=pipe), 64)
                os.link(report, report.with_suffix(".alias"))
                self.assertEqual(isolated_report.main(args, output=pipe), 64)
            invoke.assert_not_called()
            self.assertEqual((report.read_bytes(), pipe.getvalue()), (b"", b""))


if __name__ == "__main__":
    unittest.main()
