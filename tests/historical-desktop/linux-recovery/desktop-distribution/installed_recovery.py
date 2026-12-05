"""Verify an installed Linux package upgrade and rollback on the build's native architecture."""

import argparse
import json
from pathlib import Path
import platform
import tempfile

from installed_menu import verified_archive
from linux_installed import check, verify


def run(earlier_log, later_log, package_directory, earlier_revision, later_revision, architecture):
    check(platform.system() == "Linux" and platform.machine() == architecture, "Unexpected test platform.")
    with tempfile.TemporaryDirectory(prefix="verified-distributions-") as directory:
        root = Path(directory)
        earlier = verified_archive(earlier_log, package_directory, earlier_revision, root, architecture)
        later = verified_archive(later_log, package_directory, later_revision, root, architecture)
        result = verify(earlier, later, window=True, expected_revisions=(earlier_revision, later_revision),
                        require_clean_exit=True)
        del result["syntheticGoal"]
        print(json.dumps(result, indent=2), flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("earlier_log", type=Path)
    parser.add_argument("later_log", type=Path)
    parser.add_argument("package_directory", type=Path)
    parser.add_argument("earlier_revision")
    parser.add_argument("later_revision")
    parser.add_argument("architecture", choices=["aarch64", "x86_64"])
    args = parser.parse_args()
    run(**vars(args))
