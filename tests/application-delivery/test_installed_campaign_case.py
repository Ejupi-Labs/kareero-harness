import json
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
        self.scope = dict(goalId="g",campaignId="c",assessmentId="a",verificationId="v",
                          candidateTitle="Synthetic baker position")

    def test_installed_readback_binds_source_rank_and_mailbox(self):
        status = {"choices":{"goals":[{"id":"g","title":self.case["goalTitle"]}]},
                  "campaigns":[{"campaignId":"c","revision":1,"plan":{"query":self.case["query"],"goalId":"g",
                      "matching":{"criteria":["hours"]},"sourcePolicy":"official_boards_v1","maxRuns":1},
                      "attempts":[{"operationId":"op","leads":[{"sourceUrl":self.case["sourceUrl"]}]}]}]}
        candidates = {"status":"shortlisted","shortlist":["a"],"candidates":[{"assessmentId":"a","verificationId":"v","sourceUrl":self.case["sourceUrl"],
                      "title":self.scope["candidateTitle"]}]}
        posting={"applicationEmail":{"evidence":{"mailbox":self.case["recipient"]}},"sourceUrl":self.case["sourceUrl"]}
        with patch.object(journey,"campaign",side_effect=[status,candidates,posting]) as cmd:
            self.assertEqual(self.scope,journey.make_binding("cli",self.case))
            self.assertEqual([x.args[1] for x in cmd.call_args_list],["status","candidate-status","posting"])
        posting["applicationEmail"]["evidence"]["mailbox"]="other@example.invalid"
        with patch.object(journey,"campaign",side_effect=[status,candidates,posting]), self.assertRaises(ValueError):
            journey.make_binding("cli",self.case)

    def test_packet_row_uses_saved_binding_and_operation(self):
        with tempfile.TemporaryDirectory() as root:
            path=Path(root)/"packets.sqlite3"
            with closing(sqlite3.connect(path)) as db, db:
                db.execute("CREATE TABLE packet_selections(operation TEXT,goal TEXT,state TEXT,record TEXT)")
                record=dict(campaignId="c",assessmentId="a",eligibility={"observationRevision":{"verificationId":"v"}})
                db.execute("INSERT INTO packet_selections VALUES('p','g','saved',?)",(json.dumps(record),))
            self.assertEqual(journey.finish_case(self.case,self.scope,path)["packetVersionId"],"p")
            with self.assertRaises(ValueError):
                journey.finish_case(self.case,self.scope | {"verificationId":"changed"},path)
