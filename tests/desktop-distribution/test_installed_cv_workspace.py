"""First-use checks must leave only the selected program and no workspace."""
import copy
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

import installed_cv_workspace as first
from linux_package_smoke import MEMBERS, identity


REVISION = "4" * 40
TREE = "7" * 40
ARCHIVE = identity(b"optional")
NORMAL = identity(b"normal")


def verified():
    return {"schema": "linux-cv-workspace-archive-v1", "outcome": "PASS",
            "sourceRevision": REVISION, "tree": TREE, "variant": "cv-inspection-workspace",
            "archive": ARCHIVE.copy(), "ordinary": NORMAL.copy(),
            "members": {key: identity(key.encode()) for key in MEMBERS},
            "crossChecks": ["default-refused-inspection", "inspection-refused-default"]}


class InstalledPrograms(unittest.TestCase):
    def test_require_the_independent_cross_check_and_all_members(self):
        exact = verified()
        first.check_receipt(exact, REVISION, TREE, ARCHIVE)
        for key, value in (("variant", "default"), ("tree", REVISION), ("sourceRevision", TREE),
                           ("outcome", "INCOMPLETE"), ("crossChecks", exact["crossChecks"][::-1]),
                           ("members", {}), ("archive", NORMAL), ("ordinary", ARCHIVE),
                           ("extra", None)):
            with self.subTest(key=key), self.assertRaises(RuntimeError):
                first.check_receipt({**exact, key: value}, REVISION, TREE, ARCHIVE)
        for key, value in (("bytes", True), ("bytes", 0), ("sha256", "z" * 64)):
            changed = copy.deepcopy(exact)
            changed["members"]["kareero-cli"][key] = value
            with self.subTest(key=key), self.assertRaises(RuntimeError):
                first.check_receipt(changed, REVISION, TREE, ARCHIVE)

    def test_neither_program_can_supply_the_other_identity(self):
        home = Path("/isolated/home")
        expected = f"{REVISION} cv-inspection-workspace\n".encode()
        with patch.object(first, "command", return_value=expected) as run:
            observed = []
            first.diagnose(home, REVISION, lambda: observed.append("verified"))
            self.assertEqual(len(observed), 3)
            self.assertEqual([item.args[0] for item in run.call_args_list],
                             [[home / ".local/bin" / name, "--check-linux-package"]
                              for name in ("kareero", "kareero-cli")])
        for bad in (expected.rstrip(), expected + b"\n", expected.replace(b"\n", b"\r\n"),
                    expected.replace(b"cv-inspection-workspace", b"default"), b"", b"extra\n" + expected,
                    expected.replace(REVISION.encode(), TREE.encode())):
            for index in (0, 1):
                replies = [expected, expected]
                replies[index] = bad
                with self.subTest(index=index), patch.object(first, "command", side_effect=replies) as run, \
                        self.assertRaises(RuntimeError):
                    first.diagnose(home, REVISION, lambda: None)
                self.assertEqual(run.call_count, index + 1)

    def test_change_after_the_first_check_prevents_the_next(self):
        expected = f"{REVISION} cv-inspection-workspace\n".encode()
        with patch.object(first, "command", return_value=expected) as run, self.assertRaises(RuntimeError):
            checks = iter((True, False))
            first.diagnose(Path("/isolated/home"), REVISION,
                           lambda: first.check(next(checks), "changed"))
        self.assertEqual(run.call_count, 1)

    def test_diagnostic_stderr_and_failed_exit_are_refusals(self):
        for status, error in ((0, b"warning"), (1, b""), (-9, b"")):
            with patch.object(first.subprocess, "run") as run, self.assertRaises(RuntimeError):
                run.return_value.returncode = status
                run.return_value.stderr = error
                run.return_value.stdout = b"expected"
                first.command(["kareero", "--check-linux-package"])

    def test_empty_configuration_and_ordinary_data_must_remain_empty(self):
        with tempfile.TemporaryDirectory() as tmp:
            home = Path(tmp)
            for name in first.INITIAL:
                (home / name).mkdir(mode=0o700, parents=True, exist_ok=True)
            before = first.private_tree(home, set(first.INITIAL))
            self.assertEqual(len(before), len(first.INITIAL))
            for path in ("config/created", ".local/share/com.ejupilabs.kareero",
                         "runtime/socket", ".local/share/unexpected", "credentials"):
                extra = home / path
                extra.mkdir()
                with self.subTest(path=path), self.assertRaises(RuntimeError):
                    first.private_tree(home, set(first.INITIAL))
                extra.rmdir()
            (home / "cache").rmdir()
            (home / "cache").symlink_to(home / "config")
            with self.assertRaises(RuntimeError):
                first.private_tree(home, set(first.INITIAL))

    def test_only_the_passive_reader_may_remain_in_its_service(self):
        for members in ("99\n100\n", "99\n99\n", "100\n", "", "unexpected"):
            with self.subTest(members=members), self.assertRaises((ValueError, RuntimeError)):
                first.check_service("0::/system.slice/kareero-cv-aA0bB1cC2d.service\n", members, 99)
        for group in ("0::/\n", "0::/system.slice/another.service\n",
                      "0::/system.slice/kareero-cv-aA0bB1cC2d.service/../another\n"):
            with self.subTest(group=group), self.assertRaises(RuntimeError):
                first.check_service(group, "99\n", 99)
        first.check_service("0::/system.slice/kareero-cv-aA0bB1cC2d.service\n", "99\n", 99)

    def test_a_surviving_child_prevents_each_successful_command(self):
        for command in (["linux_install.py", "install"], ["kareero-distribution", "status"],
                        ["kareero", "--check-linux-package"], ["kareero-cli", "--check-linux-package"]):
            with self.subTest(command=command), patch.object(first.subprocess, "run") as run, \
                    patch.object(first, "only_verifier", side_effect=RuntimeError("extra process")) as retired:
                run.return_value.returncode = 0
                run.return_value.stderr = b""
                run.return_value.stdout = b"expected"
                with self.assertRaisesRegex(RuntimeError, "extra process"):
                    first.command(command)
                retired.assert_called_once_with()

    def test_bounded_summary_requires_private_success_and_cleanup(self):
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "result"
            value = {"schema": "installed-linux-cv-workspace-v1", "outcome": "PASS",
                     "sourceRevision": REVISION, "tree": TREE, "archiveSha256": ARCHIVE["sha256"],
                     "observations": list(first.OBSERVATIONS)}
            path.write_text(json.dumps(value))
            ready = first.summarize(path, 0, REVISION, TREE, ARCHIVE["sha256"])
            self.assertEqual(ready["outcome"], "PASS")
            self.assertEqual(ready["observations"][-1], "account-retired")
            for code in (1, 97):
                self.assertNotEqual(first.summarize(path, code, REVISION, TREE, ARCHIVE["sha256"])["outcome"], "PASS")
            for item in ({"extra": "never return me"}, {"tree": REVISION},
                         {"observations": value["observations"][:-1]}, {"outcome": "FAIL"}):
                path.write_text(json.dumps({**value, **item}))
                signal = first.summarize(path, 0, REVISION, TREE, ARCHIVE["sha256"])
                self.assertNotEqual(signal["outcome"], "PASS")
                self.assertNotIn("never return me", json.dumps(signal))
