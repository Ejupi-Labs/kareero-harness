"""Prepare official saved occurrences and a genuine uncertain attempt in a disposable Linux fixture.

Use a new owner-private work directory and the exact compiled kareero_lib test image in an
IPv4-loopback-only network namespace. The fixture establishes inputs for prior-application
history. It exercises no report operation or enrolled desktop entry.
"""

import argparse
import collections
import contextlib
import ctypes
import hashlib
import json
import os
import pathlib
import platform
import signal
import socket
import sqlite3
import struct
import subprocess
import sys
import time
import uuid
from http.server import HTTPServer

from installed_documents import create_originals
from run_campaign_network import (
    CONTENT, SUBMIT, Receiver as CampaignReceiver, cited_discovery_response, configure_campaign_receiver, read, require,
)

TEST_MODULE = "campaign::tests::network_journey::prior_application_history::"
POSTING_PREFIX = "https://boards.greenhouse.io/synthetic/jobs/"
BOARD_PREFIX = "/v1/boards/synthetic/jobs/"
CALIBRATION = "/prior-application-calibration"
TITLE = "Synthetic bakery posting"
EMPLOYER = "Synthetic Bakery"


def digest(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def write_json(path, value):
    with path.open("x", encoding="utf-8") as file:
        json.dump(value, file, indent=2)
        file.write("\n")


def json_lines(path):
    return [json.loads(line) for line in path.read_text(encoding="utf-8").splitlines()]


class FixtureReceiver(CampaignReceiver):
    def setup(self):
        super().setup()
        self.connection.settimeout(3)

    def respond(self):
        if self.command == "GET" and self.path == CALIBRATION:
            require(self.headers.get("Authorization") is None, "calibration supplied credentials")
            return {"calibration": True}
        if self.command == "GET" and self.path in {BOARD_PREFIX + "42", BOARD_PREFIX + "43"}:
            require(self.headers.get("Authorization") is None, "credential on public fixture posting")
            posting = self.path.removeprefix(BOARD_PREFIX)
            return {"id": int(posting), "title": TITLE, "company_name": EMPLOYER, "content": CONTENT,
                    "absolute_url": POSTING_PREFIX + posting}
        if self.command == "POST" and self.path == "/v1/responses":
            length = int(self.headers.get("Content-Length", 0))
            require(0 < length <= 256 * 1024, "unbounded discovery request")
            data = json.loads(self.rfile.read(length))
            require(self.headers.get("Authorization") == "Bearer synthetic-discovery-key"
                    and data["model"] == "gpt-6.2-sol" and "part-time bakery" in json.dumps(data["input"]),
                    "unexpected synthetic search request")
            self.server.searches += 1
            require(self.server.searches <= 2, "unexpected extra search")
            postings = ["42", "43"] if self.server.searches == 1 else ["42"]
            self.observation["returnedPostingIds"] = postings
            return cited_discovery_response([POSTING_PREFIX + item for item in postings],
                                            [TITLE] * len(postings), data["model"])
        require((self.command, self.path) in {("POST", "/token"), ("GET", "/userinfo"), ("POST", SUBMIT)},
                "unexpected route")
        return super().serve()

    def handle_fixture_request(self):
        self.observation = {"method": self.command, "path": self.path, "startedNs": time.time_ns(),
                            "receiverPid": os.getpid(), "clientPort": self.client_address[1]}
        try:
            response = self.respond()
            if response is None:
                self.observation.update(outcome="withheld_after_receipt", receiverReference=self.server.provider_ref)
            else:
                wire = json.dumps(response).encode()
                self.send_response(200)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(wire)))
                self.end_headers()
                self.wfile.write(wire)
                self.observation.update(outcome="responded", responseSha256=hashlib.sha256(wire).hexdigest())
        except Exception as error:
            self.observation.update(outcome="error", error=str(error))
            with contextlib.suppress(OSError):
                self.send_error(400)
        finally:
            self.observation["endedNs"] = time.time_ns()
            with (self.server.work / "receiver-events.jsonl").open("a", encoding="utf-8") as file:
                file.write(json.dumps(self.observation) + "\n")
                file.flush()
                os.fsync(file.fileno())

    do_GET = handle_fixture_request
    do_POST = handle_fixture_request


def serve_receiver(work):
    with HTTPServer(("127.0.0.1", 0), FixtureReceiver) as server:
        configure_campaign_receiver(server, work, lost=True)
        server.searches = 0
        server.timeout = 0.1
        write_json(work / "receiver-ready.json", {"pid": os.getpid(), "port": server.server_port})
        while not (work / "receiver-stop.json").exists():
            server.handle_request()
    write_json(work / "receiver-terminal.json", {"pid": os.getpid(), "endedNs": time.time_ns()})


@contextlib.contextmanager
def independent_receiver(work):
    (work / "receiver-events.jsonl").touch(exist_ok=False)
    with (work / "receiver.log").open("xb") as log:
        receiver = subprocess.Popen([sys.executable, "-B", __file__, "--receiver", work],
                                    stdout=log, stderr=subprocess.STDOUT)
        try:
            ready = work / "receiver-ready.json"
            for _ in range(100):
                require(receiver.poll() is None, "independent receiver exited before readiness")
                try:
                    authority = read(ready)
                except (FileNotFoundError, json.JSONDecodeError):
                    time.sleep(0.02)
                else:
                    break
            else:
                raise RuntimeError("independent receiver did not become ready")
            require(authority["pid"] == receiver.pid, "receiver process identity mismatch")
            yield authority
        finally:
            write_json(work / "receiver-stop.json", {"requestedNs": time.time_ns()})
            try:
                require(receiver.wait(timeout=5) == 0, "independent receiver failed")
            except subprocess.TimeoutExpired:
                receiver.kill()
                receiver.wait()
                raise


def trace_process(argv, env, log, report):
    """Record all actual connect calls and child execs on supported Linux ABIs."""
    architectures = {"aarch64": (0xC00000B7, 198, 203), "x86_64": (0xC000003E, 41, 42)}
    require(sys.platform.startswith("linux") and platform.machine() in architectures, "unsupported syscall ABI")
    audit_arch, socket_call, connect_call = architectures[platform.machine()]
    libc = ctypes.CDLL(None, use_errno=True)
    libc.ptrace.argtypes = [ctypes.c_uint, ctypes.c_int, ctypes.c_void_p, ctypes.c_void_p]
    libc.ptrace.restype = ctypes.c_long

    def trace(request, pid, address=0, data=0):
        if libc.ptrace(request, pid, ctypes.c_void_p(address), ctypes.c_void_p(data)) == -1:
            raise OSError(ctypes.get_errno(), "native syscall observation failed")

    def image(pid, stage):
        proc = pathlib.Path(f"/proc/{pid}")
        ticks = int((proc / "stat").read_text().rsplit(")", 1)[1].split()[19])
        return {"stage": stage, "pid": pid, "startTicks": ticks,
                "imageSha256": digest(proc / "exe"), "netNamespace": os.readlink(proc / "ns/net")}

    started = time.time_ns()
    pid = os.fork()
    if pid == 0:
        try:
            with log.open("xb") as file:
                os.dup2(file.fileno(), 1)
                os.dup2(file.fileno(), 2)
                trace(0, 0)  # PTRACE_TRACEME
                os.execve(argv[0], argv, env)
        except BaseException as error:
            os.write(2, f"Could not start traced process: {error}\n".encode())
        os._exit(125)
    result = {"pid": pid, "startedNs": started, "images": [], "threads": [], "connections": [], "internetSockets": []}
    active = {pid}
    awaiting_parent = set()
    observed = set()

    def expired(_signal, _frame):
        raise TimeoutError("native observation did not reach a terminal state")

    previous_alarm = signal.signal(signal.SIGALRM, expired)
    signal.alarm(90)
    try:
        _, state = os.waitpid(pid, 0)
        require(os.WIFSTOPPED(state) and os.WSTOPSIG(state) == signal.SIGTRAP, "missing initial exec stop")
        result["images"].append(image(pid, "exec"))
        # EXITKILL, exit/fork/vfork/clone/exec events, and distinguishable syscall stops.
        trace(0x4200, pid, data=0x10005F)
        trace(24, pid)  # PTRACE_SYSCALL
        while active:
            thread, state = os.waitpid(-1, 0x40000000)  # __WALL includes traced threads.
            if thread not in active:
                require(os.WIFSTOPPED(state) and os.WSTOPSIG(state) == signal.SIGSTOP and thread not in awaiting_parent,
                        "unexpected process without native parent attribution")
                awaiting_parent.add(thread)
                continue
            if os.WIFEXITED(state) or os.WIFSIGNALED(state):
                active.remove(thread)
                if thread == pid:
                    result["exitCode"] = os.waitstatus_to_exitcode(state)
                continue
            require(os.WIFSTOPPED(state), "unrecognized process status")
            observed.add(thread)
            stop_signal, event = os.WSTOPSIG(state), state >> 16
            if event in {1, 2, 3}:
                child = ctypes.c_ulong()
                trace(0x4201, thread, data=ctypes.addressof(child))  # PTRACE_GETEVENTMSG
                active.add(child.value)
                if child.value in awaiting_parent:
                    awaiting_parent.remove(child.value)
                    observed.add(child.value)
                    trace(24, child.value)
            if event == 4 or event == 6 and thread == pid:
                result["images"].append(image(thread, "exec" if event == 4 else "exit"))
            if stop_signal == (signal.SIGTRAP | 0x80):
                info = ctypes.create_string_buffer(88)
                trace(0x420E, thread, len(info), ctypes.addressof(info))  # PTRACE_GET_SYSCALL_INFO
                if info.raw[0] == 1:
                    require(struct.unpack_from("=I", info.raw, 4)[0] == audit_arch, "unexpected syscall ABI")
                    syscall, argument = struct.unpack_from("=QQ", info.raw, 24)
                    if syscall == socket_call and argument in {socket.AF_INET, socket.AF_INET6}:
                        result["internetSockets"].append({"thread": thread, "family": argument, "whenNs": time.time_ns()})
                    if syscall == connect_call:
                        result["connections"].append({"thread": thread, "fd": argument, "whenNs": time.time_ns()})
            delivered = 0 if event or stop_signal in {signal.SIGSTOP, signal.SIGTRAP | 0x80} else stop_signal
            trace(24, thread, data=delivered)
        actual = result["images"]
        require(not awaiting_parent and len(actual) == 2 and actual[0]["stage"] == "exec" and actual[1]["stage"] == "exit"
                and all(row["pid"] == pid and row["imageSha256"] == digest(pathlib.Path(argv[0])) for row in actual)
                and actual[0]["startTicks"] == actual[1]["startTicks"]
                and actual[0]["netNamespace"] == actual[1]["netNamespace"] == os.readlink("/proc/self/ns/net"),
                "unexpected process image or namespace lifetime")
    finally:
        signal.alarm(0)
        signal.signal(signal.SIGALRM, previous_alarm)
        result["threads"] = sorted(observed)
        result["endedNs"] = time.time_ns()
        write_json(report, result)
        for thread in active | awaiting_parent:
            with contextlib.suppress(ProcessLookupError):
                os.kill(thread, signal.SIGKILL)
        for thread in active | awaiting_parent:
            with contextlib.suppress(ChildProcessError):
                os.waitpid(thread, 0x40000000)
    return result


def profile_snapshot(root):
    """Independently preserve physical identities and all regular profile bytes, including any sidecars."""
    files = {}
    for path in sorted([root, *root.rglob("*")]):
        info = path.lstat()
        require(info.st_uid == os.getuid() and not path.is_symlink() and (path.is_dir() or path.is_file()),
                "unexpected profile object")
        item = {"device": info.st_dev, "inode": info.st_ino, "mode": info.st_mode, "uid": info.st_uid}
        if path.is_file():
            item.update(bytes=info.st_size, sha256=digest(path))
        files[str(path.relative_to(root))] = item
    return files


@contextlib.contextmanager
def cold_db(root, name):
    path = root / name
    require(path.is_file() and all(not (root / (name + suffix)).exists()
                                   for suffix in ("-journal", "-wal", "-shm")), "cold SQLite store not settled")
    with contextlib.closing(sqlite3.connect(path.as_uri() + "?mode=ro&immutable=1", uri=True)) as db:
        yield db


def observe_sources(root, scope, arrivals):
    with cold_db(root, "goals.sqlite3") as db:
        require(db.execute("SELECT title FROM goals WHERE id=?", (scope["goal"],)).fetchone() is not None,
                "native goal not saved")
    with cold_db(root, "campaigns.sqlite3") as db:
        [(operation, raw)] = db.execute("SELECT id,evidence FROM attempts WHERE campaign=? AND status='completed'",
                                        (scope["campaign"],)).fetchall()
        receipts = {item["id"]: item for item in json.loads(raw)["postings"]}
        require(len(receipts) == len(scope["occurrences"]), "wrong original posting count")
        for occurrence in scope["occurrences"]:
            candidate, source = occurrence["candidate"], occurrence["source"]
            decision = json.loads(db.execute("SELECT receipt FROM requests WHERE id=?",
                                             (candidate["assessmentId"],)).fetchone()[0])["assessment"]
            binding = decision["binding"]
            require(binding["operationId"] == operation and binding["goalId"] == scope["goal"]
                    and binding["campaignId"] == scope["campaign"]
                    and binding["verificationId"] == source["verificationId"], "assessment lineage differs")
            verified = receipts[source["verificationId"]]["observation"]
            require(verified["identity"] == candidate["officialIdentity"] and verified["sourceUrl"] == occurrence["sourceUrl"]
                    and verified["title"] == TITLE and verified["organization"] == EMPLOYER, "official posting differs")
            require(verified["responseSha256"] == source["responseSha256"]
                    == arrivals[BOARD_PREFIX + source["postingId"]], "native source did not retain receiver response bytes")
    with cold_db(root, "goal-vacancies.sqlite3") as db:
        rows = {key: json.loads(value) for key, value in db.execute(
            "SELECT vacancy_id,record FROM vacancies WHERE goal_id=?", (scope["goal"],))}
        require(set(rows) == {item["selection"]["vacancyId"] for item in scope["occurrences"]},
                "independent saved vacancy count differs")
        for occurrence in scope["occurrences"]:
            row = rows[occurrence["selection"]["vacancyId"]]
            require(row["officialSource"] == occurrence["source"] and row["goalId"] == scope["goal"]
                    and row["lead"]["title"] == TITLE and row["lead"]["employer"] == EMPLOYER,
                    "stored native occurrence differs")
    return {"campaignOperation": operation, "occurrences": rows}


def observe_original(work, received):
    original, review, approved = (read(work / name) for name in ("terminal.json", "review.json", "approved.json"))
    source_scopes = read(work / "saved-official-occurrences.json")
    first, second = source_scopes["first"], source_scopes["second"]
    first_root, second_root = work / "app-profile", work / "second-app-profile"
    owners = read(work / "synthetic-workspace-owners.json")
    require(first["owner"] == owners["first"] and second["owner"] == owners["second"]
            and first["owner"] != second["owner"] and first["goal"] != second["goal"]
            and not first_root.samefile(second_root), "synthetic workspace ownership overlaps")
    a_post, sibling = first["occurrences"]
    [b_post] = second["occurrences"]
    require(a_post["candidate"]["officialIdentity"] == b_post["candidate"]["officialIdentity"]
            != sibling["candidate"]["officialIdentity"]
            and len({item["selection"]["vacancyId"] for item in (a_post, sibling, b_post)}) == 3
            and len({item["source"]["verificationId"] for item in (a_post, sibling, b_post)}) == 3,
            "posting or occurrence identity collapsed")
    source_arrivals = {event["path"]: event["responseSha256"] for event in received
                       if event["path"].startswith(BOARD_PREFIX)}
    require(all(event["responseSha256"] == source_arrivals[event["path"]] for event in received
                if event["path"].startswith(BOARD_PREFIX)), "same official posting returned different source bytes")
    first_sources = observe_sources(first_root, first, source_arrivals)
    second_sources = observe_sources(second_root, second, source_arrivals)
    packet = read(work / "original-saved-packet.json")
    preview = read(work / "original-packet-preview.json")
    operation = packet["operation"]
    require(preview["state"] == "reviewed" and packet["state"] == "saved"
            and preview["binding"] == packet["binding"] and preview["operation"] == operation
            and packet["binding"]["selection"] == a_post["selection"]
            and packet["binding"]["source"]["officialSource"] == a_post["source"], "preview original does not match the saved posting")
    with cold_db(first_root, "campaign-document-packets.sqlite3") as db:
        [(packet_id, goal, review_digest, state, raw)] = db.execute(
            "SELECT operation,goal,review_digest,state,record FROM packet_selections").fetchall()
        require(packet_id == operation["packetVersionId"] and goal == first["goal"]
                and review_digest == operation["reviewDigest"] and state == "saved"
                and json.loads(raw) == packet["binding"], "physical packet record differs")
    with cold_db(first_root, "goal-agent.sqlite3") as db:
        [(goal, raw)] = db.execute("SELECT goal_id,state FROM sessions").fetchall()
        claims = db.execute("SELECT attempt_id,goal_id FROM delivery_claims").fetchall()
        submissions = db.execute("SELECT attempt,goal,channel,settled FROM submission_sources").fetchall()
        imported = db.execute("SELECT count(*) FROM history_rows").fetchone()[0]
        [actual] = json.loads(raw)["applications"]
        attempt = original["attemptId"]
        require(goal == first["goal"] and imported == 0 and claims == [(attempt, goal)]
                and submissions == [(attempt, goal, "mail", 0)], "unexpected existing claim or imported history")
    mail_source = actual["review"]["campaignMail"]
    require(actual == original and actual["id"] == review["id"] == approved["id"]
            and actual["review"] == review["review"] == approved["review"]
            and actual["reviewDigest"] == review["reviewDigest"] == approved["reviewDigest"]
            and actual["mandateId"] == approved["mandateId"] and actual["status"] == "uncertain"
            and actual["receipt"] is None and mail_source["packet"]["operation"] == operation
            and mail_source["verificationId"] == a_post["source"]["verificationId"]
            and mail_source["sourceUrl"] == a_post["sourceUrl"], "durable uncertain attempt, review or receipt differs")
    for root in (first_root, second_root):
        require(not (root / "application-actions.sqlite3").exists()
                and not (root / "application-followup.sqlite3").exists(), "unrelated portal/Follow-up initialized")
    require(not (second_root / "goal-agent.sqlite3").exists()
            and not (second_root / "campaign-document-packets.sqlite3").exists(), "second workspace acquired an attempt or packet")
    return {"attempt": actual, "packet": packet, "claims": claims, "submissionSources": submissions,
            "importedHistoryRows": imported, "firstSources": first_sources, "secondSources": second_sources,
            "mailReceipt": actual["receipt"], "portalStorePresent": False, "followupStorePresent": False}


def native_case(binary, work, name, test, env):
    result = trace_process([str(binary), "--ignored", "--exact", TEST_MODULE + test, "--test-threads=1", "--nocapture"],
                           env, work / (name + ".log"), work / (name + ".json"))
    output = (work / (name + ".log")).read_text()
    require(result["exitCode"] == 0 and "1 passed; 0 failed" in output, f"{name} failed: {output[-2500:]}")
    return result


def wait_for_arrivals(path, expected):
    for _ in range(50):
        try:
            entries = json_lines(path)
        except json.JSONDecodeError:
            pass
        else:
            if len(entries) >= expected:
                require(len(entries) == expected, "unexpected receiver arrival")
                return entries
        time.sleep(0.02)
    raise RuntimeError("receiver arrival count did not settle")


def phase(binary, work, authority, name, test, count, previous, port=None):
    receiver_log = work / "receiver-events.jsonl"
    connector_log = work / "connector-events.jsonl"
    begin = time.time_ns()
    connector_before = len(json_lines(connector_log))
    environment = {"PATH": os.defpath, "LANG": "C.UTF-8", "HOME": str(work), "KAREERO_QA_NETWORK_WORK": str(work),
                   "KAREERO_QA_NETWORK_PORT": str(port or authority["port"]), "KAREERO_QA_NETWORK_MODE": "lost"}
    native = native_case(binary, work, name, test, environment)
    arrivals = wait_for_arrivals(receiver_log, previous + count)[previous:]
    connector_events = json_lines(connector_log)[connector_before:]
    end = time.time_ns()
    require(all(row["receiverPid"] == authority["pid"] != native["pid"]
                and begin <= row["startedNs"] <= row["endedNs"] <= end and row["outcome"] != "error" for row in arrivals),
            "receiver evidence outside measured phase")
    require(all(row["pid"] == native["pid"] and native["startedNs"] <= row["recordedNs"] <= native["endedNs"]
                for row in connector_events), "connector evidence outside measured native process")
    return {"name": name, "startedNs": begin, "endedNs": end, "native": native,
            "connectionAttempts": len(native["connections"]), "arrivals": arrivals, "connectorEvents": connector_events,
            "externalHostExecs": sum(row["stage"] == "exec" and row["pid"] != native["pid"] for row in native["images"])}


def run_fixture(binary, work):
    require(work.is_dir() and not any(work.iterdir()) and work.stat().st_uid == os.getuid()
            and work.stat().st_mode & 0o077 == 0, "new owner-private work directory required")
    interfaces = pathlib.Path("/proc/self/net/dev").read_text().splitlines()[2:]
    require([line.partition(":")[0].strip() for line in interfaces] == ["lo"], "loopback-only network namespace required")
    create_originals(work)
    (work / "connector-events.jsonl").touch(exist_ok=False)
    write_json(work / "synthetic-workspace-owners.json", {label: str(uuid.uuid4()) for label in ("first", "second")})
    with independent_receiver(work) as authority, socket.socket(socket.AF_INET, socket.SOCK_STREAM) as closed:
        closed.bind(("127.0.0.1", 0))
        before = phase(binary, work, authority, "receiver-calibration-before", "calibration_connection_reaches_independent_receiver", 1, 0)
        refused = phase(binary, work, authority, "connection-refusal-control",
                        "calibration_connection_refused_without_receiver_arrival", 0, 1, closed.getsockname()[1])
        require(before["connectionAttempts"] == refused["connectionAttempts"] == 1
                and before["arrivals"][0]["path"] == CALIBRATION and not refused["arrivals"], "calibration did not separate connects from arrivals")
        producer = phase(binary, work, authority, "original-fixture-producer",
                         "produce_same_title_official_occurrences_and_original_uncertain_attempt", 10, 1)
        requests = collections.Counter((row["method"], row["path"]) for row in producer["arrivals"])
        require(requests == {("POST", "/v1/responses"): 2, ("GET", BOARD_PREFIX + "42"): 2, ("GET", BOARD_PREFIX + "43"): 1,
                             ("POST", "/token"): 2, ("GET", "/userinfo"): 2, ("POST", SUBMIT): 1}, "unexpected seed traffic")
        require([row["returnedPostingIds"] for row in producer["arrivals"] if row["path"] == "/v1/responses"] == [["42", "43"], ["42"]],
                "independent source discovery scopes differ")
        [submission] = [row for row in producer["arrivals"] if row["path"] == SUBMIT]
        require(submission["outcome"] == "withheld_after_receipt" and bool(submission["receiverReference"])
                and (work / "received.eml").stat().st_size > 0 and producer["connectionAttempts"] > 0,
                "no positively observed original delivery with withheld response")
        original = observe_original(work, producer["arrivals"])
        require([(row["operation"], row["attemptId"]) for row in producer["connectorEvents"]]
                == [("verify_account", None), ("send", original["attempt"]["attemptId"])], "connector calibration differs from original attempt")
        profiles = [work / "app-profile", work / "second-app-profile"]
        before_read = [profile_snapshot(profile) for profile in profiles]
        write_json(work / "protected-before.json", before_read)
        cold = phase(binary, work, authority, "cold-original-passive-read",
                     "cold_read_original_attempt_and_distinguish_sibling_and_foreign_occurrences", 0, 11)
        require(cold["native"]["pid"] != producer["native"]["pid"] and not cold["native"]["internetSockets"]
                and not cold["connectionAttempts"] and not cold["connectorEvents"] and not cold["arrivals"],
                "cold read lacked a separate process or caused an outbound effect")
        after_read = [profile_snapshot(profile) for profile in profiles]
        write_json(work / "protected-after.json", after_read)
        require(before_read == after_read, "passive cold read touched protected profile objects")
        require(observe_original(work, producer["arrivals"]) == original, "independent cold source/attempt/preview readback differed")
        readback = read(work / "cold-original-readback.json")
        require(readback["applications"] == [original["attempt"]] and readback["packet"] == original["packet"]
                and not readback["foreignOccurrenceAvailable"] and not readback["crossedGoalOccurrenceAvailable"],
                "native cold proof differs from independent stores")
        after = phase(binary, work, authority, "receiver-calibration-after", "calibration_connection_reaches_independent_receiver", 1, 11)
        require(after["connectionAttempts"] == 1 and after["arrivals"][0]["path"] == CALIBRATION
                and not before["connectorEvents"] and not after["connectorEvents"] and not refused["connectorEvents"],
                "independent receiver calibration did not bracket cold read")
    require(len(json_lines(work / "receiver-events.jsonl")) == 12, "late receiver arrivals")
    write_json(work / "fixture-result.json", {"binarySha256": digest(binary), "receiver": authority,
               "original": original, "receivedMimeSha256": digest(work / "received.eml"),
               "phases": [before, refused, producer, cold, after], "registeredDesktop": "unexecuted",
               "ordinaryIssuer": "unexecuted", "reportOperations": "unexecuted"})


def check_observers():
    """Calibrate the Python observer with actual local TCP and an independent receiver without building the app."""
    import tempfile

    with tempfile.TemporaryDirectory(prefix="prior-application-observers-") as temp, \
            socket.socket(socket.AF_INET, socket.SOCK_STREAM) as closed:
        work = pathlib.Path(temp)
        closed.bind(("127.0.0.1", 0))
        runtime = str(pathlib.Path(sys.executable).resolve())
        with independent_receiver(work) as authority:
            positive = ("import concurrent.futures, socket, sys\n"
                        "def request():\n"
                        "    with socket.create_connection(('127.0.0.1', int(sys.argv[1])), 3) as connection:\n"
                        "        connection.sendall(b'GET /prior-application-calibration HTTP/1.0\\r\\nHost: localhost\\r\\n\\r\\n')\n"
                        "        assert connection.makefile('rb').read().endswith(b'{\"calibration\": true}')\n"
                        "with concurrent.futures.ThreadPoolExecutor(1) as pool: pool.submit(request).result()")
            refused = ("import socket, sys\ntry: socket.create_connection(('127.0.0.1', int(sys.argv[1])), 3)\n"
                       "except ConnectionRefusedError: pass\nelse: raise AssertionError('unexpected connection')")
            for label, script, port, arrivals in (("positive", positive, authority["port"], 1),
                                                   ("refused", refused, closed.getsockname()[1], 1)):
                traced = trace_process([runtime, "-I", "-c", script, str(port)], os.environ.copy(),
                                       work / f"{label}.log", work / f"{label}.json")
                require(traced["exitCode"] == 0 and len(traced["connections"]) == 1
                        and len(traced["internetSockets"]) == 1, "portable connection control failed")
                if label == "positive":
                    require(traced["connections"][0]["thread"] != traced["pid"], "native worker thread not observed")
                [arrival] = wait_for_arrivals(work / "receiver-events.jsonl", arrivals)
                require(arrival["receiverPid"] == authority["pid"] != traced["pid"] and arrival["path"] == CALIBRATION,
                        "portable receiver control failed")
    print("Independent receiver recorded one positive arrival and zero refused arrivals. OS observer recorded both attempts.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--binary", type=pathlib.Path, help="exact kareero_lib test executable")
    parser.add_argument("--work", type=pathlib.Path, help="fresh owner-private fixture directory")
    parser.add_argument("--check-observers", action="store_true", help="exercise only the independent observer controls")
    parser.add_argument("--receiver", type=pathlib.Path, help=argparse.SUPPRESS)
    args = parser.parse_args()
    os.umask(0o077)
    if args.receiver:
        serve_receiver(args.receiver)
    elif args.check_observers:
        check_observers()
    else:
        require(args.binary is not None and args.work is not None, "binary and work directory are required")
        run_fixture(args.binary.resolve(strict=True), args.work.resolve(strict=True))
