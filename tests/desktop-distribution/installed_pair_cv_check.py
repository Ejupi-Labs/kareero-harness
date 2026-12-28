#!/usr/bin/env python3
"""Save two Word layouts once, restart and read both from the original retained review."""

import sys

import installed_panta_cv_check as common
from installed_pair_cv_phases import PREPARE_STEPS, REOPEN_STEPS, FAILURES as WINDOW_FAILURES
from installed_pair_cv_records import RECORD_FAILURES, read_confirmed, read_history


FIXTURES = common.FIXTURES
input_digest = common.input_digest
SOURCES = common.SOURCES + (
    'installed_pair_cv_check.py', 'installed_pair_cv_phases.py', 'installed_pair_cv_window.py',
    'installed_pair_cv_records.py', 'installed_pair_cv_docx.py',
)
WINDOWS = ('agent-pair-window', 'direct-pair-window')
STEPS = (
    'ordinary-account', 'installed-package', 'empty-workspace', 'producer-retired', 'seed-verified',
    'agent-pair-window', *PREPARE_STEPS, 'agent-pair-window-closed', 'pair-records-verified',
    'direct-pair-window', *REOPEN_STEPS, 'direct-pair-window-closed', 'pair-records-unchanged',
    'installed-identities-verified', 'scope-retired',
)
DIGESTS = {'seed-verified': 'seedSha256', 'pair-records-verified': 'confirmedSha256',
           'pair-records-unchanged': 'historySha256'}
FAILURES = common.FAILURES | WINDOW_FAILURES | RECORD_FAILURES


def compare_after_restart(root, seed, launcher, pins, sample, mark):
    from installed_desktop_window import Desktop
    from installed_pair_cv_window import prepare, reopen

    common.desktop_preferences()
    with Desktop(launcher, pins['desktopSha256'], sample) as desktop:
        common.current_grant(seed, 386)
        with desktop.launch() as first:
            mark('agent-pair-window', view=first.viewport)
            observed, size_token = prepare(first, seed.receipt, mark)
            common.current_grant(seed)
            first.close()
        mark('agent-pair-window-closed')
        # A visible filename is not a receipt. Identify both original imports
        # and verify the actual Word contents before anyone can reopen them.
        confirmed = read_confirmed(root, seed, *observed)
        common.require(confirmed.digest != seed.digest, 'sourced-cv-drift')
        mark('pair-records-verified', digest=confirmed.digest)
        common.current_grant(seed, 172)
        with desktop.launch() as second:
            common.require(len(desktop.past_processes) == 2, 'window-identity')
            mark('direct-pair-window', view=second.viewport)
            reopen(second, seed.receipt, confirmed, mark, size_token)
            common.current_grant(seed)
            second.close()
        mark('direct-pair-window-closed')
    digest = read_history(root, confirmed)
    common.require(digest == confirmed.digest, 'sourced-cv-drift')
    mark('pair-records-unchanged', digest=digest)


PAIR = common.Comparison(__file__, 'installed-pair-cv-v1', SOURCES, WINDOWS, STEPS,
                         DIGESTS, FAILURES, compare_after_restart)


if __name__ == '__main__':
    sys.exit(common.main(PAIR))
