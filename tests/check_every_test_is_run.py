"""Fail when a test file or a single test does not run and nothing says why.

This reads only the command forms the workflows use and the source forms the tests use. See
specs/run-every-test-file/spec.md and specs/open-documents-of-earlier-versions/spec.md.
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


# Single tests which do not run by themselves, each under the reason and how to run it.
NOT_RUN = "tests/tests_which_do_not_run.txt"
# The workflows' own text, and the scripts they run which choose single tests by name.
CHOOSERS = ("tests/desktop-distribution/applicant_assessment_check.py",
            "tests/application-delivery/check_windows_campaign_journeys.py",
            "tests/application-delivery/test_controlled_receiver.py")
# An early return because a setting, a fixture, a system or a permission is missing.
RUST_SKIP = re.compile(
    r"\belse\s*\{\s*return\s*(?:;|\}|Ok\(\(\)\))"
    r"|\bif\b[^{};]*(?:env::var|is_none\(\)|_supported\(\)|geteuid\(\))[^{};]*\{\s*return\b")
SCRIPT_SKIP = re.compile(
    r"(?:\bskipUnless|\bskipIf|\bskipTest|\bSkipTest|\bunittest\.skip)\s*\("
    r"|\b(?:it|test|describe)\.(?:skip|skipIf|runIf|todo)\b")


def rust_tests_which_do_not_run(path, text):
    """Return the names of the tests which are ignored or can return early."""
    lines = text.split("\n")
    found = []
    for start, line in enumerate(lines):
        indent = line[:len(line) - len(line.lstrip())]
        if not re.match(r"#\[(?:[\w]+::)*test\b|#\[(?:ignore|cfg_attr)\b", line.strip()):
            continue
        attributes = []
        for index in range(start, len(lines)):
            name = re.match(r"\s*(?:pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+(\w+)", lines[index])
            if name:
                break
            # A macro writes this test. Its uses name it, not the function which follows.
            if re.match(r"\s*fn\s+\$", lines[index]):
                name = None
                break
            attributes.append(lines[index].strip())
        else:
            continue
        if not name:
            continue
        attributes = " ".join(attributes)
        if not re.search(r"#\[(?:\w+::)*test\b", attributes) and not any(
                re.search(r"#\[(?:\w+::)*test\b", before.strip()) for before in lines[max(0, start - 3):start]):
            continue
        body = []
        for following in lines[index + 1:]:
            if following == indent + "}":
                break
            body.append(following.split("//")[0])
        if re.search(r"\bignore\b", attributes) or RUST_SKIP.search("\n".join(body)):
            found.append(name[1])
    return found


def chosen(name, path, texts, literals):
    """Say whether another test starts this one, or a hosted check chooses it."""
    if any(literal.endswith("::" + name) for literal in literals["all"]) or name in literals[path]:
        return True
    return any(re.search(rf"[\"']{name}[\"']|::{name}\b", text) for text in texts)


def listed(root):
    """Return each listed test with whether it stands under a reason."""
    entries, reason = {}, False
    path = root / NOT_RUN
    for line in path.read_text(encoding="utf-8").splitlines() if path.is_file() else []:
        if not line.strip():
            reason = False
        elif line.startswith("#"):
            reason = True
        else:
            entries[line.strip()] = reason
    return entries


def single_test_problems(root, files):
    texts = [path.read_text(encoding="utf-8") for path in sorted((root / ".github" / "workflows").glob("*.yml"))]
    texts += [(root / path).read_text(encoding="utf-8") for path in CHOOSERS if (root / path).is_file()]
    sources = {path: (root / path).read_text(encoding="utf-8")
               for path in files if path.endswith(".rs") and "/vendor/" not in path}
    literals = {path: set(re.findall(r'"([^"\\\n]*)"', text)) for path, text in sources.items()}
    literals["all"] = set().union(*literals.values()) if literals else set()
    stopped = []
    for path, text in sources.items():
        stopped += [f"{path}::{name}" for name in rust_tests_which_do_not_run(path, text)
                    if not chosen(name, path, texts, literals)]
    for path in files:
        if path.endswith((".py", ".test.ts", ".mjs")) and path != "tests/check_every_test_is_run.py" and (
                path.endswith(".test.ts") or path.startswith(("tests/", "tools/"))
                or "/tests/" in path and "/vendor/" not in path):
            text = (root / path).read_text(encoding="utf-8")
            for match in SCRIPT_SKIP.finditer(text):
                message = re.search(r"""(["'])((?:(?!\1).){8,}?)\1\s*\)""", text[match.end() - 1:match.end() + 300])
                stopped.append(f"{path}::{message[2] if message else match[0]}")
    entries = listed(root)
    found = [f"{test}: it does not run by itself and {NOT_RUN} does not name it"
             for test in sorted(set(stopped)) if test not in entries]
    found += [f"{test}: listed in {NOT_RUN} but it runs, or no longer exists"
              for test in entries if test not in stopped]
    found += [f"{test}: listed in {NOT_RUN} under no reason" for test, reason in entries.items() if not reason]
    return found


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
    return found + single_test_problems(root, files)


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
