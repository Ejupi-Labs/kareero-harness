"""Check that a package download which hangs or fails is tried once more, and only once."""
import os
import re
import subprocess
import sys
import tempfile
import textwrap
import unittest
from pathlib import Path


SCRIPT = Path(__file__).resolve().with_name("install_packages.sh")
WORKFLOW = SCRIPT.parents[1] / ".github" / "workflows" / "check.yml"
# Stands in for sudo, timeout and apt-get: it records each command and fails the downloads it was told to.
STAND_IN = """#!/usr/bin/env bash
name=${0##*/}
if [[ $name == sudo ]]; then exec "$@"; fi
if [[ $name == timeout ]]; then echo "limit $2" >> "$CALLS"; shift 2; exec "$@"; fi
kind=install
strict=no
chosen=0
for word in "$@"; do
  case $word in
    update) kind=update ;;
    --download-only) kind=download ;;
    APT::Update::Error-Mode=any) strict=yes ;;
    Dir::Etc::SourceList=/etc/apt/sources.list.d/ubuntu.sources | Dir::Etc::SourceParts=-) chosen=$((chosen + 1)) ;;
  esac
done
# Both options together: the other lists of the computer are read unless they are left out.
if (( chosen != 2 )); then
  echo other-lists >> "$CALLS"
  [[ $kind != update || $OTHER_LIST_DOWN != yes || $strict == no ]] || exit 1
fi
echo "$kind" >> "$CALLS"
# Like apt-get: without this option an update with a list which could not be read still succeeds.
if [[ $kind == update && $strict == no ]]; then exit 0; fi
left=$(grep -c "^$kind$" "$CALLS")
[[ $kind != "$FAILING" ]] || (( left > FAILURES ))
"""


@unittest.skipUnless(sys.platform == "linux", "The script installs Linux packages.")
class InstallPackages(unittest.TestCase):
    def command(self):
        return ["bash", str(SCRIPT), "invented-package"]

    def run_script(self, failing="", failures=0, other_list_down="no"):
        with tempfile.TemporaryDirectory() as folder:
            for name in ("sudo", "timeout", "apt-get"):
                path = Path(folder, name)
                path.write_text(STAND_IN, encoding="utf-8")
                path.chmod(0o700)
            calls = Path(folder, "calls")
            environment = dict(os.environ, PATH=folder + os.pathsep + os.environ["PATH"], CALLS=str(calls),
                               FAILING=failing, FAILURES=str(failures),
                               OTHER_LIST_DOWN=other_list_down)
            result = subprocess.run(self.command(), env=environment,
                                    capture_output=True, timeout=30)
            return result.returncode, calls.read_text(encoding="utf-8").splitlines()

    def test_downloads_are_limited_and_the_installation_is_not(self):
        self.assertEqual(self.run_script(), (0, ["limit 5m", "update", "limit 5m", "download", "install"]))

    def test_only_the_lists_of_ubuntu_are_read(self):
        code, calls = self.run_script(other_list_down="yes")
        self.assertEqual(code, 0)
        self.assertNotIn("other-lists", calls)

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


class InstallPdfReaders(InstallPackages):
    """The same cases for the step which installs where only one folder is checked out."""

    def command(self):
        step = re.search(r"(?m)^      - name: Install the PDF readers\n        run: \|\n((?: {10}.*\n)+)",
                         WORKFLOW.read_text(encoding="utf-8"))
        self.assertIsNotNone(step)
        # Like the hosted computer, which stops a step of a Linux job at its first failed command.
        return ["bash", "-e", "-c", textwrap.dedent(step[1])]


if __name__ == "__main__":
    unittest.main()
