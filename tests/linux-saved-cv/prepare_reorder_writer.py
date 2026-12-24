"""Install only the Linux test probe into an exact, disposable source archive."""

import hashlib
import os
from pathlib import Path
import re
import stat
import subprocess
import sys


HISTORICAL = (
    "a94770b7ea8e0e1994f4d01eca7ed70844a256c6",
    "a3259ae9e5f50d68934a3ebd3f39544027ae86fc",
)
OBJECT = re.compile(r"[0-9a-f]{40}")
MATERIALS = Path("src-tauri/src/campaign_materials.rs")
ORDER = Path("src-tauri/src/campaign_materials/draft_order.rs")
ORDER_TESTS = ORDER.with_name("draft_order_tests.rs")
ACTOR = ORDER.with_name("reorder_actor.rs")

# Both writer versions must possess these exact boundaries. They come before
# the first schema inspection and before the first possible draft mutation.
SCHEMA_BEGIN = b"""    let tx = bound
        .db
        .transaction_with_behavior(if write {
            TransactionBehavior::Immediate
        } else {
            TransactionBehavior::Deferred
        })
        .map_err(|_| Error::StoreUnavailable)?;
"""
SCHEMA_PROBE = b"""    #[cfg(all(test, target_os = "linux"))]
    if write {
        draft_order::tests::reorder_actor::schema_begin();
    }
""" + SCHEMA_BEGIN.replace(
    b"        .map_err(|_| Error::StoreUnavailable)?;",
    b"""        .map_err(|error| {
            #[cfg(all(test, target_os = "linux"))]
            if write {
                draft_order::tests::reorder_actor::schema_error(&error);
            }
            let _ = error;
            Error::StoreUnavailable
        })?;""",
)
EDIT_BEGIN = b"""    let mut bound = store(root, true)?.ok_or(Error::StoreUnavailable)?;
    let tx = bound
        .db
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|_| Error::StoreUnavailable)?;
"""
EDIT_PROBE = EDIT_BEGIN + b"""    #[cfg(all(test, target_os = "linux"))]
    tests::reorder_actor::edit_held(&tx);
"""
TEST_MODULE = b"""
#[cfg(target_os = "linux")]
#[path = "reorder_actor.rs"]
pub(crate) mod reorder_actor;
"""


class Refusal(Exception):
    pass


def require(condition):
    if not condition:
        raise Refusal


def git(repository, *arguments):
    return subprocess.check_output(
        ["git", "-C", str(repository), *arguments], stderr=subprocess.DEVNULL,
    )


def tracked_blobs(repository, revision):
    records = git(repository, "ls-tree", "-r", "-z", "--full-tree", revision).split(b"\0")
    require(records.pop() == b"" and records)
    blobs = {}
    for entry in records:
        meta, name = entry.split(b"\t", 1)
        mode, kind, object_id = meta.decode("ascii").split(" ")
        require(mode in ("100644", "100755") and kind == "blob" and OBJECT.fullmatch(object_id))
        require(all(part not in (b"", b".", b"..", b".git") for part in name.split(b"/")))
        path = Path(os.fsdecode(name))
        require(path not in blobs)
        blobs[path] = (mode == "100755", object_id)
    return blobs


def require_blob(path, executable, object_id):
    info = path.lstat()
    require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1
            and bool(info.st_mode & stat.S_IXUSR) == executable)
    digest = hashlib.sha1(f"blob {info.st_size}\0".encode("ascii"), usedforsecurity=False)
    with path.open("rb") as stream:
        while block := stream.read(1024 * 1024):
            digest.update(block)
    require(digest.hexdigest() == object_id)


def verify_archive(source, blobs):
    directories = {parent for path in blobs for parent in path.parents}
    files_seen = set()
    for parent, children, files in os.walk(source, followlinks=False):
        relative = Path(parent).relative_to(source)
        require(relative in directories)
        for directory in children:
            child = Path(parent, directory)
            require(stat.S_ISDIR(child.lstat().st_mode) and relative / directory in directories)
        for name in files:
            filename = relative / name
            require(filename in blobs)
            require_blob(source / filename, *blobs[filename])
            files_seen.add(filename)
    require(files_seen == blobs.keys())


def insert_once(contents, anchor, probe):
    require(contents.count(anchor) == 1)
    return contents.replace(anchor, probe, 1)


def prepare(role, repository, source, revision, tree):
    require(role in ("historical", "current") and OBJECT.fullmatch(revision) and OBJECT.fullmatch(tree))
    require((revision, tree) == HISTORICAL if role == "historical" else revision != HISTORICAL[0])
    repository = repository.resolve(strict=True)
    require(source.is_absolute() and source.resolve(strict=True) == source
            and source.is_dir() and source != repository)
    require(git(repository, "rev-parse", "--verify", revision + "^{commit}") == (revision + "\n").encode())
    require(git(repository, "rev-parse", "--verify", revision + "^{tree}") == (tree + "\n").encode())
    verify_archive(source, tracked_blobs(repository, revision))

    # Prepare and verify all substitutions before touching the archive. A
    # failed preparation leaves the copy ineligible for any build.
    materials = (source / MATERIALS).read_bytes()
    order = (source / ORDER).read_bytes()
    tests = (source / ORDER_TESTS).read_bytes()
    require(tests.endswith(b"\n") and b"mod reorder_actor;" not in tests)
    actor = Path(__file__).with_name(ACTOR.name).read_bytes()
    require(actor and not (source / ACTOR).exists())
    replacements = {
        MATERIALS: insert_once(materials, SCHEMA_BEGIN, SCHEMA_PROBE),
        ORDER: insert_once(order, EDIT_BEGIN, EDIT_PROBE),
        ORDER_TESTS: tests + TEST_MODULE,
    }
    for path, contents in replacements.items():
        (source / path).write_bytes(contents)
    with (source / ACTOR).open("xb") as stream:
        stream.write(actor)


def main(arguments):
    try:
        require(len(arguments) == 5)
        role, repository, source, revision, tree = arguments
        prepare(role, Path(repository), Path(source), revision, tree)
    except (OSError, ValueError, Refusal, subprocess.CalledProcessError):
        print("REORDER SOURCE REFUSED", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
