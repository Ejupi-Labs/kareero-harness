import copy
import hashlib
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

from worker_registration_diagnostics import project

from run_installed_worker import ObservationError, confirm_default_setup, qualify, stock_setup_binding


REVISION = "a" * 40
SHA = "b" * 64
ARCHIVE = "e" * 64
SETUP = {"schema":"stock-windows-document-import-adapter-v1", "defaultInstallation":"PASS",
         "archiveIntegrity":"PASS", "documentImport":"NOT_RUN", "stage":"setup_complete",
         "archiveSha256":ARCHIVE, "sourceRevision":REVISION, "manifestSha256":"a"*64,
         "setupSha256":hashlib.sha256(b"synthetic Setup").hexdigest(), "desktopSha256":SHA, "cliSha256":"d"*64}
TASK = {"marker":"urn:kareero:campaign-worker:01513159-4f65-41de-b16e-e8d9efe1ea11",
        "principal":True, "atLogon":True, "settings":True, "action":True}
PROCESS = {"pid":67, "session":3, "startedMs":20000, "sameUser":True, "sameSession":True,
           "payload":True, "sha256":SHA, "workerArgument":True, "visibleWindows":0}
FIRST = {"qualification":"installed_documents", "outcome":"PASS", "snapshot":{"goalId":"synthetic"},
         "sourceRevision":REVISION, "desktopSha256":SHA, "payloads":[
             {"desktopSession":3, "desktopPid":p, "foregroundOwner":True, "sameUser":True,
              "normalClose":{"requested":True,"exitCode":0,"windowReleased":True}} for p in (12, 31)]}


class Fixture:
    def __init__(self):
        self.calls = []
        self.task = None
        self.processes = []
        self.intent = "disabled"
        self.revision = 0
        self.activity = {"lastStart":None, "lastStop":None, "lastExecution":None}
        self.lease = False
        self.campaigns = []
        self.goals = [{"id":"synthetic"}]
        self.on_start = lambda: None
        self.on_stop = lambda: None

    def witness(self, *, timeout=16):
        return copy.deepcopy({"task":self.task, "processes":self.processes})

    def registration_probe(self):
        return {"presence":"present" if self.task else "missing"}

    def start_events(self, started):
        return {"channel":"disabled"}

    def command(self, verb, **inputs):
        if verb == "status":
            return {"status":"ok", "campaigns":self.campaigns, "choices":{
                    "goals":self.goals, "connections":[], "nextGoalId":None}}
        assert verb == "launcher"
        name = inputs["action"]
        self.calls.append(name)
        if name == "review":
            return {"version":1,"status":"reviewed","review":{"pollSeconds":2,"expectedRevision":self.revision,
                    "reviewDigest":"c"*64,"installedRevision":REVISION}}
        if name != "status":
            assert inputs["expectedRevision"] == self.revision
        if name == "enable":
            self.task = TASK.copy()
            self.intent = "enabled"
            self.revision += 2
        if name == "start":
            self.lease = True
            self.processes = [PROCESS.copy()]
            self.activity["lastStart"] = 20
            self.on_start()
        if name == "stop":
            self.intent = "paused"
            self.lease = False
            self.processes = []
            self.activity["lastStop"] = 23
            self.revision += 1
            self.on_stop()
        if name == "disable":
            self.intent = "disabled"
            self.task = None
            self.lease = False
            self.processes = []
            self.revision += 1
        return {"version":1,"status":"state","launcher":{"intent":self.intent,"revision":self.revision,
                "registration":"owned" if self.task else "missing","running":self.lease,
                "installedReleaseCurrent":bool(self.task),"configured":bool(self.task),"activity":dict(self.activity)}}


class InstalledWorkerTests(unittest.TestCase):
    def run_case(self, api):
        return qualify(api, FIRST, pause=lambda _:None, now=lambda:20)

    def test_one_explicit_start_after_normal_close(self):
        api = Fixture()
        report = self.run_case(api)
        self.assertEqual(report["outcome"], "PASS")
        self.assertEqual(report["cleanup"], "PASS")
        self.assertEqual(report["actualSignIn"], "NOT_RUN")
        self.assertEqual(report["process"]["pid"], 67)
        self.assertEqual([x for x in api.calls if x != "status"], ["review","enable","start","stop","disable"])

    def test_bootstrap_budget_keeps_observers_quiet_and_samples_serially_once(self):
        api = Fixture()
        trace = []
        now = [20]
        command, witness = api.command, api.witness

        def observe_command(verb, **fields):
            trace.append(fields.get("action", "campaign_state"))
            return command(verb, **fields)

        def observe_witness(**options):
            trace.append("witness")
            return witness(**options)

        def enter_late():
            api.lease, api.processes, api.activity["lastStart"] = False, [], None

        def wait(seconds):
            trace.append(seconds)
            now[0] += seconds
            if seconds == 4:
                api.lease = True
                api.processes = [PROCESS.copy()]
                api.activity["lastStart"] = now[0]

        api.command, api.witness, api.on_start = observe_command, observe_witness, enter_late
        api.on_stop = lambda: api.activity.update(lastStop=now[0])
        report = qualify(api, FIRST, pause=wait, now=lambda:now[0],
                         monotonic=lambda:now[0], quiet_bootstrap=True)
        self.assertEqual(report["outcome"], "PASS")
        self.assertEqual(trace.count("start"), 1)
        self.assertEqual(trace[trace.index("start"):trace.index("stop")],
                         ["start",30,"status","witness",4,"status","witness"])
        samples = report["diagnostics"]["startSamples"]
        self.assertEqual([row["elapsedMs"] for row in samples], [0,0,30000,34000])
        self.assertEqual(report["diagnostics"]["startupObservation"],
                         {"quietSeconds":30,"observationLimitSeconds":55,"betweenSamplesSeconds":4,"maxSamples":3})

    def test_quiet_observer_caps_children_by_remaining_time(self):
        api = Fixture()
        now = [20]
        command, witness = api.command, api.witness
        observed_timeouts = []

        def observe_command(verb, **fields):
            if fields.get("action") == "status" and now[0] == 50:
                observed_timeouts.append(fields["timeout"])
                now[0] += 15
            return command(verb, **fields)

        def observe_witness(*, timeout=16):
            if now[0] == 65:
                observed_timeouts.append(timeout)
                now[0] += 11  # The host failed to return within the remaining interval.
            return witness(timeout=timeout)

        def wait(seconds):
            now[0] += seconds

        api.command, api.witness = observe_command, observe_witness
        report = qualify(api, FIRST, pause=wait, now=lambda:now[0],
                         monotonic=lambda:now[0], quiet_bootstrap=True)
        self.assertEqual(observed_timeouts, [16, 10])
        self.assertEqual(report["outcome"], "INCOMPLETE")
        self.assertNotIn("stop", api.calls)
        self.assertEqual(api.calls.count("start"), 1)

    def test_limited_readback_measures_access_denied_without_starting_the_product(self):
        for elevation, cleanup, outcome in ((False, "PASS", "PASS"), (True, "PASS", "INCOMPLETE"),
                                            (False, "INCOMPLETE", "INCOMPLETE")):
            with self.subTest(elevation=elevation, cleanup=cleanup):
                api = Fixture()
                api.goals = []
                canary = "raw account, path or registry XML"
                api.limited_readback = lambda rev: {
                    "point":"reply", "outcome":"observed", "cleanup":cleanup, "name":canary,
                    "child":{"sameUser":True, "sameSession":True, "elevated":elevation, "integrityRid":8192,
                             "review":{"outcome":"read","exitCode":0,"sameRevision":rev == 2, "path":canary},
                             "status":{"outcome":"read","registration":"unavailable", "user":canary},
                             "task":{"point":"get_task","outcome":"access_denied","xml":canary},
                             "stateRead":"readable","controlRead":canary},
                }
                report = qualify(api, stock_setup_binding(SETUP, REVISION, ARCHIVE), pause=lambda _:None,
                                 before_window=True, limited_readback=True)
                self.assertEqual(report["outcome"], outcome)
                self.assertEqual(report["cleanup"], "PASS")
                self.assertEqual(report["qualification"], "installed_worker_limited_readback")
                self.assertEqual(report["actualSignIn"], "NOT_RUN")
                self.assertEqual([x for x in api.calls if x != "status"], ["review","enable","disable"])
                self.assertNotIn("explicitStartBeforeFirstWindow", report["observed"])
                projected = project(report)["limitedReadback"]
                self.assertEqual(projected["child"]["task"], {"point":"get_task","outcome":"access_denied"})
                self.assertEqual(projected["child"]["review"]["sameRevision"], True)
                self.assertNotIn(canary, repr(projected))

    def test_manual_console_requires_live_samples_and_native_exit_without_scheduler_operations(self):
        for elapsed, cleanup, outcome in ((4050, "PASS", "PASS"), (3999, "PASS", "INCOMPLETE"),
                                           (4050, "INCOMPLETE", "INCOMPLETE")):
            with self.subTest(elapsed=elapsed, cleanup=cleanup):
                api = Fixture()
                api.goals = []
                canary = "raw process, path or request"
                api.manual_console = lambda: {
                    "point":"complete", "outcome":"PASS", "cleanup":cleanup, "path":canary,
                    "aliveIntervals":2, "elapsedMs":elapsed, "ctrlCReturned":True,
                    "payloadBound":True,"desktopAndTaskAbsent":True, "nativeStopped":True,
                    "exitCode":0, "launcherExitCode":0xC000013A,
                }
                report = qualify(api, stock_setup_binding(SETUP, REVISION, ARCHIVE), pause=lambda _:None,
                                 before_window=True, manual_console=True)
                self.assertEqual(report["outcome"], outcome)
                self.assertEqual(report["qualification"], "installed_worker_manual_console")
                self.assertEqual(report["actualSignIn"], "NOT_RUN")
                self.assertEqual([x for x in api.calls if x != "status"], [])
                self.assertNotIn("explicitStartBeforeFirstWindow", report["observed"])
                projected = project(report)["manualConsole"]
                self.assertEqual(projected["launcherExitCode"], 0xC000013A)
                self.assertNotIn(canary, repr(projected))

    def test_worker_before_first_window_has_its_own_scope(self):
        baseline = stock_setup_binding(SETUP, REVISION, ARCHIVE)
        api = Fixture()
        report = qualify(api, baseline, pause=lambda _:None, now=lambda:20, before_window=True)
        self.assertEqual(report["outcome"], "INCOMPLETE")
        self.assertNotIn("enable", api.calls)
        api.goals = []
        report = qualify(api, baseline, pause=lambda _:None, now=lambda:20, before_window=True)
        self.assertEqual(report["qualification"], "installed_worker_before_first_window")
        self.assertEqual(report["outcome"], "PASS")
        self.assertEqual(report["archiveSha256"], ARCHIVE)
        self.assertEqual(report["observed"]["explicitStartBeforeFirstWindow"], "PASS")
        self.assertNotIn("desktopClosed", report["observed"])
        self.assertEqual(report["actualSignIn"], "NOT_RUN")
        self.assertEqual(report["cleanup"], "PASS")

    def test_visible_uia_must_come_from_both_owners_and_the_hosted_seat(self):
        document = copy.deepcopy(FIRST)
        for p in document["payloads"]:
            p.update(foregroundOwner=False, visibleUiaBound=True)
        def result():
            return qualify(Fixture(),document,pause=lambda _:None,now=lambda:20)["outcome"]
        self.assertEqual(result(), "INCOMPLETE")
        document["launchDiagnostics"] = {"seat":{"hostedUia":True}}
        self.assertEqual(result(), "PASS")
        document["payloads"][0]["visibleUiaBound"] = False
        self.assertEqual(result(), "INCOMPLETE")
        document["payloads"][0]["visibleUiaBound"] = True
        document["payloads"][1]["normalClose"]["exitCode"] = 1
        self.assertEqual(result(), "INCOMPLETE")

    def test_incomplete_or_unbound_archive_cannot_admit_setup(self):
        for field, value in [("defaultInstallation","NOT_RUN"), ("archiveIntegrity","INCOMPLETE"),
                             ("schema","synthetic"), ("sourceRevision","d"*40),
                             ("setupSha256",""), ("archiveSha256","0"*64), ("stage","installed_documents")]:
            with self.subTest(field=field), self.assertRaises(ObservationError):
                stock_setup_binding(SETUP | {field:value}, REVISION, ARCHIVE)

    def test_live_setup_must_reopen_default_path_and_absent_profile(self):
        with tempfile.TemporaryDirectory() as temp:
            local = Path(temp)
            root = local / "Programs" / "Kareero"
            root.mkdir(parents=True)
            setup = root / "Kareero Setup.exe"
            setup.write_bytes(b"synthetic Setup")
            profile = local / "com.ejupilabs.kareero"
            form = {"state":"ready","revision":REVISION,"previousRevision":None,"applicationData":str(profile),
                    "desktop":str(root / "Kareero.exe"),"cli":str(root / "kareero-cli.exe")}
            first = stock_setup_binding(SETUP, REVISION, ARCHIVE)
            with patch("run_installed_worker.json_command", return_value=form) as command:
                confirm_default_setup(root, local, first)
                command.assert_called_once_with([setup,"status"])
                command.return_value = form | {"applicationData":str(root)}
                with self.assertRaises(ObservationError):
                    confirm_default_setup(root, local, first)
                profile.mkdir()
                command.reset_mock()
                with self.assertRaises(ObservationError):
                    confirm_default_setup(root, local, first)
                command.assert_not_called()

    def test_no_mutations_with_existing_task_or_campaign(self):
        for field, value in [("task",TASK.copy()), ("campaigns",[{}])]:
            with self.subTest(field=field):
                api = Fixture()
                setattr(api, field, value)
                self.assertEqual(self.run_case(api)["cleanup"], "NOT_RUN")
                self.assertNotIn("enable", api.calls)

    def test_scheduler_ack_requires_lease_and_matching_process(self):
        for field, bad in [("sameUser",False), ("visibleWindows",1), ("sha256","e"*64),
                           ("workerArgument",False), ("session",6), ("startedMs",19), ("pid",31)]:
            with self.subTest(field=field):
                api = Fixture()
                api.on_start = lambda:api.processes[0].update({field:bad})
                result = self.run_case(api)
                self.assertEqual(result["outcome"], "INCOMPLETE")
                self.assertEqual(result["cleanup"], "PASS")
                self.assertNotIn("explicitStartWithWindowClosed", result["observed"])
        for field, value in [("processes",[]), ("lease",False)]:
            api = Fixture()
            api.on_start = lambda:setattr(api, field, value)
            self.assertEqual(self.run_case(api)["reason"], "running_lease_or_process_missing")

    def test_registration_replacement_is_never_removed(self):
        api = Fixture()
        api.on_start = lambda:api.task.update(marker=TASK["marker"][:-1] + "2")
        report = self.run_case(api)
        self.assertEqual(report["outcome"], "INCOMPLETE")
        self.assertEqual(report["cleanup"], "INCOMPLETE")
        self.assertNotIn("disable", api.calls)

    def test_missing_drain_keeps_start_and_prevents_full_pass(self):
        api = Fixture()
        api.on_stop = lambda:api.activity.update(lastStop=None)
        result = self.run_case(api)
        self.assertEqual(result["outcome"], "INCOMPLETE")
        self.assertEqual(result["observed"]["explicitStartWithWindowClosed"], "PASS")
        self.assertNotIn("stoppedAndDrained", result["observed"])
        self.assertEqual(result["cleanup"], "PASS")


if __name__ == "__main__":
    unittest.main()
