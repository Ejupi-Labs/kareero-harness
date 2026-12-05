import hashlib
import json
from uuid import uuid4
import sqlite3
import tempfile
import unittest
from contextlib import closing
from pathlib import Path
from unittest.mock import patch

import installed_campaign_case as journey


class InstalledCase(unittest.TestCase):
    def setUp(self):
        self.case = dict(goalTitle="Synthetic baker", query="part-time bakery", sender="sender@example.invalid",
                         recipient="receiver@example.invalid", sourceUrl="https://boards.greenhouse.io/synthetic/jobs/42",
                         subject="application",body="A synthetic letter",documents=["synthetic.pdf","letter.docx"])
        self.scope = dict(goalId="g",campaignId="c",assessmentId="a",verificationId="v")

    def test_installed_readback_binds_source_rank_and_mailbox(self):
        status = {"choices":{"goals":[{"id":"g","title":self.case["goalTitle"]}]},
                  "campaigns":[{"campaignId":"c","revision":1,"plan":{"query":self.case["query"],"goalId":"g",
                      "matching":{"criteria":["hours"]},"sourcePolicy":"official_boards_v1","maxRuns":1},
                      "attempts":[{"operationId":"op","leads":[{"sourceUrl":self.case["sourceUrl"]}]}]}]}
        candidates = {"status":"shortlisted","shortlist":["a"],"candidates":[{"assessmentId":"a","verificationId":"v","sourceUrl":self.case["sourceUrl"]}]}
        posting={"applicationEmail":{"evidence":{"mailbox":self.case["recipient"]}},"sourceUrl":self.case["sourceUrl"]}
        with patch.object(journey,"campaign",side_effect=[status,candidates,posting]) as cmd:
            self.assertEqual(self.scope,journey.make_binding("cli",self.case))
            self.assertEqual([x.args[1] for x in cmd.call_args_list],["status","candidate-status","posting"])
        posting["applicationEmail"]["evidence"]["mailbox"]="other@example.invalid"
        with patch.object(journey,"campaign",side_effect=[status,candidates,posting]), self.assertRaises(ValueError):
            journey.make_binding("cli",self.case)

    def test_packet_row_uses_saved_binding_and_operation(self):
        with tempfile.TemporaryDirectory() as root:
            folder = Path(root)
            path = folder / "packets.sqlite3"
            self.case["documents"] = ["Sample CV.PDF", "Sample letter.DOCX"]
            members = []
            with closing(sqlite3.connect(folder / "career-documents.sqlite3")) as db, db:
                db.execute("CREATE TABLE document_versions(version_id,filename,format,interpretation,byte_length,"
                           "digest,bytes,parent_version_id,duplicate_of)")
                for name, role in zip(self.case["documents"], ("cv", "cover_letter"), strict=True):
                    data = name.encode()
                    (folder / name).write_bytes(data)
                    sha = hashlib.sha256(data).hexdigest()
                    version = str(uuid4())
                    db.execute("INSERT INTO document_versions VALUES(?,?,?,?,?,?,?,?,?)", (
                        version, name, Path(name).suffix[1:].lower(), "document", len(data), sha, data, None, None))
                    members.append({"filename":name, "role":role, "fileVersionId":version, "contentDigest":sha})
            members.reverse()  # The library shows the most recently imported original first.
            def save(items):
                record = json.dumps(dict(campaignId="c", assessmentId="a",
                    eligibility={"observationRevision":{"verificationId":"v"}}, members=items))
                with closing(sqlite3.connect(path)) as db, db:
                    db.execute("CREATE TABLE IF NOT EXISTS packet_selections(operation,goal,state,record,review_digest)")
                    db.execute("DELETE FROM packet_selections")
                    db.execute("INSERT INTO packet_selections VALUES('p','g','saved',?,?)",
                               (record, hashlib.sha256(record.encode()).hexdigest()))
            save(members)
            result = journey.finish_case(self.case, self.scope, path, folder)
            self.assertEqual(result["packetVersionId"], "p")
            self.assertEqual(result["documents"], ["Sample letter.DOCX", "Sample CV.PDF"])
            with self.assertRaises(ValueError):
                journey.finish_case(self.case, self.scope | {"verificationId":"changed"}, path, folder)
            with self.assertRaisesRegex(ValueError, "wrong input originals"):
                journey.finish_case(self.case | {"documents":self.case["documents"][::-1]}, self.scope, path, folder)
            for key, wrong in (("role","cv"), ("filename","unknown.docx"),
                               ("fileVersionId",str(uuid4())), ("contentDigest","0" * 64)):
                with self.subTest(key=key):
                    save([members[0] | {key: wrong}, members[1]])
                    with self.assertRaisesRegex(ValueError, "saved packet members"):
                        journey.finish_case(self.case, self.scope, path, folder)
            for wrong in (members[:1], [members[1], members[1]]):
                save(wrong)
                with self.assertRaisesRegex(ValueError, "saved packet members"):
                    journey.finish_case(self.case, self.scope, path, folder)
