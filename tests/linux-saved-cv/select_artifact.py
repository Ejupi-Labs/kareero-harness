"""Select the sole native library-test ELF from locked Cargo build output."""

import hashlib
import json
from pathlib import Path
import re
import stat
import sys


MAX_RECORDS = 100000
MAX_LINE = 16 * 1024 * 1024


def image_digest(path: Path) -> str:
    return _image_digest(path, 62)


def arm64_image_digest(path: Path) -> str:
    return _image_digest(path, 183)


def _image_digest(path: Path, machine: int) -> str:
    info = path.lstat()
    if not stat.S_ISREG(info.st_mode) or not info.st_mode & stat.S_IXUSR:
        raise ValueError("artifact is not an executable regular file")
    with path.open("rb") as image:
        header = image.read(64)
        if (
            len(header) != 64
            or header[:7] != b"\x7fELF\x02\x01\x01"
            or int.from_bytes(header[16:18], "little") not in (2, 3)
            or int.from_bytes(header[18:20], "little") != machine
            or header[20:24] != b"\x01\x00\x00\x00"
            or int.from_bytes(header[52:54], "little") != 64
        ):
            raise ValueError("wrong ELF architecture or image type")
        digest = hashlib.sha256(header)
        for block in iter(lambda: image.read(1024 * 1024), b""):
            digest.update(block)
    return digest.hexdigest()


def select_artifact(metadata, records, manifest: Path, target_dir: Path):
    return _select_artifact(metadata, records, manifest, target_dir, arm64=False)


def select_arm64_artifact(metadata, records, manifest: Path, target_dir: Path):
    return _select_artifact(metadata, records, manifest, target_dir, arm64=True)


def select_v9_artifact(metadata, records, manifest: Path, target_dir: Path):
    return _select_artifact(metadata, records, manifest, target_dir, arm64=False, checked_opt_level="2")


def select_confirmed_artifact(metadata, records, manifest: Path, target_dir: Path):
    return _select_artifact(metadata, records, manifest, target_dir, arm64=False, checked_opt_level="1")


def _select_artifact(metadata, records, manifest: Path, target_dir: Path, *, arm64: bool, checked_opt_level: str | None = None):
    manifest = manifest.resolve()
    target_dir = target_dir.resolve()
    expected_dir = target_dir / "debug/deps"
    if metadata["target_directory"] != str(target_dir):
        raise ValueError("unexpected Cargo target directory")
    package, = (entry for entry in metadata["packages"] if entry["manifest_path"] == str(manifest))
    expected_package = package["id"]
    if package["name"] != "kareero" or expected_package not in metadata["workspace_members"]:
        raise ValueError("unexpected Cargo package")
    expected_kind = {"staticlib", "cdylib", "rlib"}
    expected_target, = (entry for entry in package["targets"] if entry["name"] == "kareero_lib")
    if (
        set(expected_target["kind"]) not in ({"lib"}, expected_kind)
        or set(expected_target["crate_types"]) != expected_kind
        or expected_target["src_path"] != str(manifest.parent / "src/lib.rs")
        or expected_target["test"] is not True
    ):
        raise ValueError("unexpected Cargo library target")
    candidates = []
    finished = False
    for number, line in enumerate(records, 1):
        if finished or number > MAX_RECORDS or len(line) > MAX_LINE:
            raise ValueError("unexpected or excessive Cargo output")
        entry = json.loads(line)
        reason = entry["reason"]
        if reason == "build-finished":
            if entry.get("success") is not True:
                raise ValueError("Cargo build failed")
            finished = True
        if reason != "compiler-artifact" or entry.get("profile", {}).get("test") is not True:
            continue
        target = entry.get("target", {})
        path = Path(entry.get("executable") or "")
        if (
            entry.get("package_id") != expected_package
            or entry.get("manifest_path") != str(manifest)
            or target.get("name") != "kareero_lib"
            or set(target.get("kind", ())) != set(expected_target["kind"])
            or set(target.get("crate_types", ())) != expected_kind
            or target.get("src_path") != str(manifest.parent / "src/lib.rs")
            or target.get("test") is not True
            or path.parent != expected_dir
            or not re.fullmatch(r"kareero_lib-[0-9a-f]{16}", path.name)
            or str(path) not in entry.get("filenames", ())
            or path.resolve() != path
        ):
            raise ValueError("unexpected Cargo test artifact")
        if arm64 and (entry.get("features") != [] or entry.get("fresh") is not False
                      or entry["profile"].get("debuginfo") not in (0, None)
                      or path.lstat().st_nlink != 1):
            raise ValueError("unexpected hosted build profile or linked test file")
        if checked_opt_level is not None and (
            entry["profile"].get("opt_level") != checked_opt_level
            or entry["profile"].get("debug_assertions") is not True
        ):
            raise ValueError("unexpected checked Cargo test profile")
        candidates.append(path)
    if not finished or len(candidates) != 1:
        raise ValueError("a unique successful Cargo test build is required")
    path = candidates[0]
    return path, (arm64_image_digest if arm64 else image_digest)(path)


def main():
    if len(sys.argv) == 5:
        select = select_artifact
    elif len(sys.argv) == 6 and sys.argv[5] == "--v9-current":
        select = select_v9_artifact
    elif len(sys.argv) == 6 and sys.argv[5] == "--confirmed-passages":
        select = select_confirmed_artifact
    else:
        return 1
    try:
        with open(sys.argv[1], encoding="utf-8") as metadata, open(sys.argv[2], encoding="utf-8") as messages:
            artifact, digest = select(json.load(metadata), messages, Path(sys.argv[3]), Path(sys.argv[4]))
    except (ValueError, KeyError, TypeError, OSError):
        return 1
    print(artifact)
    print(digest)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
