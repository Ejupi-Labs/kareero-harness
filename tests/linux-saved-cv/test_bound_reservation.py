"""Independent evidence and contention controls for a confirmed first reservation."""

from copy import deepcopy
import unittest

import first_reservation
import observe
from ordinary_publication_records import canonical


def identity(number):
    return f"00000000-0000-4000-8000-{number:012d}"


GENERATION = identity(1)
LOCK = {"file": [[41, 501], [41, 502]], "nonce": identity(2)}
OWNER = "c" * 64
REVIEW = {"operationId": identity(3), "reviewDigest": "d" * 64}
ORIGINAL = {"fileVersionId": identity(4), "contentDigest": "e" * 64, "review": REVIEW}
SIBLING = {**ORIGINAL, "fileVersionId": identity(5)}
POSITIONS = {"name": 2, "contact": [2], "essential": [2]}
MOMENT = 1800000000123


def digest(value):
    return observe.digest(canonical(value))


def claim(binding):
    provenance = {"kind": "fact", "id": identity(6), "revision": identity(7)}
    groups = [[{"kind": "opportunity"}, [["title", "Rail operator"]]],
              [provenance, [["body", "Checked 12 deliveries."]]]]
    compared = [{"style": style, "text": words, "source": source, "equivalent": False}
                for source, paragraphs in groups for style, words in paragraphs]
    return {"fileVersionId": binding["fileVersionId"],
            "bindingDigest": digest(["required-passages-binding-v1", binding]),
            "comparisonDigest": digest(["required-passages-content-v1", REVIEW, groups, compared]),
            "ownerDigest": OWNER}


CLAIMS = (claim(ORIGINAL), claim(SIBLING))


def passage_rows(*, change=None):
    rows = []
    for index, (saved, revision, predecessor) in enumerate(
            ((CLAIMS[1], 1, None), (CLAIMS[0], 1, None), (CLAIMS[0], 2, identity(12))), 1):
        operation = identity(10 + index)
        payload = {"generation": GENERATION, "ordinal": index,
                   "previousDigest": rows[-1][-1] if rows else None, "lock": LOCK, "claim": saved,
                   "confirmation": {"operation": operation, "predecessor": predecessor,
                                    "revision": revision, "positions": POSITIONS, "confirmedAtMs": MOMENT}}
        if change:
            payload = change(index, deepcopy(payload))
        rows.append((index, operation, saved["fileVersionId"], canonical(payload).decode(), digest(payload)))
    return tuple(rows)


def expected_commitment(operation=identity(13), revision=2, *, milliseconds=MOMENT,
                        native_time="2027-01-15T08:00:00.123Z"):
    occurrence = {"Occurrences": {"start": 1, "end": 2}}
    evidence = {"claim": CLAIMS[0], "page_binding_digest": digest(ORIGINAL), "generation": GENERATION,
                "operation": operation, "revision": revision, "confirmed_at_ms": milliseconds,
                "roles": {"review": REVIEW, "authority": {"ExplicitConfirmation": {
                    "name": OWNER, "time": native_time}},
                    "roles": [{"role": role, "span": occurrence} for role in (
                        "ApprovedName", "ApprovedContact", {"EssentialSection": "saved-passage-2"})]}}
    return {"operation": operation, "revision": revision,
            "evidence_digest": digest(["inspection-passage-commitment-v1", evidence])}


def update_at(ordinal, field, value, *, member=None):
    def change(index, payload):
        if index == ordinal:
            (payload if member is None else payload[member])[field] = value
        return payload
    return change


class BoundLedgerControls(unittest.TestCase):
    def decode(self, rows, *, prior=(), head=None):
        from bound_reservation import verify_passages

        return verify_passages(
            head if head is not None else [(1, GENERATION, len(rows), rows[-1][-1])],
            rows, GENERATION, ORIGINAL, CLAIMS, LOCK, POSITIONS, prior=prior,
        )

    def test_exact_linked_confirmations_reconstruct_ordered_evidence_without_reusing_a_peer(self):
        rows = passage_rows()
        self.assertEqual(self.decode(rows, prior=rows[:2]), expected_commitment())
        self.assertEqual(self.decode(rows)["operation"], rows[-1][1])
        self.assertNotEqual(self.decode(rows)["evidence_digest"], rows[-1][-1])

    def test_coherently_rehashed_substitutions_do_not_become_verified_originals(self):
        original = passage_rows()
        for change in (
                update_at(1, "claim", CLAIMS[0]),
                update_at(3, "claim", CLAIMS[1]),
                update_at(3, "claim", {**CLAIMS[0], "ownerDigest": "0" * 64}),
                update_at(3, "claim", {**CLAIMS[0], "comparisonDigest": "0" * 64}),
                update_at(3, "generation", identity(123)),
                update_at(3, "lock", {**LOCK, "nonce": identity(90)}),
                update_at(3, "positions", {**POSITIONS, "name": 1}, member="confirmation"),
                update_at(3, "confirmedAtMs", True, member="confirmation"),
                update_at(3, "predecessor", identity(11), member="confirmation"),
                update_at(3, "revision", 3, member="confirmation"),
                update_at(3, "ordinal", 2),
                update_at(3, "previousDigest", original[0][-1]),
                update_at(3, "unknown", True)):
            with self.subTest(change=change), self.assertRaises(observe.Refusal):
                self.decode(passage_rows(change=change))
        for rows, head, prior in (
                (original[1:], None, ()),
                ((original[1], original[0], original[2]), None, ()),
                (original, [(1, GENERATION, 3, original[1][-1])], ()),
                (passage_rows(change=update_at(1, "confirmedAtMs", MOMENT + 1, member="confirmation")),
                 None, original[:2])):
            with self.assertRaises(observe.Refusal):
                self.decode(rows, head=head, prior=prior)

    def test_canonical_bound_winner_and_proof_cannot_be_adopted_by_legacy_reader(self):
        from bound_reservation import verify_winner

        operation, attempt = "campaign-confirmed-first", "campaign-confirmed-attempt"
        configuration = "a" * 64
        commitment = expected_commitment()
        reservation = {"request": {"operationId": operation, "binding": ORIGINAL, "intent": {"action": "start"}},
                       "attempt_id": attempt, "requested_configuration": configuration,
                       "store_witness": identity(9), "first_snapshot": True, "lock": LOCK,
                       "passage_commitment": commitment}

        def row(value, *, phase=0, generation=GENERATION, legacy=None):
            payload = {"generation": generation, "reservation": value, "legacy": legacy}
            return (1, operation, ORIGINAL["fileVersionId"], attempt, canonical(payload).decode(),
                    digest(payload), phase)

        proofs = (digest(reservation),) * 3

        def verify(rows, *, observations=proofs, head=None):
            return verify_winner(
                [(1, GENERATION, 1, operation)] if head is None else head, rows,
                generation=GENERATION, binding=ORIGINAL, lock=LOCK, operation=operation,
                attempt=attempt, configuration=configuration, commitment=commitment, proofs=observations,
            )

        self.assertEqual(verify((row(reservation),)), reservation)
        for changed in (
                {key: value for key, value in reservation.items() if key != "passage_commitment"},
                {**reservation, "passage_commitment": None},
                {**reservation, "passage_commitment": {**commitment, "operation": identity(12)}},
                {**reservation, "passage_commitment": {**commitment, "evidence_digest": "0" * 64}},
                {**reservation, "requested_configuration": "0" * 64},
                {**reservation, "store_witness": LOCK["nonce"]},
                {**reservation, "first_snapshot": 1},
                {**reservation, "request": {**reservation["request"], "binding": SIBLING}}):
            with self.assertRaises(observe.Refusal):
                verify((row(changed),), observations=(digest(changed),) * 3)
        for changed in (row(reservation, phase=1), row(reservation, generation=identity(95)),
                        row(reservation, legacy={}), (*row(reservation)[:5], "0" * 64, 0)):
            with self.assertRaises(observe.Refusal):
                verify((changed,))
        for observations in (proofs[:2], (*proofs[:2], "0" * 64), (*proofs, proofs[0])):
            with self.assertRaises(observe.Refusal):
                verify((row(reservation),), observations=observations)
        with self.assertRaises(observe.Refusal):
            verify((row(reservation), row(reservation)))
        with self.assertRaises(observe.Refusal):
            verify((row(reservation),), head=[(1, GENERATION, 1, "another-start")])
        legacy = {key: value for key, value in reservation.items() if key != "passage_commitment"}
        legacy.update(request={**legacy["request"], "operationId": first_reservation.OPERATION},
                      attempt_id=first_reservation.ATTEMPT,
                      requested_configuration=first_reservation.CONFIGURATION)

        def legacy_row(value):
            payload = {"generation": GENERATION, "reservation": value, "legacy": None}
            return (1, first_reservation.OPERATION, ORIGINAL["fileVersionId"], first_reservation.ATTEMPT,
                    canonical(payload).decode(), digest(payload), 0)

        self.assertEqual(first_reservation.verify_row(
            legacy_row(legacy), GENERATION, ORIGINAL, LOCK["file"], LOCK["nonce"], digest(legacy),
        ), legacy)
        crossed_legacy = {**legacy, "passage_commitment": commitment}
        with self.assertRaises(observe.Refusal):
            first_reservation.verify_row(legacy_row(crossed_legacy), GENERATION, ORIGINAL,
                                         LOCK["file"], LOCK["nonce"], digest(crossed_legacy))

    def test_only_three_confirmations_enter_materials_before_the_two_earlier_choices_refuse(self):
        from bound_reservation import actor_type, confirmations_ready, prior_choices_refused

        latest = digest(ORIGINAL)
        begin = "RESERVATION MATERIALS BEGIN"
        held = "RESERVATION MATERIALS HELD"
        saves = [begin, held] * 3
        checkpoints = ["INSPECTION confirmations-ready -", "INSPECTION stale-refused -",
                       "INSPECTION sibling-refused -", "INSPECTION current " + latest]

        def play(tokens):
            # Exercise the same marker decoder as the live actor. No filesystem,
            # transaction, or actor credit is produced by a script of strings.
            stream = iter(tokens)
            Actor = actor_type()
            actor = Actor.__new__(Actor)
            actor.point = "ready"
            audit = []
            actor.nonempty = lambda: next(stream, "")
            actor.attest = lambda: audit.append("attest")
            actor.reply = lambda *, phase: audit.append("release " + actor.point)
            confirmations_ready(actor)
            audit.append("snapshot " + actor.point)
            prior_choices_refused(actor, latest, lambda: audit.append("verify " + actor.point))
            self.assertIsNone(next(stream, None))
            return audit

        self.assertEqual(play(saves + checkpoints), [
            "release ready", "attest", "snapshot confirmations-ready",
            "release confirmations-ready", "attest", "verify stale-refused",
            "release stale-refused", "attest", "verify sibling-refused",
            "release sibling-refused", "attest", "verify current",
        ])
        for bad in (saves[:-2] + checkpoints, saves + [begin, held] + checkpoints,
                    saves + ["RESERVATION MATERIALS REFUSED"] + checkpoints,
                    saves + checkpoints[1:], saves + checkpoints[:-1],
                    saves + checkpoints[:1] + checkpoints[2:3] + checkpoints[1:2] + checkpoints[3:],
                    saves + checkpoints[:2] + checkpoints[1:],
                    saves + checkpoints[:-1] + ["INSPECTION current " + digest(SIBLING)]):
            with self.subTest(sequence=bad), self.assertRaises(observe.Refusal):
                play(bad)
        for offset in (1, 2, 3):
            for unexpected in (begin, held, "RESERVATION MATERIALS REFUSED"):
                with self.subTest(offset=offset, unexpected=unexpected), self.assertRaises(observe.Refusal):
                    play(saves + checkpoints[:offset] + [unexpected] + checkpoints[offset:])

    def test_writer_and_inspection_first_require_real_exclusion_and_ordered_release(self):
        from bound_reservation import verify_contention

        producer, contender, writer = (602, 6093), (603, 6094), (604, 6095)
        proven = ("campaign-confirmed-first", "campaign-confirmed-attempt")
        competing = ("campaign-other-first", "campaign-other-attempt")
        actors = {"producer": producer, "contender": contender, "writer": writer}
        configuration = "a" * 64

        def current(intent, binding=ORIGINAL, config=configuration):
            return digest(["bound-current-request-v1", *intent, config, binding])

        producer_digest = current(proven)
        contender_digest = current(competing)

        def event(step, process, **proof):
            return {"step": step, "process": process, **proof}

        retained = {"parents": (producer, producer), "child": producer,
                    "materials": producer, "custody": producer, "nonce": LOCK["nonce"], "journal": True}
        committed = {**retained, "custody": None, "journal": False}
        first = (
            event("current", producer, requestDigest=producer_digest),
            event("current", contender, requestDigest=contender_digest),
            event("before-commit", producer, **retained),
            event("competing-refused", contender),
            event("writer-blocked", writer, holder=producer),
            event("after-commit", producer, **committed),
            event("before-reply", producer, **dict.fromkeys(("child", "materials", "custody")), journal=False),
            event("writer-appended", writer, additions=1),
        )
        busy = (
            event("current", producer, requestDigest=producer_digest),
            event("writer-held", writer, materials=writer),
            event("materials-begin", producer),
            event("materials-refused", producer, materials=writer, reservations=0),
            event("writer-appended", writer, additions=1),
        )

        def verify(order, events, *, inventory=actors):
            return verify_contention(order, inventory, tuple(
                {**value, "observed_ns": index + 10} for index, value in enumerate(events)
            ), route="campaign", binding=ORIGINAL, configuration=configuration,
                                     lock_nonce=LOCK["nonce"], deadline_ns=30)

        self.assertIsNone(verify("inspection-first", first))
        self.assertIsNone(verify("writer-first", busy, inventory={"producer": producer, "writer": writer}))
        for index, changes in (
                (0, {"requestDigest": contender_digest}),
                (0, {"requestDigest": current(proven, SIBLING)}),
                (0, {"requestDigest": current(proven, config="b" * 64)}),
                (1, {"requestDigest": producer_digest}),
                (1, {"requestDigest": current((competing[0], proven[1]))}),
                (1, {"requestDigest": current((proven[0], competing[1]))}),
                (1, {"process": producer}),
                (2, {"child": contender}), (2, {"materials": writer}), (2, {"custody": None}),
                (2, {"parents": (producer, contender)}), (2, {"journal": False}),
                (2, {"nonce": identity(99)}), (3, {"process": (603, 6600)}),
                (4, {"holder": None}), (5, {"child": None}), (5, {"journal": True}),
                (6, {"materials": producer}), (7, {"additions": 2})):
            changed = list(first)
            changed[index] = {**changed[index], **changes}
            with self.subTest(index=index, changes=changes), self.assertRaises(observe.Refusal):
                verify("inspection-first", changed)
        for events in (first[1:], first[:3] + first[4:], first[:5] + (first[6], first[5]) + first[7:],
                       first + (first[-1],)):
            with self.assertRaises(observe.Refusal):
                verify("inspection-first", events)
        with self.assertRaises(observe.Refusal):
            verify("inspection-first", first, inventory={**actors, "unowned": (605, 6096)})
        with self.assertRaises(observe.Refusal):
            verify_contention("inspection-first", actors, tuple(
                {**value, "observed_ns": index + 24} for index, value in enumerate(first)
            ), route="campaign", binding=ORIGINAL, configuration=configuration,
                                     lock_nonce=LOCK["nonce"], deadline_ns=30)
        for changed in ({**busy[3], "materials": producer}, {**busy[3], "reservations": 1},
                        {**busy[3], "step": "after-commit"}):
            with self.assertRaises(observe.Refusal):
                verify("writer-first", busy[:3] + (changed,) + busy[4:],
                       inventory={"producer": producer, "writer": writer})
        with self.assertRaises(observe.Refusal):
            verify("writer-first", ({**busy[0], "requestDigest": contender_digest}, *busy[1:]),
                   inventory={"producer": producer, "writer": writer})

    def test_interruption_requires_the_attested_panta_group_at_the_checked_pre_reply_pause(self):
        from bound_reservation import verify_producer_exit

        producer = (622, 6151)
        pause = {"step": "before-reply", "process": producer, "released": True, "bindingDigest": digest(ORIGINAL)}
        exit_observation = {"process": producer, "group": producer[0], "status": -9,
                            "retired": True, "answer": None, "producerRecovery": False}
        self.assertIsNone(verify_producer_exit("panta", producer, pause, exit_observation))
        answer = {"step": "answered", "process": producer, "bindingDigest": digest(ORIGINAL)}
        campaign = {**exit_observation, "status": 0, "answer": answer, "producerRecovery": True}
        self.assertIsNone(verify_producer_exit("campaign", producer, pause, campaign))
        for changed in (
                {"answer": None}, {"answer": {**answer, "process": (622, 6111)}},
                {"answer": {**answer, "bindingDigest": digest(SIBLING)}}, {"producerRecovery": False}):
            with self.assertRaises(observe.Refusal):
                verify_producer_exit("campaign", producer, pause, {**campaign, **changed})
        for changed in (
                {"process": (622, 6211)}, {"group": 623}, {"status": 0}, {"status": -15},
                {"retired": False}, {"answer": answer}, {"producerRecovery": True}):
            with self.assertRaises(observe.Refusal):
                verify_producer_exit("panta", producer, pause, {**exit_observation, **changed})
        for changed in ({"step": "after-commit"}, {"released": False}, {"process": (625, 6151)}):
            with self.assertRaises(observe.Refusal):
                verify_producer_exit("panta", producer, {**pause, **changed}, exit_observation)
        with self.assertRaises(observe.Refusal):
            verify_producer_exit("campaign", producer, pause, exit_observation)

class PublicationOwnershipTests(unittest.TestCase):
    def test_only_the_two_pre_fence_observations_require_the_publisher_reservation(self):
        from pathlib import Path
        from types import SimpleNamespace
        from unittest.mock import patch

        from bound_reservation import require_publication_ledger

        case = SimpleNamespace(root=Path("original"))
        actor = SimpleNamespace(process=SimpleNamespace(pid=13))
        entry = object()
        snapshot = {first_reservation.LEDGER: entry}
        path = case.root / first_reservation.LEDGER
        for stage in ("publication-held", "publication-refused"):
            with self.subTest(stage=stage), patch.object(first_reservation, "require_actor_inode") as held:
                require_publication_ledger(actor, case, snapshot, stage)
                held.assert_called_once_with(actor, case, first_reservation.LEDGER, entry)
                held.side_effect = observe.Refusal("RESERVATION_LOCK")
                with self.assertRaises(observe.Refusal):
                    require_publication_ledger(actor, case, snapshot, stage)
        for stage in ("publication-fenced", "publication-witnessed", "publication-claimed", "publication-completed"):
            with self.subTest(stage=stage), patch.object(first_reservation, "reserved_owner", return_value=None) as owner:
                require_publication_ledger(actor, case, snapshot, stage)
                owner.assert_called_once_with(path, entry)
                for owner.return_value in (13, 14):
                    with self.assertRaises(observe.Refusal):
                        require_publication_ledger(actor, case, snapshot, stage)
        for stage in ("publication-held", "publication-refused", "publication-completed", "unknown"):
            with self.subTest(stage=stage), self.assertRaises(observe.Refusal):
                require_publication_ledger(actor, case, {**snapshot, first_reservation.JOURNAL: object()}, stage)
        with self.assertRaises(observe.Refusal):
            require_publication_ledger(actor, case, snapshot, "unknown")


class InsideStaleComparisonControls(unittest.TestCase):
    def pair(self, rows):
        from bound_reservation import verify_passages

        return verify_passages([(1, GENERATION, 3, rows[-1][-1])], rows, GENERATION,
                               ORIGINAL, CLAIMS, LOCK, POSITIONS, ordered_original=True)

    def test_exact_older_original_and_newest_original_are_recomputed_independently(self):
        rows = passage_rows(change=update_at(2, "confirmedAtMs", MOMENT - 1, member="confirmation"))
        earlier = expected_commitment(identity(12), 1, milliseconds=MOMENT - 1,
                                      native_time="2027-01-15T08:00:00.122Z")
        self.assertEqual(self.pair(rows), (earlier, expected_commitment()))
        for ordinal, field, value in ((3, "predecessor", identity(11)), (2, "positions", {**POSITIONS, "name": 3})):
            with self.subTest(field=field), self.assertRaises(observe.Refusal):
                self.pair(passage_rows(change=update_at(ordinal, field, value, member="confirmation")))

    def test_one_exact_paused_mismatch_and_verified_release_are_required_before_current(self):
        from unittest.mock import Mock, call

        from bound_reservation import observe_stale_refusal

        old = expected_commitment(identity(12), 1)
        latest = expected_commitment()
        configuration = "b" * 64
        binding_digest = digest(ORIGINAL)
        for route in ("campaign", "panta"):
            request = digest(["bound-current-request-v1", route + "-stale-first",
                              route + "-stale-attempt", configuration, ORIGINAL])
            expected = digest(["bound-stale-comparison-v1", request, LOCK, old, latest])
            for refusal in (None, "materials", "payload", "held-inventory", "held-locks", "held-rows",
                            "release-marker", "release-locks", "release-rows"):
                with self.subTest(route=route, refusal=refusal):
                    sequence = Mock()
                    actor, held, released = sequence.actor, sequence.held, sequence.released
                    actor.marker.side_effect = (
                        [observe.Refusal("private unexpected payload")] if refusal == "payload" else None
                    )
                    actor.paused.side_effect = (
                        [None, observe.Refusal("missing checked release")] if refusal == "release-marker" else None
                    )
                    if refusal == "materials":
                        actor.materials.side_effect = observe.Refusal("no hold")
                    if refusal in ("held-inventory", "held-locks", "held-rows"):
                        held.side_effect = observe.Refusal("failed hold verification")
                    if refusal in ("release-locks", "release-rows"):
                        released.side_effect = observe.Refusal("failed release verification")

                    def observe_mismatch():
                        observe_stale_refusal(actor, binding_digest, request, LOCK, old, latest,
                                              verify_held=held, verify_released=released)

                    if refusal is None:
                        observe_mismatch()
                        self.assertEqual(sequence.mock_calls, [
                            call.actor.reply(), call.actor.materials("HELD"),
                            call.actor.marker(f"RESERVATION STALE {expected}"),
                            call.actor.paused("stale-comparison-held", binding_digest), call.held(),
                            call.actor.reply(), call.actor.paused("stale-comparison-released", binding_digest),
                            call.released(),
                        ])
                    else:
                        with self.assertRaises(observe.Refusal):
                            observe_mismatch()
                        if not refusal.startswith("release-"):
                            released.assert_not_called()
                        self.assertLessEqual(actor.reply.call_count, 2)

    def test_inside_control_occurs_once_after_both_outer_refusals_before_current(self):
        from unittest.mock import Mock, call

        from bound_reservation import prior_choices_refused

        sequence = Mock()
        current = "a" * 64
        prior_choices_refused(sequence.actor, current, sequence.unchanged, inside=sequence.inside)
        self.assertEqual(sequence.mock_calls, [
            call.actor.reply(phase="stale-choice"), call.actor.paused("stale-refused", None), call.unchanged(),
            call.actor.reply(phase="sibling-choice"), call.actor.paused("sibling-refused", None), call.unchanged(),
            call.inside(),
            call.actor.reply(phase="current-request"), call.actor.paused("current", current), call.unchanged(),
        ])

    def test_stale_hold_and_release_verify_both_native_guards_and_never_adopt_a_journal(self):
        from unittest.mock import Mock, call, patch

        import interrupted_reservation
        import ordinary_publication
        from bound_reservation import verify_stale_hold, verify_stale_release

        inventory = {leaf: object() for leaf in (
            ordinary_publication.CONFIG, ordinary_publication.DATA, first_reservation.LOCK,
            first_reservation.ORIGINAL, first_reservation.LEDGER,
        )}
        case, producer = Mock(), Mock()
        case.snapshot.return_value = inventory
        with (patch.object(first_reservation, "require_actor_inode") as owns,
              patch.object(interrupted_reservation, "verify_released") as released,
              patch("bound_reservation.require_parent_release") as parents,
              patch("bound_reservation.require_stale_released_descriptors") as descriptors):
            verify_stale_hold(case, producer, inventory)
            case.unchanged.assert_called_once_with(inventory)
            self.assertCountEqual(owns.call_args_list, [
                call(producer, case, ordinary_publication.CONFIG, inventory[ordinary_publication.CONFIG],
                     flock=True, access="READ"),
                call(producer, case, ordinary_publication.DATA, inventory[ordinary_publication.DATA],
                     flock=True, access="READ"),
                call(producer, case, first_reservation.LOCK, inventory[first_reservation.LOCK], flock=True),
                call(producer, case, first_reservation.ORIGINAL, inventory[first_reservation.ORIGINAL]),
                call(producer, case, first_reservation.LEDGER, inventory[first_reservation.LEDGER]),
            ])
            verify_stale_release(case, producer, inventory)
            released.assert_called_once_with(case, inventory)
            parents.assert_called_once_with(case, inventory, producer)
            descriptors.assert_called_once_with(case, inventory, producer)
            self.assertGreaterEqual(case.unchanged.call_count, 2)
            for journal in (first_reservation.JOURNAL, first_reservation.ORIGINAL + "-journal"):
                with self.subTest(journal=journal):
                    owned_with_journal = {**inventory, journal: object()}
                    with self.assertRaises(observe.Refusal):
                        verify_stale_hold(case, producer, owned_with_journal)
                    with self.assertRaises(observe.Refusal):
                        verify_stale_release(case, producer, owned_with_journal)


class BoundProcessDeadlineControls(unittest.TestCase):
    def test_recorded_v2_actors_construct_without_borrowing_a_reservation_deadline_role(self):
        from pathlib import Path
        from types import SimpleNamespace
        from unittest.mock import patch

        import bound_reservation as bound
        import ordinary_publication as publication

        run = SimpleNamespace(args=SimpleNamespace(home=Path("/synthetic")))
        case = SimpleNamespace(root=Path("/synthetic/case"))
        for route in ("campaign", "panta"):
            for mode in ("bound-publication", "bound-publication-contender", "bound-cold-recorded"):
                with self.subTest(route=route, mode=mode):
                    actor = bound.actor_type()(run, case, route, mode)
                    self.assertEqual(actor.environment["KAREERO_INSPECTION_RESERVATION_CASE"], mode)
                    self.assertEqual(actor.environment["KAREERO_BOUND_JOURNEY"], route)
                    self.assertIsNone(actor.bound_role)
                    actor.deadline = 30
                    with (patch.object(publication.time, "monotonic", return_value=30),
                          self.assertRaises(observe.Refusal) as failure):
                        actor.read_more()
                    self.assertNotIsInstance(failure.exception, bound.BoundActorDeadline)

    def test_only_bound_actor_read_expiry_identifies_the_actual_role(self):
        from pathlib import Path
        from types import SimpleNamespace
        from unittest.mock import MagicMock, patch

        import bound_reservation as bound
        import ordinary_publication as publication

        run = SimpleNamespace(args=SimpleNamespace(home=Path("/synthetic")))
        case = SimpleNamespace(root=Path("/synthetic/case"))
        actor = bound.actor_type()
        actors = [
            (actor(run, case, route, mode), role)
            for route in ("campaign", "panta")
            for mode, role in (
                ("bound-writer-first", "producer"), ("bound-inspection-first", "producer"),
                ("bound-contender", "competitor"), ("bound-cold-empty", "cold-reader"),
                ("bound-cold-reserved", "cold-reader"),
            )
        ]
        actors.extend((bound.writer_actor_type()(run, case, order), "writer")
                      for order in ("baseline", "writer-first", "guard-first"))
        actors.append((first_reservation.WriterActor(run, case, "baseline"), None))
        actors.append((publication.Actor(run, case, "normal", ()), None))
        for process, role in actors:
            process.process = SimpleNamespace(stdout=object())
            process.deadline = 30
            for boundary in ("pre-read", "selector"):
                with self.subTest(role=role, boundary=boundary):
                    selector = MagicMock()
                    now = 30 if boundary == "pre-read" else 29

                    def select(*, timeout):
                        nonlocal now
                        now = 30
                        return []

                    selector.__enter__.return_value.select.side_effect = select
                    with (patch.object(publication.time, "monotonic", side_effect=lambda: now),
                          patch.object(publication.selectors, "DefaultSelector", return_value=selector) as opened):
                        if role is None:
                            with self.assertRaises(observe.Refusal) as failure:
                                process.read_more()
                            self.assertNotIsInstance(failure.exception, bound.BoundActorDeadline)
                        else:
                            with self.assertRaises(bound.BoundActorDeadline) as failure:
                                process.read_more()
                            self.assertEqual(failure.exception.role, role)
                    self.assertEqual(opened.call_count, int(boundary == "selector"))
            process.eof = True
            with self.assertRaises(observe.Refusal) as failure:
                process.read_more()
            self.assertNotIsInstance(failure.exception, bound.BoundActorDeadline)

    def test_bound_reader_ready_to_read_does_not_eagerly_raise_a_deadline(self):
        from pathlib import Path
        from types import SimpleNamespace
        from unittest.mock import MagicMock, patch

        import bound_reservation as bound
        import ordinary_publication as publication

        run = SimpleNamespace(args=SimpleNamespace(home=Path("/synthetic")))
        case = SimpleNamespace(root=Path("/synthetic/case"))
        actor = bound.actor_type()(run, case, "campaign", "bound-cold-empty")
        actor.process = MagicMock()
        actor.deadline = 30
        selector = MagicMock()
        selector.__enter__.return_value.select.return_value = [object()]
        with (patch.object(publication.time, "monotonic", return_value=29),
              patch.object(publication.selectors, "DefaultSelector", return_value=selector),
              patch.object(publication.os, "read", return_value=b"unexpected actor message\n")):
            self.assertEqual(actor.line(), "unexpected actor message")
        with self.assertRaises(observe.Refusal) as failure:
            actor.accept("unexpected actor message")
        self.assertNotIsInstance(failure.exception, bound.BoundActorDeadline)

    def test_recorded_draft_writers_enforce_the_original_allowance_at_all_io_boundaries(self):
        import ast
        import inspect
        from pathlib import Path
        from types import SimpleNamespace
        from unittest.mock import MagicMock, patch

        import bound_reservation as bound
        import ordinary_publication as publication

        # Use the constructor at the actual recorded-case call site without
        # bypassing that selection or scripting a successful publication.
        function = ast.parse(inspect.getsource(bound.run_recorded_case)).body[0]
        assignment, = [
            node for node in ast.walk(function) if isinstance(node, ast.Assign)
            and any(isinstance(target, ast.Name) and target.id == "writer" for target in node.targets)
        ]
        constructor = compile(ast.Expression(assignment.value), "<recorded draft writer>", "eval")
        run = SimpleNamespace(args=SimpleNamespace(home=Path("/synthetic")))
        for route in ("campaign", "panta"):
            for revision in ("same-content", "different-content"):
                for boundary in ("command-after-poll", "buffered-read", "retirement"):
                    with self.subTest(route=route, revision=revision, boundary=boundary):
                        case = SimpleNamespace(root=run.args.home / route)
                        writer = eval(constructor, {
                            "first": first_reservation, "writer_actor_type": bound.writer_actor_type,
                            "run": run, "case": case,
                        })
                        writer.environment["KAREERO_INSPECTION_WRITER_CASE"] = "draft-save"
                        writer.launched_at, writer.deadline = 10, 130
                        writer.process = MagicMock(pid=41)
                        writer.process.returncode = 0
                        writer.buffer = bytearray(b"WRITER PREPARED\n")
                        now = 130 if boundary == "buffered-read" else 129

                        def poll():
                            nonlocal now
                            now = 130
                            return None

                        def wait(*, timeout):
                            nonlocal now
                            self.assertEqual(timeout, 1)
                            now = 130
                            return 0

                        writer.process.poll.side_effect = poll
                        writer.process.wait.side_effect = wait
                        action, cutoff = {
                            "command-after-poll": (writer.reply, "command"),
                            "buffered-read": (writer.line, "read"),
                            "retirement": (writer.retire, "wait"),
                        }[boundary]
                        with (patch.object(publication.time, "monotonic", side_effect=lambda: now),
                              patch.object(publication.observe, "exited", return_value=True) as exited,
                              self.assertRaises(bound.BoundActorDeadline) as failure):
                            action()
                        self.assertEqual((failure.exception.role, failure.exception.cutoff), ("writer", cutoff))
                        self.assertEqual(writer.deadline, writer.launched_at + 120)
                        writer.process.stdin.write.assert_not_called()
                        self.assertEqual(writer.buffer, b"WRITER PREPARED\n")
                        exited.assert_not_called()

    def bound_producer(self, route="campaign"):
        from pathlib import Path
        from types import SimpleNamespace
        from unittest.mock import MagicMock

        import bound_reservation as bound

        run = SimpleNamespace(args=SimpleNamespace(home=Path("/synthetic")))
        case = SimpleNamespace(root=Path("/synthetic/case"))
        producer = bound.actor_type()(run, case, route, "bound-inspection-first")
        producer.process = MagicMock(pid=41)
        producer.process.poll.return_value = None
        producer.process.stdin.write.return_value = len(b"continue\n")
        producer.deadline = 130
        return producer

    def assert_cutoff(self, phase, cutoff, action, *, route="campaign"):
        import bound_reservation as bound
        from bound_receipt import deadline_refusal, STEPS

        with self.assertRaises(bound.BoundActorDeadline) as raised:
            action()
        error = raised.exception
        preceding = 3 if route == "campaign" else 4
        self.assertEqual(error.role, "producer")
        self.assertEqual(deadline_refusal(error.role, STEPS[:preceding],
                                         route=error.route, phase=error.phase, cutoff=error.cutoff),
                         f"bound-actor-deadline-producer-{route}-{phase}-{cutoff}")

    def test_bound_launch_readiness_includes_the_original_launch_to_attestation_allowance(self):
        from unittest.mock import patch

        import ordinary_publication as publication

        for finished_at in (129.999, 130):
            with self.subTest(finished_at=finished_at):
                producer = self.bound_producer()
                producer.run.args.executable = "/synthetic/image"
                producer.run.image = object()
                now = 10

                def attest(*, fresh):
                    nonlocal now
                    self.assertTrue(fresh)
                    now = finished_at

                process = producer.process
                process.wait.return_value = 0
                producer.buffer = bytearray(b"running 1 test\nINSPECTION ready -\n")
                with (patch.object(producer.run, "principal", create=True),
                      patch.object(producer.case, "locations_current", create=True),
                      patch.object(publication.subprocess, "Popen", return_value=process),
                      patch.object(publication.os, "set_blocking"),
                      patch.object(publication.time, "monotonic", side_effect=lambda: now),
                      patch.object(publication.observe, "exited", return_value=True),
                      patch.object(publication.os, "killpg"),
                      patch.object(publication.Actor, "attest", side_effect=attest)):
                    if finished_at < 130:
                        self.assertIs(producer.__enter__(), producer)
                        process.wait.assert_not_called()
                    else:
                        self.assert_cutoff("readiness", "verify", producer.__enter__)
                        process.wait.assert_called_once_with(timeout=5)
                self.assertEqual(producer.deadline, 130)

    def test_bound_producer_rejects_late_buffered_lines_and_preserves_known_invalid_output(self):
        from unittest.mock import patch

        import ordinary_publication as publication

        producer = self.bound_producer()
        producer.buffer = bytearray(b"INSPECTION ready -\nsecond\n")
        with patch.object(publication.time, "monotonic", return_value=129.999):
            self.assertEqual(producer.line(), "INSPECTION ready -")
        with patch.object(publication.time, "monotonic", return_value=130):
            self.assert_cutoff("readiness", "read", producer.line)
        self.assertEqual(producer.buffer, b"second\n")

        producer.buffer = bytearray(b"\xff\n")
        with patch.object(publication.time, "monotonic", return_value=129.999):
            with self.assertRaisesRegex(observe.Refusal, "^ORDINARY_ACTOR$"):
                producer.line()

    def test_bound_producer_checks_before_consuming_post_selector_output_and_after_read(self):
        from unittest.mock import MagicMock, patch

        import ordinary_publication as publication

        for boundary in ("missing-response", "ready-at-cutoff", "read-at-cutoff", "before-cutoff"):
            with self.subTest(boundary=boundary):
                producer = self.bound_producer()
                now = 129.5
                selector = MagicMock()

                def select(*, timeout):
                    nonlocal now
                    self.assertEqual(timeout, 0.5)
                    if boundary in ("missing-response", "ready-at-cutoff"):
                        now = 130
                    return [] if boundary == "missing-response" else [object()]

                def read(*args):
                    nonlocal now
                    now = 130 if boundary == "read-at-cutoff" else 129.999
                    return b"INSPECTION ready -\n"

                selector.__enter__.return_value.select.side_effect = select
                with (patch.object(publication.time, "monotonic", side_effect=lambda: now),
                      patch.object(publication.selectors, "DefaultSelector", return_value=selector),
                      patch.object(publication.os, "read", side_effect=read) as os_read):
                    if boundary == "before-cutoff":
                        self.assertEqual(producer.line(), "INSPECTION ready -")
                    else:
                        self.assert_cutoff("readiness", "read", producer.line)
                    self.assertEqual(os_read.call_count, int(boundary in ("read-at-cutoff", "before-cutoff")))

    def test_bound_producer_commit_is_pending_only_after_the_command_flush_succeeds(self):
        from unittest.mock import patch

        import ordinary_publication as publication

        for boundary in ("entry", "poll", "write", "flush", "pending"):
            with self.subTest(boundary=boundary):
                producer = self.bound_producer()
                now = 130 if boundary == "entry" else 129.999

                def cross_at(stage, result):
                    def action(*args):
                        nonlocal now
                        if stage == boundary:
                            now = 130
                        return result
                    return action

                process = producer.process
                process.poll.side_effect = cross_at("poll", None)
                process.stdin.write.side_effect = cross_at("write", len(b"continue\n"))
                process.stdin.flush.side_effect = cross_at("flush", None)
                with patch.object(publication.time, "monotonic", side_effect=lambda: now):
                    if boundary == "pending":
                        producer.reply(phase="commit")
                        now = 130
                        self.assert_cutoff("commit", "read", producer.line)
                    else:
                        self.assert_cutoff("commit", "command", lambda: producer.reply(phase="commit"))
                self.assertEqual(process.stdin.write.call_count, int(boundary in ("write", "flush", "pending")))
                self.assertEqual(process.stdin.flush.call_count, int(boundary in ("flush", "pending")))

    def test_bound_producer_reports_the_actual_prior_choice_pending_when_reading_stops(self):
        from unittest.mock import patch

        import bound_reservation as bound
        import ordinary_publication as publication

        previous = ("INSPECTION stale-refused -", "INSPECTION sibling-refused -")
        for index, phase in enumerate(("stale-choice", "sibling-choice", "current-request")):
            with self.subTest(phase=phase):
                producer = self.bound_producer()
                producer.buffer = bytearray("".join(line + "\n" for line in previous[:index]), "ascii")
                now = 129.999
                process = producer.process

                def select(*, timeout):
                    nonlocal now
                    self.assertGreater(timeout, 0)
                    now = 130
                    return []

                with (patch.object(publication.time, "monotonic", side_effect=lambda: now),
                      patch.object(publication.Actor, "attest"),
                      patch.object(publication.selectors, "DefaultSelector") as selector):
                    selector.return_value.__enter__.return_value.select.side_effect = select
                    self.assert_cutoff(phase, "read",
                                       lambda: bound.prior_choices_refused(producer, digest(ORIGINAL), lambda: None))
                self.assertEqual(process.stdin.flush.call_count, index + 1)

    def confirmed_allowance_fixture(self, route="campaign"):
        import bound_reservation as bound

        producer = self.bound_producer(route)
        producer.launched_at = 10
        producer.identity = (41 if route == "campaign" else 42, "1000")
        producer.process.pid = producer.identity[0]
        latest = bound.current_request_digest(route, "confirmed", digest("configuration"), ORIGINAL)
        producer.point = "confirmations-ready"
        producer.buffer = bytearray(
            f"INSPECTION stale-refused -\nINSPECTION sibling-refused -\nINSPECTION current {latest}\n",
            "ascii",
        )
        return producer, latest

    def test_only_ordered_distinct_verified_inspection_first_producers_get_one_launch_allowance(self):
        from unittest.mock import Mock, patch

        import bound_reservation as bound
        import ordinary_publication as publication

        campaign, campaign_digest = self.confirmed_allowance_fixture()
        panta, panta_digest = self.confirmed_allowance_fixture("panta")
        rogue, rogue_digest = self.confirmed_allowance_fixture("panta")
        rogue.identity = campaign.identity
        rogue.process.pid = campaign.process.pid
        sample = Mock(return_value=129.999)
        allowances = bound.InspectionProducerAllowances(sample)
        audit = []

        def unchanged(producer):
            audit.append(("unchanged", producer.point))
            self.assertEqual(producer.deadline, producer.launched_at + 120)

        with (patch.object(publication.time, "monotonic", return_value=129.999),
              patch.object(publication.Actor, "attest",
                           side_effect=lambda **_: audit.append(("attest", None)))):
            with self.assertRaises(observe.Refusal):
                allowances.complete()
            for route, producer, latest in (
                ("panta", panta, panta_digest), ("campaign", panta, panta_digest),
            ):
                with self.assertRaises(observe.Refusal):
                    allowances.confirm(route, producer, latest, lambda: self.fail("crossed evidence"))
                producer.process.stdin.write.assert_not_called()
            allowances.confirm("campaign", campaign, campaign_digest, lambda: unchanged(campaign))
            self.assertEqual(campaign.deadline, 190)
            self.assertEqual(audit, [
                ("attest", None), ("unchanged", "stale-refused"),
                ("attest", None), ("unchanged", "sibling-refused"),
                ("attest", None), ("unchanged", "current"),
                ("attest", None),
            ])
            sample.assert_called_once_with()
            with self.assertRaises(observe.Refusal):
                allowances.complete()
            for route, producer, latest in (
                ("campaign", campaign, campaign_digest), ("panta", rogue, rogue_digest),
            ):
                with self.assertRaises(observe.Refusal):
                    allowances.confirm(route, producer, latest, lambda: self.fail("reused evidence"))
            self.assertEqual(rogue.deadline, 130)
            allowances.confirm("panta", panta, panta_digest, lambda: unchanged(panta))
            allowances.complete()
        self.assertEqual(sample.call_count, 2)
        self.assertEqual(panta.deadline, 190)

    def test_allowance_refuses_missing_or_crossed_current_evidence_before_timing(self):
        from unittest.mock import Mock, patch

        import bound_reservation as bound
        import ordinary_publication as publication

        for fault in ("wrong-mode", "missing-choice", "crossed-digest", "changed-original"):
            with self.subTest(fault=fault):
                producer, latest = self.confirmed_allowance_fixture()
                sample = Mock(return_value=129)
                unchanged = Mock()
                if fault == "wrong-mode":
                    producer.mode = "bound-writer-first"
                elif fault == "missing-choice":
                    del producer.buffer[producer.buffer.index(b"INSPECTION sibling"):]
                    producer.eof = True
                elif fault == "crossed-digest":
                    latest = digest("another request")
                else:
                    unchanged.side_effect = (None, None, observe.Refusal("BOUND_RESERVATION"))
                with (patch.object(publication.time, "monotonic", return_value=129),
                      patch.object(publication.Actor, "attest"),
                      self.assertRaises(observe.Refusal)):
                    bound.InspectionProducerAllowances(sample).confirm("campaign", producer, latest, unchanged)
                self.assertEqual(producer.deadline, 130)
                sample.assert_not_called()

    def test_allowance_samples_the_live_visit_after_all_checks_and_rejects_both_equalities(self):
        from unittest.mock import Mock, patch

        import bound_reservation as bound
        import ordinary_publication as publication
        from visit_progress import VisitProgress, VisitTimeout

        for boundary, actor_cutoff, visit_cutoff, completed_at in (
            ("both live", 130, 130, 129.999),
            ("actor", 130, 131, 130),
            ("visit", 130, 129.75, 129.75),
            ("both", 130, 130, 130),
        ):
            with self.subTest(boundary=boundary):
                producer, latest = self.confirmed_allowance_fixture()
                self.assertEqual(producer.deadline, actor_cutoff)
                timer = VisitProgress("a" * 64, None)
                timer.deadline = visit_cutoff
                sample = Mock(wraps=timer._time)
                now = 129
                attestations = 0

                def attest(**_):
                    nonlocal attestations, now
                    attestations += 1
                    if attestations == 4:
                        now = completed_at

                allowances = bound.InspectionProducerAllowances(sample)
                with (patch.object(publication.time, "monotonic", side_effect=lambda: now),
                      patch.object(publication.Actor, "attest", side_effect=attest)):
                    action = lambda: allowances.confirm("campaign", producer, latest, lambda: None)
                    if boundary == "actor":
                        self.assert_cutoff("current-request", "verify", action)
                    elif boundary in ("visit", "both"):
                        with self.assertRaises(VisitTimeout):
                            action()
                    else:
                        action()
                sample.assert_called_once_with()
                self.assertEqual(attestations, 4)
                self.assertEqual(producer.deadline, 190 if boundary == "both live" else 130)
                self.assertEqual(timer.deadline, visit_cutoff)
                self.assertEqual(timer.timed_out, boundary in ("visit", "both"))

    def test_campaign_publication_receiver_requires_answer_and_final_completion(self):
        from unittest.mock import call, patch

        import bound_reservation as bound
        import ordinary_publication as publication

        binding = "a" * 64
        reservation = "b" * 64
        for fault in (None, "reservation", "binding", "completion"):
            with self.subTest(fault=fault):
                fixture = self.bound_producer()
                publisher = bound.actor_type()(fixture.run, fixture.case, "campaign", "bound-publication")
                publisher.process = fixture.process
                publisher.process.returncode = 0
                publisher.process.wait.return_value = 0
                publisher.deadline = 130
                publisher.prefixed = True
                publisher.eof = True
                answer_digest = "c" * 64 if fault == "reservation" else reservation
                binding_digest = "d" * 64 if fault == "binding" else binding
                completion = "incomplete" if fault == "completion" else "FIRST RESERVATION COMPLETE"
                publisher.buffer = bytearray((
                    f"RESERVATION PAYLOAD publication-answered {answer_digest}\n"
                    f"INSPECTION publication-answered {binding_digest}\n{completion}\n"
                    "ok\n\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; "
                    "99 filtered out; finished in 0.01s\n"
                ).encode("ascii"))

                def handshake():
                    publisher.reply()
                    self.assertEqual(publisher.payload("publication-answered", binding, reservation), reservation)
                    publisher.finish()

                with (patch.object(publication.Actor, "attest"),
                      patch.object(publication.time, "monotonic", return_value=129),
                      patch.object(publication.observe, "exited", return_value=True) as retired):
                    if fault is None:
                        handshake()
                        retired.assert_called_once_with(publisher.process.pid)
                    else:
                        with self.assertRaisesRegex(observe.Refusal, "^RESERVATION_SEQUENCE$"):
                            handshake()
                        retired.assert_not_called()
                writes = 1 if fault in ("reservation", "binding") else 2
                self.assertEqual(publisher.process.stdin.write.call_args_list, [call(b"continue\n")] * writes)

    def test_bound_producer_final_completion_is_separate_from_the_campaign_answer(self):
        from unittest.mock import patch

        import ordinary_publication as publication

        producer = self.bound_producer()
        producer.buffer = bytearray(b"INSPECTION answered -\n")
        with (patch.object(publication.Actor, "attest"),
              patch.object(publication.time, "monotonic", return_value=129.999)):
            producer.reply(phase="answer")
            producer.paused("answered")

        with patch.object(publication.time, "monotonic", return_value=130):
            self.assert_cutoff("completion", "command", producer.finish)
        producer.process.stdin.write.assert_called_once_with(b"continue\n")

    def test_bound_producer_retirement_uses_only_remaining_time_and_checks_successful_exit_observation(self):
        import subprocess
        from unittest.mock import patch

        import ordinary_publication as publication

        for route in ("campaign", "panta"):
            for boundary in ("ordinary-timeout", "allowance-timeout", "wait-return", "exit-observation", "success"):
                with self.subTest(route=route, boundary=boundary):
                    producer = self.bound_producer(route)
                    producer.point = "before-reply" if route == "panta" else "answered"
                    producer.eof = True
                    process = producer.process
                    process.returncode = 0 if route == "campaign" else -publication.signal.SIGKILL
                    if route == "campaign":
                        producer.buffer = bytearray(
                            b"FIRST RESERVATION COMPLETE\n" + producer.test_prefix.encode() + b"ok\n"
                            b"test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; "
                            b"finished in 0.00s\n"
                        )
                    now = 124 if boundary == "ordinary-timeout" else 128.75

                    def wait(*, timeout):
                        nonlocal now
                        if boundary in ("ordinary-timeout", "allowance-timeout"):
                            now += timeout
                            raise subprocess.TimeoutExpired("synthetic", timeout)
                        if boundary == "wait-return":
                            now = 130
                        return process.returncode

                    def exited(_):
                        nonlocal now
                        if boundary == "exit-observation":
                            now = 130
                        return True

                    process.wait.side_effect = wait
                    finish = producer.finish if route == "campaign" else producer.interrupt
                    with (patch.object(publication.Actor, "attest"),
                          patch.object(publication.os, "killpg") as kill,
                          patch.object(publication.observe, "exited", side_effect=exited) as observed,
                          patch.object(publication.time, "monotonic", side_effect=lambda: now)):
                        if boundary == "ordinary-timeout":
                            with self.assertRaises(subprocess.TimeoutExpired):
                                finish()
                        elif boundary in ("wait-return", "exit-observation", "allowance-timeout"):
                            cutoff = "verify" if boundary == "exit-observation" else "wait"
                            self.assert_cutoff("retirement", cutoff, finish, route=route)
                        else:
                            finish()
                    process.wait.assert_called_once_with(timeout=5 if boundary == "ordinary-timeout" else 1.25)
                    self.assertEqual(kill.call_count, int(route == "panta"))
                    self.assertEqual(observed.call_count, int(boundary in ("exit-observation", "success")))

    def test_planned_panta_interruption_requires_fresh_attestation_within_the_allowance(self):
        from unittest.mock import patch

        import ordinary_publication as publication

        producer = self.bound_producer("panta")
        producer.point = "before-reply"
        now = 129.999

        def attest(fresh=False):
            nonlocal now
            now = 130

        with (patch.object(publication.Actor, "attest", side_effect=attest) as attested,
              patch.object(publication.os, "killpg") as kill,
              patch.object(publication.time, "monotonic", side_effect=lambda: now)):
            self.assert_cutoff("interruption", "verify", producer.interrupt, route="panta")
        attested.assert_called_once()
        kill.assert_not_called()
        producer.process.wait.assert_not_called()

    def test_panta_response_preflight_attestation_is_an_interruption_cutoff(self):
        from unittest.mock import patch

        import bound_reservation as bound
        from bound_receipt import STEPS
        import ordinary_publication as publication

        producer = self.bound_producer("panta")
        failure = bound.InspectionFirstFailure("panta")
        writer = object()

        with (patch.object(bound, "only_processes", side_effect=lambda actor, _: actor.attest()),
              patch.object(publication.Actor, "attest"),
              patch.object(publication.time, "monotonic", return_value=130),
              patch.object(publication.os, "killpg") as kill):
            with self.assertRaises(bound.BoundActorDeadline), failure.at("response", protocol=True):
                bound.interrupt_producer(producer, writer)
        failure.capture(observe.Refusal("ORDINARY_RETIREMENT"))
        self.assertEqual(failure.refusal(STEPS[:4]),
                         "bound-actor-deadline-producer-panta-interruption-verify")
        kill.assert_not_called()

    def test_wrong_exit_status_precedes_the_postwait_exit_observation(self):
        from types import SimpleNamespace
        from unittest.mock import patch

        import ordinary_publication as publication

        for route, status, message in (
            ("campaign", -publication.signal.SIGKILL, "BOUND_PROTOCOL_HARNESS"),
            ("panta", 0, "ORDINARY_RETIREMENT"),
        ):
            with self.subTest(route=route):
                producer = self.bound_producer(route)
                producer.run.args.inspection_failure = SimpleNamespace()
                producer.process.wait.return_value = status
                with (patch.object(publication.Actor, "attest"),
                      patch.object(publication.time, "monotonic", return_value=129.999),
                      patch.object(publication.os, "killpg"),
                      patch.object(publication.observe, "exited") as observe_exit):
                    with self.assertRaisesRegex(observe.Refusal, f"^{message}$"):
                        if route == "panta":
                            producer.interrupt()
                        else:
                            producer.retire()
                observe_exit.assert_not_called()

    def test_forced_teardown_keeps_its_independent_five_seconds_after_a_command_refusal(self):
        from unittest.mock import patch

        import ordinary_publication as publication

        producer = self.bound_producer()
        with (patch.object(publication.time, "monotonic", return_value=130),
              patch.object(publication.os, "killpg") as kill,
              patch.object(publication.observe, "exited", return_value=True)):
            self.assert_cutoff("commit", "command", lambda: producer.reply(phase="commit"))
            producer.cleanup()
        kill.assert_called_once_with(41, publication.signal.SIGKILL)
        producer.process.wait.assert_called_once_with(timeout=5)
        producer.process.stdin.close.assert_called_once()
        producer.process.stdout.close.assert_called_once()

    def test_inspection_first_records_the_failed_check_before_actor_teardown(self):
        from contextlib import contextmanager

        import bound_reservation as bound

        @contextmanager
        def actor():
            try:
                yield
            finally:
                raise observe.Refusal("ORDINARY_RETIREMENT")

        for route in ("campaign", "panta"):
            for stage, protocol in (
                ("prepare-original", False), ("producer-ready", True),
                ("materials-hold", True), ("proposal-payload", True),
                ("held-inventory", False), ("held-locks", False),
                ("held-comparison", False), ("held-events", False),
                ("competitor-refusal", True), ("writer-blocked", True),
                ("commit", False), ("release", False), ("response", True),
                ("writer-resumed", True), ("cold-first", False), ("cold-second", True),
            ):
                with self.subTest(route=route, stage=stage, protocol=protocol):
                    failure = bound.InspectionFirstFailure(route)
                    with self.assertRaisesRegex(observe.Refusal, "^ORDINARY_RETIREMENT$"):
                        with failure.at("release"):
                            with actor():
                                with failure.at(stage, protocol=protocol):
                                    raise observe.Refusal("RESERVATION_SEQUENCE" if protocol else "BOUND_RESERVATION")
                    kind = "protocol" if protocol else "check"
                    self.assertEqual(failure.category, f"inspection-first-{route}-{stage}-{kind}")

    def test_inspection_first_keeps_actor_and_group_deadlines_and_unknown_exceptions_separate(self):
        import bound_reservation as bound
        from visit_progress import VisitTimeout

        for error in (bound.BoundActorDeadline("producer"), VisitTimeout(), RuntimeError("private")):
            with self.subTest(error=type(error)):
                failure = bound.InspectionFirstFailure("campaign")
                with self.assertRaises(type(error)) as raised:
                    with failure.at("proposal-payload", protocol=True):
                        raise error
                self.assertIs(raised.exception, error)
                self.assertIsNone(failure.category)
        failure = bound.InspectionFirstFailure("panta")
        with failure.at("cold-second"):
            pass
        self.assertIsNone(failure.category)

    def test_prior_choice_stream_must_reach_each_refusal_and_the_current_request(self):
        from pathlib import Path
        from types import SimpleNamespace
        from unittest.mock import Mock

        import bound_reservation as bound

        checkpoints = ("INSPECTION stale-refused -", "INSPECTION sibling-refused -")
        for route in ("campaign", "panta"):
            for count in range(3):
                with self.subTest(route=route, confirmed=count):
                    failure = bound.InspectionFirstFailure(route)
                    run = SimpleNamespace(args=SimpleNamespace(home=Path("/synthetic"), inspection_failure=failure))
                    case = SimpleNamespace(root=Path("/synthetic/case"))
                    producer = bound.actor_type()(run, case, route, "bound-inspection-first")
                    producer.reply = Mock()
                    producer.attest = Mock()
                    producer.buffer = bytearray("".join(line + "\n" for line in checkpoints[:count]), "ascii")
                    producer.deadline = float("inf")
                    producer.eof = True
                    unchanged = Mock()
                    with self.assertRaisesRegex(observe.Refusal, "^BOUND_PROTOCOL_EOF$"):
                        with failure.at("confirmed-readings"):
                            bound.prior_choices_refused(producer, digest(ORIGINAL), unchanged)
                    self.assertEqual(unchanged.call_count, count)
                    self.assertEqual(producer.reply.call_count, count + 1)
                    self.assertEqual(failure.category, f"inspection-first-{route}-confirmed-readings-protocol")

    def test_unexpected_materials_response_is_attributed_before_the_proposal(self):
        from pathlib import Path
        from types import SimpleNamespace
        from unittest.mock import patch

        import bound_reservation as bound

        run = SimpleNamespace(args=SimpleNamespace(home=Path("/synthetic")))
        case = SimpleNamespace(root=Path("/synthetic/case"))
        actor = bound.actor_type()(run, case, "campaign", "bound-inspection-first")
        failure = bound.InspectionFirstFailure("campaign")
        with patch.object(actor, "nonempty", side_effect=("RESERVATION MATERIALS BEGIN", "private line")):
            with self.assertRaises(observe.Refusal):
                with failure.at("materials-hold", protocol=True):
                    actor.materials("HELD")
                with failure.at("proposal-payload", protocol=True):
                    self.fail("proposal must not be read after an unexpected hold response")
        self.assertEqual(failure.category, "inspection-first-campaign-materials-hold-protocol")

class OriginalParentLockTests(unittest.TestCase):
    def test_only_the_two_ordinary_parents_establish_and_release_their_shared_locks(self):
        import os
        from pathlib import Path
        import select
        import subprocess
        import sys
        import tempfile
        from types import SimpleNamespace
        from unittest.mock import patch

        import bound_reservation as bound
        import ordinary_publication as publication

        # Use a separate owner so its open files and flock entries are read
        # through the same kernel interfaces as the paused application.
        child = """
import fcntl, os, sys
fds = [os.open(path, os.O_RDONLY | os.O_DIRECTORY) for path in sys.argv[1:]]
for line in sys.stdin:
    for fd, mode in zip(fds, line.strip(), strict=True):
        flag = {'-': fcntl.LOCK_UN, 'r': fcntl.LOCK_SH, 'w': fcntl.LOCK_EX}[mode]
        fcntl.flock(fd, flag | fcntl.LOCK_NB)
    print('held', flush=True)
"""
        leaves = ("configuration", "configuration/com.ejupilabs.kareero",
                  "configuration/sibling", "data")
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            case = SimpleNamespace(root=root)
            inventory = {}
            for leaf in leaves:
                path = root / leaf
                path.mkdir()
                metadata = path.stat()
                inventory[leaf] = SimpleNamespace(device=metadata.st_dev, inode=metadata.st_ino,
                                                  handle=(leaf,))
            self.assertEqual(len({entry.inode for entry in inventory.values()}), len(leaves))

            def original(path):
                return path.stat().st_dev, path.stat().st_ino, str(path.relative_to(root))

            command = [sys.executable, "-ISB", "-c", child, *(str(root / leaf) for leaf in leaves)]
            with (patch.object(publication, "native_identity", side_effect=original),
                  subprocess.Popen(command, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                   text=True) as process):
                def hold(modes):
                    process.stdin.write(modes + "\n")
                    process.stdin.flush()
                    self.assertTrue(select.select([process.stdout], [], [], 5)[0])
                    self.assertEqual(process.stdout.readline(), "held\n")

                actor = SimpleNamespace(process=process, attest=lambda: self.assertIsNone(process.poll()))
                try:
                    hold("-r-r")
                    with self.assertRaises(observe.Refusal):
                        bound.require_parent_release(case, inventory, actor)
                    hold("-r--")
                    with self.assertRaises(observe.Refusal):
                        bound.require_parent_release(case, inventory, actor)
                    hold("---r")
                    with self.assertRaises(observe.Refusal):
                        bound.require_parent_release(case, inventory, actor)
                    hold("----")
                    bound.require_parent_release(case, inventory, actor)

                    hold("-r-r")
                    bound.require_parent_locks(case, inventory, actor)
                    for modes in ("r--r", "--rr", "-w-r", "-r-w", "-r--", "---r"):
                        with self.subTest(modes=modes), self.assertRaises(observe.Refusal):
                            hold(modes)
                            bound.require_parent_locks(case, inventory, actor)
                    # Our own read lock does not belong to the paused process.
                    held = os.open(root / leaves[1], os.O_RDONLY | os.O_DIRECTORY)
                    try:
                        import fcntl
                        fcntl.flock(held, fcntl.LOCK_SH | fcntl.LOCK_NB)
                        hold("---r")
                        with self.assertRaises(observe.Refusal):
                            bound.require_parent_locks(case, inventory, actor)
                    finally:
                        os.close(held)
                finally:
                    process.stdin.close()
                    try:
                        process.wait(timeout=5)
                    except subprocess.TimeoutExpired:
                        process.kill()
                        process.wait()
                        raise
                self.assertEqual(process.returncode, 0)


class RecordedFailureControls(unittest.TestCase):
    def test_recording_latches_only_the_first_observed_refusal(self):
        import bound_receipt
        from bound_reservation import RecordedFailure

        failure = RecordedFailure("campaign")
        for stage, message in (("held", "RESERVATION_SEQUENCE"), ("release", "BOUND_RESERVATION")):
            with self.assertRaises(observe.Refusal):
                with failure.at(stage, protocol=True):
                    raise observe.Refusal(message)
        self.assertEqual(failure.refusal(bound_receipt.STEPS[:5]), "recorded-campaign-held-protocol")
        self.assertIsNone(failure.refusal(bound_receipt.STEPS[:6]))

    def test_recording_cutoff_requires_the_actual_actor_in_the_active_phase(self):
        import bound_receipt
        from bound_reservation import BoundActorDeadline, RecordedFailure

        actor, other = object(), object()
        for source in (actor, other, None):
            with self.subTest(source=source):
                failure = RecordedFailure("panta")
                with self.assertRaises(BoundActorDeadline):
                    with failure.at("cold-last", protocol=True, actor=actor, role="cold-reader"):
                        raise BoundActorDeadline("cold-reader", cutoff="read", actor=source)
                self.assertEqual(failure.refusal(bound_receipt.STEPS[:6]),
                                 "recorded-panta-cold-last-cold-reader-deadline-read" if source is actor else None)

    def test_recording_does_not_infer_a_refusal_from_an_ambiguous_exit(self):
        import bound_receipt
        from bound_reservation import RecordedFailure

        for error in (RuntimeError("private path"), observe.Refusal("BOUND_RESERVATION private value")):
            with self.subTest(kind=type(error)):
                failure = RecordedFailure("campaign")
                with self.assertRaises(type(error)):
                    with failure.at("winner"):
                        raise error
                self.assertIsNone(failure.refusal(bound_receipt.STEPS[:5]))


class CampaignContenderScheduleControls(unittest.TestCase):
    def exercise_schedule(self, route, order, stop, trace):
        from collections import Counter
        from contextlib import ExitStack
        from pathlib import Path
        from types import SimpleNamespace
        from unittest.mock import MagicMock, Mock, patch

        import bound_reservation as bound
        import ordinary_publication as publication

        run = SimpleNamespace(args=SimpleNamespace(), report=Counter(), no_actors=Mock())
        case = Mock(root=Path("/synthetic/case"))
        initial = object()
        material = object()
        movement = Mock()
        observed = (None, (), (1, 2, 3), {"nonce": LOCK["nonce"]}, "latest")
        now = 10
        test = self

        class Actor(bound.BoundReadDeadline):
            def __init__(self, _run, _case, _route, mode):
                self.run, self.case, self.route = _run, _case, _route
                self.mode = mode
                self.bound_role = "competitor" if mode == "bound-contender" else "producer"
                self.deadline_route = None if self.bound_role == "competitor" else _route

            def __enter__(self):
                nonlocal now
                trace.append(self.mode)
                self.launched_at = now
                self.deadline = now + 120
                if self.bound_role == "competitor":
                    if stop == "readiness-equality":
                        now = self.deadline
                    self._bound_time_left("verify", now=now)
                return self

            def __exit__(self, *_error):
                trace.append("retired-" + self.mode)

            def reply(self):
                trace.append("competitor-command")
                self._bound_time_left("command", now=now)

            def paused(self, point, request):
                nonlocal now
                self._bound_time_left("read", now=now)
                now = self.deadline if stop == "output-equality" else self.deadline - 0.001
                self._bound_time_left("read", now=now)
                expected = bound.current_request_digest(
                    route, "other", observe.digest(b"confirmed passages reservation configuration"), ORIGINAL,
                )
                test.assertEqual((point, request), ("current", expected))
                trace.append("competitor-current")

        def confirmations(producer):
            trace.append("confirmations")
            if stop == "confirmations-refused":
                raise observe.Refusal("SCHEDULE_TEST_STOP")
            if stop == "producer-equality":
                producer._bound_time_left("read", phase="confirmations", now=producer.deadline)

        def verified_current(producer, latest, unchanged, *, inside=None):
            nonlocal now
            expected = bound.current_request_digest(
                route, "confirmed", observe.digest(b"confirmed passages reservation configuration"), ORIGINAL,
            )
            self.assertEqual(latest, expected)
            unchanged()
            if inside is not None:
                inside()
                trace.append("producer-decision")
                if stop == "decision-refused":
                    raise observe.Refusal("SCHEDULE_TEST_STOP")
                now = producer.deadline - 1
                producer._bound_time_left("verify", now=now)
                producer.deadline = producer.launched_at + 180
            trace.append("verified-current")

        def actor_identity(actor):
            trace.append(actor.bound_role + "-current-event")
            return (1, 2) if actor.bound_role == "producer" else (3, 4)

        def writer_type():
            trace.append("writer-ready")
            if len(trace) == 1 and order == "writer-first":
                return lambda *_args: writer
            raise observe.Refusal("SCHEDULE_TEST_STOP")

        writer = MagicMock()
        writer.__enter__.return_value = writer

        with ExitStack() as stack:
            for target, name, replacement in (
                (bound, "actor_type", Mock(return_value=Actor)),
                (bound, "writer_actor_type", writer_type),
                (bound, "actor_identity", actor_identity),
                (bound, "confirmations_ready", confirmations),
                (bound, "prior_choices_refused", verified_current),
                (bound, "unused", Mock()),
                (bound, "observe_stale_refusal", Mock()),
                (bound, "ledger", Mock(side_effect=lambda *_args, **kwargs: (
                    (*observed[:4], ("earlier", observed[4])) if kwargs.get("ordered_original") else observed
                ))),
                (publication, "Movement", Mock(return_value=MagicMock(
                    **{"__enter__.return_value": movement, "__exit__.return_value": False}
                ))),
                (publication, "inspection_bindings", Mock(return_value=(None, ORIGINAL, SIBLING))),
                (first_reservation, "prepared_original", Mock(return_value=(initial, material, ORIGINAL, GENERATION))),
                (first_reservation, "expected_passages", Mock(return_value=(None, (POSITIONS,)))),
                (first_reservation, "unchanged_files", Mock()),
                (first_reservation, "materials_rows", Mock(return_value=material)),
                (first_reservation, "observe_events", Mock()),
                (first_reservation, "verify_writer_result", Mock(return_value=(initial, material))),
                (first_reservation, "writer_source_closes", Mock(return_value={})),
                (first_reservation, "ledger", Mock(return_value=None)),
            ):
                stack.enter_context(patch.object(target, name, replacement))
            bound.run_case(run, case, route, order, object(), 720_000_000_000,
                           SimpleNamespace(confirm=lambda _route, *args, **kwargs: verified_current(*args, **kwargs)))

    def test_campaign_contender_launches_after_the_verified_producer_current_event(self):
        for route in ("campaign", "panta"):
            with self.subTest(route=route):
                trace = []
                with self.assertRaisesRegex(observe.Refusal, "SCHEDULE_TEST_STOP"):
                    self.exercise_schedule(route, "inspection-first", "writer-ready", trace)
                prefix = ["bound-inspection-first", "confirmations", "producer-decision",
                          "verified-current", "producer-current-event"]
                if route == "campaign":
                    prefix.append("bound-contender")
                else:
                    prefix.insert(0, "bound-contender")
                self.assertEqual(trace[:trace.index("writer-ready") + 1], prefix + [
                    "competitor-command", "competitor-current", "competitor-current-event", "writer-ready",
                ])
                self.assertCountEqual(trace[-2:], ["retired-bound-inspection-first", "retired-bound-contender"])

    def test_campaign_producer_refusal_never_launches_the_contender(self):
        import bound_reservation as bound

        for stop in ("confirmations-refused", "decision-refused", "producer-equality"):
            with self.subTest(stop=stop):
                trace = []
                failure = bound.BoundActorDeadline if stop == "producer-equality" else observe.Refusal
                with self.assertRaises(failure) as raised:
                    self.exercise_schedule("campaign", "inspection-first", stop, trace)
                if stop == "producer-equality":
                    self.assertEqual((raised.exception.role, raised.exception.cutoff), ("producer", "read"))
                else:
                    self.assertIn("SCHEDULE_TEST_STOP", str(raised.exception))
                self.assertNotIn("bound-contender", trace)
                self.assertNotIn("writer-ready", trace)
                self.assertEqual(trace[-1], "retired-bound-inspection-first")

    def test_campaign_contender_deadline_equality_stops_readiness_or_current_output(self):
        import bound_reservation as bound

        for stop, cutoff in (("readiness-equality", "verify"), ("output-equality", "read")):
            with self.subTest(stop=stop):
                trace = []
                with self.assertRaises(bound.BoundActorDeadline) as raised:
                    self.exercise_schedule("campaign", "inspection-first", stop, trace)
                self.assertEqual((raised.exception.role, raised.exception.cutoff), ("competitor", cutoff))
                self.assertLess(trace.index("producer-current-event"), trace.index("bound-contender"))
                self.assertEqual(trace.count("bound-contender"), 1)
                self.assertNotIn("competitor-current", trace)
                self.assertNotIn("writer-ready", trace)

    def test_neither_writer_first_route_launches_a_contender(self):
        for route in ("campaign", "panta"):
            with self.subTest(route=route):
                trace = []
                with self.assertRaisesRegex(observe.Refusal, "SCHEDULE_TEST_STOP"):
                    self.exercise_schedule(route, "writer-first", "writer-ready", trace)
                self.assertEqual(trace, [
                    "writer-ready", "bound-writer-first", "confirmations", "verified-current",
                    "producer-current-event", "writer-ready", "retired-bound-writer-first",
                ])
