"""Verify the small, off-by-default source change for the installed Linux visit."""
import hashlib
import json
from pathlib import Path
import re
import tomllib
import unittest

import qualification_sources as fixture

ROOT = Path(__file__).resolve().parents[2]
FILES = {
    "src/main.ts",
    "src-tauri/src/lib.rs",
    "src-tauri/src/retained_entries/command_bridge.rs",
    "src-tauri/src/saved_goal_entries/retained.rs",
    "src-tauri/crates/panta-source/src/transport.rs",
    "src-tauri/Cargo.toml",
    "src-tauri/capabilities/main.json",
}
PERMISSION = "src-tauri/permissions/controlled-search.toml"


class ControlledBuildTests(unittest.TestCase):
    def setUp(self):
        self.base = {path: (ROOT / path).read_bytes() for path in FILES}
        self.out = fixture.changes(dict(self.base))

    def test_scoped_reproducible_derivative_only(self):
        self.assertEqual(self.out, fixture.changes(dict(reversed(list(self.base.items())))))
        self.assertEqual(set(self.out), FILES - {"src-tauri/src/retained_entries/command_bridge.rs"} | {PERMISSION})
        self.assertTrue(all(isinstance(value, bytes) and value != self.base.get(key)
                            for key, value in self.out.items()))
        self.assertFalse((ROOT / PERMISSION).exists())
        self.assertEqual({name: hashlib.sha256(body).hexdigest() for name, body in self.base.items()},
                         fixture.BASE)
        fixture.verify(self.base, self.out)
        for key in self.out:
            with self.subTest(path=key), self.assertRaises(ValueError):
                fixture.verify(self.base, {**self.out, key: self.out[key] + b" "})
        with self.assertRaises(ValueError):
            fixture.verify(self.base, {**self.out, "src/main.js": b"additional"})
        with self.assertRaises(ValueError):
            fixture.verify(self.base, {})

    def test_rejects_moved_inputs_missing_extra_and_a_second_application(self):
        for key in self.base:
            with self.subTest(path=key):
                with self.assertRaises(ValueError):
                    fixture.changes({**self.base, key: self.base[key] + b" "})
                with self.assertRaises(ValueError):
                    fixture.changes({k: v for k, v in self.base.items() if k != key})
        with self.assertRaises(ValueError):
            fixture.changes({**self.base, **self.out})
        with self.assertRaises(ValueError):
            fixture.changes({**self.base, "unrelated": b""})

    def test_the_same_seventeen_registered_commands_are_local_to_main(self):
        permission = tomllib.loads(self.out[PERMISSION].decode())["permission"]
        self.assertEqual(len(permission), 1)
        permission = permission[0]
        self.assertEqual(set(permission["commands"]), {"allow"})
        commands = permission["commands"]["allow"]
        self.assertEqual(len(commands), 17)
        self.assertEqual(len(set(commands)), 17)
        path = "src-tauri/src/lib.rs"
        builder = self.out[path].decode()
        manifest = self.base["src-tauri/src/retained_entries/command_bridge.rs"].decode()
        for name in commands:
            line = re.compile(r"^\s*retained_entries::((?:display_|recovery_)?requests)::" + name + ",$", re.M)
            self.assertEqual(len(line.findall(builder)), 1)
            self.assertNotRegex(self.base[path].decode(), line)
            self.assertIn(line.findall(builder)[0] + "::" + name + ",", manifest)
        self.assertEqual(builder.count("retained_entries::list_retained_panta_collections,"), 1)
        capability = "src-tauri/capabilities/main.json"
        original = json.loads(self.base[capability])
        controlled = json.loads(self.out[capability])
        self.assertEqual(controlled["windows"], ["main"])
        self.assertNotIn("remote", controlled)
        self.assertNotIn(permission["identifier"], original["permissions"])
        controlled["permissions"].remove(permission["identifier"])
        self.assertEqual(controlled, original)

    def test_ordinary_startup_and_feature_are_unchanged(self):
        front = "src/main.ts"
        app = self.out[front].decode()
        self.assertEqual(self.base[front].decode().count("if (root) mountApp(root);"), 1)
        self.assertNotIn("if (root) mountApp(root);", app)
        for factory in ("createRetainedSearchRequests", "createRetainedSearchActions", "createRetainedDestinationChecks"):
            self.assertNotIn(factory, self.base[front].decode())
            self.assertEqual(app.count(factory + "(entry, invoke)"), 1)
        self.assertNotIn("127.0.0.1", app)
        path = "src-tauri/Cargo.toml"
        before = tomllib.loads(self.base[path].decode())
        after = tomllib.loads(self.out[path].decode())
        self.assertEqual(after["dependencies"]["panta-source"].pop("features"), ["fixture-responses"])
        self.assertEqual(after, before)

    def test_confirmation_only_uses_the_fixed_receiver_and_measures_the_poll(self):
        dispatch = "src-tauri/src/saved_goal_entries/retained.rs"
        owner = self.out[dispatch].decode()
        self.assertNotIn("Dispatch::Provider", owner)
        self.assertNotIn("charge.launch_first(", owner)
        self.assertIn("charge.launch_first_fixture(", owner)
        self.assertIn("([127, 0, 0, 1], 37641)", owner)
        transport = "src-tauri/crates/panta-source/src/transport.rs"
        io = self.out[transport].decode()
        self.assertIn("https://withpanta.com/api/v1/jobs?q=synthetic+engineer&limit=5&engagement=internship", io)
        self.assertLess(io.index("original.as_str()\n                            !="), io.index("url.set_path(original.path())"))
        self.assertNotIn("Destination::Provider => Ok(", io)
        self.assertIn("Destination::Provider => Err(ReadFailure::InvalidRequest)", io)
        self.assertIn("client\n        .get(url)", io)
        tag = "KAREERO_RETAINED_FIRST_POLL"
        self.assertNotIn(tag.encode(), self.base[transport])
        self.assertEqual(io.count(tag), 1)
        self.assertLess(io.index("let first = future.as_mut().poll(cx);"), io.index(tag))
        self.assertLess(io.index(tag), io.index("Ok(StartedSend"))
