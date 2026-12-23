"""Refusal controls for the independent native first-reservation observer."""

import unittest
from unittest.mock import patch

import observe
import ordinary_publication as publication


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
        import ordinary_publication_records as records
        import uuid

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
