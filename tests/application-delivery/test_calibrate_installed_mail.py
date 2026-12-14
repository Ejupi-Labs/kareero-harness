import base64
import hashlib
import io
import json
import os
import pathlib
import re
import socket
import sqlite3
import struct
import subprocess
import tempfile
import threading
import unittest
from collections import Counter
from contextlib import closing, nullcontext
from email import policy
from email.message import EmailMessage
from email.utils import formatdate
from types import SimpleNamespace
from unittest.mock import Mock, patch

from calibrate_installed_mail import (
    CASE_OPERATIONS, DISPATCH, DOCX, MAX_RECEIVER_FACTS, OBSERVED, STAGES, SUBMIT, CalibrationRefusal, FixtureReceiver,
    Handler, PRE_AUTHORIZATION_BUDGET_NS, ProducerAuthorizationRefusal, ProducerExecutionRefusal, ReceiverInterval,
    acknowledgement_timeline, authorize_observed_producer,
    current_application, exact_operation, expiry_disposition, held_dispatch_receipt, held_timeline, main, one_process,
    receiver_timeline, refusal_result, release_pin, same_application_material, transport_abort_causation,
    verify_durable_case, write_producer_authorization,
)
from installed_mail_observer import ObservationChannel, Process, clock_namespace, decode


def native_goal_agent_schema(version):
    root = pathlib.Path(__file__).resolve().parents[2] / "src-tauri/src/goal_agent"
    store = (root / "store.rs").read_text()
    names = ("SESSIONS", "REQUESTS", "CLAIMS", "SUBMISSION_SOURCES", "HISTORY_REVIEWS",
             "HISTORY_REQUESTS", "HISTORY_ROWS", "HISTORY_POSTING", "HISTORY_URL")
    tables = [re.search(rf'const {name}: &str\s*=\s*"([^"]+)";', store)[1] for name in names]
    if version == 3:
        tables += re.findall(r'"(CREATE TABLE gmail_[^"]+)"', (root / "gmail_mandate.rs").read_text())[:3]
    return tables[:{1: 3, 2: 9, 3: 12}[version]]


def initialize_goal_agent_snapshot(writer, version, application):
    for sql in native_goal_agent_schema(version):
        writer.execute(sql)
    writer.execute(f"PRAGMA application_id={0x4B474153}")
    writer.execute(f"PRAGMA user_version={version}")
    writer.execute("INSERT INTO sessions VALUES (?,?,?)", (
        "synthetic-goal", 1, json.dumps({"applications": [application]})))


def observation(kinds, attempt=None):
    scope = "1" * 32
    tag = hashlib.sha256((scope + attempt).encode("ascii")).hexdigest() if attempt else None
    operations = [] if not kinds else [{"operation": 1, "attemptTag": tag,
                                        "events": [{"kind": kind, "sequence": seq, "monotonicNs": seq * 10}
                                                   for seq, kind in enumerate(kinds, 3)]}]
    return {"scope": scope, "coverage": "complete", "operationEvidence": operations}


def joined_timeline(case, arrivals, *, phase="warm", kinds=None):
    clock = {"clock": "CLOCK_MONOTONIC", "namespaceDevice": 4, "namespaceInode": 17}
    native = observation(kinds if kinds is not None else CASE_OPERATIONS[case], "attempt") | {
        "clockBasis": clock, "armedNs": 3, "observedStartNs": 12, "observedTerminalNs": 190, "observedEndNs": 200,
    }
    receiver = {"coverage": "complete", "clockBasis": clock, "scope": native["scope"],
                "case": case, "phase": phase, "calibrationScope": "owner", "startNs": 10, "closeNs": 205,
                "acceptedConnections": len(arrivals), "facts": arrivals}
    return native, receiver


def held_reply(held, attempt_ns, written_ns):
    return SimpleNamespace(held_evidence=held, held_attempt="attempt", identity_reply_monotonic_ns=attempt_ns,
                           identity_reply_written_ns=written_ns, identity_reply_written=written_ns is not None)


class PreAuthorizationEvidenceTests(unittest.TestCase):
    started_ns = 101
    deadline_ns = started_ns + PRE_AUTHORIZATION_BUDGET_NS
    pid = 123
    scope = "1" * 32
    source_revision = "a" * 40
    image = "b" * 64

    def markers(self, *, pid=None, scope=None):
        uid = os.getuid()
        identity = (self.pid if pid is None else pid, uid, uid)
        return [(SimpleNamespace(scope=self.scope if scope is None else scope, operation=0, seq=seq, kind=kind), identity)
                for seq, kind in [(1, "start"), (2, "calibration_sealed")]]

    def probe(self, *, clock, records, input_failed=False, exit_code=None, bind_error=None, filters=(2, 4),
              ticks=41, phase="warm", release_faults=None, scope=None):
        release_faults = release_faults or {}
        channel = SimpleNamespace(scope=self.scope if scope is None else scope, bind=Mock(side_effect=bind_error), drain=Mock(),
                                  records=records, input_failed=input_failed, handle=5,
                                  process=SimpleNamespace(pid=self.pid, start_ticks=41, image=self.image))
        child = SimpleNamespace(pid=self.pid, poll=Mock(return_value=exit_code))
        if "childExitCode" in release_faults:
            child.poll.side_effect = [exit_code, release_faults["childExitCode"]]
        if release_faults.get("inputFailureObserved"):
            def drain():
                if channel.drain.call_count == 2:
                    channel.input_failed = True

            channel.drain.side_effect = drain
        authorize = Mock()
        kernel = Mock(side_effect=filters) if isinstance(filters, BaseException) else Mock(return_value=filters)
        lifetime_ticks = Mock(side_effect=[ticks, release_faults.get("ticks", ticks)])
        with patch("calibrate_installed_mail.monotonic_ns", side_effect=clock), patch(
                "calibrate_installed_mail.kernel_filters", kernel), patch(
                    "calibrate_installed_mail.start_ticks", lifetime_ticks), patch(
                        "calibrate_installed_mail.exited", return_value=release_faults.get("pidfdExitObserved", False)), patch(
                            "calibrate_installed_mail.time.sleep"):
            try:
                result = authorize_observed_producer(child, "synthetic executable", self.image, channel, 3, phase,
                                                     authorize, source_revision=self.source_revision)
            except ProducerAuthorizationRefusal as error:
                authorize.assert_not_called()
                result = refusal_result("local-refusal", error)
                self.assertEqual(result["coverage"], "incomplete")
                self.assertIsNone(result["requestCounts"])
                self.assertIsNone(result["receiverArrivals"])
                self.assertEqual(result["preAuthorization"]["authorization"], "withheld")
                if result["preAuthorization"]["stage"] == "executable_binding":
                    channel.drain.assert_not_called()
            else:
                authorize.assert_called_once_with()
        return result, kernel

    def test_binding_refusal_reports_child_exit_before_any_observer_sample(self):
        result, kernel = self.probe(clock=[self.started_ns, 501], records=[], exit_code=7,
                                    bind_error=FileNotFoundError("private path marker"))
        evidence = result["preAuthorization"]
        self.assertEqual(evidence["stage"], "executable_binding")
        self.assertEqual(evidence["childExitCode"], 7)
        self.assertFalse(evidence["deadlineReached"])
        self.assertIsNone(evidence["bindingConfirmedNs"])
        self.assertIsNone(evidence["boundProducer"])
        self.assertEqual(evidence["sourceRevision"], self.source_revision)
        self.assertEqual(evidence["packageImageSha256"], self.image)
        self.assertIsNone(evidence["inputFailureObserved"])
        self.assertIsNone(evidence["markerProgress"])
        self.assertNotIn("private path marker", json.dumps(result))
        kernel.assert_not_called()

    def test_binding_completion_at_or_past_deadline_retains_identity_without_seal_drain(self):
        for bound_ns in (self.deadline_ns, self.deadline_ns + 1):
            with self.subTest(bound_ns=bound_ns):
                result, kernel = self.probe(clock=[self.started_ns, bound_ns, bound_ns + 1], records=self.markers(),
                                            exit_code=7)
                evidence = result["preAuthorization"]
                self.assertEqual(evidence["stage"], "executable_binding")
                self.assertEqual(evidence["bindingConfirmedNs"], bound_ns)
                self.assertTrue(evidence["deadlineReached"])
                self.assertEqual(evidence["childExitCode"], 7)
                self.assertIsNone(evidence["markerProgress"])
                self.assertEqual(evidence["boundProducer"], {"pid": self.pid, "startTicks": 41,
                                                              "imageSha256": self.image, "pidfdHeld": True})
                kernel.assert_not_called()

    def test_bound_refusals_keep_distinct_observer_scope_at_identical_times(self):
        records = []
        for scope in (self.scope, "2" * 32):
            result, _ = self.probe(clock=[self.started_ns, 501, self.deadline_ns], records=self.markers(scope=scope),
                                   scope=scope)
            evidence = result["preAuthorization"]
            self.assertEqual(evidence["scope"], scope)
            self.assertEqual(evidence["stage"], "seal_wait")
            records.append({key: value for key, value in evidence.items() if key != "scope"})
        self.assertEqual(records[0], records[1])

    def test_seal_wait_retains_coincident_input_failure_child_exit_cutoff_and_marker_progress(self):
        for input_failed, exit_code, checked_ns in [(True, None, 601), (False, 1, 601),
                                                    (True, 1, self.deadline_ns)]:
            with self.subTest(input_failed=input_failed, exit_code=exit_code, checked_ns=checked_ns):
                result, kernel = self.probe(clock=[self.started_ns, 501, checked_ns], records=self.markers(),
                                            input_failed=input_failed, exit_code=exit_code)
                evidence = result["preAuthorization"]
                self.assertEqual(evidence["stage"], "seal_wait")
                self.assertEqual(evidence["childExitCode"], exit_code)
                self.assertEqual(evidence["inputFailureObserved"], input_failed)
                self.assertEqual(evidence["deadlineReached"], checked_ns >= self.deadline_ns)
                self.assertTrue(evidence["markerProgress"]["orderedStartAndSeal"])
                self.assertIsNone(evidence["sealCheckPassedNs"])
                self.assertIsNone(evidence["kernelTopology"])
                kernel.assert_not_called()

    def test_seal_wait_reuses_binding_deadline_and_retains_only_attributed_progress(self):
        original_start = self.markers()[:1]
        foreign = self.markers(pid=self.pid + 1)
        result, kernel = self.probe(clock=[self.started_ns, self.deadline_ns - 1, self.deadline_ns],
                                    records=original_start + foreign, phase="cold")
        evidence = result["preAuthorization"]
        self.assertEqual(evidence["phase"], "cold")
        self.assertEqual(evidence["stage"], "seal_wait")
        self.assertEqual(evidence["deadlineNs"], self.deadline_ns)
        self.assertEqual(evidence["bindingConfirmedNs"], self.deadline_ns - 1)
        self.assertTrue(evidence["deadlineReached"])
        self.assertFalse(evidence["inputFailureObserved"])
        self.assertIsNone(evidence["childExitCode"])
        self.assertEqual(evidence["markerProgress"], {"matchedCount": 1, "startMarkerObserved": True,
                                                      "sealMarkerObserved": False, "orderedStartAndSeal": False})
        kernel.assert_not_called()

    def test_marker_pair_requires_independent_kernel_proof_before_authorization(self):
        keys = ("filterModeVerified", "additionalFilterObserved", "originalLifetimeVerified")
        for filters, ticks, values in [((2, 3), 41, (True, False, None)), ((2, 4), 42, (True, True, False)),
                                      (PermissionError("private descriptor marker"), 41, (None, None, None))]:
            with self.subTest(filters=type(filters).__name__, ticks=ticks):
                result, kernel = self.probe(clock=[self.started_ns, 301, 501, 602], records=self.markers(),
                                            filters=filters, ticks=ticks)
                evidence = result["preAuthorization"]
                self.assertEqual(evidence["stage"], "kernel_topology")
                self.assertTrue(evidence["markerProgress"]["orderedStartAndSeal"])
                self.assertEqual(evidence["sealCheckPassedNs"], 501)
                self.assertEqual(evidence["checkedNs"], 602)
                self.assertEqual(evidence["kernelTopology"], dict(zip(keys, values, strict=True)))
                self.assertNotIn("private descriptor marker", json.dumps(result))
                kernel.assert_called_once_with(self.pid)
        healthy, kernel = self.probe(clock=[self.started_ns, 301, 501, 602], records=self.markers())
        self.assertEqual(healthy["stage"], "authorized")
        self.assertEqual(healthy["authorization"], "sent")
        self.assertEqual(healthy["kernelTopology"], dict.fromkeys(keys, True))
        self.assertEqual(healthy["sealCheckPassedNs"], 501)
        self.assertEqual(healthy["checkedNs"], 602)
        kernel.assert_called_once_with(self.pid)

    def test_release_checks_child_input_and_shared_deadline_after_kernel_proof(self):
        all_faults = {"inputFailureObserved": True, "childExitCode": 7, "pidfdExitObserved": True, "ticks": 42}
        samples = [(self.deadline_ns, {}), (self.deadline_ns + 1, {}), (602, {"inputFailureObserved": True}),
                   (602, {"childExitCode": 7}), (602, {"pidfdExitObserved": True}), (602, {"ticks": 42}),
                   (self.deadline_ns + 1, all_faults)]
        for checked_ns, faults in samples:
            with self.subTest(checked_ns=checked_ns, faults=faults):
                result, kernel = self.probe(clock=[self.started_ns, 301, 501, checked_ns], records=self.markers(),
                                            release_faults=faults)
                evidence = result["preAuthorization"]
                self.assertEqual(evidence["stage"], "release_check")
                self.assertEqual(evidence["scope"], self.scope)
                self.assertEqual(evidence["sealCheckPassedNs"], 501)
                self.assertEqual(evidence["checkedNs"], checked_ns)
                self.assertEqual(evidence["deadlineReached"], checked_ns >= self.deadline_ns)
                self.assertEqual(evidence["inputFailureObserved"], faults.get("inputFailureObserved", False))
                self.assertEqual(evidence["childExitCode"], faults.get("childExitCode"))
                self.assertEqual(evidence["releaseLifetime"], {"originalLifetimeVerified": faults.get("ticks", 41) == 41,
                                                               "pidfdExitObserved": faults.get("pidfdExitObserved", False)})
                self.assertTrue(all(evidence["kernelTopology"].values()))
                kernel.assert_called_once_with(self.pid)

    def test_authorization_write_failure_retains_scoped_release_and_cleanup_without_retry(self):
        for failure in (BrokenPipeError("private authorization marker"), len(self.scope) - 1):
            with self.subTest(failure=type(failure).__name__):
                channel = SimpleNamespace(scope=self.scope, activation=Mock(return_value=({}, (8, 9))), launched=Mock(),
                                          bind=Mock(), drain=Mock(), records=self.markers(), input_failed=False, handle=5,
                                          process=SimpleNamespace(pid=self.pid, start_ticks=41, image=self.image))
                child = SimpleNamespace(pid=self.pid, poll=Mock(side_effect=[None, None, 7]), kill=Mock(),
                                        returncode=7, communicate=Mock())
                authorization, child_release = Mock(), Mock()
                if isinstance(failure, BaseException):
                    authorization.send.side_effect = failure
                else:
                    authorization.send.return_value = failure
                    authorization.close.side_effect = OSError("private close marker")
                with patch("calibrate_installed_mail.subprocess.Popen", return_value=child), patch(
                        "calibrate_installed_mail.socket.socketpair", return_value=(authorization, child_release)), patch(
                            "calibrate_installed_mail.kernel_filters", side_effect=[(2, 3), (2, 4)]), patch(
                                "calibrate_installed_mail.start_ticks", return_value=41), patch(
                                    "calibrate_installed_mail.exited", return_value=False), patch(
                                        "calibrate_installed_mail.monotonic_ns", side_effect=[self.started_ns, 301, 501, 602]):
                    with self.assertRaises(ProducerAuthorizationRefusal) as thrown:
                        one_process("synthetic launcher", "synthetic executable", self.image, "synthetic profile", 6,
                                    SimpleNamespace(fileno=lambda: 7), self.scope, "local-refusal", {}, channel,
                                    source_revision=self.source_revision)
                authorization.send.assert_called_once_with(self.scope.encode("ascii"), socket.MSG_DONTWAIT)
                child.kill.assert_not_called()
                result = refusal_result("local-refusal", thrown.exception)
                self.assertIsNone(result["requestCounts"])
                self.assertIsNone(result["receiverArrivals"])
                evidence = result["preAuthorization"]
                self.assertEqual(evidence["stage"], "authorization_write")
                self.assertEqual(evidence["authorization"], "delivery_unproved")
                self.assertEqual(evidence["scope"], self.scope)
                self.assertEqual((evidence["bindingConfirmedNs"], evidence["sealCheckPassedNs"], evidence["checkedNs"]),
                                 (301, 501, 602))
                self.assertTrue(evidence["markerProgress"]["orderedStartAndSeal"])
                self.assertTrue(all(evidence["kernelTopology"].values()))
                self.assertIsNone(evidence["childExitCode"])
                cleanup = "child_already_reaped" if isinstance(failure, BaseException) else "cleanup_unproved"
                self.assertEqual((evidence["cleanup"], evidence["cleanupExitCode"]), (cleanup, 7))
                self.assertNotIn("private authorization marker", json.dumps(result))
                self.assertNotIn("private close marker", json.dumps(result))

    def interrupted_authorization(self, scope, possible_handoff):
        channel = SimpleNamespace(scope=scope, activation=Mock(return_value=({}, (8, 9))), launched=Mock(), bind=Mock(),
                                  drain=Mock(), records=self.markers(scope=scope), input_failed=False, handle=5,
                                  process=SimpleNamespace(pid=self.pid, start_ticks=41, image=self.image))
        child = SimpleNamespace(pid=self.pid, poll=Mock(side_effect=[None, None, None]), kill=Mock(),
                                returncode=None, communicate=Mock())
        authorization, child_release = Mock(), Mock()
        attempted = []

        def finish_cleanup(*, timeout):
            self.assertEqual(timeout, 3)
            child.returncode = -9

        def interrupt_after_possible_handoff(packet, flags):
            attempted.append((packet, flags))
            raise KeyboardInterrupt("private handoff marker")

        child.communicate.side_effect = finish_cleanup
        authorization.send.side_effect = interrupt_after_possible_handoff
        write = (Mock(wraps=write_producer_authorization) if possible_handoff else
                 Mock(side_effect=KeyboardInterrupt("private prewrite marker")))
        with (
            patch("calibrate_installed_mail.subprocess.Popen", return_value=child),
            patch("calibrate_installed_mail.socket.socketpair", return_value=(authorization, child_release)),
            patch("calibrate_installed_mail.kernel_filters", side_effect=[(2, 3), (2, 4)]),
            patch("calibrate_installed_mail.start_ticks", return_value=41),
            patch("calibrate_installed_mail.exited", return_value=False),
            patch("calibrate_installed_mail.monotonic_ns", side_effect=[self.started_ns, 301, 501, 602]),
            patch("calibrate_installed_mail.write_producer_authorization", write),
        ):
            with self.assertRaises(ProducerAuthorizationRefusal) as thrown:
                one_process("synthetic launcher", "synthetic executable", self.image, "synthetic profile", 6,
                            SimpleNamespace(fileno=lambda: 7), scope, "cold", {}, channel,
                            source_revision=self.source_revision)
        write.assert_called_once_with(authorization, scope)
        self.assertEqual(authorization.send.call_count, int(possible_handoff))
        self.assertEqual(attempted, [(scope.encode("ascii"), socket.MSG_DONTWAIT)] if possible_handoff else [])
        authorization.close.assert_called_once_with()
        self.assertTrue(child_release.close.called)
        child.kill.assert_called_once_with()
        child.communicate.assert_called_once_with(timeout=3)
        observation = thrown.exception.observation
        self.assertEqual((observation["authorization"], observation["stage"], observation["scope"]),
                         ("delivery_unproved", "authorization_write", scope))
        self.assertEqual((observation["cleanup"], observation["cleanupExitCode"]), ("termination_requested_then_reaped", -9))
        self.assertTrue(observation["interruptionObserved"])
        self.assertTrue(all(observation["kernelTopology"].values()))
        self.assertEqual(observation["checkedNs"], 602)
        return thrown.exception

    def test_release_write_emits_one_exact_nonblocking_authorization_packet(self):
        writer, reader = socket.socketpair(socket.AF_UNIX, socket.SOCK_SEQPACKET)
        with writer, reader:
            reader.setblocking(False)
            write_producer_authorization(writer, self.scope)
            self.assertEqual(reader.recv(64), self.scope.encode("ascii"))
            with self.assertRaises(BlockingIOError):
                reader.recv(64)

    def test_refusal_retains_pre_authorization_facts_if_cleanup_cannot_reap(self):
        channel = SimpleNamespace(scope=self.scope, activation=Mock(return_value=({}, (8, 9))), launched=Mock(), bind=Mock(),
                                  drain=Mock(), records=self.markers()[:1], input_failed=True, handle=5,
                                  process=SimpleNamespace(pid=self.pid, start_ticks=41, image=self.image))
        child = SimpleNamespace(pid=self.pid, poll=Mock(return_value=None), kill=Mock(), returncode=None,
                                communicate=Mock(side_effect=subprocess.TimeoutExpired("private command marker", 3)))
        authorization, child_release = Mock(), Mock()
        with patch("calibrate_installed_mail.subprocess.Popen", return_value=child), patch(
                "calibrate_installed_mail.socket.socketpair", return_value=(authorization, child_release)), patch(
                    "calibrate_installed_mail.kernel_filters", return_value=(2, 3)), patch(
                        "calibrate_installed_mail.monotonic_ns", side_effect=[self.started_ns, 301, 501]):
            with self.assertRaises(ProducerAuthorizationRefusal) as thrown:
                one_process("synthetic launcher", "synthetic executable", "image", "synthetic profile", 6,
                            SimpleNamespace(fileno=lambda: 7), self.scope, "local-refusal", {}, channel)
        authorization.send.assert_not_called()
        child.kill.assert_called_once_with()
        result = refusal_result("local-refusal", thrown.exception)
        evidence = result["preAuthorization"]
        self.assertTrue(evidence["inputFailureObserved"])
        self.assertTrue(evidence["markerProgress"]["startMarkerObserved"])
        self.assertEqual(evidence["cleanup"], "cleanup_unproved")
        self.assertIsNone(evidence["cleanupExitCode"])
        self.assertNotIn("private command marker", json.dumps(result))

    def test_post_authorization_timeout_and_nonzero_exit_preserve_only_observed_native_records(self):
        authorization_ruling = {"scope": self.scope, "phase": "cold", "authorization": "sent", "stage": "authorized",
                                "boundProducer": {"pid": self.pid, "startTicks": 41, "imageSha256": self.image, "pidfdHeld": True}}
        uid = os.getuid()
        packet = decode(f"1 {self.scope} 3 120 1 preflight_token -".encode("ascii"))
        foreign = decode(f"1 {'7' * 32} 4 130 1 preflight_identity -".encode("ascii"))
        duplicate = decode(f"1 {self.scope} 6 130 1 preflight_identity -".encode("ascii"))
        late = decode(f"1 {self.scope} 7 141 1 preflight_identity -".encode("ascii"))
        for timed_out, observed in ((True, True), (False, True), (True, False), (False, False)):
            with self.subTest(timed_out=timed_out, observed=observed):
                child = SimpleNamespace(pid=self.pid, poll=Mock(side_effect=[None, None] if timed_out else [None, 7, 7]),
                                        kill=Mock(), returncode=7, communicate=Mock(return_value=(b"", b"private error")))
                channel = ObservationChannel.__new__(ObservationChannel)
                channel.scope = self.scope
                channel.process, channel.handle = Process(self.pid, uid, 41, self.image, 80, (4, 17)), 5
                channel.armed_ns, channel.input_failed, channel.records = 70, False, []
                channel.activation = Mock(return_value=({}, (8, 9)))
                channel.launched, channel.finish = Mock(), Mock()
                sender = (self.pid, uid, uid)
                records = [(packet, sender), (foreign, sender), (duplicate, sender), (duplicate, sender), (late, sender),
                           (packet, (self.pid + 1, uid, uid))] if observed else []
                def drain():
                    if channel.drain.call_count == 1:
                        channel.records.extend(records)
                    return "drained_to_empty"

                channel.drain = Mock(side_effect=drain)
                with (
                    patch("calibrate_installed_mail.subprocess.Popen", return_value=child),
                    patch("calibrate_installed_mail.socket.socketpair", return_value=(Mock(), Mock())),
                    patch("calibrate_installed_mail.kernel_filters", return_value=(2, 3)),
                    patch("calibrate_installed_mail.authorize_observed_producer", return_value=authorization_ruling),
                    patch("calibrate_installed_mail.time.monotonic", side_effect=[0, 76 if timed_out else 1]),
                    patch("calibrate_installed_mail.monotonic_ns", return_value=140),
                    patch("installed_mail_observer.monotonic_ns", return_value=140),
                    patch("installed_mail_observer.exited", return_value=True),
                ):
                    with self.assertRaises(ProducerExecutionRefusal) as thrown:
                        one_process("synthetic launcher", "synthetic executable", self.image, "synthetic profile", 6,
                                    SimpleNamespace(fileno=lambda: 7), self.scope, "cold", {}, channel)
                result = refusal_result("token-refusal", thrown.exception)
                execution = result["producerExecution"]
                self.assertEqual(result["preAuthorization"], authorization_ruling)
                self.assertEqual(execution["stage"], "carrier_wait" if timed_out else "carrier_reply")
                self.assertEqual(execution["waitedExitCode"], None if timed_out else 7)
                self.assertEqual(execution["cleanup"], "termination_requested_then_reaped" if timed_out else "child_already_reaped")
                self.assertEqual(execution["cleanupExitCode"], 7)
                native = execution["native"]
                self.assertEqual((native["source"], native["scope"], native["coverage"]),
                                 ("decoded_native_observer", self.scope, "incomplete"))
                self.assertEqual(native["producer"]["start_ticks"], 41)
                self.assertEqual(native["knownOccurrences"], {"preflight_token": 1} if observed else {})
                self.assertEqual(native["observedRecords"],
                                 [{"kind": "preflight_token", "sequence": 3, "monotonicNs": 120,
                                   "operation": 1, "attemptTag": None}] if observed else [])
                self.assertIs(native["inputFailureObserved"], observed)
                self.assertIs(native["unattributedInputObserved"], observed)
                self.assertIs(native["ambiguousSequenceOrTime"], observed)
                self.assertIsNone(native["requestCounts"])
                self.assertIsNone(result["requestCounts"])
                self.assertNotIn("private error", json.dumps(result))
                self.assertEqual(child.kill.call_count, int(timed_out))
                self.assertEqual(channel.drain.call_count, 1 if timed_out else 2)
                if timed_out:
                    self.assertNotIn("queuedNativeDrain", execution)
                else:
                    self.assertEqual(execution["queuedNativeDrain"], {
                        "exitObservedNs": 140, "readOutcome": "drained_to_empty", "heldExitSignaled": True,
                        "decodedRecordsAdded": 0,
                    })
                channel.finish.assert_not_called()

    def test_first_nonzero_poll_preserves_one_queued_kernel_attributed_batch(self):
        pid, uid = os.getpid(), os.getuid()
        variants = ("matching", "empty", "foreign_and_late", "binding_mismatch", "held_exit_unsignaled",
                    "held_exit_unavailable", "read_unavailable", "zero_exit_rejected_reply")
        for variant in variants:
            with self.subTest(variant=variant), closing(ObservationChannel()) as channel, closing(channel.writer.dup()) as sender:
                channel.armed_ns = 100
                channel.process = Process(pid, uid, 41, self.image, 80, (4, 17))
                channel.handle = os.pidfd_open(pid)
                authorization_ruling = {
                    "scope": channel.scope, "phase": "cold", "authorization": "sent", "stage": "authorized",
                    "boundProducer": {"pid": pid, "startTicks": 42 if variant == "binding_mismatch" else 41,
                                      "imageSha256": self.image, "pidfdHeld": True},
                }
                if variant == "foreign_and_late":
                    sender.send(f"1 {'7' * 32} 3 120 1 preflight_token -".encode("ascii"))
                    sender.send(f"1 {channel.scope} 4 141 1 preflight_identity -".encode("ascii"))
                elif variant != "empty":
                    sender.send(f"1 {channel.scope} 3 120 1 preflight_token -".encode("ascii"))
                withheld = {"binding_mismatch", "held_exit_unsignaled", "held_exit_unavailable", "zero_exit_rejected_reply"}
                buffered_variants = {"read_unavailable", "held_exit_unsignaled", "held_exit_unavailable", "zero_exit_rejected_reply"}
                if variant in buffered_variants:
                    # Preserve an earlier decoded fact even when the last queued read is refused or fails.
                    buffered = decode(f"1 {channel.scope} 2 110 1 preflight_identity -".encode("ascii"))
                    channel.records.append((buffered, (pid, uid, uid)))
                exit_code = 0 if variant == "zero_exit_rejected_reply" else 7
                child = SimpleNamespace(pid=pid, poll=Mock(return_value=exit_code), kill=Mock(), returncode=exit_code,
                                        communicate=Mock(return_value=(b"", b"private carrier error")))
                reader = (Mock(recvmsg=Mock(side_effect=OSError("private receiver error")))
                          if variant == "read_unavailable" else channel.reader)
                with (
                    patch.object(channel, "reader", reader),
                    patch.object(channel, "drain", wraps=channel.drain) as drain,
                    patch.object(channel, "finish") as finish,
                    patch("calibrate_installed_mail.subprocess.Popen", return_value=child),
                    patch("calibrate_installed_mail.socket.socketpair", return_value=(Mock(), Mock())),
                    patch("calibrate_installed_mail.kernel_filters", return_value=(2, 3)),
                    patch("calibrate_installed_mail.authorize_observed_producer", return_value=authorization_ruling),
                    patch("calibrate_installed_mail.monotonic_ns", return_value=140),
                    patch("installed_mail_observer.monotonic_ns", return_value=140),
                    patch("installed_mail_observer.exited", return_value=variant != "held_exit_unsignaled",
                          side_effect=OSError("private exit probe failure") if variant == "held_exit_unavailable" else None) as held_exit,
                ):
                    with self.assertRaises(ProducerExecutionRefusal) as thrown:
                        one_process("synthetic launcher", "synthetic executable", self.image, "synthetic profile", 6,
                                    SimpleNamespace(fileno=lambda: 7), channel.scope, "cold", {}, channel)
                result = refusal_result("local-refusal", thrown.exception)
                execution = result["producerExecution"]
                if variant == "zero_exit_rejected_reply":
                    self.assertNotIn("queuedNativeDrain", execution)
                else:
                    queued = execution["queuedNativeDrain"]
                    expected_read = {"binding_mismatch": "original_binding_unproved", "held_exit_unsignaled": "held_exit_unsignaled",
                                     "held_exit_unavailable": "held_exit_unavailable", "read_unavailable": "read_unavailable"}
                    self.assertEqual(queued["readOutcome"], expected_read.get(variant, "drained_to_empty"))
                    self.assertEqual(queued["exitObservedNs"], 140)
                    self.assertIs(queued["heldExitSignaled"],
                                  None if variant in {"binding_mismatch", "held_exit_unavailable"} else variant != "held_exit_unsignaled")
                    self.assertEqual(queued["decodedRecordsAdded"],
                                     {"matching": 1, "foreign_and_late": 2, "empty": 0, "read_unavailable": 0}.get(variant))
                self.assertEqual(drain.call_count, int(variant not in withheld))
                self.assertEqual(held_exit.call_count, int(variant not in {"binding_mismatch", "zero_exit_rejected_reply"}))
                finish.assert_not_called()
                child.kill.assert_not_called()
                self.assertEqual((execution["waitedExitCode"], execution["cleanupExitCode"], execution["cleanup"]),
                                 (exit_code, exit_code, "child_already_reaped"))
                self.assertIsNone(result["requestCounts"])
                self.assertIsNone(result["receiverArrivals"])
                self.assertNotIn("private", json.dumps(result))
                native = execution["native"]
                if variant == "binding_mismatch":
                    self.assertIsNone(native)
                else:
                    known = {"preflight_identity": 1} if variant in buffered_variants else (
                        {"preflight_token": 1} if variant == "matching" else {})
                    self.assertEqual(native["knownOccurrences"], known)
                    self.assertIsNone(native["requestCounts"])
                    self.assertIs(native["unattributedInputObserved"], variant == "foreign_and_late")
                    self.assertIs(native["ambiguousSequenceOrTime"], variant == "foreign_and_late")

    def test_ordinary_launcher_refusal_keeps_verified_package_and_never_arms_a_producer(self):
        receipts = []
        for index in (1, 2):
            with self.subTest(index=index), tempfile.TemporaryDirectory() as output:
                root = pathlib.Path(output)
                desktop, manifest, evidence = (root / name for name in ("kareero", "release.json", "receipt.json"))
                data = str(index).encode("ascii")
                desktop.write_bytes(data)
                image = hashlib.sha256(data).hexdigest()
                revision = str(index) * 40
                manifest.write_text(json.dumps({"revision": revision, "files": {"kareero": {"bytes": len(data), "sha256": image}}}))
                manifest_sha = hashlib.sha256(manifest.read_bytes()).hexdigest()
                args = SimpleNamespace(launcher=root / "unverified", release_manifest=manifest,
                                       manifest_sha256=manifest_sha, package_source_revision=revision, case="local-refusal",
                                       evidence=evidence)
                with (
                    patch("calibrate_installed_mail.argparse.ArgumentParser.parse_args", return_value=args),
                    patch("calibrate_installed_mail.namespace_is_closed"),
                    patch("calibrate_installed_mail.processes", return_value={1: 11, os.getpid(): 22}),
                    patch("calibrate_installed_mail.secrets.token_hex", return_value=str(index) * 32),
                    patch("calibrate_installed_mail.FixtureReceiver") as receiver,
                    patch("calibrate_installed_mail.ObservationChannel") as channel,
                    patch("calibrate_installed_mail.one_process") as launch,
                ):
                    self.assertEqual(main(), 1)
                result = json.loads(evidence.read_text())
                self.assertEqual(result["reason"], "normal installed launcher does not select the pinned desktop")
                self.assertEqual((result["releaseManifestSha256"], result["packageSourceRevision"], result["desktopSha256"],
                                  result["calibrationScope"]), (manifest_sha, revision, image, str(index) * 32))
                self.assertTrue(result["packageIdentityVerified"])
                self.assertFalse(result["ordinaryLauncherVerified"])
                self.assertIsNone(result["requestCounts"])
                self.assertIsNone(result["receiverArrivals"])
                self.assertNotIn(str(root), json.dumps(result))
                receiver.assert_not_called()
                channel.assert_not_called()
                launch.assert_not_called()
                receipts.append(result)
        self.assertNotEqual(receipts[0], receipts[1])

    def test_only_exact_manifest_source_arms_the_receiver_with_a_matching_installed_launcher(self):
        expected = "b" * 40
        for manifest_source, approved, reason in (
            (None, expected, "package manifest source revision unavailable"),
            ("private unverified revision", expected, "package manifest source revision unavailable"),
            ("c" * 40, expected, "package source revision differs from approved pin"),
            (expected, "private expected value", "expected package source revision unavailable"),
            (expected, expected, "receiver fixture intentionally not armed"),
        ):
            with self.subTest(reason=reason), tempfile.TemporaryDirectory() as output:
                root = pathlib.Path(output)
                desktop, manifest, evidence = (root / name for name in ("kareero", "release.json", "receipt.json"))
                launcher = root / ".local/bin/kareero"
                launcher.parent.mkdir(parents=True)
                launcher.symlink_to(desktop)
                data = b"synthetic package binary"
                desktop.write_bytes(data)
                image = hashlib.sha256(data).hexdigest()
                entry = {"files": {"kareero": {"bytes": len(data), "sha256": image}}}
                if manifest_source is not None:
                    entry["revision"] = manifest_source
                manifest.write_text(json.dumps(entry))
                manifest_sha = hashlib.sha256(manifest.read_bytes()).hexdigest()
                args = SimpleNamespace(launcher=launcher, release_manifest=manifest, manifest_sha256=manifest_sha,
                                       package_source_revision=approved, case="local-refusal", evidence=evidence)
                with (
                    patch.dict(os.environ, HOME=str(root)),
                    patch("calibrate_installed_mail.argparse.ArgumentParser.parse_args", return_value=args),
                    patch("calibrate_installed_mail.namespace_is_closed"),
                    patch("calibrate_installed_mail.processes", return_value={1: 11, os.getpid(): 22}),
                    patch("calibrate_installed_mail.secrets.token_hex", return_value="9" * 32),
                    patch("calibrate_installed_mail.FixtureReceiver",
                          side_effect=CalibrationRefusal("receiver fixture intentionally not armed")) as receiver,
                    patch("calibrate_installed_mail.ObservationChannel") as channel,
                    patch("calibrate_installed_mail.one_process") as launch,
                ):
                    self.assertEqual(main(), 1)
                result = json.loads(evidence.read_text())
                matching = manifest_source == approved == expected
                self.assertEqual(result["reason"], reason)
                self.assertEqual((result["releaseManifestSha256"], result["desktopSha256"], result["calibrationScope"]),
                                 (manifest_sha, image, "9" * 32))
                self.assertTrue(result["releaseManifestVerified"] and result["desktopIdentityVerified"])
                self.assertIs(result["packageIdentityVerified"], matching)
                self.assertIs(result["ordinaryLauncherVerified"], matching)
                self.assertEqual(result["packageSourceRevision"], expected if matching else None)
                self.assertEqual(result["manifestSourceRevision"],
                                 manifest_source if manifest_source in {expected, "c" * 40} else None)
                self.assertEqual(result["expectedPackageSourceRevision"], expected if approved == expected else None)
                self.assertIsNone(result["requestCounts"])
                self.assertIsNone(result["receiverArrivals"])
                self.assertNotIn("private", json.dumps(result))
                self.assertEqual(receiver.call_count, int(matching))
                channel.assert_not_called()
                launch.assert_not_called()

    def run_serialized_case(self, fault=None, *, manifest=None, scope="1" * 32, partial_unavailable=None):
        case = "accepted"
        arrivals = [{"kind": kind, "monotonicNs": timestamp, "attemptTag": None}
                    for kind, timestamp in [("token", 45), ("identity", 55), ("token", 95), ("identity", 105)]]
        warm, warm_receiver = joined_timeline(case, arrivals)
        tag = warm["operationEvidence"][0]["attemptTag"]
        arrivals.append({"kind": "send", "handlerEnteredNs": 112, "monotonicNs": 115, "mimeValidatedNs": 116,
                         "acknowledgementWrittenNs": 119, "attemptTag": tag})
        warm_receiver["acceptedConnections"] = len(arrivals)
        warm.update(requestCounts=dict(zip(STAGES, OBSERVED[case], strict=True)),
                    producer={"pid": 11, "start_ticks": 21, "image": self.image})
        cold, cold_receiver = joined_timeline(case, [], phase="cold", kinds=())
        cold.update(scope="2" * 32, observedStartNs=220, observedTerminalNs=230, observedEndNs=240,
                    requestCounts=dict.fromkeys(STAGES, 0), producer={"pid": 11, "start_ticks": 22, "image": self.image},
                    preAuthorization={"phase": "cold", "scope": "2" * 32, "authorization": "sent"})
        warm_receiver["calibrationScope"] = scope
        cold_receiver.update(scope=cold["scope"], calibrationScope=scope, startNs=219, closeNs=245)
        original = ({"attemptId": "attempt", "status": "sent"}, [("attempt",)], [("attempt", "mail", 1)])
        terminal_readback = {"scope": warm["scope"], "originalOperationScope": warm["scope"], "status": "sent",
                             "attemptTag": tag, "claimCount": 1, "readStartedNs": 206, "readFinishedNs": 207}
        cold_readback = terminal_readback | {"scope": cold["scope"], "readStartedNs": 246, "readFinishedNs": 247}
        desktop = pathlib.Path(__file__).resolve()
        launcher = Mock()
        launcher.absolute.return_value = pathlib.Path(os.environ["HOME"]) / ".local/bin/kareero"
        launcher.resolve.return_value = desktop
        warm_channel = SimpleNamespace(scope=warm["scope"], close=Mock())
        cold_channel = SimpleNamespace(scope=cold["scope"], close=Mock())
        release_failure = {"phase": "cold", "scope": cold_channel.scope, "checkedNs": 501,
                           "authorization": "delivery_unproved", "stage": "authorization_write",
                           "cleanup": "child_already_reaped", "cleanupExitCode": 7}
        native_partial = {"source": "decoded_native_observer", "scope": cold_channel.scope, "coverage": "incomplete",
                          "knownOccurrences": {"preflight_token": 1}, "requestCounts": None}
        receiver_partial = {"source": "independent_fixture_receiver", "case": case, "calibrationScope": scope,
                            "phase": "cold", "scope": cold_channel.scope, "coverage": "incomplete",
                            "receiverArrivals": None, "facts": [{"kind": "token", "monotonicNs": 226, "attemptTag": None}]}
        execution = {"stage": "carrier_wait", "waitedExitCode": None, "native": native_partial, "outcome": None,
                     "cleanup": "termination_requested_then_reaped", "cleanupExitCode": -9}
        started = {"started": True}
        boundaries = [started, warm_receiver, started, cold_receiver]
        launches = [(warm, {"outcome": "sent"}, True), (cold, {"outcome": "sent"}, True)]
        readbacks = [(original, terminal_readback), (original, cold_readback)]
        if fault == "warm_release":
            launches[0] = ProducerAuthorizationRefusal("producer topology was not independently sealed", {
                "scope": warm_channel.scope, "phase": "warm", "stage": "seal_wait", "authorization": "withheld",
            })
        elif fault == "warm_durable_readback":
            readbacks[0] = sqlite3.OperationalError("private warm readback marker")
        elif fault == "warm_malformed_receipt":
            readbacks[0] = CalibrationRefusal("invalid Goal Agent delivery receipt")
        elif fault == "warm_contradictory_receipt":
            readbacks[0] = CalibrationRefusal("unsettled mail claim lacks an absent receipt")
        elif fault == "receiver_begin":
            boundaries[2] = CalibrationRefusal("receiver did not prove a drained interval")
        elif fault == "receiver_end":
            boundaries[3] = CalibrationRefusal("receiver did not prove a drained interval")
        elif fault == "missing_end_receipt":
            boundaries[3] = None
        elif fault in {"incomplete_drain", "drain_and_readback"}:
            boundaries[3] = cold_receiver | {"coverage": "incomplete", "handlerFailures": 1}
            if fault == "drain_and_readback":
                readbacks[1] = OSError("private readback marker")
        elif fault == "producer_authorization":
            launches[1] = ProducerAuthorizationRefusal("producer authorization delivery unproved", release_failure)
        elif fault == "producer_withheld":
            release_failure = release_failure | {"stage": "release_check", "authorization": "withheld"}
            launches[1] = ProducerAuthorizationRefusal("producer authorization withheld at the release check", release_failure)
        elif fault == "producer_execution":
            launches[1] = ProducerExecutionRefusal("installed producer did not close", cold["preAuthorization"], execution)
        elif fault == "durable_readback":
            readbacks[1] = OSError("private readback marker")
        counts = {"token": 2, "identity": 2, "send": 1}
        partial = Mock(return_value=(receiver_partial, None))
        if partial_unavailable == "receiver_snapshot_unavailable":
            partial.side_effect = OSError("private receiver snapshot error")
        elif partial_unavailable is not None:
            partial.return_value = (None, partial_unavailable)
        receiver = SimpleNamespace(boundary=Mock(side_effect=boundaries), finish_identity=Mock(),
                                   serve_forever=Mock(), shutdown=Mock(), lock=threading.Lock(), counts=counts,
                                   aborted_connections=0, failures=0, valid_send=True, received_attempt="attempt",
                                   held_evidence=None, partial_snapshot=partial)
        thread = Mock()
        thread.is_alive.return_value = False
        if fault == "cleanup":
            receiver.shutdown.side_effect = OSError("private shutdown marker")
            cold_channel.close.side_effect = OSError("private descriptor marker")
        launch = Mock(side_effect=launches)
        interrupt_faults = {"producer_interrupt_before", "producer_interrupt_after"}
        interrupted = []
        if fault in interrupt_faults:
            def launch_with_interrupt(*arguments, **_):
                if arguments[7] != "cold":
                    return launches[0]
                refusal = self.interrupted_authorization(cold_channel.scope, fault == "producer_interrupt_after")
                interrupted.append(refusal)
                raise refusal

            launch.side_effect = launch_with_interrupt
        readback = Mock(side_effect=readbacks)
        manifest = "c" * 64 if manifest is None else manifest

        def verify_package(_path, supplied_manifest, supplied_revision, evidence):
            evidence.update(releaseManifestSha256=supplied_manifest, releaseManifestVerified=True,
                            desktopSha256=self.image, desktopIdentityVerified=True, manifestSourceRevision=self.source_revision,
                            packageSourceRevision=supplied_revision, packageIdentityVerified=True)
            return desktop, self.image, self.source_revision

        with tempfile.TemporaryDirectory() as output:
            evidence_path = pathlib.Path(output) / "synthetic-receipt.json"
            args = SimpleNamespace(launcher=launcher, release_manifest=desktop, manifest_sha256=manifest,
                                   package_source_revision=self.source_revision, case=case, evidence=evidence_path)
            with (
                patch("calibrate_installed_mail.argparse.ArgumentParser.parse_args", return_value=args),
                patch("calibrate_installed_mail.namespace_is_closed"),
                patch("calibrate_installed_mail.processes", return_value={1: 11, os.getpid(): 22}),
                patch("calibrate_installed_mail.release_pin", side_effect=verify_package) as pin,
                patch("calibrate_installed_mail.secrets.token_hex", return_value=scope),
                patch("calibrate_installed_mail.FixtureReceiver", return_value=nullcontext(receiver)),
                patch("calibrate_installed_mail.ObservationChannel", side_effect=[warm_channel, cold_channel]),
                patch("calibrate_installed_mail.threading.Thread", return_value=thread),
                patch("calibrate_installed_mail.timed_durable_readback", readback),
                patch("calibrate_installed_mail.one_process", launch),
            ):
                self.assertEqual(main(), int(fault is not None))
                if fault in interrupt_faults:
                    original = evidence_path.read_bytes()
                    with self.assertRaisesRegex(CalibrationRefusal, "protected evidence already exists"):
                        main()
                    self.assertEqual(evidence_path.read_bytes(), original)
            result = json.loads(evidence_path.read_text())
        self.assertEqual(pin.call_count, 1)
        self.assertEqual(pin.call_args.args[:3], (desktop, manifest, self.source_revision))
        self.assertEqual((result["releaseManifestSha256"], result["packageSourceRevision"], result["desktopSha256"],
                          result["calibrationScope"]), (manifest, self.source_revision, self.image, scope))
        self.assertTrue(result["packageIdentityVerified"] and result["ordinaryLauncherVerified"])
        receiver.shutdown.assert_called_once_with()
        thread.join.assert_called_once_with(timeout=3)
        self.assertNotIn("private ", json.dumps(result))
        if fault == "warm_release":
            self.assertEqual(result["preAuthorization"], launches[0].observation)
            self.assertNotIn("warm", result)
            self.assertEqual(launch.call_count, 1)
            readback.assert_not_called()
            receiver.boundary.assert_called_once_with("begin", "warm", warm_channel.scope)
            return result
        self.assertEqual(result["warm"], warm)
        self.assertEqual(result["warmReceiver"], warm_receiver)
        self.assertEqual(result["warmOutcome"], "sent")
        if fault in {"warm_durable_readback", "warm_malformed_receipt", "warm_contradictory_receipt"}:
            self.assertEqual(result["warmTimeline"], "durable_readback_unproved")
            if fault == "warm_malformed_receipt":
                self.assertEqual(result["reason"], "invalid Goal Agent delivery receipt")
            if fault == "warm_contradictory_receipt":
                self.assertEqual(result["reason"], "unsettled mail claim lacks an absent receipt")
            self.assertIsNone(result["terminalReadback"])
            self.assertIsNone(result["requestCounts"])
            self.assertIsNone(result["receiverArrivals"])
            self.assertNotIn("cold", result)
            self.assertEqual(launch.call_count, 1)
            self.assertEqual(readback.call_count, 1)
            return result
        self.assertEqual(result["warmArrivals"], counts)
        self.assertEqual(result["acknowledgementChronology"], "complete")
        self.assertEqual(result["terminalReadback"], terminal_readback)
        expected_boundaries = [
            ("begin", "warm", warm_channel.scope), ("end", "warm", warm_channel.scope), ("begin", "cold", cold_channel.scope),
            ("end", "cold", cold_channel.scope),
        ]
        no_cold_result = fault in ({"receiver_begin", "producer_authorization", "producer_withheld", "producer_execution"}
                                   | interrupt_faults)
        self.assertEqual([call.args for call in receiver.boundary.call_args_list],
                         expected_boundaries[:3] if no_cold_result else expected_boundaries)
        self.assertEqual([call.args[7] for call in launch.call_args_list], [case] if fault == "receiver_begin" else [case, "cold"])
        no_cold_readback = no_cold_result or fault in {"receiver_end", "missing_end_receipt"}
        self.assertEqual(readback.call_count, 1 if no_cold_readback else 2)
        if fault in {"receiver_end", "missing_end_receipt", "producer_authorization", "producer_execution"} | interrupt_faults:
            receiver.partial_snapshot.assert_called_once_with("cold", cold_channel.scope)
            self.assertEqual(result["coldReceiverPartial"], receiver_partial if partial_unavailable is None else None)
            self.assertEqual(result["coldReceiverPartialObservation"], {
                "status": "observed" if partial_unavailable is None else "unavailable", "reason": partial_unavailable,
            })
        else:
            receiver.partial_snapshot.assert_not_called()
            self.assertIsNone(result["coldReceiverPartial"])
            self.assertEqual(result["coldReceiverPartialObservation"], {"status": "not_attempted", "reason": None})
        expected_native = native_partial if fault == "producer_execution" else (None if no_cold_result else cold)
        self.assertEqual(result["cold"], expected_native)
        self.assertEqual(result["coldOutcome"], None if no_cold_result else "sent")
        if fault:
            self.assertEqual(result["coverage"], "incomplete")
            for field in ("coldArrivals", "requestCounts", "receiverArrivals"):
                self.assertIsNone(result[field], field)
            if result["inventory"] is not None:
                self.assertIsNone(result["inventory"]["requestCountsByPhase"])
        if fault in {"receiver_begin", "receiver_end", "producer_authorization", "producer_execution", "durable_readback"}:
            self.assertEqual(result["coldFailure"]["boundary"], fault)
            self.assertIsNone(result["coldReadback"])
        if fault in {"producer_authorization", "producer_withheld"}:
            self.assertEqual(result["preAuthorization"], release_failure)
            self.assertEqual(result["coldFailure"]["boundary"], "producer_authorization")
        if fault in interrupt_faults:
            self.assertEqual(len(interrupted), 1)
            self.assertEqual(result["preAuthorization"], interrupted[0].observation)
            self.assertEqual(result["coldFailure"], {"boundary": "producer_authorization",
                                                     "reason": "producer authorization write interrupted"})
            self.assertIsNone(result["coldReadback"])
        if fault == "producer_execution":
            self.assertEqual(result["preAuthorization"], cold["preAuthorization"])
            self.assertEqual(result["coldExecution"], execution)
        if fault in {"receiver_begin", "receiver_end", "missing_end_receipt"}:
            self.assertIsNone(result["coldReceiver"])
        if fault == "missing_end_receipt":
            self.assertEqual(result["coldFailure"], {"boundary": "receiver_end", "reason": "receiver end receipt unavailable"})
        if fault in {"incomplete_drain", "drain_and_readback"}:
            self.assertEqual(result["coldReceiver"], boundaries[3])
            self.assertEqual(result["coldFailure"]["boundary"], "receiver_end")
            self.assertEqual(result["coldReadback"], cold_readback if fault == "incomplete_drain" else None)
        if fault == "drain_and_readback":
            self.assertEqual(result["coldAdditionalFailures"], [
                {"boundary": "durable_readback", "reason": "fixture evidence unavailable"},
            ])
        if fault == "cleanup":
            self.assertEqual(result["cleanupUnproved"], ["receiver_shutdown", "case_resources"])
            self.assertEqual(result["coldReadback"], cold_readback)
        if fault is None:
            self.assertEqual(result["coldReceiver"], cold_receiver)
            self.assertEqual(result["coldReadback"], cold_readback)
            self.assertEqual(result["coldArrivals"], {})
            self.assertEqual(result["inventory"]["requestCountsByPhase"]["cold"], dict.fromkeys(STAGES, 0))
            self.assertTrue(result["originalColdStateRetained"])

    def test_serialized_warm_refusal_keeps_verified_manifest_and_case_identity(self):
        first = self.run_serialized_case("warm_release", manifest="c" * 64, scope="3" * 32)
        manifest_changed = self.run_serialized_case("warm_release", manifest="d" * 64, scope="3" * 32)
        scope_changed = self.run_serialized_case("warm_release", manifest="c" * 64, scope="4" * 32)
        self.assertEqual(manifest_changed, first | {"releaseManifestSha256": "d" * 64})
        self.assertEqual(scope_changed, first | {"calibrationScope": "4" * 32})

    def test_serialized_cold_receiver_and_producer_failures_keep_available_phase_evidence(self):
        for fault in ("receiver_begin", "receiver_end", "missing_end_receipt", "incomplete_drain", "drain_and_readback",
                      "producer_authorization", "producer_withheld", "producer_execution", "durable_readback", "cleanup"):
            with self.subTest(fault=fault):
                self.run_serialized_case(fault)

    def test_serialized_completed_warm_and_cold_intervals_qualify_the_original_readback(self):
        self.run_serialized_case()

    def test_warm_durable_readback_failure_retains_the_original_phase_evidence(self):
        for fault in ("warm_durable_readback", "warm_malformed_receipt", "warm_contradictory_receipt"):
            with self.subTest(fault=fault):
                self.run_serialized_case(fault)

    def test_interrupted_cold_release_writes_one_exclusive_receipt_with_scoped_partial_evidence(self):
        for fault in ("producer_interrupt_before", "producer_interrupt_after"):
            with self.subTest(fault=fault):
                self.run_serialized_case(fault)

    def test_unavailable_receiver_snapshot_is_distinct_from_intentionally_unobserved(self):
        for unavailable in ("receiver_busy", "receiver_interval_unmatched", "receiver_snapshot_unavailable"):
            with self.subTest(unavailable=unavailable):
                self.run_serialized_case("producer_authorization", partial_unavailable=unavailable)
        self.run_serialized_case("producer_withheld")


class InstalledMailCalibrationTests(unittest.TestCase):
    def test_partial_receiver_snapshot_copies_scoped_facts_from_open_or_drained_intervals(self):
        receiver = FixtureReceiver.__new__(FixtureReceiver)
        receiver.lock, receiver.case = threading.Lock(), "local-refusal"
        receiver.clock_namespace, receiver.calibration_scope = clock_namespace(), "3" * 32
        scope = "2" * 32
        receiver.interval = ReceiverInterval("cold", scope, 100, (0, 0, 0, 0))
        receiver.boundary_result = None
        with receiver.lock:
            fact = receiver.record_fact("token", 120)
            receiver.record_fact("identity", 199)
        with patch("calibrate_installed_mail.monotonic_ns", return_value=140):
            held, reason = receiver.partial_snapshot("cold", scope)
            self.assertIsNone(reason)
            self.assertEqual(receiver.partial_snapshot("warm", scope), (None, "receiver_interval_unmatched"))
            self.assertEqual(receiver.partial_snapshot("cold", "8" * 32), (None, "receiver_interval_unmatched"))
            with receiver.lock:
                self.assertEqual(receiver.partial_snapshot("cold", scope), (None, "receiver_busy"))
        self.assertEqual((held["receiverIntervalCoverage"], held["closeNs"], held["coverage"]),
                         ("open", None, "incomplete"))
        self.assertIsNone(held["receiverArrivals"])
        self.assertEqual(held["facts"], [fact])
        fact["monotonicNs"] = 125
        self.assertEqual(held["facts"][0]["monotonicNs"], 120)
        receiver.interval = None
        receiver.boundary_result = {"case": receiver.case, "calibrationScope": receiver.calibration_scope,
                                    "phase": "cold", "scope": scope, "coverage": "complete", "clockBasis": held["clockBasis"],
                                    "startNs": 100, "closeNs": 135, "facts": [fact]}
        with patch("calibrate_installed_mail.monotonic_ns", return_value=140):
            drained, reason = receiver.partial_snapshot("cold", scope)
            self.assertIsNone(reason)
        self.assertEqual((drained["receiverIntervalCoverage"], drained["closeNs"], drained["coverage"]),
                         ("complete", 135, "incomplete"))
        self.assertEqual(drained["facts"], [fact])
        self.assertIsNone(drained["receiverArrivals"])

    def test_receiver_matches_exact_approved_mime_and_preexisting_claim(self):
        body = "This message is generated only for local mail observation."
        message = EmailMessage()
        message["From"] = "sender@example.invalid"
        message["To"] = "receiver@example.invalid"
        message["Subject"] = "Synthetic mail observation"
        message["Message-ID"] = "<synthetic-attempt@application.kareero.local>"
        message["Date"] = formatdate(usegmt=True)
        message["MIME-Version"] = "1.0"
        message["Content-Type"] = "text/plain; charset=UTF-8"
        message["Content-Transfer-Encoding"] = "base64"
        message.set_payload(base64.b64encode(body.encode("utf-8")).decode("ascii"))
        expected = []
        for name, data in [("CV.docx", b"synthetic CV"), ("Cover letter.docx", b"synthetic letter")]:
            message.add_attachment(data, maintype="application", subtype=DOCX.split("/", 1)[1], filename=name)
            expected.append({"name": name, "bytes": len(data), "sha256": hashlib.sha256(data).hexdigest()})
        message.set_boundary("kareero-" + "0" * 32)
        for part in message.iter_parts():
            del part["MIME-Version"]
        app = {"attemptId": "synthetic-attempt", "status": "uncertain", "receipt": None, "review": {
            "recipient": "receiver@example.invalid", "subject": "Synthetic mail observation",
            "body": body, "attachments": expected,
        }}
        claims = [("synthetic-attempt",)]
        reservations = [("synthetic-attempt", "mail", 0)]
        wire = policy.SMTP.clone(max_line_length=998)
        same_application_material(message.as_bytes(policy=wire), app, claims, reservations)
        with self.assertRaisesRegex(ValueError, "before its exact claim"):
            same_application_material(message.as_bytes(policy=wire), app, [], reservations)

        attempt = app["attemptId"]
        receipt = {"attemptId": attempt, "providerRef": "synthetic-reference", "settledAt": "2026-01-02T03:04:05Z"}
        scope = "1" * 32
        tag = hashlib.sha256((scope + attempt).encode("ascii")).hexdigest()
        producer = SimpleNamespace(pid=123, uid=os.getuid())
        event_kinds = ("preflight_token", "preflight_identity", "claim_committed",
                       "dispatch_entered", "dispatch_token", "dispatch_identity")
        channel = SimpleNamespace(
            scope=scope, process=producer,
            records=[
                (SimpleNamespace(scope=scope, kind=kind, operation=1, attempt=tag, seq=sequence),
                 (producer.pid, producer.uid, 0))
                for sequence, kind in enumerate(event_kinds, 1)
            ],
        )
        for delivered in (None, receipt):
            with self.subTest(delivery_receipt=delivered), tempfile.TemporaryDirectory() as temporary:
                profile = pathlib.Path(temporary)
                path = profile / "goal-agent.sqlite3"
                with closing(sqlite3.connect(path, isolation_level=None)) as writer:
                    initialize_goal_agent_snapshot(writer, 2, app | {"receipt": delivered})
                    writer.execute("INSERT INTO delivery_claims VALUES ('delivery',?,'synthetic-goal')", (attempt,))
                    writer.execute("INSERT INTO submission_sources VALUES ('posting',NULL,?,'synthetic-goal','mail',0)",
                                   (attempt,))
                before = path.read_bytes()
                receiver = FixtureReceiver.__new__(FixtureReceiver)
                receiver.profile = profile
                receiver.pending_identity = threading.Event()
                receiver.pending_identity.set()
                receiver.release_identity = threading.Event()
                receiver.held_attempt = attempt
                receiver.held_evidence = None
                receiver.lock = threading.Lock()
                receiver.counts = Counter(token=2, identity=2)
                current = current_application(profile)
                if delivered is None:
                    receiver.prove_live_hold(channel)
                    self.assertTrue(receiver.release_identity.is_set())
                    self.assertEqual(receiver.held_evidence["attemptTag"], tag)
                    same_application_material(message.as_bytes(policy=wire), *current)
                else:
                    with self.assertRaisesRegex(CalibrationRefusal, "unsettled mail claim"):
                        receiver.prove_live_hold(channel)
                    self.assertFalse(receiver.release_identity.is_set())
                    self.assertIsNone(receiver.held_evidence)
                    with self.assertRaisesRegex(CalibrationRefusal, "unsettled mail claim"):
                        same_application_material(message.as_bytes(policy=wire), *current)
                self.assertEqual(path.read_bytes(), before)
                self.assertEqual(list(profile.iterdir()), [path])
        attachment = list(message.iter_attachments())[0]
        attachment.replace_header("Content-Type", "application/octet-stream")
        with self.assertRaisesRegex(ValueError, "media type or role differs"):
            same_application_material(message.as_bytes(policy=wire), app, claims, reservations)
        attachment.replace_header("Content-Type", DOCX)
        # Add a second raw header, bypassing EmailMessage's construction guard.
        with self.assertRaisesRegex(ValueError, "missing, duplicated or invalid headers"):
            same_application_material(b"Subject: Duplicate\r\n" + message.as_bytes(policy=wire),
                                      app, claims, reservations)

    def test_application_claim_and_reservation_share_one_sqlite_snapshot(self):
        connect = sqlite3.connect
        with tempfile.TemporaryDirectory() as temporary:
            profile = pathlib.Path(temporary)
            writer = connect(profile / "goal-agent.sqlite3", isolation_level=None)
            try:
                writer.execute("PRAGMA journal_mode=WAL")
                initialize_goal_agent_snapshot(
                    writer, 2, {"attemptId": "original", "status": "uncertain", "receipt": None})
                writer.execute("INSERT INTO delivery_claims VALUES ('delivery','original','synthetic-goal')")
                writer.execute(
                    "INSERT INTO submission_sources VALUES ('posting',NULL,'original','synthetic-goal','mail',0)")

                class InterleavedReader:
                    def __init__(self, path, **options):
                        self.connection = connect(path, **options)

                    def execute(self, query):
                        reply = self.connection.execute(query)
                        if query != "SELECT state FROM sessions":
                            return reply
                        rows = reply.fetchall()
                        writer.executescript(
                            "BEGIN;"
                            "UPDATE sessions SET state='{\"applications\":[{\"attemptId\":\"replacement\","
                            "\"status\":\"uncertain\",\"receipt\":null}]}';"
                            "UPDATE delivery_claims SET attempt_id='replacement';"
                            "UPDATE submission_sources SET attempt='replacement';"
                            "COMMIT;"
                        )
                        return SimpleNamespace(fetchall=lambda: rows)

                    def rollback(self):
                        self.connection.rollback()

                    def close(self):
                        self.connection.close()

                with patch("calibrate_installed_mail.sqlite3.connect", InterleavedReader):
                    app, claims, reservations = current_application(profile)
                self.assertEqual((app["attemptId"], claims, reservations),
                                 ("original", [("original",)], [("original", "mail", 0)]))
                self.assertEqual(current_application(profile)[0]["attemptId"], "replacement")
            finally:
                writer.close()

    def test_passive_snapshot_accepts_native_versions_and_holds_damaged_or_missing_state(self):
        approved = {"status": "approved", "attemptId": None, "receipt": None}
        cases = [
            ("native-v1", 1, None, None),
            ("native-v2", 2, None, None),
            ("native-v3", 3, None, None),
            ("broken-v2", 2, "DROP TABLE submission_sources", "invalid Goal Agent snapshot schema"),
            ("malformed-v1", 1, "ALTER TABLE delivery_claims RENAME COLUMN attempt_id TO absent",
             "invalid Goal Agent snapshot schema"),
            ("inconsistent-v1", 1, "INSERT INTO delivery_claims VALUES ('one','one','synthetic-goal')",
             "inconsistent delivery authority"),
            ("unknown-app", 1, "PRAGMA application_id=0", "unsupported Goal Agent snapshot"),
            ("unsupported-version", 2, "PRAGMA user_version=9", "unsupported Goal Agent snapshot"),
            ("missing", None, None, "unable to open database file"),
        ]
        for label, version, change, reason in cases:
            with self.subTest(case=label), tempfile.TemporaryDirectory() as temporary:
                profile = pathlib.Path(temporary)
                path = profile / "goal-agent.sqlite3"
                if version is not None:
                    with closing(sqlite3.connect(path, isolation_level=None)) as writer:
                        initialize_goal_agent_snapshot(writer, version, approved)
                        if change:
                            writer.execute(change)
                before = {item.name: item.read_bytes() for item in profile.iterdir()}
                if reason:
                    with self.assertRaisesRegex((CalibrationRefusal, sqlite3.Error), reason):
                        verify_durable_case(profile, "local-refusal")
                else:
                    self.assertEqual(verify_durable_case(profile, "local-refusal"), (approved, [], []))
                self.assertEqual({item.name: item.read_bytes() for item in profile.iterdir()}, before)

    def test_v1_snapshot_withholds_contradictory_receipt_and_malformed_application(self):
        approved = {"status": "approved", "attemptId": None, "receipt": None}
        receipt = {"attemptId": "first", "providerRef": "synthetic-provider", "settledAt": "2026-01-02T03:04:05Z"}
        cases = [
            (approved, None),
            (approved | {"receipt": receipt}, "inconsistent delivery authority"),
            (approved | {"receipt": {"providerRef": "synthetic-provider"}}, "invalid Goal Agent delivery receipt"),
            (approved | {"receipt": "truthy malformed receipt"}, "invalid Goal Agent delivery receipt"),
            (approved | {"receipt": []}, "invalid Goal Agent delivery receipt"),
            ({"status": "approved", "attemptId": None}, "invalid Goal Agent application snapshot"),
            ("truthy malformed application", "invalid Goal Agent application snapshot"),
        ]
        for application, reason in cases:
            with self.subTest(reason=reason, application=application), tempfile.TemporaryDirectory() as temporary:
                root = pathlib.Path(temporary)
                path = root / "goal-agent.sqlite3"
                with closing(sqlite3.connect(path, isolation_level=None)) as writer:
                    initialize_goal_agent_snapshot(writer, 1, application)
                before = path.read_bytes()
                if reason:
                    with self.assertRaisesRegex(CalibrationRefusal, reason):
                        verify_durable_case(root, "local-refusal")
                else:
                    self.assertEqual(verify_durable_case(root, "local-refusal"), (approved, [], []))
                self.assertEqual(path.read_bytes(), before)
                self.assertEqual(list(root.iterdir()), [path])

    def test_passive_snapshot_refuses_invalid_session_json_and_shape(self):
        for state in ("{broken", "[]", '{"applications":"not a list"}'):
            with self.subTest(state=state), tempfile.TemporaryDirectory() as temporary:
                profile = pathlib.Path(temporary)
                path = profile / "goal-agent.sqlite3"
                with closing(sqlite3.connect(path, isolation_level=None)) as writer:
                    initialize_goal_agent_snapshot(
                        writer, 1, {"status": "approved", "attemptId": None, "receipt": None})
                    writer.execute("UPDATE sessions SET state=?", (state,))
                before = path.read_bytes()
                with self.assertRaisesRegex(CalibrationRefusal, "invalid Goal Agent .* snapshot"):
                    verify_durable_case(profile, "local-refusal")
                self.assertEqual(path.read_bytes(), before)
                self.assertEqual(list(profile.iterdir()), [path])

    def test_receiver_closure_waits_for_handlers_and_listener_and_keeps_failures(self):
        receiver = FixtureReceiver.__new__(FixtureReceiver)
        receiver.interval_condition = threading.Condition()
        receiver.case, receiver.calibration_scope = "quiet", "owner"
        receiver.clock_namespace = clock_namespace()
        receiver.interval = ReceiverInterval("warm", "producer", 1, (0, 0, 0, 0))
        receiver.pending_boundary = ("end", "warm", "producer")
        receiver.active_connections = 1
        receiver.started_connections = 1
        receiver.closed_connections = 0
        receiver.failures = 0
        receiver.outside_interval = 0
        reader, writer = socket.socketpair()
        with reader, writer:
            receiver.socket = reader
            receiver.service_actions()
            self.assertIsNotNone(receiver.pending_boundary)
            receiver.active_connections = 0
            receiver.closed_connections = 1
            receiver.failures = 1
            writer.sendall(b"unread")
            receiver.service_actions()
            self.assertIsNotNone(receiver.pending_boundary)
            self.assertEqual(reader.recv(6), b"unread")
            receiver.service_actions()
            self.assertIsNone(receiver.pending_boundary)
            self.assertEqual(receiver.boundary_result["coverage"], "incomplete")
            self.assertEqual(receiver.boundary_result["handlerFailures"], 1)
            self.assertEqual(receiver.boundary_result["startNs"], 1)
            self.assertGreater(receiver.boundary_result["closeNs"], 1)

    def test_receiver_keeps_a_bounded_categorical_timeline(self):
        receiver = FixtureReceiver.__new__(FixtureReceiver)
        receiver.interval = ReceiverInterval("warm", "1" * 32, 1, (0, 0, 0, 0))
        for timestamp in range(2, MAX_RECEIVER_FACTS + 3):
            receiver.record_fact("abort_before_http", timestamp, "private fixture attempt", closed_ns=timestamp + 1)
        facts = receiver.interval.facts
        self.assertTrue(receiver.interval.overflow)
        self.assertEqual(len(facts), MAX_RECEIVER_FACTS)
        self.assertEqual(facts[0]["monotonicNs"], 2)
        self.assertEqual(facts[0]["closedNs"], 3)
        self.assertEqual(set(facts[0]), {"kind", "monotonicNs", "attemptTag", "closedNs"})
        self.assertNotIn("private fixture attempt", json.dumps(facts))

    def test_request_parser_refusal_is_an_independent_receiver_failure(self):
        closed = []

        class AcceptedSocket:
            def __init__(self, request):
                self.request = request

            def makefile(self, mode, *_):
                self.assert_mode(mode)
                return io.BytesIO(self.request)

            @staticmethod
            def assert_mode(mode):
                if mode != "rb":
                    raise ValueError("unexpected test receiver stream")

            def settimeout(self, _seconds):
                pass

            def sendall(self, _response):
                pass

        server = SimpleNamespace(shutdown_request=lambda _request: None, connection_closed=closed.append)
        for request in (b"BREW /token HTTP/1.0\r\n\r\n", b"malformed request line\n"):
            FixtureReceiver.process_request_thread(server, AcceptedSocket(request), ("127.0.0.1", 1024))
        self.assertEqual(closed, [True, True])

    def test_exact_case_requires_unbroken_case_operation_and_bound_attempt(self):
        complete = observation(CASE_OPERATIONS["accepted"], "attempt")
        self.assertTrue(exact_operation(complete, CASE_OPERATIONS["accepted"], "attempt"))
        self.assertFalse(exact_operation(complete, CASE_OPERATIONS["accepted"], "replacement"))
        left, right = complete["operationEvidence"][0]["events"][:4], complete["operationEvidence"][0]["events"][4:]
        split = complete | {"operationEvidence": [
            {"operation": 1, "attemptTag": None, "events": left},
            complete["operationEvidence"][0] | {"operation": 2, "events": right},
        ]}
        self.assertFalse(exact_operation(split, CASE_OPERATIONS["accepted"], "attempt"))
        self.assertFalse(exact_operation(observation(()), CASE_OPERATIONS["local-refusal"]))
        self.assertFalse(exact_operation(observation(CASE_OPERATIONS["local-refusal"]), CASE_OPERATIONS["cold"]))
        dispatched = observation(CASE_OPERATIONS["before-dispatch"] + ("dispatch_entered",), "attempt")
        self.assertFalse(exact_operation(dispatched, CASE_OPERATIONS["before-dispatch"], "attempt"))

    def test_release_pin_fails_closed_for_changed_artifact_or_manifest(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = pathlib.Path(temporary)
            desktop = root / "kareero"
            desktop.write_bytes(b"synthetic desktop")
            identity = hashlib.sha256(desktop.read_bytes()).hexdigest()
            manifest = root / "release.json"
            revision = "a" * 40
            manifest.write_text(json.dumps({"revision": revision, "files": {"kareero": {
                "sha256": identity, "bytes": desktop.stat().st_size,
            }}}))
            pin = hashlib.sha256(manifest.read_bytes()).hexdigest()
            verified = {}
            self.assertEqual(release_pin(manifest, pin, revision, verified), (desktop, identity, revision))
            self.assertTrue(verified["packageIdentityVerified"])
            failed_manifest = {}
            with self.assertRaisesRegex(ValueError, "manifest identity unavailable"):
                release_pin(manifest, "0" * 64, revision, failed_manifest)
            self.assertEqual(failed_manifest, {})
            manifest.write_text(manifest.read_text().replace(revision, "private unverified revision"))
            with self.assertRaisesRegex(ValueError, "manifest identity unavailable"):
                release_pin(manifest, pin, revision, {})
            changed_pin = hashlib.sha256(manifest.read_bytes()).hexdigest()
            failed_source = {}
            with self.assertRaisesRegex(ValueError, "manifest source revision unavailable"):
                release_pin(manifest, changed_pin, revision, failed_source)
            self.assertTrue(failed_source["releaseManifestVerified"] and failed_source["desktopIdentityVerified"])
            self.assertNotIn("packageIdentityVerified", failed_source)
            desktop.write_bytes(b"synthetic changed")
            failed_desktop = {}
            with self.assertRaisesRegex(ValueError, "desktop identity unavailable"):
                release_pin(manifest, changed_pin, revision, failed_desktop)
            self.assertTrue(failed_desktop["releaseManifestVerified"])
            self.assertNotIn("desktopIdentityVerified", failed_desktop)

    def test_expiry_requires_actual_final_marker_and_original_claim_state(self):
        attempt = "synthetic-attempt"
        receiver = SimpleNamespace(
            counts={"token": 2, "identity": 2}, held_evidence={"sendArrivals": 0}, held_attempt=attempt,
            failed=False, identity_reply_written=True, expiry_ns=20, identity_reply_ns=21,
        )
        counts = {"requestCounts": {
            "preflight_token": 1, "preflight_identity": 1, "dispatch_token": 1,
            "dispatch_identity": 1, "send": 0,
        }}
        base = {"attemptId": attempt, "receipt": None}
        post_guard = (base | {"status": "not_sent"}, [], [])
        pending = (base | {"status": "uncertain"}, [(attempt,)], [(attempt, "mail", 0)])
        positive = counts | observation(DISPATCH + ("final_expiry_refused", "not_sent"), attempt)
        cancelled = counts | observation(DISPATCH + ("dispatch_timed_out", "uncertain"), attempt)
        self.assertEqual(expiry_disposition(positive | {"nativeDispatchMarkers": {"final_expiry_refused": 1}},
                                             receiver, post_guard), "individual_final_expiry_observed")
        self.assertEqual(expiry_disposition(cancelled | {"nativeDispatchMarkers": {"dispatch_timed_out": 1}},
                                             receiver, pending), "outer_dispatch_timed_out")
        self.assertEqual(expiry_disposition(counts, receiver, post_guard), "final_expiry_guard_unproved")
        self.assertEqual(expiry_disposition(counts, receiver, (base | {"attemptId": None}, [], [])),
                         "claim_not_admitted")
        receiver.identity_reply_ns = 19
        self.assertEqual(expiry_disposition(positive | {"nativeDispatchMarkers": {"final_expiry_refused": 1}},
                                             receiver, post_guard), "final_expiry_guard_unproved")

    def test_transport_control_closes_the_socket_without_http_parsing(self):
        calls = []

        class AcceptedSocket:
            def setsockopt(self, *args):
                calls.append(args)

            def close(self):
                calls.append("closed")

        server = SimpleNamespace(
            lock=threading.Lock(), cut_before_http=True, aborted_connections=0, started_connections=0,
            active_connections=0, outside_interval=0, interval=object(), connection_closed=calls.append,
            held_attempt="attempt", record_fact=lambda kind, *_args, **_kwargs: calls.append(kind),
        )
        FixtureReceiver.process_request(server, AcceptedSocket(), ("127.0.0.1", 1024))
        self.assertEqual(server.aborted_connections, 1)
        self.assertEqual(calls, [(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack("ii", 1, 0)), "closed",
                                 "abort_before_http", False])

    def test_qualified_abort_follows_original_handoff_inside_a_zero_http_send_interval(self):
        arrivals = [{"kind": kind, "monotonicNs": timestamp, "attemptTag": None}
                    for kind, timestamp in [("token", 45), ("identity", 55), ("token", 95), ("identity", 105)]]
        native, receiver = joined_timeline("transport-failure", arrivals)
        tag = native["operationEvidence"][0]["attemptTag"]
        abort = {"kind": "abort_before_http", "monotonicNs": 115, "closedNs": 119, "attemptTag": tag}
        arrivals.append(abort)
        receiver["acceptedConnections"] += 1
        held = {"scope": native["scope"], "operation": 1, "attemptTag": tag,
                "claimSequence": 7, "dispatchIdentitySequence": 10, "unsettledReservation": True,
                "readStartedNs": 106, "readFinishedNs": 107, "releaseAuthorizedNs": 108}
        self.assertIsNone(receiver_timeline("transport-failure", "warm", "owner", native, receiver))
        self.assertTrue(held_timeline(native, receiver, held))
        self.assertFalse(held_timeline(native, receiver, held | {"readStartedNs": 104}))
        self.assertFalse(held_timeline(native, receiver, held | {"attemptTag": "0" * 64}))
        self.assertFalse(held_timeline(native, receiver, held | {"unsettledReservation": False}))
        self.assertEqual(transport_abort_causation(native, receiver), "ordered_before_native_failure")
        for timestamp in (120, 174):
            late_closed = receiver | {"facts": arrivals[:-1] + [abort | {"closedNs": timestamp}]}
            self.assertIsNone(receiver_timeline("transport-failure", "warm", "owner", native, late_closed))
            self.assertEqual(transport_abort_causation(native, late_closed), "native_failure_order_unproved")
            self.assertNotIn("send", {fact["kind"] for fact in late_closed["facts"]})
        for field, value, reason in [("attemptTag", "0" * 64, "receiver_occurrence_unaligned"),
                                     ("monotonicNs", 109, "receiver_occurrence_unaligned"),
                                     ("closedNs", None, "receiver_abort_unclosed")]:
            with self.subTest(field=field):
                altered = receiver | {"facts": arrivals[:-1] + [abort | {field: value}]}
                self.assertEqual(receiver_timeline("transport-failure", "warm", "owner", native, altered), reason)

    def test_receiver_requires_aligned_boundaries_and_retains_the_qualified_refusal_scope(self):
        arrivals = [{"kind": "token", "monotonicNs": 45, "attemptTag": None}]
        native, receiver = joined_timeline("token-refusal", arrivals)
        self.assertIsNone(receiver_timeline("token-refusal", "warm", "owner", native, receiver))
        foreign_clock = receiver["clockBasis"] | {"namespaceInode": 20}
        for change, reason in [(dict(clockBasis=None), "receiver_clock_alignment_unproved"),
                               (dict(clockBasis=foreign_clock), "receiver_clock_alignment_unproved"),
                               (dict(startNs=15), "receiver_interval_unproved"),
                               (dict(closeNs=None), "receiver_interval_unproved"),
                               (dict(scope="stale"), "receiver_interval_unproved"),
                               (dict(coverage="incomplete"), "receiver_interval_unproved"),
                               (dict(facts=[]), "receiver_timeline_incomplete")]:
            with self.subTest(change=change):
                self.assertEqual(receiver_timeline("token-refusal", "warm", "owner", native, receiver | change), reason)
        native, receiver = joined_timeline("token-refusal", [], phase="cold", kinds=())
        self.assertIsNone(receiver_timeline("token-refusal", "cold", "owner", native, receiver))
        self.assertEqual(receiver_timeline("token-refusal", "cold", "owner", native, receiver | {"closeNs": None}),
                         "receiver_interval_unproved")

    def test_acknowledgement_requires_body_mime_and_successful_response_before_native_acceptance(self):
        authentication = [{"kind": kind, "monotonicNs": timestamp, "attemptTag": None}
                          for kind, timestamp in [("token", 45), ("identity", 55), ("token", 95), ("identity", 105)]]
        for case in ("accepted", "held-dispatch"):
            with self.subTest(case=case):
                native, receiver = joined_timeline(case, authentication.copy())
                send = {"kind": "send", "handlerEnteredNs": 112, "monotonicNs": 115, "mimeValidatedNs": 116,
                        "acknowledgementWrittenNs": 119, "attemptTag": native["operationEvidence"][0]["attemptTag"]}
                receiver.update(facts=authentication + [send], acceptedConnections=5)
                self.assertIsNone(receiver_timeline(case, "warm", "owner", native, receiver))
                self.assertEqual(acknowledgement_timeline(native, receiver), "complete")
                for mime_ns, response_ns in [(115, 119), (116, 116), (118, 117), (116, 120), (116, 121),
                                             (140, 150), (116, None)]:
                    with self.subTest(mime_ns=mime_ns, response_ns=response_ns):
                        late = send | {"mimeValidatedNs": mime_ns, "acknowledgementWrittenNs": response_ns}
                        closed = receiver | {"facts": authentication + [late]}
                        self.assertIsNone(receiver_timeline(case, "warm", "owner", native, closed))
                        self.assertEqual(acknowledgement_timeline(native, closed), "send_acknowledgement_order_unproved")
                        self.assertEqual(closed["facts"][-1], late)

    def test_held_reply_credit_requires_exact_aligned_interval_and_held_identity(self):
        authentication = [{"kind": kind, "monotonicNs": timestamp, "attemptTag": None}
                          for kind, timestamp in [("token", 45), ("identity", 55), ("token", 95), ("identity", 105)]]
        native, receiver = joined_timeline("held-dispatch", authentication.copy())
        tag = native["operationEvidence"][0]["attemptTag"]
        send = {"kind": "send", "handlerEnteredNs": 112, "monotonicNs": 115, "mimeValidatedNs": 116,
                "acknowledgementWrittenNs": 119, "attemptTag": tag}
        receiver.update(facts=authentication + [send], acceptedConnections=5)
        held = {"scope": native["scope"], "operation": 1, "attemptTag": tag,
                "claimSequence": 7, "dispatchIdentitySequence": 10, "unsettledReservation": True,
                "readStartedNs": 106, "readFinishedNs": 107, "releaseAuthorizedNs": 108}
        derived = "identityReplyAttemptBeforeSendOrFinalGuard"
        self.assertIsNone(receiver_timeline("held-dispatch", "warm", "owner", native, receiver))
        self.assertTrue(held_dispatch_receipt(native, receiver, held_reply(held, 109, 111), "attempt",
                                              interval_qualified=True)[derived])
        self.assertFalse(held_dispatch_receipt(native, receiver, held_reply(held, 110, 111), "attempt",
                                               interval_qualified=True)[derived])
        self.assertIsNone(held_dispatch_receipt(native, receiver, held_reply(held, 109, 111), "other-attempt",
                                                interval_qualified=True)[derived])
        for receiver_change, hold_change in [({}, {"attemptTag": "0" * 64}), ({}, {"operation": 2}),
                                             ({"clockBasis": receiver["clockBasis"] | {"namespaceInode": 20}}, {}),
                                             ({"scope": "foreign"}, {}), ({"closeNs": None}, {})]:
            with self.subTest(receiver=receiver_change, hold=hold_change):
                interval = receiver | receiver_change
                gap = receiver_timeline("held-dispatch", "warm", "owner", native, interval)
                receipt = held_dispatch_receipt(native, interval, held_reply(held | hold_change, 109, 111), "attempt",
                                                interval_qualified=gap is None)
                self.assertEqual(receipt["timeline"], "incomplete")
                self.assertIsNone(receipt[derived])
                self.assertEqual((receipt["identityReplyAttemptMonotonicNs"], receipt["identityReplyWrittenMonotonicNs"]),
                                 (109, 111))

    def test_send_arrival_requires_full_body_before_native_outcome(self):
        body = b'{"raw":"eA"}'
        cases = [("accepted", 119, True, True), ("accepted", 120, True, True), ("accepted", 130, True, True),
                 ("accepted", 119, False, True), ("accepted", 119, True, False), ("lost-reply", 119, True, False)]
        for case, completed_ns, material_matches, reply_succeeds in cases:
            with self.subTest(case=case, completed_ns=completed_ns, material_matches=material_matches,
                              reply_succeeds=reply_succeeds):
                fake_clock = {"ns": 115}

                class HeldBody:
                    def read(self, length):
                        if length != len(body):
                            raise AssertionError("unexpected request body length")
                        fake_clock["ns"] = completed_ns
                        return body

                def verify_material(*_):
                    fake_clock["ns"] = 140
                    if not material_matches:
                        raise ValueError("synthetic material invalid")

                def write_reply(*_):
                    fake_clock["ns"] = 150
                    if not reply_succeeds:
                        raise BrokenPipeError("synthetic response failure")

                http = FixtureReceiver.__new__(FixtureReceiver)
                http.case, http.profile, http.lock, http.counts = case, None, threading.Lock(), Counter()
                http.interval = ReceiverInterval("warm", "1" * 32, 10, (0, 0, 0, 0))
                handler = Handler.__new__(Handler)
                handler.command, handler.path, handler.server, handler.rfile = "POST", SUBMIT, http, HeldBody()
                handler.headers = {"Authorization": "Bearer local-calibration-access", "Content-Length": str(len(body))}
                handler.completed = False
                handler.send_json = write_reply
                shutdowns = []
                handler.connection = SimpleNamespace(shutdown=shutdowns.append)
                with patch("calibrate_installed_mail.monotonic_ns", lambda: fake_clock["ns"]), patch(
                        "calibrate_installed_mail.current_application", return_value=({"attemptId": "attempt"}, [], [])), patch(
                            "calibrate_installed_mail.same_application_material", side_effect=verify_material):
                    handler.handle_fixture()
                handler_completed = material_matches and (case == "lost-reply" or reply_succeeds)
                self.assertEqual(handler.completed, handler_completed)
                self.assertEqual(http.counts["send"], 1)
                fact, = http.interval.facts
                self.assertEqual((fact["handlerEnteredNs"], fact["monotonicNs"], fact["mimeValidatedNs"]),
                                 (115, completed_ns, 140 if material_matches else None))
                acknowledgement = 150 if material_matches and reply_succeeds and case == "accepted" else None
                self.assertEqual(fact["acknowledgementWrittenNs"], acknowledgement)
                self.assertEqual(shutdowns, [socket.SHUT_RDWR] if case == "lost-reply" else [])
                facts = [{"kind": kind, "monotonicNs": timestamp, "attemptTag": None}
                         for kind, timestamp in [("token", 45), ("identity", 55), ("token", 95), ("identity", 105)]]
                native, receiver = joined_timeline(case, facts + [fact])
                if handler_completed:
                    expectation = None if completed_ns < 120 else "send_body_timing_unproved"
                else:
                    if not material_matches:
                        self.assertIsNone(fact["attemptTag"])
                    receiver["coverage"] = "incomplete"
                    expectation = "receiver_interval_unproved"
                self.assertEqual(receiver_timeline(case, "warm", "owner", native, receiver), expectation)
                if case == "accepted" and expectation is None:
                    self.assertEqual(acknowledgement_timeline(native, receiver), "send_acknowledgement_order_unproved")

    def test_live_hold_cannot_be_sampled_at_or_after_matching_native_timeout_or_terminal(self):
        arrivals = [{"kind": kind, "monotonicNs": timestamp, "attemptTag": None}
                    for kind, timestamp in [("token", 45), ("identity", 55), ("token", 95), ("identity", 105)]]
        for ending in (("dispatch_timed_out", "uncertain"), ("uncertain",)):
            with self.subTest(ending=ending):
                native, receiver = joined_timeline("final-expiry", arrivals, kinds=DISPATCH + ending)
                held = {"scope": native["scope"], "operation": 1, "attemptTag": native["operationEvidence"][0]["attemptTag"],
                        "claimSequence": 7, "dispatchIdentitySequence": 10, "unsettledReservation": True,
                        "readStartedNs": 106, "readFinishedNs": 109, "releaseAuthorizedNs": 112}
                self.assertTrue(held_timeline(native, receiver, held))
                receipt = held_dispatch_receipt(native, receiver, held_reply(held, 140, 142), "attempt",
                                                interval_qualified=True)
                self.assertIsNone(receipt["identityReplyAttemptBeforeSendOrFinalGuard"])
                for late_sample in (110, 130):
                    self.assertFalse(held_timeline(native, receiver, held | {
                        "readFinishedNs": late_sample, "releaseAuthorizedNs": 135,
                    }))
