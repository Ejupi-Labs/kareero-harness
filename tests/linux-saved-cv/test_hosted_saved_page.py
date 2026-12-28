"""Independent controls for the hosted ARM64 test artifact contract."""

from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch


ROOT = Path(__file__).resolve().parents[2]


class HostedSavedPageTests(unittest.TestCase):
    def test_selector_listing_is_exact_and_cannot_be_a_test_result(self):
        from hosted_saved_page import SELECTOR, require_selector

        expected = f"{SELECTOR}: test\n\n1 test, 0 benchmarks\n"
        require_selector(expected)
        for value in (expected + expected, expected.replace(SELECTOR, "unrelated::test"),
                      expected.replace("1 test", "0 tests"), f"test {SELECTOR} ... ok\n"):
            with self.subTest(value=value), self.assertRaises(ValueError):
                require_selector(value)

    def test_manifest_binds_exact_files_and_compiler_without_host_paths(self):
        import hosted_saved_page as build

        source = {
            "commit": "a" * 40, "tree": "b" * 40, "runId": "123", "runAttempt": 1,
            "workflowSha256": "c" * 64, "cargoLockSha256": "d" * 64, "packageLockSha256": "e" * 64,
        }
        version = ("rustc 1.96.0 (synthetic)\n"
                   f"commit-hash: {'f' * 40}\nhost: aarch64-unknown-linux-gnu\nrelease: 1.96.0\n")
        compiler = build.compiler_identity(version)
        manifest = build.artifact_manifest(source, compiler, 1024, "0" * 64)
        self.assertEqual(set(manifest), {*source, "schema", "architecture", "elfMachine", "compiler",
                                         "selector", "executable"})
        self.assertEqual(manifest["elfMachine"], 183)
        self.assertEqual(manifest["compiler"], {"release": "1.96.0", "commit": "f" * 40,
                                               "target": "aarch64-unknown-linux-gnu"})
        self.assertEqual(manifest["executable"], {"name": build.EXECUTABLE, "bytes": 1024, "sha256": "0" * 64})
        self.assertNotIn(str(ROOT).encode(), build.canonical(manifest))
        self.assertEqual(build.canonical(manifest), build.canonical(dict(reversed(list(manifest.items())))))
        for bad in (version.replace("aarch64", "x86_64"), version.replace("release: 1.96.0", "release: 1.97.0"),
                    version + "release: 1.96.0\n"):
            with self.assertRaises(ValueError):
                build.compiler_identity(bad)

        with tempfile.TemporaryDirectory() as temporary:
            artifact = Path(temporary)
            image = artifact / build.EXECUTABLE
            receipt = artifact / build.MANIFEST
            image.write_bytes(b"synthetic executable")
            receipt.write_bytes(build.canonical(manifest))
            build.artifact_inventory(artifact)
            extra = artifact / "extra"
            extra.touch()
            with self.assertRaises(ValueError):
                build.artifact_inventory(artifact)
            extra.unlink()
            image.unlink()
            image.symlink_to(receipt)
            with self.assertRaises(ValueError):
                build.artifact_inventory(artifact)

    def test_checkout_binding_refuses_forks_retries_wrong_branch_and_dirty_index_or_tree(self):
        import hosted_saved_page as build

        commit = "a" * 40
        tree = "b" * 40
        environment = {
            "GITHUB_EVENT_NAME": "workflow_dispatch", "GITHUB_REPOSITORY": build.REPOSITORY, "GITHUB_REF": build.REF,
            "GITHUB_SHA": commit, "GITHUB_RUN_ID": "123", "GITHUB_RUN_ATTEMPT": "1", "GITHUB_WORKFLOW_SHA": commit,
            "GITHUB_WORKFLOW_REF": f"{build.REPOSITORY}/{build.WORKFLOW}@{build.REF}",
            "RUNNER_OS": "Linux", "RUNNER_ARCH": "ARM64", "GITHUB_WORKSPACE": str(ROOT),
        }
        with patch.object(build.platform, "machine", return_value="aarch64"):
            for key, value in (("GITHUB_EVENT_NAME", "push"), ("GITHUB_RUN_ATTEMPT", "2"),
                               ("GITHUB_REPOSITORY", "other/kareero-harness"), ("GITHUB_REF", "refs/heads/peer"),
                               ("GITHUB_WORKFLOW_SHA", "c" * 40), ("RUNNER_ARCH", "X64")):
                with self.subTest(key=key), patch.object(build, "read_command") as command:
                    with self.assertRaises(ValueError):
                        build.checkout_binding({**environment, key: value})
                    command.assert_not_called()
            for replies, valid in (([commit, tree, tree, ""], True), (["c" * 40], False),
                                   ([commit, tree, "d" * 40], False), ([commit, tree, tree, "?? extra"], False)):
                with self.subTest(replies=replies), patch.object(build, "read_command", side_effect=replies):
                    if valid:
                        self.assertEqual(build.checkout_binding(environment)["tree"], tree)
                    else:
                        with self.assertRaises(ValueError):
                            build.checkout_binding(environment)
