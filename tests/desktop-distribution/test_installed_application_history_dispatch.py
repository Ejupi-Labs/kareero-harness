"""Exercise only the extracted dispatch selector with inert, synthetic inputs."""

import os
from pathlib import Path
import subprocess
import unittest


ROOT = Path(__file__).resolve().parents[2]
SCRIPT = (Path(__file__).with_name('run_installed_applicant.sh')).read_text()
WORKFLOW = (ROOT / '.github/workflows/check.yml').read_text()
BRANCH = 'refs/heads/feature/remember-an-open-application-i-made-elsewhere'
REVISION = 'a' * 40
TREE = 'b' * 40


def selector(flag='--application-history', **changes):
    start = SCRIPT.index('if (( $# >= 5 )); then')
    end = SCRIPT.index('    prefix=kareero-draft', start)
    selected = SCRIPT[start:end] + 'fi\n'
    harness = '''set -euo pipefail
revision="$TEST_REVISION"; tree="$TEST_TREE"; driver=/inert
sources=()
git() { if [[ "${*: -1}" == HEAD ]]; then printf '%s\\n' "$TEST_HEAD"; else printf '%s\\n' "$TEST_HEAD_TREE"; fi; }
''' + selected + '''printf '%s\\n' "$company_route" "$summary" "${sources[@]}"
'''
    env = os.environ | {'GITHUB_REPOSITORY': 'Ejupi-Labs/kareero-harness',
        'GITHUB_EVENT_NAME': 'workflow_dispatch', 'GITHUB_REF': BRANCH,
        'GITHUB_SHA': REVISION, 'GITHUB_WORKFLOW_SHA': REVISION, 'GITHUB_RUN_ATTEMPT': '1',
        'TEST_REVISION': REVISION, 'TEST_TREE': TREE, 'TEST_HEAD': REVISION, 'TEST_HEAD_TREE': TREE} | changes
    args = ['bash', '-c', harness, 'selector', 'archive', 'receipt', REVISION, TREE, 'fixture']
    if flag is not None:
        args.append(flag)
    return subprocess.run(args, env=env, text=True, capture_output=True, check=False)


class ApplicationHistoryDispatch(unittest.TestCase):
    def test_only_the_named_first_attempt_dispatch_selects_the_history_driver(self):
        selected = selector()
        self.assertEqual(selected.returncode, 0)
        self.assertEqual(selected.stdout.splitlines(), ['company-application-history',
            'summarize-application-history', 'installed_application_history_window.py'])
        for changes in ({'GITHUB_REPOSITORY': 'other/repository'}, {'GITHUB_EVENT_NAME': 'push'},
                        {'GITHUB_REF': 'refs/heads/other'}, {'GITHUB_SHA': 'c' * 40},
                        {'GITHUB_WORKFLOW_SHA': 'c' * 40}, {'GITHUB_RUN_ATTEMPT': '2'},
                        {'TEST_HEAD': 'c' * 40}, {'TEST_HEAD_TREE': 'c' * 40}):
            with self.subTest(changes=changes):
                self.assertNotEqual(selector(**changes).returncode, 0)
        for flag in (None, '--priorities', '--other'):
            with self.subTest(flag=flag):
                self.assertNotEqual(selector(flag).returncode, 0)

    def test_workflow_and_installation_require_the_explicit_history_route(self):
        self.assertIn(BRANCH, WORKFLOW)
        self.assertIn("test_installed_application_history*.py", WORKFLOW)
        self.assertIn('company=(--application-history)', WORKFLOW)
        self.assertIn("test_installed_company_draft*.py", WORKFLOW)
        for gate in ('GITHUB_REPOSITORY', 'GITHUB_RUN_ATTEMPT', 'GITHUB_WORKFLOW_SHA',
                     'EXPECTED_REVISION', "HEAD^{tree}", 'test "$writing" = 0'):
            self.assertIn(gate, WORKFLOW)
        self.assertIn('"$route" == company-application-history', SCRIPT)
        self.assertIn('run_route "$company_route" kareero-company-draft', SCRIPT)
        self.assertIn('sources+=(installed_company_draft_check.py installed_company_draft_window.py)', SCRIPT)
        self.assertIn('pins+=(--fixtureSha256 "$fixture_sha")', SCRIPT)


if __name__ == '__main__':
    unittest.main()
