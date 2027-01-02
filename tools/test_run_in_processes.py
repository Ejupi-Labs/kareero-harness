"""Check that splitting the tests of a folder over processes loses none."""
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path


SCRIPT = Path(__file__).resolve().parents[1] / "tests" / "retained-cv" / "run_in_processes.py"
INVENTED = """import os
import unittest
from pathlib import Path


def note(name):
    with (Path(__file__).parent / "ran").open("a") as log:
        log.write(name + "\\n")


class First(unittest.TestCase):
    def test_one(self):
        note("one")

    def test_two(self):
        note("two")

    def test_left_out(self):
        note("left out")
    test_left_out.__unittest_skip__ = True


class Second(unittest.TestCase):
    def test_three(self):
        note("three")
"""


class SplitTests(unittest.TestCase):
    def run_folder(self, text, processes=3):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        root = Path(folder.name)
        (root / "test_invented.py").write_text(text, encoding="utf-8")
        result = subprocess.run([sys.executable, "-B", str(SCRIPT), "-s", str(root), "-p", "test_*.py", "-v",
                                 "--processes", str(processes)], capture_output=True, text=True, timeout=60)
        ran = (root / "ran").read_text().split() if (root / "ran").is_file() else []
        return result, sorted(ran)

    def test_every_test_runs_once(self):
        for processes in (1, 3, 9):
            with self.subTest(processes=processes):
                result, ran = self.run_folder(INVENTED, processes)
                self.assertEqual((result.returncode, ran), (0, ["one", "three", "two"]))
                self.assertIn(f"4 of 4 tests run in {processes} processes, 1 skipped.", result.stdout)

    def test_a_failing_test_fails_the_run(self):
        result, _ = self.run_folder(INVENTED.replace('note("two")', "self.fail()"))
        self.assertEqual(result.returncode, 1)

    def test_a_process_which_ends_early_fails_the_run(self):
        result, _ = self.run_folder(INVENTED.replace('note("one")', "os._exit(0)"))
        self.assertEqual(result.returncode, 1)
        self.assertIn("were not run", result.stderr)

    def test_a_class_which_cannot_be_set_up_fails_the_run(self):
        broken = INVENTED + "\n    @classmethod\n    def setUpClass(cls):\n        raise ValueError\n"
        result, _ = self.run_folder(broken)
        self.assertEqual(result.returncode, 1)
        self.assertIn("were not run", result.stderr)

    def test_a_folder_without_tests_fails_the_run(self):
        result, _ = self.run_folder("")
        self.assertEqual(result.returncode, 1)


if __name__ == "__main__":
    unittest.main()
