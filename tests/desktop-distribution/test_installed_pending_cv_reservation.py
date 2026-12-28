"""Exercise the independent empty transaction using only disposable SQLite files."""

import hashlib
import json
import os
from pathlib import Path
import sqlite3
import tempfile
import unittest
from unittest.mock import patch

import installed_pending_cv_reservation as reservation
from installed_desktop_package import CheckFailure


class EmptyWriter(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name).resolve()
        self.path = self.root / reservation.DOCUMENTS
        db = sqlite3.connect(self.path)
        try:
            db.execute('CREATE TABLE example (value TEXT)')
            db.execute("INSERT INTO example VALUES ('retained')")
            db.commit()
        finally:
            db.close()
        self.path.chmod(0o600)
        self.pin = [reservation.identity(self.root)[:4], reservation.identity(self.path),
                    hashlib.sha256(self.path.read_bytes()).hexdigest()]

    def empty_write(self):
        db = sqlite3.connect(self.path, timeout=0, isolation_level=None)
        try:
            self.assertEqual(db.execute('SELECT value FROM example').fetchall(), [('retained',)])
            db.execute('BEGIN IMMEDIATE')
            db.rollback()
        finally:
            db.close()

    def test_only_the_writer_is_held_without_any_changes(self):
        with reservation.empty_writer(self.root, self.pin):
            with self.assertRaises(sqlite3.OperationalError) as error:
                self.empty_write()
            self.assertEqual(error.exception.sqlite_errorcode, sqlite3.SQLITE_BUSY)
        self.empty_write()
        self.assertTrue(reservation.original_database(self.root, self.pin))

    def test_caller_refusal_preserves_first_failure_and_releases_writer(self):
        with self.assertRaisesRegex(CheckFailure, 'pending-test-stop'):
            with reservation.empty_writer(self.root, self.pin):
                raise CheckFailure('pending-test-stop')
        self.empty_write()
        self.assertTrue(reservation.original_database(self.root, self.pin))

    def test_an_existing_writer_prevents_the_only_action(self):
        db = sqlite3.connect(self.path, isolation_level=None)
        try:
            db.execute('BEGIN IMMEDIATE')
            with self.assertRaisesRegex(CheckFailure, reservation.ACQUIRE):
                with reservation.empty_writer(self.root, self.pin):
                    self.fail('A busy reservation reached the action')
            self.assertTrue(db.in_transaction)
        finally:
            db.close()
        self.empty_write()

    def test_sidecar_link_missing_file_and_equal_substitution_are_refused(self):
        for suffix in ('-journal', '-wal', '-shm'):
            extra = self.root / (reservation.DOCUMENTS + suffix)
            extra.touch(mode=0o600)
            self.refused()
            extra.unlink()
        second = self.root / 'second'
        os.link(self.path, second)
        self.refused()
        self.path.unlink()
        self.refused()
        self.assertFalse(self.path.exists())
        self.path.write_bytes(second.read_bytes())
        self.path.chmod(0o600)
        self.refused()

    def refused(self):
        with self.assertRaises(CheckFailure):
            with reservation.empty_writer(self.root, self.pin):
                self.fail('A different file reached the action')

    def test_loss_of_identity_during_the_visit_forbids_retirement_credit(self):
        with self.assertRaisesRegex(CheckFailure, reservation.RELEASE):
            with reservation.empty_writer(self.root, self.pin):
                self.path.rename(self.root / 'old')
        self.assertFalse(self.path.exists())

    def test_expiry_is_independent_of_an_unresponsive_caller(self):
        with patch.object(reservation.Path, 'cwd', return_value=self.root), \
                patch.object(reservation.sys, 'argv', ['fixture']), \
                patch.object(reservation.os, 'read', return_value=json.dumps(self.pin).encode('ascii')), \
                patch.object(reservation.os, 'write') as output, \
                patch.object(reservation.select, 'select', side_effect=[([0], [], []), ([], [], [])]):
            self.assertEqual(reservation.hold_one_writer(), 2)
            output.assert_called_once_with(1, b'R')
        self.empty_write()
        self.assertTrue(reservation.original_database(self.root, self.pin))

    def test_a_missing_original_account_is_rejected_before_any_reservation(self):
        with patch('installed_desktop_package.account_preflight', return_value=self.root), \
                patch.object(reservation, 'empty_writer') as start:
            with self.assertRaises(CheckFailure):
                with reservation.reserve_documents(self.root, None):
                    self.fail('An unregistered workspace reached the action')
            start.assert_not_called()


if __name__ == '__main__':
    unittest.main()
