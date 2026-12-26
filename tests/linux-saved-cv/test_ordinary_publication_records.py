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

    def test_setup_marks_only_the_selected_file_and_the_same_generation_on_disk(self):
        from contextlib import closing
        from types import SimpleNamespace
        import sqlite3
        import tempfile
        from pathlib import Path
        import ordinary_publication as publication

        entries, chain, terminal, _, _ = specimen()
        parent_chain, parent_terminal = b"".join(chain), b"".join(terminal)
        prior = {publication.CHAIN: entries["chain"], publication.TERMINAL: entries["terminal"]}
        current = dict(prior)
        inspection = {}
        for index, (field, leaf) in enumerate((
            ("child", publication.INSPECTION_CHILD),
            ("provision", publication.INSPECTION_PROVISION),
            ("ledger", publication.INSPECTION_LEDGER),
        ), start=40):
            directory = field == "child"
            entry = observe.Entry(directory, 12, index, 0o700 if directory else 0o600,
                                  1, 0, "", (3, bytes((index, 0))))
            current[leaf] = entry
            inspection[field] = {"device": 12, "inode": index, "handle_type": 3, "handle": [index, 0]}
        operation = "11111111-2233-4455-8877-444444444444"
        generation = "55555555-4444-4333-8777-111111111111"
        other = "77777777-4444-4333-8777-111111111111"
        selected = sha(b"selected, restored version")
        for ordinal, phase in [(3, "setup_reserved"), (4, "setup_settled")]:
            extra = dict(phase=phase, ordinal=ordinal, setupOperationId=operation, generation=generation,
                         bindingDigest=selected, inspection=inspection if ordinal == 4 else None)
            chain.append(framed(dict(json.loads(chain[2][9:]), previousDigest=sha(chain[-1]), **extra)))
            prefix = b"".join(chain)
            terminal.append(framed(dict(json.loads(terminal[2][9:]), previousDigest=sha(terminal[-1]),
                                        chainLength=len(prefix), chainDigest=sha(prefix), **extra)))
        def provision(version, identity=generation):
            return as_bytes(dict(version=version, generation=identity, ledger=[[12, 40], [12, 42]],
                                 provision=[[12, 40], [12, 41]]))

        contents = {publication.CHAIN: b"".join(chain), publication.TERMINAL: b"".join(terminal)}
        with tempfile.TemporaryDirectory() as folder:
            root = Path(folder)
            ledger = root / publication.INSPECTION_LEDGER
            ledger.parent.mkdir(parents=True)
            case = SimpleNamespace(root=root, read=lambda leaf, limit: contents[leaf][:limit])

            def initialize(version):
                ledger.unlink(missing_ok=True)
                contents[publication.INSPECTION_PROVISION] = provision(version)
                with closing(sqlite3.connect(ledger)) as db:
                    db.executescript(f"""
                        PRAGMA application_id=0x4b434943;
                        PRAGMA user_version={version};
                        CREATE TABLE inspection_profile(singleton INTEGER PRIMARY KEY CHECK(singleton=1),generation TEXT NOT NULL,reservations INTEGER NOT NULL CHECK(reservations>=0),first_operation TEXT) STRICT;
                        CREATE TABLE inspection_reservations(ordinal INTEGER PRIMARY KEY,operation TEXT NOT NULL UNIQUE,file_version TEXT NOT NULL,attempt TEXT NOT NULL UNIQUE,payload TEXT NOT NULL,digest TEXT NOT NULL,phase INTEGER NOT NULL CHECK(phase IN (0,1,2))) STRICT;
                        CREATE INDEX inspection_reservations_by_file ON inspection_reservations(file_version,ordinal);
                    """)
                    db.execute("INSERT INTO inspection_profile VALUES(1,?,0,NULL)", (generation,))
                    if version == 2:
                        db.executescript("""
                            CREATE TABLE inspection_passage_head(singleton INTEGER PRIMARY KEY CHECK(singleton=1),generation TEXT NOT NULL,confirmations INTEGER NOT NULL CHECK(confirmations BETWEEN 0 AND 256),last_digest TEXT) STRICT;
                            CREATE TABLE inspection_passages(ordinal INTEGER PRIMARY KEY,operation TEXT NOT NULL UNIQUE,file_version TEXT NOT NULL,payload TEXT NOT NULL,digest TEXT NOT NULL) STRICT;
                        """)
                        db.execute("INSERT INTO inspection_passage_head VALUES(1,?,0,NULL)", (generation,))
                    db.commit()

            def check(binding=selected, **kwargs):
                return publication.verify_inspection(case, prior, current, parent_chain, parent_terminal, binding, **kwargs)

            from first_reservation import ledger as check_reservation

            initialize(2)
            before = ledger.read_bytes()
            self.assertEqual(check(), generation)
            self.assertIsNone(check_reservation(case, current, generation))
            self.assertEqual(ledger.read_bytes(), before)
            with self.assertRaisesRegex(observe.Refusal, "INSPECTION_RECORDS"):
                check(sha(b"earlier, equal bytes but separate save"))

            initialize(1)
            self.assertEqual(check(custody_version=1), generation)
            with self.assertRaises(observe.Refusal):
                check()
            with self.assertRaises(observe.Refusal):
                check_reservation(case, current, generation)

            for statement in (
                "PRAGMA user_version=1",
                "PRAGMA user_version=3",
                "CREATE TABLE unexpected(value TEXT)",
                "DROP TABLE inspection_passage_head",
                "ALTER TABLE inspection_passages ADD COLUMN unexpected TEXT",
                "DELETE FROM inspection_passage_head",
                f"UPDATE inspection_passage_head SET generation='{other}'",
                "UPDATE inspection_passage_head SET confirmations=1",
                "UPDATE inspection_passage_head SET last_digest='unexpected'",
                "INSERT INTO inspection_passages VALUES(2,'unexpected','other','{}','unexpected')",
                f"UPDATE inspection_profile SET generation='{other}'",
            ):
                with self.subTest(statement=statement):
                    initialize(2)
                    with closing(sqlite3.connect(ledger)) as db:
                        db.execute(statement)
                        db.commit()
                    bad = ledger.read_bytes()
                    with self.assertRaises(observe.Refusal):
                        check()
                    with self.assertRaises(observe.Refusal):
                        check_reservation(case, current, generation)
                    self.assertEqual(ledger.read_bytes(), bad)

            initialize(2)
            contents[publication.INSPECTION_PROVISION] = provision(2, other)
            with self.assertRaisesRegex(observe.Refusal, "INSPECTION_RECORDS"):
                check()
            with self.assertRaises(observe.Refusal):
                check_reservation(case, current, generation)

    def test_framing_controls(self):
        good = framed({"ordinal": 0})
        self.assertEqual(records.split_frames(good, 1), [({"ordinal": 0}, good)])
        for raw in (b"00000000\n\n", b"0000000A\n0123456789\n", good + good,
                    b'0000000d\n{"a":1,"a":2}\n', good[:-1], b"00002001\n" + b"x" * 8193 + b"\n"):
            with self.assertRaises(observe.Refusal):
                records.split_frames(raw, 1)


if __name__ == "__main__":
    unittest.main()
