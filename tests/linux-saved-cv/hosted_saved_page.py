"""Stage the exact hosted ARM64 test executable for independent offline admission."""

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

from select_artifact import arm64_image_digest, select_arm64_artifact


REPOSITORY = "Ejupi-Labs/kareero-harness"
REF = "refs/heads/feature/verify-original-saved-cv"
WORKFLOW = ".github/workflows/check.yml"
SELECTOR = (
    "campaign_materials::draft_order::tests::section_restore::section_files::saved_binding_tests::"
    "controlled_page_evidence::saved_cv_writer_and_poppler_publish_exact_pages_and_recover_them_from_history"
)
EXECUTABLE = "kareero-saved-page-verifier"
MANIFEST = "manifest.json"
ROOT = Path(__file__).resolve().parents[2]


def require_selector(output):
    if output != f"{SELECTOR}: test\n\n1 test, 0 benchmarks\n":
        raise ValueError("wrong ignored library test inventory")


def read_command(argv, *, env=None):
    return subprocess.run(argv, cwd=ROOT, env=env, check=True, stdout=subprocess.PIPE,
                          stderr=subprocess.PIPE, text=True, timeout=30).stdout


def sha256(path):
    with path.open("rb") as source:
        return hashlib.file_digest(source, "sha256").hexdigest()


def exact_hex(value, size):
    return re.fullmatch(rf"[a-f0-9]{{{size}}}", value) is not None


def canonical(value):
    return (json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=True) + "\n").encode("ascii")


def checkout_binding(environment):
    revision = environment.get("GITHUB_SHA", "")
    run_id = environment.get("GITHUB_RUN_ID", "")
    required = {
        "GITHUB_EVENT_NAME": "workflow_dispatch", "GITHUB_REPOSITORY": REPOSITORY, "GITHUB_REF": REF,
        "GITHUB_RUN_ATTEMPT": "1", "GITHUB_WORKFLOW_SHA": revision, "RUNNER_OS": "Linux",
        "GITHUB_WORKFLOW_REF": f"{REPOSITORY}/{WORKFLOW}@{REF}", "RUNNER_ARCH": "ARM64",
        "GITHUB_WORKSPACE": str(ROOT),
    }
    if (any(environment.get(key) != value for key, value in required.items())
            or not exact_hex(revision, 40) or not re.fullmatch(r"[1-9][0-9]{0,19}", run_id)
            or platform.machine() != "aarch64"):
        raise ValueError("unapproved hosted test build invocation")
    if read_command(["git", "rev-parse", "--verify", "HEAD"]).strip() != revision:
        raise ValueError("wrong hosted test build revision")
    tree = read_command(["git", "rev-parse", "--verify", "HEAD^{tree}"]).strip()
    if (not exact_hex(tree, 40) or read_command(["git", "write-tree"]).strip() != tree
            or read_command(["git", "status", "--porcelain=v1", "--untracked-files=all"])):
        raise ValueError("hosted test build index or working tree differs from the event")
    return {
        "commit": revision, "tree": tree, "runId": run_id, "runAttempt": 1,
        "workflowSha256": sha256(ROOT / WORKFLOW), "cargoLockSha256": sha256(ROOT / "src-tauri/Cargo.lock"),
        "packageLockSha256": sha256(ROOT / "package-lock.json"),
    }


def compiler_identity(output):
    fields = {}
    for line in output.splitlines()[1:]:
        key, separator, value = line.partition(": ")
        if not separator or key in fields:
            raise ValueError("ambiguous compiler identity")
        fields[key] = value
    if (fields.get("release") != "1.96.0" or fields.get("host") != "aarch64-unknown-linux-gnu"
            or not exact_hex(fields.get("commit-hash", ""), 40)):
        raise ValueError("wrong compiler for hosted ARM64 test build")
    return {"release": fields["release"], "commit": fields["commit-hash"], "target": fields["host"]}


def artifact_manifest(binding, compiler, length, digest):
    if type(length) is not int or length < 64 or not exact_hex(digest, 64):
        raise ValueError("invalid test executable identity")
    return {
        "schema": "kareero-saved-page-verifier-v1", **binding, "architecture": "aarch64",
        "elfMachine": 183, "compiler": compiler, "selector": SELECTOR,
        "executable": {"name": EXECUTABLE, "bytes": length, "sha256": digest},
    }


def artifact_inventory(directory):
    if directory.is_symlink() or not directory.is_dir() or {item.name for item in directory.iterdir()} != {
        EXECUTABLE, MANIFEST,
    }:
        raise ValueError("wrong hosted test artifact inventory")
    for path in directory.iterdir():
        info = path.lstat()
        if not stat.S_ISREG(info.st_mode) or info.st_nlink != 1:
            raise ValueError("hosted test artifact must contain independent regular files")


def stage_or_verify(operation, work, destination, binding):
    if (work / "source.json").read_bytes() != canonical(binding):
        raise ValueError("hosted source binding changed during build")
    with (work / "metadata.json").open(encoding="utf-8") as metadata, (
        work / "cargo.jsonl"
    ).open(encoding="utf-8") as records:
        source, digest = select_arm64_artifact(json.load(metadata), records, ROOT / "src-tauri/Cargo.toml",
                                               work / "target")
    compiler = compiler_identity(read_command(["rustc", "--version", "--verbose"]))
    manifest = canonical(artifact_manifest(binding, compiler, source.stat().st_size, digest))
    binary = destination / EXECUTABLE
    if operation == "stage":
        destination.mkdir(mode=0o700)
        shutil.copyfile(source, binary)
        binary.chmod(0o500)
        if arm64_image_digest(binary) != digest:
            raise ValueError("copied test executable changed")
        listing = read_command([str(binary), "--list", "--ignored", "--exact", SELECTOR],
                               env={"PATH": "/usr/bin:/bin", "LC_ALL": "C", "HOME": str(work)})
        require_selector(listing)
        with (destination / MANIFEST).open("xb") as file:
            file.write(manifest)
    artifact_inventory(destination)
    if (arm64_image_digest(binary) != digest or binary.stat().st_size != source.stat().st_size
            or (destination / MANIFEST).stat().st_size != len(manifest)
            or (destination / MANIFEST).read_bytes() != manifest):
        raise ValueError("wrong saved-page artifact binding")
    if operation == "verify":
        print(f"test executable sha256 {digest}")
        print(f"manifest sha256 {sha256(destination / MANIFEST)}")


def main():
    if len(sys.argv) != 2 or sys.argv[1] not in ("preflight", "stage", "verify"):
        return 2
    try:
        temporary = Path(os.environ["RUNNER_TEMP"]).resolve(strict=True)
        binding = checkout_binding(os.environ)
        work = temporary / "saved-page-verifier-build"
        destination = temporary / "saved-page-verifier-artifact"
        if sys.argv[1] == "preflight":
            work.mkdir(mode=0o700)
            if destination.exists() or destination.is_symlink():
                raise ValueError("hosted test artifact staging must be fresh")
            (work / "source.json").write_bytes(canonical(binding))
        else:
            stage_or_verify(sys.argv[1], work, destination, binding)
    except (ValueError, KeyError, TypeError, OSError, subprocess.SubprocessError):
        print("Saved-page test build binding could not be verified.", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
