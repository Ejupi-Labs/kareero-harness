"""Join the installed Word copy controls to independent original and copy evidence."""

from dataclasses import replace
import os
import stat
import time

import installed_campaign_cv_records as cv
import installed_word_copy_records as records
from linux_package_smoke import check


DESTINATION = 'word-copy-destination'


def window_actor():
    # The outer visit admits and pins the opt-in driver before using it.
    import installed_word_copy_window
    return installed_word_copy_window


class WordCopyVisit:
    def __init__(self, workspace, inputs, scope, source, file, seed, progress, sample, changed_files):
        self.workspace = workspace
        self.inputs = inputs
        self.scope = scope
        self.source = source
        self.file = file
        self.seed = seed
        self.progress = progress
        self.sample = sample
        self.changed_files = changed_files
        self.folder = workspace.home / DESTINATION
        self.packet = None
        self.saved_folder = None

    def grant(self):
        check(time.time() < self.seed['validUntil'], 'Original active source grant expired.')

    def new_folder(self):
        home = os.open(self.workspace.home, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC)
        try:
            owner = os.fstat(home)
            check(owner.st_uid == os.geteuid() and stat.S_IMODE(owner.st_mode) == 0o700,
                  'Unconfirmed disposable directory.')
            os.mkdir(DESTINATION, 0o700, dir_fd=home)
            fresh = os.stat(self.workspace.home, follow_symlinks=False)
            check(os.path.samestat(owner, fresh), 'Changed disposable directory.')
        finally:
            os.close(home)
        return records.read_empty_folder(self.workspace, self.folder)

    def read_packet(self, packet_id):
        return records.read_packet(self.workspace, self.inputs, self.scope, self.source, self.file, packet_id)

    def assert_packet(self):
        current = self.read_packet(self.packet.packet_id)
        check(replace(current, records=self.packet.records) == self.packet, 'Changed original packet evidence.')
        self.changed_files(dict(self.packet.records), dict(current.records))

    def assert_source(self):
        self.grant()
        current = cv.verify_source(self.workspace.root, self.seed, self.inputs)
        check(cv.exact(current[0], self.scope) and cv.exact(current[1], self.source), 'Changed original publication.')

    def assert_saved_folder(self):
        check(self.saved_folder is not None
              and records.read_word_copy(self.workspace, self.folder, self.packet) == self.saved_folder,
              'Changed saved copy evidence.')

    def live(self, journey, before):
        self.progress.reason = 'word-copy-packet-records'
        self.grant()
        actor = window_actor()
        packet_id = actor.save_packet(journey, self.file)
        self.packet = self.read_packet(packet_id)
        self.changed_files(before, dict(self.packet.records),
                           added=(cv.observe.WORKSPACE + '/' + records.PACKET_DB,))
        empty = self.new_folder()
        self.progress.mark('word-copy-packet-bound')
        self.progress.reason = 'word-copy-cancel-records'
        cancelled = False

        def cancel_verified():
            nonlocal cancelled
            check(not cancelled, 'Repeated chooser dismissal.')
            self.grant()
            self.assert_packet()
            check(records.read_empty_folder(self.workspace, self.folder) == empty, 'Changed cancelled destination.')
            self.sample()
            cancelled = True
            self.progress.mark('word-copy-cancelled')
            self.progress.reason = 'word-copy-save-records'

        self.grant()
        actor.copy_from_packet(journey, self.packet, self.folder, cancel_verified)
        check(cancelled, 'Missing cancelled chooser evidence.')
        self.grant()
        self.assert_packet()
        written = records.read_word_copy(self.workspace, self.folder, self.packet)
        check(written.parent == empty.parent, 'Changed selected parent.')
        self.saved_folder = written
        self.sample()
        self.progress.mark('word-copy-saved-verified')
        self.progress.reason = 'word-copy-first-exit'

    def after_writer(self):
        self.progress.mark('word-copy-writer-retired')
        self.progress.reason = 'word-copy-cold-source'
        self.assert_source()
        self.assert_packet()
        self.assert_saved_folder()
        self.sample()
        self.progress.mark('word-copy-cold-source-verified')

    def cold(self, journey):
        self.progress.reason = 'word-copy-check-records'
        self.grant()
        self.assert_packet()
        self.assert_saved_folder()
        self.grant()
        window_actor().check_after_restart(journey, self.scope, self.packet, self.folder)
        self.grant()
        self.assert_packet()
        self.assert_saved_folder()
        self.sample()
        self.progress.mark('word-copy-cold-match')
        self.progress.reason = 'word-copy-second-exit'

    def after_reader(self):
        self.progress.reason = 'word-copy-cold-records'
        self.assert_source()
        self.assert_packet()
        self.assert_saved_folder()
        self.sample()
        self.progress.mark('word-copy-cold-records-verified')
