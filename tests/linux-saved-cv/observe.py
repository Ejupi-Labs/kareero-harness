"""Independent, bounded observation of the isolated synthetic native test suite."""

import argparse
from contextlib import contextmanager
from dataclasses import dataclass
import hashlib
import json
import os
from pathlib import Path
import pwd
import re
import selectors
import socket
import sqlite3
import stat
import subprocess
import sys
import time
from typing import NamedTuple
import uuid

from case_results import CASES, require_parent_result
from native_scope import native_handle


SCOPE_ROOT = Path("/kareero-cv-scope")
SCOPE_PREFIX = ".kareero-workspace-birth-test-"
BIRTH = "configuration/saved-cv-inspection-workspace-ownership"
CONTROL = "configuration/saved-cv-materials"
WORKSPACE = "data/com.ejupilabs.kareero"
MATERIALS = WORKSPACE + "/campaign-reviewed-materials.sqlite3"
DOCUMENTS = WORKSPACE + "/career-documents.sqlite3"
ORIGIN = ("origin-reserved.json", "origin-settled.json")
PHASES = ("reserved.json", "claimed.json", "completed.json")
INTERRUPTIONS = (
    "BeforeStoreReservation", "ReservedStore", "CreatedStore", "InitializedStore",
    "StoreSettled", "BeforeClaim", "ReservedClaim", "PendingCommit", "Committed",
    "Claimed", "Imported", "Completed",
)
CHANGES = (
    "another-file", "copied-publication", "missing-publication", "altered-claim", "no-origin",
)
BIRTH_SELECTOR = "applicant_enrollment_bootstrap::linux::anchor::workspace_birth::tests::"
MATERIALS_SELECTOR = "campaign_materials::draft_order::tests::original_processes::"
MAX_OUTPUT = 2 * 1024 * 1024
MAX_INVENTORY_BYTES = 64 * 1024 * 1024
ZERO_DIGEST = "0" * 64
GATE_NAME = re.compile(r"([1-9][0-9]{0,8})-(start|done)\.(ready|go)")
ROLE = re.compile(r"[A-Za-z0-9/_-]{1,80}")
DIGEST = re.compile(r"[0-9a-f]{64}")


class Refusal(Exception):
    """The sole diagnostic value is a fixed public refusal category."""


def require(condition, category):
    if not condition:
        raise Refusal(category)


def digest(value):
    return hashlib.sha256(value).hexdigest()


def canonical_uuid(value):
    try:
        parsed = uuid.UUID(value)
        return parsed.version == 4 and str(parsed) == value
    except (ValueError, AttributeError, TypeError):
        return False


def unique_fields(pairs):
    result = {}
    for key, value in pairs:
        require(key not in result, "DISK")
        result[key] = value
    return result


def closed_json(raw):
    value = json.loads(raw, object_pairs_hook=unique_fields)
    require(isinstance(value, (dict, list)), "DISK")
    return value


def decode_gate(raw):
    try:
        role, scope, tail = raw.decode("ascii").split("\n")
    except (ValueError, UnicodeError):
        raise Refusal("ACTOR") from None
    require(not tail and ROLE.fullmatch(role) and canonical_uuid(scope), "ACTOR")
    return role, scope


@dataclass(frozen=True)
class Expected:
    phase: str
    role: str
    group: int
    actor: int


def activity_for(case):
    events = []
    actor = 0

    def start(role, group=0):
        nonlocal actor
        actor += 1
        events.append(Expected("start", role, group, actor))
        return events[-1]

    def finish(event):
        events.append(Expected("done", event.role, event.group, event.actor))

    def child(role, group=0):
        finish(start(role, group))

    if case == "prospective_birth_and_cold_verification":
        for role in ("birth/create", "birth/verify", "birth/create", "birth/verify"):
            child(role)
    elif case == "materials_callback_holds_both_parents_and_refuses_observed_loss":
        child("birth/create")
        reader = start("birth/materials-read")
        child("birth/materials-read")
        child("birth/materials-write")
        finish(reader)
        writer = start("birth/materials-write")
        child("birth/materials-read")
        child("birth/materials-write")
        finish(writer)
        reader = start("birth/materials-read")
        finish(reader)
        child("birth/materials-read")
    elif case == "materials_callback_requires_complete_birth_and_unchanged_control_inventory":
        for group in range(3):
            if group:
                child("birth/create", group)
            child("birth/materials-read", group)
            child("birth/materials-write", group)
        for role in ("birth/create", "birth/materials-write", "birth/verify",
                     "birth/materials-read", "birth/verify", "birth/materials-write"):
            child(role, 3)
    elif case == "fresh_workspace_authority_is_issued_to_the_creator_and_requires_a_writer":
        modes = ("writer", "reader", "lost_database", "lost_sidecar", "lost_control", "unrelated_file")
        for group, mode in enumerate(modes):
            child("fresh/" + mode, group)
            child("birth/verify", group)
    elif case == "campaign_and_panta_retain_each_original_across_new_processes":
        for group, route in enumerate(("campaign", "panta")):
            child("create/" + route, group)
            child("recover/first", group)
            child("recover/again", group)
    elif case == "earlier_files_and_an_exclusive_create_winner_do_not_become_originals":
        for group, mode in enumerate(("empty", "earlier", "race")):
            child("create/" + mode, group)
            child("no-origin/first", group)
    elif case == "replacements_and_incomplete_records_stay_unconfirmed_after_restart":
        for group, change in enumerate(CHANGES):
            child("create/campaign", group)
            child("recover/before-change", group)
            child("replace/" + change, group)
            child("refuse/after-change", group)
    elif case == "interrupted_materials_do_not_publish_or_repair_their_own_evidence":
        for group, milestone in enumerate(INTERRUPTIONS):
            start("create/" + milestone, group)
            child("after-loss/" + milestone, group)
            child("after-loss/" + milestone, group)
    else:
        raise Refusal("SEQUENCE")
    return events


class Activity:
    def __init__(self, expected):
        self.expected = expected
        self.position = 0
        self.scopes = {}
        self.pids = {}
        self.completed = set()

    def accept(self, phase, role, scope, pid):
        require(self.position < len(self.expected), "SEQUENCE")
        event = self.expected[self.position]
        require((phase, role) == (event.phase, event.role), "SEQUENCE")
        if event.group in self.scopes:
            require(self.scopes[event.group] == scope, "SEQUENCE")
        else:
            require(scope not in self.scopes.values(), "SEQUENCE")
        if phase == "start":
            require(pid not in self.pids.values(), "ACTOR")
            self.pids[event.actor] = pid
            self.scopes[event.group] = scope
        else:
            require(self.pids.get(event.actor) == pid and event.actor not in self.completed, "ACTOR")
            self.completed.add(event.actor)
        self.position += 1
        return event

    def finish(self):
        require(self.position == len(self.expected), "INCOMPLETE")
        expected_completed = {event.actor for event in self.expected if event.phase == "done"}
        require(self.completed == expected_completed, "INCOMPLETE")


class Entry(NamedTuple):
    directory: bool
    device: int
    inode: int
    mode: int
    links: int
    size: int
    sha256: str
    handle: tuple | None = None


def regular(path, uid, limit, expected_mode=0o600):
    descriptor = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK | os.O_CLOEXEC)
    meta = os.fstat(descriptor)
    if not (stat.S_ISREG(meta.st_mode) and meta.st_uid == uid and meta.st_nlink == 1
            and stat.S_IMODE(meta.st_mode) == expected_mode and 0 <= meta.st_size <= limit):
        os.close(descriptor)
        raise Refusal("DISK")
    return descriptor, meta


def read_private(path, uid, limit):
    descriptor, meta = regular(path, uid, limit)
    with os.fdopen(descriptor, "rb") as stream:
        raw = stream.read(limit + 1)
        require(len(raw) == meta.st_size and os.fstat(stream.fileno()).st_ino == meta.st_ino, "DISK")
    return raw


def file_digest(path, uid, limit):
    descriptor, meta = regular(path, uid, limit)
    with os.fdopen(descriptor, "rb") as stream:
        result = hashlib.sha256()
        total = 0
        while block := stream.read(64 * 1024):
            total += len(block)
            require(total <= limit, "LIMIT")
            result.update(block)
        require(total == meta.st_size, "DISK")
        current = os.fstat(stream.fileno())
        require((current.st_dev, current.st_ino, current.st_size) ==
                (meta.st_dev, meta.st_ino, meta.st_size), "DISK")
    return meta, result.hexdigest()


def snapshot(root, uid, physical=False):
    """Read only bounded private fixture leaves, including inode and byte identity."""
    inventory = {}
    total = 0

    def visit(path, key, depth):
        nonlocal total
        require(depth <= 8 and len(inventory) < 160, "LIMIT")
        meta = path.lstat()
        directory = stat.S_ISDIR(meta.st_mode)
        require(meta.st_uid == uid and not stat.S_ISLNK(meta.st_mode), "DISK")
        mode = stat.S_IMODE(meta.st_mode)
        native = None
        if physical:
            descriptor = os.open(path, os.O_PATH | os.O_NOFOLLOW | os.O_CLOEXEC)
            try:
                device, inode, kind, handle = native_handle(descriptor)
                require((device, inode) == (meta.st_dev, meta.st_ino), "DISK")
                native = kind, handle
            finally:
                os.close(descriptor)
        if directory:
            require(mode == 0o700, "DISK")
            inventory[key] = Entry(True, meta.st_dev, meta.st_ino, mode, meta.st_nlink, 0, "", native)
            for child in sorted(path.iterdir()):
                require(len(child.name) <= 128 and child.name not in (".", ".."), "DISK")
                visit(child, key + "/" + child.name if key else child.name, depth + 1)
        else:
            require(stat.S_ISREG(meta.st_mode), "DISK")
            require(total + meta.st_size <= MAX_INVENTORY_BYTES, "LIMIT")
            opened, sha = file_digest(path, uid, MAX_INVENTORY_BYTES - total)
            require((opened.st_dev, opened.st_ino) == (meta.st_dev, meta.st_ino), "DISK")
            total += meta.st_size
            inventory[key] = Entry(False, meta.st_dev, meta.st_ino, mode, meta.st_nlink, meta.st_size, sha, native)

    visit(root, "", 0)
    return inventory


def direct(inventory, directory):
    prefix = directory + "/"
    return {name[len(prefix):] for name in inventory if name.startswith(prefix)
            and "/" not in name[len(prefix):]}


def witness_matches(witness, entry):
    require(set(witness) == {"device", "inode", "handle_type", "handle"}, "DISK")
    require((witness["device"], witness["inode"]) == (entry.device, entry.inode)
            and type(witness["handle_type"]) is int and isinstance(witness["handle"], list)
            and 0 < len(witness["handle"]) <= 128
            and all(type(value) is int and 0 <= value <= 255 for value in witness["handle"])
            and entry.handle == (witness["handle_type"], bytes(witness["handle"])), "DISK")


def frames(raw, count):
    require(len(raw) <= 16404, "DISK")
    result = []
    while raw:
        require(len(raw) >= 10 and re.fullmatch(rb"[0-9a-f]{8}\n", raw[:9]), "DISK")
        length = int(raw[:8], 16)
        end = length + 9
        require(0 < length <= 8192 and raw[end:end + 1] == b"\n", "DISK")
        result.append((closed_json(raw[9:end]), raw[:end + 1]))
        require(len(result) <= count, "DISK")
        raw = raw[end + 1:]
    require(len(result) == count, "DISK")
    return result


def birth_state(root, inventory, uid, count=(2, 2)):
    require(direct(inventory, BIRTH) == {"workspace-chain.log", "workspace-terminal.log", "workspace-origin.json"}, "DISK")
    chain_leaf = BIRTH + "/workspace-chain.log"
    terminal_leaf = BIRTH + "/workspace-terminal.log"
    origin_leaf = BIRTH + "/workspace-origin.json"
    origin = closed_json(read_private(root / origin_leaf, uid, 8192))
    chain_raw = read_private(root / chain_leaf, uid, 16404)
    terminal_raw = read_private(root / terminal_leaf, uid, 16404)
    chain = frames(chain_raw, count[0])
    terminal = frames(terminal_raw, count[1])
    require(origin["version"] == 1 and origin["purpose"] == "saved-cv-inspection-workspace-birth"
            and origin["accountUid"] == uid and canonical_uuid(origin["operationId"])
            and origin["workspacePath"] == str(root / WORKSPACE)
            and origin["birthDigest"] == digest(chain[0][1]), "DISK")
    for key, leaf in (("configParent", "configuration"), ("dataParent", "data"),
                      ("controlDirectory", BIRTH), ("chainFile", chain_leaf), ("terminalFile", terminal_leaf)):
        witness_matches(origin[key], inventory[leaf])
    for records in (chain, terminal):
        for index, (record, _) in enumerate(records):
            previous = ZERO_DIGEST if index == 0 else digest(records[index - 1][1])
            require(record["version"] == 1 and record["purpose"] == origin["purpose"]
                    and record["operationId"] == origin["operationId"] and record["ordinal"] == index
                    and record["previousDigest"] == previous
                    and record["phase"] == ("birth_reserved" if index == 0 else "birth_settled"), "DISK")
            if index == 0:
                require(record["workspace"] is None, "DISK")
            else:
                witness_matches(record["workspace"], inventory[WORKSPACE])
    for index, (record, _) in enumerate(terminal):
        chain_prefix = b"".join(frame for _, frame in chain[:index + 1])
        require(record["birthDigest"] == origin["birthDigest"]
                and record["chainLength"] == len(chain_prefix)
                and record["chainDigest"] == digest(chain_prefix), "DISK")
        if index == 0:
            require(record["originFile"] is None, "DISK")
        else:
            witness_matches(record["originFile"], inventory[origin_leaf])
    return {
        "scope": root.name.removeprefix(SCOPE_PREFIX), "accountUid": uid,
        "operationId": origin["operationId"], "birthDigest": origin["birthDigest"],
        "chainDigest": digest(chain_raw), "terminalDigest": digest(terminal_raw),
    }


def publication(root, inventory, uid, leaf, kind, birth, predecessor=None):
    raw = read_private(root / leaf, uid, 16384)
    record = closed_json(raw)
    require(set(record) == {"version", "purpose", "workspace", "control", "witness", "predecessor", "phase"}
            and record["version"] == 1 and record["purpose"] == "saved-cv-materials-original-export"
            and record["phase"]["phase"] == kind and DIGEST.fullmatch(record["predecessor"]), "DISK")
    if predecessor is not None:
        require(record["predecessor"] == predecessor, "DISK")
    witness_matches(record["control"], inventory[CONTROL])
    witness_matches(record["witness"], inventory[leaf])
    workspace = record["workspace"]
    require(all(workspace[key] == value for key, value in birth.items()), "DISK")
    for key, name in (("configParent", "configuration"), ("dataParent", "data"), ("control", BIRTH),
                      ("chain", BIRTH + "/workspace-chain.log"), ("terminal", BIRTH + "/workspace-terminal.log"),
                      ("origin", BIRTH + "/workspace-origin.json"), ("workspace", WORKSPACE)):
        witness_matches(workspace[key], inventory[name])
    return record["phase"], digest(raw), record["predecessor"]


def evidence_records(root, inventory, uid, origin_count, operation_prefixes):
    """Check every admitted record and its real on-disk predecessor and witness."""
    birth = birth_state(root, inventory, uid)
    if not origin_count:
        require(CONTROL not in inventory and not operation_prefixes, "DISK")
        return {}
    entries = direct(inventory, CONTROL)
    operations = entries - set(ORIGIN[:origin_count])
    require(entries == operations | set(ORIGIN[:origin_count])
            and len(operations) == len(operation_prefixes)
            and all(canonical_uuid(operation) for operation in operations), "DISK")
    reserved, head, _ = publication(root, inventory, uid, CONTROL + "/" + ORIGIN[0],
                                    "origin_reserved", birth, ZERO_DIGEST)
    require(set(reserved) == {"phase", "operation"} and canonical_uuid(reserved["operation"]), "DISK")
    if origin_count == 2:
        settled, head, _ = publication(root, inventory, uid, CONTROL + "/" + ORIGIN[1],
                                      "origin_settled", birth, head)
        require(set(settled) == {"phase", "operation", "store"}
                and reserved["operation"] == settled["operation"], "DISK")
        witness_matches(settled["store"], inventory[MATERIALS])
    results = {}
    remaining = {}
    for operation in operations:
        directory = CONTROL + "/" + operation
        names = direct(inventory, directory)
        count = len(names)
        require(1 <= count <= 3 and names == set(PHASES[:count]), "DISK")
        prior = None
        binding = None
        for index, leaf in enumerate(PHASES[:count]):
            record, current, previous = publication(root, inventory, uid, directory + "/" + leaf,
                                                     "export_" + leaf.removesuffix(".json"), birth, prior)
            if index == 0:
                predecessor = previous
                binding = record["binding"]
                witness_matches(binding["store"], inventory[MATERIALS])
                witness_matches(binding["directory"], inventory[directory])
                require(binding["claim"]["review"]["operationId"] == operation, "DISK")
            else:
                require(record["binding"] == binding, "DISK")
            prior = current
        require(predecessor not in remaining, "DISK")
        remaining[predecessor] = operation, current, count, record
    counts = []
    while head in remaining:
        operation, head, count, record = remaining.pop(head)
        require(operation not in results, "DISK")
        counts.append(count)
        results[operation] = record
    require(not remaining and counts == list(operation_prefixes), "DISK")
    return results


@contextmanager
def reader(path, application_id):
    """Open the original settled database immutable and read-only; never recover it."""
    db = sqlite3.connect(path.as_uri() + "?mode=ro&immutable=1", uri=True)
    try:
        db.setlimit(sqlite3.SQLITE_LIMIT_LENGTH, 2 * 1024 * 1024)
        db.execute("PRAGMA query_only=ON")
        db.execute("PRAGMA trusted_schema=OFF")
        require(db.execute("PRAGMA application_id").fetchone() == (application_id,), "DISK")
        yield db
    finally:
        db.close()


def rows(db, statement, max_rows):
    found = db.execute(statement + " LIMIT " + str(max_rows + 1)).fetchall()
    require(len(found) <= max_rows, "COUNTS")
    return found


class Document(NamedTuple):
    operation: str
    token: str
    version: str
    filename: str
    format: str
    interpretation: str
    digest: str
    size: int
    content: bytes
    duplicate_of: str | None
    parent: str | None

    def receipt(self):
        return {"fileVersionId": self.version, "filename": self.filename, "format": self.format,
                "interpretation": self.interpretation, "contentDigest": self.digest,
                "byteLength": self.size, "duplicateOf": self.duplicate_of, "parentVersionId": self.parent}


def validate_documents(documents, operations):
    require(len(documents) == len(operations) == 4 and len(set(operations)) == 4, "COUNTS")
    require([doc.operation for doc in documents] == operations, "DISK")
    require(len({doc.version for doc in documents}) == len({doc.token for doc in documents}) == 4, "DISK")
    for doc in documents:
        require(all(canonical_uuid(value) for value in (doc.operation, doc.version, doc.token))
                and doc.filename == "CV variant.docx" and doc.format == "docx" and doc.interpretation == "document"
                and 0 < doc.size <= 512 * 1024 and len(doc.content) == doc.size
                and digest(doc.content) == doc.digest and doc.parent is None, "DISK")
    first, changed, restored, ordinary = documents
    require(first.content != changed.content and first.content == restored.content
            and changed.content == ordinary.content and first.duplicate_of is None and changed.duplicate_of is None
            and restored.duplicate_of == first.version and ordinary.duplicate_of == changed.version, "DISK")


def documents_on_disk(root, inventory):
    for suffix in ("-journal", "-wal", "-shm"):
        require(DOCUMENTS + suffix not in inventory, "DISK")
    if DOCUMENTS not in inventory:
        return [], []
    with reader(root / DOCUMENTS, 0x4B444F43) as db:
        documents = [Document(*row) for row in rows(db, "SELECT operation,token,version_id,filename,format,interpretation,digest,byte_length,bytes,duplicate_of,parent_version_id FROM document_versions ORDER BY rowid", 4)]
        origins = rows(db, "SELECT version_id,kind,review_operation,review_digest FROM document_origins ORDER BY review_operation", 4)
    return documents, origins


class Journey(NamedTuple):
    workspace: tuple
    materials: tuple
    goal: str
    draft: str
    operations: tuple
    versions: tuple
    tokens: tuple


def verify_claim_binding(claim, operation, draft, scope_raw, review, doc):
    _, goal, review_digest, draft_digest, token, material_raw, content, content_digest, attempted = review
    require(digest(material_raw.encode()) == draft_digest
            and digest(b"[" + material_raw.encode() + b',' + json.dumps(content_digest).encode() + b"]") == review_digest
            and digest(content) == content_digest and attempted == 1, "DISK")
    require(claim == {"goal": goal, "draft": draft,
                      "review": {"operationId": operation, "reviewDigest": review_digest},
                      "frozenSource": digest(b"[" + scope_raw.encode() + b"," + material_raw.encode() + b"]"),
                      "importToken": digest(token.encode()), "content": content_digest, "bytes": len(content)}, "DISK")
    if doc is not None:
        require((doc.operation, doc.token, doc.digest, doc.content) == (operation, token, content_digest, content), "DISK")


def journey(root, inventory, uid, route, *, certificates=None):
    require(all(MATERIALS + suffix not in inventory for suffix in ("-journal", "-wal", "-shm")), "DISK")
    if certificates is None:
        certificates = evidence_records(root, inventory, uid, 2, (3, 3, 3))
    with reader(root / MATERIALS, 0x4B434D54) as db:
        drafts = rows(db, "SELECT id,scope,root,head FROM cv_drafts", 1)
        revisions = rows(db, "SELECT operation,draft,ordinal,record FROM cv_draft_revisions ORDER BY ordinal", 4)
        claims = rows(db, "SELECT operation,draft,review_digest FROM cv_draft_file_claims", 4)
        reviews = rows(db, "SELECT operation,goal,review_digest,draft_digest,token,record,docx,content_digest,save_attempted FROM material_reviews WHERE save_attempted=1", 4)
    require(len(drafts) == 1 and len(revisions) == len(claims) == len(reviews) == 4, "COUNTS")
    draft, scope_raw, first, last = drafts[0]
    scope = closed_json(scope_raw)
    context = scope["context"]
    expected_route = "campaignId" if route == "campaign" else "pantaContextId"
    other_route = "pantaContextId" if route == "campaign" else "campaignId"
    goal = context["selection"]["goalId"]
    require(other_route not in context and canonical_uuid(context[expected_route])
            and canonical_uuid(goal) and canonical_uuid(draft), "DISK")
    operations = [row[0] for row in revisions]
    require((first, last) == (operations[0], operations[-1])
            and list(certificates) == operations[:3], "COUNTS")
    documents, origins = documents_on_disk(root, inventory)
    validate_documents(documents, operations)
    claim_map = {row[0]: row[1:] for row in claims}
    review_map = {row[0]: row for row in reviews}
    receipts = closed_json(read_private(root / WORKSPACE / "test-receipts.json", uid, 65536))
    require(len(receipts) == 4 and len(origins) == 4, "COUNTS")
    previous = None
    for index, (operation, draft_id, ordinal, record) in enumerate(revisions):
        revision = closed_json(record)
        review = review_map[operation]
        _, review_goal, review_digest, draft_digest, token, material_raw, content, content_digest, attempted = review
        doc = documents[index]
        receipt = receipts[index]
        operation_record = {"operationId": operation, "reviewDigest": review_digest}
        require(draft_id == draft and ordinal == index + 1 and revision["ordinal"] == ordinal
                and revision["operation"] == operation_record and revision["parent"] == previous
                and claim_map[operation] == (draft, review_digest) and review_goal == goal and attempted == 1,
                "DISK")
        require(digest(material_raw.encode()) == draft_digest
                and digest(b"[" + material_raw.encode() + b',' + json.dumps(content_digest).encode() + b"]") == review_digest
                and (doc.token, doc.content, doc.digest) == (token, content, content_digest), "DISK")
        require((doc.version, "generated", operation, review_digest) in origins
                and receipt == {"binding": {"scope": scope, "draftId": draft}, "revision": operation_record,
                                "document": doc.receipt(), "origin": {"kind": "generated", "review": operation_record}}, "DISK")
        if index < 3:
            evidence = certificates[operation]
            verify_claim_binding(evidence["binding"]["claim"], operation, draft, scope_raw, review, doc)
            file = evidence["file"]
            require(file["operation"] == operation and file["document"] == doc.receipt()
                    and DIGEST.fullmatch(file["savedLineage"]), "DISK")
        previous = operation_record
    workspace = inventory[WORKSPACE]
    materials = inventory[MATERIALS]
    return Journey((workspace.device, workspace.inode), (materials.device, materials.inode), goal, draft,
                   tuple(operations), tuple(doc.version for doc in documents), tuple(doc.token for doc in documents))


def unchanged(original, current):
    require(original == current, "DISK")


def distinct_journeys(journeys):
    require(len(journeys) == 2, "COUNTS")
    first, second = journeys
    for key in ("workspace", "materials", "goal", "draft"):
        require(getattr(first, key) != getattr(second, key), "DISK")
    for key in ("operations", "versions", "tokens"):
        require(len(set(getattr(first, key)) | set(getattr(second, key))) == 8, "DISK")


def earlier_store(root, inventory, uid, mode):
    evidence_records(root, inventory, uid, 1 if mode == "race" else 0, ())
    require(MATERIALS in inventory and DOCUMENTS not in inventory
            and all(MATERIALS + suffix not in inventory for suffix in ("-journal", "-wal", "-shm")), "DISK")
    if mode == "earlier":
        require(inventory[MATERIALS].size > 0, "DISK")
        with reader(root / MATERIALS, 0x4B434D54) as db:
            require(db.execute("SELECT count(*) FROM material_reviews").fetchone() == (0,), "COUNTS")
    else:
        require(inventory[MATERIALS].size == 0, "DISK")


def replacement(before, after, change, first_operation):
    target = CONTROL + "/" + first_operation + "/"
    changes = {name for name in set(before) | set(after) if before.get(name) != after.get(name)}
    if change == "another-file":
        previous = MATERIALS.removesuffix(".sqlite3") + ".prior"
        require(changes == {MATERIALS, previous} and before[MATERIALS] == after[previous]
                and before[MATERIALS].sha256 == after[MATERIALS].sha256
                and before[MATERIALS].inode != after[MATERIALS].inode, "DISK")
    elif change == "copied-publication":
        leaf = target + "completed.json"
        require(changes == {leaf} and before[leaf].sha256 == after[leaf].sha256
                and before[leaf].inode != after[leaf].inode, "DISK")
    elif change == "altered-claim":
        leaf = target + "claimed.json"
        require(changes == {leaf} and before[leaf].inode == after[leaf].inode
                and before[leaf].sha256 != after[leaf].sha256 and before[leaf].size == after[leaf].size, "DISK")
    else:
        leaf = CONTROL + "/origin-settled.json" if change == "no-origin" else target + "completed.json"
        require(changes == {leaf} and leaf in before and leaf not in after, "DISK")


def interruption(root, inventory, uid, milestone):
    index = INTERRUPTIONS.index(milestone)
    origin_count = 0 if index == 0 else (1 if index <= 3 else 2)
    prefix = () if index < 6 else ((1,) if index <= 8 else ((2,) if index <= 10 else (3,)))
    records = evidence_records(root, inventory, uid, origin_count, prefix)
    require((MATERIALS in inventory) == (index >= 2), "DISK")
    require((WORKSPACE + "/test-request.json" in inventory) == (index >= 5), "DISK")
    require(all(MATERIALS + suffix not in inventory for suffix in ("-wal", "-shm")), "DISK")
    journal = MATERIALS + "-journal"
    # PendingCommit can leave a rollback journal. Observe it independently before
    # reading the untouched main image. A durable/hot journal is inconclusive.
    if index == 7:
        require(journal in inventory and inventory[journal].size >= 28, "DISK")
        raw = read_private(root / journal, uid, MAX_INVENTORY_BYTES)
        require(raw[:8] == b"\x00" * 8, "INCOMPLETE")
    else:
        require(journal not in inventory, "DISK")
    if index == 2:
        require(inventory[MATERIALS].size == 0, "DISK")
    if index >= 3:
        require(inventory[MATERIALS].size > 0, "DISK")
        with reader(root / MATERIALS, 0x4B434D54) as db:
            reviews = rows(db, "SELECT operation,goal,review_digest,draft_digest,token,record,docx,content_digest,save_attempted FROM material_reviews", 1)
            has_claims = bool(db.execute("SELECT 1 FROM sqlite_schema WHERE type='table' AND name='cv_draft_file_claims'").fetchone())
            claims = rows(db, "SELECT operation,draft,review_digest FROM cv_draft_file_claims", 1) if has_claims else []
        require(len(reviews) == int(index >= 5) and len(claims) == int(index >= 8), "COUNTS")
        if reviews:
            require(reviews[0][-1] == int(index >= 8), "COUNTS")
            request = closed_json(read_private(root / WORKSPACE / "test-request.json", uid, 65536))
            operation = request["revision"]["operationId"]
            require(reviews[0][0] == operation and reviews[0][2] == request["revision"]["reviewDigest"], "DISK")
            if claims:
                require(claims[0] == (operation, request["draftId"], request["revision"]["reviewDigest"]), "DISK")
            if records:
                require(set(records) == {operation}, "DISK")
                binding = records[operation]["binding"]["claim"]
                require(binding["draft"] == request["draftId"] and binding["review"] == request["revision"]
                        and binding["content"] == reviews[0][7] and binding["importToken"] == digest(reviews[0][4].encode()), "DISK")
    docs, origins = documents_on_disk(root, inventory)
    require(len(docs) == len(origins) == int(index >= 10), "COUNTS")
    if docs:
        document = docs[0]
        require((document.operation, document.token, document.content, document.digest) ==
                (reviews[0][0], reviews[0][4], reviews[0][6], reviews[0][7])
                and origins == [(document.version, "generated", document.operation, reviews[0][2])], "DISK")
        if index == 11:
            require(records[document.operation]["file"]["document"] == document.receipt(), "DISK")


def require_image(expected_identity, expected_digest, actual_identity, actual_digest):
    require(expected_identity == actual_identity and expected_digest == actual_digest, "IMAGE")


def installed_image(path, expected_digest):
    meta = path.lstat()
    require(stat.S_ISREG(meta.st_mode) and meta.st_uid == 0 and meta.st_nlink == 1
            and meta.st_mode & 0o6222 == 0 and meta.st_mode & 0o001
            and 0 < meta.st_size <= 2 * 1024 * 1024 * 1024, "IMAGE")
    with path.open("rb") as stream:
        header = stream.read(20)
        require(header[:6] == b"\x7fELF\x02\x01" and header[18:20] == b"\x3e\x00", "IMAGE")
        stream.seek(0)
        actual_digest = hashlib.file_digest(stream, "sha256").hexdigest()
    identity = meta.st_dev, meta.st_ino
    require_image(identity, expected_digest, identity, actual_digest)
    return identity


def process_credentials(proc, uid, gid, refusal="ISOLATION"):
    status = (proc / "status").read_text(encoding="ascii")
    require(len(status) <= 32768, "LIMIT")
    fields = dict(line.split(":", 1) for line in status.splitlines() if ":" in line)
    require(tuple(map(int, fields["Uid"].split())) == (uid,) * 4
            and tuple(map(int, fields["Gid"].split())) == (gid,) * 4
            and not fields["Groups"].split() and fields["NoNewPrivs"].strip() == "1"
            and all(int(fields[key].strip(), 16) == 0 for key in ("CapInh", "CapPrm", "CapEff", "CapBnd", "CapAmb")), refusal)
    return int(fields["PPid"].strip())


def scope_names(home):
    names = set()
    for child in home.iterdir():
        require(child.name.startswith(SCOPE_PREFIX) and canonical_uuid(child.name.removeprefix(SCOPE_PREFIX))
                and stat.S_ISDIR(child.lstat().st_mode), "DISK")
        names.add(child.name.removeprefix(SCOPE_PREFIX))
        require(len(names) <= 40, "LIMIT")
    return names


def private_directory(path, uid):
    meta = path.lstat()
    require(stat.S_ISDIR(meta.st_mode) and meta.st_uid == uid and stat.S_IMODE(meta.st_mode) == 0o700, "OBSERVER_PATHS")


def isolation(executable, home, gate, uid, gid):
    refusal = "OBSERVER_CREDENTIALS"
    try:
        require(os.getpid() == 1 and uid > 0 and gid > 0 and os.getresuid() == (uid,) * 3
                and os.getresgid() == (gid,) * 3 and not os.getgroups(), refusal)
        process_credentials(Path("/proc/self"), uid, gid, refusal)
        refusal = "OBSERVER_PATHS"
        require((executable, home, gate) == (SCOPE_ROOT / "test-image", SCOPE_ROOT / "home", SCOPE_ROOT / "observation"), refusal)
        parent = SCOPE_ROOT.lstat()
        require(stat.S_ISDIR(parent.st_mode) and parent.st_uid == 0 and parent.st_mode & 0o022 == 0, refusal)
        private_directory(home, uid)
        private_directory(gate, uid)
        refusal = "OBSERVER_ACCOUNT"
        account = pwd.getpwuid(uid)
        require(account.pw_dir == str(home) and account.pw_uid == uid and account.pw_gid == gid, refusal)
        refusal = "OBSERVER_NETWORK"
        require({name for _, name in socket.if_nameindex()} == {"lo"}, refusal)
        refusal = "OBSERVER_EMPTY"
        require(not list(home.iterdir()) and not list(gate.iterdir()), refusal)
        refusal = "OBSERVER_NAMESPACES"
        return {name: os.readlink(Path("/proc/self/ns") / name) for name in ("pid", "mnt", "net", "ipc")}
    except (OSError, ValueError, KeyError, TypeError):
        raise Refusal(refusal) from None


def process_identity(pid, parent, uid, gid, executable, identity, namespaces, args):
    proc = Path("/proc") / str(pid)
    require(process_credentials(proc, uid, gid) == parent, "ACTOR")
    require(all(os.readlink(proc / "ns" / name) == value for name, value in namespaces.items()), "ISOLATION")
    image = (proc / "exe").stat()
    require(stat.S_ISREG(image.st_mode) and (image.st_dev, image.st_ino) == identity
            and os.readlink(proc / "exe") == str(executable), "IMAGE")
    command = (proc / "cmdline").read_bytes()
    require(len(command) <= 4096 and command == b"\x00".join(os.fsencode(value) for value in (str(executable), *args)) + b"\x00", "ACTOR")
    start = (proc / "stat").read_text(encoding="ascii").rsplit(")", 1)[1].split()[19]
    require(start.isdigit() and int(start) > 0, "ACTOR")
    return pid, start


def actor_args(role):
    if role.startswith("birth/"):
        return ("--ignored", "--exact", BIRTH_SELECTOR + "controlled_actor", "--nocapture")
    if role.startswith("fresh/"):
        return ("--ignored", "--exact", BIRTH_SELECTOR + "materials_creator_actor", "--nocapture")
    return ("--exact", MATERIALS_SELECTOR + "controlled_actor", "--ignored", "--nocapture")


def exited(pid):
    return not (Path("/proc") / str(pid)).exists()


def cold_role(role):
    return role == "birth/verify" or role.split("/", 1)[0] in ("recover", "no-origin", "refuse", "after-loss")


def passive_role(role):
    return cold_role(role) or role == "birth/materials-read"


def create_gate_reply(gate, name):
    pending = gate / (name + ".pending")
    target = gate / name
    require(not target.exists(), "ACTOR")
    fd = os.open(pending, os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW | os.O_WRONLY, 0o600)
    with os.fdopen(fd, "wb") as stream:
        stream.write(b"go\n")
    os.rename(pending, target)


class ParentObservation:
    def __init__(self, executable, home, gate, uid, gid, identity, namespaces, selector):
        self.executable, self.home, self.gate = executable, home, gate
        self.uid, self.gid, self.identity, self.namespaces = uid, gid, identity, namespaces
        self.selector = selector
        self.case = selector.rsplit("::", 1)[1]
        self.activity = Activity(activity_for(self.case))
        self.materials_case = selector.startswith(MATERIALS_SELECTOR)
        self.before = {}
        self.final = {}
        self.actor_identities = {}
        self.interrupted = set()
        self.seen = set()
        self.journeys = {}
        self.earlier = set()
        self.replaced = set()
        self.losses = set()
        self.cold_reads = 0
        self.initial_scopes = scope_names(home)

    def root(self, scope):
        return self.home / (SCOPE_PREFIX + scope)

    def handle(self, process, path, pid, phase):
        descriptor, meta = regular(path, self.uid, 128)
        with os.fdopen(descriptor, "rb") as stream:
            raw = stream.read(129)
            complete = os.fstat(stream.fileno()).st_size == len(raw) == meta.st_size
        # Creation precedes the bounded write. A partial event never authorizes
        # an operation; only the full closed value can receive a reply.
        require(len(raw) <= 128, "ACTOR")
        if not complete or raw.count(b"\n") < 2:
            return
        role, scope = decode_gate(raw)
        require(scope not in self.initial_scopes, "SEQUENCE")
        actual_identity = process_identity(pid, process.pid, self.uid, self.gid, self.executable,
                                           self.identity, self.namespaces, actor_args(role))
        event = self.activity.accept(phase, role, scope, pid)
        if phase == "start":
            require(actual_identity not in self.actor_identities.values(), "ACTOR")
            require(all(exited(self.activity.pids[actor]) for actor in self.activity.completed), "ACTOR")
            self.actor_identities[event.actor] = actual_identity
        else:
            require(self.actor_identities[event.actor] == actual_identity, "ACTOR")
        root = self.root(scope)
        current = snapshot(root, self.uid, physical=True)
        if phase == "start":
            self.start(event, root, current)
        else:
            self.done(event, root, current)
        create_gate_reply(self.gate, path.name.removesuffix(".ready") + ".go")
        self.seen.add(path.name)

    def start(self, event, root, current):
        role, group = event.role, event.group
        if self.materials_case:
            if role.startswith("create/"):
                require(set(current) == {"", "configuration", "data"}, "DISK")
                if role.removeprefix("create/") in INTERRUPTIONS:
                    self.interrupted.add(event.actor)
            elif group in self.final:
                unchanged(self.final[group], current)
            if role.startswith("after-loss/") and group not in self.losses:
                interrupted = event.actor - 1
                require(interrupted in self.interrupted and exited(self.activity.pids[interrupted]), "ACTOR")
                interruption(root, current, self.uid, role.removeprefix("after-loss/"))
                self.losses.add(group)
            if role.startswith("replace/"):
                self.journeys[group] = journey(root, current, self.uid, "campaign")
            if role == "no-origin/first":
                prior = self.activity.expected[self.activity.position - 3]
                earlier_store(root, current, self.uid, prior.role.removeprefix("create/"))
                self.earlier.add(group)
        self.before[event.actor] = current

    def done(self, event, root, current):
        role, group = event.role, event.group
        previous = self.before.pop(event.actor)
        if passive_role(role):
            unchanged(previous, current)
        if cold_role(role):
            self.cold_reads += 1
        if role.startswith("replace/"):
            replacement(previous, current, role.removeprefix("replace/"), self.journeys[group].operations[0])
            self.replaced.add(group)
        if self.case == "prospective_birth_and_cold_verification" and event.actor == 3:
            unchanged(previous, current)
        if role == "birth/create" and self.case == "materials_callback_requires_complete_birth_and_unchanged_control_inventory":
            if group == 1:
                birth_state(root, current, self.uid, (1, 1))
                require(WORKSPACE not in current, "DISK")
            elif group == 2:
                birth_state(root, current, self.uid, (2, 1))
                require(WORKSPACE in current, "DISK")
        if role == "birth/verify" and self.case in ("prospective_birth_and_cold_verification", "fresh_workspace_authority_is_issued_to_the_creator_and_requires_a_writer"):
            birth_state(root, current, self.uid)
        self.final[group] = current

    def gates(self, process):
        pending = []
        for path in self.gate.iterdir():
            match = GATE_NAME.fullmatch(path.name)
            require(match is not None, "ACTOR")
            if match[3] == "ready" and path.name not in self.seen:
                pending.append((path, int(match[1]), match[2]))
            elif match[3] == "go":
                require(path.name.removesuffix(".go") + ".ready" in self.seen, "ACTOR")
        require(len(pending) <= 1, "SEQUENCE")
        if pending:
            self.handle(process, *pending[0])

    def finish(self):
        self.activity.finish()
        require(all(exited(pid) for pid in self.activity.pids.values()) and not list(self.gate.iterdir()), "ACTOR")
        require(scope_names(self.home) == self.initial_scopes | set(self.activity.scopes.values()), "COUNTS")
        require(set(self.before) == self.interrupted and self.interrupted.isdisjoint(self.activity.completed), "INCOMPLETE")
        for group, scope in self.activity.scopes.items():
            current = snapshot(self.root(scope), self.uid, physical=True)
            unchanged(self.final[group], current)
            if self.case == "campaign_and_panta_retain_each_original_across_new_processes":
                self.journeys[group] = journey(self.root(scope), current, self.uid, ("campaign", "panta")[group])
                unchanged(current, snapshot(self.root(scope), self.uid, physical=True))
        if self.case == "campaign_and_panta_retain_each_original_across_new_processes":
            distinct_journeys(list(self.journeys.values()))
        elif self.case == "earlier_files_and_an_exclusive_create_winner_do_not_become_originals":
            require(self.earlier == set(range(3)), "COUNTS")
        elif self.case == "replacements_and_incomplete_records_stay_unconfirmed_after_restart":
            require(self.replaced == set(range(len(CHANGES))), "COUNTS")
        elif self.case == "interrupted_materials_do_not_publish_or_repair_their_own_evidence":
            require(self.losses == set(range(len(INTERRUPTIONS))), "COUNTS")


def run_parent(observation):
    parent_args = ("--exact", observation.selector, "--ignored", "--test-threads=1", "--format", "pretty")
    process = subprocess.Popen((str(observation.executable), *parent_args), stdin=subprocess.DEVNULL,
                               stdout=subprocess.PIPE, stderr=subprocess.STDOUT, start_new_session=True,
                               cwd=SCOPE_ROOT,
                               env={"PATH": "/usr/bin:/bin", "LANG": "C", "LC_ALL": "C",
                                    "HOME": str(observation.home), "RUST_BACKTRACE": "0",
                                    "KAREERO_SAVED_CV_OBSERVE": "1"})
    output = bytearray()
    deadline = time.monotonic() + 180
    parent_identity = None
    try:
        with selectors.DefaultSelector() as monitor:
            os.set_blocking(process.stdout.fileno(), False)
            monitor.register(process.stdout, selectors.EVENT_READ)
            while process.poll() is None or monitor.get_map():
                require(time.monotonic() < deadline, "LIMIT")
                if parent_identity is None and process.poll() is None:
                    parent_identity = process_identity(process.pid, os.getpid(), observation.uid,
                                                       observation.gid, observation.executable, observation.identity,
                                                       observation.namespaces, parent_args)
                if process.poll() is None:
                    observation.gates(process)
                for key, _ in monitor.select(timeout=0.01):
                    block = os.read(key.fd, 65536)
                    if block:
                        output.extend(block)
                        require(len(output) <= MAX_OUTPUT, "LIMIT")
                    else:
                        monitor.unregister(key.fileobj)
        require(parent_identity is not None, "PARENT")
        try:
            require_parent_result(bytes(output), observation.selector, process.returncode)
        except (ValueError, AssertionError):
            raise Refusal("PARENT") from None
        observation.finish()
    finally:
        process.stdout.close()
        if process.poll() is None or any(not exited(pid) for pid in observation.activity.pids.values()):
            try:
                os.killpg(process.pid, 9)
            except ProcessLookupError:
                pass
        process.wait(timeout=5)


PUBLICATION_PREFIX = ".kareero-catalogue-"
PUBLICATION_COUNTS = (
    "ordinaryCases", "ordinaryActors", "ordinaryColdReads", "ordinaryInterruptions",
    "ordinaryColdConfirmed", "ordinaryMoves", "ordinarySyncBoundaries",
    "nativeChoiceCases", "nativeChoiceActors", "nativePreparations", "nativeDeclines",
    "nativeCompetitionRefusals", "nativePublications", "nativeColdConfirmed",
    "publishedSaveCases", "publishedSaveActors", "publishedSavePreparations", "publishedSavePublications",
    "publishedSavePublicationColdReads", "publishedSaveIssues", "publishedSaveColdReads",
    "publishedSaveQualifiedClaims", "publishedSaveOrdinaryClaims",
    "inspectionCases", "inspectionActors", "inspectionPreparations", "inspectionCancellations",
    "inspectionWithdrawals", "inspectionStaleRefusals", "inspectionGenerations", "inspectionSuppressedReplies",
    "inspectionReplayRefusals", "inspectionSettledPrepareRefusals", "inspectionColdActors", "inspectionInitialChecks",
    "inspectionHistoricalChecks", "inspectionUnwitnessedRefusals",
    "reservationCases", "reservationActors", "reservationWriterActors", "reservationWriterBaselines",
    "reservationWriterFirstRefusals", "reservationWriterGuardFirstBlocks", "reservationWriterAfterRelease",
    "reservationPeerRefusals", "reservationConfirmed", "reservationColdReads", "reservationEmptyReads",
    "reservationOriginalLockChecks", "reservationUnpublishedRows",
    "reservationPassageConfirmations", "reservationPassageReopens", "reservationPassageColdReads",
    "laterSaveCases", "laterSaveWriterActors", "laterSaveColdActors", "laterSaveReservationActors",
    "laterSavePreparations", "laterSaveDraftBaselines", "laterSavePublishedBaselines",
    "laterSaveWriterFirstMaterialsRefusals", "laterSaveWriterFirstOwnerRefusals",
    "laterSaveGuardFirstDraftBlocks", "laterSaveGuardFirstFallbackBlocks", "laterSaveDraftClaims", "laterSavePublishedClaims",
    "laterSaveAfterRelease", "laterSavePeerRefusals", "laterSaveColdReads", "laterSaveEmptyReads",
    "laterSaveReservationColdReads", "laterSaveUnpublishedRows", "laterSaveOriginalLockChecks",
    "reorderCases", "reorderWriterActors", "reorderInspectionActors", "reorderEarlierWriters", "reorderCurrentWriters",
    "reorderStages", "reorderCommittedEdits", "reorderBaselines", "reorderWriterFirstRefusals",
    "reorderGuardFirstSchemaBlocks", "reorderAfterRelease", "reorderEmptyReads", "reorderReservedReads",
    "reorderUnpublishedRows", "reorderLockChecks",
    "interruptedReservationCases", "interruptedReservationActors", "interruptedReservationColdReads",
    "interruptedReservationBeforeCommit", "interruptedReservationAfterCommit", "interruptedReservationBeforeReply",
    "interruptedReservationForceLoss", "interruptedReservationUnconfirmed", "interruptedReservationReserved",
)


def verify_retained(home, uid, retained, specimens, specimen_count=66):
    require(type(specimens) is set and len(specimens) == specimen_count, "ORDINARY_COUNTS")
    expected = {SCOPE_PREFIX + scope for scope in retained} | specimens
    for path in home.iterdir():
        require(path.name in expected, "ORDINARY_STATE")
        expected.remove(path.name)
    require(not expected, "ORDINARY_STATE")
    for name in specimens:
        require(name.startswith(PUBLICATION_PREFIX) and canonical_uuid(name.removeprefix(PUBLICATION_PREFIX)),
                "ORDINARY_STATE")
        private_directory(home / name, uid)
    for scope, inventory in retained.items():
        unchanged(inventory, snapshot(home / (SCOPE_PREFIX + scope), uid, physical=True))


def run(args, report, progress):
    import reorder_images

    namespaces = isolation(args.executable, args.home, args.gate, args.uid, args.gid)
    identity = installed_image(args.executable, args.digest)
    writer_images = reorder_images.checked_images(args.digest, identity)
    require(type(writer_images) is dict and set(writer_images) == {"earlier", "current"}, "IMAGE")
    args.reorder_images = dict(writer_images)
    report["earlierWriterSha256"] = writer_images["earlier"][2]
    report["currentWriterSha256"] = writer_images["current"][2]
    retained = {}
    for ordinal, selector in enumerate(CASES, 1):
        progress.mark("parent", ordinal)
        report["case"] = selector.rsplit("::", 1)[1]
        observed = ParentObservation(args.executable, args.home, args.gate, args.uid, args.gid,
                                     identity, namespaces, selector)
        run_parent(observed)
        report["parents"] += 1
        report["actors"] += len(observed.activity.pids)
        report["coldReads"] += observed.cold_reads
        if observed.case == "campaign_and_panta_retain_each_original_across_new_processes":
            report["successfulWorkspaces"] = len(observed.journeys)
            report["controlledClaims"] = 3 * len(observed.journeys)
            report["ordinaryClaims"] = len(observed.journeys)
        elif observed.case == "interrupted_materials_do_not_publish_or_repair_their_own_evidence":
            report["interruptionWorkspaces"] = len(observed.losses)
        for group, scope in observed.activity.scopes.items():
            require(scope not in retained, "COUNTS")
            retained[scope] = observed.final[group]
    require(scope_names(args.home) == set(retained), "COUNTS")
    for scope, inventory in retained.items():
        unchanged(inventory, snapshot(args.home / (SCOPE_PREFIX + scope), args.uid, physical=True))
    require((report["parents"], report["actors"], report["coldReads"], report["successfulWorkspaces"],
             report["controlledClaims"], report["ordinaryClaims"], report["interruptionWorkspaces"])
            == (8, 107, 51, 2, 6, 2, 12), "COUNTS")
    # Keep the original account proof intact before visiting separate ordinary XDG roots.
    report["case"] = "ORDINARY_PUBLICATION"
    import ordinary_publication
    specimens = ordinary_publication.run(args, identity, namespaces, report, progress)
    verify_retained(args.home, args.uid, retained, specimens, specimen_count=94)
    require(installed_image(args.executable, args.digest) == identity, "IMAGE")
    require(reorder_images.checked_images(args.digest, identity) == writer_images == args.reorder_images, "IMAGE")


def main():
    # Installed read-only controls also import this module. Only the complete
    # disposable native supervisor needs the separate timing helper.
    from visit_progress import VisitProgress, VisitTimeout

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--executable", type=Path, required=True)
    parser.add_argument("--home", type=Path, required=True)
    parser.add_argument("--gate", type=Path, required=True)
    parser.add_argument("--uid", type=int, required=True)
    parser.add_argument("--gid", type=int, required=True)
    parser.add_argument("--digest", required=True)
    args = parser.parse_args()
    report = {**dict.fromkeys(PUBLICATION_COUNTS, 0), "schema": "linux-saved-cv-v9", "outcome": "INCOMPLETE", "case": "SETUP", "refusal": "INCOMPLETE",
              "executableSha256": "", "earlierWriterSha256": "", "currentWriterSha256": "", "parents": 0, "actors": 0, "successfulWorkspaces": 0,
              "controlledClaims": 0, "ordinaryClaims": 0, "interruptionWorkspaces": 0, "coldReads": 0}
    progress = None
    exit_status = 1
    try:
        require(DIGEST.fullmatch(args.digest), "IMAGE")
        # The staged candidate identity was independently checked by the native
        # entry. Carry it on refusals even if our own observation cannot start.
        report["executableSha256"] = args.digest
        progress = VisitProgress(args.digest, sys.stderr)
        with progress:
            run(args, report, progress)
            report.update(outcome="PASS", case="COMPLETE", refusal="NONE")
            completed = json.dumps(report, sort_keys=True, separators=(",", ":"))
            progress.complete()
            print(completed, flush=True)
        return 0
    except VisitTimeout:
        report["refusal"] = "LIMIT"
        exit_status = 124
    except Refusal as error:
        report["refusal"] = error.args[0]
    except Exception:
        report["refusal"] = "INCOMPLETE"
    if progress is not None and progress.timed_out:
        # An interrupted actor cleanup cannot hide the active group limit.
        report["refusal"] = "LIMIT"
        exit_status = 124
    report["outcome"] = "INCOMPLETE"
    print(json.dumps(report, sort_keys=True, separators=(",", ":")), flush=True)
    return exit_status


if __name__ == "__main__":
    raise SystemExit(main())
