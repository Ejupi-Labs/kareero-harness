"""Fabricated activity, witness and retirement refusal controls."""

import unittest
from unittest.mock import patch
from pathlib import Path
import sqlite3
import tempfile

import observe
import ordinary_publication as publication


class ActivityRefusals(unittest.TestCase):
    def test_ready_pause_and_retirement_require_exact_sequence(self):
        state = publication.Activity(["before-preparation", "after-preparation"])
        state.accept(publication.READY)
        state.accept(publication.PAUSED + "before-preparation")
        with self.assertRaises(observe.Refusal):
            state.accept(publication.PAUSED + "before-preparation")
        with self.assertRaises(observe.Refusal):
            state.finish("CONFIRMED", True)
        state.accept(publication.PAUSED + "after-preparation")
        state.accept(publication.CONFIRMED)
        with self.assertRaises(observe.Refusal):
            state.finish("CONFIRMED", False)
        state.finish("CONFIRMED", True)
        with self.assertRaises(observe.Refusal):
            state.accept(publication.CONFIRMED)

    def test_wrong_order_or_unexpected_extra_endpoint_refuses(self):
        for wrong in (publication.PAUSED + "after-preparation", publication.CONFIRMED, publication.READY, "other"):
            state = publication.Activity(["before-preparation"])
            state.accept(publication.READY)
            with self.assertRaises(observe.Refusal):
                state.accept(wrong)

    def test_native_decision_requires_its_distinct_preparation_pause(self):
        self.assertNotIn(publication.NATIVE_PREPARED, publication.MILESTONES)
        state = publication.Activity([publication.NATIVE_PREPARED])
        state.accept(publication.READY)
        with self.assertRaises(observe.Refusal):
            state.accept(publication.HELD)
        state.accept(publication.PAUSED + publication.NATIVE_PREPARED)
        state.accept(publication.HELD)
        state.finish("HELD", True)
        self.assertEqual(publication.NATIVE_CHOICE_COUNTS, {
            "nativeChoiceCases": 3, "nativeChoiceActors": 4, "nativePreparations": 3,
            "nativeDeclines": 1, "nativeCompetitionRefusals": 1,
            "nativePublications": 1, "nativeColdConfirmed": 1,
        })

    def test_competing_missing_edge_requires_create_and_delete_of_the_same_name(self):
        edge = b"configuration"
        events = [(7, publication.IN_CREATE | publication.IN_ISDIR, 0, edge),
                  (7, publication.IN_DELETE | publication.IN_ISDIR, 0, edge)]
        publication.require_restored_edge(events, 7, edge)
        for changed in (events[:1], events[::-1], [events[0], (7, events[1][1], 0, b"other")], events + events):
            with self.assertRaises(observe.Refusal):
                publication.require_restored_edge(changed, 7, edge)

    def test_inspection_requires_both_log_appends_around_one_child_creation(self):
        def written(leaf):
            return [(17, publication.IN_MODIFY, 0, leaf), (17, publication.IN_CLOSE_WRITE, 0, leaf)]
        pair = written(b"workspace-chain.log") + written(b"workspace-terminal.log")
        creation = (21, publication.IN_CREATE | publication.IN_ISDIR, 0, b"saved-cv-inspection")
        expected = pair + [creation] + pair
        publication.require_inspection_events(expected, 17, 21)
        for changed in (expected[:-1], expected[1:], [creation] + pair + pair,
                        expected + [creation], pair + [(22, *creation[1:])] + pair,
                        pair[::-1] + [creation] + pair):
            with self.assertRaises(observe.Refusal):
                publication.require_inspection_events(changed, 17, 21)

    def test_move_requires_matching_cookie_and_watched_original(self):
        sibling = b".kareero-cv-synthetic.pending"
        directory = publication.IN_ISDIR
        created = (4, publication.IN_CREATE | directory, 0, sibling)
        departure = (4, publication.IN_MOVED_FROM | directory, 31, sibling)
        arrival = (4, publication.IN_MOVED_TO | directory, 31, publication.FINAL.encode())
        self_move = (5, publication.IN_MOVE_SELF, 0, b"")
        publication.require_created([created], 4, sibling)
        publication.require_move([departure, arrival, self_move], 4, 5, sibling)
        for events in ([departure, arrival], [departure, arrival, self_move, self_move],
                       [departure, (4, arrival[1], 30, arrival[3]), self_move],
                       [departure, arrival, (6, self_move[1], 0, b"")], [arrival, departure, self_move]):
            with self.assertRaises(observe.Refusal):
                publication.require_move(events, 4, 5, sibling)
        with self.assertRaises(observe.Refusal):
            publication.require_created([created, created], 4, sibling)

    def test_marker_and_root_identity_are_required(self):
        with patch.object(publication, "read_marker", return_value=b"61234\n"):
            publication.require_marker(61234)
        for wrong in (b"61234", b"61235\n", b"61234\n\n", b"061234\n"):
            with patch.object(publication, "read_marker", return_value=wrong):
                with self.assertRaises(observe.Refusal):
                    publication.require_marker(61234)

    def test_loss_matrix_does_not_confirm_a_partial_publication(self):
        confirmable = [point for point, stage in publication.STAGES.items() if stage.published]
        self.assertEqual(len(publication.MILESTONES), 42)
        self.assertEqual(confirmable, ["before-published-terminal-sync", "after-published-terminal-sync",
                                       "after-published-terminal", "before-release", "after-release"])
        self.assertEqual(sum(stage.workspace == publication.FINAL for stage in publication.STAGES.values()), 13)
        self.assertEqual(publication.EXPECTED_COUNTS, {
            "ordinaryCases": 59, "ordinaryActors": 122, "ordinaryColdReads": 59,
            "ordinaryInterruptions": 42, "ordinaryColdConfirmed": 9,
            "ordinaryMoves": 21, "ordinarySyncBoundaries": 269,
        })

    def test_catalogue_rejects_nonempty_wrong_schema_or_wrong_header(self):
        with tempfile.TemporaryDirectory() as directory:
            for alteration in (None, "PRAGMA user_version=2", "CREATE TABLE extra(value INTEGER)",
                               "INSERT INTO material_reviews VALUES('op','g','r','d','t','record',X'00','c',0)"):
                path = Path(directory) / str(len(list(Path(directory).iterdir())))
                with sqlite3.connect(path) as db:
                    db.execute("PRAGMA application_id=1262701908")
                    db.execute("PRAGMA user_version=1")
                    db.execute(publication.DATABASE_SCHEMA)
                    if alteration:
                        db.execute(alteration)
                db.close()
                if alteration:
                    with self.assertRaisesRegex(observe.Refusal, "^ORDINARY_CATALOGUE$"):
                        publication.closed_catalogue(path)
                else:
                    publication.closed_catalogue(path)


if __name__ == "__main__":
    unittest.main()
