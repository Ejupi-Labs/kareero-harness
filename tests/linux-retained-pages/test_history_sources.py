"""Controls for the isolated native comparison source inventory."""

import hashlib
from pathlib import Path
import tempfile
import unittest

import history_sources as sources


class HistorySourcesTests(unittest.TestCase):
    def test_removal_fence_uses_the_exact_native_function_in_the_test_copy(self):
        signature = sources.MARKER_FUNCTION
        for incorrect in (b"", signature, signature + signature):
            with self.assertRaises(sources.SourceFailure):
                sources._expose_marker(incorrect)
        self.assertIn(b"fn removal_marker(", signature)

    def test_only_the_known_worker_can_lend_its_original_proof(self):
        for transform, signature in (
            (sources._expose_verified, b"    pub(super) fn verified("),
            (sources._expose_admission, b"pub(super) use worker::{CompletedRead, IssuedRead};"),
        ):
            for incorrect in (b"", signature, signature + signature):
                with self.assertRaises(sources.SourceFailure):
                    transform(incorrect)

    def test_patch_requires_exactly_one_original_anchor(self):
        for invalid in (b"nothing", b"before before"):
            with self.assertRaises(sources.SourceFailure):
                sources._replace(invalid, b"before", b"after")
        self.assertEqual(sources._replace(b"a before z", b"before", b"after"), b"a after z")

    def test_source_has_to_be_regular_and_match_the_committed_blob(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            path = root / "member"
            data = b"original\n"
            oid = hashlib.sha1(b"blob 9\0" + data).hexdigest()
            path.write_bytes(data)
            self.assertEqual(sources._original(root, "member", oid), data)
            path.write_bytes(b"changed!\n")
            with self.assertRaises(sources.SourceFailure):
                sources._original(root, "member", oid)
            path.rename(root / "alternate")
            path.symlink_to("alternate")
            with self.assertRaises(sources.SourceFailure):
                sources._original(root, "member", oid)

    def test_derivative_verification_rejects_replaced_member_and_extra_output(self):
        with tempfile.TemporaryDirectory() as directory:
            target = Path(directory) / "derivative"
            target.mkdir(mode=0o700)
            source = target / "Cargo.lock"
            source.write_bytes(b"locked\n")
            sources._verify_target(target, {"Cargo.lock": b"locked\n"})
            extra = target / "untracked"
            extra.mkdir()
            with self.assertRaises(sources.SourceFailure):
                sources._verify_target(target, {"Cargo.lock": b"locked\n"})
            extra.rmdir()
            source.write_bytes(b"other\n")
            with self.assertRaises(sources.SourceFailure):
                sources._verify_target(target, {"Cargo.lock": b"locked\n"})
            source.unlink()
            source.symlink_to("elsewhere")
            with self.assertRaises(sources.SourceFailure):
                sources._verify_target(target, {"Cargo.lock": b"locked\n"})
