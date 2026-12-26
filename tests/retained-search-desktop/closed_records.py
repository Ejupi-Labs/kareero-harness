"""Exact native row projections expected from the fixed qualification page."""

from dataclasses import dataclass
from datetime import datetime, timezone
import hashlib
import json
import re
from uuid import UUID

from closed_schemas import GOALS, PROVIDER, SOURCES, VACANCIES
from closed_storage import (
    GOAL, JOURNAL, LEDGER, PROVIDER_DIR, RECORD_SIZE, RECOVERY, SOURCE, VACANCY,
    ProfileFailure, database, need, one, packed_identity,
)


_TITLE = "Synthetic search workshop"
_QUERY = "synthetic engineer"
_ROLE = ("native-original", "Synthetic role", "https://example.invalid/match")
_LEAD = ("native-unresolved", "Synthetic lead", "https://example.invalid/unresolved")
_HEADER = b'{"terms":"synthetic engineer","canton":null,"location":null,"internship_only":true}'
_URL = b"https://withpanta.com/api/v1/jobs?q=synthetic+engineer&limit=5&engagement=internship"
_STAMP = re.compile(r"(\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d)(?:\.(\d{1,9}))?Z", re.ASCII)


def _uuid(value, reason):
    need(type(value) is str and len(value) == 36, reason)
    selected = UUID(value)
    need(selected.version == 4 and str(selected) == value, reason)
    return selected


def _ns(value, reason):
    match = _STAMP.fullmatch(value) if type(value) is str else None
    need(match is not None, reason)
    instant = datetime.strptime(match[1], "%Y-%m-%dT%H:%M:%S").replace(tzinfo=timezone.utc)
    epoch = datetime(1970, 1, 1, tzinfo=timezone.utc)
    delta = instant - epoch
    need(delta.days >= 0, reason)
    return (delta.days * 86400 + delta.seconds) * 10**9 + int((match[2] or "").ljust(9, "0"))


def _int(value, reason):
    need(type(value) is int and 0 <= value < 2**63, reason)
    return value


def _clock(value):
    return value.to_bytes(8, "big")


def _hash(*parts):
    digest = hashlib.sha256()
    for part in parts:
        digest.update(part)
    return digest.digest()


def _fields(*parts):
    encoded = [part.encode("utf-8") for part in parts]
    return _hash(*(len(part).to_bytes(8, "big") + part for part in encoded)).hex()


def _json(raw, limit, reason):
    need(type(raw) in (str, bytes) and 0 < len(raw) <= limit, reason)

    def unique(pairs):
        obj = dict(pairs)
        need(len(pairs) == len(obj), reason)
        return obj

    def unexpected(_):
        raise ProfileFailure(reason)

    return json.loads(raw, object_pairs_hook=unique, parse_constant=unexpected)


def _same(actual, expected):
    # JSON's typed encoding distinguishes Boolean from integer values.
    return json.dumps(actual, sort_keys=True) == json.dumps(expected, sort_keys=True)


def goals(snapshot):
    with database(snapshot.files[(None, GOAL)], 0, 1, GOALS) as db:
        rows = db.execute("SELECT id,title,aim,created_at FROM goals ORDER BY created_at,id LIMIT 3").fetchall()
    need(len(rows) == 2, "wrong-goals")
    (old, title_a, aim_a, earlier), (new, title_b, aim_b, recent) = rows
    earlier_id, recent_id = _uuid(old, "wrong-goals"), _uuid(new, "wrong-goals")
    need(
        earlier_id != recent_id and title_a == title_b == _TITLE
        and (aim_a, aim_b) == ("Other workshop", "Search workshop")
        and _ns(earlier, "wrong-goals") < _ns(recent, "wrong-goals"),
        "wrong-goals",
    )
    return recent_id


@dataclass(frozen=True, repr=False)
class History:
    goal: UUID
    collection: UUID
    brief: UUID
    consent: UUID
    binding: bytes
    operation: bytes
    origin: bytes
    started: int
    observed: int
    received: int

    @property
    def read_id(self):
        return f"panta-retained-first:{self.collection}:{self.consent}"

    def binding_parts(self):
        return (
            self.binding, self.goal.bytes, self.collection.bytes, self.brief.bytes,
            self.consent.bytes, self.operation, self.origin, _clock(self.started),
        )


def _page(outcome):
    reason = "wrong-page"
    need(type(outcome) is bytes and 3 < len(outcome) <= 65536 and outcome[:3] == b"\1\1\1", reason)
    cursor = 3

    def take(limit):
        nonlocal cursor
        length = int.from_bytes(outcome[cursor:cursor + 2], "big")
        start = cursor + 2
        cursor = start + length
        need(0 < length <= limit and cursor <= len(outcome), reason)
        return _json(outcome[start:cursor], limit, reason)

    meta = take(8192)
    matched = take(24576)
    unresolved = take(24576)
    need(cursor == len(outcome) and type(meta) is dict, reason)
    received = _int(meta.get("received_ns"), reason)
    need(
        _same(meta, {
            "request_id": None, "snapshot_at": "2026-12-01T10:00:00Z", "received_ns": received,
            "interpreted_terms": ["synthetic", "engineer"], "echoed_query": _QUERY,
            "query_truncated": False, "loaded": 2, "excluded": 0, "unresolved": 1,
            "duplicates": 0, "next_offset": 18,
        })
        and _same(matched, _native_lead(_ROLE, "Internship"))
        and _same(unresolved, {"lead": _native_lead(_LEAD, None), "reasons": 8}),
        reason,
    )
    return received


def _native_lead(expected, employment):
    listing, title, url = expected
    return {
        "id": listing, "title": title, "job_url": {"Https": url}, "employer": None,
        "location": {"Swiss": "physical"}, "location_text": None, "matched_location": None,
        "advertised_employment_type": employment,
        "source": {
            "posting_id": None, "source_id": None, "source_name": None, "source_kind": None,
            "source_url": {"Https": url}, "apply_url": "Missing", "source_enabled": True, "active": None,
            "availability": "Unknown", "source_tier": None, "source_status": None,
            "refreshability": None, "freshness": None, "source_last_synced_at": None,
            "published_at": None, "last_seen_at": None, "observed_open_at": None, "verified_open_at": None,
        },
    }


def _saved_lead(expected, employment):
    listing, title, url = expected
    return {
        "listingId": listing, "title": title, "employer": None, "locationClass": "physical_ch",
        "locationText": None, "employmentType": employment, "jobUrl": url,
        "jobOpenKey": _fields("listing", listing, url), "activeInIndex": None, "matchedLocation": None,
        "countries": [],
        "sources": [{
            "postingId": None, "sourceId": None, "sourceName": None, "sourceKind": None,
            "sourceUrl": url, "openKey": _fields("posting", "", "", url), "linkStatus": "https",
            "availability": "unknown", "freshness": None, "observedOpenAt": None, "verifiedOpenAt": None,
            "lastSeenAt": None, "publishedAt": None, "active": None, "sourceEnabled": True,
        }],
    }


def history(snapshot, goal, phase, previous):
    reason = "wrong-history"
    ledger = snapshot.files[(PROVIDER_DIR, LEDGER)]
    journal = snapshot.files[(PROVIDER_DIR, JOURNAL)]
    need(len(journal.data) >= 28 and journal.data[:28] == bytes(28), "active-journal")
    physical = (*snapshot.ancestry, snapshot.parent, ledger.physical, journal.physical)
    binding = _hash(b"kareero-panta-protected-history-v3\0", *(packed_identity(item) for item in physical))
    with database(ledger, 0x4B504E54, 3, PROVIDER) as db:
        singleton, stored_binding, first_consent = one(db, "SELECT * FROM retention_store", reason)
        need(singleton == 1 and stored_binding == binding, reason)
        consent, brief, operation, started, state, retry, version = one(db, "SELECT * FROM attempts", reason)
        need(consent == first_consent and state == "finished" and retry == 0 and version == 3, reason)
        consent_id = _uuid(consent, reason)
        brief_id = _uuid(brief, reason)
        need(operation == _hash(_URL), reason)
        _int(started, reason)
        collection, selected, stored_brief, provider, header, created, removed = one(db, "SELECT * FROM retained_collections", reason)
        collection_id = _uuid(collection, reason)
        need(selected == str(goal) and stored_brief == brief and provider == "Panta" and created == started, reason)
        need(len({goal, consent_id, brief_id, collection_id}) == 4, reason)
        linked_collection, linked_consent, ordinal, origin = one(db, "SELECT * FROM collection_attempts", reason)
        need((linked_collection, linked_consent, ordinal) == (collection, consent, 1), reason)
        expected_origin = _hash(
            b"Panta retained start v1", collection_id.bytes, goal.bytes, brief_id.bytes, consent_id.bytes,
            _clock(started), _HEADER,
        )
        need(origin == expected_origin, reason)
        singleton, hold, last = one(db, "SELECT * FROM provider", reason)
        need(singleton == 1 and hold == 0 and _int(last, reason) >= started, reason)

        if phase == "kept":
            need(removed == 0 and header == _HEADER, reason)
            outcome_consent, version, observed, outcome, digest = one(db, "SELECT * FROM retained_outcomes", "wrong-page")
            need(outcome_consent == consent and version == 1 and observed == last, reason)
            received = _page(outcome)
            need(started <= received // 10**6 <= observed, reason)
            result = History(goal, collection_id, brief_id, consent_id, binding, operation, origin, started, observed, received)
            need(digest == _hash(
                b"Panta retained outcome v1", *result.binding_parts(), _clock(observed), b"\1\1", outcome,
            ), "wrong-page")
        else:
            need(removed == 1 and len(header) == 53 and header[:5] == b"\0KRF\1", reason)
            need(db.execute("SELECT 1 FROM retained_outcomes LIMIT 1").fetchone() is None, reason)
            removal = _uuid(str(UUID(bytes=header[5:21])), reason)
            need(removal not in (goal, collection_id, consent_id, brief_id), reason)
            marker = _hash(
                b"Panta retained removal v1", binding, goal.bytes, collection_id.bytes, brief_id.bytes,
                consent_id.bytes, b"\1", _clock(started), operation, origin, removal.bytes, b"\1",
            )
            need(header[21:] == marker, reason)
            result = History(goal, collection_id, brief_id, consent_id, binding, operation, origin, started, last, previous.received)
            need(result == previous, "history-changed")
        return result


def destinations(snapshot, retained):
    goal = str(retained.goal)
    received = retained.received
    vacancy_id = _fields(goal, "Panta", _ROLE[0])
    with database(snapshot.files[(None, VACANCY)], 0x4B565343, 1, VACANCIES) as db:
        saved_goal, provider, listing, key, checked, record = one(db, "SELECT * FROM vacancies", "wrong-vacancy")
        need((saved_goal, provider, listing, key, checked) == (goal, "Panta", _ROLE[0], vacancy_id, received), "wrong-vacancy")
        data = _json(record, 65536, "wrong-vacancy")
        need(type(data) is dict, "wrong-vacancy")
        observed = data.get("observedAt")
        checked_at = data.get("lastCheckedAt")
        need(_ns(observed, "wrong-vacancy") == _ns(checked_at, "wrong-vacancy") == received, "wrong-vacancy")
        need(_same(data, {
            "goalId": goal, "vacancyId": vacancy_id, "provider": "Panta",
            "lead": _saved_lead(_ROLE, "Internship"), "observedAt": observed, "lastCheckedAt": checked_at,
            "state": "observed", "lastCheckErrorCode": None, "previousObservation": None,
        }), "wrong-vacancy")

    with database(snapshot.files[(None, SOURCE)], 0x4B505352, 2, SOURCES) as db:
        row, saved_goal, operation, pair, state, record, digest = one(db, "SELECT * FROM pending_sources", "wrong-source")
        pending_id = _uuid(operation, "wrong-source")
        read = retained.read_id
        need(
            saved_goal == goal and type(state) is int and state == 0
            and row == _fields(goal, read, _LEAD[0], operation) and pair == _fields(goal, read, _LEAD[0]),
            "wrong-source",
        )
        data = _json(record, 65536, "wrong-source")
        need(type(record) is str and type(data) is dict, "wrong-source")
        need(digest == _hash(record.encode("utf-8")).hex(), "wrong-source")
        observed = data.get("observedAt")
        need(_ns(observed, "wrong-source") == received, "wrong-source")
        need(_same(data, {
            "id": row, "goalId": goal, "readId": read, "operationId": operation,
            "lead": _saved_lead(_LEAD, None), "reasons": ["engagement"], "observedAt": observed,
        }), "wrong-source")
    return vacancy_id, pending_id, row, pair


def recovery(snapshot, retained, phase, vacancy, source_operation, source_row, source_tuple):
    saved = source = None
    for (directory, name), file in snapshot.files.items():
        if directory != RECOVERY:
            continue
        reason = "wrong-reference"
        operation = _uuid(name, reason)
        data = file.data
        need(len(data) == RECORD_SIZE, reason)
        prefix = (
            b"KARROW\0\1" + packed_identity(snapshot.ancestry[-1]) + packed_identity(snapshot.recovery)
            + packed_identity(file.physical) + retained.goal.bytes + operation.bytes
        )
        need(
            data[:88] == prefix and data[249:] == _hash(data[:249])
            and operation not in (retained.goal, retained.collection, retained.brief, retained.consent),
            reason,
        )
        if data[88] == 1:
            need(saved is None and operation != source_operation and phase != "acknowledged", reason)
            need(data[89:249] == vacancy.encode("ascii") + bytes(96), reason)
            saved = name
        elif data[88] == 2:
            need(source is None and operation == source_operation, reason)
            need(data[89:249] == (
                source_row.encode("ascii") + source_tuple.encode("ascii")
                + retained.collection.bytes + retained.consent.bytes
            ), reason)
            source = name
        else:
            raise ProfileFailure(reason)
    need(source is not None and (saved is None) == (phase == "acknowledged"), "wrong-reference")
    return saved, source
