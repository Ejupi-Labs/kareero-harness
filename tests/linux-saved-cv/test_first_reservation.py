"""Refusal controls for the independent native first-reservation observer."""

from collections import defaultdict
from contextlib import ExitStack, closing, contextmanager, nullcontext
from pathlib import Path
import re
import shutil
import sqlite3
import subprocess
import sys
import tempfile
from types import SimpleNamespace
import unittest
import uuid
from unittest.mock import Mock, patch

import account_bootstrap
import observe
import ordinary_publication as publication
import ordinary_publication_records as records
import published_save_records


class StagedObserverImports(unittest.TestCase):
    def test_observers_import_reservation_with_only_their_staged_helpers(self):
        source = Path(__file__).resolve().parent
        claim = "bound_launch_claim.py"
        self.assertEqual(account_bootstrap.CLAIM_BOUND - account_bootstrap.BOUND, {claim})
        self.assertLess(account_bootstrap.BOUND, account_bootstrap.CLAIM_BOUND)
        for runner, inventory, entry, extension in (
            ("qualify.sh", account_bootstrap.ORIGINAL, "observe", False),
            ("qualify_bound.sh", account_bootstrap.BOUND, "bound_reservation", False),
            ("qualify_bound.sh", account_bootstrap.CLAIM_BOUND, "bound_reservation", True),
        ):
            with self.subTest(runner=runner, extension=extension), tempfile.TemporaryDirectory() as directory:
                script = (source / runner).read_text(encoding="utf-8")
                loop = re.search(r"^for helper in ([^;]+); do$", script, re.MULTILINE)
                self.assertIsNotNone(loop)
                names = set(loop.group(1).replace(chr(92), "").split())
                self.assertNotIn(claim, names)
                if extension:
                    self.assertIn('if [[ ${#selector[@]} == 1 ]]; then\n', script)
                    self.assertIn('stage_helper bound_launch_claim.py "$fixed/helpers/bound_launch_claim.py" 0444', script)
                    names.add(claim)
                staged = Path(directory)
                self.assertEqual(names, {name for name in inventory if name.endswith(".py")})
                for name in names:
                    shutil.copyfile(source / name, staged / name)
                if "bound-source" in inventory:
                    (staged / "bound-source").touch()
                self.assertEqual({path.name for path in staged.iterdir()}, inventory)

                modules = [entry, "first_reservation"]
                if entry == "bound_reservation":
                    modules.extend(("bound_recorded_snapshot", "bound_receipt"))
                if extension:
                    modules.append("bound_launch_claim")
                forbidden = ((account_bootstrap.ORIGINAL | account_bootstrap.CLAIM_BOUND) - inventory)
                command = (
                    "import importlib, importlib.util, sys; sys.path.append(sys.argv[1]); "
                    "modules, forbidden = sys.argv[2:]; "
                    "[importlib.import_module(name) for name in modules.split(',')]; "
                    "assert all(importlib.util.find_spec(name) is None for name in forbidden.split(','))"
                )
                result = subprocess.run(
                    [sys.executable, "-I", "-S", "-B", "-c", command, directory, ",".join(modules),
                     ",".join(sorted(Path(name).stem for name in forbidden if name.endswith(".py")))],
                    cwd=directory, capture_output=True, text=True, timeout=10,
                )
                self.assertEqual(result.returncode, 0, result.stderr)

    def test_inventory_refuses_mixed_missing_or_unexpected_helpers(self):
        clean = SimpleNamespace(st_uid=0, st_gid=0, st_mode=0o100444, st_nlink=1)
        for inventory, expected in (
            (account_bootstrap.ORIGINAL, "original"), (account_bootstrap.BOUND, "bound"),
            (account_bootstrap.CLAIM_BOUND, "recorded-launch"),
            (account_bootstrap.ORIGINAL | {"bound_launch_claim.py"}, None),
            (account_bootstrap.BOUND | {"later_word_save.py"}, None),
            (account_bootstrap.CLAIM_BOUND - {"bound_receipt.py"}, None),
            (account_bootstrap.CLAIM_BOUND | {"extra.py"}, None),
        ):
            with (self.subTest(expected=expected),
                patch.object(account_bootstrap.os, "listdir", return_value=inventory),
                patch.object(account_bootstrap.os, "lstat", return_value=clean),
                patch.object(account_bootstrap.os.path, "lexists", return_value=False),
            ):
                self.assertEqual(account_bootstrap.observer_inventory(), expected)

    def test_extended_inventory_refuses_links_and_reorder_images(self):
        with patch.object(account_bootstrap.os, "listdir", return_value=account_bootstrap.CLAIM_BOUND):
            for mode, links, images in ((0o120777, 1, False), (0o100444, 2, False), (0o100444, 1, True)):
                with (self.subTest(mode=mode, links=links, images=images),
                    patch.object(account_bootstrap.os, "lstat", return_value=SimpleNamespace(
                        st_uid=0, st_gid=0, st_mode=mode, st_nlink=links,
                    )),
                    patch.object(account_bootstrap.os.path, "lexists", return_value=images),
                ):
                    self.assertIsNone(account_bootstrap.observer_inventory())


class ReservationProcessDiagnostics(unittest.TestCase):
    def actor(self, mode, *, case_name="FIRST_RESERVATION", schema="linux-saved-cv-v9"):
        from first_reservation import ReservationActor, WriterActor

        run = SimpleNamespace(args=SimpleNamespace(home=Path("/fixture"), executable=Path("/fixture/image"),
                              uid=61001, gid=61001), image="fixture-image", principal=Mock(),
                              report={"case": case_name, "schema": schema})
        case = SimpleNamespace(root=Path("/fixture/case"), locations_current=Mock())
        actor = WriterActor(run, case, "baseline") if mode == "writer" else ReservationActor(run, case, mode)
        actor.process = Mock(pid=101, returncode=0)
        actor.process.stdout.fileno.return_value = 10
        actor.process.poll.return_value = None
        actor.deadline = 20
        return actor

    def refuses(self, function, reason):
        with self.assertRaises(observe.Refusal) as failure:
            function()
        self.assertEqual(failure.exception.args, (reason,))

    def test_existing_actor_output_boundary_distinguishes_deadline_eof_and_invalid_output(self):
        for mode, role in (("choose-passages", "CHOICE"), ("reserve-recorded", "WINNER"),
                           ("refuse", "COMPETITOR"), ("race-lose", "COMPETITOR"),
                           ("writer", "WRITER"), ("cold", "COLD"), ("empty", "COLD"),
                           ("lock-without-proof", "COLD")):
            with self.subTest(role=role, mode=mode):
                actor = self.actor(mode)
                with patch.object(publication.time, "monotonic", return_value=20):
                    self.refuses(actor.read_more, f"RESERVATION_PROCESS_{role}_STARTUP_DEADLINE")
                actor.eof = True
                self.refuses(actor.nonempty, f"RESERVATION_PROCESS_{role}_STARTUP_EOF")
                for raw in (b"partial private token", b"\xff/private token\n", b"a" * 1025 + b"\n"):
                    actor.buffer[:] = raw
                    self.refuses(actor.nonempty, f"RESERVATION_PROCESS_{role}_STARTUP_OUTPUT")

    def test_output_budget_uses_existing_read_limit_and_does_not_repeat_the_read(self):
        actor = self.actor("reserve-recorded")
        actor.total = 32 * 1024
        selector = Mock()
        selector.__enter__ = Mock(return_value=selector)
        selector.__exit__ = Mock(return_value=False)
        selector.select.return_value = [object()]
        with patch.object(publication.selectors, "DefaultSelector", return_value=selector), \
                patch.object(publication.time, "monotonic", return_value=10), \
                patch.object(publication.os, "read", return_value=b"x") as read:
            self.refuses(actor.read_more, "RESERVATION_PROCESS_WINNER_STARTUP_OUTPUT")
        read.assert_called_once_with(10, 4096)

    def test_boundary_changes_only_after_the_original_marker_and_attestation(self):
        actor = self.actor("choose-passages")
        actor.buffer[:] = b"running 1 test\nINSPECTION ready -\n"
        with patch.object(publication.subprocess, "Popen", return_value=actor.process), \
                patch.object(publication.os, "set_blocking"), patch.object(actor, "attest") as attest:
            self.assertIs(actor.__enter__(), actor)
        attest.assert_called_once_with(fresh=True)
        actor.eof = True
        self.refuses(actor.nonempty, "RESERVATION_PROCESS_CHOICE_READY_EOF")

        actor.buffer[:] = b"INSPECTION unexpected-marker -\n"
        self.refuses(lambda: actor.paused("passages-confirmed"), "RESERVATION_SEQUENCE")
        self.refuses(actor.nonempty, "RESERVATION_PROCESS_CHOICE_READY_EOF")
        actor.buffer[:] = b"INSPECTION passages-confirmed -\n"
        actor.process.poll.return_value = 1
        self.refuses(lambda: actor.paused("passages-confirmed"), "RESERVATION_PROCESS_CHOICE_READY_IDENTITY")

        actor.buffer[:] = b"INSPECTION passages-confirmed -\n"
        with patch.object(actor, "attest") as attest:
            actor.paused("passages-confirmed")
        attest.assert_called_once_with()
        self.refuses(actor.nonempty, "RESERVATION_PROCESS_CHOICE_CHECKPOINT_EOF")

    def test_completion_requires_the_actual_harness_and_legacy_context_keeps_generic_refusal(self):
        actor = self.actor("cold")
        actor.buffer[:] = b"FIRST RESERVATION COMPLETE\nprivate-invalid-harness\n"
        actor.eof = True
        self.refuses(actor.finish, "RESERVATION_PROCESS_COLD_COMPLETION_HARNESS")
        for options in ({"case_name": "LATER_WORD_SAVE"}, {"case_name": "INTERRUPTED_RESERVATION"},
                        {"schema": "linux-confirmed-passages-v1"}, {"schema": "linux-saved-cv-v8"}):
            with self.subTest(options=options):
                actor = self.actor("writer", **options)
                actor.eof = True
                self.refuses(actor.nonempty, "ORDINARY_ACTOR")


class ChoiceCorrectionDeadlineTests(unittest.TestCase):
    def launch(self, mode="choose-passages", **scope):
        actor = ReservationProcessDiagnostics().actor(mode, **scope)
        actor.run.progress = SimpleNamespace(_time=Mock())
        actor.buffer[:] = b"running 1 test\nINSPECTION ready -\n"
        with patch.object(publication.time, "monotonic", return_value=100), \
                patch.object(publication.subprocess, "Popen", return_value=actor.process), \
                patch.object(publication.os, "set_blocking"), patch.object(actor, "attest"):
            self.assertIs(actor.__enter__(), actor)
        self.assertEqual(actor.deadline, 220)
        return actor

    def first_marker(self, actor, now=219, point="passages-confirmed"):
        digest = "d" * 64
        actor.buffer[:] = f"INSPECTION {point} {digest}\n".encode()
        with patch.object(publication.time, "monotonic", return_value=now), patch.object(actor, "attest"):
            actor.paused(point, digest)

    def test_only_a_timely_verified_confirmation_earns_one_launch_relative_deadline(self):
        for route in ("campaign", "panta"):
            for verified_at in (140, 219.99):
                with self.subTest(route=route, verified_at=verified_at):
                    actor = self.launch()
                    self.first_marker(actor, 139)
                    with patch.object(publication.time, "monotonic", return_value=verified_at):
                        actor.grant_choice_correction(route)
                        self.assertEqual(actor.deadline, 280)
                        with self.assertRaises(observe.Refusal):
                            actor.grant_choice_correction(route)
                    self.assertEqual(actor.deadline, 280)

    def test_first_cutoff_stops_buffered_marker_and_late_independent_evidence(self):
        actor = self.launch()
        with self.assertRaisesRegex(observe.Refusal, "^RESERVATION_PROCESS_CHOICE_READY_DEADLINE$"):
            self.first_marker(actor, 220)
        actor = self.launch()
        self.first_marker(actor)
        with patch.object(publication.time, "monotonic", return_value=220), \
                self.assertRaisesRegex(observe.Refusal, "^RESERVATION_PROCESS_CHOICE_CHECKPOINT_DEADLINE$"):
            actor.grant_choice_correction("campaign")
        self.assertEqual(actor.deadline, 220)

    def test_only_the_actual_guard_first_chooser_cutoff_gets_a_precise_checkpoint(self):
        import first_reservation as first
        from visit_progress import STEPS

        base = "RESERVATION_PROCESS_CHOICE_CHECKPOINT_DEADLINE"
        for route, ordinal in (("campaign", 2), ("panta", 4)):
            for stage in ("FIRST_PROOF", "CORRECTION", "CORRECTED"):
                with self.subTest(route=route, stage=stage):
                    actor = self.launch()
                    actor.run.progress.position = STEPS.index(("first-reservation", ordinal)) + 1
                    with self.assertRaisesRegex(observe.Refusal, f"^{base}_{stage}$"), \
                            first.guard_sequence(actor.run.report, route, ordinal):
                        actor.bind_choice_progress(route)
                        self.first_marker(actor, 139)
                        if stage == "FIRST_PROOF":
                            with patch.object(publication.time, "monotonic", return_value=220):
                                actor.grant_choice_correction(route)
                        with patch.object(publication.time, "monotonic", return_value=150):
                            actor.grant_choice_correction(route)
                        if stage == "CORRECTED":
                            self.first_marker(actor, 230, point="passages-corrected")
                        actor.buffer.clear()
                        selector = Mock()
                        selector.__enter__ = Mock(return_value=selector)
                        selector.__exit__ = Mock(return_value=False)
                        selector.select.return_value = []
                        with patch.object(publication.time, "monotonic", return_value=279), \
                                patch.object(publication.selectors, "DefaultSelector", return_value=selector):
                            actor.line()

    def test_wrong_progress_and_non_deadline_keep_existing_refusal(self):
        import first_reservation as first
        from visit_progress import STEPS

        actor = self.launch()
        actor.run.progress.position = STEPS.index(("first-reservation", 4)) + 1
        with self.assertRaisesRegex(observe.Refusal, "^RESERVATION_PROCESS_CHOICE_CHECKPOINT_DEADLINE$"), \
                first.guard_sequence(actor.run.report, "campaign", 2):
            actor.bind_choice_progress("campaign")
            self.first_marker(actor, 139)
            with patch.object(publication.time, "monotonic", return_value=220):
                actor.grant_choice_correction("campaign")

    def test_original_choice_cutoff_survives_teardown_but_not_a_visit_timeout(self):
        import first_reservation as first
        from visit_progress import STEPS, VisitTimeout

        for teardown in (observe.Refusal("ORDINARY_RETIREMENT"), VisitTimeout()):
            actor = self.launch()
            actor.run.progress.position = STEPS.index(("first-reservation", 2)) + 1
            expected = (self.assertRaises(VisitTimeout) if isinstance(teardown, VisitTimeout) else
                        self.assertRaisesRegex(observe.Refusal, "^RESERVATION_PROCESS_CHOICE_CHECKPOINT_DEADLINE_FIRST_PROOF$"))
            with expected, first.guard_sequence(actor.run.report, "campaign", 2):
                actor.bind_choice_progress("campaign")
                self.first_marker(actor, 139)
                try:
                    with patch.object(publication.time, "monotonic", return_value=220):
                        actor.grant_choice_correction("campaign")
                finally:
                    raise teardown

    def test_wrong_role_route_scope_or_first_marker_never_grants(self):
        for mode, scope, route, point in (
            ("choose-passages", {}, "unknown", "passages-confirmed"),
            ("choose-passages", {}, "campaign", None),
            ("choose-passages", {}, "campaign", "passages-corrected"),
            ("reserve-recorded", {}, "campaign", "passages-confirmed"),
            ("cold", {}, "campaign", "passages-confirmed"),
            ("choose-passages", {"case_name": "LATER_WORD_SAVE"}, "campaign", "passages-confirmed"),
            ("choose-passages", {"schema": "linux-confirmed-passages-v1"}, "campaign", "passages-confirmed"),
            ("choose-passages", {"schema": "linux-confirmed-passages-v2"}, "panta", "passages-confirmed"),
        ):
            with self.subTest(mode=mode, scope=scope, route=route, point=point):
                actor = self.launch(mode, **scope)
                if point:
                    self.first_marker(actor, point=point)
                with patch.object(publication.time, "monotonic", return_value=219), self.assertRaises(observe.Refusal):
                    actor.grant_choice_correction(route)
                self.assertEqual(actor.deadline, 220)
        actor = self.launch()
        actor.buffer[:] = b"INSPECTION passages-confirmed unexpected\n"
        with patch.object(publication.time, "monotonic", return_value=219):
            with self.assertRaisesRegex(observe.Refusal, "^RESERVATION_SEQUENCE$"):
                actor.paused("passages-confirmed", "d" * 64)
            with self.assertRaises(observe.Refusal):
                actor.grant_choice_correction("campaign")
        self.assertEqual(actor.deadline, 220)

    def test_absolute_correction_cutoff_covers_buffered_completion_and_retirement(self):
        actor = self.launch()
        self.first_marker(actor)
        with patch.object(publication.time, "monotonic", return_value=219):
            actor.grant_choice_correction("panta")
        actor.buffer[:] = b"FIRST RESERVATION COMPLETE\n"
        actor.retire = Mock(return_value=True)
        with patch.object(publication.time, "monotonic", return_value=280), \
                self.assertRaisesRegex(observe.Refusal, "_DEADLINE$"):
            actor.finish()
        actor.retire.assert_not_called()
        actor.process.stdin.write.assert_not_called()

        actor.prefixed = True
        actor.buffer[:] = b"ok\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s\n"
        actor.eof = True
        now = [279]
        actor.retire.side_effect = lambda: now.__setitem__(0, 280) or True
        with patch.object(publication.time, "monotonic", side_effect=lambda: now[0]), \
                self.assertRaisesRegex(observe.Refusal, "^RESERVATION_PROCESS_CHOICE_COMPLETION_DEADLINE$"):
            actor.completed_process()
        actor.retire.assert_called_once_with()

    def test_earlier_group_timeout_prevents_grant_and_buffered_correction(self):
        from visit_progress import VisitTimeout

        actor = self.launch()
        self.first_marker(actor)
        actor.run.progress._time.side_effect = VisitTimeout()
        with patch.object(publication.time, "monotonic", return_value=219), self.assertRaises(VisitTimeout):
            actor.grant_choice_correction("campaign")
        self.assertEqual(actor.deadline, 220)
        actor.run.progress._time.side_effect = None
        with patch.object(publication.time, "monotonic", return_value=219):
            actor.grant_choice_correction("campaign")
        actor.run.progress._time.side_effect = VisitTimeout()
        with self.assertRaises(VisitTimeout):
            self.first_marker(actor, 240, "passages-corrected")


    def test_choice_flow_grants_only_after_all_first_evidence_and_before_second_permit(self):
        import first_reservation as first

        initial = {first.LEDGER: "empty"}
        confirmed = {first.LEDGER: "first", first.LOCK: "lock", first.ORIGINAL: "source"}
        corrected = {**confirmed, first.LEDGER: "second"}
        material = {"source": "unchanged"}
        for verified in (True, False):
            with self.subTest(verified=verified):
                trace = Mock()
                run = SimpleNamespace(report={"reservationPassageConfirmations": 0}, no_actors=Mock())
                case = SimpleNamespace(root=Path("/fixture/case"), unchanged=Mock(),
                                       snapshot=Mock(side_effect=(confirmed, corrected)))
                actor = SimpleNamespace(reply=trace.permit, materials=trace.materials, paused=trace.pause,
                                        grant_choice_correction=trace.grant, finish=trace.finish,
                                        bind_choice_progress=Mock())
                movement = SimpleNamespace(watch_passive=Mock(), quiet=Mock())
                trace.records.side_effect = ((("first-row",), ("first-row", "second-row")) if verified
                                             else observe.Refusal("RESERVATION_RECORDS"))
                trace.owner.return_value = None
                trace.material.return_value = material
                trace.lock.return_value = "same-native-lock"
                with patch.object(publication, "Movement", return_value=nullcontext(movement)), \
                        patch.multiple(first, ReservationActor=Mock(return_value=nullcontext(actor)),
                                       expected_passages=Mock(return_value=("claim", ("position-one", "position-two"))),
                                       unchanged_files=trace.inventory, materials_rows=trace.material,
                                       lock_identity=trace.lock, read_unreserved_passages=trace.records,
                                       reserved_owner=trace.owner, observe_events=trace.movement):
                    def exercise():
                        return first.choose_passages(run, case, initial, material, {"source": "original"},
                                                     "generation", route="campaign")

                    if verified:
                        self.assertEqual(exercise(), (corrected, ("claim", ("position-one", "position-two"),
                                                                ("first-row", "second-row"))))
                    else:
                        with self.assertRaisesRegex(observe.Refusal, "^RESERVATION_RECORDS$"):
                            exercise()
                operations = [event[0] for event in trace.mock_calls]
                if verified:
                    self.assertEqual(operations, [
                        "permit", "materials", "pause", "inventory", "material", "lock", "records",
                        "owner", "movement", "grant", "permit", "materials", "pause", "inventory",
                        "lock", "material", "records", "owner", "movement", "finish",
                    ])
                    trace.grant.assert_called_once_with("campaign")
                    self.assertEqual(run.report["reservationPassageConfirmations"], 2)
                else:
                    self.assertEqual(operations, [
                        "permit", "materials", "pause", "inventory", "material", "lock", "records",
                    ])
                    trace.grant.assert_not_called()
                    trace.permit.assert_called_once_with()
                    self.assertEqual(run.report["reservationPassageConfirmations"], 0)


class FirstReservationControls(unittest.TestCase):
    def test_reserved_byte_requires_the_exact_process_and_original_inode(self):
        from first_reservation import require_kernel_lock

        device = (8, 17)
        inode = 201
        entry = '19: POSIX ADVISORY WRITE 501 08:11:201 1073741825 1073741825'
        require_kernel_lock(entry, 501, device, inode, 'POSIX', '1073741825', '1073741825')
        for changed in (entry.replace('501', '502'), entry.replace('08:11:201', '08:11:202'),
                        entry.replace('08:11:201', '08:12:201'), entry.replace('POSIX', 'FLOCK'),
                        entry.replace('WRITE', 'READ'), entry.replace('1073741825 1073741825', '0 EOF'),
                        '', entry + '\n' + entry, entry.replace('19:', '19: ->')):
            with self.subTest(changed=changed), self.assertRaises(observe.Refusal):
                require_kernel_lock(changed, 501, device, inode, 'POSIX', '1073741825', '1073741825')

    def test_inspection_flock_is_a_distinct_whole_file_hold(self):
        from first_reservation import require_kernel_lock

        entry = '3: FLOCK ADVISORY WRITE 501 08:11:202 0 EOF'
        require_kernel_lock(entry, 501, (8, 17), 202, 'FLOCK', '0', 'EOF')
        for changed in (entry.replace('FLOCK', 'POSIX'), entry.replace('WRITE', 'READ'),
                        entry.replace('0 EOF', '0 12'), entry.replace('501', '502')):
            with self.assertRaises(observe.Refusal):
                require_kernel_lock(changed, 501, (8, 17), 202, 'FLOCK', '0', 'EOF')

    def test_guard_records_cannot_accept_a_published_phase_or_equal_byte_peer(self):
        from first_reservation import verify_row
        owner = str(uuid.uuid4())
        version, peer = str(uuid.uuid4()), str(uuid.uuid4())
        generation, nonce, store = (str(uuid.uuid4()) for _ in range(3))
        lock = [[41, 501], [41, 502]]
        binding = {'fileVersionId': version, 'contentDigest': 'a' * 64}
        reservation = {'request': {'operationId': 'original-first-reservation', 'binding': binding,
                                   'intent': {'action': 'start'}}, 'attempt_id': 'original-first-attempt',
                       'requested_configuration': observe.digest(b'disposable reservation configuration'),
                       'store_witness': store, 'first_snapshot': True, 'lock': {'file': lock, 'nonce': nonce}}
        payload = {'generation': generation, 'reservation': reservation, 'legacy': None}
        raw = records.canonical(payload).decode()
        digest = observe.digest(raw.encode())
        proof = observe.digest(records.canonical(reservation))
        row = (1, 'original-first-reservation', version, 'original-first-attempt', raw, digest, 0)
        self.assertEqual(verify_row(row, generation, binding, lock, nonce, proof), reservation)
        for changed in (row[:-1] + (1,), row[:-1] + (2,), row[:2] + (peer,) + row[3:],
                        row[:1] + (owner,) + row[2:], row[:5] + ('b' * 64, 0)):
            with self.assertRaises(observe.Refusal):
                verify_row(changed, generation, binding, lock, nonce, proof)
        with self.assertRaises(observe.Refusal):
            verify_row(row, generation, {**binding, 'fileVersionId': peer}, lock, nonce, proof)
        with self.assertRaises(observe.Refusal):
            verify_row(row, generation, binding, lock, nonce, 'b' * 64)

    def test_passage_chain_requires_the_exact_original_claim_and_preserved_first_row(self):
        from first_reservation import verify_passage_chain

        generation, version, peer, nonce, first_operation, second_operation = (str(uuid.uuid4()) for _ in range(6))
        claim = {'fileVersionId': version, 'bindingDigest': 'a' * 64,
                 'comparisonDigest': 'b' * 64, 'ownerDigest': 'c' * 64}
        lock = {'file': [[41, 501], [41, 502]], 'nonce': nonce}
        first_positions = {'name': 2, 'contact': [2], 'essential': [2]}
        second_positions = {'name': 2, 'contact': [5], 'essential': [2, 5]}

        def row(ordinal, operation, previous, predecessor, positions, *, changes=None, **confirmation_changes):
            payload = {'generation': generation, 'ordinal': ordinal, 'previousDigest': previous,
                       'lock': lock, 'claim': claim, 'confirmation': {'operation': operation,
                           'predecessor': predecessor, 'revision': ordinal, 'positions': positions,
                           'confirmedAtMs': 1800000000000 + ordinal, **confirmation_changes},
                       **(changes or {})}
            raw = records.canonical(payload)
            return ordinal, operation, version, raw.decode(), observe.digest(raw)

        first = row(1, first_operation, None, None, first_positions)
        second = row(2, second_operation, first[-1], first_operation, second_positions)

        def verify(rows, *, prior=(), head=None):
            expected_head = head or [(1, generation, len(rows), rows[-1][-1])]
            return verify_passage_chain(expected_head, rows, generation, claim, lock,
                                        (first_positions, second_positions)[:len(rows)], prior=prior)

        self.assertEqual(verify([first]), (first,))
        self.assertEqual(verify([first, second], prior=(first,)), (first, second))
        for changed in (
                row(2, second_operation, first[-1], first_operation, second_positions, confirmedAtMs=True),
                row(2, second_operation, first[-1], first_operation, second_positions, confirmedAtMs=0),
                row(2, second_operation, first[-1], first_operation, second_positions, revision=3),
                row(2, first_operation, first[-1], first_operation, second_positions),
                row(2, second_operation, 'd' * 64, first_operation, second_positions),
                row(2, second_operation, first[-1], None, second_positions),
                row(2, second_operation, first[-1], first_operation, {'name': 1, 'contact': [5], 'essential': [2, 5]}),
                row(2, second_operation, first[-1], first_operation, second_positions,
                    changes={'claim': {**claim, 'fileVersionId': peer}}),
                row(2, second_operation, first[-1], first_operation, second_positions,
                    changes={'claim': {**claim, 'ownerDigest': 'd' * 64}}),
                row(2, second_operation, first[-1], first_operation, second_positions,
                    changes={'claim': {**claim, 'comparisonDigest': 'd' * 64}}),
                row(2, second_operation, first[-1], first_operation, second_positions,
                    changes={'lock': {**lock, 'nonce': str(uuid.uuid4())}}),
                row(2, second_operation, first[-1], first_operation, second_positions, extra='unknown'),
                (*second[:-1], 'd' * 64)):
            with self.subTest(changed=changed), self.assertRaises(observe.Refusal):
                verify([first, changed], prior=(first,))
        with self.assertRaises(observe.Refusal):
            verify([first, second], prior=(first,), head=[(1, generation, 2, first[-1])])
        overwritten = row(1, first_operation, None, None, first_positions, confirmedAtMs=1800000000999)
        replacement = row(2, second_operation, overwritten[-1], first_operation, second_positions)
        with self.assertRaises(observe.Refusal):
            verify([overwritten, replacement], prior=(first,))

    def test_real_material_review_append_binds_uuid_token_and_original_context(self):
        from first_reservation import verify_review_append

        def new_id():
            return str(uuid.uuid4())

        for context_key in ('campaignId', 'pantaContextId'):
            with self.subTest(context=context_key), closing(sqlite3.connect(':memory:')) as db:
                db.execute(publication.DATABASE_SCHEMA)
                db.execute(published_save_records.MATERIALS_SCHEMA['cv_drafts'])
                goal, context, draft, head, operation, token = (new_id() for _ in range(6))
                selection = {'goalId': goal, 'vacancyId': 'a' * 64, 'postingIndex': 0, 'revision': 'b' * 64}
                anchor = {context_key: context, 'assessmentId': new_id(), 'selection': selection}
                scope = {'context': anchor, 'publication': {'title': 'Synthetic original'}}
                request = {'operationId': head, **anchor, 'kind': 'cv', 'language': 'en',
                           'facts': [], 'narrative': None}
                content = b'PK synthetic reviewed content'
                content_digest = observe.digest(content)

                def row(key, import_token, attempted, **changes):
                    value = {'request': {**request, 'operationId': key, **changes},
                             'eligibility': {}, 'source': {}, 'facts': [], 'paragraphs': []}
                    raw = records.canonical(value).decode()
                    review = observe.digest(records.canonical([value, content_digest]))
                    return (key, value['request']['selection']['goalId'], review,
                            observe.digest(raw.encode()), import_token, raw, content, content_digest, attempted)

                db.execute('INSERT INTO cv_drafts VALUES(?,?,?,?,?,?)',
                           (draft, context, draft, records.canonical(scope).decode(), head, head))
                old_token = new_id()
                db.execute('INSERT INTO material_reviews VALUES(?,?,?,?,?,?,?,?,?)', (row(head, old_token, 1)))
                before = {name: db.execute('SELECT * FROM ' + name + ' ORDER BY 1').fetchall()
                          for name in ('cv_drafts', 'material_reviews')}
                expected = row(operation, token, 0)

                def check(appended):
                    db.execute('INSERT INTO material_reviews VALUES(?,?,?,?,?,?,?,?,?)', appended)
                    try:
                        after = dict(before, material_reviews=db.execute('SELECT * FROM material_reviews ORDER BY 1').fetchall())
                        return verify_review_append(before, after)
                    finally:
                        db.execute('DELETE FROM material_reviews WHERE operation=?', (operation,))

                self.assertEqual(check(expected), expected)
                for changed in (row(operation, 'a' * 64, 0), row(operation, old_token, 0),
                                row(operation, token, 1), row(operation, token, 0, **{context_key: new_id()}),
                                row(operation, token, 0, selection={**selection, 'goalId': new_id()})):
                    with self.assertRaises(observe.Refusal):
                        check(changed)

    def test_only_exact_source_close_events_during_the_native_writer(self):
        from first_reservation import CLOSE, writer_source_closes

        root = observe.WORKSPACE + '/'
        self.assertEqual(writer_source_closes('campaign', 'before-held'),
                         {root + leaf: CLOSE for leaf in ('career-profile.sqlite3', 'goal-vacancies.sqlite3')})
        self.assertEqual(writer_source_closes('campaign', 'after-held'), {root + 'campaigns.sqlite3': CLOSE})
        self.assertEqual(writer_source_closes('panta', 'before-held'), {})
        self.assertEqual(writer_source_closes('panta', 'after-held'), {root + 'career-profile.sqlite3': CLOSE})
        for route in ('campaign', 'panta'):
            with self.assertRaises(observe.Refusal):
                writer_source_closes(route, 'cold')

    def test_worker_must_reach_begin_before_the_real_lock_or_busy_refusal(self):
        from first_reservation import WriterActor

        actor = object.__new__(WriterActor)
        actor.attest = lambda: None
        actor.reply = lambda: None
        actor.completed_process = lambda: True
        for sequence in (['WRITER HELD store-begin'], ['WRITER BEFORE store-open', 'WRITER BLOCKED'],
                         ['WRITER BEFORE store-open', 'WRITER BEFORE store-begin', 'WRITER BEFORE store-begin']):
            with self.subTest(sequence=sequence), patch.object(actor, 'nonempty', side_effect=iter(sequence)):
                with self.assertRaises(observe.Refusal):
                    actor.begin('WRITER HELD store-begin')


class GuardFirstSchedule(unittest.TestCase):
    def exercise(self, route, fault=None):
        import first_reservation as first

        events = []
        run = SimpleNamespace(report=defaultdict(int, schema="linux-saved-cv-v9"), no_actors=Mock())
        held = {first.ORIGINAL: "original", first.LOCK: "lock", first.LEDGER: "uncommitted"}
        committed = {**held, first.LEDGER: "committed"}
        case = SimpleNamespace(root=Path("/fixture"),
                               unchanged=Mock(side_effect=lambda *_: events.append("inventory-read")),
                               snapshot=Mock(side_effect=(held, committed)))
        material = ["original review"]
        movement = Mock()
        movement.add.return_value = 17

        def drain_movement():
            events.append("movement-drain")
            # The separate inode watch saw CLOSE_NOWRITE. This queue admits
            # write-capable closes and changes, and has none in the fixture.
            return []

        movement.drain.side_effect = drain_movement

        @contextmanager
        def close_watch(_, __):
            def check():
                events.append("reopen-close-read")
                # This simulates the observer's own snapshot read producing a
                # close. It cannot satisfy the check before the snapshot runs.
                if fault == "close" and "inventory-read" not in events:
                    raise observe.Refusal("RESERVATION_RECORDS")
            yield check

        @contextmanager
        def actor(owner, specimen, mode):
            events.append(("enter", mode))
            target = Mock(run=owner, case=specimen, mode=mode)
            if fault == "substitution" and mode == "reserve-recorded":
                target.case = object()
            def pause(point, *_):
                events.append((mode, point))
                if fault == "reopen" and point == "passages-reopened":
                    raise observe.Refusal("RESERVATION_SEQUENCE")
            target.paused.side_effect = pause
            target.reply.side_effect = lambda: events.append((mode, "reply"))
            target.payload.return_value = "proof"
            target.prepared.side_effect = lambda: events.append("writer-prepared")
            target.begin.side_effect = lambda outcome: events.append(("writer", outcome))
            try:
                yield target
            finally:
                events.append(("exit", mode))

        def ledger(*args, **kwargs):
            events.append("ledger")
            return None

        with ExitStack() as patches:
            patches.enter_context(patch.object(publication, "Movement", return_value=nullcontext(movement)))
            for name, options in (
                ("prepared_original", {"return_value": (held, material, {}, "generation")}),
                ("choose_passages", {"return_value": (held, ("claim", "positions", "rows"))}),
                ("ReservationActor", {"side_effect": actor}), ("WriterActor", {"side_effect": actor}),
                ("ledger", {"side_effect": ledger}), ("unchanged_files", {}),
                ("materials_rows", {"return_value": material}), ("require_actor_inode", {}),
                ("reserved_owner", {"return_value": None}), ("verify_writer_result", {"return_value": (committed, material)}),
                ("settle_case", {}),
            ):
                patches.enter_context(patch.object(first, name, **options))
            patches.enter_context(patch.object(first, "watch_reopened_lock", side_effect=close_watch, create=True))
            patches.enter_context(patch.object(first, "require_guard_processes", create=True))
            if fault is None:
                first.guard_first(run, case, route, None)
            else:
                with self.assertRaises(observe.Refusal):
                    first.guard_first(run, case, route, None)
        return events, run.report

    def test_writer_prepares_after_verified_reopen_and_resumes_after_both_reservation_actors(self):
        for route, first_role in (("campaign", "reserve-recorded"), ("panta", "race-lose")):
            with self.subTest(route=route):
                events, report = self.exercise(route)
                self.assertEqual(events[0], ("enter", first_role))
                self.assertLess(events.index(("reserve-recorded", "passages-reopened")), events.index("reopen-close-read"))
                self.assertLess(events.index("reopen-close-read"), events.index("inventory-read"))
                self.assertLess(events.index("inventory-read"), events.index("ledger"))
                self.assertLess(events.index("ledger"), events.index("movement-drain"))
                self.assertLess(events.index("movement-drain"), events.index(("enter", "guard-first")))
                self.assertEqual(events.count("movement-drain"), 6)
                self.assertEqual(events.count("writer-prepared"), 1)
                self.assertLess(events.index("writer-prepared"), events.index(("race-lose", "reservation-refused")))
                self.assertLess(events.index(("race-lose", "reservation-refused")), events.index(("writer", "WRITER BLOCKED")))
                resume = events.index(("writer", "WRITER HELD store-begin"))
                self.assertLess(events.index(("exit", "reserve-recorded")), resume)
                self.assertLess(events.index(("exit", "race-lose")), resume)
                self.assertLess(resume, events.index(("exit", "guard-first")))
                self.assertEqual(report["reservationColdReads"], 2)

    def test_unverified_reopen_close_or_actor_context_never_starts_writer(self):
        for fault in ("reopen", "close", "substitution"):
            with self.subTest(fault=fault):
                events, report = self.exercise("panta", fault)
                self.assertNotIn(("enter", "guard-first"), events)
                self.assertEqual(report["reservationWriterGuardFirstBlocks"], 0)


    def test_exact_lock_close_watch_rejects_missing_extra_and_replaced_evidence(self):
        import first_reservation as first

        for fault in (None, "missing", "foreign-event", "replacement", "wrong-inode"):
            with self.subTest(fault=fault), tempfile.TemporaryDirectory() as directory:
                case = SimpleNamespace(root=Path(directory))
                lock = case.root / first.LOCK
                lock.parent.mkdir(parents=True)
                lock.write_bytes(b"fixture")
                lock.chmod(0o600)
                info = lock.lstat()
                expected = observe.Entry(False, info.st_dev, info.st_ino + (fault == "wrong-inode"),
                                         0o600, 1, info.st_size, "")
                watch = Mock()
                watch.add.return_value = 17
                event = (17, 0x10, 0, b"")
                watch.drain.return_value = ([] if fault == "missing" else
                                            [event, (17, 0x10, 0, b"other")] if fault == "foreign-event" else [event])

                def check():
                    with first.watch_reopened_lock(case, expected) as confirm:
                        if fault == "replacement":
                            lock.rename(lock.with_suffix(".before"))
                            lock.write_bytes(b"fixture")
                        confirm()

                with patch.object(publication, "Movement", return_value=nullcontext(watch)):
                    if fault is None:
                        check()
                    else:
                        with self.assertRaises(observe.Refusal):
                            check()
                if fault != "wrong-inode":
                    self.assertRegex(str(watch.add.call_args.args[0]), r"^/proc/self/fd/[0-9]+$")

class GuardFirstSequenceDiagnostics(unittest.TestCase):
    def writer_failure(self, lines, label, *, ordinal=2, route="campaign",
                       schema="linux-saved-cv-v9", teardown=False):
        from first_reservation import WriterActor, guard_sequence

        actor = object.__new__(WriterActor)
        actor.attest = lambda: None
        actor.reply = lambda: None
        report = {"schema": schema, "case": "FIRST_RESERVATION"}
        with patch.object(actor, "nonempty", side_effect=iter(lines)):
            with self.assertRaisesRegex(observe.Refusal, f"^{label}$"):
                with guard_sequence(report, route, ordinal):
                    if teardown:
                        try:
                            actor.begin("WRITER BLOCKED")
                        finally:
                            raise observe.Refusal("ORDINARY_RETIREMENT")
                    else:
                        actor.begin("WRITER BLOCKED")

    def test_actual_writer_markers_identify_the_first_failed_boundary_before_teardown(self):
        for lines, label in (
            (["unexpected"], "RESERVATION_SEQUENCE_WRITER_STORE_OPEN"),
            (["WRITER BEFORE store-open", "unexpected"], "RESERVATION_SEQUENCE_WRITER_STORE_BEGIN"),
            (["WRITER BEFORE store-open", "WRITER BEFORE store-begin", "unexpected"],
             "RESERVATION_SEQUENCE_WRITER_BLOCKED"),
        ):
            with self.subTest(label=label):
                self.writer_failure(lines, label, teardown=True)

    def test_panta_requires_actual_begin_and_preserves_marker_through_teardown(self):
        self.writer_failure(["WRITER BEFORE store-open", "WRITER BLOCKED"],
                            "RESERVATION_SEQUENCE_WRITER_STORE_BEGIN",
                            route="panta", ordinal=4, teardown=True)
        self.writer_failure(["WRITER BEFORE store-open", "WRITER BLOCKED"],
                            "RESERVATION_SEQUENCE", route="campaign", ordinal=4)

    def test_fixed_vocabulary_at_the_actual_actor_predicates(self):
        from first_reservation import ReservationActor, WriterActor, guard_sequence
        from receipt import GUARD_FIRST_SEQUENCE_REFUSALS

        def completing(actor):
            actor.finish()
        cases = (
            ("CHOICE_CONFIRMATION", "choose-passages", None, lambda actor: actor.materials("HELD"), ["unexpected"]),
            ("CHOICE_CORRECTION", "choose-passages", None, lambda actor: actor.paused("passages-corrected"), ["unexpected"]),
            ("CHOICE_COMPLETION", "choose-passages", None, completing, ["unexpected"]),
            ("WINNER_REOPEN", "reserve-recorded", None, lambda actor: actor.paused("passages-reopened"), ["unexpected"]),
            ("WINNER_PROPOSAL", "reserve-recorded", None,
             lambda actor: actor.payload("reservation-before-commit", "a" * 64), ["unexpected"]),
            ("WINNER_COMMITMENT", "reserve-recorded", None,
             lambda actor: actor.payload("reservation-after-commit", "a" * 64), ["unexpected"]),
            ("WINNER_REPLY", "reserve-recorded", None, lambda actor: actor.paused("reservation-confirmed"), ["unexpected"]),
            ("WINNER_COMPLETION", "reserve-recorded", None, completing, ["unexpected"]),
            ("COMPETITOR_REFUSAL", "race-lose", None, lambda actor: actor.paused("reservation-refused"), ["unexpected"]),
            ("COMPETITOR_COMPLETION", "race-lose", None, completing, ["unexpected"]),
            ("WRITER_READY", None, None, lambda actor: actor.accept("unexpected"), []),
            ("WRITER_COMPLETION", None, None, completing, ["unexpected"]),
            ("COLD_FIRST_READ", "cold", 1, lambda actor: actor.payload("reservation-cold", "a" * 64), ["unexpected"]),
            ("COLD_FIRST_COMPLETION", "cold", 1, completing, ["unexpected"]),
            ("COLD_SECOND_READ", "cold", 2, lambda actor: actor.paused("reservation-cold"), ["unexpected"]),
            ("COLD_SECOND_COMPLETION", "cold", 2, completing, ["unexpected"]),
        )
        store_open = "WRITER BEFORE store-open"
        store_begin = "WRITER BEFORE store-begin"
        for outcome, stages in (
            ("WRITER BLOCKED", (
                ("WRITER_STORE_OPEN", []), ("WRITER_STORE_BEGIN", [store_open]),
                ("WRITER_BLOCKED", [store_open, store_begin]),
            )),
            ("WRITER HELD store-begin", (
                ("WRITER_RESUME_STORE_OPEN", []), ("WRITER_RESUME_STORE_BEGIN", [store_open]),
                (None, [store_open, store_begin]),
            )),
        ):
            cases += tuple((edge, None, None, lambda actor, outcome=outcome: actor.begin(outcome),
                            [*lines, "unexpected"]) for edge, lines in stages)

        covered = set()
        for edge, mode, cold_ordinal, fail, lines in cases:
            label = "RESERVATION_SEQUENCE" if edge is None else f"RESERVATION_SEQUENCE_{edge}"
            with self.subTest(label=label):
                actor = object.__new__(WriterActor if mode is None else ReservationActor)
                actor.mode = mode
                actor._guard_sequence_read = cold_ordinal
                actor.reply = Mock()
                actor.attest = Mock()
                with patch.object(actor, "nonempty", side_effect=lines):
                    report = {"schema": "linux-saved-cv-v9", "case": "FIRST_RESERVATION"}
                    with self.assertRaises(observe.Refusal) as failure:
                        with guard_sequence(report, "campaign", 2):
                            fail(actor)
                    self.assertEqual(failure.exception.args, (label,))
            if edge is not None:
                covered.add(label)
        self.assertEqual(covered, GUARD_FIRST_SEQUENCE_REFUSALS)

    def test_wrong_ordinal_route_schema_and_no_line_failure_retain_original_refusal(self):
        for options in ({"ordinal": 1}, {"route": "panta"}, {"schema": "linux-confirmed-passages-v2"}):
            with self.subTest(options=options):
                self.writer_failure(["unexpected"], "RESERVATION_SEQUENCE", **options)
        self.writer_failure([observe.Refusal("RESERVATION_PROCESS_WRITER_CHECKPOINT_EOF")],
                            "RESERVATION_PROCESS_WRITER_CHECKPOINT_EOF")


if __name__ == '__main__':
    unittest.main()
