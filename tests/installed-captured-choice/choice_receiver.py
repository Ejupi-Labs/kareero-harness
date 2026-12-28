"""Admit two fixed recordings through the paired installed v1 receiver."""

from dataclasses import dataclass

import installed_inbox_receipts as inbox


@dataclass(frozen=True)
class Recording:
    observed_at: str
    posting_id = '1'
    title = inbox.TITLE
    origin = 'http://127.0.0.1:18669'
    url = origin + '/jobs/kareero-fixture-synthetic-research-associate-1'

    @property
    def payload(self):
        return {'employer': None, 'excerpt': None, 'observedAt': self.observed_at, 'schemaVersion': 1,
                'source': {'kind': 'odoo-recruitment', 'listingId': self.posting_id, 'origin': self.origin,
                           'originalUrl': self.url}, 'title': self.title}

    @property
    def digest(self):
        return inbox.sha(inbox.canonical(self.payload))


FIRST = Recording('2026-04-20T08:30:45.123Z')
SECOND = Recording('2026-04-20T08:31:45.123Z')
STEPS = ((FIRST, None), (FIRST, 'MATCHING_CURRENT'), (FIRST, 'EMPTY'),
         (SECOND, None), (SECOND, 'MATCHING_CURRENT'), (SECOND, 'EMPTY'))
PAIRING = 'choice-original-receiver'
SEND = 'choice-submit'
STATUS = 'choice-receipt'
FAILURES = {PAIRING, SEND, STATUS}


class RecordedPair:
    """Consume each of the six permitted exchanges before dispatch, including on loss."""

    def __init__(self, binary, env):
        self.host = inbox.Receiver(binary, env)
        self.data = self.host.data
        self.index = 0
        self.receipts = []
        self.statuses = []
        self.started = self.ready = self.outstanding = False

    def pair(self, digest):
        inbox.require(not self.started and not self.index, PAIRING)
        self.started = True
        inbox.require(inbox.no_inbox(self.data), PAIRING)
        self.host.pair(self.host.binary.parent / 'pair_listing_browser.py')
        self.verify_pair(digest)
        inbox.require(inbox.no_inbox(self.data), PAIRING)
        self.ready = True

    def verify_pair(self, digest):
        inbox.require(self.started and self.host._paired_digest == digest
                      and inbox.sha(inbox.owned_file(self.host.paired, 128 * 1024 * 1024, 0o700)) == digest,
                      PAIRING)

    def start(self, posting, slot, reason):
        inbox.require(self.ready and not self.outstanding and self.index < len(STEPS)
                      and posting is STEPS[self.index][0] and slot == STEPS[self.index][1], reason)
        self.outstanding = True
        self.index += 1

    def admit(self, posting):
        self.start(posting, None, SEND)
        attempt = inbox.Attempt(posting, self.host.fresh(), self.host.fresh())
        request = {'version': 1, 'kind': 'SUBMIT', 'exchangeId': attempt.exchange_id,
                   'operationId': attempt.operation_id, 'payloadSha256': attempt.digest, 'payload': posting.payload}
        answer = self.host._exchange(request)
        expected = self.host._correlation(request, 'SUBMIT_RESULT', 'COMMITTED')
        receipt = self.host._receipt(answer, attempt, expected)
        inbox.require(not any(receipt.receipt_id == other.receipt_id or receipt.digest == other.digest
                              or receipt.vacancy_id == other.vacancy_id for other in self.receipts), SEND)
        self.receipts.append(receipt)
        self.outstanding = False
        return receipt

    def check(self, receipt, slot):
        inbox.require(self.receipts and receipt is self.receipts[-1] and slot in ('MATCHING_CURRENT', 'EMPTY'), STATUS)
        self.start(receipt.posting, slot, STATUS)
        request = {'version': 1, 'kind': 'STATUS', 'operationId': receipt.operation_id,
                   'exchangeId': self.host.fresh(), 'payloadSha256': receipt.digest}
        answer = self.host._exchange(request)
        current = answer.get('currentSlot')
        inbox.require(type(current) is dict and set(current) == {'state', 'checkedAt'} and current['state'] == slot, STATUS)
        inbox.instant(current['checkedAt'])
        expected = self.host._correlation(request, 'STATUS_RESULT', 'RECORDED_FOR_THIS_SEND')
        inbox.require(self.host._receipt(answer, receipt, expected | {'currentSlot': current}) == receipt, STATUS)
        self.statuses.append(inbox.Check(request['exchangeId'], receipt.operation_id))
        self.outstanding = False

    def finished(self, first, second):
        inbox.require(self.ready and not self.outstanding and self.index == len(STEPS)
                      and len(self.receipts) == 2 and first is self.receipts[0] and second is self.receipts[1]
                      and len(self.statuses) == 4, STATUS)
        return tuple(self.statuses)
