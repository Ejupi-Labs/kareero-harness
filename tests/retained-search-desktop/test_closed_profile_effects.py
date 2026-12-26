"""Real SQLite and native-format records for the cold observation controls."""

from contextlib import closing
import json
from pathlib import Path
import sqlite3
import tempfile
import unittest
from uuid import uuid4

from closed_profile import ProfileFailure, read_cut
from closed_records import (
    History, _HEADER, _LEAD, _ROLE, _URL, _clock, _fields, _hash, _native_lead, _saved_lead,
)
from closed_schemas import GOALS, PROVIDER, SOURCES, VACANCIES
from closed_storage import GOAL, JOURNAL, LEDGER, PROVIDER_DIR, RECOVERY, SOURCE, VACANCY, identity, packed_identity


def _json(value):
    return json.dumps(value, separators=(",", ":"), ensure_ascii=False)


def _schema(path, definitions, application, version):
    with closing(sqlite3.connect(path)) as db:
        for kind, _, _, statement in sorted(definitions, reverse=True):
            if statement is not None:
                db.execute(statement)
        db.execute(f"PRAGMA application_id={application}")
        db.execute(f"PRAGMA user_version={version}")
        db.commit()
    path.chmod(0o600)


def _write(path, statement, params=()):
    with closing(sqlite3.connect(path)) as db:
        if path.name == LEDGER:
            db.execute("PRAGMA journal_mode=PERSIST")
        db.execute(statement, params)
        db.commit()


class Journey:
    def __init__(self, root, origin):
        self.root = root
        self.origin = origin
        self.earlier = uuid4()
        self.goal = uuid4()
        self.saved_op = uuid4()
        self.source_op = uuid4()
        _schema(root / GOAL, GOALS, 0, 1)
        for goal, aim, stamp in (
            (self.earlier, "Other workshop", "2026-12-01T10:00:00Z"),
            (self.goal, "Search workshop", "2026-12-01T10:00:01Z"),
        ):
            _write(root / GOAL, "INSERT INTO goals VALUES (?, ?, ?, ?)", (
                str(goal), "Synthetic search workshop", aim, stamp,
            ))

    def publish_page(self):
        root = self.root
        provider = root / PROVIDER_DIR
        provider.mkdir(mode=0o700)
        refs = root / RECOVERY
        refs.mkdir(mode=0o700)
        ledger_key = provider / LEDGER
        journal_key = provider / JOURNAL
        _schema(ledger_key, PROVIDER, 0x4B504E54, 3)
        journal_key.write_bytes(bytes(28) + b"old inactive material")
        journal_key.chmod(0o600)
        physical = [*reversed(root.parents), root, provider, ledger_key, journal_key]
        binding = _hash(b"kareero-panta-protected-history-v3\0", *(
            packed_identity(identity(path.stat())) for path in physical
        ))
        collection, brief, consent = uuid4(), uuid4(), uuid4()
        start = 1_796_119_300_100
        observed = start + 5
        received = (start + 3) * 10**6
        origin = _hash(
            b"Panta retained start v1", collection.bytes, self.goal.bytes, brief.bytes, consent.bytes,
            _clock(start), _HEADER,
        )
        self.history = History(
            self.goal, collection, brief, consent, binding, _hash(_URL), origin, start, observed, received,
        )
        h = self.history
        outcome = bytearray(b"\1\1\1")
        for value in (
            {"request_id": None, "snapshot_at": "2026-12-01T10:00:00Z", "received_ns": received,
             "interpreted_terms": ["synthetic", "engineer"], "echoed_query": "synthetic engineer",
             "query_truncated": False, "loaded": 2, "excluded": 0, "unresolved": 1,
             "duplicates": 0, "next_offset": 18},
            _native_lead(_ROLE, "Internship"),
            {"lead": _native_lead(_LEAD, None), "reasons": 8},
        ):
            part = _json(value).encode("utf-8")
            outcome.extend(len(part).to_bytes(2, "big") + part)
        outcome = bytes(outcome)
        digest = _hash(
            b"Panta retained outcome v1", *h.binding_parts(), _clock(observed), b"\1\1", outcome,
        )
        with closing(sqlite3.connect(ledger_key)) as db:
            db.execute("PRAGMA journal_mode=PERSIST")
            db.execute("INSERT INTO provider VALUES (1,0,?)", (observed,))
            db.execute("INSERT INTO attempts VALUES (?,?,?,?,'finished',0,3)", (
                str(consent), str(brief), h.operation, start,
            ))
            db.execute("INSERT INTO retention_store VALUES (1,?,?)", (binding, str(consent)))
            db.execute("INSERT INTO retained_collections VALUES (?,?,?,'Panta',?,?,0)", (
                str(collection), str(h.goal), str(brief), _HEADER, start,
            ))
            db.execute("INSERT INTO collection_attempts VALUES (?,?,1,?)", (str(collection), str(consent), origin))
            db.execute("INSERT INTO retained_outcomes VALUES (?,1,?,?,?)", (str(consent), observed, outcome, digest))
            db.commit()
        self._create_destinations(received)
        self._reference(self.saved_op, b"\1" + self.vacancy.encode() + bytes(96))
        self._reference(self.source_op, b"\2" + self.source.encode() + self.pair.encode() + collection.bytes + consent.bytes)

    def _create_destinations(self, received):
        from datetime import datetime, timezone

        second = datetime.fromtimestamp(received // 10**9, timezone.utc).strftime("%Y-%m-%dT%H:%M:%S")
        stamp = f"{second}.{received % 10**9:09d}Z"
        root = self.root
        h = self.history
        goal = str(h.goal)
        self.vacancy = _fields(goal, "Panta", _ROLE[0])
        self.source = _fields(goal, h.read_id, _LEAD[0], str(self.source_op))
        self.pair = _fields(goal, h.read_id, _LEAD[0])
        record = _json({
            "goalId": goal, "vacancyId": self.vacancy, "provider": "Panta", "lead": _saved_lead(_ROLE, "Internship"),
            "observedAt": stamp, "lastCheckedAt": stamp, "state": "observed", "lastCheckErrorCode": None,
            "previousObservation": None,
        })
        _schema(root / VACANCY, VACANCIES, 0x4B565343, 1)
        _write(root / VACANCY, "INSERT INTO vacancies VALUES (?,'Panta',?,?,?,?)", (
            goal, _ROLE[0], self.vacancy, received, record,
        ))
        payload = _json({
            "id": self.source, "goalId": goal, "readId": h.read_id, "operationId": str(self.source_op),
            "lead": _saved_lead(_LEAD, None), "reasons": ["engagement"], "observedAt": stamp,
        })
        _schema(root / SOURCE, SOURCES, 0x4B505352, 2)
        _write(root / SOURCE, "INSERT INTO pending_sources VALUES (?,?,?,?,0,?,?)", (
            self.source, goal, str(self.source_op), self.pair, payload, _hash(payload.encode()).hex(),
        ))

    def _reference(self, operation, kind):
        directory = self.root / RECOVERY
        record = directory / str(operation)
        record.touch(mode=0o600)
        metadata = b"".join(packed_identity(identity(path.stat())) for path in (self.root, directory, record))
        body = b"KARROW\0\1" + metadata + self.goal.bytes + operation.bytes + kind
        record.write_bytes(body + _hash(body))

    def forget(self):
        h = self.history
        removal = uuid4()
        marker = _hash(
            b"Panta retained removal v1", h.binding, h.goal.bytes, h.collection.bytes, h.brief.bytes,
            h.consent.bytes, b"\1", _clock(h.started), h.operation, h.origin, removal.bytes, b"\1",
        )
        with closing(sqlite3.connect(self.root / PROVIDER_DIR / LEDGER)) as db:
            db.execute("PRAGMA journal_mode=PERSIST")
            db.execute("DELETE FROM retained_outcomes")
            db.execute("UPDATE retained_collections SET removed=1, header=?", (b"\0KRF\1" + removal.bytes + marker,))
            db.commit()


class FourClosedCuts(unittest.TestCase):
    def journey(self, origin="opportunities"):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        return Journey(Path(work.name), origin)

    def test_exact_effects_and_only_the_saved_reference_is_acknowledged(self):
        for origin in ("opportunities", "agent"):
            journey = self.journey(origin)
            root = journey.root
            preview = read_cut(root, "preview", origin)
            journey.publish_page()
            runtime = root / "hsts-storage.sqlite"
            runtime.touch(mode=0o600)
            runtime.write_bytes(b"first runtime state")
            kept = read_cut(root, "kept", origin, preview)
            self.assertEqual((kept.saved_operation, kept.source_operation), (str(journey.saved_op), str(journey.source_op)))
            journey.forget()
            runtime.write_bytes(b"later runtime state")
            forgotten = read_cut(root, "forgotten", origin, kept)
            (root / RECOVERY / forgotten.saved_operation).unlink()
            runtime.unlink()
            acknowledged = read_cut(root, "acknowledged", origin, forgotten)
            self.assertEqual((acknowledged.saved_operation, acknowledged.source_operation), (None, kept.source_operation))

    def test_crossed_foreign_effects_and_an_extra_charge_are_refused(self):
        for defect in ("vacancy", "source", "extra-charge", "bad-page", "crossed-reference"):
            with self.subTest(defect=defect):
                journey = self.journey()
                root = journey.root
                preview = read_cut(root, "preview", journey.origin)
                journey.publish_page()
                if defect == "vacancy":
                    _write(root / VACANCY, "UPDATE vacancies SET goal_id=?", (str(journey.earlier),))
                elif defect == "source":
                    _write(root / SOURCE, "UPDATE pending_sources SET operation_id=?", (str(uuid4()),))
                elif defect == "extra-charge":
                    _write(root / PROVIDER_DIR / LEDGER, "INSERT INTO attempts VALUES (?,?,?,?,'finished',0,3)", (
                        str(uuid4()), str(uuid4()), journey.history.operation, journey.history.started,
                    ))
                elif defect == "bad-page":
                    _write(root / PROVIDER_DIR / LEDGER, "UPDATE retained_outcomes SET digest=?", (bytes(32),))
                else:
                    source_file = root / RECOVERY / str(journey.source_op)
                    (root / RECOVERY / str(journey.saved_op)).write_bytes(source_file.read_bytes())
                with self.assertRaises(ProfileFailure):
                    read_cut(root, "kept", journey.origin, preview)

    def test_forget_must_not_change_original_destinations_or_retire_the_other_reference(self):
        journey = self.journey()
        root = journey.root
        preview = read_cut(root, "preview", journey.origin)
        journey.publish_page()
        kept = read_cut(root, "kept", journey.origin, preview)
        journey.forget()
        vacancy = root / VACANCY
        original = vacancy.read_bytes()
        _write(vacancy, "UPDATE vacancies SET checked_ns=checked_ns+1")
        with self.assertRaises(ProfileFailure):
            read_cut(root, "forgotten", journey.origin, kept)
        vacancy.write_bytes(original)
        forgotten = read_cut(root, "forgotten", journey.origin, kept)
        (root / RECOVERY / str(journey.source_op)).unlink()
        with self.assertRaises(ProfileFailure):
            read_cut(root, "acknowledged", journey.origin, forgotten)
