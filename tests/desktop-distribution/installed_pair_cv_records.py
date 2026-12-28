"""Verify the closed retained CV stores between two independent installed processes."""

from dataclasses import dataclass
from pathlib import Path
import time
from types import MappingProxyType
from typing import Mapping

import installed_pair_cv_docx as word
import installed_panta_cv_records as panta
import installed_sourced_cv_records as shared
from installed_panta_cv_records import DOCUMENTS, read_history, read_seed
from installed_sourced_cv_records import (
    MATERIALS, RecordsFailure, cold_db, decode, digest_json, exactly_one, native_record, require, rows,
    sha, valid_hash, valid_id,
)


REVIEW = 'pair-cv-review'
CLAIM = 'pair-cv-claim'
VERSION = 'pair-cv-version'
RECORD_FAILURES = panta.RECORD_FAILURES | {word.FAILURE, REVIEW, CLAIM, VERSION}
FILENAME = 'CV variant.docx'
LAYOUT = {'profile': 'two_columns_v1', 'widths': 'equal', 'startNext': None}


@dataclass(frozen=True, repr=False)
class ConfirmedSnapshot:
    files: Mapping[str, shared.ClosedFile]
    root_id: tuple
    digest: str
    saved_operation: str
    current_operation: str
    graphical_operation: str
    graphical_review_digest: str
    file_version: str
    byte_length: int
    content_digest: str
    graphical_version: str
    graphical_bytes: int
    graphical_digest: str


# Preserve all original schema definitions. Only the deliberate authored edits
# and first graphical review may extend the seed's version 2 catalogue.
ADDITIONS = {
    'CREATE TABLE cv_wording_saves(request TEXT PRIMARY KEY NOT NULL,draft TEXT NOT NULL,'
    'review_digest TEXT NOT NULL,record TEXT NOT NULL,outcome TEXT NOT NULL) STRICT',
    'CREATE TABLE letter_draft_revisions(revision TEXT PRIMARY KEY NOT NULL,original TEXT NOT NULL,'
    'ordinal INTEGER NOT NULL CHECK(ordinal>0),record TEXT NOT NULL,digest TEXT NOT NULL,UNIQUE(original,ordinal)) STRICT',
    'CREATE TABLE letter_draft_saves(admission INTEGER PRIMARY KEY,request TEXT NOT NULL UNIQUE,'
    'original TEXT NOT NULL,intent TEXT NOT NULL,outcome TEXT NOT NULL) STRICT',
    'CREATE TABLE letter_file_claims(request TEXT PRIMARY KEY NOT NULL,original TEXT NOT NULL,revision TEXT NOT NULL,'
    'frozen TEXT NOT NULL,binding_digest TEXT NOT NULL,docx BLOB NOT NULL,executor TEXT,receipt TEXT,'
    'CHECK(receipt IS NULL OR executor IS NOT NULL)) STRICT',
    'CREATE TABLE graphical_cv_reviews(operation TEXT PRIMARY KEY NOT NULL,goal TEXT NOT NULL,'
    'review_digest TEXT NOT NULL,record TEXT NOT NULL,docx BLOB NOT NULL,claim TEXT,receipt TEXT) STRICT',
    'CREATE INDEX graphical_cv_reviews_by_goal ON graphical_cv_reviews(goal,operation DESC)',
}


def catalogue(db):
    definitions = rows(db, 'SELECT sql FROM sqlite_schema WHERE sql IS NOT NULL')
    require(len(set(definitions)) == len(definitions), 'sourced-cv-schema')
    return {entry for entry, in definitions}


def check_schema(db, original):
    shared.header(db, 0x4b434d54, (6,))
    require(catalogue(db) == original | ADDITIONS, 'sourced-cv-schema')
    for table in ('letter_draft_revisions', 'letter_draft_saves', 'letter_file_claims'):
        shared.empty(db, table)


def checked_revisions(db, seed):
    receipt = seed.receipt
    head, = exactly_one(db, 'SELECT head FROM cv_drafts')
    first, second, third, fourth = panta.check_draft(db, receipt, 4, head)
    require(first == seed.first and shared.instant(fourth['savedAt']).timestamp() < receipt['validUntil']
            and time.time() < receipt['validUntil'], panta.publications.GRANTS)
    current = shared.material_rows(db, receipt['goalId'], 5)
    require(all(current[op] == row for op, row in seed.rows.items())
            and len({row[4] for row in current.values()}) == len(current), 'sourced-cv-drift')
    require(set(current) == {receipt['letter']['operation']['operationId'],
                             *[r['operation']['operationId'] for r in (first, second, third, fourth)]},
            'sourced-cv-material')
    for revision in (second, third, fourth):
        row = current[revision['operation']['operationId']]
        panta.check_changed_material(row, receipt, revision, seed.base)
        panta.check_material_docx(row)
    saved = current[third['operation']['operationId']]
    wording, owner, digest, raw, outcome = exactly_one(
        db, 'SELECT request,draft,review_digest,record,outcome FROM cv_wording_saves')
    draft = receipt['binding']['draftId']
    require(wording == saved[0] and owner == draft, 'sourced-cv-wording-receipt')
    panta.check_wording_receipt(raw, digest, outcome, receipt, second, third, saved[7])
    orders = rows(db, 'SELECT admission,request,draft,payload_digest,record,outcome '
                      'FROM cv_order_saves ORDER BY admission', 2)
    require(len(orders) == 2, 'sourced-cv-order-receipt')
    occupied = set(current) | {row[4] for row in current.values()} | {draft, receipt['goalId']}
    for index, (admission, request, owner, digest, raw, outcome) in enumerate(orders, 1):
        require(admission == index and owner == draft and request not in occupied, 'sourced-cv-order-receipt')
        parent, child = (first, second) if index == 1 else (third, fourth)
        panta.check_order_receipt(raw, digest, outcome, receipt, parent, child, request)
        occupied.add(request)
    return head, third, saved, occupied


def witness(seed, name):
    return [list(seed.root_id[:2]), list(seed.files[name].identity[:2])]


def graphical_binding(seed, third, saved, occupied, row, version, length, digest):
    """Check the frozen source, claim and successful import against the two held stores."""
    identifier, goal, review_digest, raw, archive, claim, receipt = row
    require(goal == seed.receipt['goalId'] and valid_hash(review_digest) and valid_hash(digest)
            and type(archive) is bytes and type(length) is int and 0 < length == len(archive) <= 65536
            and sha(archive) == digest and digest != saved[7], REVIEW)
    token = decode(raw)['token']
    require(type(claim) is str and type(receipt) is str and len(claim) <= 4096 and len(receipt) <= 4096, CLAIM)
    actor = decode(claim)['actor']
    identities = (identifier, token, actor, version)
    require(all(valid_id(value) and value not in occupied for value in identities)
            and len(set(identities)) == len(identities), CLAIM)
    composition = {'binding': panta.ordered_binding(seed.receipt['binding']),
                   'root': shared.ordered_operation(seed.receipt['root']),
                   'revision': third['operation'], 'layout': LAYOUT}
    materials, documents = witness(seed, MATERIALS), witness(seed, DOCUMENTS)
    frozen = {'version': 1, 'requestId': identifier, 'composition': composition, 'photo': 'off',
              'draft': decode(saved[5]), 'parent': third['parent'], 'materials': materials,
              'token': token, 'filename': FILENAME, 'byteLength': length, 'contentDigest': digest}
    native_record(raw, frozen)
    require(review_digest == digest_json(['retained-graphical-cv-review-v1', frozen]), REVIEW)
    operation = {'operationId': identifier, 'reviewDigest': review_digest}
    native_record(claim, {'operation': operation, 'actor': actor, 'materials': materials,
                          'initialDocuments': documents, 'execution': documents})
    native_record(receipt, {'fileVersionId': version, 'filename': FILENAME, 'format': 'docx',
                            'interpretation': 'document', 'contentDigest': digest, 'byteLength': length,
                            'duplicateOf': None, 'parentVersionId': None})
    return ((identifier, token, version, FILENAME, 'docx', 'document', digest, length, archive, None, None),
            (version, 'generated', identifier, review_digest))


def check_documents(seed, files, third, saved, plain_claim, plain_version, plain_bytes, graphical):
    with cold_db(seed.files[DOCUMENTS]) as before, cold_db(files[DOCUMENTS]) as after:
        require(catalogue(before) == catalogue(after), 'sourced-cv-schema')
    letters, origins = panta.read_documents(seed.files[DOCUMENTS], 1)
    versions, generated = panta.read_documents(files[DOCUMENTS], 3)
    require(letters[0] in versions and origins[0] in generated, 'sourced-cv-letter')
    graph, graph_origin = graphical
    require(graph in versions and graph_origin in generated, VERSION)
    plain, = [v for v in versions if v not in (letters[0], graph)]
    origin, = [v for v in generated if v not in (origins[0], graph_origin)]
    panta.check_claimed_document(plain_claim, plain, origin, saved, seed.receipt, third, plain_version, plain_bytes)
    word.check_word(plain[8], graphical=False)
    word.check_word(graph[8], graphical=True)


def read_confirmed(root: Path, seed: shared.SeedSnapshot, plain_version, plain_bytes, graphical_version,
                   graphical_bytes, graphical_digest) -> ConfirmedSnapshot:
    try:
        require(shared.root_identity(root) == seed.root_id
                and shared.snapshot_digest(seed.files) == seed.digest, 'sourced-cv-drift')
        files = panta.collect_snapshot(root)
        changed = (MATERIALS, DOCUMENTS)
        require(all(files[name] == seed.files[name] for name in panta.STORES if name not in changed)
                and all(files[name].identity[:5] == seed.files[name].identity[:5] for name in changed),
                'sourced-cv-drift')
        with cold_db(seed.files[MATERIALS]) as before, cold_db(files[MATERIALS]) as db:
            check_schema(db, catalogue(before))
            head, third, saved, occupied = checked_revisions(db, seed)
            letter = seed.receipt['letter']['file']['fileVersionId']
            require(valid_id(plain_version) and plain_version not in occupied and plain_version != letter, VERSION)
            occupied.update((letter, plain_version))
            claim = exactly_one(db, 'SELECT operation,draft,review_digest FROM cv_draft_file_claims')
            review = exactly_one(db, 'SELECT operation,goal,review_digest,record,docx,claim,receipt '
                                     'FROM graphical_cv_reviews')
            graphical = graphical_binding(seed, third, saved, occupied, review, graphical_version,
                                          graphical_bytes, graphical_digest)
        check_documents(seed, files, third, saved, claim, plain_version, plain_bytes, graphical)
        panta.check_snapshot_identity(root, files, seed.root_id)
        return ConfirmedSnapshot(MappingProxyType(files), seed.root_id, shared.snapshot_digest(files),
                                 saved[0], head, review[0], review[2], plain_version, plain_bytes, saved[7],
                                 graphical_version, graphical_bytes, graphical_digest)
    except panta.BAD_RECORD:
        raise RecordsFailure(REVIEW) from None
