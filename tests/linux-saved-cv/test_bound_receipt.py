"""Closed receipt controls for the four independent bound reservations."""

import json
import unittest
from copy import deepcopy

import observe
from ordinary_publication_records import canonical


REVISION, TREE, IMAGE = "a" * 40, "b" * 40, "c" * 64
COUNTS = {
    "actors": 56, "normalExits": 54, "plannedInterruptions": 2, "confirmations": 12,
    "busyRefusals": 2, "competingRefusals": 2, "blockedWritersCompleted": 2, "durableWinners": 2,
    "uninspectedReads": 4, "reservedReads": 4, "insideStaleRefusals": 2,
    "recordedOriginals": 2, "publicationRefusals": 2, "draftUpdates": 4, "recordedReads": 8,
}
STEPS = ("account-ready", "campaign-writer-first", "panta-writer-first", "campaign-inspection-first",
         "panta-inspection-first", "campaign-recorded", "panta-recorded", "final-verification")
CLEAN = {"actorsRetired": True, "mountsReleased": True, "rootsDisposed": True, "imageUnchanged": True}


class BoundReceiptControls(unittest.TestCase):
    def setUp(self):
        self.payload = {
            "schema": "linux-confirmed-passages-v2", "revision": REVISION, "tree": TREE,
            "executableSha256": IMAGE, "outcome": "PASS", "lastStep": STEPS[-1],
            "cleanup": True, "counts": COUNTS.copy(),
        }

    def verify(self, payload=None, *, trace=STEPS, cleanup=CLEAN, raw=None, refusal=None):
        from bound_receipt import verify_receipt

        return verify_receipt(canonical(self.payload if payload is None else payload) if raw is None else raw,
                              revision=REVISION, tree=TREE, executable=IMAGE,
                              observed_steps=trace, cleanup=cleanup, refusal=refusal)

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

    def test_publication_requires_the_full_reservation_prefix_and_both_later_reads(self):
        from bound_receipt import RESERVATION_COUNTS

        preceding = {k: v for k, v in COUNTS.items()
                     if k not in ("recordedOriginals", "publicationRefusals", "draftUpdates", "recordedReads")}
        preceding.update(actors=44, normalExits=43, plannedInterruptions=1)
        self.assertEqual(RESERVATION_COUNTS, preceding)
        for key in COUNTS:
            for replacement in (True, COUNTS[key] - 1, COUNTS[key] + 1):
                with self.subTest(key=key, replacement=replacement), self.assertRaises(observe.Refusal):
                    self.verify({**self.payload, "counts": {**COUNTS, key: replacement}})
        for value in (preceding, {**COUNTS, "unverified": 1}):
            with self.assertRaises(observe.Refusal):
                self.verify({**self.payload, "counts": value})
        with self.assertRaises(observe.Refusal):
            self.verify({**self.payload, "schema": "linux-confirmed-passages-v1"})
        for step in (5, 6):
            with self.assertRaises(observe.Refusal):
                self.verify(trace=STEPS[:step] + STEPS[step + 1:])
        for size in (5, 6, 7):
            trace = STEPS[:size]
            incomplete = {**self.payload, "outcome": "INCOMPLETE", "lastStep": trace[-1]}
            with self.assertRaises(observe.Refusal):
                self.verify(incomplete, trace=trace)
            del incomplete["counts"]
            self.assertEqual(self.verify(incomplete, trace=trace), incomplete)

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

    def test_visit_deadline_is_a_closed_failure_for_every_ordered_prefix(self):
        refusal = "bound-visit-deadline"
        payload = {key: value for key, value in self.payload.items() if key != "counts"}
        payload.update(outcome="INCOMPLETE", cleanup=False, refusal=refusal)
        cleanup = dict.fromkeys(CLEAN, False)

        def encode(receipt):
            return (json.dumps(receipt, sort_keys=True, separators=(",", ":")) + "\n").encode("ascii")

        for count in range(len(STEPS) + 1):
            with self.subTest(count=count):
                steps = STEPS[:count]
                payload["lastStep"] = steps[-1] if steps else "none"
                self.assertEqual(self.verify(trace=steps, cleanup=cleanup, raw=encode(payload), refusal=refusal),
                                 payload)

        for change in (dict(schema="linux-confirmed-passages-v1"), dict(schema="linux-saved-cv-v9"),
                       dict(refusal="bound-actor-deadline-producer"), dict(counts=COUNTS),
                       dict(lastStep="none"), dict(cleanup=True)):
            with self.subTest(fields=tuple(change)), self.assertRaises(observe.Refusal):
                self.verify(trace=STEPS, cleanup=cleanup, raw=encode({**payload, **change}), refusal=refusal)
        for trace in ((*STEPS[:2], STEPS[3], STEPS[2], *STEPS[4:]), (*STEPS, STEPS[-1])):
            with self.assertRaises(observe.Refusal):
                self.verify(trace=trace, cleanup=cleanup, raw=encode(payload), refusal=refusal)
        for raw in (encode(payload).rstrip(), encode(payload) + b"\n", encode(payload) * 2):
            with self.assertRaises(observe.Refusal):
                self.verify(cleanup=cleanup, raw=raw, refusal=refusal)
        with self.assertRaises(observe.Refusal):
            self.verify(cleanup={**cleanup, "actorsRetired": True}, raw=encode(payload), refusal=refusal)

    def test_recorded_failures_require_the_exact_route_prefix_and_bounded_receipt(self):
        missing = dict.fromkeys(CLEAN, False)
        for index, reason in (
                (5, "recorded-retained-roots-check"),
                (5, "recorded-retained-counts-check"),
                (5, "recorded-campaign-winner-check"),
                (5, "recorded-campaign-answer-protocol"),
                (5, "recorded-campaign-draft-second-writer-deadline-wait"),
                (6, "recorded-panta-interruption-check"),
                (6, "recorded-panta-cold-last-cold-reader-deadline-read")):
            prefix = STEPS[:index]
            payload = {key: value for key, value in self.payload.items() if key != "counts"}
            payload.update(outcome="INCOMPLETE", lastStep=prefix[-1], cleanup=False, refusal=reason)
            encode = lambda item: (json.dumps(item, sort_keys=True, separators=(",", ":")) + "\n").encode("ascii")
            with self.subTest(reason=reason):
                self.assertEqual(self.verify(trace=prefix, raw=encode(payload), cleanup=missing, refusal=reason), payload)
                for observed in (STEPS[:11 - index], (*prefix, prefix[-1])):
                    with self.assertRaises(observe.Refusal):
                        self.verify(trace=observed, raw=encode(payload), cleanup=missing, refusal=reason)
                for changed in (
                        {**payload, "detail": "/private/path"}, {**payload, "refusal": reason + "-extra"}):
                    with self.assertRaises(observe.Refusal):
                        self.verify(trace=prefix, raw=encode(changed), cleanup=missing, refusal=reason)
                for cleanup, trace_reason in ((missing, None), ({**missing, "actorsRetired": True}, reason)):
                    with self.assertRaises(observe.Refusal):
                        self.verify(trace=prefix, raw=encode(payload), cleanup=cleanup, refusal=trace_reason)

    def test_recorded_refusal_allowlist_rejects_unreachable_roles_and_checks(self):
        from bound_receipt import eligible_refusals

        for index, reason in (
                (5, "recorded-campaign-interruption-check"),
                (5, "recorded-campaign-winner-protocol"),
                (5, "recorded-campaign-winner-publisher-deadline-read"),
                (5, "recorded-campaign-draft-second-publisher-deadline-wait"),
                (5, "recorded-campaign-held-publisher-deadline-wait"),
                (6, "recorded-panta-answer-protocol"),
                (6, "recorded-panta-lineage-cold-reader-deadline-verify"),
                (6, "recorded-retained-roots-check")):
            with self.subTest(reason=reason):
                self.assertNotIn(reason, eligible_refusals(STEPS[:index]))

    def test_inspection_first_producer_refusals_have_only_reachable_phases_and_cutoffs(self):
        from bound_receipt import eligible_refusals

        common = {
            "readiness": ("read", "verify"),
            "confirmations": ("command", "read", "verify"),
            "stale-choice": ("command", "read", "verify"),
            "sibling-choice": ("command", "read", "verify"),
            "current-request": ("command", "read", "verify"),
            "materials-hold": ("command", "read"),
            "proposal": ("read", "verify"),
            "commit": ("command", "read", "verify"),
            "release": ("command", "read", "verify"),
        }
        route_phases = {
            "campaign": {"answer": ("command", "read", "verify"), "completion": ("command", "read"),
                         "retirement": ("wait", "verify")},
            "panta": {"interruption": ("command", "verify"), "retirement": ("read", "wait", "verify")},
        }
        base = "bound-actor-deadline-producer"
        for preceding, route in ((3, "campaign"), (4, "panta")):
            with self.subTest(route=route):
                prefix = STEPS[:preceding]
                expected = {
                    f"{base}-{route}-{phase}-{cutoff}"
                    for phase, cutoffs in {**common, **route_phases[route]}.items()
                    for cutoff in cutoffs
                }
                actual = {category for category in eligible_refusals(prefix) if category.startswith(base)}
                self.assertEqual(actual, expected)
                self.assertFalse(any(category.startswith(base) for category in eligible_refusals(
                    (*prefix[:1], *reversed(prefix[1:]))
                )))
                for category in expected:
                    payload = {key: value for key, value in self.payload.items() if key != "counts"}
                    payload.update(outcome="INCOMPLETE", lastStep=prefix[-1], cleanup=False, refusal=category)
                    raw = (json.dumps(payload, sort_keys=True, separators=(",", ":")) + "\n").encode("ascii")
                    cleanup = dict.fromkeys(CLEAN, False)
                    self.assertEqual(self.verify(trace=prefix, raw=raw, cleanup=cleanup, refusal=category), payload)
