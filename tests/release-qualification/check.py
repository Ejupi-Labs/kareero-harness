"""Check private release receipts against a single committed assembly."""

import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import sys


# Values describe only bounded observations. Individual identities stay in private receipts.
CASES = {
    "returning-applicant": {
        "save-goal": ("desktop", {"goal": "id", "blank_aim": True}),
        "browser-send": ("paired-browser", {"operation": "id", "receipt": "id", "observation": "digest", "sends": 1}),
        "defer-cold": ("desktop", {"receipt": "id", "observation": "digest", "unassigned": True, "normal_close": True}),
        "link-cold": ("desktop", {"goal": "id", "receipt": "id", "observation": "digest", "links": 1, "normal_close": True}),
    },
    "career-change": {
        "confirm-employment": ("desktop", {"goal": "id", "fact": "digest", "normal_close": True}),
        "comparison-cold": ("desktop", {"goal": "id", "fact": "digest", "alternatives": 2, "distinct_sources": True, "kept_open": True, "normal_close": True}),
        "interrupted-search-cold": ("desktop", {"goal": "id", "attempt": "id", "cold_attempt": "id", "entries": 1, "stopped_before_outcome": True, "normal_close": True}),
    },
    "first-internship": {
        "failed-save-retry": ("desktop", {"goal": "id", "cold_goal": "id", "blank_aim": True, "title_retained": True, "failed_writes": 1, "confirmed_writes": 1, "normal_close": True}),
        "confirm-project-cold": ("desktop", {"goal": "id", "fact": "digest", "source_retained": True, "normal_close": True}),
        "empty-search-cold": ("desktop", {"goal": "id", "attempt": "id", "cold_attempt": "id", "matches": 0, "location_open": True, "normal_close": True}),
    },
    "local-model": {
        "nonempty-tool": ("desktop", {"goal": "id", "vacancy": "id", "fact": "digest", "matches": "positive", "tool_calls": 1, "visible_result": True, "result": "digest"}),
        "local-reply-cold": ("real-local-model", {"goal": "id", "vacancy": "id", "seen_result": "digest", "cold_result": "digest", "reply": "digest", "cold_reply": "digest", "useful_reply": True, "normal_close": True}),
    },
    "controlled-application": {
        "reviewed-packet": ("desktop", {"goal": "id", "vacancy": "id", "fact": "digest", "selected_evidence_bound": True, "packet": "digest", "resume_docx": "digest", "cover_docx": "digest", "attachments": 2, "preapproval_posts": 0}),
        "accepted-cold": ("controlled-desktop", {"goal": "id", "packet": "digest", "attempt": "id", "cold_attempt": "id", "receipt": "id", "cold_receipt": "id", "resume_docx": "digest", "cover_docx": "digest", "posts": 1, "claim_before_post": True, "normal_close": True}),
    },
    "response-loss": {
        "uncertain-cold": ("controlled-desktop", {"attempt": "id", "cold_attempt": "id", "posts": 1, "check_posts": 0, "cold_posts": 0, "uncertain_retained": True, "normal_close": True}),
    },
    "windows-standard-window": {
        "installed-window": ("installed-desktop", {"standard_user": True, "loaded_profile": True, "interactive_default": True, "installed_executable": True, "normal_close": True}),
    },
}
OPTIONAL = "windows-standard-window"
DIGEST = re.compile(r"[a-f0-9]{64}")
OID = re.compile(r"[a-f0-9]{40}")
IDENTITY = re.compile(r"[a-zA-Z0-9][a-zA-Z0-9_.-]{0,127}")


class InvalidCheck(Exception):
    """An invalid input or inconsistent claim, without private values."""


def require(condition, reason):
    if not condition:
        raise InvalidCheck(reason)


def exact_keys(value, keys, reason):
    require(isinstance(value, dict) and value.keys() == set(keys), reason)


def matching_text(pattern, value):
    return isinstance(value, str) and pattern.fullmatch(value) is not None


def json_object(pairs):
    result = dict(pairs)
    require(len(result) == len(pairs), "duplicate_json_key")
    return result


def read_json(path, expected_digest=None):
    with path.open("rb") as source:
        raw = source.read(1024 * 1024 + 1)
    require(len(raw) <= 1024 * 1024, "input_too_large")
    if expected_digest is not None:
        require(hashlib.sha256(raw).hexdigest() == expected_digest, "receipt_digest")
    return json.loads(raw, object_pairs_hook=json_object)


def pinned_path(directory, value, reason):
    exact_keys(value, ("path", "sha256"), reason)
    require(isinstance(value["path"], str) and bool(value["path"]), reason)
    require(matching_text(DIGEST, value["sha256"]), reason)
    path = directory / value["path"]
    require(path.is_file(), reason)
    return path, value["sha256"]


def verify_checkout(checkout, assembly):
    exact_keys(assembly, ("revision", "tree"), "assembly_shape")
    require(all(matching_text(OID, value) for value in assembly.values()), "assembly_shape")
    command = ["git", "-C", str(checkout)]
    verified = subprocess.run(
        [*command, "rev-parse", "HEAD", "HEAD^{tree}"], check=False,
        capture_output=True, text=True, timeout=15,
    )
    require(verified.returncode == 0 and verified.stdout.splitlines() == [assembly["revision"], assembly["tree"]], "checkout_mismatch")
    clean = subprocess.run([*command, "status", "--porcelain=v1", "--untracked-files=normal"], check=False, capture_output=True, timeout=15)
    require(clean.returncode == 0 and not clean.stdout, "checkout_modified")


def verified_fact(actual, expected):
    if expected == "id":
        return matching_text(IDENTITY, actual)
    if expected == "digest":
        return matching_text(DIGEST, actual)
    if expected == "positive":
        return type(actual) is int and actual > 0
    return type(actual) is type(expected) and actual == expected


def same_facts(stage_facts, *pairs):
    values = {stage_facts[step][field] for step, field in pairs if step in stage_facts}
    require(len(values) <= 1, "journey_identity_mismatch")


def verify_continuity(case, confirmed):
    if case == "returning-applicant":
        same_facts(confirmed, ("save-goal", "goal"), ("link-cold", "goal"))
        for field in ("receipt", "observation"):
            same_facts(confirmed, *((step, field) for step in ("browser-send", "defer-cold", "link-cold")))
    elif case == "career-change":
        same_facts(confirmed, *((step, "goal") for step in CASES[case]))
        same_facts(confirmed, ("confirm-employment", "fact"), ("comparison-cold", "fact"))
    elif case == "first-internship":
        same_facts(confirmed, *((step, "goal") for step in CASES[case]))
        same_facts(confirmed, ("failed-save-retry", "goal"), ("failed-save-retry", "cold_goal"))
    elif case == "local-model":
        same_facts(confirmed, *((step, "goal") for step in CASES[case]))
        same_facts(confirmed, ("nonempty-tool", "vacancy"), ("local-reply-cold", "vacancy"))
        same_facts(confirmed, ("nonempty-tool", "result"), ("local-reply-cold", "seen_result"),
                   ("local-reply-cold", "cold_result"))
        same_facts(confirmed, ("local-reply-cold", "reply"), ("local-reply-cold", "cold_reply"))
    elif case == "controlled-application":
        same_facts(confirmed, *((step, "goal") for step in CASES[case]))
        for field in ("packet", "resume_docx", "cover_docx"):
            same_facts(confirmed, ("reviewed-packet", field), ("accepted-cold", field))
        same_facts(confirmed, ("accepted-cold", "receipt"), ("accepted-cold", "cold_receipt"))
    for step, facts in confirmed.items():
        if "cold_attempt" in facts:
            same_facts(confirmed, (step, "attempt"), (step, "cold_attempt"))


def inspect_case(case, descriptor, tree, artifacts, directory):
    expected = CASES[case]
    if descriptor is None:
        return {step: "not-measured" for step in expected}, {}
    keys = ["desktop", "profile", "receipts"]
    if case == "returning-applicant":
        keys.append("companion")
    exact_keys(descriptor, keys, "journey_shape")
    require(matching_text(IDENTITY, descriptor["profile"]), "journey_shape")
    desktop = descriptor["desktop"]
    require(isinstance(desktop, str) and desktop in artifacts, "artifact_missing")
    if "companion" in descriptor:
        companion = descriptor["companion"]
        require(isinstance(companion, str) and companion in artifacts and companion != desktop, "companion_missing")
    receipts = descriptor["receipts"]
    require(isinstance(receipts, dict) and receipts.keys() <= expected.keys(), "receipt_step")
    confirmed, results = {}, {}
    for step, (method, fact_rules) in expected.items():
        if step not in receipts:
            results[step] = "not-measured"
            continue
        receipt = read_json(*pinned_path(directory, receipts[step], "receipt_digest"))
        exact_keys(receipt, ("step", "tree", "desktop_sha256", "companion_sha256", "profile", "method", "status", "facts"), "receipt_shape")
        companion_hash = artifacts[descriptor["companion"]] if method == "paired-browser" else None
        require(receipt["step"] == step and receipt["tree"] == tree and receipt["desktop_sha256"] == artifacts[desktop]
                and receipt["companion_sha256"] == companion_hash and receipt["profile"] == descriptor["profile"], "receipt_binding")
        require(receipt["method"] == method, "receipt_method")
        status = receipt["status"]
        require(status in ("pass", "failed", "incomplete"), "receipt_status")
        results[step] = status
        if status == "pass":
            facts = receipt["facts"]
            exact_keys(facts, fact_rules, "receipt_facts")
            require(all(verified_fact(facts[key], value) for key, value in fact_rules.items()), "receipt_facts")
            confirmed[step] = facts
    verify_continuity(case, confirmed)
    return results, confirmed


def qualify(checkout, matrix_path):
    manifest = read_json(matrix_path)
    exact_keys(manifest, ("version", "assembly", "artifacts", "journeys"), "matrix_shape")
    require(type(manifest["version"]) is int and manifest["version"] == 1, "matrix_version")
    verify_checkout(checkout, manifest["assembly"])
    artifacts = manifest["artifacts"]
    require(isinstance(artifacts, dict) and len(artifacts) <= 16, "artifacts_shape")
    for name, value in artifacts.items():
        require(matching_text(IDENTITY, name), "artifacts_shape")
        path, expected_digest = pinned_path(matrix_path.parent, value, "artifact_digest")
        with path.open("rb") as artifact:
            require(hashlib.file_digest(artifact, "sha256").hexdigest() == expected_digest, "artifact_digest")
    journeys = manifest["journeys"]
    require(isinstance(journeys, dict) and journeys.keys() <= CASES.keys(), "journeys_shape")
    require(all(isinstance(value, dict) and matching_text(IDENTITY, value.get("profile")) for value in journeys.values()), "journey_shape")
    require(len({value["profile"] for value in journeys.values()}) == len(journeys), "profile_reused")
    for case in ("controlled-application", "response-loss"):
        if case in journeys and "first-internship" in journeys:
            require(journeys[case].get("desktop") == journeys["first-internship"].get("desktop"), "continuation_build_changed")
    inspected = {
        case: inspect_case(case, journeys.get(case), manifest["assembly"]["tree"],
                           {name: value["sha256"] for name, value in artifacts.items()}, matrix_path.parent)
        for case in CASES
    }
    accepted = inspected["controlled-application"][1].get("accepted-cold")
    uncertain = inspected["response-loss"][1].get("uncertain-cold")
    if accepted is not None and uncertain is not None:
        require(accepted["attempt"] != uncertain["attempt"], "application_attempt_reused")
    observed = {case: result for case, (result, _) in inspected.items()}
    required = {status for case, steps in observed.items() if case != OPTIONAL for status in steps.values()}
    status = "failed" if "failed" in required else "pass" if required == {"pass"} else "incomplete"
    return {"status": status, "assembly": manifest["assembly"], "journeys": observed}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--checkout", required=True, type=Path, help="clean checkout of the tested assembly")
    parser.add_argument("--matrix", required=True, type=Path, help="private JSON with artifact and receipt references")
    args = parser.parse_args()
    try:
        result = qualify(args.checkout, args.matrix)
    except InvalidCheck as error:
        result = {"status": "invalid", "reason": str(error)}
    except (OSError, ValueError, subprocess.SubprocessError):
        result = {"status": "invalid", "reason": "input_unavailable"}
    print(json.dumps(result, indent=2))
    return {"pass": 0, "incomplete": 1, "failed": 2, "invalid": 2}[result["status"]]


if __name__ == "__main__":
    sys.exit(main())
