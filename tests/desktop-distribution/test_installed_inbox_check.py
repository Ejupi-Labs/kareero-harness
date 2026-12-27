"""Synthetic controls for the installed browser-assessment result boundary."""

import copy
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import unittest
from types import SimpleNamespace

import installed_inbox_check as check


class InstalledInboxReceiptTests(unittest.TestCase):
    @unittest.skipUnless(sys.platform.startswith('linux'), 'Linux service budget')
    def test_only_the_extended_visits_get_their_own_longer_budget(self):
        # Exercise the actual argument check before any archive or account access.
        source = Path(__file__).with_name('run_installed_inbox.sh').read_text(encoding='utf-8')
        selection, start, _ = source.partition('archive=$(realpath "$1")')
        self.assertTrue(start)
        self.assertIn('--property=RuntimeMaxSec="$visit_limit"', source)
        self.assertEqual(source.count('RuntimeMaxSec='), 1)
        self.assertIn('--property=TimeoutStopSec=15s', source)
        for extra, seconds in [
            ([], '480s'), (['documents'], '480s'), (['attachments'], '480s'),
            (['first-fact-attachments'], '480s'), (['first-fact-attachment-handback'], '720s'),
            (['saved-search'], '960s'), (['saved-search-extra'], ''), (['saved-search', 'documents'], ''),
            (['first-fact-attachment-handback-extra'], ''), (['first-fact-attachment-handback', 'documents'], ''),
        ]:
            with self.subTest(arguments=extra):
                run = subprocess.run(
                    ['bash', '--noprofile', '--norc', '-c', selection + 'echo "$visit_limit"',
                     'visit', 'archive', 'package', 'revision', 'tree', *extra],
                    env={'PATH': '/usr/bin:/bin'}, capture_output=True, text=True, timeout=5,
                )
                self.assertEqual(run.returncode, 0 if seconds else 2)
                self.assertEqual(run.stdout.strip(), seconds)
                self.assertFalse(run.stderr)

    def setUp(self):
        self.pins = {name: 'a' * width for name, width in check.PIN_LENGTHS.items()}
        self.passed = check.new_receipt(self.pins)
        self.passed.update(outcome='PASS', reason='complete', observations=list(check.STEPS),
                           viewports=[{'width': 960, 'height': 700}] * 2, recordsSha256='b' * 64)

    def test_shutdown_panel_refusals_are_only_allowed_at_terminal_checkpoint(self):
        from test_installed_firefox_assets import expected_pins

        options = dict(firefox_assets=expected_pins())
        stop = check.FIREFOX_VISIT.index('original-records-unchanged') + 1
        self.assertTrue({
            'firefox-close-before-panel-permission-' + detail
            for detail in ('evidence', 'live', 'competing', 'identity', 'departure')
        } <= check.FIREFOX_CLOSE_ACTOR_REFUSALS)
        phased = {f'firefox-close-permission-{phase}-{detail}'
                  for phase in ('before-dismissal', 'after-dismissal', 'final')
                  for detail in ('window', 'notification', 'fragment', 'structural-mark', 'retained-offer')}
        notices = {f'firefox-close-permission-{phase}-notification-{scope}-{kind}'
                   for phase in ('before-dismissal', 'after-dismissal', 'final')
                   for scope in ('sole', 'additional')
                   for kind in ('active', 'permission', 'permission-choice-shown', 'permission-presented',
                                'permission-hidden-retired', 'permission-hidden-unbound', 'permission-ambiguous',
                                'retained', 'inactive-empty', 'ambiguous')}
        notices |= {'firefox-close-permission-before-dismissal-notification-additional-permission-' + detail
                    for detail in ('shared-markup', 'partial-presentation', 'geometry-unavailable',
                                   'geometry-outside', 'conflicting-evidence', 'mixed-evidence')}
        self.assertEqual({reason for reason in check.FIREFOX_CLOSE_ACTOR_REFUSALS if '-notification-' in reason}, notices)
        phased |= notices
        self.assertTrue(phased <= check.FIREFOX_CLOSE_ACTOR_REFUSALS)
        for reason in sorted(check.FIREFOX_CLOSE_ACTOR_REFUSALS):
            if not reason.startswith('firefox-close-before-panel-') and reason not in phased:
                continue
            with self.subTest(reason=reason):
                receipt = check.new_receipt(self.pins, **options)
                receipt.update(observations=list(check.FIREFOX_VISIT[:stop]), reason=reason,
                               permissionReturn='retained', viewports=[{'width': 960, 'height': 700}] * 4,
                               recordsSha256='b' * 64)
                self.assertEqual(check.checked_result(receipt, self.pins, 0, **options), receipt)
                receipt['observations'].pop()
                self.assertIsNone(check.checked_result(receipt, self.pins, 0, **options))

    def test_receipt_handoff_observation_and_failure_belong_only_before_inbox_review(self):
        from test_installed_firefox_assets import expected_pins

        options = dict(firefox_assets=expected_pins())
        steps = list(check.FIREFOX_VISIT)
        end = steps.index('firefox-receipt-confirmed') + 1
        self.assertEqual(steps[end:end + 2], ['firefox-receipt-dismissed', 'waiting-item-reviewed'])
        receipt = check.new_receipt(self.pins, **options)
        passed = dict(receipt, outcome='PASS', reason='complete',
                      observations=steps[:end] + steps[end + 1:],
                      viewports=[{'width': 960, 'height': 700}] * 4,
                      recordsSha256='b' * 64, permissionReturn='retained')
        self.assertIsNone(check.checked_result(passed, self.pins, 0, **options))
        stopped = dict(receipt, observations=steps[:end], recordsSha256=None,
                       permissionReturn='retained', viewports=[{'width': 960, 'height': 700}] * 2)
        permission_notices = sorted(
            f'firefox-handoff-permission-{phase}-notification-{scope}-{kind}'
            for phase in ('before-dismissal', 'after-dismissal', 'final')
            for scope in ('sole', 'additional')
            for kind in ('permission', 'permission-choice-shown', 'permission-presented',
                         'permission-hidden-retired', 'permission-hidden-unbound', 'permission-ambiguous')
        )
        for reason in ('firefox-handoff-window-focus', 'firefox-handoff-application-registration',
                       'firefox-handoff-panel-reappearance', *permission_notices):
            with self.subTest(reason=reason):
                current = dict(stopped, reason=reason)
                self.assertEqual(check.checked_result(current, self.pins, 0, **options), current)
                self.assertFalse(check.accepted(current))
                self.assertIsNone(check.checked_result(dict(current, reason=reason + '-private'), self.pins, 0, **options))
                self.assertIsNone(check.checked_result(dict(current, recordsSha256='b' * 64), self.pins, 0, **options))
                for wrong in (end - 1, end + 1, steps.index('original-records-unchanged') + 1):
                    self.assertIsNone(check.checked_result(dict(current, observations=steps[:wrong]), self.pins, 0, **options))
        self.assertIsNone(check.checked_result(dict(stopped, reason='firefox-close-before-window-focus'), self.pins, 0, **options))

    def test_quit_tab_transition_reasons_are_closed_at_the_terminal_checkpoint(self):
        from test_installed_firefox_assets import expected_pins

        options = dict(firefox_assets=expected_pins())
        stop = check.FIREFOX_VISIT.index('original-records-unchanged') + 1
        reasons = {'firefox-close-before-tab-row'} | {
            'firefox-close-after-tab-' + reason for reason in
            ('set', 'row', 'visibility', 'reduced-question', 'reduced-unselected', 'reduced-changed',
             'reduced-selected', 'reduced-visible-showing', 'reduced-visible', 'reduced-showing',
             'second-inventory', 'retirement-timeout')
        }
        receipt = check.new_receipt(self.pins, **options)
        receipt.update(permissionReturn='retained', viewports=[{'width': 960, 'height': 700}] * 4,
                       recordsSha256='b' * 64)
        for reason in reasons:
            with self.subTest(reason=reason):
                receipt.update(reason=reason, observations=list(check.FIREFOX_VISIT[:stop]))
                self.assertEqual(check.checked_result(receipt, self.pins, 0, **options), receipt)
                self.assertIsNone(check.checked_result({**receipt, 'observations': receipt['observations'][:-1]},
                                                      self.pins, 0, **options))
                self.assertIsNone(check.checked_result({**receipt, 'reason': reason + '-private-value'},
                                                      self.pins, 0, **options))

    def test_quit_choice_reasons_are_closed_and_only_valid_at_the_terminal_checkpoint(self):
        from test_installed_firefox_assets import expected_pins

        options = dict(firefox_assets=expected_pins())
        stop = check.FIREFOX_VISIT.index('original-records-unchanged') + 1
        details = ('missing', 'additional', 'names', 'order', 'ancestry', 'visibility',
                   'enabled', 'position', 'inventory', 'focus', 'focusable')
        allowed = {f'firefox-close-choice-{stage}-{detail}' for stage in ('first', 'second') for detail in details}
        self.assertEqual({reason for reason in check.FIREFOX_FAILURES if reason.startswith('firefox-close-choice-')}, allowed)
        receipt = check.new_receipt(self.pins, **options)
        receipt.update(permissionReturn='retained', recordsSha256='b' * 64)
        for reason in allowed | {'firefox-close-choices', 'firefox-close-choice-third-focus',
                                 'firefox-close-choice-second-raw-data'}:
            for size in (stop - 1, stop, stop + 1):
                with self.subTest(reason=reason, size=size):
                    steps = check.FIREFOX_VISIT[:size]
                    receipt.update(reason=reason, observations=list(steps), viewports=[{'width': 960, 'height': 700}] * 4)
                    self.assertEqual(check.checked_result(receipt, self.pins, 0, **options),
                                     receipt if size == stop and reason in allowed else None)

    def test_picker_focus_diagnoses_are_closed_at_the_firefox_opened_prefix(self):
        from test_installed_firefox_assets import expected_pins

        options = dict(firefox_assets=expected_pins())
        stop = check.FIREFOX_VISIT.index('firefox-opened') + 1
        reasons = {f'firefox-file-picker-focus-{phase}-{predicate}'
                   for phase in ('dialog', 'location', 'readback', 'dismissal')
                   for predicate in ('missing', 'competing', 'outside', 'hidden', 'initial', 'partial', 'chooser')}
        self.assertEqual(check.FIREFOX_PICKER_FOCUS_DIAGNOSES, reasons)
        receipt = check.new_receipt(self.pins, **options)
        receipt.update(viewports=[{'width': 960, 'height': 700}] * 2)
        for reason in reasons | {'firefox-file-picker-focus-dialog-secret'}:
            for size in (stop - 1, stop, stop + 1):
                receipt.update(reason=reason, observations=list(check.FIREFOX_VISIT[:size]))
                self.assertEqual(check.checked_result(receipt, self.pins, 0, **options),
                                 receipt if size == stop and reason in reasons else None)
        receipt.update(reason='firefox-file-picker-focus', observations=list(check.FIREFOX_VISIT[:stop]))
        self.assertEqual(check.checked_result(receipt, self.pins, 0, **options), receipt)
        receipt.update(reason=next(iter(reasons)), outcome='PASS', observations=list(check.FIREFOX_VISIT))
        self.assertIsNone(check.checked_result(receipt, self.pins, 0, **options))
        desktop = check.new_receipt(self.pins)
        desktop.update(reason=next(iter(reasons)), observations=list(check.STEPS[:stop]))
        self.assertIsNone(check.checked_result(desktop, self.pins, 0))

    def test_incomplete_picker_reasons_are_only_allowed_before_addon_confirmation(self):
        from test_installed_firefox_assets import expected_pins

        options = dict(firefox_assets=expected_pins())
        stop = check.FIREFOX_VISIT.index('firefox-opened') + 1
        self.assertEqual(len(check.FIREFOX_PICKER_INCOMPLETE), 4)
        for reason in check.FIREFOX_PICKER_INCOMPLETE:
            receipt = check.new_receipt(self.pins, **options)
            receipt.update(reason=reason, viewports=[{'width': 960, 'height': 700}] * 2)
            for size in (stop - 1, stop, stop + 1):
                receipt['observations'] = list(check.FIREFOX_VISIT[:size])
                self.assertEqual(check.checked_result(receipt, self.pins, 0, **options),
                                 receipt if size == stop else None)

    def test_paired_wording_diagnostic_is_closed_and_only_describes_a_pregrant_refusal(self):
        from test_installed_firefox_assets import expected_pins

        options = dict(firefox_assets=expected_pins())
        stop = check.FIREFOX_VISIT.index('firefox-listing-reviewed') + 1
        prefix = ('firefox-permission-offer-paired-diagnostic:'
                  'complete-unmarked:retained:inside:eligible:withheld:eligible:0111112')
        blocker = 'attribution.unassigned.panel-child.static.visible.__u'
        reason = f'{prefix}:{blocker}:wording-conflict:none'
        result = check.new_receipt(self.pins, **options)
        result.update(observations=list(check.FIREFOX_VISIT[:stop]), reason=reason,
                      viewports=[{'width': 960, 'height': 700}] * 2)

        def checked(**changes):
            return check.checked_result({**result, **changes}, self.pins, 0, **options)

        self.assertEqual(checked(), result)
        self.assertFalse(check.accepted(checked()))
        self.assertTrue(check.paired_diagnostic_reason(reason.replace('0111112', '1000112')))
        self.assertTrue(check.paired_diagnostic_reason(f'{prefix}:wording-conflict:none'))
        for changed in (
                reason + ':second-finding', reason.replace(blocker, blocker + '.extra'),
                reason.replace('attribution', 'synthetic-value'), reason.replace('unassigned', 'unknown-owner'),
                reason.replace('panel-child', 'child-7'), reason.replace('static', 'synthetic-role'),
                reason.replace('visible', 'showing'), reason.replace('__u', '__X'),
                reason.replace('__u', '___'), reason.replace('__u', 'secret'),
                reason.replace('unassigned.panel-child', 'caption.panel-child'),
                reason.replace(blocker, 'order.caption.descendant.static.visible.__u'),
                reason.replace(blocker, 'value.caption.descendant.static.visible.__u'),
                reason.replace(blocker, 'value.caption.anchor.static.visible.c__'),
                reason.replace(blocker, 'attribution.caption.descendant.static.visible.as_'),
                reason.replace(blocker, 'attribution.unassigned.outside-panel.static.visible.__u'),
                reason.replace('inside', 'outside'), reason.replace('retained', 'changed'),
                reason.replace('0111112', '0111102'), reason.replace('0111112', '0011112'),
                reason.replace('wording-conflict', 'label-geometry')):
            with self.subTest(reason=changed):
                self.assertIsNone(checked(reason=changed))
        for end in (stop - 1, stop + 1):
            self.assertIsNone(checked(observations=list(check.FIREFOX_VISIT[:end])))
        self.assertIsNone(checked(outcome='PASS'))
        self.assertIsNone(checked(permissionReturn='retained'))

    def test_paired_menu_refusals_are_fixed_and_stay_at_the_preinput_stages(self):
        from test_installed_firefox_assets import expected_pins

        options = dict(firefox_assets=expected_pins())
        stop = check.FIREFOX_VISIT.index('firefox-listing-reviewed') + 1
        receipt = check.new_receipt(self.pins, **options)
        receipt['viewports'] = [{'width': 960, 'height': 700}] * 2
        prefix = 'firefox-permission-offer-paired-menu-'

        def result(reason, end):
            return dict(receipt, reason=prefix + reason, observations=list(check.FIREFOX_VISIT[:end]))

        for reason in ('attributes', 'tag', 'class', 'ownership', 'role', 'name', 'placement', 'duplicate', 'changed',
                       'visible', 'showing', 'state', 'description', 'interface', 'children', 'text', 'action'):
            with self.subTest(reason=reason):
                for end in (stop, stop + 1):
                    refusal = result(reason, end)
                    checked = check.checked_result(refusal, self.pins, 0, **options)
                    self.assertEqual(checked, refusal)
                    self.assertFalse(check.accepted(checked))
                for end in (stop - 1, stop + 2):
                    self.assertIsNone(check.checked_result(result(reason, end), self.pins, 0, **options))
        invalid = result('description:synthetic native value', stop)
        self.assertIsNone(check.checked_result(invalid, self.pins, 0, **options))
        self.assertIsNone(check.checked_result(dict(result('action', stop), outcome='PASS'),
                                               self.pins, 0, **options))
        unrelated = dict(check.new_receipt(self.pins), reason=prefix + 'action')
        self.assertIsNone(check.checked_result(unrelated, self.pins, 0))

    def test_paired_menu_action_diagnostics_are_closed_to_the_reviewed_pregrant_receipt(self):
        from test_installed_firefox_assets import expected_pins

        options = dict(firefox_assets=expected_pins())
        stop = check.FIREFOX_VISIT.index('firefox-listing-reviewed') + 1
        prefix = 'firefox-permission-offer-paired-menu-action-'
        receipt = check.new_receipt(self.pins, **options)
        receipt.update(observations=list(check.FIREFOX_VISIT[:stop]),
                       viewports=[{'width': 960, 'height': 700}] * 2)

        def checked(reason, **changes):
            return check.checked_result(dict(receipt, reason=prefix + reason, **changes), self.pins, 0, **options)

        for fault in ('interface-read', 'count-read', 'count-malformed', 'count-changed', 'inherited',
                      'other', 'multiple', 'single-metadata'):
            for placement in ('placed', 'unproved'):
                reason = f'{fault}-{placement}'
                with self.subTest(reason=reason):
                    refusal = checked(reason)
                    self.assertEqual(refusal, dict(receipt, reason=prefix + reason))
                    self.assertFalse(check.accepted(refusal))
                    for phase in (stop - 1, stop + 1):
                        self.assertIsNone(checked(reason, observations=list(check.FIREFOX_VISIT[:phase])))
                    self.assertIsNone(checked(reason, observations=list(check.FIREFOX_VISIT[:stop + 2]),
                                              permissionReturn='retained'))
                    self.assertIsNone(checked(reason, permissionReturn='retained'))
                    self.assertIsNone(checked(reason, outcome='PASS'))
        for extra in ('clickAncestor-placed', 'other-1', 'count-0-placed', 'other-placed:private',
                      'multiple-/synthetic/address', 'single-metadata-placed-unproved'):
            self.assertIsNone(checked(extra))
        unrelated = dict(check.new_receipt(self.pins), reason=prefix + 'inherited-placed')
        self.assertIsNone(check.checked_result(unrelated, self.pins, 0))

    def test_document_visit_can_import_the_record_reader_from_its_own_staged_files(self):
        driver = Path(__file__).parent
        runner = (driver / "run_installed_inbox.sh").read_text()
        common = re.search(r'for source in (.*?)"\$\{extra_sources\[@\]\}"', runner, re.S)
        documents = re.search(r'extra_sources=\(([^)]+)\)', runner)
        self.assertIsNotNone(common)
        self.assertIsNotNone(documents)
        with tempfile.TemporaryDirectory() as stage:
            for leaf in (common[1] + " " + documents[1]).split():
                self.assertRegex(leaf, r"^[a-z_]+\.py$")
                shutil.copyfile(driver / leaf, Path(stage) / leaf)
            # Keep the repository, user site and the parent test process off the import path.
            probe = "import sys\nsys.path.insert(0, sys.argv[1])\nimport installed_capture_records"
            result = subprocess.run([sys.executable, "-ISB", "-c", probe, stage],
                                    cwd=stage, capture_output=True, text=True, timeout=10)
            self.assertEqual(result.returncode, 0, result.stderr)

    def test_staged_readers_keep_reviewed_folder_imports_inside_the_browser_route(self):
        driver = Path(__file__).parent
        browser_runner = (driver / "run_installed_inbox.sh").read_text(encoding="utf-8")
        manual_runner = (driver / "run_installed_packet.sh").read_text(encoding="utf-8")
        common = re.search(r'for source in (.*?)"\$\{extra_sources\[@\]\}"', browser_runner, re.S)
        documents = re.search(r'extra_sources=\(([^)]+)\)', browser_runner)
        manual = re.search(r'for source in ([^;\n]+); do', manual_runner)
        self.assertIsNotNone(common)
        self.assertIsNotNone(documents)
        self.assertIsNotNone(manual)
        probe = """
from pathlib import Path
import sys
from types import ModuleType, SimpleNamespace

stage = Path(sys.argv[1])
route = sys.argv[2]
sys.path.insert(0, str(stage))
gi = ModuleType("gi")
gi.repository = ModuleType("gi.repository")
gi.repository.GLib = SimpleNamespace(Error=type("SyntheticGLibError", (Exception,), {}))
sys.modules.update({"gi": gi, "gi.repository": gi.repository, "pyatspi": ModuleType("pyatspi")})
import installed_form_reader as reader

assert Path(reader.__file__).parent == stage
assert "installed_capture_window" not in sys.modules
sys.argv = ["installed_form_reader.py", "42", "42"]
if route == "browser":
    class FolderRequest:
        def read(self, limit):
            assert limit == reader.MAX_REPLY + 1
            capture = sys.modules["installed_capture_window"]
            assert Path(capture.__file__).parent == stage
            assert callable(capture.reviewed_folder_receipt_projection)
            assert Path(sys.modules["installed_desktop_window"].__file__).parent == stage
            raise ValueError("reviewed-word-folder-field")

    sys.stdin = SimpleNamespace(buffer=FolderRequest())
    sys.argv.extend(["reviewed-folder", "0", "0", "850", "690"])
else:
    def refuse_owner(pid, generation):
        assert (pid, generation) == (42, "42")
        assert "installed_capture_window" not in sys.modules
        raise ValueError("reader-owner")

    reader.original_process = refuse_owner
    assert reader.main() == 1
    sys.argv.append("--manual-history")
raise SystemExit(reader.main())
"""
        for route, leaves, expected in (
                ("browser", (common[1] + " " + documents[1]).split(), "reviewed-word-folder-field"),
                ("manual", manual[1].split(), "reader-fault:owner")):
            with self.subTest(route=route), tempfile.TemporaryDirectory() as stage:
                for leaf in leaves:
                    self.assertRegex(leaf, r"^[a-z_]+\.py$")
                    shutil.copyfile(driver / leaf, Path(stage) / leaf)
                result = subprocess.run([sys.executable, "-ISB", "-c", probe, stage, route],
                                        cwd=stage, capture_output=True, text=True, timeout=10)
                self.assertEqual((result.returncode, result.stdout), (1, expected), result.stderr)
                self.assertEqual(result.stderr, "")

    def test_require_the_installed_receiver_and_desktop_and_both_complete_visits(self):
        self.assertIn('receiverSha256', self.pins)
        self.assertEqual(check.checked_result(self.passed, self.pins, 0), self.passed)
        self.assertTrue(check.accepted(self.passed))
        for key in self.pins:
            with self.subTest(pin=key):
                changed = copy.deepcopy(self.passed)
                changed['package'][key] = 'f' * len(self.pins[key])
                self.assertIsNone(check.checked_result(changed, self.pins, 0))
        for position, step in enumerate(check.STEPS):
            with self.subTest(missing=step):
                changed = copy.deepcopy(self.passed)
                del changed['observations'][position]
                self.assertIsNone(check.checked_result(changed, self.pins, 0))
        for status in (1, -1, False):
            self.assertIsNone(check.checked_result(self.passed, self.pins, status))


    def test_first_fact_attachment_mode_requires_the_same_three_distinct_windows_and_order(self):
        options = dict(first_fact_attachments=True)
        route = check.new_receipt(self.pins, **options)
        _, steps, _ = check.contract(False, False, **options)
        route.update(outcome='PASS', reason='complete', observations=list(steps),
                     viewports=[{'width': 960, 'height': 700}] * 3, recordsSha256='b' * 64)
        self.assertEqual(route['schema'], 'installed-browser-first-fact-attachments-v1')
        self.assertLess(steps.index('agent-listing-selected'), steps.index('packet-opened'))
        self.assertLess(steps.index('application-returned-unchecked'), steps.index('fact-explicitly-included'))
        start = steps.index('direct-original-packet-reopened')
        self.assertEqual(steps[start:start + 7], ('direct-original-packet-reopened', 'word-export-confirmed',
            'direct-packet-returned', 'agent-listing-retained', 'original-assessment-reopened',
            'original-packet-reopened', 'packet-returned-to-agent'))
        self.assertEqual(check.checked_result(route, self.pins, 0, **options), route)
        self.assertIsNone(check.checked_result(route, self.pins, 0, attachments=True))
        self.assertIsNone(check.checked_result({**route, 'schema': check.ATTACHMENT_SCHEMA}, self.pins, 0, **options))
        for index in range(len(steps)):
            broken = copy.deepcopy(route)
            del broken['observations'][index]
            self.assertIsNone(check.checked_result(broken, self.pins, 0, **options))

    def test_handback_mode_requires_original_pair_twice_and_distinct_close_evidence(self):
        options = dict(first_fact_attachment_handback=True)
        route = check.new_receipt(self.pins, **options)
        _, steps, failures = check.contract(False, False, **options)
        self.assertEqual(route['schema'], 'installed-browser-first-fact-attachment-handback-v1')
        at = steps.index('attachment-no-account') + 1
        self.assertEqual(steps[:at], check.FIRST_FACT_ATTACHMENT_STEPS[:at])
        self.assertEqual(steps[at:], ('attachment-handback-focus', 'attachment-handback-version',
            'attachment-handback-pair-matched', 'attachment-handback-returned', 'third-window-closed',
            'original-selection-and-files-verified', 'scope-retired'))
        route.update(outcome='PASS', reason='complete', observations=list(steps),
                     viewports=[{'width': 960, 'height': 700}] * 3, recordsSha256='b' * 64)
        self.assertEqual(check.checked_result(route, self.pins, 0, **options), route)
        self.assertIsNone(check.checked_result(route, self.pins, 0, first_fact_attachments=True))
        for index in range(at, at + 4):
            for broken in (list(steps[:index] + steps[index+1:]),
                           list(steps[:index] + steps[index:index+1] + steps[index:])):
                self.assertIsNone(check.checked_result({**route, 'observations': broken}, self.pins, 0, **options))
        crossed = list(steps)
        crossed[at:at+2] = reversed(crossed[at:at+2])
        self.assertIsNone(check.checked_result({**route, 'observations': crossed}, self.pins, 0, **options))
        for reason in ('window-close-timeout', 'window-close-exit', 'window-close-group',
                       'window-close-descendants', 'window-close-image'):
            self.assertIn(reason, failures)
            self.assertNotIn(reason, check.contract(False, False, first_fact_attachments=True)[2])
            failed = {**route, 'outcome': 'FAIL', 'reason': reason, 'observations': list(steps[:at+4])}
            self.assertEqual(check.checked_result(failed, self.pins, 0, **options), failed)
            self.assertFalse(check.accepted(failed))
            self.assertIsNone(check.checked_result({**failed, 'observations': list(steps[:at+5])}, self.pins, 0, **options))

    def test_only_explicit_saved_search_visits_the_fourth_window(self):
        workflow = (Path(__file__).resolve().parent.parent.parent /
                    '.github/workflows/linux-desktop.yml').read_text(encoding='utf-8')
        self.assertIn('workflow_dispatch:\n    inputs:\n      saved_search:', workflow)
        settings = workflow.split('      saved_search:', 1)[1].split('permissions:', 1)[0]
        self.assertIn('type: boolean', settings)
        self.assertIn('default: false', settings)
        self.assertIn("github.event_name == 'workflow_dispatch' && inputs.saved_search == true", workflow)
        self.assertEqual(workflow.count('run_installed_inbox.sh'), 3)
        standard, firefox = workflow.split('elif [ "$INSTALLED_VISIT" = firefox ]', 1)
        self.assertEqual(standard.count('run_installed_inbox.sh'), 2)
        self.assertEqual(firefox.count('run_installed_inbox.sh'), 1)
        self.assertIn('inputs.saved_search != true', workflow)
        section = workflow.split('case "$entered" in 0|42) ;; *) exit "$entered" ;; esac', 1)[1]
        decision, launch, suffix = section.partition('bash tests/desktop-distribution/run_installed_inbox.sh')
        self.assertTrue(launch)
        self.assertTrue(suffix.strip().splitlines()[0].endswith('"$tree" "$route"'))
        for value, expected in [('true', 'saved-search'), ('false', 'first-fact-attachment-handback'),
                                ('', 'first-fact-attachment-handback'), ('anything', 'first-fact-attachment-handback')]:
            run = subprocess.run(
                ['bash', '--noprofile', '--norc', '-c', decision + 'echo "$route"'],
                env={'SAVED_SEARCH': value, 'PATH': '/usr/bin:/bin'}, capture_output=True, text=True, timeout=5,
            )
            self.assertEqual((run.returncode, run.stdout.strip(), run.stderr), (0, expected, ''))

    @unittest.skipUnless(sys.platform.startswith('linux'), 'Linux package visits')
    def test_export_visits_both_manual_homes_and_stops_before_reusing_an_uncertain_account(self):
        workflow = (Path(__file__).resolve().parents[2] / '.github/workflows/linux-desktop.yml').read_text(encoding='utf-8')
        guard = 'if [ "$SAVED_SEARCH" = true ] && [ "$SAVED_SEARCH_WORD_EXPORT" = true ]; then'
        standard = 'if [ "$INSTALLED_VISIT" = standard ]; then'
        self.assertEqual((workflow.count(guard), workflow.count(standard)), (1, 1))
        refusal, body = workflow.split(guard, 1)[1].split(standard, 1)
        commands = guard + refusal + body.split('elif [ "$INSTALLED_VISIT" = firefox ]', 1)[0]
        # Run the actual sequence without touching a package or a login.
        runner = r'''
set -eu
output='saved folder'
tree=verified-tree
EXPECTED_REVISION=original
bash() {
    test "$2" = 'same archive' && test "$3" = 'saved folder/package.json' &&
        test "$4" = "$EXPECTED_REVISION" && test "$5" = "$tree" || exit 98
    case "$1" in
      tests/desktop-distribution/run_installed_packet.sh)
        if [ "$#" = 5 ]; then echo existing; return "$PRIOR"; fi
        if [ "$#" = 6 ] && [ "$6" = first-fact ]; then echo first; return "$FIRST"; fi ;;
      tests/desktop-distribution/run_installed_inbox.sh)
        if [ "$#" = 5 ]; then echo original-inbox; return 0; fi
        if [ "$#" = 6 ]; then echo "$6"; return "$BROWSER"; fi ;;
    esac
    exit 99
}
'''
        full = ['original-inbox', 'existing', 'first', 'saved-search-word-export']
        for passive, export, prior, first, browser, expected, code in [
            (False, False, 97, 0, 0, ['original-inbox', 'first', 'first-fact-attachment-handback'], 0),
            (True, False, 97, 0, 0, ['original-inbox', 'first', 'saved-search'], 0),
            (True, True, 0, 0, 0, [], 2),
            (False, True, 0, 0, 0, full, 0),
            (False, True, 42, 0, 0, full, 42),
            (False, True, 0, 42, 0, full, 42),
            (False, True, 42, 42, 0, full, 42),
            (False, True, 42, 0, 7, full, 7),
            (False, True, 97, 0, 0, ['original-inbox', 'existing'], 97),
            (False, True, 1, 0, 0, ['original-inbox', 'existing'], 1),
            (False, True, 42, 97, 0, ['original-inbox', 'existing', 'first'], 97),
        ]:
            with self.subTest(passive=passive, export=export, prior=prior, first=first, browser=browser):
                result = subprocess.run(
                    ['bash', '--noprofile', '--norc', '-c', runner + commands, 'visit', 'same archive'],
                    env={'PATH': '/usr/bin:/bin', 'SAVED_SEARCH': str(passive).lower(),
                         'SAVED_SEARCH_WORD_EXPORT': str(export).lower(), 'PRIOR': str(prior),
                         'FIRST': str(first), 'BROWSER': str(browser)},
                    capture_output=True, text=True, timeout=5,
                )
                self.assertEqual((result.returncode, result.stdout.splitlines(), result.stderr),
                                 (code, expected, ''))

    def test_only_the_deliberate_word_export_runs_the_additional_save(self):
        workflow = (Path(__file__).resolve().parents[2] / '.github/workflows/linux-desktop.yml').read_text(encoding='utf-8')
        settings = workflow.split('      saved_search_word_export:', 1)[1].split('permissions:', 1)[0]
        self.assertIn('type: boolean', settings)
        self.assertIn('default: false', settings)
        self.assertIn("github.event_name == 'workflow_dispatch' && inputs.saved_search_word_export == true", workflow)
        decision = workflow.split('case "$entered" in 0|42) ;; *) exit "$entered" ;; esac', 1)[1].split(
            'bash tests/desktop-distribution/run_installed_inbox.sh', 1)[0]
        for passive, export, expected in [('false', 'true', 'saved-search-word-export'),
                                          ('true', 'false', 'saved-search'),
                                          ('false', 'false', 'first-fact-attachment-handback')]:
            run = subprocess.run(['bash', '--noprofile', '--norc', '-c', decision + 'echo "$route"'],
                env={'SAVED_SEARCH': passive, 'SAVED_SEARCH_WORD_EXPORT': export, 'PATH': '/usr/bin:/bin'},
                capture_output=True, text=True, timeout=5)
            self.assertEqual((run.returncode, run.stdout.strip(), run.stderr), (0, expected, ''))

    def test_only_the_reviewed_save_receipt_proves_the_second_copy_and_the_same_return(self):
        options = dict(saved_search_word_export=True)
        route = check.new_receipt(self.pins, **options)
        schema, steps, failures = check.contract(False, False, **options)
        _, passive, earlier_failures = check.contract(False, False, saved_search=True)
        self.assertEqual(schema, 'installed-browser-saved-search-word-export-v1')
        self.assertEqual(route['schema'], schema)
        at = passive.index('saved-search-word-pair-matched') + 1
        self.assertEqual(steps, (*passive[:at], 'reviewed-word-save-activated', 'reviewed-word-folder-confirmed',
                                 *passive[at:-1], 'reviewed-word-files-verified', 'scope-retired'))
        before_write = {'reviewed-word-origin', 'reviewed-word-digest-focus', 'reviewed-word-save-focus',
                        'reviewed-word-window', 'reviewed-word-tab', 'reviewed-word-save'}
        boundaries = {f'reviewed-word-{stage}-{detail}'
                      for stage in ('pre-tab', 'pre-return')
                      for detail in ('client', 'foreground', 'keyboard', 'inventory',
                                     'reader-local-parent', 'reader-unclassified', 'disagreement', 'cleanup',
                                     *('reader-' + detail for detail in ('process-generation', 'process-account',
                                       'handle-process', 'handle-generation', 'handle-bus', 'handle-path',
                                       'handle-repeated', 'role-missing', 'reverse-position', 'handle-serialized')))}
        self.assertTrue(boundaries <= failures - earlier_failures)
        self.assertIn('reviewed-word-folder', failures - earlier_failures)
        viewport = {'width': 960, 'height': 700}
        route.update(outcome='PASS', reason='complete', observations=list(steps),
                     viewports=[viewport] * 4, recordsSha256='b' * 64)
        self.assertEqual(check.checked_result(route, self.pins, 0, **options), route)
        self.assertIsNone(check.checked_result(route, self.pins, 0, saved_search=True))
        self.assertIsNone(check.checked_result({**route, 'observations': list(passive)}, self.pins, 0, **options))
        self.assertIsNone(check.checked_result({**route, 'folder': 'private'}, self.pins, 0, **options))
        self.assertIsNone(check.checked_result({**route, 'viewports': [viewport] * 3}, self.pins, 0, **options))
        with self.assertRaises(check.CheckFailure):
            check.contract(False, False, saved_search=True, **options)
        for index in (at, at + 1, len(steps) - 2):
            for bad in (steps[:index] + steps[index+1:], steps[:index+1] + steps[index:]):
                self.assertIsNone(check.checked_result({**route, 'observations': list(bad)}, self.pins, 0, **options))
        for reason in sorted(before_write | boundaries | {'reviewed-word-folder'}):
            offset = at + 1 if reason == 'reviewed-word-folder' else at
            for position in (offset - 1, offset, offset + 1):
                stopped = {**route, 'reason': reason, 'observations': list(steps[:position]), 'outcome': 'FAIL'}
                result = check.checked_result(stopped, self.pins, 0, **options)
                self.assertEqual(result, stopped if position == offset else None)
                self.assertFalse(check.accepted(result))

    def test_reviewed_folder_failure_categories_are_closed_and_only_follow_the_save(self):
        options = dict(saved_search_word_export=True)
        base = check.new_receipt(self.pins, **options)
        _, steps, _ = check.contract(False, False, **options)
        after_save = steps.index('reviewed-word-save-activated') + 1
        viewport = {'width': 960, 'height': 700}
        for category in ('status', 'binding', 'field', 'literal-text', 'unexpected'):
            reason = 'reviewed-word-folder-' + category
            for offset in (after_save - 1, after_save, after_save + 1):
                receipt = {**base, 'outcome': 'FAIL', 'reason': reason,
                           'recordsSha256': 'b' * 64,
                           'observations': list(steps[:offset]), 'viewports': [viewport] * 4}
                with self.subTest(category=category, offset=offset):
                    decoded = check.checked_result(receipt, self.pins, 0, **options)
                    self.assertEqual(decoded, receipt if category != 'unexpected' and offset == after_save else None)
                    self.assertIsNone(check.checked_result(receipt, self.pins, 0, saved_search=True))
                    self.assertFalse(check.accepted(decoded))

    def test_saved_search_requires_the_same_three_visits_followed_by_the_other_and_original_results(self):
        options = dict(saved_search=True)
        route = check.new_receipt(self.pins, **options)
        _, steps, failures = check.contract(False, False, **options)
        self.assertEqual(route['schema'], 'installed-browser-saved-search-return-v2')
        original = check.FIRST_FACT_HANDBACK_STEPS[:-1]
        at = original.index('second-capture-linked') + 1
        addition = ('linked-prepare-focused', 'linked-original-editor-opened', 'linked-listing-returned')
        prefix = (*original[:at], *addition, *original[at:])
        self.assertEqual(steps[:len(prefix)], prefix)
        self.assertEqual(steps[len(prefix):], (
            'fourth-window', 'saved-search-goal-reopened', 'saved-search-query-completed',
            'saved-search-other-result-matched', 'saved-search-other-returned',
            'saved-search-original-result-matched', 'saved-search-original-packet-reopened',
            'saved-search-word-pair-matched', 'saved-search-version-returned',
            'saved-search-listing-returned', 'saved-search-results-returned', 'saved-search-goal-returned',
            'saved-search-agent-selection-preserved', 'fourth-window-closed',
            'saved-search-records-and-files-verified', 'scope-retired'))
        viewport = {'width': 960, 'height': 700}
        route.update(outcome='PASS', reason='complete', observations=list(steps),
                     viewports=[viewport] * 4, recordsSha256='b' * 64)
        self.assertEqual(check.checked_result(route, self.pins, 0, **options), route)
        self.assertIsNone(check.checked_result(route, self.pins, 0, first_fact_attachment_handback=True))
        for views in ([viewport] * 3, [viewport] * 5, [viewport] * 3 + [{'width': 959, 'height': 700}]):
            self.assertIsNone(check.checked_result({**route, 'viewports': views}, self.pins, 0, **options))
        self.assertIsNone(check.checked_result({**route, 'schema': 'installed-browser-saved-search-return-v1'}, self.pins, 0, **options))
        for index in range(at, at + len(addition)):
            for broken in (steps[:index] + steps[index+1:], steps[:index+1] + steps[index:],
                           steps[:index] + ('manual-navigation',) + steps[index+1:]):
                self.assertIsNone(check.checked_result({**route, 'observations': list(broken)}, self.pins, 0, **options))
        crossed = list(steps)
        crossed[at:at+2] = reversed(crossed[at:at+2])
        self.assertIsNone(check.checked_result({**route, 'observations': crossed}, self.pins, 0, **options))
        for index in range(len(prefix), len(steps)):
            for broken in (steps[:index] + steps[index+1:], steps[:index+1] + steps[index:]):
                self.assertIsNone(check.checked_result({**route, 'observations': list(broken)}, self.pins, 0, **options))
        crossed = list(steps)
        a, b = crossed.index('saved-search-other-result-matched'), crossed.index('saved-search-original-result-matched')
        crossed[a], crossed[b] = crossed[b], crossed[a]
        self.assertIsNone(check.checked_result({**route, 'observations': crossed}, self.pins, 0, **options))

        def stopped(stage, reason):
            partial = list(steps[:steps.index(stage) + 1])
            item = {**route, 'outcome': 'FAIL', 'reason': reason, 'observations': partial,
                    'viewports': [viewport] * sum(stage in partial for stage in ('first-window', 'second-window', 'third-window', 'fourth-window'))}
            if 'first-records-verified' not in partial:
                item['recordsSha256'] = None
            self.assertFalse(check.accepted(item))
            return check.checked_result(item, self.pins, 0, **options)

        for reason in ('saved-search-query', 'saved-search-result', 'saved-search-source', 'saved-search-packet',
                       'saved-search-files', 'saved-search-return', 'saved-search-focus', 'saved-search-selection'):
            self.assertIn(reason, failures)
            self.assertNotIn(reason, check.contract(False, False, first_fact_attachment_handback=True)[2])
            self.assertIsNone(stopped('original-selection-and-files-verified', reason))
            self.assertIsNone(stopped('saved-search-records-and-files-verified', reason))
        for reason, stage in (('linked-prepare-focus', 'second-capture-linked'),
                              ('linked-original-editor', 'linked-prepare-focused'),
                              ('linked-listing-return', 'linked-original-editor-opened')):
            self.assertIn(reason, failures)
            self.assertNotIn(reason, check.contract(False, False, first_fact_attachment_handback=True)[2])
            self.assertIsNotNone(stopped(stage, reason))
            self.assertIsNone(stopped('linked-listing-returned', reason))
        self.assertIsNotNone(stopped('saved-search-goal-reopened', 'saved-search-query'))
        self.assertIsNotNone(stopped('saved-search-word-pair-matched', 'saved-search-focus'))
        for reason in check.CLOSE_FAILURES:
            self.assertIsNotNone(stopped('saved-search-agent-selection-preserved', reason))
            self.assertIsNone(stopped('saved-search-goal-returned', reason))
            self.assertIsNone(stopped('fourth-window-closed', reason))

    def test_first_fact_reader_failures_require_the_exact_unconfirmed_draft_prefix(self):
        from installed_form_reader import FIRST_FACT_READER_FAILURES
        options = dict(first_fact_attachments=True)
        route = check.new_receipt(self.pins, **options)
        _, steps, _ = check.contract(False, False, **options)
        at = steps.index('fact-draft-entered') + 1
        for reason in sorted(FIRST_FACT_READER_FAILURES):
            with self.subTest(reason=reason):
                valid = {**route, 'reason': reason, 'observations': list(steps[:at]),
                         'viewports': [{'width': 960, 'height': 700}]}
                result = check.checked_result(valid, self.pins, 0, **options)
                self.assertEqual(result, valid)
                self.assertFalse(check.accepted(result))
                for end in (at - 1, at + 1, steps.index('assessment-saved') + 1):
                    wrong = {**valid, 'observations': list(steps[:end])}
                    self.assertIsNone(check.checked_result(wrong, self.pins, 0, **options))
                self.assertIsNone(check.checked_result({**valid, 'recordsSha256': 'b' * 64}, self.pins, 0, **options))
                self.assertIsNone(check.checked_result(valid, self.pins, 97, **options))
                for mode in ({}, {'documents': True}, {'attachments': True}):
                    older = check.new_receipt(self.pins, **mode)
                    _, old_steps, _ = check.contract(mode.get('documents', False), mode.get('attachments', False))
                    older.update(reason=reason, observations=list(old_steps[:old_steps.index('first-window') + 1]),
                                 viewports=valid['viewports'])
                    self.assertIsNone(check.checked_result(older, self.pins, 0, **mode))
                retirement = {**valid, 'reason': 'capture-packet-form-reader-retirement'}
                self.assertFalse(check.accepted(check.checked_result(retirement, self.pins, 0, **options)))

    def test_document_visit_is_distinct_from_an_assessment_and_needs_both_word_files(self):
        route = check.new_receipt(self.pins, documents=True)
        route.update(outcome='PASS', reason='complete', observations=list(check.DOCUMENT_STEPS),
                     viewports=[{'width': 960, 'height': 700}] * 2, recordsSha256='b' * 64)
        self.assertNotEqual(route['schema'], self.passed['schema'])
        self.assertIsNone(check.checked_result(self.passed, self.pins, 0, documents=True))
        self.assertIsNone(check.checked_result(route, self.pins, 0))
        self.assertTrue(check.accepted(check.checked_result(route, self.pins, 0, documents=True)))
        self.assertIsNone(check.checked_result(route, self.pins, 97, documents=True))
        for required in ('fact-confirmed', 'first-capture-linked', 'second-capture-linked',
                         'assessment-saved', 'packet-reviewed', 'packet-saved', 'first-window-closed',
                         'first-records-verified', 'agent-listing-selected', 'original-assessment-reopened',
                         'original-packet-reopened', 'word-export-confirmed', 'packet-returned-to-agent',
                         'original-records-and-word-pair-verified', 'scope-retired'):
            self.assertEqual(route['observations'].count(required), 1)
        for index in range(len(route['observations'])):
            changed = copy.deepcopy(route)
            del changed['observations'][index]
            self.assertIsNone(check.checked_result(changed, self.pins, 0, documents=True))

    def test_attachment_comparison_requires_three_verified_visits_on_the_same_package(self):
        route = check.new_receipt(self.pins, attachments=True)
        route.update(outcome='PASS', reason='complete', observations=list(check.ATTACHMENT_STEPS),
                     viewports=[{'width': 960, 'height': 700}] * 3, recordsSha256='b' * 64)
        self.assertEqual(route['observations'][:len(check.DOCUMENT_STEPS) - 1], list(check.DOCUMENT_STEPS[:-1]))
        self.assertEqual(route['observations'][-4:], ['attachment-no-account', 'third-window-closed',
                                                     'original-selection-and-files-verified', 'scope-retired'])
        self.assertTrue(check.accepted(check.checked_result(route, self.pins, 0, attachments=True)))
        self.assertIsNone(check.checked_result(route, self.pins, 0, documents=True))
        self.assertIsNone(check.checked_result(route, self.pins, 0))
        self.assertIsNone(check.checked_result(route, self.pins, 1, attachments=True))
        for index in range(len(route['observations'])):
            changed = copy.deepcopy(route)
            del changed['observations'][index]
            self.assertIsNone(check.checked_result(changed, self.pins, 0, attachments=True))
        for key, value in (('viewports', route['viewports'][:2]), ('schema', check.DOCUMENT_SCHEMA),
                           ('savedFiles', 'other'), ('observations', list(check.DOCUMENT_STEPS))):
            self.assertIsNone(check.checked_result({**route, key: value}, self.pins, 0, attachments=True))
        route.update(outcome='FAIL', reason='attachment-file-digest')
        del route['observations'][route['observations'].index('attachment-word-pair-matched'):]
        self.assertEqual(check.checked_result(route, self.pins, 0, attachments=True), route)
        route['reason'] = 'attachment-file-digest with private metadata'
        self.assertIsNone(check.checked_result(route, self.pins, 0, attachments=True))

    def test_an_unexpected_answer_role_or_label_stops_before_writing_either_application(self):
        for attachments in (False, True):
            mode = dict(documents=not attachments, attachments=attachments)
            _, steps, _ = check.contract(**mode)
            for detail in ("role", "relation", "duplicate", "state", "focus"):
                halted = check.new_receipt(self.pins, **mode)
                halted.update(reason="capture-packet-motivation-" + detail,
                              observations=list(steps[:steps.index("packet-saved")]),
                              viewports=[{"width": 960, "height": 700}])
                self.assertEqual(check.checked_result(halted, self.pins, 0, **mode), halted)
                self.assertFalse(check.accepted(halted))
                self.assertIsNone(check.checked_result(dict(halted, reason=halted["reason"] + " detail"),
                                                       self.pins, 0, **mode))

    def test_new_private_form_refusals_are_fixed_and_never_accepted(self):
        for attachments in (False, True):
            mode = dict(documents=not attachments, attachments=attachments)
            _, steps, _ = check.contract(**mode)
            for reason in ("capture-packet-form-reader-unavailable", "capture-packet-form-reader-retirement",
                           "capture-fact-empty-list", "capture-fact-caption-only",
                           "capture-fact-include-changed", "capture-fact-include-session-note",
            "capture-fact-include-saved-vacancy", "capture-fact-include-unrelated-both",
            "capture-fact-include-duplicate-wording", "capture-fact-include-extra-prefix",
            "capture-fact-include-extra-suffix", "capture-fact-include-extra-around",
            "capture-fact-include-replacement", "capture-fact-include-empty-name", "capture-fact-next-unnamed",
                           "capture-fact-next-review", "capture-fact-next-choice",
                           "capture-fact-next-other", "capture-fact-next-unfocused",
                           "capture-fact-deadline",
                           "capture-fact-relation", "capture-fact-duplicate", "capture-fact-state",
                           "capture-packet-approval-readback", "capture-packet-wording-focus"):
                halted = check.new_receipt(self.pins, **mode)
                halted.update(reason=reason, observations=list(steps[:steps.index("packet-saved")]),
                              viewports=[{"width": 960, "height": 700}])
                self.assertEqual(check.checked_result(halted, self.pins, 0, **mode), halted)
                self.assertFalse(check.accepted(halted))

    def test_capture_halt_must_report_a_known_boundary_without_local_data(self):
        halted = check.new_receipt(self.pins, documents=True)
        steps = check.DOCUMENT_STEPS
        halted.update(reason='capture-packet-evidence', observations=list(steps[:steps.index('packet-saved')]),
                      viewports=[{'width': 960, 'height': 700}])
        self.assertEqual(check.checked_result(halted, self.pins, 0, documents=True), halted)
        self.assertFalse(check.accepted(halted))
        self.assertIsNone(check.checked_result(halted, self.pins, 0))
        for bad in [dict(halted, reason='synthetic confidential detail'),
                    dict(halted, recordsSha256='a' * 64), dict(halted, applicant='example')]:
            self.assertIsNone(check.checked_result(bad, self.pins, 0, documents=True))

    def test_public_result_cannot_carry_raw_data_or_an_extra_observation(self):
        for changed in (
            {'observations': list(reversed(check.STEPS))}, {'observations': list(check.STEPS) + ['unexpected']},
            {'postingId': 'private identity'}, {'firstReceipt': 'private content'}, {'reason': 'private detail'},
            {'recordsSha256': 'short'}, {'recordsSha256': None}, {'viewports': [{'width': 960, 'height': 700}]},
            {'viewports': [{'width': 960, 'height': 700, 'path': 'private'}] * 2},
            {'viewports': [{'width': 599, 'height': 700}] * 2}, {'outcome': 'FAIL'}, {'outcome': 'HELD'},
        ):
            with self.subTest(keys=list(changed)):
                self.assertIsNone(check.checked_result(self.passed | changed, self.pins, 0))

    def test_partial_runs_only_accept_the_exact_completed_prefix_and_bounded_reason(self):
        partial = check.new_receipt(self.pins)
        partial.update(observations=list(check.STEPS[:2]), reason='native-pairing')
        self.assertEqual(check.checked_result(partial, self.pins, 0), partial)
        self.assertFalse(check.accepted(partial))
        self.assertFalse(check.accepted(None))
        self.assertIsNone(check.checked_result(partial | {'reason': 'complete'}, self.pins, 0))
        self.assertIsNone(check.checked_result(partial | {'recordsSha256': 'b' * 64}, self.pins, 0))
        failed = copy.deepcopy(self.passed)
        failed.update(outcome='FAIL', reason='agent-reference', observations=list(check.STEPS[:-2]))
        self.assertEqual(check.checked_result(failed, self.pins, 0), failed)
        self.assertIsNone(check.checked_result(failed | {'reason': 'agent-reference: private title'}, self.pins, 0))
        self.assertIsNone(check.checked_result(failed | {'recordsSha256': None}, self.pins, 0))

    def test_native_selection_and_time_must_match_the_observed_original(self):
        selected = SimpleNamespace(vacancy_id='browser:synthetic-original')
        saved = SimpleNamespace(selected_vacancy=selected.vacancy_id, assessment_time='2026-04-20T08:31:45Z')
        self.assertIsNone(check.verify_observed_snapshot(saved, selected, saved.assessment_time))
        for chosen, time in ((SimpleNamespace(vacancy_id='browser:synthetic-other'), saved.assessment_time),
                             (selected, '2026-04-20T08:31:46Z'), (selected, None)):
            with self.assertRaises(check.CheckFailure):
                check.verify_observed_snapshot(saved, chosen, time)

    def test_recovery_refuses_a_second_result_extra_link_and_symlink(self):
        with tempfile.TemporaryDirectory() as path:
            home = Path(path)
            check.write_private_result(home, self.passed)
            self.assertEqual(check.read_private_result(home), self.passed)
            with self.assertRaises(FileExistsError):
                check.write_private_result(home, self.passed)
            linked = home / 'linked'
            linked.hardlink_to(home / check.RESULT_NAME)
            with self.assertRaises(check.CheckFailure):
                check.read_private_result(home)
            linked.unlink()
            (home / check.RESULT_NAME).rename(linked)
            (home / check.RESULT_NAME).symlink_to(linked)
            with self.assertRaises((check.CheckFailure, OSError)):
                check.read_private_result(home)


if __name__ == '__main__':
    unittest.main()
