"""Fail when a test file is neither run by a workflow nor listed here as run by hand.

This reads only the command forms the workflows use. See specs/run-every-test-file/spec.md.
"""

from fnmatch import fnmatch
from pathlib import Path, PurePosixPath
import re
import subprocess
import sys


ROOT = Path(__file__).resolve().parents[1]
TEST_NAMES = ("test_*.py", "*_test.py", "*.seam.py", "*.seam.mjs", "*.test.mjs", "*.test.ts", "*.test.ps1")

# Each entry says what the check needs and how to run it from the repository root.
BY_HAND = {
    "tests/hosted-desktop/check-windows-ordinary-launch.test.ps1":
        "Needs Windows, PowerShell 7, Python with PyYAML and full Git history. "
        "Run: pwsh tests/hosted-desktop/check-windows-ordinary-launch.test.ps1",
    "tests/application-delivery/calibrate_installed_mail.py":
        "Needs an installed Linux package and an isolated network namespace. "
        "Run: python3 tests/application-delivery/calibrate_installed_mail.py with the arguments its --help lists",
    "tests/application-delivery/verify_prior_application_history.py":
        "Needs the compiled kareero_lib test program and a loopback-only network namespace. "
        "Run: python3 tests/application-delivery/verify_prior_application_history.py "
        "--binary <test program> --work <new owner-only folder>",
    "tests/plain-cv-comparison/verify_retained_plain_cv.py":
        "Needs native test output and independently written ledgers. "
        "Run: as tests/plain-cv-comparison/README.md describes",
    "tests/plain-cv-comparison/verify_graphical_cv.py":
        "Needs native test output and independently written ledgers. "
        "Run: as tests/plain-cv-comparison/README.md describes",
    "tests/retained-cv/qualify_retained_cv.py":
        "Needs Windows ARM64, the staged office toolchain and independent reviewers. "
        "Run: as tests/retained-cv/README.md describes",
    "tests/portal-credentials/qualified_unix_terminal.py":
        "Needs a built frontend and the operating system's password store; on macOS, a disposable user. "
        "Run: python3 tests/portal-credentials/qualified_unix_terminal.py --target-dir <folder outside the repository>",
    "tests/copilot-subscription-auth/official-offline-probe.py":
        "Needs the pinned official Linux ARM64 Copilot program and an isolated network namespace. "
        "Run: python3 tests/copilot-subscription-auth/official-offline-probe.py <program>",
    "src-tauri/tests/enrollment_journal/compare_first_use.py":
        "Needs Linux and the fixture built from persistent_transaction.c with the bundled SQLite source. "
        "Run: python3 src-tauri/tests/enrollment_journal/compare_first_use.py <fixture> <new results folder>",
    "src-tauri/tests/fixtures/cv-section-drag/compare_saved_files.py":
        "Needs the saved files captured by the native fixture. "
        "Run: as src-tauri/tests/fixtures/cv-section-drag/README.md describes",
}


def repository_files(root):
    listed = subprocess.check_output(
        ["git", "-C", str(root), "ls-files", "--cached", "--others", "--exclude-standard", "-z"], text=True)
    return [name for name in listed.split("\0") if name and (root / name).is_file()]


def is_test(path):
    return any(fnmatch(PurePosixPath(path).name, pattern) for pattern in TEST_NAMES)


def commands(workflows):
    """Return the workflow lines that can run a test, without comments."""
    lines = []
    for workflow in sorted(workflows.glob("*.yml")):
        jobs = workflow.read_text(encoding="utf-8").split("\njobs:\n", 1)[1]
        for job in re.split(r"(?m)^(?=  [\w-]+:$)", jobs):
            # A job that checks out only an earlier revision does not test the current files.
            if re.search(r"ref: [0-9a-f]{40}", job) and not re.search(r"(?m)^ +path:", job):
                continue
            joined = re.sub(r"\\\n\s*", " ", job)
            lines += [line.strip() for line in joined.splitlines() if not line.lstrip().startswith("#")]
    return lines


def is_run(path, lines):
    name = PurePosixPath(path).name
    folder = str(PurePosixPath(path).parent)
    named = re.compile(
        rf"(?:\b(?:python3?|node|pwsh)\b.*[\s\"'/]|(?:^|run: |& )\./(?:\S*/)?){re.escape(path)}(?=$|[\s\"'])")
    for line in lines:
        found = re.search(r"unittest discover -s (\S+)(?:.*? -p ['\"]?([^'\"\s]+))?", line)
        if found and found[1].removeprefix("verifier/") == folder and fnmatch(name, found[2] or "test*.py"):
            return True
        if path.startswith("src/") and name.endswith(".test.ts") and re.search(r"(?:^|run: )npm test$", line):
            return True
        if named.search(line):
            return True
    return False


def problems(root):
    files = repository_files(root)
    lines = commands(root / ".github" / "workflows")
    found = [f"{path}: no workflow runs it and it is not listed as run by hand"
             for path in files if is_test(path) and path not in BY_HAND and not is_run(path, lines)]
    for path in BY_HAND:
        if path not in files:
            found.append(f"{path}: listed as run by hand but missing")
        elif is_run(path, lines):
            found.append(f"{path}: listed as run by hand but a workflow runs it")
    return found


def main():
    found = problems(ROOT)
    for problem in found:
        print(problem, file=sys.stderr)
    if found:
        return 1
    tests = [path for path in repository_files(ROOT) if is_test(path)]
    print(f"{len(tests)} test files: each is run by a workflow or listed with a reason ({len(BY_HAND)} by hand).")
    return 0


if __name__ == "__main__":
    sys.exit(main())
