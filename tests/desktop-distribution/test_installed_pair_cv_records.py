"""Synthetic closed-store controls for the same-revision installed CV pair."""

from contextlib import closing
import io
from pathlib import Path
import sqlite3
import tempfile
import unittest
from unittest.mock import patch
import zipfile

import installed_pair_cv_docx as word
import installed_pair_cv_records as pair
import installed_panta_cv_records as panta
import installed_sourced_cv_records as shared
from installed_sourced_cv_records import compact, digest_json, sha
from test_installed_panta_cv_records import NOW, chain, renewal_request, seed
from test_installed_sourced_cv_records import uid, word_receipt


def plain_body(texts):
    opening = f'<?xml version="1.0" encoding="UTF-8"?><w:document xmlns:w="{word.WORD}"><w:body>'
    lines = ''.join(f'<w:p><w:pPr><w:pStyle w:val="{style}"/></w:pPr><w:r>'
                    f'<w:t xml:space="preserve">{value}</w:t></w:r></w:p>'
                    for style, value in zip(['Title', 'Normal', 'Normal', 'Normal', 'Normal'], texts))
    return opening + lines + f'<w:sectPr>{word.PAGE}</w:sectPr></w:body></w:document>'


def two_columns():
    # Independent example with the section boundary on the opening line.
    xml = plain_body((shared.TITLE, shared.SENTENCE, shared.SENTENCE, shared.SENTENCE, shared.PROPOSAL))
    xml = xml[xml.index('<w:document '):].replace('w:val="Title"', 'w:val="Normal"')
    xml = xml.replace(f'<w:sectPr>{word.PAGE}</w:sectPr>',
                      f'<w:sectPr><w:type w:val="continuous"/>{word.PAGE}'
                      '<w:cols w:space="360" w:num="2" w:equalWidth="0"><w:col w:w="4333" w:space="360"/>'
                      '<w:col w:w="4333" w:space="0"/></w:cols></w:sectPr>')
    return xml.replace('</w:pPr>', f'<w:sectPr>{word.PAGE}<w:cols w:num="1"/></w:sectPr></w:pPr>', 1)


def archive(body, graphical=True, extra=False, relationship=None):
    target = io.BytesIO()
    with zipfile.ZipFile(target, 'w') as package:
        package.writestr('[Content_Types].xml', word.TYPES)
        package.writestr('_rels/.rels', word.relationship('officeDocument', 'word/document.xml'))
        package.writestr('word/styles.xml', word.GRAPHICAL_STYLES if graphical else word.PLAIN_STYLES)
        package.writestr('word/_rels/document.xml.rels', relationship or word.relationship('styles', 'styles.xml'))
        package.writestr('word/document.xml', body)
        if extra:
            package.writestr('word/media/cv-photo.png', b'not part of either document')
    return target.getvalue()


def store(file, db):
    db.commit()
    file.write_bytes(db.serialize())
    file.chmod(0o600)


def insert(db, table, row):
    db.execute(f'INSERT INTO {table} VALUES ({",".join("?" for _ in row)})', row)


def add_material(db, receipt, ordinal, operation, kind='cv'):
    facts = receipt['facts'][::-1] if ordinal in (2, 3) else receipt['facts']
    paragraphs = shared.expected_paragraphs(facts, revised=ordinal >= 3)
    draft = {'request': {'operationId': operation['operationId'], **receipt['binding']['scope']['context'],
                         'facts': shared.expected_choices(facts),
                         'kind': kind, 'narrative': None},
             'facts': facts, 'paragraphs': paragraphs}
    if ordinal >= 3:
        draft['authoredWording'] = shared.expected_overlay(receipt)
    raw = archive(plain_body([line['text'] for line in paragraphs]), False)
    operation['reviewDigest'] = digest_json([draft, sha(raw)])
    row = (operation['operationId'], receipt['goalId'], operation['reviewDigest'], digest_json(draft), uid(70 + ordinal),
           compact(draft), raw, sha(raw), int(ordinal == 3))
    insert(db, 'material_reviews', row)
    return row


def add_document(db, row, version, name):
    op, _, review, _, token, _, raw, digest, _ = row
    insert(db, 'document_versions', (op, token, version, name, 'docx', 'document', digest, len(raw), raw, None, None))
    insert(db, 'document_origins', (version, 'generated', op, review))


def example(root):
    # This fixture starts at the boundary after the separate Panta seed reader.
    # It never invokes a producer or opens an application database.
    receipt = seed()
    first, second, third, fourth = chain(receipt)
    first['operation'] = receipt['root']
    second['parent'] = first['operation']
    draft_id, scope = receipt['binding']['draftId'], receipt['binding']['scope']
    for name in panta.STORES:
        (root / name).write_bytes(b'unchanged')
        (root / name).chmod(0o600)
    with closing(sqlite3.connect(':memory:')) as db, closing(sqlite3.connect(':memory:')) as docs:
        db.executescript("""
            PRAGMA application_id=0x4b434d54;
            PRAGMA user_version=2;
            CREATE TABLE material_reviews(operation,goal,review_digest,draft_digest,token,record,docx,content_digest,save_attempted);
            CREATE TABLE cv_drafts(id,context_key,scope_key,scope,root,head);
            CREATE TABLE cv_draft_revisions(operation,draft,ordinal,record);
            CREATE TABLE cv_order_saves(admission,request,draft,payload_digest,record,outcome);
            CREATE TABLE cv_draft_file_claims(operation,draft,review_digest);
        """)
        docs.executescript("""
            PRAGMA application_id=0x4b444f43;
            PRAGMA user_version=2;
            CREATE TABLE document_versions(operation,token,version_id,filename,format,interpretation,digest,byte_length,
                                           bytes,duplicate_of,parent_version_id);
            CREATE TABLE document_origins(version_id,kind,review_operation,review_digest);
        """)
        letter = add_material(db, receipt, 0, receipt['letter']['operation'], 'letter')
        add_document(docs, letter, uid(43), 'Cover letter.docx')
        original = add_material(db, receipt, 1, first['operation'])
        for revision in (third, fourth):
            revision['authoredWordingDigest'] = digest_json(shared.expected_overlay(receipt))
        insert(db, 'cv_drafts', (draft_id, digest_json(scope['context']), digest_json(scope), compact(scope),
                                 uid(41), uid(41)))
        insert(db, 'cv_draft_revisions', (uid(41), draft_id, 1, compact(first)))
        store(root / pair.MATERIALS, db)
        store(root / pair.DOCUMENTS, docs)
        files = panta.collect_snapshot(root, seed=True)
        start = shared.SeedSnapshot(receipt, files, {uid(41): original, uid(42): letter}, first,
                                    shared.decode(original[5]), shared.snapshot_digest(files), shared.root_identity(root))

        # The catalogue is a set. SQLite needs its table before the index.
        for statement in sorted(pair.ADDITIONS, key=lambda sql: (sql.startswith('CREATE INDEX'), sql)):
            db.execute(statement)
        db.execute('PRAGMA user_version=6')
        db.execute('UPDATE cv_drafts SET head=?', (uid(57),))
        for revision in (second, third, fourth):
            value = add_material(db, receipt, revision['ordinal'], revision['operation'])
            if revision is third:
                saved = value
            insert(db, 'cv_draft_revisions', (value[0], draft_id, revision['ordinal'], compact(revision)))
        for index, (parent, child) in enumerate(((first, second), (third, fourth)), 1):
            request = renewal_request(receipt, uid(60 + index), parent, child)
            insert(db, 'cv_order_saves', (index, request['requestId'], draft_id, digest_json(request), compact(request),
                                          compact({'state': 'committed', 'revision': child})))
        wording = word_receipt(receipt, second, third, saved[7])
        insert(db, 'cv_wording_saves', (uid(56), draft_id, digest_json(wording), compact(wording),
                                        compact({'state': 'committed', 'revision': third['operation']})))
        insert(db, 'cv_draft_file_claims', (uid(56), draft_id, saved[2]))
        add_document(docs, saved, uid(81), 'CV variant.docx')

        graph = archive(two_columns())
        material_id = [start.root_id[:2], files[pair.MATERIALS].identity[:2]]
        document_id = [start.root_id[:2], files[pair.DOCUMENTS].identity[:2]]
        composition = {'binding': receipt['binding'], 'root': receipt['root'], 'revision': third['operation'],
                       'layout': {'profile': 'two_columns_v1', 'widths': 'equal', 'startNext': None}}
        frozen = {'version': 1, 'requestId': uid(83), 'composition': composition, 'photo': 'off',
                  'draft': shared.decode(saved[5]), 'parent': second['operation'], 'materials': material_id,
                  'token': uid(84), 'filename': 'CV variant.docx', 'byteLength': len(graph), 'contentDigest': sha(graph)}
        digest = digest_json(['retained-graphical-cv-review-v1', frozen])
        claim = {'operation': {'operationId': uid(83), 'reviewDigest': digest}, 'actor': uid(85),
                 'materials': material_id, 'initialDocuments': document_id, 'execution': document_id}
        result = {'fileVersionId': uid(82), 'filename': 'CV variant.docx', 'format': 'docx', 'interpretation': 'document',
                  'contentDigest': sha(graph), 'byteLength': len(graph), 'duplicateOf': None, 'parentVersionId': None}
        insert(db, 'graphical_cv_reviews', (uid(83), receipt['goalId'], digest, compact(frozen), graph,
                                             compact(claim), compact(result)))
        add_document(docs, (uid(83), None, digest, None, uid(84), None, graph, sha(graph), None),
                     uid(82), 'CV variant.docx')
        store(root / pair.MATERIALS, db)
        store(root / pair.DOCUMENTS, docs)
    return start, (uid(81), len(saved[6]), uid(82), len(graph), sha(graph))


class PairControls(unittest.TestCase):
    def setUp(self):
        scope = tempfile.TemporaryDirectory()
        self.addCleanup(scope.cleanup)
        self.root = Path(scope.name).resolve()
        self.seed, self.observed = example(self.root)

    def read(self, *values):
        with patch('installed_pair_cv_records.time.time', return_value=NOW + 15):
            return pair.read_confirmed(self.root, self.seed, *(values or self.observed))

    def test_exact_pair_survives_an_unchanged_return_only(self):
        result = self.read()
        self.assertEqual((result.saved_operation, result.current_operation, result.graphical_operation),
                         (uid(56), uid(57), uid(83)))
        self.assertEqual((result.file_version, result.byte_length, result.graphical_version,
                          result.graphical_bytes, result.graphical_digest), self.observed)
        self.assertEqual(pair.read_history(self.root, result), result.digest)
        with self.assertRaises(TypeError):
            result.files['extra'] = None
        (self.root / 'career-profile.sqlite3').write_bytes(b'changed')
        with self.assertRaises(pair.RecordsFailure):
            pair.read_history(self.root, result)

    def test_observed_versions_lengths_and_digest_are_required(self):
        for index, value in [(0, uid(82)), (0, uid(88)), (1, True), (2, uid(81)), (2, uid(83)),
                             (2, uid(88)), (3, 5), (3, 8.0), (4, '0' * 64)]:
            observed = list(self.observed)
            observed[index] = value
            with self.subTest(index=index, value=value), self.assertRaises(pair.RecordsFailure):
                self.read(*observed)

    def reject_changes(self, filename, changes):
        file = self.root / filename
        source = file.read_bytes()
        for change in changes:
            with closing(sqlite3.connect(':memory:')) as db:
                db.deserialize(source)
                db.execute(change)
                store(file, db)
            with self.subTest(change=change), self.assertRaises(pair.RecordsFailure):
                self.read()

    def test_exact_schema_source_claim_and_receipt(self):
        self.reject_changes(pair.MATERIALS, (
            'PRAGMA user_version=7', 'CREATE TABLE unexpected(id)', 'DROP INDEX graphical_cv_reviews_by_goal',
            'ALTER TABLE graphical_cv_reviews ADD COLUMN path TEXT', 'DELETE FROM graphical_cv_reviews',
            'DELETE FROM cv_draft_file_claims', 'DELETE FROM cv_order_saves WHERE admission=2',
            'UPDATE graphical_cv_reviews SET claim=NULL', 'UPDATE graphical_cv_reviews SET receipt=NULL',
            "UPDATE graphical_cv_reviews SET review_digest=lower(hex(zeroblob(32)))",
            "UPDATE graphical_cv_reviews SET record=replace(record,'equal','wider_left')",
            "UPDATE graphical_cv_reviews SET record=replace(record,'off','on')",
            "UPDATE graphical_cv_reviews SET claim=replace(claim,'execution','extra')",
            f"UPDATE graphical_cv_reviews SET receipt=replace(receipt,'{uid(82)}','{uid(81)}')",
            f"UPDATE graphical_cv_reviews SET record=replace(record,'{uid(56)}','{uid(57)}')",
        ))

    def test_extra_missing_crossed_and_relabelled_versions(self):
        self.reject_changes(pair.DOCUMENTS, (
            'DELETE FROM document_versions', 'INSERT INTO document_versions SELECT * FROM document_versions LIMIT 1',
            f"UPDATE document_versions SET filename='Other.docx' WHERE version_id='{uid(43)}'",
            f"UPDATE document_versions SET byte_length=7 WHERE version_id='{uid(81)}'",
            f"UPDATE document_versions SET version_id='{uid(99)}' WHERE version_id='{uid(82)}'",
            f"UPDATE document_versions SET bytes=x'01' WHERE version_id='{uid(82)}'",
            f"UPDATE document_versions SET token='{uid(73)}' WHERE version_id='{uid(82)}'",
            f"UPDATE document_origins SET review_operation='{uid(56)}' WHERE version_id='{uid(82)}'",
        ))

    def test_no_hidden_text_image_relationship_or_alternate_column_shape(self):
        body = two_columns()
        for damaged in (archive(body.replace('4333', '5070')), archive(body.replace(shared.PROPOSAL, shared.SENTENCE)),
                        archive(body.replace('<w:r>', '<w:r><w:vanish/>', 1)), archive(body, extra=True),
                        archive(body, relationship='<Relationships/>'), archive(body) + b'data',
                        archive(plain_body(word.WORDS), False)):
            with self.assertRaises(pair.RecordsFailure):
                word.check_word(damaged, graphical=True)
        with self.assertRaises(pair.RecordsFailure):
            word.check_word(archive(body), graphical=False)
