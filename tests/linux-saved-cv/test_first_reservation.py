"""Refusal controls for the independent native first-reservation observer."""

from contextlib import closing
import sqlite3
import unittest
import uuid
from unittest.mock import patch

import observe
import ordinary_publication as publication
import ordinary_publication_records as records
import published_save_records


class FirstReservationControls(unittest.TestCase):
    def test_reserved_byte_requires_the_exact_process_and_original_inode(self):
        from first_reservation import require_kernel_lock

        device = (8, 17)
        inode = 201
        entry = '19: POSIX ADVISORY WRITE 501 08:11:201 1073741825 1073741825'
        require_kernel_lock(entry, 501, device, inode, 'POSIX', '1073741825', '1073741825')
        for changed in (entry.replace('501', '502'), entry.replace('08:11:201', '08:11:202'),
                        entry.replace('08:11:201', '08:12:201'), entry.replace('POSIX', 'FLOCK'),
                        entry.replace('WRITE', 'READ'), entry.replace('1073741825 1073741825', '0 EOF'),
                        '', entry + '\n' + entry, entry.replace('19:', '19: ->')):
            with self.subTest(changed=changed), self.assertRaises(observe.Refusal):
                require_kernel_lock(changed, 501, device, inode, 'POSIX', '1073741825', '1073741825')

    def test_inspection_flock_is_a_distinct_whole_file_hold(self):
        from first_reservation import require_kernel_lock

        entry = '3: FLOCK ADVISORY WRITE 501 08:11:202 0 EOF'
        require_kernel_lock(entry, 501, (8, 17), 202, 'FLOCK', '0', 'EOF')
        for changed in (entry.replace('FLOCK', 'POSIX'), entry.replace('WRITE', 'READ'),
                        entry.replace('0 EOF', '0 12'), entry.replace('501', '502')):
            with self.assertRaises(observe.Refusal):
                require_kernel_lock(changed, 501, (8, 17), 202, 'FLOCK', '0', 'EOF')

    def test_guard_records_cannot_accept_a_published_phase_or_equal_byte_peer(self):
        from first_reservation import verify_row
        owner = str(uuid.uuid4())
        version, peer = str(uuid.uuid4()), str(uuid.uuid4())
        generation, nonce, store = (str(uuid.uuid4()) for _ in range(3))
        lock = [[41, 501], [41, 502]]
        binding = {'fileVersionId': version, 'contentDigest': 'a' * 64}
        reservation = {'request': {'operationId': 'original-first-reservation', 'binding': binding,
                                   'intent': {'action': 'start'}}, 'attempt_id': 'original-first-attempt',
                       'requested_configuration': observe.digest(b'disposable reservation configuration'),
                       'store_witness': store, 'first_snapshot': True, 'lock': {'file': lock, 'nonce': nonce}}
        payload = {'generation': generation, 'reservation': reservation, 'legacy': None}
        raw = records.canonical(payload).decode()
        digest = observe.digest(raw.encode())
        proof = observe.digest(records.canonical(reservation))
        row = (1, 'original-first-reservation', version, 'original-first-attempt', raw, digest, 0)
        self.assertEqual(verify_row(row, generation, binding, lock, nonce, proof), reservation)
        for changed in (row[:-1] + (1,), row[:-1] + (2,), row[:2] + (peer,) + row[3:],
                        row[:1] + (owner,) + row[2:], row[:5] + ('b' * 64, 0)):
            with self.assertRaises(observe.Refusal):
                verify_row(changed, generation, binding, lock, nonce, proof)
        with self.assertRaises(observe.Refusal):
            verify_row(row, generation, {**binding, 'fileVersionId': peer}, lock, nonce, proof)
        with self.assertRaises(observe.Refusal):
            verify_row(row, generation, binding, lock, nonce, 'b' * 64)

    def test_real_material_review_append_binds_uuid_token_and_original_context(self):
        from first_reservation import verify_review_append

        def new_id():
            return str(uuid.uuid4())

        for context_key in ('campaignId', 'pantaContextId'):
            with self.subTest(context=context_key), closing(sqlite3.connect(':memory:')) as db:
                db.execute(publication.DATABASE_SCHEMA)
                db.execute(published_save_records.MATERIALS_SCHEMA['cv_drafts'])
                goal, context, draft, head, operation, token = (new_id() for _ in range(6))
                selection = {'goalId': goal, 'vacancyId': 'a' * 64, 'postingIndex': 0, 'revision': 'b' * 64}
                anchor = {context_key: context, 'assessmentId': new_id(), 'selection': selection}
                scope = {'context': anchor, 'publication': {'title': 'Synthetic original'}}
                request = {'operationId': head, **anchor, 'kind': 'cv', 'language': 'en',
                           'facts': [], 'narrative': None}
                content = b'PK synthetic reviewed content'
                content_digest = observe.digest(content)

                def row(key, import_token, attempted, **changes):
                    value = {'request': {**request, 'operationId': key, **changes},
                             'eligibility': {}, 'source': {}, 'facts': [], 'paragraphs': []}
                    raw = records.canonical(value).decode()
                    review = observe.digest(records.canonical([value, content_digest]))
                    return (key, value['request']['selection']['goalId'], review,
                            observe.digest(raw.encode()), import_token, raw, content, content_digest, attempted)

                db.execute('INSERT INTO cv_drafts VALUES(?,?,?,?,?,?)',
                           (draft, context, draft, records.canonical(scope).decode(), head, head))
                old_token = new_id()
                db.execute('INSERT INTO material_reviews VALUES(?,?,?,?,?,?,?,?,?)', (row(head, old_token, 1)))
                before = {name: db.execute('SELECT * FROM ' + name + ' ORDER BY 1').fetchall()
                          for name in ('cv_drafts', 'material_reviews')}
                expected = row(operation, token, 0)

                def check(appended):
                    db.execute('INSERT INTO material_reviews VALUES(?,?,?,?,?,?,?,?,?)', appended)
                    try:
                        after = dict(before, material_reviews=db.execute('SELECT * FROM material_reviews ORDER BY 1').fetchall())
                        return verify_review_append(before, after)
                    finally:
                        db.execute('DELETE FROM material_reviews WHERE operation=?', (operation,))

                self.assertEqual(check(expected), expected)
                for changed in (row(operation, 'a' * 64, 0), row(operation, old_token, 0),
                                row(operation, token, 1), row(operation, token, 0, **{context_key: new_id()}),
                                row(operation, token, 0, selection={**selection, 'goalId': new_id()})):
                    with self.assertRaises(observe.Refusal):
                        check(changed)

    def test_only_exact_source_close_events_during_the_native_writer(self):
        from first_reservation import CLOSE, writer_source_closes

        root = observe.WORKSPACE + '/'
        self.assertEqual(writer_source_closes('campaign', 'before-held'),
                         {root + leaf: CLOSE for leaf in ('career-profile.sqlite3', 'goal-vacancies.sqlite3')})
        self.assertEqual(writer_source_closes('campaign', 'after-held'), {root + 'campaigns.sqlite3': CLOSE})
        self.assertEqual(writer_source_closes('panta', 'before-held'), {})
        self.assertEqual(writer_source_closes('panta', 'after-held'), {root + 'career-profile.sqlite3': CLOSE})
        for route in ('campaign', 'panta'):
            with self.assertRaises(observe.Refusal):
                writer_source_closes(route, 'cold')

    def test_worker_must_reach_begin_before_the_real_lock_or_busy_refusal(self):
        from first_reservation import WriterActor

        actor = object.__new__(WriterActor)
        actor.attest = lambda: None
        actor.reply = lambda: None
        actor.completed_process = lambda: True
        for sequence in (['WRITER HELD store-begin'], ['WRITER BEFORE store-open', 'WRITER BLOCKED'],
                         ['WRITER BEFORE store-open', 'WRITER BEFORE store-begin', 'WRITER BEFORE store-begin']):
            with self.subTest(sequence=sequence), patch.object(actor, 'nonempty', side_effect=iter(sequence)):
                with self.assertRaises(observe.Refusal):
                    actor.begin('WRITER HELD store-begin')


if __name__ == '__main__':
    unittest.main()
