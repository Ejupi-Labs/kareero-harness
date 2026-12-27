"""Exercise the real local commit boundary with the pinned source inputs."""

import json
from pathlib import Path
import subprocess
import tempfile
import unittest

import controlled_package as package
from qualification_sources import BASE, changes


class ControlledPackageTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.source = self.root / "source"
        self.copy = self.root / "controlled"
        self.source.mkdir()
        self.git("init", "--quiet")
        self.git("config", "user.name", "Kareero test")
        self.git("config", "user.email", "test@example.invalid")
        original = Path(__file__).resolve().parents[2]
        self.base = {path: (original / path).read_bytes() for path in BASE}
        for path, content in self.base.items():
            dest = self.source / path
            dest.parent.mkdir(parents=True, exist_ok=True)
            dest.write_bytes(content)
        (self.source / "unchanged").write_bytes(b"ordinary\n")
        (self.source / ".gitignore").write_text("ignored\n")
        self.git("add", ".")
        self.git("commit", "-qm", "Build inputs")
        self.revision = self.git("rev-parse", "HEAD")

    def git(self, *args, checkout=None):
        return subprocess.check_output(["git", "-C", checkout or self.source, *args], text=True).strip()

    def test_derivative_is_separate_repeatable_and_contains_only_the_closed_delta(self):
        proof = package.prepare(self.source, self.copy, self.revision)
        self.assertEqual(self.git("rev-parse", "HEAD"), self.revision)
        self.assertEqual(self.git("status", "--porcelain", "--ignored"), "")
        self.assertEqual(self.git("rev-parse", "HEAD^", checkout=self.copy), self.revision)
        self.assertEqual(proof.revision, self.git("rev-parse", "HEAD", checkout=self.copy))
        self.assertEqual(proof.tree, self.git("rev-parse", "HEAD^{tree}", checkout=self.copy))
        self.assertNotEqual(proof.tree, self.git("rev-parse", "HEAD^{tree}"))
        self.assertEqual(self.git("remote", checkout=self.copy), "")
        other = self.root / "separate"
        self.assertEqual(package.prepare(self.source, other, self.revision), proof)
        expected = changes(self.base)
        self.assertEqual(set(self.git("diff", "--name-only", "HEAD^", "HEAD", checkout=self.copy).splitlines()),
                         set(expected))
        for path, content in expected.items():
            self.assertEqual((self.copy / path).read_bytes(), content)
        self.assertEqual((self.copy / "unchanged").read_bytes(), b"ordinary\n")

    def test_wrong_revision_dirty_ignored_and_existing_inputs_are_rejected(self):
        with self.assertRaises(package.PackageFailure):
            package.prepare(self.source, self.copy, "0" * 40)
        for name in ("extra", "ignored", "unchanged"):
            with self.subTest(name=name):
                path = self.source / name
                original = path.read_bytes() if path.exists() else None
                path.write_bytes(b"wrong")
                with self.assertRaises(package.PackageFailure):
                    package.prepare(self.source, self.copy, self.revision)
                if original is None:
                    path.unlink()
                else:
                    path.write_bytes(original)
        self.assertFalse(self.copy.exists())
        self.copy.mkdir()
        with self.assertRaises(package.PackageFailure):
            package.prepare(self.source, self.copy, self.revision)

    def test_changed_mode_or_unanticipated_commit_is_not_the_verified_copy(self):
        proof = package.prepare(self.source, self.copy, self.revision)
        unexpected = self.copy / "unchanged"
        unexpected.chmod(0o755)
        with self.assertRaises(package.PackageFailure):
            package.verify_copy(self.source, self.copy, self.revision, proof)
        self.git("-c", "user.name=Verifier", "-c", "user.email=test@example.invalid",
                 "commit", "-qam", "Changed other input", checkout=self.copy)
        with self.assertRaises(package.PackageFailure):
            package.verify_copy(self.source, self.copy, self.revision, proof)
        with self.assertRaises(package.PackageFailure):
            package.verify_copy(self.source, self.source, self.revision, proof)

    def test_the_installed_record_must_identify_the_derived_image(self):
        proof = package.prepare(self.source, self.copy, self.revision)
        image = b"controlled desktop"
        source = {"revision": proof.revision, "tree": proof.tree, "variant": "default", "counterSource": None}
        raw = {"SOURCE.json": json.dumps(source).encode(), "kareero": image}
        pin = package.image_pin(raw, proof)
        self.assertEqual(len(pin), 64)
        for wrong in ({"revision": self.revision}, {"tree": self.revision},
                      {"variant": "another"}, {"counterSource": {}}, {"revision": ""}):
            with self.subTest(wrong=wrong), self.assertRaises(package.PackageFailure):
                package.image_pin({**raw, "SOURCE.json": json.dumps({**source, **wrong}).encode()}, proof)
