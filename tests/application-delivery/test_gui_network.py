import base64
import collections
import hashlib
import json
import shutil
import threading
import pathlib
import tempfile
import unittest
import urllib.error
import urllib.request
import urllib.parse
from email import policy
from email.parser import BytesParser
from http.server import ThreadingHTTPServer
from unittest.mock import patch

import test_installed_mail_acceptance as comparator_tests
import installed_campaign_case
from run_campaign_network import SUBMIT
from run_gui_network import GuiReceiver, completed_dom_phases, last_dom_checkpoint


class GuiCampaignBindingTests(unittest.TestCase):
    def test_dom_proof_requires_single_send_and_passive_receipt_on_another_launch(self):
        steps = [("return_to_today", "press"), ("research_open_goal", "press"), ("research_open_goal", "goal_detail"),
                 ("run_search_once", "press"), ("run_search_once", "heading"),
                 ("send_once", "press"), ("send_once", "text")]
        first = [{"instance": "first", "seq": i, "stage": stage, "action": action, "status": "done"}
                 for i, (stage, action) in enumerate(steps, 1)]
        first[2]["page"] = "detail-ready"
        cold = [{"instance": "cold", "seq": i, "stage": stage, "action": action, "status": "done"} for i, (stage, action) in
                enumerate([("cold_today","heading"), ("cold_open_goal","press"), ("cold_open_goal","goal_detail"),
                           ("cold_open_agent","press"), ("cold_open_agent","heading"), ("cold_readback","text")], 1)]
        cold[2]["page"] = "detail-ready"
        receipt = {"controlMode": "uia_then_dom", "domControls": first + cold}
        self.assertTrue(completed_dom_phases(receipt))
        reordered = [r | {"seq": i} for i, r in enumerate([cold[0], *cold[3:5], *cold[1:3], cold[5]], 1)]
        for rows in (first, first+cold[:-1], first+reordered, first[:-1]+cold, first+cold[:2]+[cold[2] | {"page":"today"}]+cold[3:],
                     first+cold[:-1]+[cold[-1] | {"action":"press"}], first+cold[:-1]+[cold[-1] | {"status":"uncertain"}]):
            self.assertFalse(completed_dom_phases(receipt | {"domControls": rows}))

    def test_dom_last_checkpoint_survives_timeout_with_closed_page_only(self):
        first = {"instance":"first","seq":1,"stage":"return_to_today","action":"press","status":"done"}
        cold = {"instance":"cold","seq":1,"stage":"cold_open_goal","action":"goal_detail","status":"requested"}
        with tempfile.TemporaryDirectory() as work:
            root = pathlib.Path(work)
            ui = root / "ui"; ui.mkdir()
            source = root / "dom-cold"; source.mkdir()
            (ui / "dom-checkpoint.json").write_text(json.dumps([first, cold | {"label":"private title"}]))
            observation = source / "page-1.json"
            observation.write_text(json.dumps({"seq":1, "page":"loading", "feedback":"private text"}))
            self.assertEqual(last_dom_checkpoint({}, ui), cold | {"page":"loading"})
            observation.write_text(json.dumps({"seq":2, "page":"today"}))
            self.assertEqual(last_dom_checkpoint({}, ui), cold)
            observation.write_text(json.dumps({"seq":1, "page":"private text"}))
            self.assertEqual(last_dom_checkpoint({}, ui), cold)
            failed = cold | {"status":"unavailable", "page":"missing"}
            self.assertEqual(last_dom_checkpoint({"domControls":[first, failed | {"title":"private"}]}, ui), failed)

    def test_exact_row_title_comes_from_the_single_verified_candidate(self):
        publication = "https://boards.greenhouse.io/synthetic/jobs/42"
        case = {"goalTitle":"Goal", "query":"part-time bakery", "sourceUrl":publication,
                "pickerLabel":"Synthetic picker label", "recipient":"hiring@example.invalid"}
        campaign = {"campaignId":"campaign", "revision":1, "plan":{"goalId":"goal", "query":case["query"],
                    "matching":True, "sourcePolicy":"official_boards_v1", "maxRuns":1},
                    "attempts":[{"operationId":"attempt", "leads":[{"sourceUrl":publication}]}]}
        status = {"choices":{"goals":[{"id":"goal", "title":case["goalTitle"]}]},"campaigns":[campaign]}
        candidate = {"sourceUrl":publication, "title":"Native candidate title", "assessmentId":"assessment", "verificationId":"verification"}
        state = {"status":"shortlisted","shortlist":["assessment"],"candidates":[candidate]}
        posting = {"sourceUrl":publication,"applicationEmail":{"evidence":{"mailbox":case["recipient"]}}}
        with patch.object(installed_campaign_case, "campaign", side_effect=[status, state, posting]):
            self.assertEqual(installed_campaign_case.make_binding("installed-cli", case)["candidateTitle"], candidate["title"])
        state["candidates"] = [candidate | {"sourceUrl":publication + "/wrong"}]
        with patch.object(installed_campaign_case, "campaign", side_effect=[status, state, posting]):
            with self.assertRaisesRegex(ValueError, "different shortlisted publication"):
                installed_campaign_case.make_binding("installed-cli", case)


class GuiNetworkReceiverTests(unittest.TestCase):
    def setUp(self):
        fixture = comparator_tests.InstalledMailComparator()
        fixture.setUp()
        self.addCleanup(fixture.doCleanups)
        self.fixture = fixture
        ui = fixture.home / "ui"
        ui.mkdir()
        shutil.copyfile(fixture.case_path, ui / "reviewed-case.json")
        for folder in ("new", "cur"):
            (fixture.home / "mail" / folder).mkdir(parents=True)
        fixture.prepare_to_send()
        shutil.copyfile(fixture.home / "approved.json", ui / "approved.json")
        fixture.app["receipt"] = None
        fixture.state("uncertain")
        self.server = ThreadingHTTPServer(("127.0.0.1", 0), GuiReceiver)
        self.server.work = self.server.profile = fixture.home
        self.server.counts = collections.Counter()
        self.server.errors = []
        self.server.provider_ref = self.server.mime_digest = None
        self.server.authenticated = None
        self.server.access_issued = False
        self.addCleanup(self.server.server_close)
        thread = threading.Thread(target=self.server.serve_forever)
        thread.start()
        self.addCleanup(thread.join)
        self.addCleanup(self.server.shutdown)
        token = urllib.parse.urlencode({"refresh_token":"synthetic-refresh","client_id":"synthetic.apps.googleusercontent.com","grant_type":"refresh_token"}).encode()
        with urllib.request.urlopen("http://127.0.0.1:" + str(self.server.server_port) + "/token", token, timeout=5) as reply:
            self.assertEqual(json.load(reply)["access_token"], "synthetic-access")
        request = urllib.request.Request("http://127.0.0.1:" + str(self.server.server_port) + "/userinfo",
                                         headers={"Authorization":"Bearer synthetic-access"})
        with urllib.request.urlopen(request, timeout=5) as reply:
            self.assertTrue(json.load(reply)["email_verified"])

    def send(self, raw):
        content = json.dumps({"raw":base64.urlsafe_b64encode(raw).decode().rstrip("=")}).encode()
        request = urllib.request.Request("http://127.0.0.1:" + str(self.server.server_port) + SUBMIT,
                                         data=content, headers={"Authorization":"Bearer synthetic-access"})
        with urllib.request.urlopen(request, timeout=5) as response:
            return json.load(response)["id"]

    def test_receipt_requires_actual_bytes_of_one_message(self):
        raw = self.fixture.received()
        reference = self.send(raw)
        self.assertEqual(self.server.provider_ref, reference)
        self.assertEqual(self.server.mime_digest, hashlib.sha256(raw).hexdigest())
        self.assertEqual((self.fixture.home / "mail/new/received.eml").read_bytes(), raw)
        with self.assertRaises(urllib.error.HTTPError) as failure:
            self.send(raw)
        failure.exception.close()
        self.assertEqual(self.server.counts[("POST", SUBMIT)], 2)

    def test_mismatched_attachment_is_never_acknowledged(self):
        with self.assertRaises(urllib.error.HTTPError) as failure:
            self.send(self.fixture.received(wrong_bytes=True))
        failure.exception.close()
        self.assertIsNone(self.server.provider_ref)
        self.assertIn("wrong received bytes", self.server.errors)

    def test_api_raw_without_from_is_refused_even_with_a_verified_account(self):
        message = BytesParser(policy=policy.SMTP).parsebytes(self.fixture.received())
        del message["From"]
        with self.assertRaises(urllib.error.HTTPError) as failure:
            self.send(message.as_bytes())
        failure.exception.close()
        self.assertIsNone(self.server.provider_ref)
        self.assertIn("missing or duplicated message header", self.server.errors)

    def test_receiver_envelope_must_match_the_reviewed_sender(self):
        raw = self.fixture.received()
        self.send(raw)
        folder = self.fixture.home / "mail"
        compare = comparator_tests.qa.check_recipient
        envelope = folder / "authenticated-envelope.json"
        self.assertEqual(compare(folder, self.fixture.case, self.fixture.docs, self.fixture.attempt, envelope), hashlib.sha256(raw).hexdigest())
        altered = json.loads(envelope.read_bytes()) | {"sender":"other@example.invalid"}
        envelope.write_text(json.dumps(altered), encoding="utf-8")
        with self.assertRaisesRegex(ValueError, "receiver envelope"):
            compare(folder, self.fixture.case, self.fixture.docs, self.fixture.attempt, envelope)
