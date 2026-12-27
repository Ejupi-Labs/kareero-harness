"""A real application record belongs to one earlier draft in the same company."""

from contextlib import contextmanager, nullcontext
from pathlib import Path
from unittest import TestCase
from unittest.mock import Mock, patch

import installed_applicant_check as applicant
import installed_company_draft_check as actor
import installed_company_draft_window as draft
from test_installed_company_draft_check import PINS, VIEW


ROUTE = "company-application-history"
BIND = "bind_installed_open_application_drafts"
READ = "verify_installed_open_application_history"
DIGEST = "e9" * 32
BASELINE = "KAREERO_COMPANY_ORIGINAL_DRAFTS " + DIGEST
VERIFIED = "KAREERO_COMPANY_HISTORY_CONFIRMED"
DRAFTS = ("companies-and-files-verified", "writing-window") + draft.WRITE_STEPS + (
    "writer-closed", "original-drafts-bound")
RECORD = ("report-company-opened", "newer-draft-empty", "original-draft-empty", "application-reviewed",
          "application-recorded", "interview-reviewed", "interview-recorded", "reported-draft-restored")
REOPEN = ("original-report-reopened", "newer-draft-still-empty")
ORIGINALS = {"enrollment": "a" * 64, "genesis": "b" * 64, "originals": "c" * 64, "drafts": "d" * 64}
SAVED = dict(ORIGINALS, saved="e" * 64)
ALL = (applicant.START + applicant.ENROLLMENT + DRAFTS + ("history-window",) + RECORD
       + ("history-closed", "save-verified", "reader-window", draft.READ_STEPS[0]) + REOPEN
       + draft.READ_STEPS[1:] + ("reader-closed", "unchanged-after-read"))


def envelope():
    return dict(applicant.new_receipt(ROUTE, PINS), outcome="PASS", reason="complete", viewports=[VIEW] * 4,
                observations=list(ALL), evidence=dict(SAVED, afterRead=SAVED["saved"]))


def transcript(role, marker):
    exact = actor.MODULE + role
    return (f"\nrunning 1 test\ntest {exact} ... ok\n\nsuccesses:\n\n---- {exact} stdout ----\n"
            f"{marker}\n\nsuccesses:\n    {exact}\n\n"
            "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1050 filtered out; finished in 0.05s\n").encode()


class ApplicationHistoryCheck(TestCase):
    def test_only_the_complete_report_and_the_read_only_visit_can_pass(self):
        row = envelope()
        self.assertEqual(row["schema"], "installed-company-application-history-v1")
        self.assertEqual(applicant.required_observations(ROUTE), ALL)
        self.assertEqual(applicant.valid_receipt(row, ROUTE, PINS, 0), row)
        for other in ("company-draft", "company-priorities"):
            self.assertIsNone(applicant.valid_receipt(row, other, PINS, 0))
        self.assertIsNone(applicant.valid_receipt(row, ROUTE, PINS, 97))
        for index in range(len(ALL)):
            events = list(ALL[:index] + ALL[index + 1:])
            self.assertIsNone(applicant.valid_receipt(dict(row, observations=events), ROUTE, PINS, 0))
        for delta in (
            dict(fixtureSha256="0" * 64), dict(viewports=[VIEW] * 3),
            dict(viewports=[VIEW] * 3 + [dict(VIEW, height=650)]),
            dict(evidence=dict(row["evidence"], afterRead="0" * 64)),
            dict(evidence=dict(row["evidence"], drafts=SAVED["saved"])),
            dict(evidence=SAVED), dict(archiveSha256="f" * 64), dict(desktopSha256="f" * 64),
            dict(observations=list(ALL[:-2] + ALL[-2:][::-1])),
        ):
            with self.subTest(delta=tuple(delta)):
                self.assertIsNone(applicant.valid_receipt(dict(row, **delta), ROUTE, PINS, 0))

    def test_each_history_failure_binds_only_its_observed_prefix(self):
        for step in RECORD + REOPEN:
            prefix = list(ALL[:ALL.index(step)])
            keys = ORIGINALS if step in RECORD else SAVED
            views = [VIEW] * (3 if step in RECORD else 4)
            failure = dict(envelope(), observations=prefix, outcome="FAIL", reason="application-history-" + step,
                           evidence=keys, viewports=views)
            self.assertEqual(applicant.valid_receipt(failure, ROUTE, PINS, 0), failure)
            for delta in (dict(observations=prefix + [step]), dict(evidence=dict(keys, afterRead="e" * 64)),
                          dict(outcome="PASS"), dict(viewports=views[:-1]), dict(reason="application-history-later")):
                self.assertIsNone(applicant.valid_receipt(dict(failure, **delta), ROUTE, PINS, 0))

    def test_exact_closed_actor_output_and_no_truncated_or_crossed_confirmation(self):
        self.assertEqual(actor.result(transcript(BIND, BASELINE), BIND), DIGEST.encode())
        self.assertIsNone(actor.result(transcript(READ, VERIFIED), READ))
        for role, expected in ((BIND, BASELINE), (READ, VERIFIED)):
            good = transcript(role, expected)
            with self.assertRaises(applicant.CheckFailure):
                actor.result(good, role, 1)
            for bad in (good[:good.index(b"test result")], good + good, b"private\n" + good,
                        transcript(role, expected + "0"), transcript(role, expected + "\n" + expected),
                        transcript(role, BASELINE if role == READ else VERIFIED),
                        transcript(actor.READ, expected), transcript(role, expected.lower())):
                with self.assertRaises(applicant.CheckFailure):
                    actor.result(bad, role)

    def test_no_malformed_draft_binding_can_reach_an_actor(self):
        for raw in (b"", b"seed", b"seed\n" + b"0" * 63, b"seed\n" + b"A" * 64,
                    b"seed\n" + DIGEST.encode() + b"\n", b"a\nb\n" + DIGEST.encode()):
            with self.assertRaisesRegex(applicant.CheckFailure, "fixture-input"):
                actor.actor(Path("/closed/home"), PINS, READ, raw)

    def test_only_the_two_bound_drafts_move_to_a_separate_report_and_reader(self):
        seed = b"company-fixture"
        bound = seed + b"\n" + DIGEST.encode()
        before, after, altered = "d" * 64, "e" * 64, "f" * 64
        valid = [before, before, after, after, after, after]
        cases = [(valid, DIGEST.encode(), None), (valid, b"incomplete", "fixture-verify"),
                 ([before] * 6, DIGEST.encode(), "originals-changed"),
                 (valid[:4] + [altered] * 2, DIGEST.encode(), "originals-changed")]
        for index in (1, 3, 5):
            changed = valid.copy()
            changed[index] = altered
            cases.append((changed, DIGEST.encode(), "originals-changed"))
        for snapshots, binding, refusal in cases:
            receipt = dict(envelope(), observations=list(applicant.START + applicant.ENROLLMENT),
                           evidence={"enrollment": "a" * 64, "genesis": "b" * 64}, viewports=[VIEW],
                           outcome="INCOMPLETE", reason="unexpected-failure")
            order = []

            @contextmanager
            def launch():
                order.append("open")
                app = Mock(viewport=VIEW)
                app.close.side_effect = lambda: order.append("closed")
                yield app
                app.close.assert_called_once_with()
                order.append("retired")

            def closed(home, pins, role, original=b""):
                if role != actor.SEED:
                    self.assertEqual(order[-1], "retired")
                order.append(role)
                if role == actor.SEED:
                    self.assertEqual(original, b"")
                    return seed
                if role == BIND:
                    self.assertEqual(original, seed)
                    return binding
                self.assertEqual((role, original), (READ, bound))

            def follow(steps):
                def advance(app, documents, observe):
                    self.assertEqual(documents, "both-versions")
                    for step in steps:
                        observe(step)
                return advance

            def reopened(app, company, documents, observe):
                self.assertEqual(company, "original")
                follow(REOPEN)(app, documents, observe)

            def reader(app, documents, observe, *, verify_history):
                observe(draft.READ_STEPS[0])
                verify_history(app, "original", documents, observe)
                follow(draft.READ_STEPS[1:])(app, documents, observe)

            expected = self.assertRaisesRegex(applicant.CheckFailure, refusal) if refusal else nullcontext()
            with (self.subTest(snapshots=snapshots, refusal=refusal), patch.object(actor, "actor", side_effect=closed),
                  patch.object(actor, "handoff", return_value="both-versions"),
                  patch.object(actor, "protected", return_value={}),
                  patch.object(actor, "snapshot_digest", side_effect=snapshots),
                  patch.object(draft, "write_drafts", follow(draft.WRITE_STEPS)),
                  patch.object(draft, "read_drafts", reader),
                  patch("installed_application_history_window.write_history", follow(RECORD)),
                  patch("installed_application_history_window.read_history", reopened), expected):
                actor.visit(Mock(launch=launch), None, PINS, receipt, None, None, None)

            if refusal:
                self.assertNotEqual(receipt["outcome"], "PASS")
                self.assertNotIn("unchanged-after-read", receipt["observations"])
                if refusal == "fixture-verify" or snapshots[0] != snapshots[1]:
                    self.assertEqual(order.count("open"), 1)
                elif snapshots[2] == before or snapshots[2] != snapshots[3]:
                    self.assertEqual(order.count("open"), 2)
            else:
                self.assertEqual(receipt["outcome"], "PASS")
                self.assertEqual(tuple(receipt["observations"]), ALL)
                self.assertEqual(receipt["viewports"], [VIEW] * 4)
                self.assertEqual(receipt["evidence"]["drafts"], before)
                self.assertEqual(receipt["evidence"]["afterRead"], after)
                self.assertEqual(order, [actor.SEED, "open", "closed", "retired", BIND,
                                         "open", "closed", "retired", READ, "open", "closed", "retired", READ])
