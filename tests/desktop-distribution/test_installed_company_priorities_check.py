"""The installed comparison has its own complete receipt and account proof."""

from contextlib import contextmanager, nullcontext
from pathlib import Path
import unittest
from unittest.mock import Mock, patch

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
FIRST_PREFIX = "company-priorities-priority-company-verified-"
FIRST_DETAILS = (
    "fresh-read", "fresh-arrival", "company-recheck", "saved-reason", "source-status",
    "source-quote", "source-address", "opener-binding", "opener-focus", "comparison-arrival",
    "comparison-owner", "comparison-focus", "empty-wording", "empty-assessment",
    "empty-favorable", "empty-contrary", "empty-conflicting", "empty-unknown",
)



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

    def test_first_comparison_diagnostics_require_exact_draft_prefix_and_evidence(self):
        before = list(ALL[:ALL.index(WRITE[0])])
        keys = ("enrollment", "genesis", "originals")
        original = envelope()
        row = dict(original, observations=before, outcome="FAIL", viewports=[VIEW] * 2,
                   evidence={key: original["evidence"][key] for key in keys})
        for detail in (*FIRST_DETAILS, "unknown", "source-address-private"):
            reason = FIRST_PREFIX + detail
            with self.subTest(detail=detail):
                report = row | {"reason": reason}
                accepted = applicant.valid_receipt(report, ROUTE, PINS, 0)
                self.assertEqual(accepted, report if detail in FIRST_DETAILS else None)
                self.assertNotIn(reason, applicant.reasons(draft.ROUTE))
                for changes in ({"observations": before[:-1]}, {"observations": [*before, WRITE[0]]},
                                {"evidence": report["evidence"] | {"saved": "e" * 64}},
                                {"evidence": {"enrollment": "a" * 64, "genesis": "b" * 64}},
                                {"outcome": "INCOMPLETE"}):
                    self.assertIsNone(applicant.valid_receipt(report | changes, ROUTE, PINS, 0))

    def test_criteria_diagnostics_require_exact_review_prefix_and_original_evidence(self):
        details = ('set', 'first-wording', 'first-weight', 'add', 'second-wording',
                   'second-scope', 'team-name', 'second-weight', 'submit', 'review-arrival')
        details += tuple('first-wording-' + reason for reason in (
            'old-view', 'editor', 'target', 'focus', 'editable', 'value', 'input', 'readback',
        ))
        details += tuple('review-' + reason for reason in (
            'acquisition', 'owner', 'ready-state', 'first-save-notice', 'scope-warning', 'questions', 'totals', 'comparison',
            'summary-group', 'summary-items', 'summary-wording', 'assessment-group', 'question-items',
            'question-wording', 'question-scope',
        ))
        prefix = 'company-priorities-priority-criteria-reviewed-'
        before = list(ALL[:ALL.index(WRITE[1])])
        original = envelope()
        row = dict(original, observations=before, outcome='FAIL', viewports=[VIEW] * 2,
                   evidence={key: original['evidence'][key] for key in ('enrollment', 'genesis', 'originals')})
        for detail in (*details, 'unknown', 'team-name-private'):
            with self.subTest(detail=detail):
                reason = prefix + detail
                report = row | {'reason': reason}
                self.assertEqual(applicant.valid_receipt(report, ROUTE, PINS, 0), report if detail in details else None)
                self.assertNotIn(reason, applicant.reasons(draft.ROUTE))
                for change in ({'observations': before[:-1]}, {'observations': [*before, WRITE[1]]},
                               {'observations': list(ALL[:ALL.index(WRITE[2])])},
                               {'evidence': {}}, {'evidence': report['evidence'] | {'saved': 'e' * 64}},
                               {'outcome': 'INCOMPLETE'}):
                    self.assertIsNone(applicant.valid_receipt(report | change, ROUTE, PINS, 0))

    def test_first_company_comparison_keeps_both_checks_and_stops_at_exact_boundary(self):
        from installed_company_priorities_window import write_priorities
        import installed_company_priorities_window as comparison

        def row(path, role, name="", *, focused=False):
            states = {"VISIBLE", "SHOWING", "ENABLED", "SENSITIVE", "FOCUSABLE"}
            if focused:
                states.add("FOCUSED")
            return {"path": path, "identity": object(), "role": role, "name": name, "text": "", "states": states}

        class FirstComparisonCompleted(Exception):
            pass

        refresh_read_faults = ("refresh-focus", "refresh-history", "refresh-dispatch")
        refresh_arrival_faults = ("refresh-owner", "refresh-old-view", "refresh-action", "refresh-prepare",
                                  "refresh-status", "refresh-source", "refresh-peer", "refresh-budget")
        for fault in (None, *FIRST_DETAILS, "terminal-quote", *refresh_read_faults, *refresh_arrival_faults):
            with self.subTest(fault=fault):
                d = comparison.draft
                company = d.company_heading(d.ORIGINAL)
                fresh = row((0, 5), "push button", "Read saved company evidence", focused=fault != "refresh-focus")
                opener = row((0, 6), "push button", comparison.PRIORITIES, focused=True)
                source = [
                    row((0,), "landmark", d.COMPANY_REGION), row((0, 0), "heading", company),
                    row((0, 1), "paragraph", d.REASON), row((0, 2), "paragraph", d.ORIGINAL_SOURCE_CONFIRMED),
                    row((0, 3), "blockquote", comparison.OFFICIAL_QUOTE), row((0, 4), "static", comparison.ORIGINAL_URL),
                    opener,
                ]
                app_region = row((0, 7), "landmark", d.APPLICATION_HEADING)
                app_heading = row((0, 7, 0), "heading", d.APPLICATION_HEADING)
                prepare = row((0, 7, 1), "push button", "Prepare an open application")
                refresh_status = row((0, 8), "status", f"Saved company evidence refreshed for {company}.")
                before = [source[0], source[1], *source[2:6], fresh, app_region, app_heading]
                if fault == "refresh-history":
                    before.append(row((0, 9), "landmark", "Saved drafts"))
                focused_heading = dict(source[1], states=source[1]["states"] | {"FOCUSED"})
                ready = [source[0], focused_heading, *source[2:6], app_region, app_heading, prepare, refresh_status]
                if fault == "refresh-owner":
                    focused_heading["identity"] = object()
                if fault == "refresh-old-view":
                    ready = [entry for entry in ready if entry not in (prepare, refresh_status)]
                    ready.append(dict(fresh, states=fresh["states"] - {"FOCUSED"}))
                if fault == "refresh-action":
                    ready.append(dict(fresh, states=fresh["states"] - {"FOCUSED"}))
                if fault == "refresh-prepare":
                    prepare["states"].remove("ENABLED")
                if fault == "refresh-status":
                    refresh_status["name"] = f"Saved company evidence refreshed for {d.company_heading(d.PEER)}."
                if fault == "refresh-source":
                    ready = [entry for entry in ready if entry is not source[3]]
                if fault == "refresh-peer":
                    ready.append(row((2, 0), "heading", d.company_heading(d.PEER)))
                entered = [
                    row((1,), "landmark", comparison.PRIORITIES),
                    row((1, 0), "heading", comparison.PRIORITIES, focused=True),
                    row((1, 1), "paragraph", d.GOAL), row((1, 2), "paragraph", company),
                    row((1, 3), "static", comparison.ORIGINAL_URL),
                    row((1, 4), "paragraph", "Saved on this device · 2026-04-20 08:30 UTC"),
                ]
                current = [
                    row((1, 5), "region"), row((1, 5, 0), "heading", comparison.CURRENT),
                    row((1, 5, 1), "paragraph", "No priorities saved for this goal."),
                    row((1, 5, 2), "paragraph", "Unassessed"), row((1, 5, 3), "description list"),
                ]
                for index, label in enumerate(comparison.COMPONENTS):
                    current.extend((row((1, 5, 3, 2 * index), "description term", label),
                                    row((1, 5, 3, 2 * index + 1), "description value",
                                        "1" if fault == "empty-" + label.lower() else "0")))
                keys, checks, steps, refreshes, arrivals = [], [], [], [], []
                app = Mock()
                now = 100

                def key(value):
                    if fault == "refresh-dispatch" and not keys:
                        raise applicant.CheckFailure("company-draft-company")
                    keys.append(value)

                app.key.side_effect = key

                def focus(_app, heading, label, *, visit=None, surface=None):
                    self.assertIsNone(visit)
                    self.assertIsNone(surface)
                    self.assertEqual(heading, company)
                    checks.append(label)
                    if fault == "fresh-read" and label == fresh["name"]:
                        raise applicant.CheckFailure("company-draft-control")
                    if label == fresh["name"]:
                        return fresh, before
                    return (dict(opener, identity=object()) if fault == "opener-binding" else opener), source

                def wait(_app, confirm, step, **_kwargs):
                    if len(keys) == 1:
                        already_checked = "company-inventory" in checks
                        checks.append("company-inventory")
                        damage = {"saved-reason": 2, "source-status": 3, "source-quote": 4,
                                  "source-address": 5, "company-recheck": 1}.get(fault)
                        frames = [source]
                        if damage is not None and (fault == "company-recheck" or not already_checked):
                            frames = [source[:damage] + source[damage + 1:]]
                        if fault == "terminal-quote":
                            frames = [[row for index, row in enumerate(source) if index != absent]
                                      for absent in (5, 4)]
                    elif "arrived" not in checks:
                        checks.append("arrived")
                        frames = ([entered[2:]] if fault == "comparison-arrival" else
                                  [entered[1:]] if fault == "comparison-owner" else [entered])
                    else:
                        frames = [[*entered, *(current[:2] + current[3:] if fault == "empty-wording" else
                                               current[:4] + current[5:] if fault == "empty-assessment" else current)]]
                    for frame in frames:
                        result = confirm(frame)
                        if result is not None:
                            return result
                    raise applicant.CheckFailure("company-draft-" + step)

                def visible(control):
                    if (fault == "opener-focus" and control is opener
                            or fault == "comparison-focus" and control is entered[1]):
                        raise applicant.CheckFailure("control-unavailable")

                actual_arrival = d.await_destination

                def normal_arrival(*args, **kwargs):
                    arrivals.append(kwargs.get("deadline"))
                    return actual_arrival(*args, **kwargs)

                def destination(_app, *, visit, surface, deadline):
                    nonlocal now
                    self.assertEqual(keys, ["Return"])
                    if surface == "company-refresh":
                        refreshes.append(deadline)
                        if fault == "refresh-budget":
                            now = deadline
                        if len(refreshes) == 1 and fault in (None, "refresh-old-view"):
                            return [source[0], source[1]]
                        return [source[0], focused_heading]
                    self.assertEqual((visit, surface), ("writer", "company-detail"))
                    if fault == "fresh-arrival":
                        return [source[0], source[1]]
                    return ready

                def snapshot(_app, **_kwargs):
                    return ready if len(keys) == 1 and comparison.PRIORITIES not in checks else source

                def observed(step):
                    steps.append(step)
                    raise FirstComparisonCompleted

                app.visible.side_effect = visible
                with (patch.object(d, "exact_inventory", return_value=nullcontext()),
                      patch.object(d, "validate_documents"),
                      patch.object(d, "focus", side_effect=focus),
                      patch.object(d, "wait", side_effect=wait),
                      patch.object(d, "snapshot", side_effect=snapshot),
                      patch.object(d, "require_note_focus"),
                      patch.object(d, "keyboard"),
                      patch.object(d, "destination_tree", side_effect=destination),
                      patch.object(d.time, "monotonic", side_effect=lambda: now),
                      patch.object(d.time, "sleep"),
                      patch.object(d, "await_destination", side_effect=normal_arrival)):
                    if fault is None:
                        with self.assertRaises(FirstComparisonCompleted):
                            write_priorities(app, object(), observed)
                        self.assertEqual(steps, [WRITE[0]])
                        self.assertEqual(checks.count("company-inventory"), 2)
                        self.assertEqual(refreshes, [115, 115])
                        self.assertEqual(arrivals, [115])
                    else:
                        detail = ("source-quote" if fault == "terminal-quote" else
                                  "fresh-read" if fault in refresh_read_faults else
                                  "fresh-arrival" if fault in refresh_arrival_faults else fault)
                        with self.assertRaisesRegex(applicant.CheckFailure, "^" + FIRST_PREFIX + detail + "$"):
                            write_priorities(app, object(), observed)
                        self.assertEqual(steps, [])
                expected = 0 if fault == "fresh-read" or fault in refresh_read_faults else (2 if fault is None or
                    fault.startswith(("comparison-", "empty-")) else 1)
                self.assertEqual(keys, ["Return"] * expected)
                if fault in (*refresh_read_faults, *refresh_arrival_faults, "fresh-read", "fresh-arrival"):
                    self.assertNotIn("company-inventory", checks)
                    self.assertNotIn(comparison.PRIORITIES, checks)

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
