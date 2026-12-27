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
    def test_only_the_first_dedicated_dispatch_can_publish_the_two_fixed_files(self):
        workflow = (ROOT / ".github/workflows/check.yml").read_text(encoding="utf-8")
        self.assertIn("      build_installed_word_verifier:\n", workflow)
        control = workflow.split("      build_installed_word_verifier:\n", 1)[1].split("\n\n", 1)[0]
        self.assertIn("        type: boolean\n        default: false", control)
        self.assertEqual(workflow.count("\n  installed-word-verifier-arm64:\n"), 1)
        job = workflow.split("\n  installed-word-verifier-arm64:\n", 1)[1].split("\n  ordinary-saved-pages-arm64:", 1)[0]
        self.assertEqual(" ".join(job.split("runs-on:", 1)[0].split()), (
            "if: >- github.event_name == 'workflow_dispatch' && github.repository == 'Ejupi-Labs/kareero-harness' && "
            "github.ref == 'refs/heads/feature/view-the-original-saved-word-pages' && github.run_attempt == 1 && "
            "inputs.build_installed_word_verifier == true && inputs.build_saved_page_verifier == false"
        ))
        for required in (
            "runs-on: ubuntu-26.04-arm", "timeout-minutes: 50", "RUSTUP_TOOLCHAIN: 1.96.0",
            "actions/checkout@d23441a48e516b6c34aea4fa41551a30e30af803", "persist-credentials: false",
            "actions/setup-node@249970729cb0ef3589644e2896645e5dc5ba9c38", "package-manager-cache: false",
            'work="$RUNNER_TEMP/installed-word-verifier-build"', 'export CARGO_TARGET_DIR="$work/target"',
            "cargo test --manifest-path src-tauri/Cargo.toml --package kareero --lib --locked "
            "--no-default-features --no-run --message-format json",
            "actions/upload-artifact@ea165f8d65b6e75b540449e92b4886f43607fa02",
            "if-no-files-found: error", "retention-days: 1", "test_hosted_installed_word.py",
            "name: installed-word-verifier-arm64-${{ github.sha }}-${{ github.run_id }}-${{ github.run_attempt }}",
        ):
            self.assertEqual(job.count(required), 1, required)
        self.assertEqual([line.split()[-1] for line in job.splitlines() if "hosted_installed_word.py " in line
                          and "test_hosted" not in line], ["preflight", "stage", "verify"])
        for forbidden in ("secrets.", "self-hosted", "saved-page-verifier-", "hosted_saved_page.py",
                          "--nocapture", "--ignored", "cache: npm", "KAREERO_CONTROLLED_RECORDED_WORD"):
            self.assertNotIn(forbidden, job)
        self.assertEqual(job.count("actions/upload-artifact@"), 1)
        uploaded = job.split("          path: |\n", 1)[1].split("\n          if-no-files-found:", 1)[0]
        self.assertEqual([line.strip() for line in uploaded.splitlines()], [
            "${{ runner.temp }}/installed-word-verifier-artifact/" + name
            for name in ("kareero-installed-word-verifier", "manifest.json")
        ])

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
