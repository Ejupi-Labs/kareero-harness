import hashlib
import json
import secrets
import sqlite3
import tempfile
import unittest
import uuid
from concurrent.futures import ThreadPoolExecutor
from contextlib import closing
from pathlib import Path
from unittest.mock import patch

from controlled_portal_checkpoints import complete_human_step, handle_portal, initialize_portal, operator_main


class PortalCheckpointTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.file = Path(temp.name) / "applications.sqlite3"
        self.attempt, self.preview = str(uuid.uuid4()), str(uuid.uuid4())
        self.payload = hashlib.sha256(b"owned synthetic application").hexdigest()
        self.proof = secrets.token_hex(32)
        self.verifier = hashlib.sha256(bytes.fromhex(self.proof)).hexdigest()
        self.scope = {"previewId": self.preview, "payloadSha256": self.payload}
        with closing(sqlite3.connect(self.file)) as db:
            initialize_portal(db)

    def call(self, operation, body=None, method=None, attempt=None):
        path = f"/attempts/{attempt or self.attempt}/portal/{operation}"
        method = method or {"status": "GET", "enrollment": "PUT", "verify": "POST"}.get(operation, "POST")
        db = sqlite3.connect(self.file)
        try:
            return handle_portal(db, method, path, {} if body is None else body)
        finally:
            db.close()

    def test_exact_attempt_survives_reopen_lost_responses_and_human_step(self):
        self.assertEqual(self.call("status")[1]["state"], "unregistered")
        self.assertEqual(self.call("verify", self.scope | {"proof": self.proof})[0], 409)
        for _ in range(2):
            self.assertEqual(self.call("enrollment", self.scope | {"verifier": self.verifier})[1]["state"], "enrolled")
        self.assertEqual(self.call("verify", self.scope | {"proof": secrets.token_hex(32)})[0], 403)
        with closing(sqlite3.connect(self.file)) as db:
            self.assertEqual(complete_human_step(db, self.attempt, self.preview, self.payload)[0], 409)
        for _ in range(2):
            self.assertEqual(self.call("verify", self.scope | {"proof": self.proof})[1]["state"], "humanStepRequired")
        for operation in ["human", "complete", "submit"]:
            self.assertEqual(self.call(operation, self.scope)[0], 404)
        with closing(sqlite3.connect(self.file)) as db:
            self.assertEqual(complete_human_step(db, self.attempt, str(uuid.uuid4()), self.payload)[0], 409)
            for _ in range(2):
                self.assertEqual(complete_human_step(db, self.attempt, self.preview, self.payload)[1]["state"], "ready")
            self.assertEqual(db.execute("SELECT COUNT(*) FROM portal_challenges").fetchone()[0], 1)
            self.assertNotIn(self.proof, str(list(db.iterdump())))
        done = self.call("status")[1]
        self.assertEqual(done, self.scope | {"attemptId": self.attempt, "state": "ready"})
        self.assertEqual(self.call("enrollment", self.scope | {"verifier": self.verifier})[1], done)
        self.assertEqual(self.call("verify", self.scope | {"proof": self.proof})[1], done)
        self.assertNotIn(self.verifier, json.dumps(done))

    def test_mismatched_approval_other_attempt_and_competing_enrollment(self):
        alternate = secrets.token_hex(32)
        with ThreadPoolExecutor(max_workers=2) as executor:
            codes = list(executor.map(lambda value: self.call("enrollment", self.scope | {"verifier": value})[0],
                                      [self.verifier, alternate]))
        self.assertEqual(sorted(codes), [200, 409])
        self.assertEqual(self.call("verify", self.scope | {"proof": self.proof, "previewId": str(uuid.uuid4())})[0], 409)
        other = str(uuid.uuid4())
        self.assertEqual(self.call("verify", self.scope | {"proof": self.proof}, attempt=other)[0], 409)
        self.assertEqual(self.call("status", attempt=other)[1]["state"], "unregistered")
        self.assertEqual(self.call("status")[1]["state"], "enrolled")

    def test_closed_wire_has_no_secrets_in_results(self):
        for op, method, body, expected in [
            ("status", "POST", {}, 405), ("status", "GET", {"proof": self.proof}, 400),
            ("enrollment", "PUT", self.scope | {"verifier": self.verifier, "credential": self.proof}, 400),
            ("verify", "POST", self.scope | {"proof": "wrong"}, 400),
        ]:
            code, result = self.call(op, body, method)
            self.assertEqual(code, expected)
            self.assertNotIn(self.proof, json.dumps(result))
        with closing(sqlite3.connect(self.file)) as db:
            self.assertIsNone(handle_portal(db, "POST", "/applications", {}))
            self.assertEqual(db.execute("SELECT COUNT(*) FROM portal_challenges").fetchone()[0], 0)

    def test_operator_reads_the_bound_human_step_and_requires_explicit_confirmation(self):
        args = ["--state",str(self.file.parent),"--attempt-id",self.attempt]
        with patch("builtins.print") as output, patch("builtins.input", return_value="cancel"):
            self.assertEqual(operator_main(args),1)
            self.call("enrollment", self.scope | {"verifier": self.verifier})
            self.call("verify", self.scope | {"proof": self.proof})
            self.assertEqual(operator_main(args),1)
            self.assertEqual(self.call("status")[1]["state"],"humanStepRequired")
        rendered = " ".join(str(entry) for entry in output.call_args_list)
        for value in (self.attempt,self.preview,self.payload):
            self.assertIn(value,rendered)
        self.assertNotIn(self.proof,rendered)
        self.assertNotIn(self.verifier,rendered)
        with patch("builtins.print"), patch("builtins.input", return_value="confirm"):
            self.assertEqual(operator_main(args),0)
        self.assertEqual(self.call("status")[1]["state"],"ready")


if __name__ == "__main__":
    unittest.main()
