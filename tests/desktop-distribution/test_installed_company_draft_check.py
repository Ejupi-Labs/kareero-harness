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
        seed = output(draft.SEED, draft.PREFIX + message(self.item).decode())
        proof = output(draft.READ, draft.CONFIRMED)
        self.assertEqual(draft.result(seed, draft.SEED), message(self.item))
        self.assertIsNone(draft.result(proof, draft.READ))
        for bad in (b"", seed, proof + proof, proof.replace(b"1 passed", b"0 passed"),
                    proof.replace(b" ... ok", b" ... FAILED"), proof.replace(draft.CONFIRMED.encode(), b"incomplete"),
                    proof.replace(b"\nsuccesses:", b"\n" + draft.CONFIRMED.encode() + b"\nsuccesses:", 1)):
            with self.assertRaises(applicant.CheckFailure):
                draft.result(bad, draft.READ)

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
