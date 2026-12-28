"""Bounded steps for the installed Photo off comparison."""

import installed_panta_cv_phases as panta

PREPARE_STEPS = (*panta.PREPARE_STEPS[:-2], 'agent-layout-opened', 'agent-graphical-previewed',
                 'agent-graphical-reviewed', 'agent-graphical-saved', 'agent-layout-closed',
                 *panta.PREPARE_STEPS[-2:])
REOPEN_STEPS = (*panta.REOPEN_STEPS[:2], 'history-graphical-selected', 'history-plain-read',
                'history-graphical-read', 'history-comparison-closed', *panta.REOPEN_STEPS[-3:])
FAILURES = panta.FAILURES | {
    'pair-cv-layout', 'pair-cv-preview', 'pair-cv-details', 'pair-cv-layout-review', 'pair-cv-save',
    'pair-cv-history', 'pair-cv-identity', 'pair-cv-words', 'pair-cv-return', 'pair-cv-preview-wait-empty',
    'pair-cv-review-pending', 'pair-cv-save-pending',
    'pair-cv-save-control', 'pair-cv-save-activation', 'pair-cv-save-status',
    'pair-cv-save-file', 'pair-cv-save-version', 'pair-cv-save-view',
}
FAILURES |= {f'pair-cv-preview-{phase}-{group}' for phase in ('wait', 'changed') for group in (
    'appearance', 'selector', 'heading', 'note', 'choice', 'photo', 'plain', 'ready',
    'order', 'generated', 'markers', 'count', 'words',
)}
FAILURES |= {'pair-cv-preview-view-' + group for group in (
    'heading', 'note', 'choice', 'photo', 'plain', 'ready', 'markers', 'words',
)}
COMPARISON = {'heading', 'status', 'shared', 'layout', 'photo', 'lists', 'order', 'label'} | {
    f'{owner}-{part}' for owner in ('file', 'word') for part in ('owner', 'count', 'order', 'marker')
} | {
    'file-text', 'word-missing', 'word-first-role', 'word-ancestry', 'word-extra', 'word-child-role',
    'word-parent-name', 'word-parent-text', 'word-name-ordinal', 'word-text-ordinal', 'word-terminal',
    'word-item-marked-pair', 'word-item-pair', 'word-item-number', 'word-item-number-words',
    'word-item-text', 'word-nested-pair', 'word-nested-text'
}
WORD_FAILURES = {'pair-cv-words-' + part for part in COMPARISON}
FAILURES |= WORD_FAILURES | {'pair-cv-words-wait-' + part for part in COMPARISON}
FAILURES |= {'pair-cv-words-wait-empty', 'pair-cv-words-viewport'}
