"""Stage only the original locked crates and the native comparison modules."""

import hashlib
import os
from pathlib import Path
import re
import stat
import subprocess


class SourceFailure(RuntimeError):
    """The committed inputs or isolated derivative could not be verified."""


PROVIDER = "src-tauri/crates/panta-source"
STORAGE = "src-tauri/crates/private-sqlite"
SQLITE = "src-tauri/vendor/libsqlite3-sys"
FIXTURES = "tests/linux-retained-pages"
CRATES = (PROVIDER, STORAGE, SQLITE)
INJECTIONS = {
    "history_owner.rs": "src/budget/history_owner.rs",
    "history_owner_tests.rs": "src/budget/history_owner_tests.rs",
    "history_domain.rs": "src/history_domain.rs",
    "history_scenarios.rs": "src/history_scenarios.rs",
}
_TYPES = (
    "PantaFollowupAttempt", "PantaFollowupCharge", "PantaFollowupForget", "PantaLateSettlement",
    "PantaLiveAttempt", "PantaLiveSettlement", "PantaReviewedDisposition", "PantaReviewedLink",
)
_FUNCTIONS = (
    "charge_panta_followup_fixture", "forget_panta_followups_fixture",
    "initialize_followup_panta_history_fixture", "read_followup_panta_history_fixture",
    "settle_panta_live_fixture", "settle_removed_panta_followup_fixture",
)
_PRIOR = b"initialize_prior_panta_history_fixture"
# The cfg edits below apply only to these exact reviewed adapter sources.
_ADAPTER_SHA256 = {
    "lib.rs": "989181a31ff7a7b062918479515fe21e33a66a4944dfbfd40df072423e29603e",
    "linux/prepared_pair.rs": "1fab63ade68904330f064bf13e65d3a83172177c87ac045882f411f8a090c1a2",
    "linux/prepared_pair/panta_history.rs": "7bd27e977ba60b224a6f1b02539a53927646406725bb98bdc40837d43688b1b5",
    "linux/prepared_pair/panta_history/followup.rs": "11a81d4ffd178993b803578f5c2fbd7c83f3d91e3e3b37eb8b8447f4a512cfe1",
    "linux/prepared_pair/panta_history/removal.rs": "5789596dfaf3c1feb0bcd6ab3f1c584af1b039c91032c79d0d7f5261389d28a3",
}


def _require(condition):
    if not condition:
        raise SourceFailure("history-sources")


def _git(root, *args):
    try:
        return subprocess.run(
            ["/usr/bin/git", "--no-optional-locks", "-C", str(root), *args],
            stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, check=True, timeout=30,
        ).stdout
    except (OSError, subprocess.SubprocessError):
        raise SourceFailure("history-sources-git") from None


def _checkout(root, revision, tree):
    _require(root.is_absolute() and root.resolve(strict=True) == root)
    _require(all(re.fullmatch(r"[0-9a-f]{40}", value) for value in (revision, tree)))
    _require(_git(root, "rev-parse", "--show-toplevel") == os.fsencode(root) + b"\n")
    _require(_git(root, "rev-parse", "HEAD", "HEAD^{tree}") == f"{revision}\n{tree}\n".encode())
    _require(not _git(root, "status", "--porcelain=v1", "--untracked-files=all", "-z"))


def _fingerprint(info):
    return info.st_dev, info.st_ino, info.st_mode, info.st_size, info.st_mtime_ns, info.st_ctime_ns


def _regular(root, name):
    path = root / name
    _require(path.resolve(strict=False) == path)
    try:
        fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
        with os.fdopen(fd, "rb") as stream:
            prior = os.fstat(stream.fileno())
            _require(stat.S_ISREG(prior.st_mode) and prior.st_nlink == 1
                     and prior.st_uid == os.geteuid() and prior.st_size <= 32 * 1024 * 1024)
            content = stream.read(prior.st_size + 1)
            _require(len(content) == prior.st_size and _fingerprint(prior) == _fingerprint(os.fstat(stream.fileno()))
                     == _fingerprint(path.lstat()) and path.resolve(strict=True) == path)
            return content
    except OSError:
        raise SourceFailure("history-sources-file") from None


def _original(root, name, oid):
    data = _regular(root, name)
    _require(hashlib.sha1(f"blob {len(data)}\0".encode() + data).hexdigest() == oid)
    return data


def _inventory(root, tree):
    fixtures = {f"{FIXTURES}/{name}" for name in INJECTIONS}
    raw = _git(root, "ls-tree", "-r", "-z", tree, "--", *CRATES, *sorted(fixtures))
    files = {}
    for entry in raw.rstrip(b"\0").split(b"\0"):
        header, _, path = entry.partition(b"\t")
        mode, kind, oid = header.split(b" ")
        name = os.fsdecode(path)
        _require(mode in (b"100644", b"100755") and kind == b"blob" and name not in files
                 and name.isascii() and all(part not in ("", ".", "..") for part in name.split("/")))
        _require(name in fixtures or any(name.startswith(crate + "/") for crate in CRATES))
        files[name] = _original(root, name, oid.decode("ascii"))
    for crate in CRATES:
        _require(f"{crate}/Cargo.toml" in files)
    _require(f"{PROVIDER}/Cargo.lock" in files and fixtures <= files.keys())
    return files


def _replace(data, before, after):
    _require(data.count(before) == 1)
    return data.replace(before, after)


def _expose(data, label):
    pattern = rb"(?m)^([ \t]*)pub\(crate\) (" + label + rb")"
    updated, count = re.subn(pattern, rb"\1pub \2", data)
    _require(count == 1)
    return updated


MARKER_FUNCTION = b"fn removal_marker(store: [u8; 32], first: &PantaFirstIdentity, operation: Uuid) -> [u8; 53] {"


def _expose_marker(data):
    _require(hashlib.sha256(data).hexdigest() == "abc3c5ec2b97db221d454ee68e1653d73fb85cc6b604c458eebaece6d37aba38")
    return _replace(data, MARKER_FUNCTION, b"pub(super) " + MARKER_FUNCTION)


def _expose_verified(data):
    _require(hashlib.sha256(data).hexdigest() == "985ec8c925d24e2c17aa71f8a0dd2b1137f04d8b7dfee942549a79f84d14a29e")
    return _replace(data, b"    pub(super) fn verified(",
                    b"    pub(in crate::retained_search) fn verified(")


def _expose_admission(data):
    _require(hashlib.sha256(data).hexdigest() == "b16fcf24d0a1891c4fee766822cf10f8922f33820bec3b4a9279d8bebb5fb9c1")
    return _replace(data, b"pub(super) use worker::{CompletedRead, IssuedRead};",
                    b"pub(super) use worker::{AdmittedRead, CompletedRead, IssuedRead};")


def _derivative(inputs):
    files = {path: data for path, data in inputs.items() if not path.startswith(FIXTURES + "/")}
    storage = f"{STORAGE}/src"
    for path, digest in _ADAPTER_SHA256.items():
        name = f"{storage}/{path}"
        _require(name in files and hashlib.sha256(files[name]).hexdigest() == digest)
    linux = f"{storage}/lib.rs"
    prepared = f"{storage}/linux/prepared_pair.rs"
    panta = f"{storage}/linux/prepared_pair/panta_history.rs"

    for path, module in ((linux, b"prepared_pair"), (prepared, b"panta_history")):
        old = b"#[cfg(test)]\n" + (b"    " if path == linux else b"") + b"pub(crate) use " + module + b"::{"
        new = (b"    " if path == linux else b"") + b"pub use " + module + b"::{"
        files[path] = _replace(files[path], old, new)
        files[path] = _replace(files[path], b", " + _PRIOR, b"")

    old_layout = b"#[cfg(test)]\npub(crate) fn " + _PRIOR
    _require(files[panta].count(old_layout) == 1 and files[panta].count(b"#[cfg(test)]") == 16)
    files[panta] = files[panta].replace(old_layout, b"\x00")
    files[panta] = files[panta].replace(b"#[cfg(test)]\n", b"")
    files[panta] = _replace(files[panta], b"\x00", old_layout)
    for module in (b"followup", b"removal"):
        files[panta] = _expose(files[panta], b"use " + module + b"::{")
    for item in _FUNCTIONS[-4:-2]:
        files[panta] = _expose(files[panta], b"fn " + item.encode() + b"<")

    for module, types, functions in (
        ("followup", (_TYPES[i] for i in (0, 1, 4, 5)), (_FUNCTIONS[i] for i in (0, 4))),
        ("removal", (_TYPES[i] for i in (2, 3, 6, 7)), (_FUNCTIONS[i] for i in (1, 5))),
    ):
        path = f"{panta.removesuffix('.rs')}/{module}.rs"
        for item in types:
            files[path] = _expose(files[path], rb"(?:struct|enum) " + item.encode() + rb"\b")
        for item in functions:
            files[path] = _expose(files[path], b"fn " + item.encode() + b"<")

    # Export only the named fourth-layout symbols at the dependency boundary.
    export = "#[cfg(target_os = \"linux\")]\npub use linux::{\n"
    export += "".join(f"    {item},\n" for item in (*_TYPES, *_FUNCTIONS)) + "};\n\n"
    test_module = b'#[cfg(all(test, target_os = "linux"))]\nmod tests;'
    files[linux] = _replace(files[linux], test_module, export.encode() + test_module)
    settlement = f"{PROVIDER}/src/retained_settlement.rs"
    files[settlement] = _expose_marker(files[settlement])
    worker = f"{PROVIDER}/src/retained_next_read.rs"
    progression = f"{PROVIDER}/src/retained_progression.rs"
    files[worker] = _expose_verified(files[worker])
    files[progression] = _expose_admission(files[progression])
    for name, destination in INJECTIONS.items():
        path = f"{PROVIDER}/{destination}"
        _require(path not in files)
        files[path] = inputs[f"{FIXTURES}/{name}"]
    for path, declaration in {
        "budget/protected.rs": '#[cfg(test)]\n#[path = "history_owner.rs"]\npub(crate) mod history_owner;',
        "budget.rs": '#[cfg(all(test, target_os = "linux"))]\npub(crate) use protected::history_owner;',
        "retained_search.rs": '#[cfg(all(test, target_os = "linux"))]\n#[path = "history_domain.rs"]\nmod history_domain;',
    }.items():
        name = f"{PROVIDER}/src/{path}"
        _require(declaration.encode() not in files[name] and files[name].endswith(b"\n"))
        files[name] += b"\n" + declaration.encode() + b"\n"
    return files


def _hash(files):
    digest = hashlib.sha256()
    for name, data in sorted(files.items()):
        digest.update(name.encode("ascii") + b"\0" + hashlib.sha256(data).digest())
    return digest.hexdigest()


def _verify_target(target, files):
    def expected_dirs():
        for name in files:
            yield from (path.as_posix() for path in Path(name).parents if path != Path("."))

    directories = set(expected_dirs())
    _require(target.is_absolute() and target.resolve(strict=True) == target)
    _require(stat.S_IMODE(target.stat().st_mode) == 0o700 and target.stat().st_uid == os.geteuid())
    seen = set()
    for path in target.rglob("*"):
        name = path.relative_to(target).as_posix()
        info = path.lstat()
        if stat.S_ISDIR(info.st_mode):
            _require(name in directories and info.st_uid == os.geteuid() and not info.st_mode & 0o022)
        else:
            _require(name in files and _regular(target, name) == files[name] and not info.st_mode & 0o022)
            seen.add(name)
    _require(seen == files.keys())


def _expected(source_root, revision, tree):
    _checkout(source_root, revision, tree)
    inputs = _inventory(source_root, tree)
    files = _derivative(inputs)
    return files, {"revision": revision, "tree": tree,
                   "inputSha256": _hash(inputs), "derivativeSha256": _hash(files)}


def prepare(source_root: Path, target: Path, revision: str, tree: str):
    """Return bounded hash evidence with the provider crate as the build cwd."""
    files, evidence = _expected(source_root, revision, tree)
    _require(target.is_absolute() and target.parent.resolve(strict=True) == target.parent
             and not target.is_relative_to(source_root))
    try:
        target.mkdir(mode=0o700)
    except OSError:
        raise SourceFailure("history-sources-target") from None
    for name, data in files.items():
        path = target / name
        path.parent.mkdir(mode=0o700, parents=True, exist_ok=True)
        with path.open("xb") as stream:
            stream.write(data)
    verify(source_root, target, revision, tree, evidence)
    return evidence


def verify(source_root: Path, target: Path, revision: str, tree: str, evidence):
    """Revalidate the committed input and the complete derivative after build."""
    files, current = _expected(source_root, revision, tree)
    _require(current == evidence)
    _verify_target(target, files)
    _checkout(source_root, revision, tree)
