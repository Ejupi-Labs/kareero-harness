"""Run the controlled campaign journeys with this Windows workspace's Cargo libtest."""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile


HERE = Path(__file__).resolve().parent
MANIFEST = HERE.parents[1] / "src-tauri" / "Cargo.toml"


def select_binary(metadata, artifacts, manifest):
    package, = (p for p in metadata["packages"] if Path(p["manifest_path"]) == manifest)
    target_dir = Path(metadata["target_directory"]).resolve(strict=True)
    matches = [
        Path(row["executable"]) for row in artifacts
        if row.get("reason") == "compiler-artifact" and row["package_id"] == package["id"]
        and row["profile"]["test"] is True and row["target"]["name"] == "kareero_lib"
        and bool({"lib", "rlib", "cdylib", "staticlib"}.intersection(row["target"]["kind"]))
        and Path(row["target"]["src_path"]) == manifest.parent / "src" / "lib.rs"
        and row.get("executable")
    ]
    if len(matches) != 1:
        raise ValueError(f"Expected one kareero_lib test executable from Cargo, found {len(matches)}")
    executable = matches[0].resolve(strict=True)
    if (not matches[0].is_absolute() or not executable.is_relative_to(target_dir)
            or executable.parent.name != "deps" or executable.parent.parent.name != "debug"
            or executable.suffix.lower() != ".exe"
            or not executable.is_file()):
        raise ValueError("Cargo reported an unexpected Windows test executable path")
    return executable


def report(receipt):
    profiles = receipt["profiles"]
    expected = {(scope, result) for scope, accepted in (
        ("individual", "sent"), ("delegated", "connector_accepted"), ("future", "connector_accepted")
    ) for result in (accepted, "uncertain")}
    if len(profiles) != len(expected) or {(p["journey"], p["result"]) for p in profiles} != expected:
        raise ValueError("Incomplete campaign journey evidence")
    print(json.dumps(receipt, indent=2))
    if summary := os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(summary, "a", encoding="utf-8") as file:
            print("### Controlled campaign applications on Windows ARM64\n", file=file)
            print(f"Native test executable SHA-256 `{receipt['binarySha256']}`\n", file=file)
            print("| Journey | Outcome | Requests after restart |\n| --- | --- | ---: |", file=file)
            for profile in profiles:
                print(f"| {profile['journey']} | {profile['result']} | {profile['coldRequestCount']} |", file=file)


def main():
    args = ["--manifest-path", str(MANIFEST), "--locked"]
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", *args, "--no-deps", "--format-version", "1"]))
    messages = subprocess.check_output(
        ["cargo", "test", *args, "--workspace", "--no-run", "--message-format=json-render-diagnostics"])
    binary = select_binary(metadata, map(json.loads, messages.splitlines()), MANIFEST)
    with tempfile.TemporaryDirectory(prefix="kareero-journey-report-") as directory:
        evidence = Path(directory) / "journeys.json"
        subprocess.run([sys.executable, "-B", str(HERE / "run_campaign_network.py"),
                        "--binary", str(binary), "--journey", "all", "--evidence", str(evidence)], check=True)
        report(json.loads(evidence.read_text(encoding="utf-8")))


if __name__ == "__main__":
    main()
