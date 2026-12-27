"""Offline controls for the single local receiver and cold listing witness."""
from contextlib import closing, contextmanager
from pathlib import Path
import sqlite3
import tempfile
import unittest
from unittest.mock import patch
from uuid import uuid4

import local_listing as local
from installed_inbox_check import CheckFailure

STAMP = '2026-04-20T08:30:45.123Z'
RECEIPT = str(uuid4())


def answer(request, *, bad=None):
    fields = {k: request[k] for k in ('version', 'operationId', 'exchangeId', 'payloadSha256')}
    if request['kind'] == 'SUBMIT':
        result = {**fields, 'kind': 'SUBMIT_RESULT', 'outcome': 'COMMITTED',
                  'commitReceiptId': RECEIPT, 'committedExchangeId': request['exchangeId']}
    else:
        result = {**fields, 'kind': 'STATUS_RESULT', 'outcome': 'RECORDED_FOR_THIS_SEND',
                  'commitReceiptId': RECEIPT, 'committedExchangeId': answer.submit,
                  'currentSlot': {'state': 'MATCHING_CURRENT', 'checkedAt': STAMP}}
    if request['kind'] == 'SUBMIT':
        answer.submit = request['exchangeId']
    if bad:
        result.update(bad)
    return result


def database(delivery, owner=None):
    db = sqlite3.connect(':memory:')
    db.executescript('''
      CREATE TABLE operations(origin TEXT, operation TEXT, digest TEXT, first_seen INTEGER,
        retry_exchange TEXT, committed_exchange TEXT, receipt TEXT);
      CREATE TABLE listings(receipt TEXT, payload BLOB, goal_id TEXT);
      CREATE TABLE exchanges(exchange TEXT, origin TEXT, operation TEXT, kind TEXT);
      CREATE UNIQUE INDEX one_pending ON listings((1)) WHERE goal_id IS NULL;
      PRAGMA application_id=1263095384; PRAGMA user_version=1;
    ''')
    db.execute('INSERT INTO operations VALUES (?,?,?,?,?,?,?)', (local.ORIGIN, delivery.operation_id,
        delivery.payload_sha256, 1, None, delivery.submit_exchange_id, delivery.receipt_id))
    db.execute('INSERT INTO listings VALUES (?,?,?)', (delivery.receipt_id,
        local.canonical(local.capture(delivery.stamp)), owner))
    db.executemany('INSERT INTO exchanges VALUES (?,?,?,?)', [
        (delivery.submit_exchange_id, local.ORIGIN, delivery.operation_id, 'SUBMIT'),
        (delivery.status_exchange_id, local.ORIGIN, delivery.operation_id, 'STATUS')])
    return closing(db)


class LocalListingControls(unittest.TestCase):
    def test_new_or_changed_protected_stores_are_not_unchanged(self):
        for name in ("goal-vacancies.sqlite3", "career-profile.sqlite3"):
            with self.subTest(name=name), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                baseline = local.protected_application_state(root)
                path = root / name
                with closing(sqlite3.connect(path)) as db:
                    db.execute("CREATE TABLE protected (entry TEXT)")
                    db.commit()
                path.chmod(0o600)
                created = local.protected_application_state(root)
                self.assertNotEqual(created, baseline)
                self.assertEqual(local.protected_application_state(root), created)
                with closing(sqlite3.connect(path)) as db:
                    db.execute("INSERT INTO protected VALUES ('synthetic')")
                    db.commit()
                with self.assertRaises(CheckFailure) as failure:
                    local.protected_application_state(root)
                self.assertEqual(failure.exception.reason, "local-listing-protected-drift")

    def deliver(self, reply=answer):
        with patch.object(local, '_stamp', return_value=STAMP), patch.object(local, '_exchange', side_effect=lambda _host, request: reply(request)) as exchange:
            delivery = local._deliver(Path('/synthetic/receiver'), lambda: None)
        self.assertEqual([c.args[1]['kind'] for c in exchange.call_args_list], ['SUBMIT', 'STATUS'])
        return delivery

    def test_exactly_one_submit_and_correlated_status(self):
        delivery = self.deliver()
        self.assertEqual(delivery.stamp, STAMP)
        self.assertEqual(delivery.receipt_id, RECEIPT)
        self.assertEqual(len({delivery.operation_id, delivery.submit_exchange_id, delivery.status_exchange_id, delivery.receipt_id}), 4)

    def test_wrong_submit_or_status_never_becomes_a_receipt(self):
        for kind, change in [('SUBMIT', {'payloadSha256': '0' * 64}),
                             ('SUBMIT', {'outcome': 'REFUSED'}),
                             ('STATUS', {'commitReceiptId': str(uuid4())}),
                             ('STATUS', {'currentSlot': {'state': 'EMPTY', 'checkedAt': STAMP}}),
                             ('STATUS', {'operationId': str(uuid4())})]:
            with self.subTest(kind=kind, change=change):
                sent = []
                def bad(request):
                    sent.append(request['kind'])
                    return answer(request, bad=change if request['kind'] == kind else None)
                with self.assertRaises(CheckFailure): self.deliver(bad)
                self.assertEqual(sent, ['SUBMIT'] if kind == 'SUBMIT' else ['SUBMIT', 'STATUS'])

    def test_one_use_send_and_owned_cleanup(self):
        with tempfile.TemporaryDirectory() as temp:
            home = Path(temp); workspace = home / 'data'; workspace.mkdir()
            files = {k: home / k for k in ('executable', 'pairing', 'manifest')}; record = home / 'record'
            commands = []
            def manager(args):
                commands.append(args[1])
                for path in (record, *files.values()):
                    if args[1] == 'pair': path.touch()
                    else: path.unlink()
            with patch.object(local, '_scope', return_value=(home / 'manager', record, files, ())), \
                 patch.object(local, '_check_path_chain'), patch.object(local, 'command', side_effect=manager), \
                 patch.object(local, 'verify_registration', return_value=('bound',)), \
                 patch.object(local, 'no_inbox', return_value=True), patch.object(local, '_stamp', return_value=STAMP), \
                 patch.object(local, '_exchange', side_effect=lambda _host, request: answer(request)) as exchange:
                with local.paired_local(home, workspace, 'a' * 64) as send:
                    delivery = send()
                    with self.assertRaises(CheckFailure): send()
                with self.assertRaises(CheckFailure): send()
            self.assertEqual(delivery.receipt_id, RECEIPT)
            self.assertEqual(commands, ['pair', 'unpair'])
            self.assertEqual(exchange.call_count, 2)
            self.assertTrue(all(not p.exists() for p in (record, *files.values())))

    def test_cleanup_refusal_preserves_first_failure(self):
        with tempfile.TemporaryDirectory() as temp:
            home = Path(temp); workspace = home / 'data'; workspace.mkdir()
            files = {k: home / k for k in ('executable', 'pairing', 'manifest')}; record = home / 'record'
            def manager(args):
                if args[1] == 'pair':
                    for p in (record, *files.values()): p.touch()
                else: raise OSError('synthetic cleanup refusal')
            with patch.object(local, '_scope', return_value=(home / 'manager', record, files, ())), \
                 patch.object(local, '_check_path_chain'), patch.object(local, 'command', side_effect=manager), \
                 patch.object(local, 'verify_registration', return_value=('bound',)), patch.object(local, 'no_inbox', return_value=True):
                original = CheckFailure('first-refusal')
                with self.assertRaises(CheckFailure) as caught:
                    with local.paired_local(home, workspace, 'a' * 64): raise original
                self.assertIs(caught.exception, original)
                self.assertTrue(caught.exception.cleanup_incomplete)

    def test_cold_witness_rejects_wrong_owner_exchange_and_payload(self):
        delivery = self.deliver(); earlier = str(uuid4()); other = str(uuid4())
        with database(delivery) as db:
            pending = local._retained(db, delivery, None)
            with self.assertRaises(CheckFailure): local._retained(db, delivery, earlier)
            db.execute('UPDATE listings SET goal_id=?', (other,))
            with self.assertRaises(CheckFailure): local._retained(db, delivery, earlier)
            db.execute('UPDATE listings SET goal_id=?', (earlier,))
            self.assertEqual(local._retained(db, delivery, earlier), pending)
            db.execute("UPDATE exchanges SET kind='GRANT' WHERE kind='STATUS'")
            with self.assertRaises(CheckFailure): local._retained(db, delivery, earlier)
            db.execute("UPDATE exchanges SET kind='STATUS' WHERE kind='GRANT'")
            db.execute('INSERT INTO exchanges VALUES (?,?,?,?)', (str(uuid4()), local.ORIGIN, delivery.operation_id, 'STATUS'))
            with self.assertRaises((CheckFailure, local.VerificationError)): local._retained(db, delivery, earlier)
            db.execute('DELETE FROM exchanges WHERE exchange NOT IN (?,?)', (delivery.submit_exchange_id, delivery.status_exchange_id))
            db.execute("UPDATE listings SET payload=x'7b7d'")
            with self.assertRaises(CheckFailure): local._retained(db, delivery, earlier)

    def test_registration_change_blocks_delivery_and_refuses_cleanup(self):
        with tempfile.TemporaryDirectory() as temp:
            home = Path(temp); workspace = home / 'data'; workspace.mkdir()
            files = {k: home / k for k in ('executable', 'pairing', 'manifest')}; record = home / 'record'
            def manager(args):
                if args[1] == 'pair':
                    for p in (record, *files.values()): p.touch()
            with patch.object(local, '_scope', return_value=(home / 'manager', record, files, ())), \
                 patch.object(local, '_check_path_chain'), patch.object(local, 'command', side_effect=manager), \
                 patch.object(local, 'verify_registration', side_effect=[('original',), ('changed',), ('changed',)]), \
                 patch.object(local, 'no_inbox', return_value=True), patch.object(local, '_exchange') as exchange:
                with self.assertRaises(CheckFailure) as caught:
                    with local.paired_local(home, workspace, 'a' * 64) as send: send()
                self.assertEqual(caught.exception.reason, 'local-listing-registration')
                self.assertTrue(caught.exception.cleanup_incomplete)
                exchange.assert_not_called()

    def test_cold_recheck_refuses_changed_witness(self):
        delivery = self.deliver(); goals = [(str(uuid4()), local.GOAL, None, STAMP), (str(uuid4()), local.OTHER_GOAL, None, STAMP)]
        with tempfile.TemporaryDirectory() as temp, database(delivery, goals[0][0]) as db:
            workspace = Path(temp)
            @contextmanager
            def cold(*_args, **_kwargs): yield db
            with patch.object(local, '_directories', return_value=()), patch.object(local, '_goals', return_value=goals), \
                 patch.object(local, 'empty_optional_store'), patch.object(local, 'cold_db', side_effect=cold):
                _, original = local.verify_local_closed(workspace, goals, delivery, linked=True,
                    expected=local._retained(db, delivery, goals[0][0]))
                changed = local.ObservedListing(original.receipt_id, '0' * 64)
                with self.assertRaises(CheckFailure): local.verify_local_closed(workspace, goals, delivery, linked=True, expected=changed)


if __name__ == '__main__':
    unittest.main()
