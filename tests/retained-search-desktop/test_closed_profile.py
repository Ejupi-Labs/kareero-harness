"""Synthetic closed-profile controls for the installed qualification observer."""

import os
from pathlib import Path
import sqlite3
import tempfile
import unittest
from uuid import uuid4

from closed_profile import ProfileFailure, read_cut


GOALS = "CREATE TABLE goals (id TEXT PRIMARY KEY NOT NULL, title TEXT NOT NULL, aim TEXT, created_at TEXT NOT NULL)"
TITLE = "Synthetic search workshop"


class ClosedProfileTests(unittest.TestCase):
    def profile(self, recent="Search workshop", earlier="Other workshop"):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        root = Path(tmp.name)
        file = root / "goals.sqlite3"
        db = sqlite3.connect(file)
        self.addCleanup(db.close)
        db.execute(GOALS)
        db.execute("PRAGMA user_version=1")
        db.executemany("INSERT INTO goals VALUES (?, ?, ?, ?)", [
            (str(uuid4()), TITLE, earlier, "2026-12-01T10:00:00Z"),
            (str(uuid4()), TITLE, recent, "2026-12-01T10:00:01Z"),
        ])
        db.commit()
        db.close()
        file.chmod(0o600)
        return root

    def test_preview_reads_the_two_actual_goals_without_creating_storage(self):
        for origin in ("opportunities", "agent"):
            root = self.profile()
            original = (root / "goals.sqlite3").read_bytes()
            cut = read_cut(root, "preview", origin)
            self.assertEqual((cut.phase, cut.origin), ("preview", origin))
            self.assertIsNone(cut.saved_operation)
            self.assertIsNone(cut.source_operation)
            self.assertEqual(sorted(path.name for path in root.iterdir()), ["goals.sqlite3"])
            self.assertEqual((root / "goals.sqlite3").read_bytes(), original)
            self.assertNotIn(TITLE, repr(cut))

    def test_preview_refuses_crossed_goals_and_joined_history(self):
        wrong = self.profile(recent="Other workshop", earlier="Search workshop")
        with self.assertRaises(ProfileFailure):
            read_cut(wrong, "preview", "opportunities")
        for extra in ("swiss-listing-access", "retained-row-recovery"):
            root = self.profile()
            (root / extra).mkdir(mode=0o700)
            with self.assertRaises(ProfileFailure):
                read_cut(root, "preview", "opportunities")

    def test_unfinished_sidecar_link_and_public_original_are_refused(self):
        for defect in ("sidecar", "link", "permissions", "schema"):
            with self.subTest(defect=defect):
                root = self.profile()
                file = root / "goals.sqlite3"
                if defect == "sidecar":
                    (root / "goals.sqlite3-journal").write_bytes(b"unfinished")
                elif defect == "link":
                    os.link(file, root / "foreign")
                elif defect == "permissions":
                    file.chmod(0o644)
                else:
                    with sqlite3.connect(file) as db:
                        db.execute("CREATE TABLE unrelated(a)")
                    db.close()
                with self.assertRaises(ProfileFailure):
                    read_cut(root, "preview", "opportunities")

    def test_order_and_original_profile_are_mandatory(self):
        original = self.profile()
        replacement = self.profile()
        first = read_cut(original, "preview", "opportunities")
        for root, phase, origin, predecessor in (
            (original, "forgotten", "opportunities", first),
            (original, "kept", "agent", first),
            (replacement, "kept", "opportunities", first),
            (original, "kept", "opportunities", None),
            (original, "preview", "opportunities", first),
        ):
            with self.assertRaises(ProfileFailure):
                read_cut(root, phase, origin, predecessor)
