"""Exercise the observable boundary between a desktop choice and its first store."""

from contextlib import closing, contextmanager
import os
import sqlite3
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

if sys.platform == "linux":
    import installed_workspace_records as choice
    from installed_workspace_records import observe, publication, records


OPERATION = "493d1e49-f4a7-41c5-946e-a1019d081a7c"


@unittest.skipUnless(sys.platform == "linux", "The installed choice uses Linux directory events.")
class ReadFirstChoice(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.home = Path(temporary.name)
        self.data = self.home / ".local/share"
        self.config = self.home / "config"
        self.workspace = self.data / publication.FINAL
        self.settings = self.config / publication.FINAL
        self.sibling = self.data / f".kareero-cv-{OPERATION}.pending"
        for directory in (self.home / ".local", self.data, self.config):
            directory.mkdir(mode=0o700)
        self.handle = patch.object(observe, "native_handle", side_effect=self.fake_handle)
        self.handle.start()
        self.addCleanup(self.handle.stop)

    @staticmethod
    def fake_handle(fd):
        st = os.fstat(fd)
        return st.st_dev, st.st_ino, 1, st.st_ino.to_bytes(8, "little")

    @contextmanager
    def recording(self):
        with choice.FirstWorkspace(self.home) as case:
            case.before_activation()
            yield case

    def write(self, file, data=b"record"):
        with file.open("xb") as stream:
            stream.write(data)
        file.chmod(0o600)

    def publish(self):
        self.sibling.mkdir(mode=0o700)
        self.sibling.rename(self.workspace)
        self.settings.mkdir(mode=0o700)
        for directory in (publication.CONTROL, publication.MATERIALS):
            (self.settings / Path(directory).name).mkdir(mode=0o700)
        for name in (publication.CHAIN, publication.TERMINAL, publication.ORIGIN,
                     publication.RESERVED, publication.SETTLED):
            self.write(self.config / Path(name).relative_to("configuration"), Path(name).name.encode())
        self.write(self.workspace / publication.DATABASE)
        self.write(self.workspace / "goals.sqlite3")

    def browser(self):
        for name in ("CacheStorage", "WebKitCache", "WebKitCache/Version 17", "WebKitCache/Version 17/Blobs", "mediakeys", "mediakeys/v1", "storage"):
            (self.workspace / name).mkdir(mode=0o700)
        for name in ("CacheStorage/salt", "WebKitCache/Version 17/salt", "mediakeys/v1/salt", "storage/salt"):
            self.write(self.workspace / name, b"12345678")
        with closing(sqlite3.connect(self.workspace / "hsts-storage.sqlite")) as db:
            db.execute("CREATE TABLE soup_hsts_policies (id INTEGER PRIMARY KEY, host TEXT UNIQUE, max_age INTEGER, expiry INTEGER, include_subdomains INTEGER)")
            db.commit()
        (self.workspace / "hsts-storage.sqlite").chmod(0o600)

    def test_continue_accepts_only_the_observed_browser_files(self):
        with self.recording() as case:
            self.workspace.mkdir(mode=0o700)
            self.write(self.workspace / "goals.sqlite3")
            self.browser()
            case.after_exit(False)

    def test_create_accepts_browser_files_and_rejects_a_hidden_store(self):
        with self.recording() as case:
            self.publish()
            self.browser()
            with patch.object(records, "verify_records", return_value=OPERATION), patch.object(publication, "closed_catalogue"):
                case.after_exit(True)
        # Exercise the same inventory rules against an extra hidden database.
        self.write(self.workspace / "storage/materials.sqlite")
        with self.assertRaises(observe.Refusal):
            choice.workspace_inventory(self.workspace, observe.snapshot(self.workspace, os.getuid(), physical=True), os.getuid(), True)

    def test_browser_roots_cannot_alias_stores_or_hide_extra_names(self):
        with self.recording() as case:
            self.workspace.mkdir(mode=0o700)
            self.write(self.workspace / "goals.sqlite3")
            (self.workspace / "CacheStorage").symlink_to(self.workspace / "goals.sqlite3")
            with self.assertRaises(observe.Refusal):
                case.after_exit(False)

    def test_create_reads_the_two_logs_origin_and_original_settled_database(self):
        with self.recording() as case:
            self.publish()
            with patch.object(records, "verify_records", return_value=OPERATION) as inspect, \
                    patch.object(publication, "closed_catalogue") as database:
                case.after_exit(True)
            uid, path, witnesses, chain, terminal, origin, material, counts = inspect.call_args.args
            self.assertEqual((uid, path, counts), (os.getuid(), str(self.workspace), (3, 3)))
            self.assertEqual((chain, terminal, origin, material),
                             (b"workspace-chain.log", b"workspace-terminal.log", b"workspace-origin.json",
                              [b"origin-reserved.json", b"origin-settled.json"]))
            self.assertEqual(len(witnesses), 11)
            for role, expected in (("data", self.data), ("config", self.settings),
                                   ("workspace", self.workspace), ("store", self.workspace / publication.DATABASE)):
                self.assertEqual(witnesses[role].inode, expected.stat().st_ino)
                self.assertIsNotNone(witnesses[role].handle)
            database.assert_called_once_with(self.workspace / publication.DATABASE)

    def test_an_ordinary_today_directory_is_not_publication(self):
        with self.recording() as case:
            self.workspace.mkdir(mode=0o700)
            self.write(self.workspace / "goals.sqlite3")
            case.after_exit(False)
            with self.assertRaises(observe.Refusal):
                case.after_exit(False)

    def test_continuing_refuses_an_early_or_hidden_publication(self):
        with self.recording() as case:
            self.publish()
            with self.assertRaises(observe.Refusal):
                case.after_exit(False)

    def test_continuing_refuses_materials_even_with_an_ordinary_creation(self):
        with self.recording() as case:
            self.workspace.mkdir(mode=0o700)
            self.write(self.workspace / "goals.sqlite3")
            self.write(self.workspace / publication.DATABASE)
            with self.assertRaises(observe.Refusal):
                case.after_exit(False)

    def test_rejects_transient_early_settings_or_a_prepared_sibling(self):
        for path in (self.settings, self.sibling, self.workspace):
            with self.subTest(path=path.name), choice.FirstWorkspace(self.home) as case:
                path.mkdir()
                path.rmdir()
                with self.assertRaises(observe.Refusal):
                    case.before_activation()

    def test_rejects_substituted_parent_and_account(self):
        with choice.FirstWorkspace(self.home) as case:
            with patch.object(os, "geteuid", return_value=os.getuid() + 1):
                with self.assertRaises(observe.Refusal):
                    case.before_activation()
        with self.recording() as case:
            self.data.rename(self.home / ".local/moved")
            self.data.mkdir(mode=0o700)
            with self.assertRaises((observe.Refusal, RuntimeError)):
                case.after_exit(False)

    def test_rejects_duplicate_or_missing_callbacks(self):
        with choice.FirstWorkspace(self.home) as case, self.assertRaises(observe.Refusal):
            case.after_exit(True)
        with self.recording() as case, self.assertRaises(observe.Refusal):
            case.before_activation()

    def test_mixed_records_cannot_describe_the_move(self):
        with self.recording() as case:
            self.publish()
            with patch.object(records, "verify_records", return_value="b" + OPERATION[1:]), \
                    patch.object(publication, "closed_catalogue"), self.assertRaises(observe.Refusal):
                case.after_exit(True)

    def test_extra_control_record_cannot_be_ignored(self):
        with self.recording() as case:
            self.publish()
            self.write(self.config / Path(publication.PENDING).relative_to("configuration"))
            with patch.object(records, "verify_records", return_value=OPERATION), \
                    patch.object(publication, "closed_catalogue"), self.assertRaises(observe.Refusal):
                case.after_exit(True)

    def test_recheck_the_read_only_catalogue_and_original_names(self):
        with self.recording() as case:
            self.publish()
            def replace(path):
                old = path.with_suffix(".old")
                path.rename(old)
                self.write(path)
                old.unlink()
            with patch.object(records, "verify_records", return_value=OPERATION), \
                    patch.object(publication, "closed_catalogue", side_effect=replace), \
                    self.assertRaises(observe.Refusal):
                case.after_exit(True)

    def test_only_one_complete_directory_move_matches_the_operation(self):
        sibling = os.fsencode(self.sibling.name)
        final = os.fsencode(publication.FINAL)
        prefix = publication.IN_ISDIR
        events = [(1, prefix | publication.IN_CREATE, 0, sibling),
                  (1, prefix | publication.IN_MOVED_FROM, 23, sibling),
                  (1, prefix | publication.IN_MOVED_TO, 23, final)]
        choice.publication_move(events, 1, OPERATION)
        for wrong in (events[::-1], events[:-1], events + events, events[1:],
                      events[:2] + [(1, events[2][1], 12, final)],
                      [events[0], (1, events[1][1], 0, sibling), (1, events[2][1], 0, final)],
                      [events[0], (1, events[1][1], 23, b"other"), events[2]],
                      events + [(-1, 0x4000, 0, b"")]):
            with self.subTest(wrong=wrong), self.assertRaises(observe.Refusal):
                choice.publication_move(wrong, 1, OPERATION)

    def test_queue_loss_always_refuses_on_both_paths(self):
        with choice.FirstWorkspace(self.home) as case:
            with patch.object(publication.Movement, "drain", return_value=[(-1, 0x4000, 0, b"")]):
                with self.assertRaises(observe.Refusal):
                    case.before_activation()
