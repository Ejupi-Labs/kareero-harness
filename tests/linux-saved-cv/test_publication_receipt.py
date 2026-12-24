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
                         "reservationCases": 4, "reservationActors": 14, "reservationWriterActors": 6,
                         "reservationWriterBaselines": 2, "reservationWriterFirstRefusals": 2,
                         "reservationWriterGuardFirstBlocks": 2, "reservationWriterAfterRelease": 2,
                         "reservationPeerRefusals": 2, "reservationConfirmed": 2,
                         "reservationColdReads": 4, "reservationEmptyReads": 4, "reservationOriginalLockChecks": 4,
                         "reservationUnpublishedRows": 2}
        additional = {key: value * 3 for key, value in self.reservation.items()
                      if key.startswith(("publishedSave", "inspection"))}
        self.complete = {**self.reservation, **additional, "schema": "linux-saved-cv-v7",
                         "laterSaveCases": 8, "laterSaveWriterActors": 12, "laterSaveColdActors": 24,
                         "laterSaveReservationActors": 28, "laterSavePreparations": 12,
                         "laterSaveDraftBaselines": 2, "laterSavePublishedBaselines": 2,
                         "laterSaveWriterFirstMaterialsRefusals": 2, "laterSaveWriterFirstOwnerRefusals": 2,
                         "laterSaveGuardFirstDraftBlocks": 2, "laterSaveGuardFirstFallbackBlocks": 2,
                         "laterSaveDraftClaims": 6, "laterSavePublishedClaims": 6,
                         "laterSaveAfterRelease": 4, "laterSavePeerRefusals": 4, "laterSaveColdReads": 24,
                         "laterSaveEmptyReads": 8, "laterSaveReservationColdReads": 8,
                         "laterSaveUnpublishedRows": 4, "laterSaveOriginalLockChecks": 8}

    def publish(self, observed, status=0):
        from test_visit_progress import wire
        return self.publish_supervised(observed, wire(), status=status)

    def publish_supervised(self, observed, progress, *, phase="OBSERVATION", status=0, cleanup="confirmed"):
        self.path.write_text(json.dumps(observed))
        trace = self.path.with_name("scope.log")
        trace.write_bytes(progress)
        argv = ["receipt.py", str(self.path), "a" * 40, "b" * 40, "e" * 64, phase, str(status), str(trace), cleanup]
        with patch.object(receipt.sys, "argv", argv), redirect_stdout(StringIO()) as output:
            result = receipt.main()
        return result, json.loads(output.getvalue())

    def test_timeout_and_earlier_refusal_survive_independent_cleanup_failure_without_credit(self):
        from test_visit_progress import STEPS, TRANSITION, wire
        for cleanup in ("confirmed", "unconfirmed"):
            for step in (STEPS[2], STEPS[TRANSITION], STEPS[-1]):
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
        from test_visit_progress import STEPS, wire
        status, result = self.publish_supervised(self.complete, wire())
        self.assertEqual((status, result), (0, dict(self.complete, workflow="Checks", candidate="a" * 40, tree="b" * 40)))
        for complete, trace, status, cleanup in (
                (self.complete, b"", 0, "confirmed"),
                (self.complete, wire(STEPS[:-1]), 0, "confirmed"),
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
        self.assertEqual(result, dict(self.complete, candidate="a" * 40, tree="b" * 40, workflow="Checks"))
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
