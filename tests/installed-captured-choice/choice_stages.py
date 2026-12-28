"""Fixed stage and failure names available without a running desktop."""

from installed_packet_question import CONTRIBUTION_DETAILS

from choice_owners import OWNER_FAILURES


HEADING_FAILURES = {'choice-cv-heading', 'choice-letter-heading'}
HEADING_FAILURES.update(prefix + '-' + suffix for prefix in tuple(HEADING_FAILURES)
                        for suffix in ('action-focus', 'activation', 'identity', 'description',
                                       'caption', 'viewport', 'placement'))
ORIGINAL_STEPS = ('original-packet-opened', 'original-packet-reviewed', 'original-packet-saved',
                  'original-packet-returned')
REVISION_STEPS = ('agent-original-packet-reopened', 'agent-motivation-revised', 'agent-revision-reviewed',
                  'agent-revision-saved', 'agent-revision-selected')
SELECTED_STEPS = ('selected-packet-reopened', 'selected-packet-headings-read', 'selected-packet-returned')
COLD_STEPS = ('direct-latest-packet-read', 'direct-earlier-packet-read', 'direct-packet-returned')
FAILURES = {
    'choice-packet-open', 'choice-packet-identity', 'choice-packet-form', 'choice-packet-history',
    'choice-packet-history-controls', 'choice-packet-history-date', 'choice-packet-history-selection',
    'choice-packet-history-marker', 'choice-packet-history-opened',
    'choice-packet-history-marker-parent', 'choice-packet-history-marker-placement',
    'choice-packet-history-marker-version', 'choice-packet-history-marker-visible',
    'choice-packet-history-marker-repeated', 'choice-packet-history-marker-absence',
    'choice-packet-documents', 'choice-packet-evidence', 'choice-packet-time', 'choice-packet-save',
    'choice-packet-agent', 'choice-packet-use', 'choice-packet-return',
    'capture-packet-form-reader-unavailable', 'capture-packet-form-reader-retirement',
    'return-focus',
} | HEADING_FAILURES | OWNER_FAILURES
FAILURES.update(prefix + '-' + suffix for prefix in (
    'capture-fact', 'capture-packet-motivation', 'capture-packet-approval', 'capture-packet-wording',
) for suffix in ('control', 'name', 'relation', 'role', 'state', 'duplicate', 'focus', 'clipped',
                 'already-selected', 'key', 'entry', 'readback'))
FAILURES.update('capture-fact-' + detail for detail in CONTRIBUTION_DETAILS)
