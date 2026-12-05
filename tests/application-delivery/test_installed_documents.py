import hashlib
import json
import pathlib
import sqlite3
import tempfile
import unittest
import uuid
import zipfile
from contextlib import closing
from xml.etree import ElementTree

from installed_documents import NAMES, create_originals, one_original, snapshot
from run_installed_documents import REQUIRED, launch_diagnostics, result, two_closed_payloads


class FixtureTests(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = pathlib.Path(work.name)
        self.case = {"goalTitle":"Synthetic goal", "aim":"Synthetic aim"}
        create_originals(self.root)

    def test_synthetic_files_are_structural_and_reproducible(self):
        pdf = (self.root / NAMES[0]).read_bytes()
        offset = int(pdf.split(b"startxref\n")[1].splitlines()[0])
        self.assertTrue(pdf[offset:].startswith(b"xref\n"))
        with zipfile.ZipFile(self.root / NAMES[1]) as archive:
            for name in ("_rels/.rels", "[Content_Types].xml", "word/document.xml"):
                ElementTree.fromstring(archive.read(name))
        second = self.root / "second"
        second.mkdir()
        create_originals(second)
        for name in NAMES:
            self.assertEqual((self.root / name).read_bytes(), (second / name).read_bytes())

    def test_observer_rejects_different_originals_and_does_not_create_missing_stores(self):
        with self.assertRaises(sqlite3.OperationalError):
            snapshot(self.root, self.root, self.case)
        self.assertFalse((self.root / "goals.sqlite3").exists())
        goal = str(uuid.uuid4())
        with closing(sqlite3.connect(self.root / "goals.sqlite3")) as db, db:
            db.execute("create table goals(id,title,aim)")
            db.execute("insert into goals values(?,?,?)", (goal, *self.case.values()))
        with closing(sqlite3.connect(self.root / "career-documents.sqlite3")) as db, db:
            db.execute("create table document_versions(version_id,filename,format,interpretation,byte_length,digest,bytes,parent_version_id,duplicate_of)")
            for name in NAMES:
                data = (self.root / name).read_bytes()
                db.execute("insert into document_versions values(?,?,?,?,?,?,?,?,?)", (str(uuid.uuid4()), name, name.split(".")[-1],
                           "document", len(data), hashlib.sha256(data).hexdigest(), data, None, None))
        self.assertEqual(snapshot(self.root, self.root, self.case)["goalId"], goal)
        (self.root / NAMES[0]).write_bytes(b"changed")
        with self.assertRaisesRegex(ValueError, "original_bytes"):
            snapshot(self.root, self.root, self.case)

    def test_individual_observer_separates_exact_absent_and_ambiguous_documents(self):
        case = self.case | {"documents":NAMES}
        self.assertEqual(one_original(self.root, self.root, case, NAMES[0]), "ABSENT")
        database = self.root / "career-documents.sqlite3"
        data = (self.root / NAMES[0]).read_bytes()
        with closing(sqlite3.connect(database)) as db, db:
            db.execute("create table document_versions(version_id,filename,format,interpretation,byte_length,digest,bytes,parent_version_id,duplicate_of)")
            row = (str(uuid.uuid4()), NAMES[0], "pdf", "document", len(data), hashlib.sha256(data).hexdigest(), data, None, None)
            db.execute("insert into document_versions values(?,?,?,?,?,?,?,?,?)", row)
        db_hash = hashlib.sha256(database.read_bytes()).digest()
        self.assertEqual(one_original(self.root, self.root, case, NAMES[0]), "EXACT")
        self.assertEqual(one_original(self.root, self.root, case, NAMES[1]), "ABSENT")
        self.assertEqual(hashlib.sha256(database.read_bytes()).digest(), db_hash)
        with closing(sqlite3.connect(database)) as db, db:
            db.execute("insert into document_versions values(?,?,?,?,?,?,?,?,?)", row)
        with self.assertRaisesRegex(ValueError, "original_count"):
            one_original(self.root, self.root, case, NAMES[0])

    def test_ui_and_byte_observations_can_disagree_without_discarding_the_result(self):
        observed = {"format":"PDF","point":"check_returned","feedback":"UNCONFIRMED","savedRow":False,
                    "checkRequested":True,"store":"EXACT","filename":"omit"}
        (self.root / "import-checkpoint.json").write_text(json.dumps([observed]), encoding="utf-8")
        self.assertEqual(launch_diagnostics({}, self.root)["imports"],
                         [{key:value for key, value in observed.items() if key != "filename"}])

    def test_control_checkpoint_preserves_an_uncertain_action_and_omits_raw_context(self):
        heading = {"ordinal": 1, "stage": "campaign_search", "operation": "FIND", "kind": "Heading",
                   "pattern": "NONE", "point": "found", "enabledMatches": 2}
        click = {"ordinal": 2, "stage": "send_once", "operation": "PRESS", "kind": "Button",
                 "pattern": "INVOKE", "point": "requested", "enabledMatches": 1}
        (self.root / "control-checkpoint.json").write_text(json.dumps([
            heading | {"name": "raw heading"},
            click | {"desktopPid": 234, "sid": "raw user"},
        ]), encoding="utf-8")
        self.assertEqual(launch_diagnostics({}, self.root)["controls"], [heading, click])
        final = {"controls": [heading, click | {"point": "returned"}]}
        self.assertEqual(launch_diagnostics(final, self.root)["controls"][-1]["point"], "returned")

    def test_control_projection_preserves_count_and_rejects_impossible_actions(self):
        combo = {"ordinal": 1, "stage": "campaign_packet", "operation": "EXPAND", "kind": "ComboBox",
                 "pattern": "EXPAND_COLLAPSE", "point": "returned", "enabledMatches": 1}
        match = {"ordinal": 2, "stage": "campaign_packet", "operation": "SELECT", "kind": "Option",
                 "pattern": "SELECTION_ITEM", "point": "lookup", "enabledMatches": 2}
        with self.subTest("ambiguous option lookup is reportable"):
            self.assertEqual(launch_diagnostics({"controls": [combo, match]}, self.root)["controls"], [combo, match])
        for corrupt in ({"point": "requested"}, {"stage": "raw value"}, {"pattern": "wrong pattern"},
                        {"enabledMatches": True}, {"ordinal": 3}):
            with self.subTest(corrupt=corrupt):
                evidence = {"controls": [combo, match | corrupt]}
                self.assertEqual(launch_diagnostics(evidence, self.root)["controls"], [combo])

    def test_watchdog_retains_observed_stages_and_requires_cold_snapshot(self):
        write = lambda name, data: (self.root / name).write_text(json.dumps(data), encoding="utf-8")
        write("last-checkpoint.json", {"stage":"imported_PDF", "observed":{"imported_PDF":"PASS"}})
        incomplete = result(self.root, 1, True)
        self.assertEqual((incomplete["outcome"], incomplete["stage"]), ("INCOMPLETE", "imported_PDF"))
        self.assertEqual(incomplete["observed"], {"imported_PDF":"PASS"})
        write("installed-ui.json", {"stage":"reopen_library","outcome":"PASS", "observed":dict.fromkeys(REQUIRED,"PASS")})
        incomplete = result(self.root, 0, False)
        self.assertEqual((incomplete["outcome"], incomplete["reason"]), ("INCOMPLETE", "cold_evidence_missing"))

    def test_a_premature_exit_cannot_complete_the_cold_journey(self):
        complete_close = {"requested":True,"exitCode":0,"windowReleased":True}
        payload = {"desktopPid":1,"foregroundOwner":True,"sameUser":True,"elevated":False,"integrityRid":8192}
        final = {"outcome":"PASS", "observed":dict.fromkeys(REQUIRED,"PASS"),
                 "processes":[payload.copy(), payload | {"desktopPid":2,"normalClose":complete_close}]}
        for name in ("saved-originals", "cold-originals"):
            (self.root / (name + ".json")).write_text(json.dumps({"documents":[{"id":1},{"id":2}]}))
        receipt = self.root / "installed-ui.json"
        receipt.write_text(json.dumps(final))
        incomplete = result(self.root, 0, False)
        self.assertEqual((incomplete["outcome"], incomplete["reason"]), ("INCOMPLETE", "bound_payloads_or_normal_close_missing"))
        final["processes"][0]["normalClose"] = complete_close
        receipt.write_text(json.dumps(final))
        self.assertEqual(result(self.root, 0, False)["outcome"], "PASS")

    def test_visible_uia_close_requires_the_disposable_hosted_witness(self):
        closed = {"requested":True,"exitCode":0,"windowReleased":True}
        payload = {"desktopPid":1,"foregroundOwner":False,"visibleUiaBound":True,"sameUser":True,"normalClose":closed}
        processes = [payload, payload | {"desktopPid":2}]
        self.assertFalse(two_closed_payloads(processes))
        self.assertTrue(two_closed_payloads(processes, allow_visible_uia=True))
        self.assertFalse(two_closed_payloads([payload, processes[1] | {"sameUser":False}], allow_visible_uia=True))
        self.assertFalse(two_closed_payloads([payload, processes[1] | {"normalClose":None}], allow_visible_uia=True))

    def test_closed_launch_receipt_keeps_last_witness_and_first_cause(self):
        launch = {"instance":"first","mode":"installed_launcher","point":"launch_failed","failure":"visible_window_not_observed",
                  "desktopPid":321,"launcherExitCode":0,"token":{"elevated":True,"integrityRid":12288,"sid":"discard"},
                  "window":{"handle":True,"visible":False,"title":"OTHER","rawTitle":"discard","hwnd":45}}
        checkpoint = {"seat":{"hostedUia":True,"sessionKnown":True,"sid":"discard"},"launches":[launch]}
        (self.root / "launch-checkpoint.json").write_text(json.dumps(checkpoint), encoding="utf-8")
        observed = launch_diagnostics({}, self.root)
        self.assertEqual(observed["seat"], {"sessionKnown":True,"hostedUia":True})
        self.assertEqual(observed["launches"], [{"instance":"first","mode":"installed_launcher","point":"launch_failed",
                         "failure":"visible_window_not_observed","launcherExitCode":0,
                         "token":{"elevated":True,"integrityRid":12288},"window":{"handle":True,"visible":False,"title":"OTHER"}}])
        final = checkpoint | {"cleanup":"CLOSE_UNCONFIRMED","choosers":[{"stage":"choose_PDF","visibleOwned":True,"foreground":False,"path":"discard"}]}
        observed = launch_diagnostics(final, self.root)
        self.assertEqual(observed["launches"][0]["failure"], "visible_window_not_observed")
        self.assertEqual(observed["cleanup"], "CLOSE_UNCONFIRMED")
        self.assertEqual(observed["choosers"], [{"stage":"choose_PDF","visibleOwned":True,"foreground":False}])

    def test_chooser_retains_native_and_fixed_feedback_on_interruption(self):
        stored = [{"stage":"cancel_picker", "point":"dialog_unavailable", "failure":"expected_native_dialog_missing",
                   "feedback":"CANCELLED_OR_UNAVAILABLE","visibleOwned":False,"eligibleWindows":0,
                   "uia":"NOT_SEEN","ownedWindow":False,"rawCaption":"discard","hwnd":17}]
        (self.root / "chooser-checkpoint.json").write_text(json.dumps(stored), encoding="utf-8")
        observed = launch_diagnostics({}, self.root)["choosers"]
        self.assertEqual(observed, [{"stage":"cancel_picker","point":"dialog_unavailable","failure":"expected_native_dialog_missing",
                                    "feedback":"CANCELLED_OR_UNAVAILABLE","visibleOwned":False,"eligibleWindows":0,
                                    "uia":"NOT_SEEN","ownedWindow":False}])
        request = {"stage":"cancel_picker","point":"action_requested","action":"WIN32_BUTTON",
                   "failure":"dialog_action_unconfirmed","dismissalObserved":None,"nativeButton":True,"uiaButtonCount":0}
        (self.root / "chooser-checkpoint.json").write_text(json.dumps([request]), encoding="utf-8")
        observed = launch_diagnostics({}, self.root)["choosers"]
        self.assertEqual(observed, [{key:value for key, value in request.items() if value is not None}])
        request = {"stage":"choose_PDF","point":"filename_write_requested","filenameMethod":"WIN32_EDIT",
                   "failure":"filename_write_unconfirmed","selectedPath":"discard"}
        (self.root / "chooser-checkpoint.json").write_text(json.dumps([request]), encoding="utf-8")
        observed = launch_diagnostics({}, self.root)["choosers"]
        self.assertEqual(observed, [{key:value for key, value in request.items() if key != "selectedPath"}])

    def test_interrupted_final_receipt_preserves_checkpoint_without_certifying_success(self):
        checkpoint = {"stage":"imported_PDF", "observed":{"imported_PDF":"PASS"}}
        (self.root / "last-checkpoint.json").write_text(json.dumps(checkpoint), encoding="utf-8")
        final = self.root / "installed-ui.json"
        for invalid in (b'{"outcome":"PASS", "observed":', b'[]', b'\xff'):
            with self.subTest(invalid=invalid):
                final.write_bytes(invalid)
                for code, timeout, reason in [(0, False, "invalid_final_receipt"), (1, True, "driver_timeout")]:
                    incomplete = result(self.root, code, timeout)
                    self.assertEqual(incomplete["outcome"], "INCOMPLETE")
                    self.assertEqual(incomplete["reason"], reason)
                    self.assertEqual(incomplete["driverExitCode"], code)
                    self.assertEqual(incomplete["stage"], checkpoint["stage"])
                    self.assertEqual(incomplete["observed"], checkpoint["observed"])
