"""Independent acceptance controls for the optional Linux archive."""

import io
import json
from pathlib import Path
import subprocess
import tarfile
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import cv_workspace_archive as reader
import linux_package_smoke as ordinary


REVISION = "1" * 40
TREE = "2" * 40
VERSION = "1.2.3"
GUIDANCE_PATH = "tools/distribution/linux-cv-inspection.txt"
GUIDANCE = b"Create workspace for CV inspection records\n\nSynthetic instructions.\n"
VARIANT = "cv-inspection-workspace"
DEFAULT_TEXT = b"Ordinary instructions\n\nArtwork notice.\n"
INSPECTION_TEXT = GUIDANCE + b"\n" + DEFAULT_TEXT
LICENSE = (Path(__file__).resolve().parents[2] / "LICENSE").read_bytes()


def encoded(record):
    return (json.dumps(record, sort_keys=True, indent=2) + "\n").encode()


class ArchiveControls(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.blobs = {path: b"tracked fixture" for path in ordinary.INPUTS}
        self.blobs.update({"LICENSE": LICENSE, "src-tauri/tauri.conf.json": b'{"version":"1.2.3"}',
                           "tools/distribution/linux-install.txt": b"Ordinary instructions\n",
                           "src/assets/NOTICE.md": b"Artwork notice.\n"})
        self.inspection_blobs = {**self.blobs, GUIDANCE_PATH: GUIDANCE}

    def fixture(self, label, optional, change=None):
        directory = self.root / label
        directory.mkdir()
        archive = directory / (f"Kareero-{VERSION}-linux-x86_64-{REVISION[:12]}"
                               + ("-cv-inspection-workspace" if optional else "") + ".tar.gz")
        elf = bytearray(b"\x7fELF\x02\x01" + b"\0" * 14)
        elf[18:20] = (62).to_bytes(2, "little")
        members = {name: bytes(elf) for name in ordinary.NATIVE}
        members.update({name: self.blobs[path] for name, path in ordinary.COPIED.items()})
        members["INSTALL.txt"] = INSPECTION_TEXT if optional else DEFAULT_TEXT
        inputs = self.inspection_blobs if optional else self.blobs
        record = ordinary.source_record(REVISION, TREE, VERSION, inputs, members["INSTALL.txt"])
        if optional:
            record["variant"] = VARIANT
        modes = {name: 0o755 if name in ordinary.EXECUTABLES else 0o644 for name in ordinary.MEMBERS}
        if change:
            change(members, record, modes)
        record["install"] = ordinary.identity(members["INSTALL.txt"])
        members["SOURCE.json"] = encoded(record)
        manifest = {"format": 3, "revision": REVISION, "version": VERSION, "architecture": "x86_64",
                    "files": {name: ordinary.identity(data) for name, data in members.items()}}
        members["release.json"] = encoded(manifest)
        with tarfile.open(archive, "w:gz") as tar:
            for name, body in members.items():
                item = tarfile.TarInfo(archive.name[:-7] + "/" + name)
                item.mode, item.size = modes[name], len(body)
                tar.addfile(item, io.BytesIO(body))
        return archive, members

    def test_exact_optional_archive_passes_independent_reader(self):
        candidate, members = self.fixture("optional", True)
        observed, version = reader.checked_inspection_archive(candidate, self.root / "extracted", REVISION, TREE,
                                                              self.inspection_blobs)
        self.assertEqual(observed, members)
        self.assertEqual(version, VERSION)

    def test_rehashed_wrong_instruction_composition_cannot_pass(self):
        for label, body in (
                ("missing", DEFAULT_TEXT), ("duplicated", GUIDANCE + b"\n" + INSPECTION_TEXT),
                ("misplaced", DEFAULT_TEXT + GUIDANCE), ("stale", INSPECTION_TEXT.replace(b"Synthetic", b"Different")),
                ("first-line", b"\n" + INSPECTION_TEXT), ("separator", GUIDANCE + DEFAULT_TEXT)):
            with self.subTest(label=label):
                def tamper(members, record, _modes):
                    members["INSTALL.txt"] = body
                    record["inputs"][GUIDANCE_PATH] = ordinary.identity(body)
                candidate, _ = self.fixture(label, True, tamper)
                with self.assertRaisesRegex(RuntimeError, "Archive inspection instructions differ"):
                    reader.checked_inspection_archive(candidate, self.root / (label + "-extracted"), REVISION, TREE,
                                                      self.inspection_blobs)

    def test_rehashed_source_variants_and_missing_or_extra_inputs_are_refused(self):
        for label, change, reason in (
                ("default", lambda m, r, modes: r.update(variant="default"), "variant differs"),
                ("counter", lambda m, r, modes: r.update(variant="local-letter-counter"), "variant differs"),
                ("mixed", lambda m, r, modes: r.update(counterSource={"revision": TREE}), "counterSource differs"),
                ("missing", lambda m, r, modes: r["inputs"].pop(GUIDANCE_PATH), "inputs differs"),
                ("extra", lambda m, r, modes: r["inputs"].update(extra=ordinary.identity(b"extra")), "inputs differs"),
                ("stale", lambda m, r, modes: r["inputs"].update({GUIDANCE_PATH: ordinary.identity(b"different")}),
                 "inputs differs"),
                ("mode", lambda m, r, modes: modes.update(kareero=0o644), "modes"),
                ("architecture", lambda m, r, modes: m.update(kareero=b"\x7fELF\x02\x01" + b"\0" * 14),
                 "ELF architecture"),
                ("copied-input", lambda m, r, modes: m.update({"kareero-mark.png": b"other"}), "metadata")):
            with self.subTest(label=label):
                candidate, _ = self.fixture(label, True, change)
                with self.assertRaisesRegex(RuntimeError, reason):
                    reader.checked_inspection_archive(candidate, self.root / (label + "-extracted"), REVISION, TREE,
                                                      self.inspection_blobs)

    def test_cross_refusals_require_valid_extraction_then_exact_instruction_mismatch(self):
        normal, _ = self.fixture("normal", False)
        candidate, _ = self.fixture("optional", True)
        cross = self.root / "cross"
        cross.mkdir()
        self.assertEqual(reader.cross_refusals(normal, candidate, cross, REVISION, TREE, self.blobs,
                                               self.inspection_blobs),
                         ["default-refused-inspection", "inspection-refused-default"])
        self.assertEqual((cross / "default-refusal" / "INSTALL.txt").read_bytes(), INSPECTION_TEXT)
        self.assertEqual((cross / "inspection-refusal" / "INSTALL.txt").read_bytes(), DEFAULT_TEXT)
        broken, _ = self.fixture("broken", True, lambda m, r, modes: modes.update(kareero=0o644))
        broken_cross = self.root / "broken-cross"
        broken_cross.mkdir()
        with self.assertRaisesRegex(RuntimeError, "modes"):
            reader.cross_refusals(normal, broken, broken_cross, REVISION, TREE, self.blobs, self.inspection_blobs)
        altered, _ = self.fixture("altered", True, lambda m, r, modes: m.update({"INSTALL.txt": b"wrong instructions"}))
        altered_cross = self.root / "altered-cross"
        altered_cross.mkdir()
        with self.assertRaisesRegex(RuntimeError, "Cross-check extracted unexpected instructions"):
            reader.cross_refusals(normal, altered, altered_cross, REVISION, TREE, self.blobs, self.inspection_blobs)
        mock_cross = self.root / "mock-cross"
        mock_cross.mkdir()
        with patch.object(ordinary, "checked_archive", side_effect=RuntimeError("Archive instructions differ elsewhere")):
            with self.assertRaisesRegex(RuntimeError, "elsewhere"):
                reader.cross_refusals(normal, candidate, mock_cross, REVISION, TREE, self.blobs, self.inspection_blobs)

    def test_independent_guidance_must_equal_a_regular_git_blob(self):
        repo = self.root / "repo"
        repo.mkdir()
        path = repo / GUIDANCE_PATH
        path.parent.mkdir(parents=True)
        path.write_bytes(GUIDANCE)

        def git(*args):
            return subprocess.check_output(["git", "-C", str(repo), *args]).decode().strip()

        def commit():
            git("add", ".")
            git("-c", "user.name=Local fixture", "-c", "user.email=fixture@example.invalid",
                "-c", "commit.gpgsign=false", "commit", "--quiet", "-m", "synthetic instruction fixture")
            return git("rev-parse", "HEAD")

        git("init", "--quiet")
        revision = commit()
        self.assertEqual(reader.inspection_inputs(repo, revision, self.blobs), self.inspection_blobs)
        path.write_bytes(GUIDANCE + b"changed")
        with self.assertRaises(RuntimeError):
            reader.inspection_inputs(repo, revision, self.blobs)
        path.unlink()
        revision = commit()
        with self.assertRaises(RuntimeError):
            reader.inspection_inputs(repo, revision, self.blobs)
        other = repo / "other.txt"
        other.write_bytes(GUIDANCE)
        path.symlink_to(other)
        revision = commit()
        with self.assertRaises(RuntimeError):
            reader.inspection_inputs(repo, revision, self.blobs)

    def test_receipt_is_exact_and_cross_check_cannot_be_substituted(self):
        normal, _ = self.fixture("normal", False)
        candidate, members = self.fixture("optional", True)
        product = self.root / "product"
        product.mkdir()
        args = SimpleNamespace(product=product, revision=REVISION, default_archive=normal, archive=candidate)
        env = {"GITHUB_RUN_ATTEMPT": "1", "GITHUB_REPOSITORY": "Ejupi-Labs/kareero-harness"}
        with (patch.dict(reader.os.environ, env),
              patch.object(ordinary, "provenance", return_value=("workflow_dispatch", REVISION, TREE, self.blobs)),
              patch.object(ordinary, "source_identity", return_value=(TREE, self.blobs)),
              patch.object(reader, "inspection_inputs", return_value=self.inspection_blobs),
              patch.object(reader, "verify_dependencies") as dependencies):
            code, receipt = reader.run_verification(args)
            self.assertEqual(code, 0)
            self.assertEqual(receipt, {"schema": "linux-cv-workspace-archive-v1", "outcome": "PASS",
                "sourceRevision": REVISION, "tree": TREE, "variant": VARIANT,
                "archive": ordinary.identity(candidate.read_bytes()), "ordinary": ordinary.identity(normal.read_bytes()),
                "members": {name: ordinary.identity(data) for name, data in members.items()},
                "crossChecks": ["default-refused-inspection", "inspection-refused-default"]})
            self.assertEqual(dependencies.call_count, 2)
            with patch.object(reader, "cross_refusals", return_value=[]):
                code, failed = reader.run_verification(args)
                self.assertNotEqual(code, 0)
                self.assertEqual(failed["phase"], "cross-check")

    def test_failure_is_bounded_even_for_unexpected_exception(self):
        def fail(_args, progress):
            progress["phase"] = "archive"
            raise RuntimeError("/private/fixture and private output")

        code, result = reader.run_verification(None, fail)
        self.assertNotEqual(code, 0)
        self.assertEqual(result, {"schema": "linux-cv-workspace-archive-v1", "outcome": "FAIL", "phase": "archive"})


if __name__ == "__main__":
    unittest.main()
