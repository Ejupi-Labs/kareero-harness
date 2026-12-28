#!/usr/bin/env python3
"""Verify a separately checked out product without treating the workflow as the package."""

from argparse import ArgumentParser
import json
import os
from pathlib import Path
import platform
import re
import subprocess
import sys
import tempfile
import tomllib


VERIFIER = Path(__file__).resolve().parents[2]
SUBJECT = VERIFIER.parent / 'subject'
HELPERS = VERIFIER.parent / 'helpers'
HELPER_REVISION = 'ebc6abb982c3e34eb7c17f156b3686e479df5f1a'
HELPER_TREE = '2fb58d9d3a032bd63a4011f6c8c5047104979784'
REPOSITORY = 'Ejupi-Labs/kareero-harness'
BRANCH = 'reopen-a-saved-browser-attempt-in-the-installed-application'
WORKFLOW = '.github/workflows/linux-desktop.yml'

sys.path.insert(0, str(VERIFIER / 'tests/installed-browser-receipt'))
from receipt_inputs import SOURCE, TREE
sys.path.insert(0, str(SUBJECT / 'tests/desktop-distribution'))
from linux_package_smoke import (
    EXECUTABLES, NATIVE, check, checked_archive, fresh_install, git, identity, read_json, run, run_verification,
    source_identity, validate_control_receipt,
)


def checkouts():
    commit = os.environ['GITHUB_SHA']
    ref = 'refs/heads/' + BRANCH
    check(re.fullmatch(r'[0-9a-f]{40}', commit) and commit not in (SOURCE, HELPER_REVISION),
          'Expected a separate workflow revision.')
    expected = {'GITHUB_REPOSITORY': REPOSITORY, 'GITHUB_EVENT_NAME': 'workflow_dispatch',
                'GITHUB_REF': ref, 'GITHUB_RUN_ATTEMPT': '1', 'RUNNER_ENVIRONMENT': 'github-hosted',
                'GITHUB_WORKFLOW_REF': REPOSITORY + '/' + WORKFLOW + '@' + ref, 'GITHUB_WORKFLOW_SHA': commit}
    check(all(os.environ.get(key) == value for key, value in expected.items()), 'Unexpected comparison workflow.')
    event = read_json(Path(os.environ['GITHUB_EVENT_PATH']).read_bytes())
    check(event['repository']['full_name'] == REPOSITORY and event['ref'] in (BRANCH, ref),
          'The dispatch does not match the application comparison.')
    check(VERIFIER.name == 'verifier' and VERIFIER.parent == Path(os.environ['GITHUB_WORKSPACE']).resolve(strict=True)
          and all(folder.resolve(strict=True) == folder for folder in (SUBJECT, HELPERS)),
          'Use three distinct clean checkouts.')
    for folder, revision in ((VERIFIER, commit), (HELPERS, HELPER_REVISION), (SUBJECT, SOURCE)):
        check(git(folder, 'rev-parse', '--show-toplevel').decode().strip() == str(folder)
              and git(folder, 'rev-parse', 'HEAD').decode().strip() == revision
              and not git(folder, 'status', '--porcelain', '--untracked-files=all'), 'Unexpected checkout.')
        check(all(row.startswith('H ') for row in git(folder, 'ls-files', '-v').decode().splitlines()),
              'Checkout has obscured tracked inputs.')
    workflow_tree = git(VERIFIER, 'rev-parse', 'HEAD^{tree}').decode().strip()
    check(re.fullmatch(r'[0-9a-f]{40}', workflow_tree) and workflow_tree not in (TREE, HELPER_TREE),
          'Expected a distinct workflow tree.')
    check(git(HELPERS, 'rev-parse', 'HEAD^{tree}').decode().strip() == HELPER_TREE, 'Unexpected helper checkout.')
    tree, blobs = source_identity(SUBJECT, SOURCE)
    check(tree == TREE, 'The package must come from the selected application.')
    return commit, workflow_tree, tree, blobs


def compare(args, receipt):
    product = SUBJECT
    admitted = checkouts()
    workflow, workflow_tree, tree, blobs = admitted
    check(sys.platform == 'linux' and platform.machine() == 'x86_64', 'Expected native Linux x86_64.')
    rust = run(['rustc', '-vV']).decode()
    check('host: x86_64-unknown-linux-gnu' in rust.splitlines() and rust.splitlines()[0].startswith('rustc 1.96.0 '),
          'Expected pinned native Rust host.')
    check(run(['node', '--version']).decode().strip() == 'v24.18.1', 'Unexpected Node version.')
    receipt.update(event='workflow_dispatch', workflowRevision=workflow, workflowTree=workflow_tree,
                   sourceRevision=SOURCE, tree=tree, helperRevision=HELPER_REVISION, helperTree=HELPER_TREE)
    if args.archive is None:
        return None

    # Apply the subject's ordinary archive, negative control and installation
    # checks after admitting both identities. Preserve the actual dispatch.
    receipt["phase"] = "control-fixtures"
    controls = subprocess.run([sys.executable, "-B", str(product / "tests/desktop-distribution/test_linux_package_smoke.py"), "--report"],
                              capture_output=True, timeout=60)
    observed = validate_control_receipt(controls.stdout, controls.returncode)
    receipt["negativeControls"] = observed["observed"]
    receipt["controlRun"] = observed["counts"]
    if observed["outcome"] != "PASS":
        receipt["outcome"] = observed["outcome"]
        return False

    receipt["phase"] = "archive"
    archive = args.archive.resolve(strict=True)
    archive_pin = identity(archive.read_bytes())
    check(not archive.is_relative_to(product), "Archive belongs outside checkout.")
    receipt["archive"] = archive_pin
    sys.path.insert(0, str(product))
    from tools.distribution.package_unix import check_linux_desktop_dbus
    with tempfile.TemporaryDirectory(prefix="kareero-current-linux-") as tmp:
        root = Path(tmp)
        extracted = root / "extracted"
        raw, version = checked_archive(archive, extracted, SOURCE, tree, blobs)
        check(archive.name == f"Kareero-{version}-linux-x86_64-{SOURCE[:12]}.tar.gz",
              "Archive filename differs from current package identity.")
        for name in NATIVE:
            header = run(["readelf", "--file-header", extracted / name], env={"LC_ALL": "C", "PATH": os.defpath})
            check(b"Advanced Micro Devices X86-64" in header and b"ELF64" in header,
                  f"{name} readelf architecture differs.")
        check_linux_desktop_dbus(raw["kareero"])
        receipt["phase"] = "installation"
        cli_version = tomllib.loads(blobs["src-tauri/Cargo.toml"].decode())["package"]["version"]
        result = fresh_install(extracted, root / "home", SOURCE, raw, cli_version)
    receipt["phase"] = "final-identity"
    check(identity(archive.read_bytes()) == archive_pin, "Archive changed during verification.")
    check(source_identity(product, SOURCE) == (tree, blobs), "Source changed during verification.")
    receipt.update({"platform": "linux-x86_64", "variant": "default", "version": version,
                    "tools": {name: run([name, "--version"]).decode().splitlines()[0]
                              for name in ("node", "npm", "rustc", "cargo", "python3", "git", "readelf")},
                    "members": {name: {**identity(data), "archiveMode": "0755" if name in EXECUTABLES else "0644",
                                       "installedMode": "0700" if name in EXECUTABLES else "0600"}
                                for name, data in raw.items()},
                    "installation": result})
    check(checkouts() == admitted, "The compared checkouts changed.")
    receipt.update(outcome="PASS", phase="complete")
    return True


if __name__ == '__main__':
    parser = ArgumentParser(description=__doc__)
    parser.add_argument('--archive', type=Path)
    code, receipt = run_verification(parser.parse_args(), compare)
    if receipt is not None:
        print(json.dumps(receipt, sort_keys=True))
    sys.exit(code)
