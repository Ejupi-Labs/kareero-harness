"""Fabricated activity, witness and retirement refusal controls."""

import unittest
from unittest.mock import Mock, call, patch
from pathlib import Path
import sqlite3
import tempfile
from types import SimpleNamespace

import observe
import ordinary_publication as publication


class PublishedSampleControls(unittest.TestCase):
    def test_published_sample_rejects_crossed_unknown_and_untyped_values_before_use(self):
        for route, sample in (("panta", "multipage"), ("other", "short"), ("campaign", "unknown"),
                              ("campaign", None), ("campaign", True), ("campaign", [])):
            with self.subTest(route=route, sample=sample):
                run = object.__new__(publication.Run)
                run.report = {}
                run.specimen = Mock()
                with self.assertRaisesRegex(observe.Refusal, "PUBLISHED_SAVE_SEQUENCE"):
                    run.published_save(route, sample=sample)
                with patch.object(run, "published_save") as save:
                    with self.assertRaisesRegex(observe.Refusal, "PUBLISHED_SAVE_SEQUENCE"):
                        run.prepare_inspection(route, [], sample=sample)
                    save.assert_not_called()
                run.specimen.assert_not_called()
                self.assertEqual(run.report, {})

    def test_published_issue_and_cold_recovery_use_one_explicit_sample(self):
        import published_save_records

        for route, sample, issue, recover in (
            ("campaign", "short", "issue-campaign", "recover"),
            ("panta", "short", "issue-panta", "recover"),
            ("campaign", "multipage", "issue-campaign-multipage", "recover-campaign-multipage"),
        ):
            with self.subTest(route=route, sample=sample):
                baseline, current, journey = object(), object(), object()
                case = object.__new__(publication.PublishedCase)
                case.root = Path("/scope/specimen")
                case.last = baseline
                case.snapshot = Mock(return_value=current)
                case.unchanged = Mock()
                run = object.__new__(publication.Run)
                run.args = SimpleNamespace(home=Path("/scope/home"))
                run.report = dict.fromkeys(publication.PUBLISHED_SAVE_COUNTS, 0)
                run.specimen = Mock(return_value=case)
                run.native_choice = Mock()
                run.no_actors = Mock()
                run.remember = Mock()
                run.inspection = Mock()
                real_actor = publication.PublishedActor
                visited = []

                def actor_factory(owner, specimen, action):
                    actor = real_actor(owner, specimen, action)
                    self.assertEqual(actor.environment["KAREERO_PUBLISHED_MATERIALS_CASE"], action)
                    visited.append(action)
                    manager = Mock()
                    manager.__enter__ = Mock(return_value=manager)
                    manager.__exit__ = Mock(return_value=False)
                    return manager

                def checked(*args, **kwargs):
                    self.assertEqual(args, (case, baseline, current, route))
                    self.assertEqual(kwargs, {"sample": sample})
                    visited.append("verify")
                    return journey

                with (patch.object(publication, "Movement", autospec=True),
                      patch.object(publication, "PublishedActor", side_effect=actor_factory),
                      patch.object(published_save_records, "verify", side_effect=checked)):
                    prior = []
                    inputs = {} if sample == "short" else {"sample": sample}
                    self.assertEqual(run.prepare_inspection(route, prior, **inputs), (case, journey))

                self.assertEqual(visited, [issue, "verify", recover, "verify"])
                self.assertEqual(prior, [journey])
                run.inspection.assert_called_once_with(case, route, journey)
                self.assertEqual(run.report["publishedSaveIssues"], 1)
                self.assertEqual(run.report["publishedSaveColdReads"], 1)


class ReorderRunControls(unittest.TestCase):
    def test_only_the_exact_reorder_selector_can_use_a_writer_image(self):
        from reorder_during_inspection import ReorderActor

        candidate = Path('/scope/test-image')
        earlier = (Path('/scope/earlier'), (1, 21), 'a' * 64)
        current = (Path('/scope/current'), (1, 22), 'b' * 64)
        run = SimpleNamespace(args=SimpleNamespace(home=Path('/scope/home'), executable=candidate,
                              reorder_images={'earlier': earlier, 'current': current}), image=(1, 20))
        case = SimpleNamespace(root=Path('/scope/specimen'))
        ordinary = publication.Actor(run, case, 'publish', ())
        self.assertEqual(ordinary.execution_image(), (candidate, (1, 20)))
        for writer, expected in (('earlier', earlier), ('current', current)):
            actor = ReorderActor(run, case, writer, 'baseline')
            self.assertEqual(actor.execution_image(), expected[:2])
            for command in (publication.ACTOR_ARGS, (*actor.command, '--list'), actor.command[1:]):
                with patch.object(actor, 'command', command), self.assertRaises(observe.Refusal):
                    actor.execution_image()
        with patch.object(ordinary, 'command', publication.REORDER_ARGS), self.assertRaises(observe.Refusal):
            ordinary.execution_image()
        with self.assertRaises(observe.Refusal):
            publication.Actor(run, case, 'publish', (), reorder_writer='candidate')
        del run.args.reorder_images['current']
        with self.assertRaises(observe.Refusal):
            ReorderActor(run, case, 'current', 'baseline').execution_image()

    def test_reorder_creates_all_distinct_cases_after_the_later_saves(self):
        import later_word_save
        import reorder_during_inspection

        run = object.__new__(publication.Run)
        run.report = {**later_word_save.COUNTS, **dict.fromkeys(reorder_during_inspection.COUNTS, 0)}
        run.no_actors = Mock()
        run.progress = Mock()
        previous = [object() for _ in range(12)]
        fresh = [(object(), object()) for _ in range(12)]
        run.published_save = Mock(side_effect=fresh)
        run.inspection = Mock()

        def finish(*args):
            self.assertEqual(run.report['case'], 'REORDER')
            run.report['reorderCases'] += 1

        with (patch.object(observe, 'distinct_journeys') as distinct,
              patch.object(reorder_during_inspection, 'qualify', side_effect=finish) as qualify):
            run.reorder(previous)
            self.assertEqual(distinct.call_count, sum(range(12, 24)))
        matrix = [(route, writer, order) for route in ('campaign', 'panta') for writer in ('earlier', 'current')
                  for order in ('baseline', 'writer-first', 'guard-first')]
        self.assertEqual(qualify.call_args_list, [call(run, case, route, writer, order, journey)
                         for (route, writer, order), (case, journey) in zip(matrix, fresh, strict=True)])
        self.assertEqual(run.inspection.call_args_list, [call(case, route, journey)
                         for (route, _, _), (case, journey) in zip(matrix, fresh, strict=True)])
        self.assertEqual(run.progress.mark.call_args_list, [call('reorder', number) for number in range(1, 13)])
        self.assertEqual(previous[12:], [journey for _, journey in fresh])
        with self.assertRaises(observe.Refusal):
            run.reorder(previous)


    def test_interrupted_reservations_need_two_ordinary_routes_and_four_fresh_cuts_each(self):
        import interrupted_reservation
        import reorder_during_inspection

        run = object.__new__(publication.Run)
        run.report = {**reorder_during_inspection.COUNTS, **dict.fromkeys(interrupted_reservation.COUNTS, 0)}
        run.no_actors = Mock()
        run.progress = Mock()
        saved = [object() for _ in range(24)]
        original = [(object(), object()) for _ in range(8)]
        run.published_save = Mock(side_effect=original)
        run.inspection = Mock()

        def complete(*args):
            self.assertEqual(run.report["case"], "INTERRUPTED_RESERVATION")
            run.report["interruptedReservationCases"] += 1

        with (patch.object(observe, "distinct_journeys") as distinct,
              patch.object(interrupted_reservation, "qualify", side_effect=complete) as qualify):
            run.interrupted_reservations(saved)
            self.assertEqual(distinct.call_count, sum(range(24, 32)))
        matrix = [(route, cut) for route in ("campaign", "panta")
                  for cut in ("before-commit", "after-commit", "before-reply", "force-loss")]
        self.assertEqual(qualify.call_args_list, [call(run, case, route, cut, journey)
                         for (route, cut), (case, journey) in zip(matrix, original, strict=True)])
        self.assertEqual(run.inspection.call_args_list, [call(case, route, journey)
                         for (route, _), (case, journey) in zip(matrix, original, strict=True)])
        self.assertEqual(run.progress.mark.call_args_list,
                         [call("interrupted-reservation", ordinal) for ordinal in range(1, 9)])
        self.assertEqual(saved[24:], [journey for _, journey in original])
        with self.assertRaises(observe.Refusal):
            run.interrupted_reservations(saved)

    def test_interruption_cannot_start_on_an_incomplete_prior_group_or_a_changed_matrix(self):
        import interrupted_reservation
        import reorder_during_inspection

        for rejected in ("partial", "missing", "extra", "duplicate", "stale"):
            run = object.__new__(publication.Run)
            run.progress = Mock()
            run.report = {**reorder_during_inspection.COUNTS, **dict.fromkeys(interrupted_reservation.COUNTS, 0)}
            boundaries = interrupted_reservation.BOUNDARIES
            if rejected == "partial":
                run.report["reorderCommittedEdits"] -= 1
            if rejected == "stale":
                run.report["interruptedReservationActors"] = 1
            if rejected == "missing":
                boundaries = boundaries[:-1]
            if rejected == "extra":
                boundaries = (*boundaries, "other")
            if rejected == "duplicate":
                boundaries = (*boundaries[:-1], boundaries[0])
            with (self.subTest(rejected=rejected),
                  patch.object(interrupted_reservation, "BOUNDARIES", boundaries), self.assertRaises(observe.Refusal)):
                run.interrupted_reservations([object() for _ in range(24)])
            run.progress.mark.assert_not_called()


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


class ReservationWindowRunControls(unittest.TestCase):
    def test_real_matrix_earns_both_marks_only_with_exact_counts_and_no_actors(self):
        import first_reservation
        import later_word_save

        class ReachedLaterSave(Exception):
            pass

        for fault in (None, "inspection-count", "inspection-survivor", "reservation-count", "reservation-survivor"):
            with self.subTest(fault=fault):
                run = object.__new__(publication.Run)
                run.report = dict.fromkeys((*publication.EXPECTED_COUNTS, *publication.NATIVE_CHOICE_COUNTS,
                                            *publication.PUBLISHED_SAVE_COUNTS, *publication.INSPECTION_COUNTS,
                                            *first_reservation.COUNTS, *later_word_save.COUNTS), 0)
                run.specimen = Mock()
                run.publish = Mock(return_value=True)
                for name in ("cold", "remember", "early", "race", "native_choice"):
                    setattr(run, name, Mock())
                run.publish.side_effect = lambda *args: args[-1] not in (
                    "transient", "gap-empty", "gap-populated", "sibling-substitution", "sibling-content")
                run.race.side_effect = lambda *args: run.report.update(publication.EXPECTED_COUNTS)
                run.native_choice.side_effect = lambda *args: run.report.update(publication.NATIVE_CHOICE_COUNTS)

                def entered_publication(route):
                    run.report.update(publication.PUBLISHED_SAVE_COUNTS)
                    return object(), object()

                def inspected(*args):
                    run.report.update(publication.INSPECTION_COUNTS)
                    if fault == "inspection-count":
                        run.report["inspectionActors"] -= 1

                run.published_save = Mock(side_effect=entered_publication)
                run.inspection = Mock(side_effect=inspected)
                events = []

                def mark(phase, ordinal):
                    events.append((phase, ordinal))
                    if phase == "later-word-save":
                        raise ReachedLaterSave

                def no_actors():
                    reached_reservation = ("first-reservation", 1) in events
                    phase = "reservation" if reached_reservation else "inspection"
                    events.append((phase + "-retired", 0))
                    if fault == phase + "-survivor":
                        raise observe.Refusal("ORDINARY_RETIREMENT")

                def reserved(*args):
                    run.report.update(first_reservation.COUNTS)
                    if fault == "reservation-count":
                        run.report["reservationActors"] -= 1

                run.progress = Mock()
                run.progress.mark.side_effect = mark
                run.no_actors = Mock(side_effect=no_actors)
                with (patch.object(observe, "distinct_journeys"),
                      patch.object(first_reservation, "writer_first", side_effect=reserved),
                      patch.object(first_reservation, "guard_first", side_effect=reserved)):
                    with self.assertRaises(ReachedLaterSave if fault is None else observe.Refusal):
                        run.execute()

                starts = [(phase, count) for phase, count in events if phase in ("first-reservation", "later-word-save")]
                if fault is None:
                    self.assertEqual(starts, [("first-reservation", ordinal) for ordinal in range(1, 5)]
                                     + [("later-word-save", 1)])
                    self.assertLess(events.index(("inspection-retired", 0)), events.index(("first-reservation", 1)))
                    self.assertLess(events.index(("reservation-retired", 0)), events.index(("later-word-save", 1)))
                elif fault.startswith("inspection"):
                    self.assertEqual(starts, [])
                else:
                    self.assertEqual(starts, [("first-reservation", ordinal) for ordinal in range(1, 5)])


class LaterWordWindowRunControls(unittest.TestCase):
    def test_later_group_starts_follow_counts_histories_and_retirement(self):
        import interrupted_reservation
        import later_word_save
        import reorder_during_inspection

        class ReachedStart(Exception):
            pass

        transitions = (
            ("reorder", later_word_save.COUNTS, reorder_during_inspection.COUNTS, 12, "reorder"),
            ("interrupted-reservation", reorder_during_inspection.COUNTS,
             interrupted_reservation.COUNTS, 24, "interrupted_reservations"),
        )
        for phase, completed, upcoming, histories, method in transitions:
            for fault in (None, "completed-count", "upcoming-count", "history-count", "survivor"):
                with self.subTest(phase=phase, fault=fault):
                    run = object.__new__(publication.Run)
                    run.report = dict(completed)
                    run.report.update(dict.fromkeys(upcoming, 0))
                    earlier_journeys = [object() for _ in range(histories)]
                    if fault == "completed-count":
                        run.report[next(iter(completed))] -= 1
                    if fault == "upcoming-count":
                        run.report[next(iter(upcoming))] += 1
                    if fault == "history-count":
                        earlier_journeys.pop()

                    def mark(actual_phase, ordinal):
                        run.no_actors.assert_called_once_with()
                        self.assertEqual((actual_phase, ordinal), (phase, 1))
                        raise ReachedStart

                    run.progress = Mock()
                    run.progress.mark.side_effect = mark
                    run.no_actors = Mock(side_effect=(observe.Refusal("ORDINARY_RETIREMENT")
                                                      if fault == "survivor" else None))
                    with self.assertRaises(ReachedStart if fault is None else observe.Refusal):
                        getattr(run, method)(earlier_journeys)
                    if fault is not None:
                        run.progress.mark.assert_not_called()


if __name__ == "__main__":
    unittest.main()
