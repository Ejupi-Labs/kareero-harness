"""Keep manual shelf refusal receipts tied to their exact installed visit."""
import contextlib
import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import installed_packet_check as check


class ShelfReceiptTests(unittest.TestCase):
    pins = {name: "a" * length for name, length in check.PIN_LENGTHS.items()}
    detailed = "listing-evidence-binding-description-alternate"

    def test_shelf_reasons_require_the_exact_prefix_in_each_mode(self):
        for first_fact in (False, True):
            with self.subTest(first_fact=first_fact):
                required = check.FIRST_FACT_STEPS if first_fact else check.STEPS
                other = check.STEPS if first_fact else check.FIRST_FACT_STEPS
                end = required.index("manual-listing-opened")
                prefix = list(required[:end])
                self.assertEqual(prefix[-1], "listing-linked")
                options = {"first_fact": first_fact}
                for reason in ("listing-evidence", "listing-shelf-focus", self.detailed):
                    receipt = check.new_receipt(self.pins, **options)
                    receipt.update(reason=reason, observations=prefix, viewports=[{"width": 960, "height": 700}])
                    self.assertEqual(check.checked_result(receipt, self.pins, 0, **options), receipt)
                    self.assertEqual(check.summary_exit(receipt), 1)
                    self.assertIsNone(check.checked_result(receipt, self.pins, 0, first_fact=not first_fact))
                    for invalid in (
                        receipt | {"observations": prefix[:-1]},
                        receipt | {"observations": list(required[:end + 1])},
                        receipt | {"observations": list(other[:other.index("manual-listing-opened")])},
                        receipt | {"outcome": "PASS"},
                        receipt | {"reason": reason + "-injected"},
                        receipt | {"binding": "injected"},
                    ):
                        self.assertIsNone(check.checked_result(invalid, self.pins, 0, **options))

    def test_run_recover_and_summary_keep_only_the_trusted_mode_detail(self):
        for first_fact in (False, True):
            for detail in (self.detailed, self.detailed + "-injected"):
                with self.subTest(first_fact=first_fact, detail=detail), tempfile.TemporaryDirectory() as home:
                    required = check.FIRST_FACT_STEPS if first_fact else check.STEPS
                    prefix = list(required[:required.index("manual-listing-opened")])
                    cli = ["installed_packet_check"]
                    for name, value in self.pins.items():
                        cli.extend(("--" + name, value))
                    if first_fact:
                        cli.append("--first-fact")
                    captured = []

                    def refuse(_args, _pins, receipt):
                        receipt["observations"] = prefix
                        receipt["viewports"] = [{"width": 960, "height": 700}]
                        failed = check.CheckFailure("listing-evidence")
                        failed.manual_listing_public_reason = detail
                        raise failed

                    with (patch.object(check.sys, "argv", cli + ["run", "archive", "receipt"]),
                          patch.object(check, "prove_route", side_effect=refuse),
                          patch.object(check, "registered_home", return_value=Path(home)),
                          patch.object(check, "write_private_result", side_effect=lambda _, receipt: captured.append(receipt))):
                        self.assertEqual(check.main(), 0)
                    expected = detail if detail == self.detailed else "listing-evidence"
                    self.assertEqual(captured[0]["reason"], expected)
                    with (patch.object(check.sys, "argv", cli + ["recover"]),
                          patch.object(check, "registered_home", return_value=Path(home)),
                          patch.object(check, "read_private_result", return_value=captured[0]),
                          contextlib.redirect_stdout(io.StringIO()) as output):
                        self.assertEqual(check.main(), 0)
                    recovered = json.loads(output.getvalue())
                    self.assertEqual(recovered, captured[0])
                    result = Path(home) / "result.json"
                    result.write_text(json.dumps(recovered))
                    with (patch.object(check.sys, "argv", cli + ["summarize", str(result), "0"]),
                          contextlib.redirect_stdout(io.StringIO()) as output):
                        self.assertEqual(check.main(), 1)
                    self.assertEqual(json.loads(output.getvalue()), recovered)
