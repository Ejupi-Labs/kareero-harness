"""Offline SQLite controls for a reviewed Word export with no imported file."""

from contextlib import closing
import copy
import html
import io
from pathlib import Path
import sqlite3
import tempfile
import unittest
from unittest.mock import patch
import zipfile

import installed_panta_cv_records as panta
import installed_pending_cv_records as pending
import installed_sourced_cv_records as shared
from test_installed_panta_cv_records import NOW, chain, renewal_request, seed
from test_installed_sourced_cv_records import uid, word_receipt


MATERIALS_SCHEMA = """
PRAGMA application_id=0x4b434d54;
PRAGMA user_version=4;
CREATE TABLE material_reviews(operation TEXT PRIMARY KEY NOT NULL,goal TEXT NOT NULL,review_digest TEXT NOT NULL,draft_digest TEXT NOT NULL,token TEXT NOT NULL,record TEXT NOT NULL,docx BLOB NOT NULL,content_digest TEXT NOT NULL,save_attempted INTEGER NOT NULL CHECK(save_attempted IN (0,1))) STRICT;
CREATE TABLE cv_drafts(id TEXT PRIMARY KEY NOT NULL,context_key TEXT NOT NULL,scope_key TEXT NOT NULL UNIQUE,scope TEXT NOT NULL,root TEXT NOT NULL,head TEXT NOT NULL) STRICT;
CREATE INDEX cv_drafts_by_context ON cv_drafts(context_key);
CREATE TABLE cv_draft_revisions(operation TEXT PRIMARY KEY NOT NULL,draft TEXT NOT NULL,ordinal INTEGER NOT NULL CHECK(ordinal>0),record TEXT NOT NULL,UNIQUE(draft,ordinal)) STRICT;
CREATE TABLE cv_order_saves(admission INTEGER PRIMARY KEY,request TEXT NOT NULL UNIQUE,draft TEXT NOT NULL,payload_digest TEXT NOT NULL,record TEXT NOT NULL,outcome TEXT NOT NULL) STRICT;
CREATE INDEX cv_order_saves_by_draft ON cv_order_saves(draft,admission);
CREATE TABLE cv_draft_file_claims(operation TEXT PRIMARY KEY NOT NULL,draft TEXT NOT NULL,review_digest TEXT NOT NULL) STRICT;
CREATE TABLE cv_wording_saves(request TEXT PRIMARY KEY NOT NULL,draft TEXT NOT NULL,review_digest TEXT NOT NULL,record TEXT NOT NULL,outcome TEXT NOT NULL) STRICT;
CREATE TABLE letter_draft_revisions(revision TEXT PRIMARY KEY NOT NULL,original TEXT NOT NULL,ordinal INTEGER NOT NULL CHECK(ordinal>0),record TEXT NOT NULL,digest TEXT NOT NULL,UNIQUE(original,ordinal)) STRICT;
CREATE TABLE letter_draft_saves(admission INTEGER PRIMARY KEY,request TEXT NOT NULL UNIQUE,original TEXT NOT NULL,intent TEXT NOT NULL,outcome TEXT NOT NULL) STRICT;
"""

DOCUMENTS_SCHEMA = """
PRAGMA application_id=0x4b444f43;
PRAGMA user_version=2;
CREATE TABLE document_versions(operation TEXT PRIMARY KEY NOT NULL,token TEXT NOT NULL,version_id TEXT NOT NULL UNIQUE,filename TEXT NOT NULL,format TEXT NOT NULL,interpretation TEXT NOT NULL,digest TEXT NOT NULL,byte_length INTEGER NOT NULL,bytes BLOB NOT NULL,duplicate_of TEXT,parent_version_id TEXT) STRICT;
CREATE TABLE document_origins(version_id TEXT PRIMARY KEY NOT NULL,kind TEXT NOT NULL CHECK(kind IN ('provided','generated')),review_operation TEXT,review_digest TEXT,CHECK((kind='provided' AND review_operation IS NULL AND review_digest IS NULL) OR (kind='generated' AND review_operation IS NOT NULL AND review_digest IS NOT NULL))) STRICT;
"""


def docx(paragraphs):
    body = []
    for index, paragraph in enumerate(paragraphs):
        style = 'Normal' if index else 'Title'
        content = html.escape(paragraph['text'], quote=False)
        body.append(f'<w:p><w:pPr><w:pStyle w:val="{style}"/></w:pPr><w:r>'
                    f'<w:t xml:space="preserve">{content}</w:t></w:r></w:p>')
    document = ('<?xml version="1.0" encoding="UTF-8"?><w:document '
                'xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>'
                + ''.join(body) + '<w:sectPr><w:pgSz w:w="11906" w:h="16838"/>'
                '<w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440"/>'
                '</w:sectPr></w:body></w:document>')
    result = io.BytesIO()
    with zipfile.ZipFile(result, 'w') as archive:
        for name in ('[Content_Types].xml', '_rels/.rels', 'word/styles.xml', 'word/_rels/document.xml.rels'):
            archive.writestr(name, '<fixture/>')
        archive.writestr('word/document.xml', document)
    return result.getvalue()


def material(receipt, base, operation, facts, *, revised=False, kind='cv', claimed=0):
    record = copy.deepcopy(base)
    record['request'].update(operationId=operation['operationId'], kind=kind, facts=shared.expected_choices(facts))
    record['facts'] = facts
    record['paragraphs'] = shared.expected_paragraphs(facts, revised)
    if revised:
        record['authoredWording'] = shared.expected_overlay(receipt)
    document = docx(record['paragraphs'])
    digest = shared.sha(document)
    operation['reviewDigest'] = shared.digest_json([record, digest])
    return record, (operation['operationId'], receipt['goalId'], operation['reviewDigest'], shared.digest_json(record),
                    operation['operationId'], shared.compact(record), document, digest, claimed)


def closed_fixture(root):
    receipt = seed()
    first, second, third, _ = chain(receipt)
    facts = receipt['facts']
    base, first_row = material(receipt, {'request': {'selection': receipt['chosen']['selection']}},
                               first['operation'], facts)
    receipt['root'] = first['operation']
    receipt['rootContentDigest'] = first_row[7]
    second['parent'] = first['operation']
    _, second_row = material(receipt, base, second['operation'], facts[::-1])
    third['parent'] = second['operation']
    third['authoredWordingDigest'] = shared.digest_json(shared.expected_overlay(receipt))
    _, third_row = material(receipt, base, third['operation'], facts[::-1], revised=True, claimed=1)
    letter_operation = receipt['letter']['operation']
    _, letter_row = material(receipt, base, letter_operation, facts, kind='letter', claimed=1)
    file = receipt['letter']['file']
    file.update(contentDigest=letter_row[7], byteLength=len(letter_row[6]))
    draft = receipt['binding']['draftId']
    scope = receipt['binding']['scope']
    for name in panta.STORES:
        (root / name).write_bytes(b'original synthetic seed')
        (root / name).chmod(0o600)
    for name in (shared.MATERIALS, panta.DOCUMENTS):
        (root / name).write_bytes(b'')
    with closing(sqlite3.connect(root / panta.DOCUMENTS)) as db, db:
        db.executescript(DOCUMENTS_SCHEMA)
        db.execute('INSERT INTO document_versions VALUES(?,?,?,?,?,?,?,?,?,?,?)',
                   (letter_row[0], letter_row[4], file['fileVersionId'], file['filename'], file['format'],
                    file['interpretation'], file['contentDigest'], file['byteLength'], letter_row[6], None, None))
        db.execute('INSERT INTO document_origins VALUES(?,?,?,?)',
                   (file['fileVersionId'], 'generated', letter_row[0], letter_row[2]))
    with closing(sqlite3.connect(root / shared.MATERIALS)) as db, db:
        db.executescript(MATERIALS_SCHEMA)
        db.execute('DROP TABLE cv_wording_saves')
        db.execute('DROP TABLE letter_draft_revisions')
        db.execute('DROP TABLE letter_draft_saves')
        db.execute('PRAGMA user_version=2')
        db.execute('INSERT INTO cv_drafts VALUES(?,?,?,?,?,?)',
                   (draft, shared.digest_json(scope['context']), shared.digest_json(scope), shared.compact(scope),
                    first_row[0], first_row[0]))
        db.execute('INSERT INTO cv_draft_revisions VALUES(?,?,?,?)',
                   (first_row[0], draft, 1, shared.compact(first)))
        db.executemany('INSERT INTO material_reviews VALUES(?,?,?,?,?,?,?,?,?)', (first_row, letter_row))
    baseline = panta.collect_snapshot(root, seed=True)
    verified = shared.SeedSnapshot(receipt, baseline, {row[0]: row for row in (first_row, letter_row)}, first, base,
                                   shared.snapshot_digest(baseline), shared.root_identity(root))
    with closing(sqlite3.connect(root / shared.MATERIALS)) as db, db:
        for statement in MATERIALS_SCHEMA.splitlines():
            if statement.startswith(('CREATE TABLE cv_wording_saves', 'CREATE TABLE letter_draft_', 'PRAGMA user_version')):
                db.execute(statement)
        db.execute('UPDATE cv_drafts SET head=?', (third_row[0],))
        db.executemany('INSERT INTO material_reviews VALUES(?,?,?,?,?,?,?,?,?)', (second_row, third_row))
        db.executemany('INSERT INTO cv_draft_revisions VALUES(?,?,?,?)',
                       ((item['operation']['operationId'], draft, item['ordinal'], shared.compact(item))
                        for item in (second, third)))
        order = renewal_request(receipt, uid(80), first, second)
        db.execute('INSERT INTO cv_order_saves VALUES(?,?,?,?,?,?)',
                   (1, uid(80), draft, shared.digest_json(order), shared.compact(order),
                    shared.compact({'state': 'committed', 'revision': second})))
        wording = word_receipt(receipt, second, third, third_row[7])
        db.execute('INSERT INTO cv_wording_saves VALUES(?,?,?,?,?)',
                   (third_row[0], draft, shared.digest_json(wording), shared.compact(wording),
                    shared.compact({'state': 'committed', 'revision': third['operation']})))
        db.execute('INSERT INTO cv_draft_file_claims VALUES(?,?,?)', (third_row[0], draft, third_row[2]))
    return verified, third['operation']


class PendingCvRecordsControls(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name).resolve()
        self.seed, self.operation = closed_fixture(self.root)
        clock = patch.object(pending.time, 'time', return_value=NOW + 20)
        clock.start()
        self.addCleanup(clock.stop)

    def update(self, sql, args=(), *, store=shared.MATERIALS):
        with closing(sqlite3.connect(self.root / store)) as db, db:
            db.execute(sql, args)

    def assert_refuses(self, reason, action, *args):
        with self.assertRaises(panta.RecordsFailure) as failure:
            action(*args)
        self.assertIn(failure.exception.reason, pending.FAILURES)
        self.assertEqual(failure.exception.reason, reason)

    def test_exact_revision_three_and_single_claim_survive_cold_check(self):
        snapshot = pending.read_pending(self.root, self.seed)
        self.assertEqual(snapshot.draft_id, self.seed.receipt['binding']['draftId'])
        self.assertEqual((snapshot.wording_operation, snapshot.current_operation, snapshot.saved_operation),
                         (self.operation['operationId'],) * 3)
        self.assertEqual(snapshot.review_digest, self.operation['reviewDigest'])
        self.assertNotEqual(snapshot.digest, self.seed.digest)
        self.assertEqual(pending.read_after_check(self.root, snapshot), snapshot.digest)

    def test_missing_crossed_and_additional_claims_are_refused(self):
        for sql, args in (
            ('DELETE FROM cv_draft_file_claims', ()),
            ('UPDATE cv_draft_file_claims SET operation=?', (uid(41),)),
            ('UPDATE cv_draft_file_claims SET draft=?', (uid(99),)),
            ('UPDATE cv_draft_file_claims SET review_digest=?', ('0' * 64,)),
            ('INSERT INTO cv_draft_file_claims VALUES(?,?,?)', (uid(99), uid(98), 'a' * 64)),
        ):
            with self.subTest(sql=sql):
                self.update(sql, args)
                self.assert_refuses(pending.CLAIM, pending.read_pending, self.root, self.seed)
                self.update('DELETE FROM cv_draft_file_claims')
                self.update('INSERT INTO cv_draft_file_claims VALUES(?,?,?)',
                            (self.operation['operationId'], self.seed.receipt['binding']['draftId'],
                             self.operation['reviewDigest']))

    def test_missing_order_receipt_is_refused(self):
        self.update('DELETE FROM cv_order_saves')
        self.assert_refuses('sourced-cv-order-receipt', pending.read_pending, self.root, self.seed)

    def test_additional_revision_is_refused_even_when_head_stays_at_three(self):
        self.update('INSERT INTO cv_draft_revisions SELECT ?,draft,4,record FROM cv_draft_revisions WHERE ordinal=3',
                    (uid(99),))
        self.assert_refuses('sourced-cv-schema', pending.read_pending, self.root, self.seed)

    def test_wrong_wording_receipt_occurrence_is_refused(self):
        self.update(
            "UPDATE cv_wording_saves SET record=json_set(record,'$.request.target.emittedOrdinal',1)",
        )
        self.assert_refuses('sourced-cv-wording-receipt', pending.read_pending, self.root, self.seed)

    def test_original_letter_material_cannot_change(self):
        self.update('UPDATE material_reviews SET token=? WHERE operation=?',
                    (uid(99), self.seed.receipt['letter']['operation']['operationId']))
        self.assert_refuses('sourced-cv-drift', pending.read_pending, self.root, self.seed)

    def test_original_documents_cannot_change_even_if_the_letter_survives(self):
        self.update('INSERT INTO document_versions SELECT ?,token,?,filename,format,interpretation,digest,byte_length,'
                    'bytes,duplicate_of,parent_version_id FROM document_versions', (uid(91), uid(92)), store=panta.DOCUMENTS)
        self.update('INSERT INTO document_origins VALUES(?,?,?,?)',
                    (uid(92), 'generated', self.operation['operationId'], self.operation['reviewDigest']),
                    store=panta.DOCUMENTS)
        self.assert_refuses('sourced-cv-drift', pending.read_pending, self.root, self.seed)

    def test_changed_materials_and_hidden_sidecar_refused_after_check(self):
        snapshot = pending.read_pending(self.root, self.seed)
        sidecar = self.root / (panta.DOCUMENTS + '-journal')
        sidecar.touch()
        self.assert_refuses('sourced-cv-inventory', pending.read_after_check, self.root, snapshot)
        sidecar.unlink()
        self.update('DELETE FROM cv_draft_file_claims')
        self.assert_refuses('sourced-cv-drift', pending.read_after_check, self.root, snapshot)

    def test_equal_documents_bytes_with_another_inode_are_refused(self):
        snapshot = pending.read_pending(self.root, self.seed)
        path = self.root / panta.DOCUMENTS
        substitute = self.root / 'substitute'
        substitute.write_bytes(path.read_bytes())
        substitute.chmod(0o600)
        substitute.replace(path)
        self.assert_refuses('sourced-cv-drift', pending.read_pending, self.root, self.seed)
        self.assert_refuses('sourced-cv-drift', pending.read_after_check, self.root, snapshot)

    def test_grant_must_still_be_current_at_both_boundaries(self):
        snapshot = pending.read_pending(self.root, self.seed)
        with patch.object(pending.time, 'time', return_value=snapshot.valid_until):
            self.assert_refuses(panta.publications.GRANTS, pending.read_pending, self.root, self.seed)
            self.assert_refuses(panta.publications.GRANTS, pending.read_after_check, self.root, snapshot)


if __name__ == '__main__':
    unittest.main()
