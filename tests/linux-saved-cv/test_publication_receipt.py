"""Require the complete account exercise and retain all previously checked workspaces."""

from contextlib import redirect_stdout
from io import StringIO
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
import uuid

import native_scope
import observe
import receipt


PRIMARY = "e" * 64
EARLIER = "c" * 64
CURRENT = "d" * 64
INSTRUMENTATION = "f" * 64
STEPS = tuple((phase, ordinal) for phase, count in (
    ("parent", 8), ("ordinary", 59), ("native-choice", 3), ("published-save", 4),
    ("inspection", 4), ("first-reservation", 4), ("later-word-save", 8),
    ("reorder", 12), ("interrupted-reservation", 8), ("final-verification", 1),
) for ordinal in range(1, count + 1))
TRANSITION = STEPS.index(("later-word-save", 1))
REORDER = STEPS.index(("reorder", 1))
INTERRUPTED = STEPS.index(("interrupted-reservation", 1))


def wire(steps=STEPS, digest=PRIMARY):
    return "".join(f"WORD-VISIT-1 {digest} {phase} {ordinal}\n" for phase, ordinal in steps).encode("ascii")


class PublicationReceiptTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.path = Path(directory.name) / "observer.json"
        self.original = {
            "schema": "linux-saved-cv-v1", "outcome": "PASS", "case": "COMPLETE", "refusal": "NONE",
            "parents": 8, "actors": 107, "successfulWorkspaces": 2, "controlledClaims": 6,
            "ordinaryClaims": 2, "interruptionWorkspaces": 12, "coldReads": 51,
            "executableSha256": "e" * 64,
        }
        self.publication = {
            **self.original, "schema": "linux-saved-cv-v2", "ordinaryCases": 59,
            "ordinaryActors": 122, "ordinaryColdReads": 59, "ordinaryInterruptions": 42,
            "ordinaryColdConfirmed": 9, "ordinaryMoves": 21, "ordinarySyncBoundaries": 269,
        }
        self.choice = {**self.publication, "schema": "linux-saved-cv-v3",
                         "nativeChoiceCases": 3, "nativeChoiceActors": 4, "nativePreparations": 3,
                         "nativeDeclines": 1, "nativeCompetitionRefusals": 1,
                         "nativePublications": 1, "nativeColdConfirmed": 1}
        self.published = {**self.choice, "schema": "linux-saved-cv-v4",
                         "publishedSaveCases": 2, "publishedSaveActors": 8,
                         "publishedSavePreparations": 2, "publishedSavePublications": 2,
                         "publishedSavePublicationColdReads": 2, "publishedSaveIssues": 2,
                         "publishedSaveColdReads": 2, "publishedSaveQualifiedClaims": 6,
                         "publishedSaveOrdinaryClaims": 2}

        self.inspection = {**self.published, "schema": "linux-saved-cv-v5",
                         "inspectionCases": 2, "inspectionActors": 4, "inspectionPreparations": 6,
                         "inspectionCancellations": 2, "inspectionWithdrawals": 2,
                         "inspectionStaleRefusals": 4, "inspectionGenerations": 2,
                         "inspectionSuppressedReplies": 1, "inspectionReplayRefusals": 1,
                         "inspectionSettledPrepareRefusals": 2, "inspectionColdActors": 2,
                         "inspectionInitialChecks": 2, "inspectionHistoricalChecks": 6,
                         "inspectionUnwitnessedRefusals": 4}
        doubled = {key: value * 2 for key, value in self.inspection.items()
                   if key.startswith(("publishedSave", "inspection"))}
        self.reservation = {**self.inspection, **doubled, "schema": "linux-saved-cv-v6",
                         "reservationCases": 4, "reservationActors": 16, "reservationWriterActors": 6,
                         "reservationWriterBaselines": 2, "reservationWriterFirstRefusals": 2,
                         "reservationWriterGuardFirstBlocks": 2, "reservationWriterAfterRelease": 2,
                         "reservationPeerRefusals": 2, "reservationConfirmed": 2,
                         "reservationColdReads": 4, "reservationEmptyReads": 4, "reservationOriginalLockChecks": 4,
                         "reservationUnpublishedRows": 2, "reservationPassageConfirmations": 4,
                         "reservationPassageReopens": 2, "reservationPassageColdReads": 4}
        additional = {key: value * 3 for key, value in self.reservation.items()
                      if key.startswith(("publishedSave", "inspection"))}
        self.later = {**self.reservation, **additional, "schema": "linux-saved-cv-v7",
                         "laterSaveCases": 8, "laterSaveWriterActors": 12, "laterSaveColdActors": 24,
                         "laterSaveReservationActors": 28, "laterSavePreparations": 12,
                         "laterSaveDraftBaselines": 2, "laterSavePublishedBaselines": 2,
                         "laterSaveWriterFirstMaterialsRefusals": 2, "laterSaveWriterFirstOwnerRefusals": 2,
                         "laterSaveGuardFirstDraftBlocks": 2, "laterSaveGuardFirstFallbackBlocks": 2,
                         "laterSaveDraftClaims": 6, "laterSavePublishedClaims": 6,
                         "laterSaveAfterRelease": 4, "laterSavePeerRefusals": 4, "laterSaveColdReads": 24,
                         "laterSaveEmptyReads": 8, "laterSaveReservationColdReads": 8,
                         "laterSaveUnpublishedRows": 4, "laterSaveOriginalLockChecks": 8}
        additional = {key: value * 2 for key, value in self.later.items()
                      if key.startswith(("publishedSave", "inspection"))}
        self.reordered = {**self.later, **additional, "schema": "linux-saved-cv-v8",
                         "earlierWriterSha256": EARLIER, "currentWriterSha256": CURRENT,
                         "reorderCases": 12, "reorderWriterActors": 12, "reorderInspectionActors": 32,
                         "reorderEarlierWriters": 6, "reorderCurrentWriters": 6, "reorderStages": 12,
                         "reorderCommittedEdits": 12, "reorderBaselines": 4, "reorderWriterFirstRefusals": 4,
                         "reorderGuardFirstSchemaBlocks": 4, "reorderAfterRelease": 4, "reorderEmptyReads": 16,
                         "reorderReservedReads": 8, "reorderUnpublishedRows": 4, "reorderLockChecks": 28}
        base_groups = {key: value * 8 for key, value in self.reservation.items()
                       if key.startswith(("publishedSave", "inspection"))}
        self.complete = {**self.reordered, **base_groups, "schema": "linux-saved-cv-v9",
                         "interruptedReservationCases": 8, "interruptedReservationActors": 24,
                         "interruptedReservationColdReads": 16, "interruptedReservationBeforeCommit": 2,
                         "interruptedReservationAfterCommit": 2, "interruptedReservationBeforeReply": 2,
                         "interruptedReservationForceLoss": 2, "interruptedReservationUnconfirmed": 4,
                         "interruptedReservationReserved": 12}
        self.receipt = dict(self.complete, candidate="a" * 40, tree="b" * 40, workflow="Checks",
                            earlierWriterCommit="a94770b7ea8e0e1994f4d01eca7ed70844a256c6",
                            earlierWriterTree="a3259ae9e5f50d68934a3ebd3f39544027ae86fc",
                            instrumentationSha256=INSTRUMENTATION)

    def publish(self, observed, status=0, **options):
        return self.publish_supervised(observed, wire(), status=status, **options)

    def publish_supervised(self, observed, progress, *, phase="OBSERVATION", status=0, cleanup="confirmed",
                           identities=(EARLIER, CURRENT, INSTRUMENTATION)):
        self.path.write_bytes(observed if isinstance(observed, bytes) else json.dumps(observed).encode("ascii"))
        trace = self.path.with_name("scope.log")
        trace.write_bytes(progress)
        argv = ["receipt.py", str(self.path), "a" * 40, "b" * 40, PRIMARY, phase, str(status), str(trace), cleanup,
                *identities]
        with patch.object(receipt.sys, "argv", argv), redirect_stdout(StringIO()) as output:
            result = receipt.main()
        return result, json.loads(output.getvalue())

    def test_guard_first_sequence_label_needs_exact_ordinal_and_confirmed_cleanup(self):
        stop = STEPS.index(("first-reservation", 2)) + 1
        exact = wire(STEPS[:stop])
        label = "RESERVATION_SEQUENCE_WRITER_BLOCKED"
        failure = dict(self.complete, outcome="INCOMPLETE", case="FIRST_RESERVATION", refusal=label)
        result, record = self.publish_supervised(failure, exact, status=1)
        self.assertEqual((result, record["refusal"], record["cleanup"]), (1, label, "confirmed"))
        self.assertTrue(all(record[key] == 0 for key in receipt.CURRENT_COUNTS))
        for progress, status, cleanup in (
            (wire(STEPS[:stop - 1]), 1, "confirmed"),
            (wire(STEPS[:stop + 1]), 1, "confirmed"),
            (wire(STEPS[:stop], EARLIER), 1, "confirmed"),
            (exact, 0, "confirmed"),
            (exact, 1, "unconfirmed"),
        ):
            with self.subTest(progress=progress[-100:], status=status, cleanup=cleanup):
                result, record = self.publish_supervised(failure, progress, status=status, cleanup=cleanup)
                self.assertEqual((result, record["refusal"], record["cleanup"]),
                                 (1, "RESERVATION_SEQUENCE", cleanup))
                self.assertTrue(all(record[key] == 0 for key in receipt.CURRENT_COUNTS))
        result, record = self.publish_supervised(failure, exact, phase="LIMIT", status=124)
        self.assertEqual((result, record["refusal"]), (1, "LIMIT"))
        for invalid in (
            dict(failure, case="LATER_WORD_SAVE"),
            dict(failure, outcome="PASS"),
            dict(failure, refusal=label + "_PRIVATE"),
            dict(failure, executableSha256=EARLIER),
            dict(self.reservation, outcome="INCOMPLETE", case="FIRST_RESERVATION", refusal=label),
        ):
            result, record = self.publish_supervised(invalid, exact, status=1)
            self.assertEqual((result, record["refusal"]), (1, "REPORT"))

    def test_panta_guard_first_label_needs_exact_fourth_prefix_and_supervision(self):
        stop = STEPS.index(("first-reservation", 4)) + 1
        exact = wire(STEPS[:stop])
        label = "RESERVATION_SEQUENCE_WRITER_STORE_BEGIN"
        failure = dict(self.complete, outcome="INCOMPLETE", case="FIRST_RESERVATION", refusal=label)
        result, record = self.publish_supervised(failure, exact, status=1)
        self.assertEqual((result, record["refusal"], record["cleanup"]), (1, label, "confirmed"))
        self.assertTrue(all(record[key] == 0 for key in receipt.CURRENT_COUNTS))
        for progress, status, cleanup in (
            (wire(STEPS[:stop - 1]), 1, "confirmed"), (wire(STEPS[:stop + 1]), 1, "confirmed"),
            (wire(STEPS[:stop], EARLIER), 1, "confirmed"), (exact, 0, "confirmed"), (exact, 1, "unconfirmed"),
        ):
            with self.subTest(status=status, cleanup=cleanup, progress=progress[-100:]):
                result, record = self.publish_supervised(failure, progress, status=status, cleanup=cleanup)
                self.assertEqual((result, record["refusal"], record["cleanup"]),
                                 (1, "RESERVATION_SEQUENCE", cleanup))

    def test_choice_deadline_detail_requires_current_guard_first_prefix_and_cleanup(self):
        generic = "RESERVATION_PROCESS_CHOICE_CHECKPOINT_DEADLINE"
        for ordinal in (2, 4):
            stop = STEPS.index(("first-reservation", ordinal)) + 1
            exact = wire(STEPS[:stop])
            for point in ("FIRST_PROOF", "CORRECTION", "CORRECTED"):
                label = f"{generic}_{point}"
                failure = dict(self.complete, outcome="INCOMPLETE", case="FIRST_RESERVATION", refusal=label)
                with self.subTest(ordinal=ordinal, point=point):
                    result, record = self.publish_supervised(failure, exact, status=1)
                    self.assertEqual((result, record["refusal"], record["cleanup"]), (1, label, "confirmed"))
                    self.assertTrue(all(record[key] == 0 for key in receipt.CURRENT_COUNTS))
                    for invalid, status, expected in (
                        (wire(STEPS[:stop - 1]), 1, generic),
                        (wire(STEPS[:stop], EARLIER), 1, "REPORT"),
                        (exact, 0, "REPORT"),
                    ):
                        _, record = self.publish_supervised(failure, invalid, status=status)
                        self.assertEqual(record["refusal"], expected)
                    _, record = self.publish_supervised(failure, exact, status=1, cleanup="unconfirmed")
                    self.assertEqual(record["refusal"], generic)
                    _, record = self.publish_supervised(failure, exact, phase="LIMIT", status=124)
                    self.assertEqual(record["refusal"], "LIMIT")
                    _, record = self.publish_supervised(dict(failure, refusal=label + "_extra"), exact, status=1)
                    self.assertEqual(record["refusal"], "REPORT")

    def test_reservation_process_refusals_require_current_matching_supervised_progress(self):
        prefix = wire(STEPS[:TRANSITION])
        refusal = "RESERVATION_PROCESS_WINNER_CHECKPOINT_EOF"
        failure = dict(self.complete, outcome="INCOMPLETE", case="FIRST_RESERVATION", refusal=refusal)
        for cleanup in ("confirmed", "unconfirmed"):
            status, result = self.publish_supervised(failure, prefix, status=1, cleanup=cleanup)
            self.assertEqual((status, result["outcome"], result["refusal"], result["cleanup"]),
                             (1, "INCOMPLETE", refusal, cleanup))
            self.assertEqual(result["progress"], {"phase": "first-reservation", "ordinal": 4})
            self.assertTrue(all(result[key] == 0 for key in receipt.CURRENT_COUNTS))
        for progress, status in (
                (b"", 1), (b"/fixture/child detail\n", 1), (wire(STEPS[:TRANSITION], EARLIER), 1),
                (wire(STEPS[:STEPS.index(("first-reservation", 1))]), 1),
                (wire(STEPS[:TRANSITION + 1]), 1), (prefix, 0)):
            with self.subTest(progress=progress[-100:], status=status):
                code, result = self.publish_supervised(failure, progress, status=status)
                self.assertEqual((code, result["refusal"]), (1, "REPORT"))
                self.assertTrue(all(result[key] == 0 for key in receipt.CURRENT_COUNTS))
        code, result = self.publish_supervised(failure, prefix, phase="LIMIT", status=124, cleanup="unconfirmed")
        self.assertEqual((code, result["refusal"], result["cleanup"]), (1, "LIMIT", "unconfirmed"))
        self.assertTrue(all(result[key] == 0 for key in receipt.CURRENT_COUNTS))

    def test_reservation_process_refusals_reject_other_phases_historical_schemas_and_unknown_values(self):
        prefix = wire(STEPS[:TRANSITION])
        refusal = "RESERVATION_PROCESS_WRITER_COMPLETION_HARNESS"
        failure = dict(self.complete, outcome="INCOMPLETE", case="FIRST_RESERVATION", refusal=refusal)
        invalid = (
            dict(failure, case="LATER_WORD_SAVE"),
            dict(failure, case="INTERRUPTED_RESERVATION"),
            dict(failure, outcome="PASS"),
            dict(failure, refusal="RESERVATION_PROCESS_OTHER_READY_EOF"),
            dict(failure, refusal="RESERVATION_PROCESS_WRITER_OPEN_EOF"),
            dict(failure, refusal="RESERVATION_PROCESS_WRITER_READY_UNRECOGNIZED"),
            dict(failure, refusal=refusal + "/private/detail"),
            dict(self.reservation, outcome="INCOMPLETE", case="FIRST_RESERVATION", refusal=refusal),
            dict(self.reordered, outcome="INCOMPLETE", case="FIRST_RESERVATION", refusal=refusal),
        )
        for changed in invalid:
            status, result = self.publish_supervised(changed, prefix, status=1)
            self.assertEqual((status, result["refusal"]), (1, "REPORT"))
            self.assertNotIn("/private/detail", str(result))
        status, success = self.publish(self.complete)
        self.assertEqual((status, success["outcome"], success["refusal"]), (0, "PASS", "NONE"))

    def test_timeout_and_earlier_refusal_survive_independent_cleanup_failure_without_credit(self):
        for cleanup in ("confirmed", "unconfirmed"):
            for step in (STEPS[2], STEPS[TRANSITION], STEPS[REORDER], STEPS[INTERRUPTED], STEPS[-1]):
                with self.subTest(cleanup=cleanup, step=step):
                    prefix = wire(STEPS[:STEPS.index(step) + 1])
                    status, result = self.publish_supervised(self.complete, prefix, phase="LIMIT", status=124, cleanup=cleanup)
                    self.assertEqual((status, result["outcome"], result["refusal"], result["cleanup"]),
                                     (1, "INCOMPLETE", "LIMIT", cleanup))
                    self.assertEqual(result["progress"], {"phase": step[0], "ordinal": step[1]})
                    self.assertTrue(all(result[key] == 0 for key in receipt.CURRENT_COUNTS))
        failed = dict(self.complete, outcome="INCOMPLETE", case="FIRST_RESERVATION", refusal="RESERVATION_LOCK")
        status, result = self.publish_supervised(failed, wire(STEPS[:TRANSITION]), status=1, cleanup="unconfirmed")
        self.assertEqual((status, result["refusal"], result["cleanup"]), (1, "RESERVATION_LOCK", "unconfirmed"))
        self.assertEqual(result["progress"], {"phase": "first-reservation", "ordinal": 4})
        self.assertTrue(all(result[key] == 0 for key in receipt.CURRENT_COUNTS))
        status, result = self.publish_supervised(failed, b"private path\n", status=1, cleanup="unconfirmed")
        self.assertEqual((status, result["refusal"], result["progress"]), (1, "RESERVATION_LOCK", None))
        self.assertNotIn("private path", str(result))
        status, result = self.publish_supervised(failed, wire(STEPS[:1]), phase="STAGE", status=1)
        self.assertEqual((status, result["refusal"], result["progress"]), (1, "STAGE", None))
        group_limit = dict(failed, refusal="LIMIT")
        status, result = self.publish_supervised(group_limit, wire(STEPS[:TRANSITION + 1]), status=1)
        self.assertEqual((status, result["refusal"], result["progress"]),
                         (1, "LIMIT", {"phase": "later-word-save", "ordinal": 1}))
        self.assertTrue(all(result[key] == 0 for key in receipt.CURRENT_COUNTS))

    def test_supervised_success_requires_the_actual_receipt_full_progress_and_confirmed_cleanup(self):
        status, result = self.publish_supervised(self.complete, wire())
        self.assertEqual((status, result), (0, self.receipt))
        for complete, trace, status, cleanup in (
                (self.complete, b"", 0, "confirmed"),
                (self.complete, wire(STEPS[:-1]), 0, "confirmed"),
                (self.complete, wire(STEPS[:REORDER] + STEPS[-1:]), 0, "confirmed"),
                (self.complete, wire(STEPS[:REORDER] + (STEPS[REORDER + 1], STEPS[REORDER]) +
                                     STEPS[REORDER + 2:]), 0, "confirmed"),
                (self.complete, wire() + b"trailing text\n", 0, "confirmed"),
                (self.complete, wire(digest="f" * 64), 0, "confirmed"),
                (dict(self.complete, laterSaveCases=7), wire(), 0, "confirmed"),
                (self.complete, wire(), 1, "confirmed"),
                (self.complete, wire(), 0, "unconfirmed")):
            with self.subTest(trace_length=len(trace), cleanup=cleanup, status=status):
                observed_status, observed = self.publish_supervised(complete, trace, status=status, cleanup=cleanup)
                self.assertEqual((observed_status, observed["outcome"]), (1, "INCOMPLETE"))
                self.assertTrue(all(observed[key] == 0 for key in receipt.CURRENT_COUNTS))
        self.assertEqual(self.publish_supervised(self.complete, wire(), cleanup="unconfirmed")[1]["refusal"], "CLEANUP")

    def test_missing_reorder_in_an_older_progress_reader_cannot_qualify_the_current_receipt(self):
        import visit_progress
        older = STEPS[:REORDER] + STEPS[-1:]
        with patch.object(receipt, "VISIT_STEPS", older), patch.object(visit_progress, "STEPS", older):
            status, result = self.publish_supervised(self.complete, wire(older))
        self.assertEqual((status, result["outcome"], result["refusal"]), (1, "INCOMPLETE", "REPORT"))
        self.assertTrue(all(result[key] == 0 for key in receipt.CURRENT_COUNTS))

    def test_no_interrupted_visit_can_inherit_the_reorder_result(self):
        import visit_progress
        older = STEPS[:INTERRUPTED] + STEPS[-1:]
        with patch.object(receipt, "VISIT_STEPS", older), patch.object(visit_progress, "STEPS", older):
            status, result = self.publish_supervised(self.complete, wire(older))
        self.assertEqual((status, result["outcome"], result["refusal"]), (1, "INCOMPLETE", "REPORT"))
        self.assertTrue(all(result[key] == 0 for key in receipt.CURRENT_COUNTS))
        failed = dict(self.complete, outcome="INCOMPLETE", case="INTERRUPTED_RESERVATION", refusal="RESERVATION_RECORDS")
        status, result = self.publish_supervised(failed, wire(STEPS[:INTERRUPTED + 7]), status=1)
        self.assertEqual((status, result["refusal"], result["progress"]),
                         (1, "RESERVATION_RECORDS", {"phase": "interrupted-reservation", "ordinal": 7}))
        self.assertTrue(all(result[key] == 0 for key in receipt.CURRENT_COUNTS))
        status, result = self.publish(self.reordered)
        self.assertEqual((status, result["outcome"]), (1, "INCOMPLETE"))
        self.assertEqual(receipt.observed(self.path, PRIMARY), self.reordered)
        for changed in ({"case": "INTERRUPTED_RESERVATION"}, {"reorderCommittedEdits": 11},
                        {"interruptedReservationCases": 8}, {"earlierWriterSha256": CURRENT}):
            self.path.write_text(json.dumps({**self.reordered, **changed}))
            with self.assertRaises(ValueError):
                receipt.observed(self.path, PRIMARY)

    def test_missing_writer_attestation_can_report_only_a_zero_evidence_setup_refusal(self):
        empty = dict(self.complete, outcome="INCOMPLETE", case="SETUP", refusal="IMAGE",
                     earlierWriterSha256="", currentWriterSha256="")
        for key, value in empty.items():
            if type(value) is int:
                empty[key] = 0
        self.assertEqual(self.publish_supervised(empty, b"", status=1)[1]["refusal"], "IMAGE")
        for changed in ({"case": "REORDER"}, {"parents": 1}, {"earlierWriterSha256": EARLIER}):
            self.assertEqual(self.publish_supervised(dict(empty, **changed), b"", status=1)[1]["refusal"], "REPORT")

    def test_publication_requires_the_supervised_entry_point(self):
        self.path.write_text(json.dumps(self.complete))
        argv = ["receipt.py", str(self.path), "a" * 40, "b" * 40, "e" * 64, "OBSERVATION", "0"]
        with patch.object(receipt.sys, "argv", argv), redirect_stdout(StringIO()) as output:
            self.assertEqual(receipt.main(), 2)
        self.assertEqual(output.getvalue(), "")
        self.assertEqual(receipt.observed(self.path, "e" * 64), self.complete)

    def test_require_the_new_exercise_in_addition_to_the_original_observations(self):
        status, result = self.publish(self.complete)
        self.assertEqual(status, 0)
        self.assertEqual(result, self.receipt)
        status, result = self.publish(self.later)
        self.assertEqual((status, result["outcome"]), (1, "INCOMPLETE"))
        self.assertEqual(receipt.observed(self.path, PRIMARY), self.later)
        status, result = self.publish(self.original)
        self.assertEqual(status, 1)
        self.assertEqual(result["outcome"], "INCOMPLETE")
        self.assertEqual(receipt.observed(self.path, "e" * 64), self.original)
        status, result = self.publish(self.publication)
        self.assertEqual((status, result["outcome"]), (1, "INCOMPLETE"))
        self.assertEqual(receipt.observed(self.path, "e" * 64), self.publication)
        status, result = self.publish(self.published)
        self.assertEqual((status, result["outcome"]), (1, "INCOMPLETE"))
        self.assertEqual(receipt.observed(self.path, "e" * 64), self.published)
        status, result = self.publish(self.inspection)
        self.assertEqual((status, result["outcome"]), (1, "INCOMPLETE"))
        self.assertEqual(receipt.observed(self.path, "e" * 64), self.inspection)
        status, result = self.publish(self.choice)
        self.assertEqual((status, result["outcome"]), (1, "INCOMPLETE"))
        self.assertEqual(receipt.observed(self.path, "e" * 64), self.choice)
        status, result = self.publish(self.reservation)
        self.assertEqual((status, result["outcome"]), (1, "INCOMPLETE"))
        self.assertEqual(receipt.observed(self.path, "e" * 64), self.reservation)

    def test_wrong_count_missing_evidence_and_unclean_exit_never_pass(self):
        for key, value in self.complete.items():
            if type(value) is int:
                for wrong in (value + 1, value - 1, True):
                    with self.subTest(key=key, wrong=wrong):
                        self.assertEqual(self.publish({**self.complete, key: wrong})[0], 1)
                self.assertEqual(self.publish({k: v for k, v in self.complete.items() if k != key})[0], 1)
        self.assertEqual(self.publish(self.complete, status=1)[0], 1)
        for changed in ({"case": "ORDINARY_PUBLICATION"}, {"refusal": "ORDINARY_ACTOR"},
                        {"schema": "linux-saved-cv-v1"}, {"path": "/private/unknown"}):
            self.assertEqual(self.publish({**self.complete, **changed})[0], 1)

    def test_closed_reorder_evidence_matches_all_three_supervised_build_inputs(self):
        for changed in (
                {"earlierWriterSha256": CURRENT, "currentWriterSha256": EARLIER},
                {"earlierWriterSha256": PRIMARY}, {"currentWriterSha256": PRIMARY},
                {"earlierWriterSha256": CURRENT}, {"currentWriterSha256": EARLIER},
                {"earlierWriterSha256": "D" * 64}, {"currentWriterSha256": "d" * 63},
                {"earlierWriterSha256": ""}, {"currentWriterSha256": None},
                {"instrumentationSha256": INSTRUMENTATION},
                {"earlierWriterCommit": "a" * 40}):
            with self.subTest(changed=changed):
                status, result = self.publish(dict(self.complete, **changed))
                self.assertEqual((status, result["outcome"], result["refusal"]), (1, "INCOMPLETE", "REPORT"))
        for identities in ((CURRENT, EARLIER, INSTRUMENTATION), (EARLIER, CURRENT, ""),
                           (PRIMARY, CURRENT, INSTRUMENTATION), (EARLIER, CURRENT, "F" * 64),
                           (EARLIER, CURRENT, "f" * 63), ("", "", ""),
                           (EARLIER, CURRENT, "/private/note")):
            with self.subTest(identities=identities):
                status, result = self.publish(self.complete, identities=identities)
                self.assertEqual((status, result["outcome"]), (1, "INCOMPLETE"))
                self.assertNotIn("instrumentationSha256", result)
                self.assertNotIn("/private", str(result))
                self.assertTrue(all(result[key] == 0 for key in receipt.CURRENT_COUNTS))
        for key in ("earlierWriterSha256", "currentWriterSha256"):
            self.assertEqual(self.publish({name: value for name, value in self.complete.items() if name != key})[0], 1)

    def test_reorder_refusal_keeps_closed_reason_and_has_zero_credit(self):
        failed = dict(self.complete, outcome="INCOMPLETE", case="REORDER", refusal="RESERVATION_LOCK")
        status, result = self.publish_supervised(failed, wire(STEPS[:REORDER + 5]), status=1)
        self.assertEqual((status, result["refusal"], result["progress"]),
                         (1, "RESERVATION_LOCK", {"phase": "reorder", "ordinal": 5}))
        self.assertNotIn("instrumentationSha256", result)
        self.assertTrue(all(result[key] == 0 for key in receipt.CURRENT_COUNTS))
        status, result = self.publish_supervised(self.complete, b"", phase="BUILD", status=1, identities=("", "", ""))
        self.assertEqual((status, result["refusal"], result["progress"]), (1, "BUILD", None))
        self.assertNotIn("instrumentationSha256", result)

    def test_raw_current_receipt_fits_the_existing_bound_and_refuses_extra_or_duplicate_data(self):
        raw = json.dumps(self.complete, sort_keys=True, separators=(",", ":")).encode("ascii") + b"\n"
        self.assertEqual(len(raw), 3260)
        padded = raw + b" " * (4096 - len(raw))
        self.assertEqual(self.publish(padded), (0, self.receipt))
        self.assertEqual(self.publish(padded + b" ")[1]["refusal"], "REPORT")
        duplicate = raw[:-2] + b',"reorderCases":12}\n'
        self.assertEqual(self.publish(duplicate)[1]["refusal"], "REPORT")
        nested = b"[" * 1500 + b"]" * 1500
        self.assertEqual(self.publish(nested)[1]["refusal"], "REPORT")

    def test_disclose_only_closed_ordinary_failure_categories(self):
        failed = dict(self.complete, outcome="INCOMPLETE", case="ORDINARY_PUBLICATION",
                      refusal="ORDINARY_CATALOGUE", ordinaryColdReads=1)
        status, result = self.publish(failed, status=1)
        self.assertEqual(status, 1)
        self.assertEqual(result["refusal"], "ORDINARY_CATALOGUE")
        self.assertEqual(result["ordinaryColdReads"], 0)
        self.assertEqual(receipt.observed(self.path, "e" * 64), failed)
        status, result = self.publish(dict(failed, refusal="/private/detail"), status=1)
        self.assertEqual((status, result["refusal"]), (1, "REPORT"))
        self.assertNotIn("/private", str(result))
        failed = dict(self.complete, outcome="INCOMPLETE", case="PUBLISHED_SAVE", refusal="PUBLISHED_SAVE_RECORDS",
                      publishedSaveIssues=1, publishedSaveColdReads=0)
        status, result = self.publish(failed, status=1)
        self.assertEqual((status, result["refusal"], result["publishedSaveIssues"]), (1, "PUBLISHED_SAVE_RECORDS", 0))
        self.assertEqual(receipt.observed(self.path, "e" * 64), failed)
        failed = dict(self.complete, outcome="INCOMPLETE", case="FIRST_RESERVATION", refusal="RESERVATION_LOCK",
                      reservationOriginalLockChecks=1)
        status, result = self.publish(failed, status=1)
        self.assertEqual((status, result["refusal"], result["reservationOriginalLockChecks"]),
                         (1, "RESERVATION_LOCK", 0))
        self.assertEqual(receipt.observed(self.path, "e" * 64), failed)
        failed = dict(self.complete, outcome="INCOMPLETE", case="LATER_WORD_SAVE", refusal="RESERVATION_SEQUENCE",
                      laterSaveGuardFirstFallbackBlocks=1)
        status, result = self.publish(failed, status=1)
        self.assertEqual((status, result["refusal"], result["laterSaveGuardFirstFallbackBlocks"]),
                         (1, "RESERVATION_SEQUENCE", 0))
        self.assertEqual(receipt.observed(self.path, "e" * 64), failed)


class RetainedWorkspacesTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.home = Path(directory.name)
        self.scope = str(uuid.uuid4())
        self.original = self.home / (observe.SCOPE_PREFIX + self.scope)
        self.original.mkdir(mode=0o700)
        self.specimens = {".kareero-catalogue-" + str(uuid.uuid4()) for _ in range(66)}
        for leaf in self.specimens:
            (self.home / leaf).mkdir(mode=0o700)

    def test_exact_disjoint_inventory_and_reverification_of_earlier_originals(self):
        with patch.object(observe, "snapshot", return_value={"entry": 18}) as snapshot:
            observe.verify_retained(self.home, os.getuid(), {self.scope: {"entry": 18}}, self.specimens)
            snapshot.assert_called_once_with(self.original, os.getuid(), physical=True)
            with self.assertRaises(observe.Refusal):
                observe.verify_retained(self.home, os.getuid(), {self.scope: {"entry": 19}}, self.specimens)

    def test_refuse_an_extra_leaf_missing_specimen_or_substituted_path(self):
        with patch.object(observe, "snapshot", return_value={}):
            def refuses():
                with self.assertRaises(observe.Refusal):
                    observe.verify_retained(self.home, os.getuid(), {self.scope: {}}, self.specimens)

            extra = self.home / "extra"
            extra.mkdir(mode=0o700)
            refuses()
            extra.rmdir()
            specimen = self.home / next(iter(self.specimens))
            specimen.rmdir()
            refuses()
            specimen.symlink_to(self.original, target_is_directory=True)
            refuses()

    def test_only_the_fixed_root_owned_account_marker_is_valid(self):
        marker = self.home / "ordinary-publication-account"
        marker.write_bytes(b"61001\n")
        marker.chmod(0o444)
        if os.getuid() == 0:
            native_scope.require_ordinary_marker(marker, 61001)
        for uid in (0, 61002):
            with self.assertRaises(ValueError):
                native_scope.require_ordinary_marker(marker, uid)
        marker.chmod(0o644)
        with self.assertRaises(ValueError):
            native_scope.require_ordinary_marker(marker, 61001)
        marker.chmod(0o444)
        os.link(marker, self.home / "second")
        with self.assertRaises(ValueError):
            native_scope.require_ordinary_marker(marker, 61001)
