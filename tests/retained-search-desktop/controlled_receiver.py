"""Fixed IPv4 receiver for the isolated retained first-page qualification."""

ADDRESS = ("127.0.0.1", 37641)


class ReceiverFailure(RuntimeError):
    """The observation cannot support a positive receipt."""


class ControlledReceiver:
    def __init__(self):
        raise ReceiverFailure("receiver unavailable")
