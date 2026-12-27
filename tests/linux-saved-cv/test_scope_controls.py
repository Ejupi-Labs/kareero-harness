"""Synthetic controls for namespace entry and the private runtime layout."""

import json
from pathlib import Path
import subprocess
import tempfile
import unittest

from native_scope import require_private_mounts
from receipt import fallback, observed


HELPERS = Path(__file__).with_name("scope_helpers.sh").resolve()


def shell_helper(code, *arguments, data=None):
    return subprocess.run(
        ["/bin/bash", "-c", 'source "$1"; shift; ' + code, "scope-control", str(HELPERS), *arguments],
        input=data, capture_output=True, check=False,
    )


class RuntimeLayoutTests(unittest.TestCase):
    def test_complete_visit_is_bounded_separately_from_individual_actors(self):
        wrapper = HELPERS.with_name("qualify.sh").read_text().splitlines()
        supervisors = [line.split()[:7] for line in wrapper if line.startswith("timeout ")]
        self.assertEqual(supervisors, [
            ["timeout", "--signal=TERM", "--kill-after=5s", "74m", "sudo", "-n", "/usr/bin/unshare"]
        ])
        self.assertIn("deadline = time.monotonic() + 180\n", HELPERS.with_name("observe.py").read_text())
        core = HELPERS.with_name("ordinary_publication.py").read_text()
        self.assertIn("self.launched_at = time.monotonic()\n        self.deadline = self.launched_at + 120\n", core)
        self.assertEqual(core.count("self.launched_at ="), 1)
        self.assertEqual(core.count("self.deadline ="), 1)
        choice = HELPERS.with_name("first_reservation.py").read_text()
        self.assertIn("self.deadline = self.launched_at + 180\n", choice)
        self.assertEqual(choice.count("self.deadline = "), 1)
        self.assertNotIn("phase=CLEANUP", "\n".join(wrapper))
        self.assertIn('"$logs/scope.log"', "\n".join(wrapper))

    def test_only_trusted_v9_linux_job_gets_the_longer_limit(self):
        workflow = (HELPERS.parents[2] / ".github/workflows/check.yml").read_text()
        expected = (
            "timeout-minutes: ${{ github.event_name == 'workflow_dispatch' && "
            "github.repository == 'Ejupi-Labs/kareero-harness' && "
            "github.ref == 'refs/heads/feature/verify-original-saved-cv' && "
            "github.run_attempt == 1 && 100 || 50 }}"
        )
        self.assertEqual(workflow.count(expected), 1)
        self.assertEqual(workflow.count("&& 100 ||"), 1)
        self.assertEqual(workflow.count("timeout-minutes: 50"), 3)
        installed = workflow.split("\n  installed-word-verifier-arm64:\n", 1)[1].split("\n  ordinary-saved-pages-arm64:", 1)[0]
        self.assertEqual(installed.count("timeout-minutes: 50"), 1)
        bound = HELPERS.with_name("qualify_bound.sh").read_text().splitlines()
        self.assertEqual([line.split()[:7] for line in bound if line.startswith("timeout ")], [
            ["timeout", "--signal=TERM", "--kill-after=5s", "26m", "sudo", "-n", "/usr/bin/unshare"]
        ])

    def test_merged_runtime_aliases_are_compared_by_canonical_target(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            (root / "usr/bin").mkdir(parents=True)
            (root / "usr/sbin").symlink_to("bin")
            (root / "sbin").symlink_to("usr/sbin")
            result = shell_helper('runtime_alias "$1" sbin', str(root))
            self.assertEqual(result.returncode, 0)

            (root / "sbin").unlink()
            (root / "sbin").mkdir()
            result = shell_helper('runtime_alias "$1" sbin', str(root))
            self.assertNotEqual(result.returncode, 0)

    def test_alias_that_escapes_the_bound_runtime_is_refused(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory).resolve()
            (root / "usr").mkdir()
            (root / "outside").mkdir()
            (root / "usr/lib64").symlink_to("../outside")
            (root / "lib64").symlink_to("usr/lib64")
            result = shell_helper('runtime_alias "$1" lib64', str(root))
            self.assertNotEqual(result.returncode, 0)


class FixedToolTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.binary = self.root / "usr/bin"
        self.system = self.root / "usr/sbin"
        for directory in (self.binary, self.system):
            directory.mkdir(parents=True, mode=0o755)

    def program(self, name="chroot", expected=None):
        result = shell_helper('runtime_program "$1" "$2"', str(self.root), name)
        if expected is not None:
            self.assertEqual((result.returncode, result.stdout), (0, (str(expected) + "\n").encode()))
        else:
            self.assertNotEqual(result.returncode, 0)
            self.assertEqual(result.stdout, b"")

    @staticmethod
    def stub(path):
        path.write_text("synthetic tool identity, never executed")
        path.chmod(0o755)

    def test_resolute_binary_and_traditional_system_location(self):
        for directory in (self.binary, self.system):
            with self.subTest(directory=directory.name):
                applet = directory / "chroot"
                self.stub(applet)
                self.program(expected=applet)
                applet.unlink()

    def test_multicall_aliases_keep_the_applet_spelling(self):
        target = self.root / "usr/lib/coreutils"
        target.parent.mkdir()
        self.stub(target)
        applet = self.binary / "chroot"
        applet.symlink_to("../lib/coreutils")
        (self.system / "chroot").hardlink_to(target)
        self.program(expected=applet)
        (self.system / "chroot").unlink()
        self.system.rmdir()
        self.system.symlink_to("bin")
        self.program(expected=applet)

    def test_unavailable_ambiguous_and_untrusted_tools_are_refused(self):
        self.program()
        applet = self.binary / "chroot"
        applet.symlink_to("absent")
        self.program()
        applet.unlink()
        self.stub(applet)
        for mode in (0o644, 0o775, 0o757):
            applet.chmod(mode)
            self.program()
        applet.chmod(0o755)
        self.binary.chmod(0o777)
        self.program()
        self.binary.chmod(0o755)
        self.stub(self.system / "chroot")
        self.program()
        self.program("../bin/chroot")

    def test_alias_via_the_host_configuration_is_not_a_private_runtime(self):
        alternative = self.root / "etc/alternatives"
        alternative.mkdir(parents=True)
        self.stub(self.binary / "multi")
        (alternative / "chroot").symlink_to("../../usr/bin/multi")
        (self.binary / "chroot").symlink_to("../../etc/alternatives/chroot")
        self.program()

    def test_only_the_fixed_interpreter_and_tools_are_available(self):
        for name in ("setpriv", "python3", "env", "other"):
            self.stub(self.system / name)
            self.program(name, self.system / name if name == "setpriv" else None)
        for name in ("python3", "env"):
            self.stub(self.binary / name)
            self.program(name, self.binary / name)


class NamespaceInitTests(unittest.TestCase):
    def test_only_outer_visible_pid_of_new_init_is_retained(self):
        for vector in (b"NSpid:\t544\t1\n", b"NSpid:\t544\t23\t1\n"):
            with self.subTest(vector=vector):
                result = shell_helper("host_init_from_status", data=vector)
                self.assertEqual(result.returncode, 0)
                self.assertEqual(result.stdout, b"544\n")

    def test_missing_malformed_duplicate_and_non_init_are_refused(self):
        for vector in (b"Name: synthetic\n", b"NSpid: 1\n", b"NSpid: 544 2\n",
                       b"NSpid: 544 wrong 1\n", b"NSpid: 544 1\nNSpid: 555 1\n",
                       b"NSpid: 1 1\n"):
            with self.subTest(vector=vector):
                result = shell_helper("host_init_from_status", data=vector)
                self.assertNotEqual(result.returncode, 0)
                self.assertEqual(result.stdout, b"")


class MountIsolationTests(unittest.TestCase):
    def test_private_runtime_and_fresh_mounts(self):
        self.mounts = (
            "1 0 0:1 /jail / rw - ext4 /dev/example rw\n"
            "2 1 0:2 /usr /usr ro,nosuid,nodev - ext4 /dev/example rw\n"
            "3 1 0:3 / /proc rw,nosuid,nodev,noexec - proc proc rw\n"
            "4 1 0:4 / /tmp rw,nosuid,nodev,noexec - tmpfs tmpfs rw\n"
            "5 1 0:5 / /run rw,nosuid,nodev,noexec - tmpfs tmpfs rw\n"
            "6 1 0:6 / /dev rw,nosuid,noexec - tmpfs tmpfs rw\n"
        )
        require_private_mounts(self.mounts)
        for damaged in (
            self.mounts.replace("ro,nosuid,nodev", "rw,nosuid,nodev"),
            self.mounts.replace("/proc rw,nosuid,nodev,noexec - proc proc", "/proc rw,nosuid,nodev,noexec - ext4 example"),
            self.mounts.replace(" /tmp rw,nosuid,nodev,noexec -", " /tmp rw,nosuid,nodev,noexec shared:7 -"),
            self.mounts.replace(" /run rw,nosuid,nodev,noexec -", " /run rw,nosuid,nodev,noexec master:7 -"),
            self.mounts.replace("/dev rw,nosuid,noexec", "/dev rw,nosuid"),
            self.mounts + self.mounts.splitlines()[1] + "\n",
        ):
            with self.subTest(damaged=damaged), self.assertRaises((ValueError, KeyError)):
                require_private_mounts(damaged)


class PrivateRouteTests(unittest.TestCase):
    def test_idle_namespace_can_have_an_empty_or_header_only_table(self):
        from native_scope import require_empty_route_table
        header = "Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\tMTU\tWindow\tIRTT"
        for raw in ("", header, header + "    \n"):
            with self.subTest(raw=raw):
                require_empty_route_table(raw)

    def test_a_single_route_without_a_heading_is_still_a_route(self):
        from native_scope import require_empty_route_table
        header = "Iface Destination Gateway Flags RefCnt Use Metric Mask MTU Window IRTT"
        route = "lo 0000007F 00000000 0001 0 0 0 000000FF 0 0 0"
        for raw in (route, "\n", "Iface", "not a header", header + "\n" + route, header + "\n" + header):
            with self.subTest(raw=raw), self.assertRaises(ValueError):
                require_empty_route_table(raw)


class SetupReceiptTests(unittest.TestCase):
    def test_fixed_refusals_only(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "observation"
            for refusal in ("NAMESPACE_CREATE", "RUNTIME_LAYOUT", "MOUNT_PROC", "NATIVE_NAMESPACES",
                            "NATIVE_NETWORK", "OBSERVER_ACCOUNT", "PRIVILEGE_DROP", "LIMIT_SETUP",
                            "FIXED_CHROOT", "FIXED_SETPRIV", "FIXED_ENV", "FIXED_PYTHON",
                            "ACCOUNT_BOOTSTRAP", "NATIVE_IMPORT",
                            "OBSERVER_IMPORT", "PYTHON_START", "NATIVE_EXEC", "OBSERVER_EXEC"):
                result = fallback(refusal, "0" * 64)
                self.assertEqual(result["refusal"], refusal)
                path.write_text(json.dumps(result))
                self.assertEqual(observed(path, "0" * 64), result)
            path.write_text(json.dumps({**result, "refusal": "/private/unknown"}))
            with self.assertRaises(ValueError):
                observed(path, "0" * 64)
        self.assertEqual(fallback("/private/unknown", "0" * 64)["refusal"], "REPORT")


class DroppedAccountTests(unittest.TestCase):
    def test_only_the_stock_runtime_and_known_helpers_may_run(self):
        from account_bootstrap import allowed_start
        args = ["native", "61001", "61001", "f" * 64, "15", "16", "17", "18"]
        self.assertTrue(allowed_start(args, 61001, 61001, 1))
        for altered in ([*args, "more"], ["another", *args[1:]], ["native", "0", *args[2:]],
                        ["native", "61001", "61001", "not a digest", *args[4:]]):
            self.assertFalse(allowed_start(altered, 61001, 61001, 1))
        for ids in ((0, 0, 1), (61001, 0, 1), (61001, 61001, 2)):
            self.assertFalse(allowed_start(args, *ids))

    def test_bootstrap_refuses_before_import_outside_its_own_scope(self):
        result = subprocess.run(
            ["/usr/bin/python3", "-ISB", str(HELPERS.with_name("account_bootstrap.py")),
             "native", "61001", "61001", "f" * 64, "15", "16", "17", "18"],
            capture_output=True, check=False,
        )
        self.assertEqual((result.returncode, result.stdout, result.stderr), (100, b"", b""))

    def test_runtime_checks_require_four_different_positive_outer_namespaces(self):
        from account_bootstrap import allowed_start
        args = ["observe", "61001", "61001", "a" * 64, "15", "16", "17", "18"]
        self.assertTrue(allowed_start(args, 61001, 61001, 1))
        for last in ("17", "0", "-1", "x", "0001"):
            self.assertFalse(allowed_start([*args[:-1], last], 61001, 61001, 1))
