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

    def test_word_launch_extension_requires_its_own_complete_closed_evidence(self):
        from finish_bound_visit import evaluate_claim

        stages = ("campaign-claim", "panta-interruption", "launch-final")
        claim_trace = b"".join(f"WORD-LAUNCH-1 {IMAGE} {step}\n".encode() for step in stages)
        counts = dict(actors=5, normalExits=4, plannedInterruptions=1, permitsConsumed=1, conversions=0)
        claim = dict(schema="linux-recorded-word-launch-v1", revision=HEAD, tree=TREE,
                     executableSha256=IMAGE, outcome="PASS", lastStep=stages[-1],
                     cleanup=True, counts=counts, confirmedPassages=PASS)
        request = dict(revision=HEAD, tree=TREE, executable=IMAGE, trace=TRACE + claim_trace,
                       raw=encode(claim), status=0, cleanup="confirmed")
        self.assertEqual(evaluate_claim(**request), claim)
        self.assertEqual(self.result(), PASS)
        for changes in (
            dict(trace=TRACE), dict(trace=claim_trace), dict(trace=TRACE + claim_trace + claim_trace),
            dict(trace=TRACE + claim_trace.replace(IMAGE.encode(), b"b" * 64, 1)),
            dict(cleanup="unconfirmed"), dict(status=1), dict(status=124), dict(raw=encode(PASS)),
            dict(raw=encode({**claim, "cleanup": 1})),
            dict(raw=encode({**claim, "counts": {**counts, "conversions": 1}})),
            dict(raw=encode({**claim, "counts": {**counts, "permitsConsumed": True}})),
            dict(raw=encode({**claim, "confirmedPassages": {**PASS, "tree": HEAD}})),
            dict(raw=encode({**claim, "hidden": "unexpected"})),
        ):
            with self.subTest(changes=tuple(changes)):
                result = evaluate_claim(**{**request, **changes})
                self.assertEqual(result["schema"], "linux-recorded-word-launch-v1")
                self.assertEqual(result["outcome"], "INCOMPLETE")
                self.assertFalse(result["cleanup"])
                self.assertNotIn("counts", result)
                self.assertNotIn("confirmedPassages", result)

    def test_launch_selector_preserves_original_deadline_after_partial_passage_visit(self):
        from bound_receipt import VISIT_DEADLINE, deadline_trace
        from finish_bound_visit import evaluate, evaluate_claim

        trace = b"".join(TRACE.splitlines(keepends=True)[:3]) + deadline_trace(IMAGE, VISIT_DEADLINE)
        failed = {key: value for key, value in PASS.items() if key != "counts"}
        failed.update(outcome="INCOMPLETE", lastStep=STEPS[2], cleanup=False, refusal=VISIT_DEADLINE)
        inputs = dict(revision=HEAD, tree=TREE, executable=IMAGE, trace=trace, raw=encode(failed),
                      status=124, cleanup="confirmed")
        self.assertEqual(evaluate(**inputs), failed)
        self.assertEqual(evaluate_claim(**inputs), failed)

    def test_launch_hold_reads_materials_owner_markers_before_payload(self):
        from unittest.mock import Mock, call
        from bound_launch_claim import expect_claim_hold

        actor = Mock()
        expect_claim_hold(actor, "a" * 64, "b" * 64, lambda: None)
        self.assertEqual(actor.mock_calls, [
            call.reply(),
            call.materials("HELD"),
            call.payload("launch-before-witness", "a" * 64, "b" * 64),
        ])

    def test_claim_release_uses_the_original_completed_reply_descriptor_probe(self):
        from unittest.mock import Mock, patch
        import bound_launch_claim as claim
        import bound_reservation as bound

        case, actor, inventory = Mock(), Mock(), {}
        with (patch.object(claim.interrupted, "verify_released"),
              patch.object(bound, "require_parent_release"),
              patch.object(bound, "require_stale_released_descriptors"),
              patch.object(claim.publication, "require_retired_descriptors") as probe):
            claim.released(case, actor, inventory)
        probe.assert_called_once_with(actor, case, "before-reply")

    def test_word_launch_carriers_join_only_the_exact_completed_row(self):
        import bound_launch_claim as claim
        import observe
        from ordinary_publication_records import canonical

        generation = "00000000-0000-4000-8000-000000000001"
        identifier = "00000000-0000-4000-8000-000000000002"
        nonce = "00000000-0000-4000-8000-000000000003"
        store = "00000000-0000-4000-8000-000000000004"
        configuration = "a" * 64
        witness = lambda inode: dict(device=3, inode=inode, handle_type=1, handle=[inode])
        reservation = dict(requested_configuration=configuration, store_witness=store, lock={"nonce": nonce})
        value = dict(generation=generation, reservation=reservation, legacy=None,
                     publicationCompletion=dict(witness=witness(10), snapshot=witness(11)))
        payload = canonical(value)
        digest = observe.digest(payload)
        original = (1, "original-operation", "original-file", "original-attempt", payload.decode(), digest, 2)
        physical = f"{identifier}\n{digest}\n{configuration}\n".encode()
        selected = witness(12)
        joined = canonical({**value, "launchClaim": {
            "id": identifier, "completionDigest": digest, "configuration": configuration, "witness": selected,
        }})
        committed = (*original[:4], joined.decode(), observe.digest(joined), 2)
        self.assertEqual(claim.verify_row((original,), (original,), physical, selected, reservation, committed=False),
                         identifier)
        self.assertEqual(claim.verify_row((original,), (committed,), physical, selected, reservation, committed=True),
                         identifier)
        for rows, raw, observed, is_committed in (
            ((original,), physical, selected, True), ((committed,), physical, selected, False),
            ((committed,), physical, witness(13), True),
            ((committed,), physical.replace(digest.encode(), b"b" * 64), selected, True),
            ((committed,), physical + b"\n", selected, True),
            ((("unrelated", *committed[1:]),), physical, selected, True),
        ):
            with self.subTest(rows=len(rows), committed=is_committed):
                with self.assertRaises(observe.Refusal):
                    claim.verify_row((original,), rows, raw, observed, reservation, committed=is_committed)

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
                        "run: bash tests/linux-saved-cv/qualify_bound.sh --recorded-launch\n"):
            self.assertIn(literal, job)
        self.assertNotIn("run: bash tests/linux-saved-cv/qualify_bound.sh\n", job)
        self.assertIn('selector=()\nif [[ $# == 1 && $1 == --recorded-launch ]]; then', runner)
        self.assertNotIn("inputs.", job)
        self.assertNotIn("upload-artifact", job)
        for literal in ("$# == 0", "GITHUB_WORKFLOW_SHA", "GITHUB_RUN_ATTEMPT", "require_source",
                        "cargo metadata", "--locked --package kareero --lib --no-run", "select_artifact.py",
                        "stage_helper scope.sh", "stage_helper scope_helpers.sh", "bound-source",
                        "bound_reservation.py", "bound_receipt.py", "finish_bound_visit.py",
                        "bound_recorded_snapshot.py", "test_bound_recorded_snapshot", "linux-confirmed-passages-v2",
                        "--kill-after=5s 26m", "--mount --net --pid --fork --kill-child --ipc",
                        'sudo -n /usr/bin/test ! -e "/proc/$host_init"', "findmnt", "sha256sum"):
            self.assertIn(literal, runner)
        for forbidden in ("reorder_", "writer-images", "earlier-writer", "current-writer", "later_word_save.py"):
            self.assertNotIn(forbidden, runner)
        self.assertNotIn("--kill-after=5s 14m", runner)

    def inputs(self, preceding, role):
        return self.refusal_inputs(preceding, "bound-actor-deadline-" + role, status=1)

    def refusal_inputs(self, preceding, category, *, status):
        prefix = b"".join(TRACE.splitlines(keepends=True)[:preceding])
        trace = prefix + f"BOUND-VISIT-2 {IMAGE} refusal {category}\n".encode()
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
            dict(trace=b"".join(lines[:-1]) + lines[-1].replace(b"BOUND-VISIT-2", b"BOUND-VISIT-1")),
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

    def run_observer(self, run=None):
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
              patch.object(bound, "run", bound.run if run is None else run)):
            status = bound.main()
        return dict(status=status, raw=output.getvalue().encode(), trace=trace.getvalue().encode())

    def test_inside_stale_and_recorded_writer_cutoffs_leave_only_the_coarse_refusal(self):
        from types import SimpleNamespace
        from unittest.mock import patch

        import bound_reservation as bound
        import visit_progress as progress

        for preceding, route, actor_name in (
            (3, "campaign", "inside-stale"), (4, "panta", "inside-stale"),
            (5, "campaign", "draft-writer"), (6, "panta", "draft-writer"),
        ):
            with self.subTest(preceding=preceding, route=route, actor=actor_name):
                def run(args, observed, mark, deadline, renew=None, sample=None):
                    for step in STEPS[:3]:
                        mark(step)
                    renew()
                    for step in STEPS[3:preceding]:
                        mark(step)
                    case = SimpleNamespace(root=args.home)
                    native = SimpleNamespace(args=args)
                    if actor_name == "inside-stale":
                        args.inspection_failure = bound.InspectionFirstFailure(route)
                        args.inspection_failure.stage("confirmed-readings", protocol=True)
                        actor = bound.actor_type()(native, case, route, "bound-inspection-first")
                        actor.deadline_phase = "inside-stale-comparison"
                    else:
                        args.inspection_failure = None
                        actor = bound.writer_actor_type()(native, case, "baseline")
                        actor.environment["KAREERO_INSPECTION_WRITER_CASE"] = "draft-save"
                    actor.launched_at = -110
                    actor.deadline = 10
                    actor.buffer = bytearray(b"buffered message\n")
                    actor.line()

                with (patch.object(progress.time, "monotonic", return_value=10),
                      patch.object(progress.signal, "setitimer")):
                    result = self.run_observer(run)
                prefix = b"".join(TRACE.splitlines(keepends=True)[:preceding])
                self.assertEqual(result["status"], 1)
                self.assertEqual(result["trace"], prefix)
                self.assertEqual(json.loads(result["raw"]), self.result(**result))
                self.assertEqual(self.incomplete(**result), STEPS[preceding - 1])

    def test_isolated_observer_reports_only_an_actual_bound_read_deadline(self):
        from types import SimpleNamespace
        from unittest.mock import MagicMock, patch

        import bound_reservation as bound

        for failure, expected in (("deadline", True), ("protocol", False)):
            with self.subTest(failure=failure):
                timer = MagicMock(deadline=100, timed_out=False)

                def run(args, observed, mark, deadline, renew=None, sample=None):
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
            ("success", len(STEPS), before, 0, None), ("success", len(STEPS), cutoff, 124, visit),
            ("before-account", 0, cutoff, 124, visit),
            ("actor", 3, before, 1, actor), ("actor", 3, cutoff, 124, visit),
            ("inspection-unwind", 3, before, 1, inspection), ("inspection-unwind", 3, cutoff, 124, visit),
            ("unlatched-exception", 3, before, 124, None),
        ):
            with self.subTest(failure=failure, moment=moment):
                now = 10.0
                renewed = False

                def run(args, observed, mark, deadline, renew=None, sample=None):
                    nonlocal now, renewed
                    self.assertEqual(deadline, 730_000_000_000)
                    now = before
                    for step in STEPS[:count]:
                        mark(step)
                        if failure == "success" and step == STEPS[2] and renew is not None:
                            renew()
                            renewed = True
                    if failure == "inspection-unwind":
                        args.inspection_failure = bound.InspectionFirstFailure("campaign")
                        try:
                            with args.inspection_failure.at("commit"):
                                raise bound.observe.Refusal("BOUND_RESERVATION")
                        finally:
                            now = moment
                            raise RuntimeError("private unwind failure")
                    now = before + 720 - (cutoff - moment) if renewed else moment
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
                self.assertEqual(len(timer.call_args_list), 3 if renewed else 2)
                for arm in timer.call_args_list[:-1]:
                    self.assertEqual(arm.args[0], progress.signal.ITIMER_REAL)
                    self.assertAlmostEqual(arm.args[1], 720.0)
                self.assertEqual(timer.call_args_list[-1], call(progress.signal.ITIMER_REAL, 0))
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

                def run(args, observed, mark, deadline, renew=None, sample=None):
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

        def run(args, observed, mark, deadline, renew=None, sample=None):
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

    def run_midpoint_visit(self, *, change=None, midpoint=729.5, terminal=1449.499,
                           interrupt=False, recorded_timeout=None):
        from types import SimpleNamespace
        from unittest.mock import patch

        import bound_reservation as bound
        import ordinary_publication as publication
        import visit_progress as progress

        now = 10.0
        visits, preparations, checks = [], [], []
        image, namespaces = (8, 84), {"mnt": "synthetic original"}
        actual = {}
        candidates = {}
        earlier = None
        timer_calls = []
        setitimer = progress.signal.setitimer

        def arm(which, seconds):
            timer_calls.append((which, seconds))
            if interrupt and not seconds:
                setitimer(which, 0)

        def principal():
            checks.append(("principal", len(visits)))
            if len(visits) == 2 and change == "principal":
                raise bound.observe.Refusal("ORDINARY_GATE")

        def no_actors():
            checks.append(("retired", len(visits)))
            if len(visits) == 2 and change == "active actor":
                raise bound.observe.Refusal("ORDINARY_RETIREMENT")

        def installed(executable, executable_digest):
            nonlocal now
            self.assertEqual((executable, executable_digest), (Path("/synthetic/image"), IMAGE))
            checks.append(("image", len(visits)))
            if len(visits) == 2:
                now = midpoint
                if change == "image":
                    return (8, 85)
            if len(visits) == 4:
                now = terminal
            return image

        def verify_retained(home, uid, earlier_roots, names, specimen_count):
            self.assertEqual((home, uid, earlier_roots), (Path("/synthetic"), 61001, {}))
            checks.append(("retained", specimen_count))
            expected = set(actual)
            if len(visits) == 2 and change == "unexpected root on disk":
                expected.add("synthetic additional root")
            bound.observe.require(type(names) is set and names == expected and len(names) == specimen_count,
                                  "ORDINARY_STATE")

        def physical(root, uid, *, physical=False):
            self.assertEqual((root.parent, uid, physical), (Path("/synthetic"), 61001, True))
            checks.append(("physical", len(visits)))
            current = actual[root.name]
            if len(visits) == 2 and change == "altered physical contents":
                return {**current, bound.observe.MATERIALS: current[bound.observe.MATERIALS]._replace(sha256="d" * 64)}
            return current.copy()

        def add_preparation(ordinal):
            for family in (publication.PUBLISHED_SAVE_COUNTS, publication.INSPECTION_COUNTS):
                for key, count in family.items():
                    native.report[key] += count // 4
            native.report["inspectionSuppressedReplies"] += int(ordinal % 2 == 0)
            native.report["inspectionReplayRefusals"] += int(ordinal % 2 == 1)

        def prepare(route, journeys):
            nonlocal earlier
            preparations.append(route)
            checks.append(("prepare", len(visits)))
            earlier = journeys
            ordinal = len(preparations)
            key = f"00000000-0000-4000-8000-{ordinal:012x}"
            generation = f"00000000-0000-4000-8000-{100 + ordinal:012x}"
            root = Path("/synthetic") / (bound.observe.PUBLICATION_PREFIX + key)
            entries = tuple(bound.observe.Entry(leaf < 2, 8, 100 * ordinal + leaf, 0o700 if leaf < 2 else 0o600,
                                                1, 0 if leaf < 2 else 1, IMAGE, (8, ordinal, leaf))
                            for leaf in range(3))
            inventory = dict(zip(("", bound.observe.WORKSPACE, bound.observe.MATERIALS), entries))
            provision = encode({"generation": generation})
            inventory[publication.INSPECTION_PROVISION] = bound.observe.Entry(
                False, 8, 100 * ordinal + 3, 0o600, 1, len(provision), bound.observe.digest(provision), (8, ordinal, 3))
            journey = bound.observe.Journey((8, 100 * ordinal + 1), (8, 100 * ordinal + 2),
                                           f"goal-{ordinal}", f"draft-{ordinal}",
                                           *[tuple(f"{kind}-{ordinal}-{n}" for n in range(4))
                                             for kind in ("operation", "version", "token")])
            journeys.append(journey)
            native.inspection_generations.add(generation)
            native.specimen_identities.add(publication.identity(entries[0]))
            actual[root.name] = inventory.copy()
            add_preparation(ordinal)

            def read(leaf, limit):
                self.assertEqual(leaf, publication.INSPECTION_PROVISION)
                self.assertGreaterEqual(limit, len(provision))
                return provision

            return SimpleNamespace(root=root, last=inventory.copy(), read=read), journey

        def compete(owned, case, route, order, journey, deadline, allowances):
            nonlocal now
            self.assertIs(owned, native)
            self.assertIs(journey, earlier[-1])
            visits.append((route, order, deadline))
            first = order == "writer-first"
            native.report["boundActors"] += 3 if first else 4
            native.report["reservationWriterActors"] += 2 if first else 1
            native.report["confirmations"] += 3
            if first:
                native.report["busyRefusals"] += 1
                native.report["uninspectedReads"] += 2
            else:
                native.report["competingRefusals"] += 1
                native.report["blockedWritersCompleted"] += 1
                native.report["durableWinners"] += 1
                native.report["reservedReads"] += 2
                native.report["insideStaleRefusals"] += 1
                native.report["plannedInterruptions"] += int(route == "panta")
            for number in range(11):
                native.identities.add((100 * len(visits) + number, 200 * len(visits) + number))
            native.retained[case.root.name] = case.last
            if len(visits) == 2:
                now = midpoint - 1
                if change == "missing journey":
                    earlier.pop()
                elif change == "repeated journey":
                    earlier[-1] = earlier[0]
                elif change == "crossed journeys":
                    earlier.reverse()
                elif change == "missing generation":
                    native.inspection_generations.pop()
                elif change == "crossed originals":
                    left, right = native.retained
                    native.retained[left], native.retained[right] = native.retained[right], native.retained[left]
                elif change == "missing original":
                    native.retained.pop(case.root.name)
                elif change == "missing actor":
                    native.identities.pop()
                elif change in native.report:
                    native.report[change] += 1
            if len(visits) == 3 and change == "late unwind":
                owned.args.inspection_failure.stage("commit", protocol=True)
                try:
                    raise bound.BoundActorDeadline("producer", route="campaign", phase="commit", cutoff="command")
                finally:
                    now = terminal
                    raise bound.observe.Refusal("ORDINARY_RETIREMENT")
            if len(visits) == 3 and interrupt:
                import os

                now = terminal
                actor = bound.actor_type()(native, case, route, "bound-inspection-first")
                read_fd, write_fd = os.pipe()
                with os.fdopen(read_fd, "rb") as reader, os.fdopen(write_fd, "wb"):
                    actor.process = SimpleNamespace(stdout=reader)
                    actor.deadline = now + 0.5
                    if len(timer_calls) == 2:
                        setitimer(progress.signal.ITIMER_REAL, 0.1)
                    try:
                        actor.read_more()
                    except progress.VisitTimeout:
                        checks.append(("blocking read interrupted", len(visits)))
                        raise
                self.fail("the second visit deadline did not interrupt the read")

            if not first and change != "missing producer grant":
                latest = bound.current_request_digest(route, "confirmed", IMAGE, {"entry": case.root.name})
                producer = bound.actor_type()(native, case, route, "bound-inspection-first")
                producer.launched_at = now
                producer.deadline = now + 120
                producer.point = "confirmations-ready"
                producer.identity = (100 * len(visits), 200 * len(visits))
                producer.process = SimpleNamespace(
                    poll=lambda: None, stdin=SimpleNamespace(write=len, flush=lambda: None))
                producer.buffer = bytearray(
                    f"INSPECTION stale-refused -\nINSPECTION sibling-refused -\nINSPECTION current {latest}\n",
                    "ascii",
                )
                with patch.object(publication.Actor, "attest"):
                    allowances.confirm(route, producer, latest, lambda: None)
            if not first:
                candidate = object()
                candidates[route] = (case, journey, candidate)
                return candidate
            return None

        def record(owned, case, route, journey, candidate, deadline):
            nonlocal now
            self.assertIs(owned, native)
            self.assertEqual((case, journey, candidate), candidates[route])
            self.assertEqual(deadline, visits[-1][-1])
            checks.append(("recorded", route, deadline))
            native.report["boundActors"] += 4
            native.report["reservationWriterActors"] += 2
            native.report["plannedInterruptions"] += int(route == "panta")
            native.report["publicationRefusals"] += 1
            native.report["recordedOriginals"] += 1
            native.report["draftUpdates"] += 2
            native.report["recordedReads"] += 4
            for number in range(6):
                native.identities.add((500 + len(native.identities), number))
            if route == recorded_timeout:
                now = deadline / 1_000_000_000

        native = SimpleNamespace(principal=principal, no_actors=no_actors, prepare_inspection=prepare,
                                 identities=set(), specimen_identities=set(), retained={})

        def create(args, checked_image, checked_namespaces, observed, _progress):
            self.assertEqual((checked_image, checked_namespaces), (image, namespaces))
            native.args, native.report, native.image, native.namespaces = args, observed, checked_image, checked_namespaces
            return native

        with (patch.object(progress.time, "monotonic", side_effect=lambda: now),
              patch.object(progress.signal, "setitimer", side_effect=arm),
              patch.object(bound.observe, "isolation", return_value=namespaces) as isolate,
              patch.object(bound.observe, "installed_image", installed),
              patch.object(bound.observe, "verify_retained", verify_retained),
              patch.object(bound.observe, "snapshot", physical),
              patch.object(publication, "Run", create), patch.object(bound, "run_case", compete),
              patch.object(bound, "run_recorded_case", record)):
            result = self.run_observer()
        isolate.assert_called_once()
        return result, visits, preparations, checks, timer_calls

    def test_only_the_fully_verified_midpoint_starts_one_fresh_allowance_for_both_cases(self):
        result, visits, preparations, checks, arms = self.run_midpoint_visit()
        self.assertEqual(preparations, ["campaign", "panta", "campaign", "panta"])
        self.assertEqual(visits, [("campaign", "writer-first", 730_000_000_000),
                                  ("panta", "writer-first", 730_000_000_000),
                                  ("campaign", "inspection-first", 1_449_500_000_000),
                                  ("panta", "inspection-first", 1_449_500_000_000)])
        self.assertEqual([seconds for _, seconds in arms], [720, 720, 0])
        third_preparation = checks.index(("prepare", 2))
        for check in ("principal", "retired", "retained", "physical", "image"):
            self.assertIn((check, 2), checks[:third_preparation])
        self.assertEqual(checks[:third_preparation].count(("physical", 2)), 2)
        self.assertEqual([check for check in checks if check[0] == "recorded"], [
            ("recorded", "campaign", 1_449_500_000_000), ("recorded", "panta", 1_449_500_000_000),
        ])
        self.assertEqual(result, dict(status=0, raw=encode(PASS), trace=TRACE))
        self.assertEqual(self.result(**result), PASS)

    def test_midpoint_counters_cannot_replace_the_inspection_producer_grant(self):
        result, visits, preparations, _, _ = self.run_midpoint_visit(change="missing producer grant")
        self.assertEqual(preparations, ["campaign", "panta", "campaign"])
        self.assertEqual(len(visits), 3)
        self.assertEqual(result["status"], 1)
        self.assertEqual(self.incomplete(**result), STEPS[2])

    def test_missing_crossed_or_live_midpoint_evidence_refuses_before_inspection_first(self):
        import ordinary_publication as publication

        for change in (*publication.PUBLISHED_SAVE_COUNTS, *publication.INSPECTION_COUNTS,
                       "principal", "active actor", "image", "unexpected root on disk",
                       "altered physical contents", "missing journey", "repeated journey", "crossed journeys",
                       "missing generation", "crossed originals", "missing original", "missing actor",
                       "boundActors", "reservationWriterActors", "confirmations", "busyRefusals",
                       "uninspectedReads", "plannedInterruptions", "competingRefusals", "blockedWritersCompleted",
                       "durableWinners", "reservedReads", "insideStaleRefusals", "recordedOriginals",
                       "publicationRefusals", "draftUpdates", "recordedReads"):
            with self.subTest(change=change):
                result, visits, preparations, _, arms = self.run_midpoint_visit(change=change)
                self.assertEqual(preparations, ["campaign", "panta"])
                self.assertEqual(len(visits), 2)
                self.assertEqual([seconds for _, seconds in arms], [720, 0])
                self.assertEqual(result["status"], 1)
                self.assertEqual(self.incomplete(**result), STEPS[2])
                self.assertEqual(json.loads(result["raw"]), self.result(**result))

    def test_equality_at_either_cutoff_and_late_unwind_use_the_group_refusal(self):
        for parameters, prefix, expected_arms, prepared in (
            (dict(midpoint=730.0), 3, [720, 0], 2),
            (dict(terminal=1449.5), 5, [720, 720, 0], 4),
            (dict(recorded_timeout="campaign"), 5, [720, 720, 0], 4),
            (dict(recorded_timeout="panta"), 6, [720, 720, 0], 4),
            (dict(terminal=1449.5, change="late unwind"), 3, [720, 720, 0], 3),
        ):
            with self.subTest(parameters=parameters):
                result, _, preparations, _, arms = self.run_midpoint_visit(**parameters)
                expected, receipt = self.refusal_inputs(prefix, "bound-visit-deadline", status=124)
                self.assertEqual(result, expected)
                self.assertEqual(self.result(**result), receipt)
                self.assertEqual([seconds for _, seconds in arms], expected_arms)
                self.assertEqual(len(preparations), prepared)
                self.assertEqual(self.incomplete(**result, cleanup="unconfirmed"), STEPS[prefix - 1])

    def test_the_second_group_alarm_interrupts_a_real_actor_read(self):
        result, visits, _, checks, arms = self.run_midpoint_visit(terminal=1449.5, interrupt=True)
        self.assertIn(("blocking read interrupted", 3), checks)
        self.assertEqual(visits[-1], ("campaign", "inspection-first", 1_449_500_000_000))
        self.assertEqual([seconds for _, seconds in arms], [720, 720, 0])
        expected, receipt = self.refusal_inputs(3, "bound-visit-deadline", status=124)
        self.assertEqual(result, expected)
        self.assertEqual(self.result(**result), receipt)

    def test_a_missing_early_or_repeated_grant_cannot_advance_past_its_prefix(self):
        from unittest.mock import patch

        import visit_progress as progress

        for action, prefix in (("missing", 3), ("early", 2), ("repeated", 3)):
            with self.subTest(action=action):
                def run(args, observed, mark, deadline, renew=None, sample=None):
                    for step in STEPS[:prefix]:
                        mark(step)
                    if action != "missing" and renew is not None:
                        renew()
                        if action == "repeated":
                            renew()
                    for step in STEPS[prefix:]:
                        mark(step)
                    observed.update(COUNTS)

                with (patch.object(progress.time, "monotonic", return_value=10.0),
                      patch.object(progress.signal, "setitimer") as timer):
                    result = self.run_observer(run)
                self.assertEqual(result["status"], 1)
                self.assertEqual(result["trace"], b"".join(TRACE.splitlines(keepends=True)[:prefix]))
                self.assertEqual(self.incomplete(**result), STEPS[prefix - 1])
                self.assertEqual(len(timer.call_args_list), 3 if action == "repeated" else 2)

    def test_guard_first_failure_requires_matching_route_stage_and_both_retired_streams(self):
        lines = TRACE.splitlines(keepends=True)
        for preceding, route in ((3, "campaign"), (4, "panta")):
            for stage, kind in (("prepare-original", "check"), ("materials-hold", "protocol"),
                                ("proposal-payload", "protocol"), ("held-locks", "check"),
                                ("cold-first", "check"), ("cold-second", "check")):
                with self.subTest(route=route, stage=stage):
                    category = f"inspection-first-{route}-{stage}-{kind}"
                    prefix = b"".join(lines[:preceding])
                    suffix = f"BOUND-VISIT-2 {IMAGE} refusal {category}\n".encode()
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
                        dict(trace=prefix + suffix.replace(b"BOUND-VISIT-2", b"BOUND-VISIT-1")),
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
