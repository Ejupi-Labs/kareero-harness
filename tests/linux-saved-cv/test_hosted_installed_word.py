"""Independent controls for compiling the installed Word verifier."""

import hashlib
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch


ROOT = Path(__file__).resolve().parents[2]


class InstalledWordBuildTests(unittest.TestCase):
    def test_only_the_five_fully_qualified_ignored_actor_listings_are_eligible(self):
        import hosted_installed_word as build
        import first_reservation as first
        import ordinary_publication as publication
        import hosted_saved_page as other

        required = (publication.SELECTOR, publication.PUBLISHED_SELECTOR, publication.INSPECTION_SELECTOR,
                    first.RESERVATION_SELECTOR, first.WRITER_SELECTOR)
        self.assertEqual(tuple(build.SELECTORS), required)
        self.assertEqual(len(set(required)), 5)
        for selector in required:
            listing = f"{selector}: test\n\n1 test, 0 benchmarks\n"
            build.require_selector(listing, selector)
            for refused in ("", listing + listing, listing.replace("1 test", "2 tests"),
                            listing.replace(selector, other.SELECTOR), listing.replace("test\n", "ok\n"),
                            listing.replace(selector, selector.rsplit("::", 1)[1])):
                with self.subTest(selector=selector), self.assertRaises(ValueError):
                    build.require_selector(refused, selector)

    def test_exact_dispatch_and_clean_index_are_both_required(self):
        import hosted_installed_word as build

        revision, tree = "a" * 40, "b" * 40
        event = {"ref": build.REF.removeprefix("refs/heads/"), "repository": {"full_name": build.REPOSITORY},
                 "inputs": {build.INPUT: "true", build.CONTROLLED_INPUT: "false"}}
        with tempfile.TemporaryDirectory() as temporary, patch.object(build.platform, "machine", return_value="aarch64"):
            path = Path(temporary) / "dispatch.json"
            path.write_text(json.dumps(event))
            environment = {
                "GITHUB_EVENT_NAME": "workflow_dispatch", "GITHUB_REPOSITORY": build.REPOSITORY, "GITHUB_REF": build.REF,
                "GITHUB_SHA": revision, "GITHUB_RUN_ID": "123", "GITHUB_RUN_ATTEMPT": "1", "GITHUB_WORKFLOW_SHA": revision,
                "GITHUB_WORKFLOW_REF": f"{build.REPOSITORY}/{build.WORKFLOW}@{build.REF}", "RUNNER_ENVIRONMENT": "github-hosted",
                "RUNNER_OS": "Linux", "RUNNER_ARCH": "ARM64", "GITHUB_WORKSPACE": str(ROOT),
                "GITHUB_EVENT_PATH": str(path), "GITHUB_JOB": build.JOB, "GITHUB_WORKFLOW": "Checks", "GITHUB_REF_TYPE": "branch",
            }
            for key, value in (("GITHUB_EVENT_NAME", "push"), ("GITHUB_RUN_ATTEMPT", "2"),
                               ("GITHUB_REPOSITORY", "other/kareero-harness"), ("GITHUB_REF", "refs/heads/feature/verify-original-saved-cv"),
                               ("GITHUB_JOB", "saved-page-verifier-arm64"), ("RUNNER_ENVIRONMENT", "self-hosted"),
                               ("GITHUB_WORKFLOW_SHA", "c" * 40), ("RUNNER_ARCH", "X64"), ("GITHUB_RUN_ID", "00123")):
                with self.subTest(key=key), patch.object(build, "read_command") as command:
                    with self.assertRaises(ValueError):
                        build.checkout_binding({**environment, key: value})
                    command.assert_not_called()
            for replies, valid in (([revision, tree, tree, ""], True), (["c" * 40], False),
                                   ([revision, tree, "d" * 40], False), ([revision, tree, tree, "?? extra"], False)):
                with self.subTest(replies=replies), patch.object(build, "read_command", side_effect=replies), (
                    patch.object(build, "sha256", return_value="e" * 64)
                ):
                    if valid:
                        binding = build.checkout_binding(environment)
                        self.assertEqual(binding["tree"], tree)
                        self.assertEqual(binding["eventSha256"], hashlib.sha256(path.read_bytes()).hexdigest())
                    else:
                        with self.assertRaises(ValueError):
                            build.checkout_binding(environment)
            for inputs in ({}, {build.INPUT: False}, {build.INPUT: 1}, {build.INPUT: True, build.CONTROLLED_INPUT: "true"},
                           {build.CONTROLLED_INPUT: "true"}, {build.INPUT: "true", "selector": "other"}):
                path.write_text(json.dumps({**event, "inputs": inputs}))
                with self.subTest(inputs=inputs), self.assertRaises(ValueError):
                    build.dispatch_inputs(environment)
            path.write_text(json.dumps(event).replace('"inputs":', '"inputs": {}, "inputs":'))
            with self.assertRaises(ValueError):
                build.dispatch_inputs(environment)

    def test_only_the_held_executable_can_list_each_selector(self):
        import hosted_installed_word as build
        from types import SimpleNamespace

        payload = b"synthetic inert test input" * 8
        digest = hashlib.sha256(payload).hexdigest()
        with tempfile.TemporaryDirectory() as temporary:
            work = Path(temporary)
            image = work / build.EXECUTABLE
            image.write_bytes(payload)
            seen = []

            def listing(command, **options):
                selector = build.SELECTORS[len(seen)]
                self.assertEqual(command, [str(image), "--list", "--ignored", "--exact", selector])
                descriptor, = options["pass_fds"]
                self.assertEqual(options["executable"], f"/proc/self/fd/{descriptor}")
                self.assertEqual(os.fstat(descriptor).st_ino, image.stat().st_ino)
                self.assertNotIn("KAREERO_CONTROLLED_RECORDED_WORD", options["env"])
                seen.append(selector)
                return SimpleNamespace(stdout=f"{selector}: test\n\n1 test, 0 benchmarks\n".encode(), stderr=b"")

            with patch.object(build, "arm64_image_digest", return_value=digest), (
                patch.object(build.subprocess, "run", side_effect=listing)
            ):
                build.list_actors(image, work, len(payload), digest)
            self.assertEqual(seen, list(build.SELECTORS))
            seen.clear()

            def replace(command, **options):
                reply = listing(command, **options)
                image.unlink()
                image.write_bytes(payload)
                return reply

            with patch.object(build, "arm64_image_digest", return_value=digest), (
                patch.object(build.subprocess, "run", side_effect=replace)
            ), self.assertRaises(ValueError):
                build.list_actors(image, work, len(payload), digest)
            self.assertEqual(seen, [build.SELECTORS[0]])

    def test_staged_manifest_and_reread_refuse_substitution_or_crossed_profiles(self):
        import hosted_installed_word as build

        binding = {
            "commit": "a" * 40, "tree": "b" * 40, "runId": "123", "runAttempt": 1, "eventSha256": "1" * 64,
            "workflowSha256": "c" * 64, "cargoLockSha256": "d" * 64, "packageLockSha256": "e" * 64,
        }
        version = ("rustc 1.96.0 (synthetic)\n"
                   f"commit-hash: {'f' * 40}\nhost: aarch64-unknown-linux-gnu\nrelease: 1.96.0\n")
        with tempfile.TemporaryDirectory() as temporary:
            directory = Path(temporary)
            work = directory / build.BUILD
            work.mkdir()
            stage = directory / build.ARTIFACT
            (work / "source.json").write_bytes(build.canonical(binding))
            (work / "metadata.json").write_text("{}")
            (work / "cargo.jsonl").write_text("")
            original = work / "test-image"
            original.write_bytes(b"synthetic test payload" * 5)
            digest = build.sha256(original)
            with (patch.object(build, "select_arm64_artifact", return_value=(original, digest)),
                  patch.object(build, "read_command", return_value=version), patch.object(build, "list_actors") as check,
                  patch.object(build, "arm64_image_digest", side_effect=build.sha256)):
                staged = build.stage_or_verify("stage", work, stage, binding)
                image = stage / build.EXECUTABLE
                check.assert_called_once_with(image, work, original.stat().st_size, digest)
                manifest = stage / build.MANIFEST
                record = json.loads(manifest.read_bytes())
                self.assertEqual(record["schema"], "kareero-installed-word-verifier-v1")
                self.assertEqual(record["artifactName"], f"installed-word-verifier-arm64-{'a' * 40}-123-1")
                self.assertEqual(record["selectors"], list(build.SELECTORS))
                self.assertEqual(record["executable"], {"name": build.EXECUTABLE, "bytes": image.stat().st_size, "sha256": digest})
                self.assertNotIn(str(ROOT).encode(), manifest.read_bytes())
                self.assertEqual(staged, (digest, build.sha256(manifest)))
                self.assertEqual(build.stage_or_verify("verify", work, stage, binding), staged)
                with self.assertRaises(ValueError):
                    build.stage_or_verify("verify", work, stage, {**binding, "tree": "3" * 40})
                for field, value in (("schema", "kareero-saved-page-verifier-v1"), ("selectors", record["selectors"][:-1]),
                                     ("runAttempt", 2), ("eventSha256", "0" * 64)):
                    manifest.write_bytes(build.canonical({**record, field: value}))
                    with self.subTest(field=field), self.assertRaises(ValueError):
                        build.stage_or_verify("verify", work, stage, binding)
                manifest.write_bytes(build.canonical(record))
                extra = stage / "extra"
                extra.touch()
                with self.assertRaises(ValueError):
                    build.stage_or_verify("verify", work, stage, binding)
                extra.unlink()
                image.unlink()
                image.write_bytes(b"x" * original.stat().st_size)
                with self.assertRaises(ValueError):
                    build.stage_or_verify("verify", work, stage, binding)
                image.unlink()
                image.symlink_to(original)
                with self.assertRaises(ValueError):
                    build.stage_or_verify("verify", work, stage, binding)
