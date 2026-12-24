"""Read authenticated cold local records and compare the exported Word pair."""

from contextlib import closing, contextmanager
from dataclasses import dataclass
from datetime import datetime
import io
import json
import os
from pathlib import Path
import re
import sqlite3
import stat
import tempfile
from uuid import RFC_4122, UUID
import xml.etree.ElementTree as ET
import zipfile

from installed_first_fact import NAME, CONTACT, expected_documents
from installed_packet_check import (ADDRESS, CONTRIBUTION, EMPLOYER, EXCERPT, GOAL,
                                    MOTIVATION, SOURCE, TITLE, CheckFailure, require, sha)


MAX_STORE = 32 * 1024 * 1024
MAX_WORD = 4 * 1024 * 1024
SIDECARS = ("-journal", "-wal", "-shm")
WORD = "http://schemas.openxmlformats.org/wordprocessingml/2006/main"
RELATIONSHIPS = "http://schemas.openxmlformats.org/package/2006/relationships"
RELATIONSHIP_TYPES = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
CONTENT_TYPES = "http://schemas.openxmlformats.org/package/2006/content-types"
MEMBERS = {"[Content_Types].xml", "_rels/.rels", "word/styles.xml", "word/_rels/document.xml.rels", "word/document.xml"}
STYLES = {"Title": "title", "Heading1": "heading", "Normal": "body"}
EFFECT_STORES = ("application-actions.sqlite3", "application-followup.sqlite3", "prior-application-reports.sqlite3",
                 "campaigns.sqlite3", "campaign-document-packets.sqlite3", "campaign-reviewed-materials.sqlite3",
                 "browser-listings.sqlite3", "career-documents.sqlite3", "provider-connections.sqlite3",
                 "provider-connection-action-marker.sqlite3", "provider-connection-action-lock.sqlite3")


@dataclass(frozen=True, repr=False)
class PacketSnapshot:
    digest: str
    records: tuple
    assessment_time: str
    packet_time: str
    cv: tuple
    letter: tuple
    goal_id: str
    listing_id: str
    vacancy_id: str
    entered_at: str


def _encoded(value):
    return json.dumps(value, ensure_ascii=False, separators=(",", ":"), allow_nan=False).encode()


def _decoded(value):
    def fields(pairs):
        result = {}
        for key, item in pairs:
            require(key not in result, "native-state")
            result[key] = item
        return result

    def invalid(_value):
        raise CheckFailure("native-state")

    require(isinstance(value, str) and len(value) <= 1024 * 1024, "native-state")
    result = json.loads(value, object_pairs_hook=fields, parse_constant=invalid)
    require(isinstance(result, dict), "native-state")
    return result


def _id(value):
    require(isinstance(value, str), "native-state")
    identifier = UUID(value)
    require(str(identifier) == value and identifier.version == 4 and identifier.variant == RFC_4122,
            "native-state")
    return value


def _time(value):
    require(isinstance(value, str) and re.fullmatch(r"\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d{1,9})?Z", value),
            "native-state")
    datetime.fromisoformat(value[:-1] + "+00:00")
    return value


def _directory(path, reason):
    meta = path.lstat()
    require(stat.S_ISDIR(meta.st_mode) and meta.st_uid == os.geteuid() and meta.st_mode & 0o022 == 0, reason)


def _read_file(path, limit, reason):
    """Read a bounded private regular object, rejecting substitutions and links."""
    before = path.lstat()
    require(stat.S_ISREG(before.st_mode) and before.st_nlink == 1 and before.st_uid == os.geteuid()
            and before.st_mode & 0o077 == 0 and before.st_size <= limit, reason)

    def identity(meta):
        return (meta.st_dev, meta.st_ino, meta.st_mode, meta.st_uid, meta.st_nlink, meta.st_size,
                meta.st_mtime_ns, meta.st_ctime_ns)

    descriptor = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    with os.fdopen(descriptor, "rb") as handle:
        require(identity(os.fstat(handle.fileno())) == identity(before), reason)
        data = handle.read(limit + 1)
        require(len(data) == before.st_size and identity(os.fstat(handle.fileno())) == identity(before), reason)
    require(identity(path.lstat()) == identity(before), reason)
    return data, (path.name, before.st_dev, before.st_ino, stat.S_IMODE(before.st_mode), before.st_size, sha(data))


def _database_files(path, reason):
    files = [_read_file(path, MAX_STORE, reason)]
    for suffix in SIDECARS:
        sidecar = path.with_name(path.name + suffix)
        if os.path.lexists(sidecar):
            # The five native stores use rollback journal mode. A WAL or shared
            # memory file cannot be part of this cold acceptance case.
            require(suffix == "-journal", reason)
            files.append(_read_file(sidecar, MAX_STORE, reason))
    return files


@contextmanager
def _copied_database(path, reason):
    """A closed-store read uses a private copy and never runs SQLite on the originals."""
    files = _database_files(path, reason)
    with tempfile.TemporaryDirectory() as temporary:
        copy = Path(temporary)
        for data, record in files:
            target = copy / record[0]
            target.write_bytes(data)
            target.chmod(0o600)
        with closing(sqlite3.connect((copy / path.name).as_uri() + "?mode=ro", uri=True)) as db:
            db.execute("PRAGMA query_only=ON")
            db.execute("PRAGMA trusted_schema=OFF")
            require(db.execute("PRAGMA journal_mode").fetchall() == [("delete",)], reason)
            require(db.execute("PRAGMA quick_check(1)").fetchall() == [("ok",)], reason)
            yield db, tuple(record for _, record in files)


def _one(db, query, reason="native-state"):
    rows = db.execute(query).fetchmany(2)
    require(len(rows) == 1, reason)
    return rows[0]


def _empty(db, table, reason="native-state"):
    require(db.execute(f"SELECT count(*) FROM {table}").fetchone() == (0,), reason)


def _tables(db):
    return {row[0] for row in db.execute("SELECT name FROM sqlite_schema WHERE type='table'")}


def _header(db, application, version, tables, reason="native-state"):
    require(db.execute("PRAGMA application_id").fetchone() == (application,)
            and db.execute("PRAGMA user_version").fetchone() == (version,)
            and _tables(db) == set(tables), reason)


def _record_snapshot(workspace, *, first_fact=False):
    _directory(workspace, "native-state")
    records = []
    with _copied_database(workspace / "goals.sqlite3", "native-state") as (db, evidence):
        _header(db, 0, 1, ("goals",))
        goal_id, title, aim, created_at = _one(db, "SELECT id,title,aim,created_at FROM goals")
        _id(goal_id)
        _time(created_at)
        require(title == GOAL and aim is None, "native-state")
        records.extend(evidence)

    with _copied_database(workspace / "career-profile.sqlite3", "native-state") as (db, evidence):
        _header(db, 0, 1, ("profile_facts", "profile_receipts"))
        fact_id, kind, contribution, source, fact_revision, confirmed_at = _one(db,
            "SELECT id,kind,contribution,source,revision,confirmed_at FROM profile_facts")
        receipt, recorded_fact, base_revision, result_revision, recorded_at, payload_digest = _one(db,
            "SELECT request_id,fact_id,base_revision,result_revision,confirmed_at,payload_digest FROM profile_receipts")
        _id(fact_id)
        _id(fact_revision)
        _time(confirmed_at)
        require(kind in (("project",) if first_fact else ("project", "employment"))
                and contribution == CONTRIBUTION and source == SOURCE
                and receipt == fact_id == recorded_fact == result_revision == fact_revision and base_revision is None
                and recorded_at == confirmed_at, "native-state")
        payload = b"kareero-profile-fact-v1\0" + b"".join(len(field.encode()).to_bytes(8, "big") + field.encode()
                                                          for field in (kind, contribution, source))
        require(payload_digest == bytes.fromhex(sha(payload)), "native-state")
        records.extend(evidence)
    fact = {"id": fact_id, "kind": kind, "contribution": CONTRIBUTION, "source": SOURCE,
            "revision": fact_revision, "confirmedAt": confirmed_at}

    with _copied_database(workspace / "manual-listings.sqlite3", "native-state") as (db, evidence):
        _header(db, 0x4B4D4C53, 1, ("manual_listings",))
        sequence, listing_id, title, address, employer, excerpt, entered_at, linked_goal = _one(db,
            "SELECT sequence,listing_id,title,url,employer,excerpt,entered_at,goal_id FROM manual_listings")
        _id(listing_id)
        _time(entered_at)
        require(sequence == 1 and linked_goal == goal_id and (title, address, employer, excerpt) == (TITLE, ADDRESS, EMPLOYER, EXCERPT),
                "native-state")
        records.extend(evidence)
    vacancy = "manual:" + listing_id
    manual = {"listingId": listing_id, "title": TITLE, "url": ADDRESS, "employer": EMPLOYER,
              "excerpt": EXCERPT, "enteredAt": entered_at, "goalId": goal_id}
    source = {"goalId": goal_id, "goalTitle": GOAL, "vacancyId": vacancy, "listingId": listing_id, "listingTitle": TITLE,
              "provider": "Manual", "postingIndex": None, "source": None, "observedAt": entered_at, "lastCheckedAt": None,
              "referenceState": "entered", "advertisedType": None, "manualObservation": manual}
    selection = {"goalId": goal_id, "vacancyId": vacancy, "postingIndex": None, "revision": sha(_encoded(source))}

    with _copied_database(workspace / "goal-vacancies.sqlite3", "native-state") as (db, evidence):
        _header(db, 0x4B565343, 3, ("vacancies", "vacancy_assessments", "browser_assessments"))
        _empty(db, "vacancies")
        _empty(db, "vacancy_assessments")
        operation, assessed_goal, assessed_vacancy, assessment_json = _one(db,
            "SELECT operation_id,goal_id,vacancy_id,record FROM browser_assessments")
        _id(operation)
        require(assessed_goal == goal_id and assessed_vacancy == vacancy, "native-state")
        assessment = _decoded(assessment_json)
        assessment_time = _time(assessment["savedAt"])
        interpreted_at = _time(assessment["request"]["interpretedAt"])
        criteria = {"placement": {"wanted": "internship", "evidence": {"kind": "quote", "quote": EXCERPT,
                                                                         "value": "internship"}}, "pay": None, "office": None}
        finding = {"criterion": "Placement type", "expected": "internship", "observed": "internship",
                   "origin": "Your confirmed interpretation. The quoted text appears in the manually entered excerpt.",
                   "quote": EXCERPT, "outcome": "match", "reason": "Your interpretation matches the requested placement type.",
                   "followUp": None}
        require(assessment == {"request": {"operationId": operation, "draft": {"selection": selection, "criteria": criteria},
                                            "interpretedAt": interpreted_at},
                               "preview": {"source": source, "findings": [finding], "interpretedAt": interpreted_at},
                               "savedAt": assessment_time}, "native-state")
        records.extend(evidence)

    cv = (("title", "Curriculum vitae"), ("heading", TITLE),
          ("heading", "Project" if kind == "project" else "Employment"), ("body", CONTRIBUTION))
    letter = (("title", "Application for " + TITLE), ("body", "Dear hiring team,"), ("body", MOTIVATION),
              ("body", CONTRIBUTION), ("body", "Thank you for considering my application."))
    if first_fact:
        cv, letter = expected_documents(TITLE, CONTRIBUTION, MOTIVATION)
    documents = {"cv": [{"style": style, "text": text} for style, text in cv],
                 "letter": [{"style": style, "text": text} for style, text in letter]}
    with _copied_database(workspace / "application-packets.sqlite3", "native-state") as (db, evidence):
        _header(db, 0x4B504B54, 1, ("packet_versions",))
        packet_id, packet_goal, packet_vacancy, version, packet_json = _one(db,
            "SELECT operation,goal,vacancy,version,record FROM packet_versions")
        _id(packet_id)
        require(packet_goal == goal_id and packet_vacancy == vacancy and version == 1, "native-state")
        packet = _decoded(packet_json)
        packet_time = _time(packet["savedAt"])
        reviewed_at = _time(packet["reviewed"]["reviewedAt"])
        if first_fact:
            def order(value):
                return value[:19], value[19:-1].removeprefix(".").ljust(9, "0")
            require(order(assessment_time) <= order(confirmed_at) <= order(reviewed_at) <= order(packet_time), "native-state")
        draft = {"selection": selection, "baseVersion": 0, "name": NAME if first_fact else "",
                 "contact": CONTACT if first_fact else "", "narrative": MOTIVATION,
                 "narrativeApproved": True, "facts": [{"id": fact_id, "revision": fact_revision, "cv": CONTRIBUTION,
                 "letter": CONTRIBUTION, "wordingApproved": False}]}
        reviewed = {"draft": draft, "source": source, "facts": [fact], "reviewedAt": reviewed_at, "documents": documents}
        digest = sha(_encoded(reviewed))
        require(packet == {"operation": {"goalId": goal_id, "vacancyId": vacancy, "operationId": packet_id, "digest": digest},
                           "version": 1, "savedAt": packet_time, "reviewed": reviewed}, "native-state")
        records.extend(evidence)

    records = tuple(records)
    return PacketSnapshot(sha(_encoded((records, selection["revision"], operation, digest))), records, assessment_time,
                          packet_time, cv, letter, goal_id, listing_id, vacancy, entered_at)


def _absent_database(workspace, name):
    for suffix in ("", *SIDECARS):
        require(not os.path.lexists(workspace / (name + suffix)), "delegated-effect")


def _no_effects(workspace, original, after_search):
    for name in EFFECT_STORES:
        _absent_database(workspace, name)
    for name in ("swiss-listing-access", "application-history-recovery"):
        require(not os.path.lexists(workspace / name), "delegated-effect")
    require(not any(item.name.startswith("goal-agent-turn-") for item in workspace.iterdir()), "delegated-effect")

    agent = workspace / "goal-agent.sqlite3"
    if not os.path.lexists(agent):
        _absent_database(workspace, agent.name)
        require(not after_search, "delegated-effect")
        return
    with _copied_database(agent, "delegated-effect") as (db, _):
        require(db.execute("PRAGMA application_id").fetchone() == (0x4B474153,)
                and db.execute("PRAGMA user_version").fetchone()[0] in (1, 2, 3), "delegated-effect")
        core = {"sessions", "requests", "delivery_claims"}
        optional = {"submission_sources", "history_reviews", "history_requests", "history_rows", "gmail_mandates",
                    "gmail_mandate_requests", "gmail_mandate_attempts"}
        tables = _tables(db)
        require(core <= tables <= core | optional, "delegated-effect")
        for table in sorted(tables - {"sessions", "requests"}):
            _empty(db, table, "delegated-effect")
        if not after_search:
            _empty(db, "sessions", "delegated-effect")
            _empty(db, "requests", "delegated-effect")
            return
        goal, revision, raw = _one(db, "SELECT goal_id,revision,state FROM sessions", "delegated-effect")
        require(goal == original.goal_id and revision == 1, "delegated-effect")
        state = _decoded(raw)
        event = state["events"]
        require(isinstance(event, list) and len(event) == 1 and event[0]["kind"] == "vacancies_searched"
                and event[0]["detail"] == "The search covered saved vacancies for this goal.", "delegated-effect")
        _id(event[0]["id"])
        _time(event[0]["createdAt"])
        expected = {"goalId": goal, "revision": revision, "context": {"note": "", "selectedVacancyId": None, "selectedVacancy": None},
                    "plan": [], "events": event, "vacancies": [{"id": original.vacancy_id, "title": TITLE, "employer": EMPLOYER,
                    "provider": "Manual", "observedAt": original.entered_at}], "assessment": None, "packet": None,
                    "applications": [], "batches": [], "turns": []}
        if "companionApplications" in state:
            expected["companionApplications"] = []
        require(state == expected, "delegated-effect")
        request_id, request_goal, digest = _one(db, "SELECT id,goal_id,digest FROM requests", "delegated-effect")
        _id(request_id)
        input_value = {"goalId": goal, "requestId": request_id, "expectedRevision": 0,
                       "action": {"kind": "search_saved_vacancies", "terms": TITLE}}
        require(request_goal == goal and digest == bytes.fromhex(sha(_encoded(["update", input_value]))), "delegated-effect")


def snapshot(workspace: Path, *, first_fact=False) -> PacketSnapshot:
    try:
        original = _record_snapshot(workspace, first_fact=first_fact)
        _no_effects(workspace, original, False)
        require(not os.path.lexists(workspace / "application-exports"), "export-state")
        return original
    except CheckFailure:
        raise
    except (OSError, sqlite3.Error, ValueError, TypeError, KeyError, IndexError, OverflowError):
        raise CheckFailure("native-state") from None


def _xml(data):
    require(b"<!DOCTYPE" not in data.upper() and b"<!ENTITY" not in data.upper(), "export-content")
    return ET.fromstring(data)


def _qualified(namespace, local):
    return "{" + namespace + "}" + local


def _word_structure(content):
    types = _xml(content["[Content_Types].xml"])
    require(types.tag == _qualified(CONTENT_TYPES, "Types"), "export-content")
    expected_types = [
        ("Default", {"Extension": "rels", "ContentType": "application/vnd.openxmlformats-package.relationships+xml"}),
        ("Default", {"Extension": "xml", "ContentType": "application/xml"}),
        ("Override", {"PartName": "/word/document.xml", "ContentType": "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"}),
        ("Override", {"PartName": "/word/styles.xml", "ContentType": "application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"}),
    ]
    require([(element.tag, element.attrib) for element in types] == [(_qualified(CONTENT_TYPES, name), attributes)
              for name, attributes in expected_types], "export-content")
    for member, kind, target in (("_rels/.rels", "officeDocument", "word/document.xml"),
                                 ("word/_rels/document.xml.rels", "styles", "styles.xml")):
        relationships = _xml(content[member])
        require(relationships.tag == _qualified(RELATIONSHIPS, "Relationships") and len(relationships) == 1,
                "export-content")
        relationship = relationships[0]
        require(relationship.tag == _qualified(RELATIONSHIPS, "Relationship") and relationship.attrib == {
            "Id": "rId1", "Type": RELATIONSHIP_TYPES + "/" + kind, "Target": target}, "export-content")
    styles = _xml(content["word/styles.xml"])
    require(styles.tag == _qualified(WORD, "styles") and len(styles) == 4
            and styles[0].tag == _qualified(WORD, "docDefaults"), "export-content")
    definitions = list(styles)[1:]
    require(all(element.tag == _qualified(WORD, "style") and element.get(_qualified(WORD, "type")) == "paragraph"
                for element in definitions) and {element.get(_qualified(WORD, "styleId")) for element in definitions} == set(STYLES),
            "export-content")


def _word_paragraphs(path):
    raw, _ = _read_file(path, MAX_WORD, "export-state")
    with zipfile.ZipFile(io.BytesIO(raw)) as archive:
        entries = archive.infolist()
        require(len(entries) == len(MEMBERS) and {entry.filename for entry in entries} == MEMBERS, "export-content")
        require(all(entry.compress_type == zipfile.ZIP_STORED and not entry.flag_bits & 1
                    and entry.file_size <= MAX_WORD for entry in entries), "export-content")
        require(sum(entry.file_size for entry in entries) <= MAX_WORD, "export-content")
        content = {entry.filename: archive.read(entry) for entry in entries}
    _word_structure(content)
    tag = lambda name: "{" + WORD + "}" + name
    document = _xml(content["word/document.xml"])
    require(document.tag == tag("document") and [child.tag for child in document] == [tag("body")], "export-content")
    body = list(document[0])
    require(len(body) >= 2 and body[-1].tag == tag("sectPr")
            and [child.tag for child in body[-1]] == [tag("pgSz"), tag("pgMar")], "export-content")
    paragraphs = []
    for paragraph in body[:-1]:
        require(paragraph.tag == tag("p") and [child.tag for child in paragraph] == [tag("pPr"), tag("r")], "export-content")
        properties, run = paragraph
        require([child.tag for child in properties] == [tag("pStyle")] and [child.tag for child in run] == [tag("t")],
                "export-content")
        style, text = properties[0], run[0]
        require(len(style) == len(text) == 0 and set(style.attrib) == {tag("val")}
                and style.attrib[tag("val")] in STYLES and text.attrib == {"{http://www.w3.org/XML/1998/namespace}space": "preserve"}
                and isinstance(text.text, str) and text.text, "export-content")
        paragraphs.append((STYLES[style.attrib[tag("val")]], text.text))
    return tuple(paragraphs)


def _verify_exports(workspace, original):
    parent = workspace / "application-exports"
    _directory(parent, "export-state")
    sessions = list(parent.iterdir())
    require(len(sessions) == 1 and re.fullmatch(r"packet-[A-Za-z0-9_-]+", sessions[0].name), "export-state")
    session = sessions[0]
    _directory(session, "export-state")
    versions = list(session.iterdir())
    require(len(versions) == 1 and versions[0].name == "Version 1", "export-state")
    version = versions[0]
    _directory(version, "export-state")
    require({item.name for item in version.iterdir()} == {"CV.docx", "Cover letter.docx"}, "export-state")
    require(_word_paragraphs(version / "CV.docx") == original.cv
            and _word_paragraphs(version / "Cover letter.docx") == original.letter, "export-content")


def confirm_export(workspace: Path, first, *, first_fact=False) -> None:
    try:
        current = _record_snapshot(workspace, first_fact=first_fact)
        require(isinstance(first, PacketSnapshot) and current == first, "record-drift")
        _no_effects(workspace, first, True)
    except CheckFailure:
        raise
    except (OSError, sqlite3.Error, ValueError, TypeError, KeyError, IndexError, OverflowError):
        raise CheckFailure("native-state") from None
    try:
        _verify_exports(workspace, first)
    except CheckFailure:
        raise
    except (OSError, ValueError, TypeError, KeyError, IndexError, OverflowError, zipfile.BadZipFile, ET.ParseError):
        raise CheckFailure("export-content") from None
