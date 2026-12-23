"""Verify the detached Linux test copy and its four-process HTTP receipts."""

import hashlib
import json
import os
from pathlib import Path
import re
import runpy
import socket
import subprocess
import sys


MODULE = "saved_goal_entries::panta_criteria_tests::reopen_search::"
CONTROL = MODULE + "counted_http::"
SEARCH = MODULE + "saved_criteria_cross_processes_before_deliberate_search_and_after_removal"
FOLLOW_UP = CONTROL + "follow_up::next_page_requests_stay_under_the_open_brief"
FOLLOW_UP_RECEIVER = CONTROL + "follow_up::rejects_unapproved_or_unbound_follow_up_requests"
CASES = (
    (CONTROL + "rejects_missing_request", ("saved criteria HTTP receiver rejected missing request",)),
    (CONTROL + "rejects_extra_request", ("saved criteria HTTP receiver rejected extra request",)),
    (CONTROL + "rejects_wrong_method_or_target",
     ("saved criteria HTTP receiver rejected wrong method and target",)),
    (SEARCH, (
        "saved criteria HTTP stage save: 0 requests",
        "saved criteria HTTP stage reopen_and_confirm: 1 request",
        "saved criteria HTTP stage remove: 0 requests",
        "saved criteria HTTP stage reopen_removed: 0 requests",
        "saved criteria HTTP complete: 1 request",
    )),
    (FOLLOW_UP_RECEIVER, (
        "open search HTTP receiver rejected missing, extra, wrong-target and changed-first-debit requests",
    )),
    (FOLLOW_UP, (
        "open search HTTP stage two_pages: 2 requests",
        "open search HTTP stage detail_first: 2 requests",
        "open search HTTP stage retry_second: 3 requests",
        "open search HTTP stage first_only: 1 request",
        "open search HTTP stage cold_after_first: 0 requests",
        "open search HTTP complete: 8 requests across four fresh profiles",
    )),
)

# Bind both sides of each allowed substitution. Refresh only after source review.
SOURCES = {
    "src-tauri/crates/panta-source/src/transport.rs": (
        "6d0f7dd00fd145585e5eceea7ceb6cde03a2fb4041c98bc2037e0960cb517720",
        "0f73259083b98308a25f2964c449910b9ed0c7430d6dc8efc7ff582710e61185",
    ),
    "src-tauri/src/saved_goal_entries/panta_criteria_tests/reopen_search.rs": (
        "7fa5c4a450b107251e6204c6e2c1586217ca7a1d0f2fa33f2fdd1d29d55954c5",
        "992ca3b946044086750cff1fba25a24a55c6623f20f2b39729ba88b054aa831a",
    ),
}


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def require_digest(content, expected):
    require(hashlib.sha256(content).hexdigest() == expected, "unexpected comparison source")


def check_report(name, expected, output):
    lines = [line for line in output.splitlines() if line]
    prefix = f"test {name} ... "
    require(len(lines) >= 3 and lines[0] == "running 1 test" and lines[1].startswith(prefix),
            "expected one exact saved-criteria test")
    actual = [lines[1][len(prefix):], *lines[2:-1]]
    require([line for line in actual if line] == [*expected, "ok"], "missing or unexpected HTTP evidence")
    require(re.fullmatch(
        r"test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; [0-9]+ filtered out; finished in [0-9.]+s",
        lines[-1],
    ), "missing successful test summary")


def failure_details(name, stdout, stderr):
    if name not in (FOLLOW_UP, FOLLOW_UP_RECEIVER):
        return ()
    stages = ("receiver", "parent", "two_pages", "detail_first",
              "retry_second", "first_only", "cold_after_first")
    kinds = ("journey", "other", "child-exit", "missing-request", "unexpected-request",
             "wrong-request", "invalid-ledger", "io", "timed-out", "control")
    pattern = re.compile(
        r"open search failure (" + "|".join(stages) + r") (" + "|".join(kinds) + r") ([0-9]{1,4})"
    )
    details = []
    for output in (stdout, stderr):
        if isinstance(output, bytes):
            output = output.decode("utf-8", errors="replace")
        for line in (output or "").splitlines():
            match = pattern.fullmatch(line)
            if not match:
                continue
            stage, kind, raw_line = match.groups()
            number = int(raw_line)
            if (kind in ("journey", "other")) != (0 < number <= 9999):
                continue
            if kind not in ("journey", "other") and number != 0:
                continue
            detail = f"{stage}/{kind}/{number}"
            if detail not in details:
                details.append(detail)
                if len(details) == 4:
                    return tuple(details)
    return tuple(details)


def failed_case(name, stdout, stderr):
    details = failure_details(name, stdout, stderr)
    suffix = " (" + ", ".join(details) + ")" if details else ""
    return f"controlled comparison failed in {name}{suffix}"


def stage(destination):
    root = Path(__file__).resolve().parents[2]
    require(not destination.exists() and not destination.is_symlink(), "expected an empty staging location")
    require(root not in destination.resolve().parents, "build must be outside the checkout")
    subprocess.run(["git", "diff", "--exit-code", "--quiet", "HEAD"], cwd=root, check=True)
    names = subprocess.check_output(["git", "ls-files", "-z"], cwd=root).decode().split("\0")[:-1]
    require(set(SOURCES).issubset(names), "missing controlled input")
    originals = [(root / name).read_bytes() for name in SOURCES]
    for content, (before, _) in zip(originals, SOURCES.values(), strict=True):
        require_digest(content, before)
    instrument = runpy.run_path(str(Path(__file__).with_name("overlay.py")))["instrument"]
    replacements = instrument(*(content.decode() for content in originals))
    for content, (_, after) in zip(replacements, SOURCES.values(), strict=True):
        require_digest(content.encode(), after)
    changes = dict(zip(SOURCES, replacements, strict=True))
    destination.mkdir(mode=0o700)
    for name in names:
        source = root / name
        require(source.is_file() and source.resolve() == source, "expected regular tracked files")
        target = destination / name
        target.parent.mkdir(parents=True, exist_ok=True)
        content = changes[name].encode() if name in changes else source.read_bytes()
        with target.open("xb") as writer:
            writer.write(content)
        require(target.read_bytes() == content, "incorrect detached source copy")
    print("Verified the tracked tree with two isolated HTTP comparison inputs.")


def executable(target):
    matches = []
    for line in sys.stdin:
        entry = json.loads(line)
        if (entry.get("reason") == "compiler-artifact" and entry["target"]["name"] == "kareero_lib"
                and entry["profile"]["test"] and entry.get("executable")):
            matches.append(Path(entry["executable"]))
    require(len(matches) == 1, "expected one desktop library test executable")
    binary = matches[0]
    require(binary.is_file() and binary.resolve() == binary and os.access(binary, os.X_OK)
            and binary.parent == target.resolve() / "debug/deps"
            and re.fullmatch("kareero_lib-[0-9a-f]+", binary.name), "unexpected test executable")
    print(binary)


def prove():
    home = Path(os.environ["HOME"])
    require(os.getuid() != 0 and home == Path.cwd() == Path(os.environ["TMPDIR"])
            and home.stat().st_uid == os.getuid() and home.stat().st_mode & 0o777 == 0o700
            and not any(home.iterdir()), "expected an empty unprivileged runtime")
    require([name for _, name in socket.if_nameindex()] == ["lo"], "expected loopback isolation")
    binary = Path(__file__).resolve().with_name("comparison")
    for item in (binary.parent, binary, Path(__file__)):
        require(item.stat().st_uid == 0 and not os.access(item, os.W_OK), "expected read-only stage")
    for name, markers in CASES:
        try:
            result = subprocess.run(
                [binary, "--exact", name, "--nocapture", "--test-threads=1", "--color=never"],
                stdin=subprocess.DEVNULL, capture_output=True, timeout=100, text=True,
            )
        except subprocess.TimeoutExpired as error:
            raise ValueError(failed_case(name, error.stdout, error.stderr) + " (deadline)") from None
        require(result.returncode == 0, failed_case(name, result.stdout, result.stderr))
        check_report(name, markers, result.stdout)
        for marker in markers:
            print(marker, flush=True)


if __name__ == "__main__":
    match sys.argv[1:]:
        case ["stage", path]:
            stage(Path(path))
        case ["executable", target_dir]:
            executable(Path(target_dir))
        case ["prove"]:
            prove()
        case _:
            raise SystemExit("expected stage, executable or prove")
