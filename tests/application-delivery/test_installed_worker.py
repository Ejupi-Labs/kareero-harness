import copy
import unittest

from run_installed_worker import qualify


REVISION = "a" * 40
SHA = "b" * 64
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
        self.on_start = lambda: None
        self.on_stop = lambda: None

    def witness(self):
        return copy.deepcopy({"task":self.task, "processes":self.processes})

    def command(self, verb, **inputs):
        if verb == "status":
            return {"status":"ok", "campaigns":self.campaigns, "choices":{
                    "goals":[{"id":"synthetic"}], "connections":[], "nextGoalId":None}}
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
