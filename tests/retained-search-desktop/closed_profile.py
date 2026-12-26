"""Independent observation of the original closed retained-search profile."""


class ProfileFailure(RuntimeError):
    """The closed profile does not support a positive observation."""


def read_cut(root, phase, origin, previous=None):
    raise ProfileFailure("storage-unavailable")
