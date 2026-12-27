"""Run the optional installed check. Only bounded qualification evidence is public."""

from hashlib import file_digest, sha256
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile

from controlled_package import current, git, image_pin, prepare, verify_copy


HERE = Path(__file__).resolve().parent
PROJECT = HERE.parents[1]
DESKTOP = PROJECT / "tests/desktop-distribution"
BRANCH = "refs/heads/feature/retain-the-first-response-on-the-original-search-budget"
REPOSITORY = "Ejupi-Labs/kareero-harness"
ORIGINS = ("opportunities", "agent")
COUNTS = dict(windows=4, charges=1, polls=1, arrivals=1, effects=2, references=1)
SCHEMA = "installed-retained-search-v1"


class TrialFailure(RuntimeError):
    """No detail from an arbitrary input or subprocess may enter the public report."""


def need(ok):
    if not ok:
        raise TrialFailure("unconfirmed")


def admit(env):
    revision = env.get("GITHUB_SHA", "")
    need(re.fullmatch(r"[a-f0-9]{40}", revision))
    expected = {
        "GITHUB_REPOSITORY": REPOSITORY, "GITHUB_REF_TYPE": "branch", "GITHUB_REF": BRANCH,
        "GITHUB_WORKFLOW_REF": f"{REPOSITORY}/.github/workflows/historical-desktop.yml@{BRANCH}",
        "GITHUB_EVENT_NAME": "workflow_dispatch", "GITHUB_RUN_ATTEMPT": "1",
        "GITHUB_WORKFLOW_SHA": revision, "KAREERO_HISTORICAL_CHECK": "installed-retained-search",
        "RUNNER_OS": "Linux", "RUNNER_ARCH": "X64", "CHECK_ENVIRONMENT": "github-hosted",
    }
    need(all(env.get(name) == value for name, value in expected.items()))
    return revision


def unique(pairs):
    result = dict(pairs)
    need(len(result) == len(pairs))
    return result


def read_result(raw, origin, status):
    need(origin in ORIGINS and status in (0, 1) and 0 < len(raw) <= 1024)
    try:
        row = json.loads(raw.decode("ascii"), object_pairs_hook=unique)
    except (ValueError, RecursionError):
        raise TrialFailure("receipt") from None
    need(type(row) is dict and row.get("origin") == origin)
    if status == 1:
        need(set(row) == {"origin", "outcome", "phase", "reason"} and row["outcome"] == "INCOMPLETE")
        need(all(type(row[name]) is str for name in ("phase", "reason")))
        from installed_trial import accepts_failure
        need(accepts_failure(row["phase"], row["reason"], origin=origin))
        raise TrialFailure(row["phase"], row["reason"])
    need(row == {"origin": origin, "outcome": "PASS", "counts": COUNTS})
    need(all(type(n) is int for n in row["counts"].values()))
    return dict(COUNTS)


ACCOUNT_FAILURES = {
    61: ("desktop-start", "supervisor-unavailable"),
    62: ("desktop-start", "session-unavailable"),
    63: ("reader-result", "missing-report"),
    64: ("reader-result", "unverified-report"),
    65: ("desktop-start", "session-timeout"),
    66: ("retirement", "report-cleanup-unconfirmed"),
    70: ("retirement", "account-cleanup-unconfirmed"),
    71: ("preparation", "account-guard"),
    72: ("preparation", "account-creation"),
    73: ("preparation", "session-staging"),
    74: ("desktop-start", "service-unavailable"),
}


def account_result(raw, origin, status):
    if status not in (0, 1):
        # A shell interrupted before its EXIT trap cannot certify cleanup.
        raise TrialFailure(*ACCOUNT_FAILURES.get(status, ACCOUNT_FAILURES[70]))
    try:
        need(raw.endswith(b"\n") and raw.count(b"\n") == 1)
        return read_result(raw, origin, status)
    except TrialFailure as problem:
        if len(problem.args) == 2:
            raise
        raise TrialFailure("reader-result", "invalid-receipt") from None


def launch_account(arguments):
    # The reader is bounded inside a 660-second service. Give the shell a
    # further minute, then TERM the group and leave the EXIT trap time to run.
    try:
        process = subprocess.run(
            ["timeout", "--signal=TERM", "--kill-after=45s", "720s", "bash", HERE / "run_account.sh", *arguments],
            stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, timeout=800)
    except (OSError, subprocess.TimeoutExpired):
        raise TrialFailure(*ACCOUNT_FAILURES[70]) from None
    return account_result(process.stdout, arguments[0], process.returncode)


def observer_pin():
    files = [HERE / "run_account.sh", DESKTOP / "linux_installed.py", DESKTOP / "linux_package_smoke.py"]
    files.extend(path for path in HERE.glob("*.py") if not path.name.startswith("test_"))
    digest = sha256()
    for path in sorted(files):
        name = path.relative_to(PROJECT).as_posix()
        data = path.read_bytes()
        need(path.resolve(strict=True) == path and git(PROJECT, "show", "HEAD:" + name) == data)
        digest.update(name.encode() + b"\0" + sha256(data).digest())
    return digest.hexdigest()


def build(derivative, output, report):
    # The build may download locked dependencies. The installed sessions that
    # follow have a fresh offline network and never receive the build environment.
    environment = {name: os.environ[name] for name in (
        "PATH", "HOME", "CARGO_HOME", "RUSTUP_HOME", "RUSTUP_TOOLCHAIN", "LANG") if name in os.environ}
    environment.update(CI="true", PYTHONDONTWRITEBYTECODE="1")
    with tempfile.TemporaryFile() as log:
        proc = subprocess.run(
            [sys.executable, "-B", "tools/distribution/package_unix.py", "--product", derivative, "--output", output],
            cwd=derivative, env=environment, stdin=subprocess.DEVNULL, stdout=log, stderr=subprocess.STDOUT,
            timeout=2400)
        if proc.returncode:
            log.seek(max(0, log.tell() - 65536))
            codes = re.findall(rb"error\[(E[0-9]{4})\]", log.read(65536))
            if codes:
                report["compilerCodes"] = sorted({code.decode("ascii") for code in codes})[:8]
            raise TrialFailure("build")


def archive_digest(archive):
    need(archive.is_file() and not archive.is_symlink() and 0 < archive.stat().st_size <= 512 * 1024 * 1024)
    with archive.open("rb") as stream:
        return file_digest(stream, "sha256").hexdigest()


def verify_build(work, derivative, proof, smoke):
    from tools.distribution.package_unix import check_linux_desktop_dbus

    actual, blobs = smoke.source_identity(derivative, proof.revision)
    need(actual == proof.tree)
    archive, = (work / "output").glob("*.tar.gz")
    pin = archive_digest(archive)
    extracted = work / "verified"
    raw, version = smoke.checked_archive(archive, extracted, proof.revision, proof.tree, blobs)
    need(archive.name == f"Kareero-{version}-linux-x86_64-{proof.revision[:12]}.tar.gz")
    for name in smoke.NATIVE:
        header = smoke.run(["readelf", "--file-header", extracted / name], env={"LC_ALL": "C", "PATH": os.defpath})
        need(b"Advanced Micro Devices X86-64" in header and b"ELF64" in header)
    check_linux_desktop_dbus(raw["kareero"])
    need(archive_digest(archive) == pin)
    return archive, pin, image_pin(raw, proof)


def run(report):
    revision = admit(os.environ)
    need(len(sys.argv) == 1 and Path.cwd() == PROJECT and os.getuid() == os.geteuid() != 0)
    sys.path[0:0] = [str(DESKTOP), str(PROJECT)]
    import linux_package_smoke as smoke

    report["stage"] = "original"
    event, dispatched, tree, _ = smoke.provenance(PROJECT, revision)
    need(event == "workflow_dispatch" and dispatched == revision and current(PROJECT).tree == tree)
    pin = observer_pin()
    report.update(revision=revision, tree=tree, observerSha256=pin)
    with tempfile.TemporaryDirectory(prefix="controlled-search-", dir=os.environ["RUNNER_TEMP"]) as private:
        work = Path(private).resolve(strict=True)
        need(not work.is_relative_to(PROJECT))
        derivative, output = work / "controlled", work / "output"
        report["stage"] = "derivative"
        proof = prepare(PROJECT, derivative, revision)
        report.update(localRevision=proof.revision, localTree=proof.tree)
        report["stage"] = "build"
        output.mkdir(mode=0o700)
        build(derivative, output, report)
        report["stage"] = "archive"
        verify_copy(PROJECT, derivative, revision, proof, built=True)
        archive, package, image = verify_build(work, derivative, proof, smoke)
        report.update(archiveSha256=package, desktopSha256=image)
        for origin in ORIGINS:
            report["stage"] = origin
            need(archive_digest(archive) == package and observer_pin() == pin)
            report[origin] = launch_account([origin, archive, proof.revision, proof.tree, package, image])
        report["stage"] = "closure"
        need(archive_digest(archive) == package and observer_pin() == pin)
        verify_copy(PROJECT, derivative, revision, proof, built=True)
    need(not work.exists())
    report.update(outcome="PASS", stage="complete")


def main():
    report = {"schema": SCHEMA, "qualificationOnly": True, "outcome": "INCOMPLETE", "stage": "event"}
    try:
        run(report)
    except TrialFailure as problem:
        if len(problem.args) == 2:
            report["phase"], report["reason"] = problem.args
    except Exception:
        pass
    print(json.dumps(report, sort_keys=True))
    return 0 if report["outcome"] == "PASS" else 1


if __name__ == "__main__":
    raise SystemExit(main())
