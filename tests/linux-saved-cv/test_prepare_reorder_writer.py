"""Check source custody before adding the shared test-only reorder probe."""

import hashlib
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile
import unittest


REPOSITORY = Path(__file__).resolve().parents[2]
HELPERS = Path(__file__).resolve().parent
PREPARE = HELPERS / "prepare_reorder_writer.py"
ACTOR = HELPERS / "reorder_actor.rs"
OLD = "a94770b7ea8e0e1994f4d01eca7ed70844a256c6"
OLD_TREE = "a3259ae9e5f50d68934a3ebd3f39544027ae86fc"
MATERIALS = Path("src-tauri/src/campaign_materials.rs")
ORDER = Path("src-tauri/src/campaign_materials/draft_order.rs")
ORDER_TESTS = ORDER.with_name("draft_order_tests.rs")
INSTALLED_ACTOR = ORDER.with_name("reorder_actor.rs")


def git(*arguments):
    return subprocess.check_output(["git", "-C", str(REPOSITORY), *arguments]).strip()


def archive(revision, destination):
    destination.mkdir()
    with subprocess.Popen(["git", "-C", str(REPOSITORY), "archive", revision],
                          stdout=subprocess.PIPE) as process:
        with tarfile.open(fileobj=process.stdout, mode="r|") as packed:
            packed.extractall(destination, filter="data")
        if process.wait():
            raise ValueError("fixture archive failed")


def inventory(root):
    return {path.relative_to(root): hashlib.sha256(path.read_bytes()).digest()
            for path in root.rglob("*") if path.is_file()}


class ReorderWriterSourceTests(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.scratch = Path(directory.name).resolve()
        self.current = git("rev-parse", "HEAD").decode("ascii")
        self.current_tree = git("rev-parse", "HEAD^{tree}").decode("ascii")

    def launch(self, role, source, revision, tree):
        return subprocess.run(
            [sys.executable, "-BIS", str(PREPARE), role, str(REPOSITORY), str(source), revision, tree],
            check=False, capture_output=True, timeout=30,
        )

    def refusal(self, result):
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(result.stdout, b"")
        self.assertEqual(result.stderr, b"REORDER SOURCE REFUSED\n")

    def test_exact_archives_receive_only_the_same_test_probe(self):
        observed = []
        for role, revision, tree in (("current", self.current, self.current_tree),
                                     ("historical", OLD, OLD_TREE)):
            with self.subTest(role=role):
                source = self.scratch / role
                archive(revision, source)
                before = inventory(source)
                result = self.launch(role, source, revision, tree)
                self.assertEqual((result.returncode, result.stdout, result.stderr), (0, b"", b""))
                after = inventory(source)
                self.assertEqual(set(after) - set(before), {INSTALLED_ACTOR})
                self.assertEqual({name for name in before if before[name] != after[name]},
                                 {MATERIALS, ORDER, ORDER_TESTS})
                self.assertEqual((source / INSTALLED_ACTOR).read_bytes(), ACTOR.read_bytes())
                contents = [(source / name).read_bytes() for name in (MATERIALS, ORDER, ORDER_TESTS)]
                self.assertEqual([body.count(b"reorder_actor::") for body in contents], [2, 1, 0])
                self.assertEqual(contents[2].count(b'mod reorder_actor;'), 1)
                self.assertEqual(contents[0].count(b'#[cfg(all(test, target_os = "linux"))]'),
                                 git("show", f"{revision}:{MATERIALS.as_posix()}").count(
                                     b'#[cfg(all(test, target_os = "linux"))]') + 2)
                self.refusal(self.launch(role, source, revision, tree))
                self.assertEqual(inventory(source), after)
                observed.append(after[INSTALLED_ACTOR])
        self.assertEqual(observed[0], observed[1])

    def test_crossed_source_tree_or_role_never_mutates_the_archive(self):
        source = self.scratch / "crossed"
        archive(self.current, source)
        initial = inventory(source)
        for role, revision, tree in (("historical", self.current, self.current_tree),
                                     ("current", self.current, OLD_TREE),
                                     ("historical", OLD, OLD_TREE)):
            with self.subTest(role=role, revision=revision, tree=tree):
                self.refusal(self.launch(role, source, revision, tree))
                self.assertEqual(inventory(source), initial)

    def test_any_dirty_archive_member_or_extra_file_refuses_before_writing(self):
        source = self.scratch / "dirty"
        archive(self.current, source)
        lock = source / "src-tauri/Cargo.lock"
        original = lock.read_bytes()
        lock.write_bytes(original + b"\n")
        dirty = inventory(source)
        self.refusal(self.launch("current", source, self.current, self.current_tree))
        self.assertEqual(inventory(source), dirty)
        lock.write_bytes(original)
        (source / "untracked").write_bytes(b"synthetic extra member\n")
        extra = inventory(source)
        self.refusal(self.launch("current", source, self.current, self.current_tree))
        self.assertEqual(inventory(source), extra)

    def test_same_bytes_behind_a_symlink_or_shared_hardlink_refuse(self):
        source = self.scratch / "aliases"
        archive(OLD, source)
        member = source / MATERIALS
        outside = self.scratch / "original"
        member.rename(outside)
        for link in (member.symlink_to, member.hardlink_to):
            link(outside)
            self.refusal(self.launch("historical", source, OLD, OLD_TREE))
            self.assertFalse((source / INSTALLED_ACTOR).exists())
            member.unlink()


if __name__ == "__main__":
    unittest.main()
