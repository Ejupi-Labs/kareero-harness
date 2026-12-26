"""Closed receipt controls for the four independent bound reservations."""

import unittest
from copy import deepcopy

import observe
from ordinary_publication_records import canonical


REVISION, TREE, IMAGE = "a" * 40, "b" * 40, "c" * 64
COUNTS = {
    "actors": 44, "normalExits": 43, "plannedInterruptions": 1, "confirmations": 12,
    "busyRefusals": 2, "competingRefusals": 2, "blockedWritersCompleted": 2, "durableWinners": 2,
    "uninspectedReads": 4, "reservedReads": 4,
}
STEPS = ("account-ready", "campaign-writer-first", "panta-writer-first", "campaign-inspection-first",
         "panta-inspection-first", "final-verification")
CLEAN = {"actorsRetired": True, "mountsReleased": True, "rootsDisposed": True, "imageUnchanged": True}


class BoundReceiptControls(unittest.TestCase):
    def setUp(self):
        self.payload = {
            "schema": "linux-confirmed-passages-v1", "revision": REVISION, "tree": TREE,
            "executableSha256": IMAGE, "outcome": "PASS", "lastStep": STEPS[-1],
            "cleanup": True, "counts": COUNTS.copy(),
        }

    def verify(self, payload=None, *, trace=STEPS, cleanup=CLEAN, raw=None):
        from bound_receipt import verify_receipt

        return verify_receipt(canonical(self.payload if payload is None else payload) if raw is None else raw,
                              revision=REVISION, tree=TREE, executable=IMAGE,
                              observed_steps=trace, cleanup=cleanup)

    def test_complete_recovery_receipt_requires_verified_order_identity_and_exact_totals(self):
        self.assertEqual(self.verify(), self.payload)
        for mutation in (
                {"revision": "1" * 40}, {"tree": "2" * 40}, {"executableSha256": "3" * 64},
                {"schema": "linux-saved-cv-v9"}, {"lastStep": "panta-inspection-first"},
                {"cleanup": False}, {"profile": "unexpected"},
                {"counts": {**COUNTS, "normalExits": 44}},
                {"counts": {**COUNTS, "busyRefusals": True}},
                {"counts": {**COUNTS, "reservedReads": 3}},
                {"counts": {**COUNTS, "plannedInterruptions": 0}}):
            with self.subTest(mutation=mutation), self.assertRaises(observe.Refusal):
                self.verify({**self.payload, **mutation})
        for trace in (STEPS[:-1], (*STEPS[:2], STEPS[3], STEPS[2], *STEPS[4:]),
                      (*STEPS, STEPS[-1])):
            with self.assertRaises(observe.Refusal):
                self.verify(trace=trace)
        bad = canonical(self.payload)
        for raw in (bad[:-1] + b',"outcome":"PASS"}', bad + b'{}', bad + b' ' * 2048):
            with self.assertRaises(observe.Refusal):
                self.verify(raw=raw)

    def test_incomplete_or_uncertain_cleanup_cannot_carry_success_counts(self):
        for flag in CLEAN:
            cleanup = {**CLEAN, flag: False}
            with self.assertRaises(observe.Refusal):
                self.verify(cleanup=cleanup)
        incomplete = deepcopy(self.payload)
        incomplete.update(outcome="INCOMPLETE", lastStep=STEPS[2], cleanup=False)
        del incomplete["counts"]
        refused_cleanup = {**CLEAN, "actorsRetired": False}
        self.assertEqual(self.verify(incomplete, trace=STEPS[:3], cleanup=refused_cleanup), incomplete)
        with self.assertRaises(observe.Refusal):
            self.verify({**incomplete, "counts": COUNTS}, trace=STEPS[:3], cleanup=refused_cleanup)
        with self.assertRaises(observe.Refusal):
            self.verify({**incomplete, "lastStep": STEPS[-1]}, trace=STEPS[:3], cleanup=refused_cleanup)
