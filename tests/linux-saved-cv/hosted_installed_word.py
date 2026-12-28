"""Bind a separate hosted library-test image for offline installed Word verification."""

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

from hosted_saved_page import canonical, compiler_identity, exact_hex, read_command, sha256
from select_artifact import arm64_image_digest, select_arm64_artifact


REPOSITORY = "Ejupi-Labs/kareero-harness"
REF = "refs/heads/feature/view-the-original-saved-word-pages"
WORKFLOW = ".github/workflows/check.yml"
JOB = "installed-word-verifier-arm64"
INPUT = "build_installed_word_verifier"
CONTROLLED_INPUT = "build_saved_page_verifier"
BUILD = "installed-word-verifier-build"
ARTIFACT = "installed-word-verifier-artifact"
EXECUTABLE = "kareero-installed-word-verifier"
MANIFEST = "manifest.json"
ROOT = Path(__file__).resolve().parents[2]

WORKSPACE = "applicant_enrollment_bootstrap::linux::anchor::workspace_birth::"
PUBLICATION = "campaign_materials::draft_order::tests::original_processes::"
SELECTORS = (
    WORKSPACE + "ordinary_tests::ordinary_publication_actor",
    PUBLICATION + "published_save_actor",
    WORKSPACE + "ordinary_inspection_actor::inspection_actor",
    WORKSPACE + "ordinary_inspection_actor::first_reservation_actor",
    PUBLICATION + "published_reservation_writer_actor",
)
EVENT_LIMIT = 1024 * 1024
RECORD_LIMIT = 8192


def require_selector(output, selector):
    if selector not in SELECTORS or output != f"{selector}: test\n\n1 test, 0 benchmarks\n":
        raise ValueError("wrong installed Word actor listing")


def private_regular(path):
    info = path.lstat()
    if not stat.S_ISREG(info.st_mode) or info.st_nlink != 1:
        raise ValueError("expected an independent regular file")
    return info


def attest(info):
    return (info.st_dev, info.st_ino, info.st_mode, info.st_uid, info.st_gid,
            info.st_nlink, info.st_size, info.st_mtime_ns, info.st_ctime_ns)


def bounded_bytes(path, limit):
    initial = private_regular(path)
    if initial.st_size > limit:
        raise ValueError("input exceeded its bound")
    identity = attest(initial)
    with open_pinned(path) as file:
        if attest(os.fstat(file.fileno())) != identity:
            raise ValueError("input changed while opening")
        value = file.read(limit + 1)
        if len(value) != initial.st_size or attest(os.fstat(file.fileno())) != identity:
            raise ValueError("input changed or exceeded its bound")
    if attest(private_regular(path)) != identity:
        raise ValueError("input name changed")
    return value


def open_pinned(path):
    return os.fdopen(os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_CLOEXEC), "rb")


def unique_object(pairs):
    result = dict(pairs)
    if len(result) != len(pairs):
        raise ValueError("duplicate event field")
    return result


def dispatch_inputs(environment):
    raw = bounded_bytes(Path(environment["GITHUB_EVENT_PATH"]), EVENT_LIMIT)
    event = json.loads(raw, object_pairs_hook=unique_object)
    inputs = event.get("inputs") if type(event) is dict else None
    if type(inputs) is not dict:
        raise ValueError("wrong installed Word dispatch inputs")
    requested = inputs.get(INPUT)
    old_profile = inputs.get(CONTROLLED_INPUT, False)
    if (set(inputs) - {INPUT, CONTROLLED_INPUT}
            or not (requested is True or requested == "true")
            or not (old_profile is False or old_profile == "false")
            or event.get("ref") not in (REF, REF.removeprefix("refs/heads/"))
            or type(event.get("repository")) is not dict
            or event["repository"].get("full_name") != REPOSITORY):
        raise ValueError("wrong installed Word dispatch inputs")
    return hashlib.sha256(raw).hexdigest()


def checkout_binding(environment):
    revision = environment.get("GITHUB_SHA", "")
    run_id = environment.get("GITHUB_RUN_ID", "")
    required = {
        "GITHUB_EVENT_NAME": "workflow_dispatch", "GITHUB_REPOSITORY": REPOSITORY,
        "GITHUB_REF": REF, "GITHUB_REF_TYPE": "branch", "GITHUB_RUN_ATTEMPT": "1",
        "GITHUB_WORKFLOW": "Checks", "GITHUB_WORKFLOW_SHA": revision, "GITHUB_JOB": JOB,
        "GITHUB_WORKFLOW_REF": f"{REPOSITORY}/{WORKFLOW}@{REF}", "RUNNER_ENVIRONMENT": "github-hosted",
        "RUNNER_OS": "Linux", "RUNNER_ARCH": "ARM64", "GITHUB_WORKSPACE": str(ROOT),
    }
    if (any(environment.get(key) != value for key, value in required.items())
            or not exact_hex(revision, 40) or not re.fullmatch(r"[1-9][0-9]{0,19}", run_id)
            or platform.machine() != "aarch64"):
        raise ValueError("unapproved installed Word build invocation")
    event_digest = dispatch_inputs(environment)
    if read_command(["git", "rev-parse", "--verify", "HEAD"]).strip() != revision:
        raise ValueError("wrong installed Word build revision")
    tree = read_command(["git", "rev-parse", "--verify", "HEAD^{tree}"]).strip()
    if (not exact_hex(tree, 40) or read_command(["git", "write-tree"]).strip() != tree
            or read_command(["git", "status", "--porcelain=v1", "--untracked-files=all"])):
        raise ValueError("installed Word index or working tree differs from the event")
    return {
        "commit": revision, "tree": tree, "runId": run_id, "runAttempt": 1,
        "eventSha256": event_digest, "workflowSha256": sha256(ROOT / WORKFLOW),
        "cargoLockSha256": sha256(ROOT / "src-tauri/Cargo.lock"),
        "packageLockSha256": sha256(ROOT / "package-lock.json"),
    }


def artifact_manifest(binding, compiler, length, digest):
    if type(length) is not int or length < 64 or not exact_hex(digest, 64):
        raise ValueError("invalid installed Word executable identity")
    return {
        **binding,
        "schema": "kareero-installed-word-verifier-v1", "job": JOB,
        "artifactName": f"{JOB}-{binding['commit']}-{binding['runId']}-{binding['runAttempt']}",
        "architecture": "aarch64", "elfMachine": 183, "compiler": compiler,
        "selectors": list(SELECTORS),
        "executable": {"name": EXECUTABLE, "bytes": length, "sha256": digest},
    }


def artifact_inventory(directory):
    if directory.is_symlink() or not directory.is_dir() or {item.name for item in directory.iterdir()} != {
        EXECUTABLE, MANIFEST,
    }:
        raise ValueError("wrong installed Word artifact inventory")
    for path in directory.iterdir():
        private_regular(path)


def list_actors(binary, work, length, expected):
    # The executable descriptor used for each listing is the verified original.
    starting_file = private_regular(binary)
    initial = attest(starting_file)
    if (starting_file.st_size != length or arm64_image_digest(binary) != expected
            or attest(private_regular(binary)) != initial):
        raise ValueError("wrong installed Word executable")
    with open_pinned(binary) as image:
        descriptor = image.fileno()

        def verify():
            if attest(private_regular(binary)) != initial or attest(os.fstat(descriptor)) != initial:
                raise ValueError("installed Word executable changed")
            image.seek(0)
            if (hashlib.file_digest(image, "sha256").hexdigest() != expected
                    or attest(os.fstat(descriptor)) != initial or attest(private_regular(binary)) != initial):
                raise ValueError("installed Word executable bytes changed")

        for selector in SELECTORS:
            verify()
            try:
                reply = subprocess.run(
                    [str(binary), "--list", "--ignored", "--exact", selector],
                    executable=f"/proc/self/fd/{descriptor}", pass_fds=(descriptor,),
                    cwd=ROOT, env={"PATH": "/usr/bin:/bin", "LC_ALL": "C", "HOME": str(work)},
                    stdin=subprocess.DEVNULL, capture_output=True, check=True, timeout=30,
                )
            finally:
                verify()
            if reply.stderr:
                raise ValueError("unexpected installed Word actor listing output")
            require_selector(reply.stdout.decode("ascii"), selector)


def stage_or_verify(operation, work, destination, binding):
    if operation not in ("stage", "verify") or work.is_symlink() or not work.is_dir():
        raise ValueError("wrong installed Word build operation")
    if bounded_bytes(work / "source.json", RECORD_LIMIT) != canonical(binding):
        raise ValueError("installed Word source changed during build")
    for leaf in ("metadata.json", "cargo.jsonl"):
        private_regular(work / leaf)
    with (work / "metadata.json").open(encoding="utf-8") as metadata, (
        work / "cargo.jsonl"
    ).open(encoding="utf-8") as records:
        source, digest = select_arm64_artifact(
            json.load(metadata), records, ROOT / "src-tauri/Cargo.toml", work / "target",
        )
    compiler = compiler_identity(read_command(["rustc", "--version", "--verbose"]))
    length = private_regular(source).st_size
    manifest = canonical(artifact_manifest(binding, compiler, length, digest))
    binary = destination / EXECUTABLE
    if operation == "stage":
        destination.mkdir(mode=0o700)
        with open_pinned(source) as original, binary.open("xb") as file:
            shutil.copyfileobj(original, file, length=1024 * 1024)
        binary.chmod(0o500)
        list_actors(binary, work, length, digest)
        with (destination / MANIFEST).open("xb") as file:
            file.write(manifest)
    artifact_inventory(destination)
    image = private_regular(binary)
    if (image.st_size != length or arm64_image_digest(binary) != digest
            or attest(private_regular(binary)) != attest(image)
            or bounded_bytes(destination / MANIFEST, RECORD_LIMIT) != manifest):
        raise ValueError("wrong installed Word artifact binding")
    return digest, hashlib.sha256(manifest).hexdigest()


def main():
    if len(sys.argv) != 2 or sys.argv[1] not in ("preflight", "stage", "verify"):
        return 2
    try:
        temporary = Path(os.environ["RUNNER_TEMP"]).resolve(strict=True)
        binding = checkout_binding(os.environ)
        work = temporary / BUILD
        destination = temporary / ARTIFACT
        operation = sys.argv[1]
        if operation == "preflight":
            if destination.exists() or destination.is_symlink():
                raise ValueError("installed Word artifact staging must be fresh")
            work.mkdir(mode=0o700)
            with (work / "source.json").open("xb") as file:
                file.write(canonical(binding))
        else:
            executable, manifest = stage_or_verify(operation, work, destination, binding)
            if checkout_binding(os.environ) != binding:
                raise ValueError("installed Word source changed during staging")
            if operation == "verify":
                print(f"test executable sha256 {executable}")
                print(f"manifest sha256 {manifest}")
    except (ValueError, KeyError, TypeError, OSError, subprocess.SubprocessError):
        print("Installed Word test build binding could not be verified.", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
