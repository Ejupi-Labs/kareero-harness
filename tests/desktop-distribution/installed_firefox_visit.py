"""Follow the browser's own submission through deferral and a later goal choice."""

from contextlib import contextmanager
import os
from pathlib import Path
import selectors
import signal
import subprocess
import time
import uuid

from installed_firefox_assets import FIXTURE, XPI
from installed_firefox_listing import ADDRESS, EMPLOYER, EXCERPT, ORIGIN, TITLE, cold_listing
from installed_inbox_check import CheckFailure, FIREFOX_FAILURES, FIREFOX_STEPS, command, require
from installed_inbox_receipts import (
    GOAL, OTHER_GOAL, VerificationError, absent, decode, owned_file, sha,
)


HOST = 'com.ejupilabs.kareero.listing'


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
        actual, digest = cold_listing(workspace, goals, stamp, linked=linked)
    except VerificationError as failed:
        reason = str(failed)
        raise CheckFailure(reason if reason in FIREFOX_FAILURES else 'firefox-records') from None
    require(expected is None or digest == expected, 'record-drift')
    return actual, digest


def exact_selection(node):
    selected = node.get('selected', ())
    return set(selected) == {GOAL} if selected else node.get('text') == GOAL


def confirm_earlier_goal(window):
    from installed_desktop_window import BUTTONS, SELECTS, controls
    from installed_inbox_window import LINKED, confirmed_link, link_description, named_result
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
    window.click(named_result("Back", LINKED), reason)
    window.return_focus("Browser inbox")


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
                    finally:
                        steps.extend(browser.observations)
                        if 'firefox-local-delivery-allowed' in browser.observations:
                            receipt['permissionReturn'] = browser.permission_return
                    require(browser.observations == list(FIREFOX_STEPS[:-1]), 'firefox-unconfirmed-send')
                    return_to_desktop(window)
                    waiting_item(window, stamp)
                    steps.append('waiting-item-reviewed')
                    window.click("Review later", "inbox-defer")
                    window.return_focus("Browser inbox")
                    steps.append('deferred-with-focus')
                _, original = verify_closed(workspace, goals, stamp)
                receipt['recordsSha256'] = original
                steps.append('first-records-verified')

                with visit(desktop, receipt, 'third') as window:
                    waiting_item(window, stamp)
                    steps.append('pending-after-restart')
                    confirm_earlier_goal(window)
                    steps.append('linked-to-earlier-goal')
                verify_closed(workspace, goals, stamp, linked=True, expected=original)
                steps.append('only-owner-changed')

                with visit(desktop, receipt, 'fourth') as window:
                    later_goal_empty(window)
                    steps.append('newer-goal-empty')
                    earlier_goal(window)
                    window.disclose("From your browser, 1 linked", "goal-reopen")
                    window.observe(TITLE, EMPLOYER, ADDRESS, EXCERPT, stamp, "Odoo recruitment", reason="goal-reopen")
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
