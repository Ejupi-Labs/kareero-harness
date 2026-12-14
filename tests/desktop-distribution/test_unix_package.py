"""Regression checks for the native package builder's paired executable inputs."""
from concurrent.futures import ThreadPoolExecutor
import contextlib
import hashlib
import json
from pathlib import Path
import plistlib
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


class DesktopBuildTests(unittest.TestCase):
    def assert_builds_pair(self, system, target, machine, enable_counter_on_second_build=False):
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
                        self.assertEqual(archive.call_args.kwargs, {"local_letter_counter": source is not None})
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
                    else:
                        self.assertNotIn("--features", tauri)

    def test_linux_builds_both_entry_points_before_the_separate_receiver(self):
        self.assert_builds_pair("linux", "linux", "x86_64")

    def test_macos_builds_both_entry_points_for_the_same_app_bundle(self):
        self.assert_builds_pair("darwin", "macos", "arm64")

    def test_linux_arm64_can_package_fresh_counter_builds_between_two_default_builds(self):
        self.assert_builds_pair("linux", "linux", "aarch64", enable_counter_on_second_build=True)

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


class LinuxArchiveTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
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
            return package.linux_archive(ROOT, self.root, self.root, "a" * 40, "0.1.0")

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
        self.assertEqual(manifest["format"], 2)
        self.assertEqual(manifest["files"]["kareero-connection-secret"],
                         {"sha256": hashlib.sha256(payload).hexdigest(), "bytes": len(payload)})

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
            normal = package.linux_archive(ROOT, self.root, self.root, "a" * 40, "0.1.0")
            enabled = package.linux_archive(ROOT, self.root, self.root, "a" * 40, "0.1.0", local_letter_counter=True)
        self.assertTrue(enabled.name.endswith("-local-letter-counter.tar.gz"))
        with tarfile.open(normal, "r:gz") as default_tar, tarfile.open(enabled, "r:gz") as enabled_tar:
            default_base, enabled_base = (archive.name[:-7] for archive in [normal, enabled])
            self.assertEqual(default_tar.extractfile(f"{default_base}/release.json").read(),
                             enabled_tar.extractfile(f"{enabled_base}/release.json").read())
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
            self.assertEqual(rev, "a" * 40)
            self.assertEqual(staged.parent.parent, self.root)
            self.assertNotEqual(staged, self.root / staged.name)
            if staged.name == "kareero" and not counter:
                default_check.set()
                self.assertTrue(finish_default.wait(timeout=5))
            self.assertEqual(staged.read_bytes(), (enabled if counter else original)[staged.name])

        self.verify.side_effect = verify
        with patch.object(package.platform, "machine", return_value="aarch64"), ThreadPoolExecutor() as pool:
            args = (ROOT, self.root, dest, "a" * 40, "0.1.0")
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
        rev = "a" * 40

        def report(args, **_kwargs):
            variant = "counter" if args[0].name == "kareero-cli" else "default"
            return SimpleNamespace(stdout=f"{rev} {variant}\n")

        self.verify.side_effect = self.package_program
        with (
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
