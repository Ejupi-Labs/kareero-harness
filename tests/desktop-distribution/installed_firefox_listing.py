"""Verify the same deferred Odoo receipt across closed desktop visits."""

from dataclasses import dataclass
import re

from installed_inbox_receipts import (
    GOAL, OTHER_GOAL, INBOX, absent, canonical, cold_db, empty_optional_store, header,
    instant, no_inbox, operation_id, private_directory, require, retained_goals, rows, sha,
)

ORIGIN = 'firefox-addon:listing-inbox@kareero.org'
SITE = 'http://127.0.0.1:18669'
ADDRESS = SITE + '/jobs/kareero-fixture-synthetic-research-associate-1'
TITLE = 'Research Associate, Materials'
EMPLOYER = 'Linden Field Lab'
EXCERPT = 'Study sample materials. Record observations in a shared notebook. This is a fictional local listing.'


@dataclass(frozen=True)
class ObservedListing:
    receipt_id: str
    records_sha256: str


def capture(read_at):
    # Compare against what the applicant read, including the final observation
    # after a permission dialog that may have closed the first popup.
    require(type(read_at) is str and re.fullmatch(r'\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z', read_at),
            'firefox-capture-time')
    instant(read_at)
    return {
        'schemaVersion': 1, 'title': TITLE, 'employer': EMPLOYER, 'excerpt': EXCERPT,
        'observedAt': read_at,
        'source': {'kind': 'odoo-recruitment', 'origin': SITE, 'listingId': '1', 'originalUrl': ADDRESS},
    }


def observed_inbox(db, read_at, goal):
    header(db, 1263095384, (1,))
    payload = canonical(capture(read_at))
    operations = rows(db, 'SELECT origin,operation,digest,first_seen,retry_exchange,committed_exchange,receipt '
                      'FROM operations', 1)
    require(len(operations) == 1, 'firefox-operation')
    origin, operation, digest, first_seen, retry, exchange, receipt = operations[0]
    ids = (operation, exchange, receipt)
    require(origin == ORIGIN and digest == sha(payload) and type(first_seen) is int and first_seen > 0
            and retry is None and all(operation_id(value) for value in ids) and len(set(ids)) == 3,
            'firefox-operation')
    require(rows(db, 'SELECT exchange,origin,operation,kind FROM exchanges', 1)
            == [(exchange, ORIGIN, operation, 'SUBMIT')], 'firefox-exchange')
    require(rows(db, 'SELECT receipt,payload,goal_id FROM listings', 1)
            == [(receipt, payload, goal)], 'firefox-assignment')
    # The operation includes the digest, receipt and committed exchange.
    # Only the independently checked goal assignment can change on return.
    return ObservedListing(receipt, sha(canonical(operations)))


def cold_listing(root, goals=None, read_at=None, *, linked=False):
    private_directory(root)
    actual = retained_goals(root, GOAL, OTHER_GOAL)
    require(all(row[2] is None for row in actual) and (goals is None or actual == goals),
            'firefox-goal-identity')
    require(absent(root / 'application-history-recovery') and absent(root / 'application-exports'),
            'firefox-side-effect')
    for store in ('application-packets.sqlite3', 'application-actions.sqlite3', 'application-followup.sqlite3',
                  'campaign-document-packets.sqlite3', 'campaign-reviewed-materials.sqlite3', 'campaigns.sqlite3',
                  'career-documents.sqlite3', 'prior-application-reports.sqlite3', 'manual-listings.sqlite3'):
        empty_optional_store(root, store)
    if read_at is None:
        require(not linked and no_inbox(root), 'firefox-existing-listing')
        return actual, None
    with cold_db(root, INBOX) as db:
        return actual, observed_inbox(db, read_at, actual[0][0] if linked else None)
