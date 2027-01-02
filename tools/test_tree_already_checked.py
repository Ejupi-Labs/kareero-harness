"""Check which pushed commits count as already checked."""
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import tree_already_checked as checked  # noqa: E402


REPOSITORY = "invented/project"


class AlreadyChecked(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        previous = os.getcwd()
        self.addCleanup(os.chdir, previous)
        os.chdir(folder.name)
        self.minute = 0
        self.git("init", "-q", "-b", "main")
        self.base = self.change("base")
        self.git("checkout", "-qb", "work")
        self.head = self.change("work")
        self.git("checkout", "-q", "main")

    def git(self, *args):
        return subprocess.run(["git", "-c", "user.name=Test", "-c", "user.email=test@example.invalid", *args],
                              capture_output=True, check=True, text=True,
                              env=os.environ | {"GIT_COMMITTER_DATE": f"2000-01-01T00:{self.minute:02}:00Z"}
                              ).stdout.strip()

    def change(self, name):
        Path(name).write_text(name, encoding="utf-8")
        self.git("add", "--all")
        self.minute += 1
        self.git("commit", "-qm", name)
        return self.git("rev-parse", "HEAD")

    def merge(self):
        self.git("merge", "-q", "--no-ff", "-m", "merge", "work")

    def run_of(self, **changes):
        return {"id": 1, "created_at": "2000-01-01T00:30:00Z", "head_sha": self.head, "event": "pull_request", "status": "completed",
                "conclusion": "success", "path": checked.WORKFLOW, "html_url": "https://example.invalid/run/1",
                "head_repository": {"full_name": REPOSITORY}} | changes

    def ask(self, *runs):
        return checked.proof(REPOSITORY, lambda _: list(runs))

    def test_a_merge_of_a_passed_head_is_checked_and_names_the_proof(self):
        self.merge()
        found, said = self.ask(self.run_of())
        self.assertTrue(found)
        self.assertIn(self.head, said)
        self.assertIn("https://example.invalid/run/1", said)

    def test_only_an_ended_successful_pull_request_run_of_this_workflow_and_repository_counts(self):
        self.merge()
        for changes in ({"conclusion": "failure"}, {"conclusion": "cancelled"}, {"status": "in_progress"},
                        {"event": "workflow_dispatch"}, {"event": "push"}, {"head_sha": self.base},
                        {"path": ".github/workflows/other.yml"},
                        {"head_repository": {"full_name": "invented/fork"}}):
            with self.subTest(changes=changes):
                self.assertFalse(self.ask(self.run_of(**changes))[0])
        self.assertFalse(self.ask()[0])

    def test_the_newest_ended_run_decides(self):
        self.merge()
        self.assertFalse(self.ask(self.run_of(id=2, conclusion="failure"), self.run_of(id=1))[0])
        self.assertTrue(self.ask(self.run_of(id=1, conclusion="failure"), self.run_of(id=2))[0])

    def test_a_commit_which_is_not_such_a_merge_is_not_checked(self):
        self.assertFalse(self.ask(self.run_of())[0])  # No parent.
        self.change("later")
        found, said = self.ask(self.run_of())  # One parent, as a squash, a fast forward or a direct push leaves.
        self.assertFalse(found)
        self.assertIn("not a merge of two commits", said)
        self.merge()  # The tree holds what the head never had.
        self.assertFalse(self.ask(self.run_of())[0])

    def test_a_head_which_holds_what_main_gained_by_other_commits_is_checked(self):
        # Main gains the same file by a commit of its own, as a merge commit of an earlier branch does.
        self.change("shared")
        self.git("checkout", "-q", "work")
        self.head = self.change("shared")
        self.git("checkout", "-q", "main")
        self.merge()
        self.assertTrue(self.ask(self.run_of())[0])

    def test_a_run_which_tested_another_tree_proves_nothing(self):
        # Main held a file when the run started which it had lost again at the merge.
        self.change("withdrawn")
        during = f"2000-01-01T00:{self.minute:02}:30Z"
        Path("withdrawn").unlink()
        self.change("later")
        Path("later").unlink()
        self.git("add", "--all")
        self.git("commit", "-qm", "gone")
        self.merge()
        self.assertFalse(self.ask(self.run_of(created_at=during))[0])
        self.assertTrue(self.ask(self.run_of())[0])

    def test_a_question_which_cannot_be_answered_runs_the_checks(self):
        self.merge()
        summary = Path("summary")
        for name, environment in (("no token", {}), ("no server", {"GITHUB_TOKEN": "invented",
                                                                  "GITHUB_API_URL": "http://127.0.0.1:9"})):
            with self.subTest(name), patch.dict(os.environ, {"GITHUB_REPOSITORY": REPOSITORY,
                                                              "GITHUB_STEP_SUMMARY": str(summary), **environment},
                                                clear=False), patch("builtins.print") as printed:
                if not environment:
                    os.environ.pop("GITHUB_TOKEN", None)
                checked.main()
                printed.assert_called_once_with("already_checked=false")
                self.assertIn("could not be answered", summary.read_text(encoding="utf-8"))


if __name__ == "__main__":
    unittest.main()
