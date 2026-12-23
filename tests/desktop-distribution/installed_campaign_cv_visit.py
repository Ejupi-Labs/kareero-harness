"""Separate qualification receipt for the controlled-source installed Campaign journey."""

SELECTOR = 'campaign::installed_source_input::supply_installed_campaign_source'
PHASES = ('birth-verified', 'goal-and-facts-confirmed', 'inputs-cold-verified')


def native_reply(raw, code):
    raise RuntimeError('unimplemented')


class Progress:
    def __init__(self):
        self.phases = []

    def mark(self, phase):
        raise RuntimeError('unimplemented')
