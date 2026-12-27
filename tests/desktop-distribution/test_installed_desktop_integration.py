"""Controls for independent installed application and Firefox receipt routes."""

from contextlib import redirect_stderr, redirect_stdout
from io import StringIO
from itertools import combinations
import json
from pathlib import Path
import re
import subprocess
import unittest
from unittest.mock import patch

import installed_inbox_check as check
from test_installed_firefox_assets import PAIRED_PINS, expected_pins


DRIVER = Path(__file__).parent


class IntegratedVisitControls(unittest.TestCase):
    def setUp(self):
        self.pins = {name: 'a' * width for name, width in check.PIN_LENGTHS.items()}
        self.browser = expected_pins()
        passive = check.contract(saved_search=True)[1]
        measured = passive.index('saved-search-word-pair-matched') + 1
        word = (*passive[:measured], 'reviewed-word-save-activated', 'reviewed-word-folder-confirmed',
                *passive[measured:-1], 'reviewed-word-files-verified', 'scope-retired')
        self.routes = (
            ({}, [], check.STEPS, 2),
            ({'documents': True}, ['--documents'], check.DOCUMENT_STEPS, 2),
            ({'attachments': True}, ['--attachments'], check.ATTACHMENT_STEPS, 3),
            ({'first_fact_attachments': True}, ['--first-fact-attachments'], check.FIRST_FACT_ATTACHMENT_STEPS, 3),
            ({'first_fact_attachment_handback': True}, ['--first-fact-attachment-handback'], check.FIRST_FACT_HANDBACK_STEPS, 3),
            ({'saved_search': True}, ['--saved-search'], check.contract(saved_search=True)[1], 4),
            ({'saved_search_word_export': True}, ['--saved-search-word-export'], word, 4),
            ({'firefox_assets': self.browser}, ['--firefox-assets', json.dumps(self.browser)], check.FIREFOX_VISIT, 4),
        )
        self.arguments = ['installed_inbox_check.py', *[argument for name, pin in self.pins.items()
                          for argument in ('--' + name, pin)]]

    def receipt(self, options, steps, windows):
        result = check.new_receipt(self.pins, **options)
        result.update(outcome='PASS', reason='complete', observations=list(steps),
                      viewports=[{'width': 960, 'height': 700}] * windows, recordsSha256='b' * 64)
        if 'firefox_assets' in options:
            result['permissionReturn'] = 'retained'
        return result

    def run_main(self, args):
        with patch.object(check.sys, 'argv', self.arguments + args), redirect_stdout(StringIO()) as output, \
                redirect_stderr(StringIO()):
            try:
                code = check.main()
            except SystemExit as refused:
                code = refused.code
        return code, output.getvalue()

    def test_every_mode_keeps_its_own_complete_and_negative_receipts(self):
        for options, _, steps, windows in self.routes:
            with self.subTest(mode=tuple(options)):
                complete = self.receipt(options, steps, windows)
                failed = check.new_receipt(self.pins, **options)
                failed.update(observations=list(steps[:2]))
                self.assertEqual(check.checked_result(complete, self.pins, 0, **options), complete)
                self.assertEqual(check.checked_result(failed, self.pins, 0, **options), failed)
                self.assertFalse(check.accepted(failed))
                self.assertIsNone(check.checked_result(complete, self.pins, 42, **options))
                self.assertIsNone(check.checked_result(complete, self.pins, 97, **options))
                self.assertIsNone(check.checked_result({**complete, 'viewports': complete['viewports'][:-1]}, self.pins, 0, **options))
                crossed_pin = dict(self.pins, tree='f' * 40)
                self.assertIsNone(check.checked_result(complete, crossed_pin, 0, **options))
                for other, _, _, _ in self.routes:
                    if other != options:
                        self.assertIsNone(check.checked_result(complete, self.pins, 0, **other))
                        self.assertIsNone(check.checked_result(failed, self.pins, 0, **other))

    def test_mixed_mode_cannot_construct_validate_recover_or_summarize_a_receipt(self):
        base = check.new_receipt(self.pins)
        for (first, first_flags, _, _), (second, second_flags, _, _) in combinations(self.routes[1:], 2):
            with self.subTest(first=first_flags[0], second=second_flags[0]):
                mixed = first | second
                with self.assertRaises(check.CheckFailure):
                    check.new_receipt(self.pins, **mixed)
                self.assertIsNone(check.checked_result(base, self.pins, 0, **mixed))
                for action in (['run', 'archive', 'package'], ['recover'], ['summarize', 'result', '0']):
                    with patch.object(check, 'prove_route') as prove, patch.object(check, 'read_private_result') as recover, \
                            patch.object(check, 'bounded_bytes') as read:
                        self.assertEqual(self.run_main(first_flags + second_flags + action)[0], 2)
                    prove.assert_not_called()
                    recover.assert_not_called()
                    read.assert_not_called()

    def test_each_single_mode_uses_the_same_contract_at_run_recovery_and_summary(self):
        for options, flags, steps, windows in self.routes:
            with self.subTest(mode=tuple(options)):
                complete = self.receipt(options, steps, windows)
                run = ['run', 'archive', 'package']
                if 'firefox_assets' in options:
                    run += ['--firefox', '/verified/firefox']
                with patch.object(check, 'prove_route', side_effect=lambda _, __, result: result.update(complete)), \
                        patch.object(check, 'registered_home'), patch.object(check, 'write_private_result') as write:
                    self.assertEqual(self.run_main(flags + run)[0], 0)
                    self.assertEqual(write.call_args.args[1], complete)
                with patch.object(check, 'registered_home'), patch.object(check, 'read_private_result', return_value=complete):
                    code, output = self.run_main(flags + ['recover'])
                self.assertEqual((code, json.loads(output)), (0, complete))
                with patch.object(check, 'bounded_bytes', return_value=json.dumps(complete).encode()):
                    code, output = self.run_main(flags + ['summarize', 'result', '0'])
                self.assertEqual((code, json.loads(output)), (0, complete))
        for flags, run in (([], ['run', 'archive', 'package', '--firefox', '/verified/firefox']),
                           (self.routes[-1][1], ['run', 'archive', 'package']),
                           (['--documents'], ['run', 'archive', 'package', '--firefox', '/verified/firefox']),
                           (['--saved-search'], ['run', 'archive', 'package', '--firefox', '/verified/firefox']),
                           (['--saved-search-word-export'], ['run', 'archive', 'package', '--firefox', '/verified/firefox'])):
            with patch.object(check, 'prove_route') as prove:
                self.assertEqual(self.run_main(flags + run)[0], 2)
                prove.assert_not_called()

    def test_service_selection_keeps_only_the_separate_mode_allowances_and_shared_helpers(self):
        source = (DRIVER / 'run_installed_inbox.sh').read_text(encoding='utf-8')
        selection, start, _ = source.partition('archive=$(realpath "$1")')
        self.assertTrue(start)
        self.assertIn('--property=RuntimeMaxSec="$visit_limit"', source)
        self.assertIn('--property=TasksMax="$task_limit"', source)
        self.assertIn('--property=TimeoutStopSec=15s', source)
        for args, result in (
                ([], '480s 256'), (['documents'], '480s 256'), (['attachments'], '480s 256'),
                (['first-fact-attachments'], '480s 256'), (['first-fact-attachment-handback'], '720s 256'),
                (['saved-search'], '960s 256'), (['saved-search-word-export'], '960s 256'), (['firefox', '/verified/output'], '480s 768'), (['firefox'], ''),
                (['firefox', 'documents'], ''), (['documents', 'firefox'], ''),
                (['firefox', '/verified/output', 'saved-search'], ''), (['saved-search', 'firefox', '/verified/output'], ''),
                (['first-fact-attachment-handback', 'firefox'], ''),
                (['saved-search-word-export', 'firefox', '/verified/output'], ''),
                (['firefox', '/verified/output', 'saved-search-word-export'], ''),
                (['saved-search', 'saved-search-word-export'], ''), (['unknown'], '')):
            with self.subTest(args=args):
                process = subprocess.run(['bash', '--noprofile', '--norc', '-c',
                    selection + 'echo "$visit_limit $task_limit"', 'visit', 'archive', 'package', 'revision', 'tree', *args],
                    env={'PATH': '/usr/bin:/bin', 'GITHUB_EVENT_NAME': 'workflow_dispatch',
                         'GITHUB_REPOSITORY': 'Ejupi-Labs/kareero-harness'},
                    capture_output=True, text=True, timeout=5)
                self.assertEqual(process.returncode, 0 if result else 2)
                self.assertEqual(process.stdout.strip(), result)
                self.assertFalse(process.stderr)
        staged = next(line for line in source.splitlines() if 'for source in ' in line)
        shared = ('installed_webkit_bridge.py', 'installed_form_reader.py', 'installed_packet_question.py',
                  'installed_first_fact.py', 'installed_inbox_check.py', 'installed_desktop_window.py',
                  'installed_inbox_window.py', 'installed_inbox_receipts.py', 'linux_package_smoke.py', 'linux_installed.py')
        for helper in shared:
            self.assertIn(helper, staged)
        self.assertIn('"${extra_sources[@]}"', staged)

    def test_standard_and_firefox_jobs_keep_original_independent_routes(self):
        workflow = (DRIVER.parents[1] / '.github/workflows/linux-desktop.yml').read_text(encoding='utf-8')
        standard = workflow.split('if [ "$INSTALLED_VISIT" = standard ]; then', 1)[1].split('elif [ "$INSTALLED_VISIT" = firefox ]', 1)[0]
        self.assertIn('run_installed_inbox.sh "$1" "$output/package.json" "$EXPECTED_REVISION" "$tree"\n', standard)
        self.assertIn('run_installed_packet.sh "$1" "$output/package.json" "$EXPECTED_REVISION" "$tree" first-fact || entered=$?', standard)
        self.assertIn('case "$entered" in 0|42) ;; *) exit "$entered" ;; esac', standard)
        self.assertIn('route=first-fact-attachment-handback', standard)
        self.assertIn('if [ "$SAVED_SEARCH" = true ]; then route=saved-search; fi', standard)
        self.assertIn('run_installed_inbox.sh "$1" "$output/package.json" "$EXPECTED_REVISION" "$tree" "$route"', standard)
        self.assertLess(standard.index('first-fact-attachment-handback'), standard.index('exit "$entered"', standard.index('first-fact-attachment-handback')))
        self.assertIn('fail-fast: false', workflow)
        self.assertIn('inputs.saved_search != true', workflow)

    def test_word_and_firefox_have_disjoint_receipt_fields_and_failure_prefixes(self):
        word_options, _, word_steps, count = self.routes[-2]
        browser_options, _, browser_steps, browser_count = self.routes[-1]
        word = self.receipt(word_options, word_steps, count)
        firefox = self.receipt(browser_options, browser_steps, browser_count)
        for field in ('browser', 'permissionReturn'):
            self.assertIsNone(check.checked_result(dict(word, **{field: firefox[field]}), self.pins, 0,
                                                   **word_options))
        prefix = word_steps[:word_steps.index('saved-search-word-pair-matched') + 1]
        failed = dict(word, outcome='FAIL', reason='reviewed-word-save-focus', observations=list(prefix))
        self.assertEqual(check.checked_result(failed, self.pins, 0, **word_options), failed)
        self.assertIsNone(check.checked_result(dict(failed, observations=list(prefix[:-1])),
                                               self.pins, 0, **word_options))
        self.assertIsNone(check.checked_result(dict(failed, reason='firefox-side-effect'),
                                               self.pins, 0, **word_options))
        self.assertIsNone(check.checked_result(dict(firefox, observations=[*browser_steps, 'reviewed-word-files-verified']),
                                               self.pins, 0, **browser_options))

    def test_word_opt_in_is_checked_before_launch_and_excludes_firefox(self):
        workflow = (DRIVER.parents[1] / '.github/workflows/linux-desktop.yml').read_text(encoding='utf-8')
        matrix = next(line for line in workflow.splitlines() if 'fromJSON' in line and 'firefox' in line)
        self.assertIn('inputs.saved_search != true', matrix)
        self.assertIn('inputs.saved_search_word_export != true', matrix)
        check_switches = ('if [ "$SAVED_SEARCH" = true ] && [ "$SAVED_SEARCH_WORD_EXPORT" = true ]; then')
        self.assertLess(workflow.index(check_switches), workflow.index('run_installed_inbox.sh "$1"'))
        firefox = workflow.split('elif [ "$INSTALLED_VISIT" = firefox ]', 1)[1]
        self.assertIn('[ "$SAVED_SEARCH" != true ]', firefox)
        self.assertIn('[ "$SAVED_SEARCH_WORD_EXPORT" != true ]', firefox)

    def test_firefox_workflow_passes_the_exact_reviewed_checkout_and_package_to_the_asset_verifier(self):
        workflow = (DRIVER.parents[1] / '.github/workflows/linux-desktop.yml').read_text(encoding='utf-8')
        firefox = workflow.split('elif [ "$INSTALLED_VISIT" = firefox ]', 1)[1].split('Unexpected installed visit', 1)[0]
        reviewed = expected_pins()
        for (key, *earlier, current), variable in zip(PAIRED_PINS[:2], ('extension_revision', 'extension_tree'), strict=True):
            with self.subTest(variable=variable):
                self.assertEqual(re.findall(rf"^\s*{variable}=([0-9a-f]{{40}})$", firefox, re.MULTILINE), [current])
                self.assertEqual(reviewed[key], current)
                for retired in earlier:
                    self.assertNotIn(retired, firefox)
        for key, *earlier, current in PAIRED_PINS[2:]:
            with self.subTest(key=key):
                self.assertEqual(reviewed[key], current)
                self.assertNotIn(reviewed[key], earlier)
        self.assertIn('= "$extension_revision"', firefox)
        self.assertIn('= "$extension_tree"', firefox)
        self.assertIn('-OutputDirectory "$output/paired" -FirefoxDelivery', firefox)
        self.assertIn('"$EXPECTED_REVISION" "$tree" firefox "$output"', firefox)
        runner = (DRIVER / 'run_installed_inbox.sh').read_text(encoding='utf-8')
        self.assertIn('xpi="$output/paired/kareero-firefox-paired.xpi"', runner)
        self.assertIn('installed_firefox_assets.py" "$extension" "$xpi" "$node" "$firefox"', runner)
        self.assertIn('pins+=(--firefox-assets "$firefox_assets")', runner)


if __name__ == '__main__':
    unittest.main()
