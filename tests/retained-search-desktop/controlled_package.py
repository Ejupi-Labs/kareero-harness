"""Identify the ordinary inputs and the distinct, never published local derivative."""

from dataclasses import dataclass
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import subprocess

from qualification_sources import BASE, changes, verify


class PackageFailure(RuntimeError):
    """No build or observation is admissible from these inputs."""


@dataclass(frozen=True)
class Source:
    revision: str
    tree: str


def require(condition):
    if not condition:
        raise PackageFailure("source")


def git(directory, *args, **identity):
    environment = {
        "PATH": os.defpath, "LC_ALL": "C", "GIT_CONFIG_NOSYSTEM": "1",
        "GIT_CONFIG_GLOBAL": os.devnull, "GIT_NO_REPLACE_OBJECTS": "1",
        "GIT_NO_LAZY_FETCH": "1", "GIT_ALLOW_PROTOCOL": "file",
        "GIT_TERMINAL_PROMPT": "0", **identity,
    }
    try:
        return subprocess.check_output(
            ["git", "-c", "core.fsmonitor=false", "-c", "core.hooksPath=/dev/null", *args],
            cwd=directory, env=environment, stdin=subprocess.DEVNULL, stderr=subprocess.DEVNULL, timeout=60)
    except (OSError, subprocess.SubprocessError):
        raise PackageFailure("revision") from None


def current(root, *, built=False):
    require(root.resolve(strict=True) == root and root.is_dir())
    require(git(root, "rev-parse", "--show-toplevel").decode().rstrip("\n") == str(root))
    options = [] if built else ["--ignored"]
    require(not git(root, "status", "--porcelain", "--untracked-files=all", *options))
    require(all(line.startswith(b"H ") for line in git(root, "ls-files", "-v", "-z").split(b"\0")[:-1]))
    revision, tree = git(root, "rev-parse", "HEAD", "HEAD^{tree}").decode().splitlines()
    require(all(re.fullmatch(r"[a-f0-9]{40}", value) for value in (revision, tree)))
    return Source(revision, tree)


def tracked(root: Path, paths):
    result = {}
    for path in paths:
        entry = git(root, "ls-tree", "HEAD", "--", path)
        require(re.fullmatch(rb"100644 blob [0-9a-f]{40}\t" + re.escape(path.encode()) + rb"\n", entry))
        original = root / path
        require(original.resolve(strict=True) == original and original.is_file())
        content = git(root, "show", "HEAD:" + path)
        require(original.read_bytes() == content)
        result[path] = content
    return result


def verify_copy(root, derivative, revision, proof, *, built=False):
    original = current(root)
    require(original.revision == revision and root != derivative)
    require(current(derivative, built=built) == proof and proof.tree != original.tree)
    require(git(derivative, "show", "-s", "--format=%P", "HEAD").decode().strip() == revision)
    require(not git(derivative, "remote"))
    names = git(derivative, "diff", "--no-renames", "--name-only", "-z", revision, "HEAD")
    paths = names.decode().split("\0")[:-1]
    require(len(paths) == len(set(paths)) and all(path and ".." not in Path(path).parts for path in paths))
    base = tracked(root, BASE)
    try:
        require(set(paths) == set(changes(base)))
        verify(base, tracked(derivative, paths))
    except ValueError:
        raise PackageFailure("delta") from None


def prepare(root: Path, derivative: Path, revision: str) -> Source:
    original = current(root)
    require(original.revision == revision and not os.path.lexists(derivative))
    require(derivative.resolve() == derivative and not derivative.is_relative_to(root))
    base = tracked(root, BASE)
    try:
        expected = changes(base)
    except ValueError:
        raise PackageFailure("base") from None
    git(root, "clone", "--quiet", "--local", "--no-hardlinks", "--no-checkout", "--", root, derivative)
    git(derivative, "checkout", "--quiet", "--detach", revision)
    git(derivative, "remote", "remove", "origin")
    require(current(derivative) == original)
    for path, content in expected.items():
        dest = derivative / path
        require(dest.resolve() == dest)
        dest.parent.mkdir(parents=True, exist_ok=True)
        if path in base:
            require(dest.read_bytes() == base[path])
            dest.write_bytes(content)
        else:
            with dest.open("xb") as stream:
                stream.write(content)
    git(derivative, "add", "--", *expected)
    timestamp = git(root, "show", "-s", "--format=%cI", "HEAD").decode().strip()
    git(derivative, "-c", "user.name=Kareero qualification", "-c", "user.email=qualification@example.invalid",
        "commit", "--quiet", "-s", "-m", "Observe a single synthetic retained search locally",
        GIT_AUTHOR_DATE=timestamp, GIT_COMMITTER_DATE=timestamp)
    proof = current(derivative)
    verify_copy(root, derivative, revision, proof)
    return proof


def image_pin(raw, proof):
    """Bind the image after the ordinary archive and canonical source checks."""
    source = json.loads(raw["SOURCE.json"])
    require(source["revision"] == proof.revision and source["tree"] == proof.tree
            and source["variant"] == "default" and source["counterSource"] is None and raw["kareero"])
    return sha256(raw["kareero"]).hexdigest()
