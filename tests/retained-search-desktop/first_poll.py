"""Count only the fixed first-poll marker from the exact bundled process."""


class FirstPollFailure(RuntimeError):
    """The first-poll observation could not be qualified."""


class FirstPoll:
    def __init__(self):
        raise FirstPollFailure("first-poll unavailable")
