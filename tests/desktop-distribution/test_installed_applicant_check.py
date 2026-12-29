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
    def test_namesake_refusals_require_the_exact_reader_prefix(self):
        for route, other in ((check.DRAFT_ROUTE, check.PRIORITY_ROUTE), (check.PRIORITY_ROUTE, check.DRAFT_ROUTE)):
            with self.subTest(route=route):
                self._check_namesake_refusals(route, check.required_observations(other))

    def _check_namesake_refusals(self, route, other):
        pins = {**PINS, 'fixtureSha256': 'f' * 64}
        expected = check.required_observations(route)
        end = expected.index('original-note-verified') + 1
        receipt = check.new_receipt(route, pins)
        receipt.update(outcome='FAIL', observations=list(expected[:end]),
                       viewports=[{'width': 960, 'height': 700}] * 3,
                       evidence={key: 'e' * 64 for key in ('enrollment', 'genesis', 'originals', 'saved')})
        legacy = {**receipt, 'reason': 'company-draft-peer'}
        self.assertEqual(check.valid_receipt(legacy, route, pins, 0), legacy)
        for suffix in ('channel', 'history', 'content', 'note'):
            with self.subTest(suffix=suffix):
                bounded = {**receipt, 'reason': f'company-draft-peer-{suffix}'}
                self.assertEqual(check.valid_receipt(bounded, route, pins, 0), bounded)
                self.assertNotIn(bounded['reason'], check.reasons('first-launch'))
                for change in (
                    {'observations': list(expected[:end - 1])},
                    {'observations': list(expected[:end + 1])},
                    {'observations': list(other[:other.index('namesake-empty')])},
                    {'evidence': {**receipt['evidence'], 'afterRead': 'e' * 64}},
                    {'evidence': {key: value for key, value in receipt['evidence'].items() if key != 'saved'}},
                    {'reason': bounded['reason'] + '-other'},
                    {'outcome': 'INCOMPLETE'},
                ):
                    self.assertIsNone(check.valid_receipt({**bounded, **change}, route, pins, 0))

    def test_draft_save_details_require_the_writer_at_an_original_save_boundary(self):
        for route in (check.DRAFT_ROUTE, check.PRIORITY_ROUTE):
            with self.subTest(route=route):
                self._check_draft_save_details(route)

    def _check_draft_save_details(self, route):
        pins = {**PINS, "fixtureSha256": "f" * 64}
        expected = check.required_observations(route)
        for boundary in ("first-draft-saved", "second-draft-saved"):
            end = expected.index(boundary)
            receipt = check.new_receipt(route, pins)
            receipt.update(outcome="FAIL", reason="company-draft-save-binding", observations=list(expected[:end]),
                           viewports=[{"width": 960, "height": 700}] * 2,
                           evidence={key: "e" * 64 for key in ("enrollment", "genesis", "originals")})
            self.assertEqual(check.valid_receipt(receipt, route, pins, 0), receipt)
            self.assertIsNone(check.valid_receipt({**receipt, "outcome": "INCOMPLETE"}, route, pins, 0))
            self.assertIsNone(check.valid_receipt({**receipt, "observations": list(expected[:end - 2])}, route, pins, 0))

    def test_private_note_refusals_only_belong_to_the_unconfirmed_writer_note(self):
        route = check.DRAFT_ROUTE
        pins = {**PINS, 'fixtureSha256': 'f' * 64}
        expected = check.required_observations(route)
        end = expected.index('company-identified') + 1
        receipt = check.new_receipt(route, pins)
        receipt.update(outcome='FAIL', reason='company-draft-private-note-readback-text',
                       observations=list(expected[:end]),
                       viewports=[{'width': 960, 'height': 700}] * 2,
                       evidence={key: 'e' * 64 for key in ('enrollment', 'genesis', 'originals')})
        self.assertEqual(check.valid_receipt(receipt, route, pins, 0), receipt)
        for observations in (expected[:end - 1], expected[:end + 1], expected[:expected.index('reader-window') + 1]):
            changed = {**receipt, 'observations': list(observations)}
            self.assertIsNone(check.valid_receipt(changed, route, pins, 0))

    def test_note_save_result_refusal_is_closed_and_only_before_writer_confirmation(self):
        route = check.DRAFT_ROUTE
        pins = {**PINS, 'fixtureSha256': 'f' * 64}
        expected = check.required_observations(route)
        end = expected.index('company-identified') + 1
        receipt = check.new_receipt(route, pins)
        receipt.update(outcome='FAIL', reason='company-draft-private-note-save-result-unconfirmed',
                       observations=list(expected[:end]),
                       viewports=[{'width': 960, 'height': 700}] * 2,
                       evidence={key: 'e' * 64 for key in ('enrollment', 'genesis', 'originals')})
        for fault in ('unconfirmed', 'passive-tree-inventory', 'passive-tree-read', 'tree-read', 'tree-inventory'):
            with self.subTest(fault=fault):
                bounded = {**receipt, 'reason': f'company-draft-private-note-save-result-{fault}'}
                self.assertEqual(check.valid_receipt(bounded, route, pins, 0), bounded)
        for reason in ('company-draft-private-note-save-result-unconfirmed', *(
                'company-draft-private-note-save-slot-state' + suffix
                for suffix in ('', '-before-return', '-after-return'))):
            bounded = {**receipt, 'reason': reason}
            self.assertEqual(check.valid_receipt(bounded, route, pins, 0), bounded)
            for observations in (expected[:end - 1], expected[:end + 1], expected[:expected.index('reader-window') + 1]):
                changed = {**bounded, 'observations': list(observations)}
                self.assertIsNone(check.valid_receipt(changed, route, pins, 0))
        prefix = 'company-draft-private-note-save-slot-state-'
        for phase in ('before', 'after'):
            legacy = {**receipt, 'reason': f'{prefix}{phase}-return-ancestor'}
            self.assertEqual(check.valid_receipt(legacy, route, pins, 0), legacy)
            for boundary in ('outer', 'inner'):
                for fault in ('missing', 'defunct', 'collapsed', 'visibility', 'read'):
                    with self.subTest(phase=phase, boundary=boundary, fault=fault):
                        reason = f'{prefix}{phase}-return-{boundary}-ancestor-{fault}'
                        result = {**receipt, 'reason': reason}
                        checked = check.valid_receipt(result, route, pins, 0)
                        if boundary == 'outer' and fault == 'visibility':
                            self.assertIsNone(checked)
                        else:
                            self.assertEqual(checked, result)
                        for observations in (expected[:end - 1], expected[:end + 1]):
                            self.assertIsNone(check.valid_receipt(
                                {**result, 'observations': list(observations)}, route, pins, 0))
            self.assertIsNone(check.valid_receipt(
                {**receipt, 'reason': f'{prefix}{phase}-return-outer-ancestor-arbitrary'}, route, pins, 0))
        for fault in ('native-address', 'passive-tree-native-address'):
            changed = {**receipt, 'reason': f'company-draft-private-note-save-result-{fault}'}
            self.assertIsNone(check.valid_receipt(changed, route, pins, 0))

    def test_unsupported_note_slot_reasons_are_confined_to_original_save(self):
        route = check.DRAFT_ROUTE
        pins = {**PINS, 'fixtureSha256': 'f' * 64}
        expected = check.required_observations(route)
        end = expected.index('company-identified') + 1
        receipt = check.new_receipt(route, pins)
        receipt.update(outcome='FAIL', observations=list(expected[:end]),
                       viewports=[{'width': 960, 'height': 700}] * 2,
                       evidence={key: 'e' * 64 for key in ('enrollment', 'genesis', 'originals')})
        prefix = 'company-draft-private-note-save-slot-wrapper-'
        legacy = {**receipt, 'reason': prefix + 'role'}
        self.assertEqual(check.valid_receipt(legacy, route, pins, 0), legacy)
        for role in ('panel', 'section', 'filler', 'other'):
            for name in ('named', 'unnamed'):
                with self.subTest(role=role, name=name):
                    bounded = {**receipt, 'reason': prefix + role + '-' + name}
                    self.assertEqual(check.valid_receipt(bounded, route, pins, 0), bounded)
                    for observations in (expected[:end - 1], expected[:end + 1],
                                         expected[:expected.index('reader-window') + 1]):
                        self.assertIsNone(check.valid_receipt(
                            {**bounded, 'observations': list(observations)}, route, pins, 0))
                    self.assertIsNone(check.valid_receipt(
                        {**bounded, 'reason': bounded['reason'] + '-private'}, route, pins, 0))
                    self.assertNotIn(bounded['reason'], check.reasons('first-launch'))

    def test_edit_refusals_are_confined_to_the_first_saved_note(self):
        route = check.DRAFT_ROUTE
        pins = {**PINS, 'fixtureSha256': 'f' * 64}
        expected = check.required_observations(route)
        end = expected.index('private-note-saved') + 1
        receipt = check.new_receipt(route, pins)
        receipt.update(outcome='FAIL', observations=list(expected[:end]),
                       viewports=[{'width': 960, 'height': 700}] * 2,
                       evidence={key: 'e' * 64 for key in ('enrollment', 'genesis', 'originals')})
        details = ('leave-traversal-control', 'leave-traversal-identity', 'leave-traversal-tree',
                   'leave-traversal-text', 'leave-traversal-visibility', 'leave-traversal-focus',
                   'leave-decision-ownership', 'leave-decision-identity', 'leave-decision-tree',
                   'leave-decision-visibility', 'leave-decision-focus')
        for action in ('edit', 'selection', 'replacement', 'leave', 'keep', 'cancel', 'discard', 'original', *details):
            with self.subTest(action=action):
                bounded = {**receipt, 'reason': 'company-draft-private-edit-' + action}
                self.assertEqual(check.valid_receipt(bounded, route, pins, 0), bounded)
                for prefix in (expected[:end - 1], expected[:end + 1]):
                    self.assertIsNone(check.valid_receipt({**bounded, 'observations': list(prefix)}, route, pins, 0))
                for wrong in ({'outcome': 'PASS'}, {'reason': bounded['reason'] + '-other'},
                              {'evidence': {**bounded['evidence'], 'saved': 'e' * 64}},
                              {'raw': 'text'}):
                    self.assertIsNone(check.valid_receipt({**bounded, **wrong}, route, pins, 0))

    def test_passive_native_read_phases_require_the_failed_original_writer_prefix(self):
        route = check.DRAFT_ROUTE
        pins = {**PINS, 'fixtureSha256': 'f' * 64}
        expected = check.required_observations(route)
        end = expected.index('company-identified') + 1
        receipt = check.new_receipt(route, pins)
        receipt.update(outcome='FAIL', observations=list(expected[:end]),
                       viewports=[{'width': 960, 'height': 700}] * 2,
                       evidence={key: 'e' * 64 for key in ('enrollment', 'genesis', 'originals')})
        phases = ('desktop-root', 'retained-route', 'adjacent-status', 'retained-busy-heading',
                  'local-status', 'local-note-body')
        operations = ('cache', 'owner', 'identity', 'role', 'state', 'name', 'heading-text', 'count', 'child')
        families = ('bridge', 'capability', 'local', 'other')
        details = tuple(f'retained-route-{operation}-{family}' for operation in operations for family in families)
        for phase in (*phases, *details):
            with self.subTest(phase=phase):
                reason = 'company-draft-private-note-save-result-passive-tree-read-' + phase
                bounded = {**receipt, 'reason': reason}
                self.assertEqual(check.valid_receipt(bounded, route, pins, 0), bounded)
                for prefix in (expected[:end - 1], expected[:end + 1]):
                    self.assertIsNone(check.valid_receipt({**bounded, 'observations': list(prefix)}, route, pins, 0))
                self.assertIsNone(check.valid_receipt({**bounded, 'reason': reason + '-private-value'}, route, pins, 0))
        self.assertIsNone(check.valid_receipt(
            {**receipt, 'reason': 'company-draft-private-note-save-result-passive-tree-read-unknown'}, route, pins, 0))
        base = 'company-draft-private-note-save-result-passive-tree-read-'
        bounded = {**receipt, 'reason': base + details[0]}
        for changes in (
            {'outcome': 'PASS'}, {'outcome': 'INCOMPLETE'},
            {'evidence': {key: 'e' * 64 for key in ('enrollment', 'genesis')}},
            {'evidence': {**receipt['evidence'], 'saved': 'e' * 64}},
            {'reason': base + 'local-status-cache-bridge'},
            {'reason': base + 'retained-route-cache-runtime-error'},
            {'nativeError': 'private'},
        ):
            self.assertIsNone(check.valid_receipt({**bounded, **changes}, route, pins, 0))

    def test_initial_note_tree_reasons_are_closed_and_bound_to_the_failed_writer_prefix(self):
        route = check.DRAFT_ROUTE
        pins = {**PINS, 'fixtureSha256': 'f' * 64}
        expected = check.required_observations(route)
        end = expected.index('company-identified') + 1
        receipt = check.new_receipt(route, pins)
        receipt.update(outcome='FAIL', observations=list(expected[:end]),
                       viewports=[{'width': 960, 'height': 700}] * 2,
                       evidence={key: 'e' * 64 for key in ('enrollment', 'genesis', 'originals')})
        for step in ('open', 'add', 'editing', 'text-input', 'readback', 'save'):
            for fault in ('desktop', 'roots', 'node', 'owner', 'nodes', 'depth', 'inventory', 'read'):
                reason = f'company-draft-private-note-{step}-tree-{fault}'
                with self.subTest(reason=reason):
                    bounded = {**receipt, 'reason': reason}
                    self.assertEqual(check.valid_receipt(bounded, route, pins, 0), bounded)
        for changes in (
            {'reason': 'company-draft-private-note-discard-tree-read'},
            {'reason': 'company-draft-private-note-save-tree-native-address'},
            {'observations': list(expected[:end - 1])},
            {'observations': list(expected[:end + 1])},
            {'observations': list(expected[:expected.index('reader-window') + 1])},
            {'outcome': 'PASS'}, {'outcome': 'INCOMPLETE'}, {'evidence': {}},
        ):
            bounded = {**receipt, 'reason': 'company-draft-private-note-save-tree-read', **changes}
            self.assertIsNone(check.valid_receipt(bounded, route, pins, 0))

    def test_editor_description_refusals_are_closed_to_the_failed_writer_prefix(self):
        route = check.DRAFT_ROUTE
        pins = {**PINS, 'fixtureSha256': 'f' * 64}
        expected = check.required_observations(route)
        end = expected.index('company-identified') + 1
        receipt = check.new_receipt(route, pins)
        receipt.update(outcome='FAIL', observations=list(expected[:end]),
                       viewports=[{'width': 960, 'height': 700}] * 2,
                       evidence={key: 'e' * 64 for key in ('enrollment', 'genesis', 'originals')})
        prefix = 'company-draft-private-note-editing-description-'
        reasons = ('absent', 'singleton', 'duplicate', 'reversed', 'foreign-or-replaced',
                   'text-mismatch', 'local-mismatch', 'unclassified')
        for phase in ('first', 'recheck'):
            for fault in reasons:
                reason = f'{prefix}{phase}-{fault}'
                with self.subTest(reason=reason):
                    bounded = {**receipt, 'reason': reason}
                    self.assertEqual(check.valid_receipt(bounded, route, pins, 0), bounded)
        reason = prefix + 'first-absent'
        for changes in (
            {'reason': prefix + 'pending-absent'},
            {'reason': prefix + 'first-unknown'},
            {'reason': prefix + 'recheck-absent-private-value'},
            {'observations': list(expected[:end - 1])},
            {'observations': list(expected[:end + 1])},
            {'observations': list(expected[:expected.index('reader-window') + 1])},
            {'evidence': {**receipt['evidence'], 'saved': 'e' * 64}},
            {'evidence': {key: receipt['evidence'][key] for key in ('enrollment', 'genesis')}},
            {'outcome': 'PASS'}, {'outcome': 'INCOMPLETE'},
        ):
            with self.subTest(changes=changes):
                self.assertIsNone(check.valid_receipt({**receipt, 'reason': reason, **changes}, route, pins, 0))

    def test_company_tree_refusal_requires_the_matching_launch_prefix(self):
        route = check.DRAFT_ROUTE
        pins = {**PINS, 'fixtureSha256': 'f' * 64}
        expected = check.required_observations(route)
        for visit, launch, evidence in (
            ('writer', 'writing-window', ('enrollment', 'genesis', 'originals')),
            ('reader', 'reader-window', ('enrollment', 'genesis', 'originals', 'saved')),
        ):
            end = expected.index(launch) + 1
            receipt = check.new_receipt(route, pins)
            receipt.update(outcome='FAIL', observations=list(expected[:end]),
                           viewports=[{'width': 960, 'height': 700}] * (2 if visit == 'writer' else 3),
                           evidence={key: 'e' * 64 for key in evidence})
            for surface in ('today', 'goal-detail', 'followed-companies', 'company-detail', 'private-reason'):
                reason = f'company-draft-tree-{visit}-{surface}-read'
                bounded = {**receipt, 'reason': reason}
                with self.subTest(reason=reason):
                    self.assertEqual(check.valid_receipt(bounded, route, pins, 0), bounded)
                    wrong_visit = 'writer' if visit == 'reader' else 'reader'
                    for changed in (
                        {**bounded, 'reason': reason.replace(visit, wrong_visit)},
                        {**bounded, 'reason': reason + '-private'},
                        {**bounded, 'observations': list(expected[:end + 1])},
                        {**bounded, 'outcome': 'INCOMPLETE'},
                        {**bounded, 'evidence': {}},
                    ):
                        self.assertIsNone(check.valid_receipt(changed, route, pins, 0))
            for profile in check.ROUTES:
                unrelated = {**result(profile), 'reason': reason}
                self.assertIsNone(check.valid_receipt(unrelated, profile, PINS, 0))

    def test_only_a_retired_verified_pre_save_refusal_allows_the_separate_draft_visit(self):
        def stopped(route, reason):
            item = result(route)
            prefix = item["observations"][:item["observations"].index("empty-visible") + 1]
            item.update(observations=prefix, outcome="FAIL", reason=reason,
                        viewports=item["viewports"][:2],
                        evidence={k: v for k, v in item["evidence"].items() if k not in ("saved", "afterRead")})
            return item

        def status(blank, fact, blank_code=0, fact_code=0, independent=True):
            raw = {"first-launch": blank, "existing-fact": fact}
            summary = check.summarize_routes(PINS, raw)
            return check.writing_status(summary, blank_code, fact_code, independent)

        blank, fact = result("first-launch"), result("existing-fact")
        self.assertEqual(status(blank, fact), 0)
        self.assertEqual(status(blank, fact, 97), 1)
        for reason in ("writing-add", "writing-text", "writing-italian", "writing-review", "writing-save-confirmation",
                       "writing-italian-binding", "writing-italian-focus",
                       "writing-italian-visibility", "writing-italian-readback"):
            left, right = (stopped(route, reason) for route in check.ROUTES)
            self.assertEqual(status(left, right), 42)
            self.assertEqual(status(left, fact), 42)
            self.assertEqual(status(blank, right), 42)
            self.assertEqual(status(left, right, independent=False), 1)
            for code in (1, 42, 96, 97):
                self.assertEqual(status(left, right, blank_code=code), 1)
                self.assertEqual(status(left, right, fact_code=code), 1)
            for bad in (None, {**right, "outcome": "INCOMPLETE"}, {**right, "reason": "control-unavailable"},
                        {**right, "reason": "window-identity"}, {**right, "evidence": {}},
                        {**right, "reason": "writing-italian-after-save"},
                        {**right, "observations": right["observations"][:-1]},
                        {**right, "observations": [*right["observations"], "direction-reviewed"]},
                        {**right, "evidence": {**right["evidence"], "saved": "f" * 64}},
                        *({**right, k: "f" * len(v)} for k, v in PINS.items())):
                self.assertEqual(status(left, bad), 1)
            self.assertIsNone(check.valid_receipt({**right, "observations": right["observations"][:-1]},
                                                  "existing-fact", PINS, 0))

    def test_close_refusals_remain_failures_for_both_applicant_routes(self):
        reasons = ("already-closed", "timeout", "exit", "group", "descendants", "image", "unclosed")
        successful = {route: result(route) for route in check.ROUTES}
        self.assertEqual(check.writing_status(check.summarize_routes(PINS, successful), 0, 0, True), 0)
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
                    self.assertEqual(check.writing_status(summary, 0, 0, True), 1)
                    self.assertIsNone(check.valid_receipt({**receipt, "reason": reason + "-private"},
                                                         route, PINS, 0))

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
                with patch.dict(sys.modules, {"installed_applicant_window": module}), \
                        patch.dict(check.os.environ, {"XDG_CONFIG_HOME": "/synthetic/config",
                                                      "XDG_DATA_HOME": "/synthetic/data"}), \
                        patch.multiple(check, account_preflight=Mock(return_value=Path("/synthetic")),
                                       install_package=Mock(return_value=Path("/synthetic/kareero")),
                                       absent_enrollment=Mock(), fact_evidence=Mock(return_value="e" * 64),
                                       original_registry=registry), \
                        patch.object(check.os.path, "lexists", return_value=False), \
                        self.assertRaises(check.CheckFailure) as failure:
                    check.prove_route(SimpleNamespace(route=route), PINS, receipt)
                registry.assert_not_called()
                self.assertEqual(failure.exception.reason, "window-close-timeout")
                self.assertEqual(receipt["observations"][-1], "enrollment-confirmed")
                desktop.launch.assert_called_once_with()
                app.confirm_applicant.assert_called_once_with()
                app.close.assert_called_once_with()
                self.assertEqual(app.create_fact.call_count, int(route == "existing-fact"))

    def test_company_visit_does_not_convert_a_clean_pre_save_refusal_to_success(self):
        workflow = (Path(__file__).resolve().parents[2] / ".github/workflows/check.yml").read_text()
        start = workflow.index("          writing=0")
        end = workflow.index('          if [ "$writing" -ne 0 ]; then exit 1; fi', start)
        visit = workflow[start:end]
        self.assertIn('case "$writing" in 0|42) ;; *) exit "$writing" ;; esac', visit)
        self.assertIn('if [ "$GITHUB_EVENT_NAME" = workflow_dispatch ]', visit)
        self.assertIn('test "$GITHUB_SHA" = "$EXPECTED_REVISION"', visit)
        self.assertEqual(visit.count('bash "$visit"'), 2)
        self.assertIn('"$tree" "$binary"', visit)
        self.assertNotIn('exit 0', visit)
        self.assertNotIn('continue-on-error', visit)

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
