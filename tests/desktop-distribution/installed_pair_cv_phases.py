"""Bounded steps for the installed Photo off comparison."""

import installed_panta_cv_phases as panta

PREPARE_STEPS = (*panta.PREPARE_STEPS[:-2], 'agent-layout-opened', 'agent-graphical-previewed',
                 'agent-graphical-reviewed', 'agent-graphical-saved', 'agent-layout-closed',
                 *panta.PREPARE_STEPS[-2:])
REOPEN_STEPS = (*panta.REOPEN_STEPS[:2], 'history-graphical-selected', 'history-plain-read',
                'history-graphical-read', 'history-comparison-closed', *panta.REOPEN_STEPS[-3:])
FAILURES = panta.FAILURES | {
    'pair-cv-layout', 'pair-cv-preview', 'pair-cv-details', 'pair-cv-layout-review', 'pair-cv-save',
    'pair-cv-history', 'pair-cv-identity', 'pair-cv-words', 'pair-cv-return',
}
