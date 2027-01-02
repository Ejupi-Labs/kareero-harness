"""Check which jobs of the Checks workflow each event and chosen part selects."""
import re
import unittest
from pathlib import Path


WORKFLOW = Path(__file__).resolve().parents[1] / ".github" / "workflows" / "check.yml"
PARTS_SPECIFICATION = WORKFLOW.parents[2] / "specs" / "start-one-part-of-checks" / "spec.md"
# The job every other job waits for. It belongs to no part and runs only for a push to main.
FIRST = "already-checked"
PARTS = {
    "linux": {"linux-native", "linux-tests-needing-their-own-build", "linux-lint", "linux-saved-criteria-count"},
    "windows": {"windows-arm64", "windows-arm64-campaign-materials-tests", "windows-arm64-interface-tests",
                "windows-arm64-lints-and-separate-crates", "windows-script-tests"},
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

    def test_the_table_of_parts_names_the_jobs_of_each_part(self):
        rows = re.findall(r"(?m)^\| `(\w+)` \| (.*) \|$", PARTS_SPECIFICATION.read_text(encoding="utf-8"))
        self.assertEqual({part: sorted(re.findall(r"`([\w-]+)`", names)) for part, names in rows},
                         {part: sorted(names) for part, names in PARTS.items()})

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

    def test_every_answer_which_a_condition_reads_is_given_by_a_step_of_that_job(self):
        read = set(re.findall(r"needs\.([\w-]+)\.outputs\.(\w+)", self.workflow))
        self.assertLessEqual({(FIRST, "already_checked"), ("retained-cv-files", "needed")}, read)
        for job, name in sorted(read):
            with self.subTest(job=job, output=name):
                given = re.search(rf"(?m)^      {name}: \${{{{ steps\.([\w-]+)\.outputs\.(\w+) }}}}$", self.jobs[job])
                self.assertIsNotNone(given)
                self.assertEqual(given[2], name)
                self.assertRegex(self.jobs[job], rf"(?m)^        id: {given[1]}$")

    def test_each_question_is_answered_by_its_script(self):
        self.assertIn("      already_checked: ${{ steps.ask.outputs.already_checked }}\n", self.jobs[FIRST])
        self.assertIn("        id: ask\n"
                      "        env:\n"
                      "          GITHUB_TOKEN: ${{ github.token }}\n"
                      '        run: python3 -I tools/tree_already_checked.py >> "$GITHUB_OUTPUT"\n', self.jobs[FIRST])
        self.assertIn("          fetch-depth: 0\n", self.jobs[FIRST])
        asking = self.jobs["retained-cv-files"]
        self.assertIn("      needed: ${{ steps.choose.outputs.needed }}\n", asking)
        self.assertIn("          fetch-depth: 0\n", asking)
        self.assertIn("        id: choose\n", asking)
        # The first parent of a pull request's merge, or what the branch held before a push.
        self.assertIn("          BASE: ${{ github.event_name == 'pull_request' && 'HEAD^1' || "
                      "github.event_name == 'push' && github.event.before || '' }}\n", asking)
        self.assertIn('          python3 -I tools/job_needed.py --base "$BASE" --head HEAD \\\n'
                      "            --job .github/workflows/check.yml:retained-cv-tests tests/retained-cv "
                      '>> "$GITHUB_OUTPUT"\n', asking)

    def test_the_retained_cv_readers_are_downloaded_with_the_same_limits(self):
        shared = (WORKFLOW.parents[2] / "tools" / "install_packages.sh").read_text(encoding="utf-8")
        for text in (shared, self.jobs["retained-cv-tests"]):
            for option in ("timeout --kill-after=30s 5m apt-get", "Acquire::Retries=1", "Acquire::http::Timeout=30",
                           "Acquire::https::Timeout=30", "APT::Update::Error-Mode=any",
                           "Dir::Etc::SourceList=/etc/apt/sources.list.d/ubuntu.sources -o Dir::Etc::SourceParts=-",
                           'apt-get "${ubuntu[@]}" -o Acquire::Retries=1', 'sudo apt-get "${ubuntu[@]}" install '):
                self.assertIn(option, text)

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

    def test_the_two_windows_native_jobs_divide_the_tests_between_them(self):
        tests = "      - run: cargo test --manifest-path src-tauri/Cargo.toml --workspace --locked -- "
        first = self.jobs["windows-arm64"]
        second = self.jobs["windows-arm64-campaign-materials-tests"]
        self.assertEqual(re.findall(rf"(?m)^{tests}(.*)$", first), ["--skip 'campaign_materials::'"])
        self.assertEqual(re.findall(rf"(?m)^{tests}(.*)$", second), ["'campaign_materials::'"])
        # Apart from that choice and what follows it, both build and start the tests in the same way.
        self.assertEqual(first.split("      # The campaign materials tests")[0],
                         second.split("      # Exactly the tests which")[0])

    def test_each_windows_check_stands_in_one_job(self):
        steps = "".join(block for name, block in self.jobs.items() if name in PARTS["windows"])
        cargo = "cargo {} --manifest-path src-tauri/{}Cargo.toml"
        panta, pdf = "crates/panta-source/", "crates/pdf-document/"
        for command in ("run: npm run check\n", "run: npm test\n",
                        cargo.format("fmt", "") + " --all --check\n",
                        cargo.format("clippy", "") + " --workspace --locked --all-targets -- -D warnings\n",
                        cargo.format("fmt", panta) + " --check\n",
                        cargo.format("clippy", panta) + " --locked --all-targets -- -D warnings\n",
                        cargo.format("test", panta) + " --locked\n",
                        cargo.format("test", pdf) + " --locked\n",
                        "python -B tests/application-delivery/check_windows_campaign_journeys.py\n",
                        "test_windows_campaign_journeys.py\n",
                        "run: ./tests/application-delivery/installed-process-close.test.ps1\n",
                        "run: ./tests/application-delivery/worker_start_evidence.test.ps1\n",
                        "run: ./tests/application-delivery/worker_task_properties.test.ps1\n"):
            with self.subTest(command=command):
                self.assertEqual(steps.count(command), 1)

    def test_no_windows_check_is_switched_off_or_allowed_to_fail(self):
        self.assertNotIn("continue-on-error", self.workflow)
        windows = {name for name, block in self.jobs.items() if re.search(r"(?m)^    runs-on: windows-", block)}
        self.assertEqual(windows, PARTS["windows"])
        for name in sorted(windows):
            with self.subTest(job=name):
                self.assertNotRegex(self.jobs[name], r"(?m)^(?:      - |        )if:")

    def test_a_powershell_step_with_several_commands_ends_with_the_code_of_a_failed_one(self):
        # PowerShell reports only the last command of a step, so every command before it needs this line after it.
        leave = "if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }"
        several = 0
        for name, block in self.jobs.items():
            windows = re.search(r"(?m)^    runs-on: windows-", block)
            for number, step in enumerate(re.split(r"(?m)^      - ", block)[1:]):
                shell = re.search(r"(?m)^(?:        )?shell: (\S+)", step)
                if not (shell[1] in ("pwsh", "powershell") if shell else windows):
                    continue
                run = re.search(r"(?m)^(?:        )?run: (?:[|>].*\n((?:(?: {10}.*)?(?:\n|\Z))*)|(.*))", step)
                if not run:
                    continue
                commands = [command.strip() for line in (run[1] or run[2] or "").splitlines()
                            if not line.strip().startswith("#") for command in line.split(";") if command.strip()]
                several += len(commands) > 1
                with self.subTest(job=name, step=number):
                    self.assertEqual(commands[1::2], [leave] * len(commands[1::2]))
                    self.assertNotIn(leave, commands[0::2])
        # The campaign journeys step of Windows has several commands, so the rule was applied to one.
        self.assertGreater(several, 0)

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
