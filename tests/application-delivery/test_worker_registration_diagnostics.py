import json
import sys
import unittest

from run_installed_worker import ObservationError, json_command, qualify
from test_installed_worker import FIRST, Fixture
from worker_registration_diagnostics import project


class WorkerDiagnosticTests(unittest.TestCase):
    def test_ack_without_running_reports_scheduler_result_and_preserves_no_start(self):
        class NoInteractiveToken(Fixture):
            def witness(self):
                result = super().witness()
                if result["task"]:
                    after = "start" in self.calls
                    result["task"]["startSample"] = {"taskState":"ready", "lastResult":2147943712 if after else 267011,
                        "lastRunMs":20000 if after else -1, "runnerSessionZero":True,
                        "canonicalPayloadCount":0, "unreadablePathCount":1}
                return result

            def start_events(self, started):
                return {"channel":"read", "consoleAccountObserved":False,
                        "events":[{"id":101,"result":2147943712,"name":"private-canary"}]}

        api = NoInteractiveToken()
        def absent():
            api.processes = []
            api.lease = False
            api.activity["lastStart"] = None
        api.on_start = absent
        report = qualify(api, FIRST, pause=lambda _:None, now=lambda:20)
        public = project(report)
        self.assertEqual(report["cleanup"], "PASS")
        self.assertEqual(report["observed"], {"desktopClosed":"PASS","configuredLogonTrigger":"PASS"})
        self.assertEqual(api.calls.count("start"), 1)
        samples = public["startSamples"]
        self.assertEqual(len(samples), 10)
        self.assertEqual(samples[1]["stage"], "acknowledged")
        self.assertTrue(samples[-1]["lastRunChanged"] and samples[-1]["lastRunInWindow"])
        self.assertFalse(samples[-1]["lease"] or samples[-1]["lastStartObserved"])
        self.assertEqual(samples[-1]["lastResult"], 2147943712)
        self.assertEqual(public["startEvents"]["events"], [{"id":101,"result":2147943712}])
        self.assertNotIn("private-canary", json.dumps(public))

    def test_process_can_exit_after_admission_before_first_poll(self):
        api = Fixture()
        def briefly_running():
            api.processes = []
            api.lease = False
        api.on_start = briefly_running
        report = qualify(api, FIRST, pause=lambda _:None, now=lambda:20)
        sample = project(report)["startSamples"][-1]
        self.assertTrue(sample["lastStartObserved"])
        self.assertFalse(sample["lease"] or sample["lastStopObserved"])
        self.assertNotIn("explicitStartWithWindowClosed", report["observed"])

    def test_native_error_after_valid_review_survives_cleanup_and_projection(self):
        class Refused(Fixture):
            def command(self, verb, **inputs):
                if inputs.get("action") == "enable":
                    self.intent = "preparing"
                    self.revision = 1
                    return json_command([sys.executable, "-c",
                        'import sys;print(\'{"version":1,"status":"scheduler_unavailable"}\');sys.exit(5)'])
                return super().command(verb, **inputs)

            def registration_probe(self):
                return {"presence":"missing"}

        report = qualify(Refused(), FIRST, pause=lambda _:None, now=lambda:20)
        diag = project(report)
        self.assertEqual(report["cleanup"], "INCOMPLETE")
        self.assertEqual(diag["failure"], {"phase":"enable","reason":"subprocess_failed",
                         "exitCode":5,"nativeStatus":"scheduler_unavailable"})
        self.assertEqual(diag["nativeState"]["intent"], "preparing")
        self.assertEqual(diag["nativeState"]["revision"], 1)
        self.assertEqual(diag["task"], {"presence":"missing"})
        self.assertEqual(diag["cleanupFailure"]["phase"], "cleanup_check")

    def test_unrecognized_text_does_not_escape_projection(self):
        raw = {"failure":{"phase":"enable", "reason":"subprocess_failed","exitCode":5,
                          "nativeStatus":"private-value","stderr":"private-value"},
               "task":{"presence":"present","principalLiteral":False,"principalResolved":True,
                       "triggerResolved":None,"user":"private-value","workingDirectory":"private-value"},
               "nativeState":{"revision":True,"registration":"foreign","path":"private-value"}}
        public = project({"diagnostics":raw})
        self.assertNotIn("private-value", json.dumps(public))
        self.assertNotIn("revision", public["nativeState"])
        self.assertEqual(public["task"]["principalResolved"], True)

    def test_configured_identity_evidence_excludes_identifiers_and_xml(self):
        raw = {"configuredTask":{"presence":"present","principalVerified":True,"triggerVerified":False,
                                 "principalXmlResolved":None,"xmlBound":"untrusted",
                                 "sid":"private-value","xml":"private-value","marker":"private-value"}}
        public = project({"diagnostics":raw})
        self.assertEqual(public["configuredTask"], {"presence":"present","principalVerified":True,
                                                     "triggerVerified":False,"principalXmlResolved":None})
        self.assertNotIn("private-value", json.dumps(public))

    def test_malformed_json_is_distinct_from_process_failure(self):
        with self.assertRaisesRegex(ObservationError, "invalid_subprocess_json"):
            json_command([sys.executable, "-c", "print('private-value')"])

    def test_foreign_readback_with_equivalent_sid_does_not_authorize_disable(self):
        class Canonicalized(Fixture):
            def command(self, verb, **inputs):
                response = super().command(verb, **inputs)
                if inputs.get("action") == "enable":
                    raise ObservationError("subprocess_failed", 5, "scheduler_unavailable")
                if self.task and inputs.get("action") == "status":
                    response["launcher"].update(registration="foreign", intent="preparing", configured=False)
                return response

            def registration_probe(self):
                return {"presence":"present", "principalLiteral":False, "principalResolved":True}

        fixture = Canonicalized()
        report = qualify(fixture, FIRST, pause=lambda _:None, now=lambda:20)
        diag = project(report)
        self.assertEqual(diag["nativeState"]["registration"], "foreign")
        self.assertFalse(diag["task"]["principalLiteral"])
        self.assertTrue(diag["task"]["principalResolved"])
        self.assertNotIn("disable", fixture.calls)
        self.assertEqual(report["cleanup"], "INCOMPLETE")
        self.assertNotIn("configuredLogonTrigger", report["observed"])
