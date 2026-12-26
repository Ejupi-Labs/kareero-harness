"""The isolated Linux visit must terminate cleanly before it can count."""

import json
from pathlib import Path
import unittest


HERE = Path(__file__).resolve().parent
HEAD = "a" * 40
TREE = "b" * 40
IMAGE = "c" * 64
STEPS = ("account-ready", "campaign-writer-first", "panta-writer-first",
         "campaign-inspection-first", "panta-inspection-first",
         "campaign-recorded", "panta-recorded", "final-verification")
TRACE = b"".join(f"BOUND-VISIT-2 {IMAGE} {step}\n".encode() for step in STEPS)
COUNTS = dict(actors=56, normalExits=54, plannedInterruptions=2, confirmations=12,
              busyRefusals=2, competingRefusals=2, blockedWritersCompleted=2,
              durableWinners=2, uninspectedReads=4, reservedReads=4, insideStaleRefusals=2,
              recordedOriginals=2, publicationRefusals=2, draftUpdates=4, recordedReads=8)
PASS = dict(schema="linux-confirmed-passages-v2", revision=HEAD, tree=TREE,
            executableSha256=IMAGE, outcome="PASS", lastStep=STEPS[-1], cleanup=True, counts=COUNTS)


def encode(value):
    return json.dumps(value, sort_keys=True, separators=(",", ":")).encode() + b"\n"


class BoundQualificationTests(unittest.TestCase):
    def result(self, **changes):
        from finish_bound_visit import evaluate

        inputs = dict(revision=HEAD, tree=TREE, executable=IMAGE, trace=TRACE, raw=encode(PASS),
                      status=0, cleanup="confirmed")
        payload = evaluate(**{**inputs, **changes})
        self.assertLessEqual(len(encode(payload)), 2048)
        return payload

    def incomplete(self, **changes):
        payload = self.result(**changes)
        self.assertEqual(payload["outcome"], "INCOMPLETE")
        self.assertNotIn("counts", payload)
        self.assertFalse(payload["cleanup"])
        self.assertEqual(set(payload), set(PASS) - {"counts"})
        self.assertNotIn(b"secret", encode(payload))
        return payload["lastStep"]

    def test_only_the_complete_matching_visit_with_confirmed_disposal_passes(self):
        self.assertEqual(self.result(), PASS)
        for changes in (dict(status=1), dict(status=124), dict(status=137), dict(status=False),
                        dict(cleanup="unconfirmed"), dict(cleanup="yes"), dict(raw=b""),
                        dict(raw=b"secret"), dict(raw=encode(PASS) * 2),
                        dict(raw=encode(PASS) + b" " * 2048), dict(revision="d" * 40),
                        dict(tree="e" * 40), dict(executable="f" * 64)):
            with self.subTest(changes=tuple(changes)):
                self.incomplete(**changes)
        for field in ("revision", "tree", "executable"):
            with self.subTest(field=field):
                self.incomplete(**{field: "secret"})
        for delta in (dict(cleanup=False), dict(lastStep=STEPS[1]), dict(extra="secret"),
                      dict(counts={**COUNTS, "normalExits": 44}), dict(counts={**COUNTS, "plannedInterruptions": True})):
            with self.subTest(fields=tuple(delta)):
                self.incomplete(raw=encode({**PASS, **delta}))

    def test_missing_repeated_wrong_image_or_unexpected_output_cannot_qualify(self):
        lines = TRACE.splitlines(keepends=True)
        for trace in (b"", TRACE.rstrip(), TRACE + lines[-1], TRACE + b"secret\n", b"secret\n" + TRACE,
                      lines[1] + lines[0] + b"".join(lines[2:]), TRACE.replace(IMAGE.encode(), b"f" * 64, 1),
                      TRACE.replace(b"\n", b"\r\n"), TRACE + b" " * 32768):
            with self.subTest(length=len(trace)):
                self.incomplete(trace=trace)
        partial = {**PASS, "outcome": "INCOMPLETE", "lastStep": STEPS[2], "cleanup": False}
        del partial["counts"]
        prefix = b"".join(lines[:3])
        self.assertEqual(self.incomplete(raw=encode(partial), trace=prefix, status=1), STEPS[2])
        self.assertEqual(self.incomplete(raw=b"", trace=prefix, status=137), STEPS[2])
        self.assertEqual(self.incomplete(raw=encode(partial), trace=prefix, cleanup="unconfirmed"), STEPS[2])
        self.assertEqual(self.incomplete(raw=b"", trace=lines[1], status=1), "none")

    def test_the_first_read_cannot_stand_in_for_recorded_recovery(self):
        prefix = b"".join(TRACE.splitlines(keepends=True)[:5])
        self.assertEqual(self.incomplete(trace=prefix), "panta-inspection-first")
        self.incomplete(trace=TRACE.replace(b"BOUND-VISIT-2", b"BOUND-VISIT-1"))
        self.incomplete(raw=encode({**PASS, "schema": "linux-confirmed-passages-v1"}))
        for key in ("recordedOriginals", "publicationRefusals", "draftUpdates", "recordedReads"):
            with self.subTest(key=key):
                self.incomplete(raw=encode({**PASS, "counts": {**COUNTS, key: 0}}))
        import account_bootstrap
        self.assertIn("bound_recorded_snapshot.py", account_bootstrap.BOUND)
        self.assertNotIn("bound_recorded_snapshot.py", account_bootstrap.COMMON)

    def test_only_one_fixed_job_on_the_original_dispatch_without_an_alternate_writer(self):
        runner = (HERE / "qualify_bound.sh").read_text()
        workflow = (HERE.parents[1] / ".github/workflows/check.yml").read_text()
        job = workflow.split("\n  confirmed-passages:\n", 1)[1].split("\n  saved-page-verifier-arm64:", 1)[0]
        self.assertEqual(workflow.count("run: bash tests/linux-saved-cv/qualify_bound.sh"), 1)
        self.assertIn("run: bash tests/linux-saved-cv/qualify.sh\n", workflow)
        for literal in ("github.event_name == 'workflow_dispatch'", "github.run_attempt == 1",
                        "github.repository == 'Ejupi-Labs/kareero-harness'",
                        "github.ref == 'refs/heads/feature/verify-original-saved-cv'",
                        "github.workflow_sha == github.sha", "runs-on: ubuntu-26.04", "timeout-minutes: 50",
                        "persist-credentials: false", "RUSTUP_TOOLCHAIN: 1.96.0",
                        "run: bash tests/linux-saved-cv/qualify_bound.sh\n"):
            self.assertIn(literal, job)
        self.assertNotIn("inputs.", job)
        self.assertNotIn("upload-artifact", job)
        for literal in ("$# == 0", "GITHUB_WORKFLOW_SHA", "GITHUB_RUN_ATTEMPT", "require_source",
                        "cargo metadata", "--locked --package kareero --lib --no-run", "select_artifact.py",
                        "stage_helper scope.sh", "stage_helper scope_helpers.sh", "bound-source",
                        "bound_reservation.py", "bound_receipt.py", "finish_bound_visit.py",
                        "bound_recorded_snapshot.py", "test_bound_recorded_snapshot", "linux-confirmed-passages-v2",
                        "--kill-after=5s 14m", "--mount --net --pid --fork --kill-child --ipc",
                        'sudo -n /usr/bin/test ! -e "/proc/$host_init"', "findmnt", "sha256sum"):
            self.assertIn(literal, runner)
        for forbidden in ("reorder_", "writer-images", "earlier-writer", "current-writer", "later_word_save.py"):
            self.assertNotIn(forbidden, runner)
