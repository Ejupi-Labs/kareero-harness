"""Pure entry and sequencing controls. No installed desktop is launched."""

from contextlib import contextmanager
import io
import json
from pathlib import Path
import sys
from types import SimpleNamespace
import unittest
from unittest.mock import patch

import installed_trial as trial


REVISION = "a" * 40
TREE = "b" * 40
ARCHIVE = Path("/example/stage") / ("Kareero-1.0.0-linux-x86_64-" + REVISION[:12] + ".tar.gz")
PIN_ARGS = ["opportunities", str(ARCHIVE), REVISION, TREE, "c" * 64, "d" * 64]


class TrialControls(unittest.TestCase):
    def test_exact_pins_required_before_any_launch(self):
        pins = trial._pins(PIN_ARGS)
        self.assertEqual(pins.archive, ARCHIVE)
        self.assertEqual(pins.revision, REVISION)
        for args in (
            PIN_ARGS[:-1], ["unknown origin", *PIN_ARGS[1:]], [PIN_ARGS[0], ARCHIVE.name, *PIN_ARGS[2:]],
            [*PIN_ARGS[:2], "A" * 40, *PIN_ARGS[3:]], [*PIN_ARGS[:4], "c" * 63, PIN_ARGS[5]],
            [PIN_ARGS[0], str(ARCHIVE.with_name("fixture.tar.gz")), *PIN_ARGS[2:]],
        ):
            with self.assertRaises(trial.TrialFailure):
                trial._pins(args)

    def test_closed_output_refuses_inferred_or_crossed_counts(self):
        good = dict(trial.COUNTS)
        output = io.StringIO()
        self.assertEqual(trial.main(PIN_ARGS, trial=lambda *_: good, output=output), 0)
        self.assertEqual(json.loads(output.getvalue()), {"origin": "opportunities", "outcome": "PASS", "counts": good})
        for unproved in ({**good, "secret": "private value"}, {**good, "references": True}, None):
            output = io.StringIO()
            self.assertEqual(trial.main(PIN_ARGS, trial=lambda *_: unproved, output=output), 1)
            self.assertEqual(json.loads(output.getvalue()), {
                "origin": "opportunities", "outcome": "INCOMPLETE", "phase": "journey", "reason": "journey-unconfirmed",
            })
            self.assertEqual(len(output.getvalue().splitlines()), 1)

    def test_closed_diagnostic_survives_the_installed_failure_receipt_only_in_phase(self):
        from controlled_build import TrialFailure, read_result
        from installed_session import _step
        from journey_protocol import JourneyFailure

        for origin in ("opportunities", "agent"):
            for phase, reason, accepted in (
                ("preview", "goal-old-start-heading-changed", True),
                ("kept", "goal-old-start-heading-changed", False),
                ("forgotten", "goal-open-owner-binding", True),
                ("preview", "goal-open-owner-binding", False),
                ("preview", "goal-old-start-document-owner", True),
                ("acknowledged", "goal-old-start-document-owner", False),
                ("preview", "command", True),
                ("preview", "goal-old-start-cmd-active-before-tab-timeout", True),
                ("kept", "goal-old-start-cmd-active-before-tab-timeout", False),
                ("preview", "goal-old-start-cmd-active-after-tab-exit", True),
                ("kept", "goal-open-cmd-raw-focus-launch", True),
                ("preview", "goal-open-cmd-raw-focus-launch", False),
                ("preview", "ready-cmd-active-output", True),
                ("preview", "retirement-cmd-close-exit", True),
                ("preview", "goal-old-aim-no-match", True),
                ("kept", "goal-old-aim-no-match", False),
                ("kept", "confirm-focus-recheck", True),
                ("preview", "confirm-focus-recheck", False),
                ("preview", "goal-old-aim-changed", False),
                ("preview", "goal-old-aim-" + "private string", False),
            ):
                with self.subTest(origin=origin, phase=phase, reason=reason):
                    self.assertEqual(trial.accepts_failure(phase, reason, origin=origin), accepted)
                    def fail(*_):
                        with _step(phase, "driver", origin=origin):
                            raise JourneyFailure(reason)
                    output = io.StringIO()
                    self.assertEqual(trial.main([origin, *PIN_ARGS[1:]], trial=fail, output=output), 1)
                    with self.assertRaises(TrialFailure) as outer:
                        read_result(output.getvalue().encode("ascii"), origin, 1)
                    self.assertEqual(outer.exception.args, (phase, reason if accepted else "driver"))
                    crossed = {"origin": origin, "outcome": "INCOMPLETE", "phase": phase, "reason": reason}
                    if not accepted:
                        with self.assertRaises(TrialFailure) as rejected:
                            read_result(json.dumps(crossed).encode("ascii"), origin, 1)
                        self.assertEqual(rejected.exception.args, ("unconfirmed",))
                    self.assertEqual(json.loads(output.getvalue()), {
                        "origin": origin, "outcome": "INCOMPLETE", "phase": phase,
                        "reason": reason if accepted else "driver",
                    })

    def test_kept_result_reasons_remain_scoped_in_inner_and_outer_receipts(self):
        from controlled_build import TrialFailure, read_result

        known = ("kept-first-heading-no-match", "kept-open-reach", "kept-opened-source-ambiguous",
                 "kept-save-reference-unavailable", "kept-keep-recheck", "kept-references-repeated")
        for origin in ("opportunities", "agent"):
            for phase in ("preview", "kept", "forgotten", "acknowledged"):
                for reason in (*known, "kept-opened-source-content", "kept-invented-unavailable"):
                    with self.subTest(origin=origin, phase=phase, reason=reason):
                        accepted = phase == "kept" and reason in known
                        self.assertEqual(trial.accepts_failure(phase, reason, origin=origin), accepted)
                        self.assertFalse(trial.accepts_failure(phase, reason, origin="unknown"))
                        raw = json.dumps({"outcome": "INCOMPLETE", "origin": origin, "phase": phase,
                                          "reason": reason}).encode() + b"\n"
                        with self.assertRaises(TrialFailure) as failure:
                            read_result(raw, origin, 1)
                        self.assertEqual(failure.exception.args, (phase, reason) if accepted else ("unconfirmed",))
                        with self.assertRaises(TrialFailure) as crossed:
                            read_result(raw, "agent" if origin == "opportunities" else "opportunities", 1)
                        self.assertEqual(crossed.exception.args, ("unconfirmed",))

    def test_origin_diagnostics_require_the_entry_that_can_run_the_checkpoint(self):
        from controlled_build import TrialFailure, read_result
        from installed_session import _step
        from journey_protocol import JourneyFailure

        for origin, phase, reason, accepted in (
            ("opportunities", "preview", "agent-open-no-match", False),
            ("agent", "preview", "agent-open-no-match", True),
            ("agent", "kept", "direct-panta-reach", False),
            ("opportunities", "kept", "direct-panta-reach", True),
            ("agent", "forgotten", "agent-panta-recheck", False),
            ("opportunities", "forgotten", "agent-panta-recheck", True),
            ("opportunities", "acknowledged", "agent-heading-unavailable", True),
            ("agent", "acknowledged", "agent-heading-unavailable", False),
            ("agent", "preview", "goal-other-aim-no-match", False),
            ("agent", "kept", "review-no-canton-ambiguous", False),
            ("opportunities", "preview", "edit-no-confirm-present", True),
            ("opportunities", "preview", "search-heading-native-label-literal", True),
            ("agent", "kept", "search-keep-native-label-conflict", True),
            ("opportunities", "forgotten", "search-heading-native-label-literal", False),
            ("agent", "preview", "goal-heading-native-label-literal", False),
            ("agent", "preview", "ready-native-label-literal", False),
            ("agent", "preview", "search-heading-native-label", True),
        ):
            with self.subTest(origin=origin, phase=phase, reason=reason):
                raw = (json.dumps({"origin": origin, "outcome": "INCOMPLETE", "phase": phase,
                                   "reason": reason}) + "\n").encode("ascii")
                self.assertEqual(trial.accepts_failure(phase, reason, origin=origin), accepted)
                self.assertFalse(trial.accepts_failure(phase, reason))
                with self.assertRaises(TrialFailure) as outer:
                    read_result(raw, origin, 1)
                self.assertEqual(outer.exception.args, (phase, reason) if accepted else ("unconfirmed",))

                def fail(*_):
                    with _step(phase, "driver", origin=origin):
                        raise JourneyFailure(reason)

                output = io.StringIO()
                self.assertEqual(trial.main([origin, *PIN_ARGS[1:]], trial=fail, output=output), 1)
                self.assertEqual(json.loads(output.getvalue()), {
                    "origin": origin, "outcome": "INCOMPLETE", "phase": phase,
                    "reason": reason if accepted else "driver",
                })

    def test_agent_label_findings_only_survive_the_agent_entry_and_phase(self):
        from controlled_build import TrialFailure, read_result
        from installed_session import _step
        from journey_protocol import NativeReadFailure, checked_task

        cuts = {("agent", "preview"), ("agent", "kept"),
                ("opportunities", "forgotten"), ("opportunities", "acknowledged")}
        for origin in ("agent", "opportunities"):
            for phase in ("preview", "kept", "forgotten", "acknowledged"):
                for source, issue, known in (
                    ("checkbox", "target-binding", True), ("heading", "state", True),
                    ("article", "child-count", True), ("region", "target-role", True),
                    ("other", "interface", True), ("control", "relation-duplicate", True),
                    ("private-source", "target-binding", False), ("checkbox", "private-issue", False),
                ):
                    reason = f"agent-heading-native-label-{source}-{issue}"
                    accepted = known and (origin, phase) in cuts
                    with self.subTest(origin=origin, phase=phase, reason=reason):
                        self.assertEqual(trial.accepts_failure(phase, reason, origin=origin), accepted)
                        self.assertFalse(trial.accepts_failure(phase, reason))
                        raw = json.dumps({"outcome": "INCOMPLETE", "origin": origin, "phase": phase,
                                          "reason": reason}).encode() + b"\n"
                        with self.assertRaises(TrialFailure) as outer:
                            read_result(raw, origin, 1)
                        self.assertEqual(outer.exception.args, (phase, reason) if accepted else ("unconfirmed",))

                        def failed_read():
                            raise NativeReadFailure("native-label", label_detail="conflict",
                                                    label_issue=issue, label_source=source)

                        def fail(*_):
                            with _step(phase, "driver", origin=origin):
                                checked_task("agent-heading", failed_read)

                        output = io.StringIO()
                        self.assertEqual(trial.main([origin, *PIN_ARGS[1:]], trial=fail, output=output), 1)
                        self.assertEqual(json.loads(output.getvalue()), {
                            "origin": origin, "outcome": "INCOMPLETE", "phase": phase,
                            "reason": (reason if accepted else
                                       "agent-heading-native-label" if not known and (origin, phase) in cuts
                                       else "driver"),
                        })

    def test_label_finding_keeps_historical_search_and_unrelated_failures(self):
        from journey_protocol import JourneyFailure, NativeReadFailure, checked_task

        def failed_read():
            raise NativeReadFailure("native-label", label_detail="conflict",
                                    label_source="checkbox", label_issue="name-mismatch")

        for task, expected in (("search-heading", "search-heading-native-label-conflict"),
                               ("search-keep", "search-keep-native-label-conflict"),
                               ("goal-heading", "goal-heading-native-label"),
                               ("agent-heading", "agent-heading-native-label-checkbox-name-mismatch")):
            with self.subTest(task=task), self.assertRaises(JourneyFailure) as failure:
                checked_task(task, failed_read)
            self.assertEqual(failure.exception.reason, expected)
        self.assertTrue(trial.accepts_failure("kept", "agent-heading-native-label", origin="agent"))

    def test_preserves_only_closed_session_failure_reasons(self):
        class SessionFailure(Exception):
            def __init__(self, phase, reason):
                self.phase, self.reason = phase, reason

        session = SimpleNamespace(SessionFailure=SessionFailure, _PHASE_TAGS={"setup", "kept"}, _REASONS={"receiver"})

        def fail(reason):
            def run(*_):
                raise SessionFailure("kept", reason)
            return run

        with patch.dict(sys.modules, {"installed_session": session}):
            self.assertTrue(trial.accepts_failure("kept", "receiver"))
            self.assertFalse(trial.accepts_failure("kept", "unapproved content"))
            self.assertFalse(trial.accepts_failure("archive", "receiver"))
            for reason, expected in (("receiver", ("kept", "receiver")), ("unapproved content", ("journey", "journey-unconfirmed"))):
                output = io.StringIO()
                self.assertEqual(trial.main(PIN_ARGS, trial=fail(reason), output=output), 1)
                result = json.loads(output.getvalue())
                self.assertEqual((result["phase"], result["reason"]), expected)
                self.assertNotIn("unapproved content", output.getvalue())

    def test_launch_uses_installed_identity_and_waits_for_manager_retirement(self):
        stage = Path("/example/stage")
        home = stage / "home"
        workspace = home / ".local/share/com.ejupilabs.kareero"
        launcher = home / ".local/bin/kareero"
        image = home / ".local/share/kareero-programs/releases" / REVISION / "kareero"
        observed = []

        @contextmanager
        def desktop():
            observed.append("manager-started")
            yield
            observed.append("manager-retired")

        def session(*values):
            self.assertEqual(values, (launcher, image, PIN_ARGS[5], workspace, "opportunities"))
            observed.append("session")
            return dict(trial.COUNTS)

        with patch.object(trial, "_preflight", return_value=home), \
             patch.object(trial, "_install", return_value=(launcher, image)), \
             patch.object(trial, "_desktop", desktop), \
             patch.dict(sys.modules, {"installed_session": SimpleNamespace(run_session=session)}):
            self.assertEqual(trial.run_trial(trial._pins(PIN_ARGS), stage), trial.COUNTS)
        self.assertEqual(observed, ["manager-started", "session", "manager-retired"])

    def test_ordinary_install_inspects_both_before_and_after_removing_extraction(self):
        import tempfile

        with tempfile.TemporaryDirectory() as work:
            stage = Path(work)
            home = stage / "home"
            home.mkdir()
            archive = stage / ARCHIVE.name
            archive.touch()
            pins = trial._pins([PIN_ARGS[0], str(archive), *PIN_ARGS[2:]])
            extracted = None
            checks = []
            status = {"revision": REVISION}
            bin_dir = home / ".local/bin"
            image = home / ".local/share/kareero-programs/releases" / REVISION / "kareero"
            image.parent.mkdir(parents=True)
            image.touch()
            bin_dir.mkdir(parents=True)
            (bin_dir / "kareero").symlink_to(image)

            def unpack(package, destination):
                nonlocal extracted
                self.assertEqual(package, archive)
                extracted = destination
                destination.mkdir()
                return REVISION

            def inspect(actual, inspected_home, revision, raw):
                self.assertEqual((actual, inspected_home, revision, raw), (status, home, REVISION, {}))
                checks.append(("inspect", extracted.exists()))
                return "same-install"

            def command(args, _phase):
                checks.append((args[1], extracted.exists()))
                if args[1] == "--check-linux-package":
                    return (REVISION + " default\n").encode()
                return json.dumps(status).encode()

            ordinary = SimpleNamespace(
                read_json=json.loads,
                inspect_install=inspect,
                installed_paths=lambda _: (bin_dir, image.parents[2], home / ".local/share/applications"),
            )
            with (
                patch.dict(sys.modules, {"linux_installed": SimpleNamespace(unpack=unpack),
                                         "linux_package_smoke": ordinary}),
                patch.object(trial, "_command", command),
                patch.object(trial, "_archive_contents", return_value={}),
                patch.object(trial, "_digest", side_effect=[
                    ("archive", PIN_ARGS[4]), ("archive", PIN_ARGS[4]), ("image", PIN_ARGS[5]),
                ]),
            ):
                self.assertEqual(trial._install(pins, home), (bin_dir / "kareero", image))
            self.assertEqual(checks, [
                ("install", True), ("inspect", True), ("status", False),
                ("inspect", False), ("--check-linux-package", False),
            ])

    def test_failure_after_session_success_is_not_a_pass(self):
        @contextmanager
        def desktop():
            yield
            raise trial.TrialFailure("retirement")

        with (
            patch.object(trial, "_preflight", return_value=Path("/example/stage/home")),
            patch.object(trial, "_install", return_value=(Path("/launcher"), Path("/image"))),
            patch.object(trial, "_desktop", desktop),
            patch.dict(sys.modules, {"installed_session": SimpleNamespace(run_session=lambda *_: dict(trial.COUNTS))}),
        ):
            output = io.StringIO()
            self.assertEqual(trial.main(PIN_ARGS, output=output), 1)
            self.assertEqual(json.loads(output.getvalue()), {
                "origin": "opportunities", "outcome": "INCOMPLETE", "phase": "retirement",
                "reason": "shutdown-unconfirmed",
            })
