import contextlib
import io
import json
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import check_windows_campaign_journeys as ci


class WindowsCampaignJourneys(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.work = Path(temporary.name).resolve()
        target = self.work / "target"
        deps = target / "debug" / "deps"
        deps.mkdir(parents=True)
        self.binary = deps / "kareero_lib-0123456789abcdef.exe"
        self.binary.touch()
        self.metadata = {"target_directory": str(target), "packages": [
            {"id": "application", "manifest_path": str(ci.MANIFEST)}]}
        self.library = {"name": "kareero_lib", "kind": ["staticlib", "cdylib", "rlib"],
                        "src_path": str(ci.MANIFEST.parent / "src" / "lib.rs")}
        self.row = {"reason": "compiler-artifact", "package_id": "application", "profile": {"test": True},
                    "target": self.library, "executable": str(self.binary)}

    def select(self, rows):
        return ci.select_binary(self.metadata, rows, ci.MANIFEST)

    def test_selects_current_app_test_and_ignores_other_cargo_targets_and_old_files(self):
        self.binary.with_name("kareero_lib-stale.exe").touch()
        others = [self.row | {"package_id": "dependency"}, self.row | {"profile": {"test": False}},
                  self.row | {"target": self.library | {"kind": ["bin"]}}, {"reason": "build-finished"}]
        self.assertEqual(self.select([*others, self.row]), self.binary)
        for rows in [others, [self.row, self.row], [self.row | {"executable": None}]]:
            with self.subTest(rows=rows), self.assertRaises(ValueError):
                self.select(rows)

    def test_refuses_missing_file_or_wrong_location(self):
        with self.assertRaises(FileNotFoundError):
            self.select([self.row | {"executable": str(self.work / "absent.exe")}])
        for file in [self.work / "outside.exe", self.binary.with_suffix(".pdb"),
                     self.work / "target" / "release" / "deps" / self.binary.name]:
            file.parent.mkdir(parents=True, exist_ok=True)
            file.touch()
            with self.subTest(file=file), self.assertRaises(ValueError):
                self.select([self.row | {"executable": str(file)}])

    def journey_profiles(self):
        ordinary_hold = {
            "reason": "mail_authority_unavailable", "used": 0, "attemptCount": 0,
            "historyClaimCount": 0, "deliveryClaimCount": 0, "mailRequestCount": 0,
            "requestCounts": {"POST /v1/responses": 1,
                              **{f"GET /v1/boards/synthetic/jobs/{posting}": 1 for posting in ("40", "41", "43")}},
        }
        return [{"journey": scope, "receiverMode": mode, "result": result, "coldRequestCount": 0,
                 **(ordinary_hold if scope == "delegated" else {})}
                for scope, outcomes in (("individual", ("sent", "uncertain")),
                                        ("delegated", ("held", "held")),
                                        ("future", ("connector_accepted", "uncertain")))
                for mode, result in zip(("accepted", "lost"), outcomes)]

    def test_runs_all_cases_and_keeps_their_synthetic_evidence(self):
        profiles = self.journey_profiles()
        receipt = {"binarySha256": "a" * 64, "profiles": profiles}
        summary = self.work / "summary.md"

        def run_driver(args, *, check):
            self.assertTrue(check)
            self.assertEqual(Path(args[2]), ci.HERE / "run_campaign_network.py")
            self.assertEqual(args[3:8], ["--binary", str(self.binary), "--journey", "all", "--evidence"])
            evidence = Path(args[8])
            self.assertFalse(evidence.exists())
            evidence.write_text(json.dumps(receipt), encoding="utf-8")

        with patch.object(ci.subprocess, "check_output", side_effect=[json.dumps(self.metadata), json.dumps(self.row).encode()]) as cargo, \
                patch.object(ci.subprocess, "run", side_effect=run_driver), \
                patch.dict(ci.os.environ, {"GITHUB_STEP_SUMMARY": str(summary)}), \
                contextlib.redirect_stdout(io.StringIO()) as log:
            ci.main()
        self.assertEqual(cargo.call_args.args[0], ["cargo", "test", "--manifest-path", str(ci.MANIFEST),
                                                   "--locked", "--workspace", "--no-run", "--message-format=json-render-diagnostics"])
        self.assertEqual(json.loads(log.getvalue()), receipt)
        rows = summary.read_text(encoding="utf-8")
        self.assertIn("| future | lost | uncertain | — | 0 |", rows)
        self.assertIn("| delegated | accepted | held | mail_authority_unavailable | 0 |", rows)
        self.assertIn("| delegated | lost | held | mail_authority_unavailable | 0 |", rows)
        with self.assertRaises(ValueError):
            ci.report(receipt | {"profiles": profiles[:-1]})

    def test_rejects_duplicate_or_charged_ordinary_finite_evidence(self):
        for change in (
                {"receiverMode": "accepted"},
                {"result": "connector_accepted"},
                {"reason": "mandate_expired"},
                {"used": 1},
                {"attemptCount": 1},
                {"historyClaimCount": 1},
                {"deliveryClaimCount": 1},
                {"mailRequestCount": 1},
                {"requestCounts": self.journey_profiles()[3]["requestCounts"] | {"POST /token": 1}},
                {"coldRequestCount": 1}):
            profiles = self.journey_profiles()
            profiles[3] = profiles[3] | change
            with self.subTest(change=change), self.assertRaises(ValueError):
                ci.report({"binarySha256": "a" * 64, "profiles": profiles})

    def test_cargo_or_journey_failure_propagates(self):
        error = subprocess.CalledProcessError(1, ["failed fixture command"])
        with patch.object(ci.subprocess, "check_output", side_effect=error), \
                patch.object(ci.subprocess, "run") as driver, self.assertRaises(subprocess.CalledProcessError):
            ci.main()
        driver.assert_not_called()
        with patch.object(ci.subprocess, "check_output", side_effect=[json.dumps(self.metadata), json.dumps(self.row).encode()]), \
                patch.object(ci.subprocess, "run", side_effect=error), patch.object(ci, "report") as report, \
                self.assertRaises(subprocess.CalledProcessError):
            ci.main()
        report.assert_not_called()


if __name__ == "__main__":
    unittest.main()
