"""Independent synthetic controls for the installed packet record and Word verifier."""

from contextlib import closing
import json
from pathlib import Path
import sqlite3
import tempfile
import unittest
import zipfile
from xml.sax.saxutils import escape

from installed_packet_check import (ADDRESS, CONTRIBUTION, EMPLOYER, EXCERPT, GOAL,
                                    MOTIVATION, SOURCE, TITLE, CheckFailure, sha)
from installed_packet_records import snapshot, confirm_export


def identifier(number):
    return f"00000000-0000-4000-8000-{number:012d}"


def compact(value):
    return json.dumps(value, ensure_ascii=False, separators=(",", ":")).encode()


AT = "2026-04-20T08:30:45.123Z"
LATER = "2026-04-20T08:31:45.123Z"
GOAL_ID, LISTING_ID, FACT_ID, ASSESSMENT, PACKET, SEARCH, EVENT = map(identifier, range(1, 8))
REVISION = FACT_ID
VACANCY = "manual:" + LISTING_ID
MEMBERS = ("[Content_Types].xml", "_rels/.rels", "word/styles.xml", "word/_rels/document.xml.rels", "word/document.xml")
WORD = "http://schemas.openxmlformats.org/wordprocessingml/2006/main"
RELATIONSHIPS = "http://schemas.openxmlformats.org/package/2006/relationships"
RELATIONSHIP_TYPES = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
CONTENT_TYPES = "http://schemas.openxmlformats.org/package/2006/content-types"
STYLES = {"title": "Title", "heading": "Heading1", "body": "Normal"}


def paragraph(style, text):
    return {"style": style, "text": text}


def database(path, app, version, statements):
    with closing(sqlite3.connect(path)) as db, db:
        db.execute(f"PRAGMA application_id={app}")
        db.execute(f"PRAGMA user_version={version}")
        for statement, values in statements:
            db.execute(statement, values)
    path.chmod(0o600)


class Fixture:
    def __init__(self, root):
        self.root = root
        root.chmod(0o700)
        listing = {"listingId": LISTING_ID, "title": TITLE, "url": ADDRESS, "employer": EMPLOYER,
                   "excerpt": EXCERPT, "enteredAt": AT, "goalId": GOAL_ID}
        source = {"goalId": GOAL_ID, "goalTitle": GOAL, "vacancyId": VACANCY,
                  "listingId": LISTING_ID, "listingTitle": TITLE, "provider": "Manual", "postingIndex": None,
                  "source": None, "observedAt": AT, "lastCheckedAt": None, "referenceState": "entered",
                  "advertisedType": None, "manualObservation": listing}
        selection = {"goalId": GOAL_ID, "vacancyId": VACANCY, "postingIndex": None, "revision": sha(compact(source))}
        criteria = {"placement": {"wanted": "internship", "evidence": {"kind": "quote", "quote": EXCERPT,
                                                                         "value": "internship"}}, "pay": None, "office": None}
        finding = {"criterion": "Placement type", "expected": "internship", "observed": "internship",
                   "origin": "Your confirmed interpretation. The quoted text appears in the manually entered excerpt.",
                   "quote": EXCERPT, "outcome": "match", "reason": "Your interpretation matches the requested placement type.",
                   "followUp": None}
        self.assessment = {"request": {"operationId": ASSESSMENT, "draft": {"selection": selection, "criteria": criteria},
                                       "interpretedAt": AT}, "preview": {"source": source, "findings": [finding],
                                                                         "interpretedAt": AT}, "savedAt": LATER}
        fact = {"id": FACT_ID, "kind": "project", "contribution": CONTRIBUTION, "source": SOURCE,
                "revision": REVISION, "confirmedAt": AT}
        self.docs = {"cv": [paragraph("title", "Curriculum vitae"), paragraph("heading", TITLE),
                            paragraph("heading", "Project"), paragraph("body", CONTRIBUTION)],
                     "letter": [paragraph("title", "Application for " + TITLE), paragraph("body", "Dear hiring team,"),
                                paragraph("body", MOTIVATION), paragraph("body", CONTRIBUTION),
                                paragraph("body", "Thank you for considering my application.")]}
        reviewed = {"draft": {"selection": selection, "baseVersion": 0, "name": "", "contact": "", "narrative": MOTIVATION,
                              "narrativeApproved": True, "facts": [{"id": FACT_ID, "revision": REVISION,
                              "cv": CONTRIBUTION, "letter": CONTRIBUTION, "wordingApproved": False}]},
                    "source": source, "facts": [fact], "reviewedAt": AT, "documents": self.docs}
        self.packet = {"operation": {"goalId": GOAL_ID, "vacancyId": VACANCY, "operationId": PACKET,
                                     "digest": sha(compact(reviewed))}, "version": 1, "savedAt": LATER, "reviewed": reviewed}
        payload = b"kareero-profile-fact-v1\0" + b"".join(len(field.encode()).to_bytes(8, "big") + field.encode()
                                                          for field in ("project", CONTRIBUTION, SOURCE))
        database(root / "goals.sqlite3", 0, 1, [
            ("CREATE TABLE goals(id TEXT PRIMARY KEY,title TEXT,aim TEXT,created_at TEXT)", ()),
            ("INSERT INTO goals VALUES(?,?,?,?)", (GOAL_ID, GOAL, None, AT)),
        ])
        database(root / "career-profile.sqlite3", 0, 1, [
            ("CREATE TABLE profile_facts(id TEXT PRIMARY KEY,kind TEXT,contribution TEXT,source TEXT,revision TEXT,confirmed_at TEXT)", ()),
            ("CREATE TABLE profile_receipts(request_id TEXT PRIMARY KEY,fact_id TEXT,base_revision TEXT,result_revision TEXT,confirmed_at TEXT,payload_digest BLOB)", ()),
            ("INSERT INTO profile_facts VALUES(?,?,?,?,?,?)", tuple(fact.values())),
            ("INSERT INTO profile_receipts VALUES(?,?,?,?,?,?)", (FACT_ID, FACT_ID, None, REVISION, AT, bytes.fromhex(sha(payload)))),
        ])
        database(root / "manual-listings.sqlite3", 0x4B4D4C53, 1, [
            ("CREATE TABLE manual_listings(sequence INTEGER PRIMARY KEY,listing_id TEXT,title TEXT,url TEXT,employer TEXT,excerpt TEXT,entered_at TEXT,goal_id TEXT)", ()),
            ("INSERT INTO manual_listings VALUES(?,?,?,?,?,?,?,?)", (1, *listing.values())),
        ])
        database(root / "goal-vacancies.sqlite3", 0x4B565343, 3, [
            ("CREATE TABLE vacancies(vacancy_id TEXT)", ()),
            ("CREATE TABLE vacancy_assessments(operation_id TEXT,goal_id TEXT,vacancy_id TEXT,record TEXT)", ()),
            ("CREATE TABLE browser_assessments(operation_id TEXT,goal_id TEXT,vacancy_id TEXT,record TEXT)", ()),
            ("INSERT INTO browser_assessments VALUES(?,?,?,?)", (ASSESSMENT, GOAL_ID, VACANCY, compact(self.assessment).decode())),
        ])
        database(root / "application-packets.sqlite3", 0x4B504B54, 1, [
            ("CREATE TABLE packet_versions(operation TEXT,goal TEXT,vacancy TEXT,version INTEGER,record TEXT)", ()),
            ("INSERT INTO packet_versions VALUES(?,?,?,?,?)", (PACKET, GOAL_ID, VACANCY, 1, compact(self.packet).decode())),
        ])

    def update(self, path, sql, values=()):
        with closing(sqlite3.connect(self.root / path)) as db, db:
            db.execute(sql, values)

    def agent_search(self, selected=False):
        state = {"goalId": GOAL_ID, "revision": 1,
                 "context": {"note": "", "selectedVacancyId": VACANCY if selected else None, "selectedVacancy": None},
                 "plan": [], "events": [{"id": EVENT, "kind": "vacancies_searched", "detail": "The search covered saved vacancies for this goal.", "createdAt": LATER}],
                 "vacancies": [{"id": VACANCY, "title": TITLE, "employer": EMPLOYER, "provider": "Manual", "observedAt": AT}],
                 "assessment": None, "packet": None, "applications": [], "batches": [], "turns": []}
        request = {"goalId": GOAL_ID, "requestId": SEARCH, "expectedRevision": 0,
                   "action": {"kind": "search_saved_vacancies", "terms": TITLE}}
        database(self.root / "goal-agent.sqlite3", 0x4B474153, 1, [
            ("CREATE TABLE sessions(goal_id TEXT,revision INTEGER,state TEXT)", ()),
            ("CREATE TABLE requests(id TEXT,goal_id TEXT,digest BLOB)", ()),
            ("CREATE TABLE delivery_claims(delivery_key TEXT,attempt_id TEXT,goal_id TEXT)", ()),
            ("INSERT INTO sessions VALUES(?,?,?)", (GOAL_ID, 1, compact(state).decode())),
            ("INSERT INTO requests VALUES(?,?,?)", (SEARCH, GOAL_ID, bytes.fromhex(sha(compact(["update", request]))))),
        ])

    def export(self, *, swap=False):
        parent = self.root / "application-exports"
        session = parent / "packet-synthetic"
        version = session / "Version 1"
        for path in (parent, session, version):
            path.mkdir(mode=0o700)
        for kind, filename in (("cv", "CV.docx"), ("letter", "Cover letter.docx")):
            selected = ("letter" if kind == "cv" else "cv") if swap else kind
            self.word(version / filename, self.docs[selected])
        return version

    @staticmethod
    def word(path, paragraphs, extra=None):
        body = "".join(f'<w:p><w:pPr><w:pStyle w:val="{STYLES[p["style"]]}"/></w:pPr>'
                       f'<w:r><w:t xml:space="preserve">{escape(p["text"])}</w:t></w:r></w:p>' for p in paragraphs)
        document = (f'<w:document xmlns:w="{WORD}"><w:body>{body}<w:sectPr>'
                    '<w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" '
                    'w:bottom="1440" w:left="1440"/></w:sectPr></w:body></w:document>')
        parts = {
            "[Content_Types].xml": (f'<Types xmlns="{CONTENT_TYPES}"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
                '<Default Extension="xml" ContentType="application/xml"/><Override PartName="/word/document.xml" '
                'ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>'
                '<Override PartName="/word/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml"/></Types>'),
            "_rels/.rels": f'<Relationships xmlns="{RELATIONSHIPS}"><Relationship Id="rId1" Type="{RELATIONSHIP_TYPES}/officeDocument" Target="word/document.xml"/></Relationships>',
            "word/_rels/document.xml.rels": f'<Relationships xmlns="{RELATIONSHIPS}"><Relationship Id="rId1" Type="{RELATIONSHIP_TYPES}/styles" Target="styles.xml"/></Relationships>',
            "word/styles.xml": '<w:styles xmlns:w="' + WORD + '"><w:docDefaults/>' + ''.join(
                f'<w:style w:type="paragraph" w:styleId="{name}"/>' for name in STYLES.values()) + '</w:styles>',
            "word/document.xml": document,
        }
        with zipfile.ZipFile(path, "w", compression=zipfile.ZIP_STORED) as archive:
            for name in MEMBERS:
                archive.writestr(name, parts[name])
            if extra:
                archive.writestr(extra, "unexpected")
        path.chmod(0o600)


class InstalledPacketRecordsTests(unittest.TestCase):
    def test_first_fact_requires_exact_answers_project_time_and_both_new_word_files(self):
        with tempfile.TemporaryDirectory() as temporary:
            fixture = Fixture(Path(temporary))
            with self.assertRaises(CheckFailure):
                snapshot(fixture.root, first_fact=True)
            reviewed = fixture.packet['reviewed']
            reviewed['draft'].update(name='Synthetic Applicant', contact='Practice contact')
            reviewed['facts'][0]['confirmedAt'] = LATER
            reviewed['reviewedAt'] = LATER
            fixture.docs['cv'][:1] = [paragraph('title', 'Synthetic Applicant'), paragraph('body', 'Practice contact')]
            fixture.docs['letter'].extend([paragraph('body', 'Synthetic Applicant'), paragraph('body', 'Practice contact')])
            fixture.packet['operation']['digest'] = sha(compact(reviewed))
            fixture.update('career-profile.sqlite3', 'UPDATE profile_facts SET confirmed_at=?', (LATER,))
            fixture.update('career-profile.sqlite3', 'UPDATE profile_receipts SET confirmed_at=?', (LATER,))
            fixture.update('application-packets.sqlite3', 'UPDATE packet_versions SET record=?', (compact(fixture.packet).decode(),))
            old = snapshot(fixture.root, first_fact=True)
            self.assertEqual(old.cv[:2], (('title', 'Synthetic Applicant'), ('body', 'Practice contact')))
            self.assertEqual(old.letter[-2:], (('body', 'Synthetic Applicant'), ('body', 'Practice contact')))
            with self.assertRaises(CheckFailure):
                snapshot(fixture.root)
            fixture.agent_search()
            version = fixture.export()
            confirm_export(fixture.root, old, first_fact=True)
            fixture.word(version / 'CV.docx', fixture.docs['cv'][1:])
            with self.assertRaises(CheckFailure):
                confirm_export(fixture.root, old, first_fact=True)

    def test_exact_cold_packet_and_word_pair(self):
        with tempfile.TemporaryDirectory() as temporary:
            fixture = Fixture(Path(temporary))
            first = snapshot(fixture.root)
            self.assertEqual((first.assessment_time, first.packet_time), (LATER, LATER))
            self.assertEqual(first.listing_id, LISTING_ID)
            self.assertEqual(snapshot(fixture.root), first)
            fixture.agent_search()
            fixture.export()
            confirm_export(fixture.root, first)

    def test_wrong_quotation_and_redigested_wrong_packet_are_refused(self):
        for corruption in ("assessment", "packet"):
            with self.subTest(corruption=corruption), tempfile.TemporaryDirectory() as temporary:
                fixture = Fixture(Path(temporary))
                if corruption == "assessment":
                    fixture.assessment["preview"]["findings"][0]["quote"] = "Different quotation."
                    fixture.update("goal-vacancies.sqlite3", "UPDATE browser_assessments SET record=?", (compact(fixture.assessment).decode(),))
                else:
                    fixture.packet["reviewed"]["documents"]["letter"][2]["text"] = "Different motivation."
                    fixture.packet["operation"]["digest"] = sha(compact(fixture.packet["reviewed"]))
                    fixture.update("application-packets.sqlite3", "UPDATE packet_versions SET record=?", (compact(fixture.packet).decode(),))
                with self.assertRaises(CheckFailure):
                    snapshot(fixture.root)

    def test_cold_record_drift_and_delegated_selection_are_rejected(self):
        for corruption in ("record", "agent"):
            with self.subTest(corruption=corruption), tempfile.TemporaryDirectory() as temporary:
                fixture = Fixture(Path(temporary))
                first = snapshot(fixture.root)
                fixture.agent_search(selected=corruption == "agent")
                fixture.export()
                if corruption == "record":
                    fixture.packet["savedAt"] = "2026-04-20T08:32:45.123Z"
                    fixture.update("application-packets.sqlite3", "UPDATE packet_versions SET record=?", (compact(fixture.packet).decode(),))
                with self.assertRaises(CheckFailure):
                    confirm_export(fixture.root, first)

    def test_missing_swapped_extra_and_changed_word_output_fails(self):
        for corruption in ("missing", "swapped", "extra-file", "extra-member", "wording"):
            with self.subTest(corruption=corruption), tempfile.TemporaryDirectory() as temporary:
                fixture = Fixture(Path(temporary))
                first = snapshot(fixture.root)
                fixture.agent_search()
                output = fixture.export(swap=corruption == "swapped")
                if corruption == "missing":
                    (output / "Cover letter.docx").unlink()
                elif corruption == "extra-file":
                    (output / "Unexpected.docx").write_bytes(b"extra")
                elif corruption == "extra-member":
                    fixture.word(output / "CV.docx", fixture.docs["cv"], extra="extra.xml")
                elif corruption == "wording":
                    fixture.word(output / "Cover letter.docx", [paragraph("body", "Other wording.")])
                with self.assertRaises(CheckFailure):
                    confirm_export(fixture.root, first)

    def test_preexisting_output_and_symlinked_database_hold_before_export(self):
        with tempfile.TemporaryDirectory() as temporary:
            fixture = Fixture(Path(temporary))
            fixture.export()
            with self.assertRaises(CheckFailure):
                snapshot(fixture.root)
        with tempfile.TemporaryDirectory() as temporary:
            fixture = Fixture(Path(temporary))
            goal = fixture.root / "goals.sqlite3"
            copy = fixture.root / "other.sqlite3"
            goal.rename(copy)
            goal.symlink_to(copy.name)
            with self.assertRaises(CheckFailure):
                snapshot(fixture.root)


if __name__ == "__main__":
    unittest.main()
