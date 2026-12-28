"""Bind the original package and staged account to a receiver-only desktop visit."""

import json
import os
from pathlib import Path
import re
import sys

from comparison_package import PackageFailure, need, run_comparison
from paired_observer import (
    HERE, JOURNEY, LOCAL_OBSERVER as OBSERVER, ORIGINAL as PAIRED_ORIGINAL, REVISED, adapt, digest, read_file, replace_one, sources, verify_package,
)

ORIGINAL = {
    **PAIRED_ORIGINAL,
    "installed_firefox_assets.py": "9e2cfaade96a6f50c168fd222d56d3e19d2b66086fb95e26929ef74a62216382",
}
ADDITIONS = {
    "today_journey.py": JOURNEY,
    "local_desktop.py": "3bcb56f1ae90a27e101b6759071b0113596e6ee926c3abd969fa679524c04a12",
    "local_listing.py": "7194578d04876d3c5ca35638166f13a2ff6bd9cf928855b03bb2fe688ab9cc6c",
}
RUNNER = "run_installed_inbox.sh"
EXPECTED = {
    **ORIGINAL, **ADDITIONS,
    "installed_desktop_window.py": REVISED["installed_desktop_window.py"],
    RUNNER: "2c9143316863a8dc806a0eabe650eb159b1e2a2a63e0dbdba69ef7a74c2cbb1b",
}


def local_runner(raw):
    """Reuse the pinned account, process group, sandbox, recovery and retirement code."""
    need(digest(raw) == ORIGINAL[RUNNER], "runner-source")
    body = raw.decode("utf-8")

    def section(start, end, replacement):
        nonlocal body
        need(body.count(start) == body.count(end) == 1 and body.index(start) < body.index(end), "runner-section")
        body = body[:body.index(start)] + replacement + body[body.index(end):]

    section("if [[ $# != 4", "readonly visit_limit", r'''[[ $# == 4 ]]
test "${GITHUB_REPOSITORY:-}" = Ejupi-Labs/kareero-harness
test "${GITHUB_EVENT_NAME:-}" = workflow_dispatch
test "${GITHUB_REF:-}" = refs/heads/feature/read-the-installed-browser-item-under-its-original-goal
test "${GITHUB_RUN_ATTEMPT:-}" = 1
visit_limit=480s
task_limit=256
''')
    section("if [[ $# == 5 ]]; then", "reports=$(mktemp", r'''extra_sources=(installed_firefox_assets.py installed_firefox_listing.py installed_firefox_popup.py installed_firefox_visit.py today_journey.py local_listing.py local_desktop.py)

''')
    section('    if [[ ${#run_options[@]} != 0 ]]; then', '    sudo -n chgrp "$account" "$stage"', '')
    for remove in ("extra_sources=()\n", "run_options=()\n", ' "${run_options[@]}"'):
        body = replace_one(body, remove, "")
    need(body.count('/installed_inbox_check.py"') == 3, "cli-count")
    result = body.replace('/installed_inbox_check.py"', '/local_desktop.py"').encode("utf-8")
    need(digest(result) == EXPECTED[RUNNER], "runner-output")
    return result


def verify_stage(stage):
    need(stage.is_dir() and stage.resolve() == stage
         and {file.name for file in stage.iterdir()} == set(EXPECTED), "stage-files")
    for name, pin in EXPECTED.items():
        path = stage / name
        need(digest(read_file(path)) == pin and path.stat().st_mode & 0o7777 == 0o400, "stage-member")


def stage_sources(source, stage):
    need(source.is_dir() and stage.parent.resolve(strict=True) == stage.parent
         and not os.path.lexists(stage), "staging")
    members = {}
    for name, pin in ORIGINAL.items():
        raw = read_file(source / name)
        need(digest(raw) == pin, "observer-source")
        if name == "installed_desktop_window.py":
            raw = adapt(name, raw)
        elif name == RUNNER:
            raw = local_runner(raw)
        members[name] = raw
    for name in ADDITIONS:
        members[name] = read_file(HERE / name)
    need({name: digest(raw) for name, raw in members.items()} == EXPECTED, "staged-inputs")
    stage.mkdir(mode=0o700)
    for name, raw in members.items():
        file = stage / name
        with file.open("xb") as target:
            target.write(raw)
        file.chmod(0o400)
    verify_stage(stage)


def qualify(action, arguments):
    identity = sources(local=True)
    label = {"comparisonRevision": identity[0], "comparisonTree": identity[1],
             "observerRevision": OBSERVER[0], "observerTree": OBSERVER[1],
             "run": os.environ["GITHUB_RUN_ID"]}
    if action == "admit":
        need(not arguments, "arguments")
        return {"outcome": "PASS", **label}
    need(arguments and action in ("build", "stage", "verify-stage"), "arguments")
    output = Path(arguments[0])
    need(output.parent == Path(os.environ["RUNNER_TEMP"]) and output.resolve(strict=True) == output
         and re.fullmatch(r"today-local\.[a-zA-Z0-9]{10}", output.name), "comparison-paths")
    workspace = Path(os.environ["GITHUB_WORKSPACE"])
    if action == "build":
        need(len(arguments) == 1, "arguments")
        run_comparison(workspace / "product", output / "package", workspace / "comparison", local=True)
        need(sources(local=True) == identity, "final-checkouts")
        return {"outcome": "PASS", **label}
    need(len(arguments) == 4, "arguments")
    stage, archive, receipt = map(Path, arguments[1:])
    need(stage == output / "driver", "comparison-paths")
    proof = verify_package(output, archive, receipt, identity)
    if action == "stage":
        stage_sources(workspace / "observer" / "tests" / "desktop-distribution", stage)
    verify_stage(stage)
    need(sources(local=True) == identity, "final-checkouts")
    return {**proof, **label, "schema": "local-listing-return-sources-v1",
            "stagedSha256": digest(json.dumps(EXPECTED, sort_keys=True, separators=(",", ":")).encode())}


def main():
    try:
        report = qualify(sys.argv[1], sys.argv[2:])
    except Exception as failure:
        reason = str(failure) if isinstance(failure, PackageFailure) else "comparison-unavailable"
        print(json.dumps({"outcome": "FAIL", "reason": reason}, separators=(",", ":")))
        return 1
    print(json.dumps(report, sort_keys=True, separators=(",", ":")))
    return 0


if __name__ == "__main__":
    sys.exit(main())
