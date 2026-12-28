#!/usr/bin/env python3
"""Compare a Linux inspection workspace archive with the ordinary archive before installation."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import stat
import sys
import tempfile

import linux_package_smoke as ordinary


SCHEMA = "linux-cv-workspace-archive-v1"
VARIANT = "cv-inspection-workspace"
GUIDANCE_PATH = "tools/distribution/linux-cv-inspection.txt"
GUIDANCE_TITLE = b"Create workspace for CV inspection records"
INSPECTION_MISMATCH = "Archive inspection instructions differ."
CROSS_CHECKS = ("default-refused-inspection", "inspection-refused-default")
PHASES = {"arguments", "source", "archive", "cross-check", "cleanup", "final-identity"}


def inspection_inputs(product, revision, blobs):
    entry = ordinary.git(product, "ls-tree", revision, "--", GUIDANCE_PATH).decode().strip()
    ordinary.check(re.fullmatch(r"100(?:644|755) blob [a-f0-9]{40}\t" + re.escape(GUIDANCE_PATH), entry),
                   "Inspection guidance is not a regular Git input.")
    guidance = ordinary.git(product, "show", revision + ":" + GUIDANCE_PATH)
    path = product / GUIDANCE_PATH
    ordinary.check(path.resolve() == path and path.is_file() and path.read_bytes() == guidance,
                   "Inspection guidance differs from Git.")
    ordinary.check(guidance.startswith(GUIDANCE_TITLE + b"\n") and guidance.count(GUIDANCE_TITLE) == 1
                   and guidance == guidance.rstrip() + b"\n", "Invalid inspection guidance composition.")
    ordinary.check(GUIDANCE_PATH not in blobs, "Ordinary source inputs contain inspection guidance.")
    return {**blobs, GUIDANCE_PATH: guidance}


def checked_inspection_archive(archive, directory, revision, tree, blobs):
    ordinary.check(ordinary.unpack(archive, directory) == revision, "Archive revision differs.")
    raw = {name: (directory / name).read_bytes() for name in ordinary.MEMBERS}
    manifest = ordinary.read_json(raw["release.json"])
    ordinary.check(set(manifest) == {"format", "revision", "version", "architecture", "files"}
                   and type(manifest["format"]) is int and manifest["format"] == 3
                   and manifest["revision"] == revision and manifest["architecture"] == "x86_64",
                   "Wrong archive format or machine.")
    base_version = ordinary.read_json(blobs["src-tauri/tauri.conf.json"])["version"]
    version = ordinary.read_json(blobs.get(ordinary.OVERLAY, b"{}")).get("version", base_version)
    ordinary.check(manifest["version"] == version, "Archive version differs from source.")
    ordinary.check(set(manifest["files"]) == ordinary.MEMBERS - {"release.json"}, "Wrong archive members.")
    for name in manifest["files"]:
        ordinary.check(json.dumps(manifest["files"][name], sort_keys=True)
                       == json.dumps(ordinary.identity(raw[name]), sort_keys=True), "Archive member identity differs.")
    instructions = (blobs[GUIDANCE_PATH] + b"\n" + blobs["tools/distribution/linux-install.txt"][:-1]
                    + b"\n\n" + blobs["src/assets/NOTICE.md"])
    ordinary.check(raw["INSTALL.txt"] == instructions, INSPECTION_MISMATCH)
    ordinary.check(instructions.count(GUIDANCE_TITLE) == 1, "Duplicated inspection guidance.")
    for name, path in ordinary.COPIED.items():
        ordinary.check(raw[name] == blobs[path], f"Archive metadata {name} differs.")
    ordinary.check(len(raw["SOURCE.json"]) <= 16384, "Source record exceeds bound.")
    expected = ordinary.source_record(revision, tree, version, blobs, instructions)
    expected["variant"] = VARIANT
    actual = ordinary.read_json(raw["SOURCE.json"])
    ordinary.check_record(actual, expected)
    ordinary.check(raw["SOURCE.json"] == (json.dumps(expected, indent=2, sort_keys=True) + "\n").encode(),
                   "Source record is not canonical.")
    for name in ordinary.NATIVE:
        ordinary.check_native(raw[name], name)
    return raw, version


def cross_refusals(default_archive, inspection_archive, root, revision, tree, blobs, optional):
    # Both archives have already passed their own complete extraction and
    # source checks. Re-read them with the other checker and demand the
    # precise instruction mismatch, before the variant-specific source record.
    default_text = blobs["tools/distribution/linux-install.txt"][:-1] + b"\n\n" + blobs["src/assets/NOTICE.md"]
    inspection_text = optional[GUIDANCE_PATH] + b"\n" + default_text
    comparisons = (
        (ordinary.checked_archive, inspection_archive, root / "default-refusal", blobs,
         "Archive instructions differ.", inspection_text),
        (checked_inspection_archive, default_archive, root / "inspection-refusal", optional,
         INSPECTION_MISMATCH, default_text),
    )
    observed = []
    for label, (checker, archive, directory, inputs, reason, wrong_variant_text) in zip(CROSS_CHECKS, comparisons):
        try:
            checker(archive, directory, revision, tree, inputs)
        except RuntimeError as error:
            if type(error) is not RuntimeError or str(error) != reason:
                raise
            ordinary.check((directory / "INSTALL.txt").read_bytes() == wrong_variant_text,
                           "Cross-check extracted unexpected instructions.")
            observed.append(label)
        else:
            raise RuntimeError("Wrong archive accepted in cross-check.")
    return observed


def archive_identity(path):
    ordinary.check(path.resolve() == path, "Archive path is not a regular local path.")
    flags = os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK
    with os.fdopen(os.open(path, flags), "rb") as stream:
        info = os.fstat(stream.fileno())
        ordinary.check(stat.S_ISREG(info.st_mode) and info.st_size > 0, "Invalid archive file.")
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
        after = os.fstat(stream.fileno())
    named = path.lstat()
    def witness(value):
        return (value.st_dev, value.st_ino, value.st_mode, value.st_size, value.st_mtime_ns, value.st_ctime_ns)
    ordinary.check(witness(info) == witness(after) == witness(named), "Archive changed during hashing.")
    return {"bytes": info.st_size, "sha256": digest}


def verify_dependencies(product, directory, raw):
    env = {"LC_ALL": "C", "PATH": os.defpath}
    for name in ordinary.NATIVE:
        header = ordinary.run(["readelf", "--file-header", directory / name], env=env)
        ordinary.check(b"Advanced Micro Devices X86-64" in header and b"ELF64" in header,
                       "Native readelf architecture differs.")
    for name in ("kareero", "kareero-cli"):
        dynamic = ordinary.run(["readelf", "--wide", "--dynamic", directory / name], env=env)
        ordinary.check(not re.search(rb"\((?:RPATH|RUNPATH)\)|Shared library: \[lib(?:llama|ggml|mtmd|cpp-httplib)",
                                     dynamic), "Unexpected runtime search path or upstream counter library.")
    sys.path.insert(0, str(product))
    try:
        from tools.distribution.package_unix import check_linux_desktop_dbus
        check_linux_desktop_dbus(raw["kareero"])
    finally:
        sys.path.pop(0)


def verify(args, progress):
    product = args.product.resolve()
    event, workflow, tree, blobs = ordinary.provenance(product, args.revision)
    ordinary.check(event == "workflow_dispatch" and workflow == args.revision
                   and os.environ.get("GITHUB_RUN_ATTEMPT") == "1"
                   and os.environ.get("GITHUB_REPOSITORY", "").casefold() == "ejupi-labs/kareero-harness",
                   "Wrong qualification invocation.")
    optional = inspection_inputs(product, args.revision, blobs)
    progress["phase"] = "archive"
    default_archive, archive = args.default_archive.absolute(), args.archive.absolute()
    ordinary.check(not default_archive.is_relative_to(product) and not archive.is_relative_to(product)
                   and default_archive != archive, "Expected two archives outside the source checkout.")
    default_pin, archive_pin = archive_identity(default_archive), archive_identity(archive)
    with tempfile.TemporaryDirectory(prefix="kareero-cv-archive-") as temporary:
        root = Path(temporary)
        normal_directory, inspection_directory = root / "ordinary", root / "inspection"
        normal, version = ordinary.checked_archive(default_archive, normal_directory, args.revision, tree, blobs)
        raw, optional_version = checked_inspection_archive(archive, inspection_directory, args.revision, tree, optional)
        basename = f"Kareero-{version}-linux-x86_64-{args.revision[:12]}"
        ordinary.check(version == optional_version and default_archive.name == basename + ".tar.gz"
                       and archive.name == basename + "-" + VARIANT + ".tar.gz", "Wrong archive filename or version.")
        verify_dependencies(product, normal_directory, normal)
        verify_dependencies(product, inspection_directory, raw)
        progress["phase"] = "cross-check"
        cross = cross_refusals(default_archive, archive, root, args.revision, tree, blobs, optional)
        ordinary.check(cross == list(CROSS_CHECKS), "Incomplete archive cross-check.")
        progress["phase"] = "cleanup"
    progress["phase"] = "final-identity"
    ordinary.check(archive_identity(default_archive) == default_pin and archive_identity(archive) == archive_pin,
                   "Archive changed during verification.")
    final_tree, final_blobs = ordinary.source_identity(product, args.revision)
    ordinary.check((final_tree, final_blobs) == (tree, blobs)
                   and inspection_inputs(product, args.revision, final_blobs) == optional,
                   "Source changed during verification.")
    return {"schema": SCHEMA, "outcome": "PASS", "sourceRevision": args.revision, "tree": tree,
            "variant": VARIANT, "archive": archive_pin, "ordinary": default_pin,
            "members": {name: ordinary.identity(data) for name, data in raw.items()}, "crossChecks": cross}


def run_verification(args, verifier=verify):
    progress = {"phase": "source"}
    try:
        return 0, verifier(args, progress)
    except Exception:
        phase = progress["phase"] if progress["phase"] in PHASES else "source"
        return 1, {"schema": SCHEMA, "outcome": "FAIL", "phase": phase}


class ReceiptParser(argparse.ArgumentParser):
    def error(self, message):
        raise ValueError("Invalid archive verifier arguments.")


def main(argv=None):
    parser = ReceiptParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--product", required=True, type=Path)
    parser.add_argument("--revision", required=True)
    parser.add_argument("--default-archive", required=True, type=Path)
    parser.add_argument("--archive", required=True, type=Path)
    try:
        args = parser.parse_args(argv)
    except ValueError:
        code, result = 1, {"schema": SCHEMA, "outcome": "FAIL", "phase": "arguments"}
    else:
        code, result = run_verification(args)
    print(json.dumps(result, sort_keys=True))
    return code


if __name__ == "__main__":
    sys.exit(main())
