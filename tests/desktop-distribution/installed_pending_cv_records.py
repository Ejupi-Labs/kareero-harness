"""Verify the closed stores for one interrupted retained Panta Word export."""

from dataclasses import dataclass
from pathlib import Path
import time

import installed_panta_cv_records as panta
import installed_sourced_cv_records as shared


CLAIM = 'pending-cv-claim'
FAILURES = panta.RECORD_FAILURES | {CLAIM}


@dataclass(frozen=True, repr=False)
class PendingSnapshot:
    files: dict
    root_id: tuple
    digest: str
    draft_id: str
    wording_operation: str
    current_operation: str
    saved_operation: str
    review_digest: str
    valid_until: int


def read_pending(root: Path, seed: shared.SeedSnapshot) -> PendingSnapshot:
    try:
        shared.require(shared.root_identity(root) == seed.root_id, 'sourced-cv-drift')
        files = panta.collect_snapshot(root)
        shared.require(
            all(files[name] == seed.files[name] for name in panta.STORES if name != shared.MATERIALS)
            and files[shared.MATERIALS].identity[:5] == seed.files[shared.MATERIALS].identity[:5],
            'sourced-cv-drift',
        )
        receipt = seed.receipt
        draft_id = receipt['binding']['draftId']
        valid_until = receipt['validUntil']
        with shared.cold_db(files[shared.MATERIALS]) as db:
            shared.materials_schema(db, 4)
            for table in ('letter_draft_revisions', 'letter_draft_saves'):
                shared.empty(db, table)
            head, = shared.exactly_one(db, 'SELECT head FROM cv_drafts')
            first, second, third = panta.check_draft(db, receipt, 3, head)
            shared.require(first == seed.first, 'sourced-cv-revision')
            shared.require(shared.instant(third['savedAt']).timestamp() < valid_until, panta.publications.GRANTS)
            current = shared.material_rows(db, receipt['goalId'], 4)
            letter_id = receipt['letter']['operation']['operationId']
            shared.require(
                set(current) == {letter_id, *(item['operation']['operationId'] for item in (first, second, third))}
                and len({row[4] for row in current.values()}) == len(current),
                'sourced-cv-material',
            )
            shared.require(all(current.get(op) == row for op, row in seed.rows.items()), 'sourced-cv-drift')
            for revision in (second, third):
                row = current[revision['operation']['operationId']]
                panta.check_changed_material(row, receipt, revision, seed.base)
                panta.check_material_docx(row)
            wording, owner, digest, raw, outcome = shared.exactly_one(
                db, 'SELECT request,draft,review_digest,record,outcome FROM cv_wording_saves',
            )
            shared.require(wording == head and owner == draft_id, 'sourced-cv-wording-receipt')
            panta.check_wording_receipt(raw, digest, outcome, receipt, second, third, current[head][7])
            orders = db.execute(
                'SELECT admission,request,draft,payload_digest,record,outcome FROM cv_order_saves ORDER BY admission LIMIT 2',
            ).fetchall()
            shared.require(len(orders) == 1, 'sourced-cv-order-receipt')
            (admission, request_id, owner, digest, raw, outcome), = orders
            shared.require(
                type(admission) is int and admission == 1 and owner == draft_id and request_id not in current,
                'sourced-cv-order-receipt',
            )
            panta.check_order_receipt(raw, digest, outcome, receipt, first, second, request_id)
            claims = db.execute('SELECT operation,draft,review_digest FROM cv_draft_file_claims LIMIT 2').fetchall()
            review_digest = third['operation']['reviewDigest']
            shared.require(claims == [(head, draft_id, review_digest)], CLAIM)
        panta.read_documents(files[panta.DOCUMENTS], 1)
        shared.check_letter(files, current[letter_id], receipt)
        panta.check_snapshot_identity(root, files, seed.root_id)
        shared.require(time.time() < valid_until, panta.publications.GRANTS)
        return PendingSnapshot(files, seed.root_id, shared.snapshot_digest(files), draft_id, wording,
                               head, head, review_digest, valid_until)
    except panta.BAD_RECORD:
        raise shared.RecordsFailure('sourced-cv-revision') from None


def read_after_check(root: Path, pending: PendingSnapshot) -> str:
    digest = panta.read_history(root, pending)
    shared.require(time.time() < pending.valid_until, panta.publications.GRANTS)
    return digest
