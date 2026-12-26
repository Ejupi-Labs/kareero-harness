"""Independent proofs for the original Word file's first bound reservation."""

from datetime import datetime, timedelta, timezone

import observe
from ordinary_publication_records import canonical


def require(condition):
    observe.require(condition, "BOUND_RESERVATION")


def decode(raw, limit):
    require(type(raw) is str and 0 < len(raw.encode("utf-8")) <= limit)
    try:
        value = observe.closed_json(raw)
    except (ValueError, UnicodeError, observe.Refusal):
        raise observe.Refusal("BOUND_RESERVATION") from None
    require(type(value) is dict)
    return value


def digest(value):
    return observe.digest(canonical(value))


def valid_digest(value):
    return isinstance(value, str) and observe.DIGEST.fullmatch(value) is not None


def verify_passages(head, rows, generation, binding, claims, lock, positions, *, prior=()):
    require(observe.canonical_uuid(generation) and len(rows) == 3 and len(claims) == 2
            and len(prior) <= len(rows) and tuple(rows[:len(prior)]) == tuple(prior))
    original, sibling = claims
    require(original["fileVersionId"] == binding["fileVersionId"]
            and sibling["fileVersionId"] != original["fileVersionId"]
            and original["ownerDigest"] == sibling["ownerDigest"]
            and original["bindingDigest"] == digest(["required-passages-binding-v1", binding]))
    require(set(positions) == {"name", "contact", "essential"})
    for choices in ([positions["name"]], positions["contact"], positions["essential"]):
        require(type(choices) is list and bool(choices)
                and all(type(position) is int and 2 <= position <= 64 for position in choices)
                and choices == sorted(set(choices)))
    previous = None
    seen = []
    for ordinal, (row, claim, revision) in enumerate(zip(rows, (sibling, original, original), (1, 1, 2)), 1):
        require(len(row) == 5)
        index, operation, version, raw, hash_value = row
        require(type(index) is int and index == ordinal and observe.canonical_uuid(operation)
                and operation not in seen and version == claim["fileVersionId"])
        value = decode(raw, 4096)
        confirmation = value.get("confirmation")
        require(type(confirmation) is dict)
        milliseconds = confirmation.get("confirmedAtMs")
        require(type(milliseconds) is int and 0 < milliseconds <= 253402300799999)
        expected = {"generation": generation, "ordinal": ordinal, "previousDigest": previous,
                    "lock": lock, "claim": claim, "confirmation": {"operation": operation,
                        "predecessor": seen[1] if revision == 2 else None,
                        "revision": revision, "positions": positions, "confirmedAtMs": milliseconds}}
        require(canonical(expected).decode("utf-8") == raw and observe.digest(raw.encode()) == hash_value)
        previous = hash_value
        seen.append(operation)
    require(len(head) == 1 and len(head[0]) == 4 and type(head[0][0]) is int and type(head[0][2]) is int
            and tuple(head[0]) == (1, generation, 3, previous))
    instant = datetime(1970, 1, 1, tzinfo=timezone.utc) + timedelta(milliseconds=milliseconds)
    refined_time = instant.isoformat(timespec="seconds").removesuffix("+00:00")
    fraction = f"{milliseconds % 1000:03d}".rstrip("0")
    native_time = refined_time + ("." + fraction if fraction else "") + "Z"
    roles = [("ApprovedName", positions["name"])]
    roles.extend(("ApprovedContact", ordinal) for ordinal in positions["contact"])
    roles.extend(({"EssentialSection": f"saved-passage-{ordinal}"}, ordinal) for ordinal in positions["essential"])
    evidence = {"claim": original, "page_binding_digest": digest(binding), "generation": generation,
                "operation": seen[-1], "revision": 2, "confirmed_at_ms": milliseconds,
                "roles": {"review": binding["review"], "authority": {"ExplicitConfirmation": {
                    "name": original["ownerDigest"], "time": native_time}},
                    "roles": [{"role": role, "span": {"Occurrences": {"start": ordinal - 1, "end": ordinal}}}
                              for role, ordinal in roles]}}
    return {"operation": seen[-1], "revision": 2,
            "evidence_digest": digest(["inspection-passage-commitment-v1", evidence])}


def verify_winner(head, rows, *, generation, binding, lock, operation, attempt, configuration,
                  commitment, proofs):
    require(len(head) == 1 and len(head[0]) == 4 and type(head[0][0]) is int and type(head[0][2]) is int
            and tuple(head[0]) == (1, generation, 1, operation) and len(rows) == 1)
    row, = rows
    require(len(row) == 7 and type(row[0]) is int and type(row[6]) is int
            and tuple(row[:4]) == (1, operation, binding["fileVersionId"], attempt) and row[6] == 0)
    payload = decode(row[4], 8192)
    require(set(payload) == {"generation", "reservation", "legacy"} and payload["legacy"] is None
            and payload["generation"] == generation and observe.canonical_uuid(generation))
    reservation = payload["reservation"]
    require(type(reservation) is dict)
    store = reservation.get("store_witness")
    require(observe.canonical_uuid(store) and store not in (lock["nonce"], generation, commitment["operation"])
            and valid_digest(configuration))
    expected = {"request": {"operationId": operation, "binding": binding, "intent": {"action": "start"}},
                "attempt_id": attempt, "requested_configuration": configuration, "store_witness": store,
                "first_snapshot": True, "lock": lock, "passage_commitment": commitment}
    wanted = {"generation": generation, "reservation": expected, "legacy": None}
    require(row[4] == canonical(wanted).decode("utf-8") and row[5] == digest(wanted)
            and tuple(proofs) == (digest(expected),) * 3)
    return expected


def process_identity(value):
    return type(value) is tuple and len(value) == 2 and all(type(part) is int and part > 0 for part in value)


def verify_contention(order, actors, events, *, lock_nonce, deadline_ns):
    require(order in ("writer-first", "inspection-first") and observe.canonical_uuid(lock_nonce))
    roles = {"producer", "writer"} if order == "writer-first" else {"producer", "contender", "writer"}
    require(set(actors) == roles and all(process_identity(value) for value in actors.values())
            and len({value[0] for value in actors.values()}) == len(roles))
    producer, writer = actors["producer"], actors["writer"]
    if order == "writer-first":
        expected = (
            {"step": "writer-held", "process": writer, "materials": writer},
            {"step": "materials-begin", "process": producer},
            {"step": "materials-refused", "process": producer, "materials": writer, "reservations": 0},
            {"step": "writer-appended", "process": writer, "additions": 1},
        )
    else:
        require(len(events) == 8)
        contender = actors["contender"]
        intents = (events[0].get("intent"), events[1].get("intent"))
        require(all(type(intent) is tuple and len(intent) == 2 and all(
            isinstance(value, str) and 0 < len(value) <= 160 for value in intent
        ) for intent in intents))
        require(all(left != right for left, right in zip(*intents)))
        held = {"parents": (producer, producer), "child": producer, "materials": producer,
                "custody": producer, "nonce": lock_nonce, "journal": True}
        expected = (
            {"step": "current", "process": producer, "intent": intents[0]},
            {"step": "current", "process": contender, "intent": intents[1]},
            {"step": "before-commit", "process": producer, **held},
            {"step": "competing-refused", "process": contender},
            {"step": "writer-blocked", "process": writer, "holder": producer},
            {"step": "after-commit", "process": producer, **held, "custody": None, "journal": False},
            {"step": "before-reply", "process": producer, "child": None, "materials": None,
             "custody": None, "journal": False},
            {"step": "writer-appended", "process": writer, "additions": 1},
        )
    require(len(events) == len(expected))
    previous = -1
    for event, exact in zip(events, expected):
        observed = event.get("observed_ns")
        require(type(observed) is int and previous < observed < deadline_ns
                and canonical({key: value for key, value in event.items() if key != "observed_ns"}) == canonical(exact))
        previous = observed


def verify_producer_exit(route, producer, pause, outcome):
    require(route in ("campaign", "panta") and process_identity(producer)
            and pause == {"step": "before-reply", "process": producer, "released": True}
            and type(pause["released"]) is bool)
    expected = {"process": producer, "group": producer[0], "status": 0 if route == "campaign" else -9,
                "retired": True, "replied": route == "campaign", "producerRecovery": False}
    require(canonical(outcome) == canonical(expected))
