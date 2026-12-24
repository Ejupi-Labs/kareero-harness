"""An inspection can only meet the independently selected native writers."""

from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import observe
import reorder_images as images


class ReorderImages(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.scope = Path(directory.name)
        replacement = patch.object(images, 'SCOPE', self.scope)
        replacement.start()
        self.addCleanup(replacement.stop)
        self.original = 'd' * 64
        self.earlier = 'e' * 64
        self.current = 'c' * 64
        self.ledger = self.scope / 'writer-images'
        self.ledger.write_text(self.content())
        self.ledger.chmod(0o444)
        self.first = self.scope / 'earlier-writer'
        self.second = self.scope / 'current-writer'
        for file in (self.first, self.second):
            file.touch(mode=0o555)
            file.chmod(0o555)
        self.expected = {self.first: ((1, 2), self.earlier), self.second: ((1, 3), self.current)}

    def content(self):
        return f'earlier {self.earlier}\ncurrent {self.current}\n'

    def verify(self, primary=(1, 1)):
        def checked(path, digest):
            identity, expected = self.expected[path]
            if expected != digest:
                raise observe.Refusal('IMAGE')
            return identity

        # Use real file type, link count, mode and byte checks even as a
        # non-root test runner. The installed scope always requires uid/gid 0.
        with patch.object(images, 'installed_owner', return_value=True), \
                patch.object(observe, 'installed_image', side_effect=checked):
            return images.checked_images(self.original, primary)

    def test_exact_fixed_role_files_and_digests(self):
        self.assertEqual(self.verify(), {
            'earlier': (self.first, *self.expected[self.first]),
            'current': (self.second, *self.expected[self.second]),
        })
        class Owner:
            st_uid, st_gid = 0, 0
        self.assertTrue(images.installed_owner(Owner()))
        for uid, gid in ((1, 0), (0, 1), (1000, 1000)):
            owner = Owner()
            owner.st_uid, owner.st_gid = uid, gid
            self.assertFalse(images.installed_owner(owner))

    def test_incomplete_crossed_or_repeated_image_records_are_refused(self):
        for changed in ('', self.content()[:-1], self.content() * 2, self.content() + 'x',
                        self.content().replace('earlier ', 'current '),
                        self.content().replace(self.earlier, self.current),
                        self.content().replace(self.earlier, self.original),
                        self.content().replace(self.earlier, self.earlier.upper()),
                        f'earlier {self.current}\ncurrent {self.earlier}\n'):
            with self.subTest(length=len(changed)), self.assertRaises(observe.Refusal):
                self.ledger.chmod(0o600)
                self.ledger.write_text(changed)
                self.ledger.chmod(0o444)
                self.verify()

    def test_primary_or_peer_image_cannot_act_as_another_writer(self):
        with self.assertRaises(observe.Refusal):
            self.verify(primary=(1, 2))
        self.expected[self.second] = ((1, 2), self.current)
        with self.assertRaises(observe.Refusal):
            self.verify()

    def test_writable_or_shared_files_are_rejected(self):
        for file in (self.ledger, self.first, self.second):
            with self.subTest(file=file.name):
                mode = file.stat().st_mode & 0o777
                file.chmod(mode | 0o200)
                with self.assertRaises(observe.Refusal):
                    self.verify()
                file.chmod(mode)
                alias = self.scope / 'alias'
                alias.hardlink_to(file)
                with self.assertRaises(observe.Refusal):
                    self.verify()
                alias.unlink()
                file.rename(alias)
                file.symlink_to(alias)
                with self.assertRaises(observe.Refusal):
                    self.verify()
                file.unlink()
                alias.rename(file)


class WriterBuild(unittest.TestCase):
    def test_exact_history_and_current_builds_stay_separate(self):
        root = Path(__file__).resolve().parents[2]
        check = (root / '.github/workflows/check.yml').read_text()
        wrapper = Path(__file__).with_name('qualify.sh').read_text()
        self.assertEqual(check.count('ref: a94770b7ea8e0e1994f4d01eca7ed70844a256c6'), 1)
        self.assertIn('path: src-tauri/target/earlier-reorder-source', check)
        self.assertIn('a3259ae9e5f50d68934a3ebd3f39544027ae86fc', wrapper)
        self.assertIn('prepare_reorder_writer.py', wrapper)
        self.assertIn('reorder_images.py', wrapper)
        self.assertIn('reorder_during_inspection.py', wrapper)
        self.assertIn('reorder_actor.rs', wrapper)
        self.assertEqual(wrapper.count('build_writer historical '), 1)
        self.assertEqual(wrapper.count('build_writer current '), 1)
        self.assertEqual(wrapper.count('"$earlier" "$current" "$instrumentation"'), 2)
        self.assertLess(wrapper.index('build_writer historical '), wrapper.index('phase=STAGE'))
        self.assertLess(wrapper.index('build_writer current '), wrapper.index('phase=STAGE'))
