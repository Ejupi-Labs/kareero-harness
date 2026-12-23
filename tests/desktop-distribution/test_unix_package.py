"""Regression checks for the native package builder's paired executable inputs."""
from concurrent.futures import ThreadPoolExecutor
import contextlib
import hashlib
import json
import os
import subprocess
from pathlib import Path
import plistlib
import platform
import shutil
import sys
import tarfile
import tempfile
from threading import Event
from types import SimpleNamespace
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools/distribution"))
import package_unix as package

INSPECTION_INPUT = "tools/distribution/linux-cv-inspection.txt"
INSPECTION_TITLE = b"Create workspace for CV inspection records"
INSPECTION_GUIDANCE = INSPECTION_TITLE + b"\n\nSynthetic independently reviewed instruction.\n"
INSPECTION_VARIANT = "cv-inspection-workspace"


class DesktopBuildTests(unittest.TestCase):
    def assert_builds_pair(self, system, target, machine, enable_counter_on_second_build=False,
                           enable_inspection_on_second_build=False):
        with tempfile.TemporaryDirectory() as temp, contextlib.ExitStack() as context:
            product = Path(temp) / "product"
            config_dir = product / "src-tauri"
            config_dir.mkdir(parents=True)
            base_file = ROOT / "src-tauri/tauri.conf.json"
            shutil.copyfile(base_file, config_dir / "tauri.conf.json")
            base = json.loads(base_file.read_bytes())
            self.assertEqual(base["identifier"], "com.ejupilabs.kareero")
            target_dir = Path(temp) / "cargo-target"

            def stage(*args, **_kwargs):
                archive = args[2] / "package.zip"
                archive.write_bytes(b"packaging callback")
                return archive

            context.enter_context(patch.object(package.sys, "platform", system))
            context.enter_context(patch.object(package.platform, "machine", return_value=machine))
            context.enter_context(patch.object(package.platform, "platform", return_value=system))
            context.enter_context(patch.object(package, "revision", return_value="a" * 40))
            context.enter_context(patch.object(package, "output", return_value=json.dumps({"target_directory": str(target_dir)})))
            invoked = context.enter_context(patch.object(package, "command"))
            if system == "linux":
                def source_snapshot(product, _rev, _counter, *, cv_inspection_workspace=False):
                    paths = {"src-tauri/tauri.conf.json": (product / "src-tauri/tauri.conf.json").read_bytes()}
                    selected = product / package.LINUX_OVERLAY
                    if selected.exists():
                        paths[package.LINUX_OVERLAY] = selected.read_bytes()
                    if cv_inspection_workspace:
                        paths[INSPECTION_INPUT] = INSPECTION_GUIDANCE
                    return "b" * 40, paths
                context.enter_context(patch.object(package, "capture_linux_source", side_effect=source_snapshot))
            context.enter_context(patch.object(package, "verify_counter_source"))
            archive = context.enter_context(patch.object(package, "linux_archive" if system == "linux" else "mac_archive", side_effect=stage))
            context.enter_context(patch("builtins.print"))
            file = config_dir / f"tauri.{target}.conf.json"
            changed = {"identifier": "org.example.private-goal-review", "version": "0.2.0"}
            overlays = ({}, changed, changed, {}) if enable_counter_on_second_build else ({}, changed, {})
            counter_builds = set()
            for run, overlay in enumerate(overlays):
                with self.subTest(system=system, run=run):
                    if overlay:
                        file.write_text(json.dumps(overlay))
                    elif file.exists():
                        file.unlink()
                    invoked.reset_mock()
                    source = Path(temp) / "pinned llama source" if enable_counter_on_second_build and run in (1, 2) else None
                    inspection = enable_inspection_on_second_build and run == 1
                    if inspection:
                        package.build(product, Path(temp) / f"distribution-{run}", cv_inspection_workspace=True)
                    else:
                        package.build(product, Path(temp) / f"distribution-{run}", source)
                    calls = [call.args[0] for call in invoked.call_args_list]
                    desktop, = [call for call in invoked.call_args_list if call.args[0][0] == "node"]
                    tauri, _, desktop_env = desktop.args
                    forwarded = tauri[tauri.index("--") + 1:]
                    self.assertEqual(forwarded, ["--locked", "--bin", "kareero", "--bin", "kareero-cli"])
                    self.assertEqual(json.loads(tauri[tauri.index("--config") + 1]), overlay)
                    cargo_bins = [args[args.index("--bin") + 1] for args in calls if args[:2] == ["cargo", "build"]]
                    self.assertEqual(archive.call_args.args[1], target_dir / "release")
                    self.assertEqual(archive.call_args.args[4], overlay.get("version", base["version"]))
                    if system == "linux":
                        self.assertEqual(cargo_bins, ["kareero-connection-secret", "kareero-listing-host"])
                        self.assertIn("--no-bundle", tauri)
                        self.assertEqual(desktop_env[package.LINUX_PACKAGE_REVISION], "a" * 40)
                        options = {"local_letter_counter": source is not None}
                        if inspection:
                            options["cv_inspection_workspace"] = True
                        self.assertEqual(archive.call_args.kwargs, options)
                    else:
                        self.assertEqual(cargo_bins, ["kareero-connection-secret"])
                        self.assertEqual(tauri[tauri.index("--bundles") + 1], "app")
                        self.assertIn("--no-sign", tauri)
                        self.assertEqual(archive.call_args.args[5], overlay.get("identifier", base["identifier"]))
                    if source is not None:
                        self.assertEqual(tauri[tauri.index("--features") + 1], "local-letter-counter")
                        self.assertEqual(desktop_env[package.LOCAL_LETTER_COUNTER_SOURCE], str(source))
                        request = desktop_env[package.LOCAL_LETTER_COUNTER_PACKAGE_BUILD]
                        self.assertRegex(request, r"^[a-f0-9]{32}$")
                        self.assertNotIn(request, counter_builds)
                        counter_builds.add(request)
                    elif inspection:
                        self.assertEqual(tauri[tauri.index("--features") + 1], INSPECTION_VARIANT)
                        self.assertNotIn(package.LOCAL_LETTER_COUNTER_SOURCE, desktop_env)
                        self.assertNotIn(package.LOCAL_LETTER_COUNTER_PACKAGE_BUILD, desktop_env)
                    else:
                        self.assertNotIn("--features", tauri)

    def test_linux_builds_both_entry_points_before_the_separate_receiver(self):
        self.assert_builds_pair("linux", "linux", "x86_64")

    def test_macos_builds_both_entry_points_for_the_same_app_bundle(self):
        self.assert_builds_pair("darwin", "macos", "arm64")

    def test_linux_arm64_can_package_fresh_counter_builds_between_two_default_builds(self):
        self.assert_builds_pair("linux", "linux", "aarch64", enable_counter_on_second_build=True)

    def test_linux_inspection_packages_both_programs_between_default_builds(self):
        for machine in ("x86_64", "aarch64"):
            self.assert_builds_pair("linux", "linux", machine, enable_inspection_on_second_build=True)

    def test_inspection_is_explicit_linux_only_and_cannot_combine_with_the_counter(self):
        for system, machine, source in (("darwin", "arm64", None), ("linux", "aarch64", ROOT)):
            with (self.subTest(system=system, source=source), patch.object(package.sys, "platform", system),
                  patch.object(package.platform, "machine", return_value=machine),
                  patch.object(package, "revision", return_value="a" * 40), patch.object(package, "command") as command):
                with self.assertRaises(ValueError):
                    package.build(ROOT, ROOT, source, cv_inspection_workspace=True)
                command.assert_not_called()

    def test_command_selects_only_the_explicit_inspection_option(self):
        args = ["package_unix.py", "--product", str(ROOT), "--output", str(ROOT)]
        with patch.object(package, "build") as build, patch.object(package.sys, "argv", args + ["--cv-inspection-workspace"]):
            package.main()
            build.assert_called_once_with(ROOT.resolve(), ROOT.resolve(), None, cv_inspection_workspace=True)
        with patch.object(package, "build") as build, patch.object(package.sys, "argv", args):
            package.main()
            build.assert_called_once_with(ROOT.resolve(), ROOT.resolve(), None)
        counter_args = ["--local-letter-counter-source", str(ROOT)]
        with patch.object(package, "build") as build, patch.object(package.sys, "argv", args + counter_args):
            package.main()
            build.assert_called_once_with(ROOT.resolve(), ROOT.resolve(), ROOT.resolve())
        for invalid in (["--cv-inspection-workspace", *counter_args], ["--cv-inspection-workspac"],
                        ["--cv"], ["--cv-inspection-workspace", "--cv-inspection-workspace"]):
            with (self.subTest(invalid=invalid), patch.object(package, "build") as build,
                  patch.object(package.sys, "argv", args + invalid), patch.object(package.sys, "stderr")):
                with self.assertRaises(SystemExit):
                    package.main()
                build.assert_not_called()

    def test_other_platforms_refuse_the_optional_counter_before_building(self):
        for system, machine in [("linux", "x86_64"), ("darwin", "arm64")]:
            with (
                self.subTest(system=system, machine=machine),
                patch.object(package.sys, "platform", system),
                patch.object(package.platform, "machine", return_value=machine),
                patch.object(package, "revision", return_value="a" * 40),
                patch.object(package, "command") as command,
            ):
                with self.assertRaisesRegex(ValueError, "requires a native Linux ARM64 build"):
                    package.build(ROOT, ROOT, ROOT)
                command.assert_not_called()

    def test_package_program_check_rejects_mismatched_identity_and_runtime_lookup(self):
        binary = Path("kareero")
        rev = "a" * 40
        with (
            patch.object(package.subprocess, "run", return_value=SimpleNamespace(stdout=f"{rev} counter\n")) as run,
            patch.object(package, "output", return_value="Shared library: [libstdc++.so.6]") as dynamic,
        ):
            package.verify_linux_package_program(binary, ROOT, rev, enabled=True)
            self.assertEqual(run.call_args.args[0], [binary, "--check-linux-package"])
            for rejected in ["Shared library: [libllama.so.1]", "0x0 (RUNPATH) /some/library"]:
                dynamic.return_value = rejected
                with self.assertRaisesRegex(ValueError, "runtime search path"):
                    package.verify_linux_package_program(binary, ROOT, rev, enabled=True)
            with self.assertRaisesRegex(ValueError, "default"):
                package.verify_linux_package_program(binary, ROOT, rev, enabled=False)
            run.return_value.stdout = f"{'b' * 40} counter\n"
            with self.assertRaisesRegex(ValueError, "did not verify"):
                package.verify_linux_package_program(binary, ROOT, rev, enabled=True)

    def test_inspection_diagnostic_requires_exact_variant_and_revision_on_both_programs(self):
        rev = "a" * 40
        for binary in (Path("kareero"), Path("kareero-cli")):
            with (self.subTest(binary=binary),
                  patch.object(package.subprocess, "run", return_value=SimpleNamespace(stdout=f"{rev} {INSPECTION_VARIANT}\n".encode(), stderr=b"")) as run,
                  patch.object(package, "output", return_value="Shared library: [libstdc++.so.6]")):
                package.verify_linux_package_program(binary, ROOT, rev, enabled=False, cv_inspection_workspace=True)
                self.assertEqual(run.call_args.args[0], [binary, "--check-linux-package"])
                for bad in (f"{rev} default\n", f"{rev} counter\n", f"{rev} counter {INSPECTION_VARIANT}\n",
                            f"{'b' * 40} {INSPECTION_VARIANT}\n", f" {rev} {INSPECTION_VARIANT}\n",
                            f"{rev} {INSPECTION_VARIANT}\n\n", f"{rev} {INSPECTION_VARIANT}\r\n"):
                    run.return_value.stdout = bad.encode()
                    with self.assertRaisesRegex(ValueError, "did not verify"):
                        package.verify_linux_package_program(binary, ROOT, rev, enabled=False, cv_inspection_workspace=True)
                run.return_value.stdout = f"{rev} {INSPECTION_VARIANT}\n".encode()
                run.return_value.stderr = b"unexpected"
                with self.assertRaisesRegex(ValueError, "did not verify"):
                    package.verify_linux_package_program(binary, ROOT, rev, enabled=False, cv_inspection_workspace=True)
                run.return_value.stdout = f"{rev} {INSPECTION_VARIANT}\n"
                with self.assertRaisesRegex(ValueError, "did not verify"):
                    package.verify_linux_package_program(binary, ROOT, rev, enabled=False)


def committed_product(root):
    """Small genuine Git fixture; no product checkout or application is used."""
    product = root / "product"
    product.mkdir()
    for name in (*package.LINUX_SOURCE_INPUTS, *package.COUNTER_INPUTS):
        target = product / name
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(ROOT / name, target)
    (product / INSPECTION_INPUT).write_bytes(INSPECTION_GUIDANCE)
    def git(*args):
        return subprocess.check_output(["git", "-C", str(product), *args], text=True).strip()
    git("init", "--quiet")
    git("add", ".")
    git("-c", "user.name=Local fixture", "-c", "user.email=fixture@example.invalid",
        "-c", "commit.gpgsign=false", "commit", "--quiet", "-m", "synthetic packaging fixture")
    return product, git("rev-parse", "HEAD")


class LinuxArchiveTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.product, self.rev = committed_product(self.root)
        packager_location = patch.object(package, "HERE", self.product / "tools/distribution")
        self.addCleanup(packager_location.stop)
        packager_location.start()
        self.package_program = package.verify_linux_package_program
        verifier = patch.object(package, "verify_linux_package_program")
        self.addCleanup(verifier.stop)
        self.verify = verifier.start()
        desktop_dbus = patch.object(package, "check_linux_desktop_dbus")
        self.addCleanup(desktop_dbus.stop)
        self.check_dbus = desktop_dbus.start()
        for name in ("kareero", "kareero-cli", "kareero-listing-host", "kareero-connection-secret"):
            (self.root / name).write_bytes(b"\x7fELF\x02\x01" + b"\x00" * 12 + b"\x3e\x00" + name.encode())

    def archive(self):
        with patch.object(package.platform, "machine", return_value="x86_64"):
            return package.linux_archive(self.product, self.root, self.root, self.rev, "0.1.0")

    def inspection_archive(self):
        with patch.object(package.platform, "machine", return_value="x86_64"):
            return package.linux_archive(self.product, self.root, self.root, self.rev, "0.1.0", cv_inspection_workspace=True)

    def recommit(self, path, body):
        file = self.product / path
        if body is None:
            file.unlink()
        else:
            file.write_bytes(body)
        subprocess.run(["git", "-C", str(self.product), "add", "--", path], check=True)
        subprocess.run(["git", "-C", str(self.product), "-c", "user.name=Local fixture",
                        "-c", "user.email=fixture@example.invalid", "-c", "commit.gpgsign=false",
                        "commit", "--quiet", "-m", "change synthetic package input"], check=True)
        self.rev = package.revision(self.product, pinned=True)

    def test_archive_records_the_exact_executable_helper(self):
        archive = self.archive()
        self.check_dbus.assert_called_once_with((self.root / "kareero").read_bytes())
        with tarfile.open(archive, "r:gz") as tar:
            base = archive.name[:-7]
            member = tar.getmember(f"{base}/kareero-connection-secret")
            payload = tar.extractfile(member).read()
            manifest = json.load(tar.extractfile(f"{base}/release.json"))
        self.assertEqual(member.mode, 0o755)
        self.assertEqual(payload, (self.root / "kareero-connection-secret").read_bytes())
        self.assertEqual(manifest["format"], 3)
        self.assertEqual(manifest["files"]["kareero-connection-secret"],
                         {"sha256": hashlib.sha256(payload).hexdigest(), "bytes": len(payload)})

    def test_archive_records_code_license_and_exact_source_inputs(self):
        archive = self.archive()
        with tarfile.open(archive, "r:gz") as payload:
            base = archive.name[:-7]
            license_bytes = payload.extractfile(f"{base}/LICENSE").read()
            source = json.load(payload.extractfile(f"{base}/SOURCE.json"))
            manifest = json.load(payload.extractfile(f"{base}/release.json"))
            self.assertEqual(license_bytes, (ROOT / "LICENSE").read_bytes())
            self.assertEqual(source["repository"], "https://github.com/Ejupi-Labs/kareero-harness")
            self.assertEqual(source["license"]["spdx"], "AGPL-3.0-only")
            self.assertEqual(source["variant"], "default")
            self.assertEqual(source["revision"], self.rev)
            self.assertEqual(source["tree"], package.output(["git", "rev-parse", "HEAD^{tree}"], self.product))
            self.assertEqual(source["sourceUrl"], source["repository"]+"/tree/"+self.rev)
            self.assertEqual(set(manifest["files"]), set(package.LINUX_BINS)|{"LICENSE","SOURCE.json","INSTALL.txt","linux_install.py","pair_listing_browser.py","kareero-mark.png"})
            self.assertEqual(set(source["inputs"]), set(package.LINUX_SOURCE_INPUTS))
            self.assertEqual({Path(member.name).name: member.mode for member in payload.getmembers()},
                             {name: 0o755 if name in package.LINUX_BINS or name.endswith(".py") else 0o644
                              for name in set(manifest["files"]) | {"release.json"}})
            for name, pin in source["inputs"].items():
                self.assertEqual(package.identity(package.git_source(["show", f"{self.rev}:{name}"], self.product, text=False)), pin)
            self.assertEqual(source["inputs"]["LICENSE"], package.identity(license_bytes))
            install = payload.extractfile(f"{base}/INSTALL.txt").read()
            for name, body in (("LICENSE", license_bytes), ("INSTALL.txt", install)):
                self.assertEqual(manifest["files"][name], {"bytes": len(body), "sha256": hashlib.sha256(body).hexdigest()})

    def test_inspection_archive_prepends_the_exact_tracked_guidance_only_for_that_variant(self):
        ordinary, inspection = self.archive(), self.inspection_archive()
        self.assertTrue(inspection.name.endswith("-cv-inspection-workspace.tar.gz"))
        self.assertNotIn(INSPECTION_VARIANT, ordinary.name)
        with tarfile.open(ordinary) as default_tar, tarfile.open(inspection) as inspection_tar:
            left, right = ordinary.name[:-7], inspection.name[:-7]
            normal = default_tar.extractfile(left + '/INSTALL.txt').read()
            guided = inspection_tar.extractfile(right + '/INSTALL.txt').read()
            self.assertEqual(guided, INSPECTION_GUIDANCE + b"\n" + normal)
            self.assertEqual(guided.splitlines()[0], INSPECTION_TITLE)
            self.assertNotIn(INSPECTION_TITLE, normal)
            record = json.load(inspection_tar.extractfile(right + '/SOURCE.json'))
            baseline = json.load(default_tar.extractfile(left + '/SOURCE.json'))
            manifest = json.load(inspection_tar.extractfile(right + '/release.json'))
            standard_manifest = json.load(default_tar.extractfile(left + '/release.json'))
            self.assertEqual(record['variant'], INSPECTION_VARIANT)
            self.assertIsNone(record['counterSource'])
            self.assertEqual(record['inputs'], {**baseline['inputs'], INSPECTION_INPUT: package.identity(INSPECTION_GUIDANCE)})
            self.assertEqual(record['install'], package.identity(guided))
            self.assertEqual(manifest['format'], 3)
            self.assertEqual(set(manifest['files']), set(standard_manifest['files']))
        self.assertEqual([call.kwargs for call in self.verify.call_args_list],
                         [{}, {}, {'cv_inspection_workspace': True}, {'cv_inspection_workspace': True}])

    def test_invalid_guidance_and_combined_variants_do_not_create_an_archive(self):
        with patch.object(package.platform, 'machine', return_value='aarch64'):
            with self.assertRaises(ValueError):
                package.linux_archive(self.product, self.root, self.root, self.rev, '0.1.0',
                                      local_letter_counter=True, cv_inspection_workspace=True)
        for body in (b"\n" + INSPECTION_GUIDANCE, INSPECTION_GUIDANCE + b"\n",
                     INSPECTION_GUIDANCE.rstrip(), INSPECTION_GUIDANCE + INSPECTION_TITLE + b"\n", None):
            with self.subTest(body=body):
                self.recommit(INSPECTION_INPUT, body)
                with self.assertRaises((ValueError, subprocess.CalledProcessError)):
                    self.inspection_archive()
                self.assertEqual(list(self.root.glob('*.tar.gz')), [])
        self.assertEqual(self.verify.call_count, 0)

    def test_the_optional_input_must_be_an_ordinary_tracked_file(self):
        self.recommit(INSPECTION_INPUT, None)
        (self.product / INSPECTION_INPUT).write_bytes(INSPECTION_GUIDANCE)
        with self.assertRaises((ValueError, subprocess.CalledProcessError)):
            self.inspection_archive()
        self.assertEqual(list(self.root.glob('*.tar.gz')), [])

    def test_dirty_source_holds_before_archive(self):
        (self.product / "LICENSE").write_bytes(b"changed")
        with self.assertRaises((ValueError, subprocess.CalledProcessError)):
            self.archive()
        self.assertEqual(list(self.root.glob("*.tar.gz")), [])

    def test_committed_wrong_license_is_refused_even_when_clean(self):
        (self.product / "LICENSE").write_bytes(b"x" * 34523)
        subprocess.run(["git", "-C", str(self.product), "add", "LICENSE"], check=True)
        subprocess.run(["git", "-C", str(self.product), "-c", "user.name=Local fixture",
                        "-c", "user.email=fixture@example.invalid", "-c", "commit.gpgsign=false",
                        "commit", "--quiet", "-m", "wrong fixture license"], check=True)
        self.rev = package.revision(self.product)
        with self.assertRaisesRegex(ValueError, "root LICENSE"):
            self.archive()
        self.assertEqual(list(self.root.glob("*.tar.gz")), [])

    def test_source_record_is_deterministic_and_does_not_use_checkout_remote(self):
        tree, captured = package.capture_linux_source(self.product, self.rev, False)
        subprocess.run(["git", "-C", str(self.product), "config", "remote.origin.url",
                        "file:///synthetic/private/source"], check=True)
        first = package.linux_source_record(self.rev, tree, "x86_64", "0.1.0", False, captured, b"example instructions")
        self.assertEqual(first, package.linux_source_record(self.rev, tree, "x86_64", "0.1.0", False, captured, b"example instructions"))
        self.assertNotIn(str(self.product).encode(), first)
        self.assertNotIn(b"/synthetic/private", first)

    def test_replacement_tree_cannot_change_public_commit_record(self):
        def git(*args):
            return subprocess.check_output(["git", "-C", str(self.product), *args], text=True).strip()
        original_tree = git("--no-replace-objects", "rev-parse", "HEAD^{tree}")
        with (self.product / "package.json").open("ab") as file:
            file.write(b"\n")
        git("add", "package.json")
        git("-c", "user.name=Local fixture", "-c", "user.email=fixture@example.invalid",
            "-c", "commit.gpgsign=false", "commit", "--quiet", "-m", "replacement fixture")
        replacement = git("rev-parse", "HEAD")
        git("reset", "--hard", self.rev)
        git("replace", self.rev, replacement)
        git("read-tree", "--reset", "-u", "HEAD")
        self.assertEqual(git("rev-parse", "HEAD"), self.rev)
        self.assertEqual(git("status", "--porcelain"), "")
        replacement_tree = git("rev-parse", "HEAD^{tree}")
        self.assertNotEqual(replacement_tree, original_tree)
        try:
            archive = self.archive()
        except (ValueError, subprocess.CalledProcessError):
            self.assertEqual(list(self.root.glob("*.tar.gz")), [])
        else:
            with tarfile.open(archive, "r:gz") as payload:
                base = archive.name[:-7]
                record = json.load(payload.extractfile(f"{base}/SOURCE.json"))
            self.fail(f"Published {record['revision']} with replacement tree {record['tree']} instead of {original_tree}")
        # A local replacement reference is harmless when the actual selected
        # checkout still exactly matches the unreplaced source.
        git("--no-replace-objects", "read-tree", "--reset", "-u", "HEAD")
        archive = self.archive()
        with tarfile.open(archive, "r:gz") as payload:
            base = archive.name[:-7]
            record = json.load(payload.extractfile(f"{base}/SOURCE.json"))
        self.assertEqual((record["revision"], record["tree"]), (self.rev, original_tree))

    def test_pinned_source_ignores_external_repository_selection(self):
        other_root = self.root / "other"
        other_root.mkdir()
        other, _ = committed_product(other_root)
        with (other / "package.json").open("ab") as file:
            file.write(b"\n")
        subprocess.run(["git", "-C", str(other), "add", "package.json"], check=True)
        subprocess.run(["git", "-C", str(other), "-c", "user.name=Local fixture",
                        "-c", "user.email=fixture@example.invalid", "-c", "commit.gpgsign=false",
                        "commit", "--quiet", "-m", "different decoy tree"], check=True)
        selected_tree = package.git_source(["rev-parse", "HEAD^{tree}"], self.product).strip()
        self.assertNotEqual(package.git_source(["rev-parse", "HEAD^{tree}"], other).strip(), selected_tree)
        injected = {
            "GIT_DIR": str(other / ".git"),
            "GIT_COMMON_DIR": str(other / ".git"),
            "GIT_WORK_TREE": str(other),
            "GIT_INDEX_FILE": str(other / ".git/index"),
            "GIT_OBJECT_DIRECTORY": str(other / ".git/objects"),
            "GIT_CONFIG_COUNT": "1",
            "GIT_CONFIG_KEY_0": "core.worktree",
            "GIT_CONFIG_VALUE_0": str(other),
        }
        with patch.dict(os.environ, injected):
            self.assertEqual(package.revision(self.product, pinned=True), self.rev)
            tree, captured = package.capture_linux_source(self.product,self.rev,False)
            self.assertEqual(tree, selected_tree)
            self.assertEqual(captured["LICENSE"], (self.product / "LICENSE").read_bytes())
        with self.assertRaisesRegex(ValueError, "actual Git checkout root"):
            package.revision(self.product / "tools", pinned=True)

    def test_counter_source_check_ignores_git_replacement(self):
        def git(*args):
            return subprocess.check_output(["git", "-C", str(self.product), *args], text=True).strip()
        original_tree=git("--no-replace-objects", "rev-parse", "HEAD^{tree}")
        with (self.product / "package.json").open("ab") as file:
            file.write(b"\n")
        git("add", "package.json")
        git("-c", "user.name=Local fixture", "-c", "user.email=fixture@example.invalid",
            "-c", "commit.gpgsign=false", "commit", "--quiet", "-m", "replacement fixture")
        replacement=git("rev-parse", "HEAD")
        git("replace",self.rev,replacement)
        self.assertNotEqual(git("rev-parse",self.rev+"^{tree}"),original_tree)
        with patch.object(package,"COUNTER_REVISION",self.rev),patch.object(package,"COUNTER_TREE",original_tree):
            package.verify_counter_source(self.product)

    def test_noncanonical_tracked_instructions_tail_is_refused(self):
        instructions = self.product / "tools/distribution/linux-install.txt"
        with instructions.open("ab") as file:
            file.write(b"\n")
        subprocess.run(["git", "-C", str(self.product), "add", "tools/distribution/linux-install.txt"], check=True)
        subprocess.run(["git", "-C", str(self.product), "-c", "user.name=Local fixture",
                        "-c", "user.email=fixture@example.invalid", "-c", "commit.gpgsign=false",
                        "commit", "--quiet", "-m", "noncanonical fixture instructions"], check=True)
        self.rev = package.revision(self.product,pinned=True)
        with self.assertRaisesRegex(ValueError, "exactly one LF"):
            self.archive()
        self.assertEqual(list(self.root.glob("*.tar.gz")), [])

    def arm64_archive_reader(self):
        for name in package.LINUX_BINS:
            path = self.root / name
            data = bytearray(path.read_bytes())
            data[18:20] = b"\xb7\x00"
            path.write_bytes(data)
        sys.path.insert(0, str(ROOT / "tools"))
        try:
            import linux_install
        finally:
            sys.path.pop(0)
        return linux_install

    def test_license_size_must_be_an_integer_even_with_a_rehashed_manifest(self):
        linux_install = self.arm64_archive_reader()
        with patch.object(package.platform, "machine", return_value="aarch64"):
            for counter in (False, True):
                with self.subTest(counter=counter):
                    archive = package.linux_archive(
                        self.product, self.root, self.root, self.rev, "0.1.0", local_letter_counter=counter,
                    )
                    directory = self.extracted(archive, f"license-size-{counter}")
                    self.assertEqual(linux_install.manifest(directory)["revision"], self.rev)
                    source = directory / "SOURCE.json"
                    record = json.loads(source.read_bytes())
                    record["license"]["bytes"] = float(record["license"]["bytes"])
                    source.write_text(json.dumps(record, sort_keys=True, indent=2) + "\n")
                    self.rehash(directory, "SOURCE.json")
                    with self.assertRaisesRegex(ValueError, "code license"):
                        linux_install.manifest(directory)

    def test_changed_instruction_prefix_with_rehashed_outer_records_is_refused(self):
        linux_install = self.arm64_archive_reader()
        with patch.object(package.platform, "machine", return_value="aarch64"):
            for counter in (False, True):
                with self.subTest(counter=counter):
                    archive = package.linux_archive(self.product, self.root, self.root, self.rev, "0.1.0", local_letter_counter=counter)
                    directory = self.extracted(archive, f"prefix-{counter}")
                    self.assertEqual(linux_install.manifest(directory)["revision"], self.rev)
                    record = json.loads((directory / "SOURCE.json").read_bytes())
                    original_input = record["inputs"]["tools/distribution/linux-install.txt"].copy()
                    instructions = (directory / "INSTALL.txt").read_bytes()
                    altered = b"X" + instructions[1:]
                    self.assertNotEqual(altered, instructions)
                    self.assertEqual(len(altered), len(instructions))
                    (directory / "INSTALL.txt").write_bytes(altered)
                    record["install"] = package.identity(altered)
                    self.assertEqual(record["inputs"]["tools/distribution/linux-install.txt"], original_input)
                    (directory / "SOURCE.json").write_text(json.dumps(record, sort_keys=True, indent=2) + "\n")
                    self.rehash(directory, "INSTALL.txt")
                    self.rehash(directory, "SOURCE.json")
                    with self.assertRaisesRegex(ValueError, "source composition"):
                        linux_install.manifest(directory)

    def host_archive(self, *, cv_inspection_workspace=False):
        machine = platform.machine()
        code = {"x86_64": 62, "aarch64": 183}[machine]
        for name in package.LINUX_BINS:
            path = self.root / name
            data = bytearray(path.read_bytes())
            data[18:20] = code.to_bytes(2, "little")
            path.write_bytes(data)
        if cv_inspection_workspace:
            return package.linux_archive(self.product, self.root, self.root, self.rev, "0.1.0", cv_inspection_workspace=True)
        return package.linux_archive(self.product, self.root, self.root, self.rev, "0.1.0")

    def extracted(self, archive, name):
        destination = self.root / name
        destination.mkdir()
        with tarfile.open(archive, "r:gz") as payload:
            for member in payload:
                target = destination / Path(member.name).name
                target.write_bytes(payload.extractfile(member).read())
                target.chmod(member.mode)
        return destination

    def installer_env(self):
        home = self.root / "isolated-home"
        home.mkdir()
        home.chmod(0o700)
        return {"HOME": str(home), "PATH": os.defpath, "XDG_DATA_HOME": str(home / "data"),
                "XDG_CONFIG_HOME": str(home / "config"), "PYTHONDONTWRITEBYTECODE": "1"}

    def install_command(self, manager, action, env, ok=True):
        proc = subprocess.run([sys.executable, "-B", str(manager), action], env=env, capture_output=True, timeout=10)
        self.assertEqual(proc.returncode == 0, ok, proc.stderr.decode(errors="replace"))
        return json.loads(proc.stdout) if ok else proc

    def rehash(self, directory, name):
        path = directory / "release.json"
        obj = json.loads(path.read_bytes())
        obj["files"][name] = package.identity((directory / name).read_bytes())
        path.write_text(json.dumps(obj))

    def inspection_reader(self):
        sys.path.insert(0, str(ROOT / 'tools'))
        try:
            import linux_install
        finally:
            sys.path.pop(0)
        return linux_install

    def test_inspection_extraction_refuses_rehashed_but_incorrect_guidance_and_variant(self):
        linux_install = self.inspection_reader()
        archive = self.host_archive(cv_inspection_workspace=True)
        good = self.extracted(archive, 'inspection-extracted')
        self.assertEqual(linux_install.manifest(good)['revision'], self.rev)
        for change in ('missing', 'duplicate', 'misplaced', 'stale', 'first-line', 'extra-lf',
                       'missing-input', 'unexpected-input', 'default', 'counter', 'combined'):
            with self.subTest(change=change):
                bad = self.extracted(archive, 'inspection-' + change)
                source_path = bad / 'SOURCE.json'
                record = json.loads(source_path.read_bytes())
                body = (bad / 'INSTALL.txt').read_bytes()
                ordinary = body[len(INSPECTION_GUIDANCE) + 1:]
                if change == 'missing':
                    body = ordinary
                elif change == 'duplicate':
                    body = INSPECTION_GUIDANCE + b'\n' + body
                elif change == 'misplaced':
                    body = ordinary + b'\n\n' + INSPECTION_GUIDANCE
                elif change == 'stale':
                    body = body.replace(b'Synthetic', b'Obsolete!')
                elif change == 'first-line':
                    changed = b'X' + INSPECTION_GUIDANCE[1:]
                    record['inputs'][INSPECTION_INPUT] = package.identity(changed)
                    body = changed + b'\n' + ordinary
                elif change == 'extra-lf':
                    changed = INSPECTION_GUIDANCE + b'\n'
                    record['inputs'][INSPECTION_INPUT] = package.identity(changed)
                    body = changed + b'\n' + ordinary
                elif change == 'missing-input':
                    del record['inputs'][INSPECTION_INPUT]
                elif change == 'unexpected-input':
                    record['inputs']['tools/distribution/unexpected.txt'] = package.identity(b'other')
                elif change in ('default', 'counter'):
                    record['variant'] = {'default': 'default', 'counter': 'local-letter-counter'}[change]
                else:
                    record['counterSource'] = {'repository': 'unexpected counter'}
                (bad / 'INSTALL.txt').write_bytes(body)
                record['install'] = package.identity(body)
                source_path.write_text(json.dumps(record, sort_keys=True, indent=2) + '\n')
                self.rehash(bad, 'INSTALL.txt')
                self.rehash(bad, 'SOURCE.json')
                with self.assertRaises(ValueError):
                    linux_install.manifest(bad)

    def install_locations(self, name):
        root = self.root / name
        programs, bins, apps = root / 'programs', root / 'bin', root / 'applications'
        for path in (root, programs, programs / 'releases', programs / 'activations', bins, apps):
            path.mkdir(mode=0o700)
        (programs / '.installation').write_bytes(b'Kareero Linux installation v1\n')
        (programs / '.installation').chmod(0o600)
        return programs, bins, apps

    def test_inspection_installed_diagnostics_survive_extraction_retirement_and_rollback(self):
        linux_install = self.inspection_reader()
        revision = self.rev
        normal = self.extracted(self.host_archive(), 'same-revision-default')
        inspection = self.extracted(self.host_archive(cv_inspection_workspace=True), 'inspection-install')
        self.recommit('package.json', (self.product / 'package.json').read_bytes() + b'\n')
        next_revision = self.rev
        next_default = self.extracted(self.host_archive(), 'next-default')
        root, bins, apps = self.install_locations('installed-inspection')
        checked = []

        def diagnostic(args, **options):
            self.assertEqual(args[1:], ['--check-linux-package'])
            path = Path(args[0])
            self.assertIn(path.name, ('kareero', 'kareero-cli'))
            fd, = options['pass_fds']
            self.assertEqual(options['executable'], f'/proc/self/fd/{fd}')
            self.assertEqual((os.fstat(fd).st_dev, os.fstat(fd).st_ino), (path.stat().st_dev, path.stat().st_ino))
            checked.append(path)
            return SimpleNamespace(stdout=f'{revision} {INSPECTION_VARIANT}\n'.encode(), stderr=b'')

        with patch.object(linux_install.subprocess, 'run', side_effect=diagnostic):
            linux_install.install(root, inspection, None, bins, apps)
            first = linux_install.state(root)
            self.assertEqual(first['active']['revision'], revision)
            payload = linux_install.checked_release(root, first['active'])
            self.assertTrue((payload / 'INSTALL.txt').read_bytes().startswith(INSPECTION_GUIDANCE + b'\n'))
            self.assertEqual({path.name for path in checked}, {'kareero', 'kareero-cli'})
            self.assertEqual(len(checked), 2)
            self.assertTrue(all(path.parent != payload and path.parent.name == 'release' for path in checked))
            self.assertNotIn('--prepare-cv-inspection-workspace', (apps / 'com.ejupilabs.kareero.desktop').read_text())
            shutil.rmtree(inspection)
            checked.clear()
            linux_install.checked_release(root, first['active'])
            with (patch.object(linux_install, 'paths', return_value=(root, bins, apps)),
                  patch.object(linux_install.sys, 'argv', ['linux_install.py', 'status']), patch('builtins.print')):
                linux_install.main()
            self.assertEqual(checked, [])
            with self.assertRaises(ValueError):
                linux_install.install(root, normal, first, bins, apps)
            self.assertEqual(linux_install.state(root), first)

            linux_install.install(root, next_default, first, bins, apps)
            self.assertEqual(linux_install.state(root)['active']['revision'], next_revision)
            with (patch.object(linux_install, 'paths', return_value=(root, bins, apps)),
                  patch.object(linux_install.sys, 'argv', ['linux_install.py', 'rollback']), patch('builtins.print')):
                linux_install.main()
            self.assertEqual(linux_install.state(root)['active'], first['active'])
            self.assertEqual(checked, [])

            alternate, alt_bins, alt_apps = self.install_locations('installed-default')
            linux_install.install(alternate, normal, None, alt_bins, alt_apps)
            alternate_state = linux_install.state(alternate)
            # Use the verified retained optional directory as the source for a
            # collision check through the same extracted-package admission.
            with self.assertRaises(ValueError):
                linux_install.install(alternate, payload, alternate_state, alt_bins, alt_apps)
            self.assertEqual(linux_install.state(alternate), alternate_state)
            self.assertEqual(checked, [])

    def test_wrong_installed_inspection_diagnostic_or_identity_drift_stops_before_activation(self):
        linux_install = self.inspection_reader()
        archive = self.extracted(self.host_archive(cv_inspection_workspace=True), 'inspection-invalid-program')
        expected = f'{self.rev} {INSPECTION_VARIANT}\n'.encode()
        for failure in ('default', 'counter', 'wrong-revision', 'extra-output', 'stderr', 'identity-drift'):
            with self.subTest(failure=failure):
                root, bins, apps = self.install_locations('failed-inspection-' + failure)

                def diagnostic(args, **_options):
                    path = Path(args[0])
                    if path.name != 'kareero-cli':
                        return SimpleNamespace(stdout=expected, stderr=b'')
                    output = expected
                    stderr = b''
                    if failure == 'identity-drift':
                        path.write_bytes(path.read_bytes() + b'x')
                    elif failure == 'stderr':
                        stderr = b'unexpected'
                    elif failure == 'extra-output':
                        output += b'\n'
                    elif failure == 'wrong-revision':
                        output = f"{'b' * 40} {INSPECTION_VARIANT}\n".encode()
                    else:
                        output = f'{self.rev} {failure}\n'.encode()
                    return SimpleNamespace(stdout=output, stderr=stderr)

                with patch.object(linux_install.subprocess, 'run', side_effect=diagnostic):
                    with self.assertRaises((ValueError, OSError)):
                        linux_install.install(root, archive, None, bins, apps)
                self.assertIsNone(linux_install.state(root))
                self.assertFalse((root / 'releases' / self.rev).exists())
                self.assertEqual(list(bins.iterdir()), [])

    def test_format3_installed_metadata_and_rehashed_source_refusals(self):
        archive = self.host_archive()
        good = self.extracted(archive, "good")
        env = self.installer_env()
        installed = self.install_command(good / "linux_install.py", "install", env)
        payload = Path(installed["cli"]).resolve().parent
        for name in ("LICENSE", "SOURCE.json", "INSTALL.txt"):
            self.assertEqual((payload/name).read_bytes(), (good/name).read_bytes())
            self.assertEqual((payload/name).stat().st_mode & 0o777, 0o600)
        profile = Path(env["XDG_DATA_HOME"]) / "synthetic-data"
        profile.write_bytes(b"unchanged")
        selection = os.readlink(Path(env["XDG_DATA_HOME"]) / "kareero-programs/current")
        for i, change in enumerate(("wrong-license", "wrong-revision", "wrong-notice", "duplicate-key", "unknown-input", "wrong-link", "wrong-copied-input", "wrong-upstream", "wrong-schema", "missing-member", "extra-member", "unsafe-member")):
            with self.subTest(change=change):
                bad = self.extracted(archive, f"bad-{i}")
                record = json.loads((bad/"SOURCE.json").read_bytes())
                if change == "wrong-license":
                    text = b"x"*34523
                    (bad/"LICENSE").write_bytes(text)
                    record["inputs"]["LICENSE"] = package.identity(text)
                    record["license"].update(package.identity(text))
                    self.rehash(bad, "LICENSE")
                elif change == "wrong-revision":
                    record["revision"] = "b"*40
                    record["sourceUrl"] = record["repository"]+"/tree/"+record["revision"]
                elif change == "wrong-notice":
                    body = (bad/"INSTALL.txt").read_bytes()+b"x"
                    (bad/"INSTALL.txt").write_bytes(body)
                    record["install"] = package.identity(body)
                    self.rehash(bad, "INSTALL.txt")
                elif change == "unknown-input":
                    record["inputs"]["/private/path"] = package.identity(b"x")
                elif change == "wrong-link":
                    record["sourceUrl"] = "file:///synthetic/private/source"
                elif change == "wrong-copied-input":
                    record["inputs"]["tools/pair_listing_browser.py"] = package.identity(b"x")
                elif change == "wrong-upstream":
                    record["counterSource"] = {"repository": "https://example.invalid"}
                elif change == "wrong-schema":
                    record["schema"] = True
                elif change == "extra-member":
                    (bad/"extra").write_bytes(b"x")
                elif change == "unsafe-member":
                    (bad/"LICENSE").chmod(0o666)
                raw = (json.dumps(record, sort_keys=True, indent=2)+"\n").encode()
                if change == "duplicate-key":
                    raw = raw.replace(b'"schema": 1,', b'"schema": 1, "schema": 1,')
                (bad/"SOURCE.json").write_bytes(raw)
                self.rehash(bad, "SOURCE.json")
                if change == "missing-member":
                    (bad/"SOURCE.json").unlink()
                self.install_command(bad/"linux_install.py", "install", env, ok=False)
                self.assertEqual(os.readlink(Path(env["XDG_DATA_HOME"]) / "kareero-programs/current"), selection)
                self.assertEqual(profile.read_bytes(), b"unchanged")
        manager = Path(installed["cli"]).with_name("kareero-distribution")
        original_license = payload/"LICENSE"
        original_license.chmod(0o644)
        self.install_command(manager, "status", env, ok=False)
        original_license.chmod(0o600)
        # A self-consistent different manifest at the same revision cannot
        # replace the immutable release even when its schema is valid.
        collision = self.extracted(archive, "same-revision")
        record = json.loads((collision/"SOURCE.json").read_bytes())
        record["inputs"][package.LINUX_OVERLAY] = package.identity(b"synthetic extra tracked overlay")
        (collision/"SOURCE.json").write_text(json.dumps(record, sort_keys=True, indent=2)+"\n")
        self.rehash(collision, "SOURCE.json")
        self.install_command(collision/"linux_install.py", "install", env, ok=False)
        shutil.rmtree(good)
        self.assertEqual(self.install_command(manager, "status", env)["revision"], self.rev)

    def test_new_verifier_accepts_format2_and_retained_format1_exact_members(self):
        archive = self.host_archive()
        old = self.extracted(archive, "legacy-format")
        release = json.loads((old/"release.json").read_bytes())
        release["format"] = 2
        for name in ("LICENSE", "SOURCE.json", "INSTALL.txt"):
            release["files"].pop(name)
        (old/"LICENSE").unlink()
        (old/"SOURCE.json").unlink()
        (old/"release.json").write_text(json.dumps(release))
        env = self.installer_env()
        installed = self.install_command(old/"linux_install.py", "install", env)
        folder = Path(installed["cli"]).resolve().parent
        self.assertEqual(set(x.name for x in folder.iterdir()), set(release["files"])|{"release.json"})
        sys.path.insert(0, str(ROOT/"tools"))
        try:
            import linux_install
        finally:
            sys.path.pop(0)
        retained = self.root/"retained-v1"
        retained.mkdir(mode=0o700)
        release["format"] = 1
        release["revision"] = "c"*40
        release["files"].pop("kareero-connection-secret")
        for name in release["files"]:
            target=retained/name
            shutil.copyfile(old/name,target)
            target.chmod(linux_install.LEGACY_FILES[name])
        (retained/"release.json").write_text(json.dumps(release))
        (retained/"release.json").chmod(0o600)
        self.assertEqual(linux_install.manifest(retained,installed=True)["revision"],release["revision"])
        with self.assertRaises(ValueError):
            linux_install.manifest(retained,installed=False)
        (retained/"kareero-connection-secret").write_bytes(b"unexpected")
        with self.assertRaises(ValueError):
            linux_install.manifest(retained,installed=True)

    def test_constructed_format2_to_format3_recovery_uses_verified_extracted_manager(self):
        archive = self.host_archive()
        old = self.extracted(archive, "old")
        new = self.extracted(archive, "new")
        old_release = json.loads((old/"release.json").read_bytes())
        old_release["format"] = 2
        old_release["revision"] = "b"*40
        for name in ("LICENSE", "SOURCE.json", "INSTALL.txt"):
            old_release["files"].pop(name)
        (old/"LICENSE").unlink()
        (old/"SOURCE.json").unlink()
        # Construct the strict earlier reader boundary in this fixture. Actual
        # historical-manager compatibility remains a native qualification.
        old_manager = (ROOT / "tools/distribution/linux_install.py").read_bytes()
        before = b"((1, 2, 3) if installed else (2, 3))"
        self.assertEqual(old_manager.count(before), 1)
        old_manager = old_manager.replace(before, b"((1, 2) if installed else (2,))")
        (old/"linux_install.py").write_bytes(old_manager)
        old_release["files"]["linux_install.py"] = package.identity(old_manager)
        (old/"release.json").write_text(json.dumps(old_release))
        env = self.installer_env()
        self.install_command(old/"linux_install.py","install",env)
        fresh = self.install_command(new/"linux_install.py","install",env)
        manager = Path(fresh["cli"]).with_name("kareero-distribution")
        target = Path(fresh["cli"]).resolve().parent
        self.assertEqual(self.install_command(manager,"rollback",env)["revision"],"b"*40)
        self.install_command(manager,"rollback",env,ok=False)
        archive_pin = hashlib.sha256(archive.read_bytes()).hexdigest()
        recovery = self.extracted(archive, "recovery")
        self.assertEqual(hashlib.sha256(archive.read_bytes()).hexdigest(), archive_pin)
        source = target/"SOURCE.json"
        intact = source.read_bytes()
        source.write_bytes(b"bad")
        self.install_command(recovery/"linux_install.py","rollback",env,ok=False)
        self.assertEqual(self.install_command(manager,"status",env)["revision"],"b"*40)
        source.write_bytes(intact)
        retained_manager = target/"linux_install.py"
        manager_bytes = retained_manager.read_bytes()
        retained_manager.write_bytes(b'#!/bin/sh\ntouch "$HOME/changed-manager-ran"\nexit 1\n')
        self.install_command(recovery/"linux_install.py","rollback",env,ok=False)
        self.assertFalse((Path(env["HOME"])/"changed-manager-ran").exists())
        self.assertEqual(self.install_command(manager,"status",env)["revision"],"b"*40)
        retained_manager.write_bytes(manager_bytes)
        self.assertEqual(self.install_command(recovery/"linux_install.py","rollback",env)["revision"],self.rev)

    def test_incompatible_desktop_does_not_create_an_archive(self):
        self.check_dbus.side_effect = ValueError("incompatible desktop")
        with self.assertRaisesRegex(ValueError, "incompatible desktop"):
            self.archive()
        self.assertEqual(self.verify.call_count, 0)
        self.assertEqual(list(self.root.glob("*.tar.gz")), [])

    def test_wrong_architecture_helper_is_rejected(self):
        (self.root / "kareero-connection-secret").write_bytes(b"\x7fELF\x02\x01" + b"\x00" * 12 + b"\xb7\x00")
        with self.assertRaisesRegex(ValueError, "kareero-connection-secret must be a native"):
            self.archive()

    def test_missing_helper_is_rejected(self):
        (self.root / "kareero-connection-secret").unlink()
        with self.assertRaises(FileNotFoundError):
            self.archive()

    def test_optional_archive_appends_notices_without_changing_the_manifest_format(self):
        for binary in package.LINUX_BINS:
            path = self.root / binary
            data = bytearray(path.read_bytes())
            data[18:20] = b"\xb7\x00"
            path.write_bytes(data)
        with patch.object(package.platform, "machine", return_value="aarch64"):
            normal = package.linux_archive(self.product, self.root, self.root, self.rev, "0.1.0")
            enabled = package.linux_archive(self.product, self.root, self.root, self.rev, "0.1.0", local_letter_counter=True)
        self.assertTrue(enabled.name.endswith("-local-letter-counter.tar.gz"))
        with tarfile.open(normal, "r:gz") as default_tar, tarfile.open(enabled, "r:gz") as enabled_tar:
            default_base, enabled_base = (archive.name[:-7] for archive in [normal, enabled])
            self.assertNotEqual(default_tar.extractfile(f"{default_base}/release.json").read(),
                                enabled_tar.extractfile(f"{enabled_base}/release.json").read())
            default_record = json.load(default_tar.extractfile(f"{default_base}/SOURCE.json"))
            enabled_record = json.load(enabled_tar.extractfile(f"{enabled_base}/SOURCE.json"))
            self.assertIsNone(default_record["counterSource"])
            self.assertEqual(enabled_record["counterSource"]["revision"], package.COUNTER_REVISION)
            self.assertEqual(enabled_record["counterSource"]["tree"], package.COUNTER_TREE)
            self.assertEqual(set(enabled_record["inputs"]), set(package.LINUX_SOURCE_INPUTS) | set(package.COUNTER_INPUTS))
            self.assertEqual(default_tar.extractfile(f"{default_base}/INSTALL.txt").read(),
                             (self.product/"tools/distribution/linux-install.txt").read_bytes().rstrip()+b"\n\n"+(self.product/"src/assets/NOTICE.md").read_bytes())
            self.assertEqual(enabled_tar.extractfile(f"{enabled_base}/INSTALL.txt").read(),
                             default_tar.extractfile(f"{default_base}/INSTALL.txt").read()+b"\n\n"+(self.product/(package.COUNTER_DIR+"NOTICE.txt")).read_bytes())
            self.assertNotIn(b"Local letter counter third-party notices", default_tar.extractfile(f"{default_base}/INSTALL.txt").read())
            notices = enabled_tar.extractfile(f"{enabled_base}/INSTALL.txt").read()
            self.assertIn((ROOT / "src-tauri/native/local-letter-counter/NOTICE.txt").read_bytes(), notices)
            header = notices.index(b"Copyright (C) 2012-2023 Yann Collet")
            older_notice = notices.index(b"Copyright (c) 2012-2021 Yann Collet")
            self.assertIn(b"OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.",
                          notices[header:older_notice])

    def test_concurrent_archives_keep_the_desktop_and_cli_bytes_they_checked(self):
        header = b"\x7fELF\x02\x01" + b"\x00" * 12 + b"\xb7\x00"
        paired = ("kareero", "kareero-cli")
        dest = self.root / "archives"
        dest.mkdir()
        for program in package.LINUX_BINS:
            (self.root / program).write_bytes(header + program.encode())
        original = {name: header + name.encode() + b"default" for name in paired}
        enabled = {name: header + name.encode() + b"counter" for name in paired}
        for program, body in original.items():
            (self.root / program).write_bytes(body)
        default_check = Event()
        finish_default = Event()

        def verify(staged, _product, rev, counter):
            self.assertEqual(rev, self.rev)
            self.assertEqual(staged.parent.parent, self.root)
            self.assertNotEqual(staged, self.root / staged.name)
            if staged.name == "kareero" and not counter:
                default_check.set()
                self.assertTrue(finish_default.wait(timeout=5))
            self.assertEqual(staged.read_bytes(), (enabled if counter else original)[staged.name])

        self.verify.side_effect = verify
        with patch.object(package.platform, "machine", return_value="aarch64"), ThreadPoolExecutor() as pool:
            args = (self.product, self.root, dest, self.rev, "0.1.0")
            default_archive = pool.submit(package.linux_archive, *args)
            try:
                self.assertTrue(default_check.wait(timeout=5))
                for program, body in enabled.items():
                    (self.root / program).write_bytes(body)
                enabled_archive = package.linux_archive(*args, local_letter_counter=True)
            finally:
                finish_default.set()
            packages = [(default_archive.result(timeout=5), original), (enabled_archive, enabled)]
        self.assertEqual([call.args[0] for call in self.check_dbus.call_args_list],
                         [original["kareero"], enabled["kareero"]])
        for archive, expected in packages:
            with tarfile.open(archive, "r:gz") as payload:
                base = archive.name[:-7]
                manifest = json.load(payload.extractfile(f"{base}/release.json"))
                for program, body in expected.items():
                    self.assertEqual(payload.extractfile(f"{base}/{program}").read(), body)
                    self.assertEqual(manifest["files"][program]["sha256"], hashlib.sha256(body).hexdigest())

    def test_mixed_desktop_and_cli_hold_before_writing_an_archive(self):
        rev = self.rev
        captured = package.capture_linux_source(self.product, rev, False)

        def report(args, **_kwargs):
            variant = "counter" if args[0].name == "kareero-cli" else "default"
            return SimpleNamespace(stdout=f"{rev} {variant}\n")

        self.verify.side_effect = self.package_program
        with (
            patch.object(package, "capture_linux_source", return_value=captured),
            patch.object(package.subprocess, "run", side_effect=report),
            patch.object(package, "output", return_value="Shared library: [libc.so.6]"),
        ):
            with self.assertRaisesRegex(ValueError, "kareero-cli did not verify"):
                self.archive()
        self.assertEqual(list(self.root.glob("*.tar.gz")), [])


class MacBundleTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.programs = self.root / "release"
        self.src = self.programs / "bundle/macos/Kareero.app/Contents"
        self.mac = self.src / "MacOS"
        self.mac.mkdir(parents=True)
        for name in ("kareero", "kareero-cli", "kareero-connection-secret"):
            (self.programs / name).write_bytes(("paired " + name).encode())
        shutil.copyfile(self.programs / "kareero", self.mac / "kareero")
        self.info = {"CFBundleIdentifier": "com.ejupilabs.kareero", "CFBundleShortVersionString": "0.1.0", "CFBundleExecutable": "kareero"}
        (self.src / "Info.plist").write_bytes(plistlib.dumps(self.info))
        self.dest = self.root / "stage"
        self.dest.mkdir()
        self.signatures = []

    def assemble(self):
        def command(args, _cwd):
            if args[0] == "ditto" and len(args) == 3:
                shutil.copytree(args[1], args[2])
            elif args[0] == "codesign":
                self.signatures.append(args[1:])
            elif args[0] == "ditto" and "-c" in args:
                Path(args[-1]).touch()
            else:
                self.fail(f"Unexpected packaging command {args[0]}")

        with patch.object(package, "command", side_effect=command), patch.object(package, "output", return_value="arm64"):
            return package.mac_archive(ROOT, self.programs, self.dest, "a" * 40, "0.1.0", self.info["CFBundleIdentifier"])

    def assert_complete(self):
        self.assertTrue(self.assemble().is_file())
        bundle = self.dest / "Kareero.app"
        self.assertEqual((bundle / "Contents/MacOS/kareero").read_bytes(), (self.programs / "kareero").read_bytes())
        cli = bundle / "Contents/MacOS/kareero-cli"
        self.assertEqual(cli.read_bytes(), (self.programs / "kareero-cli").read_bytes())
        helper = bundle / "Contents/MacOS/kareero-connection-secret"
        self.assertEqual(helper.read_bytes(), (self.programs / "kareero-connection-secret").read_bytes())
        self.assertEqual((bundle / "Contents/Resources/Kareero-artwork-notice.txt").read_bytes(),
                         (ROOT / "src/assets/NOTICE.md").read_bytes())
        self.assertEqual(self.signatures, [["--force", "--sign", "-", "--timestamp=none", cli],
                                           ["--force", "--sign", "-", "--timestamp=none", helper],
                                           ["--force", "--sign", "-", "--timestamp=none", bundle],
                                           ["--verify", "--deep", "--strict", bundle]])

    def test_matching_prebundled_cli_remains_next_to_the_main_executable(self):
        shutil.copyfile(self.programs / "kareero-cli", self.mac / "kareero-cli")
        self.assert_complete()

    def test_missing_bundled_cli_uses_the_same_release_output(self):
        self.assert_complete()

    def test_stale_bundled_cli_is_rejected_before_signing(self):
        (self.mac / "kareero-cli").write_bytes(b"stale build")
        with self.assertRaisesRegex(ValueError, "kareero-cli does not match"):
            self.assemble()
        self.assertEqual(self.signatures, [])

    def test_stale_bundled_secret_helper_is_rejected_before_signing(self):
        (self.mac / "kareero-connection-secret").write_bytes(b"stale build")
        with self.assertRaisesRegex(ValueError, "kareero-connection-secret does not match"):
            self.assemble()
        self.assertEqual(self.signatures, [])

    def test_stale_bundled_main_executable_is_rejected_before_signing(self):
        (self.mac / "kareero").write_bytes(b"other profile")
        with self.assertRaisesRegex(ValueError, "kareero does not match"):
            self.assemble()
        self.assertEqual(self.signatures, [])

    def test_other_bundle_identifier_is_rejected_before_signing(self):
        (self.src / "Info.plist").write_bytes(plistlib.dumps({**self.info, "CFBundleIdentifier": "org.example.other"}))
        with self.assertRaisesRegex(ValueError, "bundle identity"):
            self.assemble()
        self.assertEqual(self.signatures, [])


if __name__ == "__main__":
    unittest.main()
