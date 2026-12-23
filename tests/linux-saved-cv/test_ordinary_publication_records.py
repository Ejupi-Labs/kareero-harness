"""Independent encodings for the ordinary publication observer's refusal controls."""

import hashlib
import json
import unittest

import observe
import ordinary_publication_records as records


UID = 61234
OP = "aaaaaaaa-bbbb-4ccc-8ddd-eeeeeeeeeeee"
MATERIAL_OP = "11111111-2222-4333-8444-555555555555"
PATH = "/synthetic/data/com.ejupilabs.kareero"
PREPARATION = ".kareero-cv-" + OP + ".pending"
PURPOSE = "saved-cv-inspection-workspace-publication"


def as_bytes(value):
    return json.dumps(value, separators=(",", ":")).encode()


def framed(value):
    body = as_bytes(value)
    return f"{len(body):08x}\n".encode() + body + b"\n"


def sha(raw):
    return hashlib.sha256(raw).hexdigest()


def specimen():
    names = ("config", "control", "data", "chain", "terminal", "origin", "workspace",
             "materials_control", "materials_reserved", "materials_settled", "store")
    entries = {name: observe.Entry(name in {"config", "control", "data", "workspace", "materials_control"},
                                   12, index, 0o700 if name in {"config", "control", "data", "workspace", "materials_control"} else 0o600,
                                   1, 0, "", (3, bytes((index, 0))))
               for index, name in enumerate(names, 1)}
    witness = {name: {"device": item.device, "inode": item.inode, "handle_type": 3,
                      "handle": list(item.handle[1])} for name, item in entries.items()}
    common = {"accountUid": UID, "operationId": OP, "configParent": witness["config"],
              "controlDirectory": witness["control"], "dataParent": witness["data"], "workspacePath": PATH}
    chain, terminal, origin, material = [], [], None, []
    zero = "0" * 64
    for ordinal, phase in enumerate(("birth_reserved", "workspace_prepared", "workspace_published")):
        workspace = None if ordinal == 0 else witness["workspace"]
        previous = sha(chain[-1]) if chain else zero
        phase_fields = {} if ordinal < 2 else {"materialsOriginDigest": sha(material[1])}
        chain.append(framed({"version": 2, "purpose": PURPOSE, "ordinal": ordinal, "previousDigest": previous,
                             **common, "phase": phase, "workspace": workspace,
                             "preparationName": PREPARATION, **phase_fields}))
        terminal.append(framed({"version": 2, "purpose": PURPOSE, "ordinal": ordinal,
                                "previousDigest": sha(terminal[-1]) if terminal else zero,
                                "operationId": OP, "birthDigest": sha(chain[0]), "chainLength": len(b"".join(chain)),
                                "chainDigest": sha(b"".join(chain)), "phase": phase, "workspace": workspace,
                                "originFile": witness["origin"] if ordinal else None,
                                "preparationName": PREPARATION, **phase_fields}))
        if ordinal == 0:
            origin = as_bytes({"version": 2, "purpose": PURPOSE, **common, "chainFile": witness["chain"],
                               "terminalFile": witness["terminal"], "birthDigest": sha(chain[0]),
                               "preparationName": PREPARATION})
        if ordinal == 1:
            binding = {"accountUid": UID, "operationId": OP, "scope": OP, "configParent": witness["config"],
                       "dataParent": witness["data"], "control": witness["control"], "chain": witness["chain"],
                       "terminal": witness["terminal"], "origin": witness["origin"], "workspace": witness["workspace"],
                       "birthDigest": sha(chain[0]), "chainDigest": sha(b"".join(chain)),
                       "terminalDigest": sha(b"".join(terminal))}
            for leaf, phase in (("materials_reserved", "origin_reserved"), ("materials_settled", "origin_settled")):
                fields = {"phase": phase, "operation": MATERIAL_OP}
                if material:
                    fields["store"] = witness["store"]
                material.append(as_bytes({"version": 1, "purpose": "saved-cv-materials-original-export",
                                           "workspace": binding, "control": witness["materials_control"],
                                           "witness": witness[leaf], "predecessor": sha(material[-1]) if material else zero,
                                           "phase": fields}))
    return entries, chain, terminal, origin, material


class RecordRefusals(unittest.TestCase):
    def test_exact_complete_and_interrupted_prefixes(self):
        entries, chain, terminal, origin, material = specimen()
        for c, t, has_origin, m in ((0, 0, False, 0), (1, 0, False, 0), (1, 1, False, 0),
                                    (1, 1, True, 0), (2, 1, True, 0), (2, 2, True, 1),
                                    (2, 2, True, 2), (3, 2, True, 2), (3, 3, True, 2)):
            with self.subTest(counts=(c, t, has_origin, m)):
                operation = records.verify_records(UID, PATH, entries, b"".join(chain[:c]),
                                                    b"".join(terminal[:t]), origin if has_origin else None,
                                                    material[:m], (c, t))
                self.assertEqual(operation, OP if c else None)

    def test_rejects_wrong_physical_binding_bad_frame_or_partial_endpoint(self):
        entries, chain, terminal, origin, material = specimen()
        all_chain, all_terminal = b"".join(chain), b"".join(terminal)
        changed = dict(entries)
        changed["workspace"] = entries["workspace"]._replace(handle=(3, b"wrong"))
        other = dict(entries)
        other["store"] = entries["store"]._replace(inode=999)
        bad_material = [material[0], material[1].replace(sha(material[0]).encode(), b"0" * 64)]
        for witnesses, first, second, immutable, materials in (
                (changed, all_chain, all_terminal, origin, material),
                (other, all_chain, all_terminal, origin, material),
                (entries, chain[0] + chain[0] + chain[2], all_terminal, origin, material),
                (entries, all_chain[:-1], all_terminal, origin, material),
                (entries, all_chain, b"".join(terminal[:2]), origin, material),
                (entries, all_chain, all_terminal, origin + b"\n", material),
                (entries, all_chain, all_terminal, origin, bad_material),
                (entries, all_chain.replace(b'"workspace":null', b'"workspace":false', 1), all_terminal, origin, material)):
            with self.subTest(first=first[:9], second=second[:9]):
                with self.assertRaises(observe.Refusal):
                    records.verify_records(UID, PATH, witnesses, first, second, immutable, materials, (3, 3))

    def test_framing_controls(self):
        good = framed({"ordinal": 0})
        self.assertEqual(records.split_frames(good, 1), [({"ordinal": 0}, good)])
        for raw in (b"00000000\n\n", b"0000000A\n0123456789\n", good + good,
                    b'0000000d\n{"a":1,"a":2}\n', good[:-1], b"00002001\n" + b"x" * 8193 + b"\n"):
            with self.assertRaises(observe.Refusal):
                records.split_frames(raw, 1)


if __name__ == "__main__":
    unittest.main()
