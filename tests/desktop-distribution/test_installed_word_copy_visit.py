"""Exercise the installed Word copy observation order without opening a desktop."""

from dataclasses import replace
from pathlib import Path
import sys
from tempfile import TemporaryDirectory
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

if sys.platform == 'linux':
    import installed_word_copy_visit as visit


@unittest.skipUnless(sys.platform == 'linux', 'The installed Word copy visit uses native Linux witnesses.')
class WordCopyVisitControls(unittest.TestCase):
    def setUp(self):
        self.home = Path(self.enterContext(TemporaryDirectory()))
        self.workspace = SimpleNamespace(home=self.home, root=self.home / 'application')
        self.progress = Mock()
        self.inputs, self.file = object(), object()
        self.scope, self.source = {'scope': 'original'}, {'source': 'original'}
        self.packet = visit.records.PacketEvidence('packet', 'review', 'goal', 'campaign', 'assessment',
                                                   'vacancy', 'verification', 'original-review', object(),
                                                   (('packet-file', 'original'),))
        self.empty = visit.records.FolderEvidence(('original parent',), ('empty directory',))
        self.saved = visit.records.FolderEvidence(self.empty.parent, ('saved directory',), ('packet directory',),
                                                      ('original file',), b'original word bytes')
        self.changed_files = Mock()
        self.sample = Mock()
        self.journey = Mock()
        self.seed = {'validUntil': 123}
        self.window = Mock()
        self.window.save_packet.return_value = self.packet.packet_id
        self.window.copy_from_packet.side_effect = lambda journey, packet, folder, cancel_verified: cancel_verified()
        for module, name, options in (
            (visit, 'window_actor', {'return_value': self.window}), (visit.time, 'time', {'return_value': 100}),
            (visit.records, 'read_packet', {'return_value': self.packet}),
            (visit.records, 'read_empty_folder', {'return_value': self.empty}),
            (visit.records, 'read_word_copy', {'return_value': self.saved}),
            (visit.cv, 'verify_source', {'return_value': (self.scope, self.source)}),
        ):
            self.enterContext(patch.object(module, name, **options))
        self.visit = visit.WordCopyVisit(self.workspace, self.inputs, self.scope, self.source, self.file,
                                       self.seed, self.progress, self.sample, self.changed_files)

    def test_requires_exact_cancel_save_exit_and_cold_file_evidence(self):
        self.visit.live(self.journey, {})
        self.visit.after_writer()
        self.visit.cold(self.journey)
        self.visit.after_reader()
        self.assertEqual(self.progress.mark.call_args_list, [unittest.mock.call(phase) for phase in (
            'word-copy-packet-bound', 'word-copy-cancelled', 'word-copy-saved-verified',
            'word-copy-writer-retired', 'word-copy-cold-source-verified', 'word-copy-cold-match',
            'word-copy-cold-records-verified')])
        self.assertEqual(visit.records.read_empty_folder.call_count, 2)
        self.assertEqual(visit.records.read_word_copy.call_count, 5)
        self.window.check_after_restart.assert_called_once_with(self.journey, self.scope, self.packet, self.visit.folder)

    def test_uncertain_cancel_or_replaced_packet_cannot_publish_saved_evidence(self):
        visit.records.read_empty_folder.side_effect = [self.empty, replace(self.empty, parent_version=('changed',))]
        with self.assertRaises(RuntimeError):
            self.visit.live(self.journey, {})
        visit.records.read_word_copy.assert_not_called()
        self.assertNotIn(unittest.mock.call('word-copy-cancelled'), self.progress.mark.call_args_list)

    def test_copy_actor_must_call_the_cancel_observer_before_save(self):
        self.window.copy_from_packet.side_effect = None
        with self.assertRaises(RuntimeError):
            self.visit.live(self.journey, {})
        visit.records.read_word_copy.assert_not_called()

    def test_exit_and_cold_checks_refuse_a_copy_or_packet_replacement(self):
        self.visit.live(self.journey, {})
        self.visit.after_writer()
        self.visit.cold(self.journey)
        visit.records.read_word_copy.return_value = replace(self.saved, file=('different inode',))
        with self.assertRaises(RuntimeError):
            self.visit.after_reader()
        self.assertNotIn(unittest.mock.call('word-copy-cold-records-verified'), self.progress.mark.call_args_list)

        visit.records.read_word_copy.return_value = self.saved
        visit.records.read_packet.return_value = replace(self.packet, review_digest='different reviewed binding')
        with self.assertRaises(RuntimeError):
            self.visit.after_reader()

    def test_never_uses_an_expired_source_grant_for_cold_input(self):
        self.visit.live(self.journey, {})
        self.visit.after_writer()
        visit.time.time.return_value = 123
        with self.assertRaises(RuntimeError):
            self.visit.cold(self.journey)
        self.window.check_after_restart.assert_not_called()
