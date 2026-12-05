import hashlib
import json
import sqlite3
import tempfile
import unittest
from contextlib import closing
from email.message import EmailMessage
from email.policy import SMTP
from pathlib import Path
from uuid import uuid4

import installed_mail_acceptance as qa


class InstalledMailComparator(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.home = Path(work.name)
        self.db = self.home / "goal-agent.sqlite3"
        self.inbox = self.home / "inbox"
        for folder in ("new", "cur"):
            (self.inbox / folder).mkdir(parents=True)
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute("PRAGMA application_id=0x4b474153")
            db.execute("CREATE TABLE sessions (goal_id TEXT PRIMARY KEY, revision INTEGER, state TEXT)")
        self.case = {key: str(uuid4()) for key in ("goalId", "verificationId", "campaignId", "assessmentId", "packetVersionId")}
        self.case.update(sourceUrl="https://boards.greenhouse.io/example/jobs/123", sender="sender@example.invalid",
                         recipient="receiver@example.invalid", subject="Synthetic café application", body="A synthetic note.\n",
                         documents=["Sample CV.pdf", "Sample letter.docx"])
        self.case_path = self.home / "case.json"
        self.case_path.write_text(json.dumps(self.case), encoding="utf-8")
        for name in self.case["documents"]:
            (self.home / name).write_bytes(("Synthetic document for " + name).encode())
        _, self.docs, _ = qa.expected_case(self.case_path)
        self.app = {"id": str(uuid4()), "attemptId": None, "batchId": None,
                    "mandateId": None, "receipt": None}
        self.review = {
            "accountLabel": self.case["sender"],
            **{k: self.case[k] for k in ("recipient", "subject", "body")},
            "packetOperationId": self.case["packetVersionId"], "attachments": self.docs,
            "campaignMail": {**{k: self.case[k] for k in ("sourceUrl", "verificationId")},
                             "evidenceDigest": "f" * 64, "excerpt": "Send your CV to receiver@example.invalid.",
                             "packet": {**{k: self.case[k] for k in ("campaignId", "assessmentId")},
                                        "operation": {"packetVersionId": self.case["packetVersionId"], "reviewDigest": "1" * 64}}}
        }
        self.app["review"] = self.review
        self.mandate = str(uuid4())
        self.attempt = str(uuid4())

    def state(self, name):
        self.app["status"] = name
        self.app["reviewDigest"] = qa.digest(json.dumps(self.review, ensure_ascii=False, separators=(",", ":")).encode())
        session = {"goalId": self.case["goalId"], "applications": [self.app]}
        with closing(sqlite3.connect(self.db)) as db, db:
            db.execute("INSERT OR REPLACE INTO sessions VALUES (?,1,?)", (session["goalId"], json.dumps(session)))

    def capture(self, name):
        qa.capture(name, self.case_path, self.db, self.inbox, self.home)

    def prepare_to_send(self):
        self.state("review")
        self.capture("review")
        self.app["mandateId"] = self.mandate
        self.state("approved")
        self.capture("approved")
        self.app.update(attemptId=self.attempt,
                        receipt={"attemptId": self.attempt, "providerRef": "synthetic-acceptance", "settledAt": "2026-01-02T03:04:05Z"})
        self.state("sent")

    def received(self, wrong_bytes=False):
        msg = EmailMessage(policy=SMTP)
        msg["To"] = self.case["recipient"]
        msg["From"] = self.case["sender"]
        msg["Date"] = "Sat, 5 Dec 2026 10:30:00 +0000"
        msg["Message-ID"] = f"<{self.attempt}@application.kareero.local>"
        msg["Subject"] = self.case["subject"]
        msg.set_content(self.case["body"].encode(), maintype="text", subtype="plain", cte="base64")
        for name in self.case["documents"]:
            data = (self.home / name).read_bytes() + (b"tamper" if wrong_bytes else b"")
            msg.add_attachment(data, maintype="application", subtype="octet-stream", filename=name)
        return msg.as_bytes()

    def test_receipt_reopened_with_one_unchanged_message_and_original_files(self):
        self.prepare_to_send()
        raw = self.received()
        (self.inbox / "new/1").write_bytes(raw)
        self.capture("sent")
        (self.inbox / "new/1").rename(self.inbox / "cur/1")
        self.capture("cold")
        cold = json.loads((self.home / "cold.json").read_text())
        self.assertEqual(cold["receivedMessageSha256"], hashlib.sha256(raw).hexdigest())

    def test_mismatch_and_duplicate_rejected(self):
        self.prepare_to_send()
        file = self.inbox / "new/1"
        file.write_bytes(self.received(wrong_bytes=True))
        with self.assertRaisesRegex(ValueError, "received bytes"):
            self.capture("sent")
        file.write_bytes(self.received())
        (self.inbox / "cur/2").write_bytes(self.received())
        with self.assertRaisesRegex(ValueError, "multiple items"):
            self.capture("sent")

    def test_unrelated_official_assessment_and_skipped_individual_approval(self):
        self.review["campaignMail"]["packet"]["assessmentId"] = str(uuid4())
        self.state("review")
        with self.assertRaisesRegex(ValueError, "wrong official source"):
            self.capture("review")
        self.review["campaignMail"]["packet"]["assessmentId"] = self.case["assessmentId"]
        self.state("approved")
        with self.assertRaisesRegex(ValueError, "canonical version 4 ID"):
            self.capture("approved")

    def test_cover_letter_first_from_review_through_cold_receipt(self):
        self.case["documents"].reverse()
        self.case["packetReviewDigest"] = self.review["campaignMail"]["packet"]["operation"]["reviewDigest"]
        self.case_path.write_text(json.dumps(self.case), encoding="utf-8")
        self.review["attachments"] = self.docs[::-1]
        self.prepare_to_send()
        (self.inbox / "new/1").write_bytes(self.received())
        self.capture("sent")
        self.capture("cold")

    def test_review_and_received_mime_must_follow_resolved_packet_order(self):
        self.review["attachments"] = self.docs[::-1]
        self.state("review")
        with self.assertRaisesRegex(ValueError, "reviewed documents differ"):
            self.capture("review")
        self.review["attachments"] = self.docs
        self.prepare_to_send()
        self.case["documents"].reverse()
        (self.inbox / "new/1").write_bytes(self.received())
        with self.assertRaisesRegex(ValueError, "wrong received attachment"):
            self.capture("sent")

    def test_resolved_packet_digest_is_bound_to_the_review(self):
        self.case["packetReviewDigest"] = "2" * 64
        self.case_path.write_text(json.dumps(self.case), encoding="utf-8")
        self.state("review")
        with self.assertRaisesRegex(ValueError, "different saved packet review digest"):
            self.capture("review")

    def test_delivery_visible_before_individual_send_is_rejected(self):
        self.state("review")
        self.capture("review")
        self.app["mandateId"] = self.mandate
        self.state("approved")
        (self.inbox / "new/1").write_bytes(self.received())
        with self.assertRaisesRegex(ValueError, "unexpected recipient count"):
            self.capture("approved")

    def test_wrong_recipient_or_decoded_body_is_rejected(self):
        self.prepare_to_send()
        file = self.inbox / "new/1"
        file.write_bytes(self.received().replace(b"To: receiver@", b"To: other@"))
        with self.assertRaisesRegex(ValueError, "unexpected sender or recipient"):
            self.capture("sent")
        self.case["body"] = "Changed by receiver"
        file.write_bytes(self.received())
        with self.assertRaisesRegex(ValueError, "wrong received body"):
            self.capture("sent")

    def test_reopened_attempt_must_match_accepted_one(self):
        self.prepare_to_send()
        (self.inbox / "new/1").write_bytes(self.received())
        self.capture("sent")
        self.attempt = str(uuid4())
        self.app["attemptId"] = self.app["receipt"]["attemptId"] = self.attempt
        self.state("sent")
        (self.inbox / "new/1").write_bytes(self.received())
        with self.assertRaisesRegex(ValueError, "restarted application"):
            self.capture("cold")


if __name__ == "__main__":
    unittest.main()
