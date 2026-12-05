"""Stage an opt-in Windows ARM64 libtest copy with its own embedded activation manifest."""
import argparse
import ctypes
import hashlib
import json
import os
import pathlib
import re
import shutil
import struct
import subprocess
from xml.etree import ElementTree


MANIFEST = pathlib.Path(__file__).with_name("windows-gui-test.manifest")
TEST = "gui_network_qualification::desktop: test"


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def sha(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def cargo_image(report):
    artifacts = []
    with report.open(encoding="utf-8-sig") as file:
        for line in file:
            row = json.loads(line)
            if (row.get("reason") == "compiler-artifact" and row["target"]["name"] == "kareero_lib" and
                    row["profile"]["test"] is True and row.get("executable")):
                require("gui-network-qualification" in row["features"], "expected opt-in GUI test build")
                artifacts.append(pathlib.Path(row["executable"]))
    require(len(artifacts) == 1, "expected exactly one native test image")
    return artifacts[0].resolve(strict=True)


def sdk_mt():
    root = pathlib.Path(os.environ["ProgramFiles(x86)"]) / "Windows Kits/10/bin"
    versions = sorted((p for p in root.iterdir() if re.fullmatch(r"[0-9]+(?:\.[0-9]+){3}", p.name)),
                      key=lambda p: tuple(map(int, p.name.split("."))), reverse=True)
    for version in versions:
        mt = version / "arm64/mt.exe"
        if mt.is_file():
            return mt
    raise ValueError("the ARM64 Windows SDK manifest tool is unavailable")


def has_manifest(path):
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    kernel.LoadLibraryExW.argtypes = [ctypes.c_wchar_p, ctypes.c_void_p, ctypes.c_ulong]
    kernel.LoadLibraryExW.restype = ctypes.c_void_p
    kernel.FindResourceW.argtypes = [ctypes.c_void_p, ctypes.c_void_p, ctypes.c_void_p]
    kernel.FindResourceW.restype = ctypes.c_void_p
    kernel.FreeLibrary.argtypes = [ctypes.c_void_p]
    handle = kernel.LoadLibraryExW(str(path), None, 2 | 32)  # datafile and resource image only
    if not handle:
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        if kernel.FindResourceW(handle, 1, 24):
            return True
        error = ctypes.get_last_error()
        if error not in (1812, 1813, 1814, 1815):
            raise ctypes.WinError(error)
        return False
    finally:
        kernel.FreeLibrary(handle)


def xml_contents(node):
    return node.tag, dict(node.attrib), (node.text or "").strip(), [xml_contents(child) for child in node]


def stage(source, destination, mt):
    require(os.name == "nt" and not destination.exists(), "fresh Windows staging directory required")
    with source.open("rb") as file:
        require(file.read(2) == b"MZ", "expected a PE")
        file.seek(60)
        file.seek(struct.unpack("<I", file.read(4))[0])
        require(file.read(6) == b"PE\0\0\x64\xaa", "expected an ARM64 PE")
    input_sha = sha(source)
    destination.mkdir()
    image = destination / "kareero-gui-libtest.exe"
    shutil.copyfile(source, image)
    require(sha(image) == input_sha, "copy differs from Cargo image")
    # Never overwrite an unknown manifest. Preserve an already-correct GUI resource.
    if not has_manifest(image):
        subprocess.run([mt, "-nologo", "-manifest", MANIFEST, "-outputresource:" + str(image) + ";#1"],
                       check=True, timeout=30, capture_output=True)
    extracted = destination / "embedded-manifest.xml"
    subprocess.run([mt, "-nologo", "-inputresource:" + str(image) + ";#1", "-out:" + str(extracted)],
                   check=True, timeout=30, capture_output=True)
    require(xml_contents(ElementTree.parse(extracted).getroot()) == xml_contents(ElementTree.parse(MANIFEST).getroot()),
            "embedded manifest differs from the versioned GUI manifest")
    listing = subprocess.run([image, "--list", "--format", "terse"], capture_output=True, timeout=30, check=True)
    require(listing.stdout.decode("utf-8").splitlines().count(TEST) == 1, "GUI test missing or ambiguous")
    require(sha(source) == input_sha, "Cargo image changed during staging")
    return {"inputSha256":input_sha, "stagedSha256":sha(image), "manifestSha256":sha(MANIFEST),
            "embeddedManifestSha256":sha(extracted), "resourceId":1, "listedTest":TEST}


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--cargo-report", type=pathlib.Path, required=True)
    parser.add_argument("--source-revision", required=True)
    parser.add_argument("--out", type=pathlib.Path, required=True)
    args = parser.parse_args()
    require(re.fullmatch("[a-f0-9]{40}", args.source_revision), "expected exact source revision")
    source = cargo_image(args.cargo_report)
    receipt = stage(source, args.out.resolve(), sdk_mt()) | {"sourceRevision":args.source_revision}
    (args.out / "gui-image.json").write_text(json.dumps(receipt), encoding="utf-8")
    print(json.dumps(receipt))
