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
    expected = {
        ("individual", "accepted", "sent"), ("individual", "lost", "uncertain"),
        ("delegated", "accepted", "held"), ("delegated", "lost", "held"),
        ("future", "accepted", "connector_accepted"), ("future", "lost", "uncertain"),
    }
    observed = {(p["journey"], p["receiverMode"], p["result"]) for p in profiles}
    if len(profiles) != len(expected) or observed != expected:
        raise ValueError("Incomplete campaign journey evidence")
    if any(p.get("coldRequestCount") != 0 for p in profiles):
        raise ValueError("Campaign journey resumed receiver traffic after restart")
    for profile in profiles:
        if profile["journey"] != "delegated":
            continue
        if (profile.get("reason") != "mail_authority_unavailable"
                or any(profile.get(key) != 0 for key in ("used", "attemptCount", "historyClaimCount",
                                                         "deliveryClaimCount", "mailRequestCount"))
                or profile.get("requestCounts") != {
                    "POST /v1/responses": 1,
                    **{f"GET /v1/boards/synthetic/jobs/{posting}": 1 for posting in ("40", "41", "43")},
                }):
            raise ValueError("The ordinary finite mandate did not hold before mail activity")
    print(json.dumps(receipt, indent=2))
    if summary := os.environ.get("GITHUB_STEP_SUMMARY"):
        with open(summary, "a", encoding="utf-8") as file:
            print("### Controlled campaign applications on Windows ARM64\n", file=file)
            print(f"Native test executable SHA-256 `{receipt['binarySha256']}`\n", file=file)
            print("| Journey | Receiver scenario | Outcome | Held reason | Requests after restart |"
                  "\n| --- | --- | --- | --- | ---: |", file=file)
            for profile in profiles:
                print(f"| {profile['journey']} | {profile['receiverMode']} | {profile['result']} "
                      f"| {profile.get('reason') or '—'} | {profile['coldRequestCount']} |", file=file)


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
