"""Synthetic refusal controls for the bounded Linux saved-CV observer."""

import hashlib
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, call, patch
import uuid

import observe as obs


def new_scope():
    return str(uuid.uuid4())


class ObservationRefusals(unittest.TestCase):
    def test_writer_image_witnesses_are_checked_before_and_after_the_visit(self):
        import ordinary_publication

        home, gate, executable = (obs.SCOPE_ROOT / leaf for leaf in ('home', 'observation', 'test-image'))
        arguments = SimpleNamespace(executable=executable, home=home, gate=gate, uid=61001, gid=61001, digest='a' * 64)
        identity = (1, 21)
        images = {'earlier': (obs.SCOPE_ROOT / 'earlier', (1, 22), 'b' * 64),
                  'current': (obs.SCOPE_ROOT / 'current', (1, 23), 'c' * 64)}
        changed = {**images, 'current': (images['current'][0], (1, 24), images['current'][2])}
        counters = dict(zip(('parents', 'actors', 'coldReads', 'successfulWorkspaces', 'controlledClaims',
                             'ordinaryClaims', 'interruptionWorkspaces'), (8, 107, 51, 2, 6, 2, 12)))
        for final in (images, changed):
            with self.subTest(changed=final is changed):
                check = Mock(side_effect=[images, final])
                report = dict(counters)
                with (patch.dict(obs.sys.modules, {'reorder_images': SimpleNamespace(checked_images=check)}),
                      patch.object(obs, 'CASES', ()), patch.object(obs, 'isolation', return_value={}),
                      patch.object(obs, 'installed_image', return_value=identity),
                      patch.object(obs, 'scope_names', return_value=set()), patch.object(obs, 'verify_retained') as retained,
                      patch.object(ordinary_publication, 'run', return_value={'specimen'})):
                    if final is changed:
                        with self.assertRaisesRegex(obs.Refusal, '^IMAGE$'):
                            obs.run(arguments, report, Mock())
                    else:
                        obs.run(arguments, report, Mock())
                self.assertEqual(check.call_args_list, [call(arguments.digest, identity)] * 2)
                retained.assert_called_once_with(home, arguments.uid, {}, {'specimen'}, specimen_count=86)
                self.assertEqual(arguments.reorder_images, images)
                self.assertEqual((report['earlierWriterSha256'], report['currentWriterSha256']), ('b' * 64, 'c' * 64))

    def test_setup_refuses_before_actor_start_with_specific_category(self):
        scope = obs.SCOPE_ROOT
        arguments = (scope / "test-image", scope / "home", scope / "observation", 61001, 61001)
        with patch.object(obs.os, "getpid", return_value=2):
            with self.assertRaisesRegex(obs.Refusal, "^OBSERVER_CREDENTIALS$"):
                obs.isolation(*arguments)
        with (patch.object(obs.os, "getpid", return_value=1),
              patch.object(obs.os, "getresuid", return_value=(61001,) * 3),
              patch.object(obs.os, "getresgid", return_value=(61001,) * 3),
              patch.object(obs.os, "getgroups", return_value=[]),
              patch.object(obs, "process_credentials", return_value=0)):
            with self.assertRaisesRegex(obs.Refusal, "^OBSERVER_PATHS$"):
                obs.isolation(scope / "wrong-image", *arguments[1:])

    def test_gate_requires_exact_closed_ascii_values(self):
        scope = new_scope()
        good = f"recover/first\n{scope}\n".encode()
        self.assertEqual(obs.decode_gate(good), ("recover/first", scope))
        for value in (good + b"\n", good.replace(b"/", b"/../"),
                      good.replace(scope.encode(), b"not-a-scope"), b"\xff"):
            with self.subTest(value=value):
                with self.assertRaises(obs.Refusal):
                    obs.decode_gate(value)

    def test_expected_activity_refuses_absent_duplicate_and_wrong_scope(self):
        expected = obs.activity_for("campaign_and_panta_retain_each_original_across_new_processes")
        first = expected[0]
        activity = obs.Activity(expected)
        scope = new_scope()
        activity.accept(first.phase, first.role, scope, 50)
        with self.assertRaises(obs.Refusal):
            activity.finish()
        with self.assertRaises(obs.Refusal):
            activity.accept(first.phase, first.role, scope, 50)
        second = expected[1]
        with self.assertRaises(obs.Refusal):
            activity.accept(second.phase, second.role, new_scope(), 50)
        with self.assertRaises(obs.Refusal):
            activity.accept(second.phase, second.role, scope, 51)
        activity.accept(second.phase, second.role, scope, 50)

    def test_two_successful_workspaces_must_be_distinct(self):
        activity = obs.Activity(obs.activity_for("campaign_and_panta_retain_each_original_across_new_processes"))
        scope = new_scope()
        for index, event in enumerate(activity.expected[:6], start=1):
            activity.accept(event.phase, event.role, scope, (index + 1) // 2 + 50)
        next_event = activity.expected[6]
        with self.assertRaises(obs.Refusal):
            activity.accept(next_event.phase, next_event.role, scope, 80)
        second = new_scope()
        for index, event in enumerate(activity.expected[6:], start=1):
            activity.accept(event.phase, event.role, second, (index + 1) // 2 + 80)
        activity.finish()
        self.assertEqual(set(activity.scopes.values()), {scope, second})

    def test_image_digest_and_native_identity_are_both_required(self):
        with tempfile.TemporaryDirectory() as directory:
            image = Path(directory) / "fixture"
            image.write_bytes(b"synthetic-image")
            identity = image.stat().st_dev, image.stat().st_ino
            digest = hashlib.sha256(image.read_bytes()).hexdigest()
            obs.require_image(identity, digest, identity, digest)
            with self.assertRaises(obs.Refusal):
                obs.require_image(identity, digest, identity, "0" * 64)
            with self.assertRaises(obs.Refusal):
                obs.require_image(identity, digest, (identity[0], identity[1] + 1), digest)

    def test_distinct_documents_and_exact_claims_are_required(self):
        operations = [new_scope() for _ in range(4)]
        versions = [new_scope() for _ in range(4)]
        tokens = [new_scope() for _ in range(4)]
        first, changed = b"synthetic first content", b"synthetic changed content"
        data = [first, changed, first, changed]
        documents = [
            obs.Document(operation, token, version, "CV variant.docx", "docx", "document",
                         hashlib.sha256(content).hexdigest(), len(content), content,
                         versions[index - 2] if index > 1 else None, None)
            for index, (operation, token, version, content) in enumerate(zip(operations, tokens, versions, data))
        ]
        obs.validate_documents(documents, operations)
        with self.assertRaises(obs.Refusal):
            obs.validate_documents(documents[:-1], operations)
        with self.assertRaises(obs.Refusal):
            obs.validate_documents(documents, operations[:-1])
        with self.assertRaises(obs.Refusal):
            obs.validate_documents([*documents[:3], documents[1]], operations)
        invalid = documents[3]._replace(duplicate_of=versions[0])
        with self.assertRaises(obs.Refusal):
            obs.validate_documents([*documents[:3], invalid], operations)

    def test_snapshot_rejects_symlink_and_changed_original(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            root.chmod(0o700)
            child = root / "fixture"
            child.write_bytes(b"synthetic")
            child.chmod(0o600)
            first = obs.snapshot(root, root.stat().st_uid)
            child.rename(root / "before")
            child.write_bytes(b"synthetic")
            child.chmod(0o600)
            (root / "before").unlink()
            self.assertNotEqual(first, obs.snapshot(root, root.stat().st_uid))
            child.unlink()
            child.symlink_to(root)
            with self.assertRaises(obs.Refusal):
                obs.snapshot(root, root.stat().st_uid)


if __name__ == "__main__":
    unittest.main()
