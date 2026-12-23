#!/usr/bin/env python3
"""Verify the selected desktop and CLI without creating the first workspace."""

import json
import os
from pathlib import Path
import pwd
import re
import socket
import stat
import subprocess
import sys
import tempfile

import cv_workspace_archive as archive_reader
from linux_package_smoke import (MEMBERS, check, identity, inspect_install, installed_paths,
                                 read_json, unpack)


SCHEMA = "installed-linux-cv-workspace-v1"
INITIAL = (".local", ".local/share", "config", "cache", "state", "runtime")
OBSERVATIONS = ("empty-account", "verified-archive", "selected-installation",
                "extraction-removed", "desktop-identity", "cli-identity", "still-empty")
PHASES = ("account", "archive", "install", "selection", "diagnostics", "final-identity")
MAX_OUTPUT = 16384


def check_receipt(data, revision, tree, pin):
    def valid(item):
        return (isinstance(item, dict) and set(item) == {"bytes", "sha256"} and type(item["bytes"]) is int
                and 0 < item["bytes"] <= 640 * 1024 * 1024 and isinstance(item["sha256"], str)
                and re.fullmatch(r"[a-f0-9]{64}", item["sha256"]))

    check(isinstance(data, dict) and set(data) == {"schema", "outcome", "sourceRevision", "tree", "variant",
          "archive", "ordinary", "members", "crossChecks"}, "Unexpected package report.")
    check(data["schema"] == archive_reader.SCHEMA and data["outcome"] == "PASS"
          and data["sourceRevision"] == revision and data["tree"] == tree
          and data["variant"] == archive_reader.VARIANT and data["crossChecks"] == list(archive_reader.CROSS_CHECKS)
          and valid(data["archive"]) and valid(data["ordinary"]) and data["archive"] == pin
          and data["ordinary"]["sha256"] != pin["sha256"], "Mismatched package identity.")
    check(isinstance(data["members"], dict) and set(data["members"]) == MEMBERS
          and all(valid(item) for item in data["members"].values()), "Incomplete package members.")


def private_tree(home, expected):
    """Record every name without following links. Reject new files even in cache and config."""
    seen = {}

    def visit(directory):
        for path in directory.iterdir():
            key = str(path.relative_to(home))
            check(key in expected, "Unexpected account content.")
            info = path.lstat()
            directory_mode = stat.S_ISDIR(info.st_mode)
            link = stat.S_ISLNK(info.st_mode)
            check(info.st_uid == os.geteuid(), "Wrong account owner.")
            if directory_mode:
                check(stat.S_IMODE(info.st_mode) == 0o700, "Unexpected directory permissions.")
            elif not link:
                check(stat.S_ISREG(info.st_mode) and info.st_nlink == 1
                      and stat.S_IMODE(info.st_mode) in (0o600, 0o700), "Not a private file.")
            check(key not in INITIAL or directory_mode, "Changed initial directory.")
            seen[key] = (info.st_dev, info.st_ino, info.st_mode, info.st_size, info.st_mtime_ns,
                         info.st_ctime_ns, os.readlink(path) if link else None)
            if directory_mode:
                visit(path)
    visit(home)
    check(set(seen) == expected, "Missing account content.")
    return seen


def installation_names(home, revision):
    bin_dir, root, apps = installed_paths(home)
    current = root / "current"
    generation = os.readlink(current)
    check(re.fullmatch(r"activations/[a-f0-9]{32}", generation), "Unknown selection.")
    paths = [root, root / ".installation", root / "activations", root / "releases",
             root / "releases" / revision, current, root / generation,
             root / generation / "selection.json", root / generation / "payload",
             bin_dir, apps, apps / "com.ejupilabs.kareero.desktop"]
    paths.extend(root / "releases" / revision / key for key in MEMBERS)
    paths.extend(bin_dir / name for name in ("kareero", "kareero-cli", "kareero-distribution",
                                             "kareero-connection-secret"))
    return set(INITIAL) | {str(path.relative_to(home)) for path in paths}


def account_home():
    user = pwd.getpwuid(os.geteuid())
    home = Path(user.pw_dir)
    check(os.getuid() == os.geteuid() != 0 and os.getgid() == os.getegid() == user.pw_gid
          and user.pw_name == "kareero-cv-check" and user.pw_shell == "/usr/sbin/nologin"
          and home == Path(os.environ["HOME"]) == Path.cwd() and home.resolve() == home
          and re.fullmatch(r"/var/lib/kareero-cv\.[a-zA-Z0-9]{10}/home", str(home))
          and socket.if_nameindex() == [(1, "lo")], "Wrong verification account.")
    for parent in home.parents:
        info = parent.lstat()
        check(info.st_uid == 0 and stat.S_ISDIR(info.st_mode) and not info.st_mode & 0o022, "Unexpected parent.")
    check(home.stat().st_uid == os.geteuid() and stat.S_IMODE(home.stat().st_mode) == 0o700, "Wrong home.")
    for name in ("DATA", "CONFIG", "CACHE", "STATE", "RUNTIME"):
        key = "XDG_RUNTIME_DIR" if name == "RUNTIME" else f"XDG_{name}_HOME"
        check(Path(os.environ[key]) == home / (".local/share" if name == "DATA" else name.lower()),
              "Unexpected home directory.")
    return home


def service_path(group):
    match = re.fullmatch(r"0::(/system\.slice/kareero-cv-[a-zA-Z0-9]{10}\.service)\n", group)
    check(match, "Unknown verification service.")
    return Path("/sys/fs/cgroup") / match[1].lstrip("/")


def check_service(group, members, pid):
    service_path(group)
    check(members.splitlines() == [str(pid)], "A background process remains.")


def only_verifier():
    group = Path("/proc/self/cgroup").read_text()
    members = (service_path(group) / "cgroup.procs").read_text()
    check_service(group, members, os.getpid())
    check(Path("/proc/self/cgroup").read_text() == group, "Verification service changed.")


def command(args):
    # Only the verified installer, status and passive diagnostics run here.
    result = subprocess.run(args, stdin=subprocess.DEVNULL, capture_output=True, timeout=30)
    check(result.returncode == 0 and result.stderr == b"" and len(result.stdout) <= MAX_OUTPUT,
          "Unexpected command result.")
    only_verifier()
    return result.stdout


def diagnose(home, revision, verify_current):
    expected = f"{revision} {archive_reader.VARIANT}\n".encode()
    verify_current()
    for name in ("kareero", "kareero-cli"):
        check(command([home / ".local/bin" / name, "--check-linux-package"]) == expected,
              "Wrong active program identity.")
        verify_current()


def inspect(home, revision, data, status, raw):
    bin_dir, _, _ = installed_paths(home)
    selected = read_json(command([bin_dir / "kareero-distribution", "status"]))
    check(selected == status, "Selection changed after extraction removal.")
    inspect_install(selected, home, revision, raw)
    check(private_tree(home, installation_names(home, revision)) == data, "Installation changed.")


def run(archive, receipt, revision, tree, pin, progress):
    home = account_home()
    only_verifier()
    private_tree(home, set(INITIAL))
    progress["phase"] = "archive"
    for path in (archive, receipt):
        info = path.lstat()
        check(path.parent == home.parent and info.st_uid == 0 and stat.S_ISREG(info.st_mode)
              and info.st_nlink == 1 and stat.S_IMODE(info.st_mode) == 0o440, "Untrusted transfer.")
    check(receipt.stat().st_size <= MAX_OUTPUT, "Oversized report.")
    report = read_json(receipt.read_bytes())
    measured = archive_reader.archive_identity(archive)
    check(measured["sha256"] == pin, "Wrong archive transfer.")
    check_receipt(report, revision, tree, measured)
    with tempfile.TemporaryDirectory(dir=home) as tmp:
        extracted = Path(tmp) / "extracted"
        check(unpack(archive, extracted) == revision, "Wrong source revision.")
        raw = {key: (extracted / key).read_bytes() for key in MEMBERS}
        check({name: identity(data) for name, data in raw.items()} == report["members"],
              "Wrong extracted files.")
        source = read_json(raw["SOURCE.json"])
        check(source["tree"] == tree and source["variant"] == archive_reader.VARIANT, "Wrong source record.")
        progress["phase"] = "install"
        status = read_json(command([extracted / "linux_install.py", "install"]))
        inspect_install(status, home, revision, raw)
    progress["phase"] = "selection"
    check(not os.path.lexists(tmp), "Extraction is still present.")
    selected = private_tree(home, installation_names(home, revision))
    progress["phase"] = "diagnostics"
    diagnose(home, revision, lambda: inspect(home, revision, selected, status, raw))
    progress["phase"] = "final-identity"
    check(archive_reader.archive_identity(archive) == measured, "Changed archive.")
    only_verifier()
    return {"schema": SCHEMA, "outcome": "PASS", "sourceRevision": revision, "tree": tree,
            "archiveSha256": pin, "observations": list(OBSERVATIONS)}


def summarize(path, code, revision, tree, pin):
    refused = {"schema": SCHEMA, "outcome": "INCOMPLETE", "phase": "cleanup" if code == 97 else "account"}
    try:
        if path.stat().st_size > MAX_OUTPUT:
            return refused
        item = read_json(path.read_bytes())
        expected = {"schema": SCHEMA, "outcome": "PASS", "sourceRevision": revision, "tree": tree,
                    "archiveSha256": pin, "observations": list(OBSERVATIONS)}
        if code == 0 and item == expected:
            expected["observations"].append("account-retired")
            return expected
        if code != 97 and isinstance(item, dict) and item.get("phase") in PHASES:
            refused["phase"] = item["phase"]
    except (OSError, ValueError, RuntimeError, TypeError):
        pass
    return refused


def main():
    progress = {"phase": "account"}
    try:
        action, file, other, revision, tree, digest = sys.argv[1:]
        check(all(re.fullmatch(r"[a-f0-9]{40}", value) for value in (revision, tree))
              and re.fullmatch(r"[a-f0-9]{64}", digest), "Wrong pins.")
        if action == "run":
            item = run(Path(file), Path(other), revision, tree, digest, progress)
        elif action == "summarize":
            item = summarize(Path(file), int(other), revision, tree, digest)
        else:
            raise ValueError()
    except Exception:
        item = {"schema": SCHEMA, "outcome": "INCOMPLETE", **progress}
    print(json.dumps(item, sort_keys=True))
    return 0 if item["outcome"] == "PASS" else 1


if __name__ == "__main__":
    sys.exit(main())
