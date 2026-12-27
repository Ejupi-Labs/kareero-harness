"""Pin the installed Firefox observer independently of the product and workflow."""

import hashlib
import json
import os
from pathlib import Path
import re
import sys

from comparison_package import (
    BRANCH, PRODUCT_REVISION, PRODUCT_TREE, REPOSITORY, SHA,
    PackageFailure, archive_identity, checkout, need, regular,
)

OBSERVER = ("5e75e3ba2c198e1c26a0739071e7cb7dc5e576d5", "39c691e244fa564af1d733cf07cd4ca5ca2abb75")
EXTENSION = ("3a90005fd529d98b50c2393578e433a98d48f3c0", "d88dfec97349ec5abab6c08f9e3d3d49d032888c")
WORKFLOW = ".github/workflows/linux-desktop.yml"
HERE = Path(__file__).resolve().parent
ORIGINAL = {
    "installed_webkit_bridge.py": "d286e3c0c3dfacdd78ff4f41cecc9b1f3a85f12d991978fcd9dc6bc26f328179",
    "installed_form_reader.py": "9e1445943b840677d1ce3f939f8b438e23f43929071a8d25422490f8bf2ed598",
    "installed_packet_question.py": "b72edda43d4ea06b1e59dbfa4cd9737f3f51f8a6cca16741eddc26b6e2b2f569",
    "installed_first_fact.py": "a3af99f34787adcdae256e3d1ec3986b872e5878e72cfd8e57a5aee6b1d93f42",
    "installed_inbox_check.py": "0ff98c43c90a0edc0a3656baf51998f979d02d03b5b5fcc63bec547ce1fb3f77",
    "installed_desktop_window.py": "417c78c5a6dcfaa1b94d4c189ab3137caf71fe2d8dd54b71f459563231ab114c",
    "installed_inbox_window.py": "32d306a483d7fa98b7b6d51e37dbb37fc0e0705d16552e2fdeefb554ceaf87b1",
    "installed_inbox_receipts.py": "75c7642a5bc18b7bee49ac205145af5b1bd9b9b30346612a249e3bf79e244490",
    "linux_package_smoke.py": "241ac7185bb7e5f61d07774e8cde2922b082b22a0d70d948c927c7b46a876724",
    "linux_installed.py": "4bea7cae3eaeef1762f958408b51a3691084d3435b3d600fa62040840930d504",
    "installed_firefox_assets.py": "9e2cfaade96a6f50c168fd222d56d3e19d2b66086fb95e26929ef74a62216382",
    "installed_firefox_listing.py": "48ca6a76269bf81075121fb8420e7718a2b5d3a8246f26050f5b470118d8d9a5",
    "installed_firefox_popup.py": "f7e13e89c76acefa233bbced50d07ce53854c1f1dca061c1a1f7bf9c3b5ff0d7",
    "installed_firefox_visit.py": "03c4f0c69757b0d05f0f9fcdfad99f10203721ba10cd9709cdc2fd7c596218d9",
    "run_installed_inbox.sh": "5ed8c179c5664a341f3bedcef8bc3c494eae0b90b44834f5b2e7d3163c4f4bfa"
}
REVISED = {
    "installed_firefox_assets.py": "135cc6687ddb3929e645c416b45ece0d6455b478314719771de9924fbd9b3b54",
    "installed_inbox_check.py": "4b593febaa1c249cb0a77612e65778979370317e24dc5ea76d9fa2c1daaeb552",
    "installed_desktop_window.py": "7391699f817e588d96d43c4b7bc9381d6f59511cd791b7e84899145548552e06",
    "run_installed_inbox.sh": "1c5f787dffd8589dfd5a0265baccfb6f1f76567f5e59db385f4252c11178d3aa"
}
JOURNEY = "761b4fddee806b1cf840fe23f0d0f401ec5115a1be48f6f018a33f527937ce1f"
EXPECTED = {**ORIGINAL, **REVISED, "today_journey.py": JOURNEY}

# These are the only edits to the private copy of the frozen test sources.
# Keep the original browser session, physical input and cold record checks intact.
CHANGES = {
    "installed_firefox_assets.py": (
        ('''    'extensionRevision': '404e88f8a337a01f96660f40023ce29679185070',
    'extensionTree': '88d3969e03661c763cf335928b0911155a9c3929',
    'xpiContentsSha256': 'a83550dc86693e53a7a22772fe67b593ac292a5a4bfca26e3be74c8f35c3c961',
    'xpiSourceSha256': 'd76d4df468af0afec6208210eeac2cacedca3abef9c023341f46b3a01e962dcb',
    'fixtureSha256': '994ba8925cbd3b64d8c1a32304b0c4acdea0319e3744a395edd473ee933cffff',
    'fixtureListingSha256': '68875238e1f549e3bd0a0e79288e827b352980e3941c384170c74c17f589beef',
''',
         r'''    'extensionRevision': '3a90005fd529d98b50c2393578e433a98d48f3c0',
    'extensionTree': 'd88dfec97349ec5abab6c08f9e3d3d49d032888c',
    'xpiContentsSha256': 'd8f22719bd814665b18e1182f10463319943290e4b76fdd53d8a8caf864079c9',
    'xpiSourceSha256': '378f0d7670dea1f36ce0ac1879690d513b96fdff08bf3e5bf976e1224326766e',
    'fixtureSha256': '994ba8925cbd3b64d8c1a32304b0c4acdea0319e3744a395edd473ee933cffff',
    'fixtureListingSha256': '16240946204e624f1ddc7eed2aaa6ef9be1f7bad0580e5caaf0e0520f89f3fd4',
'''),
    ),
    "installed_inbox_check.py": (
        ("FIREFOX_SCHEMA = 'installed-firefox-listing-v3'",
         r'''FIREFOX_SCHEMA = 'paired-today-installed-v1'
TODAY_FAILURE_AT = {
    'today-inbox': {'firefox-receipt-dismissed', 'third-window', 'fourth-window'},
    'today-inbox-return': {'waiting-item-reviewed'},
    'today-saved-shelves': {'fourth-window', 'newer-goal-empty'},
    'today-manual-shelf': {'newer-goal-empty'},
    'today-browser-shelf': {'newer-goal-empty'},
    'today-linked-evidence': {'newer-goal-empty'},
}'''),
        ('''    'firefox-prepare-focused', 'firefox-original-editor-opened', 'firefox-listing-returned',
''',
         ""),
        ("FIREFOX_FAILURES.update(FAILURES | set(FIREFOX_PREPARE_STAGES) | {",
         "FIREFOX_FAILURES.update(FAILURES | set(TODAY_FAILURE_AT) | {"),
        ("        result.update(browser=dict(firefox_assets), permissionReturn=None)",
         "        result.update(browser=dict(firefox_assets), permissionReturn=None, cleanupIncomplete=False)"),
        ("        track = data['permissionReturn']",
         r'''        if type(data['cleanupIncomplete']) is not bool or data['cleanupIncomplete'] and data['outcome'] != 'FAIL':
            return None
        if isinstance(data['reason'], str) and data['reason'] in TODAY_FAILURE_AT:
            if not steps or steps[-1] not in TODAY_FAILURE_AT[data['reason']]:
                return None
        track = data['permissionReturn']'''),
        ("        from installed_firefox_visit import prove_firefox",
         r'''        from today_journey import prove_firefox, STEPS, EXTRA_FAILURES
        require(FIREFOX_VISIT[4:-1] == STEPS and set(TODAY_FAILURE_AT) == EXTRA_FAILURES)'''),
    ),
    "installed_desktop_window.py": (
        ('''    if role in BUTTONS and result["name"] == "From your browser, 1 linked":
        result["native_button"] = node
''',
         ""),
        ("    if result[\"role\"] in VISIBLE_TEXT_ROLES or result[\"role\"] in DISCLOSURES or \"FOCUSED\" in result[\"states\"]:",
         r'''    label = result["name"] or result["text"].removeprefix("\ufffc")
    if (role in BUTTONS and label == "Browser inbox") or (
            role in DISCLOSURES + ("unknown",) and label in (
                "From your browser, 1 linked",
                "From your browser, No browser listings linked to this goal.",
                "Entered manually, No manually entered listings linked to this goal.")):
        result["native_button"] = node
    if result["role"] in VISIBLE_TEXT_ROLES or result["role"] in DISCLOSURES or "FOCUSED" in result["states"]:'''),
        ("                    \"From your browser, No browser listings linked to this goal.\"):",
         r'''                    "From your browser, No browser listings linked to this goal.",
                    "Entered manually, No manually entered listings linked to this goal."):'''),
    ),
    "run_installed_inbox.sh": (
        ('''umask 077
''',
         r'''umask 077
[[ $# == 6 && "$5" == firefox && "$6" == /* ]] || exit 2
'''),
        ('''    test "${GITHUB_REF:-}" = refs/heads/feature/recover-a-firefox-listing-in-the-chosen-goal
    test "${GITHUB_RUN_ATTEMPT:-}" = 1
    test "${GITHUB_SHA:-}" = "$revision"
    test "$(git -C "$driver" rev-parse HEAD)" = "$revision"
    test "$(git -C "$driver" rev-parse 'HEAD^{tree}')" = "$tree"
    harness_status=$(git -C "$driver" status --porcelain --untracked-files=all)
    test -z "$harness_status"''',
         r'''    test "${GITHUB_REF:-}" = refs/heads/feature/verify-a-listing-from-firefox-on-today
    test "${GITHUB_RUN_ATTEMPT:-}" = 1
    test "${GITHUB_WORKFLOW_SHA:-}" = "${GITHUB_SHA:?}"
    test "$revision" = 68b67a1b28b5b8fd290140325d3bf48920d6f43e
    test "$tree" = c9a5b61aca6f84efa80c7e3a01c5f7b5f0be98f5
    python3 -EB "${GITHUB_WORKSPACE:?}/comparison/tests/paired-today/paired_observer.py" \
        verify-stage "$6" "$driver" "$archive" "$package_receipt"'''),
        ("installed_firefox_popup.py installed_firefox_visit.py)",
         "installed_firefox_popup.py installed_firefox_visit.py today_journey.py)"),
    ),
}


def replace_one(source, before, after):
    need(before and source.count(before) == 1, "ambiguous-adaptation")
    return source.replace(before, after, 1)


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def read_file(path, maximum=1024 * 1024):
    need(path.resolve() == path, "source-path")
    original = regular(path, maximum)
    raw = path.read_bytes()
    need(len(raw) == original.st_size and path.lstat().st_ino == original.st_ino, "source-length")
    return raw


def adapt(name, raw):
    need(name in ORIGINAL and digest(raw) == ORIGINAL[name], "observer-source")
    if name in CHANGES:
        source = raw.decode("utf-8")
        for before, after in CHANGES[name]:
            source = replace_one(source, before, after)
        raw = source.encode("utf-8")
    need(digest(raw) == EXPECTED[name], "observer-output")
    return raw


def verify_stage(stage):
    need(stage.is_dir() and stage.resolve() == stage
         and {file.name for file in stage.iterdir()} == set(EXPECTED), "stage-files")
    for name, pin in EXPECTED.items():
        need(digest(read_file(stage / name)) == pin, "stage-member")


def stage_sources(source, stage):
    need(source.is_dir() and stage.parent.resolve(strict=True) == stage.parent
         and not os.path.lexists(stage), "staging")
    members = {name: adapt(name, read_file(source / name)) for name in ORIGINAL}
    members["today_journey.py"] = read_file(HERE / "today_journey.py")
    need(digest(members["today_journey.py"]) == JOURNEY, "journey")
    stage.mkdir(mode=0o700)
    for name, raw in members.items():
        file = stage / name
        with file.open("xb") as target:
            target.write(raw)
        file.chmod(0o400)
    verify_stage(stage)


def admit_event(env, event):
    revision = env.get("GITHUB_SHA", "")
    ref = "refs/heads/" + BRANCH
    need(SHA.fullmatch(revision) and revision not in (PRODUCT_REVISION, OBSERVER[0], EXTENSION[0])
         and env.get("GITHUB_EVENT_NAME") == "workflow_dispatch"
         and env.get("GITHUB_REPOSITORY") == REPOSITORY and env.get("GITHUB_REF") == ref
         and env.get("GITHUB_WORKFLOW_REF") == REPOSITORY + "/" + WORKFLOW + "@" + ref
         and env.get("GITHUB_WORKFLOW_SHA") == revision
         and env.get("GITHUB_RUN_ATTEMPT") == "1"
         and re.fullmatch(r"[1-9][0-9]{0,18}", env.get("GITHUB_RUN_ID", ""))
         and env.get("RUNNER_ENVIRONMENT") == "github-hosted"
         and isinstance(event, dict) and event.get("ref") in (BRANCH, ref)
         and isinstance(event.get("repository"), dict)
         and event["repository"].get("full_name") == REPOSITORY, "comparison-event")
    return revision


def sources():
    env = os.environ
    event = json.loads(read_file(Path(env["GITHUB_EVENT_PATH"]), 128 * 1024))
    revision = admit_event(env, event)
    root = Path(env["GITHUB_WORKSPACE"])
    comparison = root / "comparison"
    need(root.resolve() == root and HERE == comparison / "tests" / "paired-today"
         and comparison == Path.cwd(), "comparison-checkout")
    identity = checkout(comparison)
    need(identity[0] == revision and checkout(root / "product") == (PRODUCT_REVISION, PRODUCT_TREE)
         and checkout(root / "observer") == OBSERVER, "source-identity")
    return identity


def verify_package(output, archive, receipt, identity):
    package = output / "package"
    need(package.resolve() == package and archive.parent == package and receipt == package / "package.json"
         and {entry.name for entry in package.iterdir()} == {archive.name, "package.json", "comparison-package.json"}
         and archive.name.endswith("-linux-x86_64-" + PRODUCT_REVISION[:12] + ".tar.gz"), "package-paths")
    proof = json.loads(read_file(package / "comparison-package.json", 65536))
    raw = read_file(receipt, 65536)
    verified = json.loads(raw)
    pin = archive_identity(archive)
    need(proof == {
        "schema": "paired-today-comparison-package-v1", "outcome": "PASS",
        "productRevision": PRODUCT_REVISION, "productTree": PRODUCT_TREE,
        "comparisonRevision": identity[0], "comparisonTree": identity[1], "workflowRevision": identity[0],
        "packageSha256": digest(raw), "archive": pin,
    }, "comparison-package")
    need(verified["schema"] == "current-linux-package-v1" and verified["outcome"] == "PASS"
         and verified["phase"] == "complete" and verified["event"] == "workflow_dispatch"
         and verified["workflowRevision"] == identity[0] and verified["sourceRevision"] == PRODUCT_REVISION
         and verified["tree"] == PRODUCT_TREE and verified["archive"] == pin, "product-package")
    return proof


def qualify(action, arguments):
    identity = sources()
    if action == "admit":
        need(not arguments, "arguments")
        return {"outcome": "PASS", "comparisonRevision": identity[0], "comparisonTree": identity[1]}
    need(len(arguments) == 4 and action in ("stage", "verify-stage"), "arguments")
    output, stage, archive, receipt = map(Path, arguments)
    need(output.parent == Path(os.environ["RUNNER_TEMP"]) and output.resolve() == output
         and re.fullmatch(r"today-pair\.[a-zA-Z0-9]{10}", output.name)
         and stage == output / "driver", "comparison-paths")
    need(checkout(output / "addon") == EXTENSION, "extension-checkout")
    proof = verify_package(output, archive, receipt, identity)
    if action == "stage":
        source = Path(os.environ["GITHUB_WORKSPACE"]) / "observer" / "tests" / "desktop-distribution"
        stage_sources(source, stage)
    verify_stage(stage)
    need(sources() == identity, "final-checkouts")
    return {**proof, "schema": "paired-today-sources-v1", "observerRevision": OBSERVER[0],
            "observerTree": OBSERVER[1], "extensionRevision": EXTENSION[0], "extensionTree": EXTENSION[1],
            "run": os.environ["GITHUB_RUN_ID"],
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
