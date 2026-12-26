"""Test the package identity and the two intentional installed launches."""

import copy
from pathlib import Path
import subprocess
import tempfile
import unittest

import installed_packet_check as check


class InstalledApplicationRetirementTests(unittest.TestCase):
    def test_external_failure_keeps_the_private_route_identity_until_the_exit_trap(self):
        # Run only each subshell's declarations with an inert observer.
        # An external command can unwind function locals before EXIT.
        for route in ("packet", "inbox"):
            with self.subTest(route=route):
                script = Path(__file__).with_name(f"run_installed_{route}.sh").read_text()
                preamble = script.split("run_route() (", 1)[1].split("    cleanup() {", 1)[0]
                self.assertIn("trap 'cleanup' EXIT", preamble)
                probe = """
cleanup() {
    local status=$?
    trap - EXIT
    echo "$status $account $unit $stage $uid $created $service"
    exit "$status"
}
run_route() (
""" + preamble + """
    unit=selected
    stage=ephemeral
    uid=42
    created=yes
    service=yes
    /usr/bin/false
)
set +e
# The actual route redirects its output for the whole call.
run_route 2>&1
"""
                result = subprocess.run(['/usr/bin/bash', '--noprofile', '--norc', '-c', probe],
                                        env={}, capture_output=True, text=True, timeout=5)
                self.assertEqual(result.returncode, 1)
                self.assertEqual(result.stderr, "")
                self.assertEqual(result.stdout, f"1 kareero-{route}-check selected ephemeral 42 yes yes\n")


class InstalledPacketReceiptTests(unittest.TestCase):
    def setUp(self):
        self.pins = {name: "a" * width for name, width in check.PIN_LENGTHS.items()}
        self.passed = check.new_receipt(self.pins)
        self.passed.update(outcome="PASS", reason="complete", observations=list(check.STEPS),
                           viewports=[{"width": 960, "height": 700}, {"width": 960, "height": 700}],
                           recordsSha256="b" * 64)

    def test_first_fact_receipt_has_a_distinct_exact_order_and_cannot_reuse_baseline(self):
        first = check.new_receipt(self.pins, first_fact=True)
        first.update(outcome="PASS", reason="complete", observations=list(check.FIRST_FACT_STEPS),
                     viewports=self.passed['viewports'], recordsSha256='b' * 64)
        self.assertEqual(first['schema'], 'installed-local-first-fact-packet-v1')
        start = first['observations'].index('packet-opened-without-fact')
        self.assertEqual(first['observations'][start:start + 9], [
            'packet-opened-without-fact', 'application-answers-approved', 'fact-draft-entered',
            'application-returned-empty', 'fact-draft-resumed', 'fact-reviewed', 'fact-confirmed',
            'application-returned-unchecked', 'fact-explicitly-included'])
        self.assertEqual(check.checked_result(first, self.pins, 0, first_fact=True), first)
        self.assertIsNone(check.checked_result(first, self.pins, 0))
        self.assertIsNone(check.checked_result(self.passed, self.pins, 0, first_fact=True))
        for index in range(len(first['observations'])):
            broken = copy.deepcopy(first)
            del broken['observations'][index]
            self.assertIsNone(check.checked_result(broken, self.pins, 0, first_fact=True))

    def test_first_fact_reader_failure_is_admitted_only_after_the_unconfirmed_fact_draft(self):
        from installed_form_reader import FIRST_FACT_READER_FAILURES
        route = check.new_receipt(self.pins, first_fact=True)
        steps = check.FIRST_FACT_STEPS
        at = steps.index('fact-draft-entered') + 1
        for reason in sorted(FIRST_FACT_READER_FAILURES):
            with self.subTest(reason=reason):
                valid = {**route, 'reason': reason, 'observations': list(steps[:at]),
                         'viewports': [{'width': 960, 'height': 700}]}
                result = check.checked_result(valid, self.pins, 0, first_fact=True)
                self.assertEqual(result, valid)
                self.assertFalse(check.accepted(result))
                self.assertEqual(check.summary_exit(result), 42)
                for end in (at - 1, at + 1, steps.index('assessment-returned') + 1):
                    wrong = {**valid, 'observations': list(steps[:end])}
                    result = check.checked_result(wrong, self.pins, 0, first_fact=True)
                    self.assertIsNone(result)
                    self.assertEqual(check.summary_exit(result), 1)
                self.assertIsNone(check.checked_result({**valid, 'recordsSha256': 'b' * 64}, self.pins, 0, first_fact=True))
                older = check.new_receipt(self.pins)
                older.update(reason=reason, observations=list(check.STEPS[:check.STEPS.index('assessment-returned') + 1]),
                             viewports=valid['viewports'])
                self.assertIsNone(check.checked_result(older, self.pins, 0))
                self.assertEqual(check.summary_exit(check.checked_result(valid, self.pins, 97, first_fact=True)), 1)
                retired = check.checked_result({**valid, 'reason': 'packet-form-reader-retirement'}, self.pins, 0, first_fact=True)
                self.assertEqual(check.summary_exit(retired), 1)

    def test_both_manual_routes_require_the_closed_store_timestamp_before_reopening(self):
        from contextlib import contextmanager, nullcontext
        import os
        import sys
        from types import SimpleNamespace
        from unittest.mock import Mock, patch

        stamp = "2026-01-02T03:04:05.123Z"
        for first_fact in (False, True):
            for crossed in (False, True):
                with self.subTest(first_fact=first_fact, crossed=crossed):
                    options = {"first_fact": True} if first_fact else {}
                    steps = check.FIRST_FACT_PREPARE if first_fact else check.PREPARE
                    saved = SimpleNamespace(listing_id="same-original-listing", assessment_time="original assessment",
                                            packet_time=stamp, digest="b" * 64)
                    first, second = Mock(), Mock()
                    first.prepare.return_value = steps
                    second.reopen_and_export.return_value = check.REOPEN
                    first.observations, second.observations = list(steps), list(check.REOPEN)
                    for window in (first, second):
                        window.viewport = {"width": 960, "height": 700}
                        window.listing_ref = saved.listing_id
                        window.saved_assessment_time = saved.assessment_time
                        window.saved_packet_time = saved.packet_time
                    if crossed:
                        first.saved_packet_time = "2026-01-02T03:04:06.123Z"
                    order = []

                    @contextmanager
                    def launched(window, label):
                        order.append(label)
                        try:
                            yield window
                        finally:
                            order.append(label + "-retired")

                    def read_closed_store(*args, **kwargs):
                        self.assertEqual(order, ["first", "first-retired"])
                        first.close.assert_called_once_with()
                        order.append("closed-record")
                        return saved

                    desktop = Mock(past_processes=[first, second])
                    desktop.launch.side_effect = [launched(first, "first"), launched(second, "second")]
                    snapshot = Mock(side_effect=read_closed_store)
                    exports = Mock()
                    modules = {
                        "installed_packet_records": SimpleNamespace(snapshot=snapshot, confirm_export=exports),
                        "installed_packet_window": SimpleNamespace(Desktop=Mock(return_value=nullcontext(desktop))),
                    }
                    receipt = check.new_receipt(self.pins, first_fact=first_fact)
                    with (patch.dict(sys.modules, modules),
                          patch.dict(os.environ, {"XDG_DATA_HOME": "/synthetic/data", "XDG_CONFIG_HOME": "/synthetic/config"}),
                          patch.object(check.os.path, "lexists", return_value=False),
                          patch.object(check, "account_preflight", return_value=Path("/synthetic")),
                          patch.object(check, "install_package", return_value=Path("/synthetic/kareero"))):
                        if crossed:
                            with self.assertRaisesRegex(check.CheckFailure, "^native-state$"):
                                check.prove_route(SimpleNamespace(first_fact=first_fact), self.pins, receipt)
                        else:
                            check.prove_route(SimpleNamespace(first_fact=first_fact), self.pins, receipt)
                    workspace = Path("/synthetic/data") / check.APPLICATION
                    first.prepare.assert_called_once_with(**options)
                    snapshot.assert_called_once_with(workspace, **options)
                    if crossed:
                        self.assertEqual(order, ["first", "first-retired", "closed-record"])
                        second.reopen_and_export.assert_not_called()
                        exports.assert_not_called()
                    else:
                        self.assertEqual(order, ["first", "first-retired", "closed-record", "second", "second-retired"])
                        second.reopen_and_export.assert_called_once_with(stamp, **options)
                        exports.assert_called_once_with(workspace, saved, **options)
                        self.assertEqual(check.checked_result(receipt, self.pins, 0, first_fact=first_fact), receipt)

    def test_require_the_installed_release_and_both_complete_visits(self):
        self.assertEqual(check.checked_result(self.passed, self.pins, 0), self.passed)
        for key in self.pins:
            with self.subTest(pin=key):
                data = copy.deepcopy(self.passed)
                data["package"][key] = "f" * len(self.pins[key])
                self.assertIsNone(check.checked_result(data, self.pins, 0))
        for index, step in enumerate(check.STEPS):
            with self.subTest(missing=step):
                data = copy.deepcopy(self.passed)
                del data["observations"][index]
                self.assertIsNone(check.checked_result(data, self.pins, 0))
        self.assertIsNone(check.checked_result(self.passed, self.pins, 1))

    def test_do_not_publish_unvalidated_fields_or_partial_receipts(self):
        for changed in (
            {"observations": list(reversed(check.STEPS))},
            {"observations": list(check.STEPS) + ["unexpected"]},
            {"notes": "private text"}, {"reason": "private text"},
            {"recordsSha256": "short"}, {"recordsSha256": None},
            {"viewports": [{"width": 960, "height": 700}]},
            {"viewports": [{"width": 600, "height": 480, "extra": 0}] * 2},
            {"viewports": [{"width": 1, "height": 480}] * 2},
            {"outcome": "FAIL"}, {"outcome": "HELD"},
        ):
            with self.subTest(changed=changed):
                self.assertIsNone(check.checked_result(self.passed | changed, self.pins, 0))

    def test_a_bounded_failure_is_evidence_of_an_interruption_only(self):
        partial = check.new_receipt(self.pins)
        partial.update(observations=list(check.STEPS[:2]), reason="window-start", outcome="FAIL")
        self.assertEqual(check.checked_result(partial, self.pins, 0), partial)
        self.assertFalse(check.accepted(partial))
        self.assertFalse(check.accepted(None))
        self.assertTrue(check.accepted(check.checked_result(self.passed, self.pins, 0)))
        self.assertIsNone(check.checked_result(partial | {"reason": "complete"}, self.pins, 0))

    def test_only_a_retired_validated_visit_can_preserve_a_failure_and_continue(self):
        partial = check.new_receipt(self.pins)
        first = check.STEPS.index("assessment-returned") + 1
        partial.update(observations=list(check.STEPS[:first]), reason="packet-motivation-question",
                       viewports=[{"width": 960, "height": 700}])
        self.assertEqual(check.summary_exit(check.checked_result(partial, self.pins, 0)), 42)
        self.assertEqual(check.summary_exit(check.checked_result(self.passed, self.pins, 0)), 0)
        self.assertFalse(check.accepted(check.checked_result(partial, self.pins, 0)))
        self.assertTrue(check.accepted(check.checked_result(self.passed, self.pins, 0)))
        for unresolved in (check.checked_result(partial, self.pins, 97),
                           check.checked_result(partial, self.pins | {"tree": "d" * 40}, 0),
                           check.checked_result(partial | {"reason": "scope-retirement"}, self.pins, 0),
                           check.checked_result(partial | {"reason": "window-close"}, self.pins, 0),
                           check.checked_result(partial | {"reason": "unexpected-failure"}, self.pins, 0),
                           check.checked_result(partial | {"reason": "unknown"}, self.pins, 0)):
            self.assertEqual(check.summary_exit(unresolved), 1)
            self.assertFalse(check.accepted(unresolved))

    def test_packet_failure_codes_are_explicit_and_never_qualify_a_partial_run(self):
        reasons = (
            "packet-open-control", "packet-open-editor", "packet-motivation",
            "packet-form-reader-unavailable", "packet-form-reader-retirement", "packet-fact-relation",
            "packet-fact-empty-list", "packet-fact-caption-only",
            "packet-fact-include-changed", "packet-fact-include-session-note",
            "packet-fact-include-saved-vacancy", "packet-fact-include-unrelated-both",
            "packet-fact-include-duplicate-wording", "packet-fact-include-extra-prefix",
            "packet-fact-include-extra-suffix", "packet-fact-include-extra-around",
            "packet-fact-include-replacement", "packet-fact-include-empty-name", "packet-fact-next-unnamed",
            "packet-fact-next-review", "packet-fact-next-choice",
            "packet-fact-next-other", "packet-fact-next-unfocused",
            "packet-fact-deadline",
            "packet-fact-name", "packet-fact-duplicate", "packet-motivation-approval-readback",
            "packet-cv-wording-state", "packet-letter-wording-focus",
            "packet-motivation-control", "packet-motivation-focus", "packet-motivation-clipped",
            "packet-motivation-entry", "packet-motivation-readback",
            "packet-motivation-role", "packet-motivation-relation",
            "packet-motivation-approval", "packet-fact-selection", "packet-fact-control",
            "packet-fact-focus", "packet-fact-clipped", "packet-fact-key",
            "packet-fact-readback", "packet-cv-wording",
            "packet-letter-wording", "packet-preview-action", "packet-preview-ready",
            "packet-overview-scan", "packet-overview-heading", "packet-overview-listing",
            "packet-overview-address", "packet-overview-excerpt", "packet-overview-provenance",
            "packet-document-scan", "packet-documents-unseen", "packet-cv-contribution",
            "packet-letter-document", "packet-letter-motivation", "packet-letter-contribution",
            "packet-evidence-disclosure", "packet-evidence-scan",
            "packet-evidence-contribution", "packet-evidence-source",
            "packet-save-action", "packet-save-ready", "packet-save-timestamp",
            "packet-export-action", "packet-export-scan",
            "packet-export-confirmation", "packet-export-cv", "packet-export-letter",
        )
        partial = check.new_receipt(self.pins)
        end = check.STEPS.index("assessment-returned") + 1
        partial.update(observations=list(check.STEPS[:end]),
                       viewports=[{"width": 960, "height": 700}])
        for reason in reasons:
            with self.subTest(reason=reason):
                failed = partial | {"reason": reason}
                self.assertEqual(check.checked_result(failed, self.pins, 0), failed)
                self.assertFalse(check.accepted(failed))
                self.assertIsNone(check.checked_result(self.passed | {"reason": reason}, self.pins, 0))
        for value in ("packet-cv-wording: private text", "packet-document-scan /private/path"):
            self.assertIsNone(check.checked_result(partial | {"reason": value}, self.pins, 0))

    def test_all_cold_packet_refusals_require_the_exact_second_visit_boundary(self):
        reasons = {
            "reopen-packet-control", "reopen-packet-history", "reopen-packet-version", "reopen-packet-open",
            "reopen-packet-history-unverified", "reopen-packet-history-pending",
            "reopen-packet-history-identity", "reopen-packet-history-missing",
            "reopen-packet-history-reader-discovery", "reopen-packet-history-reader-movement",
            "reopen-packet-history-reader-final", "reopen-packet-ready", "reopen-packet-timestamp",
            "reopen-packet-receipt-mismatch",
        }
        details = (
            "owner", "forward-parent", "forward-parent-opportunities", "forward-parent-packet",
            "forward-parent-versions", "forward-bridge", "label", "final-role", "final-parent",
            "final-child-count", "final-focus", "final-reciprocal", "final-root", "final-bridge",
            "transport", "timeout", "decode",
        )
        reasons.update(f"reopen-packet-history-reader-{phase}-{detail}"
                       for phase in ("discovery", "movement", "final") for detail in details)
        self.assertEqual({reason for reason in check.FAILURES if reason.startswith("reopen-packet-")}, reasons)
        for first_fact in (False, True):
            steps = check.FIRST_FACT_STEPS if first_fact else check.STEPS
            other_steps = check.STEPS if first_fact else check.FIRST_FACT_STEPS
            other_cold = other_steps.index("original-packet-reopened")
            cold = steps.index("original-packet-reopened")
            first_assessment = steps.index("assessment-returned") + 1
            wrong_early = [first_assessment]
            if first_fact:
                wrong_early.append(steps.index("fact-draft-entered") + 1)
            for reason in sorted(reasons):
                with self.subTest(first_fact=first_fact, reason=reason):
                    receipt = check.new_receipt(self.pins, first_fact=first_fact) | {
                        "reason": reason, "observations": list(steps[:cold]), "viewports": self.passed["viewports"],
                        "recordsSha256": self.passed["recordsSha256"],
                    }

                    def verify(payload):
                        return check.checked_result(payload, self.pins, 0, first_fact=first_fact)

                    verified = verify(receipt)
                    self.assertEqual(verified, receipt)
                    self.assertFalse(check.accepted(verified))
                    self.assertEqual(check.summary_exit(verified), 1)
                    self.assertIsNone(verify(receipt | {"reason": reason + "-private-text"}))
                    self.assertIsNone(verify(receipt | {"outcome": "PASS"}))
                    self.assertIsNone(check.checked_result(receipt, self.pins, 0, first_fact=not first_fact))
                    self.assertIsNone(verify(receipt | {"observations": list(other_steps[:other_cold])}))
                    for wrong in (cold - 1, cold + 1, steps.index("word-export-confirmed") + 1):
                        self.assertIsNone(verify(receipt | {"observations": list(steps[:wrong])}))
                    for wrong in wrong_early:
                        misplaced = verify(receipt | {
                            "observations": list(steps[:wrong]), "recordsSha256": None,
                            "viewports": self.passed["viewports"][:1],
                        })
                        self.assertIsNone(misplaced)
                        self.assertEqual(check.summary_exit(misplaced), 1)

    def test_manual_shelf_refusals_apply_only_after_link_and_before_listing_open(self):
        end = check.STEPS.index("manual-listing-opened")
        reasons = (
            "listing-shelf-focus", "listing-shelf-geometry", "listing-shelf-activation",
            "listing-row-exposure", "listing-assessment-control", "listing-evidence",
        )
        for reason in reasons:
            with self.subTest(reason=reason):
                receipt = check.new_receipt(self.pins)
                receipt.update(outcome="FAIL", reason=reason, observations=list(check.STEPS[:end]),
                               viewports=[{"width": 960, "height": 700}])
                self.assertEqual(check.checked_result(receipt, self.pins, 0), receipt)
                self.assertFalse(check.accepted(receipt))
                self.assertIsNone(check.checked_result(receipt | {"reason": reason + "-private"}, self.pins, 0))
                self.assertIsNone(check.checked_result(receipt | {"coordinates": [10, 10]}, self.pins, 0))
                for wrong in (end - 1, end + 1):
                    self.assertIsNone(check.checked_result(
                        receipt | {"observations": list(check.STEPS[:wrong])}, self.pins, 0))

    def test_manual_evidence_reason_grammar_requires_the_exact_linked_prefix(self):
        end = check.STEPS.index("manual-listing-opened")
        prefix = list(check.STEPS[:end])
        receipt = check.new_receipt(self.pins)
        receipt.update(observations=prefix, viewports=[{"width": 960, "height": 700}])
        for detail in ("binding", "title", "employer-role", "address-bounds-unavailable",
                       "excerpt-clipped", "source-status-outside", "entry-method-motion-unobserved",
                       "excerpt-sampling"):
            with self.subTest(detail=detail):
                candidate = receipt | {"reason": "listing-evidence-" + detail}
                self.assertEqual(check.checked_result(candidate, self.pins, 0), candidate)
                for wrong in (prefix[:-1], list(check.STEPS[:end + 1])):
                    self.assertIsNone(check.checked_result(candidate | {"observations": wrong}, self.pins, 0))
        for detail in ("binding-clipped", "reference-role", "excerpt-unverified", "excerpt-clipped-outside"):
            with self.subTest(detail=detail):
                self.assertIsNone(check.checked_result(receipt | {"reason": "listing-evidence-" + detail},
                                                       self.pins, 0))

    def test_binding_diagnostics_are_closed_at_the_exact_failed_linked_prefix(self):
        prefix = list(check.manual_shelf_prefix(check.STEPS))
        receipt = check.new_receipt(self.pins)
        receipt.update(observations=prefix, viewports=[{"width": 960, "height": 700}])
        for detail in ("ancestry", "action-absent", "action-ambiguous", "owner-missing", "owner-flattened",
                       "article-missing", "article-alternate", "article-ambiguous", "article-structure", "heading-missing",
                       "description-missing", "description-alternate", "article-state", "reference-term",
                       "reference-pair", "displayed-text", "identity", "node-state",
                       "reference-term-alternate-adjacent", "reference-term-child-adjacent",
                       "reference-term-nested-grouped", "reference-term-split-adjacent",
                       "reference-term-decorated-adjacent", "reference-term-disagreement-adjacent",
                       "reference-term-alternate-outside", "reference-term-disputed",
                       "reference-term-conflict",
                       "reference-term-heading-unverified",
                       "reference-term-list-empty",
                       "reference-term-caption-unobserved",
                       "reference-term-caption-unobserved-with-value",
                       "reference-term-caption-empty-with-value",
                       "reference-term-caption-state",
                       "reference-term-caption-fragments",
                       "reference-term-value-unobserved",
                       "reference-term-value-state",
                       "reference-term-value-carrier",
                       "reference-term-value-fragments"):
            with self.subTest(detail=detail):
                reason = "listing-evidence-binding-" + detail
                failure = receipt | {"reason": reason}
                self.assertEqual(check.checked_result(failure, self.pins, 0), failure)
                for invalid in (
                    failure | {"observations": prefix[:-1]},
                    failure | {"observations": prefix + ["manual-listing-opened"]},
                    failure | {"outcome": "PASS"},
                    failure | {"reason": reason + "-private"},
                ):
                    self.assertIsNone(check.checked_result(invalid, self.pins, 0))

    def test_recovery_refuses_a_second_result_and_an_extra_link(self):
        with tempfile.TemporaryDirectory() as path:
            home = Path(path)
            check.write_private_result(home, self.passed)
            self.assertEqual(check.read_private_result(home), self.passed)
            with self.assertRaises(FileExistsError):
                check.write_private_result(home, self.passed)
            (home / "linked").hardlink_to(home / check.RESULT_NAME)
            with self.assertRaises(check.CheckFailure):
                check.read_private_result(home)
