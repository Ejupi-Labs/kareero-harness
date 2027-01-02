"""Check which jobs of the Checks workflow each event and chosen part selects."""
import re
import unittest
from pathlib import Path


WORKFLOW = Path(__file__).resolve().parents[1] / ".github" / "workflows" / "check.yml"
# The job every other job waits for. It belongs to no part and runs only for a push to main.
FIRST = "already-checked"
PARTS = {
    "linux": {"linux-native", "linux-tests-needing-their-own-build", "linux-lint", "linux-saved-criteria-count"},
    "windows": {"windows-arm64", "windows-script-tests"},
    "accounts": {"applicant-account-programs", "applicant-account-part", "applicant-account"},
    "interface": {"interface-tests-linux", "every-test-is-run"},
    "others": {"linux-installed-applicant", "script-tests", "retained-cv-files", "retained-cv-tests",
               "ordinary-saved-pages-arm64"},
}


def jobs(workflow):
    body = workflow.split("\njobs:\n", 1)[1]
    blocks = re.split(r"(?m)^  ([\w-]+):\n", body)[1:]
    return dict(zip(blocks[::2], blocks[1::2]))


def condition(block):
    found = re.search(r"(?m)^    if: (>-\n(?:      .*\n)+|.*\n)", block)
    return " ".join(found[1].removeprefix(">-").split())


def selected(expression, event, part, answers=None):
    """Evaluate the few operators these conditions use, for the official repository's own branches.

    An answer is what an earlier job said. A job which gave none left its output empty, and every job whose
    result is asked for succeeded unless an answer named "<job>.result" says otherwise.
    """
    text = re.sub(r"needs\.([\w-]+)\.outputs\.\w+", lambda found: repr((answers or {}).get(found[1], "")), expression)
    text = re.sub(r"needs\.([\w-]+)\.result", lambda found: repr((answers or {}).get(found[1] + ".result", "success")),
                  text)
    text = text.replace("!cancelled()", "True").replace("github.ref ==", "'refs/heads/main' ==")
    for name, value in (("github.event.pull_request.head.repo.full_name", "'Ejupi-Labs/kareero-harness'"),
                        ("github.event_name", repr(event)), ("github.repository", "'Ejupi-Labs/kareero-harness'"),
                        ("inputs.part", repr(part)), ("always()", "True"), ("&&", " and "), ("||", " or ")):
        text = text.replace(name, value)
    return eval(text, {"__builtins__": {}})


class ChooseAPartOfTheChecks(unittest.TestCase):
    def setUp(self):
        self.workflow = WORKFLOW.read_text(encoding="utf-8")
        self.jobs = jobs(self.workflow)

    def chosen(self, event, part, answers=None):
        return {name for name, block in self.jobs.items() if selected(condition(block), event, part, answers)}

    def test_the_choice_lists_everything_and_each_part(self):
        options = self.workflow.split("        options:\n", 1)[1].split("\n\n", 1)[0]
        self.assertEqual(re.findall(r"- (\w+)", options), ["everything", *PARTS])
        self.assertIn("        type: choice\n        default: everything\n", self.workflow)

    def test_every_job_belongs_to_one_part(self):
        self.assertEqual(sorted(self.jobs), sorted([FIRST, *(name for names in PARTS.values() for name in names)]))

    def test_a_manual_start_runs_the_chosen_part(self):
        for part, names in PARTS.items():
            with self.subTest(part=part):
                self.assertEqual(self.chosen("workflow_dispatch", part), names)
        for part in ("everything", ""):
            self.assertEqual(self.chosen("workflow_dispatch", part), set(self.jobs) - {FIRST})

    def test_pull_requests_and_pushes_are_not_narrowed(self):
        self.assertEqual(self.chosen("pull_request", ""), set(self.jobs) - {FIRST})
        # The installed applicant job never ran for a push.
        self.assertEqual(self.chosen("push", ""), set(self.jobs) - {"linux-installed-applicant"})

    def test_only_a_plain_no_leaves_the_retained_cv_tests_out(self):
        for event in ("pull_request", "push", "workflow_dispatch"):
            with self.subTest(event=event):
                everything = self.chosen(event, "")
                unneeded = self.chosen(event, "", {"retained-cv-files": "false"})
                self.assertEqual(everything - unneeded, {"retained-cv-tests"})
                self.assertEqual(self.chosen(event, "", {"retained-cv-files": "true"}), everything)

    def test_only_a_plain_yes_leaves_out_every_job_of_a_push_to_main(self):
        everything = self.chosen("push", "")
        self.assertEqual(self.chosen("push", "", {FIRST: "true"}), {FIRST})
        self.assertEqual(self.chosen("push", "", {FIRST: "false"}), everything)
        for name, block in self.jobs.items():
            if name != FIRST:
                self.assertRegex(block, rf"(?m)^    needs: (?:{FIRST}|\[{FIRST}, [\w-]+\])\n", name)
        self.assertIn("if: github.event_name == 'push' && github.ref == 'refs/heads/main'\n", self.jobs[FIRST])
        self.assertIn("    permissions:\n      actions: read\n      contents: read\n", self.jobs[FIRST])

    def test_a_failed_build_of_the_account_programs_leaves_the_parts_out_and_fails_the_check(self):
        everything = self.chosen("pull_request", "")
        for result in ("failure", "cancelled", "skipped"):
            with self.subTest(result=result):
                left = self.chosen("pull_request", "", {"applicant-account-programs.result": result})
                self.assertEqual(everything - left, {"applicant-account-part"})
                # The closing job still runs, and it accepts nothing but success of the parts.
                self.assertIn("applicant-account", left)

    def test_only_manual_starts_replace_each_other(self):
        rule = self.workflow.split("\nconcurrency:\n", 1)[1].split("\npermissions:\n", 1)[0]
        self.assertIn("github.event_name == 'workflow_dispatch' && github.ref || github.run_id", rule)
        self.assertIn("cancel-in-progress: ${{ github.event_name == 'workflow_dispatch' }}", rule)
        for part in PARTS:
            self.assertIn(f"inputs.part == '{part}' && '{part}'", rule)

    def test_the_choice_is_only_compared(self):
        for line in self.workflow.splitlines():
            self.assertEqual(line.count("inputs.part"), len(re.findall(r"inputs\.part == '\w*'", line)), line)


if __name__ == "__main__":
    unittest.main()
