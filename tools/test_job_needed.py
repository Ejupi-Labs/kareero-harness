"""Check which changes make a hosted job that is not needed for every change run."""
import re
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path


SCRIPT = Path(__file__).resolve().parent / "job_needed.py"
WORKFLOWS = Path(__file__).resolve().parents[1] / ".github" / "workflows"
# The two jobs which build a fixed earlier version, with the job that asks and the files asked about.
HISTORICAL = {
    "linux-desktop.yml": ("linux-desktop", "historical-linux-files",
                          (".github/workflows/linux-desktop.yml", "tests/linux-desktop")),
    "hosted-desktop.yml": ("hosted-desktop", "historical-windows-files",
                           (".github/workflows/hosted-desktop.yml", "tests/hosted-desktop")),
}
WORKFLOW = "on: push\n\njobs:\n  first:\n    runs-on: a\n  second:\n    runs-on: b\n"


def jobs(workflow):
    blocks = re.split(r"(?m)^  ([\w-]+):\n", workflow.split("\njobs:\n", 1)[1])[1:]
    return dict(zip(blocks[::2], blocks[1::2]))


class JobNeeded(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        self.git("init", "-q")
        self.base = self.change({"src/app.ts": "one", "tests/linux-desktop/build.py": "one",
                                 ".github/workflows/some.yml": WORKFLOW})

    def git(self, *args):
        return subprocess.run(["git", "-c", "user.name=Test", "-c", "user.email=test@example.invalid", *args],
                              cwd=self.root, capture_output=True, check=True, text=True).stdout.strip()

    def change(self, files):
        for name, text in files.items():
            path = self.root / name
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(text, encoding="utf-8")
        self.git("add", "--all")
        self.git("commit", "-qm", "change")
        return self.git("rev-parse", "HEAD")

    def ask(self, *args, base=None):
        result = subprocess.run(
            [sys.executable, "-I", "-B", str(SCRIPT), "--base", self.base if base is None else base,
             "--head", "HEAD", *args], cwd=self.root, capture_output=True, check=True, text=True)
        return {"needed=true\n": True, "needed=false\n": False}[result.stdout]

    def test_only_a_change_of_a_named_file_or_folder_needs_the_job(self):
        self.change({"src/app.ts": "two"})
        self.assertFalse(self.ask("tests/linux-desktop", ".github/workflows/some.yml"))
        self.change({"tests/linux-desktop/build.py": "two"})
        self.assertTrue(self.ask("tests/linux-desktop", ".github/workflows/some.yml"))

    def test_a_file_moved_out_of_a_named_folder_needs_the_job(self):
        self.git("mv", "tests/linux-desktop/build.py", "src/build.py")
        self.git("commit", "-qm", "move")
        self.assertTrue(self.ask("tests/linux-desktop"))

    def test_a_question_which_cannot_be_answered_needs_the_job(self):
        self.change({"src/app.ts": "two"})
        for base in ("", "0" * 40, "HEAD^7"):
            with self.subTest(base=base):
                self.assertTrue(self.ask("tests/linux-desktop", base=base))
        self.assertTrue(self.ask("--job", ".github/workflows/some.yml:absent"))

    def test_a_job_of_a_workflow_counts_only_with_its_own_text_and_the_shared_head(self):
        asked = ("--job", ".github/workflows/some.yml:first")
        path = ".github/workflows/some.yml"
        self.change({path: WORKFLOW.replace("runs-on: b", "runs-on: c")})
        self.assertFalse(self.ask(*asked))
        self.change({path: WORKFLOW.replace("runs-on: a", "runs-on: c")})
        self.assertTrue(self.ask(*asked))
        self.change({path: WORKFLOW.replace("on: push", "on: pull_request")})
        self.assertTrue(self.ask(*asked))


class HistoricalJobs(unittest.TestCase):
    def test_only_the_historical_job_waits_for_an_answer_and_runs_without_one(self):
        for workflow, (name, asking, paths) in HISTORICAL.items():
            with self.subTest(workflow=workflow):
                found = jobs((WORKFLOWS / workflow).read_text(encoding="utf-8"))
                self.assertEqual([job for job, text in found.items() if re.search(r"(?m)^    needs:", text)],
                                 [name])
                self.assertIn(f"    needs: {asking}\n", found[name])
                self.assertIn(f"!cancelled() && needs.{asking}.outputs.needed != 'false' &&", found[name])
                self.assertIn("needed: ${{ steps.choose.outputs.needed }}", found[asking])
                self.assertIn("          fetch-depth: 2\n", found[asking])
                self.assertIn("        id: choose\n", found[asking])
                # The first parent of the pull request's merge, and nothing to compare with otherwise.
                self.assertIn("          BASE: ${{ github.event_name == 'pull_request' && 'HEAD^1' || '' }}\n",
                              found[asking])
                self.assertIn('          python3 -I tools/job_needed.py --base "$BASE" --head HEAD \\\n'
                              "            " + " ".join(paths) + ' >> "$GITHUB_OUTPUT"\n', found[asking])


if __name__ == "__main__":
    unittest.main()
