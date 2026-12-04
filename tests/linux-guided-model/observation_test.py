"""Verify the synthetic oracle and request boundary without a model."""

from contextlib import closing
from http.client import HTTPConnection
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import hashlib
from pathlib import Path
import sqlite3
import tempfile
from threading import Thread
import unittest
from unittest.mock import patch

import evidence as ev
import run


LISTING = ("receipt", "operation", "a" * 64)
GOAL = "84ac8ab7-944a-4f4e-860f-d33b5ec9f4b4"
CONNECTION = "5a2c01ec-beb4-4a05-9496-73aab08980a4"
GENERATION = "483c7f52-5e27-4b6c-802d-38f498d7d0de"
REPLY = f"1 | {ev.TITLE} | {ev.PROVIDER} | {ev.OBSERVED}"


def result():
    return {
        "kind": "search_saved_vacancies", "terms": ev.TERMS, "matchCount": 1, "matchesMayBeLimited": False,
        "vacancies": [{"id": "browser:" + ":".join(LISTING), "title": ev.TITLE,
                       "employer": None, "provider": ev.PROVIDER, "observedAt": ev.OBSERVED}],
    }


def request(native=None, *, extra=False):
    context = {"originalRequest": ev.INSTRUCTION, "results": [native if native is not None else result()]}
    if extra:
        context["profileFact"] = ev.FACT
    return ev.canonical({
        "model": ev.ALIAS, "stream": False, "max_tokens": 1024,
        "response_format": ev.REPLY_FORMAT,
        "messages": [{"role": "system", "content": ev.PROVIDER_SYSTEM},
                     {"role": "user", "content": ev.canonical({"instruction": ev.SEARCH_SYSTEM, "context": context}).decode()}],
    })


def response(reply=REPLY):
    return ev.canonical({"choices": [{"finish_reason": "stop",
                        "message": {"content": ev.canonical({"reply": reply}).decode()}}]})


def write_state(profile, native, *, status="running", reply=None):
    entries = [{"kind": "tool_result", "result": native}]
    if reply is not None:
        entries.append({"kind": "reply", "text": reply})
    state = {"goalId": GOAL, "applications": [], "turns": [{
        "goalId": GOAL, "contextScope": {"includeSelectedVacancy": False, "includeSessionNote": False},
        "instruction": ev.INSTRUCTION, "savedVacancySearch": {"terms": ev.TERMS},
        "finishWithoutTools": True, "modelCalls": 1, "toolCalls": 1,
        "modelId": CONNECTION, "modelBinding": GENERATION,
        "status": status, "entries": entries,
    }]}
    with closing(sqlite3.connect(profile / "goal-agent.sqlite3")) as db, db:
        db.execute("CREATE TABLE IF NOT EXISTS sessions(goal_id, revision, state)")
        db.execute("CREATE TABLE IF NOT EXISTS delivery_claims(delivery_key)")
        db.execute("DELETE FROM sessions")
        db.execute("INSERT INTO sessions VALUES (?, ?, ?)", (GOAL, 4, ev.canonical(state)))
    with closing(sqlite3.connect(profile / "provider-connections.sqlite3")) as db, db:
        db.execute("CREATE TABLE IF NOT EXISTS provider_connections(id, generation, active, config)")
        db.execute("CREATE TABLE IF NOT EXISTS gmail_connections(id)")
        db.execute("DELETE FROM provider_connections")
        db.execute("INSERT INTO provider_connections VALUES (?, ?, 1, ?)", (CONNECTION, GENERATION, ev.canonical({
            "id": CONNECTION, "generation": GENERATION,
            "route": {"kind": "local_server", "port": ev.PORT, "model": ev.ALIAS},
        })))


class EvidenceTest(unittest.TestCase):
    def test_only_exact_four_fields_are_useful(self):
        for count in ("1", "1 match", "1 Vacancy"):
            self.assertTrue(ev.matches_reply(REPLY.replace("1 |", count + " |", 1)))
        for reply in (REPLY.replace(ev.TITLE, ev.TERMS), REPLY.replace("1 |", "2 |", 1),
                      REPLY.replace(ev.PROVIDER, "Odoo recruitment"), REPLY.replace(ev.OBSERVED, "2026-12-01"),
                      REPLY + " | extra"):
            self.assertFalse(ev.matches_reply(reply))

    def test_request_must_preserve_exact_result_and_exclude_optional_context(self):
        self.assertEqual(ev.request_result(request(), LISTING), ev.digest(result()))
        for key, invalid in (("id", "other"), ("title", ev.TERMS),
                             ("provider", "Other"), ("observedAt", "2026-12-01"),
                             ("employer", "Another employer"), ("extra", True)):
            native = result()
            native["vacancies"][0][key] = invalid
            with self.assertRaises(AssertionError):
                ev.request_result(request(native), LISTING)
        with self.assertRaises(AssertionError):
            ev.request_result(request(extra=True), LISTING)
        with self.assertRaises(AssertionError):
            ev.request_result(request({**result(), "supplement": "extra"}), LISTING)
        native = result()
        del native["vacancies"][0]["employer"]
        with self.assertRaises(AssertionError):
            ev.request_result(request(native), LISTING)

    def test_request_refuses_extra_messages_and_drifted_system_schema_or_budget(self):
        edited = ev.json_bytes(request())
        edited["messages"].insert(1, {"role": "assistant", "content": ev.FACT})
        with self.assertRaises((AssertionError, ValueError)):
            ev.request_result(ev.canonical(edited), LISTING)
        edited = ev.json_bytes(request())
        edited["messages"][0]["content"] = "Different system instruction"
        with self.assertRaises(AssertionError):
            ev.request_result(ev.canonical(edited), LISTING)
        edited = ev.json_bytes(request())
        user = ev.json_bytes(edited["messages"][1]["content"])
        user["instruction"] = ev.PROVIDER_SYSTEM
        edited["messages"][1]["content"] = ev.canonical(user).decode()
        with self.assertRaises(AssertionError):
            ev.request_result(ev.canonical(edited), LISTING)
        edited = ev.json_bytes(request())
        for field, value in (("max_tokens", 4096), ("stream", True), ("temperature", 1.0)):
            with self.assertRaises(AssertionError):
                ev.request_result(ev.canonical({**edited, field: value}), LISTING)
        edited["response_format"]["json_schema"]["schema"]["properties"]["reply"]["maxLength"] = 1024
        with self.assertRaises(AssertionError):
            ev.request_result(ev.canonical(edited), LISTING)

    def test_backing_ledger_must_be_running_and_identical(self):
        with tempfile.TemporaryDirectory() as tmp:
            profile = Path(tmp)
            extra = {**result(), "supplement": "extra"}
            for status, saved, sent in (("complete", result(), result()), ("running", extra, extra),
                                        ("running", extra, result())):
                observed = run.Observation(profile, GOAL, LISTING)
                write_state(profile, saved, status=status)
                self.assertTrue(observed.enter_post())
                with self.assertRaises(AssertionError):
                    observed.admit(request(sent))
                self.assertIsNone(observed.request)
            write_state(profile, result())
            observed = run.Observation(profile, GOAL, LISTING)
            self.assertTrue(observed.enter_post())
            observed.admit(request())
            self.assertEqual(observed.request, hashlib.sha256(request()).hexdigest())
            self.assertEqual(observed.result, ev.digest(result()))
            self.assertFalse(observed.enter_post())
            with closing(sqlite3.connect(profile / "provider-connections.sqlite3")) as db, db:
                db.execute("UPDATE provider_connections SET active=0")
            with self.assertRaises(AssertionError):
                run.Observation(profile, GOAL, LISTING).admit(request())

    def test_relay_forwards_only_one_verified_request_and_keeps_raw_reply(self):
        raw_requests = []
        raw_reply = response()

        class Backend(BaseHTTPRequestHandler):
            def log_message(self, _format, *_args):
                pass

            def do_POST(self):
                raw_requests.append((self.path, self.rfile.read(int(self.headers["Content-Length"]))))
                self.send_response(200)
                self.send_header("Content-Length", str(len(raw_reply)))
                self.end_headers()
                self.wfile.write(raw_reply)

        with tempfile.TemporaryDirectory() as tmp, ThreadingHTTPServer(("127.0.0.1", 0), Backend) as server:
            profile = Path(tmp)
            write_state(profile, result())
            backend = Thread(target=server.serve_forever)
            backend.start()
            port = server.server_port
            # The real relay observes an isolated ephemeral synthetic backend in this seam.
            with patch.object(run, "BACKEND_PORT", port), patch.object(run, "listeners", return_value={
                            f"127.0.0.1:{port}", f"127.0.0.1:{ev.PORT}"}):
                try:
                    def send(paths, observed):
                        got = []
                        with run.relay(observed):
                            for path in paths:
                                with closing(HTTPConnection("127.0.0.1", ev.PORT, timeout=4)) as conn:
                                    conn.request("POST", path, body=request(),
                                                 headers={"Content-Type": "application/json"})
                                    reply = conn.getresponse()
                                    got.append((reply.status, reply.read()))
                        return got

                    refused = run.Observation(profile, GOAL, LISTING)
                    results = send(["/wrong", run.POST_PATH], refused)
                    self.assertEqual([status for status, _ in results], [502, 502])
                    self.assertEqual(refused.attempts, 2)
                    self.assertEqual(refused.forwarded, 0)
                    self.assertIsNone(refused.request)
                    self.assertEqual(raw_requests, [])

                    observed = run.Observation(profile, GOAL, LISTING)
                    got = send([run.POST_PATH, run.POST_PATH], observed)
                    self.assertEqual(got[0], (200, raw_reply))
                    self.assertEqual(got[1][0], 502)
                    self.assertEqual(observed.attempts, 2)
                    self.assertEqual(observed.forwarded, 1)
                    self.assertEqual(raw_requests, [(run.POST_PATH, request())])
                    self.assertEqual(observed.reply, REPLY)
                finally:
                    server.shutdown()
                    backend.join(timeout=3)


if __name__ == "__main__":
    unittest.main()
