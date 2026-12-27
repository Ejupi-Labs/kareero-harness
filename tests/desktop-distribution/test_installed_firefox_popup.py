"""Synthetic refusal controls for the native Firefox UI observer."""

from collections import deque
from contextlib import contextmanager
import importlib.util
from itertools import chain, repeat
from pathlib import Path
import sys
import types
import unittest
from unittest.mock import Mock, PropertyMock, call, patch

from installed_inbox_check import CheckFailure, FIREFOX_FAILURES, require


def load_popup():
    # The pure checks run where no AT-SPI session or X server is present.
    driver = types.ModuleType("installed_desktop_window")
    driver.BUTTONS = ("push button", "button")
    for name in ("belongs", "descendants_gone", "force_group", "get_text", "group_gone",
                 "input_command", "normalize", "owned_descendants", "process_start", "relations"):
        setattr(driver, name, Mock())
    driver.ACCESS_ERRORS = (RuntimeError, ValueError, OSError)

    def in_view(row, viewport):
        x, y, width, height = row["rect"]
        left, top, window_width, window_height = viewport
        return ({"SHOWING", "VISIBLE"} <= row["states"] and width > 0 and height > 0
                and x >= left and y >= top and x + width <= left + window_width
                and y + height <= top + window_height)

    driver.in_view = in_view
    with patch.dict(sys.modules, {"pyatspi": types.ModuleType("pyatspi"), "installed_desktop_window": driver}):
        spec = importlib.util.spec_from_file_location("installed_firefox_popup",
            Path(__file__).with_name("installed_firefox_popup.py"))
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
    return module


firefox = load_popup()
VIEW = (0, 0, 400, 600)
POPUP = (("frame", "Mozilla Firefox"), ("document web", firefox.POPUP))
NOTIFICATION = (("frame", "Mozilla Firefox"), ("notification", ""))
STAMP = "2026-04-20T08:31:45.123Z"
DESTINATION = "To Browser inbox on this device. No application will be sent."
FILE_TITLE = "Select Manifest File or Package (.xpi)"
MAIN = "0x01000001"
PICKER = "0x01000002"
PID = 900
MAIN_ROW = [MAIN, "0", str(PID), "local", "Debugging — Mozilla Firefox"]
PICKER_ROW = [PICKER, "0", str(PID), "local", ""]
COMPANION_ROW = ["0x01000010", "0", "901", "local", "Kareero"]
FOREIGN_PICKER_ROW = ["0x01000011", "0", "902", "local", "Open File"]
PICKER_PROPERTIES = ("_NET_WM_PID(CARDINAL) = 900\n"
                     "_NET_WM_WINDOW_TYPE(ATOM) = _NET_WM_WINDOW_TYPE_DIALOG\n"
                     "WM_TRANSIENT_FOR(WINDOW): window id # 0x1000001\n"
                     "_NET_WM_NAME(UTF8_STRING) = \"Select Manifest File or Package (.xpi)\"\n"
                     "WM_NAME(STRING) = \"Select Manifest File or Package (.xpi)\"\n")
OTHER_TITLE = "Synthetic native temporary package choice"


def row(name, role="paragraph", *, text="", description="", ancestors=POPUP, visible=True,
        focused=False, rect=(10, 10, 100, 25)):
    states = {"VISIBLE", "ENABLED", "SENSITIVE"}
    if visible:
        states.add("SHOWING")
    if focused:
        states.update(("FOCUSED", "FOCUSABLE"))
    result = {"name": name, "role": role, "text": text, "description": description,
              "states": states, "rect": rect, "ancestors": ancestors}
    if role == "application":
        result["raw_application_name"] = name
    return result


def preview(stamp=STAMP):
    return [row(firefox.TITLE, "heading"), row("", text=firefox.EMPLOYER),
            row(firefox.SOURCE, "description value"), row(firefox.URL, "description value"),
            row(stamp + " (UTC)", "description value"), row("", text=firefox.EXCERPT)]


def prompt():
    return [row(name, role, ancestors=NOTIFICATION) for name, role in (
        (firefox.ADDON + " requests additional settings", "label"),
        ("New permissions:", "heading"), ("New data collection:", "heading"),
        ("• Exchange messages with programs other than Firefox", "list item"),
        ("• The developer says the extension wants to collect: browsing activity, website content", "list item"),
        ("Deny", "button"), ("Allow", "button"),
    )]


def native_permission():
    app = (("application", "Firefox"),)
    frame = (*app, ("frame", MAIN_ROW[4]))
    notification = (*frame, ("notification", ""))
    rows = [dict(row("Firefox", "application", ancestors=()), path=(0,), native_path="/app", registration="app"),
            dict(row(MAIN_ROW[4], "frame", ancestors=app), path=(0, 0), native_path="/frame", caption=MAIN_ROW[4]),
            dict(row("", "notification", ancestors=frame, rect=(10, 10, 380, 400)),
                 path=(0, 0, 1), native_path="/notification")]
    for index, item in enumerate(prompt()):
        rows.append(dict(item, ancestors=notification, path=(0, 0, 1, index),
                         native_path=f"/notification/{index}", rect=(20, 20 + 40 * index, 200, 30)))
    return [dict(item, owner=PID) for item in rows]


def decision():
    paragraph = row("", text="To \ufffc on this device. \ufffc", rect=(10, 100, 350, 50))
    parents = (*POPUP, ("paragraph", ""))
    return [row("Send to Kareero", "button", focused=True, description=DESTINATION, rect=(10, 200, 350, 44)),
            row("Local delivery is allowed.", rect=(10, 160, 350, 25)), paragraph,
            row("", "static", ancestors=parents, text="Browser inbox", rect=(30, 104, 100, 20)),
            row("No application will be sent.", "section", ancestors=parents, rect=(10, 128, 350, 20))]


def picker_rows(name="", role="file chooser", field_name="Location:", raw="/verified/listing.xpi"):
    ancestry = (("application", "Firefox"),)
    parents = (*ancestry, (role, name))
    # AT-SPI may report a decorated outer frame larger than its X client viewport.
    root = dict(row(name, role, ancestors=ancestry, rect=(-5, -24, 410, 629)),
                path=(1, 0), native_path="/synthetic/outer")
    field = dict(row(field_name, "entry", ancestors=parents, focused=True, rect=(20, 40, 350, 30)),
                 path=(1, 0, 0), raw_text=raw, labelled_by="")
    return [root, field]


def nested_picker(*, location=False, raw="/verified/listing.xpi", outer_role="file chooser",
                  outer_title=FILE_TITLE, inner_title="Browse local files"):
    app = (("application", "Firefox"),)
    outer_parents = (*app, (outer_role, outer_title))
    inner_parents = (*outer_parents, ("panel", ""))
    fields = (*inner_parents, ("file chooser", inner_title))
    outer = dict(row(outer_title, outer_role, ancestors=app, rect=(-5, -24, 410, 629)),
                 path=(1, 1), native_path="/synthetic/outer")
    outer["states"].add("ACTIVE")
    inner = dict(row(inner_title, "file chooser", ancestors=inner_parents, rect=(12, 12, 376, 560)),
                 path=(1, 1, 0, 0), native_path="/synthetic/inner")
    table = dict(row("Files", "table", ancestors=fields, focused=not location, rect=(20, 90, 350, 440)),
                 path=(1, 1, 0, 0, 1), native_path="/synthetic/table")
    hidden = [dict(row("", "text", ancestors=outer_parents, visible=False), path=(1, 1, number),
                   native_path=f"/synthetic/hidden{number}") for number in (1, 2)]
    for field in hidden:
        field["states"].update(("FOCUSABLE", "EDITABLE"))
    result = [outer, inner, table, *hidden]
    if location:
        field = dict(row("", "text", ancestors=fields, focused=True, rect=(20, 40, 350, 30)),
                     path=(1, 1, 0, 0, 0), native_path="/synthetic/location", raw_text=raw, labelled_by="")
        field["states"].add("EDITABLE")
        result.append(field)
    return result


def debugging_rows(registration, count=0):
    app = (("application", "Firefox"),)
    frame = (*app, ("frame", MAIN_ROW[4]))
    page = (*frame, ("document web", firefox.DEBUG))
    toolbar = (*frame, ("tool bar", "Navigation"))
    rows = [dict(row("Firefox", "application", ancestors=()), path=(1,), native_path="/app", registration=registration),
            dict(row(MAIN_ROW[4], "frame", ancestors=app), path=(1, 0), native_path="/main", caption=MAIN_ROW[4]),
            dict(row(firefox.DEBUG, "document web", ancestors=frame, rect=VIEW), path=(1, 0, 0), native_path="/debug"),
            dict(row(firefox.DEBUG, "page tab", ancestors=frame), path=(1, 0, 1), native_path="/tab",
                 states={"VISIBLE", "SHOWING", "SELECTED"}),
            dict(row("Navigation", "tool bar", ancestors=frame), path=(1, 0, 2), native_path="/toolbar"),
            dict(row("Address", "entry", ancestors=toolbar), path=(1, 0, 2, 0), native_path="/address", raw_text=firefox.DEBUG_URL),
            dict(row(f"Temporary Extensions ({count})", "button", ancestors=page), path=(1, 0, 0, 0), native_path="/count"),
            dict(row("Load Temporary Add-on…", "button", ancestors=page), path=(1, 0, 0, 1), native_path="/load")]
    return [dict(item, owner=PID) for item in rows]


def bound_picker(registration, *, title=OTHER_TITLE, location=False, outer_role="file chooser"):
    rows = debugging_rows(registration)[:3]
    nested = nested_picker(location=location, outer_role=outer_role, outer_title=title)
    outer = nested[0]
    panel = dict(row("", "panel", ancestors=(*outer["ancestors"], (outer["role"], outer["name"]))),
                 path=(1, 1, 0), native_path="/synthetic/panel")
    return [dict(item, owner=PID) for item in (*rows, outer, panel, *nested[1:])]


def native_node(role, name, states, children=(), owner=PID):
    node = Mock()
    node.getRoleName.return_value = role
    node.name = name
    node.description = ""
    node.getState.return_value.contains.side_effect = states.__contains__
    node.childCount = len(children)
    node.getChildAtIndex.side_effect = lambda index: children[index]
    node.queryComponent.return_value.getExtents.return_value = types.SimpleNamespace(x=20, y=30, width=350, height=30)
    node.getAttributes.return_value = []
    node.queryText.return_value.characterCount = 0
    node.queryText.return_value.getText.return_value = ""
    node.queryText.return_value.getNSelections.return_value = 0
    node.queryHypertext.return_value.getNLinks.return_value = 0
    node.get_process_id.return_value = owner
    node.path = f"/synthetic/{role.replace(' ', '_')}/{id(node)}"
    return node


class PopupEventAccessible:
    def __init__(self, registration, role, name, address, owner):
        self.get_application = Mock(return_value=registration)
        self.get_role_name = Mock(return_value=role)
        self.get_name = Mock(return_value=name)
        self.get_process_id = Mock(return_value=owner)
        self.path = address


class PopupEventValue:
    def __init__(self, value):
        self.get_value = Mock(return_value=value)


class PopupEvents:
    def __init__(self):
        self.callback = None
        self.registered = set()
        self.create = Mock(side_effect=self.create_listener)
        self.listener = Mock()
        self.listener.register_with_app.side_effect = self.register
        self.listener.deregister.side_effect = self.deregister
        self.fail_registration = None
        self.fail_teardown = None
        self.jobs = deque()
        self.waiting = deque()
        self.wake = None
        self.busy = False

    def create_listener(self, callback, user_data):
        assert user_data is None
        self.callback = callback
        return self.listener

    def register(self, kind, properties, registration):
        assert properties is None
        self.registered.add(kind)
        return kind != self.fail_registration

    def deregister(self, kind):
        self.registered.remove(kind)
        if not self.registered:
            self.callback = None
        return kind != self.fail_teardown

    def emit(self, event):
        assert self.callback is not None
        self.callback(event, None)

    def iteration(self, block):
        if self.jobs:
            self.jobs.popleft()()
            return True
        if self.busy:
            return True
        if block:
            if self.waiting:
                self.waiting.popleft()()
                return True
            assert self.wake is not None
            milliseconds, callback = self.wake
            firefox.time.sleep(milliseconds / 1000)
            callback()
            return True
        return False

    def timeout(self, milliseconds):
        def attach(context):
            assert context is self
            self.wake = milliseconds, timer.set_callback.call_args.args[0]
            return 1

        timer = Mock()
        timer.attach.side_effect = attach
        timer.destroy.side_effect = lambda: setattr(self, "wake", None)
        return timer

    @staticmethod
    def event(registration, *, kind="document:load-complete", address="/extension-popup",
              owner=PID, title=firefox.POPUP, role="document web", detail=1):
        target = PopupEventAccessible(registration, role, title, address, owner)
        parent = PopupEventAccessible(registration, "panel", "", "/parent", owner)
        source = parent if kind == "object:children-changed:add" else target
        return types.SimpleNamespace(type=kind, source=source, any_data=target, detail1=detail)


class FirefoxPopupControls(unittest.TestCase):
    def failure(self, reason):
        return self.assertRaisesRegex(CheckFailure, "^" + reason + "$")

    def bound_session(self, registration, background=()):
        session = firefox.FirefoxSession(Path("/verified/firefox"), Path("/verified/listing.xpi"))
        session.process, session.window, session.generation = Mock(pid=PID), MAIN, "generation"
        session.debugger_snapshot = Mock(return_value=(debugging_rows(registration), VIEW, MAIN_ROW[4]))
        session.owned_generation = Mock()
        session.x_focus = Mock(return_value=(int(MAIN, 16), int(MAIN, 16)))
        session.click = Mock(side_effect=lambda *args, before_input: before_input())
        with patch.object(firefox, "window_rows", return_value=[MAIN_ROW, *background]):
            session.activate_load()
        session.click.assert_called_once()
        session.window_viewport = Mock(return_value=VIEW)
        session.wait_for_dismissal = Mock()
        session.picker_owner = Mock(return_value=(PICKER, (OTHER_TITLE,) * 4, MAIN_ROW[4]))
        return session

    def test_temporary_load_act_is_bound_to_the_selected_debugging_page_and_absence_of_chooser(self):
        registration = object()
        for change in ("wrong-tab", "wrong-url", "wrong-doc", "nonzero", "duplicate", "chooser", "missing-registration"):
            with self.subTest(change=change):
                session = firefox.FirefoxSession(Path("/verified/firefox"), Path("/verified/listing.xpi"))
                session.process, session.window, session.generation = Mock(pid=PID), MAIN, "generation"
                rows = debugging_rows(registration, count=1 if change == "nonzero" else 0)
                if change == "wrong-tab":
                    rows[3]["name"] = "Other page"
                elif change == "wrong-url":
                    rows[5]["raw_text"] += "-different"
                elif change == "wrong-doc":
                    rows[2]["name"] = "Other page"
                elif change == "duplicate":
                    rows.append(dict(rows[-1], path=(1, 0, 0, 2)))
                elif change == "chooser":
                    rows.extend(nested_picker())
                elif change == "missing-registration":
                    rows[0].pop("registration")
                session.debugger_snapshot = Mock(return_value=(rows, VIEW, MAIN_ROW[4]))
                session.click = Mock()
                with self.failure("firefox-addon-load"):
                    session.activate_load()
                session.click.assert_not_called()

    def test_temporary_load_requires_a_complete_owned_background_inventory_before_input(self):
        for background in ([COMPANION_ROW, [*COMPANION_ROW[:2], "902", *COMPANION_ROW[3:]]],
                           [[*COMPANION_ROW[:2], "0", *COMPANION_ROW[3:]]], [PICKER_ROW]):
            session = firefox.FirefoxSession(Path("/verified/firefox"), Path("/verified/listing.xpi"))
            session.process, session.window, session.generation = Mock(pid=PID), MAIN, "generation"
            session.debugger_snapshot = Mock(return_value=(debugging_rows(object()), VIEW, MAIN_ROW[4]))
            session.owned_generation = Mock()
            physical_input = Mock()

            def click(*args, before_input):
                before_input()
                physical_input()

            session.click = click
            with self.subTest(background=background), patch.object(firefox, "window_rows", return_value=[MAIN_ROW, *background]), \
                    self.failure("firefox-addon-load"):
                session.activate_load()
            physical_input.assert_not_called()

    def test_bound_native_nested_unrecognized_title_uses_real_focus_transition_and_exact_path(self):
        registration = object()
        for outer, title in (("dialog", OTHER_TITLE), ("file chooser", "Open File for temporary add-on")):
            with self.subTest(outer=outer, title=title):
                session = self.bound_session(registration)
                session.picker_owner.return_value = (PICKER, (title,) * 4, MAIN_ROW[4])
                before = bound_picker(registration, outer_role=outer, title=title)
                after = bound_picker(registration, outer_role=outer, title=title, location=True)
                with patch.object(firefox, 'firefox_tree', side_effect=[before, after, after, after, after]), \
                     patch.object(firefox.time, 'monotonic', return_value=0), patch.object(firefox, 'input_command') as press:
                    session.load_file()
                self.assertEqual([call.args[1] for call in press.call_args_list], ['key', 'type', 'key'])
                self.assertEqual(press.call_args_list[0].args[-1], 'ctrl+l')
                self.assertEqual(press.call_args_list[1].args[-1], '/verified/listing.xpi')
                self.assertEqual(press.call_args_list[2].args[-1], 'Return')
                session.wait_for_dismissal.assert_called_once()

    def test_pending_listed_candidate_is_retained_until_the_same_window_owns_both_focuses(self):
        session = self.bound_session(object())
        session.picker_owner = firefox.FirefoxSession.picker_owner.__get__(session)
        candidate = [*PICKER_ROW[:4], OTHER_TITLE]
        main, target = int(MAIN, 16), int(PICKER, 16)
        properties = PICKER_PROPERTIES.replace(FILE_TITLE, OTHER_TITLE)
        for crossing in ((main, main), (main, target), (target, main)):
            with self.subTest(crossing=crossing):
                session.owned_windows = Mock(side_effect=[[MAIN_ROW, candidate]] * 3)
                session.x_focus = Mock(side_effect=[crossing, (target, target), (target, target)])
                with patch.object(firefox, 'input_command', side_effect=[properties, str(PID)]) as read, \
                     patch.object(firefox.time, 'monotonic', return_value=0), patch.object(firefox.time, 'sleep'):
                    self.assertEqual(session.wait_for_picker(), PICKER)
                self.assertEqual([call.args[:2] for call in read.call_args_list], [('xprop', '-id'), ('xdotool', 'getwindowpid')])

    def test_replacements_disappearance_and_changed_pending_titles_emit_no_input(self):
        a = [*PICKER_ROW[:4], OTHER_TITLE]
        b = ['0x01000003', *PICKER_ROW[1:4], OTHER_TITLE]
        changed = [*PICKER_ROW[:4], 'Different native title']
        main, target = int(MAIN, 16), int(PICKER, 16)
        for inventories, focuses, category in (
                ([[MAIN_ROW, a], [MAIN_ROW, b]], [(main, main)], 'presentation-owner'),
                ([[MAIN_ROW, a], [MAIN_ROW], [MAIN_ROW, a]], [(main, main)], 'presentation-owner'),
                ([[MAIN_ROW, a], [MAIN_ROW, changed]], [(main, main)], 'caption-changed'),
                ([[MAIN_ROW], [MAIN_ROW, a], [MAIN_ROW, b]], [(main, target), (main, target)], 'presentation-owner'),
                ([[MAIN_ROW], [MAIN_ROW, a], [MAIN_ROW, changed]], [(main, target), (main, target)], 'caption-changed')):
            with self.subTest(inventories=inventories):
                session = self.bound_session(object())
                session.picker_owner = firefox.FirefoxSession.picker_owner.__get__(session)
                session.owned_windows = Mock(side_effect=inventories)
                session.x_focus = Mock(side_effect=focuses)
                with patch.object(firefox, 'input_command') as press, patch.object(firefox.time, 'monotonic', return_value=0), \
                     patch.object(firefox.time, 'sleep'), self.failure('firefox-file-picker-' + category):
                    session.load_file()
                press.assert_not_called()

    def test_first_untitled_active_observation_cannot_be_promoted_to_the_new_arbitrary_title(self):
        registration = object()
        session = self.bound_session(registration)
        untitled = (PICKER, ('', ''), MAIN_ROW[4])
        titled = (PICKER, (OTHER_TITLE,) * 4, MAIN_ROW[4])
        session.picker_owner = Mock(side_effect=[untitled, titled, titled])
        with patch.object(firefox, 'firefox_tree', return_value=bound_picker(registration)), \
             patch.object(firefox.time, 'monotonic', return_value=0), patch.object(firefox, 'input_command') as press, \
             self.failure('firefox-file-picker-caption-missing'):
            session.load_file()
        press.assert_not_called()

    def test_new_caption_case_refuses_missing_agreement_wrong_initial_focus_or_changed_registration_before_any_key(self):
        registration = object()
        for change, category in (("missing-x", "caption-missing"), ("missing-window", "caption-missing"),
                                 ("outer-conflict", "caption-outer-conflict"), ("initial-entry", "focus-dialog-initial"),
                                 ("hidden-table", "focus-dialog-hidden"), ("registration", "registry"), ("siblings", "shape"),
                                 ("wrong-owner", "dialog-owner"),
                                 ("web", "shape")):
            with self.subTest(change=change):
                session = self.bound_session(registration)
                rows = bound_picker(registration, location=change == "initial-entry")
                if change == "missing-x":
                    session.picker_owner.return_value = (PICKER, (OTHER_TITLE, OTHER_TITLE), MAIN_ROW[4])
                elif change == "missing-window":
                    session.picker_owner.return_value = (PICKER, (OTHER_TITLE, OTHER_TITLE, '', ''), MAIN_ROW[4])
                elif change == "outer-conflict":
                    rows[3]["caption"] = "Different title"
                elif change == "hidden-table":
                    next(row for row in rows if row['role'] == 'table')['states'].discard('SHOWING')
                elif change == "registration":
                    rows[0]["registration"] = object()
                elif change == "siblings":
                    next(row for row in rows if row.get('native_path') == '/synthetic/inner')['path'] = (1, 2)
                elif change == "wrong-owner":
                    next(row for row in rows if row.get('native_path') == '/synthetic/inner')['owner'] = PID + 1
                elif change == "web":
                    rows.append(dict(row("", "document web", ancestors=(*rows[-1]['ancestors'],)), path=(1, 1, 0, 0, 7)))
                with patch.object(firefox, 'firefox_tree', return_value=rows), \
                     patch.object(firefox.time, 'monotonic', return_value=0), patch.object(firefox, 'input_command') as press, \
                     self.failure('firefox-file-picker-' + category):
                    session.load_file()
                press.assert_not_called()

    def test_bound_caption_does_not_authorize_an_unrecognized_single_shape_without_a_nested_browser(self):
        registration = object()
        session = self.bound_session(registration)
        rows = [*debugging_rows(registration)[:3], *picker_rows(OTHER_TITLE)]
        rows[-2]['path'], rows[-1]['path'] = (1, 1), (1, 1, 0)
        with patch.object(firefox, 'firefox_tree', return_value=rows), \
             patch.object(firefox.time, 'monotonic', return_value=0), patch.object(firefox, 'input_command') as press, \
             self.failure('firefox-file-picker-caption-unknown'):
            session.load_file()
        press.assert_not_called()

    def test_bound_chooser_refuses_replaced_location_identity_and_changed_full_path_before_enter(self):
        registration = object()
        for change in ('identity', 'path'):
            session = self.bound_session(registration)
            before, after = bound_picker(registration), bound_picker(registration, location=True)
            changed = bound_picker(registration, location=True)
            if change == 'identity':
                changed[-1]['native_path'] = '/personal/but-unreported-replacement'
            else:
                changed[-1]['raw_text'] += ' '
            session.wait_for_location = Mock()
            with patch.object(firefox, 'firefox_tree', side_effect=[before, after, changed]), \
                 patch.object(firefox.time, 'monotonic', return_value=0), patch.object(firefox, 'input_command') as press, \
                 self.failure('firefox-file-picker-readback'):
                session.load_file()
            self.assertEqual([call.args[1] for call in press.call_args_list], ['key', 'type'])

    def test_bound_dismissal_rechecks_the_raw_x_title_even_as_focus_returns_to_main(self):
        present = [MAIN_ROW, [*PICKER_ROW[:4], OTHER_TITLE]]
        actual = PICKER_PROPERTIES.replace(FILE_TITLE, OTHER_TITLE)
        main = str(int(MAIN, 16))
        for properties, reason in (
            (actual.replace(OTHER_TITLE, "Different title"), "firefox-file-picker-caption-window-conflict"),
            (actual.replace(f"window id # {int(MAIN, 16):#x}", "window id # 0x0000dead"),
             "firefox-file-picker-dismissal-owner"),
            (actual.replace(f"= {PID}", f"= {PID + 1}"), "firefox-file-picker-dismissal-owner"),
        ):
            session, pinned, _ = self.dismissal_session()
            session.dismissal_command.side_effect = [main, main, properties, str(PID)]
            with self.subTest(reason=reason), patch.object(firefox, "window_rows", side_effect=[present, [MAIN_ROW]]) as inventory, \
                    self.failure(reason):
                session.wait_for_dismissal(PICKER, pinned)
            self.assertEqual(inventory.call_count, 1)
            self.assertEqual(session.dismissal_command.call_count, 3)

    def dismissal_session(self, background=()):
        registration = object()
        session = self.bound_session(registration, background)
        session.wait_for_dismissal = types.MethodType(firefox.FirefoxSession.wait_for_dismissal, session)
        session.dismissal_command = Mock()
        rows = bound_picker(registration, location=True)
        pinned = firefox.picker_identity(firefox.accessible_picker(rows,
            (OTHER_TITLE,) * 8, VIEW, bound_titles=((OTHER_TITLE,) * 4, (OTHER_TITLE,) * 4)))
        return session, pinned, rows

    def test_return_observes_stale_x_inventory_until_only_the_original_browser_is_focused(self):
        session, pinned, _ = self.dismissal_session()
        main = str(int(MAIN, 16))
        present = [MAIN_ROW, [*PICKER_ROW[:4], OTHER_TITLE]]
        gone = [MAIN_ROW]
        session.dismissal_command.side_effect = [main, "1", firefox.PickerWindowRetired(), *([main] * 4)]
        with patch.object(firefox, "window_rows", side_effect=[present, present, gone, gone]) as inventory, \
                patch.object(firefox.time, "sleep"), patch.object(firefox, "input_command") as input_call:
            session.wait_for_dismissal(PICKER, pinned)
        self.assertEqual(inventory.call_count, 4)
        self.assertEqual(session.dismissed_picker, (PICKER, pinned))
        input_call.assert_not_called()

    def test_return_checks_the_full_inventory_and_refuses_a_reappearance_or_foreign_focus(self):
        main = str(int(MAIN, 16))
        present = [MAIN_ROW, [*PICKER_ROW[:4], OTHER_TITLE]]
        foreign_owner = [MAIN_ROW, [PICKER, "0", str(PID + 1), PICKER_ROW[3], OTHER_TITLE]]
        gone = [MAIN_ROW]
        for inventories, values, commands in (
            ([foreign_owner], [], 0),
            ([gone], ["17", main], 1),
            ([gone, present], [main, main], 2),
        ):
            session, pinned, _ = self.dismissal_session()
            session.dismissal_command.side_effect = values
            with self.subTest(commands=commands), patch.object(firefox, "window_rows", side_effect=inventories), \
                    self.failure("firefox-file-picker-dismissal"):
                session.wait_for_dismissal(PICKER, pinned)
            self.assertEqual(session.dismissal_command.call_count, commands)
            self.assertIsNone(session.dismissed_picker)

    def test_new_and_replaced_background_clients_cannot_be_learned_during_dismissal(self):
        known = [MAIN_ROW, COMPANION_ROW]
        main = str(int(MAIN, 16))
        for client in (FOREIGN_PICKER_ROW, [*COMPANION_ROW[:2], "902", *COMPANION_ROW[3:]]):
            session, pinned, _ = self.dismissal_session([COMPANION_ROW])
            foreign = [MAIN_ROW, client] if client[0] == COMPANION_ROW[0] else [*known, client]
            session.dismissal_command.side_effect = [main] * 4
            with self.subTest(client=client), patch.object(firefox, "window_rows", side_effect=[known, foreign, known]) as inventory, \
                    self.failure("firefox-file-picker-dismissal"):
                session.wait_for_dismissal(PICKER, pinned)
            self.assertEqual(inventory.call_count, 2)
            self.assertIsNone(session.dismissed_picker)

    def test_dismissal_and_loaded_check_keep_only_the_preexisting_companion(self):
        session, pinned, _ = self.dismissal_session([COMPANION_ROW])
        main = str(int(MAIN, 16))
        known = [MAIN_ROW, COMPANION_ROW]
        session.dismissal_command.side_effect = [main] * 4
        with patch.object(firefox, "window_rows", return_value=known):
            session.wait_for_dismissal(PICKER, pinned)
            session.require_dismissed_picker()
        self.assertEqual(session.dismissed_picker, (PICKER, pinned))
        with patch.object(firefox, "window_rows", return_value=[*known, FOREIGN_PICKER_ROW]), \
                self.failure("firefox-file-picker-dismissal"):
            session.require_dismissed_picker()

    def test_return_does_not_repeat_an_unknown_healthy_window_failure_or_exceed_the_deadline(self):
        present = [MAIN_ROW, [*PICKER_ROW[:4], OTHER_TITLE]]
        for failed, clock in ((True, [0, 0]), (False, [0, 15])):
            session, pinned, _ = self.dismissal_session()
            session.dismissal_command.side_effect = firefox.PickerReadFailed("firefox-file-picker-dismissal")
            with self.subTest(failed=failed), patch.object(firefox, "window_rows", return_value=present) as inventory, \
                    patch.object(firefox.time, "monotonic", side_effect=clock), \
                    self.failure("firefox-file-picker-dismissal"):
                session.wait_for_dismissal(PICKER, pinned)
            self.assertEqual(inventory.call_count, 2 if failed else 0)
            self.assertIsNone(session.dismissed_picker)

    def test_return_allows_an_interrupted_read_only_when_a_fresh_inventory_proves_the_exact_loss(self):
        present = [MAIN_ROW, [*PICKER_ROW[:4], OTHER_TITLE]]
        main = str(int(MAIN, 16))
        for replacement in (False, True):
            session, pinned, _ = self.dismissal_session()
            after = [MAIN_ROW, [PICKER, "0", str(PID + 1), "local", OTHER_TITLE]] if replacement else [MAIN_ROW]
            session.dismissal_command.side_effect = [firefox.PickerReadFailed("firefox-file-picker-dismissal"), *([main] * 4)]
            with self.subTest(replacement=replacement), \
                    patch.object(firefox, "window_rows", side_effect=[present, after, [MAIN_ROW], [MAIN_ROW]]), \
                    patch.object(firefox.time, "sleep"):
                if replacement:
                    with self.failure("firefox-file-picker-dismissal"):
                        session.wait_for_dismissal(PICKER, pinned)
                    self.assertEqual(session.dismissal_command.call_count, 1)
                else:
                    session.wait_for_dismissal(PICKER, pinned)
                    self.assertEqual(session.dismissed_picker, (PICKER, pinned))

    def test_return_latches_a_complete_registration_or_accessible_title_conflict(self):
        target = str(int(PICKER, 16))
        properties = PICKER_PROPERTIES.replace(FILE_TITLE, OTHER_TITLE)
        present = [MAIN_ROW, [*PICKER_ROW[:4], OTHER_TITLE]]
        for change, reason in (("registration", "firefox-file-picker-registry"),
                               ("title", "firefox-file-picker-caption-outer-conflict")):
            session, pinned, rows = self.dismissal_session()
            if change == "registration":
                rows[0]["registration"] = object()
            else:
                outer = next(item for item in rows if item["native_path"] == "/synthetic/outer")
                outer["caption"] = "Different title"
            session.dismissal_command.side_effect = [target, target, properties, str(PID)]
            with self.subTest(change=change), patch.object(firefox, "window_rows", side_effect=[present, [MAIN_ROW]]) as inventory, \
                    patch.object(firefox, "firefox_tree", return_value=rows), self.failure(reason):
                session.wait_for_dismissal(PICKER, pinned)
            self.assertEqual(inventory.call_count, 1)

    def test_return_scopes_x_window_retirement_to_the_exact_failed_resource(self):
        session, _, _ = self.dismissal_session()
        error = ("X Error of failed request:  BadWindow (invalid Window parameter)\n"
                 "  Major opcode of failed request:  20 (X_GetProperty)\n"
                 f"  Resource id in failed request:  {int(PICKER, 16):#x}\n"
                 "  Serial number of failed request:  14\n")
        for text, output, failure in ((error, b"", firefox.PickerWindowRetired),
                (error.replace("BadWindow", "BadAtom"), b"", firefox.PickerReadFailed),
                (error.replace(f"{int(PICKER, 16):#x}", f"{int(MAIN, 16):#x}"), b"", firefox.PickerReadFailed),
                (error, b"partial properties", CheckFailure)):
            failed = firefox.subprocess.CalledProcessError(1, ["xprop", "-id", PICKER],
                                                            output=output, stderr=text.encode())
            with self.subTest(failure=failure), patch.object(firefox.subprocess, "run", side_effect=failed), \
                    patch.object(firefox.time, "monotonic", return_value=0):
                with self.assertRaises(failure) as raised:
                    firefox.FirefoxSession.dismissal_command(session, 15, PICKER, "xprop", "-id", PICKER)
                self.assertIs(type(raised.exception), failure)

    def test_return_passively_waits_when_accessible_content_is_gone_but_xid_remains(self):
        session, pinned, _ = self.dismissal_session()
        session.observe_dismissing_picker = Mock(return_value=False)
        target, main = str(int(PICKER, 16)), str(int(MAIN, 16))
        present = [MAIN_ROW, [*PICKER_ROW[:4], OTHER_TITLE]]
        gone = [MAIN_ROW]
        session.dismissal_command.side_effect = [
            target, target, PICKER_PROPERTIES.replace(FILE_TITLE, OTHER_TITLE), str(PID),
            main, main, main, main,
        ]
        with patch.object(firefox, "window_rows", side_effect=[present, present, gone, gone]), \
                patch.object(firefox.time, "sleep"), patch.object(firefox, "input_command") as input_call:
            session.wait_for_dismissal(PICKER, pinned)
        self.assertEqual(session.dismissed_picker, (PICKER, pinned))
        input_call.assert_not_called()

    def test_incomplete_dismissal_never_authorizes_input_and_expires_at_original_deadline(self):
        session, pinned, _ = self.dismissal_session()
        session.observe_dismissing_picker = Mock(return_value=False)
        target = str(int(PICKER, 16))
        present = [MAIN_ROW, [*PICKER_ROW[:4], OTHER_TITLE]]
        clock = [0]
        replies = [target, target, PICKER_PROPERTIES.replace(FILE_TITLE, OTHER_TITLE), str(PID)]
        def read(*args, **kwargs):
            return replies[(session.dismissal_command.call_count - 1) % 4]
        session.dismissal_command.side_effect = read
        with patch.object(firefox, "window_rows", return_value=present), \
                patch.object(firefox.time, "monotonic", side_effect=lambda: clock[0]), \
                patch.object(firefox.time, "sleep", side_effect=lambda _: clock.__setitem__(0, clock[0] + 5)), \
                patch.object(firefox, "input_command") as native_input, \
                self.failure("firefox-file-picker-dismissal-incomplete"):
            session.wait_for_dismissal(PICKER, pinned)
        self.assertEqual(clock[0], 15)
        native_input.assert_not_called()

    def test_dismissal_incomplete_root_or_competing_native_window_remains_terminal(self):
        session, pinned, rows = self.dismissal_session()
        repeated = next(item for item in rows if item["role"] in ("dialog", "file chooser"))
        conflict = dict(repeated, native_path="/synthetic/foreign")
        viewport = Mock(return_value=VIEW)
        session.window_viewport = viewport
        for reason, observed in (("firefox-file-picker-roots", rows),
                                 ("firefox-file-picker-incomplete", [*rows, conflict])):
            failure = firefox.PickerIncomplete(reason)
            failure.rows = observed
            with self.subTest(reason=reason), patch.object(firefox, "firefox_tree", side_effect=failure):
                with self.assertRaises(CheckFailure):
                    session.observe_dismissing_picker(PICKER, pinned, MAIN_ROW[4], (OTHER_TITLE,), Mock())

    def test_incomplete_chooser_with_bound_registration_can_only_continue_observing(self):
        session, pinned, rows = self.dismissal_session()
        session.window_viewport = Mock(return_value=VIEW)
        partial = firefox.PickerIncomplete("firefox-file-picker-incomplete")
        partial.rows = [row for row in rows if row["role"] not in ("entry", "text")]
        with patch.object(firefox, "firefox_tree", side_effect=partial), \
                patch.object(firefox, "input_command") as native_input:
            self.assertFalse(session.observe_dismissing_picker(PICKER, pinned, MAIN_ROW[4], (OTHER_TITLE,), Mock()))
        native_input.assert_not_called()

    def test_return_never_inherits_a_partial_accessible_read_after_disappearance(self):
        session, pinned, _ = self.dismissal_session()
        target = str(int(PICKER, 16))
        session.dismissal_command.side_effect = [target, target, PICKER_PROPERTIES.replace(FILE_TITLE, OTHER_TITLE), str(PID)]
        present = [MAIN_ROW, [*PICKER_ROW[:4], OTHER_TITLE]]
        failure = firefox.PickerIncomplete("firefox-file-picker-incomplete")
        with patch.object(firefox, "window_rows", side_effect=[present, [MAIN_ROW]]) as inventory, \
                patch.object(firefox, "firefox_tree", side_effect=failure), self.failure("firefox-file-picker-dismissal-incomplete"):
            session.wait_for_dismissal(PICKER, pinned)
        self.assertEqual(inventory.call_count, 1)

    def test_loaded_addon_check_rejects_reappearance_and_a_changed_registration(self):
        session, pinned, _ = self.dismissal_session()
        session.dismissed_picker = PICKER, pinned
        session.wait = Mock()
        reappeared = [MAIN_ROW, [PICKER, "0", str(PID + 1), "local", OTHER_TITLE]]
        with patch.object(firefox, "window_rows", return_value=reappeared), self.failure("firefox-file-picker-dismissal"):
            session.confirm_loaded_addon()
        session.wait.assert_not_called()

        rows = debugging_rows(object(), count=1)
        rows.extend([dict(row(value, "label", ancestors=rows[-1]["ancestors"]), path=(1, 0, 0, index))
                     for index, value in enumerate((firefox.ADDON, "listing-inbox@kareero.org"), 2)])
        session.debugger_snapshot.return_value = rows, VIEW, MAIN_ROW[4]
        with patch.object(firefox, "window_rows", return_value=[MAIN_ROW]), self.failure("firefox-addon-load"):
            session.confirm_loaded_addon()
        session.wait.assert_called_once()

    def test_dismissal_command_uses_only_the_remaining_time(self):
        session, _, _ = self.dismissal_session()
        with patch.object(firefox.time, "monotonic", return_value=14.75), \
                patch.object(firefox.subprocess, "run", return_value=Mock(stdout=b"42")) as run:
            self.assertEqual(firefox.FirefoxSession.dismissal_command(session, 15, PICKER, "xdotool", "getwindowfocus"), "42")
        self.assertEqual(run.call_args.kwargs["timeout"], 0.25)

    def test_current_firefox_install_caption_requires_exact_agreement(self):
        title = "Select manifest.json file or .xpi/.zip archive"
        properties = PICKER_PROPERTIES.replace(FILE_TITLE, title)
        captions = firefox.picker_properties(properties, str(PID), PID, MAIN)
        self.assertEqual(captions, (title, title))
        for accessible, x_titles in (("", captions), (title, ()), (title, captions)):
            rows = picker_rows(accessible)
            chosen = firefox.accessible_picker(rows, x_titles, VIEW)
            self.assertIs(firefox.picker_location(chosen, VIEW), rows[1])
        for bad, refusal in ((title + " ", "extended"), (title.replace(".xpi/.zip", ".zip"), "unknown"),
                             (title + " (copy)", "extended"), (FILE_TITLE, "outer-conflict")):
            with self.subTest(bad=bad), self.failure("firefox-file-picker-caption-" + refusal):
                firefox.accessible_picker(picker_rows(bad), captions, VIEW)
        with self.failure("firefox-file-picker-caption-extended"):
            firefox.accessible_picker(picker_rows(""), (title + " (copy)",), VIEW)

    def test_require_the_exact_synthetic_fields_and_full_visible_time(self):
        expected = {"title", "employer", "source", "url", "excerpt"}
        self.assertEqual(firefox.listing_fields(preview(), VIEW), (expected, {STAMP}))
        rows = preview()
        rows[-1]["rect"] = (10, 590, 100, 25)
        self.assertEqual(firefox.listing_fields(rows, VIEW), (expected - {"excerpt"}, {STAMP}))
        rows = preview()
        rows[-2]["states"].discard("SHOWING")
        self.assertEqual(firefox.listing_fields(rows, VIEW), (expected, set()))
        for field in ("Odoo Recruitment · Job 2", firefox.URL + "-other", "2026-02-31T08:31:45.123Z (UTC)"):
            with self.failure("firefox-listing-mismatch"):
                firefox.listing_fields([row(field, "description value")], VIEW)
        with self.failure("firefox-listing-mismatch"):
            firefox.listing_fields(preview() + [row("2026-04-20T08:31:46.123Z (UTC)", "description value")], VIEW)

    def test_browser_page_is_not_a_popup_and_duplicate_popup_is_refused(self):
        fixture = (("frame", "Mozilla Firefox"), ("document web", firefox.TITLE))
        root = row(firefox.POPUP, "document web", ancestors=(("frame", "Mozilla Firefox"),))
        content = preview()
        page_text = row(firefox.EXCERPT, ancestors=fixture)
        self.assertEqual(firefox.popup([root, page_text, *content]), (root, content))
        self.assertEqual(firefox.popup([page_text]), (None, []))
        with self.failure("firefox-accessibility"):
            firefox.popup([root, dict(root)])

    def test_all_owned_window_rows_count_even_when_their_caption_is_empty(self):
        output = f"{MAIN} 0 {PID} local Debugging — Mozilla Firefox\n{PICKER} 0 {PID} local\n"
        with patch.object(firefox, "input_command", return_value=output):
            self.assertEqual(firefox.window_rows(), [MAIN_ROW, PICKER_ROW])
        with patch.object(firefox, "input_command", return_value=output.rstrip() + "  " + FILE_TITLE + " \n"):
            self.assertEqual(firefox.window_rows()[-1][4], " " + FILE_TITLE + " ")
        self.assertIsNone(firefox.picker_window_row([MAIN_ROW], MAIN))
        self.assertEqual(firefox.picker_window_row([MAIN_ROW, PICKER_ROW], MAIN), PICKER_ROW)
        for rows in ([PICKER_ROW], [MAIN_ROW, PICKER_ROW, ["0x01000003", "0", str(PID), "local", ""]],
                     [MAIN_ROW, MAIN_ROW]):
            with self.failure("firefox-file-picker-owner"):
                firefox.picker_window_row(rows, MAIN)

    def test_native_transient_and_both_owner_sources_are_required(self):
        self.assertEqual(firefox.picker_properties(PICKER_PROPERTIES, str(PID), PID, MAIN), (FILE_TITLE, FILE_TITLE))
        for changed in (PICKER_PROPERTIES.replace("0x1000001", "0x1000003"),
                        PICKER_PROPERTIES.replace("900", "901"),
                        PICKER_PROPERTIES.replace("_NET_WM_WINDOW_TYPE_DIALOG", "_NET_WM_WINDOW_TYPE_NORMAL"),
                        PICKER_PROPERTIES.replace("WM_TRANSIENT_FOR(WINDOW): window id # 0x1000001", "WM_TRANSIENT_FOR: not found.")):
            with self.failure("firefox-file-picker-owner"):
                firefox.picker_properties(changed, str(PID), PID, MAIN)
        with self.failure("firefox-file-picker-owner"):
            firefox.picker_properties(PICKER_PROPERTIES, "901", PID, MAIN)
        for changed in (PICKER_PROPERTIES.replace(f'"{FILE_TITLE}"', 'unquoted'),
                        PICKER_PROPERTIES + f'_NET_WM_NAME(UTF8_STRING) = "{FILE_TITLE}"\n'):
            with self.failure("firefox-file-picker-caption-x-property"):
                firefox.picker_properties(changed, str(PID), PID, MAIN)
        with self.failure("firefox-file-picker-caption-x-conflict"):
            firefox.picker_properties(PICKER_PROPERTIES.replace(f'WM_NAME(STRING) = "{FILE_TITLE}"',
                                                               'WM_NAME(STRING) = "Open File"'), str(PID), PID, MAIN)

    def test_chooser_appears_between_window_list_and_keyboard_observation(self):
        session = firefox.FirefoxSession(Path("firefox"), Path("/verified/listing.xpi"))
        session.process, session.window = Mock(pid=PID), MAIN
        session.owned_generation = Mock()
        main, target = int(MAIN, 16), int(PICKER, 16)
        both = [MAIN_ROW, PICKER_ROW]
        for crossing in ((main, target), (target, main), (target, target)):
            session.owned_windows = Mock(side_effect=[[MAIN_ROW], both, both])
            session.x_focus = Mock(side_effect=[crossing, (target, target), (target, target)])
            with patch.object(firefox, "input_command", side_effect=[PICKER_PROPERTIES, str(PID)]) as read:
                self.assertEqual(session.picker_owner(allow_pending=True)[0], PICKER)
            self.assertEqual([call.args[:2] for call in read.call_args_list],
                             [("xprop", "-id"), ("xdotool", "getwindowpid")])
            self.assertEqual(session.owned_windows.call_count, 3)
            self.assertEqual(session.x_focus.call_count, 3)

        for rows, crossed in (([MAIN_ROW], (target, target)), (both, (main, 123)),
                              (both, (123, target)), (both + [PICKER_ROW], (target, target))):
            session.owned_windows = Mock(side_effect=[[MAIN_ROW], rows])
            session.x_focus = Mock(return_value=crossed)
            with patch.object(firefox, "input_command") as read, self.failure("firefox-file-picker-owner"):
                session.picker_owner(allow_pending=True)
            read.assert_not_called()

        session.owned_windows = Mock(side_effect=[[MAIN_ROW], both])
        session.x_focus = Mock(return_value=(target, target))
        wrong = PICKER_PROPERTIES.replace("0x1000001", "0x1000003")
        with patch.object(firefox, "input_command", side_effect=[wrong, str(PID)]), \
             self.failure("firefox-file-picker-owner"):
            session.picker_owner(allow_pending=True)
        session.owned_windows = Mock(return_value=[MAIN_ROW])
        with self.failure("firefox-file-picker-owner"):
            session.picker_owner(PICKER)
        session.owned_windows.assert_called_once()

    def test_owner_and_x_focus_must_still_match_after_the_property_read(self):
        session = firefox.FirefoxSession(Path("firefox"), Path("/verified/listing.xpi"))
        session.process, session.window = Mock(pid=PID), MAIN
        session.owned_windows = Mock(return_value=[MAIN_ROW, PICKER_ROW])
        session.owned_generation = Mock()
        target = int(PICKER, 16)
        main = int(MAIN, 16)
        session.x_focus = Mock(side_effect=[(target, target), (target, target)])
        with patch.object(firefox, "input_command", side_effect=[PICKER_PROPERTIES, str(PID)]):
            self.assertEqual(session.picker_owner(PICKER)[0], PICKER)
        session.owned_generation.assert_called_once_with("firefox-file-picker-owner")
        session.x_focus = Mock(side_effect=[(target, target), (target, main)])
        with patch.object(firefox, "input_command", side_effect=[PICKER_PROPERTIES, str(PID)]):
            with self.failure("firefox-file-picker-owner"):
                session.picker_owner(PICKER)
        session.owned_windows = Mock(return_value=[MAIN_ROW])
        session.x_focus = Mock(return_value=(123, 123))
        with self.failure("firefox-file-picker-owner"):
            session.picker_owner(allow_pending=True)

    def test_window_list_caption_is_stable_and_agrees_with_both_x_properties(self):
        session = firefox.FirefoxSession(Path("firefox"), Path("/verified/listing.xpi"))
        session.process, session.window = Mock(pid=PID), MAIN
        session.owned_generation = Mock()
        xid = int(PICKER, 16)
        session.x_focus = Mock(return_value=(xid, xid))
        original = [MAIN_ROW, [*PICKER_ROW[:4], FILE_TITLE]]
        changed = [MAIN_ROW, [*PICKER_ROW[:4], 'Open File']]
        for before, after, reason in ((original, changed, 'window-changed'), (changed, changed, 'window-conflict')):
            session.owned_windows = Mock(side_effect=[before, after])
            with patch.object(firefox, "input_command", side_effect=[PICKER_PROPERTIES, str(PID)]), \
                 self.failure('firefox-file-picker-caption-' + reason):
                session.picker_owner(PICKER)

    def test_chooser_caption_may_be_on_either_surface_and_outer_bounds_may_be_larger(self):
        for caption, rows in (((FILE_TITLE,), picker_rows()), ((), picker_rows(FILE_TITLE)),
                              ((FILE_TITLE,), picker_rows(FILE_TITLE))):
            chosen = firefox.accessible_picker(rows, caption, VIEW)
            self.assertIsNotNone(chosen)
            self.assertEqual(firefox.picker_location(chosen, VIEW), rows[1])
        for caption, rows, refusal in ((("Unexpected window",), picker_rows(FILE_TITLE), 'unknown'),
                              ((FILE_TITLE,), picker_rows("Open File"), 'outer-conflict'),
                              ((), picker_rows(), 'missing'), ((FILE_TITLE,), picker_rows("Other window"), 'unknown')):
            with self.failure("firefox-file-picker-caption-" + refusal):
                firefox.accessible_picker(rows, caption, VIEW)
        named = picker_rows(FILE_TITLE, "dialog")
        self.assertIsNone(firefox.accessible_picker(named, (FILE_TITLE,), VIEW))
        parents = named[1]["ancestors"]
        named.extend([dict(row("Open", "button", ancestors=parents), path=(1, 0, 2)),
                      dict(row("Cancel", "button", ancestors=parents), path=(1, 0, 3)),
                      dict(row("", "tree table", ancestors=parents), path=(1, 0, 4))])
        self.assertIsNotNone(firefox.accessible_picker(named, (FILE_TITLE,), VIEW))

    def test_location_must_remain_in_the_native_chooser_and_cannot_be_a_search_field(self):
        stable = picker_rows(field_name="")
        for changed in (dict(stable[1], name="Search"), dict(stable[1], labelled_by="Search files"),
                        dict(stable[1], rect=(20, 590, 350, 30)),
                        dict(stable[1], states={"SHOWING", "VISIBLE", "FOCUSED"})):
            chosen = firefox.accessible_picker([stable[0], changed], (FILE_TITLE,), VIEW)
            self.assertIsNone(firefox.picker_location(chosen, VIEW))
        web = dict(stable[1], ancestors=POPUP, path=(2, 0, 0))
        delayed = firefox.accessible_picker([stable[0], web], (FILE_TITLE,), VIEW)
        self.assertIsNone(firefox.picker_location(delayed, VIEW))
        duplicate = dict(stable[1], path=(1, 0, 1))
        with self.failure("firefox-file-picker-focus"):
            firefox.accessible_picker([*stable, duplicate], (FILE_TITLE,), VIEW)
        duplicate["states"] = duplicate["states"] - {"FOCUSED"}
        self.assertIsNone(firefox.picker_location(firefox.accessible_picker([*stable, duplicate], (FILE_TITLE,), VIEW), VIEW))
        self.assertEqual(firefox.picker_location(firefox.accessible_picker(stable, (FILE_TITLE,), VIEW), VIEW), stable[1])

    def test_native_tree_discards_a_good_field_when_a_later_observation_fails(self):
        visible = {"VISIBLE", "SHOWING", "ENABLED", "SENSITIVE"}
        field = native_node("entry", "Location:", visible | {"FOCUSED", "FOCUSABLE", "EDITABLE"})
        sibling = native_node("label", "Other", set())
        chooser = native_node("file chooser", FILE_TITLE, visible | {"ACTIVE"}, [field, sibling])
        application = native_node("application", "Firefox", visible, [chooser])
        desktop = native_node("desktop frame", "Desktop", visible, [application])
        registry = Mock()
        registry.getDesktop.return_value = desktop
        constants = {"STATE_" + name: name for name in firefox.STATES}
        with patch.multiple(firefox.pyatspi, create=True, Registry=registry, DESKTOP_COORDS=0,
                            RELATION_LABELLED_BY=1, **constants), \
             patch.object(firefox, "normalize", side_effect=lambda text: " ".join(text.split())), \
             patch.object(firefox, "get_text", return_value=""), patch.object(firefox, "relations", return_value=""):
            complete = firefox.firefox_tree(PID, chooser_only=True)
            self.assertIsNotNone(firefox.picker_location(firefox.accessible_picker(complete, (FILE_TITLE,), VIEW), VIEW))
            self.assertTrue(any(item["role"] == "label" and item["name"] == "Other" for item in complete))
            for failure in ("sibling", "state", "name"):
                chooser.getChildAtIndex.side_effect = [field, sibling]
                application.getChildAtIndex.side_effect = [chooser]
                desktop.getChildAtIndex.side_effect = [application]
                sibling.getState.side_effect = None
                if failure == "sibling":
                    chooser.getChildAtIndex.side_effect = [field, RuntimeError("unavailable sibling")]
                elif failure == "state":
                    sibling.getState.side_effect = RuntimeError("unavailable state")
                if failure == "name":
                    with patch.object(type(sibling), "name", new_callable=PropertyMock, create=True) as name:
                        name.side_effect = RuntimeError("unavailable name")
                        with self.failure("firefox-file-picker-incomplete"):
                            firefox.firefox_tree(PID, chooser_only=True)
                else:
                    with self.subTest(failure=failure), self.failure("firefox-file-picker-incomplete"):
                        firefox.firefox_tree(PID, chooser_only=True)

    def test_only_the_proven_background_document_is_opaque_to_the_chooser_observation(self):
        visible = {"VISIBLE", "SHOWING", "ENABLED", "SENSITIVE"}
        content = native_node("heading", "Debugging content", visible)
        document = native_node("document web", firefox.DEBUG, visible, [content])
        frame = native_node("frame", MAIN_ROW[4], visible, [document])
        field = native_node("entry", "Location:", visible | {"FOCUSED", "FOCUSABLE", "EDITABLE"})
        chooser = native_node("file chooser", FILE_TITLE, visible | {"ACTIVE"}, [field])
        app = native_node("application", "Firefox", visible, [frame, chooser])
        other = native_node("application", "Other", visible, owner=PID + 1)
        desktop = native_node("desktop frame", "Desktop", visible, [app, other])
        registry = Mock()
        registry.getDesktop.return_value = desktop
        constants = {"STATE_" + name: name for name in firefox.STATES}
        with patch.multiple(firefox.pyatspi, create=True, Registry=registry, DESKTOP_COORDS=0,
                            RELATION_LABELLED_BY=1, **constants), \
             patch.object(firefox, "normalize", side_effect=lambda text: " ".join(text.split())), \
             patch.object(firefox, "get_text", return_value=""), patch.object(firefox, "relations", return_value=""), \
             patch.object(firefox, "belongs", side_effect=lambda candidate, expected: candidate == expected):
            document.getChildAtIndex.side_effect = RuntimeError("background inaccessible")
            rows = firefox.firefox_tree(PID, chooser_only=True, browser_caption=MAIN_ROW[4])
            self.assertTrue(any(item["role"] == "document web" for item in rows))
            self.assertIsNotNone(firefox.picker_location(firefox.accessible_picker(rows, (FILE_TITLE,), VIEW), VIEW))
            document.getChildAtIndex.assert_not_called()
            for caption in (None, "Different — Mozilla Firefox"):
                with self.failure("firefox-file-picker-roots"):
                    firefox.firefox_tree(PID, chooser_only=True, browser_caption=caption)
            unknown = native_node("unknown", "", visible, [document])
            frame.getChildAtIndex.side_effect = lambda index: [unknown][index]
            with self.failure("firefox-file-picker-roots"):
                firefox.firefox_tree(PID, chooser_only=True, browser_caption=MAIN_ROW[4])
            frame.getChildAtIndex.side_effect = lambda index: [document][index]
            document.getChildAtIndex.side_effect = lambda index: [content][index]
            full = firefox.firefox_tree(PID)
            self.assertTrue(any(item["name"] == "Debugging content" for item in full))

            desktop.childCount = 1
            desktop.getChildAtIndex.side_effect = lambda index: [other][index]
            with self.failure("firefox-file-picker-registry"):
                firefox.firefox_tree(PID, chooser_only=True, browser_caption=MAIN_ROW[4])
            desktop.childCount = 2
            desktop.getChildAtIndex.side_effect = lambda index: [app, other][index]
            for owner in (PID, None, 0):
                other.get_process_id.return_value = owner
                with self.subTest(owner=owner), self.failure("firefox-file-picker-registry"):
                    firefox.firefox_tree(PID, chooser_only=True, browser_caption=MAIN_ROW[4])
            other.get_process_id.return_value = PID + 1
            app.getChildAtIndex.side_effect = [frame, RuntimeError("unavailable native root")]
            with self.failure("firefox-file-picker-roots"):
                firefox.firefox_tree(PID, chooser_only=True, browser_caption=MAIN_ROW[4])
            app.getChildAtIndex.side_effect = lambda index: [frame, chooser][index]
            with patch.object(type(app), "childCount", new_callable=PropertyMock, create=True) as count:
                count.side_effect = [2, 3]
                with self.failure("firefox-file-picker-roots"):
                    firefox.firefox_tree(PID, chooser_only=True, browser_caption=MAIN_ROW[4])
            chooser.childCount = 2
            chooser.getChildAtIndex.side_effect = lambda index: [field, document][index]
            document.getChildAtIndex.side_effect = RuntimeError("embedded document")
            rows = firefox.firefox_tree(PID, chooser_only=True, browser_caption=MAIN_ROW[4])
            with self.failure("firefox-file-picker-shape"):
                firefox.accessible_picker(rows, (FILE_TITLE,), VIEW)

    def test_single_and_named_dialog_shapes_refuse_hidden_competitors_and_focus(self):
        for role in ("file chooser", "dialog"):
            rows = picker_rows(FILE_TITLE, role)
            parents = rows[1]["ancestors"]
            if role == "dialog":
                rows.extend(dict(row(name, kind, ancestors=parents), path=(1, 0, index))
                            for index, (name, kind) in enumerate((("Open", "button"), ("Cancel", "button"),
                                                                ("", "tree table")), 2))
            self.assertIsNotNone(firefox.accessible_picker(rows, (FILE_TITLE,), VIEW))
            hidden = dict(row("Hidden", "text", ancestors=parents), path=(1, 0, 7), states={"FOCUSED"})
            with self.failure("firefox-file-picker-focus"):
                firefox.accessible_picker([*rows, hidden], (FILE_TITLE,), VIEW)
            rows[1]["states"].discard("FOCUSED")
            with self.failure("firefox-file-picker-focus"):
                firefox.accessible_picker([*rows, hidden], (FILE_TITLE,), VIEW)
            rows[1]["states"].add("FOCUSED")
            for competing_role in ("dialog", "file chooser"):
                peer = dict(row("", competing_role, ancestors=rows[0]["ancestors"]), path=(1, 1), states=set())
                with self.subTest(role=role, peer=competing_role), self.failure("firefox-file-picker-shape"):
                    firefox.accessible_picker([*rows, peer], (FILE_TITLE,), VIEW)

    def test_dialog_and_chooser_chain_checks_the_whole_dialog_before_location_input(self):
        app = (("application", "Firefox"),)
        dialog = dict(row(FILE_TITLE, "dialog", ancestors=app), path=(1, 0), native_path="/dialog")
        dialog['states'].add('ACTIVE')
        chooser = dict(row(FILE_TITLE, "file chooser", ancestors=(*app, ("dialog", FILE_TITLE))),
                       path=(1, 0, 0), native_path="/chooser")
        field = dict(row("Location:", "entry", ancestors=(*chooser["ancestors"], ("file chooser", FILE_TITLE)),
                         focused=True), path=(1, 0, 0, 0), labelled_by="")
        field["states"].add("EDITABLE")
        rows = [dialog, chooser, field]
        chosen = firefox.accessible_picker(rows, (FILE_TITLE,), VIEW)
        self.assertIs(firefox.picker_location(chosen, VIEW), field)
        pinned = firefox.picker_identity(chosen)
        dialog["native_path"] = "/changed"
        with self.failure("firefox-file-picker-shape"):
            firefox.accessible_picker(rows, (FILE_TITLE,), VIEW, pinned)
        outsider = dict(row("Hidden", "text", ancestors=chooser["ancestors"]), path=(1, 0, 1), states={"FOCUSED"})
        with self.failure("firefox-file-picker-focus"):
            firefox.accessible_picker([*rows, outsider], (FILE_TITLE,), VIEW)

    def test_final_failure_allowlist_contains_the_fixed_chooser_categories(self):
        for category in ("registry", "roots", "incomplete", "caption"):
            self.assertIn("firefox-file-picker-" + category, FIREFOX_FAILURES)
        for category in ("x-property", "x-conflict", "window-changed", "window-conflict", "outer-conflict",
                         "inner", "missing", "unknown", "extended", "changed"):
            self.assertIn("firefox-file-picker-caption-" + category, FIREFOX_FAILURES)

    def test_hidden_outer_chooser_cannot_be_authorized_by_the_showing_inner(self):
        rows = nested_picker(location=True)
        rows[1]["name"] = ""
        rows[2]["ancestors"] = (*rows[2]["ancestors"][:-1], ("file chooser", ""))
        rows[-1]["ancestors"] = (*rows[-1]["ancestors"][:-1], ("file chooser", ""))
        rows[0]["states"].discard("SHOWING")
        rows[-1]["states"].discard("EDITABLE")
        self.assertIsNone(firefox.accessible_picker(rows, (FILE_TITLE,), VIEW))
        self.assertIsNone(firefox.accessible_picker(rows[1:], (FILE_TITLE,), VIEW))
        rows[0]["states"].add("SHOWING")
        rows[-1]["states"].add("EDITABLE")
        recovered = firefox.accessible_picker(rows, (FILE_TITLE,), VIEW)
        self.assertEqual(firefox.picker_location(recovered, VIEW), rows[-1])
        pinned = firefox.picker_identity(recovered)
        rows[0]["states"].discard("SHOWING")
        with self.failure("firefox-file-picker-shape"):
            firefox.accessible_picker(rows, (FILE_TITLE,), VIEW, pinned)

    def test_incomplete_native_observation_waits_before_typing_and_return(self):
        session = firefox.FirefoxSession(Path("firefox"), Path("/verified/listing.xpi"))
        session.wait_for_picker = Mock(return_value=PICKER)
        session.picker_owner = Mock(return_value=(PICKER, (FILE_TITLE,), MAIN_ROW[4]))
        session.process = Mock(pid=PID)
        session.window_viewport = Mock(return_value=VIEW)
        session.wait_for_location = Mock()
        session.wait_for_dismissal = Mock()
        complete = picker_rows(FILE_TITLE)
        for observations, issued, phase in (
                ([], [], "opening"), ([complete], ["key"], "location"),
                ([complete, complete], ["key", "type"], "readback")):
            incomplete = firefox.PickerIncomplete("firefox-file-picker-incomplete")
            clock = [0]

            def read(*args, **kwargs):
                if pending:
                    return pending.pop(0)
                clock[0] = 15
                raise incomplete

            pending = list(observations)
            with self.subTest(phase=phase), patch.object(firefox, "firefox_tree", side_effect=read), \
                 patch.object(firefox.time, "monotonic", side_effect=lambda: clock[0]), \
                 patch.object(firefox.time, "sleep"), patch.object(firefox, "input_command") as input_call:
                with self.failure(f"firefox-file-picker-{phase}-incomplete"):
                    session.load_file()
                self.assertEqual([call.args[1] for call in input_call.call_args_list], issued)

    def test_complete_reobservation_recovers_without_using_partial_rows(self):
        session = firefox.FirefoxSession(Path("firefox"), Path("/verified/listing.xpi"))
        session.wait_for_picker = Mock(return_value=PICKER)
        session.picker_owner = Mock(return_value=(PICKER, (FILE_TITLE,), MAIN_ROW[4]))
        session.process = Mock(pid=PID)
        session.window_viewport = Mock(return_value=VIEW)
        session.wait_for_location = Mock()
        session.wait_for_dismissal = Mock()
        events = []
        observations = iter([None, picker_rows(FILE_TITLE)] * 3)

        def observe(*args, **kwargs):
            value = next(observations)
            events.append("complete" if value is not None else "incomplete")
            if value is None:
                raise firefox.PickerIncomplete("firefox-file-picker-roots")
            return value

        with patch.object(firefox, "firefox_tree", side_effect=observe), \
             patch.object(firefox.time, "monotonic", return_value=0), patch.object(firefox.time, "sleep"), \
             patch.object(firefox, "input_command", side_effect=lambda *args, **kwargs: events.append(args[1])):
            session.load_file()
        self.assertEqual(events, ["incomplete", "complete", "key", "incomplete", "complete", "type",
                                  "incomplete", "complete", "key"])
        self.assertEqual(session.picker_owner.call_count, 12)

    def test_native_observation_refusals_do_not_authorize_the_next_input(self):
        session = firefox.FirefoxSession(Path("firefox"), Path("/verified/listing.xpi"))
        session.wait_for_picker = Mock(return_value=PICKER)
        session.picker_owner = Mock(return_value=(PICKER, (FILE_TITLE,), MAIN_ROW[4]))
        session.process = Mock(pid=PID)
        session.window_viewport = Mock(return_value=VIEW)
        session.wait_for_location = Mock()
        session.wait_for_dismissal = Mock()
        complete = picker_rows(FILE_TITLE)
        for reason in ("registry", "roots", "incomplete", "caption", "shape", "focus"):
            category = "firefox-file-picker-" + reason
            for phase, observations, issued in (
                ("opening", [], []), ("location", [complete], ["key"]),
                ("readback", [complete, complete], ["key", "type"]),
            ):
                expected = f"firefox-file-picker-{phase}-incomplete" if reason == "incomplete" else category
                with self.subTest(reason=reason, issued=issued), \
                     patch.object(firefox, "firefox_tree", side_effect=[*observations, CheckFailure(category)]), \
                     patch.object(firefox.time, "monotonic", return_value=0), \
                     patch.object(firefox, "input_command") as input_call, self.failure(expected):
                    session.load_file()
                self.assertEqual([call.args[1] for call in input_call.call_args_list], issued)

    def test_one_active_gtk_chooser_contains_an_inactive_browsing_widget(self):
        before = nested_picker()
        initial = firefox.accessible_picker(before, (FILE_TITLE,), VIEW)
        self.assertIsNotNone(initial)
        self.assertIsNone(firefox.picker_location(initial, VIEW))
        pinned = firefox.picker_identity(initial)
        after = nested_picker(location=True)
        current = firefox.accessible_picker(after, (FILE_TITLE,), VIEW, pinned)
        self.assertEqual(firefox.picker_location(current, VIEW), after[-1])
        self.assertEqual(firefox.picker_identity(current), pinned)
        self.assertTrue({"ACTIVE", "EDITABLE"} <= set(firefox.STATES))
        # A visible inner descriptive name is not a competing window title.
        self.assertEqual(firefox.picker_identity(firefox.accessible_picker(after, (), VIEW, pinned)), pinned)
        with self.failure("firefox-file-picker-caption-outer-conflict"):
            firefox.accessible_picker(after, ("Open File",), VIEW, pinned)

    def test_active_dialog_owns_one_inactive_browser_and_requires_both_outer_titles(self):
        before = nested_picker(outer_role="dialog")
        initial = firefox.accessible_picker(before, (FILE_TITLE,), VIEW)
        self.assertIsNone(firefox.picker_location(initial, VIEW))
        pinned = firefox.picker_identity(initial)
        after = nested_picker(outer_role="dialog", location=True)
        chosen = firefox.accessible_picker(after, (FILE_TITLE,), VIEW, pinned)
        self.assertIs(firefox.picker_location(chosen, VIEW), after[-1])
        self.assertEqual(firefox.picker_identity(chosen), pinned)
        # A browser label equal to the agreed outer title remains harmless.
        agreed = nested_picker(outer_role="dialog", inner_title=FILE_TITLE, location=True)
        self.assertIsNotNone(firefox.accessible_picker(agreed, (FILE_TITLE,), VIEW))
        for rows, captions, category in (
                (after, (), "missing"),
                (nested_picker(outer_role="dialog", outer_title="", location=True), (FILE_TITLE,), "missing"),
                (nested_picker(outer_role="dialog", inner_title="Open File", location=True), (FILE_TITLE,), "inner"),
                (after, ("Open File",), "outer-conflict")):
            with self.subTest(category=category), self.failure("firefox-file-picker-caption-" + category):
                firefox.accessible_picker(rows, captions, VIEW)
        for change in ("active-inner", "inactive-outer", "hidden-focus", "displaced-focus"):
            rows = nested_picker(outer_role="dialog", location=True)
            category = "shape"
            if change == "active-inner":
                rows[1]["states"].add("ACTIVE")
            elif change == "inactive-outer":
                rows[0]["states"].remove("ACTIVE")
            elif change == "hidden-focus":
                category = "focus"
                rows[-1]["states"].remove("SHOWING")
            else:
                category = "focus"
                rows[-1]["states"].remove("FOCUSED")
                rows[3]["states"].add("FOCUSED")
            with self.subTest(change=change), self.failure("firefox-file-picker-" + category):
                firefox.accessible_picker(rows, (FILE_TITLE,), VIEW)

    def test_embedded_browser_cannot_override_the_title_of_either_outer_shape(self):
        for outer in ("dialog", "file chooser"):
            rows = nested_picker(outer_role=outer, inner_title="Open File", location=True)
            with self.failure("firefox-file-picker-caption-inner"):
                firefox.accessible_picker(rows, (FILE_TITLE,), VIEW)
        rows = nested_picker(outer_title="", inner_title=FILE_TITLE, location=True)
        with self.failure("firefox-file-picker-caption-missing"):
            firefox.accessible_picker(rows, (), VIEW)

    def test_agreed_title_is_pinned_before_and_after_location_and_path_input(self):
        for outer in ("file chooser", "dialog"):
            before_rows = nested_picker(outer_role=outer)
            first = firefox.accessible_picker(before_rows, (FILE_TITLE,), VIEW)
            after_rows = nested_picker(outer_role=outer, location=True)
            current = firefox.accessible_picker(after_rows, (FILE_TITLE,), VIEW)
            changed_rows = nested_picker(outer_role=outer, outer_title="Open File", location=True)
            changed = firefox.accessible_picker(changed_rows, ("Open File",), VIEW)
            with self.failure("firefox-file-picker-caption-changed"):
                firefox.accessible_picker(changed_rows, ("Open File",), VIEW, firefox.picker_identity(first))
            session = firefox.FirefoxSession(Path("firefox"), Path("/verified/listing.xpi"))
            session.wait_for_picker = Mock(return_value=PICKER)
            session.wait_for_location = Mock()
            session.wait_for_dismissal = Mock()
            for choices, issued in (([first, changed], ['key']), ([first, current, changed], ['key', 'type'])):
                session.observe_picker = Mock(side_effect=[(choice, VIEW) for choice in choices])
                with patch.object(firefox, 'input_command') as input_call, self.failure('firefox-file-picker-caption-changed'):
                    session.load_file()
                self.assertEqual([call.args[1] for call in input_call.call_args_list], issued)

    def test_title_change_during_accessible_observation_and_before_dismissal_is_refused(self):
        session = firefox.FirefoxSession(Path("firefox"), Path("/verified/listing.xpi"))
        session.process, session.window = Mock(pid=PID), MAIN
        session.window_viewport = Mock(return_value=VIEW)
        session.picker_owner = Mock(side_effect=[(PICKER, (FILE_TITLE,), MAIN_ROW[4]),
                                                 (PICKER, ('Open File',), MAIN_ROW[4])])
        with patch.object(firefox, 'firefox_tree', return_value=picker_rows('Open File')), \
             self.failure('firefox-file-picker-caption-changed'):
            session.observe_picker(PICKER)
        pinned = firefox.picker_identity(firefox.accessible_picker(picker_rows(FILE_TITLE), (FILE_TITLE,), VIEW))
        session, _, _ = self.dismissal_session()
        with patch.object(firefox, "window_rows", return_value=[MAIN_ROW, [*PICKER_ROW[:4], 'Open File']]), \
                self.failure('firefox-file-picker-caption-changed'):
            session.wait_for_dismissal(PICKER, pinned)

    def test_partial_first_chooser_contradictions_cannot_authorize_later_input(self):
        registration = object()
        for change in ("caption", "owner", "web", "frame", "document", "registration", "inner-active", "sibling-focus"):
            with self.subTest(change=change):
                session = self.bound_session(registration)
                session.wait_for_picker = Mock(return_value=PICKER)
                healthy = bound_picker(registration, location=True)
                observed = [dict(item) for item in healthy]
                outer = observed[3]
                if change == "caption":
                    outer["caption"] = "Different title"
                elif change == "owner":
                    outer["owner"] = PID + 1
                elif change == "web":
                    observed.append(dict(row("Unexpected", "document web",
                                             ancestors=(*outer["ancestors"], (outer["role"], outer["name"]))),
                                         path=(*outer["path"], 8), native_path="/unexpected", owner=PID))
                elif change == "frame":
                    observed[1]["native_path"] += "-substitute"
                elif change == "document":
                    observed[2]["native_path"] += "-substitute"
                elif change == "inner-active":
                    inner = next(item for item in observed[4:] if item["role"] == "file chooser")
                    inner["states"] = inner["states"] | {"ACTIVE"}
                elif change == "sibling-focus":
                    observed[4]["states"] = observed[4]["states"] | {"FOCUSED"}
                else:
                    observed[0]["registration"] = object()
                partial = firefox.PickerIncomplete(firefox.PICKER_INCOMPLETE)
                partial.rows = observed
                with patch.object(firefox, "firefox_tree", side_effect=[partial, healthy]) as tree, \
                        patch.object(firefox, "input_command") as native_input, \
                        (self.failure("firefox-file-picker-focus-dialog-partial") if change == "sibling-focus"
                         else self.assertRaises(CheckFailure)):
                    session.load_file()
                tree.assert_called_once()
                native_input.assert_not_called()

    def test_title_observed_before_a_complete_chooser_cannot_be_replaced(self):
        def owned(title):
            return (PICKER, (title,) if title else (), MAIN_ROW[4])

        first, changed, untitled = owned(FILE_TITLE), owned('Open File'), owned('')
        later = nested_picker(outer_role="dialog", outer_title='Open File', location=True)
        for title_reads, trees in (
                ([first, changed, changed], [later]),
                ([None, first, changed, changed], [later]),
                ([untitled, first, first, changed, changed],
                 [firefox.PickerIncomplete('firefox-file-picker-incomplete'), later]),
                ([untitled, first, first, changed, changed], [[], later]),
                ([first, untitled, untitled], [picker_rows('Open File')])):
            session = firefox.FirefoxSession(Path("firefox"), Path("/verified/listing.xpi"))
            session.process, session.window = Mock(pid=PID), MAIN
            session.picker_owner = Mock(side_effect=title_reads)
            session.window_viewport = Mock(return_value=VIEW)
            with self.subTest(presentation=title_reads), patch.object(firefox, 'firefox_tree', side_effect=trees), \
                 patch.object(firefox.time, 'monotonic', return_value=0), patch.object(firefox.time, 'sleep'), \
                 patch.object(firefox, 'input_command') as input_call, self.failure('firefox-file-picker-caption-changed'):
                session.load_file()
            input_call.assert_not_called()

    def test_retained_x_title_constraints_do_not_replace_fresh_titles(self):
        def owned(title):
            return (PICKER, (title,) if title else (), MAIN_ROW[4])

        first, untitled = owned(FILE_TITLE), owned('')
        for rows in (picker_rows(), nested_picker(outer_role="dialog", location=True)):
            session = firefox.FirefoxSession(Path("firefox"), Path("/verified/listing.xpi"))
            session.process, session.window = Mock(pid=PID), MAIN
            session.picker_owner = Mock(side_effect=[first, untitled, untitled])
            session.window_viewport = Mock(return_value=VIEW)
            with patch.object(firefox, 'firefox_tree', return_value=rows), \
                 patch.object(firefox.time, 'monotonic', return_value=0), patch.object(firefox, 'input_command') as press, \
                 self.failure('firefox-file-picker-caption-missing'):
                session.load_file()
            press.assert_not_called()

        for presentation, observations in ((first, first), (untitled, first), (first, untitled), (untitled, untitled)):
            session = firefox.FirefoxSession(Path("firefox"), Path("/verified/listing.xpi"))
            session.process, session.window = Mock(pid=PID), MAIN
            session.picker_owner = Mock(side_effect=[presentation, *([observations] * 6)])
            session.window_viewport = Mock(return_value=VIEW)
            session.wait_for_location = Mock()
            session.wait_for_dismissal = Mock()
            with patch.object(firefox, 'firefox_tree', return_value=picker_rows(FILE_TITLE)), \
                 patch.object(firefox.time, 'monotonic', return_value=0), patch.object(firefox, 'input_command') as press:
                session.load_file()
            self.assertEqual([call.args[1] for call in press.call_args_list], ['key', 'type', 'key'])

    def test_return_requires_same_title_until_the_original_browser_regains_focus(self):
        session, pinned, rows = self.dismissal_session()
        present = [MAIN_ROW, [*PICKER_ROW[:4], OTHER_TITLE]]
        main, target = str(int(MAIN, 16)), str(int(PICKER, 16))
        props = PICKER_PROPERTIES.replace(FILE_TITLE, OTHER_TITLE)
        session.dismissal_command.side_effect = [target, target, props, str(PID), *([main] * 4)]
        with patch.object(firefox, "window_rows", side_effect=[present, [MAIN_ROW], [MAIN_ROW], [MAIN_ROW]]), \
                patch.object(firefox, "firefox_tree", return_value=rows) as tree, \
                patch.object(firefox.time, 'monotonic', return_value=0), patch.object(firefox.time, 'sleep'):
            session.wait_for_dismissal(PICKER, pinned)
        tree.assert_called_once_with(PID, chooser_only=True, browser_caption=MAIN_ROW[4])
        self.assertEqual(session.dismissed_picker, (PICKER, pinned))

    def test_nested_chooser_rejects_disconnected_or_competing_windows_and_web_content(self):
        for change in ("sibling", "disconnected", "active-inner", "inactive-outer", "third", "dialog", "web", "same-native-path"):
            rows = nested_picker(location=True)
            if change == "sibling":
                rows[1]["path"] = (1, 2)
            elif change == "disconnected":
                rows[1]["ancestors"] = (("application", "Elsewhere"),)
            elif change == "active-inner":
                rows[1]["states"].add("ACTIVE")
            elif change == "inactive-outer":
                rows[0]["states"].remove("ACTIVE")
            elif change in ("third", "dialog"):
                rows.append(dict(rows[1], path=(1, 1, 3), native_path="/synthetic/extra",
                                 role="dialog" if change == "dialog" else "file chooser"))
            elif change == "web":
                rows.append(dict(row("", "document web", ancestors=rows[1]["ancestors"], visible=False), path=(1, 1, 7)))
            else:
                rows[1]["native_path"] = rows[0]["native_path"]
            with self.subTest(change=change), self.failure("firefox-file-picker-shape"):
                firefox.accessible_picker(rows, (FILE_TITLE,), VIEW)

    def test_nested_chooser_focus_and_location_are_strictly_inside_the_inner_widget(self):
        rows = nested_picker(location=True)
        rows[3]["states"].add("FOCUSED")
        with self.failure("firefox-file-picker-focus"):
            firefox.accessible_picker(rows, (FILE_TITLE,), VIEW)
        rows[-1]["states"].remove("FOCUSED")
        with self.failure("firefox-file-picker-focus"):
            firefox.accessible_picker(rows, (FILE_TITLE,), VIEW)
        for change in ("noneditable", "nonfocusable", "search", "clipped", "disabled"):
            rows = nested_picker(location=True)
            field = rows[-1]
            if change == "noneditable":
                field["states"].remove("EDITABLE")
            elif change == "nonfocusable":
                field["states"].remove("FOCUSABLE")
            elif change == "search":
                field["name"] = "Search"
            elif change == "clipped":
                field["rect"] = (20, 590, 350, 30)
            else:
                field["states"].remove("ENABLED")
            with self.subTest(change=change):
                self.assertIsNone(firefox.picker_location(firefox.accessible_picker(rows, (FILE_TITLE,), VIEW), VIEW))

    def test_nested_chooser_chain_cannot_disappear_or_change_at_either_input(self):
        initial = firefox.accessible_picker(nested_picker(), (FILE_TITLE,), VIEW)
        current = firefox.accessible_picker(nested_picker(location=True), (FILE_TITLE,), VIEW)
        pinned = firefox.picker_identity(initial)
        for replacement in ([nested_picker()[0]], picker_rows(FILE_TITLE), []):
            with self.failure("firefox-file-picker-shape"):
                firefox.accessible_picker(replacement, (FILE_TITLE,), VIEW, pinned)
        changed = nested_picker(location=True)
        changed[1]["native_path"] = "/synthetic/replaced"
        with self.failure("firefox-file-picker-shape"):
            firefox.accessible_picker(changed, (FILE_TITLE,), VIEW, pinned)
        wrong = firefox.accessible_picker(picker_rows(FILE_TITLE), (FILE_TITLE,), VIEW)
        session = firefox.FirefoxSession(Path("firefox"), Path("/verified/listing.xpi"))
        session.wait_for_picker = Mock(return_value=PICKER)
        session.wait_for_location = Mock()
        session.wait_for_dismissal = Mock()
        for observations, issued in (([initial, wrong], ["key"]), ([initial, current, wrong], ["key", "type"])):
            session.observe_picker = Mock(side_effect=[(choice, VIEW) for choice in observations])
            with patch.object(firefox, "input_command") as input_call:
                with self.failure("firefox-file-picker-shape"):
                    session.load_file()
            self.assertEqual([call.args[1] for call in input_call.call_args_list], issued)

    def test_a_delayed_focus_cannot_replace_the_nested_shape_with_a_single_window(self):
        rows = nested_picker()
        rows[2]["states"].discard("FOCUSED")
        pending = firefox.accessible_picker(rows, (FILE_TITLE,), VIEW)
        self.assertIsNone(pending[2])
        pinned = firefox.picker_identity(pending)
        self.assertIsNone(firefox.picker_location(pending, VIEW))
        with self.failure("firefox-file-picker-shape"):
            firefox.accessible_picker(picker_rows(FILE_TITLE), (FILE_TITLE,), VIEW, pinned)
        chosen = firefox.accessible_picker(nested_picker(), (FILE_TITLE,), VIEW, pinned)
        self.assertEqual(firefox.picker_identity(chosen), pinned)

    def test_readback_is_complete_raw_text_and_never_uses_normalized_text(self):
        node = Mock()
        iface = node.queryText.return_value
        iface.characterCount = 8
        iface.getText.return_value = "a  b\n c "
        self.assertEqual(firefox.raw_field_text(node), "a  b\n c ")
        iface.getText.assert_called_once_with(0, 8)
        iface.characterCount = 9
        self.assertIsNone(firefox.raw_field_text(node))
        iface.characterCount = 14001
        self.assertIsNone(firefox.raw_field_text(node))

    def test_picker_focus_diagnoses_stop_the_actual_load_before_next_input(self):
        good = firefox.accessible_picker(picker_rows(), (FILE_TITLE,), VIEW)
        for phase, observations, expected_inputs in (
                ("dialog", [], []), ("location", [good], ["key"]),
                ("readback", [good, good], ["key", "type"]),
                ("dismissal", [good, good, good], ["key", "type", "key"])):
            for predicate in ("competing", "outside", "hidden"):
                with self.subTest(phase=phase, predicate=predicate):
                    session = firefox.FirefoxSession(Path("firefox"), Path("/verified/listing.xpi"))
                    session.wait_for_picker = Mock(return_value=PICKER)
                    bad = picker_rows()
                    if predicate == "competing":
                        bad[0]["states"].add("FOCUSED")
                    elif predicate == "hidden":
                        bad[-1]["states"].discard("SHOWING")
                    else:
                        bad = nested_picker(location=True)
                        bad[-1]["states"].discard("FOCUSED")
                        bad[0]["states"].add("FOCUSED")
                    def observe(*args, **kwargs):
                        if observations_copy:
                            return observations_copy.pop(0), VIEW
                        return firefox.accessible_picker(bad, (FILE_TITLE,), VIEW), VIEW
                    observations_copy = list(observations)
                    session.observe_picker = Mock(side_effect=observe)
                    session.wait_for_location = Mock()
                    session.wait_for_dismissal = Mock(side_effect=observe if phase == "dismissal" else None)
                    with patch.object(firefox, "input_command") as inputs:
                        with self.failure(f"firefox-file-picker-focus-{phase}-{predicate}"):
                            session.load_file()
                    self.assertEqual([item.args[1] for item in inputs.call_args_list], expected_inputs)

    def test_picker_focus_dialog_timeout_preserves_the_single_attempt(self):
        rows = picker_rows(FILE_TITLE)
        rows[-1]["states"].discard("FOCUSED")
        choice = firefox.accessible_picker(rows, (FILE_TITLE,), VIEW)
        session = firefox.FirefoxSession(Path("firefox"), Path("/verified/listing.xpi"))
        session.wait_for_picker = Mock(return_value=PICKER)
        session.observe_picker = Mock(return_value=(choice, VIEW))
        now = [0]
        with patch.object(firefox.time, "monotonic", side_effect=lambda: now[0]), \
             patch.object(firefox.time, "sleep", side_effect=lambda _: now.__setitem__(0, 15)), \
             patch.object(firefox, "input_command") as inputs, \
             self.failure("firefox-file-picker-focus-dialog-missing"):
            session.load_file()
        session.wait_for_picker.assert_called_once()
        session.observe_picker.assert_called_once()
        inputs.assert_not_called()

    def test_picker_focus_missing_on_repeated_location_read_stops_input(self):
        good = firefox.accessible_picker(picker_rows(), (FILE_TITLE,), VIEW)
        missing = (good[0], good[1], None, good[3], good[4])
        for phase, observations, inputs_expected in (
                ("location", [good, missing], ["key"]),
                ("readback", [good, good, missing], ["key", "type"])):
            session = firefox.FirefoxSession(Path("firefox"), Path("/verified/listing.xpi"))
            session.wait_for_picker = Mock(return_value=PICKER)
            session.observe_picker = Mock(side_effect=[(choice, VIEW) for choice in observations])
            session.wait_for_location = Mock()
            with self.subTest(phase=phase), patch.object(firefox, "input_command") as inputs:
                with self.failure(f"firefox-file-picker-focus-{phase}-missing"):
                    session.load_file()
                self.assertEqual([item.args[1] for item in inputs.call_args_list], inputs_expected)

    def test_chooser_typing_and_return_each_require_a_fresh_owned_observation(self):
        session = firefox.FirefoxSession(Path("firefox"), Path("/verified/listing.xpi"))
        session.wait_for_picker = Mock(return_value=PICKER)
        events = []
        session.observe_picker = Mock(side_effect=lambda *args, **kwargs: events.append("observe") or
            (firefox.accessible_picker(picker_rows(), (FILE_TITLE,), VIEW), VIEW))
        session.wait_for_location = Mock(side_effect=lambda *args, **kwargs: events.append("wait-location"))
        session.wait_for_dismissal = Mock(side_effect=lambda *args: events.append("dismiss"))
        with patch.object(firefox, "input_command", side_effect=lambda *args, **kwargs: events.append(args[1])):
            session.load_file()
        self.assertEqual(events, ["observe", "key", "wait-location", "observe", "type", "wait-location",
                                  "observe", "key", "dismiss"])
        changed = picker_rows(raw="/verified/listing.xpi ")
        good = firefox.accessible_picker(picker_rows(), (FILE_TITLE,), VIEW)
        bad = firefox.accessible_picker(changed, (FILE_TITLE,), VIEW)
        session.observe_picker = Mock(side_effect=[(good, VIEW), (good, VIEW), (bad, VIEW)])
        with patch.object(firefox, "input_command") as input_call:
            with self.failure("firefox-file-picker-readback"):
                session.load_file()
        self.assertEqual([call.args[1] for call in input_call.call_args_list], ["key", "type"])

        session.observe_picker = Mock(side_effect=[(good, VIEW), CheckFailure("firefox-file-picker-owner")])
        with patch.object(firefox, "input_command") as input_call:
            with self.failure("firefox-file-picker-location-owner"):
                session.load_file()
        self.assertEqual([call.args[1] for call in input_call.call_args_list], ["key"])

    def test_unconfirmed_presentation_has_no_keyboard_or_file_input(self):
        session = firefox.FirefoxSession(Path("firefox"), Path("/verified/listing.xpi"))
        session.wait_for_picker = Mock(side_effect=CheckFailure("firefox-file-picker-owner"))
        with patch.object(firefox, "input_command") as press, self.failure("firefox-file-picker-presentation-owner"):
            session.load_file()
        press.assert_not_called()

    def test_delayed_native_window_presentation_is_passive_until_owned(self):
        session = firefox.FirefoxSession(Path("firefox"), Path("/verified/listing.xpi"))
        session.picker_owner = Mock(side_effect=[None, None, (PICKER, (FILE_TITLE,))])
        with patch.object(firefox.time, "monotonic", side_effect=[0, 0, 1, 2]), \
             patch.object(firefox.time, "sleep"):
            self.assertEqual(session.wait_for_picker(), PICKER)
        session.picker_owner = Mock(return_value=None)
        with patch.object(firefox.time, "monotonic", side_effect=[0, 0, 30]), \
             patch.object(firefox.time, "sleep"):
            with self.failure("firefox-file-picker-dialog"):
                session.wait_for_picker()

    def test_grant_requires_the_native_prompt_with_all_permissions_and_both_choices(self):
        choices = native_permission()
        state, offer = firefox.permission_offer(choices, VIEW, PID)
        self.assertEqual(state, "live")
        self.assertEqual(offer.target, choices[-1])
        for index in range(3, len(choices)):
            with self.subTest(index=index):
                state, offer = firefox.permission_offer(choices[:index] + choices[index + 1:], VIEW, PID)
                missing = "choice" if index >= len(choices) - 2 else "wording"
                self.assertEqual(state, "firefox-permission-offer-" + missing + "-missing")
                self.assertIsNone(offer)
        state, _ = firefox.permission_offer(choices + [choices[-1]], VIEW, PID)
        self.assertEqual(state, "firefox-permission-offer-ambiguous")
        state, _ = firefox.permission_offer([*choices[:-1], dict(choices[-1], rect=(10, 600, 100, 25))], VIEW, PID)
        self.assertEqual(state, "firefox-permission-offer-clipped")

    def empty_notification(self):
        rows = native_permission()[:3]
        rows[2]["empty_native"] = True
        rows[2]["empty_action"] = "none"
        ancestors = rows[2]["ancestors"]
        root = dict(row(firefox.POPUP, "document web", rect=VIEW, ancestors=ancestors),
                    path=(0, 0, 2), owner=PID, native_path="/popup")
        children = [dict(item, ancestors=(*ancestors, ("document web", firefox.POPUP)),
                         path=(0, 0, 2, i)) for i, item in enumerate([*preview(), row("Allow local delivery", "button")])]
        return [*rows, root, *children]

    def empty_notification_session(self, second):
        session = firefox.FirefoxSession(Path("firefox"), Path("listing.xpi"))
        session.process = types.SimpleNamespace(pid=PID)
        session.active = Mock(return_value=MAIN)
        session.owned_windows = Mock(return_value=[MAIN_ROW])
        session.viewport = Mock(return_value=VIEW)
        session.fixture_selected = Mock(return_value=True)
        session.permission_snapshot = Mock(return_value=second)
        return session

    def delegated_notification(self, popup=True):
        rows = self.empty_notification()
        rows[2]["empty_action"] = "ancestor"
        rows[2]["empty_interfaces"] = frozenset({"Accessible", "Action", "Text", "Hypertext", "EditableText"})
        return rows if popup else rows[:3]

    def no_layout_notification(self, popup=True):
        rows = self.empty_notification()
        notice, frame = rows[2], rows[1]
        notice.update(rect=(-1, -1, -1, -1), empty_layout="no-layout",
                      empty_interfaces=frozenset({"Accessible", "Component", "Action"}),
                      empty_frame=(firefox.native_identity(frame), frame["ancestors"], frame["rect"]))
        return rows if popup else rows[:3]

    def no_layout_tree(self):
        visible = {"VISIBLE", "SHOWING", "ENABLED", "SENSITIVE"}
        notice = native_node("notification", "", visible)
        notice.get_interfaces.return_value = ["Accessible", "Component", "Action", "Text"]
        notice.queryAction.return_value.nActions = 0
        notice.queryComponent.return_value.getExtents.return_value = types.SimpleNamespace(x=-1, y=-1, width=-1, height=-1)
        desktop = self.permission_desktop(notice)
        app = desktop.getChildAtIndex(0)
        frame = app.getChildAtIndex(0)
        return desktop, app, frame, notice

    def test_native_tree_corroborates_two_direct_no_layout_reads_on_the_original_leaf_and_frame(self):
        desktop, app, frame, notice = self.no_layout_tree()
        with self.acquired_permissions(desktop), patch.object(firefox, "input_command") as send:
            rows = firefox.firefox_tree(PID)
            observed = next(row for row in rows if row["role"] == "notification")
            state, offer = firefox.permission_offer(rows, VIEW, PID)
            self.assertIsNone(offer)
            proof = firefox.before_native_permission(rows, state)
            self.assertEqual(proof.layout, "no-layout")
            self.assertEqual(proof.rect, (-1, -1, -1, -1))
            self.assertEqual(proof.identity[1:], (notice.path, PID))
            self.assertEqual(proof.frame[0][1:], (frame.path, PID))
            self.assertEqual(proof.frame[-1], (20, 30, 350, 30))
            self.assertEqual(observed["empty_layout"], "no-layout")
            self.assertEqual(notice.queryComponent.return_value.getExtents.call_count, 2)
            self.assertGreaterEqual(notice.clear_cache.call_count, 2)
            self.assertGreaterEqual(notice.get_interfaces.call_count, 2)
            self.assertGreaterEqual(frame.queryComponent.return_value.getExtents.call_count, 2)
            send.assert_not_called()
            notice.queryAction.return_value.doAction.assert_not_called()
            notice.queryEditableText.assert_not_called()

    def test_native_absent_or_changed_layout_cannot_be_inferred_from_failed_or_partial_reads(self):
        def extent(values):
            return types.SimpleNamespace(**dict(zip(("x", "y", "width", "height"), values)))

        for problem, expected in (
                ("no Component", "geometry-interface"), ("first read", "geometry-read"),
                ("second read", "geometry-read"), ("partial dimensions", "geometry"),
                ("normal second", "geometry-changed"), ("different negatives", "geometry-changed"),
                ("bool dimension", "geometry"), ("float sentinel", "geometry"),
                ("float second", "geometry-changed"), ("owner", "geometry-context"),
                ("defunct", "geometry-context"), ("interface change", "geometry-context"),
                ("zero frame", "frame-geometry"), ("changed frame", "frame-geometry")):
            with self.subTest(problem=problem):
                desktop, app, frame, notice = self.no_layout_tree()
                component = notice.queryComponent.return_value.getExtents
                if problem == "no Component":
                    notice.get_interfaces.return_value.remove("Component")
                elif problem == "first read":
                    component.side_effect = RuntimeError("private coordinates")
                elif problem == "second read":
                    component.side_effect = [extent((-1, -1, -1, -1)), RuntimeError("private coordinates")]
                elif problem == "partial dimensions":
                    component.return_value = extent((-1, -1, -1, 0))
                elif problem == "normal second":
                    component.side_effect = [extent((-1, -1, -1, -1)), extent((1, 2, 0, 0))]
                elif problem == "different negatives":
                    component.side_effect = [extent((-1, -1, -1, -1)), extent((-1, 1, -1, -1))]
                elif problem == "bool dimension":
                    component.return_value = extent((-1, -1, True, 0))
                elif problem == "float sentinel":
                    component.return_value = extent((-1.0, -1.0, -1.0, -1.0))
                elif problem == "float second":
                    component.side_effect = [extent((-1, -1, -1, -1)), extent((-1.0, -1.0, -1.0, -1.0))]
                elif problem == "owner":
                    notice.get_process_id.return_value = PID + 1
                elif problem == "defunct":
                    def stale(_):
                        notice.getState.return_value.contains.side_effect = {"DEFUNCT"}.__contains__
                        return extent((-1, -1, -1, -1))
                    component.side_effect = stale
                elif problem == "interface change":
                    notice.get_interfaces.side_effect = [["Accessible", "Component", "Action", "Text"],
                                                         ["Accessible", "Component", "Action"]]
                elif problem == "zero frame":
                    frame.queryComponent.return_value.getExtents.return_value = extent((0, 0, 0, 600))
                elif problem == "changed frame":
                    frame.queryComponent.return_value.getExtents.side_effect = [extent((0, 0, 400, 600)),
                                                                                extent((0, 0, 399, 600))]
                with self.acquired_permissions(desktop), patch.object(firefox, "input_command") as send:
                    rows = firefox.firefox_tree(PID)
                    observed = next(row for row in rows if row["role"] == "notification")
                    self.assertFalse(observed["empty_native"])
                    self.assertNotIn("empty_layout", observed)
                    self.assertEqual(observed["empty_native_reason"], "firefox-permission-before-empty-" + expected)
                    self.assertIn(observed["empty_native_reason"], FIREFOX_FAILURES)
                    self.assertIn("firefox-permission-preopen-first-empty-" + expected, FIREFOX_FAILURES)
                    notice.queryAction.return_value.doAction.assert_not_called()
                    send.assert_not_called()

    def test_no_layout_requires_the_leaf_and_registration_to_still_be_in_the_live_tree(self):
        for problem in ("missing", "substitute", "registration"):
            with self.subTest(problem=problem):
                desktop, app, frame, notice = self.no_layout_tree()
                if problem == "registration":
                    substitute = native_node("application", "Firefox", {"SHOWING", "VISIBLE"}, [frame])
                    substitute.path = app.path
                    # AT-SPI supplies the child index; keep the scripted result independent of it.
                    results = iter([app, substitute])
                    desktop.getChildAtIndex.side_effect = lambda _: next(results, substitute)
                else:
                    getter = frame.getChildAtIndex.side_effect
                    substitute = None if problem == "missing" else self.no_layout_tree()[-1]
                    if substitute is not None:
                        substitute.path = notice.path
                    results = iter([notice, substitute])
                    frame.getChildAtIndex.side_effect = lambda index: next(results, substitute) if index == 2 else getter(index)
                with self.acquired_permissions(desktop), patch.object(firefox, "input_command") as send:
                    rows = firefox.firefox_tree(PID)
                    found = next(row for row in rows if row["role"] == "notification")
                    self.assertFalse(found["empty_native"])
                    self.assertEqual(found["empty_native_reason"], "firefox-permission-before-empty-geometry-context")
                    self.assertNotIn("empty_layout", found)
                    send.assert_not_called()

    def interrupted_no_layout_observation(self, traversal, problem):
        desktop, app, frame, notice = self.no_layout_tree()
        read_number = 1 if traversal == "first" else 2
        if problem in ("siblings", "identity", "registration", "ancestor"):
            parent, index = {
                "siblings": (frame, 2), "identity": (frame, 2),
                "registration": (desktop, 0), "ancestor": (app, 0),
            }[problem]
            get = parent.getChildAtIndex.side_effect
            original = get(index)
            substitute = (None if problem == "siblings" else
                          native_node(original.getRoleName.return_value, original.name, set()))
            if substitute is not None:
                substitute.path = original.path
            replies = iter([original] * read_number + [substitute])
            parent.getChildAtIndex.side_effect = lambda position: (
                next(replies, original) if position == index else get(position))
        elif problem in ("presentation", "unreadable"):
            state = notice.getState.return_value
            replacement = (RuntimeError("private accessibility evidence") if problem == "unreadable"
                           else Mock(contains=Mock(side_effect={"VISIBLE", "DEFUNCT"}.__contains__)))
            notice.getState.side_effect = [state] * read_number + [replacement, state]
        elif problem == "interfaces-actions":
            interfaces = notice.get_interfaces.return_value
            notice.get_interfaces.side_effect = [interfaces] * read_number + [
                ["Accessible", "Component", "Action"]]
        else:
            self.fail(problem)
        with self.acquired_permissions(desktop):
            rows = firefox.firefox_tree(PID)
        found = next(item for item in rows if item["role"] == "notification")
        self.assertFalse(found["empty_native"])
        self.assertNotIn("empty_layout", found)
        self.assertEqual(found["empty_native_reason"], "firefox-permission-before-empty-geometry-context")
        self.assertEqual(notice.queryComponent.return_value.getExtents.call_count, read_number)
        notice.queryAction.return_value.doAction.assert_not_called()
        return found["empty_native_reason"]

    def test_popup_preserves_the_exact_native_no_layout_refusal_and_cannot_replay_input(self):
        for traversal in ("first", "second"):
            for problem in ("siblings", "identity", "registration", "ancestor", "presentation",
                            "interfaces-actions", "unreadable"):
                with self.subTest(traversal=traversal, problem=problem):
                    diagnostic = self.interrupted_no_layout_observation(traversal, problem)
                    baseline = self.extension_menu_surface("before")
                    menu = self.extension_menu_surface("menu")
                    restored = self.extension_menu_surface("popup")
                    interrupted = self.extension_menu_surface("before")
                    interrupted[5].update(empty_native=False, empty_native_reason=diagnostic)
                    session = self.extension_menu_session(baseline, baseline, menu, menu, interrupted, restored)
                    proved = session.preopen_notification
                    for phase in ("first", "second", "toolbar", "menu"):
                        with self.failure("firefox-permission-preopen-" + phase + "-empty-geometry-context"):
                            session.preopen_native_surface(interrupted, phase)
                    session.grant = Mock()
                    session.key = Mock()
                    reason = f"firefox-permission-preopen-popup-empty-geometry-context-{traversal}-{problem}"
                    with self.permission_clock(), self.failure(reason):
                        session.open_popup()
                    self.assertEqual(session.permission_snapshot.call_count, 6)
                    self.assertEqual([call.args[0]["native_path"] for call in session.click.call_args_list],
                                     ["/extensions", "/extension-action"])
                    self.assertEqual(session.preopen_notification, proved)
                    self.assertIsNone(session.preopen_popup)
                    self.assertFalse(session.permission_request_started)
                    self.assertFalse(session.send_started)
                    session.grant.assert_not_called()
                    session.key.assert_not_called()
                    self.assert_popup_listener_retired(session)

    def test_popup_distinguishes_the_independent_containing_frame_checks(self):
        for problem in ("frame", "frame-owner"):
            with self.subTest(problem=problem):
                rows = self.extension_menu_surface("before")
                if problem == "frame":
                    rows[5]["path"] = (0, 1, 2)
                else:
                    rows[5]["owner"] = PID + 1
                session = self.empty_notification_session(rows)
                # The earlier offer classifier can stop inconsistent rows
                # first. Hold its result fixed to exercise the separate proof.
                with patch.object(session, "current_permission",
                                  return_value=("firefox-permission-offer-wording-missing", None)):
                    with self.failure("firefox-permission-preopen-first-empty-geometry-context"):
                        session.preopen_native_surface(rows, "first")
                    with self.failure("firefox-permission-preopen-popup-empty-geometry-context-" + problem):
                        session.preopen_native_surface(rows, "popup")

    def test_popup_narrowing_preserves_action_fragments_and_disputed_window_precedence(self):
        diagnostic = self.interrupted_no_layout_observation("first", "siblings")
        rows = self.extension_menu_surface("before")
        rows[5].update(empty_native=False, empty_native_reason=diagnostic)
        session = self.empty_notification_session(rows)
        competing = native_permission()
        with patch.object(firefox, "before_native_permission", side_effect=CheckFailure(diagnostic)):
            with self.failure("firefox-permission-preopen-popup-permission-fragments"):
                session.preopen_native_surface(competing, "popup")
            dialog = dict(row("Synthetic other window", "dialog", ancestors=rows[1]["ancestors"]),
                          path=(0, 1), native_path="/disputed-window", owner=PID)
            with self.failure("firefox-permission-preopen-popup-context"):
                session.preopen_native_surface([*rows, dialog], "popup")
        with patch.object(firefox, "before_native_permission",
                          side_effect=CheckFailure("firefox-permission-before-empty-action")):
            with self.failure("firefox-permission-preopen-popup-action"):
                session.preopen_native_surface(competing, "popup")
        rows[5]["empty_native_reason"] = "firefox-permission-preopen-popup-empty-geometry-context-first-siblings"
        with self.failure("firefox-permission-preopen-popup-empty-unconfirmed"):
            session.preopen_native_surface(rows, "popup")

    def test_zero_action_no_layout_requires_the_preopen_baseline_and_exact_restored_frame(self):
        first, second = self.no_layout_notification(False), self.no_layout_notification(False)
        reviewed = self.no_layout_notification()
        session = self.empty_notification_session(reviewed)
        with patch.object(firefox, "input_command") as send:
            with self.failure("firefox-permission-before-empty-baseline"):
                session.require_no_permission_offer(reviewed)
            session.permission_snapshot = Mock(side_effect=[first, second])
            session.capture_empty_notification_baseline()
            session.permission_snapshot = Mock(return_value=reviewed)
            session.require_no_permission_offer(reviewed)
            session.permission_context = firefox.permission_context(reviewed, PID)
            session.permission_request_started = True
            state, session.permission_prior = firefox.permission_offer(native_permission(), VIEW, PID)
            self.assertEqual(state, "live")
            session.permission_click_started = session.permission_click_completed = True
            session.permission_snapshot = Mock(return_value=second)
            self.assertTrue(session.permission_clear(first))
            self.assertIsNone(session.permission_return)
            changed = self.no_layout_notification(False)
            changed[1]["rect"] = (10, 10, 120, 25)
            changed[2]["empty_frame"] = (firefox.native_identity(changed[1]), changed[1]["ancestors"], changed[1]["rect"])
            for replacement in (changed, self.empty_notification()[:3]):
                with self.assertRaises(CheckFailure):
                    session.permission_clear(replacement)
                session.permission_snapshot = Mock(return_value=replacement)
                with self.assertRaises(CheckFailure):
                    session.permission_clear(first)
            send.assert_not_called()

    def test_a_raw_sentinel_or_a_changed_frame_never_substitutes_for_the_live_proof(self):
        missing = self.empty_notification()
        missing[2]["rect"] = (-1, -1, -1, -1)
        changed = self.no_layout_notification()
        changed[1]["rect"] = (10, 10, 120, 25)
        for surface, reason in ((missing, "firefox-permission-before-empty-geometry"),
                                (changed, "firefox-permission-before-empty-frame-geometry")):
            with self.subTest(reason=reason):
                session = self.empty_notification_session(surface)
                with self.failure(reason), patch.object(firefox, "input_command") as send:
                    session.require_no_permission_offer(surface)
                session.permission_snapshot.assert_not_called()
                send.assert_not_called()

    def test_no_layout_baseline_refuses_disappearance_switch_and_changed_frame_before_input(self):
        laid_out = self.empty_notification()[:3]
        no_layout = self.no_layout_notification(False)
        changed = self.no_layout_notification(False)
        changed[1]["rect"] = (10, 10, 120, 25)
        changed[2]["empty_frame"] = (firefox.native_identity(changed[1]), changed[1]["ancestors"], changed[1]["rect"])
        for old, new in ((laid_out, self.no_layout_notification()), (no_layout, self.empty_notification()),
                         (no_layout, [*native_permission()[:2], *self.empty_notification()[3:]]),
                         (no_layout, [*changed, *self.empty_notification()[3:]])):
            with self.subTest(old=old[2]["rect"], new=new[2]["role"]):
                session = self.empty_notification_session(old)
                session.capture_empty_notification_baseline()
                session.permission_snapshot = Mock(return_value=new)
                with self.failure("firefox-permission-before-empty-baseline"), patch.object(firefox, "input_command") as send:
                    session.require_no_permission_offer(new)
                    send.assert_not_called()

    def fixture_surface(self, caption=MAIN_ROW[4]):
        rows = native_permission()[:2]
        rows[1].update(name=caption, caption=caption)
        frame = (*rows[1]["ancestors"], ("frame", caption))
        selected = dict(row(firefox.TITLE, "page tab", ancestors=frame), path=(0, 0, 2))
        selected["states"].add("SELECTED")
        web = (*frame, ("document web", firefox.TITLE))
        return [*rows, selected, *(dict(item, path=(0, 0, 3, index)) for index, item in enumerate([
            row(firefox.TITLE, "heading", ancestors=web), row(firefox.EMPLOYER, ancestors=web), row(firefox.EXCERPT, ancestors=web)]))]

    def navigation_session(self, surfaces):
        session = self.empty_notification_session([])
        session.observations.extend(firefox.FIREFOX_STEPS[:2])
        session.fixture_selected = types.MethodType(firefox.FirefoxSession.fixture_selected, session)
        session.activate = Mock()
        session.key = Mock()
        session.type = Mock()
        address = row("", "entry", focused=True, ancestors=(("frame", MAIN_ROW[4]), ("tool bar", "Navigation")))
        session.permission_snapshot = Mock(side_effect=chain([[address]], surfaces))
        return session

    def test_fixture_waits_for_native_caption_without_repeating_navigation(self):
        first = self.fixture_surface("Earlier page — Mozilla Firefox")
        settled = self.fixture_surface()
        session = self.navigation_session([first, settled])
        with self.permission_clock():
            session.navigate_fixture()
        self.assertEqual(session.permission_snapshot.call_count, 3)
        self.assertEqual(session.observations, list(firefox.FIREFOX_STEPS[:3]))
        self.assertEqual(session.key.call_args_list, [unittest.mock.call("ctrl+l", "firefox-fixture"),
                          unittest.mock.call("Return", "firefox-fixture")])
        session.type.assert_called_once_with(firefox.URL, "firefox-fixture")

    def test_fixture_refuses_unsettled_caption_foreign_owner_duplicate_frame_and_prompt(self):
        wrong_caption = self.fixture_surface("Earlier page — Mozilla Firefox")
        foreign = self.fixture_surface()
        foreign[1]["owner"] = PID + 1
        duplicate = self.fixture_surface()
        duplicate.append(dict(duplicate[1], path=(0, 1), native_path="/another-frame"))
        question = [*self.fixture_surface(), *native_permission()[2:]]
        for surface, reason in ((wrong_caption, "firefox-fixture-native-caption"),
                                (foreign, "firefox-fixture-native-context"),
                                (duplicate, "firefox-fixture-native-context"),
                                (question, "firefox-fixture-native-permission")):
            with self.subTest(reason=reason):
                session = self.navigation_session(repeat(surface))
                with self.permission_clock(), self.failure(reason):
                    session.navigate_fixture()
                self.assertEqual(session.observations, list(firefox.FIREFOX_STEPS[:2]))
                self.assertEqual(session.key.call_count, 2)
                session.type.assert_called_once_with(firefox.URL, "firefox-fixture")

    def test_preopen_phase_identifies_failed_acquisition_and_stable_native_differences(self):
        cases = [
            ([], self.delegated_notification(False), "first-acquisition"),
            (self.delegated_notification(False), [], "second-acquisition"),
        ]
        for change, detail in (
                (lambda rows: rows[2].update(native_path="/another-notice"), "object-changed"),
                (lambda rows: rows[2].update(path=(0, 0, 9)), "traversal-changed"),
                (lambda rows: rows[2].update(rect=(1, 2, 3, 4)), "presentation-changed"),
                (lambda rows: rows.pop(2), "presence-changed"),
                (lambda rows: rows[0].update(registration="new-registration"), "registration-changed"),
                (lambda rows: rows.extend(self.delegated_notification()[3:]), "popup"),
                (lambda rows: rows[2].update(empty_native=False,
                    empty_native_reason="firefox-permission-before-empty-action"), "action")):
            first, second = self.delegated_notification(False), self.delegated_notification(False)
            change(second)
            cases.append((first, second, "second-" + detail))
        for first, second, detail in cases:
            with self.subTest(detail=detail):
                session = self.empty_notification_session(second)
                session.permission_snapshot.side_effect = [first, second]
                with self.failure("firefox-permission-preopen-" + detail), patch.object(firefox, "input_command") as send:
                    session.capture_empty_notification_baseline()
                self.assertIsNone(session.preopen_notification)
                send.assert_not_called()

    def test_preopen_native_diagnostic_refuses_either_sample_before_any_extension_action(self):
        cases = []
        for detail in ("empty-name", "empty-description", "empty-child-count", "empty-child-count-changed",
                       "empty-interface-inventory", "empty-interactive-interface", "empty-text-count",
                       "empty-text-value", "empty-read"):
            bad = self.delegated_notification(False)
            bad[2].update(empty_native=False, empty_native_reason="firefox-permission-before-" + detail)
            cases.append((bad, detail))
        for detail, change in (
                ("empty-visibility", lambda rows: rows[2].update(states={"SHOWING"})),
                ("empty-focus", lambda rows: rows[2]["states"].add("FOCUSABLE")),
                ("empty-geometry", lambda rows: rows[2].update(rect=None)),
                ("empty-presentation-text", lambda rows: rows[2].update(text="private native text")),
                ("empty-presentation-description", lambda rows: rows[2].update(description="private description")),
                ("empty-unconfirmed", lambda rows: rows[2].update(empty_native=False,
                    empty_native_reason="private unknown native diagnostic")),
                ("other-content", lambda rows: rows.append(dict(row("", "panel", ancestors=(*rows[2]["ancestors"],
                    ("notification", ""))), path=(0, 0, 1, 0), native_path="/notification/other", owner=PID))),
                ("offer-ambiguous", lambda rows: rows.append(dict(rows[2], path=(0, 0, 9), native_path="/other-notification")))):
            bad = self.delegated_notification(False)
            change(bad)
            cases.append((bad, detail))
        for bad, detail in cases:
            for phase in ("first", "second"):
                with self.subTest(detail=detail, phase=phase):
                    good = self.delegated_notification(False)
                    session = self.send_session()
                    session.capture_empty_notification_baseline = types.MethodType(
                        firefox.FirefoxSession.capture_empty_notification_baseline, session)
                    session.process = types.SimpleNamespace(pid=PID)
                    session.active = Mock(return_value=MAIN)
                    session.owned_windows = Mock(return_value=[MAIN_ROW])
                    session.viewport = Mock(return_value=VIEW)
                    session.fixture_selected = Mock(return_value=True)
                    session.permission_snapshot = Mock(side_effect=[bad, good] if phase == "first" else [good, bad])
                    with self.failure("firefox-permission-preopen-" + phase + "-" + detail), \
                            patch.object(firefox, "input_command") as send:
                        session.send_once()
                    self.assertIsNone(session.preopen_notification)
                    self.assertEqual(session.permission_snapshot.call_count, 1 if phase == "first" else 2)
                    session.open_popup.assert_not_called()
                    session.read.assert_not_called()
                    session.grant.assert_not_called()
                    send.assert_not_called()

    def test_preopen_classifications_keep_precedence_and_unknown_reasons_generic(self):
        # Exercise only closed existing classifications, including ones whose
        # higher-level permission state may have provided no native fragment.
        for source, detail in (
                ("firefox-permission-before-incomplete", "incomplete"),
                ("firefox-permission-before-inactive", "inactive"),
                ("firefox-permission-before-partial-wording", "partial-wording"),
                ("firefox-permission-before-partial-choices", "partial-choices"),
                ("firefox-permission-before-empty-presentation-name", "empty-presentation-name"),
                (firefox.PERMISSION_EVIDENCE, "evidence"),
                ("private native value", "surface"),
                ([], "surface"),
                ("firefox-permission-before-popup-title", "surface")):
            with self.subTest(source=source):
                rows = self.delegated_notification(False)
                session = self.empty_notification_session(rows)
                with patch.object(firefox, "before_native_permission", side_effect=CheckFailure(source)), \
                        self.failure("firefox-permission-preopen-first-" + detail):
                    session.capture_empty_notification_baseline()
                self.assertIsNone(session.preopen_notification)
        rows = native_permission()
        session = self.empty_notification_session(rows)
        with patch.object(firefox, "before_native_permission", side_effect=CheckFailure("firefox-permission-before-empty-action")), \
                self.failure("firefox-permission-preopen-first-action"):
            session.capture_empty_notification_baseline()
        with patch.object(firefox, "before_native_permission", side_effect=CheckFailure("firefox-permission-before-empty-text-count")), \
                self.failure("firefox-permission-preopen-first-permission-fragments"):
            session.capture_empty_notification_baseline()
        context = self.delegated_notification(False)
        context.append(dict(row("Synthetic other window", "dialog", ancestors=context[1]["ancestors"]),
                            path=(0, 1), native_path="/dialog", owner=PID))
        session = self.empty_notification_session(context)
        with self.failure("firefox-permission-preopen-first-context"):
            session.capture_empty_notification_baseline()

    def test_preopen_binds_an_exact_bounded_application_name_from_each_acquisition(self):
        for first_name, second_name, refusal in (
                ("Firefox Test Edition", "Firefox Test Edition", None),
                ("Firefox Test Edition", "Firefox  Test Edition", "second"),
                (None, "Firefox Test Edition", "first"),
                ("Firefox Test Edition", "", "second"),
                ("Firefox Test Edition", "  ", "second"),
                ("Firefox Test Edition", "x" * 257, "second")):
            with self.subTest(refusal=refusal):
                first = self.delegated_notification(False)
                second = self.delegated_notification(False)
                for rows, value in ((first, first_name), (second, second_name)):
                    if value is None:
                        rows[0].pop("raw_application_name")
                    else:
                        rows[0]["raw_application_name"] = value
                session = self.empty_notification_session(second)
                session.permission_snapshot.side_effect = [first, second]
                if refusal is None:
                    session.capture_empty_notification_baseline()
                    self.assertEqual(session.preopen_application_name, second_name)
                else:
                    with self.failure("firefox-permission-preopen-" + refusal + "-application-name"):
                        session.capture_empty_notification_baseline()
                    self.assertIsNone(session.preopen_application_name)

    def test_preopen_later_native_refusal_does_not_repeat_the_toolbar_or_select_the_addon(self):
        initial = self.extension_menu_surface("before")
        toolbar = initial[3]
        invalid = self.extension_menu_surface("before")
        invalid[5].update(empty_native=False, empty_native_reason="firefox-permission-before-empty-interface-inventory")
        for phase in ("toolbar", "menu"):
            with self.subTest(phase=phase):
                session = self.empty_notification_session(initial)
                session.capture_empty_notification_baseline()
                baseline = session.preopen_notification
                samples = [invalid] if phase == "toolbar" else [initial, invalid]
                session.permission_snapshot.side_effect = chain(samples, repeat(invalid))
                session.click = Mock()
                session.x_focus = Mock(return_value=(int(MAIN, 16), int(MAIN, 16)))
                with self.permission_clock(), self.failure("firefox-permission-preopen-" + phase + "-empty-interface-inventory"):
                    session.open_popup()
                self.assertEqual(session.preopen_notification, baseline)
                if phase == "toolbar":
                    session.click.assert_not_called()
                else:
                    session.click.assert_called_once_with(toolbar, "firefox-toolbar")

    def test_first_menu_refuses_missing_tree_or_changed_baseline_after_one_toolbar_click(self):
        toolbar_rows = self.extension_menu_surface("before")
        toolbar = toolbar_rows[3]
        initial = toolbar_rows
        changed = self.extension_menu_surface("before")
        changed[5]["rect"] = (1, 2, 3, 4)
        for after, reason in (([], "firefox-permission-preopen-menu-acquisition"),
                              (changed, "firefox-permission-preopen-menu-presentation-changed")):
            with self.subTest(reason=reason):
                session = self.empty_notification_session(initial)
                session.capture_empty_notification_baseline()
                session.permission_snapshot.side_effect = chain([toolbar_rows], repeat(after))
                session.click = Mock()
                session.x_focus = Mock(return_value=(int(MAIN, 16), int(MAIN, 16)))
                with self.permission_clock(), self.failure(reason):
                    session.open_popup()
                session.click.assert_called_once_with(toolbar, "firefox-toolbar")

    def test_caption_change_and_toolbar_traversal_change_have_distinct_refusals(self):
        first, second = native_permission()[:2], native_permission()[:2]
        second[1].update(name="Other page — Mozilla Firefox", caption="Other page — Mozilla Firefox")
        session = self.empty_notification_session(second)
        readings = iter([first, second])

        def surface():
            rows = next(readings)
            session.owned_windows.return_value = [[*MAIN_ROW[:4], rows[1]["caption"]]]
            return rows

        session.permission_snapshot.side_effect = surface
        with self.failure("firefox-permission-preopen-second-caption-changed"):
            session.capture_empty_notification_baseline()
        initial = self.delegated_notification(False)
        session = self.empty_notification_session(initial)
        session.capture_empty_notification_baseline()
        changed = self.delegated_notification(False)
        changed[2]["path"] = (0, 0, 9)
        session.permission_snapshot.return_value = changed
        session.click = Mock()
        with self.permission_clock(), self.failure("firefox-permission-preopen-toolbar-traversal-changed"):
            session.open_popup()
        session.click.assert_not_called()

    def extension_menu_surface(self, phase):
        rows = self.delegated_notification(False)
        frame = rows[1]
        parents = (*frame["ancestors"], (frame["role"], frame["name"]))

        def native_row(name, role, path, address, ancestors, **kwargs):
            return dict(row(name, role, ancestors=ancestors, **kwargs), path=path,
                        owner=PID, native_path=address)

        bar = native_row("Navigation", "tool bar", (0, 0, 0), "/navigation", parents)
        toolbar = native_row("Extensions", "button", (0, 0, 0, 0), "/extensions",
                             (*parents, ("tool bar", "Navigation")))
        tab = native_row(firefox.TITLE, "page tab", (0, 0, 1), "/selected-tab", parents)
        tab["states"].add("SELECTED")
        notice = rows[2]
        notice["path"] = (0, 0, 3 if phase in ("menu", "popup") else 2)
        rows = [*rows[:2], bar, toolbar, tab, notice]
        if phase == "menu":
            panel = native_row("", "panel", (0, 0, 2), "/extensions-menu", parents, rect=VIEW)
            menu = (*parents, ("panel", ""))
            heading = native_row("Extensions", "heading", (0, 0, 2, 0), "/extensions-heading", menu)
            action = native_row(firefox.ADDON + " Permission needed to read and change data", "button",
                                (0, 0, 2, 1), "/extension-action", menu, rect=(20, 90, 300, 30))
            rows.extend([panel, heading, action])
        elif phase == "popup":
            panel = native_row("", "panel", (0, 0, 2), "/extension-panel", parents, rect=VIEW)
            root = native_row(firefox.POPUP, "document web", (0, 0, 2, 0), "/extension-popup",
                              (*parents, ("panel", "")), rect=VIEW)
            children = [dict(item, ancestors=(*root["ancestors"], (root["role"], root["name"])),
                             path=(*root["path"], index)) for index, item in
                        enumerate([*preview(), row("Allow local delivery", "button")])]
            rows.extend([panel, root, *children])
        self.extension_structure(rows)
        return rows

    def structured_extension_menu(self, status="Permission needed to read and change data", *, representation="label"):
        rows = self.extension_menu_surface("menu")
        panel = rows[6]
        heading, action = rows[7:]
        menu = (*panel["ancestors"], (panel["role"], panel["name"]))

        def structural(name, role, path, address, ancestors, **kwargs):
            return dict(row(name, role, ancestors=ancestors, **kwargs),
                        path=path, native_path=address, owner=PID)

        header = structural("", "panel", (0, 0, 2, 0), "/header", menu)
        body = structural("", "panel", (0, 0, 2, 1), "/body", menu)
        header_ancestry = (*menu, ("panel", ""))
        body_ancestry = (*menu, ("panel", ""))
        heading.update(path=(0, 0, 2, 0, 0), ancestors=header_ancestry)
        action_name = firefox.ADDON + " " + status if representation == "name" else firefox.ADDON
        action.update(name=action_name, description=status if representation == "description" else "",
                      path=(0, 0, 2, 1, 0), ancestors=body_ancestry)
        manager = structural("Open menu for " + firefox.ADDON, "button",
                             (0, 0, 2, 1, 1), "/extension-manager", body_ancestry,
                             rect=(325, 90, 40, 30))
        ancestry = (*body_ancestry, ("button", action_name))
        deck = structural("", "section", (*action["path"], 0), "/site-deck", ancestry, rect=(25, 95, 250, 20))
        label_ancestors = (*ancestry, ("section", ""))
        label = structural(status, "label", (*deck["path"], 0), "/site-status", label_ancestors,
                           rect=(30, 95, 240, 20))
        hidden = structural("Can read and change data for this visit", "label", (*deck["path"], 1),
                            "/other-status", label_ancestors, visible=False, rect=(30, 95, 240, 20))
        rows = rows[:7] + [header, heading, body, action, manager]
        if representation in ("label", "agreeing"):
            if representation == "agreeing":
                action["description"] = status
            rows += [deck, label, hidden]
        self.extension_structure(rows)
        return rows

    @staticmethod
    def native_menu_row(rows, address):
        return next(item for item in rows if item["native_path"] == address)

    def test_native_menu_accepts_the_exact_first_active_tab_status_in_each_presentation(self):
        for status in ("Permission needed to read and change data", "Run for this visit only"):
            for representation in ("name", "description", "label", "agreeing"):
                with self.subTest(status=status, representation=representation):
                    baseline = self.extension_menu_surface("before")
                    menu = self.structured_extension_menu(status, representation=representation)
                    popup = self.extension_menu_surface("popup")
                    session = self.extension_menu_session(baseline, baseline, menu, menu, popup)
                    with self.permission_clock():
                        self.assertTrue(session.open_popup())
                    self.assertEqual([call.args[0]["native_path"] for call in session.click.call_args_list],
                                     ["/extensions", "/extension-action"])

    def test_native_menu_refuses_detached_conflicting_hidden_or_early_status(self):
        def changed_owner(rows, status):
            status["owner"] = PID + 1
        def hidden(rows, status):
            status["states"].discard("SHOWING")
        def clipped(rows, status):
            status["rect"] = (30, 95, 380, 20)
        def detached(rows, status):
            deck = self.native_menu_row(rows, "/site-deck")
            body = self.native_menu_row(rows, "/body")
            deck.update(path=(*body["path"], 2), ancestors=(*body["ancestors"], ("panel", "")))
            for index, label in enumerate((status, self.native_menu_row(rows, "/other-status"))):
                label.update(path=(*deck["path"], index), ancestors=(*deck["ancestors"], ("section", "")))
        def conflicting(rows, status):
            self.native_menu_row(rows, "/extension-action")["description"] = "Run for this visit only"
        def second_status(rows, status):
            other = self.native_menu_row(rows, "/other-status")
            other["states"].add("SHOWING")
        def context_menu(rows, status):
            action = self.native_menu_row(rows, "/extension-action")
            action["name"] = "Open menu for " + firefox.ADDON
            for item in rows:
                if item["path"][:len(action["path"])] == action["path"] and item is not action:
                    ancestors = list(item["ancestors"])
                    ancestors[len(action["path"])-1] = ("button", action["name"])
                    item["ancestors"] = tuple(ancestors)
        def unrelated_menu(rows, status):
            header = self.native_menu_row(rows, "/header")
            header["role"] = "menu"
            heading = self.native_menu_row(rows, "/extensions-heading")
            heading["ancestors"] = (*header["ancestors"], ("menu", ""))
        def detached_geometry(rows, status):
            status["rect"] = (30, 130, 200, 15)
        def interactive_container(rows, address):
            parent = self.native_menu_row(rows, address)
            parent.update(role="button", name="Open menu for " + firefox.ADDON)
            for item in rows:
                if item is not parent and firefox.descends(item, parent):
                    ancestors = list(item["ancestors"])
                    ancestors[len(parent["path"])-1] = (parent["role"], parent["name"])
                    item["ancestors"] = tuple(ancestors)
        def interactive_body(rows, status):
            interactive_container(rows, "/body")
        def interactive_deck(rows, status):
            interactive_container(rows, "/site-deck")
        def hidden_body(rows, status):
            self.native_menu_row(rows, "/body")["states"].discard("SHOWING")
        def hidden_deck(rows, status):
            self.native_menu_row(rows, "/site-deck")["states"].discard("SHOWING")
        cases = (changed_owner, hidden, clipped, detached, conflicting, second_status, context_menu,
                 unrelated_menu, detached_geometry, interactive_body, interactive_deck, hidden_body, hidden_deck)
        for mutate in cases:
            with self.subTest(mutate=mutate.__name__):
                baseline = self.extension_menu_surface("before")
                menu = self.structured_extension_menu()
                mutate(menu, self.native_menu_row(menu, "/site-status"))
                self.extension_structure(menu)
                session = self.extension_menu_session(baseline, baseline, menu)
                with self.permission_clock(), self.assertRaises(CheckFailure):
                    session.open_popup()
                self.assertEqual([c.args[0]["native_path"] for c in session.click.call_args_list], ["/extensions"])
        for menu in (self.structured_extension_menu("Can read and change data for this visit"),
                     self.structured_extension_menu(representation="title")):
            session = self.extension_menu_session(self.extension_menu_surface("before"),
                                                  self.extension_menu_surface("before"), menu)
            with self.permission_clock(), self.failure("firefox-permission-preopen-menu-status"):
                session.open_popup()
            self.assertEqual(session.click.call_count, 1)

    def test_native_menu_reacquires_selected_status_identity_geometry_and_wording(self):
        for change in ("identity", "geometry", "wording", "owner"):
            for phase in ("reacquire", "still-open"):
                with self.subTest(change=change, phase=phase):
                    before = self.extension_menu_surface("before")
                    menu = self.structured_extension_menu()
                    changed = self.structured_extension_menu()
                    label = self.native_menu_row(changed, "/site-status")
                    if change == "identity":
                        label["native_path"] = "/replacement-status"
                    elif change == "geometry":
                        label["rect"] = (31, 95, 240, 20)
                    elif change == "wording":
                        label["name"] = "Run for this visit only"
                    else:
                        label["owner"] = PID + 1
                    self.extension_structure(changed)
                    samples = [before, menu, changed] if phase == "reacquire" else [before, menu, menu, changed]
                    session = self.extension_menu_session(before, *samples)
                    with self.permission_clock(), self.assertRaises(CheckFailure):
                        session.open_popup()
                    self.assertEqual(session.click.call_count, 1 if phase == "reacquire" else 2)
                    self.assertIsNone(session.preopen_popup)

    def returning_menu_session(self, before, menu, after):
        # The permission return has its own menu transition. Its original
        # presentation listener was already retired before this session.
        session = self.extension_menu_session(before, before, menu, after, present=False)
        session.preopen_addon_clicked = True
        session.preopen_popup = (session.preopen_notification, session.preopen_tree, ((), "/popup", PID))
        session.permission_request_started = True
        session.permission_click_completed = True
        session.permission_context = session.preopen_notification[0]
        session.observe_permission = Mock(return_value=("absent", None))
        return session

    def test_reopened_popup_requires_the_same_owned_menu_transition(self):
        for change in ("none", "foreign-popup", "unrelated-toolbar"):
            with self.subTest(change=change):
                before = self.extension_menu_surface("before")
                menu = self.structured_extension_menu("Can read and change data for this visit")
                session = self.returning_menu_session(before, menu, menu)
                popup = self.extension_menu_surface("popup")
                root = self.native_menu_row(popup, "/extension-popup")
                if change == "foreign-popup":
                    root["owner"] = PID + 1
                elif change == "unrelated-toolbar":
                    self.native_menu_row(popup, "/extensions")["native_path"] = "/replacement-toolbar"
                self.extension_structure(popup)
                with self.permission_clock():
                    self.assertTrue(session.open_popup(permission_deadline=16))
                    session.popup_events.create.assert_not_called()
                    self.assertIsNone(session.popup_events.callback)
                    session.observe_return_menu(menu, None)
                    if change == "none":
                        session.observe_return_menu(popup, root)
                        self.assertIsNone(session.return_menu_choice)
                    else:
                        with self.assertRaises(CheckFailure):
                            session.observe_return_menu(popup, root)
                        self.assertIsNotNone(session.return_menu_choice)
                self.assertEqual(session.click.call_count, 2)

    def test_same_tab_return_reacquires_temporary_status_and_refuses_a_replacement_tab(self):
        for change in ("none", "tab", "status"):
            with self.subTest(change=change):
                before = self.extension_menu_surface("before")
                menu = self.structured_extension_menu("Can read and change data for this visit")
                after = self.structured_extension_menu("Can read and change data for this visit")
                session = self.returning_menu_session(before, menu, after)
                if change == "tab":
                    self.native_menu_row(menu, "/selected-tab")["native_path"] = "/replaced-tab"
                    self.extension_structure(menu)
                elif change == "status":
                    self.native_menu_row(after, "/site-status")["rect"] = (31, 95, 240, 20)
                with self.permission_clock():
                    if change == "none":
                        self.assertTrue(session.open_popup(permission_deadline=16))
                        self.assertEqual([c.args[0]["native_path"] for c in session.click.call_args_list],
                                         ["/extensions", "/extension-action"])
                        session.observe_return_menu(menu, None)
                        changed = self.structured_extension_menu("Run for this visit only")
                        with self.failure("firefox-permission-return-menu-status"):
                            session.observe_return_menu(changed, None)
                        self.assertEqual(session.click.call_count, 2)
                    else:
                        with self.assertRaises(CheckFailure):
                            session.open_popup(permission_deadline=16)
                        self.assertEqual(session.click.call_count, 1)

    def nested_menu_title(self, rows, *, caption="", address="/title-text", role="static"):
        heading = self.native_menu_row(rows, "/extensions-heading")
        heading.update(name=caption, text="￼")
        leaf = dict(row("Extensions", role, rect=(12, 12, 85, 18),
                        ancestors=(*heading["ancestors"], ("heading", caption))),
                    path=(*heading["path"], 0), native_path=address, owner=PID)
        rows.append(leaf)
        self.extension_structure(rows)
        return leaf

    def test_native_gecko_title_tags_are_read_only_on_a_caption_and_its_ancestors(self):
        visible = {"VISIBLE", "SHOWING", "ENABLED", "SENSITIVE"}
        leaf = native_node("text", "Extensions", visible)
        leaf.getAttributes.return_value = ["tag:private-value", "id:private-marker"]
        span = native_node("section", "", visible, (leaf,))
        span.getAttributes.return_value = {"tag": "span", "id": "private-marker"}
        heading = native_node("section", "", visible, (span,))
        heading.getAttributes.return_value = ["tag:h1", "id:private-marker"]
        unrelated = native_node("section", "", visible)
        unrelated.getAttributes.return_value = ["tag:h1"]
        panel = native_node("panel", "", visible, (heading, unrelated))
        with self.acquired_permissions(self.permission_desktop(panel)):
            rows = {item["native_path"]: item for item in firefox.firefox_tree(PID)}
        self.assertEqual(rows[heading.path]["menu_title_tag"], "h1")
        self.assertEqual(rows[span.path]["menu_title_tag"], "span")
        self.assertNotIn("menu_title_tag", rows[leaf.path])
        self.assertNotIn("menu_title_tag", rows[unrelated.path])
        self.assertNotIn("private-marker", repr(rows))
        unrelated.getAttributes.assert_not_called()

    def gecko_title_structure(self, rows):
        leaf = self.nested_menu_title(rows, caption="Extensions")
        heading = self.native_menu_row(rows, "/extensions-heading")
        heading.update(role="section", menu_title_tag="h1")
        ancestry = (*heading["ancestors"], ("section", "Extensions"))
        span = dict(row("Extensions", "section", rect=(11, 11, 90, 20), ancestors=ancestry),
                    path=leaf["path"], native_path="/localized-span", owner=PID, menu_title_tag="span")
        leaf.update(path=(*span["path"], 0), ancestors=(*ancestry, ("section", "Extensions")))
        rows.append(span)
        self.extension_structure(rows)
        return heading, span, leaf

    def test_gecko_native_h1_and_span_prove_one_caption_on_each_route(self):
        for returning in (False, True):
            with self.subTest(returning=returning):
                before = self.extension_menu_surface("before")
                status = "Can read and change data for this visit" if returning else "Run for this visit only"
                menu = self.structured_extension_menu(status)
                self.gecko_title_structure(menu)
                popup = self.extension_menu_surface("popup")
                session = (self.returning_menu_session(before, menu, menu) if returning else
                           self.extension_menu_session(before, before, menu, menu, popup))
                with self.permission_clock():
                    self.assertTrue(session.open_popup(permission_deadline=16 if returning else None))
                self.assertEqual([call.args[0]["native_path"] for call in session.click.call_args_list],
                                 ["/extensions", "/extension-action"])
                if returning:
                    self.assertEqual(len(session.return_menu_choice.title), 3)

    def test_gecko_title_rejects_unproved_semantics_and_distinguishes_the_fixed_cut(self):
        for change, detail in (("heading-tag", "title-heading-unproved"), ("heading-state", "title-heading-state"),
                               ("span-tag", "title-leaf-role"), ("leaf-state", "title-leaf-state"),
                               ("non-leaf", "title-leaf-children"), ("conflict", "title-conflict")):
            with self.subTest(change=change):
                before = self.extension_menu_surface("before")
                menu = self.structured_extension_menu()
                heading, span, leaf = self.gecko_title_structure(menu)
                if change == "heading-tag":
                    heading.pop("menu_title_tag")
                elif change == "heading-state":
                    heading["states"].add("FOCUSABLE")
                elif change == "span-tag":
                    span.pop("menu_title_tag")
                elif change == "leaf-state":
                    leaf["states"].add("FOCUSED")
                elif change == "non-leaf":
                    menu.append(dict(leaf, name="", path=(*leaf["path"], 0), native_path="/nested-beyond-leaf",
                                     ancestors=(*leaf["ancestors"], (leaf["role"], leaf["name"]))))
                elif change == "conflict":
                    span.update(text="Different title")
                self.extension_structure(menu)
                session = self.extension_menu_session(before, before, menu)
                with self.permission_clock(), self.failure("firefox-permission-preopen-menu-" + detail):
                    session.open_popup()
                self.assertEqual(session.click.call_count, 1)

    def test_native_title_leaf_is_bound_through_one_assembled_menu_on_both_routes(self):
        for returning in (False, True):
            with self.subTest(returning=returning):
                before = self.extension_menu_surface("before")
                status = "Can read and change data for this visit" if returning else "Run for this visit only"
                pending = self.structured_extension_menu(status)
                heading = self.native_menu_row(pending, "/extensions-heading")
                heading.update(name="", text="￼")
                self.extension_structure(pending)
                menu = self.structured_extension_menu(status)
                self.nested_menu_title(menu)
                popup = self.extension_menu_surface("popup")
                if returning:
                    session = self.returning_menu_session(before, pending, menu)
                    session.permission_snapshot.reset_mock()
                    session.permission_snapshot.side_effect = iter((before, pending, menu, menu))
                else:
                    session = self.extension_menu_session(before, before, pending, menu, menu, popup)
                with self.permission_clock():
                    self.assertTrue(session.open_popup(permission_deadline=16 if returning else None))
                self.assertEqual([call.args[0]["native_path"] for call in session.click.call_args_list],
                                 ["/extensions", "/extension-action"])
                self.assertEqual(session.permission_snapshot.call_count, 4 if returning else 7)

    def test_agreeing_heading_and_leaf_form_one_title_but_contradictions_stop_before_click(self):
        for problem, detail in (
                ("none", None), ("parent", "title-conflict"), ("leaf", "title-conflict"),
                ("duplicate", "title-duplicate"), ("hidden", "title-hidden"),
                ("role", "title-leaf-role"), ("geometry", "title-misplaced"),
                ("misordered", "title-misplaced"), ("missing", "title-missing")):
            with self.subTest(problem=problem):
                before = self.extension_menu_surface("before")
                menu = self.structured_extension_menu()
                heading = self.native_menu_row(menu, "/extensions-heading")
                leaf = self.nested_menu_title(menu, caption="Extensions")
                if problem == "parent":
                    heading.update(text="Different title")
                elif problem == "leaf":
                    leaf.update(text="Different title")
                elif problem == "duplicate":
                    menu.append(dict(leaf, path=(*heading["path"], 1), native_path="/other-title-text"))
                elif problem == "hidden":
                    heading["states"].discard("SHOWING")
                elif problem == "role":
                    leaf["role"] = "paragraph"
                elif problem == "geometry":
                    leaf["rect"] = (12, 40, 85, 18)
                elif problem == "misordered":
                    for item in menu:
                        if item["path"][:4] == heading["path"][:3] + (0,):
                            item["path"] = (*item["path"][:3], 1, *item["path"][4:])
                        elif item["path"][:4] == heading["path"][:3] + (1,):
                            item["path"] = (*item["path"][:3], 0, *item["path"][4:])
                elif problem == "missing":
                    menu.remove(leaf)
                    heading.update(name="", text="￼")
                self.extension_structure(menu)
                popup = self.extension_menu_surface("popup")
                session = self.extension_menu_session(before, before, menu, menu,
                                                      menu if problem == "missing" else popup)
                with self.permission_clock():
                    if detail is None:
                        self.assertTrue(session.open_popup())
                    else:
                        with self.failure("firefox-permission-preopen-menu-" + detail):
                            session.open_popup()
                self.assertEqual(session.click.call_count, 2 if detail is None else 1)

    def test_assembly_cannot_restore_a_lost_branch_witness_or_ignore_a_permission_change(self):
        for change in ("lost-node", "replacement", "departed", "partial", "permission", "focus"):
            with self.subTest(change=change):
                before = self.extension_menu_surface("before")
                pending = self.structured_extension_menu()
                self.native_menu_row(pending, "/extensions-heading").update(name="")
                self.extension_structure(pending)
                changed = self.structured_extension_menu()
                self.nested_menu_title(changed)
                if change == "lost-node":
                    changed.remove(self.native_menu_row(changed, "/other-status"))
                elif change == "replacement":
                    self.native_menu_row(changed, "/extensions-menu")["native_path"] = "/replacement-menu"
                elif change == "departed":
                    changed = self.extension_menu_surface("before")
                elif change == "permission":
                    changed.append(dict(row("Allow", "button", ancestors=changed[6]["ancestors"]),
                                        path=(0, 0, 4), owner=PID, native_path="/unrequested-permission"))
                self.extension_structure(changed)
                if change == "partial":
                    del changed[1]["native_tree"]
                menu = self.structured_extension_menu()
                self.nested_menu_title(menu)
                session = self.extension_menu_session(before, before, pending, changed, menu)
                if change == "focus":
                    focus = session.x_focus.return_value
                    session.x_focus.side_effect = (focus, focus, (17, 17), focus)
                with self.permission_clock(), self.assertRaises(CheckFailure):
                    session.open_popup()
                self.assertEqual(session.permission_snapshot.call_count, 5)
                self.assertEqual(session.click.call_count, 1)
                self.assertFalse(session.permission_request_started)

    def test_nested_title_identity_is_reacquired_and_retires_when_popup_replaces_menu(self):
        for phase in ("reacquire", "still-open", "departed"):
            with self.subTest(phase=phase):
                before = self.extension_menu_surface("before")
                menu = self.structured_extension_menu()
                self.nested_menu_title(menu)
                changed = self.structured_extension_menu()
                self.nested_menu_title(changed, address="/replacement-title")
                if phase == "departed":
                    changed = self.extension_menu_surface("popup")
                    prior = self.native_menu_row(menu, "/title-text")
                    changed.append(dict(prior, name="Renamed", path=(0, 0, 2, 1),
                                        ancestors=changed[7]["ancestors"]))
                    self.extension_structure(changed)
                samples = [before, menu, changed] if phase == "reacquire" else [before, menu, menu, changed]
                session = self.extension_menu_session(before, *samples)
                with self.permission_clock(), self.assertRaises(CheckFailure):
                    session.open_popup()
                self.assertEqual(session.click.call_count, 1 if phase == "reacquire" else 2)
                self.assertIsNone(session.preopen_popup)

    def test_primary_on_unchanged_topology_cannot_wait_for_the_real_menu(self):
        for returning in (False, True):
            with self.subTest(returning=returning):
                before, changed = (self.extension_menu_surface("before") for _ in range(2))
                for rows, name in ((before, "Other toolbar control"), (changed, firefox.ADDON)):
                    toolbar = self.native_menu_row(rows, "/extensions")
                    rows.append(dict(toolbar, name=name, path=(0, 0, 0, 1), native_path="/other-control"))
                    self.extension_structure(rows)
                menu = self.structured_extension_menu()
                session = (self.returning_menu_session(before, changed, menu) if returning else
                           self.extension_menu_session(before, before, changed, menu))
                phase = "return-menu" if returning else "preopen-menu"
                with self.permission_clock(), self.failure(f"firefox-permission-{phase}-choice"):
                    session.open_popup(permission_deadline=16 if returning else None)
                self.assertEqual([call.args[0]["native_path"] for call in session.click.call_args_list],
                                 ["/extensions"])

    def test_toolbar_retains_its_name_and_bounds_but_can_gain_hover_and_focus(self):
        for returning in (False, True):
            for change in ("name", "bounds", "hover"):
                with self.subTest(returning=returning, change=change):
                    before = self.extension_menu_surface("before")
                    status = "Can read and change data for this visit" if returning else "Run for this visit only"
                    menu = self.structured_extension_menu(status)
                    toolbar = self.native_menu_row(menu, "/extensions")
                    if change == "name":
                        toolbar.update(name="Replaced toolbar caption")
                    elif change == "bounds":
                        toolbar.update(rect=(11, 10, 100, 25))
                    else:
                        toolbar.update(description="Current hover")
                        toolbar["states"].update(("FOCUSED", "FOCUSABLE"))
                    popup = self.extension_menu_surface("popup")
                    session = (self.returning_menu_session(before, menu, menu) if returning else
                               self.extension_menu_session(before, before, menu, menu, popup))
                    phase = "return-menu" if returning else "preopen-menu"
                    with self.permission_clock():
                        if change == "hover":
                            self.assertTrue(session.open_popup(permission_deadline=16 if returning else None))
                        else:
                            with self.failure(f"firefox-permission-{phase}-reacquired"):
                                session.open_popup(permission_deadline=16 if returning else None)
                    self.assertEqual(session.click.call_count, 2 if change == "hover" else 1)

    def test_menu_requires_the_original_firefox_owner_at_every_ancestor(self):
        for returning in (False, True):
            with self.subTest(returning=returning):
                before = self.extension_menu_surface("before")
                status = "Can read and change data for this visit" if returning else "Run for this visit only"
                menu = self.structured_extension_menu(status)
                root_path = (0, 0, 2)
                for item in menu:
                    if item["path"][:len(root_path)] == root_path:
                        item["path"] = (*root_path, 0, *item["path"][len(root_path):])
                        item["ancestors"] = (*item["ancestors"][:2], ("panel", ""), *item["ancestors"][2:])
                before[5]["path"] = (0, 0, 3)
                for rows in (before, menu):
                    rows.append(dict(row("", "panel", ancestors=before[5]["ancestors"], rect=VIEW),
                                     path=root_path, native_path="/foreign-ancestor", owner=PID + 1))
                    self.extension_structure(rows)
                session = (self.returning_menu_session(before, menu, menu) if returning else
                           self.extension_menu_session(before, before, menu, menu,
                                                       self.extension_menu_surface("popup")))
                phase = "return-menu" if returning else "preopen-menu"
                with self.permission_clock(), self.failure(f"firefox-permission-{phase}-owner"):
                    session.open_popup(permission_deadline=16 if returning else None)
                self.assertEqual(session.click.call_count, 1)

    def test_selected_site_status_identity_must_depart_even_in_a_reused_popup_panel(self):
        for returning in (False, True):
            with self.subTest(returning=returning):
                before = self.extension_menu_surface("before")
                status = "Can read and change data for this visit" if returning else "Run for this visit only"
                menu = self.structured_extension_menu(status)
                popup = self.extension_menu_surface("popup")
                popup[6]["native_path"] = "/extensions-menu"
                root = self.native_menu_row(popup, "/extension-popup")
                label = self.native_menu_row(menu, "/site-status")
                popup.append(dict(label, name="Renamed", path=(0, 0, 2, 1), ancestors=root["ancestors"]))
                self.extension_structure(popup)
                if returning:
                    session = self.returning_menu_session(before, menu, menu)
                    with self.permission_clock():
                        self.assertTrue(session.open_popup(permission_deadline=16))
                        with self.failure("firefox-permission-return-menu-action"):
                            session.observe_return_menu(popup, root)
                    self.assertIsNotNone(session.return_menu_choice)
                else:
                    session = self.extension_menu_session(before, before, menu, menu, popup)
                    with self.permission_clock(), self.failure("firefox-permission-preopen-popup-action"):
                        session.open_popup()
                    self.assertIsNone(session.preopen_popup)
                self.assertEqual(session.click.call_count, 2)

    @staticmethod
    def extension_structure(rows):
        frame = next(item for item in rows if item["role"] == "frame")
        frame["native_tree"] = tuple(sorted((item["path"], item["native_path"], item["owner"], item["role"],
                                               firefox.VISIBLE <= item["states"])
                                              for item in firefox.native(rows) if item is frame or
                                              firefox.descends(item, frame)))

    def extension_menu_session(self, baseline, *later, present=True):
        session = self.empty_notification_session(baseline)
        session.fixture_selected = types.MethodType(firefox.FirefoxSession.fixture_selected, session)
        session.x_focus = Mock(return_value=(int(MAIN, 16), int(MAIN, 16)))
        session.permission_snapshot.side_effect = chain([baseline, baseline], later, repeat(later[-1]))
        session.capture_empty_notification_baseline()
        events = PopupEvents()
        session.popup_events = events
        popup_loop = patch.object(firefox, "popup_event_loop", return_value=(
            events, events.timeout, events.create, PopupEventAccessible, PopupEventValue,
        ))
        popup_loop.start()
        self.addCleanup(popup_loop.stop)

        def click(target, _):
            if present and target["native_path"] == "/extension-action":
                events.emit(events.event(session.preopen_notification[0][0]))

        session._send_click = Mock(side_effect=click)
        session.click = Mock(wraps=session.click)
        return session

    def assert_popup_listener_retired(self, session, *, clicks=2):
        events = session.popup_events
        events.create.assert_called_once()
        admitted = events.listener.register_with_app.call_args_list
        expected = list(firefox.POPUP_DOCUMENT_EVENTS)
        if events.fail_registration is not None:
            expected = expected[:expected.index(events.fail_registration) + 1]
        self.assertEqual(admitted, [call(kind, None, session.preopen_notification[0][0]) for kind in expected])
        self.assertEqual(events.listener.deregister.call_args_list, [call(kind) for kind in expected])
        self.assertEqual(events.registered, set())
        self.assertIsNone(events.callback)
        self.assertIsNone(events.wake)
        paths = [call.args[0]["native_path"] for call in session._send_click.call_args_list]
        self.assertEqual(paths, ["/extensions", "/extension-action"][:clicks])
        self.assertFalse(session.permission_request_started)
        self.assertFalse(session.send_started)

    def test_scoped_listener_binds_immediate_deferred_and_preloaded_document_presentation(self):
        for kind in ("document:load-complete", "object:children-changed:add", "object:state-changed:showing"):
            with self.subTest(kind=kind):
                baseline = self.extension_menu_surface("before")
                menu = self.extension_menu_surface("menu")
                popup = self.extension_menu_surface("popup")
                if kind == "object:state-changed:showing":
                    popup[6]["native_path"] = "/extensions-menu"
                    self.extension_structure(popup)
                    hidden = ((0, 0, 2, 2), "/extension-popup", PID, "document web", False)
                    menu[1]["native_tree"] = tuple(sorted((*menu[1]["native_tree"], hidden)))
                session = self.extension_menu_session(baseline, baseline, menu, menu, popup, present=False)
                events = session.popup_events
                event = events.event(session.preopen_notification[0][0], kind=kind)

                def register(*args):
                    self.assertEqual(session.permission_snapshot.call_count, 4)
                    return events.register(*args)

                def click(target, _):
                    if target["native_path"] == "/extension-action":
                        self.assertEqual(session.permission_snapshot.call_count, 5)
                        if kind == "document:load-complete":
                            events.emit(event)
                        elif kind == "object:children-changed:add":
                            events.waiting.append(lambda: events.emit(event))
                        else:
                            events.jobs.append(lambda: events.emit(event))

                events.listener.register_with_app.side_effect = register
                session._send_click.side_effect = click
                with self.permission_clock():
                    self.assertTrue(session.open_popup())
                self.assertEqual(session.preopen_popup[2][1:], ("/extension-popup", PID))
                self.assertEqual(session.permission_snapshot.call_count, 6)
                self.assert_popup_listener_retired(session)

    def test_empty_blocking_wakeup_waits_for_the_owned_document_within_the_original_budget(self):
        for result in ("document", "empty", "callback", "dispatch", "unknown"):
            with self.subTest(result=result):
                baseline = self.extension_menu_surface("before")
                menu = self.extension_menu_surface("menu")
                popup = self.extension_menu_surface("popup")
                session = self.extension_menu_session(baseline, baseline, menu, menu, popup, present=False)
                events = session.popup_events
                matching = events.event(session.preopen_notification[0][0])
                invalid = events.event(session.preopen_notification[0][0])
                invalid.source.get_name.side_effect = LookupError("private native detail")
                blocking = []

                def iteration(block):
                    if not block:
                        return False
                    blocking.append(block)
                    self.assertEqual(session.permission_snapshot.call_count, 5)
                    self.assertIsNotNone(events.wake)
                    if len(blocking) == 1 or result == "empty":
                        return False
                    if result == "dispatch":
                        raise RuntimeError("private dispatch detail")
                    if result == "unknown":
                        return None
                    events.emit(invalid if result == "callback" else matching)
                    return result != "callback"

                events.iteration = Mock(side_effect=iteration)
                with self.permission_clock():
                    if result == "document":
                        self.assertTrue(session.open_popup())
                        self.assertEqual(session.preopen_popup[2][1:], ("/extension-popup", PID))
                        self.assertEqual(session.permission_snapshot.call_count, 6)
                        self.assertEqual(events.iteration.call_args_list, [call(False), call(True), call(True), call(False)])
                    else:
                        detail = {"empty": "timeout", "callback": "callback", "dispatch": "pump", "unknown": "pump"}[result]
                        with self.failure("firefox-permission-preopen-popup-" + detail):
                            session.open_popup()
                        self.assertIsNone(session.preopen_popup)
                        self.assertEqual(session.permission_snapshot.call_count, 5)
                self.assertEqual(len(blocking), firefox.POPUP_EVENT_LIMIT if result == "empty" else 2)
                self.assert_popup_listener_retired(session)

    def test_scoped_listener_qualifies_the_exact_document_after_unrelated_event_deliveries(self):
        baseline = self.extension_menu_surface("before")
        menu = self.extension_menu_surface("menu")
        popup = self.extension_menu_surface("popup")
        session = self.extension_menu_session(baseline, baseline, menu, menu, popup, present=False)
        events = session.popup_events
        registration = session.preopen_notification[0][0]
        changed_menu = events.event(object(), kind="object:state-changed:showing", role="panel")
        added_document = events.event(None, kind="object:children-changed:add", title="Another document")
        scalar_child = events.event(registration, kind="object:children-changed:add")
        scalar_child.any_data = PopupEventValue(17)
        matching = events.event(registration, kind="object:children-changed:add")
        selected_document = matching.any_data
        matching.any_data = PopupEventValue(selected_document)

        def click(target, _):
            if target["native_path"] != "/extension-action":
                return
            for event in (changed_menu, added_document, scalar_child):
                events.emit(event)
            self.assertEqual(session.permission_snapshot.call_count, 5)
            events.waiting.append(lambda: events.emit(matching))

        session._send_click.side_effect = click
        with self.permission_clock():
            self.assertTrue(session.open_popup())
        changed_menu.source.get_application.assert_not_called()
        added_document.source.get_application.assert_not_called()
        added_document.any_data.get_application.assert_not_called()
        scalar_child.source.get_application.assert_not_called()
        matching.source.get_application.assert_called_once_with()
        selected_document.get_application.assert_called_once_with()
        selected_document.get_process_id.assert_called_once_with()
        self.assertEqual(session.preopen_popup[2][1:], ("/extension-popup", PID))
        self.assertEqual(session.permission_snapshot.call_count, 6)
        self.assert_popup_listener_retired(session)

    def test_scoped_listener_refuses_a_disputed_exact_candidate_before_a_later_event(self):
        for dispute, reason in (
                ("source", "firefox-permission-preopen-popup-context"),
                ("child", "firefox-permission-preopen-popup-object-changed"),
                ("owner", "firefox-permission-preopen-popup-object-changed")):
            with self.subTest(dispute=dispute):
                baseline = self.extension_menu_surface("before")
                menu = self.extension_menu_surface("menu")
                popup = self.extension_menu_surface("popup")
                session = self.extension_menu_session(baseline, baseline, menu, menu, popup, present=False)
                events = session.popup_events
                registration = session.preopen_notification[0][0]
                matching = events.event(registration, kind="object:children-changed:add")
                disputed = events.event(registration, kind="object:children-changed:add")
                if dispute == "source":
                    disputed.source.get_application.return_value = object()
                elif dispute == "child":
                    disputed.any_data.get_application.return_value = object()
                else:
                    disputed.any_data.get_process_id.return_value = PID + 1

                def click(target, _):
                    if target["native_path"] == "/extension-action":
                        events.emit(disputed)
                        events.emit(matching)

                session._send_click.side_effect = click
                with self.permission_clock(), self.failure(reason):
                    session.open_popup()
                matching.any_data.get_role_name.assert_not_called()
                self.assertEqual(session.permission_snapshot.call_count, 5)
                self.assertIsNone(session.preopen_popup)
                self.assert_popup_listener_retired(session)

    def test_stale_unrelated_missing_or_wrong_document_events_never_authorize_input(self):
        for problem in ("stale", "unrelated", "geometry", "hidden", "missing", "address",
                        "owner", "registration", "two documents", "busy", "event flood", "expired"):
            with self.subTest(problem=problem):
                baseline = self.extension_menu_surface("before")
                menu = self.extension_menu_surface("menu")
                popup = self.extension_menu_surface("popup")
                session = self.extension_menu_session(baseline, baseline, menu, menu, popup, present=False)
                events = session.popup_events
                registration = session.preopen_notification[0][0]
                matching = events.event(registration)
                if problem == "stale":
                    events.jobs.append(lambda: events.emit(matching))

                def click(target, _):
                    if target["native_path"] != "/extension-action":
                        return
                    if problem == "busy":
                        events.busy = True
                    if problem == "event flood":
                        for _ in range(firefox.POPUP_EVENT_LIMIT + 1):
                            events.emit(matching)
                    if problem == "expired":
                        firefox.time.sleep(15)
                        events.emit(matching)
                    if problem == "two documents":
                        events.emit(matching)
                    candidates = {
                        "unrelated": events.event(object(), title="Another document"),
                        "geometry": events.event(registration, kind="object:bounds-changed", role="panel"),
                        "hidden": events.event(registration, kind="object:state-changed:showing", detail=0),
                        "address": events.event(registration, address="/another-popup"),
                        "owner": events.event(registration, owner=PID + 1),
                        "registration": events.event(object()),
                        "two documents": events.event(registration, address="/another-popup"),
                    }
                    if problem in candidates:
                        events.emit(candidates[problem])

                session._send_click.side_effect = click
                with self.permission_clock(), self.assertRaises(CheckFailure) as refused:
                    session.open_popup()
                self.assertIn(refused.exception.reason, FIREFOX_FAILURES)
                if problem in ("unrelated", "expired"):
                    self.assertEqual(refused.exception.reason, "firefox-permission-preopen-popup-timeout")
                self.assertIsNone(session.preopen_popup)
                self.assertEqual(session.permission_snapshot.call_count, 6 if problem == "address" else 5)
                self.assert_popup_listener_retired(session)

    def test_last_window_check_cannot_queue_the_presentation_for_a_later_click(self):
        baseline = self.extension_menu_surface("before")
        menu = self.extension_menu_surface("menu")
        popup = self.extension_menu_surface("popup")
        session = self.extension_menu_session(baseline, baseline, menu, menu, popup, present=False)
        events = session.popup_events
        event = events.event(session.preopen_notification[0][0])
        earlier = []

        def window_checked():
            if events.registered and session.permission_snapshot.call_count == 5:
                earlier.append(session.preopen_addon_clicked)
                events.jobs.append(lambda: events.emit(event))
            return MAIN

        session.active.side_effect = window_checked
        with self.permission_clock(), self.assertRaises(CheckFailure) as refused:
            session.open_popup()
        self.assertIn(refused.exception.reason, FIREFOX_FAILURES)
        self.assertTrue(earlier)
        self.assertFalse(any(earlier))
        self.assertFalse(events.jobs)
        self.assertEqual(session.permission_snapshot.call_count, 5)
        self.assertIsNone(session.preopen_popup)
        self.assert_popup_listener_retired(session)

    def test_listener_failure_or_stale_busy_queue_refuses_before_permission_and_send(self):
        for problem in ("setup", "register", "drain", "timer", "unregister"):
            with self.subTest(problem=problem):
                baseline = self.extension_menu_surface("before")
                menu = self.extension_menu_surface("menu")
                popup = self.extension_menu_surface("popup")
                session = self.extension_menu_session(baseline, baseline, menu, menu, popup)
                events = session.popup_events
                if problem == "setup":
                    events.create.side_effect = OSError("private setup detail")
                elif problem == "timer":
                    with patch.object(firefox, "popup_event_loop", return_value=(
                        events, Mock(side_effect=RuntimeError("private timer detail")), events.create,
                        PopupEventAccessible, PopupEventValue,
                    )), self.permission_clock(), self.failure("firefox-permission-preopen-popup-setup"):
                        session.open_popup()
                    self.assertIsNone(session.preopen_popup)
                    self.assert_popup_listener_retired(session)
                    continue
                elif problem == "register":
                    events.fail_registration = firefox.POPUP_DOCUMENT_EVENTS[1]
                elif problem == "drain":
                    events.busy = True
                else:
                    events.fail_teardown = firefox.POPUP_DOCUMENT_EVENTS[0]
                with self.permission_clock(), self.assertRaises(CheckFailure) as refused:
                    session.open_popup()
                detail = {"setup": "setup", "register": "registration", "drain": "pump", "unregister": "cleanup"}[problem]
                self.assertEqual(refused.exception.reason, "firefox-permission-preopen-popup-" + detail)
                self.assertIsNone(session.preopen_popup)
                if problem == "setup":
                    events.listener.register_with_app.assert_not_called()
                    events.listener.deregister.assert_not_called()
                    self.assertEqual(session._send_click.call_count, 1)
                else:
                    self.assert_popup_listener_retired(session, clicks=2 if problem == "unregister" else 1)

    def test_menu_sibling_insertion_and_popup_replacement_allow_one_exact_action_each(self):
        baseline = self.extension_menu_surface("before")
        menu = self.extension_menu_surface("menu")
        popup = self.extension_menu_surface("popup")
        session = self.extension_menu_session(baseline, baseline, menu, menu, popup)
        with self.permission_clock():
            self.assertTrue(session.open_popup())
        self.assertEqual([call.args[0]["native_path"] for call in session._send_click.call_args_list],
                         ["/extensions", "/extension-action"])
        session.require_no_permission_offer(popup)
        self.assertEqual(session._send_click.call_count, 2)

    def test_menu_activation_refuses_unaccounted_shift_wrong_ancestry_or_surface(self):
        def unaccounted(rows):
            rows[5]["path"] = (0, 0, 4)
        def replaced_tab(rows):
            rows[4]["native_path"] = "/different-tab"
        def foreign_action(rows):
            rows[-1]["owner"] = PID + 1
        def management(rows):
            rows[-1]["name"] = "Manage " + firefox.ADDON
        def duplicate(rows):
            rows.append(dict(rows[-1], path=(0, 0, 2, 2), native_path="/duplicate-action"))
        def malformed(rows):
            rows[-1]["ancestors"] = rows[2]["ancestors"]
        def ancestor(rows):
            rows[6]["native_path"] = "/unowned-menu"
            rows[-1]["path"] = (0, 0, 4)
        def changed_notice(rows):
            rows[5]["empty_action"] = "none"
        def missing_tree(rows):
            del rows[1]["native_tree"]
        def competing_prompt(rows):
            rows.append(dict(row("Allow", "button", ancestors=rows[6]["ancestors"]),
                             path=(0, 0, 4), owner=PID, native_path="/competing-choice"))
        cases = (unaccounted, replaced_tab, foreign_action, management, duplicate, malformed,
                 ancestor, changed_notice, missing_tree, competing_prompt)
        for mutate in cases:
            with self.subTest(mutate=mutate.__name__):
                baseline = self.extension_menu_surface("before")
                menu = self.extension_menu_surface("menu")
                if mutate is missing_tree:
                    mutate(menu)
                else:
                    mutate(menu)
                    self.extension_structure(menu)
                session = self.extension_menu_session(baseline, baseline, menu)
                with self.permission_clock(), self.assertRaises(CheckFailure):
                    session.open_popup()
                self.assertEqual([call.args[0]["native_path"] for call in session._send_click.call_args_list], ["/extensions"])

    def test_reacquired_menu_action_and_focus_are_required_before_addon_click(self):
        baseline = self.extension_menu_surface("before")
        menu = self.extension_menu_surface("menu")
        changed = self.extension_menu_surface("menu")
        changed[-1]["rect"] = (21, 90, 300, 30)
        for altered, loss in ((changed, False), (menu, True)):
            session = self.extension_menu_session(baseline, baseline, menu, altered)
            if loss:
                session.x_focus.side_effect = [(int(MAIN, 16), int(MAIN, 16)), (17, 17)]
            with self.permission_clock(), self.assertRaises(CheckFailure):
                session.open_popup()
            self.assertEqual([call.args[0]["native_path"] for call in session._send_click.call_args_list], ["/extensions"])

    def test_popup_wait_requires_a_document_before_the_first_traversal(self):
        baseline = self.extension_menu_surface("before")
        menu = self.extension_menu_surface("menu")
        popup = self.extension_menu_surface("popup")
        session = self.extension_menu_session(baseline, baseline, menu, menu, popup, present=False)
        events = session.popup_events
        original = session.preopen_notification[0][0]

        def delayed():
            self.assertEqual(session.permission_snapshot.call_count, 5)
            events.emit(events.event(original))

        def click(target, _):
            if target["native_path"] == "/extension-action":
                events.jobs.append(lambda: events.emit(events.event(original, title="Another document")))
                events.jobs.append(delayed)

        session._send_click.side_effect = click
        with self.permission_clock():
            self.assertTrue(session.open_popup())
        self.assertEqual(session.permission_snapshot.call_count, 6)
        self.assert_popup_listener_retired(session)

    def test_popup_wait_refuses_a_lost_original_even_if_a_later_popup_restores_it(self):
        for problem in ("tab", "notice", "tree", "notice action", "frame", "other sibling", "menu action"):
            with self.subTest(problem=problem):
                baseline = self.extension_menu_surface("before")
                menu = self.extension_menu_surface("menu")
                popup = self.extension_menu_surface("popup")
                changed = self.extension_menu_surface("menu" if problem == "menu action" else "before")
                if problem == "tab":
                    changed[4]["native_path"] = "/different-tab"
                elif problem == "notice":
                    changed.pop(5)
                elif problem == "tree":
                    del changed[1]["native_tree"]
                elif problem == "notice action":
                    changed[5]["empty_action"] = "none"
                elif problem == "frame":
                    changed[1]["native_path"] = "/other-frame"
                elif problem == "menu action":
                    changed[-1]["name"] = "Another native action"
                else:
                    changed.append(dict(row("", "panel", ancestors=changed[5]["ancestors"]),
                                        path=(0, 0, 3), native_path="/other-sibling", owner=PID))
                if problem != "tree":
                    self.extension_structure(changed)
                session = self.extension_menu_session(baseline, baseline, menu, menu, changed, popup)
                with self.permission_clock(), self.assertRaises(CheckFailure):
                    session.open_popup()
                self.assertEqual(session.permission_snapshot.call_count, 6)
                self.assertEqual(session._send_click.call_count, 2)
                self.assertIsNone(session.preopen_popup)
                self.assertFalse(session.permission_request_started)

    def test_popup_wait_refuses_focus_loss_even_if_the_popup_would_restore_it(self):
        baseline = self.extension_menu_surface("before")
        menu = self.extension_menu_surface("menu")
        popup = self.extension_menu_surface("popup")
        session = self.extension_menu_session(baseline, baseline, menu, menu, baseline, popup)
        focused = (int(MAIN, 16), int(MAIN, 16))
        session.x_focus.side_effect = [focused, focused, focused, (17, 17), focused]
        with self.permission_clock(), self.failure("firefox-permission-preopen-popup-context"):
            session.open_popup()
        self.assertEqual(session.permission_snapshot.call_count, 6)
        self.assertEqual(session._send_click.call_count, 2)
        self.assertIsNone(session.preopen_popup)
        self.assert_popup_listener_retired(session)

    def test_popup_event_does_not_authorize_an_incomplete_first_proof_or_a_retry(self):
        baseline = self.extension_menu_surface("before")
        menu = self.extension_menu_surface("menu")
        popup = self.extension_menu_surface("popup")
        for problem in ("missing tree", "menu remains", "menu departed", "competing registration", "two documents"):
            with self.subTest(problem=problem):
                first = self.extension_menu_surface("popup")
                if problem == "missing tree":
                    first = []
                elif problem == "menu remains":
                    first = menu
                elif problem == "menu departed":
                    first = baseline
                elif problem == "competing registration":
                    first[0]["registration"] = object()
                else:
                    root = self.native_menu_row(first, "/extension-popup")
                    first.append(dict(root, path=(0, 0, 2, 1), native_path="/other-popup"))
                    self.extension_structure(first)
                session = self.extension_menu_session(baseline, baseline, menu, menu, first, popup)
                with self.permission_clock(), self.assertRaises(CheckFailure) as refused:
                    session.open_popup()
                if problem == "competing registration":
                    self.assertEqual(refused.exception.reason, "firefox-permission-preopen-popup-registration-changed")
                self.assertEqual(session.permission_snapshot.call_count, 6)
                self.assertIsNone(session.preopen_popup)
                self.assert_popup_listener_retired(session)

    def test_popup_refuses_renamed_prior_menu_objects_or_lost_firefox_focus(self):
        for problem in ("heading", "action", "focus"):
            with self.subTest(problem=problem):
                baseline = self.extension_menu_surface("before")
                menu = self.extension_menu_surface("menu")
                popup = self.extension_menu_surface("popup")
                if problem != "focus":
                    popup[6]["native_path"] = menu[6]["native_path"]  # reused outer panel
                    prior = menu[7 if problem == "heading" else 8]
                    popup.append(dict(prior, name="Renamed native control", path=(0, 0, 2, 1)))
                    self.extension_structure(popup)
                session = self.extension_menu_session(baseline, baseline, menu, menu, popup)
                if problem == "focus":
                    focused = (int(MAIN, 16), int(MAIN, 16))
                    session.x_focus.side_effect = [focused, focused, focused, (17, 17)]
                with self.permission_clock(), self.assertRaises(CheckFailure):
                    session.open_popup()
                self.assertEqual(session._send_click.call_count, 2)
                self.assertIsNone(session.preopen_popup)
                self.assertFalse(session.permission_request_started)

    def test_only_the_exact_nonlocalized_ancestor_action_can_describe_an_empty_notice(self):
        def notice(count, names=()):
            node = native_node("notification", "", {"SHOWING", "VISIBLE"})
            node.get_interfaces.return_value = ["Accessible", "Action", "Text", "Hypertext", "EditableText"]
            node.queryAction.return_value.nActions = count
            node.queryAction.return_value.getName.side_effect = list(names)
            return node

        for count, names, expected in (
                (0, (), "none"), (1, ("clickAncestor",), "ancestor"),
                (1, ("click",), None), (1, ("ClickAncestor",), None),
                (1, ("click ancestor",), None), (1, ("unknown",), None),
                (2, ("clickAncestor", "clickAncestor"), None),
                (True, ("clickAncestor",), None), (None, (), None)):
            with self.subTest(count=count, names=names):
                node = notice(count, names)
                evidence = {}
                reason = firefox.empty_native_diagnostic(node, evidence)
                if expected is None:
                    self.assertIsNotNone(reason)
                    self.assertNotIn("empty_action", evidence)
                else:
                    self.assertIsNone(reason)
                    self.assertEqual(evidence["empty_action"], expected)
                node.queryAction.return_value.doAction.assert_not_called()
                node.queryEditableText.assert_not_called()
        unreadable = notice(1)
        unreadable.queryAction.return_value.getName.side_effect = RuntimeError("private")
        self.assertEqual(firefox.empty_native_diagnostic(unreadable), "firefox-permission-before-empty-read")
        unreadable.queryAction.return_value.doAction.assert_not_called()

    def test_delegated_notice_requires_two_passive_observations_before_opening_the_popup(self):
        first, second = self.delegated_notification(False), self.delegated_notification(False)
        reviewed = self.delegated_notification()
        session = self.empty_notification_session(reviewed)
        with patch.object(firefox, "input_command") as send:
            with self.failure("firefox-permission-before-empty-baseline"):
                session.require_no_permission_offer(reviewed)
            session.permission_snapshot = Mock(side_effect=[first, second])
            session.capture_empty_notification_baseline()
            self.assertEqual(session.permission_snapshot.call_count, 2)
            session.permission_snapshot = Mock(return_value=reviewed)
            session.require_no_permission_offer(reviewed)
            send.assert_not_called()

            session.permission_context = firefox.permission_context(reviewed, PID)
            session.permission_request_started = True
            state, offer = firefox.permission_offer(native_permission(), VIEW, PID)
            self.assertEqual(state, "live")
            session.permission_prior = offer
            session.permission_click_started = True
            session.permission_click_completed = True
            session.permission_snapshot = Mock(return_value=second)
            self.assertTrue(session.permission_clear(first))
            self.assertIsNone(session.permission_return)
            changed = self.delegated_notification(False)
            changed[2]["empty_action"] = "none"
            with self.assertRaises(CheckFailure):
                session.permission_clear(changed)
            send.assert_not_called()

    def test_delegated_baseline_refuses_changed_owner_or_action_and_a_premature_popup(self):
        for change in (
                lambda rows: rows[2].update(owner=PID + 1),
                lambda rows: rows[2].update(native_path="/replaced"),
                lambda rows: rows[2].update(empty_action="none"),
                lambda rows: rows[2].update(rect=(1, 2, 3, 4)),
                lambda rows: rows.extend(self.delegated_notification()[3:])):
            with self.subTest(change=change):
                first, second = self.delegated_notification(False), self.delegated_notification(False)
                change(second)
                session = self.empty_notification_session(second)
                session.permission_snapshot.side_effect = [first, second]
                with patch.object(firefox, "input_command") as send, self.assertRaises(CheckFailure):
                    session.capture_empty_notification_baseline()
                send.assert_not_called()

    def test_native_active_dialog_is_not_omitted_when_one_visibility_flag_is_missing(self):
        for state in ("ACTIVE", "FOCUSED"):
            for role in ("dialog", "frame"):
                with self.subTest(state=state, role=role):
                    transient = native_node(role, "Synthetic competing window", {"VISIBLE", state})
                    desktop = self.permission_desktop(transient)
                    with self.acquired_permissions(desktop):
                        rows = firefox.firefox_tree(PID)
                    self.assertTrue(any(item["role"] == role and state in item["states"] for item in rows))
                    self.assertEqual(firefox.permission_offer(rows, VIEW, PID)[0], firefox.PERMISSION_OFFER_AMBIGUOUS)

    def test_exact_native_permission_fragment_outside_the_notification_blocks_every_phase(self):
        ancestors = native_permission()[2]["ancestors"]
        for value in (*firefox.PERMISSION_LABELS, "Deny", "Allow"):
            for field in ("name", "text"):
                with self.subTest(value=value, field=field):
                    fragment = dict(row("", "button" if value in ("Deny", "Allow") else "label", ancestors=ancestors),
                                    path=(0, 0, 9), native_path="/outside", owner=PID)
                    fragment[field] = value
                    absent = [*native_permission()[:2], fragment]
                    empty = [*self.empty_notification(), fragment]
                    live = [*native_permission(), fragment]
                    with patch.object(firefox, "input_command") as send:
                        for surface in (absent, empty, live):
                            self.assertEqual(firefox.permission_offer(surface, VIEW, PID)[0],
                                             firefox.PERMISSION_OFFER_AMBIGUOUS)
                        session = self.empty_notification_session(absent)
                        with self.failure("firefox-permission-preopen-first-permission-fragments"):
                            session.capture_empty_notification_baseline()
                        session = self.empty_notification_session(empty)
                        with self.failure(firefox.PERMISSION_OFFER_AMBIGUOUS):
                            session.require_no_permission_offer(empty)
                        session = self.completed_native_click(empty)
                        with self.failure(firefox.PERMISSION_OFFER_AMBIGUOUS):
                            session.permission_clear(empty)
                        send.assert_not_called()

                    web = dict(fragment, ancestors=(*ancestors, ("document web", "Synthetic fixture")))
                    self.assertEqual(firefox.permission_offer([*native_permission()[:2], web], VIEW, PID)[0], "absent")
                    self.assertEqual(firefox.permission_offer([*native_permission(), web], VIEW, PID)[0], "live")

    def test_no_question_requires_a_repeated_empty_notification_before_the_request_only(self):
        first = self.empty_notification()
        session = self.empty_notification_session(self.empty_notification())
        with patch.object(firefox, "input_command") as send:
            session.require_no_permission_offer(first)
            session.permission_snapshot.assert_called_once_with()
            session.require_no_permission_offer(self.empty_notification())
            with self.failure(firefox.PERMISSION_OFFER_CHANGED):
                session.require_no_permission_offer(first[:2] + first[3:])
            self.assertEqual(session.observe_permission(first)[0], "firefox-permission-offer-wording-missing")
            session.permission_request_started = True
            with self.failure(firefox.PERMISSION_OFFER_CHANGED):
                session.require_no_permission_offer(first)
            send.assert_not_called()

    def test_empty_container_requires_the_same_positive_native_and_popup_identity(self):
        for change in (
                lambda items: items.clear(),
                lambda items: items.pop(2),
                lambda items: items[2].update(native_path="/replacement"),
                lambda items: items[2].update(rect=(1, 1, 3, 5)),
                lambda items: items[2].pop("empty_native"),
                lambda items: items[2]["states"].add("FOCUSABLE"),
                lambda items: items[3].update(native_path="/new-popup"),
                lambda items: items.append(dict(items[2], path=(0, 0, 3), native_path="/competitor")),
                lambda items: items.append(dict(native_permission()[3], role="panel", name="", states=set())),
                lambda items: items.append(native_permission()[3])):
            second = self.empty_notification()
            change(second)
            session = self.empty_notification_session(second)
            with patch.object(firefox, "input_command") as send:
                with self.assertRaises(firefox.CheckFailure):
                    session.require_no_permission_offer(self.empty_notification())
                session.permission_snapshot.assert_called_once_with()
                send.assert_not_called()

    def test_second_empty_read_cannot_authorize_return_on_a_changed_popup_control(self):
        for field in ("focus", "position", "enabled"):
            first, second = self.empty_notification(), self.empty_notification()
            first[-1]["states"].add("FOCUSED")
            if field != "focus":
                second[-1]["states"].add("FOCUSED")
            if field == "position":
                second[-1]["rect"] = (20, 10, 100, 25)
            if field == "enabled":
                second[-1]["states"].remove("ENABLED")
            session = self.empty_notification_session(second)
            with patch.object(firefox, "input_command") as send:
                with self.failure(firefox.PERMISSION_OFFER_CHANGED):
                    session.require_no_permission_offer(first)
                send.assert_not_called()

    def test_empty_firefox_text_role_can_expose_editable_text_without_being_editable(self):
        def node():
            notice = native_node("notification", "", {"SHOWING", "VISIBLE"})
            notice.get_interfaces.return_value = ["Accessible", "Action", "Text", "Hypertext", "EditableText"]
            notice.queryAction.return_value.nActions = 0
            notice.queryText.return_value.getNSelections.return_value = 0
            notice.queryHypertext.return_value.getNLinks.return_value = 0
            return notice

        self.assertTrue(firefox.empty_native_notification(node()))
        for change in (
                lambda n: n.get_interfaces.return_value.remove("Text"),
                lambda n: n.get_interfaces.return_value.remove("Hypertext"),
                lambda n: n.get_interfaces.return_value.append("Selection"),
                lambda n: n.get_interfaces.return_value.append("Value"),
                lambda n: setattr(n.queryText.return_value, "characterCount", 1),
                lambda n: setattr(n.queryText.return_value.getNSelections, "return_value", 1),
                lambda n: setattr(n.queryText.return_value.getNSelections, "side_effect", RuntimeError()),
                lambda n: setattr(n.queryHypertext.return_value.getNLinks, "return_value", 1),
                lambda n: setattr(n.queryHypertext.return_value.getNLinks, "side_effect", OSError()),
                lambda n: setattr(n.queryAction.return_value, "nActions", 1),
                lambda n: setattr(n, "childCount", 1)):
            notice = node()
            change(notice)
            self.assertFalse(firefox.empty_native_notification(notice))
            notice.queryEditableText.assert_not_called()

    def completed_native_click(self, returned):
        initial = self.empty_notification()
        session = self.empty_notification_session(initial)
        session.permission_context = firefox.permission_context(initial, PID)
        session.require_no_permission_offer(initial)
        session.permission_request_started = True
        live, prior = firefox.permission_offer(native_permission(), VIEW, PID)
        self.assertEqual(live, "live")
        session.permission_prior = prior
        session.permission_click_started = True
        session.permission_click_completed = True
        session.permission_snapshot = Mock(return_value=returned)
        return session

    def test_verified_choice_can_restore_the_exact_native_container_without_proving_an_answer(self):
        cleared = self.empty_notification()[:3]
        session = self.completed_native_click(cleared)
        with patch.object(firefox, "input_command") as send:
            self.assertTrue(session.permission_clear(cleared))
            session.permission_snapshot.assert_called_once_with()
            self.assertIsNone(session.permission_return)
            with self.failure(firefox.PERMISSION_POPUP_ABSENT):
                session.fresh_read_rows(cleared)
            refused = self.empty_notification()[:4]
            refused.append(dict(row(firefox.LOCAL_OFF_AFTER_REQUEST, "paragraph"), path=(0, 0, 2, 0),
                                ancestors=(*refused[3]["ancestors"], ("document web", firefox.POPUP))))
            session.permission_snapshot.return_value = refused
            with self.failure("firefox-permission-off"):
                session.fresh_read_rows(refused)
            self.assertIsNone(session.permission_return)
            send.assert_not_called()

    def test_empty_surface_during_request_or_without_the_original_click_is_not_a_dismissal(self):
        cleared = self.empty_notification()[:3]
        for field in ("permission_context", "permission_prior", "empty_notification", "permission_request_started",
                      "permission_click_started", "permission_click_completed"):
            session = self.completed_native_click(cleared)
            setattr(session, field, None)
            with self.subTest(field=field), patch.object(firefox, "input_command") as send:
                with self.assertRaises(firefox.CheckFailure):
                    session.permission_clear(cleared)
                send.assert_not_called()

    def test_restored_surface_requires_two_complete_matching_observations(self):
        for change in (
                lambda rows: rows.clear(),
                lambda rows: rows[0].update(registration="replacement"),
                lambda rows: rows[2].update(native_path="/replacement"),
                lambda rows: rows[2].update(rect=(1, 2, 3, 4)),
                lambda rows: rows[2].update(description="unexpected"),
                lambda rows: rows[2].update(empty_native=False),
                lambda rows: rows[2]["states"].add("EDITABLE"),
                lambda rows: rows[2]["states"].add("FOCUSED"),
                lambda rows: rows.append(dict(native_permission()[3], role="panel", name="", states=set())),
                lambda rows: rows.append(native_permission()[3]),
                lambda rows: rows.append(dict(rows[2], path=(0, 0, 4), native_path="/other")),
                lambda rows: rows.extend(native_permission()[3:]),
                lambda rows: rows.extend(self.empty_notification()[3:])):
            for stage in ("first", "second"):
                first, second = self.empty_notification()[:3], self.empty_notification()[:3]
                change(first if stage == "first" else second)
                session = self.completed_native_click(second)
                with self.subTest(stage=stage), patch.object(firefox, "input_command") as send:
                    with self.assertRaises(firefox.CheckFailure):
                        session.permission_clear(first)
                    send.assert_not_called()

    def test_direct_native_empty_check_cannot_use_an_interface_failure_or_hidden_child(self):
        def available():
            node = native_node("notification", "", {"SHOWING", "VISIBLE"})
            node.get_interfaces.return_value = ["Accessible", "Action", "Text", "Component"]
            node.queryAction.return_value.nActions = 0
            return node

        self.assertTrue(firefox.empty_native_notification(available()))
        for change in (
                lambda n: setattr(n, "name", " "),
                lambda n: setattr(n, "childCount", 1),
                lambda n: setattr(n, "description", "other"),
                lambda n: setattr(n.get_interfaces, "side_effect", RuntimeError()),
                lambda n: setattr(n.get_interfaces, "return_value", []),
                lambda n: setattr(n.queryText, "side_effect", OSError()),
                lambda n: setattr(n.queryText.return_value, "characterCount", 1),
                lambda n: setattr(n.queryAction, "side_effect", RuntimeError()),
                lambda n: setattr(n.queryAction.return_value, "nActions", 1)):
            node = available()
            change(node)
            self.assertFalse(firefox.empty_native_notification(node))

    def test_empty_native_reasons_distinguish_direct_predicates_and_failed_reads(self):
        def available():
            node = native_node("notification", "", {"SHOWING", "VISIBLE"})
            node.get_interfaces.return_value = ["Accessible", "Action", "Text", "Component"]
            node.queryAction.return_value.nActions = 0
            return node

        self.assertIsNone(firefox.empty_native_diagnostic(available()))
        cases = (
            ("name", lambda n: setattr(n, "name", " ")),
            ("description", lambda n: setattr(n, "description", " ")),
            ("child-count", lambda n: setattr(n, "childCount", 1)),
            ("interface-inventory", lambda n: setattr(n.get_interfaces, "return_value", [])),
            ("interface-inventory", lambda n: setattr(n.get_interfaces, "return_value", ["Accessible", 3])),
            ("interactive-interface", lambda n: setattr(n.get_interfaces, "return_value", ["Accessible", "Selection"])),
            ("interactive-interface", lambda n: setattr(n.get_interfaces, "return_value", ["Accessible", "EditableText"])),
            ("interactive-interface", lambda n: setattr(n.get_interfaces, "return_value", ["Accessible", "Value"])),
            ("action", lambda n: setattr(n.queryAction.return_value, "nActions", 1)),
            ("text-count", lambda n: setattr(n.queryText.return_value, "characterCount", 1)),
            ("text-value", lambda n: setattr(n.queryText.return_value.getText, "return_value", "private")),
            ("read", lambda n: setattr(n.get_interfaces, "side_effect", RuntimeError("private"))),
            ("read", lambda n: setattr(n.queryText, "side_effect", OSError("private"))),
            ("read", lambda n: setattr(n.queryAction, "side_effect", RuntimeError("private"))),
        )
        for short, change in cases:
            with self.subTest(short=short):
                node = available()
                change(node)
                self.assertEqual(firefox.empty_native_diagnostic(node), "firefox-permission-before-empty-" + short)
                if short == "read":
                    self.assertFalse(firefox.empty_native_notification(node))
        node = available()
        with patch.object(type(node), 'childCount', new_callable=PropertyMock, create=True, side_effect=[0, 1]):
            self.assertEqual(firefox.empty_native_diagnostic(node), "firefox-permission-before-empty-child-count-changed")

    def test_live_acquisition_preserves_direct_failure_reason_in_first_and_second_read(self):
        visible = {"VISIBLE", "SHOWING", "ENABLED", "SENSITIVE"}
        notice = native_node("notification", "", visible)
        notice.get_interfaces.return_value = ["Accessible", "Action", "Text", "Component"]
        notice.queryAction.return_value.nActions = 0
        document = self.permission_document(*[native_node(item["role"], item["name"] or item["text"], visible)
            for item in [*preview(), row("Allow local delivery", "button")]])
        desktop = self.permission_desktop(notice, document)
        session = self.empty_notification_session(None)
        session.permission_snapshot = lambda: session.snapshot()
        for phase in ("first", "second"):
            session.empty_notification = None
            notice.queryText.return_value.characterCount = 0
            with self.acquired_permissions(desktop), patch.object(firefox, "input_command") as send:
                if phase == "first":
                    notice.queryText.return_value.characterCount = 1
                first = session.snapshot()
                if phase == "second":
                    notice.queryText.return_value.characterCount = 1
                with self.failure("firefox-permission-before-empty-text-count"):
                    session.require_no_permission_offer(first)
                send.assert_not_called()

    def test_empty_surface_diagnostics_distinguish_visible_state_and_popup_predicates(self):
        for short, change in (
                ("empty-visibility", lambda rows: rows[2].update(states={"SHOWING"})),
                ("empty-focus", lambda rows: rows[2]["states"].add("FOCUSABLE")),
                ("empty-geometry", lambda rows: rows[2].update(rect=None)),
                ("empty-presentation-text", lambda rows: rows[2].update(text="private text")),
                ("empty-presentation-description", lambda rows: rows[2].update(description="private description")),
                ("popup-missing", lambda rows: rows.__delitem__(slice(3, None))),
                ("popup-visibility", lambda rows: rows[3].update(states={"VISIBLE"})),
                ("popup-identity", lambda rows: rows[3].update(native_path="")),
                ("popup-geometry", lambda rows: rows[3].update(rect=None)),
                ("popup-reviewed", lambda rows: rows.__delitem__(slice(4, -1))),
                ("popup-source", lambda rows: rows[4].update(name="Synthetic changed listing")),
                ("popup-history", lambda rows: rows.append(dict(rows[-1], name="Previous send"))),
                ("popup-allow-choice", lambda rows: rows.pop()),
                ("popup-send-choice", lambda rows: rows.append(dict(rows[-1], name="Send to Kareero"))),
                ("popup-title", lambda rows: rows.pop(4)),
                ("popup-timestamp", lambda rows: rows.pop(8))):
            with self.subTest(short=short):
                rows = self.empty_notification()
                change(rows)
                session = self.empty_notification_session(rows)
                with patch.object(firefox, "input_command") as send, self.failure("firefox-permission-before-" + short):
                    session.require_no_permission_offer(rows)
                session.permission_snapshot.assert_not_called()
                send.assert_not_called()

    def test_unknown_native_diagnostic_cannot_escape_or_override_the_private_empty_refusal(self):
        for diagnostic in ("some private native value", [], None):
            rows = self.empty_notification()
            rows[2].update(empty_native=False, empty_native_reason=diagnostic)
            session = self.empty_notification_session(rows)
            with self.failure("firefox-permission-before-empty-unconfirmed"), patch.object(firefox, "input_command") as send:
                session.require_no_permission_offer(rows)
                send.assert_not_called()
        rows = self.empty_notification()
        rows[2].update(name="nonempty presentation")
        with self.failure("firefox-permission-before-empty-presentation-name"):
            firefox.before_permission(rows, "firefox-permission-offer-wording-missing")
        with self.failure(firefox.PERMISSION_EVIDENCE):
            firefox.before_permission(rows, "unbounded private state")

    def test_public_receipt_accepts_only_fixed_current_pregrant_diagnostics(self):
        import installed_inbox_check as check
        from test_installed_firefox_assets import expected_pins
        pins = {name: "a" * width for name, width in check.PIN_LENGTHS.items()}
        browser = expected_pins()
        receipt = check.new_receipt(pins, firefox_assets=browser)
        index = check.FIREFOX_VISIT.index("firefox-listing-reviewed") + 1
        receipt.update(observations=list(check.FIREFOX_VISIT[:index]),
                       viewports=[{"width": 960, "height": 700}] * 2)
        for short in ("empty-unconfirmed", "empty-text-count", "empty-child-count-changed", "empty-read", "empty-baseline",
                      "popup-identity", "popup-title", "popup-timestamp"):
            reason = "firefox-permission-before-" + short
            with self.subTest(short=short):
                current = dict(receipt, reason=reason)
                def checked(data):
                    return check.checked_result(data, pins, 0, firefox_assets=browser)
                self.assertEqual(checked(current), current)
                self.assertFalse(check.accepted(current))
                self.assertIsNone(checked(dict(current, reason=reason + " private value")))
                self.assertIsNone(checked(dict(current, permissionReturn="retained")))
                for end in (index - 1, index + 1):
                    self.assertIsNone(checked(dict(current, observations=list(check.FIREFOX_VISIT[:end]))))

        for kind in ("witness", "unrelated-action", "focus", "name-timeout"):
            with self.subTest(choice_failure=kind):
                reason = "firefox-permission-offer-choice-" + kind
                current = dict(receipt, reason=reason)
                self.assertEqual(checked(current), current)
                self.assertFalse(check.accepted(current))
                self.assertIsNone(checked(dict(current, reason=reason + " private value")))
                self.assertIsNone(checked(dict(current, permissionReturn="retained")))
                self.assertIsNone(checked(dict(current, observations=list(check.FIREFOX_VISIT[:index - 1]))))
                after_offer = dict(current, observations=list(check.FIREFOX_VISIT[:index + 1]))
                if kind in ("witness", "unrelated-action"):
                    self.assertEqual(checked(after_offer), after_offer)
                else:
                    self.assertIsNone(checked(after_offer))
                self.assertIsNone(checked(dict(current, observations=list(check.FIREFOX_VISIT[:index + 2]),
                                               permissionReturn="retained")))

        reason = ("firefox-permission-offer-paired-diagnostic:"
                  "duplicate:retained:inside:eligible:eligible:root")
        paired = dict(receipt, reason=reason)
        self.assertEqual(checked(paired), paired)
        self.assertFalse(check.accepted(paired))
        for end in (index - 1, index + 1):
            self.assertIsNone(checked(dict(paired, observations=list(check.FIREFOX_VISIT[:end]))))
        for invalid in (reason + ":extra", reason.replace("duplicate", "private"),
                        reason.replace("duplicate", "complete-marked"),
                        reason.replace("duplicate", "unreadable"),
                        reason.replace("inside:eligible:", "inside:ineligible:"),
                        reason.replace("eligible:eligible:root", "ineligible:withheld:eligible"),
                        reason.replace("retained", "changed")):
            self.assertIsNone(checked(dict(paired, reason=invalid)))
        self.assertIsNone(check.checked_result(dict(check.new_receipt(pins), reason=reason), pins, 0))

        reason = ("firefox-permission-offer-paired-diagnostic:"
                  "complete-unmarked:retained:inside:eligible:withheld:duplicates:0111112:attributes:labels")
        paired = dict(receipt, reason=reason)
        self.assertEqual(checked(paired), paired)
        for verdict in ("extra-control-hidden", "extra-action-visible", "extra-link-hidden", "extra-label-visible",
                        "help-duplicate", "help-placement", "help-geometry", "label-duplicate"):
            fixed = dict(paired, reason=reason.replace("attributes", verdict))
            self.assertEqual(checked(fixed), fixed)
            self.assertIsNone(checked(dict(fixed, reason=fixed["reason"] + " private value")))
        self.assertIsNone(checked(dict(paired, reason=reason.replace("0111112", "0111119"))))
        self.assertIsNone(checked(dict(paired, reason=reason.replace("labels", "none"))))
        self.assertIsNone(checked(dict(paired, reason=reason.replace("attributes", "eligible"))))
        self.assertIsNone(checked(dict(paired, observations=list(check.FIREFOX_VISIT[:index + 1]))))

        baseline = check.FIREFOX_VISIT.index("firefox-fixture-opened") + 1
        self.assertIsNone(checked(dict(receipt, reason="firefox-permission-preopen-first-object-changed",
                                       observations=list(check.FIREFOX_VISIT[:baseline]))))
        for reason in ("firefox-permission-preopen-baseline", "firefox-permission-preopen-action",
                       "firefox-permission-preopen-first-acquisition", "firefox-permission-preopen-second-object-changed",
                       "firefox-permission-preopen-toolbar-context", "firefox-permission-preopen-menu-permission-fragments",
                       "firefox-permission-preopen-menu-presentation-changed",
                       "firefox-permission-preopen-first-empty-child-count-changed",
                       "firefox-permission-preopen-second-empty-presentation-text",
                       "firefox-permission-preopen-toolbar-incomplete", "firefox-permission-preopen-menu-offer-ambiguous",
                       "firefox-permission-preopen-first-evidence"):
            current = dict(receipt, reason=reason, observations=list(check.FIREFOX_VISIT[:baseline]))
            self.assertEqual(checked(current), current)
            self.assertFalse(check.accepted(current))
            self.assertIsNone(checked(dict(current, reason=reason + " private data")))
            self.assertIsNone(checked(dict(current, observations=list(check.FIREFOX_VISIT[:index]))))
            self.assertIsNone(checked(dict(current, observations=list(check.FIREFOX_VISIT[:baseline - 1]))))
            self.assertIsNone(checked(dict(current, observations=list(check.FIREFOX_VISIT[:baseline + 1]))))
            self.assertIsNone(checked(dict(current, permissionReturn="retained")))
        for reason in ("firefox-permission-preopen-unknown-empty-text-count",
                       "firefox-permission-preopen-first-empty-baseline",
                       "firefox-permission-preopen-menu-popup-title",
                       "firefox-permission-preopen-first-empty-text-count private text"):
            self.assertIsNone(checked(dict(receipt, reason=reason, observations=list(check.FIREFOX_VISIT[:baseline]))))
        for detail in ("setup", "registration", "callback", "pump", "timeout", "cleanup"):
            reason = "firefox-permission-preopen-popup-" + detail
            current = dict(receipt, reason=reason, observations=list(check.FIREFOX_VISIT[:baseline]))
            with self.subTest(reason=reason):
                self.assertEqual(checked(current), current)
                self.assertFalse(check.accepted(current))
                self.assertIsNone(checked(dict(current, reason=reason + " private detail")))
                for end in (baseline - 1, baseline + 1):
                    self.assertIsNone(checked(dict(current, observations=list(check.FIREFOX_VISIT[:end]))))
                for phase in ("first", "second", "toolbar", "menu"):
                    self.assertIsNone(checked(dict(current, reason=reason.replace("-popup-", f"-{phase}-"))))
        geometry = ("frame", "frame-owner", "registration", *(
            f"{traversal}-{detail}" for traversal in ("first", "second")
            for detail in ("siblings", "identity", "registration", "ancestor", "presentation",
                           "interfaces-actions", "unreadable")
        ))
        for suffix in ("", *("-" + item for item in geometry)):
            reason = "firefox-permission-preopen-popup-empty-geometry-context" + suffix
            current = dict(receipt, reason=reason, observations=list(check.FIREFOX_VISIT[:baseline]))
            with self.subTest(reason=reason):
                self.assertEqual(checked(current), current)
                self.assertFalse(check.accepted(current))
                self.assertIsNone(checked(dict(current, reason=reason + " private value")))
                self.assertIsNone(checked(dict(current, observations=list(check.FIREFOX_VISIT[:baseline - 1]))))
                self.assertIsNone(checked(dict(current, observations=list(check.FIREFOX_VISIT[:baseline + 1]))))
                if suffix:
                    for phase in ("first", "second", "toolbar", "menu"):
                        self.assertIsNone(checked(dict(current, reason=reason.replace("-popup-", f"-{phase}-"))))
        for phase, step in (("preopen-menu", "firefox-fixture-opened"),
                            ("return-menu", "firefox-native-grant-observed")):
            end = check.FIREFOX_VISIT.index(step) + 1
            for detail in ("title-missing", "title-conflict", "title-duplicate", "title-unsupported",
                           "title-hidden", "title-misplaced", "title-heading-unproved", "title-heading-state",
                           "title-leaf-role", "title-leaf-state", "title-leaf-children"):
                reason = f"firefox-permission-{phase}-{detail}"
                with self.subTest(reason=reason):
                    current = dict(receipt, reason=reason, observations=list(check.FIREFOX_VISIT[:end]))
                    self.assertEqual(checked(current), current)
                    self.assertFalse(check.accepted(current))
                    self.assertIsNone(checked(dict(current, reason=reason + " private value")))
                    self.assertIsNone(checked(dict(current, observations=list(check.FIREFOX_VISIT[:end - 1]))))
        for reason in ("firefox-fixture-native-caption", "firefox-fixture-native-context", "firefox-fixture-native-permission"):
            current = dict(receipt, reason=reason, observations=list(check.FIREFOX_VISIT[:baseline - 1]))
            self.assertEqual(checked(current), current)
            self.assertIsNone(checked(dict(current, reason=reason + " private data")))
            self.assertIsNone(checked(dict(current, observations=list(check.FIREFOX_VISIT[:baseline]))))

    def test_nonempty_silent_notification_and_partial_offer_do_not_permit_any_input(self):
        for item, reason in ((None, "empty-unconfirmed"),
                             (dict(native_permission()[3], role="panel", name=""), "other-content"),
                             (native_permission()[3], "partial-wording"),
                             (native_permission()[-1], "partial-choices")):
            rows = self.empty_notification()
            rows[2]["empty_native"] = False
            if item is not None:
                rows.append(item)
            session = self.empty_notification_session(rows)
            with patch.object(firefox, "input_command") as send:
                with self.failure("firefox-permission-before-" + reason):
                    session.require_no_permission_offer(rows)
                session.permission_snapshot.assert_not_called()
                send.assert_not_called()

    def test_missing_native_permission_conditions_stay_passive_before_allow(self):
        for short, change in (
                ("inactive", lambda rows: [r.update(states=set()) for r in rows[2:]]),
                ("container", lambda rows: rows[2].update(states={"VISIBLE"})),
                ("wording-missing", lambda rows: rows.pop(3)),
                ("wording-hidden", lambda rows: rows[3].update(states={"VISIBLE"})),
                ("choice-missing", lambda rows: rows.pop()),
                ("choice-hidden", lambda rows: rows[-2].update(states={"VISIBLE"})),
                ("clipped", lambda rows: rows[-1].update(rect=(10, 600, 100, 25))),
                ("disabled", lambda rows: rows[-1].update(states={"VISIBLE", "SHOWING"}))):
            with self.subTest(condition=short):
                rows = native_permission()
                change(rows)
                result = firefox.permission_offer(rows, VIEW, PID)
                reason = "firefox-permission-offer-" + short
                self.assertEqual(result, (reason, None))
                session = firefox.FirefoxSession(Path("firefox"), Path("listing.xpi"))
                session.observe_permission = Mock(return_value=result)
                prior = ("inactive" if short == "inactive" else
                         "partial-wording" if short.startswith("wording") else
                         "partial-choices" if short.startswith("choice") else "incomplete")
                with patch.object(firefox, "input_command") as send:
                    with self.failure("firefox-permission-before-" + prior):
                        session.require_no_permission_offer(rows)
                    with self.permission_clock(), self.failure(reason):
                        session.wait_permission_offer(1)
                    send.assert_not_called()
                live = firefox.permission_offer(native_permission(), VIEW, PID)
                session.observe_permission = Mock(side_effect=[result, live, live])
                with self.permission_clock():
                    self.assertEqual(session.wait_permission_offer(1), live[1])

    def test_a_single_complete_permission_offer_is_not_authority_to_click(self):
        session = firefox.FirefoxSession(Path("firefox"), Path("listing.xpi"))
        complete = firefox.permission_offer(native_permission(), VIEW, PID)
        session.observe_permission = Mock(return_value=complete)
        with patch.object(firefox, "input_command") as send, self.permission_clock(), \
                self.failure("firefox-permission-offer-unconfirmed"):
            session.wait_permission_offer(0.06)
        send.assert_not_called()

    def stock_permission_rows(self):
        rows = native_permission()
        root, caption = rows[2:4]
        tab = dict(row(firefox.TITLE, "page tab", ancestors=root["ancestors"]),
                   path=(0, 0, 0), owner=PID, native_path="/selected-tab")
        tab["states"].add("SELECTED")
        rows[5]["path"], rows[6]["path"] = rows[6]["path"], rows[5]["path"]
        rows[5]["rect"], rows[6]["rect"] = rows[6]["rect"], rows[5]["rect"]
        root.update(name=firefox.PERMISSION_CAPTION, permission_marks=frozenset({"notification"}))
        for item in rows[3:]:
            item["ancestors"] = (*root["ancestors"], ("notification", root["name"]))
        caption.update(name="", text="\ufffc", permission_marks=frozenset({"caption"}))
        for index, value in enumerate((firefox.ADDON, "requests additional settings")):
            rows.append(dict(row(value, "static", ancestors=(*caption["ancestors"], ("label", "")),
                                 rect=(20 + index * 75, 20, 75, 30)),
                             path=(*caption["path"], index), owner=PID, native_path=f"/caption/{index}"))
        for item, mark in zip(rows[6:8], ("permissions", "collection"), strict=True):
            item["name"] = item["name"].removeprefix("• ")
            item["text"] = item["name"]
            item["permission_marks"] = frozenset({"list-item"})
            parent = dict(row("", "list", ancestors=item["ancestors"], rect=item["rect"]),
                          path=item["path"], owner=PID, native_path=f"/{mark}-list",
                          permission_marks=frozenset({mark}))
            item["path"] = (*parent["path"], 0)
            item["ancestors"] = (*parent["ancestors"], ("list", ""))
            rows.append(parent)
        for choice, mark in zip(rows[8:10], ("deny", "allow"), strict=True):
            wrapper = dict(choice, permission_marks=frozenset({"button-host", mark}),
                           native_path=f"/wrapper/{mark}")
            choice["path"] = (*wrapper["path"], 0)
            choice["ancestors"] = (*wrapper["ancestors"], ("button", wrapper["name"]))
            choice["permission_marks"] = frozenset({"inner-button"})
            rows.append(wrapper)
        rows.append(tab)
        self.extension_structure(rows)
        return rows

    def paired_stock_permission(self):
        rows = self.stock_permission_rows()
        rows[2]["permission_marks_complete"] = True
        baseline = self.no_layout_notification(False)
        tab = next(item for item in rows if item["role"] == "page tab")
        baseline.append(dict(tab))
        baseline[2].update(native_path="/original-empty", permission_marks_complete=True)
        self.extension_structure(baseline)
        session = self.empty_notification_session(baseline)
        session.x_focus = Mock(return_value=(int(MAIN, 16), int(MAIN, 16)))
        session.capture_empty_notification_baseline()
        session.permission_context = firefox.permission_context(baseline, PID)
        session.empty_notification = (firefox.empty_chrome_surface(baseline), None)
        session.permission_request_started = True
        empty = dict(baseline[2], path=(0, 0, 2))
        rows.append(empty)
        self.extension_structure(rows)
        return session, baseline, rows

    def anonymous_paired_stock_permission(self, *, nested):
        session, baseline, rows = self.paired_stock_permission()
        question = rows[2]
        scope = [item for item in rows if firefox.descends(item, question)]
        outer = dict(question, name="", permission_attributes="complete-unmarked")
        outer.pop("permission_marks")
        rows[2] = outer
        if nested:
            inner = dict(question, role="panel", native_path="/nested-question", path=(*outer["path"], 0),
                         ancestors=(*outer["ancestors"], ("notification", "")))
            inner.update(permission_attributes="complete-marked")
            rows.append(inner)
            parent = (*inner["ancestors"], ("panel", inner["name"]))
        else:
            parent = (*outer["ancestors"], ("notification", ""))
        for item in scope:
            suffix = item["path"][len(question["path"]):]
            item["path"] = (*outer["path"], *((0,) if nested else ()), *suffix)
            item["ancestors"] = (*parent, *item["ancestors"][len(question["path"]):])
            item.update(permission_marks_complete=True, permission_attributes="complete-unmarked")
        self.extension_structure(rows)
        return session, baseline, rows

    def test_anonymous_paired_panel_admits_each_complete_native_stock_shape(self):
        for nested in (True, False):
            with self.subTest(nested=nested):
                session, baseline, rows = self.anonymous_paired_stock_permission(nested=nested)
                with patch.object(firefox, "input_command") as send:
                    state, offer = session.observe_permission(rows)
                    self.assertEqual(state, "live")
                    self.assertEqual(offer.target["native_path"], "/notification/6")
                    self.assertEqual(offer.target["permission_marks"], {"inner-button"})
                    self.assertEqual(offer.notification, firefox.native_identity(rows[2]))
                    session.permission_prior = offer
                    session.permission_click_started = session.permission_click_completed = True
                    session.permission_snapshot.return_value = baseline
                    self.assertEqual(session.observe_permission(baseline), ("absent", None))
                send.assert_not_called()

    def anonymous_permission_extra(self, rows, parent, path, *, role, name, states=None, rect=(12, 340, 90, 20)):
        extra = dict(row(name, role, rect=rect, ancestors=(*parent["ancestors"], (parent["role"], parent["name"]))),
                     owner=PID, native_path=f"/synthetic-extra/{path[-1]}-{len(path)}", path=path,
                     permission_marks_complete=True, permission_attributes="complete-unmarked")
        if states is not None:
            extra["states"] = states
        rows.append(extra)
        self.extension_structure(rows)
        return extra

    def test_each_anonymous_panel_can_retain_one_help_and_one_proved_inner_label(self):
        for nested in (False, True):
            with self.subTest(nested=nested):
                session, _, rows = self.anonymous_paired_stock_permission(nested=nested)
                panel = next(item for item in rows if item["native_path"] == "/nested-question") if nested else rows[2]
                allow = next(item for item in rows if item["native_path"] == "/notification/6")
                help_link = self.anonymous_permission_extra(rows, panel, (*panel["path"], 7),
                                                           role="link", name="Learn more")
                label = self.anonymous_permission_extra(rows, allow, (*allow["path"], 0),
                                                       role="static", name="Allow", rect=allow["rect"])
                with patch.object(firefox, "input_command") as send:
                    state, offer = session.observe_permission(rows)
                    self.assertEqual(state, "live")
                    self.assertEqual(offer.target, allow)
                    retained = {item[0] for item in offer.evidence}
                    self.assertIn(firefox.native_identity(help_link), retained)
                    self.assertIn(firefox.native_identity(label), retained)
                send.assert_not_called()

    def test_passive_deny_label_cannot_occupy_the_allow_rectangle(self):
        for nested in (False, True):
            with self.subTest(nested=nested):
                session, _, rows = self.anonymous_paired_stock_permission(nested=nested)
                deny = next(item for item in rows if item["native_path"] == "/notification/5")
                allow = next(item for item in rows if item["native_path"] == "/notification/6")
                self.anonymous_permission_extra(rows, deny, (*deny["path"], 0),
                                                role="static", name="Deny", rect=allow["rect"])
                with patch.object(firefox, "input_command") as send:
                    state, offer = session.observe_permission(rows)
                    self.assertIsNone(offer)
                    self.assertEqual(state.split(":")[-2], "label-geometry")
                send.assert_not_called()

    def test_anonymous_panel_refuses_an_unrelated_or_hidden_extra_action(self):
        for role, name, states, detail in (
                ("link", "Unrelated link", None, "extra-link-visible"),
                ("link", "Learn more", set(), "extra-link-hidden"),
                ("button", "Other action", set(), "extra-control-hidden"),
                ("static", "Allow", None, "extra-label-visible"),
        ):
            with self.subTest(detail=detail):
                session, _, rows = self.anonymous_paired_stock_permission(nested=False)
                panel = rows[2]
                self.anonymous_permission_extra(rows, panel, (*panel["path"], 7), role=role, name=name, states=states)
                with patch.object(firefox, "input_command") as send:
                    state, offer = session.observe_permission(rows)
                self.assertIsNone(offer)
                self.assertEqual(state.split(":")[-2], detail)
                send.assert_not_called()

    def test_anonymous_panel_refuses_duplicate_overlapping_or_entangled_help_and_labels(self):
        for issue, expected in (
                ("link-duplicate", "help-duplicate"), ("link-overlap", "help-geometry"),
                ("link-child", "extra-link-visible"), ("link-wording", "help-placement"),
                ("label-duplicate", "label-duplicate"), ("label-description", "extra-label-visible"),
        ):
            with self.subTest(issue=issue):
                session, _, rows = self.anonymous_paired_stock_permission(nested=False)
                panel = rows[2]
                allow = next(item for item in rows if item["native_path"] == "/notification/6")
                caption = next(item for item in rows if firefox.has_permission_mark(item, "caption"))
                if issue.startswith("link"):
                    parent = caption if issue == "link-wording" else panel
                    at = 2 if parent is caption else 7
                    geometry = allow["rect"] if issue == "link-overlap" else (12, 340, 90, 20)
                    link = self.anonymous_permission_extra(rows, parent, (*parent["path"], at),
                                                           role="link", name="Learn more", rect=geometry)
                    if issue == "link-duplicate":
                        self.anonymous_permission_extra(rows, panel, (*panel["path"], 8),
                                                        role="link", name="Learn more", rect=(12, 370, 90, 20))
                    if issue == "link-child":
                        self.anonymous_permission_extra(rows, link, (*link["path"], 0), role="static", name="")
                else:
                    label = self.anonymous_permission_extra(rows, allow, (*allow["path"], 0),
                                                             role="label", name="Allow", rect=allow["rect"])
                    if issue == "label-duplicate":
                        self.anonymous_permission_extra(rows, allow, (*allow["path"], 1), role="label",
                                                        name="Allow", rect=allow["rect"])
                    else:
                        label["description"] = "Deny"
                with patch.object(firefox, "input_command") as send:
                    state, offer = session.observe_permission(rows)
                    self.assertIsNone(offer)
                    self.assertEqual(state.split(":")[-2], expected)
                send.assert_not_called()

    def test_replacing_the_help_link_after_pointer_movement_prevents_click(self):
        session, _, rows = self.anonymous_paired_stock_permission(nested=False)
        panel = rows[2]
        link = self.anonymous_permission_extra(rows, panel, (*panel["path"], 7), role="link", name="Learn more")
        state, offer = session.observe_permission(rows)
        self.assertEqual(state, "live")
        session.permission_prior = offer
        changed = [dict(item, native_path="/changed-help") if item is link else dict(item) for item in rows]
        self.extension_structure(changed)
        session.permission_snapshot.side_effect = [rows, changed]
        with self.permission_clock(), self.failure(firefox.PERMISSION_OFFER_CHANGED), \
                patch.object(firefox, "input_command") as send:
            session.click_permission_offer(offer, 10)
        self.assertEqual([call.args[:2] for call in send.call_args_list], [("xdotool", "mousemove")])
        self.assertFalse(session.permission_click_started)

    def test_anonymous_paired_panel_refuses_incomplete_markers_and_hidden_competing_choices(self):
        for issue, diagnostic in (
                ("attributes", "attributes"), ("list", "wording-witnesses"),
                ("target", "choice-witnesses"), ("duplicate", "identifiers"),
                ("outside", "containment"), ("hidden", "extra-control-hidden"),
                ("overlap", "overlap"), ("owner", "ownership"),
        ):
            with self.subTest(issue=issue):
                session, _, rows = self.anonymous_paired_stock_permission(nested=issue in ("duplicate", "outside"))
                question = rows[2]
                allow = next(item for item in rows if item["native_path"] == "/notification/6")
                deny_host = next(item for item in rows if item["native_path"] == "/wrapper/deny")
                if issue == "attributes":
                    allow.update(permission_marks_complete=False, permission_attributes="duplicate")
                elif issue == "list":
                    next(item for item in rows if item["native_path"] == "/permissions-list").pop("permission_marks")
                elif issue == "target":
                    allow.pop("permission_marks")
                elif issue in ("duplicate", "outside", "hidden"):
                    extra = dict(row("Allow" if issue != "duplicate" else "", "button" if issue == "hidden" else "panel",
                                     ancestors=(*question["ancestors"], ("notification", ""))),
                                 owner=PID, native_path="/unexpected", permission_marks_complete=True,
                                 permission_attributes="complete-unmarked",
                                 path=(*question["path"], 7 if issue == "hidden" else 1))
                    if issue == "duplicate":
                        extra.update(permission_marks=frozenset({"notification"}),
                                     permission_attributes="complete-marked")
                    if issue == "hidden":
                        extra["states"] = set()
                    rows.append(extra)
                elif issue == "overlap":
                    allow["rect"] = deny_host["rect"]
                    next(item for item in rows if item["native_path"] == "/wrapper/allow")["rect"] = allow["rect"]
                else:
                    allow["owner"] = PID + 1
                self.extension_structure(rows)
                with patch.object(firefox, "input_command") as send:
                    state, offer = session.observe_permission(rows)
                    self.assertIsNone(offer)
                    self.assertEqual(state.split(":")[-2], diagnostic)
                send.assert_not_called()

    def test_anonymous_panels_refuse_passive_wording_outside_the_proved_question_fragments(self):
        for nested in (True, False):
            for text, value in (("Other extension requests additional settings", "u"),
                                ("• Read all website data", "u"), ("• " + firefox.PERMISSION_ITEMS[0], "I")):
                with self.subTest(nested=nested, words=text):
                    session, _, rows = self.anonymous_paired_stock_permission(nested=nested)
                    panel = (next(item for item in rows if item["native_path"] == "/nested-question")
                             if nested else rows[2])
                    extra = dict(row(text, "static", ancestors=(*panel["ancestors"], (panel["role"], panel["name"]))),
                                 owner=PID, native_path="/unexpected-wording", permission_marks_complete=True,
                                 permission_attributes="complete-unmarked", path=(*panel["path"], 7))
                    rows.append(extra)
                    self.extension_structure(rows)
                    with patch.object(firefox, "input_command") as send:
                        state, offer = session.observe_permission(rows)
                    self.assertIsNone(offer)
                    self.assertEqual(state.split(":")[-3:-1],
                                     [f"attribution.unassigned.panel-child.static.visible.{value}__",
                                      "wording-conflict"])
                    self.assertNotIn(text, state)
                    send.assert_not_called()

    def test_paired_wording_diagnostic_uses_the_row_and_fields_that_failed(self):
        private = "Synthetic private wording to withhold"
        for issue, expected in (
                ("caption-description", "attribution.caption.descendant.static.visible.a_u"),
                ("caption-text", "value.caption.descendant.static.visible.su_"),
                ("caption-order", "order.caption.descendant.static.visible.s__"),
                ("heading-text", "value.permissions-heading.anchor.heading.visible.pu_"),
                ("list-description", "attribution.permission-item.container.list.visible.__q"),
                ("host-description", "attribution.allow.container.button.visible.l_u"),
                ("foreign-hidden", "attribution.unassigned.panel-child.other.hidden.u__"),
                ("outside-inner", "attribution.unassigned.outside-panel.graphic.visible.__u"),
        ):
            with self.subTest(issue=issue):
                session, _, rows = self.anonymous_paired_stock_permission(nested=issue == "outside-inner")
                addon = next(item for item in rows if item["name"] == firefox.ADDON)
                suffix = next(item for item in rows if item["name"] == firefox.PERMISSION_CAPTION_SUFFIX)
                if issue == "caption-description":
                    addon["description"] = private
                elif issue == "caption-text":
                    suffix["text"] = private
                elif issue == "caption-order":
                    addon["path"], suffix["path"] = suffix["path"], addon["path"]
                elif issue == "heading-text":
                    next(item for item in rows if item["name"] == firefox.PERMISSION_LABELS[1])["text"] = private
                elif issue == "list-description":
                    next(item for item in rows if item["native_path"] == "/permissions-list")["description"] = (
                        firefox.PERMISSION_LABELS[2])
                elif issue == "host-description":
                    host = next(item for item in rows if item["native_path"] == "/wrapper/allow")
                    host.update(text="", description=private)
                else:
                    question = rows[2]
                    hidden = issue == "foreign-hidden"
                    extra = self.anonymous_permission_extra(
                        rows, question, (*question["path"], 7 if hidden else 1),
                        role="synthetic private role" if hidden else "image", name=private if hidden else "",
                        states=set() if hidden else None)
                    if not hidden:
                        extra["description"] = private
                self.extension_structure(rows)
                with patch.object(firefox, "PermissionOffer") as offer, patch.object(firefox, "input_command") as send:
                    state, target = session.observe_permission(rows)
                self.assertIsNone(target)
                self.assertEqual(state.split(":")[-3:-1], [expected, "wording-conflict"])
                self.assertNotIn(private, state)
                self.assertNotIn("synthetic private role", state)
                offer.assert_not_called()
                send.assert_not_called()

    def test_anonymous_paired_panel_rechecks_markers_before_click_and_before_departure(self):
        session, baseline, rows = self.anonymous_paired_stock_permission(nested=True)
        state, offer = session.observe_permission(rows)
        self.assertEqual(state, "live")
        session.permission_prior = offer
        changed = [dict(item) for item in rows]
        inner = next(item for item in changed if item["native_path"] == "/nested-question")
        inner["permission_attributes"] = "malformed"
        self.extension_structure(changed)
        session.permission_snapshot.side_effect = [rows, changed]
        with self.permission_clock(), self.failure(firefox.PERMISSION_OFFER_CHANGED), \
                patch.object(firefox, "input_command") as send:
            session.click_permission_offer(offer, 10)
        self.assertEqual([call.args[:2] for call in send.call_args_list], [("xdotool", "mousemove")])
        self.assertFalse(session.permission_click_started)
        session.permission_click_started = session.permission_click_completed = True
        self.assertEqual(session.observe_permission(changed), (firefox.PERMISSION_PROMPT_UNSETTLED, None))
        session.permission_snapshot.side_effect = None
        session.permission_snapshot.return_value = baseline
        self.assertEqual(session.observe_permission(baseline), ("absent", None))

    def materialized_permission_question(self, fixture):
        attributes = {
            "notification": "id:addon-webext-permissions-notification",
            "permissions": "id:addon-webext-perm-list-required",
            "collection": "id:addon-webext-perm-list-data-collection",
            "caption": "class:popup-notification-description",
            "list-item": "tag:li",
        }

        def build(row):
            descendants = [build(child) for child in sorted(fixture, key=lambda item: item["path"])
                           if child["path"][:-1] == row["path"]]
            native = native_node(row["role"], row["name"], row["states"], descendants)
            native.description = row["description"]
            x, y, width, height = row["rect"]
            native.queryComponent.return_value.getExtents.return_value = types.SimpleNamespace(
                x=x, y=y, width=width, height=height)
            native.queryText.return_value.characterCount = len(row["text"])
            native.queryText.return_value.getText.return_value = row["text"]
            marks = row.get("permission_marks", ())
            values = [attributes[mark] for mark in marks if mark in attributes]
            if "button-host" in marks:
                side = "primary" if "allow" in marks else "secondary"
                values += ["tag:moz-button", f"class:popup-notification-{side}-button"]
            if "inner-button" in marks:
                values += ["tag:button", "id:main-button"]
                native.get_interfaces.return_value = ["Accessible", "Component", "Action"]
                native.queryAction.return_value.nActions = 1
                native.queryAction.return_value.getName.return_value = "press"
            native.getAttributes.return_value = values
            return native

        return build(fixture[2])

    @contextmanager
    def materialized_permission_session(self, question, *, pregrant=False):
        empty = native_node("notification", "", {"VISIBLE", "SHOWING"})
        empty.get_interfaces.return_value = ["Accessible", "Component"]
        before = self.permission_desktop(empty)
        during = self.permission_desktop(empty, question)
        with self.acquired_permissions(before, before, during, held_desktop=before):
            session = self.empty_notification_session(None)
            session.x_focus = Mock(return_value=(int(MAIN, 16), int(MAIN, 16)))
            session.permission_snapshot.side_effect = lambda: firefox.firefox_tree(PID)
            session.capture_empty_notification_baseline()
            context, notice = session.preopen_notification
            session.permission_context = context
            session.empty_notification = (notice, None)
            session.permission_request_started = True
            if pregrant:
                stop = firefox.FIREFOX_STEPS.index("firefox-listing-reviewed") + 1
                session.observations[:] = firefox.FIREFOX_STEPS[:stop]
                session.permission_snapshot.side_effect = session.snapshot
                session.permission_snapshot.reset_mock()
            yield session

    def test_both_anonymous_shapes_are_proved_from_the_installed_native_reader(self):
        for nested, blocked in ((True, False), (False, False), (False, True)):
            with self.subTest(nested=nested, blocked=blocked):
                _, _, fixture = self.anonymous_paired_stock_permission(nested=nested)
                root = fixture[2]
                panel = next(item for item in fixture if item["native_path"] == "/nested-question") if nested else root
                allow = next(item for item in fixture if item["native_path"] == "/notification/6")
                self.anonymous_permission_extra(fixture, panel, (*panel["path"], 7), role="link", name="Learn more")
                self.anonymous_permission_extra(fixture, allow, (*allow["path"], 0), role="label", name="Allow",
                                                rect=allow["rect"])
                if blocked:
                    for item in fixture:
                        if firefox.has_permission_mark(item, "caption"):
                            item["name"] = firefox.PERMISSION_CAPTION
                        elif firefox.has_permission_mark(item, "list-item"):
                            item["name"] = "• " + item["name"]
                        elif firefox.has_permission_mark(item, "button-host"):
                            item.update(role="panel", name="", text="")
                    extra = self.anonymous_permission_extra(fixture, panel, (*panel["path"], 8),
                                                            role="static", name="")
                    extra["description"] = "Synthetic native description"

                question = self.materialized_permission_question(fixture)
                with self.materialized_permission_session(question) as session, \
                        patch.object(firefox, "input_command") as send:
                    state, offer = session.observe_permission()
                send.assert_not_called()
                if blocked:
                    self.assertIsNone(offer)
                    self.assertEqual(state, "firefox-permission-offer-paired-diagnostic:"
                                     "complete-unmarked:retained:inside:eligible:withheld:eligible:0111112:"
                                     "attribution.unassigned.panel-child.static.visible.__u:wording-conflict:none")
                else:
                    self.assertEqual(state, "live")
                    self.assertEqual(offer.target["permission_marks"], {"inner-button"})
                    self.assertEqual(offer.target["name"], "Allow")

    @staticmethod
    def permission_menu_node(*children, role="menu", states=()):
        menu = native_node(role, "More actions", set(states), children)
        menu.getAttributes.return_value = ["tag:menupopup", "class:popup-notification-more-actions-popup"]
        menu.get_interfaces.return_value = ["Accessible", "Component", "Action", "Text"]
        menu.queryAction.return_value.nActions = 0
        return menu

    def permission_question_with_menu(self, *menus, nested=False, before_buttons=False, outside=False, marked=False):
        if marked:
            rows = self.stock_permission_rows()
        else:
            _, _, rows = self.anonymous_paired_stock_permission(nested=nested)
        question = self.materialized_permission_question(rows)
        parent = question.getChildAtIndex(0) if nested and not outside else question
        children = [parent.getChildAtIndex(index) for index in range(parent.childCount)]
        if before_buttons:
            children[0:0] = menus
        else:
            children.extend(menus)
        parent.childCount = len(children)
        parent.getChildAtIndex.side_effect = children.__getitem__
        return question

    def test_a_directly_marked_permission_question_refuses_a_menu_without_the_panel_proof(self):
        for paired in (True, False):
            for actions in (None, 0, 1):
                with self.subTest(paired=paired, actions=actions):
                    menus = () if actions is None else (self.permission_menu_node(),)
                    if menus:
                        menus[0].queryAction.return_value.nActions = actions
                    question = self.permission_question_with_menu(*menus, marked=True)
                    with patch.object(firefox, "input_command") as send:
                        if paired:
                            with self.materialized_permission_session(question) as session:
                                state, offer = session.observe_permission()
                        else:
                            with self.acquired_permissions(self.permission_desktop(question)):
                                rows = firefox.firefox_tree(PID)
                                state, offer = firefox.permission_offer(rows, VIEW, PID, detailed=True)
                    if actions is None:
                        self.assertEqual(state, "live")
                        self.assertEqual(offer.target["permission_marks"], {"inner-button"})
                    else:
                        reason = "action" if actions else "placement"
                        self.assertEqual(state, "firefox-permission-offer-paired-menu-" + reason)
                        self.assertIsNone(offer)
                        menus[0].queryAction.return_value.doAction.assert_not_called()
                    send.assert_not_called()

    def test_a_marked_menu_free_pair_reproves_the_same_choices_before_click(self):
        question = self.permission_question_with_menu(marked=True)
        with self.permission_clock(), self.materialized_permission_session(question, pregrant=True) as session:
            offer = session.wait_permission_offer(1)
            self.assertIsNotNone(offer.pair)
            self.assertIsNone(offer.pair.panel)
            self.assertIsNone(offer.pair.menu)
            self.assertEqual(offer.target["permission_marks"], {"inner-button"})
            session.mark("firefox-native-grant-observed")
            session.permission_prior = offer
            self.assertFalse(session.can_read_delegated_permission_menu())
            x, y, width, height = offer.target["rect"]
            center = str(x + width // 2), str(y + height // 2)
            with patch.object(firefox, "input_command", side_effect=[
                    "", f"X={center[0]}\nY={center[1]}\n", ""]) as send:
                session.click_permission_offer(offer, 10)
            self.assertEqual([invocation.args for invocation in send.call_args_list],
                             [("xdotool", "mousemove", *center), ("xdotool", "getmouselocation", "--shell"),
                              ("xdotool", "click", "1")])
            self.assertTrue(session.permission_click_completed)

    def test_only_the_inner_allow_is_clicked_with_each_qualified_menu(self):
        for role, nested, action in (("menu", False, "zero"), ("popup menu", True, "delegated")):
            with self.subTest(role=role, action=action):
                menu = self.permission_menu_node(role=role)
                actions = menu.queryAction.return_value
                reads = []

                def count():
                    reads.append("count")
                    return int(action == "delegated")

                def name(index):
                    reads.append(("name", index))
                    return "clickAncestor"

                actions.getName.side_effect = name
                question = self.permission_question_with_menu(menu, nested=nested)
                with patch.object(type(actions), "nActions", new_callable=PropertyMock, create=True,
                                  side_effect=count), self.permission_clock(), \
                        self.materialized_permission_session(question, pregrant=True) as session:
                    offer = session.wait_permission_offer(1)
                    self.assertEqual(offer.target["permission_marks"], {"inner-button"})
                    self.assertIn(menu.path, {identity[1] for identity, *_ in offer.evidence})
                    self.assertEqual(offer.pair.menu.action, action)
                    session.mark("firefox-native-grant-observed")
                    session.permission_prior = offer
                    x, y, width, height = offer.target["rect"]
                    center = str(x + width // 2), str(y + height // 2)
                    with patch.object(firefox, "input_command", side_effect=[
                            "", f"X={center[0]}\nY={center[1]}\n", ""]) as send:
                        session.click_permission_offer(offer, 10)
                    self.assertEqual([call.args for call in send.call_args_list],
                                     [("xdotool", "mousemove", *center),
                                      ("xdotool", "getmouselocation", "--shell"), ("xdotool", "click", "1")])
                    self.assertTrue(session.permission_click_completed)
                self.assertEqual(menu.get_interfaces.call_count, 4)
                menu.queryText.return_value.getText.assert_called_with(0, 0)
                actions.doAction.assert_not_called()
                complete = ["count", ("name", 0)] if action == "delegated" else ["count"]
                self.assertEqual(reads, complete * 8)

    def permission_question_with_readable_inner_actions(self, *, nested=True):
        menu = self.permission_menu_node(role="popup menu")
        menu.queryAction.return_value.nActions = 1
        menu.queryAction.return_value.getName.return_value = "clickAncestor"
        question = self.permission_question_with_menu(menu, nested=nested)
        panel = question.getChildAtIndex(0) if nested else question
        hosts = [panel.getChildAtIndex(index) for index in range(panel.childCount)
                 if "tag:moz-button" in panel.getChildAtIndex(index).getAttributes()]
        deny, allow = [host.getChildAtIndex(0) for host in hosts]
        return question, deny, allow

    def test_the_same_two_inner_names_can_finish_one_passive_offer(self):
        cases = ((), ("Allow",), ("Deny", "Allow"))
        for nested, initially_empty in [(nested, names) for nested in (True, False) for names in cases]:
            with self.subTest(nested=nested, initially_empty=initially_empty):
                question, deny, allow = self.permission_question_with_readable_inner_actions(nested=nested)
                allow.get_interfaces.return_value += ["org.a11y.atspi.Text"]
                choices = {"Deny": deny, "Allow": allow}
                for label in initially_empty:
                    choices[label].name = ""
                with self.permission_clock() as elapsed, \
                        self.materialized_permission_session(question, pregrant=True) as session, \
                        patch.object(firefox, "input_command") as send:
                    observe = session.observe_permission
                    samples = []

                    def observe_then_name_one_choice():
                        result = observe()
                        samples.append(result[0])
                        if len(samples) <= len(initially_empty):
                            label = initially_empty[len(samples) - 1]
                            choices[label].name = label
                        return result

                    with patch.object(session, "observe_permission", side_effect=observe_then_name_one_choice):
                        offer = session.wait_permission_offer(1)
                    self.assertEqual(len(samples), len(initially_empty) + 2)
                    self.assertEqual(samples[-2:], ["live", "live"])
                    self.assertNotIn("live", samples[:-2])
                    self.assertEqual(offer.target["native_path"], allow.path)
                    self.assertEqual(offer.pair.panel == offer.notification, not nested)
                    self.assertEqual(elapsed, [0.12 * (len(initially_empty) + 1)])
                    self.assertFalse(session.permission_click_started)
                    send.assert_not_called()
                for choice in choices.values():
                    choice.queryAction.return_value.doAction.assert_not_called()
                deny.queryText.assert_not_called()
                allow.queryText.return_value.getText.assert_called_with(0, 0)

    def test_unreadable_inner_choice_text_is_terminal_while_a_name_is_pending(self):
        for fault in ("inventory", "query", "value", "malformed"):
            with self.subTest(fault=fault):
                question, _, allow = self.permission_question_with_readable_inner_actions(nested=False)
                allow.name = ""
                allow.get_interfaces.return_value += ["Text"]
                content = allow.queryText.return_value

                def break_text():
                    error = RuntimeError("Synthetic private native text read failure")
                    if fault == "inventory":
                        allow.get_interfaces.side_effect = error
                    elif fault == "query":
                        allow.queryText.side_effect = error
                    elif fault == "value":
                        content.getText.side_effect = error
                    else:
                        content.getText.return_value = None

                with self.permission_clock() as elapsed, \
                        self.materialized_permission_session(question, pregrant=True) as session, \
                        patch.object(firefox, "input_command") as send:
                    observe = session.observe_permission
                    samples = []

                    def observe_then_change_text():
                        result = observe()
                        samples.append(result[0])
                        if len(samples) == 1:
                            break_text()
                        else:
                            allow.name = "Allow"
                        return result

                    reason = "firefox-permission-offer-choice-witness"
                    with patch.object(session, "observe_permission", side_effect=observe_then_change_text), \
                            self.failure(reason):
                        session.wait_permission_offer(1)
                    self.assertEqual(samples, [firefox.PERMISSION_NAMES_PENDING, reason])
                    self.assertEqual(elapsed, [0.12])
                    self.assertFalse(session.permission_click_started)
                    send.assert_not_called()
                allow.queryAction.return_value.doAction.assert_not_called()

    def test_inner_choice_text_must_be_readable_and_unchanged_at_the_pointer(self):
        witness = "firefox-permission-offer-choice-witness"
        for fault, reason in (("read", witness), ("missing", firefox.PERMISSION_OFFER_CHANGED)):
            with self.subTest(fault=fault):
                question, deny, allow = self.permission_question_with_readable_inner_actions()
                deny.get_interfaces.return_value += ["Text"]
                content = deny.queryText.return_value
                with self.permission_clock(), self.materialized_permission_session(question, pregrant=True) as session:
                    offer = session.wait_permission_offer(1)
                    session.mark("firefox-native-grant-observed")
                    session.permission_prior = offer
                    x, y, width, height = offer.target["rect"]
                    center = str(x + width // 2), str(y + height // 2)

                    def point(*args, **_kwargs):
                        if args[1] == "mousemove":
                            if fault == "read":
                                content.getText.side_effect = RuntimeError("Synthetic private native text failure")
                            else:
                                deny.get_interfaces.return_value.remove("Text")
                        return f"X={center[0]}\nY={center[1]}\n"

                    with patch.object(firefox, "input_command", side_effect=point) as send, self.failure(reason):
                        session.click_permission_offer(offer, 10)
                    self.assertEqual([invocation.args for invocation in send.call_args_list],
                                     [("xdotool", "mousemove", *center)])
                    self.assertFalse(session.permission_click_started)
                    self.assertFalse(session.permission_click_completed)
                for choice in (deny, allow):
                    choice.queryAction.return_value.doAction.assert_not_called()

    def test_missing_inner_names_do_not_allow_recovery_from_a_contradictory_sample(self):
        cases = {
            "unread": "choice-witness",
            "unexpected-name": "choice-witness",
            "unrelated-action": "choice-unrelated-action",
            "second-action": "choice-unrelated-action",
            "substituted-action": "changed",
            "focus": "choice-focus",
            "complete-regression": "changed",
        }
        for change, reason in cases.items():
            with self.subTest(change=change):
                question, _, allow = self.permission_question_with_readable_inner_actions()
                if change != "complete-regression":
                    allow.name = ""
                actions = allow.queryAction.return_value
                with self.permission_clock(), \
                        self.materialized_permission_session(question, pregrant=True) as session, \
                        patch.object(firefox, "input_command") as send:
                    observe = session.observe_permission
                    samples = []

                    def observe_changed_sample():
                        if len(samples) == 1:
                            if change == "unread":
                                allow.name = None
                            elif change == "unexpected-name":
                                allow.name = "Deny"
                            elif change == "unrelated-action":
                                actions.getName.return_value = "open"
                            elif change == "substituted-action":
                                actions.getName.return_value = "click"
                            elif change == "second-action":
                                actions.nActions = 2
                            elif change == "focus":
                                session.x_focus.return_value = (int(MAIN, 16), 1)
                            else:
                                allow.name = ""
                        elif len(samples) == 2:
                            allow.name = "Allow"
                            actions.nActions = 1
                            actions.getName.return_value = "press"
                            session.x_focus.return_value = (int(MAIN, 16), int(MAIN, 16))
                        result = observe()
                        samples.append(result[0])
                        return result

                    with patch.object(session, "observe_permission", side_effect=observe_changed_sample), \
                            self.failure("firefox-permission-offer-" + reason):
                        session.wait_permission_offer(1)
                    self.assertEqual(len(samples), 2)
                    self.assertFalse(session.permission_click_started)
                    send.assert_not_called()
                actions.doAction.assert_not_called()

    def test_a_waiting_inner_name_does_not_authorize_a_changed_native_question(self):
        for change in ("missing-host", "crossed-hosts", "late-action", "changed-copy", "replaced-choice"):
            with self.subTest(change=change):
                question, deny, allow = self.permission_question_with_readable_inner_actions()
                allow.name = ""
                panel = question.getChildAtIndex(0)
                children = [panel.getChildAtIndex(index) for index in range(panel.childCount)]
                deny_host, allow_host = [child for child in children if "tag:moz-button" in child.getAttributes()]

                def change_question():
                    if change == "missing-host":
                        allow_host.getAttributes.return_value = []
                    elif change == "crossed-hosts":
                        deny_host.getChildAtIndex.side_effect = lambda _: allow
                        allow_host.getChildAtIndex.side_effect = lambda _: deny
                    elif change == "late-action":
                        children.append(native_node("button", "Other", {"VISIBLE", "SHOWING", "ENABLED"}))
                        panel.childCount = len(children)
                        panel.getChildAtIndex.side_effect = children.__getitem__
                    elif change == "changed-copy":
                        deny.description = "Other"
                    else:
                        allow.path += "_replacement"

                with self.permission_clock(), \
                        self.materialized_permission_session(question, pregrant=True) as session, \
                        patch.object(firefox, "input_command") as send:
                    observe = session.observe_permission
                    samples = []

                    def observe_then_change():
                        result = observe()
                        samples.append(result[0])
                        if len(samples) == 1:
                            change_question()
                        return result

                    with patch.object(session, "observe_permission", side_effect=observe_then_change), \
                            self.assertRaises(CheckFailure):
                        session.wait_permission_offer(1)
                    self.assertEqual(len(samples), 2)
                    self.assertFalse(session.permission_click_started)
                    send.assert_not_called()

    def test_an_unresolved_inner_name_has_a_bounded_passive_timeout(self):
        question, _, allow = self.permission_question_with_readable_inner_actions()
        allow.name = ""
        with self.permission_clock() as elapsed, self.materialized_permission_session(question, pregrant=True) as session, \
                patch.object(firefox, "input_command") as send, \
                self.failure("firefox-permission-offer-choice-name-timeout"):
            session.wait_permission_offer(0.24)
        self.assertEqual(elapsed, [0.24])
        self.assertEqual(session.permission_snapshot.call_count, 2)
        self.assertFalse(session.permission_click_started)
        send.assert_not_called()

    def test_a_paired_question_with_no_menu_keeps_its_original_offer(self):
        question = self.permission_question_with_menu()
        with self.permission_clock(), self.materialized_permission_session(question, pregrant=True) as session, \
                patch.object(firefox, "input_command") as send:
            offer = session.wait_permission_offer(1)
        self.assertIsNotNone(offer.pair.panel)
        self.assertIsNone(offer.pair.menu)
        self.assertEqual(offer.target["name"], "Allow")
        send.assert_not_called()

    def test_changed_menu_action_cannot_reuse_an_offer_before_the_next_input(self):
        for original, recheck, reason in (
                (0, "second-offer", firefox.PERMISSION_OFFER_CHANGED),
                (1, "second-offer", firefox.PERMISSION_OFFER_CHANGED),
                (0, "before-move", "firefox-permission-offer-paired-menu-changed"),
                (1, "before-move", "firefox-permission-offer-paired-menu-changed"),
                (0, "after-move", "firefox-permission-offer-paired-menu-changed"),
                (1, "after-move", "firefox-permission-offer-paired-menu-changed"),
                (1, "lost-action-read", "firefox-permission-offer-paired-menu-action"),
                (1, "lost-owner", "firefox-permission-offer-paired-menu-ownership")):
            with self.subTest(original=original, recheck=recheck):
                menu = self.permission_menu_node()
                actions = menu.queryAction.return_value
                actions.nActions = original
                actions.getName.return_value = "clickAncestor"
                question = self.permission_question_with_menu(menu)
                with self.permission_clock(), self.materialized_permission_session(question, pregrant=True) as session:
                    def change():
                        if recheck == "lost-action-read":
                            actions.getName.side_effect = RuntimeError("private native action failure")
                        elif recheck == "lost-owner":
                            menu.get_process_id.return_value = PID + 1
                        else:
                            actions.nActions = 1 - original

                    if recheck == "second-offer":
                        observed = session.observe_permission

                        def observe_then_change():
                            result = observed()
                            change()
                            return result

                        with patch.object(session, "observe_permission", side_effect=observe_then_change), \
                                patch.object(firefox, "input_command") as send, self.failure(reason):
                            session.wait_permission_offer(1)
                        send.assert_not_called()
                    else:
                        offer = session.wait_permission_offer(1)
                        session.mark("firefox-native-grant-observed")
                        session.permission_prior = offer

                        def move(*_args, **_kwargs):
                            change()
                            return ""

                        if recheck == "before-move":
                            change()
                        with patch.object(firefox, "input_command", side_effect=move) as send, self.failure(reason):
                            session.click_permission_offer(offer, 10)
                        self.assertEqual([call.args[:2] for call in send.call_args_list],
                                         [] if recheck == "before-move" else [("xdotool", "mousemove")])
                    self.assertFalse(session.permission_click_started)
                actions.doAction.assert_not_called()

    def test_interrupted_paired_menu_offer_stops_without_reading_two_valid_recoveries(self):
        for count in (0, 1):
            with self.subTest(count=count):
                menu = self.permission_menu_node()
                actions = menu.queryAction.return_value
                actions.nActions = count
                actions.getName.return_value = "clickAncestor"
                question = self.permission_question_with_menu(menu, nested=bool(count))
                children = question.getChildAtIndex.side_effect
                acquisitions = deque((True, False, True, True))

                def incomplete_child(index):
                    return None if index == 0 else children(index)

                with self.permission_clock() as elapsed, \
                        self.materialized_permission_session(question, pregrant=True) as session, \
                        patch.object(firefox, "input_command") as send:
                    acquire_desktop = firefox.pyatspi.Registry.getDesktop.side_effect

                    def acquire(index):
                        question.getChildAtIndex.side_effect = children if acquisitions.popleft() else incomplete_child
                        return acquire_desktop(index)

                    firefox.pyatspi.Registry.getDesktop.side_effect = acquire
                    # Keep the counter while letting the native reader classify an incomplete tree.
                    session.permission_snapshot.side_effect = lambda: firefox.FirefoxSession.permission_snapshot(session)
                    with self.failure(firefox.PERMISSION_EVIDENCE):
                        session.wait_permission_offer(1)
                    self.assertEqual(list(acquisitions), [True, True])
                    self.assertEqual(session.permission_snapshot.call_count, 2)
                    self.assertEqual(elapsed, [0.12])
                    self.assertIsNone(session.permission_prior)
                    self.assertFalse(session.permission_click_started)
                    send.assert_not_called()
                menu.get_interfaces.assert_called_once_with()
                actions.doAction.assert_not_called()

    def test_pregrant_zero_action_still_needs_two_complete_count_reads(self):
        menu = self.permission_menu_node()
        actions = menu.queryAction.return_value
        question = self.permission_question_with_menu(menu)
        with patch.object(type(actions), "nActions", new_callable=PropertyMock, create=True,
                          side_effect=[0, 0]) as count, self.materialized_permission_session(
                                  question, pregrant=True) as session, patch.object(firefox, "input_command") as send:
            state, offer = session.observe_permission()
            self.assertEqual(state, "live")
            self.assertEqual(offer.target["permission_marks"], {"inner-button"})
            self.assertEqual(count.call_count, 2)
            session.permission_snapshot.assert_called_once_with()
            self.assertFalse(session.permission_click_started)
            send.assert_not_called()
        actions.getName.assert_not_called()
        actions.doAction.assert_not_called()

    def test_pregrant_menu_action_failure_is_classified_on_the_first_materialized_refusal(self):
        private = "Synthetic private native data"
        for fault, counts, names in (
                ("interface-read", [], ()), ("count-read", [RuntimeError(private)], ()),
                ("count-read", [0, RuntimeError(private)], ()),
                ("count-malformed", [True, 1], ()), ("count-malformed", [-1, -1], ()),
                ("count-malformed", [private, 0], ()), ("count-changed", [1, 0], ("clickAncestor",)),
                ("count-read", [1, RuntimeError(private)], ("clickAncestor",)),
                ("other", [1, 1], (private, private)),
                ("other", [1, 1], ("ClickAncestor", "ClickAncestor")),
                ("multiple", [3, 3], ()), ("single-metadata", [1, 1], (RuntimeError(private),)),
                ("single-metadata", [1, 1], (None,)),
                ("single-metadata", [1, 1], ("",)),
                ("single-metadata", [1, 1], (private * 100,)),
                ("single-metadata", [1, 1], ("clickAncestor", private))):
            with self.subTest(fault=fault, counts=counts, names=names):
                menu = self.permission_menu_node()
                actions = menu.queryAction.return_value
                actions.getName.side_effect = names
                if fault == "interface-read":
                    menu.queryAction.side_effect = RuntimeError(private)
                question = self.permission_question_with_menu(menu, nested=True)
                expected = "firefox-permission-offer-paired-menu-action-" + fault + "-placed"
                with patch.object(type(actions), "nActions", new_callable=PropertyMock, create=True,
                                  side_effect=counts) as count, self.permission_clock() as elapsed, \
                        self.materialized_permission_session(question, pregrant=True) as session, \
                        patch.object(firefox, "PermissionOffer") as offer, patch.object(firefox, "input_command") as send:
                    with self.failure(expected):
                        session.wait_permission_offer(1)
                    session.permission_snapshot.assert_called_once_with()
                    self.assertIsNone(session.permission_return)
                    self.assertFalse(session.permission_click_started)
                    self.assertEqual(elapsed, [0.0])
                    self.assertEqual(count.call_count, len(counts))
                    self.assertEqual(actions.getName.call_args_list, [call(0)] * len(names))
                    offer.assert_not_called()
                    send.assert_not_called()
                actions.doAction.assert_not_called()

    def test_pregrant_action_diagnostic_proves_shell_placement_separately_and_never_grants(self):
        prefix = "firefox-permission-offer-paired-menu-"
        for position, expected in (
                ("marked", "action-inherited-placed"),
                ("before", "action-inherited-unproved"), ("unmarked-host", "action-inherited-unproved"),
                ("outside", "action-inherited-unproved"), ("duplicate", "duplicate"), ("foreign", "ownership"),
                ("reused-identity", "firefox-permission-offer-paired-inventory")):
            with self.subTest(position=position):
                menu = self.permission_menu_node()
                second = self.permission_menu_node()
                actions = menu.queryAction.return_value
                actions.nActions = 1
                actions.getName.return_value = "clickAncestor"
                if position == "foreign":
                    menu.get_process_id.return_value = PID + 1
                question = self.permission_question_with_menu(
                    *((menu, second) if position == "duplicate" else (menu,)),
                    nested=position == "outside", before_buttons=position == "before", outside=position == "outside",
                    marked=position == "marked")
                if position == "unmarked-host":
                    host = next(question.getChildAtIndex(index) for index in range(question.childCount)
                                if "class:popup-notification-primary-button" in
                                question.getChildAtIndex(index).getAttributes())
                    host.getAttributes.return_value = []
                if position == "reused-identity":
                    menu.path = question.path
                with self.materialized_permission_session(question, pregrant=True) as session, \
                        patch.object(firefox, "PermissionOffer") as offer, patch.object(firefox, "input_command") as send:
                    reason, target = session.observe_permission()
                    self.assertEqual(reason, expected if position == "reused-identity" else prefix + expected)
                    self.assertIsNone(target)
                offer.assert_not_called()
                send.assert_not_called()
                if position == "foreign":
                    actions.getName.assert_not_called()
                actions.doAction.assert_not_called()

    def test_native_action_name_is_unread_after_the_menu_diagnostic_phase(self):
        for observations, permission_return in ((["firefox-native-grant-observed"], None),
                                               ([], "retained")):
            with self.subTest(observations=observations, permission_return=permission_return):
                menu = self.permission_menu_node()
                actions = menu.queryAction.return_value
                actions.nActions = 1
                actions.getName.return_value = "clickAncestor"
                question = self.permission_question_with_menu(menu)
                with self.materialized_permission_session(question, pregrant=True) as session, \
                        patch.object(firefox, "input_command") as send:
                    session.observations.extend(observations)
                    session.permission_return = permission_return
                    self.assertEqual(session.observe_permission(), ("firefox-permission-offer-paired-menu-action", None))
                    send.assert_not_called()
                actions.getName.assert_not_called()
                actions.doAction.assert_not_called()

    def test_paired_native_menu_failures_refuse_without_input(self):
        private = "Synthetic native menu value"
        for issue, reason in (
                ("role", "role"), ("name", "name"), ("attributes", "attributes"),
                ("duplicate-attribute", "attributes"), ("contradictory-attribute", "attributes"),
                ("wrong-tag", "tag"), ("wrong-class", "class"), ("visible", "visible"), ("showing", "showing"),
                ("active", "state"), ("focused", "state"), ("focusable", "state"),
                ("editable", "state"), ("selected", "state"), ("changing-state", "state"),
                ("owner", "ownership"), ("child", "children"), ("description", "description"),
                ("missing-description", "description"), ("text", "text"), ("text-read", "text"),
                ("text-inconsistent", "text"), ("hyperlink", "text"), ("action", "action"), ("action-read", "action"),
                ("selection", "interface"), ("value", "interface"), ("editable-interface", "interface"),
                ("unreadable-interfaces", "interface"), ("duplicate-interfaces", "interface"),
                ("before-buttons", "placement"), ("outside-panel", "placement"), ("second-menu", "duplicate")):
            with self.subTest(issue=issue):
                states = {issue.upper()} if issue in {
                    "visible", "showing", "active", "focused", "focusable", "editable", "selected",
                } else set()
                children = (native_node("menu item", private, set()),) if issue == "child" else ()
                menu = self.permission_menu_node(*children, role="label" if issue == "role" else "menu",
                                                 states=states)
                attributes = menu.getAttributes.return_value
                interfaces = menu.get_interfaces.return_value
                if issue == "name":
                    menu.name = private
                elif issue == "attributes":
                    menu.getAttributes.side_effect = RuntimeError(private)
                elif issue == "duplicate-attribute":
                    attributes.extend(("tag:menupopup", "tag:other"))
                elif issue == "contradictory-attribute":
                    attributes.append("id:main-button")
                elif issue == "wrong-tag":
                    attributes[0] = "tag:other"
                elif issue == "wrong-class":
                    attributes[1] += " lookalike"
                elif issue == "changing-state":
                    changed = Mock()
                    changed.contains.side_effect = {"SHOWING"}.__contains__
                    menu.getState.side_effect = [menu.getState.return_value, changed]
                elif issue == "owner":
                    menu.get_process_id.return_value = PID + 1
                elif issue in ("description", "missing-description"):
                    menu.description = private if issue == "description" else None
                elif issue == "text":
                    menu.queryText.return_value.characterCount = len(private)
                elif issue == "text-read":
                    menu.queryText.side_effect = RuntimeError(private)
                elif issue == "text-inconsistent":
                    menu.queryText.return_value.getText.return_value = private
                elif issue == "hyperlink":
                    interfaces.append("Hypertext")
                    menu.queryHypertext.return_value.getNLinks.return_value = 1
                elif issue == "action":
                    menu.queryAction.return_value.nActions = 1
                    menu.queryAction.return_value.getName.return_value = "clickAncestor"
                elif issue == "action-read":
                    menu.queryAction.side_effect = RuntimeError(private)
                elif issue in ("selection", "value", "editable-interface", "duplicate-interfaces"):
                    interfaces.append({"selection": "Selection", "value": "Value",
                                       "editable-interface": "EditableText", "duplicate-interfaces": "Accessible"}[issue])
                elif issue == "unreadable-interfaces":
                    menu.get_interfaces.side_effect = RuntimeError(private)
                menus = (menu, self.permission_menu_node()) if issue == "second-menu" else (menu,)
                question = self.permission_question_with_menu(
                    *menus, nested=issue == "outside-panel", outside=issue == "outside-panel",
                    before_buttons=issue == "before-buttons")
                with self.materialized_permission_session(question) as session, \
                        patch.object(firefox, "PermissionOffer") as offer, patch.object(firefox, "input_command") as send:
                    self.assertEqual(session.observe_permission(),
                                     ("firefox-permission-offer-paired-menu-" + reason, None))
                offer.assert_not_called()
                send.assert_not_called()
                menu.queryAction.return_value.doAction.assert_not_called()

    def test_the_final_reread_refuses_a_replaced_or_changed_empty_native_menu(self):
        for change, expected in (("replacement", "changed"), ("absence", "changed"),
                                 ("moved", "placement"), ("action", "action"),
                                 ("interfaces", "changed")):
            with self.subTest(change=change):
                menu = self.permission_menu_node()
                question = self.permission_question_with_menu(menu)
                with self.materialized_permission_session(question) as session, self.permission_clock():
                    state, offer = session.observe_permission()
                    self.assertEqual(state, "live")
                    session.permission_prior = offer

                    def move(*_args, **_kwargs):
                        if change == "replacement":
                            menu.path = "/synthetic/replaced-menu"
                        elif change == "absence":
                            question.childCount -= 1
                        elif change == "moved":
                            children = [question.getChildAtIndex(index) for index in range(question.childCount - 1)]
                            question.getChildAtIndex.side_effect = [menu, *children].__getitem__
                        elif change == "action":
                            menu.queryAction.return_value.nActions = 1
                        else:
                            menu.get_interfaces.return_value.remove("Action")
                        return ""

                    with patch.object(firefox, "input_command", side_effect=move) as send, \
                            self.failure("firefox-permission-offer-paired-menu-" + expected):
                        session.click_permission_offer(offer, 10)
                    self.assertEqual([call.args[:2] for call in send.call_args_list], [("xdotool", "mousemove")])
                    self.assertFalse(session.permission_click_started)
                menu.queryAction.return_value.doAction.assert_not_called()

    def test_native_stock_reader_keeps_descendant_markers_under_anonymous_notification(self):
        states = {"VISIBLE", "SHOWING"}
        host = native_node("panel", "", states)
        host.getAttributes.return_value = ["tag:moz-button", "class:popup-notification-primary-button"]
        panel = native_node("notification", "", states, (host,))
        panel.getAttributes.return_value = []
        with self.acquired_permissions(self.permission_desktop(panel)):
            rows = {item["native_path"]: item for item in firefox.firefox_tree(PID)}
        self.assertEqual(rows[host.path]["permission_marks"], {"button-host", "allow"})
        self.assertTrue(rows[host.path]["permission_marks_complete"])

    def test_distinct_stock_question_can_coexist_with_the_proven_empty_notification(self):
        session, baseline, rows = self.paired_stock_permission()
        self.assertEqual(firefox.permission_offer(rows, VIEW, PID, detailed=True)[0],
                         "firefox-permission-offer-notifications")
        with self.failure(firefox.PERMISSION_OFFER_AMBIGUOUS):
            firefox.empty_chrome_surface(rows)
        session.permission_snapshot.return_value = rows
        state, offer = session.observe_permission()
        self.assertEqual(state, "live")
        session.permission_prior = offer
        self.assertEqual(session.observe_permission(baseline)[0], "firefox-permission-offer-paired-departure")
        session.permission_click_started = True
        session.permission_click_completed = True
        session.permission_snapshot.side_effect = [rows]
        self.assertEqual(session.observe_permission(baseline)[0], "firefox-permission-offer-paired-departure")
        session.permission_snapshot.side_effect = None
        session.permission_snapshot.return_value = baseline
        self.assertEqual(session.observe_permission(baseline), ("absent", None))

    def test_paired_departure_rejects_an_inactive_question_and_a_lingering_native_identity(self):
        session, baseline, rows = self.paired_stock_permission()
        state, session.permission_prior = session.observe_permission(rows)
        self.assertEqual(state, "live")
        session.permission_click_started = session.permission_click_completed = True
        stale = [dict(item, states=set()) if item is rows[2] or firefox.descends(item, rows[2])
                 else dict(item) for item in rows]
        self.extension_structure(stale)
        self.assertEqual(session.observe_permission(stale), (firefox.PERMISSION_PROMPT_UNSETTLED, None))

        fragment = dict(baseline[2], role="panel", native_path=rows[2]["native_path"],
                        path=(0, 0, 2), states=set())
        partial = [*(dict(item) for item in baseline), fragment]
        self.extension_structure(partial)
        self.assertEqual(session.observe_permission(partial),
                         ("firefox-permission-offer-paired-departure", None))

        refused = [*(dict(item) for item in baseline), *self.empty_notification()[3:4]]
        popup = refused[-1]
        refused.append(dict(row(firefox.LOCAL_OFF_AFTER_REQUEST, "paragraph"), path=(*popup["path"], 0),
                            ancestors=(*popup["ancestors"], ("document web", firefox.POPUP))))
        self.extension_structure(refused)
        session.permission_snapshot.return_value = refused
        with self.failure("firefox-permission-off"):
            session.fresh_read_rows(refused)
        self.assertIsNone(session.permission_return)

    def test_paired_offer_refuses_a_replaced_or_changed_empty_object(self):
        for changed in (
                {"native_path": "/replacement"}, {"owner": PID + 1}, {"empty_native": False},
                {"empty_action": "click"}, {"states": {"VISIBLE", "SHOWING", "ACTIVE"}},
                {"permission_marks": frozenset({"caption"})}, {"permission_marks_complete": False},
                {"empty_layout": "unproved"},
        ):
            with self.subTest(field=tuple(changed)):
                session, _, rows = self.paired_stock_permission()
                rows[-1].update(changed)
                self.extension_structure(rows)
                self.assertEqual(session.observe_permission(rows),
                                 ("firefox-permission-offer-paired-baseline", None))

    def test_paired_offer_refuses_extra_or_nested_roots_and_unaccounted_inventory(self):
        for shape, detail in (("third", "count"), ("nested", "baseline"), ("inventory", "inventory"),
                              ("unmarked", "question"), ("hidden-child", "baseline"),
                              ("changed-topology", "topology")):
            with self.subTest(shape=shape):
                session, _, rows = self.paired_stock_permission()
                question, empty = rows[2], rows[-1]
                extra = dict(empty, path=(0, 0, 3), native_path="/unexpected")
                if shape == "third":
                    rows.append(extra)
                elif shape in ("nested", "hidden-child"):
                    child_ancestors = (*empty["ancestors"], ("notification", ""))
                    if shape == "nested":
                        path = question["path"]
                        empty["path"] = path
                        for item in rows:
                            if item is question or item is not empty and item["path"][:len(path)] == path:
                                item["path"] = (*empty["path"], 0, *item["path"][len(path):])
                                item["ancestors"] = (*child_ancestors, *item["ancestors"][len(child_ancestors)-1:])
                    else:
                        rows.append(dict(extra, role="static", path=(*empty["path"], 0),
                                         ancestors=child_ancestors, states=set()))
                elif shape == "unmarked":
                    question.pop("permission_marks")
                elif shape == "changed-topology":
                    rows.append(dict(extra, role="panel"))
                self.extension_structure(rows)
                if shape == "inventory":
                    rows[1].pop("native_tree")
                self.assertEqual(session.observe_permission(rows),
                                 ("firefox-permission-offer-paired-" + detail, None))

    def test_paired_offer_reproof_after_pointer_movement_precedes_any_click(self):
        session, _, rows = self.paired_stock_permission()
        state, offer = session.observe_permission(rows)
        self.assertEqual(state, "live")
        session.permission_prior = offer
        changed = [dict(item) for item in rows]
        changed[-1]["native_path"] = "/replacement"
        self.extension_structure(changed)
        session.permission_snapshot.side_effect = [rows, changed]
        with self.permission_clock(), self.failure("firefox-permission-offer-paired-baseline"), \
                patch.object(firefox, "input_command") as send:
            session.click_permission_offer(offer, 10)
        self.assertEqual(send.call_count, 1)
        self.assertEqual(send.call_args.args[:2], ("xdotool", "mousemove"))
        self.assertFalse(session.permission_click_started)

    def test_paired_question_diagnoses_compound_refusal_without_constructing_an_offer(self):
        session, _, rows = self.paired_stock_permission()
        rows[2].update(permission_attributes="complete-unmarked", permission_marks_complete=True)
        rows[2].pop("permission_marks")
        rows[-1]["path"] = (0, 0, 3)
        rows.append(dict(rows[-1], role="panel", native_path="/unexpected", path=(0, 0, 2),
                         permission_marks=frozenset({"caption"})))
        self.extension_structure(rows)
        expected = ("firefox-permission-offer-paired-diagnostic:"
                    "complete-unmarked:changed:outside:eligible:withheld:withheld")
        with patch.object(firefox, "PermissionOffer") as offer, patch.object(firefox, "input_command") as send:
            self.assertEqual(session.observe_permission(rows), (expected, None))
        offer.assert_not_called()
        send.assert_not_called()

    def test_paired_question_diagnostic_checks_both_presentations_on_one_complete_tree(self):
        session, _, rows = self.paired_stock_permission()
        question = rows[2]
        question.update(permission_attributes="duplicate", permission_marks_complete=False)
        expected = ("firefox-permission-offer-paired-diagnostic:"
                    "duplicate:retained:inside:eligible:eligible:root")
        with patch.object(firefox, "PermissionOffer") as offer:
            self.assertEqual(session.observe_permission(rows), (expected, None))
        offer.assert_not_called()

    def test_paired_diagnostic_reports_competing_input_and_falls_back_if_it_cannot_explain(self):
        session, _, rows = self.paired_stock_permission()
        question = rows[2]
        question.update(permission_attributes="malformed", permission_marks_complete=False)
        extra = dict(row("Allow", "button", ancestors=(*question["ancestors"], ("notification", question["name"]))),
                     path=(*question["path"], 7), native_path="/foreign-control", owner=PID)
        rows.append(extra)
        self.extension_structure(rows)
        expected = ("firefox-permission-offer-paired-diagnostic:"
                    "malformed:retained:inside:eligible:duplicates:root")
        with patch.object(firefox, "PermissionOffer") as offer:
            self.assertEqual(session.observe_permission(rows), (expected, None))
        offer.assert_not_called()
        with patch.object(firefox, "permission_presentation", side_effect=RuntimeError("private")):
            self.assertEqual(session.observe_permission(rows), ("firefox-permission-offer-paired-question", None))

    def test_paired_diagnostic_refuses_missing_inventory_and_distinguishes_inactive_and_wrong_owner(self):
        for changed, expected in (
                ({"states": set()}, "ineligible:withheld:inactive"),
                ({"owner": PID + 1}, "eligible:withheld:ownership"),
        ):
            with self.subTest(field=tuple(changed)):
                session, baseline, _ = self.paired_stock_permission()
                rows = [dict(item) for item in baseline]
                question = dict(rows[2], path=(0, 0, 2), native_path="/new-question",
                                permission_attributes="complete-unmarked")
                question.update(changed)
                rows.append(question)
                self.extension_structure(rows)
                prefix = "firefox-permission-offer-paired-diagnostic:complete-unmarked:retained:inside:"
                self.assertEqual(session.observe_permission(rows), (prefix + expected, None))
                rows[1].pop("native_tree")
                self.assertEqual(session.observe_permission(rows),
                                 ("firefox-permission-offer-paired-inventory", None))

    def test_paired_diagnostic_attribute_read_retains_only_the_closed_classification(self):
        notification = native_node("notification", "", {"SHOWING", "VISIBLE"})
        for attributes, expected in (
                (["id:addon-webext-permissions-notification"], "complete-marked"),
                (["value:private value"], "complete-unmarked"),
                (["malformed"], "malformed"),
                (["id:first", "id:second"], "duplicate"),
                (RuntimeError("private value"), "unreadable"),
        ):
            with self.subTest(expected=expected):
                if isinstance(attributes, Exception):
                    notification.getAttributes.side_effect = attributes
                else:
                    notification.getAttributes.return_value = attributes
                    notification.getAttributes.side_effect = None
                evidence = {}
                notification.getAttributes.reset_mock()
                firefox.native_permission_marks(notification, evidence=evidence)
                self.assertEqual(evidence["permission_attributes"], expected)
                notification.getAttributes.assert_called_once_with()
                self.assertNotIn("private value", repr(evidence))

    def test_native_permission_attributes_keep_only_the_exact_stock_markers(self):
        visible = {"VISIBLE", "SHOWING", "ENABLED", "SENSITIVE"}
        allow = native_node("button", "Allow", visible)
        allow.getAttributes.return_value = {"id": "main-button", "tag": "button", "value": "private text"}
        wrapper = native_node("panel", "", visible, (allow,))
        wrapper.getAttributes.return_value = ["tag:moz-button", "class:popup-notification-primary-button",
                                                "private:private text"]
        notification = native_node("notification", "", visible, (wrapper,))
        notification.getAttributes.return_value = ["id:addon-webext-permissions-notification",
                                                     "private:private text"]
        with self.acquired_permissions(self.permission_desktop(notification)):
            rows = {item["native_path"]: item for item in firefox.firefox_tree(PID)}
        self.assertEqual(rows[notification.path]["permission_marks"], {"notification"})
        self.assertEqual(rows[wrapper.path]["permission_marks"], {"button-host", "allow"})
        self.assertEqual(rows[allow.path]["permission_marks"], {"inner-button"})
        self.assertNotIn("private text", repr(rows))

    def test_recognizes_the_stock_caption_lists_and_inner_permission_buttons(self):
        for host in ("empty-panel", "same-label"):
            with self.subTest(host=host):
                rows = self.stock_permission_rows()
                if host == "empty-panel":
                    wrapper = self.native_menu_row(rows, "/wrapper/allow")
                    wrapper.update(name="", text="", role="panel")
                    rows[9]["ancestors"] = (*wrapper["ancestors"], ("panel", ""))
                    self.extension_structure(rows)
                state, offer = firefox.permission_offer(rows, VIEW, PID, detailed=True)
                self.assertEqual(state, "live")
                self.assertEqual(offer.target["native_path"], rows[9]["native_path"])
                self.assertEqual(firefox.permission_offer(rows, VIEW, PID, offer), (state, offer))
                session = firefox.FirefoxSession(Path("firefox"), Path("listing.xpi"))
                session.observe_permission = Mock(side_effect=[(state, offer), (state, offer)])
                with self.permission_clock(), patch.object(firefox, "input_command") as send:
                    self.assertEqual(session.wait_permission_offer(1), offer)
                send.assert_not_called()

    def test_stock_prompt_never_joins_another_permission_or_detached_button(self):
        for change, detail in (("named-root", "root"), ("split-caption", "wording-conflict"),
                               ("foreign-list", "permissions"), ("extra-permission", "permissions"),
                               ("extra-permission-text", "permissions"),
                               ("host-caption", "wording-conflict"), ("host-marks", "duplicates"),
                               ("independent-allow", "duplicates"), ("overlap", "overlap"),
                               ("second-root", "notifications"), ("outside", "fragments")):
            with self.subTest(change=change):
                rows = self.stock_permission_rows()
                if change == "named-root":
                    rows[2]["permission_marks"] = frozenset()
                elif change == "split-caption":
                    rows[11]["text"] = "requests another setting"
                elif change == "foreign-list":
                    rows[6]["permission_marks"] = frozenset()
                    next(item for item in rows if item["native_path"] == "/permissions-list")["permission_marks"] = frozenset({"collection"})
                elif change == "extra-permission":
                    extra = dict(rows[6], name="Another permission", text="Another permission",
                                 path=(*rows[6]["path"][:-1], 1), native_path="/unexpected")
                    rows.append(extra)
                elif change == "extra-permission-text":
                    item = rows[6]
                    rows.append(dict(row("Another permission", "static",
                                         ancestors=(*item["ancestors"], ("list item", item["name"]))),
                                     path=(*item["path"], 0), owner=PID, native_path="/unexpected-text"))
                elif change == "host-caption":
                    wrapper = self.native_menu_row(rows, "/wrapper/allow")
                    wrapper.update(name="Cancel", text="Cancel")
                    rows[9]["ancestors"] = (*wrapper["ancestors"], ("button", "Cancel"))
                elif change == "host-marks":
                    wrapper = self.native_menu_row(rows, "/wrapper/allow")
                    wrapper["permission_marks"] = frozenset({"button-host", "allow", "deny"})
                elif change == "independent-allow":
                    rows.append(dict(rows[9], path=(0, 0, 1, 7), native_path="/other-allow",
                                     ancestors=rows[3]["ancestors"]))
                elif change == "overlap":
                    rows[9]["rect"] = rows[8]["rect"]
                    next(item for item in rows if item["native_path"] == "/wrapper/allow")["rect"] = rows[8]["rect"]
                elif change == "second-root":
                    rows.append(dict(rows[2], name="", path=(0, 0, 2), native_path="/other-notification"))
                elif change == "outside":
                    rows.append(dict(rows[6], path=(0, 0, 8), native_path="/outside",
                                     ancestors=rows[2]["ancestors"]))
                self.extension_structure(rows)
                reason = "firefox-permission-offer-" + detail
                self.assertEqual(firefox.permission_offer(rows, VIEW, PID, detailed=True), (reason, None))
                session = firefox.FirefoxSession(Path("firefox"), Path("listing.xpi"))
                session.observe_permission = Mock(return_value=(reason, None))
                with self.permission_clock(), self.failure(reason), patch.object(firefox, "input_command") as send:
                    session.wait_permission_offer(1)
                self.assertEqual(session.observe_permission.call_count, 1)
                send.assert_not_called()

    def wrap_stock_permission_item(self, rows, item, *, address="/list-wrapper"):
        wrapper = dict(row("", "panel", ancestors=item["ancestors"], rect=item["rect"]),
                       path=item["path"], owner=PID, native_path=address)
        item["path"] = (*wrapper["path"], 0)
        item["ancestors"] = (*wrapper["ancestors"], ("panel", ""))
        rows.append(wrapper)
        return wrapper

    def test_lists_refuse_extra_sibling_text_and_unexpected_wrappers_without_input(self):
        for index in (6, 7):
            for change in ("sibling-text", "sibling-same-text", "wrapper-text", "wrapper-focus", "mixed-lists"):
                with self.subTest(index=index, change=change):
                    rows = self.stock_permission_rows()
                    item = rows[index]
                    if change.startswith("sibling"):
                        text = "Another permission" if change == "sibling-text" else item["text"]
                        rows.append(dict(row("", "static", text=text, ancestors=item["ancestors"]),
                                         path=(*item["path"][:-1], 1), owner=PID, native_path="/list-sibling"))
                    elif change == "mixed-lists":
                        parent = next(node for node in rows if node["path"] == item["path"][:-1])
                        parent["permission_marks"] = frozenset({"permissions", "collection"})
                    else:
                        wrapper = self.wrap_stock_permission_item(rows, item)
                        if change == "wrapper-text":
                            wrapper["text"] = "Another permission"
                        else:
                            wrapper["states"].add("FOCUSABLE")
                    self.extension_structure(rows)
                    reason = "firefox-permission-offer-permissions"
                    self.assertEqual(firefox.permission_offer(rows, VIEW, PID, detailed=True), (reason, None))
                    session = firefox.FirefoxSession(Path("firefox"), Path("listing.xpi"))
                    session.observe_permission = Mock(return_value=(reason, None))
                    with self.permission_clock(), self.failure(reason), patch.object(firefox, "input_command") as send:
                        session.wait_permission_offer(1)
                    self.assertEqual(session.observe_permission.call_count, 1)
                    send.assert_not_called()

    def test_other_interactive_rows_cannot_contest_allow_or_its_host(self):
        for role, name, nested, overlap, expected in (
                ("toggle button", "Allow", False, True, "duplicates"),
                ("toggle button", "Allow", False, False, "duplicates"),
                ("toggle button", "", True, False, "duplicates"),
                ("link", "Learn more", False, True, "overlap"),
                ("link", "Learn more", False, False, None),
        ):
            with self.subTest(role=role, name=name, nested=nested, overlap=overlap):
                rows = self.stock_permission_rows()
                target = rows[9]
                host = self.native_menu_row(rows, "/wrapper/allow")
                path, parents = ((*(host["path"]), 1), (*host["ancestors"], ("button", host["name"]))) if nested else (
                    (0, 0, 1, 7), rows[3]["ancestors"])
                extra = dict(row(name, role, ancestors=parents,
                                 rect=target["rect"] if overlap else (20, 330, 100, 25)),
                             path=path, owner=PID, native_path="/other-pointer-action")
                extra["states"].add("FOCUSABLE")
                rows.append(extra)
                self.extension_structure(rows)
                state, offer = firefox.permission_offer(rows, VIEW, PID, detailed=True)
                if expected is None:
                    self.assertEqual(state, "live")
                    self.assertEqual(offer.target["native_path"], target["native_path"])
                    continue
                reason = "firefox-permission-offer-" + expected
                self.assertEqual((state, offer), (reason, None))
                session = firefox.FirefoxSession(Path("firefox"), Path("listing.xpi"))
                session.observe_permission = Mock(return_value=(state, offer))
                with self.permission_clock(), self.failure(reason), patch.object(firefox, "input_command") as send:
                    session.wait_permission_offer(1)
                send.assert_not_called()

    def test_noninteractive_list_wrapper_is_retained_across_permission_observations(self):
        before, changed = (self.stock_permission_rows() for _ in range(2))
        self.wrap_stock_permission_item(before, before[6])
        self.wrap_stock_permission_item(changed, changed[6], address="/new-wrapper")
        self.extension_structure(before)
        self.extension_structure(changed)
        first = firefox.permission_offer(before, VIEW, PID, detailed=True)
        second = firefox.permission_offer(changed, VIEW, PID, detailed=True)
        self.assertEqual((first[0], second[0]), ("live", "live"))
        session = firefox.FirefoxSession(Path("firefox"), Path("listing.xpi"))
        session.observe_permission = Mock(side_effect=(first, second))
        with self.permission_clock(), self.failure(firefox.PERMISSION_OFFER_CHANGED), \
                patch.object(firefox, "input_command") as send:
            session.wait_permission_offer(1)
        send.assert_not_called()

    def test_unmarked_offer_refuses_a_competing_control_without_pointer_input(self):
        for role, name, overlap, expected in (
                ("toggle button", "Allow", True, "duplicates"),
                ("toggle button", "Allow", False, "duplicates"),
                ("link", "Learn more", True, "overlap"),
        ):
            with self.subTest(role=role, name=name, overlap=overlap):
                rows = native_permission()
                target = rows[-1]
                extra = dict(row(name, role, ancestors=target["ancestors"],
                                 rect=target["rect"] if overlap else (20, 330, 100, 25)),
                             path=(0, 0, 1, 7), native_path="/unmarked-competitor", owner=PID)
                extra["states"].add("FOCUSABLE")
                rows.append(extra)
                self.extension_structure(rows)
                reason = "firefox-permission-offer-" + expected
                self.assertEqual(firefox.permission_offer(rows, VIEW, PID, detailed=True), (reason, None))
                session = firefox.FirefoxSession(Path("firefox"), Path("listing.xpi"))
                session.observe_permission = Mock(side_effect=lambda: firefox.permission_offer(
                    rows, VIEW, PID, detailed=True))
                with self.permission_clock(), self.failure(reason), patch.object(firefox, "input_command") as send:
                    session.wait_permission_offer(1)
                self.assertEqual(session.observe_permission.call_count, 1)
                send.assert_not_called()

    def test_unmarked_offer_retains_neutral_native_inventory_across_observations(self):
        samples = []
        for address in ("/unmarked-panel", "/replacement-panel"):
            rows = native_permission()
            parents = rows[-1]["ancestors"]
            link = dict(row("Learn more", "link", ancestors=parents, rect=(20, 330, 100, 25)),
                        path=(0, 0, 1, 7), native_path="/non-overlapping-link", owner=PID)
            panel = dict(row("", "panel", ancestors=parents),
                         path=(0, 0, 1, 8), native_path=address, owner=PID)
            rows.extend((link, panel))
            self.extension_structure(rows)
            samples.append(firefox.permission_offer(rows, VIEW, PID, detailed=True))
        self.assertEqual([status for status, _ in samples], ["live", "live"])
        session = firefox.FirefoxSession(Path("firefox"), Path("listing.xpi"))
        session.observe_permission = Mock(side_effect=samples)
        with self.permission_clock(), self.failure(firefox.PERMISSION_OFFER_CHANGED), \
                patch.object(firefox, "input_command") as send:
            session.wait_permission_offer(1)
        self.assertEqual(session.observe_permission.call_count, 2)
        send.assert_not_called()

    def test_permission_offer_is_one_native_root_and_current_owned_presentation(self):
        for role in ("label", "heading", "list item"):
            with self.subTest(role=role):
                choices = native_permission()
                choices[3]["role"] = role
                self.assertEqual(firefox.permission_offer(choices, VIEW, PID)[0], "live")
        for mutation in (
                lambda rows: rows[-1].update(owner=PID + 1),
                lambda rows: rows[-1].update(native_path=rows[-2]["native_path"]),
                lambda rows: rows[-1].update(ancestors=POPUP),
                lambda rows: rows[-1].update(path=(0, 0, 2, 0)),
                lambda rows: rows.append(dict(rows[2], path=(0, 0, 2), native_path="/other")),
                lambda rows: rows.append(dict(rows[-1], path=(0, 0, 1, 8), native_path="/other/allow"))):
            with self.subTest(mutation=mutation):
                choices = native_permission()
                mutation(choices)
                self.assertNotEqual(firefox.permission_offer(choices, VIEW, PID)[0], "live")

    def test_overlapping_native_permission_choices_are_not_a_unique_pointer_target(self):
        for offset in (0, 20, 179):
            with self.subTest(offset=offset):
                choices = native_permission()
                x, y, width, height = choices[-2]["rect"]
                choices[-1]["rect"] = (x + offset, y, width, height)
                state, offer = firefox.permission_offer(choices, VIEW, PID)
                self.assertEqual(state, "firefox-permission-offer-ambiguous")
                self.assertIsNone(offer)

    def test_permission_return_distinguishes_live_unsettled_and_inactive_remnant(self):
        choices = native_permission()
        _, prior = firefox.permission_offer(choices, VIEW, PID)
        self.assertEqual(firefox.permission_offer(choices, VIEW, PID, prior)[0], "live")
        partial = choices[:4]
        self.assertEqual(firefox.permission_offer(partial, VIEW, PID, prior)[0], "firefox-permission-prompt-unsettled")
        inactive = [dict(item, states=item["states"] - {"SHOWING", "ACTIVE", "FOCUSED"})
                    if index >= 2 else item for index, item in enumerate(choices)]
        self.assertEqual(firefox.permission_offer(inactive, VIEW, PID, prior)[0], "firefox-permission-prompt-stale")
        self.assertNotEqual(firefox.permission_offer(inactive, VIEW, PID)[0], "firefox-permission-prompt-stale")
        self.assertEqual(firefox.permission_offer(choices[:2], VIEW, PID, prior)[0], "absent")
        inactive[-1]["states"].add("SHOWING")
        self.assertEqual(firefox.permission_offer(inactive, VIEW, PID, prior)[0], "firefox-permission-prompt-unsettled")

    def test_dismissal_cannot_prove_absence_while_retained_native_root_or_child_is_active(self):
        choices = native_permission()
        _, prior = firefox.permission_offer(choices, VIEW, PID)
        inactive = dict(choices[2], states=choices[2]["states"] - {"SHOWING", "ACTIVE", "FOCUSED"})
        self.assertEqual(firefox.permission_offer([*choices[:2], inactive], VIEW, PID, prior)[0],
                         "firefox-permission-prompt-stale")
        for flag in ("ACTIVE", "FOCUSED"):
            with self.subTest(root_state=flag):
                active = dict(inactive, states=inactive["states"] | {flag})
                self.assertEqual(firefox.permission_offer([*choices[:2], active], VIEW, PID, prior)[0],
                                 "firefox-permission-prompt-unsettled")
        for flag in ("SHOWING", "ACTIVE", "FOCUSED"):
            with self.subTest(child_state=flag):
                unnamed = dict(choices[3], role="panel", name="", states={flag}, native_path="/native/unnamed")
                observation = [*choices[:2], inactive, unnamed]
                self.assertEqual(firefox.permission_offer(observation, VIEW, PID, prior)[0],
                                 "firefox-permission-prompt-unsettled")
                self.assertEqual(firefox.permission_offer(observation, VIEW, PID)[0],
                                 "firefox-permission-offer-wording-missing")

    def pre_request_view(self, focus):
        rows = self.extension_menu_surface("popup")
        root, _ = firefox.popup(rows)
        controls = [row("Read this listing", "button"), row(firefox.LOCAL_OFF), row("Pair with the desktop", "push button")]
        for index, control in enumerate(controls, start=30):
            rows.append(dict(control, ancestors=(*root["ancestors"], (root["role"], root["name"])),
                             path=(*root["path"], index)))
        for item in rows:
            if item["role"] in firefox.BUTTONS:
                item["states"].add("FOCUSABLE")
            if item["name"] == "Allow local delivery":
                item.update(owner=PID, native_path="/original-allow-control")
            if item["name"] == focus:
                item["states"].add("FOCUSED")
        return rows

    def pre_request_session(self, original, samples):
        baseline_rows = self.extension_menu_surface("before")
        session = self.empty_notification_session(original)
        before = session.preopen_native_surface(baseline_rows, "first")
        session.preopen_notification = before
        session.preopen_tree = firefox.native_menu_tree(baseline_rows, before[0], PID, "firefox-permission-evidence")
        surface = session.preopen_native_surface(original, "popup", popup_present=True)
        session.preopen_popup = (
            surface, firefox.native_menu_tree(original, surface[0], PID, "firefox-permission-evidence"),
            firefox.native_identity(firefox.popup(original)[0]),
        )
        session.observations.extend(firefox.FIREFOX_STEPS[:5])
        session.x_focus = Mock(return_value=(int(MAIN, 16), int(MAIN, 16)))
        session.permission_snapshot = Mock(side_effect=samples)
        session.wait_permission_offer = Mock(return_value=object())
        session.click_permission_offer = Mock()
        session.key = Mock()
        return session

    def test_pre_request_refuses_a_stable_wrong_first_listing_before_any_input(self):
        for expected in (firefox.EMPLOYER, firefox.SOURCE, firefox.URL, firefox.EXCERPT):
            for fault in ("different", "missing", "role"):
                with self.subTest(field=expected, fault=fault):
                    original = self.pre_request_view("Allow local delivery")
                    field = next(item for item in original if firefox.value(item) == expected)
                    if fault == "different":
                        field["name"] = field["text"] = "Another listing"
                    elif fault == "role":
                        field["role"] = "label"
                    else:
                        original.remove(field)
                    session = self.pre_request_session(original, [original] * 4)
                    with self.permission_clock(), self.failure("firefox-permission-pre-request-popup"):
                        session.grant_native_offer(original, STAMP)
                    session.key.assert_not_called()
                    session.click_permission_offer.assert_not_called()
                    self.assertFalse(session.permission_request_started)

    def test_pre_request_keeps_the_reviewed_offscreen_fields_after_scrolling_back(self):
        original = self.pre_request_view("Allow local delivery")
        for item in original:
            if firefox.value(item) in {firefox.URL, firefox.EXCERPT}:
                item["rect"] = (20, 4200, 40, 20)
        session = self.pre_request_session(original, [original] * 3)
        with self.permission_clock():
            session.grant_native_offer(original, STAMP)
        self.assertEqual([item.args[0] for item in session.key.call_args_list], ["Return"])

    def test_pre_request_waits_after_one_tab_until_two_fresh_views_agree_then_reproves_return(self):
        old = self.pre_request_view("Read this listing")
        desired = self.pre_request_view("Allow local delivery")
        session = self.pre_request_session(old, [old, old, desired, desired, desired])
        with self.permission_clock():
            session.grant_native_offer(old, STAMP)
        self.assertEqual([entry.args[0] for entry in session.key.call_args_list], ["Tab", "Return"])
        self.assertEqual(session.permission_snapshot.call_count, 5)
        session.wait_permission_offer.assert_called_once()
        session.click_permission_offer.assert_called_once()

    def test_pre_request_resumes_from_the_latest_stable_focus_and_rejects_unsolicited_focus_change(self):
        original = self.pre_request_view("Read this listing")
        intermediate = self.pre_request_view("Pair with the desktop")
        desired = self.pre_request_view("Allow local delivery")
        session = self.pre_request_session(original, [original, intermediate, intermediate, desired, desired, desired])
        with self.permission_clock():
            session.grant_native_offer(original, STAMP)
        self.assertEqual([entry.args[0] for entry in session.key.call_args_list], ["Tab", "Tab", "Return"])
        session = self.pre_request_session(original, [desired, desired])
        with self.permission_clock(), self.failure("firefox-permission-pre-request-focus"):
            session.grant_native_offer(original, STAMP)
        session.key.assert_not_called()

    def test_pre_request_focus_timeout_never_repeats_a_tab_or_requests_permission(self):
        original = self.pre_request_view("Read this listing")
        desired = self.pre_request_view("Allow local delivery")
        session = self.pre_request_session(original, chain([original], (row for pair in repeat((original, desired))
                                                                       for row in pair)))
        with self.permission_clock(), self.failure("firefox-permission-pre-request-focus-timeout"):
            session.grant_native_offer(original, STAMP)
        self.assertEqual([entry.args[0] for entry in session.key.call_args_list], ["Tab"])
        self.assertFalse(session.permission_request_started)
        session.click_permission_offer.assert_not_called()

    def test_pre_request_refuses_changed_preview_or_control_even_if_later_sample_would_recover(self):
        for fault in ("stamp", "geometry", "identity", "foreign focus", "answer"):
            with self.subTest(fault=fault):
                original = self.pre_request_view("Read this listing")
                changed = self.pre_request_view("Allow local delivery")
                if fault == "stamp":
                    next(r for r in changed if r["name"] == STAMP + " (UTC)")["name"] = "2026-04-20T08:31:46.123Z (UTC)"
                elif fault == "geometry":
                    next(r for r in changed if r["name"] == "Allow local delivery")["rect"] = (11, 11, 100, 25)
                elif fault == "identity":
                    next(r for r in changed if r["name"] == "Allow local delivery")["native_path"] = "/replacement"
                elif fault == "foreign focus":
                    next(r for r in changed if r["name"] == "Extensions")["states"].add("FOCUSED")
                else:
                    next(r for r in changed if r["name"] == firefox.LOCAL_OFF)["name"] = firefox.LOCAL_OFF_AFTER_REQUEST
                session = self.pre_request_session(original, [original, changed, original])
                reason = "focus" if fault in ("geometry", "identity", "foreign focus") else "popup"
                with self.permission_clock(), self.failure("firefox-permission-pre-request-" + reason):
                    session.grant_native_offer(original, STAMP)
                self.assertEqual([entry.args[0] for entry in session.key.call_args_list], ["Tab"])
                self.assertFalse(session.permission_request_started)
                session.click_permission_offer.assert_not_called()
        original = self.pre_request_view("Allow local delivery")
        session = self.pre_request_session(original, [original])
        with self.permission_clock(), self.failure("firefox-permission-pre-request-popup"):
            session.grant_native_offer(original, "2026-04-20T08:31:46.123Z")
        session.key.assert_not_called()

    def test_native_offer_change_is_terminal_after_the_single_proved_request(self):
        original = self.pre_request_view("Allow local delivery")
        session = self.pre_request_session(original, repeat(original))
        session.wait_permission_offer.side_effect = CheckFailure(firefox.PERMISSION_OFFER_CHANGED)
        with self.permission_clock(), self.failure("firefox-permission-request-offer-changed"):
            session.grant_native_offer(original, STAMP)
        self.assertEqual([entry.args[0] for entry in session.key.call_args_list], ["Return"])
        session.click_permission_offer.assert_not_called()

    def native_offer_samples(self):
        pair = firefox.PermissionPair("empty", "tree", "panel", "menu")
        pending = firefox.PendingPermissionNames(
            "context", "notification", (("allow", "button", ""),), pair, (("allow", "", "allow"),),
        )
        complete = firefox.PermissionOffer(
            "context", "notification", (("allow", "button", "Allow"),), "target", pair,
            (("allow", "Allow", "allow"),),
        )
        return (firefox.PERMISSION_NAMES_PENDING, pending), ("live", complete)

    def interruptible_permission_session(self, original, samples):
        session = self.pre_request_session(original, repeat(original))
        del session.wait_permission_offer
        session.preopen_focus = Mock()
        observe_original = session.observe_permission
        question = Mock(side_effect=samples)

        def observe_permission(raw=None):
            return question() if raw is None else observe_original(raw)

        session.observe_permission = observe_permission
        return session, question

    def test_interrupted_question_reports_only_the_failed_post_return_comparison(self):
        original = self.pre_request_view("Allow local delivery")
        pending, complete = self.native_offer_samples()
        changed_pending = (pending[0], pending[1]._replace(context="other-context"))
        changed_completion = (complete[0], complete[1]._replace(notification="other-notification"))
        absent = ("absent", None)
        for observations, detail in (
            ([complete, pending], "pending-after-complete"),
            ([pending, changed_pending], "pending-conflict"),
            ([pending, changed_completion], "first-completion-conflict"),
            ([complete, changed_completion], "complete-mismatch-unclassified"),
            ([pending, absent], "offer-disappeared"),
            ([complete, absent], "offer-disappeared"),
            ([(firefox.PERMISSION_OFFER_CHANGED, None)], "offer-classified-changed"),
            ([pending, (firefox.PERMISSION_OFFER_AMBIGUOUS, None)], None),
        ):
            with self.subTest(detail=detail, observations=len(observations)):
                session, question = self.interruptible_permission_session(original, [*observations, complete, complete])
                reason = "firefox-permission-request-" + detail if detail else firefox.PERMISSION_OFFER_AMBIGUOUS
                with self.permission_clock(), self.failure(reason):
                    session.grant_native_offer(original, STAMP)
                session.key.assert_called_once_with("Return", "firefox-permission-prompt")
                self.assertEqual(question.call_count, len(observations))
                self.assertEqual(session.observations, list(firefox.FIREFOX_STEPS[:5]))
                session.click_permission_offer.assert_not_called()

    def complete_offer_for_comparison(self, *, target_overrides=None, paired=False):
        pid = 50
        app = ((0,), "/app", pid)
        frame = ((0, 0), "/frame", pid)
        notice = ((0, 0, 1), "/notice", pid)
        target = {
            "path": (0, 0, 1, 0), "native_path": "/allow", "owner": pid,
            "role": "push button", "name": "Allow", "text": "", "description": "",
            "ancestors": (("application", "Firefox"), ("frame", "Mozilla Firefox"), ("notification", "")),
            "states": {"VISIBLE", "SHOWING", "FOCUSABLE", "ENABLED", "SENSITIVE"},
            "rect": (24, 24, 80, 44), "permission_marks": frozenset({"inner-button"}),
            "permission_attributes": "complete-marked", "permission_marks_complete": True,
        }
        target.update(target_overrides or {})
        root = (notice, "notification", "", frozenset({"VISIBLE", "SHOWING", "ACTIVE"}),
                (0, 0, 240, 160), "", "", None, "complete-marked", None)
        target_evidence = (
            (target["path"], target["native_path"], target["owner"]), target["role"], target["name"],
            frozenset(target["states"]), target["rect"], target["text"], target["description"],
            target["permission_marks"], target["permission_attributes"], None,
        )
        pair = None
        if paired:
            empty = ((0, 0, 0), "/empty", pid)
            frame_proof = (frame, (("application", "Firefox"),), (0, 0, 400, 300))
            empty_notice = firefox.EmptyNotification(
                empty, (("application", "Firefox"), ("frame", "Mozilla Firefox")),
                frozenset({"VISIBLE", "SHOWING"}), (0, 0, 240, 160), ("Component",),
                "none", "bounds", frame_proof,
            )
            tree = firefox.NativeMenuTree((
                (frame[0], (frame[1], pid, "frame"), True),
                (empty[0], (empty[1], pid, "notification"), True),
                (notice[0], (notice[1], pid, "notification"), True),
                (target["path"], (target["native_path"], pid, "push button"), True),
            ), ("/tab", pid, "page tab"))
            pair = firefox.PermissionPair(empty_notice, tree)
        return firefox.PermissionOffer((object(), app, frame, "Mozilla Firefox"), notice,
                                       (root, target_evidence), target, pair)

    def test_complete_offer_change_classifies_each_dimension_and_repeated_target(self):
        for paired in (False, True):
            base = self.complete_offer_for_comparison(paired=paired)
            def changed(**kwargs):
                return self.complete_offer_for_comparison(target_overrides=kwargs, paired=paired)._replace(context=base.context)

            focused = changed(states=base.target["states"] | {"FOCUSED"})
            moved = changed(rect=(25, 24, 80, 44))
            target_only = base._replace(target=dict(base.target, rect=moved.target["rect"]))
            unexplained = focused._replace(target=dict(focused.target, unexpected="private"))
            choice_disagreement = focused._replace(choices=(((focused.target["path"], "/allow", 50), "Allow", "press"),))
            for current, category in (
                (base._replace(context=("other registration", *base.context[1:])), "topology"),
                (changed(description="Changed accessible hypothesis"), "wording"),
                (changed(states=base.target["states"] | {"ACTIVE"}), "eligibility"),
                (focused, "focus"),
                (moved, "geometry"),
                (changed(permission_marks_complete=False), "evidence"),
                (changed(rect=(25, 24, 80, 44), states=base.target["states"] | {"FOCUSED"}), "focus-geometry"),
                (target_only, "unclassified"),
                (unexplained, "unclassified"),
                (choice_disagreement, "unclassified"),
                (base._replace(evidence=(("unrecognised structure",),)), "unclassified"),
            ):
                with self.subTest(paired=paired, category=category):
                    self.assertEqual(firefox.complete_offer_mismatch(base, current).value,
                                     "firefox-permission-request-complete-mismatch-" + category)

        paired = self.complete_offer_for_comparison(paired=True)
        changed_empty = paired.pair.empty._replace(rect=(1, 0, 240, 160))
        shifted = paired._replace(pair=paired.pair._replace(empty=changed_empty))
        self.assertEqual(firefox.complete_offer_mismatch(paired, shifted).value,
                         "firefox-permission-request-complete-mismatch-geometry")
        selected = paired._replace(pair=paired.pair._replace(
            tree=paired.pair.tree._replace(selected=("/other-tab", 50, "page tab"))))
        self.assertEqual(firefox.complete_offer_mismatch(paired, selected).value,
                         "firefox-permission-request-complete-mismatch-topology")

    def test_complete_combinations_refuse_at_real_permission_boundary(self):
        original = self.pre_request_view("Allow local delivery")
        base = self.complete_offer_for_comparison(paired=True)
        def changed(**kwargs):
            return self.complete_offer_for_comparison(target_overrides=kwargs, paired=True)._replace(context=base.context)
        focus = {"states": base.target["states"] | {"FOCUSED"}}
        cases = (
            (changed(rect=(25, 24, 80, 44), **focus), "focus-geometry"),
            (changed(description="changed", native_path="/changed-allow"), "multiple-owners"),
            (changed(description="changed")._replace(notification="other"), "unclassified"),
            (changed(description="changed", **focus), "multiple-wording"),
            (changed(states=base.target["states"] | {"ACTIVE", "FOCUSED"}), "multiple-eligibility"),
            (changed(permission_marks_complete=False, **focus), "multiple-evidence"),
            (base._replace(evidence=(("unknown",),)), "unclassified"),
        )
        for final, suffix in cases:
            with self.subTest(suffix=suffix):
                session, question = self.interruptible_permission_session(original, [("live", base), ("live", final), ("live", base)])
                with self.permission_clock(), self.failure("firefox-permission-request-complete-mismatch-" + suffix):
                    session.grant_native_offer(original, STAMP)
                self.assertEqual(question.call_count, 2)
                session.key.assert_called_once_with("Return", "firefox-permission-prompt")
                session.click_permission_offer.assert_not_called()
                self.assertEqual(session.observations, list(firefox.FIREFOX_STEPS[:5]))

    def test_inconsistent_repeated_permission_menu_is_unclassified_before_any_approval(self):
        original = self.pre_request_view("Allow local delivery")
        first = self.complete_offer_for_comparison(paired=True)
        owner = first.notification[2]
        node = (first.notification[0] + (1,), "/menu", owner)
        flags = frozenset()
        menu = firefox.PermissionMenu(node, "menu", flags, ("Component",), "none")
        vertex = (node[0], (node[1], owner, menu.role), False)
        tree = first.pair.tree._replace(nodes=first.pair.tree.nodes + (vertex,))
        record = (node, menu.role, "", flags, None, "", "", None, "complete-marked", None)
        first = first._replace(evidence=first.evidence + (record,), pair=first.pair._replace(tree=tree, menu=menu))
        moved = self.complete_offer_for_comparison(paired=True, target_overrides={"rect": (25, 24, 80, 44)})
        second = moved._replace(context=first.context, evidence=moved.evidence + (record,), pair=first.pair)
        self.assertEqual(firefox.complete_offer_mismatch(first, second).value,
                         "firefox-permission-request-complete-mismatch-geometry")
        changed = second._replace(pair=second.pair._replace(menu=menu._replace(states=frozenset({"FOCUSED"}))))
        session, question = self.interruptible_permission_session(
            original, [("live", first), ("live", changed), ("live", first)])
        with self.permission_clock(), self.failure("firefox-permission-request-complete-mismatch-unclassified"):
            session.grant_native_offer(original, STAMP)
        self.assertEqual(question.call_count, 2)
        session.key.assert_called_once_with("Return", "firefox-permission-prompt")
        session.click_permission_offer.assert_not_called()
        self.assertEqual(session.observations, list(firefox.FIREFOX_STEPS[:5]))

    def test_two_complete_samples_refuse_changed_focus_and_accept_an_exact_repeat(self):
        original = self.pre_request_view("Allow local delivery")
        complete = self.complete_offer_for_comparison(paired=True)
        focused = self.complete_offer_for_comparison(paired=True, target_overrides={
            "states": complete.target["states"] | {"FOCUSED"},
        })._replace(context=complete.context)
        for final, expected in ((focused, "firefox-permission-request-complete-mismatch-focus"), (complete, None)):
            session, question = self.interruptible_permission_session(original, [("live", complete), ("live", final)])
            with self.permission_clock():
                if expected:
                    with self.failure(expected):
                        session.grant_native_offer(original, STAMP)
                    self.assertEqual(session.observations, list(firefox.FIREFOX_STEPS[:5]))
                    session.click_permission_offer.assert_not_called()
                else:
                    session.grant_native_offer(original, STAMP)
                    self.assertEqual(session.observations[-1], "firefox-native-grant-observed")
                    session.click_permission_offer.assert_called_once()
            self.assertEqual(question.call_count, 2)
            session.key.assert_called_once_with("Return", "firefox-permission-prompt")

    def test_interrupted_question_requires_successful_return_and_preserves_ordinary_delay(self):
        original = self.pre_request_view("Allow local delivery")
        pending, complete = self.native_offer_samples()
        session = self.pre_request_session(original, repeat(original))
        session.key.side_effect = CheckFailure(firefox.PERMISSION_OFFER_CHANGED)
        with self.permission_clock(), self.failure(firefox.PERMISSION_OFFER_CHANGED):
            session.grant_native_offer(original, STAMP)
        session.key.assert_called_once_with("Return", "firefox-permission-prompt")
        session.wait_permission_offer.assert_not_called()
        session.click_permission_offer.assert_not_called()

        absent = ("absent", None)
        unpaired = ("live", complete[1]._replace(pair=None))
        paired_delay = [absent, pending, complete, complete]
        unpaired_delay = [unpaired, absent, unpaired, unpaired]
        for samples in (paired_delay, unpaired_delay):
            session, question = self.interruptible_permission_session(original, samples)
            with self.permission_clock():
                session.grant_native_offer(original, STAMP)
            self.assertEqual(question.call_count, len(samples))
            self.assertEqual(session.observations[-1], "firefox-native-grant-observed")
            session.click_permission_offer.assert_called_once()
            session.key.assert_called_once_with("Return", "firefox-permission-prompt")

    def test_allow_moves_once_and_rechecks_the_current_native_offer_before_click(self):
        session = firefox.FirefoxSession(Path("firefox"), Path("listing.xpi"))
        session.active = Mock(return_value=MAIN)
        session.x_focus = Mock(return_value=(int(MAIN, 16), int(MAIN, 16)))
        _, offer = firefox.permission_offer(native_permission(), VIEW, PID)
        x, y, width, height = offer.target["rect"]
        pointer = f"X={x + width // 2}\nY={y + height // 2}\nSCREEN=0\nWINDOW=0\n"
        session.observe_permission = Mock(return_value=("live", offer))
        with patch.object(firefox.time, "monotonic", return_value=0), \
             patch.object(firefox, "input_command", side_effect=["", pointer, ""]) as command:
            session.click_permission_offer(offer, 10)
            self.assertEqual([call.args[1] for call in command.call_args_list], ["mousemove", "getmouselocation", "click"])
            with self.failure("firefox-permission-offer-changed"):
                session.click_permission_offer(offer, 10)
            self.assertEqual(command.call_count, 3)
        for mutation in (lambda rows: rows[-1].update(rect=(21, 260, 200, 30)),
                         lambda rows: rows[-1].update(native_path="/replacement"),
                         lambda rows: rows[-1]["states"].add("FOCUSED")):
            with self.subTest(mutation=mutation):
                choices = native_permission()
                mutation(choices)
                current = firefox.permission_offer(choices, VIEW, PID)
                session.permission_click_started = False
                session.observe_permission = Mock(side_effect=[("live", offer), current])
                with patch.object(firefox.time, "monotonic", return_value=0), \
                     patch.object(firefox, "input_command", return_value="") as command, \
                     self.failure("firefox-permission-offer-changed"):
                    session.click_permission_offer(offer, 10)
                self.assertEqual([call.args[1] for call in command.call_args_list], ["mousemove"])

    def test_offer_settles_only_after_two_complete_consecutive_observations(self):
        session = firefox.FirefoxSession(Path("firefox"), Path("listing.xpi"))
        _, offer = firefox.permission_offer(native_permission(), VIEW, PID)
        session.observe_permission = Mock(side_effect=[("absent", None),
            ("firefox-permission-prompt-unsettled", None), ("live", offer),
            ("firefox-permission-prompt-unsettled", None), ("live", offer), ("live", offer)])
        with self.permission_clock():
            self.assertEqual(session.wait_permission_offer(15), offer)
        self.assertEqual(session.observe_permission.call_count, 6)
        changed = native_permission()
        changed[-1]["native_path"] = "/changed"
        session.observe_permission = Mock(side_effect=[("live", offer), firefox.permission_offer(changed, VIEW, PID)])
        with self.permission_clock(), self.failure("firefox-permission-offer-changed"):
            session.wait_permission_offer(15)

    def test_an_active_or_unresolved_offer_immediately_before_send_refuses_activation(self):
        for reason in ("firefox-permission-prompt-present", "firefox-permission-prompt-unsettled"):
            session = self.send_session()
            session.wait = Mock(return_value=True)
            session.permission_clear = Mock(side_effect=CheckFailure(reason))
            with self.failure(reason):
                session.send_once()
            session.key.assert_not_called()
            self.assertFalse(session.send_started)

    def test_delivery_requires_one_exact_visible_receipt_and_settled_focus(self):
        result = row("Delivery result", "panel", description=firefox.RECEIPT)
        check = row("Check review status", "button", focused=True)
        self.assertTrue(firefox.confirmed([result, check], VIEW))
        for description in ("Couldn’t confirm this send. Check Kareero before trying again.",
                            "This send reached Kareero on this device.",
                            firefox.RECEIPT + " Open Browser inbox in Kareero."):
            self.assertFalse(firefox.confirmed([dict(result, description=description), check], VIEW))
        self.assertFalse(firefox.confirmed([dict(result, rect=(0, 600, 100, 25)), check], VIEW))
        self.assertFalse(firefox.confirmed([result, dict(check, states={"SHOWING", "VISIBLE"})], VIEW))
        self.assertFalse(firefox.confirmed([result, check, row("Retry send", "button")], VIEW))
        self.assertFalse(firefox.confirmed([result, check, row("Previous send", "heading")], VIEW))
        with self.failure("firefox-unconfirmed-send"):
            firefox.confirmed([result, result, check], VIEW)

    def send_session(self):
        session = firefox.FirefoxSession(Path("firefox"), Path("listing.xpi"))
        session.observations.extend(firefox.FIREFOX_STEPS[:2])
        session.navigate_fixture = Mock(side_effect=lambda: session.mark("firefox-fixture-opened"))
        session.capture_empty_notification_baseline = Mock()
        session.open_popup = Mock()
        session.read = Mock(return_value=STAMP)

        def grant(stamp):
            session.mark("firefox-native-grant-observed")
            session.permission_return = "retained"
            return stamp

        session.grant = Mock(side_effect=grant)
        session.permission_clear = Mock(return_value=True)
        session.focus = Mock()
        session.key = Mock()
        session.snapshot = Mock(return_value=[])
        root = row(firefox.POPUP, "document web", rect=VIEW)
        session.popup_rows = Mock(return_value=(root, decision()))
        return session

    def test_preopen_refusal_cannot_open_or_read_the_extension(self):
        session = self.send_session()
        session.capture_empty_notification_baseline.side_effect = CheckFailure("firefox-permission-preopen-baseline")
        with self.failure("firefox-permission-preopen-baseline"):
            session.send_once()
        session.open_popup.assert_not_called()
        session.read.assert_not_called()
        session.grant.assert_not_called()
        session.key.assert_not_called()

    @staticmethod
    def absent_popup():
        selected = row(firefox.TITLE, "page tab", ancestors=(("frame", "Mozilla Firefox"),))
        selected["states"].add("SELECTED")
        return [selected]

    @staticmethod
    def unread_allowed():
        return [row("Read this listing", "button"), row("Local delivery is allowed.")]

    @contextmanager
    def permission_clock(self):
        now = [0.0]

        def sleep(seconds):
            now[0] += seconds

        with patch.object(firefox.time, "monotonic", side_effect=lambda: now[0]), \
             patch.object(firefox.time, "sleep", side_effect=sleep):
            yield now

    def mock_native_grant(self, session):
        # Return-path controls start after a separately verified native
        # activation. The independent offer tests exercise that activation.
        def activate(original, stamp):
            session.focus("Allow local delivery")
            session.key("Return", "firefox-permission-prompt")
            session.mark("firefox-native-grant-observed")
            session.click(prompt()[-1], "firefox-permission-prompt")
        session.grant_native_offer = Mock(side_effect=activate)

    def mock_permission_presentation(self, session):
        def present(raw):
            require(session.fixture_selected(raw), "firefox-fixture")
            return ("live" if any(item["name"] == firefox.PERMISSION_CAPTION for item in raw) else "absent"), None
        session.observe_permission = Mock(side_effect=present)

    def grant_sequence(self, *sequence):
        session = firefox.FirefoxSession(Path("firefox"), Path("listing.xpi"))
        session.observations.extend(firefox.FIREFOX_STEPS[:5])
        root = row(firefox.POPUP, "document web", rect=VIEW)
        original = [row("Allow local delivery", "button"), *preview()]
        session.snapshot = Mock(side_effect=chain([original], sequence, repeat(sequence[-1])))
        session.popup_rows = Mock(side_effect=lambda rows: (None, []) if rows == self.absent_popup() else (root, rows))
        session.fixture_selected = Mock(return_value=True)
        session.focus, session.key, session.click = Mock(), Mock(), Mock()
        self.mock_native_grant(session)
        self.mock_permission_presentation(session)
        session.open_popup = Mock()
        session.review = Mock(return_value=STAMP)
        session.read = Mock(return_value="2026-04-20T08:31:47.123Z")
        return session

    def grant_session(self, returned):
        return self.grant_sequence(returned)

    @staticmethod
    def permission_desktop(*branches):
        visible = {"VISIBLE", "SHOWING", "ENABLED", "SENSITIVE"}
        tab = native_node("page tab", firefox.TITLE, visible | {"SELECTED"})
        toolbar = native_node("tool bar", "Navigation", visible,
                              [native_node("button", "Extensions", visible)])
        frame = native_node("frame", MAIN_ROW[4], visible, [tab, toolbar, *branches])
        application = native_node("application", "Firefox", visible, [frame])
        return native_node("desktop frame", "Desktop", visible, [application])

    @staticmethod
    def permission_document(*children):
        visible = {"VISIBLE", "SHOWING", "ENABLED", "SENSITIVE"}
        document = native_node("document web", firefox.POPUP, visible, children)
        document.queryComponent.return_value.getExtents.return_value = types.SimpleNamespace(x=0, y=0, width=400, height=600)
        return document

    def original_permission_desktop(self):
        visible = {"VISIBLE", "SHOWING", "ENABLED", "SENSITIVE"}
        return self.permission_desktop(self.permission_document(native_node("button", "Allow local delivery", visible)))

    def readable_unread_desktop(self, *additional, focused=False):
        visible = {"VISIBLE", "SHOWING", "ENABLED", "SENSITIVE"}
        button = native_node("button", "Read this listing", visible | ({"FOCUSED", "FOCUSABLE"} if focused else set()))
        answer = native_node("paragraph", "Local delivery is allowed.", visible)
        return self.permission_desktop(self.permission_document(button, answer, *additional))

    @contextmanager
    def acquired_permissions(self, *desktops, held_desktop=None):
        registry = Mock()
        if held_desktop is None:
            registry.getDesktop.side_effect = chain(desktops, repeat(desktops[-1]))
        else:
            def frame_for(desktop):
                return desktop.getChildAtIndex(0).getChildAtIndex(0)

            held_frame = frame_for(held_desktop)
            stable = [held_frame.getChildAtIndex(index) for index in range(2)]
            samples = []
            for desktop in desktops:
                frame = frame_for(desktop)
                samples.append([frame.getChildAtIndex(index) for index in range(2, frame.childCount)])
            sequence = chain(samples, repeat(samples[-1]))

            def acquire(_desktop_index):
                current = stable + next(sequence)
                held_frame.childCount = len(current)
                held_frame.getChildAtIndex.side_effect = current.__getitem__
                return held_desktop

            registry.getDesktop.side_effect = acquire
        constants = {"STATE_" + name: name for name in firefox.STATES}
        with patch.multiple(firefox.pyatspi, create=True, Registry=registry, DESKTOP_COORDS=0, **constants), \
             patch.object(firefox, "normalize", side_effect=lambda text: " ".join(text.split())), \
             patch.object(firefox, "get_text", return_value=""), \
             patch.object(firefox, "belongs", side_effect=lambda candidate, expected: candidate == expected):
            yield registry

    def acquired_grant_session(self, *, real_reopen=False, held_desktop=None):
        session = firefox.FirefoxSession(Path("firefox"), Path("listing.xpi"))
        session.observations.extend(firefox.FIREFOX_STEPS[:5])
        session.process = Mock(pid=PID)
        session.active = Mock(return_value=MAIN)
        session.viewport = Mock(return_value=VIEW)
        session.focus, session.key, session.click = Mock(), Mock(), Mock()
        self.mock_native_grant(session)
        session.owned_windows = Mock(return_value=[MAIN_ROW])
        if not real_reopen:
            session.open_popup = Mock()
        else:
            self.assertIsNotNone(held_desktop)
            session.x_focus = Mock(return_value=(int(MAIN, 16), int(MAIN, 16)))
            with self.acquired_permissions(held_desktop):
                session.capture_empty_notification_baseline()
            activate = session.grant_native_offer.side_effect

            def verified_activation(original, stamp):
                context = firefox.permission_context(original, PID)
                self.assertEqual(context, session.preopen_notification[0])
                tree = firefox.native_menu_tree(original, context, PID, "firefox-permission-evidence")
                self.assertEqual(tree.selected, session.preopen_tree.selected)
                root, _ = firefox.popup(original)
                self.assertIsNotNone(root)
                session.preopen_addon_clicked = True
                session.preopen_popup = (session.preopen_notification, tree, firefox.native_identity(root))
                session.permission_context = context
                session.permission_request_started = True
                session.permission_click_started = True
                session.permission_click_completed = True
                activate(original, stamp)

            session.grant_native_offer.side_effect = verified_activation
        session.review = Mock(return_value=STAMP)
        session.read = Mock(return_value="2026-04-20T08:31:47.123Z")
        return session

    def broken_popup_or_prompt(self, kind):
        visible = {"VISIBLE", "SHOWING", "ENABLED", "SENSITIVE"}
        if kind == "popup":
            branch = self.permission_document()
            branch.getState.side_effect = RuntimeError("popup state temporarily unavailable")
        else:
            caption = native_node("heading", firefox.ADDON + " requests additional settings", visible)
            caption.getState.side_effect = RuntimeError("prompt child temporarily unavailable")
            branch = native_node("notification", "", visible, [caption])
        return self.permission_desktop(branch)

    def test_partial_popup_or_prompt_branch_cannot_prove_absence_or_reopen(self):
        for kind in ("popup", "prompt"):
            with self.subTest(kind=kind):
                broken = self.broken_popup_or_prompt(kind)
                with self.acquired_permissions(broken), self.failure("firefox-accessibility"):
                    firefox.firefox_tree(PID)
                session = self.acquired_grant_session()
                with self.acquired_permissions(self.original_permission_desktop(), broken), \
                     self.permission_clock(), self.failure("firefox-permission-evidence"):
                    session.grant(STAMP)
                session.open_popup.assert_not_called()
                self.assert_no_post_grant_action(session)

    def test_partial_history_or_reviewed_branch_cannot_authorize_a_fresh_read(self):
        visible = {"VISIBLE", "SHOWING", "ENABLED", "SENSITIVE"}
        for name in ("Previous send", "Listing details"):
            with self.subTest(name=name):
                hidden_by_error = native_node("heading", name, visible)
                hidden_by_error.getState.side_effect = RuntimeError("review history temporarily unavailable")
                broken = self.readable_unread_desktop(hidden_by_error)
                session = self.acquired_grant_session()
                with self.acquired_permissions(self.original_permission_desktop(), broken), \
                     self.permission_clock(), self.failure("firefox-permission-evidence"):
                    session.grant(STAMP)
                session.open_popup.assert_not_called()
                self.assert_no_post_grant_action(session)
                session = self.acquired_grant_session()
                with self.acquired_permissions(self.original_permission_desktop(), broken, self.readable_unread_desktop()) as registry, \
                     self.permission_clock():
                    self.assertEqual(session.grant(STAMP), session.read.return_value)
                self.assertEqual(registry.getDesktop.call_count, 3)
                session.read.assert_called_once_with(granted=True)
                session.open_popup.assert_not_called()

    def test_real_partial_tree_interrupts_grace_even_with_a_readable_tab_and_toolbar(self):
        absent = self.permission_desktop()
        for kind in ("popup", "prompt"):
            with self.subTest(kind=kind):
                session = self.acquired_grant_session()
                with self.acquired_permissions(self.original_permission_desktop(), *([absent] * 4),
                                               self.broken_popup_or_prompt(kind), *([absent] * 5),
                                               self.readable_unread_desktop()), self.permission_clock():
                    self.assertEqual(session.grant(STAMP), session.read.return_value)
                session.open_popup.assert_not_called()
                session.read.assert_called_once_with(granted=True)
                session.click.assert_called_once()

    def test_lost_evidence_during_toolbar_wait_requires_a_new_grace_before_click(self):
        absent = self.permission_desktop()
        session = self.acquired_grant_session(real_reopen=True, held_desktop=absent)
        with self.acquired_permissions(self.original_permission_desktop(), *([absent] * 6),
                                       self.broken_popup_or_prompt("popup"), *([absent] * 4),
                                       self.readable_unread_desktop(), held_desktop=absent), self.permission_clock():
            self.assertEqual(session.grant(STAMP), session.read.return_value)
        session.click.assert_called_once_with(prompt()[-1], "firefox-permission-prompt")
        session.read.assert_called_once_with(granted=True)

    def test_lost_evidence_after_the_toolbar_click_prevents_the_addon_click(self):
        absent = self.permission_desktop()
        session = self.acquired_grant_session(real_reopen=True, held_desktop=absent)
        with self.acquired_permissions(self.original_permission_desktop(), *([absent] * 7),
                                       self.broken_popup_or_prompt("prompt"), held_desktop=absent), self.permission_clock(), \
             self.failure("firefox-permission-return-menu-acquisition"):
            session.grant(STAMP)
        self.assertEqual(session.click.call_count, 2)
        self.assertEqual(session.click.call_args_list[-1].args[0]["name"], "Extensions")
        session.read.assert_not_called()
        session.review.assert_not_called()
        self.assertIsNone(session.permission_return)

    def test_a_partial_tree_between_fresh_read_focus_and_activation_prevents_return(self):
        visible = {"VISIBLE", "SHOWING", "ENABLED", "SENSITIVE"}
        history = native_node("heading", "Previous send", visible)
        history.getState.side_effect = RuntimeError("history temporarily unavailable")
        session = firefox.FirefoxSession(Path("firefox"), Path("listing.xpi"))
        session.process = Mock(pid=PID)
        session.active = Mock(return_value=MAIN)
        session.viewport = Mock(return_value=VIEW)
        session.owned_windows = Mock(return_value=[MAIN_ROW])
        session.key = Mock()
        with self.acquired_permissions(self.readable_unread_desktop(), self.readable_unread_desktop(history, focused=True)), \
             self.permission_clock(), self.failure("firefox-permission-evidence"):
            session.read(granted=True)
        session.key.assert_called_once_with("Tab", "firefox-focus")


    def assert_no_post_grant_action(self, session):
        session.read.assert_not_called()
        session.review.assert_not_called()
        session.focus.assert_called_once_with("Allow local delivery")
        session.key.assert_called_once_with("Return", "firefox-permission-prompt")
        session.click.assert_called_once_with(prompt()[-1], "firefox-permission-prompt")
        self.assertIsNone(session.permission_return)
        self.assertEqual(session.observations, list(firefox.FIREFOX_STEPS[:6]))

    def test_retained_grant_requires_the_decision_before_rescrolling(self):
        session = self.grant_session([*preview(), *decision()])
        self.assertEqual(session.grant(STAMP), STAMP)
        self.assertEqual(session.permission_return, "retained")
        session.review.assert_called_once_with()
        session.read.assert_not_called()
        for index in (0, 2, 3, 4):
            returned = decision()
            returned[index]["rect"] = (10, 590, 100, 25)
            session = self.grant_session([*preview(), *returned])
            with self.permission_clock(), self.failure("firefox-destination"):
                session.grant(STAMP)
            self.assert_no_post_grant_action(session)

    def test_recreated_unread_popup_requires_one_explicit_fresh_read(self):
        session = self.grant_session(self.unread_allowed())
        self.assertEqual(session.grant(STAMP), session.read.return_value)
        self.assertEqual(session.permission_return, "fresh-read")
        session.read.assert_called_once_with(granted=True)
        session.review.assert_not_called()
        session.key.assert_called_once_with("Return", "firefox-permission-prompt")

    def test_staged_unread_return_waits_for_the_complete_same_observation(self):
        only_answer = [row("Local delivery is allowed.")]
        only_read = [row("Read this listing", "button")]
        incomplete = [row("Read this listing", "button", rect=(10, 590, 100, 25)), *only_answer]
        session = self.grant_sequence(only_answer, only_read, incomplete, self.unread_allowed())
        with self.permission_clock():
            self.assertEqual(session.grant(STAMP), session.read.return_value)
        self.assertEqual(session.snapshot.call_count, 5)
        session.read.assert_called_once_with(granted=True)
        session.review.assert_not_called()
        session.open_popup.assert_not_called()
        session.click.assert_called_once_with(prompt()[-1], "firefox-permission-prompt")

    def test_a_reappearing_native_prompt_resets_continuous_popup_absence(self):
        for role in ("label", "heading", "list item"):
            with self.subTest(role=role):
                shown = prompt()
                shown[0]["role"] = role
                absent = self.absent_popup()
                session = self.grant_sequence(*([absent] * 4), shown, *([absent] * 5), self.unread_allowed())
                with self.permission_clock():
                    self.assertEqual(session.grant(STAMP), session.read.return_value)
                session.open_popup.assert_not_called()
                session.read.assert_called_once_with(granted=True)
                session.click.assert_called_once()

    def test_empty_accessibility_readback_does_not_count_as_continuous_absence(self):
        absent = self.absent_popup()
        session = self.grant_sequence(*([absent] * 4), [], *([absent] * 5), self.unread_allowed())
        with self.permission_clock():
            self.assertEqual(session.grant(STAMP), session.read.return_value)
        session.open_popup.assert_not_called()
        session.read.assert_called_once_with(granted=True)

    def test_lost_tree_or_reappearing_question_after_primary_return_click_is_terminal(self):
        for changed, detail in (([], "acquisition"), (prompt(), "notification-changed")):
            with self.subTest(detail=detail):
                session = self.grant_session(self.absent_popup())

                def reopen(*, permission_deadline):
                    session.return_menu_choice = object()
                    session.snapshot.side_effect = iter((changed, self.unread_allowed()))
                    return True

                session.open_popup.side_effect = reopen
                with self.permission_clock(), self.failure("firefox-permission-return-menu-" + detail):
                    session.grant(STAMP)
                session.open_popup.assert_called_once()
                self.assert_no_post_grant_action(session)

    def test_reopening_stops_if_the_popup_or_native_prompt_reappears_before_click(self):
        root = row(firefox.POPUP, "document web", rect=VIEW)
        for reappeared in (prompt(), [root]):
            session = firefox.FirefoxSession(Path("firefox"), Path("listing.xpi"))
            session.fixture_selected = Mock(return_value=True)
            self.mock_permission_presentation(session)
            session.wait = Mock(side_effect=lambda predicate, *args, **kwargs: predicate(reappeared))
            session.click = Mock()
            with self.permission_clock():
                self.assertFalse(session.open_popup(permission_deadline=16))
            session.click.assert_not_called()

    def test_continuous_absence_permits_one_reopen_and_never_a_second(self):
        absent = self.absent_popup()
        session = self.grant_sequence(*([absent] * 7), [row("Local delivery is allowed.")], self.unread_allowed())
        with self.permission_clock():
            self.assertEqual(session.grant(STAMP), session.read.return_value)
        session.open_popup.assert_called_once()
        session.read.assert_called_once_with(granted=True)
        session = self.grant_session(absent)
        with self.permission_clock(), self.failure("firefox-permission-popup-absent"):
            session.grant(STAMP)
        session.open_popup.assert_called_once()
        self.assert_no_post_grant_action(session)

    def test_failed_grant_uses_only_the_current_exact_visible_answer(self):
        off = "Local delivery is off. Choose Allow local delivery to enable Send."
        unavailable = "Firefox delivery permission is unavailable. Reopen this popup to check again."
        checking = "Checking Firefox delivery permission. You can still read this listing."
        cases = (
            (prompt(), "firefox-permission-prompt-present"),
            ([row(off)], "firefox-permission-off"),
            ([row("Local delivery is off. You can still read listings. Choose Allow local delivery to try again.")], "firefox-permission-off"),
            ([row(unavailable)], "firefox-permission-unavailable"),
            ([row(checking)], "firefox-permission-checking"),
            ([row("Local delivery is allowed.", rect=(10, 590, 100, 25))], "firefox-permission-allowed-offscreen"),
            ([row("Local delivery is allowed.", visible=False, rect=(10, 10, 100, 25))], "firefox-permission-evidence"),
            ([row("Local delivery is allowed.")], "firefox-permission-unread-incomplete"),
            ([row("Read this listing", "button"), row("Local delivery is allowed. Other text")], "firefox-permission-evidence"),
            ([*self.unread_allowed(), row(off)], "firefox-permission-conflict"),
            ([row("Local delivery is allowed.", text=off), row("Read this listing", "button")], "firefox-permission-conflict"),
            ([*self.unread_allowed(), row("Read this listing", "button")], "firefox-permission-conflict"),
        )
        for returned, reason in cases:
            with self.subTest(reason=reason):
                session = self.grant_session(returned)
                with self.permission_clock(), self.failure(reason):
                    session.grant(STAMP)
                session.open_popup.assert_not_called()
                self.assert_no_post_grant_action(session)
        session = self.grant_sequence([row("Local delivery is allowed.")], [row(checking)], [row(off)])
        with self.permission_clock(), self.failure("firefox-permission-off"):
            session.grant(STAMP)
        self.assert_no_post_grant_action(session)

    def test_a_retained_or_changed_preview_cannot_be_reinterpreted_as_fresh_unread(self):
        partial = [row("Listing details", "heading"), row("Local delivery is allowed.")]
        session = self.grant_sequence(partial, self.unread_allowed())
        with self.permission_clock(), self.failure("firefox-permission-conflict"):
            session.grant(STAMP)
        self.assert_no_post_grant_action(session)
        for retained_field in (row(firefox.EMPLOYER), row(firefox.SOURCE, "static"), row(firefox.EXCERPT),
                               row("Read 08:31:45 UTC", "static")):
            session = self.grant_sequence([*self.unread_allowed(), retained_field], self.unread_allowed())
            with self.permission_clock(), self.failure("firefox-permission-conflict"):
                session.grant(STAMP)
            self.assert_no_post_grant_action(session)
        for changed in ([row("Another listing", "heading")],
                        [row("The page changed. Open the listing you want and read it again.")]):
            session = self.grant_session([*self.unread_allowed(), *changed])
            with self.permission_clock(), self.failure("firefox-listing-mismatch"):
                session.grant(STAMP)
            self.assert_no_post_grant_action(session)
        session = self.grant_session([*self.unread_allowed(), row("Previous send", "heading")])
        with self.permission_clock(), self.failure("firefox-duplicate-send"):
            session.grant(STAMP)
        self.assert_no_post_grant_action(session)

    def test_permission_prompt_is_not_evidence_for_a_different_selected_fixture(self):
        session = self.grant_session(prompt())
        session.fixture_selected.return_value = False
        with self.permission_clock(), self.failure("firefox-fixture"):
            session.grant(STAMP)
        self.assert_no_post_grant_action(session)

    def test_fresh_read_checks_the_answer_before_each_deliberate_input(self):
        session = firefox.FirefoxSession(Path("firefox"), Path("listing.xpi"))
        root = row(firefox.POPUP, "document web", rect=VIEW)
        ready = self.unread_allowed()
        changed = [row("Read this listing", "button", focused=True),
                   row("Checking Firefox delivery permission. You can still read this listing.")]
        session.snapshot = Mock(side_effect=[ready, changed])
        session.fixture_selected = Mock(return_value=True)
        self.mock_permission_presentation(session)
        session.popup_rows = Mock(side_effect=lambda rows: (root, rows))
        session.key = Mock()
        session.wait = Mock()
        with self.permission_clock(), self.failure("firefox-permission-checking"):
            session.read(granted=True)
        session.key.assert_called_once_with("Tab", "firefox-focus")
        session.wait.assert_not_called()

    def test_destination_refuses_a_current_contradictory_permission_answer(self):
        returned = [*decision(), row("Local delivery is off. Choose Allow local delivery to enable Send.")]
        self.assertFalse(firefox.visible_destination(returned, VIEW, returned[0]))

    def test_destination_requires_visible_address_and_warning_beside_send(self):
        for index in (2, 3, 4):
            session = self.send_session()
            session.wait = Mock(return_value=True)
            root, content = session.popup_rows.return_value
            content[index]["states"].discard("SHOWING")
            with self.failure("firefox-destination"):
                session.send_once()
            session.key.assert_not_called()
        for text in ("Another inbox", "Browser inbox elsewhere"):
            session = self.send_session()
            session.wait = Mock(return_value=True)
            session.popup_rows.return_value[1][3]["text"] = text
            with self.failure("firefox-destination"):
                session.send_once()
            session.key.assert_not_called()
        session = self.send_session()
        session.wait = Mock(return_value=True)
        session.popup_rows.return_value[1].append(row("Saving upgrades the inbox. Older Kareero can’t open it."))
        with self.failure("firefox-destination"):
            session.send_once()
        session.key.assert_not_called()

    def test_focused_send_outline_must_fit_the_popup(self):
        session = self.send_session()
        session.wait = Mock(return_value=True)
        session.popup_rows.return_value[1][0]["rect"] = (10, 555, 350, 44)
        with self.failure("firefox-destination"):
            session.send_once()
        session.key.assert_not_called()

    def test_uncertain_reply_records_the_send_and_never_activates_again(self):
        session = self.send_session()
        session.wait = Mock(side_effect=[True, True, CheckFailure("firefox-unconfirmed-send")])
        with self.failure("firefox-unconfirmed-send"):
            session.send_once()
        self.assertTrue(session.send_started)
        self.assertEqual(session.observations, list(firefox.FIREFOX_STEPS[:9]))
        session.key.assert_called_once_with("Return", "firefox-unconfirmed-send")
        with self.failure("firefox-duplicate-send"):
            session.send_once()
        session.key.assert_called_once()
        session.grant.assert_called_once_with(STAMP)

    def test_focused_local_destination_is_required_before_any_send(self):
        session = self.send_session()
        session.wait = Mock(return_value=True)
        root, content = session.popup_rows.return_value
        content[0]["description"] = "Send an employer application."
        with self.failure("firefox-destination"):
            session.send_once()
        self.assertFalse(session.send_started)
        session.key.assert_not_called()
        self.assertEqual(session.observations, list(firefox.FIREFOX_STEPS[:7]))

    def test_successful_send_returns_the_observation_and_does_not_close_the_browser(self):
        session = self.send_session()
        session.process = Mock(pid=PID)
        _, frame, _, _ = self.quit_rows()
        root = dict(row(firefox.POPUP, "document web", rect=VIEW,
                        ancestors=(*frame["ancestors"], ("frame", frame["name"]))),
                    path=(*frame["path"], 0), native_path="/receipt", owner=PID)
        frame["native_tree"] = (
            (frame["path"], frame["native_path"], PID, "frame", True),
            (root["path"], root["native_path"], PID, "document web", True),
        )
        receipt = row("Delivery result", "group", focused=True, description=firefox.RECEIPT)
        receipt_rows = [frame, root, receipt]
        send_rows = session.popup_rows.return_value
        incomplete = [dict(frame), root, receipt]
        incomplete[0].pop("native_tree")
        contradictory = [dict(frame, native_tree=frame["native_tree"][:-1]), root, receipt]
        session.popup_rows.side_effect = lambda rows: (root, [receipt]) if rows in (
            receipt_rows, incomplete, contradictory) else send_rows

        def observe(predicate, reason, **options):
            if options.get("seconds") == 20:
                self.assertIsNone(predicate(incomplete))
                with self.failure("firefox-unconfirmed-send"):
                    predicate(contradictory)
                return predicate(receipt_rows)
            return True

        session.wait = Mock(side_effect=observe)
        self.assertEqual(session.send_once(), STAMP)
        sent = firefox.FIREFOX_STEPS.index("firefox-receipt-confirmed") + 1
        self.assertEqual(session.observations, list(firefox.FIREFOX_STEPS[:sent]))
        self.assertEqual(session.confirmed_receipt_branch, (
            (frame["native_path"], PID, "frame"), (root["native_path"], PID, "document web"),
        ))
        self.assertFalse(session.closed)
        with self.failure("firefox-duplicate-send"):
            session.send_once()
        session.key.assert_called_once_with("Return", "firefox-unconfirmed-send")

    def quit_rows(self, nested=False):
        question = ("Quit Firefox or close current tab?" if nested
                    else "Close window and quit Firefox?")
        rows = []

        def add(role, name, parent=None, **options):
            parents = (*parent["ancestors"], (parent["role"], parent["name"])) if parent else ()
            siblings = sum(item["ancestors"] == parents for item in rows)
            path = (*parent["path"], siblings) if parent else (0,)
            item = dict(row(name, role, ancestors=parents, **options),
                        path=path, native_path="/" + "/".join(map(str, path)), owner=PID)
            rows.append(item)
            return item

        app = add("application", "Firefox", rect=VIEW)
        frame = add("frame", MAIN_ROW[4], app, rect=VIEW)
        outer = add("dialog", "", frame, rect=(10, 10, 380, 480))
        internal = add("internal frame", "", outer, rect=(20, 20, 360, 460))
        panel = add("dialog" if nested else "panel", question, internal, rect=internal["rect"])
        parent = panel
        if nested:
            parent = add("section", "", panel, rect=(30, 30, 340, 140))
            parent = add("section", "", parent, rect=(40, 40, 320, 120))
        message = add("section", "", parent, text=question, rect=(50, 50, 300, 70))
        labels = ["Cancel", "Close current tab", "Quit Firefox"] if nested else ["Cancel", "Quit Firefox"]
        buttons = [add("button", label, panel, focused=label == "Quit Firefox",
                       rect=(40, 200 + index * 40, 200, 30)) for index, label in enumerate(labels)]
        return rows, frame, message, buttons

    def quit_tree(self, rows, frame):
        prefix = frame["path"]
        nodes = tuple((item["path"], (item["native_path"], item["owner"], item["role"]),
                       {"VISIBLE", "SHOWING"} <= item["states"])
                      for item in rows if item["path"][:len(prefix)] == prefix)
        return firefox.NativeMenuTree(nodes, ("retained-tab", PID, "page tab"))

    def test_close_reads_both_exact_owned_native_questions(self):
        for nested in (False, True):
            with self.subTest(nested=nested):
                rows, frame, _, buttons = self.quit_rows(nested)
                tree = self.quit_tree(rows, frame)
                first = firefox.quit_prompt(rows, frame, tree, PID)
                self.assertIsNotNone(first)
                buttons[-1]["native_path"] += "-replacement"
                self.assertNotEqual(first, firefox.quit_prompt(rows, frame, self.quit_tree(rows, frame), PID))

    def quit_warning(self, rows, buttons):
        button = buttons[-1]
        path = (*button["path"][:-1], button["path"][-1] + 1)
        warning = dict(row("Ask before quitting with Ctrl+Q", "check box", ancestors=button["ancestors"],
                           rect=(40, 150, 260, 30)), path=path, native_path="/synthetic/quit_warning", owner=PID)
        warning["states"].update({"CHECKED", "FOCUSABLE"})
        rows.append(warning)
        return warning

    def test_shutdown_acquisition_reads_both_native_warning_states(self):
        for state in ("CHECKED", "INDETERMINATE"):
            with self.subTest(state=state):
                warning = native_node("check box", "Ask before quitting with Ctrl+Q",
                                      {"VISIBLE", "SHOWING", "ENABLED", "SENSITIVE", "FOCUSABLE", state})
                panel = native_node("panel", "Close window and quit Firefox?", {"VISIBLE", "SHOWING"}, [warning])
                dialog = native_node("dialog", "", {"VISIBLE", "SHOWING"}, [panel])
                frame = native_node("frame", MAIN_ROW[4], {"VISIBLE", "SHOWING"}, [dialog])
                app = native_node("application", "Firefox", {"VISIBLE", "SHOWING"}, [frame])
                desktop = native_node("desktop frame", "Desktop", {"VISIBLE", "SHOWING"}, [app])
                constants = {"STATE_" + name: name for name in {*firefox.STATES, "CHECKED", "INDETERMINATE"}}
                with (patch.multiple(firefox.pyatspi, create=True,
                                     Registry=Mock(getDesktop=Mock(return_value=desktop)), DESKTOP_COORDS=0, **constants),
                      patch.object(firefox, "belongs", side_effect=lambda candidate, expected: candidate == expected),
                      patch.object(firefox, "normalize", side_effect=lambda text: " ".join(text.split())),
                      patch.object(firefox, "get_text", return_value="")):
                    rows = firefox.firefox_tree(PID, read_shutdown_tabs=True)
                acquired, = (item for item in rows if item["role"] == "check box")
                self.assertEqual(acquired["states"] & {"CHECKED", "INDETERMINATE"}, {state})
                original_frame, = (item for item in rows if item["role"] == "frame")
                self.assertIn((acquired["path"], warning.path, PID, "check box", True), original_frame["native_tree"])

    def test_both_native_questions_quit_once_with_or_without_the_unchanged_warning(self):
        for nested in (False, True):
            for preference in (False, True):
                with self.subTest(nested=nested, preference=preference):
                    session = self.closing_session()
                    early = session.closing_surface.return_value
                    rows, frame, _, buttons = self.quit_rows(nested)
                    if preference:
                        warning = self.quit_warning(rows, buttons)
                    after = (rows, frame, self.quit_tree(rows, frame))
                    session.closing_surface.side_effect = [early, early, after, after]
                    session.close()
                    session.request_close.assert_called_once()
                    session.key.assert_called_once_with("Return", "firefox-close-input")
                    self.assertEqual(session.closing_surface.call_count, 4)
                    session.process.wait.assert_called_once()
                    session.require_retired.assert_called_once()
                    self.assertEqual(session.observations[-1], "firefox-closed")
                    if preference:
                        self.assertIn("CHECKED", warning["states"])
                        self.assertNotIn("FOCUSED", warning["states"])

    def test_warning_substitutions_on_either_read_never_confirm_or_change_preference(self):
        for nested in (False, True):
            for stage in ("first", "second"):
                for fault in ("unchecked", "indeterminate", "focused", "disabled", "insensitive",
                              "clipped", "duplicate", "foreign", "wrong label", "editable", "wrong ancestry",
                              "hidden raw-only row", "other interactive"):
                    with self.subTest(nested=nested, stage=stage, fault=fault):
                        session = self.closing_session()
                        early = session.closing_surface.return_value
                        proper, frame, _, buttons = self.quit_rows(nested)
                        self.quit_warning(proper, buttons)
                        good = (proper, frame, self.quit_tree(proper, frame))
                        rows, frame, _, buttons = self.quit_rows(nested)
                        warning = self.quit_warning(rows, buttons)
                        if fault == "unchecked":
                            warning["states"].discard("CHECKED")
                        elif fault == "indeterminate":
                            warning["states"].add("INDETERMINATE")
                        elif fault == "focused":
                            warning["states"].add("FOCUSED")
                        elif fault == "disabled":
                            warning["states"].discard("ENABLED")
                        elif fault == "insensitive":
                            warning["states"].discard("SENSITIVE")
                        elif fault == "clipped":
                            warning["rect"] = (360, 150, 260, 30)
                        elif fault == "duplicate":
                            rows.append(dict(warning, path=(*warning["path"][:-1], warning["path"][-1] + 1),
                                             native_path="/synthetic/duplicate_warning"))
                        elif fault == "foreign":
                            warning["owner"] = PID + 1
                        elif fault == "wrong label":
                            warning["name"] = "Ask before closing tabs"
                        elif fault == "editable":
                            warning["states"].add("EDITABLE")
                        elif fault == "wrong ancestry":
                            warning["ancestors"] = (*warning["ancestors"][:-1], ("panel", "Unrelated question"))
                        elif fault == "hidden raw-only row":
                            warning["states"].difference_update({"VISIBLE", "SHOWING"})
                        elif fault == "other interactive":
                            rows.append(dict(warning, role="entry", path=(*warning["path"][:-1], warning["path"][-1] + 1),
                                             native_path="/synthetic/other_input"))
                        tree = self.quit_tree(rows, frame)
                        if fault == "hidden raw-only row":
                            rows.remove(warning)
                        session.closing_surface.side_effect = [early, early, *([good] if stage == "second" else []),
                                                                (rows, frame, tree)]
                        with self.assertRaises(firefox.CheckFailure) as result:
                            session.close()
                        self.assertRegex(result.exception.reason, r"^firefox-close-(question|choice-[a-z-]+)$")
                        session.request_close.assert_called_once()
                        session.key.assert_not_called()
                        self.assertEqual(session.closing_surface.call_count, 3 if stage == "first" else 4)
                        session.process.wait.assert_not_called()
                        self.assertNotIn("firefox-closed", session.observations)

    def test_changed_warning_between_two_otherwise_valid_questions_never_receives_return(self):
        for nested in (False, True):
            for change in ("handle", "position", "bounds", "removed", "added"):
                with self.subTest(nested=nested, change=change):
                    session = self.closing_session()
                    early = session.closing_surface.return_value
                    first, frame, _, buttons = self.quit_rows(nested)
                    if change != "added":
                        warning = self.quit_warning(first, buttons)
                        if change == "position":
                            first.append(dict(warning, role="section", name="", states={"VISIBLE", "SHOWING"},
                                              native_path="/synthetic/spacing",
                                              path=(*warning["path"][:-1], warning["path"][-1] + 1)))
                    original = (first, frame, self.quit_tree(first, frame))
                    second, frame, _, buttons = self.quit_rows(nested)
                    if change != "removed":
                        warning = self.quit_warning(second, buttons)
                        if change == "handle":
                            warning["native_path"] = "/synthetic/replaced_warning"
                        elif change == "position":
                            second.insert(-1, dict(warning, role="section", name="", states={"VISIBLE", "SHOWING"},
                                                   native_path="/synthetic/spacing"))
                            warning["path"] = (*warning["path"][:-1], warning["path"][-1] + 1)
                        elif change == "bounds":
                            warning["rect"] = (42, 150, 260, 30)
                    later = (second, frame, self.quit_tree(second, frame))
                    session.closing_surface.side_effect = [early, early, original, later]
                    with self.assertRaises(firefox.CheckFailure):
                        session.close()
                    session.request_close.assert_called_once()
                    session.key.assert_not_called()
                    self.assertEqual(session.closing_surface.call_count, 4)
                    session.process.wait.assert_not_called()

    def acquisition_selected_tab(self, frame, index):
        tab = dict(row(firefox.TITLE, "page tab", ancestors=(*frame["ancestors"], ("frame", frame["name"]))),
                   path=(*frame["path"], index), native_path="/synthetic/selected_tab", owner=PID)
        tab["states"].add("SELECTED")
        return tab

    def before_acquired_quit(self, session):
        # The tab already exists before the native quit dialog opens.
        rows, frame, _, _ = self.quit_rows()
        app = rows[0]
        tab = self.acquisition_selected_tab(frame, 0)
        rows = [app, frame, tab]
        selected = (tab["native_path"], tab["owner"], tab["role"])
        tree = firefox.NativeMenuTree(self.quit_tree(rows, frame).nodes, selected)
        session.preopen_tree = tree
        # These tests mock closing_surface, including the final pre-quit join.
        session.quit_tab_states = {selected: frozenset(tab["states"] & {"VISIBLE", "SHOWING", "SELECTED"})}
        return rows, frame, tree

    def acquire_quit_with_extra_content(self, nested, role, *, visible, editable):
        fixture, frame, _, buttons = self.quit_rows(nested)
        warning = self.quit_warning(fixture, buttons)
        extra = dict(row("Additional dialog text", role, ancestors=warning["ancestors"],
                         visible=visible, rect=(40, 185, 260, 14)),
                     path=(*warning["path"][:-1], warning["path"][-1] + 1),
                     native_path="/synthetic/extra_dialog_content", owner=PID)
        if not visible:
            extra["states"].discard("VISIBLE")
        if editable:
            extra["states"].update({"EDITABLE", "FOCUSABLE"})
        panel = next(item for item in fixture if item["path"] == warning["path"][:-1])
        panel["states"].add("FOCUSABLE")
        tab = self.acquisition_selected_tab(frame, 1)
        fixture.extend((extra, tab))
        nodes = {}
        for item in reversed(sorted(fixture, key=lambda item: item["path"])):
            path = item["path"]
            children = [nodes[child] for child in sorted(nodes) if child[:-1] == path]
            obj = native_node(item["role"], item["name"], item["states"], children, owner=item["owner"])
            obj.path = item["native_path"]
            obj.fixture_text = item["text"]
            obj.fixture_rect = item["rect"]
            nodes[path] = obj
        desktop = native_node("desktop frame", "Desktop", {"VISIBLE", "SHOWING"}, [nodes[(0,)]])
        constants = {"STATE_" + name: name for name in {*firefox.STATES, "CHECKED", "INDETERMINATE"}}
        with (patch.multiple(firefox.pyatspi, create=True,
                             Registry=Mock(getDesktop=Mock(return_value=desktop)), DESKTOP_COORDS=0, **constants),
              patch.object(firefox, "belongs", side_effect=lambda candidate, expected: candidate == expected),
              patch.object(firefox, "normalize", side_effect=lambda text: " ".join(text.split())),
              patch.object(firefox, "get_text", side_effect=lambda node: node.fixture_text),
              patch.object(firefox, "component_bounds", side_effect=lambda node: node.fixture_rect)):
            rows = firefox.firefox_tree(PID, read_shutdown_tabs=True)
        app, = (item for item in rows if item["role"] == "application")
        frame, = (item for item in rows if item["role"] == "frame")
        context = (app["registration"], firefox.native_identity(app), firefox.native_identity(frame), frame["caption"])
        tree = firefox.native_menu_tree(rows, context, PID, "firefox-close-after-native-topology")
        acquired = [item for item in rows if item["native_path"] == extra["native_path"]]
        self.assertEqual(len(acquired), int(visible))
        if visible and editable:
            self.assertTrue({"EDITABLE", "FOCUSABLE"} <= acquired[0]["states"])
        self.assertIn((extra["path"], (extra["native_path"], PID, role), visible), tree.nodes)
        return rows, frame, tree

    def test_quit_acquisition_and_decision_keep_passive_dialog_content(self):
        for nested in (False, True):
            for visible in (False, True):
                with self.subTest(nested=nested, visible=visible):
                    session = self.closing_session()
                    early = self.before_acquired_quit(session)
                    genuine = self.acquire_quit_with_extra_content(nested, "text", visible=visible, editable=False)
                    session.closing_surface.side_effect = [early, early, genuine, genuine]
                    session.close()
                    session.request_close.assert_called_once()
                    session.key.assert_called_once_with("Return", "firefox-close-input")
                    session.require_retired.assert_called_once()

    def test_quit_acquisition_and_decision_refuse_visible_or_hidden_editable_descendants(self):
        for nested in (False, True):
            for stage in ("first", "second"):
                for visible in (False, True):
                    for role in ("text", "password text"):
                        with self.subTest(nested=nested, stage=stage, visible=visible, role=role):
                            session = self.closing_session()
                            early = self.before_acquired_quit(session)
                            genuine = self.acquire_quit_with_extra_content(nested, "text", visible=visible, editable=False)
                            invalid = self.acquire_quit_with_extra_content(nested, role, visible=visible, editable=True)
                            # Supply a spare sample to expose an unintended pre-Return reread or acceptance.
                            session.closing_surface.side_effect = [early, early,
                                *([genuine] if stage == "second" else []), invalid, invalid]
                            with self.failure(f"firefox-close-choice-{stage}-inventory"):
                                session.close()
                            self.assertEqual(session.closing_surface.call_count, 3 if stage == "first" else 4)
                            session.request_close.assert_called_once()
                            session.key.assert_not_called()
                            session.process.wait.assert_not_called()
                            session.require_retired.assert_not_called()
                            self.assertNotIn("firefox-closed", session.observations)

    def test_close_refuses_wrong_question_and_inexact_choices(self):
        for change, reason in (
                ("question", "firefox-close-question"), ("foreign", "firefox-close-question"),
                ("order", "firefox-close-choice-first-order"), ("hidden", "firefox-close-choice-first-missing"),
                ("disabled", "firefox-close-choice-first-enabled"), ("focus", "firefox-close-choice-first-focus")):
            with self.subTest(change=change):
                rows, frame, message, buttons = self.quit_rows(nested=True)
                if change == "question":
                    message["text"] = "Discard this fixture?"
                elif change == "foreign":
                    message["owner"] = PID + 1
                elif change == "order":
                    buttons[0]["name"], buttons[1]["name"] = buttons[1]["name"], buttons[0]["name"]
                elif change == "hidden":
                    buttons[1]["states"].remove("SHOWING")
                    tree = self.quit_tree(rows, frame)
                    rows.remove(buttons[1])
                elif change == "disabled":
                    buttons[1]["states"].remove("ENABLED")
                else:
                    buttons[0]["states"].add("FOCUSED")
                tree = tree if change == "hidden" else self.quit_tree(rows, frame)
                with self.failure(reason):
                    firefox.quit_prompt(rows, frame, tree, PID)

    def closing_session(self):
        session = firefox.FirefoxSession(Path("firefox"), Path("listing.xpi"))
        session.send_started = True
        session.observations = list(firefox.FIREFOX_STEPS[:-1])
        session.handoff_started = session.handoff_complete = True
        session.process = Mock(pid=PID)
        session.process.poll.return_value = None
        session.process.wait.return_value = 0
        session.window = MAIN
        session.load_binding = (session.load_principal(),)
        session.activate = Mock()
        session.close_generation = Mock()
        session.key = Mock()
        session.close_panel = Mock(return_value=None)
        session.close_grace = Mock(return_value=None)
        session.request_close = Mock()
        session.require_retired = Mock()
        rows, frame, _, _ = self.quit_rows()
        session.preopen_tree = self.quit_tree(rows, frame)
        session.closing_surface = Mock(return_value=(rows, frame, session.preopen_tree))
        return session

    def test_close_direct_exit_and_tree_loss_never_answer_a_question(self):
        for disappearing in (False, True):
            with self.subTest(disappearing=disappearing):
                session = self.closing_session()
                if disappearing:
                    session.closing_surface.side_effect = [(None, None, None), (None, None, None), firefox.FirefoxTreeIncomplete()]
                else:
                    session.process.poll.return_value = 0
                session.close()
                session.request_close.assert_called_once()
                session.key.assert_not_called()
                session.require_retired.assert_called_once_with()
                self.assertEqual(session.observations, list(firefox.FIREFOX_STEPS))
                with self.failure("firefox-close-browser"):
                    session.close()
                session.request_close.assert_called_once()
                session.key.assert_not_called()

    def test_close_process_grace_precedes_any_post_request_accessibility(self):
        for exits in (True, False):
            with self.subTest(exits=exits):
                session = self.closing_session()
                session.close_grace = types.MethodType(firefox.FirefoxSession.close_grace, session)
                calls = Mock()
                calls.attach_mock(session.key, "key")
                calls.attach_mock(session.request_close, "request_close")
                calls.attach_mock(session.closing_surface, "surface")
                calls.attach_mock(session.process.wait, "wait")
                if not exits:
                    session.process.wait.side_effect = [firefox.subprocess.TimeoutExpired("Firefox", 2), 0]
                with patch.object(firefox.time, "monotonic", return_value=100):
                    session.close()
                self.assertEqual(calls.mock_calls[:4], [
                    call.surface(verify_tabs=True), call.surface(bind_tabs=True),
                    call.request_close(120), call.wait(timeout=2)])
                if exits:
                    self.assertEqual(len(calls.mock_calls), 4)
                else:
                    self.assertEqual(calls.mock_calls[4:], [
                        call.surface(after_request=True, allow_unselected=True),
                        call.surface(after_request=True), call.key("Return", "firefox-close-input"),
                        call.wait(timeout=20)])
                session.require_retired.assert_called_once_with()

    def test_window_close_dispatch_rechecks_original_client_and_remaining_allowance(self):
        for fault in ("none", "generation", "owner", "window", "additional", "active", "keyboard",
                      "expired", "expires during recheck", "command failure", "command timeout"):
            with self.subTest(fault=fault):
                session = self.closing_session()
                session.request_close = types.MethodType(firefox.FirefoxSession.request_close, session)
                target = int(MAIN, 16)
                session.owned_windows = Mock(return_value=[MAIN_ROW])
                session.x_focus = Mock(return_value=(target, target))
                if fault == "generation":
                    session.close_generation.side_effect = CheckFailure("firefox-close-before-generation")
                elif fault == "owner":
                    session.owned_windows.return_value = [[*MAIN_ROW[:2], str(PID + 1), *MAIN_ROW[3:]]]
                elif fault == "window":
                    session.owned_windows.return_value = [[PICKER, *MAIN_ROW[1:]]]
                elif fault == "additional":
                    session.owned_windows.return_value = [MAIN_ROW, [PICKER, *MAIN_ROW[1:]]]
                elif fault == "active":
                    session.x_focus.return_value = (target + 1, target)
                elif fault == "keyboard":
                    session.x_focus.return_value = (target, target + 1)

                now = 120 if fault == "expired" else 118

                def expires():
                    nonlocal now
                    now = 120
                    return target, target

                if fault == "expires during recheck":
                    session.x_focus.side_effect = lambda _: expires()
                command_failure = {
                    "command failure": firefox.subprocess.CalledProcessError(1, ["private-test-command"]),
                    "command timeout": firefox.subprocess.TimeoutExpired("private-test-command", 2),
                }.get(fault)
                with (patch.object(firefox.time, "monotonic", side_effect=lambda: now),
                      patch.object(firefox.subprocess, "run", side_effect=command_failure,
                                   return_value=firefox.subprocess.CompletedProcess([], 0)) as request,
                      patch.object(firefox, "input_command") as fallback):
                    if fault == "none":
                        session.request_close(120)
                    else:
                        with self.assertRaisesRegex(CheckFailure, r"^firefox-close-(?:before-generation|before-window-focus|input|deadline)$"):
                            session.request_close(120)
                if fault in ("none", "command failure", "command timeout"):
                    request.assert_called_once()
                    self.assertEqual(tuple(request.call_args.args[0]), ("wmctrl", "-ic", MAIN))
                    self.assertGreater(request.call_args.kwargs["timeout"], 0)
                    self.assertLessEqual(request.call_args.kwargs["timeout"], 2)
                    output = request.call_args.kwargs
                    self.assertTrue(output.get("capture_output") or
                                    (output.get("stdout") == output.get("stderr") == firefox.subprocess.DEVNULL))
                    session.close_generation.assert_called()
                    session.owned_windows.assert_called()
                    session.x_focus.assert_called()
                else:
                    request.assert_not_called()
                fallback.assert_not_called()
                session.activate.assert_not_called()
                session.key.assert_not_called()
                session.process.wait.assert_not_called()

    def test_close_dispatch_consumes_the_same_exit_allowance(self):
        session = self.closing_session()
        session.close_grace = types.MethodType(firefox.FirefoxSession.close_grace, session)
        now = 100

        def dispatch(deadline):
            nonlocal now
            self.assertEqual(deadline, 120)
            now = 119

        session.request_close.side_effect = dispatch
        with patch.object(firefox.time, "monotonic", side_effect=lambda: now):
            session.close()
        session.process.wait.assert_called_once_with(timeout=1)
        session.request_close.assert_called_once_with(120)
        self.assertEqual(session.closing_surface.call_count, 2)
        session.key.assert_not_called()
        session.require_retired.assert_called_once()

    def test_failed_close_request_stops_without_another_read_input_or_attempt(self):
        session = self.closing_session()
        session.request_close.side_effect = CheckFailure("firefox-close-input")
        with self.failure("firefox-close-input"):
            session.close()
        with self.failure("firefox-close-browser"):
            session.close()
        self.assertEqual(session.closing_surface.call_count, 2)
        session.request_close.assert_called_once()
        session.activate.assert_called_once()
        session.close_grace.assert_not_called()
        session.process.wait.assert_not_called()
        session.require_retired.assert_not_called()
        session.key.assert_not_called()

    def test_close_process_grace_never_extends_the_exit_deadline(self):
        session = self.closing_session()
        session.close_grace = types.MethodType(firefox.FirefoxSession.close_grace, session)
        with patch.object(firefox.time, "monotonic", return_value=119):
            self.assertEqual(session.close_grace(120), 0)
        session.process.wait.assert_called_once_with(timeout=1)

    def test_close_only_answers_one_stable_prompt_after_the_panel_is_gone(self):
        for nested in (False, True):
            with self.subTest(nested=nested):
                session = self.closing_session()
                rows, frame, _, _ = self.quit_rows(nested)
                session.closing_surface.return_value = (rows, frame, self.quit_tree(rows, frame))
                session.close()
                session.request_close.assert_called_once()
                session.key.assert_called_once_with("Return", "firefox-close-input")
                self.assertEqual(session.closing_surface.call_count, 4)
                session.process.wait.assert_called_once()

    def test_close_reports_the_first_refused_choice_on_either_read_without_return(self):
        for stage in ("first", "second"):
            for detail in ("missing", "additional", "names", "order", "ancestry", "visibility",
                           "enabled", "position", "inventory", "focus", "focusable"):
                with self.subTest(stage=stage, detail=detail):
                    session = self.closing_session()
                    original = session.closing_surface.return_value
                    rows, frame, question, buttons = self.quit_rows()
                    cancel, quit_button = buttons
                    if detail == "missing":
                        rows.remove(cancel)
                    elif detail == "additional":
                        path = (*cancel["path"][:-1], 10)
                        rows.append(dict(cancel, path=path, native_path="/unexpected", name="Unexpected choice"))
                    elif detail == "names":
                        cancel["name"] = "Unexpected choice"
                    elif detail == "order":
                        cancel["name"], quit_button["name"] = quit_button["name"], cancel["name"]
                    elif detail == "ancestry":
                        cancel["ancestors"] = (*cancel["ancestors"][:-1], ("panel", "Other panel"))
                        cancel["states"].discard("ENABLED")
                    elif detail == "visibility":
                        cancel["states"].discard("SHOWING")
                    elif detail == "enabled":
                        cancel["states"].discard("ENABLED")
                    elif detail == "position":
                        question["path"] = (*question["path"][:-1], 10)
                    elif detail == "inventory":
                        path = (*quit_button["path"][:-1], 11)
                        rows.append(dict(cancel, path=path, native_path="/unexpected", role="entry"))
                    elif detail == "focus":
                        cancel["states"].add("FOCUSED")
                    else:
                        quit_button["states"].discard("FOCUSABLE")
                    broken = (rows, frame, self.quit_tree(rows, frame))
                    session.closing_surface.side_effect = [original, original, *([original] if stage == "second" else []), broken]
                    with self.failure(f"firefox-close-choice-{stage}-{detail}"):
                        session.close()
                    self.assertEqual(session.closing_surface.call_count, 3 if stage == "first" else 4)
                    session.request_close.assert_called_once()
                    session.key.assert_not_called()
                    session.process.wait.assert_not_called()
                    session.require_retired.assert_not_called()

    def test_close_refuses_replaced_prompt_then_never_retries_input(self):
        session = self.closing_session()
        original = session.closing_surface.return_value
        rows, frame, _, buttons = self.quit_rows()
        buttons[-1]["native_path"] += "-replacement"
        session.closing_surface.side_effect = [original, original, original, (rows, frame, self.quit_tree(rows, frame))]
        with self.failure("firefox-close-question"):
            session.close()
        with self.failure("firefox-close-browser"):
            session.close()
        session.request_close.assert_called_once()
        session.key.assert_not_called()
        session.require_retired.assert_not_called()

    def test_already_dismissed_requires_two_panel_free_observations(self):
        session = self.closing_session()
        session.close_panel.side_effect = [None, "replacement"]
        with self.failure("firefox-close-before-panel-reappearance"):
            session.close()
        session.key.assert_not_called()

    def test_receipt_identity_ignores_traversal_positions_but_binds_native_ancestors(self):
        def sample(offset, owner_branch):
            frame = {"path": (offset,), "native_tree": (
                ((offset,), "/frame", PID, "frame", True),
                ((offset, 2), owner_branch, PID, "panel", True),
                ((offset, 2, 3), "/receipt", PID, "document web", True),
            )}
            root = {"path": (offset, 2, 3), "native_path": "/receipt", "owner": PID}
            return firefox.receipt_branch(root, frame, PID)
        original = sample(0, "/panel")
        self.assertEqual(original, sample(1, "/panel"))
        self.assertNotEqual(original, sample(1, "/replacement"))

    def test_close_rechecks_panel_absence_before_requesting_exit(self):
        session = self.closing_session()
        session.close_panel.side_effect = ["reappeared"]
        with self.failure("firefox-close-before-panel-reappearance"):
            session.close()
        session.key.assert_not_called()
        session.closing_surface.assert_called_once()
        session.request_close.assert_not_called()

    def closing_actor(self):
        session = self.closing_session()
        session.closing_surface = types.MethodType(firefox.FirefoxSession.closing_surface, session)
        session.owned_windows = Mock(return_value=[MAIN_ROW])
        session.x_focus = Mock(return_value=(int(MAIN, 16), int(MAIN, 16)))
        session.window_viewport = Mock(return_value=VIEW)

        def rows_at(index):
            app, frame = native_permission()[:2]
            app.update(path=(index,), raw_application_name="Firefox Test Edition")
            frame.update(path=(index, 0), rect=VIEW)
            parents = (*frame["ancestors"], ("frame", frame["name"]))
            tab = dict(row(firefox.TITLE, "page tab", ancestors=parents),
                       path=(index, 0, 0), native_path="/fixture-tab", owner=PID)
            tab["states"].add("SELECTED")
            frame["native_tree"] = (
                (frame["path"], frame["native_path"], PID, "frame", True),
                (tab["path"], tab["native_path"], PID, "page tab", True),
                ((index, 0, 1), "/hidden-tab", PID, "page tab", False),
            )
            return self.current_close_tabs([app, frame, tab])

        original = rows_at(1)
        context = firefox.permission_context(original, PID)
        session.preopen_notification = (context, None)
        session.preopen_application_name = original[0]["raw_application_name"]
        session.preopen_tree = firefox.native_menu_tree(original, context, PID, "test-setup")
        return session, rows_at

    def without_selected_fixture(self, rows, *, remove=False):
        _, frame, tab, hidden_tab = rows
        tab["states"].remove("SELECTED")
        root, _, hidden = frame["native_tree"]
        if remove:
            hidden_tab["path"] = tab["path"]
            frame["native_tree"] = (root, (hidden_tab["path"], *hidden[1:]))
            rows.remove(tab)
        return rows

    def test_close_never_requests_exit_without_a_selected_fixture(self):
        session, rows_at = self.closing_actor()
        session.snapshot = Mock(return_value=self.without_selected_fixture(rows_at(0)))
        with self.failure("firefox-close-before-tab-selection"):
            session.close()
        session.key.assert_not_called()
        session.process.wait.assert_not_called()

    def test_close_waits_after_unambiguous_loss_without_another_query_or_key(self):
        for remove in (False, True):
            for outcome, reason in ((0, None), (1, "firefox-close-exit"),
                                    (firefox.subprocess.TimeoutExpired("Firefox", 20),
                                     "firefox-close-after-tab-selection"),
                                    (0, "firefox-retirement")):
                with self.subTest(remove=remove, reason=reason):
                    session, rows_at = self.closing_actor()
                    lost = self.without_selected_fixture(rows_at(0), remove=remove)
                    session.snapshot = Mock(side_effect=[rows_at(0), rows_at(0), lost])
                    session.process.wait.side_effect = [outcome]
                    if reason == "firefox-retirement":
                        session.require_retired.side_effect = CheckFailure(reason)
                    if reason is None:
                        session.close()
                    else:
                        expected = ("firefox-close-after-tab-retirement-timeout"
                                    if remove and reason == "firefox-close-after-tab-selection" else reason)
                        with self.failure(expected):
                            session.close()
                    self.assertEqual(session.snapshot.call_count, 3)
                    session.request_close.assert_called_once()
                    session.key.assert_not_called()
                    session.process.wait.assert_called_once()
                    self.assertEqual("firefox-closed" in session.observations, reason is None)

    def retiring_tab_rows(self, rows, survivors):
        _, frame, tab, other = rows
        root, selected, hidden = frame["native_tree"]
        nodes = [root]
        if "selected" in survivors:
            nodes.append(selected)
        else:
            rows.remove(tab)
        if "hidden" in survivors:
            path = (*frame["path"], len(nodes) - 1)
            other["path"] = path
            nodes.append((path, *hidden[1:]))
        else:
            rows.remove(other)
        frame["native_tree"] = tuple(nodes)
        return rows

    def test_close_waits_for_retiring_tabs_with_or_without_the_original_selection(self):
        for survivors in (("selected",), ("hidden",), ()):
            timeout_reason = "firefox-close-after-tab-retirement-timeout"
            for outcome, reason in ((0, None), (1, "firefox-close-exit"),
                                    (firefox.subprocess.TimeoutExpired("Firefox", 20),
                                     timeout_reason),
                                    (0, "firefox-retirement")):
                with self.subTest(survivors=survivors, reason=reason):
                    session, rows_at = self.closing_actor()
                    retiring = self.retiring_tab_rows(rows_at(0), survivors)
                    session.snapshot = Mock(side_effect=[rows_at(0), rows_at(0), retiring])
                    session.process.wait.side_effect = [outcome]
                    if reason == "firefox-retirement":
                        session.require_retired.side_effect = CheckFailure(reason)
                    if reason is None:
                        session.close()
                    else:
                        with self.failure(reason):
                            session.close()
                    self.assertEqual(session.snapshot.call_count, 3)
                    session.request_close.assert_called_once()
                    session.key.assert_not_called()
                    session.process.wait.assert_called_once()
                    self.assertEqual("firefox-closed" in session.observations, reason is None)

    def current_close_tabs(self, rows, *, visible=False):
        frame, selected = rows[1:3]
        rows = rows[:3]
        hidden_path, address, owner, role, _ = frame["native_tree"][2]
        other = dict(row("Another tab", role, ancestors=selected["ancestors"], visible=visible),
                     path=hidden_path, native_path=address, owner=owner)
        frame["native_tree"] = (*frame["native_tree"][:2], (hidden_path, address, owner, role, visible))
        return [*rows, other]

    def test_last_prequit_join_accounts_for_hidden_rows_and_anchors_retirement_visibility(self):
        for fault in ("none", "missing final row", "changed after quit", "retirement timeout"):
            with self.subTest(fault=fault):
                session, rows_at = self.closing_actor()
                early = self.current_close_tabs(rows_at(0))
                final = self.current_close_tabs(rows_at(0), visible=True)
                retiring = self.retiring_tab_rows(rows_at(0), ("hidden",))
                if fault != "changed after quit":
                    retiring[-1]["states"].add("SHOWING")
                    retiring[1]["native_tree"] = (retiring[1]["native_tree"][0],
                                                   (*retiring[1]["native_tree"][1][:-1], True))
                reasons = {"missing final row": "before-tab-row", "changed after quit": "after-tab-visibility",
                           "retirement timeout": "after-tab-retirement-timeout"}
                if fault == "missing final row":
                    final.pop()
                if fault == "retirement timeout":
                    session.process.wait.side_effect = firefox.subprocess.TimeoutExpired("Firefox", 20)
                session.snapshot = Mock(side_effect=[early, final, retiring])
                if fault == "none":
                    session.close()
                    self.assertIn("firefox-closed", session.observations)
                    session.require_retired.assert_called_once_with()
                else:
                    with self.failure("firefox-close-" + reasons[fault]):
                        session.close()
                    self.assertNotIn("firefox-closed", session.observations)
                    session.require_retired.assert_not_called()
                if fault == "missing final row":
                    session.key.assert_not_called()
                    self.assertEqual(session.snapshot.call_count, 2)
                else:
                    session.request_close.assert_called_once()
                    session.key.assert_not_called()
                    self.assertEqual(session.snapshot.call_count, 3)
                if fault in ("none", "retirement timeout"):
                    session.process.wait.assert_called_once()
                else:
                    session.process.wait.assert_not_called()

    def test_quit_question_reads_keep_every_exact_tab_from_the_last_prequit_inventory(self):
        for fault in ("none", "first visibility", "second visibility", "first reduced", "second reduced"):
            with self.subTest(fault=fault):
                session, rows_at = self.closing_actor()
                original, question_frame, _, _ = self.quit_rows()
                prompt = original[2:]
                prompt_nodes = self.quit_tree(original, question_frame).nodes[1:]

                def question(which):
                    if fault == which + " reduced":
                        rows = self.retiring_tab_rows(rows_at(0), ("selected",))
                    else:
                        rows = self.current_close_tabs(rows_at(0), visible=fault != which + " visibility")
                    frame = rows[1]
                    index = len(frame["native_tree"]) - 1
                    children = [dict(item, path=(*item["path"][:2], index, *item["path"][3:]))
                                for item in prompt]
                    frame["native_tree"] += tuple((item["path"], *identity, visible)
                                                 for item, (_, identity, visible) in zip(children, prompt_nodes))
                    return rows + children

                before = self.current_close_tabs(rows_at(0), visible=True)
                session.snapshot = Mock(side_effect=[before, before, question("first"), question("second")])
                if fault == "none":
                    session.close()
                    session.request_close.assert_called_once()
                    session.key.assert_called_once_with("Return", "firefox-close-input")
                    session.process.wait.assert_called_once()
                    session.require_retired.assert_called_once_with()
                else:
                    reason = ("after-tab-second-inventory" if fault.startswith("second") else
                              "after-tab-reduced-visible-showing" if fault == "first reduced" else "after-tab-visibility")
                    with self.failure("firefox-close-" + reason):
                        session.close()
                    session.request_close.assert_called_once()
                    session.key.assert_not_called()
                    session.process.wait.assert_not_called()
                    session.require_retired.assert_not_called()
                self.assertEqual(session.snapshot.call_count, 3 if fault.startswith("first") else 4)

    def close_rows_with_quit_warning(self, rows, *, replacement_warning=False):
        warning, warning_frame, _, buttons = self.quit_rows()
        if replacement_warning:
            buttons[-1]["native_path"] += "-replacement"
        frame = rows[1]
        index = len(frame["native_tree"]) - 1
        children = [dict(item, path=(*item["path"][:2], index, *item["path"][3:]))
                    for item in warning[2:]]
        frame["native_tree"] += tuple(
            (item["path"], *identity, visible)
            for item, (_, identity, visible) in zip(children, self.quit_tree(warning, warning_frame).nodes[1:])
        )
        return rows + children

    def test_close_can_confirm_unchanged_warning_with_original_selection_and_hidden_omission(self):
        session, rows_at = self.closing_actor()
        before = rows_at(0)
        before[-1]["states"].difference_update({"VISIBLE", "SHOWING", "SELECTED"})
        warnings = [self.close_rows_with_quit_warning(self.retiring_tab_rows(rows_at(0), ("selected",)))
                    for _ in range(2)]
        session.snapshot = Mock(side_effect=[before, before, *warnings])

        session.close()

        self.assertEqual(session.snapshot.call_count, 4)
        session.request_close.assert_called_once()
        session.key.assert_called_once_with("Return", "firefox-close-input")
        session.process.wait.assert_called_once()
        session.require_retired.assert_called_once_with()
        self.assertIn("firefox-closed", session.observations)

    def test_close_refuses_reduced_warning_with_unproved_hidden_omission_or_selection(self):
        for fault, detail in (("visible", "visible-showing"), ("visible only", "visible"),
                              ("showing only", "showing"), ("unselected", "unselected"),
                              ("selected tab missing", "unselected")):
            with self.subTest(fault=fault):
                session, rows_at = self.closing_actor()
                before = self.current_close_tabs(rows_at(0), visible=fault == "visible")
                before[-1]["states"].difference_update({"VISIBLE", "SHOWING", "SELECTED"})
                before[-1]["states"].update({"visible": {"VISIBLE", "SHOWING"}, "visible only": {"VISIBLE"},
                                              "showing only": {"SHOWING"}}.get(fault, set()))
                survivors = ("hidden",) if fault == "selected tab missing" else ("selected",)
                rows = self.retiring_tab_rows(rows_at(0), survivors)
                if fault == "unselected":
                    rows[-1]["states"].remove("SELECTED")
                warning = self.close_rows_with_quit_warning(rows)
                session.snapshot = Mock(side_effect=[before, before, warning])

                with self.failure("firefox-close-after-tab-reduced-" + detail):
                    session.close()

                self.assertEqual(session.snapshot.call_count, 3)
                session.request_close.assert_called_once()
                session.key.assert_not_called()
                session.process.wait.assert_not_called()
                session.require_retired.assert_not_called()

    def test_reduced_quit_decision_uses_held_flags_independent_of_omission_order(self):
        original = ("/fixture", PID, "page tab")
        first = ("/first", PID, "page tab")
        second = ("/second", PID, "page tab")
        for flags, detail in (
            (((), ()), None),
            ((("VISIBLE",), ()), "visible"),
            (((), ("SHOWING",)), "showing"),
            ((("VISIBLE",), ("SHOWING",)), "visible-showing"),
            ((("VISIBLE", "SHOWING"), ("SELECTED",)), "selected"),
        ):
            retained = dict(zip((first, second), map(frozenset, flags), strict=True))
            for omitted in ((first, second), (second, first)):
                with self.subTest(flags=flags, omitted=omitted):
                    reason = firefox.reduced_quit_refusal(original, original, omitted, retained)
                    self.assertEqual(reason, None if detail is None else "firefox-close-after-tab-reduced-" + detail)

    def test_reduced_quit_decision_prioritizes_selection_then_missing_or_inconsistent_evidence(self):
        original = ("/fixture", PID, "page tab")
        first = ("/first", PID, "page tab")
        second = ("/second", PID, "page tab")
        protected = {first: frozenset({"SELECTED", "VISIBLE", "SHOWING"})}
        for selection, detail in ((None, "unselected"), (first, "changed"), (original, "question")):
            for retained in (protected, {**protected, second: frozenset({"FOCUSED"})}):
                for omitted in ((first, second), (second, first)):
                    with self.subTest(selection=selection, retained=retained, omitted=omitted):
                        self.assertEqual(
                            firefox.reduced_quit_refusal(original, selection, omitted, retained),
                            "firefox-close-after-tab-reduced-" + detail,
                        )

    def test_close_refuses_changed_reduced_inventory_or_warning_on_second_read(self):
        for fault, reason in (("reappeared", "firefox-close-after-tab-second-inventory"),
                              ("further loss", "firefox-close-after-tab-second-inventory"),
                              ("warning replaced", firefox.CLOSE_QUESTION)):
            with self.subTest(fault=fault):
                session, rows_at = self.closing_actor()
                before = rows_at(0)
                before[-1]["states"].difference_update({"VISIBLE", "SHOWING", "SELECTED"})
                first = self.close_rows_with_quit_warning(self.retiring_tab_rows(rows_at(0), ("selected",)))
                second = rows_at(0)
                if fault != "reappeared":
                    self.retiring_tab_rows(second, () if fault == "further loss" else ("selected",))
                second = self.close_rows_with_quit_warning(second, replacement_warning=fault == "warning replaced")
                session.snapshot = Mock(side_effect=[before, before, first, second])

                with self.failure(reason):
                    session.close()

                self.assertEqual(session.snapshot.call_count, 4)
                session.request_close.assert_called_once()
                session.key.assert_not_called()
                session.process.wait.assert_not_called()
                session.require_retired.assert_not_called()

    def test_quit_question_reads_preserve_individual_visibility_flags_on_each_survivor(self):
        for reduced in (False, True):
            for change in (None, "first", "second"):
                with self.subTest(reduced=reduced, change=change):
                    session, rows_at = self.closing_actor()

                    def tabs(*, omit=False, changed=False):
                        rows = rows_at(0)
                        rows[-1]["states"].difference_update({"VISIBLE", "SHOWING", "SELECTED"})
                        if omit:
                            self.retiring_tab_rows(rows, ("selected",))
                        frame, selected = rows[1:3]
                        path = (*frame["path"], len(rows) - 2)
                        other = dict(row("Surviving background", "page tab", ancestors=selected["ancestors"],
                                         visible=False), path=path, native_path="/surviving-background", owner=PID)
                        if changed:
                            other["states"].remove("VISIBLE")
                        rows.append(other)
                        frame["native_tree"] += ((path, other["native_path"], PID, other["role"], False),)
                        return rows

                    before = tabs()
                    context = firefox.permission_context(before, PID)
                    session.preopen_tree = firefox.native_menu_tree(before, context, PID, "test-setup")
                    first = self.close_rows_with_quit_warning(tabs(omit=reduced, changed=change == "first"))
                    second = self.close_rows_with_quit_warning(tabs(omit=reduced, changed=change is not None))
                    session.snapshot = Mock(side_effect=[before, before, first, second])

                    if change is None:
                        session.close()
                        session.request_close.assert_called_once()
                        session.key.assert_called_once_with("Return", "firefox-close-input")
                        session.require_retired.assert_called_once_with()
                    else:
                        reason = ("firefox-close-after-tab-visibility" if change == "first"
                                  else "firefox-close-after-tab-second-inventory")
                        with self.failure(reason):
                            session.close()
                        session.request_close.assert_called_once()
                        session.key.assert_not_called()
                        session.process.wait.assert_not_called()
                        session.require_retired.assert_not_called()
                    self.assertEqual(session.snapshot.call_count, 3 if change == "first" else 4)

    def test_close_rejects_retiring_subset_before_quit_or_at_either_question_read(self):
        for phase in ("before", "first-question", "second-question"):
            with self.subTest(phase=phase):
                session, rows_at = self.closing_actor()
                question_rows, question_frame, _, _ = self.quit_rows()
                prompt = question_rows[2:]
                prompt_nodes = self.quit_tree(question_rows, question_frame).nodes[1:]

                def question(retiring):
                    rows = rows_at(0)
                    if retiring:
                        self.retiring_tab_rows(rows, ("selected",))
                    frame = rows[1]
                    index = len(frame["native_tree"]) - 1
                    items = [dict(item, path=(*item["path"][:2], index, *item["path"][3:]))
                             for item in prompt]
                    frame["native_tree"] += tuple((item["path"], *identity, visible)
                                                 for item, (_, identity, visible) in zip(items, prompt_nodes))
                    return rows + items

                if phase == "before":
                    samples = [self.retiring_tab_rows(rows_at(0), ("selected",))]
                else:
                    samples = [rows_at(0), rows_at(0)]
                    if phase == "second-question":
                        samples.append(question(False))
                    samples.append(question(True))
                session.snapshot = Mock(side_effect=samples)
                reason = {"before": "before-tab-inventory", "first-question": "after-tab-reduced-visible",
                          "second-question": "after-tab-second-inventory"}[phase]
                with self.failure(f"firefox-close-{reason}"):
                    session.close()
                if phase == "before":
                    session.key.assert_not_called()
                else:
                    session.request_close.assert_called_once()
                    session.key.assert_not_called()
                session.process.wait.assert_not_called()
                self.assertEqual(session.snapshot.call_count, len(samples))

    def test_close_rejects_unproved_retained_rows_or_new_surfaces_during_retirement(self):
        for change, reason in (("visibility", "after-tab-visibility"), ("missing-row", "after-tab-row"),
                               ("foreign-row", "after-native-topology"), ("replacement", "after-tab-set"),
                               ("hidden-extra", "after-tab-set"), ("hidden-dialog", "question"),
                               ("clipped-dialog", "question"), ("pending", "question")):
            with self.subTest(change=change):
                session, rows_at = self.closing_actor()
                rows = self.retiring_tab_rows(rows_at(0), ("hidden",))
                _, frame, other = rows
                root, hidden = frame["native_tree"]
                if change == "visibility":
                    other["states"].add("SHOWING")
                    frame["native_tree"] = (root, (*hidden[:-1], True))
                elif change == "missing-row":
                    rows.remove(other)
                elif change == "foreign-row":
                    other["native_path"] = "/foreign"
                elif change == "replacement":
                    other["native_path"] = "/replacement"
                    frame["native_tree"] = (root, (hidden[0], "/replacement", *hidden[2:]))
                elif change == "hidden-extra":
                    extra = dict(other, path=(0, 0, 1), native_path="/extra")
                    rows.append(extra)
                    frame["native_tree"] += ((extra["path"], extra["native_path"], PID, "page tab", False),)
                elif change == "hidden-dialog":
                    frame["native_tree"] += (((0, 0, 1), "/dialog", PID, "dialog", False),)
                else:
                    role = "dialog" if change == "clipped-dialog" else "notification"
                    surface = dict(row("", role, ancestors=other["ancestors"], rect=(-100, 10, 200, 200)),
                                   path=(0, 0, 1), native_path="/surface", owner=PID)
                    if change == "pending":
                        surface["permission_marks"] = frozenset({"notification"})
                    rows.append(surface)
                    frame["native_tree"] += ((surface["path"], "/surface", PID, role, True),)
                session.snapshot = Mock(side_effect=[rows_at(0), rows_at(0), rows])
                with self.failure(f"firefox-close-{reason}"):
                    session.close()
                session.request_close.assert_called_once()
                session.key.assert_not_called()
                session.process.wait.assert_not_called()
                self.assertEqual(session.snapshot.call_count, 3)

    def test_close_lost_selection_never_accepts_replacement_or_other_native_input(self):
        for change, reason in (("substitute", "tab-set"), ("extra-hidden", "tab-set"),
                               ("other-selected", "tab-selection"), ("hidden-selected", "tab-selection"),
                               ("unread-hidden", "tab-row"), ("hidden-original", "tab-selection"),
                               ("title", "tab-selection"),
                               ("dialog", "question"), ("pending", "question")):
            with self.subTest(change=change):
                session, rows_at = self.closing_actor()
                rows = self.without_selected_fixture(rows_at(0))
                _, frame, tab, other = rows
                root, original, hidden = frame["native_tree"]
                parents = tab["ancestors"]
                if change == "substitute":
                    other["native_path"] = "/replacement"
                    frame["native_tree"] = (root, original, (hidden[0], other["native_path"], *hidden[2:]))
                elif change == "extra-hidden":
                    extra = dict(other, path=(0, 0, 2), native_path="/extra")
                    rows.append(extra)
                    frame["native_tree"] += ((extra["path"], extra["native_path"], PID, "page tab", False),)
                elif change in ("other-selected", "hidden-selected"):
                    visible = change == "other-selected"
                    other["states"].add("SELECTED")
                    if visible:
                        other["states"].add("SHOWING")
                    frame["native_tree"] = (root, original, (*hidden[:-1], visible))
                elif change == "unread-hidden":
                    rows.remove(other)
                elif change == "title":
                    tab["name"] += " replaced"
                elif change == "hidden-original":
                    tab["states"].difference_update({"VISIBLE", "SHOWING"})
                    frame["native_tree"] = (root, (*original[:-1], False), hidden)
                elif change == "dialog":
                    frame["native_tree"] += (((0, 0, 2), "/new-dialog", PID, "dialog", False),)
                else:
                    pending = dict(row("", "notification", ancestors=parents),
                                   path=(0, 0, 2), native_path="/pending", owner=PID)
                    pending["permission_marks"] = frozenset({"notification"})
                    rows.append(pending)
                    frame["native_tree"] += ((pending["path"], "/pending", PID, "notification", True),)
                session.snapshot = Mock(side_effect=[rows_at(0), rows_at(0), rows])
                prefix = "firefox-close-" if reason == "question" else "firefox-close-after-"
                with self.failure(prefix + reason):
                    session.close()
                session.request_close.assert_called_once()
                session.key.assert_not_called()
                session.process.wait.assert_not_called()
                self.assertEqual(session.snapshot.call_count, 3)

    def test_close_focused_question_requires_the_original_selection_on_both_reads(self):
        for at_first_read in (False, True):
            with self.subTest(at_first_read=at_first_read):
                session, rows_at = self.closing_actor()
                rows, question_frame, _, _ = self.quit_rows()
                prompt = rows[2:]
                for item in prompt:
                    item["path"] = (*item["path"][:2], 2, *item["path"][3:])
                prompt_nodes = self.quit_tree(rows, question_frame).nodes[1:]

                def question(selected):
                    rows = rows_at(0)
                    if not selected:
                        self.without_selected_fixture(rows)
                    rows[1]["native_tree"] += tuple((path, *identity, visible)
                                                     for path, identity, visible in prompt_nodes)
                    return rows + prompt

                samples = [question(False)] if at_first_read else [question(True), question(False)]
                session.snapshot = Mock(side_effect=[rows_at(0), rows_at(0), *samples])
                with self.failure("firefox-close-after-tab-selection"):
                    session.close()
                self.assertEqual(session.snapshot.call_count, 2 + len(samples))
                session.request_close.assert_called_once()
                session.key.assert_not_called()
                session.process.wait.assert_not_called()

    def test_close_accepts_rebased_desktop_indices_for_the_original_native_actor(self):
        session, rows_at = self.closing_actor()
        session.snapshot = Mock(return_value=rows_at(0))
        self.assertEqual(session.closing_surface()[2].selected, session.preopen_tree.selected)

    def test_close_actor_refusals_identify_each_phase_and_never_repeat_input(self):
        for after_request in (False, True):
            phase = "after" if after_request else "before"
            for change in ("application-name", "application-registration", "frame-caption",
                           "viewport", "native-topology", "tab-inventory", "tab-selection"):
                with self.subTest(phase=phase, change=change):
                    session, rows_at = self.closing_actor()
                    rows = rows_at(0)
                    app, frame, tab = rows[:3]
                    if change == "application-name":
                        app["raw_application_name"] += " "
                    elif change == "application-registration":
                        app["registration"] = "replacement"
                    elif change == "frame-caption":
                        frame["caption"] += " "
                    elif change == "viewport":
                        frame["rect"] = (10, 10, 20, 20)
                    elif change == "native-topology":
                        frame["native_tree"] = frame["native_tree"][1:]
                    elif change == "tab-inventory":
                        extra = dict(rows[3], path=(0, 0, 2), native_path="/extra-tab")
                        rows.append(extra)
                        frame["native_tree"] += ((extra["path"], extra["native_path"], PID, "page tab", False),)
                    else:
                        tab["name"] += " replacement"
                    session.snapshot = Mock(side_effect=[rows_at(0), rows_at(0), rows] if after_request else [rows])
                    detail = "tab-set" if after_request and change == "tab-inventory" else change
                    with self.failure(f"firefox-close-{phase}-{detail}"):
                        session.close()
                    with self.failure("firefox-close-browser"):
                        session.close()
                    if after_request:
                        session.request_close.assert_called_once()
                        session.key.assert_not_called()
                    else:
                        session.key.assert_not_called()
                    session.process.wait.assert_not_called()

    def test_close_reactivation_generation_and_focus_fail_before_input(self):
        session = self.closing_session()
        session.activate.side_effect = CheckFailure("firefox-window-identity")
        with self.failure("firefox-close-before-reactivation"):
            session.close()
        session.key.assert_not_called()

        session = self.closing_session()
        session.close_generation = types.MethodType(firefox.FirefoxSession.close_generation, session)
        session.owned_generation = Mock()
        with patch.object(firefox.os, "getpgid", return_value=PID + 1):
            with self.failure("firefox-close-before-generation"):
                session.close()
        session.activate.assert_not_called()
        session.key.assert_not_called()

        session, _ = self.closing_actor()
        session.x_focus.return_value = (int(MAIN, 16), 0)
        with self.failure("firefox-close-before-window-focus"):
            session.close()
        session.key.assert_not_called()

    def test_close_never_converts_observed_foreground_loss_into_a_clean_quit(self):
        session, rows_at = self.closing_actor()
        session.snapshot = Mock(return_value=rows_at(0))
        foreground = session.x_focus.return_value
        session.x_focus.side_effect = [foreground] * 4 + [(foreground[0], 0)]
        session.process.poll.side_effect = [None, 0]
        with self.failure("firefox-close-after-window-focus"):
            session.close()
        session.request_close.assert_called_once()
        session.key.assert_not_called()
        session.process.wait.assert_not_called()

    def test_incomplete_close_acquisition_only_waits_after_the_request(self):
        for after_request in (False, True):
            with self.subTest(after_request=after_request):
                session, rows_at = self.closing_actor()
                samples = [rows_at(0), rows_at(0)] if after_request else []
                session.snapshot = Mock(side_effect=[*samples, firefox.FirefoxTreeIncomplete()])
                session.process.wait.side_effect = firefox.subprocess.TimeoutExpired("Firefox", 20)
                phase = "after" if after_request else "before"
                with self.failure(f"firefox-close-{phase}-tree-acquisition"):
                    session.close()
                if after_request:
                    session.request_close.assert_called_once()
                    session.key.assert_not_called()
                    session.process.wait.assert_called_once()
                else:
                    session.key.assert_not_called()
                    session.process.wait.assert_not_called()
                session.require_retired.assert_not_called()

    def test_close_refuses_a_stable_prompt_rechecked_after_the_deadline(self):
        session = self.closing_session()
        with patch.object(firefox.time, "monotonic", side_effect=[0, 19, 20]):
            with self.failure("firefox-close-deadline"):
                session.close()
        session.request_close.assert_called_once()
        session.key.assert_not_called()
        session.process.wait.assert_not_called()

    def test_close_refuses_replaced_hidden_or_selected_tab_identities(self):
        for entry in (1, 2):
            session, rows_at = self.closing_actor()
            rows = rows_at(0)
            frame = rows[1]
            entries = list(frame["native_tree"])
            path, address, owner, role, visible = entries[entry]
            entries[entry] = (path, address + "-replacement", owner, role, visible)
            frame["native_tree"] = tuple(entries)
            replacement = next(item for item in rows if item["path"] == path)
            replacement["native_path"] = entries[entry][1]
            session.snapshot = Mock(return_value=rows)
            reason = "tab-selection" if entry == 1 else "tab-inventory"
            with self.failure("firefox-close-before-" + reason):
                session.close()
            session.key.assert_not_called()

    def completed_permission_close(self, *, departure=True, blank=False):
        session = self.closing_session()
        session.closing_surface = types.MethodType(firefox.FirefoxSession.closing_surface, session)
        session.close_panel = types.MethodType(firefox.FirefoxSession.close_panel, session)
        session.owned_windows = Mock(return_value=[MAIN_ROW])
        session.x_focus = Mock(return_value=(int(MAIN, 16), int(MAIN, 16)))
        session.window_viewport = Mock(return_value=VIEW)
        session.active = Mock(return_value=MAIN)
        session.viewport = Mock(return_value=VIEW)
        session.fixture_selected = Mock(return_value=True)
        session.close_grace.return_value = 0
        app, frame = native_permission()[:2]
        frame["rect"] = (-5, -24, 410, 629)
        app["raw_application_name"] = "Firefox Test Edition"
        parents = (*frame["ancestors"], ("frame", frame["name"]))
        tab = dict(row(firefox.TITLE, "page tab", ancestors=parents),
                   path=(0, 0, 0), native_path="/fixture-tab", owner=PID)
        tab["states"].add("SELECTED")
        document = dict(row(firefox.TITLE, "document web", ancestors=parents),
                        path=(0, 0, 1), native_path="/fixture-document", owner=PID)
        page = [dict(row(firefox.TITLE, "heading", ancestors=(*parents, ("document web", firefox.TITLE))),
                     path=(0, 0, 1, 0), native_path="/heading", owner=PID),
                *[dict(row("", text=text, ancestors=(*parents, ("document web", firefox.TITLE))),
                       path=(0, 0, 1, index), native_path=f"/paragraph/{index}", owner=PID)
                  for index, text in enumerate((firefox.EMPLOYER, firefox.EXCERPT), 1)]]
        def surface(extra):
            rows = [dict(item, states=set(item["states"])) for item in (app, frame, tab, document, *page, *extra)]
            self.extension_structure(rows)
            return rows

        clean = surface(())
        permission = [dict(item, path=(0, 0, 2, *item["path"][3:]),
                           permission_marks_complete=True, permission_attributes="complete-unmarked")
                      for item in native_permission()[2:]]
        active = surface(permission)
        retired = surface(dict(item, states=set(), rect=None, text="") for item in permission)
        notice = self.no_layout_notification(False)[2]
        notice.update(path=(0, 0, 2), native_path=permission[0]["native_path"], permission_marks_complete=True,
                      empty_frame=(firefox.native_identity(frame), frame["ancestors"], frame["rect"]))
        empty = surface((notice,))
        baseline = empty if blank else clean
        context = firefox.permission_context(baseline, PID)
        original_blank = firefox.empty_chrome_surface(baseline) if blank else None
        session.preopen_notification = (context, original_blank)
        if original_blank is not None:
            session.empty_notification = (original_blank, None)
        session.preopen_application_name = app["raw_application_name"]
        session.preopen_tree = firefox.native_menu_tree(baseline, context, PID, "test-setup")
        session.permission_request_started = True
        session.permission_context = context
        state, session.permission_prior = session.observe_permission(active)
        self.assertEqual(state, "live")
        session.permission_click_started = session.permission_click_completed = True
        if departure:
            for _ in range(2):
                self.assertEqual(session.observe_permission(clean), ("absent", None))
        session.permission_snapshot = Mock(side_effect=AssertionError("use the current complete close observation"))
        session.confirmed_receipt_branch = (("/original-popup", PID, "document web"),)
        return session, clean, empty, active, retired

    def add_confirmed_close_receipt(self, session, rows):
        frame = rows[1]
        path = (*frame["path"], sum(path[:-1] == frame["path"] for path, *_ in frame["native_tree"]))
        root = dict(row(firefox.POPUP, "document web", ancestors=(*frame["ancestors"], ("frame", frame["name"])),
                        rect=(8, 8, 340, 550)), path=path, native_path="/original-popup", owner=PID)
        receipt = dict(row("Delivery result", "panel", focused=True, description=firefox.RECEIPT,
                           ancestors=(*root["ancestors"], ("document web", root["name"]))),
                       path=(*path, 0), native_path="/delivery-result", owner=PID)
        rows = [*rows, root, receipt]
        self.extension_structure(rows)
        session.confirmed_receipt_branch = firefox.receipt_branch(root, frame, PID)
        return rows

    def test_close_decorated_frame_binds_client_and_refuses_visible_permission(self):
        session, clean, _, active, _ = self.completed_permission_close()
        session.snapshot = Mock(return_value=clean)
        self.assertIsNone(session.close_panel(session.closing_surface()))
        session.window_viewport.return_value = (10, 0, 400, 600)
        with self.failure("firefox-close-before-viewport"):
            session.closing_surface()
        session.window_viewport.return_value = VIEW
        session.snapshot.return_value = active
        with self.failure("firefox-close-before-panel-permission-live"):
            session.close_panel(session.closing_surface())
        session.key.assert_not_called()

    def test_close_proves_original_blank_clear_and_known_retired_surfaces_from_current_rows(self):
        for choice in ("clean", "blank", "retired"):
            with self.subTest(choice=choice):
                session, clean, empty, _, retired = self.completed_permission_close(blank=choice == "blank")
                rows = {"clean": clean, "blank": empty, "retired": retired}[choice]
                session.snapshot = Mock(side_effect=[rows, rows])
                session.close()
                session.request_close.assert_called_once()
                session.key.assert_not_called()
                self.assertEqual(session.snapshot.call_count, 2)

    def handoff_pending(self, session):
        end = firefox.FIREFOX_STEPS.index("firefox-receipt-confirmed") + 1
        session.observations[:] = firefox.FIREFOX_STEPS[:end]
        session.handoff_started = session.handoff_complete = False

    def test_handoff_keeps_departure_proof_and_close_never_dismisses_again(self):
        for has_panel in (False, True):
            with self.subTest(has_panel=has_panel):
                session, clean, _, _, retired = self.completed_permission_close()
                self.handoff_pending(session)
                first = self.add_confirmed_close_receipt(session, retired) if has_panel else clean
                session.snapshot = Mock(side_effect=[first, clean, *([clean] if has_panel else [])])
                keys = [call("Escape", "firefox-close-input")] if has_panel else []
                session.dismiss_receipt()
                self.assertEqual(session.observations[-2:], ["firefox-receipt-confirmed", "firefox-receipt-dismissed"])
                self.assertEqual(session.snapshot.call_count, 3 if has_panel else 2)
                self.assertEqual(session.key.call_args_list, keys)
                session.activate.assert_not_called()

                session.snapshot = Mock(side_effect=[clean, clean])
                session.close()
                self.assertEqual(session.key.call_args_list, keys)
                session.request_close.assert_called_once()
                self.assertEqual(session.snapshot.call_count, 2)
                session.activate.assert_called_once()

    def test_omitted_failed_or_replayed_handoff_cannot_authorize_close(self):
        for attempt in ("omitted", "failed", "replayed"):
            with self.subTest(attempt=attempt):
                session, clean, _, _, _ = self.completed_permission_close()
                self.handoff_pending(session)
                if attempt == "failed":
                    session.x_focus.return_value = (0, 0)
                    with self.failure("firefox-handoff-window-focus"):
                        session.dismiss_receipt()
                elif attempt == "replayed":
                    session.snapshot = Mock(side_effect=[clean, clean])
                    session.dismiss_receipt()
                    with self.failure("firefox-handoff-state"):
                        session.dismiss_receipt()
                    self.assertEqual(session.snapshot.call_count, 2)
                with self.failure("firefox-close-browser"):
                    session.close()
                session.key.assert_not_called()
                session.request_close.assert_not_called()
                session.activate.assert_not_called()

    def test_handoff_rejects_lost_registration_and_a_reappearing_receipt_without_input(self):
        for failure in ("application-registration", "panel-reappearance"):
            with self.subTest(failure=failure):
                session, clean, _, _, retired = self.completed_permission_close()
                self.handoff_pending(session)
                if failure == "application-registration":
                    clean[0]["registration"] = ("unexpected",)
                    session.snapshot = Mock(return_value=clean)
                else:
                    receipt = self.add_confirmed_close_receipt(session, retired)
                    session.snapshot = Mock(side_effect=[clean, receipt])
                with self.failure("firefox-handoff-" + failure):
                    session.dismiss_receipt()
                self.assertEqual(session.snapshot.call_count, 1 if failure == "application-registration" else 2)
                session.key.assert_not_called()
                session.activate.assert_not_called()
                self.assertEqual(session.observations[-1], "firefox-receipt-confirmed")

    def test_close_stops_before_input_for_a_missing_departure_or_a_replaced_or_unread_surface(self):
        for issue in ("departure", "identity", "evidence", "competing"):
            with self.subTest(issue=issue):
                session, clean, _, _, rows = self.completed_permission_close(departure=issue != "departure")
                if issue == "identity":
                    rows[7]["native_path"] = "/substituted-notification"
                elif issue == "evidence":
                    rows = clean
                    rows[1]["native_tree"] += (((0, 0, 2), "/unread-notification", PID, "notification", False),)
                elif issue == "competing":
                    fragment = dict(row("Deny", "button", ancestors=clean[2]["ancestors"]),
                                    path=(0, 0, 2), native_path="/unrelated-choice", owner=PID)
                    rows = [*clean, fragment]
                if issue in ("identity", "competing"):
                    self.extension_structure(rows)
                session.snapshot = Mock(return_value=rows)
                with self.failure("firefox-close-permission-before-dismissal-fragment" if issue == "competing"
                                  else "firefox-close-before-panel-permission-" + issue):
                    session.close()
                session.key.assert_not_called()
                session.process.wait.assert_not_called()

    def test_detached_permission_fragment_stops_at_each_original_quit_gate(self):
        for phase in ("before-dismissal", "after-dismissal", "final"):
            with self.subTest(phase=phase):
                session, clean, _, _, retired = self.completed_permission_close()
                receipt = self.add_confirmed_close_receipt(session, retired)
                fragment = dict(row("Deny", "button", ancestors=clean[2]["ancestors"]),
                                path=(0, 0, 2), native_path="/unrelated-choice", owner=PID)
                competing = [*clean, fragment]
                self.extension_structure(competing)
                early = phase == "after-dismissal"
                if early:
                    self.handoff_pending(session)
                prefix = {"before-dismissal": [], "after-dismissal": [receipt], "final": [clean]}[phase]
                session.snapshot = Mock(side_effect=[*prefix, competing])
                boundary = "handoff" if early else "close"
                with self.failure("firefox-" + boundary + "-permission-" + phase + "-fragment"):
                    (session.dismiss_receipt if early else session.close)()
                self.assertEqual(session.key.call_args_list,
                                 [call("Escape", "firefox-close-input")] if early else [])
                self.assertEqual(session.snapshot.call_count, len(prefix) + 1)
                session.process.wait.assert_not_called()

    def test_unrecognized_notice_classifies_only_the_current_owned_inventory_and_never_acts(self):
        for fault in ("inactive-empty", "active", "permission", "retained", "ambiguous", "foreign"):
            for additional in (False, True):
                with self.subTest(fault=fault, additional=additional):
                    session, clean, empty, _, _ = self.completed_permission_close(blank=True)
                    original = next(item for item in empty if item["role"] == "notification")
                    notice = dict(original, path=(0, 0, 3 if additional else 2), native_path="/unrecognized")
                    parent = (*notice["ancestors"], ("notification", notice["name"]))
                    nested = []
                    if fault == "active":
                        nested.append(dict(row("", "button", ancestors=parent, visible=False, focused=True),
                                           path=(*notice["path"], 0), native_path="/active", owner=PID))
                    elif fault == "permission":
                        nested.append(dict(row("Allow", "button", ancestors=parent, visible=False),
                                           path=(*notice["path"], 0), native_path="/choice", owner=PID))
                    elif fault == "retained":
                        nested.append(dict(row("Other content", ancestors=parent, visible=False),
                                           path=(*notice["path"], 0), native_path="/content", owner=PID))
                    elif fault == "ambiguous":
                        notice["empty_native"] = False
                        notice["states"] = set()
                    elif fault == "foreign":
                        nested.append(dict(row("Other content", ancestors=parent, visible=False),
                                           path=(*notice["path"], 0), native_path="/foreign", owner=PID + 1))
                    if nested:
                        notice["states"] = set()
                        notice["empty_native"] = False
                    observed = [*clean, *([original] if additional else []), notice, *nested]
                    self.extension_structure(observed)
                    # Acquire the same original client rectangle and matched
                    # inventories that close_panel receives in a real visit.
                    session.snapshot = Mock(return_value=observed)
                    rows, frame, tree = session.closing_surface()
                    scope = "additional" if additional else "sole"
                    category = {"foreign": "ambiguous", "permission": "permission-ambiguous"}.get(fault, fault)
                    with self.failure(f"firefox-close-permission-before-dismissal-notification-{scope}-{category}"):
                        session.prequit_permission_clear(rows, frame, tree, firefox.QuitPermissionStage.BEFORE_DISMISSAL)
                    session.snapshot.assert_called_once_with()
                    session.key.assert_not_called()

    def test_unknown_notice_with_hidden_permission_choice_blocks_handoff_and_close(self):
        for early in (True, False):
            with self.subTest(early=early):
                session, clean, empty, _, _ = self.completed_permission_close(blank=True)
                original = next(item for item in empty if item["role"] == "notification")
                unknown = dict(original, path=(0, 0, 3), native_path="/unrecognized",
                               states=set(), empty_native=False)
                parent = (*unknown["ancestors"], ("notification", unknown["name"]))
                choice = dict(row("Allow", "button", ancestors=parent, visible=False),
                              path=(*unknown["path"], 0), native_path="/hidden-choice", owner=PID)
                choice["states"].discard("VISIBLE")
                observed = [*clean, original, unknown, choice]
                self.extension_structure(observed)
                session.snapshot = Mock(return_value=observed)
                boundary = "handoff" if early else "close"
                if early:
                    self.handoff_pending(session)
                reason = "firefox-" + boundary + "-permission-before-dismissal-notification-additional-permission-hidden-unbound"
                with self.failure(reason):
                    (session.dismiss_receipt if early else session.close)()
                session.snapshot.assert_called_once_with()
                session.key.assert_not_called()
                session.process.wait.assert_not_called()

    def permission_notice_branch(self, frame, slot, *, root_states, choice_states=None,
                                 choice_rect=(40, 100, 90, 30), native_path="/synthetic/unknown"):
        parents = (*frame["ancestors"], ("frame", frame["name"]))
        root = dict(row("", "notification", ancestors=parents, rect=(20, 45, 340, 230)),
                    path=(*frame["path"], slot), native_path=native_path, owner=PID,
                    states=set(root_states), empty_native=False, permission_marks_complete=True,
                    permission_attributes="complete-marked", permission_marks=frozenset({"notification"}))
        branch = [root]
        if choice_states is not None:
            # At shutdown the observer has the ordinary matched role, name,
            # flags, placement and structural marks. It has no fresh action.
            parents = (*parents, ("notification", root["name"]))
            branch.append(dict(row("Allow", "button", ancestors=parents, rect=choice_rect),
                               path=(*root["path"], 0), native_path=native_path + "/choice",
                               owner=PID, states=set(choice_states), permission_marks_complete=True,
                               permission_attributes="complete-unmarked"))
        return branch

    def assert_permission_notice_refuses_once(self, session, rows, category, *, early=False,
                                            scope="additional"):
        self.extension_structure(rows)
        session.snapshot = Mock(return_value=rows)
        session.click = Mock()
        if early:
            self.handoff_pending(session)
        observations = tuple(session.observations)
        self.assertFalse(session.can_read_permission_choices())
        boundary = "handoff" if early else "close"
        reason = f"firefox-{boundary}-permission-before-dismissal-notification-{scope}-{category}"
        with (patch.object(firefox.time, "sleep") as pause,
              patch.object(firefox.time, "monotonic") as clock,
              self.failure(reason)):
            (session.dismiss_receipt if early else session.close)()
        session.snapshot.assert_called_once_with()
        session.permission_snapshot.assert_not_called()
        session.key.assert_not_called()
        session.click.assert_not_called()
        if early:
            session.activate.assert_not_called()
        else:
            session.activate.assert_called_once_with()
        session.request_close.assert_not_called()
        session.process.wait.assert_not_called()
        pause.assert_not_called()
        clock.assert_not_called()
        self.assertEqual(tuple(session.observations), observations)
        self.assertFalse(session.can_read_permission_choices())

    def test_permission_notice_distinguishes_a_presented_choice_from_partial_or_inactive_content(self):
        full = {"VISIBLE", "SHOWING"}
        enabled = {"ENABLED", "SENSITIVE", "FOCUSABLE"}
        cases = (
            ("choice shown", full, full | enabled, (40, 100, 90, 30), "permission-choice-shown"),
            ("visible content", full, None, None, "permission-presented"),
            ("active content", full | {"ACTIVE"}, None, None, "permission-presented"),
            ("visible only", {"VISIBLE"}, {"VISIBLE"} | enabled, (40, 100, 90, 30), "permission-ambiguous"),
            ("showing only", {"SHOWING"}, {"SHOWING"} | enabled, (40, 100, 90, 30), "permission-ambiguous"),
            ("inconsistent child", full, {"VISIBLE"} | enabled, (40, 100, 90, 30), "permission-ambiguous"),
            ("hidden ancestor", set(), full | enabled, (40, 100, 90, 30), "permission-ambiguous"),
            ("missing geometry", full, full | enabled, None, "permission-ambiguous"),
            ("clipped choice", full, full | enabled, (380, 100, 90, 30), "permission-ambiguous"),
            ("disabled choice", full, full | {"SENSITIVE"}, (40, 100, 90, 30), "permission-presented"),
            ("hidden choice", set(), {"ENABLED", "SENSITIVE"}, None, "permission-hidden-unbound"),
        )
        late = {
            "visible only": "permission-partial-presentation",
            "showing only": "permission-partial-presentation",
            "inconsistent child": "permission-partial-presentation",
            "hidden ancestor": "permission-partial-presentation",
            "missing geometry": "permission-geometry-unavailable",
            "clipped choice": "permission-geometry-outside",
        }
        for case, root_states, choice_states, rect, category in cases:
            for early in (False, True):
                with self.subTest(case=case, early=early):
                    session, clean, empty, _, _ = self.completed_permission_close(blank=True)
                    original = next(row for row in empty if row["role"] == "notification")
                    branch = self.permission_notice_branch(clean[1], 3, root_states=root_states,
                                                           choice_states=choice_states, choice_rect=rect)
                    self.assert_permission_notice_refuses_once(session, [*clean, original, *branch],
                                                               category if early else late.get(case, category), early=early)

    def test_presented_permission_requires_descendant_geometry_and_unobstructed_choices(self):
        full = {"VISIBLE", "SHOWING"}
        for case in ("missing descendant bounds", "descendant outside client", "focusable panel overlap"):
            for early in (False, True):
                with self.subTest(case=case, early=early):
                    session, clean, empty, _, _ = self.completed_permission_close(blank=True)
                    original = next(row for row in empty if row["role"] == "notification")
                    overlap = case == "focusable panel overlap"
                    branch = self.permission_notice_branch(
                        clean[1], 3, root_states=full,
                        choice_states=full | {"ENABLED", "SENSITIVE"} if overlap else None)
                    notice = branch[0]
                    parents = (*notice["ancestors"], ("notification", notice["name"]))
                    bounds = {"missing descendant bounds": None, "descendant outside client": (410, 100, 35, 20),
                              "focusable panel overlap": (38, 95, 120, 40)}[case]
                    descendant = dict(
                        row("", "panel" if overlap else "section", ancestors=parents, rect=bounds),
                        path=(*notice["path"], len(branch) - 1), native_path="/synthetic/unknown/descendant",
                        owner=PID, permission_marks_complete=True, permission_attributes="complete-unmarked")
                    if overlap:
                        descendant["states"].add("FOCUSABLE")
                    else:
                        descendant["permission_marks"] = frozenset({"description"})
                    category = {
                        "missing descendant bounds": "permission-geometry-unavailable",
                        "descendant outside client": "permission-geometry-outside",
                        "focusable panel overlap": "permission-conflicting-evidence",
                    }[case]
                    self.assert_permission_notice_refuses_once(session, [*clean, original, *branch, descendant],
                                                               "permission-ambiguous" if early else category, early=early)

    def test_permission_notice_refuses_overlaps_mixed_classes_and_unmatched_descendants(self):
        full = {"VISIBLE", "SHOWING"}
        for case in ("overlap", "mixed", "foreign", "substituted"):
            with self.subTest(case=case):
                session, clean, empty, _, _ = self.completed_permission_close(blank=True)
                original = next(row for row in empty if row["role"] == "notification")
                branch = self.permission_notice_branch(clean[1], 3, root_states=full,
                                                       choice_states=full | {"ENABLED", "SENSITIVE"})
                if case == "overlap":
                    target = branch[1]
                    branch.append(dict(target, name="Deny", path=(*branch[0]["path"], 1),
                                       native_path="/synthetic/competing-choice"))
                elif case == "mixed":
                    branch.extend(self.permission_notice_branch(
                        clean[1], 4, root_states=set(), choice_states=set(),
                        choice_rect=None, native_path="/synthetic/another-unknown"))
                elif case == "foreign":
                    branch[1]["owner"] = PID + 1
                else:
                    # An unconfirmed presentation identity cannot supply
                    # evidence for an otherwise convincing choice.
                    branch[1]["states"].add("FOCUSED")
                    branch[1]["ancestors"] = (*branch[1]["ancestors"][:-1], ("notification", "different"))
                category = {
                    "foreign": "ambiguous",
                    "substituted": "firefox-close-before-native-topology",
                    "overlap": "permission-conflicting-evidence",
                    "mixed": "permission-mixed-evidence",
                }[case]
                if case == "substituted":
                    rows = [*clean, original, *branch]
                    self.extension_structure(rows)
                    session.snapshot = Mock(return_value=rows)
                    with self.failure(category):
                        session.close()
                    session.snapshot.assert_called_once_with()
                    session.request_close.assert_not_called()
                    session.key.assert_not_called()
                else:
                    self.assert_permission_notice_refuses_once(session, [*clean, original, *branch], category)

    def test_only_exact_permission_evidence_refines_the_first_late_partial_notice(self):
        for issue, marks, text, expected in (
            ("shared marks", {"caption", "button-host"}, "", "permission-shared-markup"),
            ("exact caption", {"caption"}, firefox.PERMISSION_CAPTION, "permission-partial-presentation"),
            ("exact item text", set(), firefox.PERMISSION_ITEMS[0], "permission-partial-presentation"),
            ("exact list identifier", {"permissions"}, "", "permission-partial-presentation"),
            ("generic action alone", set(), "", "permission-ambiguous"),
            ("caption suffix alone", set(), firefox.PERMISSION_CAPTION_SUFFIX, "permission-ambiguous"),
            ("sentence containing stock text", set(), "Example: " + firefox.PERMISSION_ITEMS[0], "permission-ambiguous"),
            ("unreadable attributes", {"notification"}, "", "permission-ambiguous"),
            ("contradictory marks", {"notification", "contradictory"}, "", "ambiguous"),
            ("sole unknown", {"notification"}, "", "permission-ambiguous"),
            ("two different kinds", {"caption"}, "", "permission-mixed-evidence"),
            ("unresolved other branch", {"notification"}, "", "permission-ambiguous"),
        ):
            with self.subTest(issue=issue):
                session, clean, empty, _, _ = self.completed_permission_close(blank=True)
                original = next(row for row in empty if row["role"] == "notification")
                full = {"VISIBLE", "SHOWING"}
                sole = issue == "sole unknown"
                branch = self.permission_notice_branch(clean[1], 2 if sole else 3, root_states=full,
                                                       choice_states={"VISIBLE"})
                branch[0].update(permission_marks=frozenset(marks), text=text,
                                 permission_attributes="complete-marked" if "notification" in marks else "complete-unmarked")
                if issue == "unreadable attributes":
                    branch[1].update(permission_attributes="unreadable", permission_marks_complete=False)
                if issue in ("two different kinds", "unresolved other branch"):
                    other = self.permission_notice_branch(clean[1], 4, root_states=full, choice_states={"VISIBLE"},
                                                          native_path="/synthetic/other-unknown")
                    if issue == "unresolved other branch":
                        other[1].update(permission_attributes="malformed", permission_marks_complete=False)
                    branch.extend(other)
                rows = [*clean, *branch] if sole else [*clean, original, *branch]
                self.assert_permission_notice_refuses_once(session, rows,
                                                           expected, scope="sole" if sole else "additional")

    def test_hidden_permission_provenance_requires_original_descendants_and_actual_departure(self):
        for case in ("original descendants", "identical replacements", "partial replacement", "no departure"):
            with self.subTest(case=case):
                session, clean, empty, _, retired = self.completed_permission_close(
                    blank=True, departure=case != "no departure")
                if case != "no departure":
                    self.assertIsNotNone(session.permission_departure)
                original = next(row for row in empty if row["role"] == "notification")
                original = dict(original, path=(0, 0, 3))
                prior = [row for row in retired if row["path"][:3] == (0, 0, 2)]
                unknown = dict(prior[0], native_path="/synthetic/new-wrapper")
                descendants = prior[1:]
                if case == "identical replacements":
                    descendants = [dict(item, native_path=f"/synthetic/replaced/{index}")
                                   for index, item in enumerate(descendants)]
                elif case == "partial replacement":
                    descendants = [*descendants[:-1], dict(descendants[-1], native_path="/synthetic/replaced")]
                # Only the exact earlier descendants, matched to a complete
                # positive departure, prove a connection to retired evidence.
                # That proof cannot clear the new wrapper.
                category = ("permission-hidden-retired" if case == "original descendants"
                            else "permission-hidden-unbound")
                self.assert_permission_notice_refuses_once(
                    session, [*clean, unknown, *descendants, original], category)

    def test_refined_permission_notice_reason_preserves_the_final_stage_without_another_read(self):
        for early in (False, True):
            with self.subTest(early=early):
                session, clean, empty, _, _ = self.completed_permission_close(blank=True)
                # Independent copies keep the accepted first topology stable.
                initial = [dict(item) for item in clean]
                current = [dict(item) for item in clean]
                original = next(item for item in empty if item["role"] == "notification")
                branch = self.permission_notice_branch(current[1], 3, root_states=set(),
                                                       choice_states=set(), choice_rect=None)
                current.extend([original, *branch])
                self.extension_structure(current)
                session.snapshot = Mock(side_effect=[initial, current])
                if early:
                    self.handoff_pending(session)
                boundary = "handoff" if early else "close"
                reason = f"firefox-{boundary}-permission-final-notification-additional-permission-hidden-unbound"
                with (patch.object(firefox.time, "sleep") as pause,
                      patch.object(firefox.time, "monotonic") as clock,
                      self.failure(reason)):
                    (session.dismiss_receipt if early else session.close)()
                self.assertEqual(session.snapshot.call_args_list, [call(), call()])
                session.permission_snapshot.assert_not_called()
                session.key.assert_not_called()
                session.request_close.assert_not_called()
                session.process.wait.assert_not_called()
                pause.assert_not_called()
                clock.assert_not_called()

    def test_first_late_permission_refinement_is_not_reused_at_the_final_gate(self):
        session, clean, empty, _, _ = self.completed_permission_close(blank=True)
        initial = [dict(item) for item in clean]
        current = [dict(item) for item in clean]
        original = next(item for item in empty if item["role"] == "notification")
        branch = self.permission_notice_branch(current[1], 3, root_states={"VISIBLE", "SHOWING"},
                                               choice_states={"VISIBLE"})
        current.extend([original, *branch])
        self.extension_structure(current)
        session.snapshot = Mock(side_effect=[initial, current])
        with self.failure("firefox-close-permission-final-notification-additional-permission-ambiguous"):
            session.close()
        self.assertEqual(session.snapshot.call_args_list, [call(), call()])
        session.permission_snapshot.assert_not_called()
        session.key.assert_not_called()
        session.request_close.assert_not_called()

    def test_other_competing_permission_branches_preserve_the_observation_phase(self):
        for stage, detail in (
            (stage, detail) for stage in firefox.QuitPermissionStage
            for detail in ("window", "notification", "structural-mark", "retained-offer")
        ):
            with self.subTest(stage=stage, detail=detail):
                with_blank = detail == "notification"
                session, clean, _, _, retired = self.completed_permission_close(blank=with_blank)
                rows = retired if detail in ("notification", "retained-offer") else clean
                session.snapshot = Mock(return_value=rows)
                rows, frame, tree = session.closing_surface()
                notice = next((item for item in rows if item["role"] == "notification"), None)
                if detail == "notification":
                    self.assertIsNotNone(notice)
                    notices = [dict(notice, native_path="/unrecognized-notification")]
                else:
                    notices = [notice] if notice is not None else []
                if detail == "structural-mark":
                    rows[2]["permission_marks"] = frozenset({"description"})
                disputed = min(firefox.FIREFOX_OFFER_DISPUTES)
                with (patch.object(firefox, "close_notification_inventory", return_value=notices),
                      patch.object(firefox, "disputed_permission_window", return_value=detail == "window"),
                      patch.object(firefox, "permission_offer", return_value=(disputed, None)),
                      self.failure(f"firefox-close-permission-{stage.value}-" +
                                   ("notification-sole-ambiguous" if detail == "notification" else detail))):
                    session.prequit_permission_clear(rows, frame, tree, stage)
                session.key.assert_not_called()

    def test_close_rechecks_permission_after_escape_and_at_the_final_quit_boundary(self):
        for earlier in (0, 1):
            with self.subTest(earlier=earlier):
                session, clean, _, active, retired = self.completed_permission_close()
                receipt = self.add_confirmed_close_receipt(session, retired)
                self.handoff_pending(session)
                session.snapshot = Mock(side_effect=[receipt, *([clean] * earlier), active])
                with self.failure("firefox-handoff-before-panel-permission-live"):
                    session.dismiss_receipt()
                session.key.assert_called_once_with("Escape", "firefox-close-input")
                self.assertEqual(session.snapshot.call_count, earlier + 2)
                session.process.wait.assert_not_called()

    def test_final_close_rejects_live_permission_on_either_panel_free_read(self):
        for earlier in (0, 1):
            with self.subTest(earlier=earlier):
                session, clean, _, active, _ = self.completed_permission_close()
                session.snapshot = Mock(side_effect=[*([clean] * earlier), active])
                with self.failure("firefox-close-before-panel-permission-live"):
                    session.close()
                session.key.assert_not_called()
                self.assertEqual(session.snapshot.call_count, earlier + 1)
                session.request_close.assert_not_called()
                session.process.wait.assert_not_called()

    def test_quit_question_must_fit_the_client_inside_a_decorated_frame(self):
        rows, frame, _, _ = self.quit_rows()
        frame["rect"] = (-5, -24, 410, 629)
        frame["client_rect"] = VIEW
        tree = self.quit_tree(rows, frame)
        self.assertIsNotNone(firefox.quit_prompt(rows, frame, tree, PID))
        rows[2]["rect"] = (-4, 10, 380, 480)
        with self.failure("firefox-close-question"):
            firefox.quit_prompt(rows, frame, tree, PID)

    def test_close_refuses_competing_browser_before_any_input(self):
        session = self.closing_session()
        session.closing_surface.side_effect = CheckFailure("firefox-close-browser")
        with self.failure("firefox-close-browser"):
            session.close()
        session.key.assert_not_called()

    def test_close_refuses_nonzero_and_stuck_processes(self):
        for exit_result, reason in ((1, "firefox-close-exit"),
                (firefox.subprocess.TimeoutExpired("Firefox", 20), "firefox-close-deadline")):
            with self.subTest(reason=reason):
                session = self.closing_session()
                session.process.wait.side_effect = [exit_result]
                with self.failure(reason):
                    session.close()
                session.require_retired.assert_not_called()
                self.assertNotIn("firefox-closed", session.observations)

    def test_close_refusals_are_fixed_receipt_codes(self):
        self.assertLessEqual({"firefox-close-" + code for code in (
            "browser", "panel", "question", "input", "deadline", "exit")}, FIREFOX_FAILURES)
        self.assertNotIn("firefox-close-choices", FIREFOX_FAILURES)
        for stage in ("first", "second"):
            self.assertLessEqual({f"firefox-close-choice-{stage}-{detail}" for detail in (
                "missing", "additional", "names", "order", "ancestry", "visibility",
                "enabled", "position", "inventory", "focus", "focusable")}, FIREFOX_FAILURES)

    def test_incomplete_retirement_is_a_failure(self):
        session = firefox.FirefoxSession(Path("firefox"), Path("listing.xpi"))
        session.process = Mock(pid=999)
        with patch.object(firefox, "group_gone", return_value=False), \
             patch.object(firefox, "descendants_gone", return_value=True), \
             patch.object(firefox.time, "monotonic", side_effect=[0, 9]):
            with self.failure("firefox-retirement"):
                session.require_retired()
        self.assertNotIn("firefox-closed", session.observations)


if __name__ == "__main__":
    unittest.main()
