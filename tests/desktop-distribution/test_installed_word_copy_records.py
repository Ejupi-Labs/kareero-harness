"""Controls for the independent installed Word copy evidence readers."""

from contextlib import closing
import os
from pathlib import Path
import sqlite3
import sys
from tempfile import TemporaryDirectory
from types import SimpleNamespace
import unittest
from unittest.mock import patch

if sys.platform == 'linux':
    import installed_word_copy_records as copy
    from test_installed_campaign_cv_records import GOAL, CAMPAIGN, ASSESSMENT, source


PACKET = '9ea619f9-c056-43b0-b252-659e449aca59'
OTHER = '84cc25cf-20d6-4b6f-ac8c-809af408ba62'
VERSION = 'f10262a4-e78b-4d4b-b683-d1fc5a3f1c0c'
TOK = '1c2b5389-dd41-4f3d-af00-299507eeb533'
ORIGINAL = '779df30d-7fec-4089-ad66-cd90b8ba8daa'
SCHEMA = ("CREATE TABLE packet_selections(operation TEXT PRIMARY KEY NOT NULL,goal TEXT NOT NULL,"
          "review_digest TEXT NOT NULL,state TEXT NOT NULL CHECK(state IN ('reviewed','saved')),record TEXT NOT NULL) STRICT")
CONTENT = b'PK\x03\x04 synthetic original Word bytes'


@unittest.skipUnless(sys.platform == 'linux', 'The installed verifier uses Linux custody.')
class WordCopyRecords(unittest.TestCase):
    def setUp(self):
        self.home = Path(self.enterContext(TemporaryDirectory()))
        root = self.home / 'data'
        root.mkdir(mode=0o700)
        config = self.home / 'config'
        config.mkdir(mode=0o700)
        self.workspace = SimpleNamespace(home=self.home, root=root, config=config, uid=os.getuid())
        self.document = copy.cv.observe.Document(ORIGINAL, TOK, VERSION, 'CV variant.docx', 'docx', 'document',
            copy.cv.observe.digest(CONTENT), len(CONTENT), CONTENT, None, None)
        self.file = copy.cv.FileEvidence(self.document,
            {'review': {'operationId': ORIGINAL, 'reviewDigest': 'e' * 64}}, {}, None)
        self.inputs = copy.cv.Inputs(GOAL, ())
        self.scope = copy.cv.source_scope(source(), GOAL, 600)
        origin = self.scope['publication']
        self.selected = {'goalId': GOAL, 'goalTitle': copy.cv.GOAL,
            'vacancyId': self.scope['context']['selection']['vacancyId'], 'listingId': 'a' * 64,
            'listingTitle': copy.cv.ROLE, 'provider': 'official_campaign', 'postingIndex': 0,
            'source': {'sourceUrl': copy.cv.SOURCE_URL}, 'observedAt': '1970-01-01T00:09:01Z',
            'lastCheckedAt': '1970-01-01T00:09:01Z', 'referenceState': 'observed', 'advertisedType': None,
            'officialSource': {**origin['identity'], **{key: origin[key] for key in (
                'verificationId', 'responseSha256', 'contentSha256', 'textSha256')}}}
        self.scope['context']['selection']['revision'] = copy.cv.observe.digest(copy.cv.records.canonical(self.selected))
        self.record = {'campaignId': CAMPAIGN, 'assessmentId': ASSESSMENT,
            'eligibility': {'goalId': GOAL, 'assessmentId': ASSESSMENT,
                'vacancySourceIdentity': origin['identity'], 'observationRevision': origin, 'selectedFacts': []},
            'selection': self.scope['context']['selection'], 'source': self.selected,
            'members': [{'role': 'cv', 'fileVersionId': VERSION, 'filename': 'CV variant.docx',
                         'contentDigest': self.document.digest}]}
        self.parent = self.home / 'word-copies'
        self.parent.mkdir(mode=0o700)
        self.leaf = self.parent / ('Kareero application ' + PACKET)
        self.packet = SimpleNamespace(packet_id=PACKET, document=self.document)

    def observe_packet(self, *, rows=None, schema=SCHEMA, different_file=False, interrupted=False):
        path = self.workspace.root / 'campaign-document-packets.sqlite3'
        with closing(sqlite3.connect(path)) as db:
            db.execute(schema)
            db.execute('PRAGMA application_id=0x4b434450')
            db.execute('PRAGMA user_version=1')
            records = rows if rows is not None else [(PACKET, GOAL, 'saved', self.record, None)]
            for operation, goal, state, binding, digest in records:
                raw = copy.cv.records.canonical(binding)
                db.execute('INSERT INTO packet_selections VALUES(?,?,?,?,?)', (operation, goal,
                    digest or copy.cv.observe.digest(raw), state, raw.decode()))
            db.commit()
        path.chmod(0o600)
        key = copy.cv.observe.WORKSPACE + '/' + path.name
        packet = copy.cv.observe.snapshot(self.workspace.root, self.workspace.uid)[path.name]
        evidence = {key: packet, copy.cv.observe.WORKSPACE: (3, 4), copy.cv.publication.CONFIG: (5, 6)}
        evidence.update({copy.cv.observe.WORKSPACE + '/' + name: None for name in (
            copy.cv.GOAL_DB, copy.cv.FACT_DB, *copy.cv.SOURCE_DBS, copy.cv.publication.DATABASE,
            Path(copy.cv.observe.DOCUMENTS).name)})
        with patch.object(copy, 'workspace_evidence'), \
                patch.object(copy.cv, 'read_inputs', return_value=self.inputs), \
                patch.object(copy.cv.saved, 'check_source'), \
                patch.object(copy.cv, 'read_file', return_value=None if different_file else self.file):
            self.workspace.snapshot = lambda: {**evidence, **({key + '-journal': None} if interrupted else {})}
            return copy.read_packet(self.workspace, self.inputs, self.scope, self.selected, self.file, PACKET)

    def test_reads_only_the_exact_saved_cv_only_packet(self):
        found = self.observe_packet()
        self.assertEqual((found.packet_id, found.goal_id, found.campaign_id, found.assessment_id),
                         (PACKET, GOAL, CAMPAIGN, ASSESSMENT))
        self.assertEqual(found.document, self.document)
        self.assertEqual(found.original_review_digest, 'e' * 64)
        self.assertEqual(found.review_digest, copy.cv.observe.digest(copy.cv.records.canonical(self.record)))

    def test_refuses_unrelated_or_unsettled_packet_and_unverified_original(self):
        cases = (([(OTHER, GOAL, 'saved', self.record, None)], False, False),
                 ([(PACKET, OTHER, 'saved', self.record, None)], False, False),
                 ([(PACKET, GOAL, 'reviewed', self.record, None)], False, False),
                 ([(PACKET, GOAL, 'saved', self.record, 'f' * 64)], False, False),
                 ([(PACKET, GOAL, 'saved', self.record, None), (OTHER, GOAL, 'saved', self.record, None)], False, False),
                 (None, True, False), (None, False, True))
        for rows, replacement, interrupted in cases:
            with self.subTest(rows=rows, replacement=replacement, interrupted=interrupted), \
                    self.assertRaises(copy.cv.observe.Refusal):
                self.observe_packet(rows=rows, different_file=replacement, interrupted=interrupted)
            (self.workspace.root / 'campaign-document-packets.sqlite3').unlink()

    def test_refuses_a_replaced_packet_schema(self):
        with self.assertRaises(copy.cv.observe.Refusal):
            self.observe_packet(schema=SCHEMA.replace(',record', ', record'))

    def test_refuses_rehashed_bindings_with_a_letter_another_file_or_changed_source(self):
        member = self.record['members'][0]
        for conflict in ({'members': [member, {**member, 'role': 'cover_letter'}]},
                         {'members': [{**member, 'fileVersionId': OTHER}]},
                         {'source': {**self.selected, 'listingTitle': 'A different vacancy'}},
                         {'eligibility': {**self.record['eligibility'], 'goalId': OTHER}},
                         {'localPreparation': 'edited_cv'}):
            with self.subTest(conflict=conflict), self.assertRaises(copy.cv.observe.Refusal):
                self.observe_packet(rows=[(PACKET, GOAL, 'saved', {**self.record, **conflict}, None)])
            (self.workspace.root / 'campaign-document-packets.sqlite3').unlink()

    def saved_copy(self):
        self.leaf.mkdir(mode=0o700)
        path = self.leaf / 'CV variant.docx'
        path.write_bytes(CONTENT)
        path.chmod(0o600)
        return path

    def test_empty_cancel_and_cold_file_evidence_distinguish_replacement(self):
        empty = copy.read_empty_folder(self.workspace, self.parent)
        self.assertEqual(copy.read_empty_folder(self.workspace, self.parent), empty)
        path = self.saved_copy()
        saved = copy.read_word_copy(self.workspace, self.parent, self.packet)
        self.assertEqual(saved.parent, empty.parent)
        self.assertEqual(copy.read_word_copy(self.workspace, self.parent, self.packet), saved)
        with self.assertRaises(copy.cv.observe.Refusal):
            copy.read_empty_folder(self.workspace, self.parent)
        replaced = self.home / 'new-file'
        replaced.write_bytes(CONTENT)
        replaced.chmod(0o600)
        replaced.replace(path)
        self.assertNotEqual(copy.read_word_copy(self.workspace, self.parent, self.packet), saved)

    def test_empty_parent_evidence_rejects_an_intervening_mutation_and_removal(self):
        empty = copy.read_empty_folder(self.workspace, self.parent)
        unexpected = self.parent / 'unexpected'
        unexpected.touch()
        unexpected.unlink()
        os.utime(self.parent, ns=(1, 1))
        checked = copy.read_empty_folder(self.workspace, self.parent)
        self.assertEqual(checked.parent, empty.parent)
        self.assertNotEqual(checked, empty)

    def test_refuses_an_extra_file_changed_bytes_or_unsafe_links(self):
        path = self.saved_copy()
        other = self.leaf / 'Cover letter.docx'
        other.write_bytes(CONTENT)
        other.chmod(0o600)
        with self.assertRaises(copy.cv.observe.Refusal):
            copy.read_word_copy(self.workspace, self.parent, self.packet)
        other.unlink()
        path.write_bytes(b'changed')
        with self.assertRaises(copy.cv.observe.Refusal):
            copy.read_word_copy(self.workspace, self.parent, self.packet)
        path.write_bytes(CONTENT)
        outer = self.home / 'linked-file'
        os.link(path, outer)
        with self.assertRaises(copy.cv.observe.Refusal):
            copy.read_word_copy(self.workspace, self.parent, self.packet)
        path.unlink()
        path.symlink_to(outer)
        with self.assertRaises(copy.cv.observe.Refusal):
            copy.read_word_copy(self.workspace, self.parent, self.packet)

    def test_read_never_creates_a_parent_and_refuses_app_data_or_linked_parent(self):
        inside = self.workspace.root / 'inside'
        inside.mkdir(mode=0o700)
        linked = self.home / 'linked'
        linked.symlink_to(self.parent, target_is_directory=True)
        missing = self.home / 'missing'
        for parent in (inside, linked, missing, self.home, self.home / '..' / self.home.name / self.parent.name):
            with self.subTest(parent=parent), self.assertRaises(copy.cv.observe.Refusal):
                copy.read_empty_folder(self.workspace, parent)
        self.assertFalse(missing.exists())
