"""Reconstruct the native first-publication records from independently read originals.

This observer deliberately supports only the reservation, preparation and first
publication phases. Setup and retirement of an inspection generation are later
product behavior and have no authority in this exercise.
"""

import json
import re

import observe


MAX_PAYLOAD = 8192
MAX_LOG = 6 * (MAX_PAYLOAD + 10)
MAX_MATERIAL_RECORD = 16 * 1024
PURPOSE = "saved-cv-inspection-workspace-publication"
MATERIAL_PURPOSE = "saved-cv-materials-original-export"
PHASES = ("birth_reserved", "workspace_prepared", "workspace_published")
ZERO = "0" * 64


def require(condition):
    observe.require(condition, "ORDINARY_RECORDS")


def canonical(value):
    return json.dumps(value, ensure_ascii=False, separators=(",", ":"), allow_nan=False).encode("utf-8")


def frame(value):
    payload = canonical(value)
    require(0 < len(payload) <= MAX_PAYLOAD)
    return f"{len(payload):08x}\n".encode("ascii") + payload + b"\n"


def decode(raw, limit):
    require(0 < len(raw) <= limit)
    try:
        value = observe.closed_json(raw)
    except (ValueError, UnicodeError, observe.Refusal):
        raise observe.Refusal("ORDINARY_RECORDS") from None
    require(isinstance(value, dict))
    return value


def split_frames(raw, count):
    require(type(count) is int and 0 <= count <= 6 and len(raw) <= MAX_LOG)
    result = []
    while raw:
        require(len(raw) >= 10 and re.fullmatch(rb"[0-9a-f]{8}\n", raw[:9]))
        length = int(raw[:8], 16)
        end = length + 9
        require(0 < length <= MAX_PAYLOAD and raw[end:end + 1] == b"\n")
        payload, current, raw = raw[9:end], raw[:end + 1], raw[end + 1:]
        result.append((decode(payload, MAX_PAYLOAD), current))
        require(len(result) <= count)
    require(len(result) == count)
    return result


def witness(entry, directory=False):
    require(entry.directory is directory and entry.handle is not None
            and type(entry.handle[0]) is int and -(2 ** 31) <= entry.handle[0] < 2 ** 31
            and 0 < len(entry.handle[1]) <= 128 and entry.device >= 0 and entry.inode > 0)
    return {"device": entry.device, "inode": entry.inode, "handle_type": entry.handle[0],
            "handle": list(entry.handle[1])}


def physical(witnesses, name, directory=False):
    require(name in witnesses)
    return witness(witnesses[name], directory)


def distinct(witnesses, names):
    require(all(name in witnesses for name in names))
    require(len({(witnesses[name].device, witnesses[name].inode) for name in names}) == len(names))


def materials_origin(binding, witnesses, raws):
    """The independent Materials record commits the prepared endpoint, even after publication."""
    require(0 < len(raws) <= 2)
    operation = decode(raws[0], MAX_MATERIAL_RECORD).get("phase", {})
    require(isinstance(operation, dict) and observe.canonical_uuid(operation.get("operation")))
    operation = operation["operation"]
    names = ["config", "control", "data", "chain", "terminal", "origin", "workspace",
             "materials_control", "materials_reserved"]
    if len(raws) == 2:
        names.extend(("materials_settled", "store"))
    distinct(witnesses, names)
    prior = ZERO
    for ordinal, raw in enumerate(raws):
        fields = {"phase": ("origin_reserved", "origin_settled")[ordinal], "operation": operation}
        if ordinal:
            fields["store"] = physical(witnesses, "store")
        expected = canonical({
            "version": 1, "purpose": MATERIAL_PURPOSE, "workspace": binding,
            "control": physical(witnesses, "materials_control", True),
            "witness": physical(witnesses, ("materials_reserved", "materials_settled")[ordinal]),
            "predecessor": prior, "phase": fields,
        })
        require(0 < len(raw) <= MAX_MATERIAL_RECORD and raw == expected)
        prior = observe.digest(raw)
    return prior


def verify_records(uid, path, witnesses, chain_raw, terminal_raw, origin_raw, material_raws, counts):
    """Accept only the independently prescribed exact prefix, never a self-asserted endpoint.

    The native operation UUID is the one unavoidable observed value. All
    account, path, object and prefix information comes from observer inputs.
    Material operation UUID likewise originates in its immutable reservation.
    """
    chain_count, terminal_count = counts
    require((chain_count, terminal_count) in {(0, 0), (1, 0), (1, 1), (2, 1), (2, 2), (3, 2), (3, 3)})
    chain = split_frames(chain_raw, chain_count)
    terminal = split_frames(terminal_raw, terminal_count)
    names = ["config", "control", "data", "chain", "terminal"]
    distinct(witnesses, names)
    require(uid > 0 and 0 < len(path.encode("utf-8")) <= 4096 and path.startswith("/")
            and all(part not in ("", ".", "..") and "\0" not in part for part in path[1:].split("/"))
            and path.endswith("/com.ejupilabs.kareero"))
    if not chain_count:
        require(origin_raw is None and not material_raws)
        return None

    operation = chain[0][0].get("operationId")
    require(observe.canonical_uuid(operation))
    preparation = ".kareero-cv-" + operation + ".pending"
    common = {"accountUid": uid, "operationId": operation,
              "configParent": physical(witnesses, "config", True),
              "controlDirectory": physical(witnesses, "control", True),
              "dataParent": physical(witnesses, "data", True), "workspacePath": path}
    if origin_raw is not None:
        require(terminal_count >= 1 and "origin" in witnesses)
    if chain_count >= 2:
        require(origin_raw is not None)
        distinct(witnesses, names + ["workspace", "origin"])
    require(not material_raws or terminal_count >= 2)
    require(chain_count < 3 or len(material_raws) == 2)

    chain_prefix = b""
    terminal_prefix = b""
    chain_prior = terminal_prior = ZERO
    birth = None
    settlement = None
    for ordinal in range(chain_count):
        workspace = physical(witnesses, "workspace", True) if ordinal else None
        origin_file = physical(witnesses, "origin") if ordinal else None
        phase_fields = {"materialsOriginDigest": settlement} if ordinal == 2 else {}
        current = frame({"version": 2, "purpose": PURPOSE, "ordinal": ordinal,
                         "previousDigest": chain_prior, **common, "phase": PHASES[ordinal],
                         "workspace": workspace, "preparationName": preparation, **phase_fields})
        require(current == chain[ordinal][1])
        chain_prefix += current
        chain_prior = observe.digest(current)
        if ordinal == 0:
            birth = chain_prior
            if origin_raw is not None:
                expected = canonical({"version": 2, "purpose": PURPOSE, **common,
                                      "chainFile": physical(witnesses, "chain"),
                                      "terminalFile": physical(witnesses, "terminal"),
                                      "birthDigest": birth, "preparationName": preparation})
                require(0 < len(origin_raw) <= MAX_PAYLOAD and origin_raw == expected)
        if ordinal < terminal_count:
            current = frame({"version": 2, "purpose": PURPOSE, "ordinal": ordinal,
                             "previousDigest": terminal_prior, "operationId": operation,
                             "birthDigest": birth, "chainLength": len(chain_prefix),
                             "chainDigest": observe.digest(chain_prefix), "phase": PHASES[ordinal],
                             "workspace": workspace, "originFile": origin_file,
                             "preparationName": preparation, **phase_fields})
            require(current == terminal[ordinal][1])
            terminal_prefix += current
            terminal_prior = observe.digest(current)
        if ordinal == 1 and material_raws:
            binding = {"accountUid": uid, "operationId": operation, "scope": operation,
                       "configParent": common["configParent"], "dataParent": common["dataParent"],
                       "control": common["controlDirectory"], "chain": physical(witnesses, "chain"),
                       "terminal": physical(witnesses, "terminal"), "origin": origin_file, "workspace": workspace,
                       "birthDigest": birth, "chainDigest": observe.digest(chain_prefix),
                       "terminalDigest": observe.digest(terminal_prefix)}
            settlement = materials_origin(binding, witnesses, material_raws)
    return operation
