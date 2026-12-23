"""Bound the installed Campaign CV journey to the actual desktop and keyboard."""

from installed_workspace_window import WindowFailure


def focus_leaf(tree):
    raise WindowFailure('window-identity')


def named_input(tree, name, roles):
    raise WindowFailure('window-identity')


def paragraph_groups(tree, owner, expected):
    raise WindowFailure('window-identity')
