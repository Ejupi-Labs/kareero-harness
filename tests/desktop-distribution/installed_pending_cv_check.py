#!/usr/bin/env python3
"""Check an interrupted Word import from the same CV in a cold installed process."""

import sys

import installed_panta_cv_check as common
from installed_pending_cv_phases import PREPARE_STEPS, REOPEN_STEPS, FAILURES as WINDOW_FAILURES
from installed_pending_cv_records import FAILURES as RECORD_FAILURES, read_after_check, read_pending
from installed_pending_cv_reservation import FAILURES as RESERVATION_FAILURES, reserve_documents


FIXTURES = common.FIXTURES
input_digest = common.input_digest
SOURCES = common.SOURCES + (
    'installed_pending_cv_check.py', 'installed_pending_cv_phases.py', 'installed_pending_cv_window.py',
    'installed_pending_cv_reservation.py', 'installed_pending_cv_records.py',
)
WINDOWS = ('agent-pending-window', 'direct-check-window')
STEPS = (
    'ordinary-account', 'installed-package', 'empty-workspace', 'producer-retired', 'seed-verified',
    'agent-pending-window', *PREPARE_STEPS, 'agent-pending-window-closed', 'pending-records-verified',
    'direct-check-window', *REOPEN_STEPS, 'direct-check-window-closed', 'pending-records-unchanged',
    'installed-identities-verified', 'scope-retired',
)
DIGESTS = {'seed-verified': 'seedSha256', 'pending-records-verified': 'pendingSha256',
           'pending-records-unchanged': 'checkedSha256'}
FAILURES = common.FAILURES | WINDOW_FAILURES | RESERVATION_FAILURES | RECORD_FAILURES


def pending_visit(root, seed, launcher, pins, sample, mark):
    from installed_desktop_window import Desktop
    from installed_pending_cv_window import prepare, reopen

    common.desktop_preferences()
    with Desktop(launcher, pins['desktopSha256'], sample) as desktop:
        common.current_grant(seed, 386)
        with desktop.launch() as first:
            mark('agent-pending-window', view=first.viewport)
            prepare(first, seed.receipt, mark, lambda: reserve_documents(root, seed))
            common.current_grant(seed)
            first.close()
        mark('agent-pending-window-closed')
        pending = read_pending(root, seed)
        common.require(pending.digest != seed.digest, 'sourced-cv-drift')
        mark('pending-records-verified', digest=pending.digest)
        common.current_grant(seed, 172)
        with desktop.launch() as second:
            common.require(len(desktop.past_processes) == 2, 'window-identity')
            mark('direct-check-window', view=second.viewport)
            reopen(second, seed.receipt, mark)
            common.current_grant(seed)
            second.close()
        mark('direct-check-window-closed')
    digest = read_after_check(root, pending)
    common.require(digest == pending.digest, 'sourced-cv-drift')
    mark('pending-records-unchanged', digest=digest)


PENDING = common.Comparison(__file__, 'installed-pending-cv-v1', SOURCES, WINDOWS, STEPS,
                            DIGESTS, FAILURES, pending_visit)


if __name__ == '__main__':
    sys.exit(common.main(PENDING))
