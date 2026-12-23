"""Prove a registered Linux applicant can read earlier decisions after a full exit."""

from collections import Counter
import json
import os
from pathlib import Path
import re
import stat
import subprocess
import sys
import tempfile
from uuid import UUID


PARENT = "applicant_enrollment_review::owner::consent::tests::settlement::"
CASES = {
    "two-goals": PARENT + "personal_opening::first_selected_person_saves_and_recovers_opening_assessments_under_both_goals",
    "fresh-reader": PARENT + "personal_opening_restart::retained_opening_receipts_reopen_after_the_original_process_has_exited",
    "late-names": PARENT + "original_preparation::conflicting_names_withhold_the_pending_verified_opening_reply",
}
CHECKS = {
    "two-goals": "KAREERO_ACCOUNT_CHECK two-goals originals=4",
    "fresh-reader": "KAREERO_ACCOUNT_CHECK fresh-reader receipts=3 originals=4",
    "late-names": "KAREERO_ACCOUNT_CHECK late-names refused=8 unrelated=4 originals=4",
}
OLDER_ITEM = b"synthetic existing saved item"
APPLICATION = "com.ejupilabs.kareero"
EVIDENCE = "personal-opening-restart-evidence.json"


class CheckFailed(Exception):
    pass


def require(condition):
    if not condition:
        raise CheckFailed()


def select_binary(lines, manifest):
    matches = []
    for line in lines:
        event = json.loads(line)
        if (event.get("reason") == "compiler-artifact"
                and event["manifest_path"] == str(manifest)
                and event["target"]["name"] == "kareero_lib"
                and event["profile"]["test"] is True and event.get("executable")):
            matches.append(Path(event["executable"]))
    require(len(matches) == 1)
    return matches[0]


def check_inventory(selector, listing):
    require([line for line in listing.splitlines() if line.endswith((": test", ": benchmark"))]
            == [selector + ": test"])


def check_observations(lines):
    expected = []
    for directory, name, refused in (
        ("control", "original.pending", True),
        ("control", "applicant-settlement.pending", True),
        ("registry", "applicant-registry.sqlite3-wal", True),
        ("registry", "applicant-registry.sqlite3-shm", True),
        ("control", "synthetic-unrelated-sibling", False),
        ("registry", "synthetic-unrelated-sibling", False),
    ):
        for transient in ("true", "false"):
            expected.append(f"{name} in {directory}: transient={transient}, withheld={str(refused).lower()}")
    require(Counter(line for line in lines if "transient=" in line) == Counter(expected))


def check_output(case, output):
    lines = output.splitlines()
    require(lines.count("running 1 test") == 1)
    require(lines.count(f"test {CASES[case]} ... ok") == 1)
    results = [line for line in lines if line.startswith("test result:")]
    require(len(results) == 1 and results[0].startswith(
        "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; "))
    require([line for line in lines if line.startswith("KAREERO_ACCOUNT_CHECK ")] == [CHECKS[case]])
    if case == "late-names":
        check_observations(lines)


def check_directory(path, owner):
    info = path.lstat()
    require(stat.S_ISDIR(info.st_mode) and info.st_uid == owner
            and stat.S_IMODE(info.st_mode) == 0o700 and path.resolve(strict=True) == path)


def require_readable_ancestor(path):
    # The native path walk opens every directory for reading, including ancestors.
    try:
        directory = os.open(path, os.O_DIRECTORY | os.O_RDONLY | os.O_NOFOLLOW)
    except OSError:
        raise CheckFailed() from None
    try:
        info = os.fstat(directory)
        require(info.st_uid == 0 and not info.st_mode & 0o022 and os.access(path, os.X_OK))
    finally:
        os.close(directory)


def checked_home():
    import pwd
    uid = os.geteuid()
    account = pwd.getpwuid(uid)
    home = Path(account.pw_dir)
    require(uid == os.getuid() != 0 and account.pw_name == "kareero-check"
            and account.pw_shell == "/usr/sbin/nologin" and os.environ["HOME"] == str(home))
    require(home.name == "home" and home.parent.parent == Path("/var/lib")
            and re.fullmatch(r"kareero-assessment\.[a-zA-Z0-9]{10}", home.parent.name))
    check_directory(home, uid)
    for ancestor in home.parents:
        require_readable_ancestor(ancestor)
    require(not any(home.iterdir()))
    return home


def prepare_case(home, case):
    require(case.parent == home and case.name.startswith("kareero-account-review-"))
    check_directory(case, os.geteuid())
    require(not any(case.iterdir()))
    for directory in ("config", "cache", "data", "state", "runtime", "tmp"):
        (case / directory).mkdir(mode=0o700)
    profile = case / "data" / APPLICATION
    profile.mkdir(mode=0o700)
    for path, data in ((case / "owned-test-case", b"Synthetic native account review\n"),
                       (profile / "old-saved-item", OLDER_ITEM)):
        with path.open("xb") as f:
            os.fchmod(f.fileno(), 0o600)
            f.write(data)
    return {
        "PATH": "/usr/bin:/bin", "HOME": str(home), "LANG": "C.UTF-8",
        "KAREERO_ACCOUNT_REVIEW_CASE": str(case), "KAREERO_TEST_OWNER_DIRECTORY": str(case / "tmp"),
        "TMPDIR": str(case / "tmp"), "XDG_RUNTIME_DIR": str(case / "runtime"),
        **{f"XDG_{key.upper()}_HOME": str(case / key) for key in ("config", "cache", "data", "state")},
    }


def check_evidence(path):
    try:
        meta = path.lstat()
    except FileNotFoundError:
        raise CheckFailed() from None
    require(stat.S_ISREG(meta.st_mode) and meta.st_nlink == 1 and meta.st_uid == os.geteuid()
            and stat.S_IMODE(meta.st_mode) == 0o600 and 0 < meta.st_size <= 1024 * 1024)
    data = json.loads(path.read_bytes())
    # The native reader validates receipt contents, byte hashes and original file identity.
    require(set(data) == {"goals", "receipts", "profile_hashes", "record_hashes"})
    require(isinstance(data["goals"], list) and len(data["goals"]) == 2
            and len({UUID(goal) for goal in data["goals"]}) == 2)
    require(isinstance(data["receipts"], list) and len(data["receipts"]) == 3
            and all(isinstance(item, dict) and item for item in data["receipts"]))
    profiles, records = data["profile_hashes"], data["record_hashes"]
    require(isinstance(profiles, list) and len(profiles) == 3
            and isinstance(records, dict) and len(records) == 3)
    require(all(re.fullmatch(r"[a-f0-9]{64}", digest) for digest in [*profiles, *records.values()]))


def invoke(binary, directory, environment, arguments):
    return subprocess.run(
        [str(binary), *arguments], cwd=directory, env=environment, check=True, timeout=120,
        stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True,
    ).stdout


def prove_case(home, binary, case):
    with tempfile.TemporaryDirectory(prefix="kareero-account-review-", dir=home) as name:
        root = Path(name)
        environment = prepare_case(home, root)
        old = root / "data" / APPLICATION / "old-saved-item"
        selector = CASES[case]
        check_inventory(selector, invoke(binary, root, environment, ["--list", "--exact", selector]))
        evidence = root / EVIDENCE
        require(not os.path.lexists(evidence))
        with old.open("rb") as original:
            output = invoke(binary, root, environment, [selector, "--exact", "--show-output", "--test-threads=1"])
            check_output(case, output)
            require(os.path.samestat(os.fstat(original.fileno()), old.lstat())
                    and old.lstat().st_nlink == 1 and original.read() == OLDER_ITEM)
        if case == "fresh-reader":
            check_evidence(evidence)
        else:
            require(not os.path.lexists(evidence))
    require(not os.path.lexists(root) and not any(home.iterdir()))


def main():
    if sys.argv[1:] == ["select"]:
        manifest = Path("src-tauri/Cargo.toml").resolve(strict=True)
        binary = select_binary(sys.stdin, manifest)
        require(binary.is_absolute() and binary.resolve(strict=True) == binary
                and binary.parent == manifest.parent / "target/debug/deps"
                and re.fullmatch(r"kareero_lib-[a-f0-9]+", binary.name)
                and binary.is_file() and os.access(binary, os.X_OK))
        print(binary)
        return
    require(sys.argv[1:] == ["prove"])
    os.umask(0o077)
    home = checked_home()
    binary = home.parent / "assessment-tests"
    for case in CASES:
        print("Checking", case, flush=True)
        prove_case(home, binary, case)
        print(CHECKS[case], flush=True)


if __name__ == "__main__":
    try:
        main()
    except (OSError, CheckFailed, subprocess.SubprocessError, ValueError, TypeError, KeyError):
        sys.exit("Applicant assessment proof failed. No case data published.")
