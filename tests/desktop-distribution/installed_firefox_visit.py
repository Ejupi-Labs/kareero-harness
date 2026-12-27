"""Follow the browser's own submission through deferral and a later goal choice."""

from contextlib import contextmanager
import os
from pathlib import Path
import re
import selectors
import signal
import subprocess
import time
import uuid

from installed_firefox_assets import FIXTURE, XPI
from installed_firefox_listing import ADDRESS, EMPLOYER, EXCERPT, ORIGIN, TITLE, ObservedListing, cold_listing
from installed_inbox_check import CheckFailure, FIREFOX_FAILURES, FIREFOX_STEPS, command, require
from installed_inbox_receipts import (
    GOAL, OTHER_GOAL, VerificationError, absent, decode, operation_id, owned_file, sha,
)


HOST = 'com.ejupilabs.kareero.listing'
PREPARE = 'Prepare or reopen CV and letter'
ODOO_GROUP = 'From your browser, 1 linked'
ODOO_SOURCE = 'Odoo recruitment'
RECEIPT_TOKEN = re.compile(r'(?<![a-zA-Z0-9-])[a-f0-9]{8}(?:-[a-f0-9]{4}){3}-[a-f0-9]{12}(?![a-zA-Z0-9-])')
BARE_CAPTURE_TIME = re.compile(r'\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}:\d{2})?')


def firefox_manifest(raw, host):
    try:
        return decode(raw) == {
            'name': HOST, 'description': 'Review a browser listing in Kareero', 'type': 'stdio',
            'path': str(host), 'allowed_extensions': ['listing-inbox@kareero.org'],
        }
    except VerificationError:
        return False


def verify_registration(record, files, digest):
    reason = 'native-pairing'
    try:
        registered = decode(owned_file(record, 8192, 0o600))
        actual = {}
        for role, path in files.items():
            raw = (owned_file(path, 128 * 1024 * 1024, 0o700) if role == 'executable'
                   else owned_file(path, 8192, 0o600))
            if role == 'manifest':
                require(firefox_manifest(raw, files['executable']), reason)
            elif role == 'executable':
                require(sha(raw) == digest, reason)
            else:
                require(raw == (ORIGIN + '\n').encode(), reason)
            metadata = path.lstat()
            actual[role] = [metadata.st_dev, metadata.st_ino, sha(raw)]
        transaction = uuid.UUID(registered['id'])
        require(transaction.version == 4 and type(registered['version']) is int and registered == {
            'version': 1, 'id': str(transaction), 'browser': 'firefox', 'origin': ORIGIN,
            'manifestPath': str(files['manifest']), 'files': actual,
        }, reason)
        return actual
    except (OSError, KeyError, ValueError, TypeError, AttributeError, VerificationError):
        raise CheckFailure(reason) from None


@contextmanager
def paired(home, workspace, digest):
    """Use only the installed manager. Never acquire or remove an existing slot."""
    manager = home / '.local/bin/kareero-distribution'
    record = workspace / 'listing-host-install.json'
    files = {'executable': workspace / 'native-messaging/kareero-listing-host',
             'pairing': workspace / 'listing-companion.origin',
             'manifest': home / '.mozilla/native-messaging-hosts' / (HOST + '.json')}
    known = (record, *files.values())
    global_slots = [Path(base) / 'mozilla/native-messaging-hosts' / (HOST + '.json')
                    for base in ('/usr/lib', '/usr/lib64', '/usr/local/lib', '/usr/local/lib64')]
    require(all(absent(item) for item in (*known, *global_slots)), 'firefox-native-conflict')
    try:
        command([manager, 'pair', '--browser', 'firefox'])
        original = verify_registration(record, files, digest)
    except (CheckFailure, OSError, subprocess.SubprocessError):
        raise CheckFailure('native-pairing') from None
    try:
        yield
    finally:
        try:
            require(verify_registration(record, files, digest) == original, 'firefox-pairing-cleanup')
            command([manager, 'unpair', '--browser', 'firefox'])
            require(all(absent(item) for item in known), 'firefox-pairing-cleanup')
        except (CheckFailure, OSError, subprocess.SubprocessError):
            raise CheckFailure('firefox-pairing-cleanup') from None


@contextmanager
def fixture(stage):
    from installed_desktop_window import force_group, group_gone
    reason = 'firefox-fixture'
    process = subprocess.Popen([stage / 'node', stage / FIXTURE], stdin=subprocess.DEVNULL,
                               stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, start_new_session=True)
    try:
        expected = ('Open ' + ADDRESS + '\n').encode()
        with selectors.DefaultSelector() as selector:
            selector.register(process.stdout, selectors.EVENT_READ)
            result = bytearray()
            deadline = time.monotonic() + 10
            while len(result) < len(expected):
                remaining = deadline - time.monotonic()
                require(remaining > 0 and selector.select(remaining), reason)
                block = os.read(process.stdout.fileno(), len(expected) - len(result))
                require(block, reason)
                result.extend(block)
            require(result == expected and process.poll() is None, reason)
        yield
        require(process.poll() is None, reason)
    finally:
        process.stdout.close()
        if process.poll() is None:
            process.send_signal(signal.SIGINT)
        try:
            result = process.wait(timeout=5)
        except subprocess.TimeoutExpired:
            result = None
        if not group_gone(process.pid):
            force_group(process)
            raise CheckFailure('firefox-fixture-cleanup')
        require(result in (-signal.SIGINT, 130), 'firefox-fixture-cleanup')


def verify_closed(workspace, goals=None, stamp=None, *, linked=False, expected=None):
    try:
        actual, original = cold_listing(workspace, goals, stamp, linked=linked)
    except VerificationError as failed:
        reason = str(failed)
        raise CheckFailure(reason if reason in FIREFOX_FAILURES else 'firefox-records') from None
    require(expected is None or original == expected, 'record-drift')
    return actual, original


def exact_selection(node):
    selected = node.get('selected', ())
    return set(selected) == {GOAL} if selected else node.get('text') == GOAL


def confirm_earlier_goal(window):
    from installed_desktop_window import BUTTONS, SELECTS, controls
    from installed_inbox_window import confirmed_link, link_description
    reason = 'inbox-link'
    window.click("Choose a goal", reason)
    window.observe("Choose the goal this listing belongs to. 2 goals shown.", reason=reason)
    if not exact_selection(window.focus("Saved goal", SELECTS, reason)):
        window.key("End", reason)

    def chosen(rows):
        choices = controls(rows, "Saved goal", SELECTS)
        actions = controls(rows, "Link to selected goal", BUTTONS)
        return (len(choices) == len(actions) == 1 and exact_selection(choices[0])
                and link_description(actions[0]))

    window.wait(chosen, reason)
    action = window.focus("Link to selected goal", BUTTONS, reason)
    require(link_description(action) and chosen(window.snapshot()), reason)
    window.key("Return", reason)
    window.wait(confirmed_link, reason)


def odoo_saved_action():
    prefix = f"{PREPARE} for {TITLE}, from your browser, {EMPLOYER} · "
    # The shelf's localized label is only a focus target. The original captured
    # timestamp is verified separately in the listing and editor.
    return re.compile(re.escape(prefix) + r"(?=[^·\x00-\x1f]{0,63}\d{1,2}:\d{2})[^·\x00-\x1f\x7f]{1,64} UTC")


def visible_values(rows):
    from installed_desktop_window import VISIBLE_TEXT_ROLES
    return [value for row in rows if row['role'] in VISIBLE_TEXT_ROLES and 'VISIBLE' in row['states']
            for value in dict.fromkeys(' '.join(row[field].replace('\ufffc', ' ').split()) for field in ('text', 'name')) if value]


def adjacent_value(values, label, value):
    if f'{label} {value}' in values:
        return True
    return any(next((candidate for candidate in values[index + 1:] if candidate != label), None) == value
               for index, text in enumerate(values) if text == label)


def packet_capture_time(rows, stamp):
    expected = f'Captured {stamp}'
    employer_seen = False
    capture_seen = False
    for row in rows:
        values = visible_values([row])
        captures = [value for value in values if value == 'Captured' or value.startswith('Captured ')
                    or value.startswith(f'{EMPLOYER} · Captured') or BARE_CAPTURE_TIME.fullmatch(value)]
        if captures:
            # One paragraph and its time child may both expose the same phrase.
            if not employer_seen or EMPLOYER in values or any(value != expected for value in captures):
                return False
            capture_seen = True
        employer_seen = employer_seen or EMPLOYER in values
    return True if capture_seen else None


def linked_editor_ready(rows, stamp, original_receipt, *, opened=False, time_refusal=None):
    from installed_desktop_window import BUTTONS, controls, text_values
    headings = [index for index, row in enumerate(rows) if row['role'] == 'heading' and 'VISIBLE' in row['states']
                and 'Application packet' in text_values(row)]
    backs = [index for index, row in enumerate(rows) if row['role'] in BUTTONS and 'VISIBLE' in row['states']
             and row['name'] == 'Back to listing']
    if len(headings) != 1 or len(backs) != 1 or headings[0] >= backs[0]:
        return False
    scope = rows[headings[0]:backs[0] + 1]
    values = visible_values(scope)
    receipts = {token for value in values for token in RECEIPT_TOKEN.findall(value)}
    if not (len(controls(scope, 'Add a career fact', BUTTONS)) == 1
            and len(controls(scope, 'Back to listing', BUTTONS)) == 1
            and TITLE in values and f'{GOAL} · Browser' in values and f'{OTHER_GOAL} · Browser' not in values
            and receipts == {original_receipt} and adjacent_value(values, 'Receipt', original_receipt)
            and (not opened or ADDRESS in values and EXCERPT in values)):
        return False
    capture_time = packet_capture_time(scope, stamp)
    # A missing capture can still be loading. A visible disagreement in the
    # otherwise complete original packet must stop the entry wait.
    if time_refusal is not None and EMPLOYER in values:
        require(capture_time is not False, time_refusal)
    return capture_time is True


def odoo_listing_issue(rows, stamp):
    from installed_desktop_window import BUTTONS, controls, text_values
    headings = [value for row in rows if row['role'] == 'heading' and 'VISIBLE' in row['states'] for value in text_values(row)]
    actions = [row for row in rows if row['role'] in BUTTONS and 'VISIBLE' in row['states']
               and row['name'].startswith(PREPARE + ' for ')]
    group_present = any(ODOO_GROUP in text_values(row) or row['text'].removeprefix('\ufffc') == ODOO_GROUP
                        for row in rows if 'VISIBLE' in row['states'])
    if headings.count(GOAL) != 1 or OTHER_GOAL in headings or not group_present:
        return "goal-group"
    if len(actions) != 1 or controls(rows, odoo_saved_action(), BUTTONS) != actions:
        return "prepare"
    if headings.count(TITLE) != 1:
        return "title"
    values = set(visible_values(rows))
    for field, expected in (("employer", EMPLOYER), ("address", ADDRESS), ("excerpt", EXCERPT),
                            ("capture", stamp), ("source", ODOO_SOURCE)):
        if expected not in values:
            return field
    return None


def odoo_listing_ready(rows, stamp):
    return odoo_listing_issue(rows, stamp) is None


def reopen_original_listing(window, stamp):
    from installed_desktop_window import BUTTONS, in_view, text_values

    def shelf_button(rows):
        headings = [row for row in rows if row['role'] == 'heading' and 'VISIBLE' in row['states']]
        if (sum(GOAL in text_values(row) for row in headings) != 1
                or any(OTHER_GOAL in text_values(row) for row in headings)):
            return None
        buttons = [row for row in rows if row['role'] in BUTTONS and row['name'] == ODOO_GROUP]
        if len(buttons) == 1 and {'VISIBLE', 'ENABLED', 'SENSITIVE'} <= buttons[0]['states']:
            return buttons[0]

    def closed(rows, button):
        return (button is not None and 'EXPANDED' not in button['states']
                and not any('VISIBLE' in row['states'] and (
                    row['role'] == 'heading' and TITLE in text_values(row)
                    or row['role'] in BUTTONS and row['name'].startswith(PREPARE + ' for ')
                ) for row in rows))

    def same_button(original, current):
        return (current is not None and original.get('native_button') is not None
                and original['native_button'] == current.get('native_button'))

    reason = 'goal-reopen-ready'
    initial = shelf_button(window.wait(lambda rows: closed(rows, shelf_button(rows)), reason))
    reason = 'goal-reopen-focus'
    focused = window.focus(ODOO_GROUP, BUTTONS, reason)
    require(same_button(initial, focused), reason)

    reason = 'goal-reopen-activate'

    def before_return():
        rows = window.snapshot()
        button = shelf_button(rows)
        owners = [row for row in rows if 'FOCUSED' in row['states']
                  and ('FOCUSABLE' in row['states'] or row['role'] in BUTTONS)
                  and row['role'] not in ('scroll pane', 'document web')]
        require(same_button(focused, button) and closed(rows, button)
                and len(owners) == 1 and owners[0] is button and in_view(button, window.client()), reason)

    window.key('Return', reason, before_dispatch=before_return)

    def opened_issue(rows):
        button = shelf_button(rows)
        if button is None:
            return "goal-group"
        if not same_button(focused, button):
            return "button"
        if "COLLAPSED" in button["states"]:
            return "collapsed"
        return odoo_listing_issue(rows, stamp)

    latest_issue = None

    def opened(rows):
        nonlocal latest_issue
        latest_issue = opened_issue(rows)
        return latest_issue is None

    reason = "goal-reopen-opened"
    # Identify only the timeout raised by this wait. Snapshot failures propagate unchanged.
    timed_out = object()
    try:
        window.wait(opened, timed_out)
    except CheckFailure as failed:
        if failed.reason is not timed_out:
            raise
        raise CheckFailure(f"goal-reopen-initial-{latest_issue}" if latest_issue else reason) from None
    facts = (TITLE, EMPLOYER, ADDRESS, EXCERPT, stamp, ODOO_SOURCE)
    missing = tuple(zip(facts, ('goal-reopen-title', 'goal-reopen-employer', 'goal-reopen-address',
                                'goal-reopen-excerpt', 'goal-reopen-capture', 'goal-reopen-source')))
    window.observe(*facts, reason=reason, missing_reasons=missing)
    final_rows = window.snapshot()
    require(final_rows, reason)
    final_issue = opened_issue(final_rows)
    if final_issue is not None:
        raise CheckFailure(f"goal-reopen-final-{final_issue}")


def open_linked_application(window, stamp, original, mark):
    from installed_first_fact import empty_application
    from installed_inbox_window import LINKED, linked_focus
    reason = 'firefox-prepare-focus'
    require(isinstance(original, ObservedListing) and operation_id(original.receipt_id), reason)
    linked_focus(window, 'Back ' + LINKED, reason)
    window.key('Shift+Tab', reason)
    linked_focus(window, PREPARE, reason)
    mark('firefox-prepare-focused')

    reason = 'firefox-original-editor'
    window.key('Return', reason)
    window.wait(lambda rows: linked_editor_ready(rows, stamp, original.receipt_id, time_refusal=reason), reason)
    window.disclose('Original listing', reason)
    window.observe(ADDRESS, EXCERPT, reason=reason)
    try:
        empty_application(window, require, check_answers=True, reason=reason)
    except CheckFailure as failed:
        if failed.reason in ('capture-packet-form-reader-unavailable', 'capture-packet-form-reader-retirement'):
            raise CheckFailure('firefox-original-editor-' + failed.reason.removeprefix('capture-packet-form-')) from None
        raise
    require(linked_editor_ready(window.snapshot(), stamp, original.receipt_id, opened=True), reason)
    mark('firefox-original-editor-opened')

    reason = 'firefox-listing-return'
    window.click('Back to listing', reason)
    linked_focus(window, odoo_saved_action(), reason, context=lambda rows: odoo_listing_ready(rows, stamp))
    mark('firefox-listing-returned')


def return_to_desktop(window):
    from installed_desktop_window import input_command
    window.identity()
    input_command("wmctrl", "-ia", window.window, reason="window-identity")
    deadline = time.monotonic() + 5
    while time.monotonic() < deadline:
        active = input_command("xdotool", "getactivewindow", reason="window-identity").strip()
        if active.isdigit() and int(active) == int(window.window, 16):
            window.active()
            return
        time.sleep(0.1)
    raise CheckFailure("window-identity")


def waiting_item(window, stamp):
    reason = 'inbox-review'
    window.click("Browser inbox", reason)
    window.expect("Choose a goal", reason=reason)
    window.observe(TITLE, EMPLOYER, ADDRESS, EXCERPT, stamp, "Odoo recruitment",
                   "This listing is waiting for a goal.", reason=reason)


@contextmanager
def visit(desktop, receipt, number):
    steps = receipt['observations']
    with desktop.launch() as window:
        require(window.viewport == {'width': 960, 'height': 700}, 'window-identity')
        receipt['viewports'].append(window.viewport)
        steps.append(number + '-window')
        yield window
        window.close()
    steps.append(number + '-window-closed')


def prove_firefox(desktop, stage, firefox, home, workspace, receipt):
    from installed_firefox_popup import FirefoxSession
    from installed_inbox_window import create_goal, earlier_goal, later_goal_empty
    steps = receipt['observations']
    with visit(desktop, receipt, 'first') as window:
        create_goal(window, GOAL)
        create_goal(window, OTHER_GOAL)
        steps.append('two-goals-created')
    goals, _ = verify_closed(workspace)
    steps.append('fresh-goals-verified')

    with paired(home, workspace, receipt['package']['receiverSha256']):
        steps.append('native-pairing-verified')
        with fixture(stage):
            steps.append('fixture-ready')
            browser = FirefoxSession(firefox, stage / XPI)
            try:
                with visit(desktop, receipt, 'second') as window:
                    try:
                        browser.start()
                        stamp = browser.send_once()
                        browser.dismiss_receipt()
                    finally:
                        steps.extend(browser.observations)
                        if 'firefox-local-delivery-allowed' in browser.observations:
                            receipt['permissionReturn'] = browser.permission_return
                    require(browser.observations == list(FIREFOX_STEPS[:-1]), 'firefox-handoff-state')
                    return_to_desktop(window)
                    waiting_item(window, stamp)
                    steps.append('waiting-item-reviewed')
                    window.click("Review later", "inbox-defer")
                    window.return_focus("Browser inbox")
                    steps.append('deferred-with-focus')
                _, original = verify_closed(workspace, goals, stamp)
                require(original is not None, 'firefox-records')
                receipt['recordsSha256'] = original.records_sha256
                steps.append('first-records-verified')

                with visit(desktop, receipt, 'third') as window:
                    waiting_item(window, stamp)
                    steps.append('pending-after-restart')
                    confirm_earlier_goal(window)
                    steps.append('linked-to-earlier-goal')
                    open_linked_application(window, stamp, original, steps.append)
                verify_closed(workspace, goals, stamp, linked=True, expected=original)
                steps.append('only-owner-changed')

                with visit(desktop, receipt, 'fourth') as window:
                    later_goal_empty(window)
                    steps.append('newer-goal-empty')
                    earlier_goal(window)
                    reopen_original_listing(window, stamp)
                    steps.append('original-listing-reopened')
                require(len(desktop.past_processes) == 4, 'window-identity')
                verify_closed(workspace, goals, stamp, linked=True, expected=original)
                steps.append('original-records-unchanged')
                browser.close()
                require(browser.observations == list(FIREFOX_STEPS), 'firefox-close')
                steps.append('firefox-closed')
            finally:
                browser.retire()
        steps.append('fixture-retired')
    steps.append('pairing-removed')
