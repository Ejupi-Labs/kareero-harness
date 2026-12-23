"""Independent read-only source and saved-file evidence for an installed Campaign."""

from installed_workspace_records import observe


def source_scope(receipt, goal, now):
    raise observe.Refusal('CAMPAIGN_SOURCE')


def source_effects(before, after):
    raise observe.Refusal('CAMPAIGN_SOURCE')


def single_document(document, version, byte_length):
    raise observe.Refusal('CAMPAIGN_FILE')
