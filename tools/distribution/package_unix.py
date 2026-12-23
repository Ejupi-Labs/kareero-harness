#!/usr/bin/env python3
"""Build a native, per-user Kareero distribution from one clean product revision."""

import argparse
import gzip
import hashlib
import io
import json
import os
from pathlib import Path
import platform
import plistlib
import re
import shutil
import subprocess
import stat
import sys
import tarfile
import tempfile
from uuid import uuid4

HERE = Path(__file__).resolve().parent
SECRET_HELPER = "kareero-connection-secret"
LINUX_BINS = ("kareero", "kareero-cli", "kareero-listing-host", SECRET_HELPER)
LINUX_PACKAGE_REVISION = "KAREERO_LINUX_PACKAGE_REVISION"
LOCAL_LETTER_COUNTER_SOURCE = "KAREERO_LOCAL_LETTER_COUNTER_SOURCE"
LOCAL_LETTER_COUNTER_PACKAGE_BUILD = "KAREERO_LOCAL_LETTER_COUNTER_PACKAGE_BUILD"
REPOSITORY = "https://github.com/Ejupi-Labs/kareero-harness"
LICENSE_SHA256 = "0d96a4ff68ad6d4b6f1f30f713b18d5184912ba8dd389f86aa7710db079abcb0"
COUNTER_REPOSITORY = "https://github.com/ggml-org/llama.cpp"
COUNTER_REVISION = "44d50873b56b568c28ef2ad8d6445069feaa9fbd"
COUNTER_TREE = "d9a0286da91d6acebcd27f80712561a2ede99699"
COUNTER_DIR = "src-tauri/native/local-letter-counter/"
LINUX_OVERLAY = "src-tauri/tauri.linux.conf.json"
INSPECTION_VARIANT = "cv-inspection-workspace"
INSPECTION_INPUT = "tools/distribution/linux-cv-inspection.txt"
INSPECTION_TITLE = b"Create workspace for CV inspection records"
LINUX_SOURCE_INPUTS = (
    "LICENSE", "package.json", "package-lock.json", "src-tauri/Cargo.toml",
    "src-tauri/Cargo.lock", "src-tauri/tauri.conf.json",
    "src-tauri/crates/listing-inbox/Cargo.toml",
    "src-tauri/crates/provider-connections/Cargo.toml",
    "tools/distribution/package_unix.py", "tools/distribution/linux_install.py",
    "tools/distribution/linux-install.txt", "tools/pair_listing_browser.py",
    "src/assets/NOTICE.md", "src/assets/kareero-mark.png",
    "src/assets/vortex.png", "src/assets/vortex-static.png", "src-tauri/icons/icon.ico",
)
COUNTER_INPUTS = tuple(COUNTER_DIR + name for name in (
    "NOTICE.txt", "CMakeLists.txt", "assemble_archive.cmake", "letter_counter.cpp", "letter_counter.h",
))
NATIVE_MEMBERS = {
    "kareero": "src-tauri/Cargo.toml", "kareero-cli": "src-tauri/Cargo.toml",
    "kareero-listing-host": "src-tauri/crates/listing-inbox/Cargo.toml",
    SECRET_HELPER: "src-tauri/crates/provider-connections/Cargo.toml",
}


def command(args, cwd, env=None):
    subprocess.run(args, cwd=cwd, env=env, check=True)


def output(args, cwd):
    return subprocess.check_output(args, cwd=cwd, text=True).strip()


def revision(root, *, pinned=False):
    if pinned:
        def read_git(args):
            return git_source(args, root).strip()
        def check_git(args):
            git_source(args, root)
        if Path(read_git(["rev-parse", "--show-toplevel"])).resolve() != Path(root).resolve():
            raise ValueError("The chosen product path must be the actual Git checkout root.")
        diff = ["diff", "--quiet", "--no-ext-diff", "--no-textconv"]
    else:
        def read_git(args):
            return output(["git", *args], root)
        def check_git(args):
            command(["git", *args], root)
        diff = ["diff", "--quiet"]
    rev = read_git(["rev-parse", "HEAD"])
    if not re.fullmatch(r"[a-f0-9]{40}", rev):
        raise ValueError("Expected a complete source revision.")
    check_git([*diff, "HEAD"])
    check_git([*diff, "--cached", "HEAD"])
    if (read_git(["ls-files", "--others", "--exclude-standard"]) or
            any(not row.startswith("H ") for row in read_git(["ls-files", "-v"]).splitlines())):
        raise ValueError("Expected a clean product checkout with ordinary tracked inputs.")
    return rev


def digest(data):
    return hashlib.sha256(data).hexdigest()


def identity(data):
    return {"bytes": len(data), "sha256": digest(data)}


# Git's standard repository-selection variables can redirect source reads
# even with a correct working directory. Linked worktrees instead resolve
# their own on-disk .git and common object directory.
GIT_REPOSITORY_ENV = {
    "GIT_ALTERNATE_OBJECT_DIRECTORIES", "GIT_CONFIG", "GIT_CONFIG_PARAMETERS",
    "GIT_CONFIG_COUNT", "GIT_OBJECT_DIRECTORY", "GIT_DIR", "GIT_WORK_TREE",
    "GIT_IMPLICIT_WORK_TREE", "GIT_GRAFT_FILE", "GIT_INDEX_FILE",
    "GIT_NO_REPLACE_OBJECTS", "GIT_REPLACE_REF_BASE", "GIT_PREFIX",
    "GIT_SHALLOW_FILE", "GIT_COMMON_DIR", "GIT_NAMESPACE",
    "GIT_CEILING_DIRECTORIES", "GIT_DISCOVERY_ACROSS_FILESYSTEM",
}


def linux_git_environment():
    env = {key: value for key, value in os.environ.items()
           if key not in GIT_REPOSITORY_ENV and not key.startswith(("GIT_CONFIG_KEY_", "GIT_CONFIG_VALUE_"))}
    env["GIT_NO_REPLACE_OBJECTS"] = "1"
    return env


def git_source(args, directory, *, text=True):
    env = {**linux_git_environment(), "GIT_CONFIG_NOSYSTEM": "1",
           "GIT_CONFIG_GLOBAL": os.devnull, "GIT_NO_LAZY_FETCH": "1"}
    return subprocess.check_output(
        ["git", "--no-replace-objects", "-c", "core.fsmonitor=false", "-c", "core.untrackedCache=false", *args],
        cwd=directory, text=text, env=env,
    )


def verify_counter_source(repository):
    tree = git_source(["rev-parse", "--verify", f"{COUNTER_REVISION}^{{tree}}"], repository).strip()
    if tree != COUNTER_TREE:
        raise ValueError("The optional counter source tree differs from the pinned input.")


def capture_linux_source(product, rev, counter, *, cv_inspection_workspace=False):
    if counter and cv_inspection_workspace:
        raise ValueError("Select only one optional Linux package feature.")
    if revision(product, pinned=True) != rev:
        raise ValueError("The selected source revision changed.")
    tree = git_source(["rev-parse", f"{rev}^{{tree}}"], product).strip()
    if not re.fullmatch(r"[a-f0-9]{40}", tree):
        raise ValueError("Expected a complete source tree.")
    paths = list(LINUX_SOURCE_INPUTS)
    tracked_overlay = bool(git_source(["ls-tree", rev, "--", LINUX_OVERLAY], product).strip())
    if tracked_overlay != os.path.lexists(product / LINUX_OVERLAY):
        raise ValueError("The selected Linux overlay must match its tracked source.")
    if tracked_overlay:
        paths.append(LINUX_OVERLAY)
    if counter:
        paths.extend(COUNTER_INPUTS)
    if cv_inspection_workspace:
        paths.append(INSPECTION_INPUT)
    captured = {}
    for path in paths:
        entry = git_source(["ls-tree", rev, "--", path], product).strip()
        if not re.fullmatch(r"100(?:644|755) blob [a-f0-9]{40}\t" + re.escape(path), entry):
            raise ValueError(f"Expected a regular tracked input: {path}")
        file = product / path
        if file.resolve() != file or not file.is_file():
            raise ValueError(f"Unsafe or missing tracked input: {path}")
        with os.fdopen(os.open(file, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK), "rb") as stream:
            if not stat.S_ISREG(os.fstat(stream.fileno()).st_mode):
                raise ValueError(f"Expected a regular tracked input: {path}")
            data = stream.read()
        blob = git_source(["show", f"{rev}:{path}"], product, text=False)
        if not data or data != blob:
            raise ValueError(f"Captured source differs from the tracked input: {path}")
        captured[path] = data
    if identity(captured["LICENSE"]) != {"bytes": 34523, "sha256": LICENSE_SHA256}:
        raise ValueError("The root LICENSE differs from the pinned code license.")
    # A single final LF makes the existing notice separator reversible by
    # the offline verifier without recording a second instruction identity.
    instructions = captured["tools/distribution/linux-install.txt"]
    if instructions != instructions.rstrip() + b"\n":
        raise ValueError("Linux instructions must end in exactly one LF with no other trailing whitespace.")
    local_inputs = ["package_unix.py", "linux_install.py", "linux-install.txt"]
    if cv_inspection_workspace:
        guidance = captured[INSPECTION_INPUT]
        if (not guidance.startswith(INSPECTION_TITLE + b"\n")
                or guidance.count(INSPECTION_TITLE) != 1 or guidance != guidance.rstrip() + b"\n"):
            raise ValueError("Invalid CV inspection workspace installation guidance.")
        local_inputs.append("linux-cv-inspection.txt")
    for name in local_inputs:
        if (HERE / name).read_bytes() != captured["tools/distribution/" + name]:
            raise ValueError("The Linux packager and installer must match the selected product source.")
    if revision(product, pinned=True) != rev:
        raise ValueError("The selected product changed during source capture.")
    return tree, captured


def linux_source_record(rev, tree, machine, version, counter, captured, instructions, *, cv_inspection_workspace=False):
    counter_source = None
    if counter:
        counter_source = {"repository": COUNTER_REPOSITORY, "revision": COUNTER_REVISION,
                          "tree": COUNTER_TREE, "sourceUrl": COUNTER_REPOSITORY + "/tree/" + COUNTER_REVISION}
    record = {
        "schema": 1, "repository": REPOSITORY, "revision": rev, "tree": tree,
        "sourceUrl": REPOSITORY + "/tree/" + rev,
        "platform": {"os": "linux", "architecture": machine, "version": version},
        "variant": INSPECTION_VARIANT if cv_inspection_workspace else "local-letter-counter" if counter else "default",
        "license": {"spdx": "AGPL-3.0-only", "scope": "Kareero Harness first-party code",
                    "path": "LICENSE", **identity(captured["LICENSE"])},
        "inputs": {name: identity(data) for name, data in captured.items()},
        "nativeMembers": NATIVE_MEMBERS, "install": identity(instructions),
        "counterSource": counter_source,
    }
    raw = (json.dumps(record, indent=2, sort_keys=True) + "\n").encode()
    if len(raw) > 16384:
        raise ValueError("The Linux source record exceeds its format bound.")
    return raw


def check_linux_desktop_dbus(desktop):
    """Inspect the desktop snapshot used for the archive, without running it."""
    with tempfile.TemporaryDirectory() as directory:
        binary = Path(directory) / "kareero"
        binary.write_bytes(desktop)
        try:
            result = subprocess.run(
                ["readelf", "--wide", "--dynamic", "--dyn-syms", str(binary)],
                env={**os.environ, "LC_ALL": "C"}, capture_output=True, text=True, encoding="utf-8",
            )
        except (OSError, UnicodeError) as error:
            raise ValueError("Cannot inspect the Linux desktop with GNU readelf. Install binutils.") from error
    if result.returncode or result.stderr:
        raise ValueError("GNU readelf could not inspect the Linux desktop cleanly.")

    # Check both table lengths so a partial report cannot hide a second runtime.
    lines = [line.strip() for line in result.stdout.splitlines() if line.strip()]
    malformed = "Incomplete GNU readelf report for the Linux desktop."
    dynamic = re.fullmatch(r"Dynamic section at offset 0x[0-9a-f]+ contains (\d+) entries:", lines[0] if lines else "")
    if not dynamic or not result.stdout.endswith("\n"):
        raise ValueError(malformed)
    boundary = int(dynamic[1]) + 2
    if len(lines) <= boundary + 2 or lines[1].split() != ["Tag", "Type", "Name/Value"]:
        raise ValueError(malformed)
    entries = lines[2:boundary]
    if not entries or not re.fullmatch(r"0x0+\s+\(NULL\)\s+0x0", entries[-1]):
        raise ValueError(malformed)
    dependencies = []
    for entry in entries:
        # GNU readelf prints these AArch64 flags with no trailing value.
        if re.fullmatch(r"0x0*7000000(?:1\s+\(AARCH64_BTI_PLT\)|3\s+\(AARCH64_PAC_PLT\)|"
                        r"5\s+\(AARCH64_VARIANT_PCS\))", entry):
            continue
        field = re.fullmatch(r"0x[0-9a-f]+\s+\(([^)]+)\)\s+(.+)", entry)
        if not field:
            raise ValueError(malformed)
        if field[1] == "NEEDED":
            library = re.fullmatch(r"Shared library: \[([^\]]+)\]", field[2])
            if not library:
                raise ValueError(malformed)
            if library[1].startswith("libdbus-1.so"):
                dependencies.append(library[1])
    if dependencies != ["libdbus-1.so.3"]:
        raise ValueError("Linux desktop must link the system libdbus-1.so.3 exactly once.")

    table = re.fullmatch(r"Symbol table '\.dynsym' contains (\d+) entries:", lines[boundary])
    symbols = lines[boundary + 2:]
    if (not table or len(symbols) < 2 or len(symbols) != int(table[1]) or
            lines[boundary + 1].split() != "Num: Value Size Type Bind Vis Ndx Name".split()):
        raise ValueError(malformed)
    for index, line in enumerate(symbols):
        fields = line.split()
        if (len(fields) < (8 if index else 7) or fields[0] != f"{index}:" or
                not re.fullmatch(r"[0-9a-f]+", fields[1]) or not re.fullmatch(r"[0-9]+|0x[0-9a-f]+", fields[2]) or
                (not index and fields[6] != "UND")):
            raise ValueError(malformed)
        # An unresolved import is expected. A definition in the executable can
        # shadow the implementation used by GTK's accessibility bridge.
        if fields[6] != "UND" and fields[7].startswith(("dbus_", "_dbus_")):
            raise ValueError("Linux desktop defines D-Bus symbols. Check for a vendored D-Bus dependency.")


def linux_archive(product, programs, dest, rev, version, *, local_letter_counter=False, cv_inspection_workspace=False):
    if local_letter_counter and cv_inspection_workspace:
        raise ValueError("Select only one optional Linux package feature.")
    optional = {"cv_inspection_workspace": True} if cv_inspection_workspace else {}
    machine = platform.machine()
    arch = {"aarch64": 183, "x86_64": 62}[machine]
    if not isinstance(version, str) or not re.fullmatch(r"\d+\.\d+\.\d+", version):
        raise ValueError("Invalid Linux package version.")
    if local_letter_counter and machine != "aarch64":
        raise ValueError("The optional local letter counter requires Linux ARM64.")
    tree, captured = capture_linux_source(product, rev, local_letter_counter, **optional)
    contents = {name: (programs / name).read_bytes() for name in LINUX_BINS}
    for name, data in contents.items():
        if data[:6] != b"\x7fELF\x02\x01" or int.from_bytes(data[18:20], "little") != arch:
            raise ValueError(f"{name} must be a native 64-bit ELF.")
    check_linux_desktop_dbus(contents["kareero"])
    # Cargo's release paths can change as another package build finishes. Check
    # both programs' captured bytes on the executable build volume, since the
    # archive destination may disallow execution.
    with tempfile.TemporaryDirectory(prefix=".check-kareero-package-", dir=programs) as checked:
        for program in ("kareero", "kareero-cli"):
            executable = Path(checked) / program
            executable.write_bytes(contents[program])
            executable.chmod(0o700)
            verify_linux_package_program(executable, product, rev, local_letter_counter, **optional)
    contents.update({
        "linux_install.py": captured["tools/distribution/linux_install.py"],
        "pair_listing_browser.py": captured["tools/pair_listing_browser.py"],
        "kareero-mark.png": captured["src/assets/kareero-mark.png"],
        "LICENSE": captured["LICENSE"],
    })
    instructions = (captured["tools/distribution/linux-install.txt"][:-1] + b"\n\n"
                    + captured["src/assets/NOTICE.md"])
    name = f"Kareero-{version}-linux-{machine}-{rev[:12]}"
    if local_letter_counter:
        instructions += b"\n\n" + captured[COUNTER_DIR + "NOTICE.txt"]
        name += "-local-letter-counter"
    if cv_inspection_workspace:
        instructions = captured[INSPECTION_INPUT] + b"\n" + instructions
        name += "-" + INSPECTION_VARIANT
    if instructions.count(INSPECTION_TITLE) != int(cv_inspection_workspace):
        raise ValueError("Unexpected CV inspection workspace installation guidance.")
    if not instructions or len(instructions) > 65536:
        raise ValueError("Linux installation instructions exceed their format bound.")
    contents["INSTALL.txt"] = instructions
    contents["SOURCE.json"] = linux_source_record(rev, tree, machine, version, local_letter_counter, captured,
                                                  instructions, **optional)
    manifest = {"format": 3, "revision": rev, "version": version, "architecture": machine,
                "files": {name: identity(data) for name, data in contents.items()}}
    contents["release.json"] = (json.dumps(manifest, indent=2, sort_keys=True) + "\n").encode()
    if capture_linux_source(product, rev, local_letter_counter, **optional) != (tree, captured):
        raise ValueError("The tracked Linux inputs changed during archive assembly.")
    with (dest / (name + ".tar.gz")).open("xb") as file, gzip.GzipFile(
            filename="", fileobj=file, mode="wb", mtime=0) as zipped, tarfile.open(fileobj=zipped, mode="w") as archive:
        for path, data in sorted(contents.items()):
            entry = tarfile.TarInfo(name + "/" + path)
            entry.mode = 0o755 if path in LINUX_BINS or path.endswith(".py") else 0o644
            entry.size = len(data)
            archive.addfile(entry, io.BytesIO(data))
    return dest / (name + ".tar.gz")


def mac_archive(product, programs, dest, rev, version, identifier):
    source = programs / "bundle/macos/Kareero.app"
    bundle = dest / "Kareero.app"
    command(["ditto", source, bundle], product)
    info = plistlib.loads((bundle / "Contents/Info.plist").read_bytes())
    if (info["CFBundleIdentifier"] != identifier or info["CFBundleShortVersionString"] != version
            or info["CFBundleExecutable"] != "kareero"):
        raise ValueError("Unexpected Apple bundle identity.")
    mac = bundle / "Contents/MacOS"
    helpers = (mac / "kareero-cli", mac / SECRET_HELPER)
    for helper in helpers:
        if not helper.exists() and not helper.is_symlink():
            shutil.copy2(programs / helper.name, helper)
    notice = bundle / "Contents/Resources/Kareero-artwork-notice.txt"
    notice.parent.mkdir(exist_ok=True)
    with notice.open("xb") as file:
        file.write((product / "src/assets/NOTICE.md").read_bytes())
    for binary in (mac / info["CFBundleExecutable"], *helpers):
        if (binary.is_symlink() or not binary.is_file()
                or binary.read_bytes() != (programs / binary.name).read_bytes()):
            raise ValueError(f"{binary.name} does not match the paired release build.")
        if output(["lipo", "-archs", binary], product) != "arm64":
            raise ValueError("Expected a native Apple Silicon program.")
    # Sign the validated helpers before the bundle and its installed artwork notice.
    for path in (*helpers, bundle):
        command(["codesign", "--force", "--sign", "-", "--timestamp=none", path], product)
    command(["codesign", "--verify", "--deep", "--strict", bundle], product)
    archive = dest / f"Kareero-{version}-macos-arm64-{rev[:12]}.zip"
    command(["ditto", "-c", "-k", "--sequesterRsrc", "--keepParent", bundle, archive], product)
    return archive


def verify_linux_package_program(binary, product, rev, enabled, *, cv_inspection_workspace=False):
    if enabled and cv_inspection_workspace:
        raise ValueError("Select only one optional Linux package feature.")
    diagnostic_options = {"stderr": subprocess.PIPE} if cv_inspection_workspace else {}
    expected = f"{rev} {'counter' if enabled else 'default'}"
    if cv_inspection_workspace:
        expected = f"{rev} {INSPECTION_VARIANT}"
    result = subprocess.run([binary, "--check-linux-package"], cwd=product,
                            check=True, stdout=subprocess.PIPE, text=not cv_inspection_workspace, timeout=10,
                            **diagnostic_options)
    correct = (result.stdout == (expected + "\n").encode() and result.stderr == b"" if cv_inspection_workspace
               else result.stdout.strip() == expected)
    if not correct:
        raise ValueError(f"{binary.name} did not verify the expected Linux package identity ({expected}).")
    dynamic = output(["readelf", "--wide", "--dynamic", binary], product)
    if re.search(r"\((?:RPATH|RUNPATH)\)|Shared library: \[lib(?:llama|ggml|mtmd|cpp-httplib)", dynamic):
        raise ValueError(f"{binary.name} introduces an upstream counter library or a runtime search path.")


def build(product, dest, local_letter_counter_source=None, *, cv_inspection_workspace=False):
    config_dir = product / "src-tauri"
    linux = sys.platform == "linux" and platform.machine() in ("aarch64", "x86_64")
    mac = sys.platform == "darwin" and platform.machine() == "arm64"
    if cv_inspection_workspace and (not linux or local_letter_counter_source is not None):
        raise ValueError("The CV inspection workspace requires a native Linux build without the optional counter.")
    optional = {"cv_inspection_workspace": True} if cv_inspection_workspace else {}
    if not linux and not mac:
        raise ValueError("Build on the named Linux or macOS target.")
    rev = revision(product, pinned=linux)
    if local_letter_counter_source is not None and (not linux or platform.machine() != "aarch64"):
        raise ValueError("The optional local letter counter requires a native Linux ARM64 build.")
    if local_letter_counter_source is not None:
        verify_counter_source(local_letter_counter_source)
    source_snapshot = capture_linux_source(product, rev, local_letter_counter_source is not None, **optional) if linux else None
    if linux:
        base = json.loads(source_snapshot[1]["src-tauri/tauri.conf.json"])
    else:
        base = json.loads((config_dir / "tauri.conf.json").read_bytes())
    env = linux_git_environment() if linux else os.environ.copy()
    if mac:
        env = {k: v for k, v in env.items() if not k.startswith("APPLE_")}
        env["APPLE_SIGNING_IDENTITY"] = "-"
    # A platform file may have appeared since the last cached build. Passing it explicitly
    # makes its configuration part of Cargo's tracked TAURI_CONFIG even on that first build.
    platform_file = config_dir / ("tauri.linux.conf.json" if linux else "tauri.macos.conf.json")
    if linux:
        overlay = json.loads(source_snapshot[1][LINUX_OVERLAY]) if LINUX_OVERLAY in source_snapshot[1] else {}
    else:
        overlay = json.loads(platform_file.read_bytes()) if platform_file.is_file() else {}
    version = overlay.get("version", base["version"])
    if not isinstance(version, str) or not re.fullmatch(r"\d+\.\d+\.\d+", version):
        raise ValueError("Invalid bundle version.")
    tauri = ["node", "node_modules/@tauri-apps/cli/tauri.js", "build", "--config", json.dumps(overlay)]
    if linux:
        tauri += ["--no-bundle"]
    else:
        cfg = {"bundle": {"active": True, "icon": ["../src/assets/kareero-mark.png"], "macOS": {"signingIdentity": "-"}}}
        # Compare the as-built Mach-O files before applying the final ad hoc bundle signature.
        tauri += ["--bundles", "app", "--no-sign", "--config", json.dumps(cfg)]
    command(["npm", "ci", "--no-audit", "--no-fund"], product, env)
    desktop_env = {**env, LINUX_PACKAGE_REVISION: rev} if linux else env
    if local_letter_counter_source is not None:
        tauri += ["--features", "local-letter-counter"]
        desktop_env = {**desktop_env, LOCAL_LETTER_COUNTER_SOURCE: str(local_letter_counter_source),
                       LOCAL_LETTER_COUNTER_PACKAGE_BUILD: uuid4().hex}
    if cv_inspection_workspace:
        tauri += ["--features", INSPECTION_VARIANT]
    command(tauri + ["--", "--locked", "--bin", "kareero", "--bin", "kareero-cli"], product, desktop_env)
    command(["cargo", "build", "--release", "--locked", "--manifest-path",
             str(product / "src-tauri/crates/provider-connections/Cargo.toml"), "--bin", SECRET_HELPER], product, env)
    manifest = str(product / "src-tauri/Cargo.toml")
    if linux:
        command(["cargo", "build", "--release", "--locked", "--manifest-path",
                 str(product / "src-tauri/crates/listing-inbox/Cargo.toml"), "--bin", "kareero-listing-host"], product, env)
    metadata = json.loads(output(["cargo", "metadata", "--locked", "--no-deps", "--format-version", "1",
                                  "--manifest-path", manifest], product))
    programs = Path(metadata["target_directory"]) / "release"
    if revision(product, pinned=linux) != rev:
        raise RuntimeError("The product checkout changed during building.")
    if local_letter_counter_source is not None:
        verify_counter_source(local_letter_counter_source)
    dest.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix=".package-", dir=dest) as stage:
        if linux:
            archive = linux_archive(product, programs, Path(stage), rev, version,
                                    local_letter_counter=local_letter_counter_source is not None, **optional)
        else:
            archive = mac_archive(product, programs, Path(stage), rev, version,
                                  overlay.get("identifier", base["identifier"]))
        final = dest / archive.name
        if linux and capture_linux_source(product, rev, local_letter_counter_source is not None, **optional) != source_snapshot:
            raise RuntimeError("The product checkout changed before publication.")
        os.link(archive, final)
    print(json.dumps({"product": rev, "platform": platform.platform(), "package": str(final),
                      "bytes": final.stat().st_size, "sha256": digest(final.read_bytes())}))


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("--product", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--local-letter-counter-source", type=Path,
                        help="build the static counter from the pinned llama.cpp repository on Linux ARM64")
    parser.add_argument("--cv-inspection-workspace", action="count", default=0,
                        help="build the CV inspection workspace qualification package on native Linux")
    args = parser.parse_args()
    if args.cv_inspection_workspace > 1:
        parser.error("Specify --cv-inspection-workspace only once.")
    if args.cv_inspection_workspace and args.local_letter_counter_source is not None:
        parser.error("Select only one optional Linux package feature.")
    optional = {"cv_inspection_workspace": True} if args.cv_inspection_workspace else {}
    build(args.product.resolve(), args.output.resolve(),
          args.local_letter_counter_source.resolve() if args.local_letter_counter_source else None, **optional)


if __name__ == "__main__":
    main()
