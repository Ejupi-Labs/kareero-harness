"""Controls for the physical first-reservation interruption matrix."""

from contextlib import ExitStack
from pathlib import Path
from types import SimpleNamespace
import unittest
from unittest.mock import MagicMock, Mock, call, patch

import first_reservation as first
import interrupted_reservation as interruption
import observe


class InterruptedReservationControls(unittest.TestCase):
    def test_exact_matrix_uses_one_real_reservation_and_two_fresh_after_exit_reads(self):
        verify_events = first.observe_events
        for route in ('campaign', 'panta'):
            for boundary in interruption.BOUNDARIES:
                with self.subTest(route=route, boundary=boundary), ExitStack() as patches:
                    run = SimpleNamespace(report=dict.fromkeys(interruption.COUNTS, 0), retained={},
                                          no_actors=Mock(), principal=Mock())
                    initial, held, committed = {}, {'hot': True}, {'committed': True}
                    original, generation, proof = {'fileVersionId': 'original'}, 'generation', 'proposal'
                    actor = MagicMock()
                    actor.__enter__.return_value = actor
                    actor.payload.return_value = proof
                    case = SimpleNamespace(root=Path('/specimen'), unchanged=Mock(), snapshot=Mock(), last=initial)
                    patches.enter_context(patch.object(first, 'prepared_original', return_value=(initial, (), original, generation)))
                    rows = patches.enter_context(patch.object(first, 'materials_rows', return_value=()))
                    events = patches.enter_context(patch.object(first, 'observe_events'))
                    patches.enter_context(patch.object(interruption, 'ReservationActor', return_value=actor))
                    patches.enter_context(patch.object(interruption.publication, 'Movement'))
                    patches.enter_context(patch.object(interruption, 'verify_before_commit', return_value=held))
                    after = patches.enter_context(patch.object(interruption, 'verify_after_commit', return_value=committed))
                    released = patches.enter_context(patch.object(interruption, 'verify_released'))
                    cold = patches.enter_context(patch.object(interruption, 'cold_reads'))
                    interruption.qualify(run, case, route, boundary, object())
                    early = boundary == 'before-commit'
                    force = boundary == 'force-loss'
                    final = held if early else committed
                    actor.interrupt.assert_called_once_with() if not force else actor.interrupt.assert_not_called()
                    actor.finish.assert_called_once_with() if force else actor.finish.assert_not_called()
                    self.assertEqual(after.call_count, int(not early))
                    self.assertEqual(released.call_count, 2 if boundary in ('before-reply', 'force-loss') else 1)
                    self.assertEqual(actor.payload.call_count, 1 + (not early) + (boundary == 'before-reply'))
                    if force:
                        actor.paused.assert_called_once_with('reservation-uncertain')
                    else:
                        actor.paused.assert_not_called()
                    rows.assert_called_once_with(case)
                    cold.assert_called_once()
                    self.assertEqual(cold.call_args.args[-1], early)
                    self.assertIs(case.last, final)
                    self.assertIs(run.retained[case.root.name], final)
                    self.assertEqual(run.report['interruptedReservationCases'], 1)
                    allowed = events.call_args.args[-1]
                    movement = Mock()
                    movement.add.return_value = 1
                    journal = Path(first.JOURNAL).name.encode()
                    for mask in (interruption.publication.IN_CLOSE_WRITE, interruption.publication.IN_MODIFY,
                                 interruption.publication.IN_CREATE, interruption.publication.IN_ATTRIB,
                                 interruption.publication.IN_DELETE):
                        with self.subTest(release_event=mask):
                            movement.drain.return_value = [(1, mask, 0, journal)]
                            if early and mask == interruption.publication.IN_CLOSE_WRITE:
                                verify_events(movement, case, allowed)
                            else:
                                with self.assertRaisesRegex(observe.Refusal, 'RESERVATION_RECORDS'):
                                    verify_events(movement, case, allowed)


    def test_hot_journal_requires_two_unresolved_readers_and_never_opens_custody_sqlite(self):
        final = {first.JOURNAL: 'original-journal'}
        self.check_cold_reads(final, unresolved=True)

    def test_committed_payload_requires_two_exact_readers_and_same_private_row(self):
        self.check_cold_reads({}, unresolved=False)

    def check_cold_reads(self, final, unresolved):
        run = SimpleNamespace(no_actors=Mock(), report=dict.fromkeys(interruption.COUNTS, 0))
        case = SimpleNamespace(root=Path('/specimen'), unchanged=Mock())
        readers = [MagicMock(), MagicMock()]
        for reader in readers:
            reader.__enter__.return_value = reader
        with (patch.object(interruption, 'ReservationActor', side_effect=readers) as launch,
              patch.object(interruption.publication, 'Movement'),
              patch.object(interruption, 'verify_released') as released,
              patch.object(first, 'materials_rows', return_value={'same': True}),
              patch.object(first, 'ledger', return_value={'exact': True}) as ledger):
            interruption.cold_reads(run, case, final, {'same': True}, {'version': 'selected'},
                                    'generation', 'digest', 'proof', unresolved)
        mode = 'unresolved' if unresolved else 'cold'
        self.assertEqual(launch.call_args_list, [call(run, case, mode)] * 2)
        for reader in readers:
            reader.finish.assert_called_once_with()
            if unresolved:
                reader.paused.assert_called_once_with('reservation-unresolved')
                reader.payload.assert_not_called()
            else:
                reader.payload.assert_called_once_with('reservation-cold', 'digest', 'proof')
        self.assertEqual(ledger.call_count, 0 if unresolved else 3)
        self.assertEqual(released.call_count, 2)
        self.assertEqual(run.report['interruptedReservationColdReads'], 2)

    def test_earlier_empty_ledger_readers_distinguish_lock_only_from_pristine(self):
        import later_word_save as later
        import reorder_during_inspection as reorder

        for module, reader_name, counter in (
                (later, 'read_reservation', 'laterSaveEmptyReads'),
                (reorder, 'cold_custody', 'reorderEmptyReads')):
            for inventory, mode in (({}, 'empty'), ({first.LOCK: 'retained'}, 'lock-without-proof')):
                with self.subTest(reader=reader_name, mode=mode), ExitStack() as patches:
                    run = SimpleNamespace(no_actors=Mock(), report={counter: 0})
                    case = SimpleNamespace(root=Path('/specimen'), unchanged=Mock())
                    reader = MagicMock()
                    reader.__enter__.return_value = reader
                    launch = patches.enter_context(patch.object(module, 'ReservationActor', return_value=reader))
                    patches.enter_context(patch.object(module.publication, 'Movement'))
                    patches.enter_context(patch.object(first, 'ledger', return_value=None))
                    patches.enter_context(patch.object(first, 'materials_rows', return_value={}))
                    patches.enter_context(patch.object(reorder, 'assert_original', return_value={}))
                    if module is later:
                        later.read_reservation(run, case, inventory, 'generation', {})
                    else:
                        reorder.cold_custody(run, case, inventory, {}, (), (), None, 'campaign',
                                             'generation', None, None)
                    self.assertEqual(launch.call_args_list, [call(run, case, mode)] * 2)
                    self.assertEqual(reader.paused.call_args_list, [call('reservation-' + mode)] * 2)
                    self.assertEqual(run.report[counter], 2)

    def test_invalid_boundary_does_not_start_a_process_or_credit_a_case(self):
        with patch.object(interruption, 'ReservationActor') as actor:
            with self.assertRaisesRegex(observe.Refusal, 'RESERVATION_SEQUENCE'):
                interruption.qualify(None, None, 'campaign', 'unknown', None)
            actor.assert_not_called()

    def test_actor_interruption_requires_an_authenticated_boundary_and_exit(self):
        actor = interruption.ReservationActor.__new__(interruption.ReservationActor)
        actor.mode = 'reserve-withheld'
        for point, retired in (('reservation-before-commit', False), ('reservation-uncertain', True), (None, True)):
            with self.subTest(point=point, retired=retired):
                actor.point = point
                with self.assertRaises(observe.Refusal):
                    actor.finish_interrupted(retired)
        actor.point = 'reservation-before-reply'
        actor.finish_interrupted(True)
        with self.assertRaises(observe.Refusal):
            actor.finish_interrupted(True)
