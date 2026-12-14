"""Operator for the explicit installed mail carrier inside an ordinary isolated Linux namespace."""

import argparse
import base64
import calendar
import hashlib
import json
import os
import pathlib
import re
import secrets
import select
import socket
import sqlite3
import struct
import subprocess
import tempfile
import threading
import time
from collections import Counter
from contextlib import ExitStack, closing, contextmanager
from dataclasses import dataclass, field
from datetime import timedelta
from email import policy
from email.parser import BytesParser
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs

from installed_mail_observer import (
    ObservationChannel, PlannedProducer, clock_evidence, clock_namespace, exited, monotonic_ns, reconcile_inventory,
    start_ticks,
)


SUBMIT = "/gmail/v1/users/me/messages/send"
RECEIVER_REFERENCE = "local-calibration-accepted"
DOCX = "application/vnd.openxmlformats-officedocument.wordprocessingml.document"
# Fingerprints of the exact native Goal Agent schemas, ordered by SQLite
# object name. The snapshot test derives them from goal_agent/store.rs and
# goal_agent/gmail_mandate.rs so native migrations cannot silently widen this read.
GOAL_AGENT_SCHEMA_DIGESTS = {
    1: "3947495157afb9d7a6a37e73e29268a9e78983da9805faa524122a47fd3e1433",
    2: "7264fc101448dba4b16eae9535fc01c141bf5eb87e17683dfc28b493770da28d",
    3: "7c86ea7cea988bbf0a7bb63d7aff2fc4ef5ac1566d34d246932f23e5ee7bc387",
}
COUNTS = {
    "accepted": {"token": 2, "identity": 2, "send": 1},
    "lost-reply": {"token": 2, "identity": 2, "send": 1},
    "local-refusal": {},
    "token-refusal": {"token": 1},
    "preflight-only": {"token": 1, "identity": 1},
    "before-dispatch": {"token": 1, "identity": 1},
    "held-dispatch": {"token": 2, "identity": 2, "send": 1},
    "final-expiry": {"token": 2, "identity": 2},
    "transport-failure": {"token": 2, "identity": 2},
    "quiet": {},
}
ROUTES = {("POST", "/token"): "token", ("GET", "/userinfo"): "identity", ("POST", SUBMIT): "send"}
OBSERVED = {
    "accepted": (1, 1, 1, 1, 1), "lost-reply": (1, 1, 1, 1, 1),
    "local-refusal": (0, 0, 0, 0, 0), "token-refusal": (1, 0, 0, 0, 0),
    "preflight-only": (1, 1, 0, 0, 0), "before-dispatch": (1, 1, 0, 0, 0),
    "held-dispatch": (1, 1, 1, 1, 1), "final-expiry": (1, 1, 1, 1, 0),
    "transport-failure": (1, 1, 1, 1, 1),
    "quiet": (0, 0, 0, 0, 0),
}
STAGES = ("preflight_token", "preflight_identity", "dispatch_token", "dispatch_identity", "send")
RECEIVER_CATEGORIES = ("token", "identity", "token", "identity", "send")
ACKNOWLEDGED_CASES = {"accepted", "held-dispatch"}
DISPATCH_OUTCOMES = {"dispatch_timed_out", "accepted", "not_sent", "uncertain"}
REPLY_DEPENDENT_STAGES = {"send", "final_expiry_refused"}
MAX_RECEIVER_FACTS = 32
PRE_AUTHORIZATION_BUDGET_NS = 2_000_000_000
SEAL_MARKERS = [(1, "start"), (2, "calibration_sealed")]
PREFLIGHT = ("preflight_entered", "preflight_token", "preflight_identity", "preflight_passed")
CLAIM = PREFLIGHT + ("claim_committed",)
DISPATCH = CLAIM + ("dispatch_entered", "dispatch_token", "dispatch_identity")
CASE_OPERATIONS = {
    "accepted": DISPATCH + ("send", "accepted"),
    "held-dispatch": DISPATCH + ("send", "accepted"),
    "lost-reply": DISPATCH + ("send", "uncertain"),
    "transport-failure": DISPATCH + ("send", "uncertain"),
    "local-refusal": ("preflight_entered", "preflight_refused"),
    "token-refusal": ("preflight_entered", "preflight_token", "preflight_refused"),
    "preflight-only": PREFLIGHT,
    "before-dispatch": CLAIM,
    "quiet": (),
    "cold": (),
}


class CalibrationRefusal(ValueError):
    """A fixed, payload-free reason the controlled observation is incomplete."""


class ProducerAuthorizationRefusal(CalibrationRefusal):
    def __init__(self, reason, observation):
        super().__init__(reason)
        self.observation = observation


class ProducerExecutionRefusal(CalibrationRefusal):
    def __init__(self, reason, authorization, observation):
        super().__init__(reason)
        self.authorization = authorization
        self.observation = observation


EVIDENCE_ERRORS = (ValueError, OSError, KeyError, subprocess.SubprocessError, sqlite3.Error)


def evidence_reason(error):
    return str(error) if isinstance(error, CalibrationRefusal) else "fixture evidence unavailable"


def require(condition, reason):
    if not condition:
        raise CalibrationRefusal(reason)


def attempt_tag(scope, attempt):
    return hashlib.sha256((scope + attempt).encode("ascii")).hexdigest() if attempt else None


def digest(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def canonical_revision(value):
    return value if isinstance(value, str) and value != "0" * 40 and re.fullmatch(r"[a-f0-9]{40}", value) else None


def release_pin(manifest, expected_sha, expected_revision, evidence):
    manifest_bytes = manifest.read_bytes()
    require(re.fullmatch(r"[a-f0-9]{64}", expected_sha) and hashlib.sha256(manifest_bytes).hexdigest() == expected_sha,
            "release manifest identity unavailable")
    evidence.update(releaseManifestSha256=expected_sha, releaseManifestVerified=True)
    file = manifest.parent / "kareero"
    release = json.loads(manifest_bytes)
    require(isinstance(release, dict), "release manifest shape unavailable")
    revision = canonical_revision(release.get("revision"))
    evidence["manifestSourceRevision"] = revision
    files = release.get("files")
    pin = files.get("kareero") if isinstance(files, dict) else None
    require(isinstance(pin, dict) and type(pin.get("bytes")) is int and pin["bytes"] > 0
            and isinstance(pin.get("sha256"), str) and re.fullmatch(r"[a-f0-9]{64}", pin["sha256"]),
            "installed desktop manifest entry unavailable")
    require(file.is_file() and not file.is_symlink() and file.stat().st_size == pin["bytes"]
            and digest(file) == pin["sha256"], "installed desktop identity unavailable")
    evidence.update(desktopSha256=pin["sha256"], desktopIdentityVerified=True)
    require(revision is not None, "package manifest source revision unavailable")
    require(expected_revision is not None, "expected package source revision unavailable")
    require(revision == expected_revision, "package source revision differs from approved pin")
    evidence.update(packageSourceRevision=revision, packageIdentityVerified=True)
    return file, pin["sha256"], revision


def namespace_is_closed():
    require(os.getuid() != 0 and os.getuid() == os.geteuid(), "ordinary user required")
    devices = pathlib.Path("/proc/self/net/dev").read_text().splitlines()[2:]
    require([row.split(":", 1)[0].strip() for row in devices] == ["lo"], "non-loopback interface")
    routes = pathlib.Path("/proc/self/net/route").read_text().splitlines()
    require(routes and routes[0].startswith("Iface") and not routes[1:], "IPv4 route outside local scope")
    for row in pathlib.Path("/proc/self/net/ipv6_route").read_text().splitlines():
        parts = row.split()
        require(len(parts) == 10 and parts[-1] == "lo"
                and (parts[1] != "00" or int(parts[8], 16) & 0x200), "IPv6 route outside local scope")
    require(all(key not in os.environ for key in
                ("DBUS_SESSION_BUS_ADDRESS", "DBUS_SYSTEM_BUS_ADDRESS", "SSH_AUTH_SOCK")),
            "inherited broker environment")


def processes():
    found = {}
    for node in pathlib.Path("/proc").iterdir():
        if node.name.isdecimal():
            try:
                found[int(node.name)] = start_ticks(int(node.name))
            except FileNotFoundError:
                continue
    return found


def kernel_filters(pid):
    status = pathlib.Path(f"/proc/{pid}/status").read_text().splitlines()
    fields = dict(line.split(":", 1) for line in status if ":" in line)
    return int(fields["Seccomp"]), int(fields["Seccomp_filters"])


def decode_current_application(serialized):
    require(isinstance(serialized, str), "invalid Goal Agent session snapshot")
    try:
        session = json.loads(serialized)
    except ValueError:
        raise CalibrationRefusal("invalid Goal Agent session snapshot") from None
    require(isinstance(session, dict), "invalid Goal Agent session snapshot")
    applications = session.get("applications")
    require(isinstance(applications, list) and len(applications) == 1
            and isinstance(applications[0], dict), "invalid Goal Agent application snapshot")
    app = applications[0]
    require({"status", "attemptId", "receipt"} <= app.keys()
            and app["status"] in ("review", "approved", "revoked", "sending", "sent", "not_sent", "uncertain")
            and (app["attemptId"] is None or isinstance(app["attemptId"], str) and app["attemptId"]),
            "invalid Goal Agent application snapshot")
    receipt = app["receipt"]
    require(receipt is None or isinstance(receipt, dict)
            and receipt.keys() == {"attemptId", "providerRef", "settledAt"}
            and all(isinstance(value, str) and value for value in receipt.values()),
            "invalid Goal Agent delivery receipt")
    return app


def current_application(profile):
    uri = (profile / "goal-agent.sqlite3").as_uri() + "?mode=ro"
    with closing(sqlite3.connect(uri, uri=True, isolation_level=None)) as db:
        db.execute("BEGIN")
        try:
            application_id, version = db.execute(
                "SELECT application_id,user_version FROM pragma_application_id,pragma_user_version"
            ).fetchone()
            require(application_id == 0x4B474153 and version in GOAL_AGENT_SCHEMA_DIGESTS,
                    "unsupported Goal Agent snapshot")
            schema = db.execute(
                "SELECT name,sql FROM sqlite_schema WHERE sql IS NOT NULL ORDER BY name"
            ).fetchall()
            schema_digest = hashlib.sha256(json.dumps(schema, separators=(",", ":")).encode("utf-8")).hexdigest()
            require(schema_digest == GOAL_AGENT_SCHEMA_DIGESTS[version], "invalid Goal Agent snapshot schema")
            [session] = db.execute("SELECT state FROM sessions").fetchall()
            app = decode_current_application(session[0])
            claims = db.execute("SELECT attempt_id FROM delivery_claims").fetchall()
            if version == 1:
                require(app["status"] == "approved" and app["attemptId"] is None
                        and app["receipt"] is None and not claims,
                        "version-one Goal Agent snapshot has inconsistent delivery authority")
                reservations = []
            else:
                reservations = db.execute("SELECT attempt,channel,settled FROM submission_sources").fetchall()
        finally:
            db.rollback()
    return app, claims, reservations


def pending_claim(app, claims, reservations):
    attempt = app["attemptId"]
    require(attempt and app["status"] == "uncertain" and claims == [(attempt,)]
            and reservations == [(attempt, "mail", 0)], "request arrived before its exact claim")
    require("receipt" in app and app["receipt"] is None, "unsettled mail claim lacks an absent receipt")
    return attempt


def same_application_material(raw, app, claims, reservations):
    attempt = pending_claim(app, claims, reservations)
    parsed = BytesParser(policy=policy.default).parsebytes(raw)
    review = app["review"]

    def exact_headers(part, names):
        require(Counter(name.lower() for name in part.keys()) == Counter(names)
                and not part.defects and all(not header.defects for _, header in part.items()),
                "synthetic MIME has missing, duplicated or invalid headers")

    exact_headers(parsed, ("from", "to", "subject", "date", "message-id", "mime-version", "content-type"))
    require(len(parsed["From"].addresses) == len(parsed["To"].addresses) == 1
            and str(parsed["From"]) == "sender@example.invalid"
            and str(parsed["To"]) == review["recipient"] == "receiver@example.invalid"
            and parsed["Date"].datetime is not None
            and parsed["Date"].datetime.utcoffset() == timedelta(0)
            and str(parsed["Message-ID"]) == "<" + attempt + "@application.kareero.local>"
            and str(parsed["Subject"]) == review["subject"] and str(parsed["MIME-Version"]) == "1.0",
            "synthetic MIME envelope differs from native review")

    parts = list(parsed.iter_parts())
    require(parsed.get_content_type() == "multipart/mixed" and len(parts) == 3
            and not (parsed.preamble or "").strip() and not (parsed.epilogue or "").strip()
            and re.fullmatch(r"kareero-[a-f0-9]{32}", parsed.get_boundary() or "")
            and len(parsed.get_params()) == 2, "unexpected synthetic MIME tree")
    body = parts[0]
    decoded_body = body.get_payload(decode=True)
    exact_headers(body, ("content-type", "content-transfer-encoding"))
    require(not body.is_multipart() and body.get_content_type() == "text/plain"
            and body.get_content_charset() == "utf-8" and len(body.get_params()) == 2
            and body["Content-Transfer-Encoding"] == "base64"
            and decoded_body == review["body"].encode("utf-8"), "synthetic MIME body differs from native review")

    members = []
    for part, role_file in zip(parts[1:], ("CV.docx", "Cover letter.docx"), strict=True):
        data = part.get_payload(decode=True)
        exact_headers(part, ("content-type", "content-transfer-encoding", "content-disposition"))
        require(not part.is_multipart() and part.get_content_type() == DOCX
                and len(part.get_params()) == 1 and part.get_content_disposition() == "attachment"
                and len(part.get_params(header="content-disposition")) == 2
                and part.get_filename() == role_file and part["Content-Transfer-Encoding"] == "base64"
                and isinstance(data, bytes) and data, "synthetic MIME attachment media type or role differs")
        members.append({
            "name": part.get_filename(), "bytes": len(data), "sha256": hashlib.sha256(data).hexdigest(),
        })
    require(members == review["attachments"] and len(members) == 2,
            "synthetic MIME attachments differ from native review")


@dataclass
class ReceiverInterval:
    phase: str
    scope: str
    start_ns: int
    counters: tuple
    facts: list = field(default_factory=list)
    overflow: bool = False


class FixtureReceiver(ThreadingHTTPServer):
    daemon_threads = True

    def __init__(self, case, profile, calibration_scope):
        super().__init__(("127.0.0.1", 0), Handler)
        self.case, self.profile = case, profile
        self.calibration_scope = calibration_scope
        self.clock_namespace = clock_namespace()
        self.counts = Counter()
        self.valid_send = False
        self.received_attempt = None
        self.failed = False
        self.failures = 0
        self.lock = threading.Lock()
        self.interval_condition = threading.Condition(self.lock)
        self.interval = None
        self.pending_boundary = None
        self.boundary_result = None
        self.active_connections = 0
        self.started_connections = 0
        self.closed_connections = 0
        self.outside_interval = 0
        self.pending_identity = threading.Event()
        self.release_identity = threading.Event()
        self.identity_finished = threading.Event()
        self.held_attempt = None
        self.held_evidence = None
        self.expiry_ns = None
        self.identity_reply_ns = None
        self.identity_reply_monotonic_ns = None
        self.identity_reply_written_ns = None
        self.identity_reply_written = False
        self.cut_before_http = False
        self.aborted_connections = 0

    def process_request(self, request, client_address):
        accepted_ns = monotonic_ns()
        with self.lock:
            abort = self.cut_before_http
            self.started_connections += 1
            self.active_connections += 1
            self.outside_interval += self.interval is None
            if abort:
                self.aborted_connections += 1
        if abort:
            # Close this accepted TCP connection before invoking any HTTP parser.
            failed = False
            try:
                request.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, struct.pack("ii", 1, 0))
            except OSError:
                failed = True
            finally:
                request.close()
                with self.lock:
                    self.record_fact("abort_before_http", accepted_ns, self.held_attempt, closed_ns=monotonic_ns())
                self.connection_closed(failed)
            return
        try:
            super().process_request(request, client_address)
        except (OSError, RuntimeError):
            self.shutdown_request(request)
            self.connection_closed(True)

    def process_request_thread(self, request, client_address):
        complete = False
        try:
            complete = Handler(request, client_address, self).completed
        except (OSError, ValueError):
            complete = False
        finally:
            try:
                self.shutdown_request(request)
            finally:
                self.connection_closed(not complete)

    def connection_closed(self, failed):
        with self.interval_condition:
            self.active_connections -= 1
            self.closed_connections += 1
            self.failed |= failed
            self.failures += failed

    def record_fact(self, kind, timestamp, attempt=None, *, closed_ns=None):
        # Called with the receiver lock held. Record no headers, addresses, payloads or credentials.
        interval = self.interval
        if interval is None:
            return
        if len(interval.facts) >= MAX_RECEIVER_FACTS:
            interval.overflow = True
            return
        fact = {"kind": kind, "monotonicNs": timestamp, "attemptTag": attempt_tag(interval.scope, attempt)}
        if closed_ns is not None:
            fact["closedNs"] = closed_ns
        interval.facts.append(fact)
        return fact

    def service_actions(self):
        # Acknowledge only from the actual acceptor, after the listener and handlers drain.
        with self.interval_condition:
            if self.pending_boundary is None or self.active_connections != 0:
                return
            if select.select([self.socket], [], [], 0)[0]:
                return
            action, phase, scope = self.pending_boundary
            counters = (self.started_connections, self.closed_connections, self.failures, self.outside_interval)
            if action == "begin":
                self.interval = ReceiverInterval(phase, scope, monotonic_ns(), counters)
                self.boundary_result = {"started": True}
            else:
                interval = self.interval
                closed_ns = monotonic_ns()
                seen, closed, failures, outside = (current - previous
                                                   for current, previous in zip(counters, interval.counters, strict=True))
                self.interval = None
                try:
                    aligned = clock_namespace() == self.clock_namespace
                except OSError:
                    aligned = False
                self.boundary_result = {
                    "case": self.case, "calibrationScope": self.calibration_scope, "phase": phase, "scope": scope,
                    "clockBasis": clock_evidence(self.clock_namespace) if aligned else None,
                    "startNs": interval.start_ns, "closeNs": closed_ns,
                    "facts": sorted(interval.facts, key=lambda fact: fact["monotonicNs"]),
                    "acceptedConnections": seen, "closedConnections": closed,
                    "handlerFailures": failures, "outsideIntervalConnections": counters[3],
                    "coverage": "complete" if (aligned and seen == closed and not failures and not outside
                                               and not counters[3] and not interval.overflow) else "incomplete",
                }
            self.pending_boundary = None
            self.interval_condition.notify_all()

    def boundary(self, action, phase, scope):
        with self.interval_condition:
            require(self.pending_boundary is None, "receiver boundary already pending")
            require(self.interval is None if action == "begin"
                    else self.interval is not None and (self.interval.phase, self.interval.scope) == (phase, scope),
                    "receiver interval mismatch")
            self.pending_boundary = (action, phase, scope)
            require(self.interval_condition.wait_for(lambda: self.pending_boundary is None, 3),
                    "receiver did not prove a drained interval")
            return self.boundary_result

    def partial_snapshot(self, phase, scope):
        """Copy receiver-owned facts without releasing, draining or waiting on the interval."""
        if not self.lock.acquire(blocking=False):
            return None, "receiver_busy"
        try:
            capture = {"source": "independent_fixture_receiver", "case": self.case,
                       "calibrationScope": self.calibration_scope, "phase": phase, "scope": scope,
                       "coverage": "incomplete", "receiverArrivals": None, "snapshotNs": monotonic_ns()}
            interval = self.interval
            if interval is not None and (interval.phase, interval.scope) == (phase, scope):
                try:
                    aligned = clock_namespace() == self.clock_namespace
                except OSError:
                    aligned = False
                snapshot = capture | {
                    "receiverIntervalCoverage": "open", "startNs": interval.start_ns, "closeNs": None,
                    "clockBasis": clock_evidence(self.clock_namespace) if aligned else None,
                    "facts": [dict(fact) for fact in interval.facts
                              if interval.start_ns <= fact["monotonicNs"] <= capture["snapshotNs"]],
                    "overflowObserved": interval.overflow,
                }
                return snapshot, None
            closed = self.boundary_result
            if isinstance(closed, dict) and (closed.get("case"), closed.get("calibrationScope"),
                                             closed.get("phase"), closed.get("scope")) == (
                                                 self.case, self.calibration_scope, phase, scope):
                snapshot = capture | {
                    "receiverIntervalCoverage": closed["coverage"], "startNs": closed["startNs"],
                    "closeNs": closed["closeNs"], "clockBasis": closed["clockBasis"],
                    "facts": [dict(fact) for fact in closed["facts"]
                              if closed["startNs"] <= fact["monotonicNs"] <= closed["closeNs"] <= capture["snapshotNs"]],
                }
                return snapshot, None
            return None, "receiver_interval_unmatched"
        finally:
            self.lock.release()

    def prove_live_hold(self, channel):
        if not self.pending_identity.is_set() or self.release_identity.is_set():
            return
        producer = channel.process
        events = [event for event, (pid, uid, _) in channel.records
                  if (event.scope, pid, uid) == (channel.scope, producer.pid, producer.uid)]
        counts = Counter(event.kind for event in events)
        if not counts["dispatch_identity"]:
            return
        for field in ("preflight_token", "preflight_identity", "dispatch_entered",
                      "dispatch_token", "dispatch_identity"):
            require(counts[field] == 1, "dispatch hold is missing a native handoff")
        require(counts["send"] == 0, "dispatch hold was not observed before a send")
        observed_identity = next(event for event in events if event.kind == "dispatch_identity")
        native_claim = next((event for event in events if event.kind == "claim_committed"), None)
        require(native_claim and native_claim.operation == observed_identity.operation
                and native_claim.attempt == observed_identity.attempt
                and native_claim.seq < observed_identity.seq, "held dispatch differs from its claim")
        read_started_ns = monotonic_ns()
        app, claims, reservations = current_application(self.profile)
        read_finished_ns = monotonic_ns()
        attempt = pending_claim(app, claims, reservations)
        require(self.held_attempt == attempt and native_claim.attempt == attempt_tag(channel.scope, attempt),
                "held claim was replaced")
        with self.lock:
            require(dict(self.counts) == {"token": 2, "identity": 2}, "receiver did not retain the hold")
        self.held_evidence = {
            "scope": channel.scope, "operation": observed_identity.operation, "attemptTag": native_claim.attempt,
            "dispatchIdentitySequence": observed_identity.seq,
            "claimSequence": native_claim.seq,
            "readStartedNs": read_started_ns, "readFinishedNs": read_finished_ns,
            "unsettledReservation": True,
            "authenticationHandoffs": {field: counts[field] for field in STAGES[:-1]},
            "sendHandoffs": 0,
            "sendArrivals": 0,
        }
        self.held_evidence["releaseAuthorizedNs"] = monotonic_ns()
        self.release_identity.set()

    def wait_for_identity_release(self, app):
        if self.case == "final-expiry":
            value = app.get("approvedUntil")
            require(isinstance(value, str) and re.fullmatch(r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ", value),
                    "original authorized deadline could not be established")
            self.expiry_ns = calendar.timegm(time.strptime(value, "%Y-%m-%dT%H:%M:%SZ")) * 1_000_000_000
            require(0 < self.expiry_ns - time.time_ns() <= 6_000_000_000, "deadline unavailable for live hold")
        self.pending_identity.set()
        require(self.release_identity.wait(6), "native held dispatch was not independently established")
        if self.expiry_ns is not None:
            limit = time.monotonic() + 6
            while time.time_ns() < self.expiry_ns:
                require(time.monotonic() < limit, "original expiry could not be observed in time")
                time.sleep(0.002)

    def finish_identity(self):
        if self.pending_identity.is_set():
            require(self.identity_finished.wait(7), "held identity did not terminate")


class Handler(BaseHTTPRequestHandler):
    def setup(self):
        super().setup()
        self.completed = False
        self.connection.settimeout(4.0)

    def log_message(self, *_):
        pass

    def reject_fixture(self):
        self.close_connection = True

    def send_json(self, status, value):
        payload = json.dumps(value).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(payload)))
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(payload)

    def request_body(self):
        length = self.headers.get("Content-Length", "")
        require(re.fullmatch(r"[1-9][0-9]{0,5}", length) and int(length) <= 262144,
                "invalid synthetic request length")
        data = self.rfile.read(int(length))
        require(len(data) == int(length), "short synthetic request")
        return data

    def identity(self, arrival_ns):
        with self.server.lock:
            self.server.counts["identity"] += 1
            self.server.record_fact("identity", arrival_ns)
            held = self.server.counts["identity"] == 2 and self.server.case in {
                "held-dispatch", "final-expiry", "transport-failure",
            }
        try:
            if held:
                app, claims, reservations = current_application(self.server.profile)
                self.server.held_attempt = pending_claim(app, claims, reservations)
                self.server.wait_for_identity_release(app)
                with self.server.lock:
                    self.server.cut_before_http = self.server.case == "transport-failure"
                    self.server.identity_reply_ns = time.time_ns()
                    self.server.identity_reply_monotonic_ns = monotonic_ns()
            self.send_json(200, {"sub": "local-mail-observation", "email": "sender@example.invalid",
                                 "email_verified": True})
            if held:
                self.server.identity_reply_written_ns = monotonic_ns()
                self.server.identity_reply_written = True
            self.completed = True
        except (BrokenPipeError, ConnectionResetError):
            # The stock outer timeout can close the socket before a post-cutoff reply is written.
            if not (held and self.server.expiry_ns is not None
                    and self.server.identity_reply_ns is not None
                    and self.server.identity_reply_ns >= self.server.expiry_ns):
                self.reject_fixture()
            else:
                self.completed = True
        except (ValueError, KeyError, TypeError, OSError, sqlite3.Error):
            self.reject_fixture()
        finally:
            if held:
                self.server.identity_finished.set()

    def handle_fixture(self):
        entered_ns = monotonic_ns()
        try:
            route = ROUTES[(self.command, self.path)]
            if route == "token":
                form = parse_qs(self.request_body().decode("ascii"), strict_parsing=True)
                require(form == {"grant_type": ["refresh_token"], "refresh_token": ["local-calibration-refresh"],
                                 "client_id": ["synthetic.apps.googleusercontent.com"]}, "unexpected token request")
                with self.server.lock:
                    self.server.counts[route] += 1
                    self.server.record_fact(route, entered_ns)
                if self.server.case == "token-refusal":
                    self.send_json(400, {"error": "fixture_refusal"})
                else:
                    self.send_json(200, {"access_token": "local-calibration-access"})
                self.completed = True
                return
            if route == "identity":
                require(self.headers.get("Authorization") == "Bearer local-calibration-access",
                        "unexpected synthetic authentication")
                self.identity(entered_ns)
                return
            data = self.request_body()
            body_completed_ns = monotonic_ns()
            with self.server.lock:
                self.server.counts[route] += 1
                arrival = self.server.record_fact(route, body_completed_ns)
                if arrival is not None:
                    arrival.update(handlerEnteredNs=entered_ns, mimeValidatedNs=None, acknowledgementWrittenNs=None)
            require(self.headers.get("Authorization") == "Bearer local-calibration-access",
                    "unexpected synthetic authentication")
            packet = json.loads(data)["raw"]
            raw = base64.b64decode(packet + "=" * (-len(packet) % 4), altchars=b"-_", validate=True)
            custody = current_application(self.server.profile)
            same_application_material(raw, *custody)
            validated_ns = monotonic_ns()
            with self.server.lock:
                self.server.valid_send = True
                self.server.received_attempt = custody[0]["attemptId"]
                if arrival is not None:
                    arrival.update(mimeValidatedNs=validated_ns,
                                   attemptTag=attempt_tag(self.server.interval.scope, self.server.received_attempt))
            if self.server.case == "lost-reply":
                self.close_connection = True
                self.connection.shutdown(socket.SHUT_RDWR)
            else:
                self.send_json(200, {"id": RECEIVER_REFERENCE})
                acknowledged_ns = monotonic_ns()
                if arrival is not None:
                    with self.server.lock:
                        arrival["acknowledgementWrittenNs"] = acknowledged_ns
            self.completed = True
        except (ValueError, KeyError, TypeError, OSError, sqlite3.Error):
            self.reject_fixture()
        finally:
            self.close_connection = True

    do_GET = handle_fixture
    do_POST = handle_fixture


def observe_pre_authorization(child, deadline_ns, channel=None):
    progress = input_failed = None
    if channel is not None:
        markers = [(event.seq, event.kind) for event, credentials in channel.records if event.scope == channel.scope
                   and credentials[:2] == (child.pid, os.getuid()) and event.operation == 0]
        input_failed = channel.input_failed
        progress = {"matchedCount": len(markers), "startMarkerObserved": SEAL_MARKERS[0] in markers,
                    "sealMarkerObserved": SEAL_MARKERS[1] in markers, "orderedStartAndSeal": markers == SEAL_MARKERS}
    exit_code = child.poll()
    checked_ns = monotonic_ns()
    return {"checkedNs": checked_ns, "deadlineReached": checked_ns >= deadline_ns,
            "childExitCode": exit_code, "inputFailureObserved": input_failed, "markerProgress": progress}


def observe_release_lifetime(child, channel):
    lifetime_verified = handle_exited = None
    process = channel.process
    if process is not None:
        try:
            lifetime_verified = process.pid == child.pid and start_ticks(child.pid) == process.start_ticks
        except (ValueError, OSError, IndexError):
            pass
    if channel.handle is not None:
        try:
            handle_exited = exited(channel.handle)
        except (ValueError, OSError):
            pass
    return {"originalLifetimeVerified": lifetime_verified, "pidfdExitObserved": handle_exited}


def authorize_observed_producer(child, desktop, image_sha, channel, inherited_filters, phase, authorize,
                                 *, source_revision=None):
    """Preserve the single binding/seal deadline and release only after independent kernel proof."""
    started_ns = monotonic_ns()
    deadline_ns = started_ns + PRE_AUTHORIZATION_BUDGET_NS
    observation = {"phase": phase, "scope": channel.scope, "authorization": "withheld", "budgetStartedNs": started_ns,
                   "deadlineNs": deadline_ns, "bindingConfirmedNs": None, "sealCheckPassedNs": None,
                   "kernelTopology": None, "sourceRevision": source_revision, "packageImageSha256": image_sha,
                   "boundProducer": None}
    while True:
        try:
            channel.bind(child.pid, desktop, image_sha)
            break
        except (ValueError, OSError, StopIteration):
            sample = observe_pre_authorization(child, deadline_ns)
            if sample["childExitCode"] is not None or sample["deadlineReached"]:
                raise ProducerAuthorizationRefusal("installed producer never bound", observation | sample | {
                    "stage": "executable_binding",
                }) from None
            time.sleep(0.01)
    observation["bindingConfirmedNs"] = monotonic_ns()
    if channel.process is not None and channel.handle is not None:
        observation["boundProducer"] = {"pid": channel.process.pid, "startTicks": channel.process.start_ticks,
                                        "imageSha256": channel.process.image, "pidfdHeld": True}
    if observation["bindingConfirmedNs"] >= deadline_ns:
        raise ProducerAuthorizationRefusal("producer binding reached the shared deadline",
                                           observation | observe_pre_authorization(child, deadline_ns) | {
                                               "stage": "executable_binding",
                                           })
    while True:
        channel.drain()
        sample = observe_pre_authorization(child, deadline_ns, channel)
        if sample["inputFailureObserved"] or sample["childExitCode"] is not None or sample["deadlineReached"]:
            raise ProducerAuthorizationRefusal("producer topology was not independently sealed", observation | sample | {
                "stage": "seal_wait",
            })
        if sample["markerProgress"]["orderedStartAndSeal"]:
            break
        time.sleep(0.005)

    observation["sealCheckPassedNs"] = sample["checkedNs"]
    topology = {"filterModeVerified": None, "additionalFilterObserved": None, "originalLifetimeVerified": None}
    observation["kernelTopology"] = topology
    try:
        mode, active_filters = kernel_filters(child.pid)
        topology.update(filterModeVerified=mode == 2, additionalFilterObserved=active_filters > inherited_filters)
        if topology["filterModeVerified"] and topology["additionalFilterObserved"]:
            topology["originalLifetimeVerified"] = start_ticks(child.pid) == channel.process.start_ticks
    except (ValueError, OSError, KeyError, IndexError):
        raise ProducerAuthorizationRefusal("installed producer kernel topology unavailable",
                                           observation | observe_pre_authorization(child, deadline_ns, channel) | {
                                               "stage": "kernel_topology",
                                           }) from None
    if not all(topology.values()):
        raise ProducerAuthorizationRefusal("installed producer did not retain the thread-only filter",
                                           observation | observe_pre_authorization(child, deadline_ns, channel) | {
                                               "stage": "kernel_topology",
                                           })
    lifetime = observe_release_lifetime(child, channel)
    channel.drain()
    sample = observe_pre_authorization(child, deadline_ns, channel)
    decision = observation | sample | {"releaseLifetime": lifetime}
    if (sample["inputFailureObserved"] or not sample["markerProgress"]["orderedStartAndSeal"]
            or sample["childExitCode"] is not None or sample["deadlineReached"]
            or lifetime["originalLifetimeVerified"] is not True or lifetime["pidfdExitObserved"] is not False):
        raise ProducerAuthorizationRefusal("producer authorization withheld at the release check",
                                           decision | {"stage": "release_check"})
    try:
        authorize()
        return decision | {"stage": "authorized", "authorization": "sent"}
    except KeyboardInterrupt:
        raise ProducerAuthorizationRefusal("producer authorization write interrupted", decision | {
            "stage": "authorization_write", "authorization": "delivery_unproved", "interruptionObserved": True,
        }) from None
    except OSError:
        raise ProducerAuthorizationRefusal("producer authorization delivery unproved", decision | {
            "stage": "authorization_write", "authorization": "delivery_unproved",
        }) from None


def write_producer_authorization(authorization, scope):
    packet = scope.encode("ascii")
    if authorization.send(packet, socket.MSG_DONTWAIT) != len(packet):
        raise OSError("authorization packet length unproved")


def one_process(launcher, desktop, image_sha, profile, directory_fd, receiver, scope, case, baseline, channel,
                *, source_revision=None):
    authorization, child_release = socket.socketpair(socket.AF_UNIX, socket.SOCK_SEQPACKET)
    child = None
    pre_authorization = None
    refusal = None
    execution = {"stage": "carrier_wait", "waitedExitCode": None, "native": None, "outcome": None}
    try:
        _, inherited_filters = kernel_filters(os.getpid())
        receiver_fd = receiver.fileno()
        extra, observation_fds = channel.activation()
        env = {
            "PATH": os.defpath, "LANG": "C.UTF-8", "HOME": os.environ["HOME"],
            "XDG_DATA_HOME": str(profile),
            "KAREERO_LOCAL_MAIL_CALIBRATION": f"{directory_fd}:{receiver_fd}:{child_release.fileno()}:{os.getpid()}:{scope}",
            **extra,
        }
        child = subprocess.Popen(
            [launcher, "--verify-local-mail", case], stdin=subprocess.DEVNULL,
            stdout=subprocess.PIPE, stderr=subprocess.PIPE, env=env,
            pass_fds=(directory_fd, receiver_fd, child_release.fileno(), *observation_fds),
        )
        child_release.close()
        channel.launched()
        pre_authorization = authorize_observed_producer(
            child, desktop, image_sha, channel, inherited_filters, "cold" if case == "cold" else "warm",
            lambda: write_producer_authorization(authorization, scope), source_revision=source_revision,
        )
        deadline = time.monotonic() + 75
        while (exit_code := child.poll()) is None:
            channel.drain()
            if case != "cold":
                receiver.prove_live_hold(channel)
            require(time.monotonic() < deadline, "installed producer did not close")
            time.sleep(0.005)
        if exit_code != 0:
            exit_seen_ns = None
            execution.update(stage="carrier_reply", waitedExitCode=exit_code)
            try:
                exit_seen_ns = monotonic_ns()
                execution["native"], execution["queuedNativeDrain"] = channel.snapshot_after_nonzero(
                    child.pid, pre_authorization, exit_seen_ns)
            except OSError:
                execution["queuedNativeDrain"] = {"exitObservedNs": exit_seen_ns, "readOutcome": "read_unavailable",
                                                   "heldExitSignaled": None, "decodedRecordsAdded": None}
        stdout, stderr = child.communicate()
        execution.update(stage="carrier_reply", waitedExitCode=child.returncode)
        require(child.returncode == 0 and not stderr and len(stdout) < 1024, "carrier refused or did not close")
        execution["stage"] = "native_collection"
        family_closed = baseline == processes()
        result = channel.finish(waited_exit_code=child.returncode, family_closed=family_closed)
        result["kernelThreadOnlySealObserved"] = True
        result["preAuthorization"] = pre_authorization
        if result["coverage"] == "complete":
            result["nativeDispatchMarkers"] = dict(Counter(
                event.kind for event, credentials in channel.records
                if event.scope == channel.scope and credentials[:2] == (child.pid, os.getuid())
                and event.kind in {"final_expiry_refused", "dispatch_timed_out"}
            ))
        execution.update(stage="carrier_reply", native=result)
        reply = json.loads(stdout)
        require(isinstance(reply, dict) and reply.get("outcome") in ("approved", "sent", "uncertain", "not_sent", "quiet"),
                "carrier outcome unavailable")
        execution["outcome"] = reply["outcome"]
        return result, reply, family_closed
    except ProducerAuthorizationRefusal as error:
        refusal = error
        raise
    except EVIDENCE_ERRORS as error:
        if pre_authorization is not None:
            if execution["native"] is None and "queuedNativeDrain" not in execution:
                try:
                    execution["native"] = channel.partial_snapshot()
                except OSError:
                    # Preserve the original refusal and teardown if the diagnostic read is unavailable.
                    pass
            refusal = ProducerExecutionRefusal(evidence_reason(error), pre_authorization, execution)
            raise refusal from None
        raise
    finally:
        sockets_closed = True
        for connection in (authorization, child_release):
            try:
                connection.close()
            except OSError:
                sockets_closed = False
        try:
            if child is None:
                cleanup_status = "no_child"
            elif child.poll() is None:
                child.kill()
                child.communicate(timeout=3)
                cleanup_status = "termination_requested_then_reaped"
            else:
                cleanup_status = "child_already_reaped"
        except (OSError, subprocess.SubprocessError):
            cleanup_status = "cleanup_unproved"
        if not sockets_closed:
            cleanup_status = "cleanup_unproved"
        cleanup_exit = child.returncode if child is not None else None
        if refusal is not None:
            refusal.observation.update(cleanup=cleanup_status, cleanupExitCode=cleanup_exit)
        elif cleanup_status == "cleanup_unproved" and pre_authorization is not None:
            execution.update(stage="producer_cleanup", cleanup=cleanup_status, cleanupExitCode=cleanup_exit)
            raise ProducerExecutionRefusal("producer cleanup unavailable", pre_authorization, execution)


def verify_durable_case(profile, case):
    if case == "quiet":
        require(not list(profile.iterdir()), "quiet profile changed")
        return
    app, claims, reservations = current_application(profile)
    attempt = app["attemptId"]
    if case in {"accepted", "held-dispatch", "lost-reply", "before-dispatch", "transport-failure"}:
        accepted = case in {"accepted", "held-dispatch"}
        require(app["status"] == ("sent" if accepted else "uncertain") and claims == [(attempt,)]
                and reservations == [(attempt, "mail", int(accepted))], "wrong terminal claim")
        receipt = app["receipt"]
        if accepted:
            require(receipt is not None and receipt["providerRef"] == RECEIVER_REFERENCE
                    and receipt["attemptId"] == attempt, "wrong provider receipt")
        else:
            require(receipt is None, "unexpected provider receipt")
    elif case != "final-expiry":
        require(app["status"] == "approved" and attempt is None and app["receipt"] is None
                and not claims and not reservations,
                "refused fixture altered delivery authority")
    return app, claims, reservations


def timed_durable_readback(profile, case, observation_scope, operation_scope):
    started_ns = monotonic_ns()
    state = verify_durable_case(profile, case)
    finished_ns = monotonic_ns()
    readback = {"scope": observation_scope, "originalOperationScope": operation_scope,
                "readStartedNs": started_ns, "readFinishedNs": finished_ns}
    if state is not None:
        app, claims, reservations = state
        readback.update(status=app["status"], attemptTag=attempt_tag(operation_scope, app["attemptId"]),
                        claimCount=len(claims), unsettledReservationCount=sum(row[2] == 0 for row in reservations),
                        settledReservationCount=sum(row[2] != 0 for row in reservations),
                        providerReferencePresent=(app["receipt"] or {}).get("providerRef") is not None)
    return state, readback


def exact_operation(observation, kinds, attempt=None):
    observed = observation.get("operationEvidence")
    if observation.get("coverage") != "complete":
        return False
    if not kinds:
        return observed == []
    if not observed or len(observed) != 1:
        return False
    operation = observed[0]
    bound = attempt_tag(observation["scope"], attempt)
    return operation["attemptTag"] == bound and tuple(item["kind"] for item in operation["events"]) == kinds


def ordered_times(*values):
    return all(type(value) is int and value > 0 for value in values) and list(values) == sorted(values)


def first_stage_ns(events, kinds):
    return next((event.get("monotonicNs") for event in events if event["kind"] in kinds), None)


def receiver_timeline(case, phase, calibration_scope, observation, receiver):
    """Qualify counts only when the independently recorded interval joins the native chronology."""
    if (receiver.get("coverage") != "complete" or observation.get("coverage") != "complete"
            or (receiver.get("case"), receiver.get("phase"), receiver.get("calibrationScope"), receiver.get("scope"))
            != (case, phase, calibration_scope, observation.get("scope"))):
        return "receiver_interval_unproved"
    clock = observation.get("clockBasis")
    if not clock or clock != receiver.get("clockBasis"):
        return "receiver_clock_alignment_unproved"
    start, end = receiver.get("startNs"), receiver.get("closeNs")
    if not ordered_times(observation.get("armedNs"), start, observation.get("observedStartNs"),
                         observation.get("observedTerminalNs"), observation.get("observedEndNs"), end):
        return "receiver_interval_unproved"
    operations = observation.get("operationEvidence")
    facts = receiver.get("facts")
    if not isinstance(operations, list) or len(operations) > 1 or not isinstance(facts, list):
        return "receiver_timeline_incomplete"
    if phase == "cold" or case == "quiet":
        if operations or facts or receiver.get("acceptedConnections") != 0:
            return "unexpected_receiver_occurrence"
        return None
    expected = [kind for kind, count in zip(RECEIVER_CATEGORIES, OBSERVED[case], strict=True) if count]
    if case == "transport-failure":
        expected[-1] = "abort_before_http"
    if (len(operations) != 1 or [fact["kind"] for fact in facts] != expected
            or receiver.get("acceptedConnections") != len(facts)):
        return "receiver_timeline_incomplete"
    operation = operations[0]
    events = operation["events"]
    stage_positions = [index for index, event in enumerate(events) if event["kind"] in STAGES]
    if len(stage_positions) != len(facts):
        return "receiver_timeline_incomplete"
    for index, fact in zip(stage_positions, facts, strict=True):
        sent = events[index].get("monotonicNs")
        arrived = fact.get("monotonicNs")
        attempt_bound = fact["kind"] in {"send", "abort_before_http"}
        tag = operation["attemptTag"] if attempt_bound else None
        following = (events[index + 1].get("monotonicNs") if index + 1 < len(events)
                     else observation["observedTerminalNs"])
        if (attempt_bound and not tag) or fact.get("attemptTag") != tag:
            return "receiver_occurrence_unaligned"
        if fact["kind"] == "abort_before_http":
            if not ordered_times(start, sent, arrived, end):
                return "receiver_occurrence_unaligned"
            if not ordered_times(arrived, fact.get("closedNs"), end):
                return "receiver_abort_unclosed"
        elif fact["kind"] == "send":
            if (not ordered_times(start, sent, fact.get("handlerEnteredNs"), arrived, following, end)
                    or arrived >= following or not ordered_times(arrived, fact.get("mimeValidatedNs"), end)):
                return "send_body_timing_unproved"
        elif not ordered_times(start, sent, arrived, following, end):
            return "receiver_occurrence_unaligned"
    return None


def transport_abort_causation(warm, receiver):
    """Use an already qualified receiver interval, with the original operation and one attributed abort."""
    events = warm["operationEvidence"][0]["events"]
    outcome_ns = first_stage_ns(events, DISPATCH_OUTCOMES)
    closed_ns = next(fact["closedNs"] for fact in receiver["facts"] if fact["kind"] == "abort_before_http")
    if ordered_times(closed_ns, outcome_ns) and closed_ns < outcome_ns:
        return "ordered_before_native_failure"
    return "native_failure_order_unproved"


def acknowledgement_timeline(warm, receiver):
    """Use a qualified receiver interval with the case's exact acknowledged operation."""
    events = warm["operationEvidence"][0]["events"]
    accepted_ns = first_stage_ns(events, {"accepted"})
    send = next(fact for fact in receiver["facts"] if fact["kind"] == "send")
    body_ns, mime_ns, response_ns = (send.get(field) for field in
                                     ("monotonicNs", "mimeValidatedNs", "acknowledgementWrittenNs"))
    if (ordered_times(body_ns, mime_ns, response_ns, accepted_ns, receiver.get("closeNs"))
            and body_ns < mime_ns < response_ns < accepted_ns):
        return "complete"
    return "send_acknowledgement_order_unproved"


def held_timeline(warm, receiver, held):
    if not held or held.get("unsettledReservation") is not True or len(warm.get("operationEvidence") or ()) != 1:
        return False
    operation = warm["operationEvidence"][0]
    if (held.get("scope"), held.get("operation"), held.get("attemptTag")) != (
            warm["scope"], operation["operation"], operation["attemptTag"]):
        return False
    events = {event["kind"]: event for event in operation["events"]}
    claims, dispatch_identity = events.get("claim_committed", {}), events.get("dispatch_identity", {})
    identity_arrivals = [fact["monotonicNs"] for fact in receiver.get("facts", []) if fact["kind"] == "identity"]
    boundary_ns = first_stage_ns(operation["events"], DISPATCH_OUTCOMES | REPLY_DEPENDENT_STAGES)
    read_finished_ns = held.get("readFinishedNs")
    return (len(identity_arrivals) == 2 and held.get("claimSequence") == claims.get("sequence")
            and held.get("dispatchIdentitySequence") == dispatch_identity.get("sequence")
            and ordered_times(claims.get("monotonicNs"), dispatch_identity.get("monotonicNs"), identity_arrivals[-1],
                              held.get("readStartedNs"), read_finished_ns, boundary_ns, receiver.get("closeNs"))
            and read_finished_ns < boundary_ns
            and ordered_times(read_finished_ns, held.get("releaseAuthorizedNs"), receiver.get("closeNs")))


def held_dispatch_receipt(warm, interval, receiver, original_attempt, *, interval_qualified):
    held = receiver.held_evidence
    if held is None:
        return None
    reply_attempt_ns = receiver.identity_reply_monotonic_ns
    reply_written_ns = receiver.identity_reply_written_ns
    aligned_hold = (interval_qualified and original_attempt is not None and receiver.held_attempt == original_attempt
                    and held_timeline(warm, interval, held))
    ordered_reply = None
    if aligned_hold:
        dependent_ns = first_stage_ns(warm["operationEvidence"][0]["events"], REPLY_DEPENDENT_STAGES)
        if dependent_ns is not None:
            close_ns = interval.get("closeNs")
            ordered_reply = (receiver.identity_reply_written
                             and ordered_times(held.get("releaseAuthorizedNs"), reply_attempt_ns, dependent_ns, close_ns)
                             and reply_attempt_ns < dependent_ns
                             and ordered_times(reply_attempt_ns, reply_written_ns, close_ns))
    return held | {
        "identityReplyAttemptMonotonicNs": reply_attempt_ns,
        "identityReplyWrittenMonotonicNs": reply_written_ns,
        "identityReplyWritten": receiver.identity_reply_written,
        "identityReplyAttemptBeforeSendOrFinalGuard": ordered_reply,
        "timeline": "complete" if aligned_hold else "incomplete",
    }


def expiry_disposition(warm, receiver, durable):
    """Keep actual final guard evidence, surrounding timeout, and missing admission distinct."""
    app, claims, reservations = durable
    counts = warm.get("requestCounts")
    markers = warm.get("nativeDispatchMarkers", {})
    if app["attemptId"] is None:
        return "claim_not_admitted"
    if receiver.held_evidence is None:
        return "after_dispatch_hold_unobserved"
    if (receiver.held_attempt != app["attemptId"] or counts != dict(zip(STAGES, OBSERVED["final-expiry"], strict=True))
            or dict(receiver.counts) != COUNTS["final-expiry"] or receiver.failed
            or (app["receipt"] or {}).get("providerRef") is not None):
        return "final_expiry_evidence_conflict"
    if (markers == {"dispatch_timed_out": 1} and app["status"] == "uncertain"
            and exact_operation(warm, DISPATCH + ("dispatch_timed_out", "uncertain"), app["attemptId"])
            and claims == [(app["attemptId"],)] and reservations == [(app["attemptId"], "mail", 0)]):
        return "outer_dispatch_timed_out"
    if (markers == {"final_expiry_refused": 1} and app["status"] == "not_sent"
            and exact_operation(warm, DISPATCH + ("final_expiry_refused", "not_sent"), app["attemptId"])
            and not claims and not reservations and receiver.identity_reply_written
            and receiver.identity_reply_ns is not None and receiver.expiry_ns is not None
            and receiver.identity_reply_ns >= receiver.expiry_ns):
        return "individual_final_expiry_observed"
    return "final_expiry_guard_unproved"


def withhold_joined_totals(result):
    result.update(requestCounts=None, receiverArrivals=None)
    if "coldArrivals" in result:
        result["coldArrivals"] = None
    inventory = result.get("inventory")
    if inventory is not None:
        result["inventory"] = inventory | {
            "coverage": "incomplete",
            "reasons": sorted(set(inventory["reasons"]) | {"case_coverage_incomplete"}),
            "requestCountsByPhase": None,
        }


def cold_failure(result, boundary, reason):
    failure = {"boundary": boundary, "reason": reason}
    if "coldFailure" in result:
        result.setdefault("coldAdditionalFailures", []).append(failure)
    else:
        result.update(coverage="incomplete", warmReason=result.get("reason"), reason=reason,
                      coldTimeline="incomplete", coldFailure=failure)
    withhold_joined_totals(result)


def retain_cold_receiver_partial(result, receiver, scope):
    try:
        snapshot, reason = receiver.partial_snapshot("cold", scope)
    except (*EVIDENCE_ERRORS, KeyboardInterrupt):
        # A failed diagnostic read cannot replace the original case refusal.
        snapshot, reason = None, "receiver_snapshot_unavailable"
    result["coldReceiverPartial"] = snapshot
    result["coldReceiverPartialObservation"] = {
        "status": "observed" if snapshot is not None else "unavailable", "reason": reason,
    }


def case_cleanup_failure(result, boundary):
    result.setdefault("cleanupUnproved", []).append(boundary)
    result["coverage"] = "incomplete"
    result.setdefault("reason", "fixture cleanup unavailable")
    withhold_joined_totals(result)


@contextmanager
def retain_case_evidence(result):
    try:
        yield
    except EVIDENCE_ERRORS as error:
        if "warm" in result or "coverage" in result:
            case_cleanup_failure(result, "case_resources")
        else:
            result.update(refusal_result(result["case"], error))


def close_receiver(receiver, thread, result):
    try:
        receiver.shutdown()
    except (OSError, RuntimeError):
        case_cleanup_failure(result, "receiver_shutdown")
    try:
        thread.join(timeout=3)
        if thread.is_alive():
            case_cleanup_failure(result, "receiver_thread")
    except RuntimeError:
        case_cleanup_failure(result, "receiver_thread")


def end_receiver(receiver, phase, scope):
    receipt = receiver.boundary("end", phase, scope)
    require(isinstance(receipt, dict), "receiver end receipt unavailable")
    return receipt


def run(launcher, manifest, manifest_sha, expected_revision, case):
    namespace_is_closed()
    baseline = processes()
    require(set(baseline) == {1, os.getpid()}, "private process namespace not independently idle")
    scope = secrets.token_hex(16)
    expected_revision = canonical_revision(expected_revision)
    result = {"case": case, "observationScope": "explicit_synthetic_carrier", "calibrationScope": scope,
              "ordinaryPassive": "unmeasured", "releaseManifestSha256": None, "releaseManifestVerified": False,
              "desktopSha256": None, "desktopIdentityVerified": False, "expectedPackageSourceRevision": expected_revision,
              "manifestSourceRevision": None, "packageSourceRevision": None,
              "packageIdentityVerified": False, "ordinaryLauncherVerified": False}
    try:
        desktop, image_sha, source_revision = release_pin(manifest, manifest_sha, expected_revision, result)
    except EVIDENCE_ERRORS as error:
        return result | refusal_result(case, error)
    try:
        normal_launcher = pathlib.Path(os.environ["HOME"]) / ".local/bin/kareero"
        require(launcher.absolute() == normal_launcher and launcher.is_symlink()
                and launcher.resolve(strict=True) == desktop.resolve(strict=True),
                "normal installed launcher does not select the pinned desktop")
    except EVIDENCE_ERRORS as error:
        return result | refusal_result(case, error)
    result["ordinaryLauncherVerified"] = True
    with retain_case_evidence(result), tempfile.TemporaryDirectory(prefix="kareero-mail-calibration-") as directory:
        profile = pathlib.Path(directory).resolve() / "mail-calibration"
        profile.mkdir(mode=0o700)
        directory_fd = os.open(profile, os.O_RDONLY | os.O_DIRECTORY | os.O_CLOEXEC)
        try:
            with ExitStack() as cleanup:
                receiver = cleanup.enter_context(FixtureReceiver(case, profile, scope))
                warm_channel = cleanup.enter_context(closing(ObservationChannel()))
                cold_channel = None if case == "quiet" else cleanup.enter_context(closing(ObservationChannel()))
                plan = [PlannedProducer(warm_channel.scope, "warm", "desktop", image_sha)]
                if cold_channel is not None:
                    plan.append(PlannedProducer(cold_channel.scope, "cold", "desktop", image_sha))
                thread = threading.Thread(target=receiver.serve_forever, kwargs={"poll_interval": 0.01})
                try:
                    thread.start()
                except RuntimeError:
                    raise CalibrationRefusal("receiver thread unavailable") from None
                try:
                    receiver.boundary("begin", "warm", warm_channel.scope)
                    warm, terminal, warm_closed = one_process(
                        launcher, desktop, image_sha, profile, directory_fd, receiver, scope, case, baseline, warm_channel,
                        source_revision=source_revision,
                    )
                    result.update(warm=warm, warmOutcome=terminal["outcome"])
                    receiver.finish_identity()
                    warm_receiver = end_receiver(receiver, "warm", warm_channel.scope)
                    result["warmReceiver"] = warm_receiver
                    try:
                        original, terminal_readback = timed_durable_readback(
                            profile, case, warm_channel.scope, warm_channel.scope)
                    except EVIDENCE_ERRORS as error:
                        result.update(refusal_result(case, error))
                        result.update(terminalReadback=None, warmTimeline="durable_readback_unproved")
                        return result
                    original_attempt = original[0]["attemptId"] if original else None
                    require(terminal["outcome"] == (original[0]["status"] if original else "quiet"),
                            "producer outcome differs from the original durable record")
                    with receiver.lock:
                        warm_receive = dict(receiver.counts)
                        warm_aborts = receiver.aborted_connections
                        warm_failures = receiver.failures
                    warm_gap = receiver_timeline(case, "warm", scope, warm, warm_receiver)
                    if not warm_gap and (warm_failures or warm_receive != COUNTS[case] or
                                         warm_aborts != (1 if case == "transport-failure" else 0)):
                        warm_gap = "wrong independent receiver counts"
                    if not warm_gap and not ordered_times(warm_receiver.get("closeNs"), terminal_readback["readStartedNs"],
                                                          terminal_readback["readFinishedNs"]):
                        warm_gap = "terminal readback timing unproved"
                    if not warm_gap and case != "final-expiry":
                        if receiver.valid_send != (case in ACKNOWLEDGED_CASES or case == "lost-reply"):
                            warm_gap = "missing MIME comparison"
                        elif receiver.valid_send and receiver.received_attempt != original_attempt:
                            warm_gap = "independent receiver attempt differs from terminal readback"
                        elif (warm.get("requestCounts") != dict(zip(STAGES, OBSERVED[case], strict=True))
                              or not exact_operation(warm, CASE_OPERATIONS[case], original_attempt)):
                            warm_gap = "warm native operation or its original attempt was not established"
                        elif case in {"held-dispatch", "transport-failure"} and (
                                not receiver.identity_reply_written or receiver.held_attempt != original_attempt):
                            warm_gap = "original post-dispatch hold was not established"
                    result.update(warm=warm, warmArrivals=None if warm_gap else warm_receive,
                                  warmOutcome=terminal["outcome"], terminalReadback=terminal_readback,
                                  transportAbortsBeforeHttp=None if warm_gap else warm_aborts,
                                  warmReceiver=warm_receiver, warmTimeline=warm_gap or "complete")
                    if warm_gap:
                        result.update(coverage="incomplete", reason=warm_gap)
                    held = held_dispatch_receipt(warm, warm_receiver, receiver, original_attempt,
                                                 interval_qualified=warm_gap is None)
                    if held is not None:
                        result["heldDispatch"] = held
                    qualified_hold = held is not None and held["identityReplyAttemptBeforeSendOrFinalGuard"] is True
                    if case in {"held-dispatch", "transport-failure"} and not qualified_hold:
                        result["coverage"] = "incomplete"
                        result.setdefault("reason", "held readback or identity reply timing unproved")
                    if case in ACKNOWLEDGED_CASES:
                        chronology = "receiver_timeline_unproved" if warm_gap else acknowledgement_timeline(warm, warm_receiver)
                        result["acknowledgementChronology"] = chronology
                        if chronology != "complete":
                            result["coverage"] = "incomplete"
                            result.setdefault("reason", chronology)
                    if case == "transport-failure":
                        causation = "receiver_timeline_unproved" if warm_gap else transport_abort_causation(warm, warm_receiver)
                        result["transportAbortCausation"] = causation
                        if causation != "ordered_before_native_failure":
                            result["coverage"] = "incomplete"
                            result.setdefault("reason", causation)
                    if case == "final-expiry":
                        disposition = expiry_disposition(warm, receiver, original)
                        if disposition == "individual_final_expiry_observed" and not qualified_hold:
                            disposition = "final_expiry_timeline_unproved"
                        result["expiryControl"] = {
                            "disposition": disposition,
                            "authorityScope": "single_application_batch",
                            "delegatedDebit": "unmeasured",
                            "deadlineClock": "CLOCK_REALTIME",
                            "capturedDeadlineRealtimeNs": receiver.expiry_ns,
                            "identityReplyAttemptRealtimeNs": receiver.identity_reply_ns,
                            "identityReplyWritten": receiver.identity_reply_written,
                        }
                        if disposition != "individual_final_expiry_observed":
                            result["coverage"] = "incomplete"
                            result.setdefault("reason", disposition)
                    if case != "quiet":
                        result.update(coldScope=cold_channel.scope, cold=None, coldOutcome=None, coldReceiver=None,
                                      coldReceiverPartial=None,
                                      coldReceiverPartialObservation={"status": "not_attempted", "reason": None},
                                      coldReadback=None, coldArrivals=None, inventory=None)
                        boundary = "receiver_begin"
                        try:
                            receiver.boundary("begin", "cold", cold_channel.scope)
                            boundary = "producer_start"
                            cold, historical, cold_closed = one_process(
                                launcher, desktop, image_sha, profile, directory_fd, receiver, scope, "cold", baseline,
                                cold_channel, source_revision=source_revision,
                            )
                            result.update(cold=cold, coldOutcome=historical["outcome"])
                            boundary = "receiver_end"
                            cold_receiver = end_receiver(receiver, "cold", cold_channel.scope)
                            result["coldReceiver"] = cold_receiver
                            receiver_incomplete = cold_receiver.get("coverage") != "complete"
                            if receiver_incomplete:
                                cold_failure(result, "receiver_end", "receiver_interval_unproved")
                            boundary = "cold_comparison"
                            inventory = reconcile_inventory(plan, [warm, cold], family_covered=warm_closed and cold_closed)
                            result["inventory"] = inventory
                            cold_gap = receiver_timeline(case, "cold", scope, cold, cold_receiver)
                            cold_quiet = (cold.get("requestCounts") == dict.fromkeys(STAGES, 0)
                                          and exact_operation(cold, CASE_OPERATIONS["cold"]))
                            with receiver.lock:
                                receiver_unchanged = (dict(receiver.counts) == warm_receive
                                                      and receiver.aborted_connections == warm_aborts
                                                      and receiver.failures == warm_failures
                                                      and not cold_gap
                                                      and cold_receiver["acceptedConnections"] == 0)
                            boundary = "durable_readback"
                            cold_state, cold_readback = timed_durable_readback(
                                profile, case, cold_channel.scope, warm_channel.scope)
                            result["coldReadback"] = cold_readback
                            if not cold_gap and (warm_receiver.get("clockBasis") != cold_receiver.get("clockBasis")
                                                 or not ordered_times(
                                                     warm_receiver.get("closeNs"), terminal_readback["readStartedNs"],
                                                     terminal_readback["readFinishedNs"], cold_receiver.get("startNs"),
                                                     cold_receiver.get("closeNs"), cold_readback["readStartedNs"],
                                                     cold_readback["readFinishedNs"])):
                                cold_gap = "cold readback timing unproved"
                            durable_unchanged = (cold_state == original and historical["outcome"] == terminal["outcome"])
                            if receiver_incomplete:
                                withhold_joined_totals(result)
                            elif cold_gap or not cold_quiet or not receiver_unchanged or not durable_unchanged:
                                cold_failure(result, "cold_comparison", cold_gap or "cold occurrence or original readback conflict")
                            elif inventory["coverage"] != "complete":
                                cold_failure(result, "native_inventory", "installed producer inventory incomplete")
                            else:
                                result.update(coldTimeline="complete", coldArrivals={}, originalColdStateRetained=True)
                        except ProducerAuthorizationRefusal as error:
                            result["preAuthorization"] = error.observation
                            cold_failure(result, "producer_authorization", evidence_reason(error))
                            if (error.observation.get("stage") == "authorization_write"
                                    and error.observation.get("authorization") == "delivery_unproved"):
                                retain_cold_receiver_partial(result, receiver, cold_channel.scope)
                        except ProducerExecutionRefusal as error:
                            result.update(preAuthorization=error.authorization, coldExecution=error.observation,
                                          cold=error.observation["native"], coldOutcome=error.observation["outcome"])
                            cold_failure(result, "producer_execution", evidence_reason(error))
                            retain_cold_receiver_partial(result, receiver, cold_channel.scope)
                        except EVIDENCE_ERRORS as error:
                            cold_failure(result, boundary, evidence_reason(error))
                            if boundary == "receiver_end":
                                retain_cold_receiver_partial(result, receiver, cold_channel.scope)
                except EVIDENCE_ERRORS as error:
                    result.update(refusal_result(case, error))
                finally:
                    close_receiver(receiver, thread, result)
        finally:
            os.close(directory_fd)
    return result


def refusal_result(case, error):
    result = {"case": case, "coverage": "incomplete", "reason": evidence_reason(error),
              "requestCounts": None, "receiverArrivals": None}
    if isinstance(error, ProducerAuthorizationRefusal):
        result["preAuthorization"] = error.observation
    elif isinstance(error, ProducerExecutionRefusal):
        result.update(preAuthorization=error.authorization, producerExecution=error.observation)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--launcher", type=pathlib.Path, required=True)
    parser.add_argument("--release-manifest", type=pathlib.Path, required=True)
    parser.add_argument("--manifest-sha256", required=True)
    parser.add_argument("--package-source-revision", required=True,
                        help="Exact source revision from the independently approved package receipt")
    parser.add_argument("--case", choices=COUNTS, required=True)
    parser.add_argument("--evidence", type=pathlib.Path, required=True)
    args = parser.parse_args()
    require(not args.evidence.exists(), "protected evidence already exists")
    try:
        result = run(args.launcher, args.release_manifest, args.manifest_sha256, args.package_source_revision, args.case)
    except EVIDENCE_ERRORS as error:
        result = refusal_result(args.case, error)
    with args.evidence.open("x", encoding="utf-8") as file:
        json.dump(result, file, indent=2)
        file.write("\n")
    return 1 if result.get("coverage") == "incomplete" else 0


if __name__ == "__main__":
    raise SystemExit(main())
