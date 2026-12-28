"""Pin the installed Firefox observer independently of the product and workflow."""

import hashlib
import json
import os
from pathlib import Path
import re
import sys

from comparison_package import (
    BRANCH, LOCAL_BRANCH, PRODUCT_REVISION, PRODUCT_TREE, REPOSITORY, SHA,
    PackageFailure, archive_identity, checkout, need, regular,
)

LOCAL_OBSERVER = ("5e75e3ba2c198e1c26a0739071e7cb7dc5e576d5", "39c691e244fa564af1d733cf07cd4ca5ca2abb75")
OBSERVER = ("a811140ecf0c0f863f1bde70146cb324a4c82b8c", "e57a4b1b757eb59679a1403cd837152796134f72")
EXTENSION = ("3ccdd54e631a89442c4601f999b59ea28ff693dc", "6ab963d9530c9f3ca3464a1cf261f7f8958109c4")
WORKFLOW = ".github/workflows/linux-desktop.yml"
HERE = Path(__file__).resolve().parent
ORIGINAL = {
    "installed_webkit_bridge.py": "d286e3c0c3dfacdd78ff4f41cecc9b1f3a85f12d991978fcd9dc6bc26f328179",
    "installed_form_reader.py": "9e1445943b840677d1ce3f939f8b438e23f43929071a8d25422490f8bf2ed598",
    "installed_packet_question.py": "b72edda43d4ea06b1e59dbfa4cd9737f3f51f8a6cca16741eddc26b6e2b2f569",
    "installed_first_fact.py": "a3af99f34787adcdae256e3d1ec3986b872e5878e72cfd8e57a5aee6b1d93f42",
    "installed_inbox_check.py": "0ff98c43c90a0edc0a3656baf51998f979d02d03b5b5fcc63bec547ce1fb3f77",
    "installed_desktop_window.py": "417c78c5a6dcfaa1b94d4c189ab3137caf71fe2d8dd54b71f459563231ab114c",
    "installed_inbox_window.py": "32d306a483d7fa98b7b6d51e37dbb37fc0e0705d16552e2fdeefb554ceaf87b1",
    "installed_inbox_receipts.py": "75c7642a5bc18b7bee49ac205145af5b1bd9b9b30346612a249e3bf79e244490",
    "linux_package_smoke.py": "241ac7185bb7e5f61d07774e8cde2922b082b22a0d70d948c927c7b46a876724",
    "linux_installed.py": "4bea7cae3eaeef1762f958408b51a3691084d3435b3d600fa62040840930d504",
    "installed_firefox_assets.py": "2d8d9938fb93f0e3d37030e57dddeab73fd22eabc3d93a92a142a494d40b99c4",
    "installed_firefox_listing.py": "48ca6a76269bf81075121fb8420e7718a2b5d3a8246f26050f5b470118d8d9a5",
    "installed_firefox_popup.py": "f7e13e89c76acefa233bbced50d07ce53854c1f1dca061c1a1f7bf9c3b5ff0d7",
    "installed_firefox_visit.py": "03c4f0c69757b0d05f0f9fcdfad99f10203721ba10cd9709cdc2fd7c596218d9",
    "run_installed_inbox.sh": "5ed8c179c5664a341f3bedcef8bc3c494eae0b90b44834f5b2e7d3163c4f4bfa"
}
REVISED = {
    "installed_firefox_popup.py": "702b2a512ea4e6dca4b7a4587ae6bc95c78592ba0d7985eb76c9cce15e680e38",
    "installed_inbox_check.py": "f560df2557d8371f0ca8132298f3bedd8b9bb37feca38dc545b71519e7deafe4",
    "installed_desktop_window.py": "afe3bbbb30af20d63ec2beaee44a6a85bc9816bcfb3ead464c52fe399c5d2bea",
    "run_installed_inbox.sh": "f49316a2ee3f2930023b22d6e4f051c2e0cb88b5a9b0975eb773aa0d6392c2be"
}
JOURNEY = "c3ccab3a6ef4b759876dff93da523d88fbb4ec5490452fd5a6040a97840b99de"
PRESENTATION = "84c71ec64ba7c9e0436599a2f03dc73b49882cac6f64cec098e65ccc7b81139e"
EXPECTED = {**ORIGINAL, **REVISED, "today_journey.py": JOURNEY, "question_presentation.py": PRESENTATION}

# These are the only edits to the private copy of the frozen test sources.
# Keep the original browser session, physical input and cold record checks intact.
CHANGES = {
    "installed_firefox_popup.py": (
        ('''    if bound:
        require_picker_focus(not any("FOCUSED" in row["states"] and row["path"] != root["path"]
                                     and not descends(row, root) for row in native_rows), "outside")
    if focused:
        require_picker_focus(VISIBLE <= focused[0]["states"], "hidden")
        require_picker_focus(inner is None or picker_descendant(focused[0], inner), "outside")''',
         '''    if bound:
        require_picker_focus(not any("FOCUSED" in row["states"] and row["path"] != root["path"]
                                     and not descends(row, root) for row in native_rows), "outside-outer")
    if focused:
        require_picker_focus(VISIBLE <= focused[0]["states"], "hidden")
        if inner is not None and not picker_descendant(focused[0], inner):
            raise PickerFocusFailure("outer-root" if focused[0] is root else
                                     "inner-root" if focused[0] is inner else "outer-descendant")'''),
        ('                raise CheckFailure(f"{PICKER_FOCUS}-{stage}-{failed.predicate}") from None',
         '''                predicate = failed.predicate
                if stage != "dialog" and predicate in ("outside-outer", "outer-root", "inner-root", "outer-descendant"):
                    predicate = "outside"
                raise CheckFailure(f"{PICKER_FOCUS}-{stage}-{predicate}") from None'''),
        ('        self.send_started = False', '''        self.shared_notice = None
        self.question_cleanup_failed = False
        self.send_started = False'''),
        ('                    raise CheckFailure(firefox_late_quit_notice_refusal(detail))',
         '''                    if detail is LateQuitNoticeEvidence.SHARED_MARKUP:
                        from today_journey import shared_notice_detail
                        self.shared_notice = "ambiguous"
                        try:
                            self.shared_notice = shared_notice_detail(chrome, unknown, viewport)
                        except (KeyError, TypeError, ValueError, AttributeError):
                            self.shared_notice = "ambiguous"
                    raise CheckFailure(firefox_late_quit_notice_refusal(detail))'''),
        ('    def grant_native_offer(self, original, stamp):\n        reason = "firefox-permission-prompt"',
         '    def focus_review_choice(self, original, stamp, presentation=None):'),
        ('    def key(self, key, reason):', '    def key(self, key, reason, *, before_input=None):'),
        ('        input_command("xdotool", "key", "--clearmodifiers", key, reason=reason)',
         '''        if before_input is not None:
            before_input()
        input_command("xdotool", "key", "--clearmodifiers", key, reason=reason)'''),
        ('''        self.permission_request_started = True
        self.key("Return", reason)
        deadline = time.monotonic() + 15
        try:
            offer = self.wait_permission_offer(deadline)''',
         '''        if presentation is not None:
            presentation.request_deadline = deadline
        return final

    def grant_native_offer(self, original, stamp):
        from question_presentation import QuestionPresentation
        reason = "firefox-permission-prompt"
        require(self.preopen_notification is not None and self.preopen_tree is not None,
                "firefox-permission-pre-request-notification")
        presentation = QuestionPresentation(self)
        try:
            with presentation.listen():
                self.focus_review_choice(original, stamp, presentation)
                self.permission_request_started = True
                self.key("Return", reason, before_input=presentation.arm)
                deadline = time.monotonic() + 15
                presentation.wait(deadline)
                offer = self.wait_permission_offer(deadline, presentation)
                presentation.check(deadline)
            require(time.monotonic() < deadline, "firefox-permission-request-presentation-timeout")'''),
        ('            if failed.reason != PERMISSION_OFFER_CHANGED:\n                raise\n            reason = "firefox-permission-request-offer-changed"',
         '            if failed.reason != PERMISSION_OFFER_CHANGED or not self.permission_request_started:\n                raise\n            reason = "firefox-permission-request-offer-changed"'),
        ('    def wait_permission_offer(self, deadline):', '    def wait_permission_offer(self, deadline, presentation):'),
        ('            state, offer = self.observe_permission()',
         '''            presentation.check(deadline)
            rows = self.permission_snapshot()
            state, offer = self.observe_permission(rows)
            if state in ("absent", PERMISSION_PROMPT_UNSETTLED):
                raise _PermissionOfferInterruption(FirefoxPermissionInterruption.DISAPPEARED)'''),
        ('                waiting_names = offer', '''                presentation.bind(rows, offer)
                waiting_names = offer'''),
        ('                    initial = offer', '''                    presentation.bind(rows, offer)
                    initial = offer'''),
        ('                    if consecutive:', '''                    presentation.bind(rows, offer)
                    if consecutive:'''),
        ('                consecutive = False\n                reason = state if state != "absent" else "firefox-permission-prompt"',
         '''                raise CheckFailure(state)'''),
        ('            self.require_retired()\n', '''            self.require_retired()
        require(not self.question_cleanup_failed, "firefox-retirement")
'''),
        ('        self.request_close(deadline)', '''        self.quit_verified_window(deadline)

    def quit_verified_window(self, deadline=None):
        require(self.close_started and not self.closed, CLOSE_BROWSER)
        if deadline is None:
            deadline = time.monotonic() + 20
        self.request_close(deadline)'''),
    ),
    "installed_inbox_check.py": (
        ('''    for predicate in ("missing", "competing", "outside", "hidden", "initial", "partial", "chooser")
)''',
         '''    for predicate in ("missing", "competing", "outside", "hidden", "initial", "partial", "chooser")
    if (phase, predicate) != ("dialog", "outside")
) | frozenset("firefox-file-picker-focus-dialog-" + boundary for boundary in (
    "outside-outer", "outer-root", "inner-root", "outer-descendant"))'''),
        ("FIREFOX_SCHEMA = 'installed-firefox-listing-v3'",
         r'''REVIEW_ONLY = False
FIREFOX_SCHEMA = 'paired-today-review-v1' if REVIEW_ONLY else 'paired-today-transfer-v3'
TODAY_FAILURE_AT = {
    'today-inbox': {'firefox-receipt-dismissed', 'third-window', 'fourth-window'},
    'today-inbox-return': {'waiting-item-reviewed'},
    'today-saved-shelves': {'fourth-window', 'newer-goal-empty'},
    'today-manual-shelf': {'newer-goal-empty'},
    'today-browser-shelf': {'newer-goal-empty'},
    'today-linked-evidence': {'newer-goal-empty'},
    'today-linked-evidence-owner': {'newer-goal-empty'},
    'today-linked-evidence-state': {'newer-goal-empty'},
    'today-manual-shelf-guidance': {'newer-goal-empty'},
    'today-manual-shelf-owner': {'newer-goal-empty'},
    'today-manual-shelf-state': {'newer-goal-empty'},
    'today-saved-shelves-browser-open': {'newer-goal-empty'},
    'today-saved-shelves-browser-conflict': {'newer-goal-empty'},
    'today-saved-shelves-browser-missing': {'newer-goal-empty'},
    'today-saved-shelves-manual-open': {'newer-goal-empty'},
    'today-saved-shelves-manual-conflict': {'newer-goal-empty'},
    'today-saved-shelves-manual-missing': {'newer-goal-empty'},
    'today-saved-shelves-browser-state': {'newer-goal-empty'},
    'today-saved-shelves-browser-summary': {'newer-goal-empty'},
    'today-saved-shelves-early-content': {'newer-goal-empty'},
    'today-saved-shelves-goal': {'newer-goal-empty'},
    'today-saved-shelves-manual-state': {'newer-goal-empty'},
    'today-saved-shelves-manual-summary': {'newer-goal-empty'},
    'today-saved-shelves-owner': {'newer-goal-empty'},
}'''),
        (r'''    'firefox-prepare-focused', 'firefox-original-editor-opened', 'firefox-listing-returned',
''',
         ""),
        ("FIREFOX_FAILURES.update(FAILURES | set(FIREFOX_PREPARE_STAGES) | {",
         r'''# Null child additions only: direct/wrapped payload, exact/system detail.
SETTLING_NULL_ADDITIONS = frozenset(
    f'add-{payload}-{detail}-{owner}' for payload in ('d', 'w') for detail in ('e', 's')
    for owner in ('root', 'child', 'ancestor', 'other', 'unknown'))
PRESENTATION_CAUSES = (
    'limit', 'kind', 'kind-empty', 'kind-system', 'kind-invalid',
    'source', 'identity', 'parent', 'role', 'state', 'removal', 'showing-read', 'visible-read',
    *(change + '-' + issue for change in ('add', 'remove') for issue in ('read', 'unwrap', 'absent', 'type')),
    'movement', 'changed', 'departed', 'stale', 'context', 'unknown')
if not REVIEW_ONLY:
    FIREFOX_PERMISSION_REQUEST_REFUSALS = FIREFOX_PERMISSION_REQUEST_REFUSALS | {
        'firefox-permission-request-presentation-' + reason for reason in (
            'registration', 'stale', 'context', 'signal', 'identity', 'movement', 'departed', 'changed',
            'timeout', 'cleanup', 'iteration', 'pump', 'drain',
            *(phase + '-' + cause for phase in ('before', 'await', 'settle') for cause in PRESENTATION_CAUSES),
            *('settle-' + cause for cause in SETTLING_NULL_ADDITIONS))
    }
    FIREFOX_FAILURES.update(FIREFOX_PERMISSION_REQUEST_REFUSALS)
if REVIEW_ONLY:
    FIREFOX_VISIT = (*FIREFOX_VISIT[:10], *FIREFOX_STEPS[:5], 'review-dismissed-without-request',
                     'firefox-closed', 'fixture-retired', 'pairing-removed', 'inbox-still-empty', 'scope-retired')
    FIREFOX_FAILURES.add('firefox-review-exit')
FIREFOX_FAILURES.update(FAILURES | set(TODAY_FAILURE_AT) | {'''),
        ("and steps[-1:] != ['original-records-unchanged']",
         "and steps[-1:] not in ([['firefox-listing-reviewed'], ['review-dismissed-without-request']] if REVIEW_ONLY else [['original-records-unchanged']])"),
        ("        result.update(browser=dict(firefox_assets), permissionReturn=None)",
         "        result.update(browser=dict(firefox_assets), permissionReturn=None, sharedNotice=None, cleanupIncomplete=False, cleanupOwners=[])"),
        ("        track = data['permissionReturn']",
         r'''        shared = firefox_late_quit_notice_refusal(LateQuitNoticeEvidence.SHARED_MARKUP)
        detail = data['sharedNotice']
        if REVIEW_ONLY and isinstance(data['reason'], str) and data['reason'] in TODAY_FAILURE_AT:
            return None
        if data['reason'] == shared:
            allowed_details = [kind + '-' + state for kind in ('mixed', 'text', 'actions')
                               for state in ('interactive', 'visible', 'inactive')]
            if REVIEW_ONLY or detail not in ['ambiguous', *allowed_details]:
                return None
        elif detail is not None:
            return None
        if data['reason'] == 'firefox-review-exit' and (not REVIEW_ONLY or steps[-1:] not in (
                ['firefox-listing-reviewed'], ['review-dismissed-without-request'], ['firefox-closed'])):
            return None
        owners = data['cleanupOwners']
        if (type(owners) is not list or not all(type(owner) is str for owner in owners)
                or len(set(owners)) != len(owners) or bool(owners) != data['cleanupIncomplete']):
            return None
        allowed = set()
        if 'firefox-assets-verified' in steps and 'scope-retired' not in steps:
            allowed.update(('manager', 'desktop'))
        if 'native-pairing-verified' in steps and 'pairing-removed' not in steps:
            allowed.add('pairing')
        if 'fixture-ready' in steps and 'fixture-retired' not in steps:
            allowed.update(('browser', 'fixture'))
        if not set(owners) <= allowed:
            return None
        if type(data['cleanupIncomplete']) is not bool or data['cleanupIncomplete'] and data['outcome'] != 'FAIL':
            return None
        if isinstance(data['reason'], str) and data['reason'] in TODAY_FAILURE_AT:
            if not steps or steps[-1] not in TODAY_FAILURE_AT[data['reason']]:
                return None
        track = data['permissionReturn']'''),
        ("        from installed_firefox_visit import prove_firefox",
         r'''        from today_journey import prove_firefox, STEPS, EXTRA_FAILURES
        if REVIEW_ONLY:
            from today_journey import prove_review as prove_firefox, REVIEW_STEPS as STEPS
        require(FIREFOX_VISIT[4:-1] == STEPS and set(TODAY_FAILURE_AT) == EXTRA_FAILURES)'''),
        (r'''        with Desktop(launcher, pins['desktopSha256']) as desktop:
            prove_firefox(desktop, stage, args.firefox, home, workspace, receipt)
        observed.append('scope-retired')''',
         r'''        desktop = Desktop(launcher, pins['desktopSha256'])
        try:
            with desktop:
                prove_firefox(desktop, stage, args.firefox, home, workspace, receipt)
        finally:
            if desktop.cleanup_incomplete:
                receipt['cleanupIncomplete'] = True
                receipt['cleanupOwners'].extend(desktop.cleanup_owners)
        require(not receipt['cleanupIncomplete'], 'scope-retirement')
        observed.append('scope-retired')'''),
    ),
    "installed_desktop_window.py": (
        (r'''    if role in BUTTONS and result["name"] == "From your browser, 1 linked":
        result["native_button"] = node
''',
         ""),
        ("    if result[\"role\"] in VISIBLE_TEXT_ROLES or result[\"role\"] in DISCLOSURES or \"FOCUSED\" in result[\"states\"]:",
         r'''    label = result["name"] or result["text"].removeprefix("\ufffc")
    if (role in BUTTONS and label == "Browser inbox") or (
            role in DISCLOSURES + ("unknown",) and label in (
                "From your browser, 1 linked",
                "From your browser, No browser listings linked to this goal.",
                "Entered manually, No manually entered listings linked to this goal.")):
        result["native_button"] = node
    if result["role"] in VISIBLE_TEXT_ROLES or result["role"] in DISCLOSURES or "FOCUSED" in result["states"]:'''),
        ("                    \"From your browser, No browser listings linked to this goal.\"):",
         r'''                    "From your browser, No browser listings linked to this goal.",
                    "Entered manually, No manually entered listings linked to this goal."):'''),
        ("def describe(node):",
         r'''NEUTRAL_CONTAINERS = ("panel", "group", "grouping", "section", "unknown")


def exact_details(role, attributes):
    roles = [v for v in attributes if v.startswith("xml-roles:")]
    tags = [v for v in attributes if v.startswith("tag:")]
    if roles not in ([], ["xml-roles:group"]):
        return False
    if role == "details":
        return tags in ([], ["tag:details"])
    return role in NEUTRAL_CONTAINERS and tags == ["tag:details"]


def exact_article(node, role, attributes=None):
    if role == "article":
        return True
    if role not in NEUTRAL_CONTAINERS:
        return False
    # Some GTK builds project a neutral container with explicit web semantics.
    if attributes is None:
        attributes = node.getAttributes()
    roles = [v for v in attributes if v.startswith("xml-roles:")]
    tags = [v for v in attributes if v.startswith("tag:")]
    return bool(roles or tags) and roles in ([], ["xml-roles:article"]) and tags in ([], ["tag:article"])


def describe(node):'''),
        ("            result[\"description\"] = normalize((node.description or \"\") + \" \" + relations(node, pyatspi.RELATION_DESCRIBED_BY))",
         r'''            native = normalize(node.description or "")
            related = normalize(relations(node, pyatspi.RELATION_DESCRIBED_BY))
            result["description_channels"] = (native, related)
            result["description"] = normalize(native + " " + related)'''),
        (r'''    records = []
    visited = 0

    def walk(node, depth):
        nonlocal visited
        visited += 1
        require(visited <= 2200 and depth <= 55, "accessibility-unavailable")
        try:
            records.append(describe(node))
            for index in range(node.childCount):
                walk(node.getChildAtIndex(index), depth + 1)
        except ACCESS_ERRORS:
            return

    try:
        desktop = pyatspi.Registry.getDesktop(0)
        for index in range(desktop.childCount):
            child = desktop.getChildAtIndex(index)
            if belongs(child.get_process_id(), pid):
                walk(child, 0)
    except ACCESS_ERRORS:
        return []
    return records
''',
         r'''    records = []

    def walk(node, path):
        require(len(records) < 2200 and len(path) <= 56, "accessibility-unavailable")
        row = describe(node)
        row["path"] = path
        role = row["role"]
        attributes = node.getAttributes() if role in NEUTRAL_CONTAINERS + DISCLOSURES else ()
        row["native_owner"] = node
        row["details"] = exact_details(role, attributes)
        row["conflicting_details"] = (role == "details" or "tag:details" in attributes) and not row["details"]
        row["summary"] = role == "summary" or "tag:summary" in attributes
        row["article"] = exact_article(node, role, attributes)
        if row["article"]:
            row["native_article"] = node
        records.append(row)
        count = node.childCount
        require(type(count) is int and 0 <= count <= 2200, "accessibility-unavailable")
        for index in range(count):
            walk(node.getChildAtIndex(index), (*path, index))

    try:
        desktop = pyatspi.Registry.getDesktop(0)
        for index in range(desktop.childCount):
            child = desktop.getChildAtIndex(index)
            if belongs(child.get_process_id(), pid):
                walk(child, (index,))
    except ACCESS_ERRORS:
        return []
    return records
'''),
        ("        self.past_processes = set()",
         r'''        self.past_processes = set()
        self.cleanup_incomplete = False
        self.cleanup_owners = []

    def retire_owned(self, process, prior, owner):
        try:
            if force_group(process):
                return
        except Exception:
            pass
        self.cleanup_incomplete = True
        self.cleanup_owners.append(owner)
        if prior is None:
            raise CheckFailure("scope-retirement")'''),
        (r'''        except Exception:
            if self.manager:
                force_group(self.manager)
            raise

    def __exit__(self, exc_type, exc_value, traceback):
        if self.manager and not force_group(self.manager) and exc_type is None:
            raise CheckFailure("scope-retirement")''',
         r'''        except Exception as failure:
            if self.manager:
                self.retire_owned(self.manager, failure, "manager")
            raise

    def __exit__(self, exc_type, exc_value, traceback):
        if self.manager:
            self.retire_owned(self.manager, exc_value, "manager")'''),
        (r'''        finally:
            if not app or not app.closed:
                force_group(process)''',
         r'''        except BaseException as failure:
            if not app or not app.closed:
                self.retire_owned(process, failure, "desktop")
            raise'''),
        ("\"CHECKED\", \"EDITABLE\", \"SELECTED\", \"EXPANDED\", \"COLLAPSED\")",
         "\"CHECKED\", \"EDITABLE\", \"SELECTED\", \"EXPANDED\", \"COLLAPSED\", \"EXPANDABLE\", \"DEFUNCT\")"),
        (r'''        try:
            process.wait(timeout=3)
        except subprocess.TimeoutExpired:
            pass
    return group_gone(process.pid)''',
         r'''        # A reaped leader alone cannot account for the original group.
        deadline = time.monotonic() + 3
        try:
            process.wait(timeout=3)
        except subprocess.TimeoutExpired:
            pass
        while not group_gone(process.pid):
            remaining = deadline - time.monotonic()
            if remaining <= 0:
                break
            time.sleep(min(0.05, remaining))
    return group_gone(process.pid)'''),
    ),
    "run_installed_inbox.sh": (
        (r'''umask 077
''',
         r'''umask 077
[[ $# == 6 && "$5" == firefox && "$6" == /* ]] || exit 2
'''),
        (r'''    test "${GITHUB_REF:-}" = refs/heads/feature/recover-a-firefox-listing-in-the-chosen-goal
    test "${GITHUB_RUN_ATTEMPT:-}" = 1
    test "${GITHUB_SHA:-}" = "$revision"
    test "$(git -C "$driver" rev-parse HEAD)" = "$revision"
    test "$(git -C "$driver" rev-parse 'HEAD^{tree}')" = "$tree"
    harness_status=$(git -C "$driver" status --porcelain --untracked-files=all)
    test -z "$harness_status"''',
         r'''    test "${GITHUB_REF:-}" = refs/heads/verify-the-current-firefox-decision-from-today
    test "${GITHUB_RUN_ATTEMPT:-}" = 1
    test "${GITHUB_WORKFLOW_SHA:-}" = "${GITHUB_SHA:?}"
    [[ "$driver" == "$6/driver" || "$driver" == "$6/review" ]] || exit 2
    test "$revision" = 9ad59a9a8096bb68375f125e82878dae915fe491
    test "$tree" = d0bb0b4aaec9c61c6e50145b980a37d948da3a80
    python3 -EB "${GITHUB_WORKSPACE:?}/comparison/tests/paired-today/paired_observer.py" \
        verify-stage "$6" "$6/driver" "$archive" "$package_receipt" > /dev/null'''),
        ("installed_firefox_popup.py installed_firefox_visit.py)",
         "installed_firefox_popup.py installed_firefox_visit.py today_journey.py question_presentation.py)"),
    ),
}


def replace_one(source, before, after):
    need(before and source.count(before) == 1, "ambiguous-adaptation")
    return source.replace(before, after, 1)


def digest(raw):
    return hashlib.sha256(raw).hexdigest()


def read_file(path, maximum=1024 * 1024):
    need(path.resolve() == path, "source-path")
    original = regular(path, maximum)
    raw = path.read_bytes()
    need(len(raw) == original.st_size and path.lstat().st_ino == original.st_ino, "source-length")
    return raw


def adapt(name, raw):
    need(name in ORIGINAL and digest(raw) == ORIGINAL[name], "observer-source")
    if name in CHANGES:
        source = raw.decode("utf-8")
        for before, after in CHANGES[name]:
            source = replace_one(source, before, after)
        raw = source.encode("utf-8")
    need(digest(raw) == EXPECTED[name], "observer-output")
    return raw


REVIEW_CHECK = "18f693ebee515e7bb4ebe6191948d5b01e6a93149f08bb17b3201820e794ae98"


def stage_pins(review):
    return {**EXPECTED, "installed_inbox_check.py": REVIEW_CHECK} if review else EXPECTED


def verify_stage(stage, *, review=False):
    pins = stage_pins(review)
    need(stage.is_dir() and stage.resolve() == stage
         and {file.name for file in stage.iterdir()} == set(pins), "stage-files")
    for name, pin in pins.items():
        need(digest(read_file(stage / name)) == pin, "stage-member")


def stage_sources(source, stage, *, review=False):
    need(source.is_dir() and stage.parent.resolve(strict=True) == stage.parent
         and not os.path.lexists(stage), "staging")
    members = {name: adapt(name, read_file(source / name)) for name in ORIGINAL}
    members["today_journey.py"] = read_file(HERE / "today_journey.py")
    need(digest(members["today_journey.py"]) == JOURNEY, "journey")
    members["question_presentation.py"] = read_file(HERE / "question_presentation.py")
    need(digest(members["question_presentation.py"]) == PRESENTATION, "presentation")
    if review:
        name = "installed_inbox_check.py"
        members[name] = replace_one(members[name], b"REVIEW_ONLY = False", b"REVIEW_ONLY = True")
        need(digest(members[name]) == REVIEW_CHECK, "review-receipt")
    stage.mkdir(mode=0o700)
    for name, raw in members.items():
        file = stage / name
        with file.open("xb") as target:
            target.write(raw)
        file.chmod(0o400)
    verify_stage(stage, review=review)


def admit_event(env, event, *, local=False):
    need(type(local) is bool, "comparison-route")
    branch = LOCAL_BRANCH if local else BRANCH
    revision = env.get("GITHUB_SHA", "")
    ref = "refs/heads/" + branch
    need(SHA.fullmatch(revision) and revision not in (PRODUCT_REVISION, OBSERVER[0], LOCAL_OBSERVER[0], EXTENSION[0])
         and env.get("GITHUB_EVENT_NAME") == "workflow_dispatch"
         and env.get("GITHUB_REPOSITORY") == REPOSITORY and env.get("GITHUB_REF") == ref
         and env.get("GITHUB_WORKFLOW_REF") == REPOSITORY + "/" + WORKFLOW + "@" + ref
         and env.get("GITHUB_WORKFLOW_SHA") == revision
         and env.get("GITHUB_RUN_ATTEMPT") == "1"
         and re.fullmatch(r"[1-9][0-9]{0,18}", env.get("GITHUB_RUN_ID", ""))
         and env.get("RUNNER_ENVIRONMENT") == "github-hosted"
         and isinstance(event, dict) and event.get("ref") in (branch, ref)
         and isinstance(event.get("repository"), dict)
         and event["repository"].get("full_name") == REPOSITORY, "comparison-event")
    return revision


def sources(*, local=False):
    env = os.environ
    event = json.loads(read_file(Path(env["GITHUB_EVENT_PATH"]), 128 * 1024))
    revision = admit_event(env, event, local=local)
    root = Path(env["GITHUB_WORKSPACE"])
    comparison = root / "comparison"
    need(root.resolve() == root and HERE == comparison / "tests" / "paired-today"
         and comparison == Path.cwd(), "comparison-checkout")
    identity = checkout(comparison)
    need(identity[0] == revision and checkout(root / "product") == (PRODUCT_REVISION, PRODUCT_TREE)
         and checkout(root / "observer") == (LOCAL_OBSERVER if local else OBSERVER), "source-identity")
    return identity


def verify_package(output, archive, receipt, identity):
    package = output / "package"
    need(package.resolve() == package and archive.parent == package and receipt == package / "package.json"
         and {entry.name for entry in package.iterdir()} == {archive.name, "package.json", "comparison-package.json"}
         and archive.name.endswith("-linux-x86_64-" + PRODUCT_REVISION[:12] + ".tar.gz"), "package-paths")
    proof = json.loads(read_file(package / "comparison-package.json", 65536))
    raw = read_file(receipt, 65536)
    verified = json.loads(raw)
    pin = archive_identity(archive)
    need(proof == {
        "schema": "paired-today-comparison-package-v1", "outcome": "PASS",
        "productRevision": PRODUCT_REVISION, "productTree": PRODUCT_TREE,
        "comparisonRevision": identity[0], "comparisonTree": identity[1], "workflowRevision": identity[0],
        "packageSha256": digest(raw), "archive": pin,
    }, "comparison-package")
    need(verified["schema"] == "current-linux-package-v1" and verified["outcome"] == "PASS"
         and verified["phase"] == "complete" and verified["event"] == "workflow_dispatch"
         and verified["workflowRevision"] == identity[0] and verified["sourceRevision"] == PRODUCT_REVISION
         and verified["tree"] == PRODUCT_TREE and verified["archive"] == pin, "product-package")
    return proof


def bind_extension(output, *, create):
    package = output / "paired" / "kareero-firefox-paired.xpi"
    need(package.resolve() == package, "paired-package")
    raw = read_file(package, 16 * 1024 * 1024)
    pin = digest(raw)
    origin = output / "original-xpi.sha256"
    if create:
        need(not os.path.lexists(origin), "paired-origin")
        with origin.open("xb") as file:
            file.write(pin.encode("ascii"))
        origin.chmod(0o400)
    need(origin.is_file() and read_file(origin, 64) == pin.encode("ascii"), "paired-origin")
    return pin


def qualify(action, arguments):
    identity = sources()
    if action == "admit":
        need(not arguments, "arguments")
        return {"outcome": "PASS", "comparisonRevision": identity[0], "comparisonTree": identity[1]}
    need(len(arguments) == 4 and action in ("stage", "verify-stage"), "arguments")
    output, stage, archive, receipt = map(Path, arguments)
    need(output.parent == Path(os.environ["RUNNER_TEMP"]) and output.resolve() == output
         and re.fullmatch(r"today-pair\.[a-zA-Z0-9]{10}", output.name)
         and stage == output / "driver", "comparison-paths")
    need(checkout(output / "addon") == EXTENSION, "extension-checkout")
    proof = verify_package(output, archive, receipt, identity)
    xpi = bind_extension(output, create=action == "stage")
    if action == "stage":
        source = Path(os.environ["GITHUB_WORKSPACE"]) / "observer" / "tests" / "desktop-distribution"
        stage_sources(source, stage)
        stage_sources(source, output / "review", review=True)
    verify_stage(stage)
    verify_stage(output / "review", review=True)
    need(sources() == identity, "final-checkouts")
    return {**proof, "schema": "paired-today-sources-v1", "observerRevision": OBSERVER[0],
            "observerTree": OBSERVER[1], "extensionRevision": EXTENSION[0], "extensionTree": EXTENSION[1],
            "run": os.environ["GITHUB_RUN_ID"], "xpiSha256": xpi,
            "reviewCheckSha256": REVIEW_CHECK, "stagedSha256": digest(json.dumps(EXPECTED, sort_keys=True, separators=(",", ":")).encode())}


def main():
    try:
        report = qualify(sys.argv[1], sys.argv[2:])
    except Exception as failure:
        reason = str(failure) if isinstance(failure, PackageFailure) else "comparison-unavailable"
        print(json.dumps({"outcome": "FAIL", "reason": reason}, separators=(",", ":")))
        return 1
    print(json.dumps(report, sort_keys=True, separators=(",", ":")))
    return 0


if __name__ == "__main__":
    sys.exit(main())
