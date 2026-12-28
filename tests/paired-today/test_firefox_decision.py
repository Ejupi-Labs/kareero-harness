"""Offline checks for a review that ends before the permission request."""

from contextlib import nullcontext
from pathlib import Path
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

import paired_observer as comparison
from test_paired_observer import BindingEventType, SOURCE, imports


class FirefoxDecision(unittest.TestCase):
    def stage(self, review=True):
        folder = self.enterContext(tempfile.TemporaryDirectory())
        driver = Path(folder) / "driver"
        comparison.stage_sources(SOURCE, driver, review=review)
        with self.assertRaises(comparison.PackageFailure):
            comparison.verify_stage(driver, review=not review)
        check, assets, _, today = self.enterContext(imports(driver))
        self.assertEqual(check.REVIEW_ONLY, review)
        self.pins = {name: "1" * length for name, length in check.PIN_LENGTHS.items()}
        self.browser = {**assets.REVIEWED, **dict.fromkeys(assets.RUNTIME_DIGESTS, "4" * 64),
                        "firefoxVersion": "153.0", "firefoxBuildId": "20261222000000"}
        self.check = check
        self.receipt = check.new_receipt(self.pins, firefox_assets=self.browser)
        return today

    def read(self, **edits):
        return self.check.checked_result({**self.receipt, **edits}, self.pins, 0, firefox_assets=self.browser)

    def test_dialog_boundaries_retire_before_file_entry(self):
        today = self.stage(review=False)
        import installed_firefox_popup as popup

        title = "Synthetic chooser"
        captions = (title,) * 4
        view = (0, 0, 960, 700)
        chain = (("application", "Firefox"), ("dialog", title), ("panel", ""),
                 ("file chooser", "Browse local files"), ("table", "Files"))
        for focus, boundary in enumerate(("outside-outer", "outer-root", "outer-descendant", "inner-root", None)):
            with self.subTest(boundary=boundary):
                rows = []
                for index, (role, name) in enumerate(chain):
                    states = {"VISIBLE", "SHOWING", "FOCUSABLE", "SENSITIVE", "ENABLED"}
                    if index == 1:
                        states.add("ACTIVE")
                    if index == focus:
                        states.add("FOCUSED")
                    rows.append(dict(role=role, name=name, states=states, owner=7, rect=(10, 10, 400, 300),
                                     path=(0,) * (index + 1), ancestors=chain[:index], native_path="/" + str(index)))

                def observe(*args, **kwargs):
                    return popup.accessible_picker(rows, captions, view, bound_titles=(captions, captions)), view

                session = today.FirefoxSession(Path("browser"), Path("addon"))
                session.wait_for_picker = Mock(return_value="target")
                session.observe_picker = Mock(side_effect=observe)
                session.process = Mock()
                session.process.poll.return_value = 0
                session.require_retired = Mock()
                with patch.object(popup, "input_command", side_effect=today.CheckFailure("after-dialog")) as press, \
                        self.assertRaises(today.CheckFailure) as failed, \
                        today.preserve_failure(today.retire_browser(session), self.receipt, "browser"):
                    session.load_file()
                session.observe_picker.assert_called_once()
                session.require_retired.assert_called_once_with()
                self.assertFalse(self.receipt["cleanupIncomplete"])
                if boundary is None:
                    self.assertEqual(failed.exception.reason, "after-dialog")
                    press.assert_called_once_with("xdotool", "key", "--clearmodifiers", "ctrl+l",
                                                  reason=popup.PICKER_LOCATION)
                else:
                    press.assert_not_called()
                    self.assertEqual(failed.exception.reason, "firefox-file-picker-focus-dialog-" + boundary)

    def test_only_exact_dialog_refusals_at_the_opened_prefix(self):
        for review in (True, False):
            self.stage(review)
            steps = self.check.FIREFOX_VISIT
            stop = steps.index("firefox-opened") + 1
            for boundary in ("outside-outer", "outer-root", "inner-root", "outer-descendant"):
                with self.subTest(review=review, boundary=boundary):
                    reason = "firefox-file-picker-focus-dialog-" + boundary
                    data = dict(reason=reason, observations=list(steps[:stop]),
                                viewports=[dict(width=960, height=700)] * (1 if review else 2))
                    self.assertIsNotNone(self.read(**data))
                    for size in (stop - 1, stop + 1):
                        self.assertIsNone(self.read(**{**data, "observations": list(steps[:size])}))
                    for wrong in (reason + "-extra", reason.replace("-dialog-", "-location-"),
                                  "firefox-file-picker-focus-dialog-outside"):
                        self.assertIsNone(self.read(**{**data, "reason": wrong}))
                    self.assertIsNone(self.read(**data, outcome="PASS"))

    def test_isolated_review_closes_before_an_inbox_exists(self):
        today = self.stage()
        window = Mock(viewport={"width": 960, "height": 700})
        desktop = Mock()
        desktop.launch.return_value = nullcontext(window)
        browser = Mock(closed=True, observations=list(today.REVIEW_STEPS[6:-3]))
        verify = Mock(return_value=("goals", None))
        self.receipt["observations"].extend(self.check.FIREFOX_VISIT[:4])
        with patch.multiple(today, paired=Mock(return_value=nullcontext()), fixture=Mock(return_value=nullcontext()),
                            ReviewOnly=Mock(return_value=browser), create_goal=Mock(), verify_closed=verify):
            today.prove_review(desktop, Path("stage"), Path("firefox"), Path("home"), Path("workspace"), self.receipt)
        browser.review_only.assert_called_once_with()
        browser.retire.assert_called_once_with()
        browser.send_once.assert_not_called()
        browser.grant.assert_not_called()
        self.assertEqual(verify.call_count, 2)
        verify.assert_called_with(Path("workspace"), "goals")
        self.receipt["observations"].append("scope-retired")
        self.receipt.update(outcome="PASS", reason="complete")
        self.assertEqual(self.read(), self.receipt)
        for change in (dict(schema="paired-today-transfer-v3"), dict(permissionReturn="retained"),
                       dict(recordsSha256="a" * 64), dict(sharedNotice="text-visible"),
                       dict(cleanupIncomplete=True, cleanupOwners=["browser"]),
                       dict(observations=self.receipt["observations"][:-2]),
                       dict(observations=self.receipt["observations"] + ["firefox-send-activated"])):
            self.assertIsNone(self.read(**change))

    def test_no_permission_action_on_verified_focus_or_stale_input(self):
        today = self.stage()
        for fault in ("none", "stale", "grant", "send", "wrong-profile", "cleanup"):
            with self.subTest(fault=fault):
                session = today.ReviewOnly(Path("firefox"), Path("xpi"))
                session.observations = list(today.FIREFOX_STEPS[:5])
                session.permission_request_started = fault == "grant"
                session.send_started = fault == "send"
                session.permission_snapshot = Mock(return_value=["original"])
                session.preopen_notification = ("context", None)
                session.preopen_popup = session.preopen_tree = object()
                session.process = SimpleNamespace(pid=99)
                focused = SimpleNamespace(context="context", notification=None,
                                          target="choice", popup=("root",), content="fields",
                                          focus_ancestors=(), focus=(1,), at_target=True)
                final = SimpleNamespace(**vars(focused))
                if fault == "stale":
                    final.focus = (2,)
                session.permission_request_view = Mock(side_effect=[focused, focused, final])
                session.key = Mock()
                session.closing_surface = Mock()
                session.check_departure = Mock()
                if fault == "wrong-profile":
                    session.check_departure.side_effect = today.CheckFailure(today.REVIEW_EXIT)
                session.quit_verified_window = Mock()
                if fault == "cleanup":
                    session.quit_verified_window.side_effect = today.CheckFailure("firefox-retirement")
                with patch("installed_firefox_popup.permission_context", return_value="context"):
                    if fault == "none":
                        session.leave_review("stamp")
                        self.assertEqual(session.check_departure.call_count, 2)
                        session.quit_verified_window.assert_called_once_with()
                    else:
                        with self.assertRaises(today.CheckFailure):
                            session.leave_review("stamp")
                keys = [call.args[0] for call in session.key.call_args_list]
                self.assertEqual(keys, ["Escape"] if fault in ("none", "wrong-profile", "cleanup") else [])
                if fault not in ("none", "cleanup"):
                    session.quit_verified_window.assert_not_called()

    def test_only_the_original_fixture_and_notification_can_precede_quit(self):
        today = self.stage()
        session = today.ReviewOnly(Path("browser"), Path("addon"))
        session.process = SimpleNamespace(pid=7)
        session.preopen_tree = tree = SimpleNamespace(selected="fixture", nodes=())
        session.permission_context = "context"
        session.preopen_notification = ("context", None)
        session.fixture_selected = Mock(return_value=True)
        session.current_permission = Mock(return_value=("absent", None))
        with patch.multiple("installed_firefox_popup", popup=Mock(return_value=(None, [])),
                            native=Mock(return_value=[]), disputed_permission_window=Mock(return_value=False),
                            permission_context=Mock(return_value="context")):
            session.check_departure(([], {}, tree), ((), "popup", 7))
            for fault in ("profile", "tab", "live", "retained", "notification"):
                with self.subTest(fault=fault), self.assertRaises(today.CheckFailure):
                    session.permission_context = "other" if fault == "profile" else "context"
                    session.fixture_selected.return_value = fault != "tab"
                    session.current_permission.return_value = ("live" if fault == "live" else "absent", None)
                    session.preopen_notification = ("context", "original" if fault == "notification" else None)
                    rows = [{"owner": 7, "native_path": "popup"}] if fault == "retained" else []
                    session.check_departure((rows, {}, tree), ((), "popup", 7))

    def test_notice_categories_never_authorize_a_close(self):
        today = self.stage(False)
        check = self.check
        reason = check.firefox_late_quit_notice_refusal(check.LateQuitNoticeEvidence.SHARED_MARKUP)
        steps = list(check.FIREFOX_VISIT[:check.FIREFOX_VISIT.index("firefox-closed")])
        self.receipt.update(reason=reason, outcome="FAIL", observations=steps,
                            recordsSha256="f" * 64, permissionReturn="retained",
                            viewports=[dict(width=960, height=700)] * 4)
        viewport = (0, 0, 960, 700)
        for kind, marks in (("text", {"description"}), ("actions", {"button-host"}),
                            ("mixed", {"allow", "caption"})):
            for mode, states in (("visible", {"SHOWING", "VISIBLE"}), ("interactive", {"FOCUSED"}),
                                 ("inactive", set())):
                row = dict(role="notification", permission_marks=marks, permission_marks_complete=True,
                           permission_attributes="complete-marked", states=states, path=(0,))
                detail = today.shared_notice_detail([row], [row], viewport)
                self.assertEqual(detail, kind + "-" + mode)
                self.assertIsNotNone(self.read(sharedNotice=detail))
                self.assertIsNone(self.read(sharedNotice=detail, outcome="PASS", reason="complete",
                                            observations=list(check.FIREFOX_VISIT)))
                self.assertIsNone(self.read(sharedNotice=detail, observations=steps[:-1]))
                wrong = dict(row, path=(1,), permission_marks_complete=False)
                self.assertEqual(today.shared_notice_detail([row, wrong], [row, wrong], viewport), "ambiguous")
        other = dict(row, path=(1,), permission_marks={"caption"})
        self.assertEqual(today.shared_notice_detail([row, other], [row, other], viewport), "ambiguous")
        conflict = dict(row, permission_marks={"allow", "deny"})
        self.assertEqual(today.shared_notice_detail([conflict], [conflict], viewport), "ambiguous")
        self.assertIsNone(self.read(sharedNotice="free text"))
        self.assertIsNone(self.read(sharedNotice=None))

    def test_existing_late_refusal_is_retained_without_a_second_sample_or_key(self):
        today = self.stage(False)
        import installed_firefox_popup as popup
        session = today.FirefoxSession(Path("browser"), Path("addon"))
        session.process = SimpleNamespace(pid=7)
        context = ("registration", ((0,), "application", 7))
        session.permission_prior = SimpleNamespace(context=context, notification=((0, 1), "prior", 7))
        session.permission_request_started = session.permission_click_started = True
        session.permission_click_completed = session.close_started = True
        session.completed_permission_blank = Mock(return_value=None)
        session.key = Mock()
        session.snapshot = Mock()
        prior = dict(path=(0, 1), native_path="prior", owner=7)
        other = dict(path=(0, 2), native_path="other", owner=7, role="notification",
                     permission_marks={"button-host"}, permission_marks_complete=True,
                     permission_attributes="complete-marked", states={"FOCUSED"})
        frame = {"path": (0, 0), "client_rect": (0, 0, 960, 700)}
        inventory = Mock(return_value=[prior, other])
        evidence = Mock(return_value=popup.LateQuitNoticeEvidence.SHARED_MARKUP)
        with patch.multiple(popup, close_notification_inventory=inventory,
                            permission_context=Mock(return_value=context),
                            native=Mock(return_value=[prior, other]),
                            disputed_permission_window=Mock(return_value=False),
                            quit_notice_evidence=evidence):
            with self.assertRaises(today.CheckFailure) as result:
                session.prequit_permission_clear([prior, other], frame, object(),
                                                 popup.QuitPermissionStage.BEFORE_DISMISSAL)
        self.assertEqual(result.exception.reason,
                         popup.firefox_late_quit_notice_refusal(popup.LateQuitNoticeEvidence.SHARED_MARKUP))
        self.assertEqual(session.shared_notice, "actions-interactive")
        session.key.assert_not_called()
        session.snapshot.assert_not_called()
        self.assertEqual(inventory.call_count, 1)
        self.assertEqual(evidence.call_count, 1)

    def question(self, fault="none", *, cleanup=True, kinds=None, wrapped=False, stop=None, addition=None):
        today = self.stage(False)
        import installed_firefox_popup as popup
        import question_presentation as proof

        session = today.FirefoxSession(Path("browser"), Path("addon"))
        session.process = SimpleNamespace(pid=7)
        session.observations = list(today.FIREFOX_STEPS[:5])
        registration = object()
        context = (registration, ((0,), "/app", 7), ((0, 0), "/frame", 7), "Mozilla Firefox")
        session.preopen_notification = (context, None)
        session.preopen_tree = SimpleNamespace(selected=("/tab", 7, "page tab"))
        session.preopen_focus = Mock()
        session.permission_snapshot = Mock(return_value=["chrome"])
        session.click_permission_offer = Mock()
        clock = SimpleNamespace(now=0.0)
        listener = Mock()
        listener.register_with_app.return_value = fault != "registration"
        listener.deregister.return_value = cleanup

        def focus(original, stamp, presentation):
            self.assertEqual((original, stamp), ("rows", "stamp"))
            self.assertEqual(listener.register_with_app.call_count, len(proof.EVENTS))
            session.permission_context = context
            presentation.request_deadline = 15
        session.focus_review_choice = Mock(side_effect=focus)

        class Node:
            def __init__(self, path, role, parent=None):
                self.path, self.role, self.parent = path, role, parent

            def get_application(self):
                return registration

            def get_role_name(self):
                return self.role

            def get_process_id(self):
                return 7

            def get_parent(self):
                return self.parent

        frame = Node("/frame", "frame")
        root = Node("/notice", "notification", frame)
        child = Node("/yes", "push button", root)
        alert = Node("/alert", "alert", frame)
        empty = Node("/empty", "notification", frame)
        outgoing = Node("/popup", "document web", frame)
        outgoing.get_role_name = Mock(side_effect=RuntimeError("gone"))
        popup_tree = SimpleNamespace(nodes=(
            ((0, 0), ("/frame", 7, "frame"), True),
            ((0, 0, 0), ("/popup", 7, "document web"), True)))
        session.preopen_popup = (session.preopen_notification, popup_tree, ((0, 0, 0), "/popup", 7))
        show = "object:state-changed:showing"
        movement = "object:bounds-changed"
        queue = [(0.01, show, root, 1)]
        if fault.startswith("pair-"):
            session.preopen_notification = (context, SimpleNamespace(identity=((0, 0, 0), "/empty", 7)))
            first_node, second_node = (root, child) if fault == "pair-root" else (child, root)
            if fault in ("pair-next", "pair-competing"):
                parent = root if fault == "pair-next" else Node("/transient", "notification", frame)
                second_node = Node("/another-child", "label", parent)
            queue = [(0.01, movement, empty, 1), (0.20, show, first_node, 1), (0.31, show, second_node, 1)]
            if fault.startswith("pair-add-"):
                sender = root if fault == "pair-add-same" else Node("/transient", "notification", frame)
                parent = {"pair-add-detached": None, "pair-add-reparented": alert}.get(fault, sender)
                added_child = Node("/another-child", "label", parent)
                queue[-1] = (0.31, "object:children-changed:add", sender, 1)
        if fault.startswith("popup-"):
            removal = (0.01, "object:children-changed:remove", frame, int(fault == "popup-index"))
            queue = [removal] * (2 if fault == "popup-twice" else 1) + [(0.2, show, root, 1)]
            if fault == "popup-opaque":
                outgoing.path = "/different"
            if fault == "popup-owner":
                outgoing.get_process_id = lambda: 8
            if fault == "popup-edge":
                queue[0] = (0.01, removal[1], alert, 0)
            if fault == "popup-reused":
                root.path = outgoing.path
        if fault == "parent":
            root.parent = Node("/other", "frame")
        if fault == "foreign":
            root.get_application = lambda: object()
        if fault == "unknown":
            root.get_application = Mock(side_effect=today.CheckFailure("private"))
        if fault == "role":
            root.get_role_name = Mock(side_effect=RuntimeError("private"))
        if fault == "payload":
            queue = [(0.01, "object:children-changed:add", root, 1)]
        if fault == "kind":
            queue = [(0, "private", root, 1)]
        if fault == "limit":
            queue = [(0.01, show, alert, 1)]
        if fault == "bounds":
            queue = [(0.01, movement, root, 1)]
        if fault == "late-between":
            queue.append((0.58, movement, child, 1))
        if fault.startswith("empty-"):
            session.preopen_notification = (context, SimpleNamespace(identity=((0, 0, 1), "/notice", 7)))
            queue = [(0.01, movement, root, 1)]
            if fault == "empty-show":
                queue.append((0.20, show, child, 1))
            elif fault != "empty-bounds":
                queue.append((0.20, "object:children-changed:add", root, 1))
        if fault == "stale":
            queue[0] = (0, show, root, 1)
        if fault == "missing":
            queue.clear()
        if fault == "unrelated":
            queue[0] = (0.01, show, alert, 1)
        if fault in ("early", "late"):
            queue.append((0.10 if fault == "early" else 0.4, movement, child, 1))
        if fault == "text":
            queue.append((0.2, "object:property-change:accessible-name", child, 1))
        if fault in ("insert", "delete"):
            queue.append((0.2, "object:text-changed:" + fault, child, 1))
        if fault == "departed":
            queue.append((0.15, show, root, 0))
        if fault == "duplicate":
            queue.append((0.15, show, Node("/another", "notification", frame), 1))
        if fault == "selection":
            queue.append((0.15, "object:state-changed:selected", Node("/tab", "page tab"), 0))
        if fault == "lost":
            queue.append((0.10, show, None, 1))
        if fault == "deactivated":
            queue.append((0.25, "window:deactivate", frame, 0))

        class Box:
            def __init__(self, value):
                self.get_value = Mock(return_value=value)

        if stop:
            signal, issue = stop
            child_event = signal in ("add", "remove")
            family = "children-changed" if child_event else "state-changed"
            queue.append((0.2, f"object:{family}:{signal}", root, 1))
            sender, spelling = root, queue[-1][1]
            if addition:
                owner, spelling = addition
                queue[0] = (0.01, show, child, 1)
                sender = {"root": root, "child": child, "ancestor": frame, "other": alert,
                          "unknown": Node(None, "label"), "conflict": Node(root.path, "notification")}[owner]
            self.fields = []
            self.invalid = Mock()
            self.nested = Box(child)
            self.box = Box({"wrapped-absent": None, "nested": self.nested}.get(issue, self.invalid))
            if issue == "unwrap":
                self.box.get_value.side_effect = RuntimeError("private")

            class Signal:
                source = sender

                @property
                def type(event):
                    if addition:
                        self.fields.append("type")
                    return spelling

                @property
                def any_data(event):
                    self.fields.append("payload")
                    if issue == "read":
                        raise RuntimeError("private")
                    return {"absent": None, "type": self.invalid}.get(issue, self.box)

                @property
                def detail1(event):
                    self.fields.append("detail")
                    raise RuntimeError("private")

        def iteration(blocking):
            self.assertFalse(blocking)
            if fault == "pump":
                raise RuntimeError("private")
            if fault == "pump-result":
                return 1
            if fault == "drain":
                return True
            if queue and queue[0][0] <= clock.now:
                _, kind, node, value = queue.pop(0)
                data = outgoing if fault.startswith("popup-") else None if fault == "payload" else child
                if fault.startswith("pair-add-") and kind == "object:children-changed:add":
                    data = added_child
                if kinds:
                    kind = kinds.get(kind, kind)
                event = SimpleNamespace(source=node, type=kind, detail1=value, any_data=Box(data) if wrapped else data)
                if stop and not queue:
                    event = Signal()
                for _ in range(proof.LIMIT + 1 if fault == "limit" else 1):
                    create.call_args.args[0](event, None)
                if addition and not queue:
                    create.call_args.args[0](event, None)
                return True
            return False

        def key(symbol, reason, *, before_input):
            self.assertEqual((symbol, reason), ("Return", "firefox-permission-prompt"))
            before_input()
            self.keys.append(symbol)
        self.keys = []
        session.key = Mock(side_effect=key)
        create = Mock(return_value=listener)
        loop = SimpleNamespace(iteration=iteration)

        def offer(*, title="Allow", x=24, address="/notice"):
            identity = ((0, 0, 1), address, 7)
            target = dict(path=(0, 0, 1, 0), native_path="/yes", owner=7, role="push button",
                          name=title, text="", description="", rect=(x, 24, 80, 44),
                          states={"VISIBLE", "SHOWING"}, ancestors=(("application", "Firefox"),
                          ("frame", "Mozilla Firefox"), ("notification", "")))
            branch = (identity, "notification", "", frozenset({"SHOWING", "VISIBLE"}),
                      (0, 0, 240, 160), "", "", None, None, None)
            pair = None
            if fault.startswith("pair-") and fault != "pair-missing":
                baseline = session.preopen_notification[1]
                if fault == "pair-changed":
                    baseline = SimpleNamespace(identity=((0, 0, 0), "/changed", 7))
                pair = popup.PermissionPair(baseline, tree)
            return popup.PermissionOffer(context, identity, (branch, popup.permission_row_evidence(target)), target, pair)

        self.samples = []

        def observe(rows):
            self.assertEqual(rows, ["chrome"])
            self.assertFalse(listener.deregister.called)
            self.samples.append(clock.now)
            return "live", next(votes)

        session.observe_permission = Mock(side_effect=observe)
        self.session = session
        self.listener = listener
        tree = SimpleNamespace(selected=("/other", 7, "page tab")) if fault == "fixture" else session.preopen_tree
        tree.nodes = (((0, 0), ("/frame", 7, "frame"), True),
                      ((0, 0, 1), ("/notice", 7, "notification"), True))
        if fault.startswith("empty-") and fault != "empty-replaced":
            tree.nodes += (((0, 0, 1, 0), ("/yes", 7, "push button"), True),)
        if fault.startswith("pair-"):
            tree.nodes = (tree.nodes[0], ((0, 0, 0), ("/empty", 7, "notification"), True), tree.nodes[1],
                          ((0, 0, 1, 0), ("/yes", 7, "push button"), True))
        first = offer(address="/changed" if fault == "crossed" else "/notice")
        second = {"geometry": offer(x=25), "wording": offer(title="Different"),
                  "identity": offer(address="/other")}.get(fault, first)
        votes = iter([first, second])
        if fault == "lineage":
            tree.nodes = (((0, 0), ("/replacement", 7, "frame"), True), tree.nodes[1])
        timer = SimpleNamespace(monotonic=lambda: clock.now, sleep=lambda d: setattr(clock, "now", clock.now+d))
        with (patch.multiple(proof, popup_event_loop=Mock(return_value=(loop, None, create, Node, Box)),
                             visible=Mock(return_value=fault not in ("hidden", "defunct")),
                             native_menu_tree=Mock(return_value=tree), time=timer),
              patch.object(popup, "time", timer)):
            try:
                session.grant_native_offer("rows", "stamp")
            except today.CheckFailure as failed:
                self.assertEqual(session.observations, list(today.FIREFOX_STEPS[:5]))
                session.click_permission_offer.assert_not_called()
                return failed.reason
        session.focus_review_choice.assert_called_once()
        self.assertEqual(session.observations, list(today.FIREFOX_STEPS[:6]))
        self.assertEqual(session.permission_prior, first)
        session.click_permission_offer.assert_called_once_with(second, 15)
        return None

    def test_transfer_still_requires_the_reviewed_permission_choice_once(self):
        for fault in ("none", "early", "empty-add", "empty-show", "pair-child", "pair-root", "pair-next",
                      "pair-add-same", "popup-depart"):
            with self.subTest(fault=fault):
                self.assertIsNone(self.question(fault))
                self.assertEqual(self.keys, ["Return"])
                self.assertEqual(len(self.samples), 2)
                self.assertGreaterEqual(self.samples[0], 0.70 if fault.startswith(("empty-", "pair-", "popup-")) else 0.51)
                if fault in ("pair-next", "pair-add-same"):
                    # The second child is absent from both complete snapshots.
                    # It must neither replace the witness nor restart settling.
                    self.assertLess(self.samples[0], 0.81)
                self.assertAlmostEqual(self.samples[1]-self.samples[0], 0.12)
                self.assertEqual(self.listener.deregister.call_count, self.listener.register_with_app.call_count)

    def test_system_details_keep_the_first_witness_and_all_refusals(self):
        add = "object:children-changed:add"
        remove = "object:children-changed:remove"
        for fault, kind, refusal in (
                ("empty-add", add, None), ("pair-add-same", add, None), ("popup-depart", remove, None),
                ("pair-add-competing", add, "settle-identity"), ("pair-add-detached", add, "settle-parent"),
                ("popup-index", remove, "await-removal"), ("popup-owner", remove, "await-removal"),
                ("insert", "object:text-changed:insert", "settle-changed"),
                ("delete", "object:text-changed:delete", "settle-changed")):
            for suffix in ("", ":system"):
                with self.subTest(fault=fault, suffix=suffix):
                    reason = self.question(fault, kinds={kind: kind + suffix})
                    self.assertEqual(self.keys, ["Return"])
                    registered = [row.args[0] for row in self.listener.register_with_app.call_args_list]
                    self.assertEqual([row.args[0] for row in self.listener.deregister.call_args_list], registered)
                    self.assertFalse(any(kind.endswith(":system") for kind in registered))
                    if refusal:
                        self.assertEqual(reason, "firefox-permission-request-presentation-" + refusal)
                        self.assertEqual(self.samples, [])
                    else:
                        self.assertIsNone(reason)
                        self.assertEqual(len(self.samples), 2)
                        self.assertGreaterEqual(self.samples[0], 0.70)
                        self.assertLess(self.samples[0], 0.81)
                        self.assertAlmostEqual(self.samples[1] - self.samples[0], 0.12)

    def test_binding_preserves_only_the_underlying_exact_signal(self):
        self.stage(False)
        import question_presentation as proof

        for raw in (*proof.EVENTS, *proof.SYSTEM_EVENTS):
            wrapped = BindingEventType(raw)
            wrapped.major = "unrelated"
            self.assertIs(type(proof.event_kind(wrapped)), str)
            self.assertEqual(proof.event_kind(wrapped), proof.event_kind(raw))
        for fault, kind, expected in (
                ("empty-add", "object:children-changed:add", None),
                ("popup-depart", "object:children-changed:remove", None),
                ("insert", "object:text-changed:insert", "settle-changed"),
                ("delete", "object:text-changed:delete", "settle-changed")):
            with self.subTest(fault=fault):
                result = self.question(fault, kinds={kind: BindingEventType(kind + ":system")})
                self.assertEqual(result, proof.PREFIX + expected if expected else None)
                self.assertEqual(self.keys, ["Return"])
                self.assertEqual(len(self.samples), 0 if expected else 2)
                self.assertEqual(self.listener.deregister.call_count, self.listener.register_with_app.call_count)

    def test_direct_and_single_wrapper_keep_the_same_question(self):
        for fault in ("empty-add", "popup-depart"):
            for wrapped in (False, True):
                with self.subTest(fault=fault, wrapped=wrapped):
                    self.assertIsNone(self.question(fault, wrapped=wrapped))
                    self.assertEqual(self.keys, ["Return"])
                    self.assertEqual(len(self.samples), 2)
                    self.assertEqual(self.listener.deregister.call_count, self.listener.register_with_app.call_count)

    def test_settling_refuses_the_first_unreadable_field_without_further_queries(self):
        cases = [(change, issue) for change in ("add", "remove") for issue in
                 ("read", "unwrap", "absent", "type", "wrapped-absent", "wrapped-type", "nested")]
        for signal, issue in [*cases, ("showing", "read"), ("visible", "read")]:
            with self.subTest(signal=signal, issue=issue):
                reason = self.question(stop=(signal, issue))
                cause = "type" if issue == "nested" else issue.removeprefix("wrapped-")
                if signal == "add" and cause == "absent":
                    cause = "w-e-root" if issue == "wrapped-absent" else "d-e-root"
                self.assertEqual(reason, f"firefox-permission-request-presentation-settle-{signal}-{cause}")
                self.assertEqual(self.fields, ["payload" if signal in ("add", "remove") else "detail"])
                self.assertEqual(self.box.get_value.call_count, int(issue in (
                    "unwrap", "wrapped-absent", "wrapped-type", "nested")))
                self.nested.get_value.assert_not_called()
                self.invalid.get_role_name.assert_not_called()
                self.assertEqual((self.keys, self.samples), (["Return"], []))
                self.assertEqual(self.listener.deregister.call_count, self.listener.register_with_app.call_count)
                data = dict(reason=reason, observations=list(self.check.FIREFOX_VISIT[:16]), outcome="FAIL",
                            viewports=[dict(width=960, height=700)]*2)
                self.assertIsNotNone(self.read(**data))
                self.assertIsNone(self.read(**{**data, "reason": reason + "-private"}))
                self.assertIsNone(self.read(**{**data, "observations": data["observations"][:-1]}))

    def test_null_additions_only_refine_the_first_settling_refusal(self):
        prefix = "firefox-permission-request-presentation-"
        add = "object:children-changed:add"
        reasons = {prefix + "settle-add-absent"}
        for owner in ("root", "child", "ancestor", "other", "unknown", "conflict"):
            for detail, raw in (("e", add), ("s", add + ":system")):
                for payload, issue in (("w", "wrapped-absent"), ("d", "absent")):
                    with self.subTest(owner=owner, detail=detail, payload=payload):
                        spelling = BindingEventType(raw) if payload == "w" else raw
                        reason = self.question(stop=("add", issue), addition=(owner, spelling), cleanup=False)
                        category = "unknown" if owner == "conflict" else owner
                        self.assertEqual(reason, prefix + f"settle-add-{payload}-{detail}-{category}")
                        self.assertLess(len(reason), 64)
                        self.assertEqual(self.fields, ["type", "payload"])
                        self.assertEqual(self.box.get_value.call_count, int(payload == "w"))
                        self.assertEqual((self.keys, self.samples), (["Return"], []))
                        self.assertTrue(self.session.question_cleanup_failed)
                        self.assertEqual(self.listener.deregister.call_count, self.listener.register_with_app.call_count)
                        reasons.add(reason)
        for review in (False, True):
            self.stage(review)
            self.assertEqual(len(reasons), 21)
            for reason in reasons:
                data = dict(reason=reason, observations=list(self.check.FIREFOX_VISIT[:16]), outcome="FAIL",
                            viewports=[dict(width=960, height=700)] * (1 if review else 2))
                self.assertEqual(self.read(**data) is None, review)
                for bad in (reason + "-extra", reason.replace("settle", "before"), reason.replace("settle", "await")):
                    if bad not in (prefix + "before-add-absent", prefix + "await-add-absent"):
                        self.assertIsNone(self.read(**{**data, "reason": bad}))
                self.assertIsNone(self.read(**{**data, "observations": data["observations"][:-1]}))
                self.assertIsNone(self.read(**{**data, "outcome": "PASS"}))

    def test_unknown_details_never_become_a_positive_signal(self):
        add = "object:children-changed:add"

        class Impostor(BindingEventType):
            def __str__(self):
                return add

        class OtherString(str):
            pass

        for kind, cause in (
                (Impostor(add), "kind-invalid"), (OtherString(add), "kind-invalid"),
                (BindingEventType(""), "kind-invalid"), (BindingEventType("x" * 129), "kind-invalid"),
                (BindingEventType(add + ":"), "kind-empty"), (BindingEventType(" " + add), "kind"),
                (BindingEventType(add + ":system:system"), "kind-system"),
                (BindingEventType(add + ":SYSTEM"), "kind"), (BindingEventType(add + "\0"), "kind"),
                ("object:bounds-changed:", "kind-empty"), (add + ":", "kind-empty"),
                ("object:state-changed:showing:system", "kind-system"),
                ("object:property-change:accessible-name:system", "kind-system"),
                (add + ":system:system", "kind-system"), (add + ":SYSTEM", "kind"),
                (add + ":system:extra", "kind"), (add + ":other", "kind"),
                (None, "kind-invalid"), ([add], "kind-invalid"), ("", "kind-invalid")):
            with self.subTest(kind=kind):
                reason = self.question("empty-add", kinds={add: kind})
                self.assertEqual(reason, "firefox-permission-request-presentation-await-" + cause)
                self.assertEqual((self.keys, self.samples), (["Return"], []))
                self.assertEqual(self.listener.deregister.call_count, self.listener.register_with_app.call_count)
                data = dict(reason=reason, observations=list(self.check.FIREFOX_VISIT[:16]), outcome="FAIL",
                            viewports=[dict(width=960, height=700)]*2)
                self.assertIsNotNone(self.read(**data))
                self.assertIsNone(self.read(**{**data, "reason": reason + "-private"}))

    def test_no_decision_without_one_live_settled_question(self):
        for fault, detail in (("registration", "registration"), ("stale", "before-stale"), ("missing", "timeout"),
                              ("bounds", "timeout"), ("empty-bounds", "timeout"), ("empty-replaced", "identity"),
                              ("unrelated", "timeout"), ("duplicate", "settle-identity"), ("departed", "settle-departed"),
                              ("late", "settle-movement"), ("text", "settle-changed"), ("lineage", "identity"),
                              ("lost", "settle-source"), ("selection", "settle-context"),
                              ("deactivated", "settle-context"), ("fixture", "context"), ("crossed", "identity"),
                              ("late-between", "settle-movement"), ("pair-changed", "identity"),
                              ("pair-competing", "settle-identity"),
                              ("pair-add-detached", "settle-parent"), ("pair-add-reparented", "settle-parent"),
                              ("pair-add-competing", "settle-identity"),
                              ("pair-missing", "identity"), ("popup-index", "await-removal"),
                              ("popup-twice", "await-removal"), ("popup-opaque", "await-removal"),
                              ("popup-owner", "await-removal"), ("popup-edge", "await-removal"),
                              ("popup-reused", "await-identity"), ("unknown", "await-unknown"),
                              ("kind", "before-kind"), ("limit", "await-limit"), ("foreign", "await-source"),
                              ("payload", "await-add-absent"), ("parent", "await-parent"), ("role", "await-role"),
                              ("hidden", "await-state"), ("defunct", "await-state"),
                              ("pump", "iteration"), ("pump-result", "pump"), ("drain", "drain")):
            with self.subTest(fault=fault):
                reason = self.question(fault)
                self.assertEqual(reason, "firefox-permission-request-presentation-" + detail)
                before = fault in ("registration", "stale", "kind", "pump", "pump-result", "drain")
                self.assertEqual(self.keys, [] if before else ["Return"])
                sampled = ("fixture", "crossed", "lineage", "empty-replaced", "late-between", "pair-changed", "pair-missing")
                self.assertEqual(len(self.samples), int(fault in sampled))
                self.assertEqual(self.listener.deregister.call_count, self.listener.register_with_app.call_count)
                steps = list(self.check.FIREFOX_VISIT[:16])
                data = dict(reason=reason, observations=steps, outcome="FAIL", viewports=[dict(width=960, height=700)]*2)
                self.assertIsNotNone(self.read(**data))
                self.assertIsNone(self.read(**{**data, "observations": steps[:-1]}))
                self.assertIsNone(self.read(**{**data, "reason": reason + "-private"}))

    def test_two_disagreeing_offers_always_stop_without_a_third_vote(self):
        for fault, detail in (("geometry", "geometry"), ("wording", "wording"), ("identity", "topology")):
            with self.subTest(fault=fault):
                reason = self.question(fault)
                self.assertEqual(reason, "firefox-permission-request-complete-mismatch-" + detail)
                self.assertEqual(self.keys, ["Return"])
                self.assertEqual(len(self.samples), 2)
                self.assertEqual(self.listener.deregister.call_count, self.listener.register_with_app.call_count)

    def test_failed_listener_retirement_blocks_allow_and_preserves_a_prior_refusal(self):
        for fault, detail in (("none", "presentation-cleanup"), ("geometry", "complete-mismatch-geometry")):
            with self.subTest(fault=fault):
                self.assertEqual(self.question(fault, cleanup=False), "firefox-permission-request-" + detail)
                self.assertEqual(self.keys, ["Return"])
                self.assertTrue(self.session.question_cleanup_failed)
                self.assertEqual(self.listener.deregister.call_count, self.listener.register_with_app.call_count)
                self.session.process = None
                with self.assertRaises(self.check.CheckFailure) as failed:
                    self.session.retire()
                self.assertEqual(failed.exception.reason, "firefox-retirement")
