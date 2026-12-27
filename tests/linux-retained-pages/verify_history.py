"""Qualify the two retained-history owners in one disposable Linux library."""

import argparse
import contextlib
import hashlib
from itertools import islice
import json
import os
from pathlib import Path
import re
import selectors
import shutil
import signal
import stat
import subprocess
import sys
import time

import history_sources


PREFIX = "retained_search::history_domain::tests::"
TEST_NAMES = tuple(PREFIX + name for name in (
    "the_next_paid_read_reopens_the_original_page_with_or_without_a_repeat",
    "both_paid_retries_preserve_the_first_success_and_exact_provider_hold",
    "an_unpaid_or_substituted_worker_cannot_settle_the_original_history",
    "a_rate_limit_and_forget_keep_exact_accounting_in_both_orders",
    "only_the_positive_removal_fence_withdraws_an_unpolled_later_charge",
    "the_original_profile_and_inactive_journal_are_required_for_cold_access",
    "a_terminal_first_page_and_a_read_callback_cannot_advance_the_history",
))
SCHEMA = "retained-panta-history-v1"
LIMIT_SECONDS = 1_200
TOOLCHAIN_VERSION = b"1.96.0"
MAX_STDOUT = 8 * 1024 * 1024
MAX_STDERR = 2 * 1024 * 1024
DEV_SOURCE = frozenset({
    "src/budget.rs", "src/budget/protected.rs", "src/retained_search.rs",
    "src/retained_settlement.rs", "src/retained_next_read.rs", "src/retained_progression.rs",
    *history_sources.INJECTIONS.values(),
})
ADAPTER_SOURCE = frozenset("src/" + path for path in history_sources._ADAPTER_SHA256)


class Refusal(RuntimeError):
    """Only a fixed label may cross the command boundary."""

    def __init__(self, reason, diagnostic=None):
        super().__init__(reason)
        self.reason = reason
        self.diagnostic = diagnostic


def require(condition, reason):
    if not condition:
        raise Refusal(reason)


def _listing_rows(output, count):
    # Libtest's terse listing has no summary. Accept its ordinary exact
    # zero-benchmark footer as well without ignoring any other output.
    lines = output.strip(b"\n").splitlines()
    footer = f"{count} tests, 0 benchmarks".encode()
    if lines[-2:] == [b"", footer]:
        del lines[-2:]
    elif lines == [footer]:
        lines.clear()
    return lines


def check_inventory(listing, ignored):
    expected = sorted(name.encode() + b": test" for name in TEST_NAMES)
    require(sorted(_listing_rows(listing, len(TEST_NAMES))) == expected
            and not _listing_rows(ignored, 0), "inventory")


def check_test(output, name):
    lines = output.strip(b"\n").split(b"\n")
    good = (
        len(lines) == 4 and lines[:3] == [b"running 1 test", f"test {name} ... ok".encode(), b""]
        and re.fullmatch(
            rb"test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; [0-9]+ filtered out; "
            rb"finished in [0-9]+\.[0-9]+s", lines[3],
        ) is not None
    )
    require(good, "test")


def _messages(output):
    for line in output.splitlines():
        try:
            row = json.loads(line)
        except (ValueError, RecursionError):
            continue
        if isinstance(row, dict):
            yield row


def build_diagnostic(output, source):
    provider = source / history_sources.PROVIDER
    storage = source / history_sources.STORAGE
    allowed = {*(provider / member for member in DEV_SOURCE), *(storage / member for member in ADAPTER_SOURCE)}
    for row in _messages(output):
        message = row.get("message")
        if row.get("reason") != "compiler-message" or not isinstance(message, dict) or message.get("level") != "error":
            continue
        detail = message.get("code")
        code = detail.get("code") if isinstance(detail, dict) else None
        spans = message.get("spans")
        if not isinstance(code, str) or not re.fullmatch(r"E[0-9]{4}", code) or not isinstance(spans, list):
            continue
        for span in spans:
            if not isinstance(span, dict) or span.get("is_primary") is not True:
                continue
            name, number = span.get("file_name"), span.get("line_start")
            if not isinstance(name, str) or not 1 <= len(name) <= 1024 or type(number) is not int or not 1 <= number <= 100_000:
                continue
            path = provider / name
            if (path in allowed or storage / name in allowed
                    or source / name in allowed):
                return {"code": code, "file": path.name, "line": number}
    return None


def build_command(cargo, source, target):
    return [str(cargo), "test", "--lib", "--locked", "--offline", "--no-run", "--message-format=json",
            "--manifest-path", str(source / history_sources.PROVIDER / "Cargo.toml"), "--target-dir", str(target)]


def _evidence(value):
    sizes = {"revision": 40, "tree": 40, "inputSha256": 64, "derivativeSha256": 64}
    return isinstance(value, dict) and value.keys() == sizes.keys() and all(
        isinstance(value[key], str) and re.fullmatch(r"[a-f0-9]{" + str(length) + "}", value[key])
        for key, length in sizes.items()
    )


def closed_result(mode, phase, completed, cleanup, source=None, reason=None, test=None, diagnostic=None):
    passed = reason is None and (
        (mode == "prepare" and phase == "prepared" and completed == 0) or
        (mode == "verify" and phase == "complete" and completed == len(TEST_NAMES) and cleanup)
    ) and _evidence(source)
    result = {"schema": SCHEMA, "mode": mode, "outcome": "PASS" if passed else "INCOMPLETE",
              "phase": phase, "completed": completed, "cleanup": cleanup}
    if _evidence(source):
        result["source"] = source
    if not passed:
        result["reason"] = reason or "incomplete"
    if test in TEST_NAMES:
        result["test"] = test.removeprefix(PREFIX)
    if diagnostic is not None:
        result["diagnostic"] = diagnostic
    return result


def _stamp(info):
    return info.st_dev, info.st_ino


def _directory(path):
    info = path.lstat()
    require(path.is_absolute() and path.resolve(strict=True) == path and stat.S_ISDIR(info.st_mode)
            and info.st_uid == os.geteuid() and stat.S_IMODE(info.st_mode) == 0o700, "directory")
    return _stamp(info)


def _new(path):
    path.mkdir(mode=0o700)
    return _directory(path)


def _disjoint(one, other):
    return not one.is_relative_to(other) and not other.is_relative_to(one)


def _remove(path, expected):
    try:
        # Descriptor-relative cleanup refuses to follow a substituted top-level
        # directory; shutil's Linux implementation also guards its descendants.
        with contextlib.ExitStack() as stack:
            parent = os.open(path.parent, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
            stack.callback(os.close, parent)
            current = os.stat(path.name, dir_fd=parent, follow_symlinks=False)
            if not shutil.rmtree.avoids_symlink_attacks or not stat.S_ISDIR(current.st_mode) or _stamp(current) != expected:
                return False
            shutil.rmtree(path.name, dir_fd=parent)
            try:
                os.stat(path.name, dir_fd=parent, follow_symlinks=False)
            except FileNotFoundError:
                return True
    except OSError:
        pass
    return False


def _derivative_objects(root):
    digest = hashlib.sha256()
    paths = sorted(islice(root.rglob("*"), 4097))
    require(len(paths) <= 4096, "custody")
    for path in paths:
        name = path.relative_to(root).as_posix()
        info = path.lstat()
        require(name.isascii() and info.st_uid == os.geteuid()
                and (stat.S_ISDIR(info.st_mode) or stat.S_ISREG(info.st_mode) and info.st_nlink == 1)
                and not info.st_mode & 0o022, "custody")
        record = (info.st_dev, info.st_ino, info.st_mode, info.st_size, info.st_mtime_ns, info.st_ctime_ns)
        digest.update(name.encode("ascii") + b"\0" + repr(record).encode() + b"\n")
    return digest.hexdigest()


def _load_receipt(root):
    name = root / "prepared.json"
    with os.fdopen(os.open(name, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK), "rb") as stream:
        info = os.fstat(stream.fileno())
        require(stat.S_ISREG(info.st_mode) and info.st_uid == os.geteuid() and info.st_nlink == 1
                and stat.S_IMODE(info.st_mode) == 0o600 and 0 < info.st_size <= 1024, "receipt")
        data = stream.read(1025)
        after = os.fstat(stream.fileno())
    require(len(data) == info.st_size and _stamp(info) == _stamp(name.lstat())
            and info.st_mtime_ns == after.st_mtime_ns and info.st_ctime_ns == after.st_ctime_ns, "receipt")
    try:
        body = json.loads(data)
    except (ValueError, RecursionError):
        raise Refusal("receipt") from None
    require(isinstance(body, dict) and set(body) == {"root", "derivative", "objects", "source"} and
            isinstance(body.get("objects"), str) and re.fullmatch(r"[a-f0-9]{64}", body["objects"]) and
            _evidence(body.get("source")) and data == _receipt_bytes(body), "receipt")
    return body


def _receipt_bytes(body):
    return (json.dumps(body, separators=(",", ":"), sort_keys=True) + "\n").encode()


def _isolated():
    require(sys.platform == "linux" and os.geteuid() != 0 and os.getuid() == os.geteuid(), "isolation")
    status = Path("/proc/self/status").read_text().splitlines()
    caps = [row.split()[1] for row in status if row.startswith(("CapEff:", "CapPrm:"))]
    require(len(caps) == 2 and all(value == "0000000000000000" for value in caps), "isolation")
    interfaces = Path("/proc/net/dev").read_text().splitlines()[2:]
    require([row.partition(":")[0].strip() for row in interfaces] == ["lo"], "isolation")
    routes = Path("/proc/net/route").read_text().splitlines()[1:]
    require(all(row.split()[:1] == ["lo"] for row in routes), "isolation")


def _credentials_free_cache(path):
    _directory(path)
    allowed = {"registry", ".package-cache", ".package-cache-mutate", ".global-cache",
               ".global-cache-journal", ".global-cache-wal", ".global-cache-shm"}
    for leaf in path.iterdir():
        info = leaf.lstat()
        expected = stat.S_ISDIR if leaf.name == "registry" else stat.S_ISREG
        require(leaf.name in allowed and expected(info.st_mode) and info.st_uid == os.geteuid()
                and not info.st_mode & 0o022, "cargo-home")
    require((path / "registry").is_dir(), "cargo-home")


def _tool_environment(cargo, cache, source, home, temporary):
    rustc = cargo.with_name("rustc")
    for tool in (cargo, rustc):
        info = tool.lstat()
        require(tool.is_absolute() and tool.resolve(strict=True) == tool and stat.S_ISREG(info.st_mode)
                and not info.st_mode & 0o022 and os.access(tool, os.X_OK), "toolchain")
    require(cargo.name == "cargo" and cargo.parent.name == "bin", "toolchain")
    for base in (source, *source.parents):
        require(not any(os.path.lexists(base / ".cargo" / name) for name in ("config", "config.toml")), "cargo-config")
    return {
        "PATH": os.pathsep.join((str(cargo.parent), "/usr/bin", "/bin")),
        "HOME": str(home), "TMPDIR": str(temporary), "CARGO_HOME": str(cache), "RUSTC": str(rustc),
        "CARGO_NET_OFFLINE": "true", "CARGO_TERM_COLOR": "never", "LC_ALL": "C.UTF-8",
    }


def _group_alive(group):
    try:
        os.killpg(group, 0)
    except ProcessLookupError:
        return False
    return True


def _retire(process):
    deadline = time.monotonic() + 3
    if _group_alive(process.pid):
        try:
            os.killpg(process.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
    if process.poll() is None:
        try:
            process.wait(max(0, deadline - time.monotonic()))
        except subprocess.TimeoutExpired:
            return False
    while _group_alive(process.pid):
        if time.monotonic() >= deadline:
            return False
        time.sleep(0.02)
    return True


def _run(command, cwd, environment, deadline):
    require(time.monotonic() < deadline, "deadline")
    process = subprocess.Popen(
        command, cwd=cwd, env=environment, stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE, stderr=subprocess.PIPE, start_new_session=True,
    )
    try:
        with process.stdout, process.stderr, selectors.DefaultSelector() as selector:
            selector.register(process.stdout, selectors.EVENT_READ, True)
            selector.register(process.stderr, selectors.EVENT_READ, False)
            output, stderr_size = bytearray(), 0
            while selector.get_map():
                remaining = deadline - time.monotonic()
                require(remaining > 0, "deadline")
                for key, _ in selector.select(remaining):
                    data = os.read(key.fd, 65_536)
                    if not data:
                        selector.unregister(key.fileobj)
                    elif key.data:
                        output.extend(data)
                        require(len(output) <= MAX_STDOUT, "child-output")
                    else:
                        stderr_size += len(data)
                        require(stderr_size <= MAX_STDERR, "child-output")
            remaining = deadline - time.monotonic()
            require(remaining > 0, "deadline")
            code = process.wait(remaining)
            require(time.monotonic() < deadline, "deadline")
            require(not _group_alive(process.pid), "child-retirement")
            return code, bytes(output)
    except subprocess.TimeoutExpired:
        raise Refusal("deadline") from None
    finally:
        if not _retire(process):
            raise Refusal("child-retirement")


def _check_toolchain(cargo, cwd, environment, deadline):
    for tool in (cargo, cargo.with_name("rustc")):
        code, release = _run([str(tool), "--version"], cwd, environment, deadline)
        version = re.escape(TOOLCHAIN_VERSION)
        require(code == 0 and re.fullmatch(
            tool.name.encode() + rb" " + version + rb" \([a-f0-9]{7,40} [0-9]{4}-[0-9]{2}-[0-9]{2}\)\n",
            release,
        ) is not None, "toolchain")


def _binary(output, source, target):
    manifest = str(source / history_sources.PROVIDER / "Cargo.toml")
    paths = []
    for row in _messages(output):
        profile, kind = row.get("profile"), row.get("target")
        if (row.get("reason") == "compiler-artifact" and row.get("manifest_path") == manifest
                and isinstance(profile, dict) and profile.get("test") is True
                and isinstance(kind, dict) and kind.get("name") == "panta_source" and kind.get("kind") == ["lib"]):
            paths.append(row.get("executable"))
    require(len(paths) == 1 and isinstance(paths[0], str), "artifact")
    binary = Path(paths[0])
    info = binary.lstat()
    require(binary.parent == target / "debug" / "deps" and binary.resolve(strict=True) == binary
            and re.fullmatch(r"panta_source-[a-f0-9]{16}", binary.name)
            and stat.S_ISREG(info.st_mode) and info.st_uid == os.geteuid() and info.st_mode & 0o100
            and not info.st_mode & 0o022, "artifact")
    return binary, (info.st_dev, info.st_ino, info.st_mode, info.st_size, info.st_mtime_ns, info.st_ctime_ns)


def _same_binary(binary, expected):
    info = binary.lstat()
    return (info.st_dev, info.st_ino, info.st_mode, info.st_size, info.st_mtime_ns, info.st_ctime_ns) == expected


@contextlib.contextmanager
def _local_git():
    # Ignore ambient configuration for the read-only local source proofs.
    pinned = {"GIT_CONFIG_GLOBAL": "/dev/null", "GIT_CONFIG_NOSYSTEM": "1",
              "GIT_CONFIG_COUNT": "1", "GIT_CONFIG_KEY_0": "core.fsmonitor", "GIT_CONFIG_VALUE_0": "false"}
    prior = {key: value for key, value in os.environ.items() if key.startswith("GIT_")}
    for key in prior:
        del os.environ[key]
    os.environ.update(pinned)
    try:
        yield
    finally:
        for key in pinned:
            del os.environ[key]
        os.environ.update(prior)


def _paths(options):
    source, root = options.source, options.root
    require(all(path.is_absolute() for path in (source, root))
            and source.resolve(strict=True) == source and root.parent.resolve(strict=True) == root.parent
            and root != root.parent and _disjoint(source, root)
            and all(re.fullmatch(r"[a-f0-9]{40}", value) for value in (options.revision, options.tree)), "arguments")
    return source, root


def prepare(options):
    phase, stamp, evidence, cleanup = "setup", None, None, False
    try:
        source, root = _paths(options)
        require(sys.platform == "linux" and os.geteuid() != 0, "isolation")
        phase = "prepare"
        stamp = _new(root)
        with _local_git():
            evidence = history_sources.prepare(source, root / "source", options.revision, options.tree)
        require(_evidence(evidence) and _directory(root) == stamp, "sources")
        body = {"root": list(stamp), "derivative": list(_directory(root / "source")),
                "objects": _derivative_objects(root / "source"), "source": evidence}
        marker = os.open(root / "prepared.json", os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600)
        with os.fdopen(marker, "wb") as stream:
            stream.write(_receipt_bytes(body))
        require(_load_receipt(root) == body and _directory(root) == stamp, "receipt")
        return closed_result("prepare", "prepared", 0, False, evidence)
    except (Exception, KeyboardInterrupt) as error:
        if stamp is not None:
            cleanup = _remove(root, stamp)
        reason, _ = _failure(error)
        return closed_result("prepare", phase, 0, cleanup, evidence, reason)


def _failure(error):
    if isinstance(error, Refusal):
        return error.reason, error.diagnostic
    if isinstance(error, history_sources.SourceFailure):
        return "sources", None
    if isinstance(error, OSError):
        return "filesystem", None
    if isinstance(error, KeyboardInterrupt):
        return "interrupted", None
    return "internal", None


def verify(options):
    phase, stamp, evidence, cleanup = "setup", None, None, False
    completed, active, reason, diagnostic = 0, None, None, None
    deadline = time.monotonic() + LIMIT_SECONDS
    try:
        source, root = _paths(options)
        _isolated()
        actual = _directory(root)
        receipt = _load_receipt(root)
        require(receipt["root"] == list(actual), "receipt")
        stamp = actual
        derivative = root / "source"
        require(receipt["derivative"] == list(_directory(derivative))
                and {path.name for path in root.iterdir()} == {"source", "prepared.json"}, "retained-output")
        phase = "custody"
        require(_derivative_objects(derivative) == receipt["objects"], "custody")
        with _local_git():
            history_sources.verify(source, derivative, options.revision, options.tree, receipt["source"])
        evidence = receipt["source"]

        phase = "build"
        cache = options.cargo_home
        require(cache.is_absolute() and _disjoint(cache, root) and _disjoint(cache, source), "cargo-home")
        _credentials_free_cache(cache)
        target, home, temporary = (root / name for name in ("target", "home", "tmp"))
        runtime = {path: _new(path) for path in (target, home, temporary)}
        cwd = derivative / history_sources.PROVIDER
        environment = _tool_environment(options.cargo, cache, cwd, home, temporary)
        _check_toolchain(options.cargo, cwd, environment, deadline)
        code, output = _run(build_command(options.cargo, derivative, target), cwd, environment, deadline)
        if code != 0:
            raise Refusal("build", build_diagnostic(output, derivative))
        binary, binary_stamp = _binary(output, derivative, target)
        del output

        phase = "inventory"
        command = [str(binary), PREFIX, "--list", "--format", "terse", "--color", "never"]
        code, listing = _run(command, cwd, environment, deadline)
        require(code == 0 and _same_binary(binary, binary_stamp), "inventory")
        code, ignored = _run([*command, "--ignored"], cwd, environment, deadline)
        require(code == 0 and _same_binary(binary, binary_stamp), "inventory")
        check_inventory(listing, ignored)

        phase = "tests"
        for active in TEST_NAMES:
            require(_same_binary(binary, binary_stamp), "artifact")
            command = [str(binary), active, "--exact", "--test-threads", "1", "--color", "never"]
            code, output = _run(command, cwd, environment, deadline)
            require(code == 0 and _same_binary(binary, binary_stamp), "test")
            check_test(output, active)
            completed += 1
        active = None

        phase = "custody"
        require(_directory(root) == stamp and _directory(derivative) == tuple(receipt["derivative"])
                and {path.name for path in root.iterdir()} == {"source", "prepared.json", "target", "home", "tmp"}
                and all(_directory(path) == original for path, original in runtime.items())
                and not any(home.iterdir()) and not any(temporary.iterdir())
                and _load_receipt(root) == receipt and _derivative_objects(derivative) == receipt["objects"], "custody")
        with _local_git():
            history_sources.verify(source, derivative, options.revision, options.tree, evidence)
        require(time.monotonic() < deadline, "deadline")
    except (Exception, KeyboardInterrupt) as error:
        reason, diagnostic = _failure(error)
    if stamp is not None and reason != "child-retirement":
        cleanup = _remove(root, stamp)
    if reason is None:
        phase = "complete" if cleanup else "cleanup"
        reason = None if cleanup else "cleanup"
    return closed_result("verify", phase, completed, cleanup, evidence, reason, active, diagnostic)


class _Parser(argparse.ArgumentParser):
    def error(self, _message):
        raise Refusal("arguments")


def main(argv=None):
    raw = sys.argv[1:] if argv is None else argv
    mode = raw[0] if raw and raw[0] in ("prepare", "verify") else "verify"
    parser = _Parser(add_help=False)
    subcommands = parser.add_subparsers(dest="mode", required=True, parser_class=_Parser)
    for name in ("prepare", "verify"):
        command = subcommands.add_parser(name, add_help=False)
        command.add_argument("--source", type=Path, required=True)
        command.add_argument("--root", type=Path, required=True)
        command.add_argument("--revision", required=True)
        command.add_argument("--tree", required=True)
        if name == "verify":
            command.add_argument("--cargo", type=Path, required=True)
            command.add_argument("--cargo-home", type=Path, required=True)
    try:
        options = parser.parse_args(raw)
        output = prepare(options) if options.mode == "prepare" else verify(options)
    except (Exception, KeyboardInterrupt) as error:
        reason, _ = _failure(error)
        output = closed_result(mode, "setup", 0, False, reason=reason)
    print(json.dumps(output, separators=(",", ":"), sort_keys=True))
    return 0 if output["outcome"] == "PASS" else 1


if __name__ == "__main__":
    sys.exit(main())
