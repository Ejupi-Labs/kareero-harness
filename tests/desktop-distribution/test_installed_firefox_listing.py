"""A deferred Firefox listing must be the one filed in the earlier goal."""

from pathlib import Path
import sqlite3
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch
from uuid import uuid4

from installed_firefox_listing import capture, cold_listing, observed_inbox
from installed_inbox_receipts import VerificationError, canonical, sha


class OriginalListing(unittest.TestCase):
    def setUp(self):
        self.db = sqlite3.connect(':memory:')
        self.addCleanup(self.db.close)
        self.db.executescript("""
            PRAGMA application_id = 1263095384;
            PRAGMA user_version = 1;
            CREATE TABLE operations(origin, operation, digest, first_seen, retry_exchange, committed_exchange, receipt);
            CREATE TABLE listings(receipt, payload, goal_id);
            CREATE TABLE exchanges(exchange, origin, operation, kind);
        """)
        self.read_at = '2026-04-20T08:30:45.123Z'
        self.goal, self.other, operation, exchange, self.receipt = [str(uuid4()) for _ in range(5)]
        origin = 'firefox-addon:listing-inbox@kareero.org'
        payload = canonical(capture(self.read_at))
        self.db.execute('INSERT INTO operations VALUES(?,?,?,1,NULL,?,?)',
                        (origin, operation, sha(payload), exchange, self.receipt))
        self.db.execute('INSERT INTO listings VALUES(?,?,NULL)', (self.receipt, payload))
        self.db.execute("INSERT INTO exchanges VALUES(?,?,?,'SUBMIT')", (exchange, origin, operation))

    def test_cold_firefox_refuses_even_an_empty_export_directory_or_dangling_link(self):
        goals = [(self.goal, 'Earlier goal', None), (self.other, 'Later goal', None)]
        with TemporaryDirectory() as temporary, patch('installed_firefox_listing.retained_goals', return_value=goals):
            root = Path(temporary)
            self.assertEqual(cold_listing(root), (goals, None))
            location = root / 'application-exports'
            location.mkdir(mode=0o700)
            with self.assertRaisesRegex(VerificationError, '^firefox-side-effect$'):
                cold_listing(root)
            location.rmdir()
            location.symlink_to(root / 'missing')
            self.assertFalse(location.exists())
            with self.assertRaisesRegex(VerificationError, '^firefox-side-effect$'):
                cold_listing(root)

    def test_deferral_and_two_reopens_keep_one_canonical_capture(self):
        saved = observed_inbox(self.db, self.read_at, None)
        self.assertEqual(saved.receipt_id, self.receipt)
        self.assertRegex(saved.records_sha256, r'^[0-9a-f]{64}$')
        with self.assertRaises(VerificationError):
            observed_inbox(self.db, self.read_at, self.goal)
        self.db.execute('UPDATE listings SET goal_id=?', (self.goal,))
        for _ in range(2):
            self.assertEqual(observed_inbox(self.db, self.read_at, self.goal), saved)
        with self.assertRaises(VerificationError):
            observed_inbox(self.db, self.read_at, self.other)
        with self.assertRaises(VerificationError):
            observed_inbox(self.db, '2026-04-20T08:30:45.124Z', self.goal)

    def test_a_valid_replacement_receipt_changes_the_cold_identity_even_for_equal_payload(self):
        previous = observed_inbox(self.db, self.read_at, None)
        replacement = str(uuid4())
        self.db.execute('UPDATE operations SET receipt=?', (replacement,))
        self.db.execute('UPDATE listings SET receipt=?', (replacement,))
        changed = observed_inbox(self.db, self.read_at, None)
        self.assertEqual(changed.receipt_id, replacement)
        self.assertNotEqual(changed.records_sha256, previous.records_sha256)

    def test_same_title_does_not_authorize_another_observation(self):
        replacement = dict(capture(self.read_at), employer='Another field lab')
        payload = canonical(replacement)
        self.db.execute('UPDATE listings SET payload=?', (payload,))
        self.db.execute('UPDATE operations SET digest=?', (sha(payload),))
        with self.assertRaises(VerificationError):
            observed_inbox(self.db, self.read_at, None)

    def test_wrong_store_or_different_native_receipt_fails_closed(self):
        for statement in (
            'PRAGMA user_version=2',
            'INSERT INTO operations SELECT * FROM operations',
            'INSERT INTO listings SELECT * FROM listings',
            'INSERT INTO exchanges SELECT * FROM exchanges',
            "UPDATE exchanges SET kind='STATUS'",
            "UPDATE operations SET origin='another-browser'",
            'UPDATE operations SET committed_exchange=operation',
            'UPDATE operations SET retry_exchange=committed_exchange',
            'UPDATE listings SET receipt=NULL',
        ):
            with self.subTest(statement=statement):
                self.db.execute('SAVEPOINT original')
                try:
                    self.db.execute(statement)
                    with self.assertRaises(VerificationError):
                        observed_inbox(self.db, self.read_at, None)
                finally:
                    self.db.execute('ROLLBACK TO original')
                    self.db.execute('RELEASE original')


if __name__ == '__main__':
    unittest.main()
