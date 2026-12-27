"""The installed comparison has its own complete receipt and account proof."""

from contextlib import contextmanager
from pathlib import Path
import unittest
from unittest.mock import patch

import installed_applicant_check as applicant
import installed_company_draft_check as draft
from installed_company_draft_window import READ_STEPS, WRITE_STEPS
from test_installed_company_draft_check import PINS, VIEW, output


ROUTE = "company-priorities"
READ = "verify_installed_company_priorities"
CONFIRMED = "KAREERO_COMPANY_PRIORITIES_CONFIRMED"
WRITE = ("priority-company-verified", "priority-criteria-reviewed", "priority-criteria-saved",
         "priority-official-evidence-reviewed", "priority-assessment-saved", "priority-scope-verified",
         "priority-namesake-unassessed", "priority-source-returned")
REOPEN = ("priority-namesake-reopened", "priority-original-reopened", "priority-assessment-reopened",
          "priority-evidence-reopened", "priority-passive-returned")
BEGIN = applicant.START + applicant.ENROLLMENT
ALL = (BEGIN + ("companies-and-files-verified", "writing-window") + WRITE_STEPS + WRITE
       + ("writer-closed", "save-verified", "reader-window") + READ_STEPS + REOPEN
       + ("reader-closed", "unchanged-after-read"))
SOURCE = Path(__file__).resolve().parent


def envelope():
    return dict(applicant.new_receipt(ROUTE, PINS), outcome="PASS", reason="complete", viewports=[VIEW] * 3,
                observations=list(ALL), evidence={"enrollment": "a" * 64, "genesis": "b" * 64,
                                                  "originals": "d" * 64, "saved": "e" * 64, "afterRead": "e" * 64})


class ComparisonEnvelope(unittest.TestCase):
    def test_only_the_two_complete_reviews_and_passive_return_can_pass(self):
        row = envelope()
        self.assertEqual(row["schema"], "installed-company-priorities-v1")
        self.assertEqual(applicant.required_observations(ROUTE), ALL)
        self.assertEqual(applicant.valid_receipt(row, ROUTE, PINS, 0), row)
        self.assertIsNone(applicant.valid_receipt(row, ROUTE, PINS, 97))
        self.assertIsNone(applicant.valid_receipt(row, draft.ROUTE, PINS, 0))
        for step in WRITE + REOPEN:
            reduced = [value for value in ALL if value != step]
            self.assertIsNone(applicant.valid_receipt(row | {"observations": reduced}, ROUTE, PINS, 0))
        for change in ({"schema": "installed-company-draft-v1"}, {"viewports": [VIEW] * 2},
                       {"fixtureSha256": "d" * 64}, {"evidence": row["evidence"] | {"afterRead": "a" * 64}},
                       {"observations": list(applicant.required_observations(draft.ROUTE))}):
            self.assertIsNone(applicant.valid_receipt(row | change, ROUTE, PINS, 0))

    def test_each_refusal_requires_the_exact_prior_observations_and_account_evidence(self):
        for step in WRITE + REOPEN:
            reason = "company-priorities-" + step
            before = list(ALL[:ALL.index(step)])
            keys = ("enrollment", "genesis", "originals") + (("saved",) if step in REOPEN else ())
            row = dict(envelope(), observations=before, outcome="FAIL", reason=reason,
                       viewports=[VIEW] * (3 if step in REOPEN else 2),
                       evidence={key: envelope()["evidence"][key] for key in keys})
            self.assertEqual(applicant.valid_receipt(row, ROUTE, PINS, 0), row)
            self.assertNotIn(reason, applicant.reasons(draft.ROUTE))
            for change in ({"observations": before[:-1]}, {"observations": [*before, step]},
                           {"evidence": {}}, {"outcome": "INCOMPLETE"}, {"reason": reason + "-extra"}):
                self.assertIsNone(applicant.valid_receipt(row | change, ROUTE, PINS, 0))

    def test_the_closed_account_is_read_by_the_expected_selector_only(self):
        self.assertIsNone(draft.result(output(READ, CONFIRMED), READ))
        for raw, role, code in ((output(READ, draft.CONFIRMED), READ, 0),
                                (output(READ, CONFIRMED), draft.READ, 0),
                                (output(draft.READ, CONFIRMED), READ, 0),
                                (output(READ, CONFIRMED), READ, 1),
                                (output(READ, CONFIRMED + "\\n" + CONFIRMED), READ, 0)):
            with self.assertRaises(applicant.CheckFailure):
                draft.result(raw, role, code)

    def test_same_windows_close_before_each_independent_check_and_compare_the_original_pair(self):
        order = []

        class Window:
            viewport = VIEW

            def close(self):
                order.append("close")

        class Desktop:
            @contextmanager
            def launch(self):
                order.append("open")
                yield Window()
                order.append("retired")

        def actor(home, pins, role, original=b""):
            order.append(role)
            self.assertEqual(original, b"" if role == draft.SEED else b"original")
            if role == draft.SEED:
                return b"original"

        def journey(steps):
            def exercise(window, documents, observe):
                self.assertEqual(documents, "both-versions")
                for step in steps:
                    order.append(step)
                    observe(step)
            return exercise

        for changed in (False, True):
            order.clear()
            row = dict(envelope(), observations=list(BEGIN), outcome="INCOMPLETE", reason="unexpected-failure",
                       evidence={"enrollment": "a" * 64, "genesis": "b" * 64}, viewports=[VIEW])
            last = "f" * 64 if changed else "e" * 64
            with (patch.object(draft, "actor", side_effect=actor),
                  patch.object(draft, "handoff", return_value="both-versions"),
                  patch.object(draft, "protected", return_value={}),
                  patch.object(draft, "snapshot_digest", side_effect=["e" * 64] * 2 + [last, last]),
                  patch("installed_company_draft_window.write_drafts", journey(WRITE_STEPS)),
                  patch("installed_company_draft_window.read_drafts", journey(READ_STEPS)),
                  patch("installed_company_priorities_window.write_priorities", journey(WRITE)),
                  patch("installed_company_priorities_window.read_priorities", journey(REOPEN))):
                if changed:
                    with self.assertRaisesRegex(applicant.CheckFailure, "originals-changed"):
                        draft.visit(Desktop(), None, PINS, row, None, None, None)
                    self.assertNotIn("unchanged-after-read", row["observations"])
                else:
                    draft.visit(Desktop(), None, PINS, row, None, None, None)
                    self.assertEqual(row["outcome"], "PASS")
                    self.assertEqual(tuple(row["observations"]), ALL)
                self.assertEqual(order, [draft.SEED, "open", *WRITE_STEPS, *WRITE, "close", "retired", READ,
                                         "open", *READ_STEPS, *REOPEN, "close", "retired", READ])

    def test_only_explicit_manual_comparison_uses_the_disposable_login(self):
        script = (SOURCE / "run_installed_applicant.sh").read_text()
        workflow = (SOURCE.parents[1] / ".github/workflows/check.yml").read_text()
        branch = "refs/heads/feature/compare-a-followed-company-against-this-goal"
        for text in (script, workflow):
            for expected in (branch, "workflow_dispatch", "GITHUB_RUN_ATTEMPT", "GITHUB_SHA", "--priorities"):
                self.assertIn(expected, text)
        self.assertIn("installed_company_priorities_window.py", script)
        self.assertIn("summarize-priorities", script)
        self.assertIn("refs/heads/feature/prepare-a-personal-application-without-an-advertised-job", script)
        self.assertNotIn(ROUTE, applicant.ROUTES)
