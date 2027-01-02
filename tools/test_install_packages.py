"""Check that a package download which hangs or fails is tried once more, and only once."""
import os
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path


SCRIPT = Path(__file__).resolve().with_name("install_packages.sh")
# Stands in for sudo, timeout and apt-get: it records each command and fails the downloads it was told to.
STAND_IN = """#!/usr/bin/env bash
name=${0##*/}
if [[ $name == sudo ]]; then exec "$@"; fi
if [[ $name == timeout ]]; then echo "limit $2" >> "$CALLS"; shift 2; exec "$@"; fi
kind=install
strict=no
for word in "$@"; do
  case $word in update) kind=update ;; --download-only) kind=download ;; APT::Update::Error-Mode=any) strict=yes ;; esac
done
echo "$kind" >> "$CALLS"
# Like apt-get: without this option an update with a list which could not be read still succeeds.
if [[ $kind == update && $strict == no ]]; then exit 0; fi
left=$(grep -c "^$kind$" "$CALLS")
[[ $kind != "$FAILING" ]] || (( left > FAILURES ))
"""


@unittest.skipUnless(sys.platform == "linux", "The script installs Linux packages.")
class InstallPackages(unittest.TestCase):
    def run_script(self, failing="", failures=0):
        with tempfile.TemporaryDirectory() as folder:
            for name in ("sudo", "timeout", "apt-get"):
                path = Path(folder, name)
                path.write_text(STAND_IN, encoding="utf-8")
                path.chmod(0o700)
            calls = Path(folder, "calls")
            environment = dict(os.environ, PATH=folder + os.pathsep + os.environ["PATH"], CALLS=str(calls),
                               FAILING=failing, FAILURES=str(failures))
            result = subprocess.run(["bash", str(SCRIPT), "invented-package"], env=environment,
                                    capture_output=True, timeout=30)
            return result.returncode, calls.read_text(encoding="utf-8").splitlines()

    def test_downloads_are_limited_and_the_installation_is_not(self):
        self.assertEqual(self.run_script(), (0, ["limit 5m", "update", "limit 5m", "download", "install"]))

    def test_one_failed_download_is_tried_again(self):
        for failing in ("update", "download"):
            with self.subTest(failing=failing):
                code, calls = self.run_script(failing, 1)
                self.assertEqual(code, 0)
                self.assertEqual(calls.count(failing), 2)
                self.assertEqual(calls[-1], "install")

    def test_a_second_failure_stops_before_the_installation(self):
        for failing in ("update", "download"):
            with self.subTest(failing=failing):
                code, calls = self.run_script(failing, 2)
                self.assertNotEqual(code, 0)
                self.assertEqual(calls.count(failing), 2)
                self.assertNotIn("install", calls)


if __name__ == "__main__":
    unittest.main()
