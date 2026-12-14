import os
import unittest

from installed_mail_observer import (
    ObservationChannel, PlannedProducer, Process, decode, reconcile, reconcile_inventory,
)


SCOPE = "1" * 32
OTHER_SCOPE = "2" * 32
ATTEMPT = "a" * 64
PID = 120
UID = 1000
PROCESS = Process(PID, UID, 80, "b" * 64, 15, (4, 17))


def record(sequence, kind, *, operation=0, attempt="-", clock=None, scope=SCOPE, pid=PID):
    timestamp = clock if clock is not None else 10 + sequence
    packet = f"1 {scope} {sequence} {timestamp} {operation} {kind} {attempt}".encode()
    return decode(packet), (pid, UID, UID)


def receipt(rows, watermark=None, *, closed=True, foreign=()):
    return reconcile(
        (PROCESS, SCOPE), rows, watermark or (PID, len(rows), 0, len(rows)),
        armed_ns=10, end_ns=500, exit_observed=closed, family_closed=closed, foreign=foreign,
    )


class ObservationCollectorTests(unittest.TestCase):
    def test_quiet_process_has_zero_only_with_complete_watermark(self):
        events = [record(1, "start"), record(2, "terminal")]
        complete = receipt(events)
        self.assertEqual(complete["coverage"], "complete")
        self.assertEqual(set(complete["requestCounts"].values()), {0})
        for rows, watermark, closed in [
            ([], (0, 0, 0, 0), True),
            (events[:1], (PID, 2, 1, 0), True),
            (events, (PID, 2, 0, 2), False),
            (events, (PID, 3, 1, 2), True),
        ]:
            with self.subTest(watermark=watermark, closed=closed):
                result = receipt(rows, watermark, closed=closed)
                self.assertEqual(result["coverage"], "incomplete")
                self.assertIsNone(result["requestCounts"])

    def test_preflight_entry_and_refused_token_discriminate_request_counts(self):
        allowed = [
            record(1, "start"),
            record(2, "preflight_entered", operation=1),
            record(3, "preflight_refused", operation=1),
            record(4, "preflight_entered", operation=2),
            record(5, "preflight_token", operation=2),
            record(6, "preflight_refused", operation=2),
            record(7, "terminal"),
        ]
        result = receipt(allowed)
        self.assertEqual(result["coverage"], "complete")
        self.assertEqual(result["requestCounts"]["preflight_token"], 1)
        self.assertEqual(result["requestCounts"]["preflight_identity"], 0)
        self.assertEqual(result["requestCounts"]["send"], 0)
        allowed[4] = record(5, "preflight_identity", operation=2)
        self.assertIn("invalid_operation_order", receipt(allowed)["reasons"])

    def test_committed_claim_can_exist_without_connector_entry(self):
        events = [
            record(1, "start"),
            record(2, "claim_committed", operation=1, attempt=ATTEMPT),
            record(3, "terminal"),
        ]
        self.assertEqual(receipt(events)["coverage"], "complete")
        events[1] = record(2, "dispatch_entered", operation=1, attempt=ATTEMPT)
        self.assertIn("invalid_operation_order", receipt(events)["reasons"])

    def test_keeps_dispatch_authentication_separate_from_preflight_and_send(self):
        kinds = [
            "preflight_entered", "preflight_token", "preflight_identity", "preflight_passed",
            "claim_committed", "dispatch_entered", "dispatch_token", "dispatch_identity",
            "final_expiry_refused", "not_sent",
        ]
        events = [record(1, "start")]
        events.extend(record(seq, kind, operation=1, attempt="-" if seq <= 5 else ATTEMPT)
                      for seq, kind in enumerate(kinds, 2))
        events.append(record(12, "terminal"))
        result = receipt(events)
        self.assertEqual(result["coverage"], "complete")
        self.assertEqual(result["requestCounts"], {
            "preflight_token": 1, "preflight_identity": 1,
            "dispatch_token": 1, "dispatch_identity": 1, "send": 0,
        })

    def test_outer_timeout_and_native_final_guard_are_independent_dispositions(self):
        events = [
            record(1, "start"),
            record(2, "claim_committed", operation=1, attempt=ATTEMPT),
            record(3, "dispatch_entered", operation=1, attempt=ATTEMPT),
            record(4, "dispatch_token", operation=1, attempt=ATTEMPT),
            record(5, "dispatch_identity", operation=1, attempt=ATTEMPT),
            record(6, "dispatch_timed_out", operation=1, attempt=ATTEMPT),
            record(7, "uncertain", operation=1, attempt=ATTEMPT),
            record(8, "terminal"),
        ]
        self.assertEqual(receipt(events)["coverage"], "complete")
        events[6] = record(7, "not_sent", operation=1, attempt=ATTEMPT)
        self.assertIn("invalid_operation_order", receipt(events)["reasons"])
        events[5] = record(6, "final_expiry_refused", operation=1, attempt=ATTEMPT)
        self.assertEqual(receipt(events)["coverage"], "complete")

    def test_loss_invalidates_zero_without_discarding_an_attributable_occurrence(self):
        events = [record(1, "start"), record(3, "preflight_token", operation=1), record(4, "terminal")]
        result = receipt(events, (PID, 4, 1, 4))
        self.assertIn("incomplete_sequence", result["reasons"])
        self.assertEqual(result["knownOccurrences"], {"preflight_token": 1})
        result = receipt(events + [events[1]], (PID, 4, 0, 4))
        self.assertIn("incomplete_sequence", result["reasons"])
        self.assertEqual(result["knownOccurrences"], {})

    def test_foreign_credentials_and_stale_scope_cannot_fill_current_gap(self):
        events = [record(1, "start"), record(2, "terminal")]
        unrelated = record(2, "terminal", scope=OTHER_SCOPE, pid=PID + 1)
        foreign = ((OTHER_SCOPE, PID + 1, UID),)
        self.assertEqual(receipt(events + [unrelated], (PID, 2, 0, 2), foreign=foreign)["coverage"],
                         "complete")
        self.assertIn("missing_producer_terminal",
                      receipt(events[:1] + [unrelated], (PID, 2, 0, 2), foreign=foreign)["reasons"])
        self.assertIn("unbound_or_invalid_record", receipt(events + [unrelated])["reasons"])

    def test_interleaved_operations_have_separate_causal_clocks(self):
        events = [
            record(1, "start"), record(2, "preflight_entered", operation=1, clock=19),
            record(3, "preflight_entered", operation=2, clock=18),
            record(4, "preflight_refused", operation=2, clock=21),
            record(5, "preflight_refused", operation=1, clock=22), record(6, "terminal", clock=23),
        ]
        self.assertEqual(receipt(events)["coverage"], "complete")
        events[3] = record(4, "preflight_refused", operation=2, clock=17)
        self.assertIn("invalid_operation_order", receipt(events)["reasons"])

    def test_equal_counts_and_sequences_retain_distinct_native_timings(self):
        first = [record(1, "start"), record(2, "preflight_entered", operation=1, clock=20),
                 record(3, "preflight_refused", operation=1, clock=24), record(4, "terminal", clock=35)]
        second = first[:2] + [record(3, "preflight_refused", operation=1, clock=29)] + first[3:]
        early, late = receipt(first), receipt(second)
        self.assertEqual((early["coverage"], late["coverage"]), ("complete", "complete"))
        self.assertEqual(early["requestCounts"], late["requestCounts"])
        self.assertEqual(early["clockBasis"], {"clock": "CLOCK_MONOTONIC", "namespaceDevice": 4, "namespaceInode": 17})
        self.assertEqual(early["operationEvidence"][0]["events"][-1]["monotonicNs"], 24)
        self.assertEqual(late["operationEvidence"][0]["events"][-1]["monotonicNs"], 29)

    def test_inventory_requires_cold_freshness_and_every_independently_expected_worker(self):
        warm_rows = [record(1, "start"), record(2, "terminal")]
        warm = receipt(warm_rows)
        cold_process = Process(PID, UID, 150, PROCESS.image, 520)
        cold_rows = [record(1, "start", scope=OTHER_SCOPE, clock=520),
                     record(2, "terminal", scope=OTHER_SCOPE, clock=550)]
        cold = reconcile((cold_process, OTHER_SCOPE), cold_rows, (PID, 2, 0, 2),
                         armed_ns=510, end_ns=600, exit_observed=True, family_closed=True)
        plan = [PlannedProducer(SCOPE, "warm", "desktop", PROCESS.image),
                PlannedProducer(OTHER_SCOPE, "cold", "desktop", PROCESS.image)]
        result = reconcile_inventory(plan, [warm, cold], family_covered=True)
        self.assertEqual(result["coverage"], "complete")
        self.assertEqual(set(result["requestCountsByPhase"]["cold"].values()), {0})
        missing_worker = plan + [PlannedProducer("3" * 32, "warm", "worker", "c" * 64)]
        self.assertIn("producer_inventory_mismatch",
                      reconcile_inventory(missing_worker, [warm, cold], family_covered=True)["reasons"])
        self.assertIn("process_family_unproved",
                      reconcile_inventory(plan, [warm, cold], family_covered=False)["reasons"])
        recycled = cold | {"producer": warm["producer"]}
        self.assertIn("unqualified_producer",
                      reconcile_inventory(plan, [warm, recycled], family_covered=True)["reasons"])
        overlapping = cold | {"observedStartNs": 490}
        self.assertIn("cold_process_not_proven_fresh",
                      reconcile_inventory(plan, [warm, overlapping], family_covered=True)["reasons"])

    @unittest.skipUnless(hasattr(os, "memfd_create"), "ordinary Linux observation only")
    def test_collector_uses_kernel_sender_credentials_and_rejects_malformed_input(self):
        channel = ObservationChannel()
        try:
            channel.writer.send(f"1 {channel.scope} 1 11 0 start -".encode())
            channel.writer.send(b"malformed\n")
            channel.drain()
            self.assertEqual(len(channel.records), 1)
            self.assertEqual(channel.records[0][1][:2], (os.getpid(), os.getuid()))
            self.assertTrue(channel.input_failed)
        finally:
            channel.close()
