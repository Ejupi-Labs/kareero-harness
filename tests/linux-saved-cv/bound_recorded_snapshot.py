"""Independent first-snapshot and working-draft proofs for recorded inspections."""

from datetime import datetime
import re
import uuid

import observe
from ordinary_publication_records import canonical
import published_save_records as saved


WITNESS = "saved-cv-inspection-admission"
SNAPSHOT = "saved-cv-inspection.json"
TEMPORARY = "saved-cv-inspection-first.tmp"


def require(condition):
    observe.require(condition, "BOUND_RECORDED")


def digest(value):
    return observe.digest(canonical(value))


def valid_digest(value):
    return type(value) is str and observe.DIGEST.fullmatch(value) is not None


def exact(left, right):
    return canonical(left) == canonical(right)


def expected_snapshot(reservation):
    request = reservation["request"]
    attempt = {"operationId": request["operationId"], "intent": {"action": "start"},
               "id": reservation["attempt_id"], "requestedConfiguration": reservation["requested_configuration"],
               "stage": "admitted", "status": {"kind": "open"}, "textEvidence": None, "pages": None,
               "coverageCommitment": None, "position": None, "positionRevision": 0, "checks": [],
               "findings": [], "settlementRevision": 0, "decisions": [], "reservationDigest": digest(reservation)}
    return {"version": 2, "admissionWitness": reservation["store_witness"],
            "records": [{"binding": request["binding"], "attempts": [attempt]}]}


def verify_publication_row(head, rows, *, generation, reservation, phase, completion=None):
    operation = reservation["request"]["operationId"]
    version = reservation["request"]["binding"]["fileVersionId"]
    require(observe.canonical_uuid(generation) and len(rows) == 1
            and exact(head, ((1, generation, 1, operation),)))
    require(type(phase) is int and phase in (0, 1, 2) and (completion is None or phase == 2))
    value = {"generation": generation, "reservation": reservation, "legacy": None}
    if completion is not None:
        value["publicationCompletion"] = completion
    raw = canonical(value)
    require(0 < len(raw) <= 8192)
    require(exact(rows, ((1, operation, version, reservation["attempt_id"],
                           raw.decode("utf-8"), observe.digest(raw), phase),)))


def witness_shape(witness):
    return (type(witness) is dict and tuple(witness) == ("device", "inode", "handle_type", "handle")
            and type(witness["device"]) is int and witness["device"] >= 0
            and type(witness["inode"]) is int and witness["inode"] > 0
            and type(witness["handle_type"]) is int and -(2**31) <= witness["handle_type"] < 2**31
            and type(witness["handle"]) is list and 0 < len(witness["handle"]) <= 128
            and all(type(value) is int and 0 <= value <= 255 for value in witness["handle"]))


def verify_recorded_snapshot(head, rows, raw, witness_bytes, objects, *, generation, reservation):
    require(type(raw) is bytes and 0 < len(raw) <= 64 * 1024
            and type(witness_bytes) is bytes and len(witness_bytes) == 16
            and observe.canonical_uuid(reservation["store_witness"])
            and witness_bytes == uuid.UUID(reservation["store_witness"]).bytes)
    require(set(objects) == {WITNESS, SNAPSHOT} and all(witness_shape(value) for value in objects.values()))
    first, second = objects[WITNESS], objects[SNAPSHOT]
    require((first["device"], first["inode"]) != (second["device"], second["inode"])
            and raw == canonical(expected_snapshot(reservation)))
    hash_value = observe.digest(raw)
    completion = {"witness": first, "snapshot": second, "reservationDigest": digest(reservation),
                  "snapshotDigest": hash_value}
    verify_publication_row(head, rows, generation=generation, reservation=reservation, phase=2,
                           completion=completion)
    return hash_value


def process_identity(value):
    return type(value) is tuple and len(value) == 2 and all(type(item) is int and item > 0 for item in value)


def verify_publication_trace(route, actors, events, outcome, *, binding_digest, reservation_digest, deadline_ns):
    require(route in ("campaign", "panta") and set(actors) == {"publisher", "contender"}
            and all(process_identity(item) for item in actors.values())
            and len({item[0] for item in actors.values()}) == 2
            and valid_digest(binding_digest) and valid_digest(reservation_digest))
    publisher, contender = actors["publisher"], actors["contender"]

    def proof(step, process, **state):
        return {"step": step, "process": process, "bindingDigest": binding_digest,
                "reservationDigest": reservation_digest, **state}

    expected = (
        proof("publication-current", publisher),
        proof("publication-current", contender),
        proof("publication-held", publisher, held=True, phase=0),
        {"step": "publication-refused", "process": contender, "ledgerUnchanged": True},
        proof("publication-fenced", publisher, held=True, phase=1),
        proof("publication-witnessed", publisher, held=True, phase=1, witness=True),
        proof("publication-claimed", publisher, held=True, phase=2, witness=True),
        proof("publication-completed", publisher, held=True, phase=2, witness=True, snapshot=True,
              pairedRename=True, completion=True),
        proof("publication-before-reply", publisher, released=True, completion=True),
    )
    require(len(events) == len(expected))
    previous = -1
    for event, wanted in zip(events, expected):
        stamp = event.get("observed_ns")
        require(type(stamp) is int and previous < stamp < deadline_ns
                and exact({key: value for key, value in event.items() if key != "observed_ns"}, wanted))
        previous = stamp
    campaign = route == "campaign"
    require(exact(outcome, {"process": publisher, "group": publisher[0], "status": 0 if campaign else -9,
                            "retired": True, "answer": proof("publication-answered", publisher) if campaign else None}))


def verify_recorded_reads(samples, *, binding, reservation_digest, draft_before, draft_after):
    require(len(samples) == 2 and observe.canonical_uuid(draft_before) and observe.canonical_uuid(draft_after)
            and draft_before != draft_after and valid_digest(reservation_digest))
    processes = []
    response = {"state": "recorded", "binding": binding}
    for sample, draft in zip(samples, (draft_before, draft_after)):
        process = sample.get("process")
        require(process_identity(process) and process not in processes)
        expected = {"process": process, "retired": True, "unchanged": True, "draft": draft,
                    "entries": (("history", response), ("receipt", response)), "reservationDigest": reservation_digest}
        require(exact(sample, expected))
        processes.append(process)
    return 4


def read_value(raw):
    require(type(raw) is str)
    try:
        return observe.closed_json(raw)
    except (ValueError, UnicodeError, observe.Refusal):
        raise observe.Refusal("BOUND_RECORDED") from None


def added_row(before, after):
    require(len(after) == len(before) + 1 and tuple(after[:-1]) == tuple(before))
    return after[-1]


def verify_draft_stage(before, staged, route):
    require(route in ("campaign", "panta") and set(before) == set(staged)
            and all(staged[name] == rows for name, rows in before.items() if name != "cv_order_saves"))
    require(len(before["cv_drafts"]) == 1 and len(before["cv_draft_revisions"]) in (4, 5))
    draft, _, _, scope_raw, _, head = before["cv_drafts"][0]
    scope = read_value(scope_raw)
    require(("campaignId" if route == "campaign" else "pantaContextId") in scope["context"])
    parents = [row for row in before["cv_draft_revisions"] if row[0] == head]
    require(len(parents) == 1)
    parent = parents[0]
    require(tuple(parent[:3]) == (head, draft, len(before["cv_draft_revisions"])))
    revision = read_value(parent[3])
    pending = added_row(before["cv_order_saves"], staged["cv_order_saves"])
    admission, request, owner, raw_digest, raw, outcome = pending
    require(type(admission) is int and admission == parent[2] and observe.canonical_uuid(request)
            and all(request != row[1] for row in before["cv_order_saves"]) and owner == draft
            and observe.digest(raw.encode()) == raw_digest and read_value(outcome) == {"state": "pending"})
    require(exact(read_value(raw), {"binding": {"scope": scope, "draftId": draft}, "requestId": request,
                                    "parent": revision["operation"], "order": revision["order"][::-1],
                                    "intent": {"kind": "reorder"}}))
    return pending, scope, revision


def verify_draft_commit(before, staged, committed, route, *, sample='short'):
    saved.sample_facts(sample)
    require(sample == 'short' or route == 'campaign')
    pending, scope, parent = verify_draft_stage(before, staged, route)
    require(set(before) == set(committed) and committed["cv_draft_file_claims"] == before["cv_draft_file_claims"])
    old_draft = before["cv_drafts"][0]
    draft = old_draft[0]
    row = added_row(sorted(before["cv_draft_revisions"], key=lambda item: item[2]),
                    sorted(committed["cv_draft_revisions"], key=lambda item: item[2]))
    operation, owner, ordinal, raw = row
    require(observe.canonical_uuid(operation) and all(operation != old[0] for old in before["cv_draft_revisions"])
            and operation != pending[1] and owner == draft and type(ordinal) is int
            and ordinal == parent["ordinal"] + 1 and committed["cv_drafts"] == [(*old_draft[:-1], operation)])
    revision = read_value(raw)
    require(type(revision) is dict and set(revision) == {"operation", "parent", "ordinal", "author", "savedAt", "order"}
            and type(revision["ordinal"]) is int and revision["ordinal"] == ordinal
            and revision["parent"] == parent["operation"] and revision["order"] == parent["order"][::-1]
            and revision["author"] == parent["author"] and type(revision["savedAt"]) is str
            and re.fullmatch(r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d(?:\.\d{1,9})?Z", revision["savedAt"]))
    try:
        datetime.fromisoformat(revision["savedAt"].removesuffix("Z") + "+00:00")
    except ValueError:
        require(False)
    settled = added_row(before["cv_order_saves"], committed["cv_order_saves"])
    require(settled[:-1] == pending[:-1] and exact(read_value(settled[-1]), {"state": "committed", "revision": revision}))
    previous = [review for review in before["material_reviews"] if review[0] == old_draft[-1]]
    require(len(previous) == 1)
    old = previous[0]
    new_reviews = [review for review in committed["material_reviews"] if review not in before["material_reviews"]]
    require(len(new_reviews) == 1 and len(committed["material_reviews"]) == len(before["material_reviews"]) + 1
            and all(review in committed["material_reviews"] for review in before["material_reviews"]))
    key, goal, review_digest, raw_digest, token, review_raw, document, bytes_digest, attempted = new_reviews[0]
    require((key, goal, attempted) == (operation, old[1], 0) and type(attempted) is int
            and observe.canonical_uuid(token) and all(token != prior[4] and key != prior[0] for prior in before["material_reviews"])
            and type(document) is bytes and observe.digest(document) == bytes_digest
            and observe.digest(review_raw.encode()) == raw_digest)
    current, earlier = read_value(review_raw), read_value(old[5])
    require(type(current) is dict and set(current) == {"request", "eligibility", "source", "facts", "paragraphs"}
            and current["eligibility"] == earlier["eligibility"] and current["source"] == earlier["source"]
            and current["facts"] == earlier["facts"][::-1]
            and current["request"] == {**earlier["request"], "operationId": operation,
                                       "facts": earlier["request"]["facts"][::-1]}
            and current["request"]["selection"] == scope["context"]["selection"])
    require(tuple(fact['contribution'] for fact in current['facts']) ==
            saved.sample_facts(sample, reverse=ordinal % 2 == 0))
    words = saved.sample_words(sample, reverse=ordinal % 2 == 0)
    provenance = [{"kind": "opportunity"}]
    for fact in current["facts"]:
        provenance.extend([{"kind": "fact", "id": fact["id"], "revision": fact["revision"]}]
                          * len(fact["contribution"].splitlines()))
    require(current["paragraphs"] == [{"text": word, "provenance": source}
                                     for word, source in zip(words, provenance, strict=True)])
    saved.docx_words(document, words)
    require(review_digest == digest([current, bytes_digest])
            and exact(revision["operation"], {"operationId": operation, "reviewDigest": review_digest}))
    return operation, bytes_digest


def verify_draft_updates(before, steps, original_digest, route, *, sample='short'):
    saved.sample_facts(sample)
    require(sample == 'short' or route == 'campaign')
    require(len(steps) == 2 and len(before["cv_draft_revisions"]) == 4 and valid_digest(original_digest))
    old_head = before["cv_drafts"][0][-1]
    require(any(row[0] == old_head and row[7] != original_digest for row in before["material_reviews"]))
    original = [row for row in before["material_reviews"] if row[0] == before["cv_drafts"][0][-2]]
    require(len(original) == 1 and original[0][7] == original_digest and observe.digest(original[0][6]) == original_digest)
    first, intermediate = verify_draft_commit(before, *steps[0], route, sample=sample)
    second, final = verify_draft_commit(steps[0][1], *steps[1], route, sample=sample)
    require(intermediate == original_digest and final != original_digest and first != second)
    return first, second
