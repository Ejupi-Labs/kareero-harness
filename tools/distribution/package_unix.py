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


def command(args, cwd, env=None):
    subprocess.run(args, cwd=cwd, env=env, check=True)


def output(args, cwd):
    return subprocess.check_output(args, cwd=cwd, text=True).strip()


def revision(root):
    rev = output(["git", "rev-parse", "HEAD"], root)
    if not re.fullmatch(r"[a-f0-9]{40}", rev):
        raise ValueError("Expected a complete source revision.")
    command(["git", "diff", "--quiet", "HEAD"], root)
    command(["git", "diff", "--cached", "--quiet", "HEAD"], root)
    if (output(["git", "ls-files", "--others", "--exclude-standard"], root) or
            any(not row.startswith("H ") for row in output(["git", "ls-files", "-v"], root).splitlines())):
        raise ValueError("Expected a clean product checkout with ordinary tracked inputs.")
    return rev


def digest(data):
    return hashlib.sha256(data).hexdigest()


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


def linux_archive(product, programs, dest, rev, version, *, local_letter_counter=False):
    machine = platform.machine()
    arch = {"aarch64": 183, "x86_64": 62}[machine]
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
            verify_linux_package_program(executable, product, rev, local_letter_counter)
    contents.update({
        "linux_install.py": (HERE / "linux_install.py").read_bytes(),
        "pair_listing_browser.py": (product / "tools/pair_listing_browser.py").read_bytes(),
        "kareero-mark.png": (product / "src/assets/kareero-mark.png").read_bytes(),
    })
    manifest = {"format": 2, "revision": rev, "version": version, "architecture": machine,
                "files": {name: {"sha256": digest(data), "bytes": len(data)} for name, data in contents.items()}}
    contents["release.json"] = (json.dumps(manifest, indent=2, sort_keys=True) + "\n").encode()
    contents["INSTALL.txt"] = ((HERE / "linux-install.txt").read_bytes().rstrip() + b"\n\n"
                              + (product / "src/assets/NOTICE.md").read_bytes())
    name = f"Kareero-{version}-linux-{machine}-{rev[:12]}"
    if local_letter_counter:
        notices = product / "src-tauri/native/local-letter-counter/NOTICE.txt"
        contents["INSTALL.txt"] += b"\n\n" + notices.read_bytes()
        name += "-local-letter-counter"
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


def verify_linux_package_program(binary, product, rev, enabled):
    expected = f"{rev} {'counter' if enabled else 'default'}"
    result = subprocess.run([binary, "--check-linux-package"], cwd=product,
                            check=True, stdout=subprocess.PIPE, text=True, timeout=10)
    if result.stdout.strip() != expected:
        raise ValueError(f"{binary.name} did not verify the expected Linux package identity ({expected}).")
    dynamic = output(["readelf", "--wide", "--dynamic", binary], product)
    if re.search(r"\((?:RPATH|RUNPATH)\)|Shared library: \[lib(?:llama|ggml|mtmd|cpp-httplib)", dynamic):
        raise ValueError(f"{binary.name} introduces an upstream counter library or a runtime search path.")


def build(product, dest, local_letter_counter_source=None):
    rev = revision(product)
    config_dir = product / "src-tauri"
    base = json.loads((config_dir / "tauri.conf.json").read_bytes())
    linux = sys.platform == "linux" and platform.machine() in ("aarch64", "x86_64")
    mac = sys.platform == "darwin" and platform.machine() == "arm64"
    if not linux and not mac:
        raise ValueError("Build on the named Linux or macOS target.")
    if local_letter_counter_source is not None and (not linux or platform.machine() != "aarch64"):
        raise ValueError("The optional local letter counter requires a native Linux ARM64 build.")
    env = os.environ.copy()
    if mac:
        env = {k: v for k, v in env.items() if not k.startswith("APPLE_")}
        env["APPLE_SIGNING_IDENTITY"] = "-"
    # A platform file may have appeared since the last cached build. Passing it explicitly
    # makes its configuration part of Cargo's tracked TAURI_CONFIG even on that first build.
    platform_file = config_dir / ("tauri.linux.conf.json" if linux else "tauri.macos.conf.json")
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
    if revision(product) != rev:
        raise RuntimeError("The product checkout changed during building.")
    dest.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix=".package-", dir=dest) as stage:
        if linux:
            archive = linux_archive(product, programs, Path(stage), rev, version,
                                    local_letter_counter=local_letter_counter_source is not None)
        else:
            archive = mac_archive(product, programs, Path(stage), rev, version,
                                  overlay.get("identifier", base["identifier"]))
        final = dest / archive.name
        os.link(archive, final)
    print(json.dumps({"product": rev, "platform": platform.platform(), "package": str(final),
                      "bytes": final.stat().st_size, "sha256": digest(final.read_bytes())}))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--product", required=True, type=Path)
    parser.add_argument("--output", required=True, type=Path)
    parser.add_argument("--local-letter-counter-source", type=Path,
                        help="build the static counter from the pinned llama.cpp repository on Linux ARM64")
    args = parser.parse_args()
    build(args.product.resolve(), args.output.resolve(),
          args.local_letter_counter_source.resolve() if args.local_letter_counter_source else None)
