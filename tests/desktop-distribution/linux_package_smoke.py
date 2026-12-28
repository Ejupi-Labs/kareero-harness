#!/usr/bin/env python3
"""Verify one current native Linux x86-64 default archive and fresh install."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shutil
import stat
import subprocess
import sys
import tempfile
import tomllib

from linux_installed import check, unpack

REPOSITORY = "https://github.com/Ejupi-Labs/kareero-harness"
INPUTS = (
    "LICENSE", "package.json", "package-lock.json", "src-tauri/Cargo.toml",
    "src-tauri/Cargo.lock", "src-tauri/tauri.conf.json",
    "src-tauri/crates/listing-inbox/Cargo.toml", "src-tauri/crates/provider-connections/Cargo.toml",
    "tools/distribution/package_unix.py", "tools/distribution/linux_install.py",
    "tools/distribution/linux-install.txt", "tools/pair_listing_browser.py", "src/assets/NOTICE.md",
    "src/assets/kareero-mark.png", "src/assets/vortex.png", "src/assets/vortex-static.png",
    "src-tauri/icons/icon.ico",
)
OVERLAY = "src-tauri/tauri.linux.conf.json"
NATIVE = {
    "kareero": "src-tauri/Cargo.toml", "kareero-cli": "src-tauri/Cargo.toml",
    "kareero-listing-host": "src-tauri/crates/listing-inbox/Cargo.toml",
    "kareero-connection-secret": "src-tauri/crates/provider-connections/Cargo.toml",
}
COPIED = {"LICENSE": "LICENSE", "linux_install.py": "tools/distribution/linux_install.py",
          "pair_listing_browser.py": "tools/pair_listing_browser.py", "kareero-mark.png": "src/assets/kareero-mark.png"}
EXECUTABLES = set(NATIVE) | {"linux_install.py", "pair_listing_browser.py"}
MEMBERS = EXECUTABLES | {"LICENSE", "SOURCE.json", "INSTALL.txt", "kareero-mark.png", "release.json"}
CONTROL_NAMES = ("wrong-revision", "stale-input", "wrong-variant", "wrong-machine",
                 "changed-instructions", "rehashed-wrong-license", "wrong-active-program", "positive-control")
CONTROL_COUNTS = ("testsRun", "skipped", "failures", "errors", "expectedFailures", "unexpectedSuccesses")
LICENSE_PIN = {"bytes": 34523, "sha256": "0d96a4ff68ad6d4b6f1f30f713b18d5184912ba8dd389f86aa7710db079abcb0"}


def identity(data):
    return {"bytes": len(data), "sha256": hashlib.sha256(data).hexdigest()}


def run(args, cwd=None, env=None):
    return subprocess.run(args, cwd=cwd, env=env, timeout=60, capture_output=True, check=True).stdout


def unique(pairs):
    result = {}
    for key, value in pairs:
        check(key not in result, "Duplicate metadata key.")
        result[key] = value
    return result


def read_json(raw):
    return json.loads(raw, object_pairs_hook=unique)


def git(product, *args):
    env = {key: value for key, value in os.environ.items() if not key.startswith("GIT_")}
    env.update(GIT_NO_REPLACE_OBJECTS="1", GIT_NO_LAZY_FETCH="1", GIT_CONFIG_NOSYSTEM="1",
               GIT_CONFIG_GLOBAL=os.devnull)
    return run(["git", "--no-replace-objects", "-c", "core.fsmonitor=false", "-c",
                "core.untrackedCache=false", "-C", product, *args], env=env)


def source_identity(product, revision):
    check(git(product, "rev-parse", "--show-toplevel").decode().strip() == str(product), "Wrong Git root.")
    check(git(product, "rev-parse", "HEAD").decode().strip() == revision, "Source revision differs.")
    check(not git(product, "status", "--porcelain", "--untracked-files=all"), "Source checkout is dirty.")
    check(all(row.startswith("H ") for row in git(product, "ls-files", "-v").decode().splitlines()),
          "Checkout has obscured tracked inputs.")
    tree = git(product, "rev-parse", revision + "^{tree}").decode().strip()
    check(re.fullmatch(r"[a-f0-9]{40}", tree), "Invalid Git tree.")
    paths = list(INPUTS)
    if git(product, "ls-tree", revision, "--", OVERLAY):
        paths.append(OVERLAY)
    check((OVERLAY in paths) == os.path.lexists(product / OVERLAY), "Linux overlay differs from source.")
    blobs = {}
    for path in paths:
        entry = git(product, "ls-tree", revision, "--", path).decode().strip()
        check(re.fullmatch(r"100(?:644|755) blob [a-f0-9]{40}\t" + re.escape(path), entry), "Not a regular Git input.")
        blob = git(product, "show", revision + ":" + path)
        file = product / path
        check(file.resolve() == file and file.is_file() and file.read_bytes() == blob and blob, "Source input differs from Git.")
        blobs[path] = blob
    check(identity(blobs["LICENSE"]) == LICENSE_PIN, "Root license differs.")
    return tree, blobs


def source_record(revision, tree, version, inputs, instructions):
    return {"schema": 1, "repository": REPOSITORY, "revision": revision, "tree": tree,
            "sourceUrl": REPOSITORY + "/tree/" + revision,
            "platform": {"os": "linux", "architecture": "x86_64", "version": version},
            "variant": "default", "counterSource": None,
            "license": {"spdx": "AGPL-3.0-only", "scope": "Kareero Harness first-party code",
                        "path": "LICENSE", **LICENSE_PIN},
            "inputs": {name: identity(data) for name, data in inputs.items()},
            "nativeMembers": NATIVE, "install": identity(instructions)}


def check_record(actual, expected):
    check(set(actual) == set(expected), "Wrong source record fields.")
    for name in expected:
        # Canonical serialization also distinguishes booleans from integers.
        check(json.dumps(actual[name], sort_keys=True) == json.dumps(expected[name], sort_keys=True),
              f"Source record {name} differs.")


def check_native(data, name):
    check(data[:6] == b"\x7fELF\x02\x01" and len(data) >= 20
          and int.from_bytes(data[18:20], "little") == 62, f"{name} ELF architecture differs.")


def verify_selection(revision, expected, previous, active, expected_active):
    check(revision == expected and previous is None, "Installed revision or previous selection differs.")
    check(active == expected_active, "Wrong active program.")


def checked_archive(archive, directory, revision, tree, blobs):
    check(unpack(archive, directory) == revision, "Archive revision differs.")
    raw = {name: (directory / name).read_bytes() for name in MEMBERS}
    manifest = read_json(raw["release.json"])
    check(set(manifest) == {"format", "revision", "version", "architecture", "files"} and type(manifest["format"]) is int
          and manifest["format"] == 3 and manifest["architecture"] == "x86_64", "Wrong archive format or machine.")
    base_version = read_json(blobs["src-tauri/tauri.conf.json"])["version"]
    version = read_json(blobs.get(OVERLAY, b"{}")).get("version", base_version)
    check(manifest["version"] == version, "Archive version differs from source.")
    check(set(manifest["files"]) == MEMBERS - {"release.json"}, "Wrong archive members.")
    for name in manifest["files"]:
        check(json.dumps(manifest["files"][name], sort_keys=True) == json.dumps(identity(raw[name]), sort_keys=True),
              "Archive member identity differs.")
    instructions = blobs["tools/distribution/linux-install.txt"][:-1] + b"\n\n" + blobs["src/assets/NOTICE.md"]
    check(raw["INSTALL.txt"] == instructions, "Archive instructions differ.")
    for name, path in COPIED.items():
        check(raw[name] == blobs[path], f"Archive metadata {name} differs.")
    check(len(raw["SOURCE.json"]) <= 16384, "Source record exceeds bound.")
    actual = read_json(raw["SOURCE.json"])
    expected = source_record(revision, tree, version, blobs, instructions)
    check_record(actual, expected)
    check(raw["SOURCE.json"] == (json.dumps(expected, indent=2, sort_keys=True) + "\n").encode(),
          "Source record is not canonical.")
    for name in NATIVE:
        check_native(raw[name], name)
    return raw, version


def installed_paths(home):
    return home / ".local/bin", home / ".local/share/kareero-programs", home / ".local/share/applications"


def inspect_install(status, home, revision, raw):
    bin_dir, root, apps = installed_paths(home)
    payload = root / "releases" / revision
    check(set(status) == {"revision", "previous", "desktop", "cli", "menu", "receiver"}, "Wrong installed status fields.")
    verify_selection(status["revision"], revision, status["previous"], status["desktop"], str(bin_dir / "kareero"))
    links = {"kareero": "kareero", "kareero-cli": "kareero-cli", "kareero-distribution": "linux_install.py",
             "kareero-connection-secret": "kareero-connection-secret"}
    check(status["cli"] == str(bin_dir / "kareero-cli") and status["receiver"] == str(payload / "kareero-listing-host")
          and status["menu"] == str(apps / "com.ejupilabs.kareero.desktop"), "Installed status paths differ.")
    current = root / "current"
    check(current.is_symlink() and re.fullmatch(r"activations/[a-f0-9]{32}", os.readlink(current)),
          "Wrong active selection.")
    check((current / "payload").is_symlink() and (current / "payload").resolve() == payload,
          "Wrong selected release.")
    selection = read_json((current / "selection.json").read_bytes())
    check(selection == {"active": {"revision": revision, "manifest": identity(raw["release.json"])["sha256"]},
                        "previous": None}, "Wrong active selection record.")
    menu = apps / "com.ejupilabs.kareero.desktop"
    check(menu.is_file() and not menu.is_symlink() and str(bin_dir / "kareero") in menu.read_text(),
          "Wrong installed desktop menu.")
    for name, member in links.items():
        link = bin_dir / name
        check(link.is_symlink() and os.readlink(link) == str(current / "payload" / member)
              and link.resolve() == payload / member, "Wrong active program.")
    check(payload.resolve() == payload and payload.is_dir() and set(p.name for p in payload.iterdir()) == MEMBERS,
          "Wrong installed payload directory or membership.")
    for name, data in raw.items():
        path = payload / name
        info = path.lstat()
        mode = 0o700 if name in EXECUTABLES else 0o600
        check(stat.S_ISREG(info.st_mode) and info.st_uid == os.getuid() and stat.S_IMODE(info.st_mode) == mode
              and path.read_bytes() == data, f"Installed member {name} differs.")
    return {name: {"member": member, **identity(raw[member])} for name, member in links.items()} | {
        "receiver": {"member": "kareero-listing-host", **identity(raw["kareero-listing-host"])}}


def fresh_install(directory, home, revision, raw, version):
    home.mkdir(mode=0o700)
    env = {"LANG": "C.UTF-8", "PYTHONDONTWRITEBYTECODE": "1"}
    for name in ("DATA", "CONFIG", "CACHE", "STATE", "RUNTIME"):
        path = home / (".local/share" if name == "DATA" else name.lower())
        path.mkdir(mode=0o700, parents=True)
        env[f"XDG_{name}_HOME" if name != "RUNTIME" else "XDG_RUNTIME_DIR"] = str(path)
    env.update(HOME=str(home), PATH=str(home / ".local/bin") + ":" + os.defpath + ":/usr/local/bin")
    check(os.getuid() == os.geteuid() != 0, "Expected ordinary user.")
    installed = read_json(run([directory / "linux_install.py", "install"], env=env))
    observed = inspect_install(installed, home, revision, raw)
    bin_dir, _, _ = installed_paths(home)
    manager = bin_dir / "kareero-distribution"
    check(read_json(run([manager, "status"], env=env)) == installed, "Installed status differs.")
    shutil.rmtree(directory)
    closed = read_json(run([manager, "status"], env=env))
    check(closed == installed and inspect_install(closed, home, revision, raw) == observed,
          "Installed identity changed after removing extraction.")
    cli = bin_dir / "kareero-cli"
    check(run([cli, "--version"], env=env).decode().strip() == f"kareero-cli {version}", "Installed CLI version differs.")
    help_text = run([cli, "--help"], env=env).decode()
    check(f"Kareero CLI {version}" in help_text and "Usage: kareero-cli" in help_text, "Installed CLI help differs.")
    for name in ("kareero", "kareero-cli"):
        reply = run([bin_dir / name, "--check-linux-package"], env=env).decode().strip()
        check(reply == revision + " default", f"Installed {name} package identity differs.")
    return {"active": observed, "previous": None, "statusAfterExtractionRemoval": "PASS",
            "desktopPackageIdentity": revision + " default", "cliPackageIdentity": revision + " default",
            "cliHelp": "PASS", "cliVersion": version,
            "metadata": {name: identity(raw[name]) for name in ("LICENSE", "SOURCE.json", "INSTALL.txt")}}


ORIGINAL_FILES_BRANCH = "check-my-saved-documents-in-the-installed-application"


def original_files_dispatch(product, revision, workflow, event_data):
    """Bind the one manual comparison to separate verifier and package sources."""
    repository = "Ejupi-Labs/kareero-harness"
    branch = ORIGINAL_FILES_BRANCH
    ref = "refs/heads/" + branch
    expected = {
        "GITHUB_EVENT_NAME": "workflow_dispatch", "GITHUB_RUN_ATTEMPT": "1",
        "GITHUB_REPOSITORY": repository, "GITHUB_REF": ref, "GITHUB_SHA": workflow,
        "GITHUB_WORKFLOW_REF": repository + "/.github/workflows/linux-desktop.yml@" + ref,
        "GITHUB_WORKFLOW_SHA": workflow, "RUNNER_ENVIRONMENT": "github-hosted",
        "RUNNER_OS": "Linux", "RUNNER_ARCH": "X64",
    }
    check(all(os.environ.get(key) == value for key, value in expected.items())
          and re.fullmatch(r"[a-f0-9]{40}", workflow) and workflow != revision
          and revision == "c2b54c9896f0c54acd1b73a31bb1d56d8251614b"
          and event_data.get("ref") in (branch, ref)
          and event_data.get("repository", {}).get("full_name") == repository, "Wrong original files dispatch.")
    workspace = Path(os.environ["GITHUB_WORKSPACE"])
    verifier = workspace / "verifier"
    check(workspace.is_absolute() and workspace.resolve() == workspace and product == workspace / "product"
          and product.resolve() == product and verifier.resolve() == verifier
          and Path(__file__).resolve() == verifier / "tests/desktop-distribution/linux_package_smoke.py"
          and git(verifier, "rev-parse", "HEAD").decode().strip() == workflow
          and not git(verifier, "status", "--porcelain", "--untracked-files=all"),
          "Wrong original files checkouts.")
    git(verifier, "merge-base", "--is-ancestor", revision, "HEAD")


def provenance(product, revision):
    check(re.fullmatch(r"[a-f0-9]{40}", revision), "Invalid admitted revision.")
    check(sys.platform == "linux" and platform.machine() == "x86_64", "Expected native Linux x86_64.")
    rust = run(["rustc", "-vV"]).decode()
    check("host: x86_64-unknown-linux-gnu" in rust.splitlines()
          and rust.splitlines()[0].startswith("rustc 1.96.0 "), "Expected pinned native Rust host.")
    check(run(["node", "--version"]).decode().strip() == "v24.18.1", "Unexpected Node version.")
    event = os.environ["GITHUB_EVENT_NAME"]
    event_data = read_json(Path(os.environ["GITHUB_EVENT_PATH"]).read_bytes())
    workflow = os.environ["GITHUB_SHA"]
    check(re.fullmatch(r"[a-f0-9]{40}", workflow), "Invalid workflow revision.")
    separate = event == "workflow_dispatch" and os.environ.get("GITHUB_REF") == "refs/heads/" + ORIGINAL_FILES_BRANCH
    if event == "pull_request":
        head = event_data["pull_request"]["head"]
        check(head["repo"]["full_name"] == os.environ["GITHUB_REPOSITORY"] and head["sha"] == revision,
              "Wrong admitted pull request source.")
    elif separate:
        original_files_dispatch(product, revision, workflow, event_data)
    else:
        check(event == "workflow_dispatch" and workflow == revision, "Wrong admitted dispatch source.")
    tree, blobs = source_identity(product, revision)
    if separate:
        check(tree == "da41d20e7e05a46dc55e1141277802600283e4c5", "Wrong original files source tree.")
    return event, workflow, tree, blobs


def validate_control_receipt(raw, returncode):
    """Retain only bounded known dispositions; absent observations cannot pass."""
    result = {"outcome": "FAIL" if returncode else "INCOMPLETE", "observed": {}, "counts": {}}
    try:
        if len(raw) > 4096:
            return result
        data = read_json(raw)
        if not isinstance(data, dict) or set(data) != {"schema", "observed", *CONTROL_COUNTS}:
            return result
        if data["schema"] != "current-linux-smoke-controls-v1" or not isinstance(data["observed"], dict):
            return result
        observed = data["observed"]
        result["observed"] = {name: "PASS" for name in CONTROL_NAMES if observed.get(name) == "PASS"}
        if not all(type(data[name]) is int and 0 <= data[name] <= 1000 for name in CONTROL_COUNTS):
            return result
        result["counts"] = {name: data[name] for name in CONTROL_COUNTS}
        if returncode or any(data[name] for name in ("failures", "errors", "unexpectedSuccesses")):
            result["outcome"] = "FAIL"
        elif (data["testsRun"] == 5 and not data["skipped"] and not data["expectedFailures"]
              and set(observed) == set(CONTROL_NAMES) and len(result["observed"]) == len(CONTROL_NAMES)):
            result["outcome"] = "PASS"
    except (ValueError, TypeError, RuntimeError):
        pass
    return result


def verify(args, receipt):
    product = args.product.resolve()
    event, workflow, tree, blobs = provenance(product, args.revision)
    receipt.update(event=event, workflowRevision=workflow, sourceRevision=args.revision, tree=tree)
    if args.archive is None:
        return None
    receipt["phase"] = "control-fixtures"
    controls = subprocess.run([sys.executable, "-B", str(Path(__file__).with_name("test_linux_package_smoke.py")), "--report"],
                              capture_output=True, timeout=60)
    observed = validate_control_receipt(controls.stdout, controls.returncode)
    receipt["negativeControls"] = observed["observed"]
    receipt["controlRun"] = observed["counts"]
    if observed["outcome"] != "PASS":
        receipt["outcome"] = observed["outcome"]
        return False

    receipt["phase"] = "archive"
    archive = args.archive.resolve()
    archive_pin = identity(archive.read_bytes())
    check(not archive.is_relative_to(product), "Archive belongs outside checkout.")
    receipt["archive"] = archive_pin
    sys.path.insert(0, str(product))
    from tools.distribution.package_unix import check_linux_desktop_dbus
    with tempfile.TemporaryDirectory(prefix="kareero-current-linux-") as tmp:
        root = Path(tmp)
        extracted = root / "extracted"
        raw, version = checked_archive(archive, extracted, args.revision, tree, blobs)
        check(archive.name == f"Kareero-{version}-linux-x86_64-{args.revision[:12]}.tar.gz",
              "Archive filename differs from current package identity.")
        for name in NATIVE:
            header = run(["readelf", "--file-header", extracted / name], env={"LC_ALL": "C", "PATH": os.defpath})
            check(b"Advanced Micro Devices X86-64" in header and b"ELF64" in header,
                  f"{name} readelf architecture differs.")
        check_linux_desktop_dbus(raw["kareero"])
        receipt["phase"] = "installation"
        cli_version = tomllib.loads(blobs["src-tauri/Cargo.toml"].decode())["package"]["version"]
        result = fresh_install(extracted, root / "home", args.revision, raw, cli_version)
    receipt["phase"] = "final-identity"
    check(identity(archive.read_bytes()) == archive_pin, "Archive changed during verification.")
    check(source_identity(product, args.revision) == (tree, blobs), "Source changed during verification.")
    receipt.update({"platform": "linux-x86_64", "variant": "default", "version": version,
                    "tools": {name: run([name, "--version"]).decode().splitlines()[0]
                              for name in ("node", "npm", "rustc", "cargo", "python3", "git", "readelf")},
                    "members": {name: {**identity(data), "archiveMode": "0755" if name in EXECUTABLES else "0644",
                                       "installedMode": "0700" if name in EXECUTABLES else "0600"}
                                for name, data in raw.items()},
                    "installation": result})
    receipt.update(outcome="PASS", phase="complete")
    return True


def run_verification(args, verifier=verify):
    receipt = {"schema": "current-linux-package-v1", "outcome": "INCOMPLETE", "phase": "provenance",
               "negativeControls": {},
               "omitted": ["ordinary-window", "paired-receiver-continuity", "profile-preservation",
                           "legacy-format", "upgrade", "rollback-recovery", "arm64-default",
                           "arm64-counter", "source-publication-and-release"]}
    try:
        completed = verifier(args, receipt)
        if completed is None:
            return 0, None
        return (0 if completed and receipt["outcome"] == "PASS" else 1), receipt
    except Exception:
        # Never publish exception text, stdout, stderr, local paths or tracebacks.
        receipt.update(outcome="FAIL", failureKind="REQUIRED_VERIFICATION_FAILED")
        return 1, receipt


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--product", required=True, type=Path)
    parser.add_argument("--revision", required=True)
    parser.add_argument("--archive", type=Path)
    code, receipt = run_verification(parser.parse_args())
    if receipt is not None:
        print(json.dumps(receipt, sort_keys=True))
    return code


if __name__ == "__main__":
    sys.exit(main())
