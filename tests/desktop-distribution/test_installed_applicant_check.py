import copy
import hashlib
import json
import sys
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import MagicMock, Mock, patch

import installed_applicant_check as check


PINS = {"sourceRevision": "a" * 40, "tree": "b" * 40,
        "archiveSha256": "c" * 64, "desktopSha256": "d" * 64}


def result(route):
    receipt = check.new_receipt(route, PINS)
    receipt.update(outcome="PASS", reason="complete",
                   observations=list(check.required_observations(route)),
                   viewports=[{"width": 960, "height": 700}] * 3,
                   evidence={name: "e" * 64 for name in check.required_evidence(route)})
    return receipt


class RouteReceiptTests(unittest.TestCase):
    def test_close_refusals_remain_failures_for_both_applicant_routes(self):
        reasons = ("already-closed", "timeout", "exit", "group", "descendants", "image", "unclosed")
        successful = {route: result(route) for route in check.ROUTES}
        for route in check.ROUTES:
            for fault in reasons:
                with self.subTest(route=route, fault=fault):
                    receipt = check.new_receipt(route, PINS)
                    reason = "window-close-" + fault
                    expected = check.required_observations(route)
                    receipt.update(outcome="FAIL", reason=reason,
                                   observations=list(expected[:expected.index("first-window-closed")]),
                                   viewports=[{"width": 960, "height": 700}],
                                   evidence={"fact": "e" * 64} if route == "existing-fact" else {})
                    self.assertEqual(check.valid_receipt(receipt, route, PINS, 0), receipt)
                    summary = check.summarize_routes(PINS, {**successful, route: receipt})
                    self.assertEqual(summary["routes"][route]["reason"], reason)
                    self.assertEqual(summary["outcome"], "FAIL")
                    self.assertIsNone(check.valid_receipt({**receipt, "reason": reason + "-private"},
                                                         route, PINS, 0))

    def test_a_result_holds_an_exit_status_only_for_a_close_with_an_error(self):
        for route in check.ROUTES:
            expected = check.required_observations(route)
            receipt = check.new_receipt(route, PINS)
            receipt.update(outcome="FAIL", reason="window-close-exit",
                           observations=list(expected[:expected.index("first-window-closed")]),
                           viewports=[{"width": 960, "height": 700}])
            for status in (1, -11, 255, "unreadable"):
                with self.subTest(route=route, status=status):
                    held = {**receipt, "exitStatus": status}
                    self.assertEqual(check.valid_receipt(held, route, PINS, 0), held)
                    self.assertIsNone(check.valid_receipt({**held, "reason": "window-close-timeout"},
                                                         route, PINS, 0))
            for status in (0, 256, -256, True, 1.0, "synthetic text", [1]):
                with self.subTest(route=route, status=status):
                    self.assertIsNone(check.valid_receipt({**receipt, "exitStatus": status}, route, PINS, 0))

    def test_the_written_result_of_a_route_carries_the_exit_status(self):
        write = Mock()
        arguments = ["check", *(part for name, value in PINS.items() for part in ("--" + name, value)),
                     "run", "first-launch", "synthetic.tar.gz", "synthetic.json"]
        with patch.object(check.sys, "argv", arguments), \
                patch.multiple(check, write_private_result=write,
                               registered_home=Mock(return_value=Path("/synthetic")),
                               prove_route=Mock(side_effect=check.CheckFailure("window-close-exit", -11))):
            self.assertEqual(check.main(), 0)
        receipt = write.call_args.args[1]
        self.assertEqual((receipt["outcome"], receipt["reason"], receipt["exitStatus"]),
                         ("FAIL", "window-close-exit", -11))
        self.assertEqual(check.valid_receipt(receipt, "first-launch", PINS, 0), receipt)

    def test_new_retirement_refusals_are_bound_to_the_actual_observation_boundary(self):
        for route in check.ROUTES:
            expected = check.required_observations(route)
            for reason, boundary in (
                ("window-retirement-ready", "first-window"),
                ("window-close-preclose", "first-window-closed"),
                ("window-close-adoption", "first-window-closed"),
                ("window-close-adopted-owner", "first-window-closed"),
                ("window-close-adopted-unknown", "first-window-closed"),
                ("window-close-wait", "first-window-closed"),
                *((f"window-close-wait-{suffix}", "first-window-closed")
                  for suffix in ("identity", "failed", "status", "present", "pending")),
                ("window-close-expiry", "first-window-closed"),
            ):
                with self.subTest(route=route, reason=reason):
                    end = expected.index(boundary)
                    receipt = check.new_receipt(route, PINS)
                    receipt.update(outcome="FAIL", reason=reason, observations=list(expected[:end]),
                                   viewports=[{"width": 960, "height": 700}] * int(boundary.endswith("closed")))
                    self.assertEqual(check.valid_receipt(receipt, route, PINS, 0), receipt)
                    self.assertIsNone(check.valid_receipt({**receipt, "outcome": "INCOMPLETE"}, route, PINS, 0))
                    self.assertIsNone(check.valid_receipt({**receipt, "observations": list(expected[:end - 1])},
                                                         route, PINS, 0))

    def test_enrollment_close_failure_stops_each_route_before_opening_another_window(self):
        for route in check.ROUTES:
            with self.subTest(route=route):
                app = Mock(viewport={"width": 960, "height": 700})
                app.open_setup.return_value = True
                app.close.side_effect = check.CheckFailure("window-close-timeout")
                desktop = MagicMock()
                desktop.__enter__.return_value = desktop
                desktop.launch.return_value.__enter__.return_value = app
                module = SimpleNamespace(Desktop=Mock(return_value=desktop))
                receipt = check.new_receipt(route, PINS)
                registry = Mock()
                shared = Mock()
                with patch.dict(sys.modules, {"installed_applicant_window": module}), \
                        patch.dict(check.os.environ, {"XDG_CONFIG_HOME": "/synthetic/config",
                                                      "XDG_DATA_HOME": "/synthetic/data"}), \
                        patch.multiple(check, account_preflight=Mock(return_value=Path("/synthetic")),
                                       install_package=Mock(return_value=Path("/synthetic/kareero")),
                                       absent_enrollment=Mock(), fact_evidence=Mock(return_value="e" * 64),
                                       leave_shared_folder=shared, private_object=Mock(),
                                       original_registry=registry), \
                        patch.object(check.os.path, "lexists", return_value=False), \
                        self.assertRaises(check.CheckFailure) as failure:
                    check.prove_route(SimpleNamespace(route=route), PINS, receipt)
                registry.assert_not_called()
                self.assertEqual(failure.exception.reason, "window-close-timeout")
                self.assertEqual(receipt["observations"][-1], "goal-saved")
                app.create_goal.assert_called_once_with(check.GOAL)
                self.assertEqual(shared.call_count, int(route == "existing-fact"))
                desktop.launch.assert_called_once_with()
                app.confirm_applicant.assert_called_once_with()
                app.close.assert_called_once_with()
                self.assertEqual(app.create_fact.call_count, int(route == "existing-fact"))

    def test_a_confirmation_which_is_not_seen_keeps_its_reason_and_says_what_was_there(self):
        for route in check.ROUTES:
            with self.subTest(route=route), tempfile.TemporaryDirectory() as temporary:
                config, workspace = Path(temporary) / "config", Path(temporary) / "data"
                control = config / check.APPLICATION / "applicant-enrollment"
                app = Mock(viewport={"width": 960, "height": 700}, confirm_pressed=None, sentences_seen={})
                app.open_setup.return_value = True
                app.confirmation_shown.return_value = ("not-yet-confirmed", True)

                def refuse():
                    app.confirm_pressed = check.time.time()
                    app.sentences_seen["not-yet-confirmed"] = app.confirm_pressed + 10
                    control.mkdir(parents=True)
                    (control / "original.json").write_bytes(b"synthetic")
                    raise check.CheckFailure("enrollment-unavailable")

                app.confirm_applicant.side_effect = refuse
                desktop = MagicMock()
                desktop.__enter__.return_value = desktop
                desktop.launch.return_value.__enter__.return_value = app
                module = SimpleNamespace(Desktop=Mock(return_value=desktop))
                receipt = check.new_receipt(route, PINS)
                with patch.dict(sys.modules, {"installed_applicant_window": module}), \
                        patch.dict(check.os.environ, {"XDG_CONFIG_HOME": str(config),
                                                      "XDG_DATA_HOME": str(workspace)}), \
                        patch.multiple(check, account_preflight=Mock(return_value=Path(temporary)),
                                       install_package=Mock(return_value=Path(temporary) / "kareero"),
                                       absent_enrollment=Mock(), fact_evidence=Mock(return_value="e" * 64),
                                       leave_shared_folder=Mock(), private_object=Mock()), \
                        self.assertRaises(check.CheckFailure) as failure:
                    check.prove_route(SimpleNamespace(route=route), PINS, receipt)
                self.assertEqual(failure.exception.reason, "enrollment-unavailable")
                seen = receipt["confirmation"]
                self.assertEqual((seen["sentence"], seen["inView"], seen["step"]),
                                 ("not-yet-confirmed", True, "enrollment-started"))
                self.assertEqual(seen["shownMs"], 10_000)
                self.assertIs(type(seen["writtenMs"]), int)
                receipt.update(outcome="FAIL", reason=failure.exception.reason)
                self.assertEqual(check.valid_receipt(receipt, route, PINS, 0), receipt)

    def test_recording_a_confirmation_never_changes_what_the_route_says(self):
        unreadable = RuntimeError("synthetic")
        cases = (("passed", None, None, None, "confirmed-writing-ready"),
                 ("page not readable", "enrollment-unavailable", unreadable, None, "page-not-readable"),
                 ("records not readable", "enrollment-unavailable", None, unreadable, None))
        for case, reason, page_error, step_error, sentence in cases:
            with self.subTest(case=case), tempfile.TemporaryDirectory() as temporary:
                app = Mock(viewport={"width": 960, "height": 700}, confirm_pressed=None, sentences_seen={})
                app.open_setup.return_value = True
                app.confirmation_shown.return_value = ("confirmed-writing-ready", True)
                app.confirmation_shown.side_effect = page_error
                app.close.side_effect = check.CheckFailure("window-close-timeout")

                def press():
                    app.confirm_pressed = check.time.time()
                    if reason:
                        raise check.CheckFailure(reason)

                app.confirm_applicant.side_effect = press
                desktop = MagicMock()
                desktop.__enter__.return_value = desktop
                desktop.launch.return_value.__enter__.return_value = app
                module = SimpleNamespace(Desktop=Mock(return_value=desktop))
                receipt = check.new_receipt("first-launch", PINS)
                step = Mock(side_effect=step_error, return_value="writing-store-recorded")
                with patch.dict(sys.modules, {"installed_applicant_window": module}), \
                        patch.dict(check.os.environ, {"XDG_CONFIG_HOME": str(Path(temporary) / "config"),
                                                      "XDG_DATA_HOME": str(Path(temporary) / "data")}), \
                        patch.multiple(check, account_preflight=Mock(return_value=Path(temporary)),
                                       install_package=Mock(return_value=Path(temporary) / "kareero"),
                                       absent_enrollment=Mock(), private_object=Mock(), enrollment_step=step), \
                        self.assertRaises(check.CheckFailure) as failure:
                    check.prove_route(SimpleNamespace(route="first-launch"), PINS, receipt)
                self.assertEqual(failure.exception.reason, reason or "window-close-timeout")
                record = receipt["confirmation"]
                self.assertEqual(None if record is None else record["sentence"], sentence)

    def test_a_window_which_becomes_unreadable_keeps_what_was_seen_before(self):
        app = Mock(confirm_pressed=check.time.time() - 20, sentences_seen={})
        app.sentences_seen["still-confirming"] = app.confirm_pressed + 5
        app.confirmation_shown.return_value = ("page-not-readable", False)
        with tempfile.TemporaryDirectory() as temporary:
            record = check.confirmation_record(app, Path(temporary) / "config", Path(temporary))
        self.assertEqual((record["sentence"], record["shownMs"], record["firstSeenMs"]),
                         ("page-not-readable", None, {"still-confirming": 5_000}))

    def test_a_confirmation_record_holds_only_listed_names_and_times(self):
        receipt = result("first-launch")
        record = {"sentence": "confirmed-writing-ready", "inView": True, "step": "writing-store-recorded",
                  "shownMs": None, "firstSeenMs": {"still-confirming": 40}, "seenMs": 900, "writtenMs": None}
        receipt["confirmation"] = record
        self.assertEqual(check.valid_receipt(receipt, "first-launch", PINS, 0), receipt)
        for key, value in (("sentence", "Synthetic text"), ("step", "/synthetic/path"), ("inView", "yes"),
                           ("shownMs", -1), ("shownMs", "900"),
                           ("firstSeenMs", None), ("firstSeenMs", {"Synthetic text": 1}),
                           ("firstSeenMs", {"still-confirming": -1}),
                           ("seenMs", -1), ("seenMs", True), ("writtenMs", "900"), ("extra", 1)):
            with self.subTest(key=key, value=value):
                changed = {**receipt, "confirmation": {**record, key: value}}
                self.assertIsNone(check.valid_receipt(changed, "first-launch", PINS, 0))

    def test_complete_routes_require_every_positive_observation(self):
        for route in check.ROUTES:
            receipt = result(route)
            self.assertEqual(check.valid_receipt(receipt, route, PINS, 0), receipt)
            for name in receipt["observations"]:
                incomplete = copy.deepcopy(receipt)
                incomplete["observations"].remove(name)
                self.assertIsNone(check.valid_receipt(incomplete, route, PINS, 0), name)
            for name in receipt["evidence"]:
                incomplete = copy.deepcopy(receipt)
                del incomplete["evidence"][name]
                self.assertIsNone(check.valid_receipt(incomplete, route, PINS, 0), name)

    def test_wrong_identity_state_and_order_cannot_pass(self):
        receipt = result("existing-fact")
        for key in PINS:
            changed = copy.deepcopy(receipt)
            changed[key] = "f" * len(PINS[key])
            self.assertIsNone(check.valid_receipt(changed, "existing-fact", PINS, 0), key)
        changed = copy.deepcopy(receipt)
        changed["evidence"]["afterRead"] = "f" * 64
        self.assertIsNone(check.valid_receipt(changed, "existing-fact", PINS, 0))
        changed = copy.deepcopy(receipt)
        changed["observations"][0:2] = reversed(changed["observations"][0:2])
        self.assertIsNone(check.valid_receipt(changed, "existing-fact", PINS, 0))
        changed = copy.deepcopy(receipt)
        changed["viewports"][2] = {"width": 300, "height": 200}
        self.assertIsNone(check.valid_receipt(changed, "existing-fact", PINS, 0))
        self.assertIsNone(check.valid_receipt(receipt, "first-launch", PINS, 0))
        self.assertIsNone(check.valid_receipt(receipt, "existing-fact", PINS, 1))

    def test_blank_hold_never_masks_the_other_route(self):
        held = check.new_receipt("first-launch", PINS)
        held.update(outcome="HELD", reason="first-use-unavailable",
                    observations=list(check.FIRST_USE_HELD), viewports=[{"width": 960, "height": 700}],
                    evidence={"absence": "e" * 64})
        accepted = check.valid_receipt(held, "first-launch", PINS, 0)
        self.assertEqual(accepted, held)
        summary = check.summarize_routes(PINS, {"first-launch": accepted,
                                                 "existing-fact": result("existing-fact")})
        self.assertEqual(summary["outcome"], "HELD")
        self.assertEqual(summary["routes"]["first-launch"]["outcome"], "HELD")
        self.assertEqual(summary["routes"]["existing-fact"]["outcome"], "PASS")
        missing = check.summarize_routes(PINS, {"first-launch": held, "existing-fact": None})
        self.assertEqual(missing["routes"]["existing-fact"]["outcome"], "INCOMPLETE")
        self.assertEqual(missing["outcome"], "INCOMPLETE")
        held["observations"].pop()
        self.assertIsNone(check.valid_receipt(held, "first-launch", PINS, 0))

    def test_untrusted_or_unbounded_output_is_reduced_to_known_fields(self):
        receipt = result("first-launch")
        receipt["private"] = "arbitrary text"
        self.assertIsNone(check.valid_receipt(receipt, "first-launch", PINS, 0))
        receipt = result("first-launch")
        receipt["reason"] = "/arbitrary/path"
        self.assertIsNone(check.valid_receipt(receipt, "first-launch", PINS, 0))

    def test_complete_ui_without_carrier_retirement_is_incomplete(self):
        with tempfile.TemporaryDirectory() as temporary:
            path = Path(temporary) / "observation"
            original = result("existing-fact")
            path.write_text(json.dumps(original))
            incomplete = check.read_route(path, 97, "existing-fact", PINS)
            self.assertEqual(incomplete["outcome"], "INCOMPLETE")
            self.assertEqual(incomplete["reason"], "scope-retirement")
            self.assertEqual(incomplete["observations"], original["observations"])
            failed_carrier = check.read_route(path, 1, "existing-fact", PINS)
            self.assertEqual(failed_carrier["outcome"], "INCOMPLETE")
            self.assertEqual(failed_carrier["reason"], "carrier-incomplete")
            self.assertEqual(failed_carrier["observations"], original["observations"])

    def test_private_result_ignores_adjacent_service_diagnostics_and_refuses_replacement(self):
        with tempfile.TemporaryDirectory() as temporary:
            home = Path(temporary)
            observation = result("existing-fact")
            (home / "service.stdout").write_text("xdg activation diagnostics\n" + json.dumps(observation) + "\n")
            check.write_private_result(home, observation)
            self.assertEqual(check.read_private_result(home), observation)
            with self.assertRaises((OSError, check.CheckFailure)):
                check.write_private_result(home, observation)
            (home / check.RESULT_NAME).unlink()
            (home / check.RESULT_NAME).symlink_to(home / "service.stdout")
            with self.assertRaises((OSError, check.CheckFailure)):
                check.read_private_result(home)

    def test_duplicate_keys_cannot_suppress_an_independent_other_route(self):
        with tempfile.TemporaryDirectory() as temporary:
            first = Path(temporary) / "first"
            first.write_text('{"schema":"duplicate","schema":"other"}')
            self.assertIsNone(check.read_route(first, 0, "first-launch", PINS))
            summary = check.summarize_routes(PINS, {"first-launch": None, "existing-fact": result("existing-fact")})
            self.assertEqual(summary["routes"]["existing-fact"]["outcome"], "PASS")


class NativeRecordTests(unittest.TestCase):
    def test_the_folder_left_before_a_visit_is_open_to_its_group(self):
        with tempfile.TemporaryDirectory() as temporary:
            folder = Path(temporary) / "data"
            check.leave_shared_folder(folder)
            self.assertEqual(folder.stat().st_mode & 0o7777, 0o775)
            with self.assertRaises(check.CheckFailure):
                check.private_object(folder, True)

    def test_each_sentence_after_a_confirmation_has_its_own_name(self):
        def node(text, top=20):
            return {"name": text, "text": "", "role": "paragraph", "states": {"VISIBLE", "SHOWING"},
                    "rect": (15, top, 400, 30)}

        viewport = (0, 0, 960, 700)
        for name, sentence in check.CONFIRMATION_SENTENCES:
            with self.subTest(name=name):
                self.assertEqual(check.confirmation_sentence([node(sentence)], viewport), (name, True))
                self.assertEqual(check.confirmation_sentence([node(sentence, top=900)], viewport), (name, False))
        self.assertEqual(check.confirmation_sentence([node("Unrelated")], viewport), ("none-of-these", False))
        self.assertEqual(check.confirmation_sentence([], viewport), ("page-not-readable", False))
        page = (Path(__file__).parents[2] / "src" / "career-profile.ts").read_text(encoding="utf-8")
        for name, sentence in check.CONFIRMATION_SENTENCES:
            with self.subTest(written_by_the_page=name):
                rest = sentence.removeprefix(check.CONFIRMED).strip()
                self.assertIn(rest or check.CONFIRMED, page)

    def test_the_step_is_the_furthest_record_of_the_saving(self):
        with tempfile.TemporaryDirectory() as temporary:
            config, workspace = Path(temporary) / "config", Path(temporary) / "data"
            control = config / "applicant-enrollment"
            registry = workspace / "applicant-registry-synthetic"
            self.assertEqual(check.enrollment_step(config), "nothing-written")
            self.assertIsNone(check.last_write_ms(config, workspace, 0.0))
            control.mkdir(parents=True)
            registry.mkdir(parents=True)
            self.assertEqual(check.enrollment_step(config), "preparation-started")
            for name, data, step in (
                ("original.json", b"synthetic", "enrollment-started"),
                ("applicant-settlement", b"synthetic", "enrollment-started"),
                ("applicant-settlement", b"kareero-settlement-complete-v1\n", "enrollment-recorded"),
                ("writing-preferences.owner.json", b"reserved\n", "writing-store-started"),
                ("writing-preferences.owner.json", b"reserved\ncomplete\n", "writing-store-recorded"),
            ):
                (control / name).write_bytes(data)
                self.assertEqual(check.enrollment_step(config), step)
            later = registry / "record"
            later.write_bytes(b"synthetic")
            pressed = later.stat().st_mtime + 1000
            self.assertIsNone(check.last_write_ms(config, workspace, pressed))
            check.os.utime(later, (pressed + 2, pressed + 2))
            self.assertEqual(check.last_write_ms(config, workspace, pressed), 2000)
            gone = control / "gone-while-read"
            listed = check.Path.rglob
            with patch.object(check.Path, "rglob", lambda root, pattern: [gone, *listed(root, pattern)]):
                self.assertEqual(check.last_write_ms(config, workspace, pressed), 2000)

    def test_only_on_screen_review_values_and_exact_native_confirmation_time_qualify(self):
        def node(text, rect, role="paragraph"):
            return {"name": text, "text": "", "role": role, "states": {"VISIBLE", "SHOWING"}, "rect": rect}

        tree = [node("Proposed applicant", (15, 20, 200, 30)),
                node("Synthetic writing applicant", (15, 70, 260, 30)),
                node("No direction will be saved.", (15, 850, 300, 30)),
                node("Unrelated hidden parent", (0, 0, 800, 700), role="document web"),
                node("Confirmed 2026-01-02 at 03:04:05 UTC", (15, 160, 400, 30))]
        visible = check.visible_text(tree, (0, 0, 960, 700))
        self.assertIn("Synthetic writing applicant", visible)
        self.assertNotIn("No direction will be saved.", visible)
        self.assertNotIn("Unrelated hidden parent", visible)
        self.assertEqual(check.confirmation_time(visible, 1767323045), 1767323045)
        with self.assertRaises(check.CheckFailure):
            check.confirmation_time(visible, 1767323046)
        with self.assertRaises(check.CheckFailure):
            check.confirmation_time("Confirmed 2026-02-31 at 03:04:05 UTC")

    def test_owner_scope_binds_exact_completed_record_and_immutable_reservation(self):
        from uuid import UUID
        pins = tuple(UUID(int=number).bytes for number in range(1, 5))
        receipt = {key: str(UUID(bytes=value)) for key, value in zip(
            ("operationId", "applicantId", "enrollmentGeneration", "selectionGeneration"), pins)}
        witness = lambda inode: {"device": 2, "inode": inode, "handle_type": 1, "handle": [inode]}
        reserved = {"version": 2, "state": "reserved", "principal": 1234, "receipt": receipt,
                    **{name: witness(index) for index, name in enumerate(
                        ("record", "control_parent", "workspace", "writing_directory", "settlement"), 1)}}
        encode = lambda value: json.dumps(value, separators=(",", ":")).encode() + b"\n"
        complete = {**reserved, "state": "complete", **{name: witness(index) for index, name in enumerate(
                    ("namespace", "main", "journal", "history"), 6)},
                    "reservation_digest": list(hashlib.sha256(encode(reserved)).digest())}
        scope, parsed = check.owner_scope(encode(reserved) + encode(complete), pins, 1234)
        self.assertEqual(scope, hashlib.sha256(encode(complete)).digest())
        self.assertEqual(parsed, complete)
        altered = copy.deepcopy(complete)
        altered["receipt"]["applicantId"] = str(UUID(int=99))
        with self.assertRaises(check.CheckFailure):
            check.owner_scope(encode(reserved) + encode(altered), pins, 1234)
        altered = copy.deepcopy(complete)
        altered["reservation_digest"][0] ^= 1
        with self.assertRaises(check.CheckFailure):
            check.owner_scope(encode(reserved) + encode(altered), pins, 1234)

    def test_history_binds_genesis_and_the_four_saved_effects(self):
        scope = b"s" * 32
        operation = b"o" * 16
        intent = b"i" * 32
        states = [b"g" * 32, b"g" * 32, b"p" * 32, b"p" * 32, b"s" * 32]
        frames = []
        for phase, ledger in enumerate(states):
            prev = hashlib.sha256(frames[-1]).digest() if frames else bytes(32)
            frames.append(bytes((1, phase)) + scope + prev + ledger +
                          (operation + intent if phase else bytes(48)))
        genesis = frames[0]
        history = b"".join(frames)
        self.assertTrue(check.valid_history(genesis, scope, states[0]))
        self.assertTrue(check.valid_history(history, scope, states[0], operation, intent, states[2], states[4]))
        for position in (1, 36, 67, 109, 125, 146 + 1, 4 * 146 + 67):
            changed = bytearray(history)
            changed[position] ^= 1
            self.assertFalse(check.valid_history(bytes(changed), scope, states[0], operation, intent, states[2], states[4]))
        self.assertFalse(check.valid_history(history[:-146], scope, states[0], operation, intent, states[2], states[4]))

    def test_saved_owner_cannot_be_replaced_even_with_the_same_inode(self):
        name = "control/writing-preferences.owner.json"
        before = {name: [1, 2, 0o600, 1, "a" * 64]}
        after = {name: [1, 2, 0o600, 1, "b" * 64]}
        self.assertFalse(check.unchanged_except_direction(before, after))

    def test_original_operation_must_match_the_reviewed_source(self):
        operation = "10000000-0000-4000-8000-000000000001"
        direction = "20000000-0000-4000-8000-000000000001"
        content = {"wording": check.DIRECTION, "languages": ["it"]}
        revision = {"source": {"operation": operation, "direction": direction, "revision": 1,
                               "predecessor": 0, "state": "Confirmed", "content": content,
                               "actor": "Applicant", "confirmed_at": 100},
                    "previous_digest": [0] * 32, "intent_digest": [1] * 32}
        record = {"intent": {"operation": operation, "expected_base": 0, "action": {"Save": content}},
                  "outcome": {"Settled": 1}}
        self.assertTrue(check.valid_direction_record(revision, record, operation))
        for key, value in (("operation", direction), ("state", "Withdrawn"), ("actor", "Model"),
                           ("content", {"wording": "different", "languages": ["it"]})):
            changed = copy.deepcopy(revision)
            changed["source"][key] = value
            self.assertFalse(check.valid_direction_record(changed, record, operation), key)
        changed = copy.deepcopy(record)
        changed["outcome"] = {"Settled": 2}
        self.assertFalse(check.valid_direction_record(revision, changed, operation))

    def test_owned_snapshot_keeps_identity_and_detects_replacement(self):
        with tempfile.TemporaryDirectory() as temporary:
            root = Path(temporary)
            file = root / "record"
            file.write_bytes(b"first")
            file.chmod(0o600)
            before = check.protected_snapshot(root)
            file.write_bytes(b"second")
            self.assertNotEqual(before, check.protected_snapshot(root))
            (root / "unexpected-link").symlink_to(file)
            with self.assertRaises(check.CheckFailure):
                check.protected_snapshot(root)


if __name__ == "__main__":
    unittest.main()
