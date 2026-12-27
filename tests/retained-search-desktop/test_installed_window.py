from pathlib import Path
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

from journey_protocol import NativeReadFailure
from installed_window import InstalledWindow, WindowFailure, _ClientProcess, _command, _native_rows, _owned_xid

_TITLE = "Kareero"
_PID = 340
_XID = 0x480
_BOX = b"""xwininfo: Window id: 0x480 "Kareero"
  Absolute upper-left X:  30
  Absolute upper-left Y:  40
  Width: 960
  Height: 700
  Map State: IsViewable
"""


class DesktopCommandTests(unittest.TestCase):
    def test_raw_focus_command_reports_closed_outcomes_without_data(self):
        import subprocess
        from installed_window import _command

        arguments = ("xdotool", "getwindowfocus", "-f")
        for cutoff, error, result in (
            ("timeout", subprocess.TimeoutExpired(arguments, 4, output=b"private"), None),
            ("launch", OSError("private"), None),
            ("exit", None, SimpleNamespace(returncode=1, stdout=b"private")),
            ("output", None, SimpleNamespace(returncode=0, stdout=b"q" * 65537)),
        ):
            with self.subTest(cutoff=cutoff), patch("installed_window.subprocess.run", side_effect=error, return_value=result) as run:
                with self.assertRaises(RuntimeError) as failure:
                    _command(*arguments)
                self.assertEqual(failure.exception.reason, f"cmd-raw-focus-{cutoff}")
                self.assertNotIn("private", str(failure.exception))
                self.assertEqual(run.call_args.kwargs["timeout"], 4)
                self.assertEqual(run.call_count, 1)


class NativeNode:
    def __init__(self, role, name="", *, pid=_PID, text=None, children=(), states=(), labels=(), xml=""):
        self.role, self.name, self.pid, self.text = role, name, pid, text
        self.children, self.states, self.labels, self.xml = children, states, labels, xml

    def get_process_id(self):
        return self.pid

    def getRoleName(self):
        return self.role

    def getState(self):
        return SimpleNamespace(contains=self.states.__contains__)

    def get_interfaces(self):
        return ["Text", "Component"] if self.text is not None else ["Component"]

    @property
    def characterCount(self):
        return len(self.text)

    def queryText(self):
        return self

    def getText(self, start, end):
        return self.text[start:end]

    def getRelationSet(self):
        if not self.labels:
            return []
        return [SimpleNamespace(getRelationType=lambda: "labelled by",
                                getNTargets=lambda: len(self.labels),
                                getTarget=lambda i: self.labels[i])]

    def queryComponent(self):
        return self

    def getExtents(self, coordinates):
        return SimpleNamespace(x=35, y=50, width=100, height=20)

    def getAttributes(self):
        return [f"xml-roles:{self.xml}"] if self.xml else []

    @property
    def childCount(self):
        return len(self.children)

    def __getitem__(self, index):
        return self.children[index]


def native_library():
    return SimpleNamespace(DESKTOP_COORDS=0, RELATION_LABELLED_BY="labelled by",
                           **{f"STATE_{flag}": flag for flag in (
                               "ACTIVE", "VISIBLE", "SHOWING", "FOCUSED", "EDITABLE", "ENABLED", "SENSITIVE",
                           )})


class InstalledIdentityTests(unittest.TestCase):
    def test_requires_exact_owned_window_and_refuses_a_competing_same_title(self):
        original = b"0x00000480  0 340 host Kareero\n"
        self.assertEqual(_owned_xid(original, _PID), _XID)
        for ambiguous in (original + b"0x00000481  0 341 host Kareero\n",
                          original + b"0x00000481  0 340 host Other\n",
                          b"0x00000480  0 341 host Kareero\n",
                          b"0x00000480  0 340 host Replacement\n"):
            with self.subTest(ambiguous=ambiguous), self.assertRaises(WindowFailure):
                _owned_xid(ambiguous, _PID, allow_missing=True)

    def test_native_rows_use_original_paths_labels_and_own_text(self):
        label = NativeNode("label", text="Goal title", states=("VISIBLE",))
        field = NativeNode("entry", text="Synthetic goal", labels=(label,),
                           states=("VISIBLE", "SHOWING", "FOCUSED", "EDITABLE"))
        page = NativeNode("section", children=(label, field), xml="region", states=("VISIBLE",))
        frame = NativeNode("frame", _TITLE, children=(page,), states=("VISIBLE", "SHOWING"))
        rows = _native_rows(frame, native_library(), lambda pid: pid == _PID)
        self.assertEqual([row["path"] for row in rows], [(), (0,), (0, 0), (0, 1)])
        self.assertEqual(rows[1]["xml_roles"], "region")
        self.assertEqual(rows[2]["text"], "Goal title")
        self.assertIsNone(rows[2]["rect"])
        self.assertEqual(rows[3]["labelled_by"], "Goal title")
        self.assertEqual(rows[3]["text"], "Synthetic goal")
        self.assertIs(rows[3]["identity"], field)
        self.assertEqual(rows[3]["rect"], (35, 50, 100, 20))

    def test_reads_both_wrapped_options_without_taking_text_from_the_checkbox(self):
        for available in (False, True):
            with self.subTest(available=available):
                frame, heading, internships, keep, _, _, _ = self.search_form(available)
                rows = _native_rows(frame, native_library(), lambda pid: pid == _PID)
                by_identity = {row["identity"]: row for row in rows}
                self.assertEqual(by_identity[heading]["text"], "Find Swiss vacancies")
                self.assertIsNone(by_identity[heading]["labelled_by"])
                self.assertEqual(by_identity[internships]["labelled_by"], "Internships only")
                self.assertEqual(by_identity[keep]["labelled_by"], "Keep this search on this device")
                self.assertEqual("SHOWING" in by_identity[keep]["states"], available)
                self.assertEqual("SENSITIVE" in by_identity[keep]["states"], available)

    def test_reads_direct_heading_label_in_the_same_frame_as_both_options(self):
        for conflicting in (False, True):
            with self.subTest(conflicting=conflicting):
                frame, _, internships, keep, _, _, _ = self.search_form()
                visible = ("VISIBLE", "SHOWING")
                heading = NativeNode("heading", "Saved opportunities", text="Saved opportunities", states=visible)
                name = "Another section" if conflicting else "Saved opportunities"
                section = NativeNode("section", name, children=(heading,), labels=(heading,), states=visible)
                frame.children += (section,)
                if conflicting:
                    with self.assertRaises(NativeReadFailure) as failure:
                        _native_rows(frame, native_library(), lambda pid: pid == _PID)
                    self.assertEqual(failure.exception.label_detail, "conflict")
                else:
                    rows = _native_rows(frame, native_library(), lambda pid: pid == _PID)
                    labels = {row["identity"]: row["labelled_by"] for row in rows}
                    self.assertEqual(labels[section], "Saved opportunities")
                    self.assertEqual(labels[internships], "Internships only")
                    self.assertEqual(labels[keep], "Keep this search on this device")

    def test_wrapping_text_object_must_agree_with_the_bound_static_literal(self):
        for content, expected in (
            ("\ufffc Internships only", None), ("\ufffc Another option", "conflict"),
            ("Internships only \ufffc", "conflict"), ("\ufffc \ufffc Internships only", "conflict"),
        ):
            with self.subTest(content=content):
                frame, _, control, _, wrapper, _, _ = self.search_form()
                wrapper.text = content
                if expected is None:
                    rows = _native_rows(frame, native_library(), lambda pid: pid == _PID)
                    row, = (row for row in rows if row["identity"] is control)
                    self.assertEqual(row["labelled_by"], "Internships only")
                else:
                    with self.assertRaises(NativeReadFailure) as failure:
                        _native_rows(frame, native_library(), lambda pid: pid == _PID)
                    self.assertEqual(failure.exception.label_detail, expected)

    def test_flattened_checkbox_wrapper_requires_independent_name_and_matching_text(self):
        for case, name, content, expected in (
            ("exact", "Internships only", "\ufffc Internships only", None),
            ("changed", "Internships only", "\ufffc Another option", "conflict"),
            ("wrong side", "Internships only", "Internships only \ufffc", "conflict"),
            ("marker alone", "", "\ufffc", "literal"),
            ("no name", "", "\ufffc Internships only", "conflict"),
            ("rival child", "Internships only", "\ufffc Internships only", "conflict"),
        ):
            with self.subTest(case=case):
                frame, _, control, _, wrapper, _, _ = self.search_form()
                wrapper.name = name
                wrapper.text = content
                wrapper.children = (control,)
                if case == "rival child":
                    wrapper.children += (NativeNode("check box", "Internships only", states=("VISIBLE", "SHOWING")),)
                if expected is None:
                    rows = _native_rows(frame, native_library(), lambda pid: pid == _PID)
                    row, = (row for row in rows if row["identity"] is control)
                    self.assertEqual(row["labelled_by"], "Internships only")
                else:
                    with self.assertRaises(NativeReadFailure) as failure:
                        _native_rows(frame, native_library(), lambda pid: pid == _PID)
                    self.assertEqual(failure.exception.label_detail, expected)

    @staticmethod
    def search_form(available=True):
        visible = ("VISIBLE", "SHOWING")
        heading = NativeNode("heading", text="Find Swiss vacancies", states=visible)
        internships = NativeNode("check box", "Internships only", states=visible,
                                 children=(NativeNode("static", text="Control content", states=visible),))
        literal = NativeNode("static", text="Internships only", states=visible)
        wrapper = NativeNode("label", children=(internships, literal), states=visible)
        internships.labels = (wrapper,)
        keep_name = "Keep this search on this device"
        keep_states = (*visible, "SENSITIVE") if available else ()
        keep = NativeNode("check box", keep_name, states=keep_states)
        keep_literal = NativeNode("static", text=keep_name, states=keep_states)
        keep_children = (keep_literal, keep) if available else (keep,)
        keep_label = NativeNode("label", keep_name, children=keep_children, states=keep_states)
        keep.labels = (keep_label,)
        form = NativeNode("form", children=(heading, wrapper, keep_label), states=visible)
        frame = NativeNode("frame", _TITLE, children=(form,), states=visible)
        return frame, heading, internships, keep, wrapper, literal, keep_label

    def test_refuses_bad_label_bindings_without_using_control_name(self):
        for problem, expected in (
            ("foreign", "native-owner"), ("off-frame", "conflict"), ("defunct", "native-change"),
            ("duplicate", "duplicate"), ("multiple-targets", "cardinality"), ("no-literal", "literal"),
            ("placeholder", "literal"), ("changed", "conflict"), ("extra", "conflict"),
            ("other-control", "conflict"), ("source-name", "conflict"), ("bridge", "bridge"),
        ):
            with self.subTest(problem=problem):
                frame, _, control, keep, wrapper, literal, keep_label = self.search_form()
                if problem == "foreign":
                    control.labels = (NativeNode("label", "Internships only", pid=712),)
                elif problem == "off-frame":
                    control.labels = (NativeNode("label", "Internships only"),)
                elif problem == "defunct":
                    wrapper.states = ("DEFUNCT",)
                elif problem == "duplicate":
                    control.getRelationSet = Mock(return_value=control.getRelationSet() * 2)
                elif problem == "multiple-targets":
                    control.labels = (wrapper, keep_label)
                elif problem == "no-literal":
                    wrapper.children = (control,)
                elif problem == "placeholder":
                    literal.text = "\ufffc"
                elif problem == "changed":
                    literal.name = "Different label"
                elif problem == "extra":
                    wrapper.children += (NativeNode("static", "Extra", states=("VISIBLE", "SHOWING")),)
                elif problem == "other-control":
                    wrapper.children = (control, keep, literal)
                elif problem == "source-name":
                    control.name = "Different option"
                elif problem == "bridge":
                    control.getRelationSet = Mock(side_effect=RuntimeError("private"))
                library = native_library()
                library.STATE_DEFUNCT = "DEFUNCT"
                with self.assertRaises(NativeReadFailure) as failure:
                    _native_rows(frame, library, lambda pid: pid == _PID)
                if expected.startswith("native-"):
                    self.assertEqual(failure.exception.reason, expected)
                else:
                    self.assertEqual(failure.exception.reason, "native-label")
                    self.assertEqual(failure.exception.label_detail, expected)
                self.assertNotIn("private", str(failure.exception))

    def test_first_native_label_predicate_reports_only_the_fixed_source_and_issue(self):
        for fault, source, issue, legacy in (
            ("duplicate", "checkbox", "relation-duplicate", "duplicate"),
            ("cardinality", "checkbox", "relation-count", "cardinality"),
            ("off-frame", "checkbox", "target-binding", "conflict"),
            ("aliased", "checkbox", "target-binding", "conflict"),
            ("target role", "checkbox", "target-role", "conflict"),
            ("editable", "checkbox", "target-editable", "conflict"),
            ("nonliteral", "checkbox", "nonliteral", "literal"),
            ("name mismatch", "checkbox", "name-mismatch", "conflict"),
            ("child count", "checkbox", "child-count", "conflict"),
            ("child shape", "checkbox", "child-shape", "conflict"),
            ("visibility", "checkbox", "visibility", "conflict"),
            ("missing text", "checkbox", "missing-text", "literal"),
            ("bridge", "other", "interface", "bridge"),
        ):
            with self.subTest(fault=fault):
                frame, _, control, keep, wrapper, literal, keep_label = self.search_form()
                if fault == "duplicate":
                    control.getRelationSet = Mock(return_value=control.getRelationSet() * 2)
                elif fault == "cardinality":
                    control.labels = (wrapper, keep_label)
                elif fault == "off-frame":
                    control.labels = (NativeNode("label", "private"),)
                elif fault == "aliased":
                    frame.children += (wrapper,)
                elif fault == "target role":
                    wrapper.role = "push button"
                elif fault == "editable":
                    wrapper.states += ("EDITABLE",)
                elif fault == "nonliteral":
                    literal.text = "\ufffc"
                elif fault == "name mismatch":
                    control.name = "private"
                elif fault == "child count":
                    wrapper.children += (NativeNode("static", "private"),)
                elif fault == "child shape":
                    wrapper.children = (control, NativeNode("push button", "private"))
                elif fault == "visibility":
                    literal.states = ()
                elif fault == "missing text":
                    wrapper.children = (control,)
                elif fault == "bridge":
                    control.role = "made up private role"
                    control.getRelationSet = Mock(side_effect=RuntimeError("private"))
                library = native_library()
                library.STATE_EDITABLE = "EDITABLE"
                with self.assertRaisesRegex(NativeReadFailure, "^native-label$") as failure:
                    _native_rows(frame, library, lambda pid: pid == _PID)
                self.assertEqual(failure.exception.label_detail, legacy)
                self.assertEqual(failure.exception.label_source, source)
                self.assertEqual(failure.exception.label_issue, issue)
                self.assertNotIn("private", str(failure.exception))

    def test_refuses_equal_count_replacement_of_the_literal_child(self):
        class ChangedLabel(NativeNode):
            def __getitem__(self, index):
                value = super().__getitem__(index)
                if index == 1:
                    if self.qualified:
                        return NativeNode("static", text=value.text, states=value.states)
                    self.qualified = True
                return value

        frame, heading, control, _, label, _, keep_label = self.search_form()
        replacement = ChangedLabel("label", children=label.children, states=label.states)
        replacement.qualified = False
        frame.children[0].children = (heading, replacement, keep_label)
        control.labels = (replacement,)
        with self.assertRaises(NativeReadFailure) as failure:
            _native_rows(frame, native_library(), lambda pid: pid == _PID)
        self.assertEqual(failure.exception.reason, "native-label")
        self.assertEqual(failure.exception.label_detail, "conflict")

    def test_native_tree_distinguishes_valid_changing_count_from_malformed_count_and_defunct(self):
        class Counted(NativeNode):
            @property
            def childCount(self):
                return next(self.counts)

        for counts, reason in (((0, 1), "native-change"), ((0, -1), "native-limit"),
                               ((0, True), "native-limit")):
            root = Counted("frame")
            root.counts = iter(counts)
            with self.subTest(counts=counts), self.assertRaisesRegex(NativeReadFailure, f"^{reason}$"):
                _native_rows(root, native_library(), lambda pid: pid == _PID)
        library = native_library()
        library.STATE_DEFUNCT = "DEFUNCT"
        with self.assertRaisesRegex(NativeReadFailure, "^native-change$"):
            _native_rows(NativeNode("frame", states=("DEFUNCT",)), library, lambda pid: pid == _PID)

    def test_native_scan_refuses_foreign_nodes_and_ambiguous_label_relations(self):
        label = NativeNode("label", text="Aim", states=("VISIBLE",))
        foreign = NativeNode("label", "Foreign", pid=712)
        for children in ((foreign,), (NativeNode("entry", text="", labels=(foreign,)),),
                         (NativeNode("entry", text="", labels=(label, label)),)):
            with self.subTest(children=children), self.assertRaises(NativeReadFailure):
                _native_rows(NativeNode("frame", children=children), native_library(), lambda pid: pid == _PID)


class InstalledWindowTests(unittest.TestCase):
    def setUp(self):
        self.binary = Path("/fixture/kareero")
        self.digest = "a" * 64
        self.process = Mock(pid=_PID)
        self.process.poll.return_value = None
        self.process.wait.return_value = 0
        self.stamp = _ClientProcess(parent=60, group=_PID, session=_PID, start=72, uid=1000, inode=77)
        self.current = self.stamp
        self.foreground = _XID
        self.inventory = b"0x00000480  0 340 host Kareero\n"
        self.command = Mock(side_effect=self.run_command)
        self.guard_calls = []
        self.native = Mock(return_value=[{"test": "window owns the tree"}])
        mocks = {
            "_installed_image": lambda image, digest: (self.binary, (4, 5)),
            "_process_stamp": lambda pid: self.current,
            "_current_image": lambda pid: (self.binary, (4, 5)),
            "_children": lambda pid: self.guard_calls.append(pid) or (),
            "_command": self.command,
            "_installed_tree": self.native,
        }
        for name, binding in mocks.items():
            active = patch(f"installed_window.{name}", binding)
            active.start()
            self.addCleanup(active.stop)
        for name, value in (("getuid", 1000), ("geteuid", 1000), ("getpid", 60)):
            active = patch(f"installed_window.os.{name}", return_value=value)
            active.start()
            self.addCleanup(active.stop)

    def run_command(self, *args):
        method = args[:2]
        if method == ("wmctrl", "-lp"):
            return self.inventory
        if method == ("xdotool", "getactivewindow"):
            return str(self.foreground).encode()
        if method == ("xwininfo", "-id"):
            return _BOX
        if method == ("wmctrl", "-ic"):
            self.inventory = b""
        return b""

    def test_readiness_replaces_only_an_explicitly_changing_frame(self):
        window = InstalledWindow(self.process, self.binary, self.digest)
        self.native.side_effect = [NativeReadFailure("native-change"), [{}]]
        window.ready()
        self.assertEqual(self.native.call_count, 2)

    def test_checks_foreground_after_native_read_and_before_any_keyboard_input(self):
        window = InstalledWindow(self.process, self.binary, self.digest)
        window.ready()
        window.key("Tab")
        self.assertIn(("xdotool", "key", "--clearmodifiers", "Tab"), [call.args for call in self.command.call_args_list])
        self.native.side_effect = lambda *args: setattr(self, "foreground", _XID + 1) or []
        with self.assertRaisesRegex(WindowFailure, "^foreground$"):
            window.snapshot()
        with self.assertRaisesRegex(WindowFailure, "^foreground$"):
            window.key("Return")
        with self.assertRaisesRegex(WindowFailure, "^foreground$"):
            window.client()
        self.assertNotIn(("xdotool", "key", "--clearmodifiers", "Return"), [call.args for call in self.command.call_args_list])

    def test_first_client_tab_requires_actual_x_input_focus_and_late_clock(self):
        window = InstalledWindow(self.process, self.binary, self.digest)
        window.ready()
        focused = _XID
        commands = []

        def observe_command(*args):
            commands.append(args)
            if args == ("xdotool", "getwindowfocus", "-f"):
                return str(focused).encode()
            return self.run_command(*args)

        self.command.side_effect = observe_command
        self.assertTrue(window.keyboard_owner())
        focused += 1
        with self.assertRaisesRegex(NativeReadFailure, "^native-owner$"):
            window.keyboard_entry_tab(lambda: self.fail("no dispatch after focus loss"))
        focused = _XID
        with self.assertRaisesRegex(NativeReadFailure, "^native-limit$"):
            def expired():
                raise NativeReadFailure("native-limit")

            window.keyboard_entry_tab(expired)
        self.assertFalse(any(args[:2] == ("xdotool", "key") for args in commands))
        window.keyboard_entry_tab(lambda: commands.append(("clock",)))
        self.assertEqual(commands[commands.index(("clock",)) + 1], ("xdotool", "key", "--clearmodifiers", "Tab"))

    def test_goal_tab_distinguishes_the_active_reads_and_never_reissues_input(self):
        from journey_protocol import checked_task
        import subprocess

        window = InstalledWindow(self.process, self.binary, self.digest)
        window.ready()
        for cutoff, expected_keys in (("active-before-tab", 0), ("tab", 1), ("active-after-tab", 1)):
            with self.subTest(cutoff=cutoff):
                sent = []
                reads = []

                def perform(*args, **kwargs):
                    command = args[0]
                    if command[:2] == ("xdotool", "getactivewindow"):
                        reads.append(command)
                        if (cutoff == "active-before-tab" and not sent) or (cutoff == "active-after-tab" and sent):
                            raise subprocess.TimeoutExpired(command, 4)
                    if command[:2] == ("xdotool", "key"):
                        sent.append(command)
                        if cutoff == "tab":
                            raise subprocess.TimeoutExpired(command, 4)
                    return SimpleNamespace(returncode=0, stdout=self.run_command(*command))

                with patch("installed_window._command", _command), patch("installed_window.subprocess.run", side_effect=perform):
                    with self.assertRaises(RuntimeError) as failure:
                        checked_task("goal-old-start", window.key, "Tab")
                self.assertEqual(failure.exception.reason, f"goal-old-start-cmd-{cutoff}-timeout")
                self.assertEqual(len(sent), expected_keys)
                self.assertEqual(len(reads), 2 if cutoff == "active-after-tab" else 1)

    def test_disputes_replaced_generation_and_refuses_unapproved_keyboard_input(self):
        window = InstalledWindow(self.process, self.binary, self.digest)
        window.ready()
        for value in ("bad\nkeyboard", "--option", "x" * 201):
            with self.assertRaisesRegex(WindowFailure, "^input$"):
                window.type_text(value)
        with self.assertRaisesRegex(WindowFailure, "^input$"):
            window.key("Alt+F4")
        self.current = _ClientProcess(**(vars(self.stamp) | {"start": self.stamp.start + 1}))
        with self.assertRaisesRegex(WindowFailure, "^process$"):
            window.key("Tab")

    def test_normal_wm_close_requires_zero_and_confirmed_group_retirement(self):
        window = InstalledWindow(self.process, self.binary, self.digest)
        window.ready()
        with patch("installed_window.os.killpg", side_effect=ProcessLookupError) as group:
            window.close()
        self.assertIn(("wmctrl", "-ic", hex(_XID)), [call.args for call in self.command.call_args_list])
        group.assert_called_once_with(_PID, 0)

        self.inventory = b"0x00000480  0 340 host Kareero\n"
        self.process.wait.return_value = 1
        window = InstalledWindow(self.process, self.binary, self.digest)
        window.ready()
        with self.assertRaisesRegex(WindowFailure, "^retirement$"):
            window.close()


if __name__ == "__main__":
    unittest.main()
