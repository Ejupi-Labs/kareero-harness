"""Controls for the closed-account handoff surrounding two installed draft windows."""

from copy import deepcopy
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch
from uuid import uuid4

import installed_applicant_check as applicant
import installed_company_draft_check as draft


PINS = {key: "b" * size for key, size in applicant.PIN_LENGTHS.items()} | {"fixtureSha256": "c" * 64}
VIEW = {"width": 960, "height": 700}


def example():
    return dict(goal=str(uuid4()),
                applicant={key: str(uuid4()) for key in ("applicantId", "enrollmentGeneration", "selectionGeneration")},
                companies=[{key: str(uuid4()) for key in ("request", "company", "association", "observation")}
                           for _ in range(2)],
                documents=[dict(filename="CV.pdf", fileVersionId=str(uuid4()), contentDigest=digest)
                           for digest in draft.CV_DIGESTS], originalDigest="d" * 64)


def message(item):
    return json.dumps(item, separators=(",", ":")).encode()


def output(role, line):
    selector = draft.MODULE + role
    return (f"\nrunning 1 test\ntest {selector} ... ok\n\nsuccesses:\n\n"
            f"---- {selector} stdout ----\n{line}\n\n\nsuccesses:\n    {selector}\n\n"
            "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 401 filtered out; finished in 1.71s\n\n").encode()


SEED_STAGES = (
    "invocation", "account", "owner", "unused", "goal",
    "original-writer", "original-proof", "original-save", "original-confirmation", "original-follow",
    "peer-writer", "peer-proof", "peer-save", "peer-confirmation", "peer-follow",
    "documents", "originals", "empty-histories", "handoff",
)
PREPARATION = "KAREERO_COMPANY_PREPARATION "


def seed_marks(stages=SEED_STAGES):
    return [PREPARATION + stage for stage in stages]


def failed_seed(lines):
    selector = draft.MODULE + draft.SEED
    captured = "\n".join(lines)
    return (f"\nrunning 1 test\ntest {selector} ... FAILED\n\nfailures:\n\n"
            f"---- {selector} stdout ----\n{captured}\n"
            "\nthread '<fixture>' panicked at private source location:\n"
            "private diagnostic requiring redaction\n\n\n"
            f"failures:\n    {selector}\n\n"
            "test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; "
            "401 filtered out; finished in 1.71s\n\n").encode()


class InstalledCompanyDraft(unittest.TestCase):
    def setUp(self):
        self.item = example()
        self.owner = tuple([uuid4().bytes] + [draft.UUID(value).bytes for value in self.item["applicant"].values()])

    def test_seed_binds_same_applicant_two_distinct_companies_and_two_versions_in_order(self):
        raw = message(self.item)
        self.assertEqual(draft.handoff(raw, self.owner), self.item["documents"])
        for mutation in (
            lambda v: v.update(extra="unrecognised"),
            lambda v: v["applicant"].update(applicantId=str(uuid4())),
            lambda v: v["companies"].pop(),
            lambda v: v["companies"][0].update(company=v["companies"][1]["company"]),
            lambda v: v["documents"].reverse(),
            lambda v: v["documents"][1].update(contentDigest=v["documents"][0]["contentDigest"]),
            lambda v: v["documents"][1].update(fileVersionId=v["documents"][0]["fileVersionId"]),
            lambda v: v["documents"][0].update(filename="Other.pdf"),
            lambda v: v.update(originalDigest="not a digest"),
        ):
            item = deepcopy(self.item)
            mutation(item)
            with self.assertRaises(applicant.CheckFailure):
                draft.handoff(message(item), self.owner)
        for changed in (raw + b"\n", b"{" + b'"goal":"changed",' + raw[1:], b"{" * 4097, b"[]"):
            with self.assertRaises(applicant.CheckFailure):
                draft.handoff(changed, self.owner)

    def test_only_one_complete_role_can_supply_the_private_evidence(self):
        seed = output(draft.SEED, "\n".join([*seed_marks(), draft.PREFIX + message(self.item).decode()]))
        proof = output(draft.READ, draft.CONFIRMED)
        self.assertEqual(draft.result(seed, draft.SEED), message(self.item))
        self.assertIsNone(draft.result(proof, draft.READ))
        for bad in (b"", seed, proof + proof, proof.replace(b"1 passed", b"0 passed"),
                    proof.replace(b" ... ok", b" ... FAILED"), proof.replace(draft.CONFIRMED.encode(), b"incomplete"),
                    proof.replace(b"\nsuccesses:", b"\n" + draft.CONFIRMED.encode() + b"\nsuccesses:", 1)):
            with self.assertRaises(applicant.CheckFailure):
                draft.result(bad, draft.READ)

    def test_failed_preparer_reports_only_the_next_stage_of_an_exact_prefix(self):
        for count, failed_stage in enumerate((*SEED_STAGES, "test")):
            with self.subTest(count=count):
                with self.assertRaises(applicant.CheckFailure) as failure:
                    draft.result(failed_seed(seed_marks(SEED_STAGES[:count])), draft.SEED, 101)
                self.assertEqual(str(failure.exception), "fixture-seed-" + failed_stage)
                self.assertIn(str(failure.exception), draft.ACTOR_REASONS)

    def test_follow_progress_cannot_cross_companies_or_disclose_the_native_error(self):
        admitted = SEED_STAGES.index("original-proof")
        prefix = seed_marks(SEED_STAGES[:admitted])
        for wrong in ("peer-proof", "original-save", "original-writer", "original-proof private native message"):
            with self.subTest(wrong=wrong), self.assertRaisesRegex(applicant.CheckFailure, "^fixture-seed-result$"):
                draft.result(failed_seed([*prefix, PREPARATION + wrong]), draft.SEED, 101)
        with self.assertRaisesRegex(applicant.CheckFailure, "^fixture-seed-original-proof$"):
            draft.result(failed_seed(prefix), draft.SEED, 101)

    def test_failed_preparer_may_have_only_the_two_empty_success_headings(self):
        failed = failed_seed(seed_marks()[:2])
        empty = b"successes:\n\n"
        def with_headings(contents):
            return failed.replace(b"failures:\n", contents + b"failures:\n", 1)

        for sample in (failed, with_headings(empty * 2)):
            with self.assertRaisesRegex(applicant.CheckFailure, "^fixture-seed-owner$"):
                draft.result(sample, draft.SEED, 101)
            with self.assertRaisesRegex(applicant.CheckFailure, "^fixture-seed-exit$"):
                draft.result(sample, draft.SEED, 0)
        for contents in (empty, empty * 3, empty + b"    other\n" + empty):
            with self.assertRaisesRegex(applicant.CheckFailure, "^fixture-seed-result$"):
                draft.result(with_headings(contents), draft.SEED, 101)

    def test_untrusted_or_ambiguous_seed_transcript_supplies_no_stage(self):
        first, second, third = seed_marks()[:3]
        private = draft.PREFIX + message(self.item).decode()
        marked_success = output(draft.SEED, "\n".join([*seed_marks(), private]))
        for body in ([second], [first, third], [first, first], [first, second + " substituted"],
                     [*seed_marks(), first], [first, "private text", second], [first, private],
                     [first, "KAREERO_OTHER " + "private text"], [first + " "]):
            with self.subTest(body=body[:2]):
                with self.assertRaisesRegex(applicant.CheckFailure, "^fixture-seed-result$"):
                    draft.result(failed_seed(body), draft.SEED, 101)
        for transcript in (marked_success.replace(b"\nsuccesses:", ("\n" + first + "\nsuccesses:").encode(), 1),
                           marked_success.replace(b"1 passed", b"2 passed"),
                           output(draft.SEED, "\n".join([*seed_marks()[:-1], private])),
                           output(draft.SEED, "\n".join(seed_marks())),
                           failed_seed([first]).replace(b" stdout ----", b" stderr ----"),
                           marked_success + b"a" * 32769, b""):
            with self.subTest(length=len(transcript)):
                with self.assertRaisesRegex(applicant.CheckFailure, "^fixture-seed-result$"):
                    draft.result(transcript, draft.SEED, 101)

    def test_seed_exit_and_test_report_must_agree_before_handoff_or_stage_credit(self):
        private = draft.PREFIX + message(self.item).decode()
        successful = output(draft.SEED, "\n".join([*seed_marks(), private]))
        with self.assertRaisesRegex(applicant.CheckFailure, "^fixture-seed-exit$"):
            draft.result(successful, draft.SEED, 101)
        with self.assertRaisesRegex(applicant.CheckFailure, "^fixture-seed-exit$"):
            draft.result(failed_seed(seed_marks(SEED_STAGES[:2])), draft.SEED, 0)
        self.assertEqual(draft.result(successful, draft.SEED, 0), message(self.item))
        with self.assertRaisesRegex(applicant.CheckFailure, "^fixture-verify$"):
            draft.result(output(draft.READ, draft.CONFIRMED), draft.READ, 101)

    def test_actor_reads_refusal_transcript_on_failed_process_without_retry(self):
        with tempfile.TemporaryDirectory() as root:
            home = Path(root) / "home"
            home.mkdir()
            image = home.parent / "company-fixture"
            binary = b"pinned synthetic actor"
            image.write_bytes(binary)
            image.chmod(0o550)
            actual = image.stat()
            verified = type("VerifiedActor", (), dict(
                st_mode=actual.st_mode, st_uid=0, st_gid=draft.os.getegid(), st_nlink=1))()
            environment = {key: root for key in ("HOME", "XDG_DATA_HOME", "XDG_CONFIG_HOME",
                                                  "XDG_CACHE_HOME", "XDG_STATE_HOME", "XDG_RUNTIME_DIR",
                                                  "PATH", "LANG")}

            def refuse(command, **kwargs):
                kwargs["stdout"].write(failed_seed(seed_marks(SEED_STAGES[:2])))
                return subprocess.CompletedProcess(command, 101)

            with (patch.object(draft.os, "fstat", return_value=verified),
                  patch.dict(draft.os.environ, environment, clear=True),
                  patch.object(draft.subprocess, "run", side_effect=refuse) as run):
                with self.assertRaisesRegex(applicant.CheckFailure, "^fixture-seed-owner$"):
                    draft.actor(home, {**PINS, "fixtureSha256": draft.sha(binary)}, draft.SEED)
            run.assert_called_once()

    def test_external_failure_retains_the_exact_draft_scope_until_cleanup(self):
        script = Path(__file__).with_name("run_installed_applicant.sh").read_text()
        header = script.split("run_route() (", 1)[1].split("    cleanup() {", 1)[0]
        self.assertIn("trap 'cleanup' EXIT", header)
        probe = """
prefix=kareero-draft
cleanup() {
    local status=$?
    trap - EXIT
    [[ "$stage" =~ $expected_stage ]] || exit 97
    echo "$status $route $account $unit $stage $uid $created $service"
    exit "$status"
}
run_route() (
""" + header + """
    unit=selected
    stage=/var/lib/kareero-draft.Abc0123456
    uid=42
    created=yes
    service=yes
    /usr/bin/false
)
set +e
run_route company-draft kareero-company-draft 2>&1
"""
        observed = subprocess.run(["/usr/bin/bash", "--noprofile", "--norc", "-c", probe],
                                  env={}, capture_output=True, text=True, timeout=5)
        self.assertEqual(observed.returncode, 1)
        self.assertEqual(observed.stderr, "")
        self.assertEqual(observed.stdout, "1 company-draft kareero-company-draft selected "
                         "/var/lib/kareero-draft.Abc0123456 42 yes yes\n")

    def test_modified_actor_is_refused_before_any_process_runs(self):
        with tempfile.TemporaryDirectory() as root:
            home = Path(root) / "home"
            home.mkdir()
            (home.parent / "company-fixture").write_bytes(b"not the pinned actor")
            with patch.object(draft.subprocess, "run") as run, self.assertRaises(applicant.CheckFailure):
                draft.actor(home, PINS, draft.SEED)
            run.assert_not_called()

    def test_private_note_caption_refusals_belong_only_to_the_original_writing_boundary(self):
        route = draft.ROUTE
        expected = list(applicant.required_observations(route))
        end = expected.index("company-identified") + 1
        reasons = {f"company-draft-private-note-{phase}-{detail}" for phase in ("add", "editing")
                   for detail in ("company-heading", "company-caption", "note-heading", "employer", "privacy")}
        reasons.add("company-draft-private-note-editing-description")
        receipt = applicant.new_receipt(route, PINS)
        receipt.update(outcome="FAIL", viewports=[VIEW] * 2, observations=expected[:end],
                       evidence={key: "a" * 64 for key in ("enrollment", "genesis", "originals")})
        for reason in sorted(reasons):
            with self.subTest(reason=reason):
                failed = dict(receipt, reason=reason)
                self.assertEqual(applicant.valid_receipt(failed, route, PINS, 0), failed)
                for changed in (dict(reason=reason + "-private"), dict(outcome="PASS"),
                                *(dict(observations=expected[:wrong]) for wrong in (end - 1, end + 1))):
                    self.assertIsNone(applicant.valid_receipt(failed | changed, route, PINS, 0))

    def test_cannot_publish_an_incomplete_restart_or_a_foreign_receipt(self):
        route = draft.ROUTE
        receipt = applicant.new_receipt(route, PINS)
        receipt.update(outcome="PASS", reason="complete", viewports=[VIEW] * 3,
                       observations=list(applicant.required_observations(route)),
                       evidence={key: "a" * 64 for key in applicant.required_evidence(route)})
        check = lambda row: applicant.valid_receipt(row, route, PINS, 0)
        self.assertEqual(check(receipt), receipt)
        for key in ("namesake-empty", "private-note-saved", "first-draft-saved", "second-draft-saved",
                    "original-drafts-verified", "original-note-verified", "unchanged-after-read"):
            with self.subTest(key=key):
                row = deepcopy(receipt)
                row["observations"].remove(key)
                self.assertIsNone(check(row))
        for key, value in (("fixtureSha256", "d" * 64), ("schema", "installed-applicant-route-v1"),
                           ("viewports", [VIEW, VIEW, VIEW | {"height": 701}]),
                           ("evidence", receipt["evidence"] | {"afterRead": "f" * 64}),
                           ("evidence", receipt["evidence"] | {"extra": "a" * 64}),
                           ("private", "raw text")):
            self.assertIsNone(check({**receipt, key: value}))
        self.assertIsNone(applicant.valid_receipt(receipt, "first-launch", PINS, 0))
        self.assertIsNone(applicant.valid_receipt(receipt, route, PINS, 97))
        self.assertNotIn("company-draft", applicant.ROUTES)

    def test_goal_detail_access_refusals_require_the_exact_visit_prefix(self):
        route = draft.ROUTE
        expected = list(applicant.required_observations(route))
        for visit, marker, view_count in (("writer", "writing-window", 2), ("reader", "reader-window", 3)):
            end = expected.index(marker) + 1
            keys = ("enrollment", "genesis", "originals", "saved") if visit == "reader" else (
                "enrollment", "genesis", "originals")
            for suffix in ("read", *(f"{stage}-read-{operation}" for stage in ("settle", "traverse")
                             for operation in ("desktop", "identity", "cache-owner", "role-state", "label",
                                               "content", "geometry", "children", "inventory", "unattributed"))):
                with self.subTest(visit=visit, suffix=suffix):
                    reason = f"company-draft-tree-{visit}-goal-detail-{suffix}"
                    receipt = applicant.new_receipt(route, PINS)
                    receipt.update(outcome="FAIL", reason=reason, viewports=[VIEW] * view_count,
                                   observations=expected[:end], evidence=dict.fromkeys(keys, "a" * 64))
                    self.assertEqual(applicant.valid_receipt(receipt, route, PINS, 0), receipt)
                    crossed = reason.replace(f"-{visit}-", "-reader-" if visit == "writer" else "-writer-")
                    for changed in (dict(reason=crossed), dict(reason=reason + "-private"), dict(outcome="PASS"),
                                    *(dict(observations=expected[:wrong]) for wrong in (end - 1, end + 1))):
                        self.assertIsNone(applicant.valid_receipt(receipt | changed, route, PINS, 0))
