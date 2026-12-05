"""Check that only the selected native success can admit the desktop job."""

from datetime import datetime
import unittest
from unittest.mock import patch

import evidence as ev
import native_gate as gate


START = datetime.fromisoformat("2026-01-01T10:00:00Z")
END = datetime.fromisoformat("2026-01-01T10:05:00Z")


def receipt():
    return {"schema": "linux-native-model-v1", "revision": ev.REVISION, "tree": ev.TREE,
            "modelSha256": ev.MODEL_SHA, "runtimeArchiveSha256": gate.RUNTIME_SHA,
            "outcome": "PASS", "phase": "COMPLETE", "nativeTool": "PASS", "reply": "PASS",
            "coldRead": "PASS", "scopeExit": "ZERO", "turnStatus": "COMPLETE",
            "loopbackOnly": True, "workerClosed": True,
            **dict.fromkeys(("requestSha256", "resultSha256", "replySha256", "responseSha256",
                            "probeElfSha256", "runtimeElfSha256", "probeSourceSha256"), "1" * 64)}


def log_line(value, when="2026-01-01T10:03:00.1234567Z"):
    return "native-model\tUNKNOWN STEP\t" + when + " " + ev.canonical(value).decode()


class NativeGateTest(unittest.TestCase):
    def test_receipt_requires_one_complete_observation_inside_its_step(self):
        value = receipt()
        exact = log_line(value)
        self.assertEqual(gate.find_receipt(exact, START, END), value)
        for log in (exact + "\n" + exact, log_line(value, "2026-01-01T09:59:59Z")):
            with self.assertRaises(ValueError):
                gate.find_receipt(log, START, END)
        for field in ("reply", "coldRead", "scopeExit", "modelSha256"):
            with self.assertRaises(AssertionError):
                gate.find_receipt(log_line({**value, field: "INCOMPLETE"}), START, END)

    def test_pending_or_different_native_run_cannot_reach_the_job_log(self):
        base = {"id": gate.RUN_ID, "run_attempt": 1, "head_branch": gate.BRANCH, "head_sha": gate.HEAD,
                "path": gate.WORKFLOW, "event": "push", "status": "completed", "conclusion": "success"}
        variants = ({**base, "run_attempt": 2}, {**base, "head_sha": "f" * 40},
                    {**base, "status": "in_progress", "conclusion": None}, {**base, "conclusion": "failure"})
        for row in variants:
            with patch.dict(gate.os.environ, GITHUB_REPOSITORY=gate.REPOSITORY):
                with patch.object(gate, "gh", return_value=ev.canonical(row)) as call:
                    with self.assertRaises(AssertionError):
                        gate.fetch()
                    call.assert_called_once()

    def test_selected_job_and_step_are_bound_before_log_read(self):
        run = {"id": gate.RUN_ID, "run_attempt": 1, "head_branch": gate.BRANCH, "head_sha": gate.HEAD,
               "path": gate.WORKFLOW, "event": "push", "status": "completed", "conclusion": "success"}
        step = {"name": gate.STEP, "status": "completed", "conclusion": "success",
                "started_at": START.isoformat(), "completed_at": END.isoformat()}
        job = {"id": gate.JOB_ID, "name": "native-model", "status": "completed", "conclusion": "success", "steps": [step]}
        with patch.dict(gate.os.environ, GITHUB_REPOSITORY=gate.REPOSITORY):
            with patch.object(gate, "gh", side_effect=[ev.canonical(run), ev.canonical({"jobs": [job]}),
                                                      log_line(receipt()).encode()]) as call:
                self.assertEqual(gate.fetch(), {**gate.IDENTITY, "receipt": receipt()})
                call.assert_called_with("run", "view", "--repo", gate.REPOSITORY, "--job", str(gate.JOB_ID), "--log")
