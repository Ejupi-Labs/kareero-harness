import copy
import json
import tempfile
import unittest
from pathlib import Path

import installed_applicant_check as check


PINS = {"sourceRevision": "a" * 40, "tree": "b" * 40,
        "archiveSha256": "c" * 64, "desktopSha256": "d" * 64}


def result(route):
    receipt = check.new_receipt(route, PINS)
    receipt.update(outcome="PASS", reason="complete",
                   observations=list(check.required_observations(route)),
                   viewports=[{"width": 960, "height": 700}] * 3,
                   evidence={name: "e" * 64 for name in check.required_evidence(route)})
    return receipt


class RouteReceiptTests(unittest.TestCase):
    def test_complete_routes_require_every_positive_observation(self):
        for route in check.ROUTES:
            receipt = result(route)
            self.assertEqual(check.valid_receipt(receipt, route, PINS, 0), receipt)
            for name in receipt["observations"]:
                incomplete = copy.deepcopy(receipt)
                incomplete["observations"].remove(name)
                self.assertIsNone(check.valid_receipt(incomplete, route, PINS, 0), name)
            for name in receipt["evidence"]:
                incomplete = copy.deepcopy(receipt)
                del incomplete["evidence"][name]
                self.assertIsNone(check.valid_receipt(incomplete, route, PINS, 0), name)

    def test_wrong_identity_state_and_order_cannot_pass(self):
        receipt = result("existing-fact")
        for key in PINS:
            changed = copy.deepcopy(receipt)
            changed[key] = "f" * len(PINS[key])
            self.assertIsNone(check.valid_receipt(changed, "existing-fact", PINS, 0), key)
        changed = copy.deepcopy(receipt)
        changed["evidence"]["afterRead"] = "f" * 64
        self.assertIsNone(check.valid_receipt(changed, "existing-fact", PINS, 0))
        changed = copy.deepcopy(receipt)
        changed["observations"][0:2] = reversed(changed["observations"][0:2])
        self.assertIsNone(check.valid_receipt(changed, "existing-fact", PINS, 0))
        changed = copy.deepcopy(receipt)
        changed["viewports"][2] = {"width": 300, "height": 200}
        self.assertIsNone(check.valid_receipt(changed, "existing-fact", PINS, 0))
        self.assertIsNone(check.valid_receipt(receipt, "first-launch", PINS, 0))
        self.assertIsNone(check.valid_receipt(receipt, "existing-fact", PINS, 1))

    def test_blank_hold_never_masks_the_other_route(self):
        held = check.new_receipt("first-launch", PINS)
        held.update(outcome="HELD", reason="first-use-unavailable",
                    observations=list(check.FIRST_USE_HELD), viewports=[{"width": 960, "height": 700}],
                    evidence={"absence": "e" * 64})
        accepted = check.valid_receipt(held, "first-launch", PINS, 0)
        self.assertEqual(accepted, held)
        summary = check.summarize_routes(PINS, {"first-launch": accepted,
                                                 "existing-fact": result("existing-fact")})
        self.assertEqual(summary["outcome"], "HELD")
        self.assertEqual(summary["routes"]["first-launch"]["outcome"], "HELD")
        self.assertEqual(summary["routes"]["existing-fact"]["outcome"], "PASS")
        missing = check.summarize_routes(PINS, {"first-launch": held, "existing-fact": None})
        self.assertEqual(missing["routes"]["existing-fact"]["outcome"], "INCOMPLETE")
        self.assertEqual(missing["outcome"], "INCOMPLETE")
        held["observations"].pop()
        self.assertIsNone(check.valid_receipt(held, "first-launch", PINS, 0))

    def test_untrusted_or_unbounded_output_is_reduced_to_known_fields(self):
        receipt = result("first-launch")
        receipt["private"] = "arbitrary text"
        self.assertIsNone(check.valid_receipt(receipt, "first-launch", PINS, 0))
        receipt = result("first-launch")
        receipt["reason"] = "/arbitrary/path"
        self.assertIsNone(check.valid_receipt(receipt, "first-launch", PINS, 0))

    def test_complete_ui_without_carrier_retirement_is_incomplete(self):
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / "observation"
            original = result("existing-fact")
            path.write_text(json.dumps(original))
            incomplete = check.read_route(path, 97, "existing-fact", PINS)
            self.assertEqual(incomplete["outcome"], "INCOMPLETE")
            self.assertEqual(incomplete["reason"], "scope-retirement")
            self.assertEqual(incomplete["observations"], original["observations"])


class NativeRecordTests(unittest.TestCase):
    def test_original_operation_must_match_the_reviewed_source(self):
        operation = "10000000-0000-4000-8000-000000000001"
        direction = "20000000-0000-4000-8000-000000000001"
        content = {"wording": check.DIRECTION, "languages": ["it"]}
        revision = {"source": {"operation": operation, "direction": direction, "revision": 1,
                               "predecessor": 0, "state": "Confirmed", "content": content,
                               "actor": "Applicant", "confirmed_at": 100},
                    "previous_digest": [0] * 32, "intent_digest": [1] * 32}
        record = {"intent": {"operation": operation, "expected_base": 0, "action": {"Save": content}},
                  "outcome": {"Settled": 1}}
        self.assertTrue(check.valid_direction_record(revision, record, operation))
        for key, value in (("operation", direction), ("state", "Withdrawn"), ("actor", "Model"),
                           ("content", {"wording": "different", "languages": ["it"]})):
            changed = copy.deepcopy(revision)
            changed["source"][key] = value
            self.assertFalse(check.valid_direction_record(changed, record, operation), key)
        changed = copy.deepcopy(record)
        changed["outcome"] = {"Settled": 2}
        self.assertFalse(check.valid_direction_record(revision, changed, operation))

    def test_owned_snapshot_keeps_identity_and_detects_replacement(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            file = root / "record"
            file.write_bytes(b"first")
            file.chmod(0o600)
            before = check.protected_snapshot(root)
            file.write_bytes(b"second")
            self.assertNotEqual(before, check.protected_snapshot(root))
            (root / "unexpected-link").symlink_to(file)
            with self.assertRaises(check.CheckFailure):
                check.protected_snapshot(root)


if __name__ == "__main__":
    unittest.main()
