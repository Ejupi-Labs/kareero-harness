"""Inert two-review workspace controls. No display, fixture executable or live account."""
from contextlib import closing
from copy import deepcopy
from io import BytesIO
from pathlib import Path
import sqlite3
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import Mock, patch
from uuid import uuid4
import zipfile

if sys.platform == 'linux':
    import installed_original_files_records as files
    from installed_original_files_records import cv


def word_bytes(words, *, change=None):
    stream = BytesIO()
    with zipfile.ZipFile(stream, 'w') as archive:
        for name, part in files.PARTS.items():
            value = part.encode()
            archive.writestr(zipfile.ZipInfo(name), value + b' ' if name == change else value)
        xml = files.document_xml(words)
        if change == 'hidden':
            xml = xml.replace(b'<w:r>', b'<w:r><w:rPr><w:vanish/></w:rPr>', 1)
        archive.writestr(zipfile.ZipInfo('word/document.xml'), xml)
    return stream.getvalue()


@unittest.skipUnless(sys.platform == 'linux', 'The installed verifier uses Linux custody.')
class OriginalRecords(unittest.TestCase):
    def setUp(self):
        self.home = Path(self.enterContext(TemporaryDirectory()))
        self.workspace = cv.Workspace(self.home)
        self.workspace.root.mkdir(parents=True)
        self.document_db = self.workspace.root / 'career-documents.sqlite3'
        self.material_db = self.workspace.root / cv.publication.DATABASE
        goal = str(uuid4())
        self.inputs = cv.Inputs(goal, tuple(
            {'id': key, 'revision': key, 'kind': 'employment', 'contribution': wording, 'source': source,
             'confirmedAt': '2026-01-01T00:00:00Z'}
            for (wording, source), key in zip(cv.FACTS, (str(uuid4()), str(uuid4())))))
        self.seed = {'validUntil': 2000}
        self.scope = {'context': {'campaignId': str(uuid4()), 'assessmentId': str(uuid4()),
                                  'selection': {'goalId': goal, 'vacancyId': 'c'*64, 'postingIndex': 0, 'revision': 'd'*64}},
                      'publication': {'identity': {'authority': 'greenhouse', 'tenant': 'synthetic', 'postingId': '42'},
                                      'verificationId': str(uuid4()), 'title': cv.ROLE}}
        self.source = {'goalId': goal, 'listingTitle': cv.ROLE, 'postingIndex': 0}
        self.words = [cv.ROLE, *(word for word, _ in cv.FACTS)]
        self.versions = [str(uuid4()), str(uuid4())]
        self.operations = [str(uuid4()), str(uuid4())]
        self.originals = []
        for operation, kind in zip(self.operations, ('cv', 'letter')):
            facts = list(self.inputs.facts)
            refs = [{'id': fact['id'], 'revision': fact['revision']} for fact in facts]
            self.originals.append({
                'request': {'operationId': operation, **self.scope['context'], 'kind': kind, 'language': 'en',
                            'facts': [{**ref, 'wording': fact['contribution']} for ref, fact in zip(refs, facts)],
                            'narrative': None},
                'eligibility': {'goalId': goal, 'assessmentId': self.scope['context']['assessmentId'],
                                'vacancySourceIdentity': self.scope['publication']['identity'],
                                'observationRevision': self.scope['publication'], 'selectedFacts': []},
                'source': self.source, 'facts': facts,
                'paragraphs': [{'text': word, 'provenance': origin} for word, origin in zip(
                    self.words, [{'kind': 'opportunity'}, *[{'kind': 'fact', **ref} for ref in refs]])],
            })
        self.binding = self.enterContext(patch.object(files.copy, 'workspace_evidence'))
        self.verify = self.enterContext(patch.object(cv, 'verify_source', return_value=(self.scope, self.source)))
        self.enterContext(patch.object(files.time, 'time', return_value=1900))
        root = cv.observe.WORKSPACE
        self.sources = {name: cv.observe.Entry(name == root, 1, i, 0o700 if name == root else 0o600,
                        1, 200, 'a'*64, (1, str(i))) for i, name in enumerate(
                        (root, cv.observe.MATERIALS, *[root+'/'+key for key in (cv.GOAL_DB, cv.FACT_DB, *cv.SOURCE_DBS)]))}
        self.current = {**self.sources, cv.observe.MATERIALS: self.sources[cv.observe.MATERIALS]._replace(sha256='b'*64),
                        cv.observe.DOCUMENTS: cv.observe.Entry(False, 1, 40, 0o600, 1, 300, 'c'*64, (1, '40'))}
        self.workspace.snapshot = Mock(return_value=self.current)

    def save(self, drafts=None, data=None):
        for path in (self.document_db, self.material_db):
            path.unlink(missing_ok=True)
        data = data if data is not None else word_bytes(self.words)
        digest = cv.observe.digest(data)
        with closing(sqlite3.connect(self.material_db)) as reviews, closing(sqlite3.connect(self.document_db)) as docs:
            for db, app, version, tables in (
                    (reviews, 0x4b434d54, 1, (cv.publication.DATABASE_SCHEMA,)),
                    (docs, 0x4b444f43, 2, cv.saved.DOCUMENTS_SCHEMA.values())):
                db.execute(f'PRAGMA application_id={app}')
                db.execute(f'PRAGMA user_version={version}')
                for table in tables:
                    db.execute(table)
            for i, draft in enumerate(drafts or self.originals):
                operation, version, token = self.operations[i], self.versions[i], str(uuid4())
                review_digest = cv.observe.digest(cv.records.canonical([draft, digest]))
                raw = cv.records.canonical(draft)
                reviews.execute('INSERT INTO material_reviews VALUES(?,?,?,?,?,?,?,?,1)',
                    (operation, self.inputs.goal, review_digest, cv.observe.digest(raw), token, raw.decode(), data, digest))
                docs.execute('INSERT INTO document_versions VALUES(?,?,?,?,?,?,?,?,?,?,NULL)',
                    (operation, token, version, ('CV variant.docx', 'Cover letter.docx')[i], 'docx', 'document',
                     digest, len(data), data, self.versions[0] if i else None))
                docs.execute("INSERT INTO document_origins VALUES(?,'generated',?,?)", (version, operation, review_digest))
            reviews.commit()
            docs.commit()

    def read(self):
        return files.read_originals(self.workspace, self.inputs, self.seed, self.scope, self.source, self.sources)

    def test_equal_bytes_keep_distinct_originals_after_reopen(self):
        self.save()
        pair = self.read()
        self.assertEqual(self.read(), pair)
        self.assertEqual(self.binding.call_count, 2)
        self.verify.assert_called_with(self.workspace.root, self.seed, self.inputs)
        self.assertEqual([item.version for item in pair], self.versions)
        self.assertEqual([item.operation for item in pair], self.operations)
        self.assertEqual([item.kind for item in pair], ['cv','letter'])
        self.assertNotEqual(pair[0].review_digest, pair[1].review_digest)
        self.assertEqual(pair[0].digest, pair[1].digest)
        self.assertEqual(pair[1].document.duplicate_of, pair[0].version)

    def test_crossed_evidence_even_with_consistent_digests(self):
        for path, replacement in (
                (('request','assessmentId'), str(uuid4())), (('request','operationId'), self.operations[0]),
                (('request','selection','postingIndex'), False), (('request','kind'), 'cv'),
                (('request','language'), 'fr'), (('request','facts',0,'wording'), 'different'),
                (('source','listingTitle'), 'another role'), (('eligibility','selectedFacts'), ['unexpected']),
                (('paragraphs',1,'provenance','revision'), str(uuid4())), (('paragraphs',0,'text'), 'new'),
                (('facts',0,'source'), 'different'), (('authoredWording',), {})):
            drafts = deepcopy(self.originals)
            target = drafts[1]
            for key in path[:-1]:
                target = target[key]
            target[path[-1]] = replacement
            self.save(drafts)
            with self.subTest(path=path), self.assertRaises(cv.observe.Refusal):
                self.read()

    def test_wrong_document_even_with_consistent_review_and_file_digests(self):
        corrupt = bytearray(word_bytes(self.words))
        corrupt[14] ^= 1  # Local header CRC differs from the intact central directory.
        for data in (bytes(corrupt), word_bytes(self.words[::-1]), word_bytes(self.words[:-1]), word_bytes(self.words, change='hidden'),
                     word_bytes(self.words, change='_rels/.rels'), word_bytes(self.words)+b'trailing', b'not Word'):
            self.save(data=data)
            with self.assertRaises(cv.observe.Refusal):
                self.read()

    def test_reject_draft_claim_unconfirmed_or_crossed_file(self):
        for path, statement in (
                (self.material_db, cv.saved.MATERIALS_SCHEMA['cv_drafts']),
                (self.material_db, 'UPDATE material_reviews SET save_attempted=0'),
                (self.material_db, "UPDATE material_reviews SET token=operation"),
                (self.document_db, "UPDATE document_versions SET token=version_id"),
                (self.material_db, "UPDATE material_reviews SET draft_digest='bad'"),
                (self.material_db, "UPDATE material_reviews SET review_digest='bad'"),
                (self.document_db, "UPDATE document_versions SET filename='Cover letter.docx'"),
                (self.document_db, 'UPDATE document_versions SET parent_version_id=version_id'),
                (self.document_db, 'UPDATE document_versions SET duplicate_of=NULL'),
                (self.document_db, "UPDATE document_versions SET bytes=x'01'"),
                (self.document_db, 'UPDATE document_versions SET byte_length=byte_length+1'),
                (self.document_db, "UPDATE document_origins SET kind='provided', "
                                   "review_operation=NULL, review_digest=NULL WHERE rowid=2"),
                (self.document_db, "UPDATE document_origins SET review_digest='bad'"),
                (self.document_db, 'DELETE FROM document_origins WHERE rowid=2')):
            self.save()
            with closing(sqlite3.connect(path)) as db:
                db.execute(statement)
                db.commit()
            with self.subTest(statement=statement), self.assertRaises(cv.observe.Refusal):
                self.read()

    def test_cold_ownership_changes_and_expiry(self):
        self.save()
        for key in (cv.observe.MATERIALS, cv.observe.DOCUMENTS, cv.observe.WORKSPACE+'/'+cv.GOAL_DB):
            changed = {**self.current, key: self.current[key]._replace(inode=100)}
            if key == cv.observe.DOCUMENTS:
                changed[key] = changed[key]._replace(links=2)
            self.workspace.snapshot.return_value = changed
            with self.assertRaises(cv.observe.Refusal):
                self.read()
        self.workspace.snapshot.return_value = {**self.current, 'other': self.current[cv.observe.DOCUMENTS]}
        with self.assertRaises(cv.observe.Refusal):
            self.read()
        self.workspace.snapshot.side_effect = [self.current, self.sources]
        with self.assertRaises(cv.observe.Refusal):
            self.read()
        self.workspace.snapshot.side_effect = None
        self.workspace.snapshot.return_value = self.current
        self.verify.return_value = (self.scope, {})
        with self.assertRaises(cv.observe.Refusal):
            self.read()
        self.verify.return_value = (self.scope, self.source)
        self.seed['validUntil'] = 1899
        with self.assertRaises(cv.observe.Refusal):
            self.read()
