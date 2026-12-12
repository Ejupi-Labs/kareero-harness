"""Regression checks for the native package builder's paired executable inputs."""
import contextlib
import hashlib
import json
from pathlib import Path
import plistlib
import shutil
import sys
import tarfile
import tempfile
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[2]
sys.path.insert(0, str(ROOT / "tools/distribution"))
import package_unix as package


class DesktopBuildTests(unittest.TestCase):
    def assert_builds_pair(self, system, target, machine):
        with tempfile.TemporaryDirectory() as temp, contextlib.ExitStack() as context:
            product = Path(temp) / "product"
            config_dir = product / "src-tauri"
            config_dir.mkdir(parents=True)
            base_file = ROOT / "src-tauri/tauri.conf.json"
            shutil.copyfile(base_file, config_dir / "tauri.conf.json")
            base = json.loads(base_file.read_bytes())
            self.assertEqual(base["identifier"], "com.ejupilabs.kareero")
            target_dir = Path(temp) / "cargo-target"

            def stage(*args):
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
            for run, overlay in enumerate(({}, changed, {})):
                with self.subTest(system=system, run=run):
                    if overlay:
                        file.write_text(json.dumps(overlay))
                    elif file.exists():
                        file.unlink()
                    invoked.reset_mock()
                    package.build(product, Path(temp) / f"distribution-{run}")
                    calls = [call.args[0] for call in invoked.call_args_list]
                    tauri, = [args for args in calls if args[0] == "node"]
                    forwarded = tauri[tauri.index("--") + 1:]
                    self.assertEqual(forwarded, ["--locked", "--bin", "kareero", "--bin", "kareero-cli"])
                    self.assertEqual(json.loads(tauri[tauri.index("--config") + 1]), overlay)
                    cargo_bins = [args[args.index("--bin") + 1] for args in calls if args[:2] == ["cargo", "build"]]
                    self.assertEqual(archive.call_args.args[1], target_dir / "release")
                    self.assertEqual(archive.call_args.args[4], overlay.get("version", base["version"]))
                    if system == "linux":
                        self.assertEqual(cargo_bins, ["kareero-connection-secret", "kareero-listing-host"])
                        self.assertIn("--no-bundle", tauri)
                    else:
                        self.assertEqual(cargo_bins, ["kareero-connection-secret"])
                        self.assertEqual(tauri[tauri.index("--bundles") + 1], "app")
                        self.assertIn("--no-sign", tauri)
                        self.assertEqual(archive.call_args.args[5], overlay.get("identifier", base["identifier"]))

    def test_linux_builds_both_entry_points_before_the_separate_receiver(self):
        self.assert_builds_pair("linux", "linux", "x86_64")

    def test_macos_builds_both_entry_points_for_the_same_app_bundle(self):
        self.assert_builds_pair("darwin", "macos", "arm64")


class LinuxArchiveTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        for name in ("kareero", "kareero-cli", "kareero-listing-host", "kareero-connection-secret"):
            (self.root / name).write_bytes(b"\x7fELF\x02\x01" + b"\x00" * 12 + b"\x3e\x00" + name.encode())

    def archive(self):
        with patch.object(package.platform, "machine", return_value="x86_64"):
            return package.linux_archive(ROOT, self.root, self.root, "a" * 40, "0.1.0")

    def test_archive_records_the_exact_executable_helper(self):
        with patch.object(package, "check_linux_desktop_dbus") as check:
            archive = self.archive()
        check.assert_called_once_with((self.root / "kareero").read_bytes())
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
        with patch.object(package, "check_linux_desktop_dbus", side_effect=ValueError("incompatible desktop")):
            with self.assertRaisesRegex(ValueError, "incompatible desktop"):
                self.archive()
        self.assertEqual(list(self.root.glob("*.tar.gz")), [])

    def test_wrong_architecture_helper_is_rejected(self):
        (self.root / "kareero-connection-secret").write_bytes(b"\x7fELF\x02\x01" + b"\x00" * 12 + b"\xb7\x00")
        with self.assertRaisesRegex(ValueError, "kareero-connection-secret must be a native"):
            self.archive()

    def test_missing_helper_is_rejected(self):
        (self.root / "kareero-connection-secret").unlink()
        with self.assertRaises(FileNotFoundError):
            self.archive()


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
