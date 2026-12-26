"""The isolated Linux visit must terminate cleanly before it can count."""

import json
from pathlib import Path
import unittest


HERE = Path(__file__).resolve().parent
HEAD = "a" * 40
TREE = "b" * 40
IMAGE = "c" * 64
STEPS = ("account-ready", "campaign-writer-first", "panta-writer-first",
         "campaign-inspection-first", "panta-inspection-first", "final-verification")
TRACE = b"".join(f"BOUND-VISIT-1 {IMAGE} {step}\n".encode() for step in STEPS)
COUNTS = dict(actors=44, normalExits=43, plannedInterruptions=1, confirmations=12,
              busyRefusals=2, competingRefusals=2, blockedWritersCompleted=2,
              durableWinners=2, uninspectedReads=4, reservedReads=4)
PASS = dict(schema="linux-confirmed-passages-v1", revision=HEAD, tree=TREE,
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
                        "--kill-after=5s 14m", "--mount --net --pid --fork --kill-child --ipc",
                        'sudo -n /usr/bin/test ! -e "/proc/$host_init"', "findmnt", "sha256sum"):
            self.assertIn(literal, runner)
        for forbidden in ("reorder_", "writer-images", "earlier-writer", "current-writer", "later_word_save.py"):
            self.assertNotIn(forbidden, runner)

    def inputs(self, preceding, role):
        return self.refusal_inputs(preceding, "bound-actor-deadline-" + role, status=1)

    def refusal_inputs(self, preceding, category, *, status):
        prefix = b"".join(TRACE.splitlines(keepends=True)[:preceding])
        trace = prefix + f"BOUND-VISIT-1 {IMAGE} refusal {category}\n".encode()
        receipt = {key: value for key, value in PASS.items() if key != "counts"}
        receipt.update(outcome="INCOMPLETE", cleanup=False, refusal=category,
                       lastStep=STEPS[preceding - 1] if preceding else "none")
        return dict(trace=trace, status=status, raw=encode(receipt)), receipt

    def test_visit_deadline_needs_both_complete_streams_status_and_outer_disposal(self):
        for preceding in range(len(STEPS) + 1):
            with self.subTest(preceding=preceding):
                inputs, receipt = self.refusal_inputs(preceding, "bound-visit-deadline", status=124)
                self.assertEqual(self.result(**inputs), receipt)

        inputs, receipt = self.refusal_inputs(3, "bound-visit-deadline", status=124)
        trace = inputs["trace"]
        raw = inputs["raw"]
        first, second, third, refusal = trace.splitlines(keepends=True)
        for changes in (
            dict(status=0), dict(status=1), dict(status=137), dict(status=True), dict(status="124"),
            dict(cleanup="unconfirmed"), dict(trace=b""), dict(trace=trace.rstrip()),
            dict(trace=first + second + third), dict(trace=trace + b"\x00"), dict(trace=trace + refusal),
            dict(trace=trace + TRACE.splitlines(keepends=True)[3]), dict(trace=trace + b" " * 32768),
            dict(trace=second + first + third + refusal), dict(trace=first + third + refusal),
            dict(trace=first + second + third + refusal.replace(IMAGE.encode(), b"d" * 64)),
            dict(trace=trace.replace(b"bound-visit-deadline", b"bound-actor-deadline-producer")),
            dict(raw=b""), dict(raw=raw.rstrip()), dict(raw=b" " + raw), dict(raw=raw + b"\x00"),
            dict(raw=raw + raw), dict(raw=encode(PASS)), dict(raw=encode({**receipt, "counts": COUNTS})),
            dict(raw=encode({**receipt, "cleanup": True})), dict(raw=encode({**receipt, "lastStep": STEPS[1]})),
            dict(raw=encode({**receipt, "revision": "d" * 40})), dict(raw=encode({**receipt, "tree": "d" * 40})),
            dict(raw=encode({**receipt, "executableSha256": "d" * 64})),
            dict(raw=encode({**receipt, "refusal": "inspection-first-campaign-commit-check"})),
        ):
            with self.subTest(fields=tuple(changes)):
                self.incomplete(**{**inputs, **changes})
        self.assertEqual(self.result(), PASS)

    def test_exact_actor_failure_requires_its_preceding_case_and_eligible_role(self):
        for preceding in range(1, 5):
            for role in ("producer", "writer", "cold-reader", "competitor"):
                with self.subTest(preceding=preceding, role=role):
                    inputs, receipt = self.inputs(preceding, role)
                    if (preceding < 3 and role == "competitor") or (preceding >= 3 and role == "producer"):
                        self.incomplete(**inputs)
                    else:
                        self.assertEqual(self.result(**inputs), receipt)

    def test_named_producer_cutoff_requires_the_exact_route_status_and_independent_disposal(self):
        for preceding, route, phase, cutoff in (
            (3, "campaign", "commit", "command"),
            (3, "campaign", "completion", "read"),
            (4, "panta", "interruption", "verify"),
            (4, "panta", "retirement", "wait"),
        ):
            category = f"bound-actor-deadline-producer-{route}-{phase}-{cutoff}"
            inputs, receipt = self.refusal_inputs(preceding, category, status=1)
            with self.subTest(category=category):
                self.assertEqual(self.result(**inputs), receipt)
                trace = inputs["trace"]
                raw = inputs["raw"]
                for change in (
                    dict(cleanup="unconfirmed"), dict(status=0), dict(status=124), dict(status=True),
                    dict(raw=raw.rstrip()), dict(raw=raw + b"{}"), dict(raw=encode(PASS)),
                    dict(raw=encode({**receipt, "counts": COUNTS})),
                    dict(raw=encode({**receipt, "cleanup": True})),
                    dict(raw=encode({**receipt, "tree": "d" * 40})),
                    dict(trace=trace + b"extra\n"), dict(trace=trace + trace.splitlines(keepends=True)[-1]),
                    dict(trace=trace.replace(IMAGE.encode(), b"d" * 64)),
                    dict(raw=encode({**receipt, "refusal": category + "-extra"})),
                ):
                    self.incomplete(**{**inputs, **change})
                for wrong in (preceding - 1, preceding + 1):
                    moved, _ = self.refusal_inputs(wrong, category, status=1)
                    self.incomplete(**moved)

    def test_malformed_ambiguous_moved_or_unretired_deadlines_withhold_the_category(self):
        inputs, receipt = self.inputs(3, "competitor")
        trace, raw = inputs["trace"], inputs["raw"]
        lines = trace.splitlines(keepends=True)
        for changes in (
            dict(status=0), dict(status=124), dict(status=137), dict(status=True),
            dict(cleanup="unconfirmed"), dict(raw=b""), dict(raw=raw.rstrip()),
            dict(raw=b" " + raw), dict(raw=raw + b"{}"), dict(raw=raw + b"\n"),
            dict(raw=encode(PASS)), dict(raw=encode({**receipt, "cleanup": True})),
            dict(raw=encode({**receipt, "counts": COUNTS})),
            dict(raw=encode({**receipt, "lastStep": STEPS[1]})),
            dict(raw=encode({**receipt, "revision": "d" * 40})),
            dict(raw=encode({**receipt, "tree": "d" * 40})),
            dict(raw=encode({**receipt, "executableSha256": "d" * 64})),
            dict(trace=trace.rstrip()), dict(trace=trace + b"secret\n"),
            dict(trace=trace + lines[-1]), dict(trace=trace.replace(b"competitor", b"producer")),
            dict(trace=b"".join([lines[1], lines[0], *lines[2:]])),
            dict(trace=b"".join([*lines[:-1], lines[-1].replace(IMAGE.encode(), b"d" * 64)])),
            dict(trace=b"".join(lines[:-1])), dict(trace=TRACE + lines[-1]),
        ):
            with self.subTest(fields=tuple(changes)):
                self.incomplete(**{**inputs, **changes})
        for preceding, role in ((0, "producer"), (5, "producer"), (6, "producer"), (3, "ordinary")):
            with self.subTest(preceding=preceding, role=role):
                refused, _ = self.inputs(preceding, role)
                self.incomplete(**refused)
        self.incomplete(trace=TRACE + lines[-1])

    def test_final_entry_passes_through_the_actual_process_status(self):
        from contextlib import redirect_stdout
        from io import StringIO
        from tempfile import TemporaryDirectory
        from unittest.mock import patch
        import sys

        import finish_bound_visit as finish

        with TemporaryDirectory() as directory:
            root = Path(directory)
            for inputs, receipt in (self.inputs(4, "cold-reader"),
                                    self.refusal_inputs(4, "bound-visit-deadline", status=124)):
                (root / "observer.json").write_bytes(inputs["raw"])
                (root / "scope.log").write_bytes(inputs["trace"])
                for status, expected in (("1", 1), ("124", 124), ("137", 137), ("0124", None)):
                    with self.subTest(status=status, category=receipt["refusal"]), redirect_stdout(StringIO()) as output:
                        with (patch.object(sys, "argv", ["finish_bound_visit", directory, HEAD, TREE, IMAGE,
                                                          status, "confirmed"]),
                              patch.object(finish, "evaluate", wraps=finish.evaluate) as evaluate):
                            self.assertEqual(finish.main(), 1)
                        self.assertEqual(evaluate.call_args.kwargs["status"], expected)
                        result = json.loads(output.getvalue())
                        if expected == inputs["status"]:
                            self.assertEqual(result, receipt)
                        else:
                            self.assertEqual(result["outcome"], "INCOMPLETE")
                            self.assertNotIn("refusal", result)
                            self.assertNotIn("counts", result)
                            self.assertFalse(result["cleanup"])

    def run_observer(self, run):
        from contextlib import redirect_stderr, redirect_stdout
        from io import BytesIO, StringIO
        from unittest.mock import patch
        import sys

        import bound_reservation as bound

        source = f"revision {HEAD}\ntree {TREE}\n".encode()
        argv = ["bound_reservation", "--executable", "/synthetic/image", "--home", "/synthetic",
                "--gate", "/synthetic/gate", "--uid", "61001", "--gid", "61001", "--digest", IMAGE]
        with (redirect_stdout(StringIO()) as output, redirect_stderr(StringIO()) as trace,
              patch.object(sys, "argv", argv), patch.object(Path, "open", return_value=BytesIO(source)),
              patch.object(bound, "run", run)):
            status = bound.main()
        return dict(status=status, raw=output.getvalue().encode(), trace=trace.getvalue().encode())

    def test_isolated_observer_reports_only_an_actual_bound_read_deadline(self):
        from types import SimpleNamespace
        from unittest.mock import MagicMock, patch

        import bound_reservation as bound

        for failure, expected in (("deadline", True), ("protocol", False)):
            with self.subTest(failure=failure):
                timer = MagicMock(deadline=100, timed_out=False)

                def run(args, observed, mark, deadline):
                    for step in STEPS[:3]:
                        mark(step)
                    actor = bound.actor_type()(SimpleNamespace(args=args), SimpleNamespace(root=args.home),
                                               "campaign", "bound-cold-empty")
                    actor.deadline = 0
                    actor.eof = failure == "protocol"
                    actor.read_more()

                with patch("visit_progress.VisitProgress", return_value=timer):
                    result = self.run_observer(run)
                inputs, receipt = self.inputs(3, "cold-reader")
                if not expected:
                    inputs["raw"] = encode({key: value for key, value in receipt.items() if key != "refusal"})
                    inputs["trace"] = b"".join(TRACE.splitlines(keepends=True)[:3])
                self.assertEqual(result, inputs)

    def test_observer_uses_the_latched_visit_clock_through_unwinding_and_completion(self):
        from unittest.mock import call, patch

        import bound_reservation as bound
        import visit_progress as progress

        before, cutoff = 729.999, 730.0
        visit = "bound-visit-deadline"
        actor = "bound-actor-deadline-producer-campaign-commit-command"
        inspection = "inspection-first-campaign-commit-check"
        for failure, count, moment, status, reason in (
            ("success", 6, before, 0, None), ("success", 6, cutoff, 124, visit),
            ("before-account", 0, cutoff, 124, visit),
            ("actor", 3, before, 1, actor), ("actor", 3, cutoff, 124, visit),
            ("inspection-unwind", 3, before, 1, inspection), ("inspection-unwind", 3, cutoff, 124, visit),
            ("unlatched-exception", 3, before, 124, None),
        ):
            with self.subTest(failure=failure, moment=moment):
                now = 10.0

                def run(args, observed, mark, deadline):
                    nonlocal now
                    self.assertEqual(deadline, 730_000_000_000)
                    now = before
                    for step in STEPS[:count]:
                        mark(step)
                    if failure == "inspection-unwind":
                        args.inspection_failure = bound.InspectionFirstFailure("campaign")
                        try:
                            with args.inspection_failure.at("commit"):
                                raise bound.observe.Refusal("BOUND_RESERVATION")
                        finally:
                            now = moment
                            raise RuntimeError("private unwind failure")
                    now = moment
                    if failure == "actor":
                        raise bound.BoundActorDeadline("producer", route="campaign", phase="commit", cutoff="command")
                    if failure == "unlatched-exception":
                        raise progress.VisitTimeout()
                    if failure == "before-account":
                        mark(STEPS[0])
                    observed.update(COUNTS)

                with (patch.object(progress.time, "monotonic", side_effect=lambda: now),
                      patch.object(progress.signal, "setitimer") as timer):
                    result = self.run_observer(run)
                self.assertEqual(timer.call_args_list, [call(progress.signal.ITIMER_REAL, 720.0),
                                                         call(progress.signal.ITIMER_REAL, 0)])
                if reason is not None:
                    expected, receipt = self.refusal_inputs(count, reason, status=status)
                    self.assertEqual(result, expected)
                    self.assertEqual(self.result(**result), receipt)
                elif status == 0:
                    self.assertEqual(result, dict(status=0, raw=encode(PASS), trace=TRACE))
                    self.assertEqual(self.result(**result), PASS)
                else:
                    self.assertEqual(result["status"], status)
                    self.assertEqual(json.loads(result["raw"]), self.result(**result))
                    self.assertEqual(self.incomplete(**result), STEPS[count - 1])

    def test_first_producer_cutoff_survives_teardown_failure_until_the_visit_clock_latches(self):
        import subprocess
        from types import SimpleNamespace
        from unittest.mock import MagicMock, patch

        import bound_reservation as bound
        import ordinary_publication as publication
        import visit_progress as progress

        for unwind, status, reason in (
            (729.999, 1, "bound-actor-deadline-producer-campaign-commit-command"),
            (730, 124, "bound-visit-deadline"),
        ):
            with self.subTest(unwind=unwind):
                now = 10

                def run(args, observed, mark, deadline):
                    nonlocal now
                    now = 725
                    for step in STEPS[:3]:
                        mark(step)
                    args.inspection_failure = bound.InspectionFirstFailure("campaign")
                    args.inspection_failure.stage("commit", protocol=True)
                    actor = bound.actor_type()(SimpleNamespace(args=args), SimpleNamespace(root=args.home),
                                               "campaign", "bound-inspection-first")
                    actor.deadline = 725
                    actor.process = MagicMock(pid=41)
                    actor.process.poll.return_value = None

                    def forced_wait(*, timeout):
                        nonlocal now
                        self.assertEqual(timeout, 5)
                        now = unwind
                        raise subprocess.TimeoutExpired("synthetic", timeout)

                    actor.process.wait.side_effect = forced_wait
                    try:
                        actor.reply(phase="commit")
                    except BaseException as error:
                        actor.__exit__(type(error), error, error.__traceback__)
                        raise
                    self.fail("the expired command ran")

                with (patch.object(progress.time, "monotonic", side_effect=lambda: now),
                      patch.object(progress.signal, "setitimer"),
                      patch.object(publication.os, "killpg")):
                    result = self.run_observer(run)
                expected, _ = self.refusal_inputs(3, reason, status=status)
                self.assertEqual(result, expected)
                self.incomplete(**result, cleanup="unconfirmed")

    def test_visit_alarm_interrupts_an_actual_blocking_bound_actor_read(self):
        import os
        import time
        from types import SimpleNamespace
        from unittest.mock import patch

        import bound_reservation as bound
        import visit_progress as progress

        def run(args, observed, mark, deadline):
            for step in STEPS[:3]:
                mark(step)
            actor = bound.actor_type()(SimpleNamespace(args=args), SimpleNamespace(root=args.home),
                                       "campaign", "bound-cold-reserved")
            read_fd, write_fd = os.pipe()
            with os.fdopen(read_fd, "rb") as reader, os.fdopen(write_fd, "wb"):
                actor.process = SimpleNamespace(stdout=reader)
                actor.deadline = time.monotonic() + 2
                actor.read_more()
            self.fail("the visit deadline did not interrupt the read")

        with patch.object(progress, "ORIGINAL_SECONDS", 0.1):
            result = self.run_observer(run)
        expected, receipt = self.refusal_inputs(3, "bound-visit-deadline", status=124)
        self.assertEqual(result, expected)
        self.assertEqual(self.result(**result), receipt)
        self.assertEqual(self.incomplete(**result, cleanup="unconfirmed"), STEPS[2])

    def test_guard_first_failure_requires_matching_route_stage_and_both_retired_streams(self):
        lines = TRACE.splitlines(keepends=True)
        for preceding, route in ((3, "campaign"), (4, "panta")):
            for stage, kind in (("prepare-original", "check"), ("materials-hold", "protocol"),
                                ("proposal-payload", "protocol"), ("held-locks", "check"),
                                ("cold-first", "check"), ("cold-second", "check")):
                with self.subTest(route=route, stage=stage):
                    category = f"inspection-first-{route}-{stage}-{kind}"
                    prefix = b"".join(lines[:preceding])
                    suffix = f"BOUND-VISIT-1 {IMAGE} refusal {category}\n".encode()
                    receipt = {key: value for key, value in PASS.items() if key != "counts"}
                    receipt.update(outcome="INCOMPLETE", cleanup=False, refusal=category,
                                   lastStep=STEPS[preceding - 1])
                    inputs = dict(trace=prefix + suffix, status=1, raw=encode(receipt))
                    self.assertEqual(self.result(**inputs), receipt)
                    for changes in (
                        dict(status=0), dict(status=124), dict(status=137), dict(cleanup="unconfirmed"),
                        dict(raw=b""), dict(raw=inputs["raw"].rstrip()), dict(raw=encode(PASS)),
                        dict(raw=encode({**receipt, "counts": COUNTS})),
                        dict(raw=encode({**receipt, "cleanup": True})),
                        dict(raw=encode({**receipt, "tree": "d" * 40})),
                        dict(trace=prefix), dict(trace=prefix + suffix * 2),
                        dict(trace=prefix + suffix.replace(IMAGE.encode(), b"d" * 64)),
                        dict(trace=b"".join(lines[:2]) + suffix),
                        dict(trace=b"".join(lines[:7 - preceding]) + suffix),
                        dict(trace=TRACE + suffix),
                    ):
                        self.incomplete(**{**inputs, **changes})
                    invalid = category.replace(stage, "unknown-stage")
                    self.incomplete(**{**inputs, "trace": prefix + suffix.replace(category.encode(), invalid.encode()),
                                       "raw": encode({**receipt, "refusal": invalid})})
        self.assertEqual(self.result(), PASS)
