#!/usr/bin/env python3
"""Verify the installed Linux receiver, a selected browser assessment and cold return."""

import argparse
from contextlib import contextmanager, closing
from enum import Enum
import hashlib
import json
import os
from pathlib import Path
import pwd
import re
import selectors
import shutil
import socket
import stat
import subprocess
import sys
import time

from installed_packet_question import CONTRIBUTION_DETAILS
from installed_first_fact import STAGES as FIRST_FACT_VISIT, FAILURES as FIRST_FACT_FAILURES
from installed_form_reader import FIRST_FACT_READER_FAILURES, REVIEWED_FOLDER_FAILURES, REVIEWED_READER_FAILURES
from linux_installed import unpack
from linux_package_smoke import MEMBERS, identity, inspect_install, read_json


APPLICATION = 'com.ejupilabs.kareero'
PIN_LENGTHS = {'sourceRevision': 40, 'tree': 40, 'archiveSha256': 64, 'desktopSha256': 64, 'receiverSha256': 64}
MAX_OUTPUT = 16384
MAX_MEMBER = 160 * 1024 * 1024
MAX_ARCHIVE = 640 * 1024 * 1024
RESULT_NAME = 'installed-inbox-result.json'
SCHEMA = 'installed-browser-assessment-v1'
STEPS = ('ordinary-account', 'installed-package', 'empty-workspace', 'native-pairing-verified',
         'support-without-inbox', 'first-window', 'both-receipts-linked-and-assessment-selected',
         'first-window-closed', 'first-records-verified', 'second-window', 'original-assessment-reopened',
         'second-window-closed', 'original-records-unchanged', 'scope-retired')
FAILURES = {
    'account-preflight', 'package-verification', 'occupied-workspace', 'unexpected-failure',
    'session-start', 'window-start', 'window-identity', 'accessibility-unavailable', 'control-unavailable',
    'native-pairing', 'native-support', 'native-admission', 'native-state', 'record-drift', 'application-effect',
    'goal-save', 'goal-earlier', 'goal-other-empty', 'inbox-review', 'inbox-link',
    'assessment-direct-review', 'assessment-direct-save', 'assessment-other-empty',
    'agent-open', 'agent-saved-search', 'agent-listing-inspect', 'agent-selection', 'agent-reference',
    'agent-assessment-history', 'agent-reference-return', 'return-focus', 'window-close', 'scope-retirement',
    'original-operation-missing', 'original-operation-changed', 'original-receipt-mismatch',
    'original-receipt-changed', 'original-slot-mismatch', 'receiver-exchange-ledger-mismatch',
    'host-response-timeout', 'host-response-unconfirmed', 'host-process-refused', 'support-mismatch',
    'support-created-inbox', 'inbox-existed-before-support', 'paired-host-mismatch',
    'linked-observation-mismatch', 'wrong-saved-goals', 'assessment-cardinality-mismatch',
    'assessment-source-or-finding-mismatch', 'assessment-identity-mismatch', 'assessment-time-mismatch',
    'agent-selected-wrong-posting', 'agent-assessment-mismatch', 'agent-search-mismatch',
    'other-goal-agent-not-empty', 'store-not-cold', 'store-changed-during-read', 'store-read-unavailable',
}


# This terminal schema requires the reviewed packet and the two Word files.
# A completed assessment alone must never satisfy the document journey.
DOCUMENT_SCHEMA = 'installed-browser-documents-v1'
PREPARE_STEPS = (
    "fact-confirmed", "goals-saved", "first-capture-linked", "second-capture-linked",
    "assessment-saved", "packet-opened", "packet-wording-approved", "packet-reviewed",
    "packet-saved", "packet-returned",
)
REOPEN_STEPS = (
    "other-goal-empty", "goal-reopened", "agent-listing-selected", "original-assessment-reopened",
    "original-packet-reopened", "word-export-confirmed", "packet-returned-to-agent",
)
DOCUMENT_FAILURES = FAILURES | {
    "capture-fact", "capture-packet-open", "capture-packet-identity", "capture-packet-motivation",
    "capture-packet-motivation-question", "capture-packet-motivation-control", "capture-packet-motivation-clipped",
    "capture-packet-motivation-duplicate", "capture-packet-motivation-name", "capture-packet-motivation-state",
    "capture-packet-motivation-role", "capture-packet-motivation-relation",
    "capture-packet-motivation-focus", "capture-packet-motivation-entry", "capture-packet-motivation-readback",
    "capture-fact-control", "capture-fact-focus", "capture-fact-clipped", "capture-fact-already-selected",
    "capture-fact-key", "capture-fact-readback",
    "capture-packet-approval", "capture-packet-fact", "capture-packet-wording", "capture-packet-preview",
    "capture-packet-documents", "capture-packet-evidence", "capture-packet-save", "capture-packet-time",
    "capture-packet-history", "capture-packet-export", "capture-agent-selection", "capture-agent-return",
}
DOCUMENT_FAILURES.update({"capture-packet-form-reader-unavailable", "capture-packet-form-reader-retirement"})
DOCUMENT_FAILURES.update("capture-fact-" + detail for detail in CONTRIBUTION_DETAILS)
DOCUMENT_FAILURES.update(prefix + "-" + detail
    for prefix in ('capture-fact', 'capture-packet-motivation', 'capture-packet-approval', 'capture-packet-wording')
    for detail in ("control", "name", "relation", "role", "state", "duplicate", "focus", "clipped",
                   "already-selected", "key", "entry", "readback"))

DOCUMENT_FAILURES.update({
    'profile-cardinality-mismatch', 'profile-fact-mismatch', 'profile-receipt-mismatch',
    'packet-cardinality-mismatch', 'packet-version-or-identity-mismatch', 'packet-time-mismatch',
    'packet-source-or-wording-mismatch', 'unexpected-agent-store-schema',
    'agent-invocation-cardinality-mismatch', 'agent-session-mismatch', 'agent-event-mismatch',
    'agent-event-time-mismatch', 'agent-selection-or-effect-mismatch', 'agent-request-record-invalid',
    'agent-request-digest-mismatch', 'unexpected-delegated-effect', 'unexpected-goal-aim',
    'assessment-record-changed', 'document-before-assessment', 'visible-saved-time-mismatch',
    'unexpected-prior-export', 'capture-native-state-unconfirmed', 'capture-record-drift',
    'capture-or-word-pair-unconfirmed',
})
DOCUMENT_STEPS = (*STEPS[:6], *PREPARE_STEPS, 'first-window-closed', 'first-records-verified',
                  'second-window', *REOPEN_STEPS, 'second-window-closed',
                  'original-records-and-word-pair-verified', 'scope-retired')

FIREFOX_SCHEMA = 'installed-firefox-listing-v3'
FIREFOX_STEPS = (
    "firefox-opened", "firefox-paired-addon-loaded", "firefox-fixture-opened",
    "firefox-unread-preview", "firefox-listing-reviewed", "firefox-native-grant-observed",
    "firefox-local-delivery-allowed", "firefox-send-focused", "firefox-send-activated",
    "firefox-receipt-confirmed", "firefox-receipt-dismissed", "firefox-closed",
)
# Only fixed private-observer classifications may cross the receipt boundary.
FIREFOX_EMPTY_NATIVE_REASONS = frozenset("firefox-permission-before-empty-" + detail for detail in (
    "name", "description", "child-count", "child-count-changed", "interface-inventory",
    "interactive-interface", "action", "text-count", "text-value", "read", "geometry", "geometry-read",
    "geometry-interface", "geometry-changed", "geometry-context", "frame-geometry",
))
FIREFOX_EMPTY_PRESENTATION_REASONS = frozenset("firefox-permission-before-" + detail for detail in (
    "empty-visibility", "empty-focus", "empty-geometry", "empty-presentation-name",
    "empty-presentation-text", "empty-presentation-description", "empty-baseline",
    "popup-missing", "popup-visibility", "popup-identity", "popup-geometry", "popup-reviewed",
    "popup-source", "popup-history", "popup-allow-choice", "popup-send-choice", "popup-title", "popup-timestamp",
))
# These observations only describe refusals before the native grant is observed.
FIREFOX_OFFER_DISPUTES = frozenset("firefox-permission-offer-" + detail for detail in (
    "context", "window", "fragments", "notifications", "root", "ownership", "subtree",
    "permissions", "duplicates", "wording-conflict", "overlap",
))
FIREFOX_PAIRED_OFFER_DISPUTES = frozenset("firefox-permission-offer-paired-" + detail for detail in (
    "inventory", "count", "baseline", "topology", "question", "departure",
))


class FirefoxPermissionInterruption(Enum):
    PENDING_AFTER_COMPLETE = "firefox-permission-request-pending-after-complete"
    PENDING_CONFLICT = "firefox-permission-request-pending-conflict"
    FIRST_COMPLETION_CONFLICT = "firefox-permission-request-first-completion-conflict"
    COMPLETE_MISMATCH = "firefox-permission-request-complete-mismatch"
    COMPLETE_TOPOLOGY = "firefox-permission-request-complete-mismatch-topology"
    COMPLETE_WORDING = "firefox-permission-request-complete-mismatch-wording"
    COMPLETE_ELIGIBILITY = "firefox-permission-request-complete-mismatch-eligibility"
    COMPLETE_FOCUS = "firefox-permission-request-complete-mismatch-focus"
    COMPLETE_GEOMETRY = "firefox-permission-request-complete-mismatch-geometry"
    COMPLETE_EVIDENCE = "firefox-permission-request-complete-mismatch-evidence"
    COMPLETE_MIXED = "firefox-permission-request-complete-mismatch-mixed"
    COMPLETE_FOCUS_GEOMETRY = "firefox-permission-request-complete-mismatch-focus-geometry"
    COMPLETE_MULTIPLE_OWNERS = "firefox-permission-request-complete-mismatch-multiple-owners"
    COMPLETE_MULTIPLE_WORDING = "firefox-permission-request-complete-mismatch-multiple-wording"
    COMPLETE_MULTIPLE_ELIGIBILITY = "firefox-permission-request-complete-mismatch-multiple-eligibility"
    COMPLETE_MULTIPLE_EVIDENCE = "firefox-permission-request-complete-mismatch-multiple-evidence"
    COMPLETE_UNCLASSIFIED = "firefox-permission-request-complete-mismatch-unclassified"
    DISAPPEARED = "firefox-permission-request-offer-disappeared"
    CLASSIFIED_CHANGED = "firefox-permission-request-offer-classified-changed"


FIREFOX_PERMISSION_REQUEST_REFUSALS = frozenset(
    "firefox-permission-pre-request-" + detail
    for detail in ("context", "popup", "notification", "focus", "focus-timeout", "acquisition")
) | {"firefox-permission-request-offer-changed"} | {
    interruption.value for interruption in FirefoxPermissionInterruption
}
FIREFOX_PERMISSION_CHOICE_PREFIX = "firefox-permission-offer-choice-"
FIREFOX_PERMISSION_CHOICE_REFUSALS = frozenset(FIREFOX_PERMISSION_CHOICE_PREFIX + detail for detail in (
    "witness", "unrelated-action", "focus",
))
FIREFOX_PERMISSION_CHOICE_TIMEOUT = FIREFOX_PERMISSION_CHOICE_PREFIX + "name-timeout"
FIREFOX_PERMISSION_MENU_PREFIX = "firefox-permission-offer-paired-menu-"
FIREFOX_PERMISSION_MENU_REFUSALS = frozenset(FIREFOX_PERMISSION_MENU_PREFIX + detail for detail in (
    "attributes", "tag", "class", "ownership", "role", "name", "placement", "duplicate", "changed",
    "visible", "showing", "state", "description", "interface", "children", "text", "action",
))
FIREFOX_PERMISSION_MENU_ACTION_DIAGNOSTICS = frozenset(
    f"{FIREFOX_PERMISSION_MENU_PREFIX}action-{fault}-{placement}"
    for fault in ("interface-read", "count-read", "count-malformed", "count-changed", "inherited", "other",
                  "multiple", "single-metadata")
    for placement in ("placed", "unproved")
)
FIREFOX_PAIRED_DIAGNOSTIC = "firefox-permission-offer-paired-diagnostic"
FIREFOX_QUESTION_ATTRIBUTES = frozenset({
    "unreadable", "malformed", "duplicate", "complete-unmarked", "complete-marked",
})
FIREFOX_QUESTION_PRESENTATION = frozenset({
    "eligible", "root", "fragments", "ownership", "subtree", "permissions", "duplicates",
    "wording-conflict", "inactive", "wording-missing", "wording-hidden", "choice-missing",
    "choice-hidden", "clipped", "disabled", "container", "overlap",
})


FIREFOX_QUESTION_PANEL_STATES = frozenset({
    "withheld", "attributes", "ownership", "container", "identifiers", "containment",
    "wording-witnesses", "choice-witnesses", "competing-choice",
    "help-placement", "help-geometry", "help-duplicate", "label-geometry", "label-duplicate",
    *(f"extra-{kind}-{visibility}" for kind in ("control", "link", "action", "label")
      for visibility in ("visible", "hidden")),
}) | FIREFOX_QUESTION_PRESENTATION - {"eligible"}


FIREFOX_WORDING_POSITIONS = {
    "panel": {"anchor"},
    "caption": {"anchor", "descendant"},
    "permissions-heading": {"anchor", "descendant"},
    "collection-heading": {"anchor", "descendant"},
    "permission-item": {"anchor", "descendant", "container"},
    "collection-item": {"anchor", "descendant", "container"},
    "deny": {"anchor", "descendant", "container"},
    "allow": {"anchor", "descendant", "container"},
    "unassigned": {"panel-child", "panel-descendant", "outside-panel"},
    "ambiguous": {"overlap"},
}
FIREFOX_WORDING_ROLES = frozenset({
    "notification", "container", "button", "link", "heading", "label", "paragraph",
    "static", "text", "list", "list-item", "graphic", "other",
})
# The three slots are name, text and description. Each is empty, unknown or
# one exact stock phrase (including the bare bullet and prefixed list entries).
FIREFOX_WORDING_VALUES = frozenset("_ucaspqijIJbdlh")
FIREFOX_WORDING_EXPECTED = {
    "panel": "ca", "caption": "cas", "permissions-heading": "p", "collection-heading": "q",
    "permission-item": "iIb", "collection-item": "jJb", "deny": "d", "allow": "l",
}


def paired_wording_blocker(blocker, counts):
    fields = blocker.split(".")
    if len(fields) != 6:
        return False
    comparison, owner, position, role, visibility, values = fields
    if (position not in FIREFOX_WORDING_POSITIONS.get(owner, ())
            or role not in FIREFOX_WORDING_ROLES or visibility not in ("visible", "hidden")
            or len(values) != 3 or not set(values) <= FIREFOX_WORDING_VALUES):
        return False
    if comparison == "attribution":
        return (not set(values) <= set("_" + FIREFOX_WORDING_EXPECTED.get(owner, ""))
                and (position != "outside-panel" or counts[0] == "1"))
    if comparison == "order":
        words = set(values[:2]) - {"_"}
        return (owner, position) == ("caption", "descendant") and words in ({"a"}, {"s"})
    wording_owner = owner in ("caption", "permissions-heading", "collection-heading")
    if comparison == "interactive":
        return wording_owner
    if comparison == "value" and (wording_owner or owner in ("deny", "allow") and position != "descendant"):
        words = set(values[:2]) - {"_"}
        expected = "c" if (owner, position) == ("caption", "anchor") else FIREFOX_WORDING_EXPECTED[owner]
        return bool(words) and (len(words) > 1 or not words <= set(expected))
    return False


def paired_diagnostic_reason(reason):
    if not isinstance(reason, str) or len(reason) > 215:
        return False
    parts = reason.split(":")
    if len(parts) not in (7, 10, 11):
        return False
    prefix, attributes, topology, markers, candidate, marked, unmarked = parts[:7]
    if len(parts) >= 10:
        counts = parts[7]
        panel, flat = parts[-2:]
        if (attributes != "complete-unmarked" or len(counts) != 7 or any(count not in "0123" for count in counts)
                or panel not in FIREFOX_QUESTION_PANEL_STATES
                or flat not in ("wording", "labels", "choices", "actions", "none")
                or (flat == "none") == (unmarked == "duplicates")
                or ((topology != "retained" or markers == "outside") and panel != "withheld")):
            return False
        if len(parts) == 11:
            inventory = counts == "0111112" or (counts[0] == "1" and counts[4:] == "112"
                                               and all(count in "01" for count in counts[1:4]))
            if (not inventory or (topology, markers, candidate, marked, panel) !=
                    ("retained", "inside", "eligible", "withheld", "wording-conflict")
                    or not paired_wording_blocker(parts[8], counts)):
                return False
    if (prefix != FIREFOX_PAIRED_DIAGNOSTIC or attributes not in FIREFOX_QUESTION_ATTRIBUTES
            or markers not in ("inside", "outside") or candidate not in ("eligible", "ineligible")):
        return False
    if topology == "changed":
        return attributes != "complete-marked" and marked == unmarked == "withheld"
    if attributes == "unreadable" and marked != "withheld":
        return False
    if candidate == "ineligible" and "eligible" in (marked, unmarked):
        return False
    if attributes == "complete-marked" and markers == "inside" and candidate == "eligible":
        return False
    return (topology == "retained" and unmarked in FIREFOX_QUESTION_PRESENTATION
            and (marked in FIREFOX_QUESTION_PRESENTATION or marked == "withheld")
            and (attributes != "complete-marked" or marked != "withheld")
            and (attributes != "complete-unmarked" or marked == "withheld"))


FIREFOX_PENDING_OFFER = frozenset({
    *FIREFOX_OFFER_DISPUTES,
    *FIREFOX_EMPTY_NATIVE_REASONS, *FIREFOX_EMPTY_PRESENTATION_REASONS,
    "firefox-permission-before-inactive", "firefox-permission-before-incomplete",
    "firefox-permission-before-empty-unconfirmed", "firefox-permission-before-other-content",
    "firefox-permission-before-partial-wording", "firefox-permission-before-partial-choices",
    "firefox-permission-offer-inactive", "firefox-permission-offer-container",
    "firefox-permission-offer-wording-missing", "firefox-permission-offer-wording-hidden",
    "firefox-permission-offer-choice-missing", "firefox-permission-offer-choice-hidden",
    "firefox-permission-offer-clipped", "firefox-permission-offer-disabled",
    "firefox-permission-offer-unconfirmed",
})
FIREFOX_FIXTURE_NATIVE = frozenset("firefox-fixture-native-" + detail for detail in (
    "caption", "context", "permission",
))
FIREFOX_PREOPEN_PHASES = ("first", "second", "toolbar", "menu", "popup")
# Only native-only reasons already issued by before_native_permission may
# retain their detail before the extension opens. Popup predicates belong to
# the later reviewed-listing phase; action has its existing precedence.
FIREFOX_PREOPEN_NATIVE_DETAILS = {
    **{f"firefox-permission-before-{detail}": detail for detail in (
        "empty-name", "empty-description", "empty-child-count", "empty-child-count-changed",
        "empty-interface-inventory", "empty-interactive-interface", "empty-text-count",
        "empty-text-value", "empty-read", "empty-visibility", "empty-focus", "empty-geometry",
        "empty-geometry-read", "empty-geometry-interface", "empty-geometry-changed", "empty-geometry-context",
        "empty-frame-geometry", "empty-presentation-name", "empty-presentation-text", "empty-presentation-description",
        "inactive", "incomplete", "empty-unconfirmed", "other-content", "partial-wording", "partial-choices",
    )},
    "firefox-permission-offer-ambiguous": "offer-ambiguous",
    "firefox-permission-evidence": "evidence",
}
FIREFOX_PREOPEN_DETAILS = (
    "acquisition", "popup", "context", "permission-fragments", "surface", "action", "baseline",
    "caption-changed", *FIREFOX_PREOPEN_NATIVE_DETAILS.values(),
)
FIREFOX_PREOPEN_CHANGES = (
    "registration-changed", "object-changed", "traversal-changed",
    "presence-changed", "presentation-changed",
)
FIREFOX_POPUP_GEOMETRY_DETAILS = frozenset(
    "empty-geometry-context-" + detail for detail in (
        "frame", "frame-owner", "registration",
        *(f"{traversal}-{cause}" for traversal in ("first", "second")
          for cause in ("siblings", "identity", "registration", "ancestor", "presentation",
                        "interfaces-actions", "unreadable")),
    )
)
FIREFOX_MENU_DETAILS = (
    "heading", "title-missing", "title-conflict", "title-duplicate", "title-unsupported",
    "title-hidden", "title-misplaced", "title-heading-unproved", "title-heading-state",
    "title-leaf-role", "title-leaf-state", "title-leaf-children", "choice", "owner",
    "disabled", "geometry", "ancestry",
    "status", "reacquired",
)
FIREFOX_RETURN_MENU = frozenset("firefox-permission-return-menu-" + detail for detail in (
    *FIREFOX_MENU_DETAILS, "acquisition", "context", "action", "popup", "traversal-changed", "notification-changed",
))
FIREFOX_PREOPEN = frozenset(
    {"firefox-permission-preopen-baseline", "firefox-permission-preopen-action"}
    | {f"firefox-permission-preopen-{phase}-{detail}"
       for phase in FIREFOX_PREOPEN_PHASES for detail in FIREFOX_PREOPEN_DETAILS}
    | {f"firefox-permission-preopen-{phase}-{detail}"
       for phase in FIREFOX_PREOPEN_PHASES[1:] for detail in FIREFOX_PREOPEN_CHANGES}
    | {"firefox-permission-preopen-menu-" + detail for detail in FIREFOX_MENU_DETAILS}
    | {"firefox-permission-preopen-popup-" + detail
       for detail in ("status", "setup", "registration", "callback", "pump", "timeout", "cleanup")}
    | {f"firefox-permission-preopen-{phase}-application-name" for phase in ("first", "second")}
    | {"firefox-permission-preopen-popup-" + detail for detail in FIREFOX_POPUP_GEOMETRY_DETAILS}
)
class QuitChoiceStage(Enum):
    FIRST = "first"
    SECOND = "second"


class QuitChoiceReason(Enum):
    MISSING = "missing"
    ADDITIONAL = "additional"
    NAMES = "names"
    ORDER = "order"
    ANCESTRY = "ancestry"
    VISIBILITY = "visibility"
    ENABLED = "enabled"
    POSITION = "position"
    INVENTORY = "inventory"
    FOCUS = "focus"
    FOCUSABLE = "focusable"


def firefox_quit_choice_refusal(stage: QuitChoiceStage, reason: QuitChoiceReason) -> str:
    return f"firefox-close-choice-{stage.value}-{reason.value}"


class QuitPermissionStage(Enum):
    BEFORE_DISMISSAL = "before-dismissal"
    AFTER_DISMISSAL = "after-dismissal"
    FINAL = "final"


class QuitPermissionReason(Enum):
    WINDOW = "window"
    NOTIFICATION = "notification"
    FRAGMENT = "fragment"
    STRUCTURAL_MARK = "structural-mark"
    RETAINED_OFFER = "retained-offer"


def firefox_quit_permission_refusal(stage: QuitPermissionStage, reason: QuitPermissionReason) -> str:
    return f"firefox-close-permission-{stage.value}-{reason.value}"


class QuitNoticeScope(Enum):
    SOLE = "sole"
    ADDITIONAL = "additional"


class QuitNoticeEvidence(Enum):
    ACTIVE = "active"
    PERMISSION = "permission"
    PERMISSION_CHOICE_SHOWN = "permission-choice-shown"
    PERMISSION_PRESENTED = "permission-presented"
    PERMISSION_HIDDEN_RETIRED = "permission-hidden-retired"
    PERMISSION_HIDDEN_UNBOUND = "permission-hidden-unbound"
    PERMISSION_AMBIGUOUS = "permission-ambiguous"
    RETAINED = "retained"
    INACTIVE_EMPTY = "inactive-empty"
    AMBIGUOUS = "ambiguous"


def firefox_quit_notice_refusal(stage: QuitPermissionStage, scope: QuitNoticeScope, evidence: QuitNoticeEvidence) -> str:
    return f"firefox-close-permission-{stage.value}-notification-{scope.value}-{evidence.value}"


class LateQuitNoticeEvidence(Enum):
    SHARED_MARKUP = "shared-markup"
    PARTIAL_PRESENTATION = "partial-presentation"
    GEOMETRY_UNAVAILABLE = "geometry-unavailable"
    GEOMETRY_OUTSIDE = "geometry-outside"
    CONFLICTING_EVIDENCE = "conflicting-evidence"
    MIXED_EVIDENCE = "mixed-evidence"


def firefox_late_quit_notice_refusal(evidence: LateQuitNoticeEvidence) -> str:
    return f"firefox-close-permission-before-dismissal-notification-additional-permission-{evidence.value}"


FIREFOX_CLOSE_ACTOR_DETAILS = (
    "generation", "window-focus", "tree-acquisition", "application-registration", "frame-caption",
    "application-name", "viewport", "native-topology", "tab-inventory", "tab-selection",
)
FIREFOX_CLOSE_ACTOR_REFUSALS = frozenset({
    *(firefox_quit_permission_refusal(stage, reason) for stage in QuitPermissionStage for reason in QuitPermissionReason),
    *(firefox_quit_notice_refusal(stage, scope, evidence) for stage in QuitPermissionStage
      for scope in QuitNoticeScope for evidence in QuitNoticeEvidence),
    *(firefox_late_quit_notice_refusal(evidence) for evidence in LateQuitNoticeEvidence),
    *(firefox_quit_choice_refusal(stage, reason) for stage in QuitChoiceStage for reason in QuitChoiceReason),
    "firefox-close-before-tab-row",
    *(f"firefox-close-after-tab-{detail}" for detail in
      ("set", "row", "visibility", "reduced-question", "reduced-unselected", "reduced-changed",
       "reduced-selected", "reduced-visible-showing", "reduced-visible", "reduced-showing",
       "second-inventory", "retirement-timeout")),
    "firefox-close-before-reactivation",
    *(f"firefox-close-before-panel-{detail}" for detail in
      ("permission", "identity", "surface", "fixture", "receipt", "dismissal", "reappearance")),
    *(f"firefox-close-before-panel-permission-{detail}" for detail in
      ("evidence", "live", "competing", "identity", "departure")),
    *(f"firefox-close-{phase}-{detail}" for phase in ("before", "after") for detail in FIREFOX_CLOSE_ACTOR_DETAILS),
})

FIREFOX_HANDOFF_REASONS = {
    **{f"firefox-close-before-{detail}": f"firefox-handoff-{detail}"
       for detail in (*FIREFOX_CLOSE_ACTOR_DETAILS, "tab-row", "panel-identity", "panel-surface",
                      "panel-fixture", "panel-receipt", "panel-dismissal", "panel-reappearance")},
    **{f"firefox-close-before-panel-permission{detail}": f"firefox-handoff-before-panel-permission{detail}"
       for detail in ("", "-evidence", "-live", "-competing", "-identity", "-departure")},
    "firefox-close-input": "firefox-handoff-input",
}
FIREFOX_HANDOFF_REASONS.update({
    reason: reason.replace("firefox-close-", "firefox-handoff-", 1)
    for stage in QuitPermissionStage
    for reason in (
        *(firefox_quit_permission_refusal(stage, detail) for detail in QuitPermissionReason),
        *(firefox_quit_notice_refusal(stage, scope, evidence)
          for scope in QuitNoticeScope for evidence in QuitNoticeEvidence),
    )
})
FIREFOX_HANDOFF_REFUSALS = frozenset({
    *FIREFOX_HANDOFF_REASONS.values(), "firefox-handoff-state", "firefox-handoff-surface",
})
FIREFOX_TERMINAL_CLOSE_REFUSALS = FIREFOX_CLOSE_ACTOR_REFUSALS | {
    "firefox-close", "firefox-close-browser", "firefox-close-panel", "firefox-close-question",
    "firefox-close-input", "firefox-close-deadline", "firefox-close-exit", "firefox-retirement",
}

FIREFOX_PICKER_FOCUS_DIAGNOSES = frozenset(
    f"firefox-file-picker-focus-{phase}-{predicate}"
    for phase in ("dialog", "location", "readback", "dismissal")
    for predicate in ("missing", "competing", "outside", "hidden", "initial", "partial", "chooser")
)

FIREFOX_PICKER_INCOMPLETE = frozenset(
    f"firefox-file-picker-{phase}-incomplete" for phase in ("opening", "location", "readback", "dismissal")
)

FIREFOX_FAILURES = {
    *FIREFOX_PENDING_OFFER, *FIREFOX_PAIRED_OFFER_DISPUTES, *FIREFOX_PERMISSION_MENU_REFUSALS,
    *FIREFOX_PERMISSION_CHOICE_REFUSALS, FIREFOX_PERMISSION_CHOICE_TIMEOUT, *FIREFOX_PERMISSION_REQUEST_REFUSALS,
    *FIREFOX_PREOPEN, *FIREFOX_RETURN_MENU, *FIREFOX_TERMINAL_CLOSE_REFUSALS, *FIREFOX_HANDOFF_REFUSALS,
    *FIREFOX_FIXTURE_NATIVE,
    "firefox-start", "firefox-window-identity", "firefox-accessibility", "firefox-addon-load",
    "firefox-file-picker", "firefox-file-picker-dialog", "firefox-file-picker-owner",
    "firefox-file-picker-presentation-owner", "firefox-file-picker-dialog-owner",
    "firefox-file-picker-location-owner", "firefox-file-picker-readback-owner",
    "firefox-file-picker-dismissal-owner",
    "firefox-file-picker-accessible", "firefox-file-picker-shape", "firefox-file-picker-focus",
    *FIREFOX_PICKER_INCOMPLETE, *FIREFOX_PICKER_FOCUS_DIAGNOSES,
    "firefox-file-picker-registry", "firefox-file-picker-roots", "firefox-file-picker-incomplete",
    "firefox-file-picker-caption",
    "firefox-file-picker-caption-x-property", "firefox-file-picker-caption-x-conflict",
    "firefox-file-picker-caption-window-changed", "firefox-file-picker-caption-window-conflict",
    "firefox-file-picker-caption-outer-conflict", "firefox-file-picker-caption-inner",
    "firefox-file-picker-caption-missing", "firefox-file-picker-caption-unknown",
    "firefox-file-picker-caption-extended", "firefox-file-picker-caption-changed",
    "firefox-file-picker-location", "firefox-file-picker-readback",
    "firefox-file-picker-dismissal", "firefox-fixture", "firefox-toolbar", "firefox-unread",
    "firefox-listing-mismatch", "firefox-permission-prompt", "firefox-permission-denied",
    "firefox-permission-prompt-present", "firefox-permission-prompt-unsettled", "firefox-permission-prompt-stale",
    "firefox-permission-offer-ambiguous", "firefox-permission-offer-changed", "firefox-permission-popup-absent", "firefox-permission-off",
    "firefox-permission-checking", "firefox-permission-unavailable", "firefox-permission-allowed-offscreen",
    "firefox-permission-unread-incomplete", "firefox-permission-evidence", "firefox-permission-conflict",
    "firefox-focus", "firefox-destination", "firefox-duplicate-send", "firefox-unconfirmed-send",
    "firefox-close", "firefox-close-browser", "firefox-close-panel", "firefox-close-question",
    "firefox-close-input", "firefox-close-deadline", "firefox-close-exit",
    "firefox-retirement",
}

FIREFOX_PREPARE_STAGES = {
    'firefox-prepare-focus': 'linked-to-earlier-goal',
    'firefox-original-editor': 'firefox-prepare-focused',
    'firefox-original-editor-reader-unavailable': 'firefox-prepare-focused',
    'firefox-original-editor-reader-retirement': 'firefox-prepare-focused',
    'firefox-listing-return': 'firefox-original-editor-opened',
    **{f'goal-reopen-{stage}-{condition}': 'newer-goal-empty'
       for stage in ('initial', 'final')
       for condition in ('goal-group', 'button', 'collapsed', 'prepare', 'facts',
                         'title', 'employer', 'address', 'excerpt', 'capture', 'source')},
    **{f'goal-reopen-{stage}': 'newer-goal-empty' for stage in (
        'ready', 'focus', 'activate', 'opened', 'title', 'employer', 'address', 'excerpt', 'capture', 'source',
    )},
}
FIREFOX_VISIT = (
    'ordinary-account', 'installed-package', 'empty-workspace', 'firefox-assets-verified',
    'first-window', 'two-goals-created', 'first-window-closed', 'fresh-goals-verified',
    'native-pairing-verified', 'fixture-ready', 'second-window',
    *FIREFOX_STEPS[:-1], 'waiting-item-reviewed', 'deferred-with-focus', 'second-window-closed',
    'first-records-verified', 'third-window', 'pending-after-restart', 'linked-to-earlier-goal',
    'firefox-prepare-focused', 'firefox-original-editor-opened', 'firefox-listing-returned',
    'third-window-closed', 'only-owner-changed', 'fourth-window', 'newer-goal-empty',
    'original-listing-reopened', 'fourth-window-closed', 'original-records-unchanged',
    FIREFOX_STEPS[-1], 'fixture-retired', 'pairing-removed', 'scope-retired',
)
FIREFOX_FAILURES.update(FAILURES | set(FIREFOX_PREPARE_STAGES) | {
    'firefox-assets', 'firefox-native-conflict', 'firefox-pairing-cleanup',
    'firefox-capture-time', 'firefox-operation', 'firefox-exchange', 'firefox-assignment',
    'firefox-goal-identity', 'firefox-side-effect', 'firefox-existing-listing',
    'firefox-records', 'firefox-fixture-cleanup', 'inbox-defer', 'goal-reopen',
})


ATTACHMENT_SCHEMA = 'installed-browser-attachments-v1'
ATTACHMENT_VISIT = (
    'attachment-goal-reopened', 'attachment-listing-still-selected', 'attachment-original-packet-reopened',
    'attachment-word-pair-matched', 'attachment-session-choice-offered', 'attachment-session-pair-confirmed',
    'attachment-no-account',
)
ATTACHMENT_STEPS = (*DOCUMENT_STEPS[:-1], 'third-window', *ATTACHMENT_VISIT, 'third-window-closed',
                    'original-selection-and-files-verified', 'scope-retired')
ATTACHMENT_FAILURES = DOCUMENT_FAILURES | {
    'attachment-input', 'attachment-history', 'attachment-identity', 'attachment-word-pair', 'attachment-file-size',
    'attachment-digest-control', 'attachment-file-digest', 'attachment-session-offer',
    'attachment-session-confirmation', 'attachment-session-files', 'attachment-no-account',
}


FIRST_FACT_ATTACHMENT_SCHEMA = 'installed-browser-first-fact-attachments-v1'
FIRST_FACT_PREPARE = (*PREPARE_STEPS[1:5], 'agent-listing-selected', 'packet-opened',
                      *FIRST_FACT_VISIT, *PREPARE_STEPS[6:])
FIRST_FACT_REOPEN = ('other-goal-empty', 'goal-reopened', 'direct-original-packet-reopened',
                     'word-export-confirmed', 'direct-packet-returned', 'agent-listing-retained',
                     'original-assessment-reopened', 'original-packet-reopened', 'packet-returned-to-agent')
FIRST_FACT_ATTACHMENT_STEPS = (*STEPS[:6], *FIRST_FACT_PREPARE, 'first-window-closed', 'first-records-verified',
    'second-window', *FIRST_FACT_REOPEN, 'second-window-closed', 'original-records-and-word-pair-verified',
    'third-window', *ATTACHMENT_VISIT, 'third-window-closed', 'original-selection-and-files-verified', 'scope-retired')


LINKED_PREPARE_STAGES = {
    'linked-prepare-focus': 'second-capture-linked',
    'linked-original-editor': 'linked-prepare-focused',
    'linked-listing-return': 'linked-original-editor-opened',
}
LINKED_PREPARE_STEPS = ('linked-prepare-focused', 'linked-original-editor-opened', 'linked-listing-returned')
SEARCH_STEPS = (
    'saved-search-goal-reopened', 'saved-search-query-completed', 'saved-search-other-result-matched',
    'saved-search-other-returned', 'saved-search-original-result-matched', 'saved-search-original-packet-reopened',
    'saved-search-word-pair-matched', 'saved-search-version-returned', 'saved-search-listing-returned',
    'saved-search-results-returned', 'saved-search-goal-returned', 'saved-search-agent-selection-preserved',
)
SEARCH_FAILURES = {
    'saved-search-query', 'saved-search-result', 'saved-search-source', 'saved-search-packet',
    'saved-search-files', 'saved-search-return', 'saved-search-focus', 'saved-search-selection',
}


REVIEWED_WORD_STAGES = {
    **dict.fromkeys(REVIEWED_READER_FAILURES, 'saved-search-word-pair-matched'),
    'reviewed-word-origin': 'saved-search-word-pair-matched',
    'reviewed-word-digest-focus': 'saved-search-word-pair-matched',
    'reviewed-word-save-focus': 'saved-search-word-pair-matched',
    'reviewed-word-window': 'saved-search-word-pair-matched',
    'reviewed-word-tab': 'saved-search-word-pair-matched',
    'reviewed-word-save': 'saved-search-word-pair-matched',
    **dict.fromkeys(REVIEWED_FOLDER_FAILURES | {'reviewed-word-folder'}, 'reviewed-word-save-activated'),
}


FIRST_FACT_HANDBACK_SCHEMA = 'installed-browser-first-fact-attachment-handback-v1'
HANDBACK_VISIT = ('attachment-handback-focus', 'attachment-handback-version', 'attachment-handback-pair-matched',
                  'attachment-handback-returned')
FIRST_FACT_HANDBACK_STEPS = (*FIRST_FACT_ATTACHMENT_STEPS[:-3], *HANDBACK_VISIT, *FIRST_FACT_ATTACHMENT_STEPS[-3:])
HANDBACK_FAILURES = {'attachment-handback-focus', 'attachment-handback-version', 'attachment-handback-pair'}
CLOSE_FAILURES = {'window-close-timeout', 'window-close-exit', 'window-close-group', 'window-close-descendants',
                  'window-close-image'}


def contract(documents=False, attachments=False, first_fact_attachments=False,
             first_fact_attachment_handback=False, firefox_assets=None, saved_search=False,
             saved_search_word_export=False):
    packet_modes = (documents, attachments, first_fact_attachments, first_fact_attachment_handback, saved_search,
                    saved_search_word_export)
    require(all(type(mode) is bool for mode in packet_modes)
            and sum(packet_modes) + (firefox_assets is not None) <= 1)
    if firefox_assets is not None:
        return FIREFOX_SCHEMA, FIREFOX_VISIT, FIREFOX_FAILURES
    if saved_search_word_export:
        _, passive, failures = contract(False, False, saved_search=True)
        measured = passive.index('saved-search-word-pair-matched') + 1
        steps = (*passive[:measured], 'reviewed-word-save-activated', 'reviewed-word-folder-confirmed',
                 *passive[measured:-1], 'reviewed-word-files-verified', 'scope-retired')
        return 'installed-browser-saved-search-word-export-v1', steps, failures | set(REVIEWED_WORD_STAGES)
    if saved_search:
        _, handback, failures = contract(False, False, first_fact_attachment_handback=True)
        linked = handback.index('second-capture-linked') + 1
        steps = (*handback[:linked], *LINKED_PREPARE_STEPS, *handback[linked:-1],
                 'fourth-window', *SEARCH_STEPS, 'fourth-window-closed',
                 'saved-search-records-and-files-verified', 'scope-retired')
        return 'installed-browser-saved-search-return-v2', steps, failures | SEARCH_FAILURES | set(LINKED_PREPARE_STAGES)
    if first_fact_attachment_handback:
        return (FIRST_FACT_HANDBACK_SCHEMA, FIRST_FACT_HANDBACK_STEPS,
                (ATTACHMENT_FAILURES | FIRST_FACT_FAILURES | HANDBACK_FAILURES | CLOSE_FAILURES) - {'window-close'})
    if first_fact_attachments:
        return FIRST_FACT_ATTACHMENT_SCHEMA, FIRST_FACT_ATTACHMENT_STEPS, ATTACHMENT_FAILURES | FIRST_FACT_FAILURES
    if attachments:
        return ATTACHMENT_SCHEMA, ATTACHMENT_STEPS, ATTACHMENT_FAILURES
    if documents:
        return DOCUMENT_SCHEMA, DOCUMENT_STEPS, DOCUMENT_FAILURES
    return SCHEMA, STEPS, FAILURES


class CheckFailure(Exception):
    def __init__(self, reason):
        super().__init__(reason)
        self.reason = reason


def require(condition, reason='native-state'):
    if not condition:
        raise CheckFailure(reason)


def exact_hex(value, length):
    return isinstance(value, str) and re.fullmatch(rf'[a-f0-9]{{{length}}}', value) is not None


def sha(data):
    return hashlib.sha256(data).hexdigest()


def private_object(path, directory):
    info = path.lstat()
    require(info.st_uid == os.geteuid() and stat.S_IMODE(info.st_mode) == (0o700 if directory else 0o600))
    if directory:
        require(stat.S_ISDIR(info.st_mode))
    else:
        require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1 and info.st_size <= 32 * 1024 * 1024)
    return info


def registered_home():
    account = pwd.getpwuid(os.geteuid())
    home = Path(account.pw_dir)
    require(os.getuid() == os.geteuid() != 0 and os.getegid() == account.pw_gid
            and account.pw_name == 'kareero-inbox-check' and account.pw_shell == '/usr/sbin/nologin'
            and str(home) == os.environ.get('HOME'), 'account-preflight')
    require(home.name == 'home' and home.parent.parent == Path('/var/lib')
            and re.fullmatch(r'kareero-inbox\.[a-zA-Z0-9]{10}', home.parent.name), 'account-preflight')
    require(home.resolve() == home and private_object(home, True), 'account-preflight')
    for ancestor in home.parents:
        info = ancestor.lstat()
        require(stat.S_ISDIR(info.st_mode) and info.st_uid == 0 and not info.st_mode & 0o022
                and os.access(ancestor, os.R_OK | os.X_OK), 'account-preflight')
    return home


def account_preflight():
    home = registered_home()
    require(socket.if_nameindex() == [(1, 'lo')] and not any(key.startswith('WEBKIT_DISABLE_') for key in os.environ),
            'account-preflight')
    paths = {'XDG_DATA_HOME': home / '.local/share', 'XDG_CONFIG_HOME': home / 'config',
             'XDG_CACHE_HOME': home / 'cache', 'XDG_STATE_HOME': home / 'state', 'XDG_RUNTIME_DIR': home / 'runtime'}
    for key, path in paths.items():
        require(os.environ.get(key) == str(path) and path.resolve() == path, 'account-preflight')
        private_object(path, True)
    require('CHROME_CONFIG_HOME' not in os.environ and 'CHROME_USER_DATA_DIR' not in os.environ, 'account-preflight')
    return home


def command(args):
    """The known package's short diagnostics never enter the public result."""
    deadline = time.monotonic() + 30
    process = subprocess.Popen(args, stdin=subprocess.DEVNULL, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
    try:
        with closing(process.stdout), selectors.DefaultSelector() as selector:
            selector.register(process.stdout, selectors.EVENT_READ)
            result = bytearray()
            while True:
                remaining = deadline - time.monotonic()
                require(remaining > 0 and selector.select(remaining), 'package-verification')
                block = os.read(process.stdout.fileno(), min(4096, MAX_OUTPUT + 1 - len(result)))
                if not block:
                    break
                result.extend(block)
                require(len(result) <= MAX_OUTPUT, 'package-verification')
            require(process.wait(timeout=max(0.01, deadline - time.monotonic())) == 0, 'package-verification')
            return bytes(result)
    finally:
        if process.poll() is None:
            process.kill()
            process.wait(timeout=3)


def file_identity(info):
    return (info.st_dev, info.st_ino, info.st_mode, info.st_uid, info.st_nlink, info.st_size,
            info.st_mtime_ns, info.st_ctime_ns)


@contextmanager
def bound_file(path, limit):
    with os.fdopen(os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK), 'rb') as stream:
        before = os.fstat(stream.fileno())
        require(stat.S_ISREG(before.st_mode) and before.st_nlink == 1 and 0 < before.st_size <= limit,
                'package-verification')
        yield stream, before
        require(file_identity(before) == file_identity(os.fstat(stream.fileno())) == file_identity(path.lstat()),
                'package-verification')


def bounded_bytes(path, limit):
    with bound_file(path, limit) as (stream, info):
        data = stream.read(limit + 1)
        require(len(data) == info.st_size, 'package-verification')
        return data


def archive_identity(path):
    with bound_file(path, MAX_ARCHIVE) as (stream, info):
        digest = hashlib.sha256()
        count = 0
        for block in iter(lambda: stream.read(1024 * 1024), b''):
            count += len(block)
            require(count <= info.st_size, 'package-verification')
            digest.update(block)
        require(count == info.st_size, 'package-verification')
        return {'sha256': digest.hexdigest(), 'bytes': count}


def install_package(args, home, pins):
    package = args.archive
    receipt = read_json(bounded_bytes(args.package_receipt, 256 * 1024))
    require(receipt['schema'] == 'current-linux-package-v1' and receipt['outcome'] == 'PASS'
            and receipt['sourceRevision'] == pins['sourceRevision'] and receipt['tree'] == pins['tree']
            and receipt['platform'] == 'linux-x86_64' and receipt['variant'] == 'default', 'package-verification')
    require(archive_identity(package) == receipt['archive'] and receipt['archive']['sha256'] == pins['archiveSha256'],
            'package-verification')
    extracted = home / 'extracted'
    require(unpack(package, extracted) == pins['sourceRevision'] and archive_identity(package) == receipt['archive'],
            'package-verification')
    raw = {name: bounded_bytes(extracted / name, MAX_MEMBER) for name in MEMBERS}
    require(read_json(raw['SOURCE.json'])['tree'] == pins['tree'], 'package-verification')
    require(all(identity(raw[name]) == {key: receipt['members'][name][key] for key in ('bytes', 'sha256')}
                for name in MEMBERS) and sha(raw['kareero']) == pins['desktopSha256']
            and sha(raw['kareero-listing-host']) == pins['receiverSha256'], 'package-verification')
    status = read_json(command([extracted / 'linux_install.py', 'install']))
    observed = inspect_install(status, home, pins['sourceRevision'], raw)
    shutil.rmtree(extracted)
    manager = home / '.local/bin/kareero-distribution'
    launcher = home / '.local/bin/kareero'
    require(read_json(command([manager, 'status'])) == status and
            inspect_install(status, home, pins['sourceRevision'], raw) == observed, 'package-verification')
    require(command([launcher, '--check-linux-package']).decode().strip() == pins['sourceRevision'] + ' default',
            'package-verification')
    receiver = Path(status['receiver'])
    require(receiver.resolve(strict=True) == receiver and sha(bounded_bytes(receiver, MAX_MEMBER)) == pins['receiverSha256']
            and sha(bounded_bytes(launcher.resolve(strict=True), MAX_MEMBER)) == pins['desktopSha256'], 'package-verification')
    return launcher, receiver


@contextmanager
def result_directory(home):
    fd = os.open(home, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        info = os.fstat(fd)
        require(info.st_uid == os.geteuid() and stat.S_IMODE(info.st_mode) == 0o700, 'account-preflight')
        yield fd
    finally:
        os.close(fd)


def write_private_result(home, receipt):
    data = json.dumps(receipt, sort_keys=True).encode('utf-8') + b'\n'
    require(len(data) <= MAX_OUTPUT)
    with result_directory(home) as directory:
        fd = os.open(RESULT_NAME, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600, dir_fd=directory)
        with os.fdopen(fd, 'wb') as file:
            file.write(data)
            file.flush()
            os.fsync(file.fileno())
        os.fsync(directory)


def read_private_result(home):
    with result_directory(home) as directory:
        fd = os.open(RESULT_NAME, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=directory)
        with os.fdopen(fd, 'rb') as file:
            before = os.fstat(file.fileno())
            require(stat.S_ISREG(before.st_mode) and before.st_uid == os.geteuid()
                    and stat.S_IMODE(before.st_mode) == 0o600 and before.st_nlink == 1
                    and 0 < before.st_size <= MAX_OUTPUT)
            data = file.read(MAX_OUTPUT + 1)
            named = os.stat(RESULT_NAME, dir_fd=directory, follow_symlinks=False)
            require(len(data) == before.st_size and file_identity(before) == file_identity(os.fstat(file.fileno()))
                    == file_identity(named))
        return read_json(data)


def new_receipt(pins, *, documents=False, attachments=False, first_fact_attachments=False,
                first_fact_attachment_handback=False, firefox_assets=None, saved_search=False,
                saved_search_word_export=False):
    schema, _, _ = contract(documents, attachments, first_fact_attachments,
                            first_fact_attachment_handback, firefox_assets, saved_search, saved_search_word_export)
    result = {'schema': schema, 'package': dict(pins), 'outcome': 'FAIL', 'reason': 'unexpected-failure',
              'observations': [], 'viewports': [], 'recordsSha256': None}
    if firefox_assets is not None:
        result.update(browser=dict(firefox_assets), permissionReturn=None)
    return result


def firefox_pregrant_diagnostic(reason, observations, permission_return):
    return (observations[-1:] == ['firefox-listing-reviewed'] and permission_return is None
            and isinstance(reason, str)
            and (reason in FIREFOX_PERMISSION_MENU_ACTION_DIAGNOSTICS or paired_diagnostic_reason(reason)))


def checked_result(data, pins, status, *, documents=False, attachments=False, first_fact_attachments=False,
                   first_fact_attachment_handback=False, firefox_assets=None, saved_search=False,
                   saved_search_word_export=False):
    options = dict(documents=documents, attachments=attachments, first_fact_attachments=first_fact_attachments,
                   first_fact_attachment_handback=first_fact_attachment_handback, firefox_assets=firefox_assets,
                   saved_search=saved_search, saved_search_word_export=saved_search_word_export)
    try:
        schema, required, failures = contract(**options)
    except CheckFailure:
        return None
    windows = ('first-window', 'second-window', 'third-window')
    if firefox_assets is not None:
        from installed_firefox_assets import parse_assets
        if not isinstance(data, dict) or data.get('browser') != firefox_assets:
            return None
        try:
            if parse_assets(json.dumps(firefox_assets)) != firefox_assets:
                return None
        except (CheckFailure, ValueError, TypeError):
            return None
        windows += ('fourth-window',)
    elif saved_search or saved_search_word_export:
        windows += ('fourth-window',)
    expected = new_receipt(pins, **options)
    if (type(status) is not int or status != 0 or not isinstance(data, dict) or set(data) != set(expected)
            or set(pins) != set(PIN_LENGTHS) or data['package'] != pins
            or not all(exact_hex(pins[k], length) for k, length in PIN_LENGTHS.items()) or data['schema'] != schema):
        return None
    steps, views, digest = data['observations'], data['viewports'], data['recordsSha256']
    if not isinstance(steps, list) or steps != list(required[:len(steps)]):
        return None
    if firefox_assets is not None:
        if (isinstance(data['reason'], str) and data['reason'] in FIREFOX_PENDING_OFFER
                and (not steps or steps[-1] != 'firefox-listing-reviewed')):
            return None
        if (isinstance(data['reason'], str) and data['reason'] in FIREFOX_PAIRED_OFFER_DISPUTES
                and (not steps or steps[-1] not in ('firefox-listing-reviewed', 'firefox-native-grant-observed',
                                                   'firefox-local-delivery-allowed'))):
            return None
        if (isinstance(data['reason'], str) and data['reason'] in (
                FIREFOX_PERMISSION_MENU_REFUSALS | FIREFOX_PERMISSION_CHOICE_REFUSALS)
                and steps[-1:] not in (['firefox-listing-reviewed'], ['firefox-native-grant-observed'])):
            return None
        if (isinstance(data['reason'], str) and data['reason'] in FIREFOX_PERMISSION_REQUEST_REFUSALS
                and steps[-1:] != ['firefox-listing-reviewed']):
            return None
        if data['reason'] in (FIREFOX_PERMISSION_CHOICE_TIMEOUT, FIREFOX_PERMISSION_CHOICE_PREFIX + "focus"):
            if steps[-1:] != ['firefox-listing-reviewed']:
                return None
        if (isinstance(data['reason'], str) and data['reason'] in FIREFOX_PREOPEN
                and (not steps or steps[-1] != 'firefox-fixture-opened')):
            return None
        if (isinstance(data['reason'], str) and data['reason'] in FIREFOX_RETURN_MENU
                and (not steps or steps[-1] != 'firefox-native-grant-observed')):
            return None
        if (isinstance(data['reason'], str) and data['reason'] in (FIREFOX_PICKER_INCOMPLETE | FIREFOX_PICKER_FOCUS_DIAGNOSES)
                and steps[-1:] != ['firefox-opened']):
            return None
        if (isinstance(data['reason'], str) and data['reason'] in FIREFOX_FIXTURE_NATIVE
                and (not steps or steps[-1] != 'firefox-paired-addon-loaded')):
            return None
        if (isinstance(data['reason'], str) and data['reason'] in FIREFOX_TERMINAL_CLOSE_REFUSALS
                and steps[-1:] != ['original-records-unchanged']):
            return None
        at_handoff = steps[-1:] == ['firefox-receipt-confirmed']
        handoff_failure = isinstance(data['reason'], str) and data['reason'] in FIREFOX_HANDOFF_REFUSALS
        if at_handoff != handoff_failure:
            return None
        track = data['permissionReturn']
        if 'firefox-local-delivery-allowed' in steps:
            if track not in ('retained', 'fresh-read'):
                return None
        elif track is not None:
            return None
    if not isinstance(views, list) or len(views) != sum(s in steps for s in windows):
        return None
    if not all(isinstance(v, dict) and set(v) == {'width', 'height'} and all(type(n) is int for n in v.values())
               and 600 <= v['width'] <= 1280 and 480 <= v['height'] <= 800 for v in views):
        return None
    if schema != SCHEMA and any(v != {'width': 960, 'height': 700} for v in views):
        return None
    if 'first-records-verified' in steps:
        if not exact_hex(digest, 64):
            return None
    elif digest is not None:
        return None
    if data['outcome'] == 'PASS':
        return data if steps == list(required) and data['reason'] == 'complete' else None
    if (saved_search or saved_search_word_export) and isinstance(data['reason'], str) and data['reason'].startswith('saved-search-'):
        if 'fourth-window' not in steps or 'fourth-window-closed' in steps:
            return None
    pregrant_diagnostic = (firefox_assets is not None
                           and firefox_pregrant_diagnostic(data['reason'], steps, data['permissionReturn']))
    if (data['outcome'] == 'FAIL' and isinstance(data['reason'], str)
            and (data['reason'] in failures or pregrant_diagnostic)
            and len(steps) < len(required)
            and (data['reason'] not in REVIEWED_WORD_STAGES or steps[-1:] == [REVIEWED_WORD_STAGES[data['reason']]])
            and (data['reason'] not in LINKED_PREPARE_STAGES or steps[-1:] == [LINKED_PREPARE_STAGES[data['reason']]])
            and (data['reason'] not in FIREFOX_PREPARE_STAGES or steps[-1:] == [FIREFOX_PREPARE_STAGES[data['reason']]])
            and (data['reason'] not in FIRST_FACT_READER_FAILURES or steps[-1:] == ['fact-draft-entered'])
            and (data['reason'] not in CLOSE_FAILURES or steps[-1:] in (
                ['packet-returned'], ['packet-returned-to-agent'], ['attachment-handback-returned'],
                ['saved-search-agent-selection-preserved']))
            and (data['reason'] != 'attachment-handback-focus' or steps[-1:] in (
                ['attachment-no-account'], ['attachment-handback-pair-matched']))
            and (data['reason'] != 'attachment-handback-version' or steps[-1:] in (
                ['attachment-handback-focus'], ['attachment-handback-pair-matched']))
            and (data['reason'] != 'attachment-handback-pair' or steps[-1:] == ['attachment-handback-version'])):
        return data
    return None


def accepted(result):
    return result is not None and result['outcome'] == 'PASS'


def verify_observed_snapshot(saved, selected, when, reason='native-state'):
    require(isinstance(when, str) and saved.selected_vacancy == selected.vacancy_id
            and saved.assessment_time == when, reason)


def native_reason(error, fallback):
    reason = error.args[0] if len(error.args) == 1 else None
    if reason in ('unexpected-application-effect', 'unexpected-application-history-recovery',
                  'agent-session-effect-or-identity-mismatch'):
        return 'application-effect'
    return reason if isinstance(reason, str) and reason in FAILURES else fallback


def prove_documents(desktop, receiver, workspace, receipt, *, attachments=False, first_fact_attachments=False,
                    first_fact_attachment_handback=False,
                    saved_search=False, saved_search_word_export=False):
    from installed_capture_records import confirm_export, snapshot
    from installed_capture_window import prepare, reopen
    from installed_inbox_receipts import A, B, VerificationError

    observed = receipt['observations']
    search = saved_search or saved_search_word_export
    handback = first_fact_attachment_handback or search
    options = {'first_fact': True} if first_fact_attachments or handback else {}
    prepare_options = {**options, 'saved_search': True} if search else options
    close_options = {'qualified': True} if handback else {}
    handback_options = {'handback': True} if handback else {}
    try:
        with desktop.launch() as first_window:
            receipt['viewports'].append(first_window.viewport)
            observed.append('first-window')
            first, second, assessment, packet = prepare(first_window, receiver, observed.append, **prepare_options)
            require(first.posting == A and second.posting == B, 'native-admission')
            checks = tuple(receiver.checks)
            require([item.operation_id for item in checks] == [first.operation_id, first.operation_id,
                    second.operation_id, second.operation_id], 'receiver-exchange-ledger-mismatch')
            first_window.close(**close_options)
        observed.append('first-window-closed')
        saved = snapshot(workspace, first, second, checks=checks,
                         assessment_saved_at=assessment, packet_saved_at=packet, **options)
        verify_observed_snapshot(saved, second, assessment)
        require(saved.packet_version == 1 and saved.packet_time == packet, 'packet-time-mismatch')
        receipt['recordsSha256'] = saved.retained_digest
        observed.append('first-records-verified')

        with desktop.launch() as second_window:
            receipt['viewports'].append(second_window.viewport)
            observed.append('second-window')
            seen, reopened = reopen(second_window, first, second, assessment, packet, observed.append, **options)
            require(seen == assessment and reopened == packet, 'visible-saved-time-mismatch')
            second_window.close(**close_options)
        require(len(desktop.past_processes) == 2, 'window-identity')
        observed.append('second-window-closed')
        require(tuple(receiver.checks) == checks, 'receiver-exchange-ledger-mismatch')
        confirm_export(workspace, first, second, saved, checks=checks,
                       assessment_saved_at=seen, packet_saved_at=reopened, **options)
        observed.append('original-records-and-word-pair-verified')

        if attachments or first_fact_attachments or handback:
            from installed_capture_records import confirm_selection, verified_exports
            from installed_capture_window import review_attachments

            files, identity = verified_exports(workspace, saved)
            with desktop.launch() as third_window:
                receipt['viewports'].append(third_window.viewport)
                observed.append('third-window')
                review_attachments(third_window, first, second, saved, files, observed.append, **handback_options)
                third_window.close(**close_options)
            require(len(desktop.past_processes) == 3, 'window-identity')
            observed.append('third-window-closed')
            require(tuple(receiver.checks) == checks, 'receiver-exchange-ledger-mismatch')
            before_search = confirm_selection(workspace, first, second, saved, files, checks=checks,
                                              export_identity=identity, assessment_saved_at=seen,
                                              packet_saved_at=reopened, **options)
            observed.append('original-selection-and-files-verified')
            if search:
                from installed_capture_records import confirm_after_search
                from installed_capture_window import review_saved_search

                with desktop.launch() as fourth_window:
                    receipt['viewports'].append(fourth_window.viewport)
                    observed.append('fourth-window')
                    visit = {'save_word_files': True} if saved_search_word_export else {}
                    folder = review_saved_search(fourth_window, first, second, saved, files, observed.append, **visit)
                    fourth_window.close(**close_options)
                require(len(desktop.past_processes) == 4, 'window-identity')
                observed.append('fourth-window-closed')
                require(tuple(receiver.checks) == checks, 'receiver-exchange-ledger-mismatch')
                disk = {'reviewed_folder': folder} if saved_search_word_export else {}
                confirm_after_search(workspace, first, second, saved, files, checks=checks, export_identity=identity,
                                     assessment_saved_at=seen, packet_saved_at=reopened, before_search=before_search,
                                     **options, **disk)
                observed.append('saved-search-records-and-files-verified')
                if saved_search_word_export:
                    observed.append('reviewed-word-files-verified')
    except VerificationError as failed:
        reason = failed.args[0] if len(failed.args) == 1 else None
        documents = not (attachments or first_fact_attachments or first_fact_attachment_handback or search)
        failures = contract(documents, attachments, first_fact_attachments, first_fact_attachment_handback,
                            saved_search=saved_search, saved_search_word_export=saved_search_word_export)[2]
        if not isinstance(reason, str) or reason not in failures:
            reason = native_reason(failed, 'capture-native-state-unconfirmed')
        raise CheckFailure(reason) from None


def prove_route(args, pins, receipt):
    from installed_desktop_window import Desktop

    observed = receipt['observations']
    home = account_preflight()
    observed.append('ordinary-account')
    try:
        launcher, installed_receiver = install_package(args, home, pins)
    except Exception:
        raise CheckFailure('package-verification') from None
    observed.append('installed-package')
    workspace = Path(os.environ['XDG_DATA_HOME']) / APPLICATION
    config = Path(os.environ['XDG_CONFIG_HOME']) / APPLICATION
    require(not os.path.lexists(config) and not os.path.lexists(workspace), 'occupied-workspace')
    observed.append('empty-workspace')
    if args.firefox_assets is not None:
        from installed_firefox_assets import verify_staged
        from installed_firefox_visit import prove_firefox
        stage = Path(__file__).resolve(strict=True).parent
        verify_staged(stage, args.firefox, args.firefox_assets)
        observed.append('firefox-assets-verified')
        with Desktop(launcher, pins['desktopSha256']) as desktop:
            prove_firefox(desktop, stage, args.firefox, home, workspace, receipt)
        observed.append('scope-retired')
        receipt.update(outcome='PASS', reason='complete')
        return

    from installed_inbox_receipts import A, B, CRITERION, GOAL, OTHER_GOAL, Receiver, VerificationError, snapshot
    from installed_inbox_window import prepare, reopen

    try:
        receiver = Receiver(installed_receiver, os.environ)
        require(receiver.data == workspace, 'native-pairing')
        receiver.pair(installed_receiver.parent / 'pair_listing_browser.py')
        require(sha(bounded_bytes(receiver.paired, MAX_MEMBER)) == pins['receiverSha256'], 'native-pairing')
    except VerificationError as failed:
        raise CheckFailure(native_reason(failed, 'native-pairing')) from None
    observed.append('native-pairing-verified')
    try:
        receiver.probe()
    except VerificationError as failed:
        raise CheckFailure(native_reason(failed, 'native-support')) from None
    observed.append('support-without-inbox')

    first_fact_attachments = getattr(args, "first_fact_attachments", False)
    first_fact_attachment_handback = getattr(args, "first_fact_attachment_handback", False)
    saved_search = getattr(args, "saved_search", False)
    export = getattr(args, "saved_search_word_export", False)
    if args.documents or args.attachments or first_fact_attachments or first_fact_attachment_handback or saved_search or export:
        with Desktop(launcher, pins['desktopSha256']) as desktop:
            prove_documents(desktop, receiver, workspace, receipt, attachments=args.attachments,
                            first_fact_attachments=first_fact_attachments,
                            first_fact_attachment_handback=first_fact_attachment_handback, saved_search=saved_search,
                            saved_search_word_export=export)
        observed.append('scope-retired')
        receipt.update(outcome='PASS', reason='complete')
        return

    def cold_snapshot(first, second, checks, failure):
        try:
            return snapshot(workspace, first, second, GOAL, OTHER_GOAL, CRITERION, checks=checks)
        except VerificationError as failed:
            raise CheckFailure(native_reason(failed, failure)) from None

    with Desktop(launcher, pins['desktopSha256']) as desktop:
        with desktop.launch() as first_window:
            receipt['viewports'].append(first_window.viewport)
            observed.append('first-window')
            try:
                first, second, when = prepare(first_window, receiver)
            except VerificationError as failed:
                raise CheckFailure(native_reason(failed, 'native-admission')) from None
            require(first.posting == A and second.posting == B, 'native-admission')
            checks = receiver.checks
            require([item.operation_id for item in checks] == [first.operation_id, first.operation_id,
                    second.operation_id, second.operation_id], 'receiver-exchange-ledger-mismatch')
            observed.append('both-receipts-linked-and-assessment-selected')
            first_window.close()
        observed.append('first-window-closed')
        saved = cold_snapshot(first, second, checks, 'native-state')
        verify_observed_snapshot(saved, second, when)
        receipt['recordsSha256'] = saved.retained_digest
        observed.append('first-records-verified')
        with desktop.launch() as second_window:
            receipt['viewports'].append(second_window.viewport)
            observed.append('second-window')
            reopened_time = reopen(second_window, first, second)
            verify_observed_snapshot(saved, second, reopened_time, 'record-drift')
            observed.append('original-assessment-reopened')
            second_window.close()
        require(len(desktop.past_processes) == 2, 'window-identity')
        observed.append('second-window-closed')
        require(receiver.checks == checks and cold_snapshot(first, second, checks, 'record-drift') == saved,
                'record-drift')
        observed.append('original-records-unchanged')
    observed.append('scope-retired')
    receipt.update(outcome='PASS', reason='complete')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    for name in PIN_LENGTHS:
        parser.add_argument('--' + name, required=True)
    route = parser.add_mutually_exclusive_group()
    route.add_argument('--documents', action='store_true')
    route.add_argument('--attachments', action='store_true')
    route.add_argument('--first-fact-attachments', action='store_true')
    route.add_argument('--first-fact-attachment-handback', action='store_true')
    route.add_argument('--firefox-assets')
    route.add_argument('--saved-search', action='store_true')
    route.add_argument('--saved-search-word-export', action='store_true')
    sub = parser.add_subparsers(dest='action', required=True)
    run = sub.add_parser('run')
    run.add_argument('archive', type=Path)
    run.add_argument('package_receipt', type=Path)
    run.add_argument('--firefox', type=Path)
    sub.add_parser('recover')
    report = sub.add_parser('summarize')
    report.add_argument('result', type=Path)
    report.add_argument('status', type=int)
    args = parser.parse_args()
    pins = {name: getattr(args, name) for name in PIN_LENGTHS}
    if not all(exact_hex(pins[name], length) for name, length in PIN_LENGTHS.items()):
        return 2
    if args.action == 'run' and (args.firefox is None) != (args.firefox_assets is None):
        return 2
    if args.firefox_assets is not None:
        from installed_firefox_assets import parse_assets
        try:
            args.firefox_assets = parse_assets(args.firefox_assets)
        except CheckFailure:
            return 2
    options = dict(documents=args.documents, attachments=args.attachments, first_fact_attachments=args.first_fact_attachments,
                   first_fact_attachment_handback=args.first_fact_attachment_handback,
                   firefox_assets=args.firefox_assets, saved_search=args.saved_search,
                   saved_search_word_export=args.saved_search_word_export)
    _, _, failures = contract(**options)
    if args.action == 'summarize':
        result = None
        try:
            result = checked_result(read_json(bounded_bytes(args.result, MAX_OUTPUT)), pins, args.status, **options)
        except (ValueError, KeyError, TypeError, OSError, AssertionError, RuntimeError, CheckFailure):
            pass
        print(json.dumps(result or {'outcome': 'INCOMPLETE', 'reason': 'carrier-incomplete'}, sort_keys=True))
        return 0 if accepted(result) else 1
    if args.action == 'recover':
        try:
            result = checked_result(read_private_result(registered_home()), pins, 0, **options)
            require(result is not None)
            print(json.dumps(result, sort_keys=True))
            return 0
        except Exception:
            return 2
    receipt = new_receipt(pins, **options)
    try:
        prove_route(args, pins, receipt)
    except CheckFailure as failed:
        reason = failed.reason
        pregrant_diagnostic = (options['firefox_assets'] is not None and
                               firefox_pregrant_diagnostic(reason, receipt['observations'], receipt['permissionReturn']))
        receipt['reason'] = (reason if isinstance(reason, str) and (reason in failures or pregrant_diagnostic)
                             else 'unexpected-failure')
    except Exception:
        receipt['reason'] = 'unexpected-failure'
    try:
        require(checked_result(receipt, pins, 0, **options) is not None)
        write_private_result(registered_home(), receipt)
    except Exception:
        return 2
    return 0


if __name__ == '__main__':
    # The window driver must use the same CheckFailure type under the CLI.
    sys.modules['installed_inbox_check'] = sys.modules[__name__]
    sys.exit(main())
