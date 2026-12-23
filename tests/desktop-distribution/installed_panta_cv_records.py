"""Read only the closed native records for the retained Panta earlier Word CV journey."""

import copy
from dataclasses import dataclass
import html
import io
import json
from pathlib import Path
import time
import zipfile
import zlib

import installed_sourced_cv_records as shared
import installed_panta_cv_publications as publications
from installed_sourced_cv_records import (MATERIALS, RecordsFailure, cold_db, compact, decode, digest_json, empty,
                                          exactly_one, expected_choices, expected_overlay, expected_paragraphs, fact_order,
                                          fields, instant, material_rows, materials_schema, native_record, ordered_fact,
                                          ordered_observation, ordered_operation, ordered_revision, ordered_selection,
                                          require, root_identity, rows, sha, snapshot_digest, valid_hash, valid_id,
                                          wording_anchor)


STORES = shared.STORES + (publications.PENDING,)
FILE_FAILURE = 'panta-cv-earlier-file'
RECORD_FAILURES = shared.RECORD_FAILURES | {publications.PUBLICATION, publications.PENDING_FAILURE,
    publications.GRANTS, publications.REQUESTS, FILE_FAILURE}

DOCUMENTS = 'career-documents.sqlite3'
VERSION_QUERY = ('SELECT operation,token,version_id,filename,format,interpretation,digest,byte_length,bytes,'
                 'duplicate_of,parent_version_id FROM document_versions')
ORIGIN_QUERY = 'SELECT version_id,kind,review_operation,review_digest FROM document_origins'
BAD_RECORD = (KeyError, TypeError, ValueError, AttributeError, IndexError, RecursionError, OSError, OverflowError)


@dataclass(frozen=True, repr=False)
class ConfirmedSnapshot:
    files: dict
    wording_operation: str
    current_operation: str
    saved_operation: str
    file_version: str
    byte_length: int
    content_digest: str
    digest: str
    root_id: tuple


def collect_snapshot(root, seed=False):
    """Use the common file fences with the separate retained Panta inventory."""
    try:
        root_id = root_identity(root)
        names = {path.name for path in root.iterdir()}
        extras = names - set(STORES)
        require(set(STORES) <= names and not (seed and extras)
                and extras <= shared.WEBKIT_DIRS | {'hsts-storage.sqlite'}, 'sourced-cv-inventory')
        shared.webkit_inventory(root, extras)
        files = {name: shared.read_file(root / name) for name in STORES}
        require(names == {path.name for path in root.iterdir()}, 'sourced-cv-cold')
        check_snapshot_identity(root, files, root_id)
        return files
    except (OSError, RuntimeError):
        raise RecordsFailure('sourced-cv-inventory') from None


def check_snapshot_identity(root, files, root_id):
    require(root_identity(root) == root_id and all(file.identity == shared.file_identity((root / name).lstat())
            for name, file in files.items()), 'sourced-cv-drift')
    require({path.name for path in root.iterdir()} - set(STORES) <= shared.WEBKIT_DIRS | {'hsts-storage.sqlite'},
            'sourced-cv-inventory')


def ordered_binding(value):
    binding = fields(value, ('scope', 'draftId'), 'sourced-cv-seed')
    require(valid_id(binding['draftId']), 'sourced-cv-seed')
    scope = fields(binding['scope'], ('context', 'publication'), 'sourced-cv-seed')
    context = fields(scope['context'], ('pantaContextId', 'assessmentId', 'selection'), 'sourced-cv-seed')
    require(valid_id(context['pantaContextId']) and valid_id(context['assessmentId']), 'sourced-cv-seed')
    context['selection'] = ordered_selection(context['selection'])
    scope['context'] = context
    scope['publication'] = ordered_observation(scope['publication'])
    binding['scope'] = scope
    return binding


def checked_seed_receipt(seed, now=None):
    try:
        now = int(time.time()) if now is None else now
        keys = ('schema', 'goalId', 'goalTitle', 'chosen', 'namesake', 'validUntil', 'binding', 'root',
                'rootContentDigest', 'facts', 'letter')
        fields(seed, keys, 'sourced-cv-seed')
        goal = seed['goalId']
        require(seed['schema'] == 'installed-panta-sourced-cv-seed-v1' and seed['goalTitle'] == shared.GOAL
                and valid_id(goal) and valid_hash(seed['rootContentDigest']), 'sourced-cv-seed')
        chosen, namesake = seed['chosen'], seed['namesake']
        chosen_ids = publications.check_publication(chosen, goal, publications.POSTINGS['chosen'], now)
        namesake_ids = publications.check_publication(namesake, goal, publications.POSTINGS['namesake'], now)
        require(chosen['selection'] != namesake['selection'] and not set(chosen_ids) & set(namesake_ids)
                and chosen['observation']['observedAt'] >= namesake['observation']['observedAt'], publications.PUBLICATION)
        expiries = [seed[name][key] for name in publications.POSTINGS for key in publications.EXPIRIES]
        require(type(seed['validUntil']) is int and seed['validUntil'] == min(expiries), publications.GRANTS)
        binding = ordered_binding(seed['binding'])
        context = {'pantaContextId': chosen['pantaContextId'], 'assessmentId': chosen['assessmentId'],
                   'selection': chosen['selection']}
        publications.same_record(binding['scope'], {'context': context, 'publication': chosen['observation']}, publications.PUBLICATION)
        root = ordered_operation(seed['root'])
        require(type(seed['facts']) is list and len(seed['facts']) == 2, 'sourced-cv-facts')
        for fact, source in zip(seed['facts'], shared.SOURCES):
            ordered_fact(fact)
            require((fact['kind'], fact['source'], fact['contribution']) == ('employment', source, shared.CONTRIBUTION), 'sourced-cv-facts')
        fields(seed['letter'], ('operation', 'file'), 'sourced-cv-letter')
        letter = ordered_operation(seed['letter']['operation'])
        file = fields(seed['letter']['file'], ('fileVersionId', 'filename', 'format', 'interpretation', 'contentDigest',
                                             'byteLength', 'duplicateOf', 'parentVersionId'), 'sourced-cv-letter')
        require(valid_id(file['fileVersionId']) and valid_hash(file['contentDigest'])
                and type(file['byteLength']) is int and 0 < file['byteLength'] <= shared.MAX_FILE
                and (file['filename'], file['format'], file['interpretation'], file['duplicateOf'], file['parentVersionId']) ==
                ('Cover letter.docx', 'docx', 'document', None, None), 'sourced-cv-letter')
        ids = [goal, binding['draftId'], root['operationId'], letter['operationId'], file['fileVersionId'],
               *[fact['id'] for fact in seed['facts']], *chosen_ids, *namesake_ids]
        require(len(set(ids)) == len(ids), 'sourced-cv-seed')
    except BAD_RECORD:
        raise RecordsFailure('sourced-cv-seed') from None


def check_draft(db, seed, count, head):
    binding = ordered_binding(seed['binding'])
    scope = binding['scope']
    draft_id, context_digest, scope_digest, raw, root, actual_head = exactly_one(db, 'SELECT id,context_key,scope_key,scope,root,head FROM cv_drafts')
    require((draft_id, context_digest, scope_digest, root, actual_head) == (binding['draftId'], digest_json(scope['context']),
            digest_json(scope), seed['root']['operationId'], head), 'sourced-cv-revision')
    native_record(raw, scope)
    actual = rows(db, 'SELECT operation,draft,ordinal,record FROM cv_draft_revisions ORDER BY ordinal', count)
    require(len(actual) == count, 'sourced-cv-revision')
    revisions = []
    overlay_digest = digest_json(expected_overlay(seed))
    for ordinal, (operation, owner, index, raw) in enumerate(actual, 1):
        revision = ordered_revision(decode(raw))
        native_record(raw, revision)
        parent = revisions[-1]['operation'] if revisions else None
        expected_order = fact_order(seed['facts'][::-1] if ordinal in (2, 3) else seed['facts'])
        require((operation, owner, index, revision['ordinal'], revision['parent'], revision['order']) ==
                (revision['operation']['operationId'], draft_id, ordinal, ordinal, parent, expected_order), 'sourced-cv-revision')
        if ordinal == 1:
            require(revision['operation'] == seed['root'], 'sourced-cv-revision')
        else:
            require(instant(revisions[-1]['savedAt']) < instant(revision['savedAt']), 'sourced-cv-revision')
        if ordinal <= 2:
            require('authoredWordingDigest' not in revision, 'sourced-cv-revision')
        else:
            require(revision.get('authoredWordingDigest') == overlay_digest, 'sourced-cv-revision')
        revisions.append(revision)
    operations = {revision['operation']['operationId'] for revision in revisions}
    require(len(operations) == count and revisions[-1]['operation']['operationId'] == head, 'sourced-cv-revision')
    return revisions


def check_order_receipt(raw, digest, outcome, seed, parent, child, request_id):
    try:
        disallowed = {seed['root']['operationId'], parent['operation']['operationId'], child['operation']['operationId']}
        require(valid_id(request_id) and request_id not in disallowed, 'sourced-cv-order-receipt')
        expected = {'binding': ordered_binding(seed['binding']), 'requestId': request_id,
                    'parent': ordered_operation(parent['operation']), 'order': child['order'], 'intent': {'kind': 'reorder'}}
        native_record(raw, expected)
        require(digest == digest_json(expected), 'sourced-cv-order-receipt')
        native_record(outcome, {'state': 'committed', 'revision': ordered_revision(child)})
    except (RecordsFailure, *BAD_RECORD):
        raise RecordsFailure('sourced-cv-order-receipt') from None


def check_wording_receipt(raw, digest, outcome, seed, second, third, content):
    try:
        expected = {'request': {'binding': ordered_binding(seed['binding']),
                                'requestId': third['operation']['operationId'],
                                'parent': ordered_operation(second['operation']), 'target': wording_anchor(seed),
                                'proposed': shared.PROPOSAL},
                    'root': ordered_operation(seed['root']),
                    'source': {'fact': ordered_fact(seed['facts'][0]), 'originalSourceLine': 3,
                               'originalText': shared.SENTENCE, 'effectiveText': shared.SENTENCE},
                    'actor': 'Local editor', 'candidate': ordered_operation(third['operation']), 'contentDigest': content}
        native_record(raw, expected)
        require(digest == digest_json(expected), 'sourced-cv-wording-receipt')
        native_record(outcome, {'state': 'committed', 'revision': ordered_operation(third['operation'])})
    except (RecordsFailure, *BAD_RECORD):
        raise RecordsFailure('sourced-cv-wording-receipt') from None


def baseline_material(row, seed, eligibility, source, kind, expected_operation):
    chosen = seed['chosen']
    require(row[0] == expected_operation['operationId'] and row[2] == expected_operation['reviewDigest'], 'sourced-cv-material')
    # Eligibility is a serde_json::Value inside the typed material record. Its
    # map representation may preserve insertion order or sort keys. Require its
    # complete typed evidence and one of those canonical native representations.
    stored_eligibility = decode(row[5])['eligibility']
    publications.same_record(stored_eligibility, eligibility, 'sourced-cv-material')
    ordered = compact(eligibility)
    sorted_keys = json.dumps(eligibility, ensure_ascii=False, allow_nan=False, separators=(',', ':'), sort_keys=True)
    require(compact(stored_eligibility) in (ordered, sorted_keys), 'sourced-cv-material')
    expected = {'request': {'operationId': row[0], 'pantaContextId': chosen['pantaContextId'],
                            'assessmentId': chosen['assessmentId'], 'selection': ordered_selection(chosen['selection']),
                            'kind': kind, 'language': 'en', 'facts': expected_choices(seed['facts']), 'narrative': None},
                'eligibility': stored_eligibility, 'source': source, 'facts': [ordered_fact(fact) for fact in seed['facts']],
                'paragraphs': expected_paragraphs(seed['facts'])}
    return native_record(row[5], expected)


def check_changed_material(row, seed, revision, base):
    ordinal = revision['ordinal']
    expected = copy.deepcopy(base)
    facts = seed['facts'][::-1] if ordinal in (2, 3) else seed['facts']
    expected['request']['operationId'] = row[0]
    expected['request']['facts'] = expected_choices(facts)
    expected['facts'] = [ordered_fact(fact) for fact in facts]
    expected['paragraphs'] = expected_paragraphs(facts, revised=ordinal >= 3)
    if ordinal >= 3:
        expected['authoredWording'] = expected_overlay(seed)
    native_record(row[5], expected)
    require(row[2] == revision['operation']['reviewDigest'] and row[8] == (1 if ordinal == 3 else 0), 'sourced-cv-material')


def check_native_docx(raw, texts):
    """Require the complete native Word body so nested or hidden content cannot escape the paragraph read."""
    reason = 'sourced-cv-docx'
    try:
        require(shared.docx_text(raw) == texts, reason)
        with zipfile.ZipFile(io.BytesIO(raw)) as archive:
            entries = archive.infolist()
            names = ('[Content_Types].xml', '_rels/.rels', 'word/styles.xml',
                     'word/_rels/document.xml.rels', 'word/document.xml')
            require(tuple(entry.filename for entry in entries) == names and
                    all(entry.compress_type == zipfile.ZIP_STORED and not entry.flag_bits & 1 for entry in entries), reason)
            document = archive.read('word/document.xml')
        start = ('<?xml version="1.0" encoding="UTF-8"?><w:document '
                 'xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>')
        end = ('<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1440" w:right="1440" '
               'w:bottom="1440" w:left="1440"/></w:sectPr></w:body></w:document>')
        paragraphs = []
        for ordinal, text in enumerate(texts):
            style = 'Title' if ordinal == 0 else 'Normal'
            escaped = html.escape(text, quote=False)
            paragraphs.append(f'<w:p><w:pPr><w:pStyle w:val="{style}"/></w:pPr><w:r>'
                              f'<w:t xml:space="preserve">{escaped}</w:t></w:r></w:p>')
        require(document == (start + ''.join(paragraphs) + end).encode('utf-8'), reason)
    except (zipfile.BadZipFile, KeyError, RuntimeError, EOFError, ValueError, zlib.error, OSError):
        raise RecordsFailure(reason) from None


def check_material_docx(row):
    draft = decode(row[5])
    check_native_docx(row[6], [paragraph['text'] for paragraph in draft['paragraphs']])


def read_documents(file, count):
    with cold_db(file) as db:
        shared.header(db, 0x4b444f43, (2,))
        shared.tables(db, ('document_versions', 'document_origins'))
        publications.schema_objects(db, {('table', 'document_versions'), ('table', 'document_origins')})
        versions = rows(db, VERSION_QUERY, count)
        origins = rows(db, ORIGIN_QUERY, count)
        require(len(versions) == len(origins) == count, FILE_FAILURE)
        return versions, origins


def check_claimed_document(claim, version, origin, material, seed, revision, observed_version, observed_length):
    operation = revision['operation']
    require(revision['ordinal'] == 3 and claim == (operation['operationId'], seed['binding']['draftId'],
            operation['reviewDigest']), FILE_FAILURE)
    require(valid_id(observed_version) and type(observed_length) is int and 0 < observed_length <= shared.MAX_FILE,
            FILE_FAILURE)
    require(material[0] == operation['operationId'] and material[2] == operation['reviewDigest']
            and material[8] == 1, FILE_FAILURE)
    require(version == (operation['operationId'], material[4], observed_version, 'CV variant.docx', 'docx', 'document',
            material[7], observed_length, material[6], None, None) and observed_length == len(material[6]), FILE_FAILURE)
    require(origin == (observed_version, 'generated', operation['operationId'], operation['reviewDigest']), FILE_FAILURE)


def read_seed(root: Path, receipt: dict) -> shared.SeedSnapshot:
    try:
        now = int(time.time())
        seed = copy.deepcopy(receipt)
        checked_seed_receipt(seed, now)
        root_id = root_identity(root)
        files = collect_snapshot(root, seed=True)
        shared.check_goals_and_facts(files, seed)
        for filename, names in (('goals.sqlite3', {'goals'}), ('career-profile.sqlite3', {'profile_facts', 'profile_receipts'})):
            with cold_db(files[filename]) as db:
                publications.schema_objects(db, {('table', name) for name in names})
        eligibility, source = publications.check_publications(files, seed, now)
        with cold_db(files[MATERIALS]) as db:
            materials_schema(db, 2)
            empty(db, 'cv_order_saves')
            empty(db, 'cv_draft_file_claims')
            records = material_rows(db, seed['goalId'], 2)
            base_row = records[seed['root']['operationId']]
            letter_row = records[seed['letter']['operation']['operationId']]
            base = baseline_material(base_row, seed, eligibility, source, 'cv', seed['root'])
            require(base_row[7] == seed['rootContentDigest'] and base_row[8] == 0, 'sourced-cv-material')
            baseline_material(letter_row, seed, eligibility, source, 'letter', seed['letter']['operation'])
            for row in records.values():
                check_material_docx(row)
            first = check_draft(db, seed, 1, seed['root']['operationId'])[0]
            require(len({row[4] for row in records.values()}) == len(records), 'sourced-cv-material')
            require(all(instant(fact['confirmedAt']) <= instant(first['savedAt']) for fact in seed['facts'])
                    and instant(first['savedAt']).timestamp() < seed['validUntil'], 'sourced-cv-revision')
        read_documents(files[DOCUMENTS], 1)
        shared.check_letter(files, letter_row, seed)
        check_snapshot_identity(root, files, root_id)
        return shared.SeedSnapshot(seed, files, records, first, base, snapshot_digest(files), root_id)
    except BAD_RECORD:
        raise RecordsFailure('sourced-cv-seed') from None


def read_confirmed(root: Path, seed: shared.SeedSnapshot, file_version, file_bytes) -> ConfirmedSnapshot:
    try:
        require(root_identity(root) == seed.root_id, 'sourced-cv-drift')
        files = collect_snapshot(root)
        changed = (MATERIALS, DOCUMENTS)
        require(all(files[name] == seed.files[name] for name in STORES if name not in changed)
                and all(files[name].identity[:5] == seed.files[name].identity[:5] for name in changed), 'sourced-cv-drift')
        receipt = seed.receipt
        with cold_db(files[MATERIALS]) as db:
            materials_schema(db, 4)
            for table in ('letter_draft_revisions', 'letter_draft_saves'):
                empty(db, table)
            head, = exactly_one(db, 'SELECT head FROM cv_drafts')
            first, second, third, fourth = check_draft(db, receipt, 4, head)
            require(first == seed.first and instant(fourth['savedAt']).timestamp() < receipt['validUntil']
                    and time.time() < receipt['validUntil'], publications.GRANTS)
            current = material_rows(db, receipt['goalId'], 5)
            require(all(current[op] == row for op, row in seed.rows.items()) and
                    len({row[4] for row in current.values()}) == len(current), 'sourced-cv-drift')
            require(set(current) == {receipt['letter']['operation']['operationId'],
                    *[revision['operation']['operationId'] for revision in (first, second, third, fourth)]}, 'sourced-cv-material')
            for revision in (second, third, fourth):
                row = current[revision['operation']['operationId']]
                check_changed_material(row, receipt, revision, seed.base)
                check_material_docx(row)
            saved_operation = third['operation']['operationId']
            saved = current[saved_operation]
            wording_id, draft, digest, raw, outcome = exactly_one(db, 'SELECT request,draft,review_digest,record,outcome FROM cv_wording_saves')
            require(wording_id == saved_operation and draft == receipt['binding']['draftId'], 'sourced-cv-wording-receipt')
            check_wording_receipt(raw, digest, outcome, receipt, second, third, saved[7])
            admissions = rows(db, 'SELECT admission,request,draft,payload_digest,record,outcome FROM cv_order_saves ORDER BY admission', 2)
            require(len(admissions) == 2, 'sourced-cv-order-receipt')
            request_ids = set()
            for index, (admitted, request_id, draft, digest, raw, outcome) in enumerate(admissions, 1):
                require(admitted == index and draft == receipt['binding']['draftId'] and request_id not in request_ids
                        and request_id not in current, 'sourced-cv-order-receipt')
                request_ids.add(request_id)
                parent, child = (first, second) if index == 1 else (third, fourth)
                check_order_receipt(raw, digest, outcome, receipt, parent, child, request_id)
            claim = exactly_one(db, 'SELECT operation,draft,review_digest FROM cv_draft_file_claims')
        letter_versions, letter_origins = read_documents(seed.files[DOCUMENTS], 1)
        versions, origins = read_documents(files[DOCUMENTS], 2)
        require(letter_versions[0] in versions and letter_origins[0] in origins, 'sourced-cv-letter')
        version, = [value for value in versions if value != letter_versions[0]]
        origin, = [value for value in origins if value != letter_origins[0]]
        check_claimed_document(claim, version, origin, saved, receipt, third, file_version, file_bytes)
        expected_text = [shared.TITLE, shared.SENTENCE, shared.SENTENCE, shared.SENTENCE, shared.PROPOSAL]
        check_native_docx(version[8], expected_text)
        require(sha(version[8]) == version[6], FILE_FAILURE)
        check_snapshot_identity(root, files, seed.root_id)
        return ConfirmedSnapshot(files, wording_id, head, saved_operation, file_version, file_bytes, saved[7],
                                 snapshot_digest(files), seed.root_id)
    except BAD_RECORD:
        raise RecordsFailure('sourced-cv-revision') from None


def read_history(root: Path, confirmed: ConfirmedSnapshot) -> str:
    try:
        require(root_identity(root) == confirmed.root_id, 'sourced-cv-drift')
        files = collect_snapshot(root)
        require(files == confirmed.files and snapshot_digest(files) == confirmed.digest, 'sourced-cv-drift')
        check_snapshot_identity(root, files, confirmed.root_id)
        return confirmed.digest
    except BAD_RECORD:
        raise RecordsFailure('sourced-cv-inventory') from None
