import hashlib
import json
from pathlib import Path
import subprocess
import tempfile
import unittest

from check import CASES, InvalidCheck, qualify


def git(checkout, *cmd):
    return subprocess.run(["git", "-C", str(checkout), *cmd], check=True,
                          capture_output=True, text=True, timeout=15).stdout.strip()


class ReleaseQualificationTest(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.directory = Path(temporary.name)
        self.checkout = self.directory / "source"
        self.checkout.mkdir()
        git(self.checkout, "init", "-q")
        (self.checkout / "source.txt").write_text("synthetic source", encoding="utf-8")
        git(self.checkout, "add", "source.txt")
        git(self.checkout, "-c", "user.name=Fixture", "-c", "user.email=fixture@example.invalid", "-c", "commit.gpgsign=false", "commit", "-qm", "Fixture")
        assembly = {"revision": git(self.checkout, "rev-parse", "HEAD"), "tree": git(self.checkout, "rev-parse", "HEAD^{tree}")}
        self.matrix = {"version": 1, "assembly": assembly, "artifacts": {}, "journeys": {}}
        for name in ("desktop", "companion"):
            self.matrix["artifacts"][name] = self.pin(name + ".bin", name.encode())
        self.originals = {}
        for case, steps in CASES.items():
            if case == "windows-standard-window":
                continue
            descriptor = {"profile": case + "-fixture", "desktop": "desktop", "receipts": {}}
            if case == "returning-applicant":
                descriptor["companion"] = "companion"
            self.matrix["journeys"][case] = descriptor
            for step, (method, rules) in steps.items():
                facts = {name: {"id": "synthetic-id", "digest": "1" * 64, "positive": 1}.get(rule, rule)
                         for name, rule in rules.items()}
                if case == "response-loss":
                    facts.update(attempt="other-attempt", cold_attempt="other-attempt")
                receipt = {"step": step, "tree": assembly["tree"], "desktop_sha256": self.matrix["artifacts"]["desktop"]["sha256"],
                           "companion_sha256": self.matrix["artifacts"]["companion"]["sha256"] if method == "paired-browser" else None,
                           "profile": descriptor["profile"], "method": method, "status": "pass", "facts": facts}
                self.originals[case, step] = receipt
                self.receipt(case, step, receipt)

    def pin(self, name, content):
        (self.directory / name).write_bytes(content)
        return {"path": name, "sha256": hashlib.sha256(content).hexdigest()}

    def receipt(self, case, step, receipt):
        self.matrix["journeys"][case]["receipts"][step] = self.pin(case + "-" + step + ".json", json.dumps(receipt).encode())

    def run_check(self):
        path = self.directory / "matrix.json"
        path.write_text(json.dumps(self.matrix), encoding="utf-8")
        return qualify(self.checkout, path)

    def change(self, case, step, **delta):
        self.receipt(case, step, {**self.originals[case, step], **delta})

    def test_complete_assembly_passes_and_optional_window_is_unmeasured(self):
        result = self.run_check()
        self.assertEqual(result["status"], "pass")
        self.assertEqual(result["journeys"]["windows-standard-window"]["installed-window"], "not-measured")
        self.assertNotIn("synthetic-id", json.dumps(result))

    def test_missing_and_failed_steps_remain_distinct(self):
        self.matrix["journeys"]["returning-applicant"]["receipts"].pop("link-cold")
        self.assertEqual(self.run_check()["status"], "incomplete")
        self.change("career-change", "comparison-cold", status="failed")
        self.assertEqual(self.run_check()["status"], "failed")

    def test_receipt_from_another_tree_or_artifact_is_refused(self):
        for delta in ({"tree": "0" * 40}, {"desktop_sha256": "0" * 64}, {"profile": "different"}):
            self.change("returning-applicant", "link-cold", **delta)
            with self.assertRaisesRegex(InvalidCheck, "receipt_binding"):
                self.run_check()

    def test_simulation_cannot_qualify_browser_send(self):
        self.change("returning-applicant", "browser-send", method="simulated-browser")
        with self.assertRaisesRegex(InvalidCheck, "receipt_method"):
            self.run_check()

    def test_browser_receipt_changes_do_not_qualify_cold_return(self):
        case, step = "returning-applicant", "defer-cold"
        self.change(case, step, facts={**self.originals[case, step]["facts"], "receipt": "new-receipt"})
        with self.assertRaisesRegex(InvalidCheck, "journey_identity_mismatch"):
            self.run_check()

    def test_empty_or_repeated_tool_and_second_post_are_refused(self):
        examples = (("local-model", "nonempty-tool", "matches", 0),
                    ("local-model", "nonempty-tool", "tool_calls", 2),
                    ("controlled-application", "accepted-cold", "posts", 2))
        for case, step, field, invalid in examples:
            original = self.originals[case, step]
            self.change(case, step, facts={**original["facts"], field: invalid})
            with self.assertRaisesRegex(InvalidCheck, "receipt_facts"):
                self.run_check()
            self.receipt(case, step, original)

    def test_local_reply_must_use_the_exact_result_and_survive_cold_return(self):
        case, step = "local-model", "local-reply-cold"
        original = self.originals[case, step]
        for field, invalid in (("seen_result", "2" * 64), ("cold_reply", "2" * 64), ("useful_reply", False)):
            self.change(case, step, facts={**original["facts"], field: invalid})
            with self.assertRaises(InvalidCheck):
                self.run_check()
        self.change(case, step, method="controlled-desktop")
        with self.assertRaisesRegex(InvalidCheck, "receipt_method"):
            self.run_check()

    def test_local_model_accepts_the_separate_ordinary_desktop_artifact(self):
        artifact = self.pin("ordinary-desktop.bin", b"ordinary desktop")
        self.matrix["artifacts"]["ordinary-desktop"] = artifact
        self.matrix["journeys"]["local-model"]["desktop"] = "ordinary-desktop"
        for step in CASES["local-model"]:
            self.change("local-model", step, desktop_sha256=artifact["sha256"])
        self.assertEqual(self.run_check()["status"], "pass")
        self.matrix["journeys"]["response-loss"]["desktop"] = "ordinary-desktop"
        with self.assertRaisesRegex(InvalidCheck, "continuation_build_changed"):
            self.run_check()

    def test_accepted_attachments_and_response_loss_are_bound(self):
        accepted = self.originals["controlled-application", "accepted-cold"]
        self.change("controlled-application", "accepted-cold", facts={**accepted["facts"], "cover_docx": "2" * 64})
        with self.assertRaisesRegex(InvalidCheck, "journey_identity_mismatch"):
            self.run_check()
        self.receipt("controlled-application", "accepted-cold", accepted)
        original = self.originals["response-loss", "uncertain-cold"]
        attempt = accepted["facts"]["attempt"]
        self.change("response-loss", "uncertain-cold", facts={**original["facts"], "attempt": attempt, "cold_attempt": attempt})
        with self.assertRaisesRegex(InvalidCheck, "application_attempt_reused"):
            self.run_check()

    def test_artifact_and_receipt_hashes_are_verified(self):
        self.matrix["artifacts"]["desktop"]["sha256"] = "0" * 64
        with self.assertRaisesRegex(InvalidCheck, "artifact_digest"):
            self.run_check()
        self.matrix["artifacts"]["desktop"] = self.pin("desktop.bin", b"desktop")
        self.matrix["journeys"]["response-loss"]["receipts"]["uncertain-cold"]["sha256"] = "0" * 64
        with self.assertRaisesRegex(InvalidCheck, "receipt_digest"):
            self.run_check()

    def test_profile_reuse_and_dirty_checkout_are_refused(self):
        profile = self.matrix["journeys"]["career-change"]["profile"]
        self.matrix["journeys"]["career-change"]["profile"] = "returning-applicant-fixture"
        with self.assertRaisesRegex(InvalidCheck, "profile_reused"):
            self.run_check()
        self.matrix["journeys"]["career-change"]["profile"] = profile
        with (self.checkout / "unexpected.txt").open("x", encoding="utf-8") as untracked:
            untracked.write("unexpected input")
        with self.assertRaisesRegex(InvalidCheck, "checkout_modified"):
            self.run_check()
        (self.checkout / "unexpected.txt").unlink()
        (self.checkout / "source.txt").write_text("changed", encoding="utf-8")
        with self.assertRaisesRegex(InvalidCheck, "checkout_modified"):
            self.run_check()


    def test_duplicate_steps_in_serialized_matrix_are_refused(self):
        path = self.directory / "matrix.json"
        path.write_text('{"journeys":{"returning-applicant":{},"returning-applicant":{}}}', encoding="utf-8")
        with self.assertRaisesRegex(InvalidCheck, "duplicate_json_key"):
            qualify(self.checkout, path)


if __name__ == "__main__":
    unittest.main()
