"""Run the Linux enrollment journal fixture in a new private output directory."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import stat
import subprocess


DATABASE = "state.sqlite3"
JOURNAL = DATABASE + "-journal"


def inventory(root):
    entries = {}
    for member in sorted(root.iterdir()):
        info = member.lstat()
        assert stat.S_ISREG(info.st_mode) and info.st_nlink == 1
        assert info.st_uid == os.geteuid() and stat.S_IMODE(info.st_mode) == 0o600
        contents = member.read_bytes()
        entries[member.name] = {
            "device": info.st_dev,
            "inode": info.st_ino,
            "bytes": len(contents),
            "sha256": hashlib.sha256(contents).hexdigest(),
            "header": contents[:28].hex(),
        }
    return entries


def copy_pair(original, new):
    new.mkdir(mode=0o700)
    assert set(inventory(original)) == {DATABASE, JOURNAL}
    for name in (DATABASE, JOURNAL):
        member = shutil.copyfile(original / name, new / name)
        member.chmod(0o600)
        assert not os.path.samefile(original / name, member)
        assert (original / name).read_bytes() == member.read_bytes()


def compare(executable, root):
    root.mkdir(mode=0o700)
    seed = root / "seed"
    seed.mkdir(mode=0o700)

    def invoke(action, directory, expected=0):
        label = f"{directory.name}-{action}"
        result = subprocess.run(
            [executable, action, directory], capture_output=True, text=True, timeout=30
        )
        (root / f"{label}.log").write_text(result.stdout + result.stderr)
        assert result.returncode == expected, (label, result.returncode, result.stderr)
        return result.stdout.splitlines()

    invoke("seed", seed)
    frozen = inventory(seed)
    assert set(frozen) == {DATABASE, JOURNAL} and frozen[JOURNAL]["header"] == "00" * 28
    results = {}
    for action, status, events in (
        ("commit", 0, 3),
        ("interrupt-before-header-write", 42, 1),
        ("interrupt-after-header-sync", 43, 3),
    ):
        case = root / action
        copy_pair(seed, case)
        before = inventory(case)
        messages = invoke(action, case, status)
        original = before[JOURNAL]
        identity = f"journal={original['device']}:{original['inode']} lock=exclusive"
        expected = ["before-header-invalidation", "after-header-invalidation", "after-header-sync"]
        assert [line for line in messages if " journal=" in line] == [
            f"{event} {identity}" for event in expected[:events]
        ]
        after = inventory(case)
        assert after.keys() == before.keys()
        for name in before:
            assert (after[name]["device"], after[name]["inode"]) == (
                before[name]["device"], before[name]["inode"]
            )
        assert after[DATABASE]["sha256"] != before[DATABASE]["sha256"]
        result = {"before": before, "after": after, "writerExit": status, "messages": messages}
        if action == "interrupt-before-header-write":
            assert after[JOURNAL]["header"].startswith("d9d505f920a163d7")
            assert "cold-original-held" in invoke("cold-held", case)
            assert inventory(case) == after
            recovery = root / "separate-recovery"
            copy_pair(case, recovery)
            invoke("recover-separate-copy", recovery)
            result["recoveredCopy"] = inventory(recovery)
        else:
            assert after[JOURNAL]["header"] == "00" * 28
            assert "cold-row=current" in invoke("cold-current", case)
        assert inventory(case) == after and inventory(seed) == frozen
        results[action] = result
    (root / "comparison.json").write_text(json.dumps(results, indent=2) + "\n")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("fixture", type=Path)
    parser.add_argument("new_results", type=Path)
    inputs = parser.parse_args()
    compare(inputs.fixture.resolve(strict=True), inputs.new_results.absolute())
