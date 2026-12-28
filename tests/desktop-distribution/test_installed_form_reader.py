"""Bound the private observer and authorize form actions only on matching live fields."""

import json
from itertools import count
import subprocess
import sys
from pathlib import Path
import unittest
from types import SimpleNamespace
from unittest.mock import Mock, call, patch

from test_installed_desktop_window import load_window as captured_window
import installed_form_reader as reader
from test_installed_packet_window import load_window as entered_window
import installed_packet_question as question


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


IDENTITIES = count()


def choice(name="Include a confirmed fact", **changes):
    row = {"name": name, "labelled_by": name, "role": "check box", "text": "",
           "rect": [10, 10, 200, 30],
           "id": next(IDENTITIES), "parent": None, "depth": 0,
           "states": {"VISIBLE", "SHOWING", "FOCUSABLE", "ENABLED", "SENSITIVE", "FOCUSED"}}
    row.update(changes)
    return row


class LiveReferenceControls(unittest.TestCase):
    def test_reviewed_owner_diagnostics_are_closed_at_both_boundaries_and_stay_out_of_legacy_readers(self):
        expected = {
            "owner-roots", "owner-family", "owner-app-family", "owner-app-proxy",
            "owner-desktop-app", "owner-web-app", "owner-crossing-absent",
            "owner-crossing-inventory", "owner-crossing-binding", "owner-frame-document",
            "owner-document-binding", "owner-local-transition", "owner-final-generation",
        }
        self.assertEqual(reader.LIVE_OWNER_DIAGNOSTICS, expected)
        for fault in expected | {"owner"}:
            with self.subTest(fault=fault):
                failure = ValueError("reader-" + fault)
                expected_wire = ("reader-fault:" + fault).encode()
                self.assertEqual(reader.failure_message(failure, reviewed=True), expected_wire)
                if fault != "owner":
                    self.assertEqual(reader.failure_message(failure), b"reader-fault:unclassified")
                for boundary in reader.LIVE_STEPS:
                    self.assertEqual(reader.diagnostic_reason(None, boundary, expected_wire), boundary + "-reader-" + fault)
                    self.assertIn(boundary + "-reader-" + fault, reader.REVIEWED_READER_FAILURES)
                    self.assertEqual(reader.diagnostic_reason(None, boundary, expected_wire + b"-native-value"),
                                     boundary + "-reader-unclassified")

    def test_equal_independent_proxies_retain_the_reference_without_serializing_the_transport(self):
        class Proxy:
            __hash__ = None

            def __init__(self, identity):
                self.identity = identity

            def __eq__(self, other):
                return isinstance(other, Proxy) and self.identity == other.identity

            def __str__(self):
                raise AssertionError("Native identity cannot be read from a proxy string")

        generation = (42, "original")
        for protected in ("owner root", "embedding seam", "attachment", "digest", "save"):
            with self.subTest(protected=protected):
                session = reader.LiveReferences()
                native = object()
                original = Proxy(native)
                reference = session.reference(original, generation)
                self.assertEqual(session.reference(Proxy(native), generation), reference)
                self.assertNotEqual(session.reference(Proxy(object()), generation), reference)
                with self.assertRaises((ValueError, RuntimeError)):
                    session.reference(Proxy(native), (42, "replaced"))


    def test_retained_transport_refuses_malformed_out_of_order_or_repeated_frames(self):
        from installed_inbox_check import CheckFailure

        window = SimpleNamespace(process=SimpleNamespace(pid=42), generation="123", window="0x29")
        client = (0, 0, 960, 700)
        for command, payload, extra in (
            (reader.LIVE_STEPS[1], b"[]", b""),
            (reader.LIVE_STEPS[0], b"[]", b""),
            (reader.LIVE_STEPS[0], b"not-json", b""),
            (reader.LIVE_STEPS[0], b"[]", b"unsolicited"),
        ):
            with self.subTest(command=command, payload=payload, extra=extra):
                session = reader.ReviewedWordReader(window)
                instance = Mock()
                instance.poll.return_value = None

                def receive():
                    session.buffer.extend(extra)
                    challenge = b"b" * 32 if payload == b"[]" and not extra else b"a" * 32
                    return command.encode() + b" " + challenge + b" " + payload

                with (patch.object(reader.subprocess, "Popen", return_value=instance) as launch,
                      patch.object(reader.secrets, "token_hex", return_value="a" * 32),
                      patch.object(reader.time, "monotonic", return_value=0),
                      patch.object(session, "recv", side_effect=receive),
                      self.assertRaisesRegex(CheckFailure, "^reviewed-word-pre-tab-reader-")):
                    session.request(reader.LIVE_STEPS[0], client, 15)
                launch.assert_called_once()
                self.assertEqual(session.step, 0)

    def test_live_first_transient_requires_two_complete_agreeing_rechecks_with_same_deadline(self):
        from installed_inbox_check import CheckFailure

        client = (0, 0, 960, 700)
        window = SimpleNamespace(process=SimpleNamespace(pid=42), generation="123", window="0x29",
                                 active=Mock(), client=Mock(return_value=client))
        first = [{"native": (42, "123", "a" * 32, "a" * 32), "states": {"FOCUSED"}}]
        for transient, agrees in ((False, True), (True, True), (True, False)):
            with self.subTest(transient=transient, agrees=agrees):
                desktop = SimpleNamespace(input_command=lambda name, *_args, **_kwargs:
                                          "41" if name == "xdotool" else "0x29 0 42 synthetic Kareero")
                second = first if agrees else [dict(first[0], states=set())]
                responses = [None, first, second] if transient else [first]
                live = SimpleNamespace(request=Mock(side_effect=responses))
                window.active.reset_mock()
                with (patch.dict(sys.modules, {"installed_desktop_window": desktop}),
                      patch.object(reader.time, "monotonic", return_value=0),
                      patch.object(reader.time, "sleep") as sleep):
                    if agrees:
                        self.assertEqual(reader.reviewed_word_snapshot(window, reader.LIVE_STEPS[0], session=live),
                                         (first, client))
                    else:
                        with self.assertRaisesRegex(CheckFailure, "^reviewed-word-pre-tab-disagreement$"):
                            reader.reviewed_word_snapshot(window, reader.LIVE_STEPS[0], session=live)
                self.assertEqual(live.request.call_args_list, [call(reader.LIVE_STEPS[0], client, 15)] * len(responses))
                self.assertGreaterEqual(window.active.call_count, len(responses) + 1)
                sleep.assert_not_called()

    def test_live_wire_rejects_consistent_sibling_application_for_the_root_and_frame(self):
        def node(index, parent, role, owner, token, app):
            return {"id": index, "parent": parent, "depth": index, "role": role,
                    "name": "Kareero" if role == "frame" else "", "native": (owner, "123", token * 32, app * 32),
                    "states": {"VISIBLE", "SHOWING"}, "rect": (0, 0, 960, 700)}

        for app in ("a", "e"):
            with self.subTest(app=app):
                rows = [node(0, None, "application", 42, "a", app), node(1, 0, "frame", 42, "b", app),
                        node(2, 1, "document web", 43, "c", "f"), node(3, 2, "push button", 43, "d", "f")]
                rows[-1]["states"].add("FOCUSED")
                index = reader.tree_index(rows)
                for _ in range(2):
                    if app == "a":
                        reader.verify_reviewed_document(rows, index, 42, (0, 0, 960, 700), live=True)
                    else:
                        with self.assertRaisesRegex(ValueError, "^reader-owner-frame-document$"):
                            reader.verify_reviewed_document(rows, index, 42, (0, 0, 960, 700), live=True)

    def test_retirement_requires_eof_zero_exit_and_no_process_group(self):
        from installed_inbox_check import CheckFailure

        for fault in ("none", "surplus", "failed-exit", "stray-child", "blocked-eof"):
            with self.subTest(fault=fault):
                subject = SimpleNamespace(process=SimpleNamespace(pid=42), generation="123", window="0x29")
                session = reader.ReviewedWordReader(subject)
                session.step = 2
                session.child = Mock()
                session.child.wait.return_value = int(fault == "failed-exit")
                session.deadline = 15
                session.client = (0, 0, 960, 700)
                session.witness = Mock(return_value=session.client)
                with (patch.object(reader.time, "monotonic", return_value=0),
                      patch.object(reader.select, "select", return_value=([] if fault == "blocked-eof" else [object()], [], [])),
                      patch.object(reader.os, "read", return_value=b"x" if fault == "surplus" else b""),
                      patch.object(reader, "group_gone", return_value=fault != "stray-child")):
                    if fault == "none":
                        self.assertEqual(session.finish(), 15)
                        session.witness.assert_called_once()
                    else:
                        with self.assertRaisesRegex(CheckFailure, "^reviewed-word-pre-return-"):
                            session.finish()
                        session.witness.assert_not_called()
                session.child.stdin.close.assert_called_once()


class CachedNode:
    """Simulate a bus proxy retaining properties from an editor that was just replaced."""

    def __init__(self, role, name='', *, previous='', states=(), text='', old_text='', children=(), labels=(), stale_children=False):
        self.role = role
        self.actual_name, self.previous_name = name, previous
        self.actual_states = set(states) | ({'VISIBLE'} if role == 'label' else set())
        self.actual_text, self.previous_text = text, old_text
        self.children = children
        self.parent = None
        for child in children:
            child.parent = self
        self.labels = labels
        self.stale_children = stale_children
        self.refreshes = 0
        self.identity_reads = 0

    def get_process_id(self):
        self.identity_reads += 1
        return 42

    def clear_cache(self):
        if self.identity_reads == 0:
            raise AssertionError('refresh before identity')
        self.refreshes += 1

    def getRoleName(self):
        return self.role

    @property
    def name(self):
        return self.actual_name if self.refreshes else self.previous_name

    @property
    def childCount(self):
        return 0 if self.stale_children and not self.refreshes else len(self.children)

    def getChildAtIndex(self, index):
        return self.children[index]

    def get_parent(self):
        return self.parent

    def getState(self):
        flags = self.actual_states if self.refreshes else set()
        return SimpleNamespace(contains=lambda state: state in flags)

    def getRelationSet(self):
        if not self.refreshes or not self.labels:
            return []
        return [SimpleNamespace(getRelationType=lambda: 'labelled-by', getNTargets=lambda: len(self.labels),
                                getTarget=lambda index: self.labels[index])]

    def queryText(self):
        value = self.actual_text if self.refreshes else self.previous_text
        return SimpleNamespace(characterCount=len(value), getText=lambda start, end: value[start:end])

    def queryComponent(self):
        return SimpleNamespace(getExtents=lambda _: SimpleNamespace(x=10, y=12, width=120, height=20))


def read_cached_fields(*fields, include_targets=True):
    targets = []
    if include_targets:
        for field in fields:
            for target in field.labels:
                if target not in fields and target not in targets:
                    targets.append(target)
    root = CachedNode('application', children=(*fields, *targets))
    return read_cached_roots(root)


def read_cached_roots(*roots, read=reader.read_form, args=(42, '42'), options=None, reviewed_client=None):
    desktop = SimpleNamespace(childCount=len(roots), getChildAtIndex=lambda index: roots[index], clear_cache=lambda: None)
    for root in roots:
        root.parent = desktop
    at = SimpleNamespace(Registry=SimpleNamespace(getDesktop=lambda _: desktop), RELATION_LABELLED_BY='labelled-by',
                         DESKTOP_COORDS='desktop', **{'STATE_' + flag: flag for flag in reader.STATES | {'ACTIVE', 'DEFUNCT'}})
    gi = SimpleNamespace(GLib=SimpleNamespace(Error=RuntimeError))
    with patch.dict(sys.modules, {'pyatspi': at, 'gi': SimpleNamespace(repository=gi), 'gi.repository': gi}), \
            patch.object(reader, 'original_process') as original, \
            patch.object(reader, 'owned', return_value=True), \
            patch.object(reader, 'proc_identity', return_value=(1000, 1, '42')):
        settings = dict(options or {})
        if reviewed_client is not None:
            settings['reviewed_client'] = reviewed_client
        reviewed = settings.get('reviewed_client') is not None
        result = read(*args, **settings)
        expected = call(*args[:2], reviewed=True) if reviewed else call(*args[:2])
        original.assert_has_calls([expected, expected])
    return reader.decode_rows(json.dumps(result).encode(), reviewed=reviewed)


class EmbeddedNode(CachedNode):
    def __init__(self, role, pid, **options):
        super().__init__(role, **options)
        self.pid = pid
        self.application = pid
        self.index = 0

    def get_process_id(self):
        super().get_process_id()
        return self.pid

    def get_application(self):
        return self.application

    def get_index_in_parent(self):
        return self.index


def embedded_view():
    focused = {'FOCUSED', 'FOCUSABLE'}
    field = EmbeddedNode('check box', 84, name='Include a confirmed fact', states=choice()['states'])
    document = EmbeddedNode('document web', 84, children=[field], states=focused)
    pane = EmbeddedNode('scroll pane', 84, children=[document], states=focused)
    forward = EmbeddedNode('filler', 84, children=[pane])
    host = EmbeddedNode('filler', 42, children=[forward])
    returned = EmbeddedNode('filler', 84, children=[pane])
    returned.parent = host
    frame = EmbeddedNode('frame', 42, children=[host])
    root = EmbeddedNode('application', 42, children=[frame])
    return SimpleNamespace(root=root, host=host, forward=forward, returned=returned, pane=pane,
                           document=document, field=field)


def reviewed_view():
    client = (10, 12, 120, 20)
    button = EmbeddedNode('push button', 84, name='Save both Word files',
                          states=choice()['states'])
    document = EmbeddedNode('document web', 84, children=[button], states={'VISIBLE', 'SHOWING'})
    frame = EmbeddedNode('frame', 42, name='Kareero', children=[document], states={'VISIBLE', 'SHOWING'})
    root = EmbeddedNode('application', 42, children=[frame])
    for index, node in enumerate((root, frame, document, button)):
        node.path = f'/org/a11y/atspi/accessible/{index}'
        node.app = SimpleNamespace(bus_name=f':1.{node.pid}')
    return SimpleNamespace(root=root, frame=frame, document=document, button=button, client=client)


def reviewed_embedded_view(locator='fixture.socket'):
    view = embedded_view()
    view.frame = view.root.children[0]
    view.frame.actual_name = 'Kareero'
    view.frame.actual_states = {'VISIBLE', 'SHOWING'}
    view.document.actual_states = {'VISIBLE', 'SHOWING'}
    view.pane.actual_states = {'VISIBLE', 'SHOWING'}
    view.field.role = 'push button'
    view.field.actual_name = 'Save both Word files'
    for index, node in enumerate((view.root, view.frame, view.host, view.forward, view.pane,
                                  view.returned, view.document, view.field)):
        node.path = f'/org/a11y/atspi/accessible/{index}'
        node.app = SimpleNamespace(bus_name=f':1.{node.pid}')
    view.forward.app = SimpleNamespace(bus_name=locator)
    view.client = (10, 12, 120, 20)
    return view


def live_embedded_view(*, original_application):
    view = reviewed_embedded_view()
    view.web_app = EmbeddedNode('application', 84)
    view.web_app.application = view.web_app
    for node in (view.root, view.frame, view.host):
        node.application = view.root
    for node in (view.forward, view.returned, view.pane, view.document, view.field):
        node.application = view.root if original_application else view.web_app
    return view


def read_live_view(view, references, **options):
    desktop = SimpleNamespace(childCount=1, getChildAtIndex=lambda _: view.root, clear_cache=lambda: None)
    view.root.parent = desktop
    at = SimpleNamespace(Registry=SimpleNamespace(getDesktop=lambda _: desktop), RELATION_LABELLED_BY='labelled-by',
                         DESKTOP_COORDS='desktop', **{'STATE_' + flag: flag for flag in reader.STATES | {'ACTIVE', 'DEFUNCT'}})
    gi = SimpleNamespace(GLib=SimpleNamespace(Error=RuntimeError))
    with (patch.dict(sys.modules, {'pyatspi': at, 'gi': SimpleNamespace(repository=gi), 'gi.repository': gi}),
          patch.object(reader, 'original_process') as original,
          patch.object(reader, 'owned', side_effect=lambda pid, root: root == 42 and pid in (42, 84)),
          patch.object(reader, 'proc_identity', side_effect=lambda pid: (1000, 1, str(pid)))):
        rows = reader.read_form(42, '42', reviewed_client=view.client, references=references, **options)
        original.assert_has_calls([call(42, '42', reviewed=True)] * 2)
    return reader.decode_rows(json.dumps(rows).encode(), live=True)


class ReviewedWordReaderTests(unittest.TestCase):
    def test_live_embedded_witness_keeps_both_real_generations_in_each_coherent_application_shape(self):
        for original_application in (True, False):
            with self.subTest(original_application=original_application):
                view = live_embedded_view(original_application=original_application)
                references = reader.LiveReferences()
                first = read_live_view(view, references)
                second = read_live_view(view, references)
                self.assertEqual(first, second)
                root, frame, host, forward, pane, document, button = first
                root_token = root['native'][2]
                for row in (root, frame, host):
                    self.assertEqual(row['native'][:2], (42, '42'))
                    self.assertEqual(row['native'][3], root_token)
                web_rows = (forward, pane, document, button)
                for row in web_rows:
                    self.assertEqual(row['native'][:2], (84, '84'))
                    self.assertEqual(row['native'][3], forward['native'][3])
                self.assertEqual(forward['native'][3] == root_token, original_application)

    def test_scoped_landmark_reproves_observable_binding_and_keeps_identity_within_its_own_reader(self):
        view = live_embedded_view(original_application=True)
        path = (0, 0, 0, 0, 0, 0, 0)
        name = "Word file save result"

        def carrier(role="landmark", title=name):
            node = EmbeddedNode(role, 84, name=title, children=[view.field], states={"VISIBLE", "SHOWING"})
            node.parent = view.document
            node.application = view.root
            view.document.children = [node]
            return node

        original = carrier()
        scope = path, {path: ((84, "84"), "landmark", name, None)}
        references = reader.LiveReferences()
        bindings = {}
        first = read_live_view(view, references, receipt_scope=scope, receipt_identity=bindings)
        self.assertEqual(read_live_view(view, references, receipt_scope=scope, receipt_identity=bindings), first)
        for fault in ("role", "name", "replacement", "position"):
            with self.subTest(fault=fault):
                if fault == "role":
                    carrier(role="section")
                elif fault == "name":
                    carrier(title="Another result")
                elif fault == "replacement":
                    carrier()
                else:
                    view.document.children = []
                closed_reason = "^reader-identity$" if fault == "replacement" else "^reader-tree-final$"
                with self.assertRaisesRegex(ValueError, closed_reason):
                    read_live_view(view, references, receipt_scope=scope, receipt_identity=bindings)
        view.document.children = [original]
        view.field.parent = original
        fresh = read_live_view(view, reader.LiveReferences(), receipt_scope=scope, receipt_identity={})
        self.assertEqual([(row["role"], row["name"], row["native"][:2]) for row in first],
                         [(row["role"], row["name"], row["native"][:2]) for row in fresh])

    def test_scoped_read_only_folder_field_rechecks_literal_text_and_its_label(self):
        view = live_embedded_view(original_application=True)
        literal = "/home/Résumé  and field notes/application-exports/packet-Ab123/Version 1"
        label = EmbeddedNode('heading', 84, name='Folder path for this visit', states={'VISIBLE', 'SHOWING'})
        field = EmbeddedNode('entry', 84, name='Folder path for this visit', text=literal,
                             states={'VISIBLE', 'SHOWING', 'ENABLED', 'SENSITIVE', 'FOCUSABLE'}, labels=(label,))
        field.index = 1
        view.field.index = 2
        view.field.actual_states |= {'VISIBLE', 'SHOWING', 'ENABLED', 'SENSITIVE', 'FOCUSED', 'FOCUSABLE'}
        view.field.actual_name = 'Word files saved'
        receipt = EmbeddedNode('section', 84, name='Word file save result', children=[label, field, view.field])
        for node in (label, field, receipt):
            node.application = view.root
        view.document.children = [receipt]
        receipt.parent = view.document
        path = (0, 0, 0, 0, 0, 0, 0)
        scope = path, {path: ((84, '84'), 'section', receipt.actual_name, '')}
        desktop = SimpleNamespace(childCount=1, getChildAtIndex=lambda _: view.root, clear_cache=lambda: None)
        view.root.parent = desktop
        at = SimpleNamespace(Registry=SimpleNamespace(getDesktop=lambda _: desktop), RELATION_LABELLED_BY='labelled-by',
                             DESKTOP_COORDS='desktop',
                             **{'STATE_' + flag: flag for flag in reader.STATES | {'ACTIVE', 'DEFUNCT'}})
        gi = SimpleNamespace(GLib=SimpleNamespace(Error=RuntimeError))
        with (patch.dict(sys.modules, {'pyatspi': at, 'gi': SimpleNamespace(repository=gi), 'gi.repository': gi}),
              patch.object(reader, 'original_process'),
              patch.object(reader, 'owned', side_effect=lambda pid, root: root == 42 and pid in (42, 84)),
              patch.object(reader, 'proc_identity', side_effect=lambda pid: (1000, 1, str(pid)))):
            references = reader.LiveReferences()
            first = reader.read_form(42, '42', reviewed_client=view.client, references=references,
                                     receipt_scope=scope)
            second = reader.read_form(42, '42', reviewed_client=view.client, references=references,
                                      receipt_scope=scope)
        first_field, = (row for row in first if row['role'] == 'entry')
        second_field, = (row for row in second if row['role'] == 'entry')
        self.assertEqual(first_field, second_field)
        self.assertEqual(first_field['text'], literal)
        self.assertEqual(first_field['labelled_by'], label.actual_name)

    def final_folder_read(self, *, child_target=True, fault=None, when="first"):
        # Supply one already scoped snapshot. Decode, receipt projection and both
        # final live checks use the real reader.
        from io import BytesIO

        caption = "Folder path for this visit"
        literal = "/home/Résumé  and field notes/application-exports/packet-Ab123/Version 1"
        operation = "synthetic-packet-operation"
        visible = {"VISIBLE", "SHOWING"}

        def element(role, name="", **options):
            return EmbeddedNode(role, 84, name=name, states=visible, **options)

        child = element("label", text=caption)
        heading = element("heading", caption, children=[child] if child_target else [])
        field = EmbeddedNode("entry", 84, name=caption, text=literal,
                             states=visible | {"FOCUSABLE", "ENABLED", "SENSITIVE"},
                             labels=(child if child_target else heading,))
        folder = element("panel", children=[heading, field])
        copy = element("push button", "Copy folder path")
        receipt = element("landmark", "Word file save result", children=[
            element("push button", "Word files saved"),
            element("status bar", "Saved CV.docx and Cover letter.docx in a new local folder."),
            copy, folder,
        ])
        document = element("document web", children=[element("section", children=[
            element("heading", "Review Word attachments"),
            element("paragraph", "Saved operation · " + operation),
            element("heading", "CV.docx"), element("heading", "Cover letter.docx"), receipt,
        ])])

        replacement = element("label", text=caption)
        replacement.parent = heading
        replacement.get_process_id()
        replacement.clear_cache()
        reverse = (field,)
        last = None
        generation_changed = False
        for member in (heading, field, child):
            def identify(node=member, process=member.get_process_id):
                nonlocal last
                last = node
                return process()
            member.get_process_id = identify

        def identity(pid):
            return 1000, 1, "99" if last is child and generation_changed else str(pid)

        child.getRelationSet = lambda: [
            SimpleNamespace(getRelationType=lambda: "label-for",
                            getNTargets=lambda: len(reverse), getTarget=lambda i: reverse[i]),
        ] if reverse else []

        def mutate():
            nonlocal generation_changed, reverse
            if fault == "unheld substitute":
                heading.children = [replacement]
                field.labels = (replacement,)
            elif fault == "not sole":
                heading.children = [child, replacement]
            elif fault == "moved":
                child.parent = folder
            elif fault == "nonzero index":
                child.index = 1
            elif fault == "reverse child":
                heading.getChildAtIndex = lambda _: replacement
            elif fault == "foreign process":
                child.pid = 93
            elif fault == "changed generation":
                generation_changed = True
            elif fault == "target changed":
                field.labels = (heading,)
            elif fault == "missing target":
                field.labels = ()
            elif fault == "additional target":
                field.labels = (child, heading)
            elif fault == "additional relation":
                relation, = field.getRelationSet()
                field.getRelationSet = lambda: [relation, relation]
            elif fault == "wrong role":
                child.role = "paragraph"
            elif fault == "contradictory name":
                child.actual_name = "Different caption"
            elif fault == "changed caption":
                child.actual_text = "Different caption"
            elif fault in ("VISIBLE", "SHOWING"):
                child.actual_states.discard(fault)
            elif fault in ("EDITABLE", "FOCUSED", "FOCUSABLE"):
                child.actual_states.add(fault)
            elif fault == "conflicting label-for":
                reverse = (copy,)
            elif fault == "multiple label-for":
                reverse = (field, copy)
            elif fault == "no reverse relation":
                reverse = ()
            elif fault == "changed path":
                field.actual_text = literal.replace("  ", " ")

        def read_form(pid, generation, *, references, receipt_scope, receipt_identity, receipt_save_path, reviewed_client):
            self.assertEqual((pid, generation, reviewed_client), (42, "42", (0, 0, 850, 690)))
            self.assertEqual((receipt_scope, receipt_save_path), (((0, 4), {}), (0, 4, 0)))
            self.assertEqual(receipt_identity, {})
            owner = (1000, 1, "84")
            app = references.reference(document, owner)
            rows = []

            def visit(node, parent=None, depth=0):
                node.get_process_id()
                node.clear_cache()
                index = len(rows)
                rows.append(dict(role=node.role, name=node.name, text=node.actual_text,
                                 labelled_by=caption if node is field else "", states=sorted(node.actual_states),
                                 rect=[10, 12, 120, 20], id=index, parent=parent, depth=depth,
                                 native=(84, "84", references.reference(node, owner), app)))
                for slot, member in enumerate(node.children):
                    member.index = slot
                    visit(member, index, depth + 1)

            visit(document)
            if when == "first":
                mutate()
            return rows

        reads = Mock(wraps=field.queryText)

        def literal_read():
            if when == "second" and reads.call_count == 1:
                mutate()
            return reads()

        field.queryText = literal_read
        if when == "second" and fault != "changed path":
            original_relations = field.getRelationSet

            def relations():
                if reads.call_count == 1:
                    mutate()
                return original_relations()

            field.getRelationSet = relations
        request = {"plan": [[0, 4], [], [0, 4, 0]], "operation": operation, "deadline": 100,
                   "other": {"posting_id": "separate-posting", "url": "https://separate.invalid/other",
                             "receipt_id": "separate-receipt", "operation_id": "separate-operation",
                             "digest": "a" * 64}}
        stdin, stdout = BytesIO(json.dumps(request).encode()), BytesIO()
        at = SimpleNamespace(RELATION_LABELLED_BY="labelled-by", RELATION_LABEL_FOR="label-for",
                             **{"STATE_" + flag: flag for flag in reader.STATES | {"ACTIVE", "DEFUNCT"}})
        gi = SimpleNamespace(GLib=SimpleNamespace(Error=RuntimeError))
        with (patch.dict(sys.modules, {"pyatspi": at, "gi": SimpleNamespace(repository=gi), "gi.repository": gi}),
              patch.object(reader.sys, "stdin", SimpleNamespace(buffer=stdin)),
              patch.object(reader.sys, "stdout", SimpleNamespace(buffer=stdout)),
              patch.object(reader.time, "monotonic", return_value=0),
              patch.object(reader, "read_form", side_effect=read_form) as acquire,
              patch.object(reader, "original_process") as original_process,
              patch.object(reader, "proc_identity", side_effect=identity)):
            if fault not in (None, "no reverse relation"):
                reason = "reviewed-word-folder-literal-text" if fault == "changed path" else "reviewed-word-folder-field"
                with self.assertRaisesRegex(ValueError, "^" + reason + "$"):
                    reader.serve_reviewed_folder(42, "42", (0, 0, 850, 690))
                self.assertEqual(stdout.getvalue(), b"")
                original_process.assert_not_called()
                if when == "second":
                    self.assertEqual(reads.call_count, 2 if fault == "changed path" else 1)
            else:
                self.assertEqual(reader.serve_reviewed_folder(42, "42", (0, 0, 850, 690)), 0)
                self.assertEqual(json.loads(stdout.getvalue()), literal)
                self.assertEqual(reads.call_count, 2)
                original_process.assert_called_once_with(42, "42", reviewed=True)
            acquire.assert_called_once()

    def test_final_folder_accepts_the_bound_heading_or_its_exact_native_caption_child(self):
        for child_target, fault in ((False, None), (True, None), (True, "no reverse relation")):
            with self.subTest(child_target=child_target, reverse=fault):
                self.final_folder_read(child_target=child_target, fault=fault)

    def test_final_folder_refuses_a_substitute_or_unproved_native_caption_child(self):
        for fault in ("unheld substitute", "not sole", "moved", "nonzero index", "reverse child",
                      "foreign process", "changed generation", "missing target", "additional target", "additional relation",
                      "wrong role", "contradictory name", "changed caption", "VISIBLE", "SHOWING",
                      "EDITABLE", "FOCUSED", "FOCUSABLE", "conflicting label-for", "multiple label-for"):
            with self.subTest(fault=fault):
                self.final_folder_read(fault=fault)

    def test_final_folder_refuses_changed_caption_target_or_literal_on_the_second_read(self):
        for fault in ("unheld substitute", "target changed", "changed caption",
                      "conflicting label-for", "changed path"):
            with self.subTest(fault=fault):
                self.final_folder_read(child_target=fault != "changed path", fault=fault, when="second")

    def test_receipt_only_acquisition_retains_the_original_bridge_and_refuses_a_bad_receipt_parent(self):
        view = live_embedded_view(original_application=True)
        receipt = EmbeddedNode('section', 84, name='Word file save result', children=[view.field])
        unrelated = EmbeddedNode('section', 84, name='Unrelated')
        receipt.application = unrelated.application = view.root
        view.document.children = [receipt, unrelated]
        receipt.parent = view.document
        unrelated.parent = receipt
        # The complete pre-Save proof supplies these ordered, owner-bound paths.
        path = (0, 0, 0, 0, 0, 0, 0)
        scope = path, {path: ((84, '84'), 'section', receipt.actual_name, '')}
        desktop = SimpleNamespace(childCount=1, getChildAtIndex=lambda _: view.root, clear_cache=lambda: None)
        view.root.parent = desktop
        at = SimpleNamespace(Registry=SimpleNamespace(getDesktop=lambda _: desktop), RELATION_LABELLED_BY='labelled-by',
                             DESKTOP_COORDS='desktop',
                             **{'STATE_' + flag: flag for flag in reader.STATES | {'ACTIVE', 'DEFUNCT'}})
        gi = SimpleNamespace(GLib=SimpleNamespace(Error=RuntimeError))
        with (patch.dict(sys.modules, {'pyatspi': at, 'gi': SimpleNamespace(repository=gi), 'gi.repository': gi}),
              patch.object(reader, 'original_process'),
              patch.object(reader, 'owned', side_effect=lambda pid, root: root == 42 and pid in (42, 84)),
              patch.object(reader, 'proc_identity', side_effect=lambda pid: (1000, 1, str(pid)))):
            def scoped():
                return reader.read_form(42, '42', reviewed_client=view.client,
                                        references=reader.LiveReferences(), receipt_scope=scope)
            rows = scoped()
            self.assertIn(receipt.actual_name, [row['name'] for row in rows])
            self.assertNotIn(unrelated.actual_name, [row['name'] for row in rows])
            with self.assertRaisesRegex(ValueError, '^reader-local-parent$'):
                reader.read_form(42, '42', reviewed_client=view.client, references=reader.LiveReferences())
            view.field.parent = unrelated
            with self.assertRaisesRegex(ValueError, '^reader-local-parent$'):
                scoped()

    def passive_save_view(self):
        view = live_embedded_view(original_application=True)
        view.client = (0, 0, 850, 690)
        view.document.actual_states = {"VISIBLE", "ENABLED", "SENSITIVE", "FOCUSED", "FOCUSABLE"}
        view.field.actual_states = {"VISIBLE", "SHOWING", "FOCUSED", "FOCUSABLE"}

        def geometry(node, x, y, width, height):
            node.queryComponent = lambda: SimpleNamespace(getExtents=lambda _: SimpleNamespace(
                x=x, y=y, width=width, height=height))

        geometry(view.frame, *view.client)
        geometry(view.document, 0, -1765, 850, 2455)
        geometry(view.field, 20, 491, 810, 23)
        status = EmbeddedNode("status bar", 84, name="Saving the two Word files on this device…",
                              states={"VISIBLE", "SHOWING"})
        receipt = EmbeddedNode("landmark", 84, name="Word file save result", children=[view.field, status],
                               states={"VISIBLE", "SHOWING"})
        status.index = 1
        status.application = receipt.application = view.root
        receipt.parent = view.document
        view.document.children = [receipt]
        path = (0, 0, 0, 0, 0, 0, 0)
        save_path = (*path, 0)
        scope = path, {
            path: ((84, "84"), "landmark", "Word file save result", None),
            save_path: ((84, "84"), "push button", None, None),
        }
        return view, receipt, status, scope, save_path, geometry

    def test_passive_receipt_retains_the_original_disabled_save_from_pending_to_confirmed(self):
        view, _, status, scope, save_path, _ = self.passive_save_view()
        references = reader.LiveReferences()
        bindings = {}

        def read():
            rows = read_live_view(view, references, receipt_scope=scope, receipt_identity=bindings,
                                  receipt_save_path=save_path)
            focused, = (row for row in rows if row["role"] == "push button" and "FOCUSED" in row["states"])
            self.assertEqual(focused["states"], {"VISIBLE", "SHOWING", "FOCUSED", "FOCUSABLE"})
            return focused

        pending = read()
        self.assertEqual(pending["name"], "Save both Word files")
        view.field.actual_name = "Word files saved"
        status.actual_name = "Saved CV.docx and Cover letter.docx in a new local folder."
        saved = read()
        self.assertEqual(saved["name"], "Word files saved")
        self.assertEqual(saved["native"], pending["native"])
        self.assertEqual(saved["parent"], pending["parent"])

    def test_passive_receipt_cannot_accept_a_different_focus_or_borrow_another_save_status(self):
        for fault in (
            "missing focus", "competing focus", "ENABLED", "SENSITIVE", "EDITABLE", "DEFUNCT",
            "not visible", "not showing", "not focusable", "clipped", "role", "owner",
            "reparented", "reverse position", "wrong slot", "competing label",
            "saved while pending", "pending after success", "refused status", "competing status", "pending copy",
        ):
            with self.subTest(fault=fault):
                view, receipt, status, scope, save_path, geometry = self.passive_save_view()
                if fault in {"ENABLED", "SENSITIVE", "EDITABLE", "DEFUNCT"}:
                    view.field.actual_states.add(fault)
                elif fault in {"missing focus", "not visible", "not showing", "not focusable"}:
                    view.field.actual_states.remove({
                        "missing focus": "FOCUSED", "not visible": "VISIBLE",
                        "not showing": "SHOWING", "not focusable": "FOCUSABLE",
                    }[fault])
                elif fault == "competing focus":
                    status.actual_states.add("FOCUSED")
                elif fault == "clipped":
                    geometry(view.field, 20, 680, 810, 23)
                elif fault == "role":
                    view.field.role = "entry"
                elif fault == "owner":
                    view.field.pid = 42
                elif fault == "reparented":
                    view.field.parent = view.document
                elif fault == "reverse position":
                    view.field.index = 1
                elif fault == "wrong slot":
                    save_path = (*scope[0], 1)
                elif fault == "competing label":
                    view.field.actual_text = "Save a different version"
                    view.field.labels = (status,)
                elif fault == "saved while pending":
                    view.field.actual_name = "Word files saved"
                elif fault == "pending after success":
                    status.actual_name = "Saved CV.docx and Cover letter.docx in a new local folder."
                elif fault == "refused status":
                    status.actual_name = "Kareero could not confirm the export."
                else:
                    role, name = (("status bar", "Checking the two reviewed Word files…")
                                  if fault == "competing status" else ("push button", "Copy folder path"))
                    competing = EmbeddedNode(role, 84, name=name, states={"VISIBLE", "SHOWING"})
                    competing.application = view.root
                    competing.parent = receipt
                    competing.index = 2
                    receipt.children.append(competing)
                with self.assertRaises((ValueError, RuntimeError)):
                    read_live_view(view, reader.LiveReferences(), receipt_scope=scope, receipt_identity={},
                                   receipt_save_path=save_path)

    def test_unscoped_and_unanchored_scrolled_reads_still_refuse_the_disabled_save(self):
        view, _, _, scope, _, _ = self.passive_save_view()
        for options in ({}, {"receipt_scope": scope, "receipt_identity": {}}):
            with self.subTest(scoped=bool(options)), self.assertRaisesRegex(ValueError, "^reader-state$"):
                read_live_view(view, reader.LiveReferences(), **options)

    def test_scrolled_live_review_keeps_the_original_embedding_and_contained_focus(self):
        for fault in (None, 'showing counterpart', 'nonlive', 'unbridged document', 'wrong document role',
                      'sibling focus', 'unscrolled', 'outside client', 'short bottom', 'short width',
                      'clipped focused leaf', 'hidden focused leaf', 'disabled focused leaf', 'unshowing frame', 'VISIBLE', 'ENABLED', 'SENSITIVE',
                      'FOCUSED', 'FOCUSABLE'):
            with self.subTest(fault=fault):
                view = live_embedded_view(original_application=True)
                references = reader.LiveReferences()
                view.client = (0, 0, 850, 690)
                view.document.actual_states = {'VISIBLE', 'ENABLED', 'SENSITIVE', 'FOCUSED', 'FOCUSABLE'}
                view.field.actual_states |= {'VISIBLE', 'SHOWING', 'ENABLED', 'SENSITIVE', 'FOCUSED', 'FOCUSABLE'}
                view.field.actual_name = 'SHA-256'

                def geometry(node, x, y, width, height):
                    node.queryComponent = lambda: SimpleNamespace(getExtents=lambda _: SimpleNamespace(
                        x=x, y=y, width=width, height=height))

                geometry(view.frame, *view.client)
                geometry(view.document, 0, -1765, 850, 2455)
                geometry(view.field, 20, 491, 810, 23)
                if fault == 'showing counterpart':
                    view.document.actual_states.add('SHOWING')
                elif fault == 'unbridged document':
                    view.frame.children = [view.document]
                    view.document.parent = view.frame
                elif fault == 'wrong document role':
                    view.document.role = 'document frame'
                elif fault == 'sibling focus':
                    view.host.actual_states.add('FOCUSED')
                    view.document.actual_states.remove('FOCUSED')
                elif fault == 'unscrolled':
                    geometry(view.document, *view.client)
                elif fault == 'outside client':
                    geometry(view.document, 0, -1765, 850, 1500)
                elif fault == 'short bottom':
                    geometry(view.document, 0, -1765, 850, 2454)
                elif fault == 'short width':
                    geometry(view.document, 1, -1765, 849, 2455)
                elif fault == 'clipped focused leaf':
                    geometry(view.field, 20, 680, 810, 23)
                elif fault == 'hidden focused leaf':
                    view.field.actual_states.remove('SHOWING')
                elif fault == 'disabled focused leaf':
                    view.field.actual_states.remove('ENABLED')
                elif fault == 'unshowing frame':
                    view.frame.actual_states.remove('SHOWING')
                elif fault in view.document.actual_states:
                    view.document.actual_states.remove(fault)

                if fault in (None, 'showing counterpart'):
                    first = read_live_view(view, references)
                    self.assertEqual(read_live_view(view, references), first)
                elif fault == 'nonlive':
                    view.forward.app = SimpleNamespace(bus_name='fixture.socket')
                    with self.assertRaises((ValueError, RuntimeError)):
                        read_cached_roots(view.root, reviewed_client=view.client)
                else:
                    with self.assertRaises((ValueError, RuntimeError)):
                        read_live_view(view, references)

    def test_live_embedded_witness_refuses_mixed_missing_and_unproved_application_bindings(self):
        expected = {
            'same-process impostor': 'owner-desktop-app', 'crossed descendant': 'owner-crossing-binding',
            'unbridged web control': 'owner-crossing-inventory', 'missing declaration': 'identity',
            'invalid application role': 'owner-app-proxy', 'foreign declared application': 'owner-app-family',
            'other owned application': 'owner-web-app', 'foreign node': 'owner-family',
            'changed reverse filler': 'bridge-final', 'changed application after read': 'identity',
        }
        for fault, reason in expected.items():
            with self.subTest(fault=fault):
                view = live_embedded_view(original_application=False)
                references = reader.LiveReferences()
                if fault == 'same-process impostor':
                    impostor = EmbeddedNode('application', 42)
                    impostor.application = impostor
                    view.frame.application = impostor
                elif fault == 'crossed descendant':
                    view.field.application = view.root
                elif fault == 'unbridged web control':
                    # The verified embedding remains. A second web-owned branch
                    # under the desktop frame cannot borrow its application.
                    control = EmbeddedNode('push button', 84, name='Save both Word files')
                    control.parent = view.frame
                    control.index = 1
                    control.application = view.web_app
                    view.frame.children = [view.host, control]
                elif fault == 'missing declaration':
                    view.document.application = None
                elif fault == 'invalid application role':
                    view.web_app.role = 'panel'
                elif fault == 'foreign declared application':
                    view.field.application = EmbeddedNode('application', 99)
                elif fault == 'other owned application':
                    impostor = EmbeddedNode('application', 42)
                    impostor.application = impostor
                    view.field.application = impostor
                elif fault == 'foreign node':
                    view.field.pid = 99
                else:
                    read_live_view(view, references)
                    if fault == 'changed reverse filler':
                        substitute = EmbeddedNode('filler', 84, children=[view.pane])
                        substitute.parent = view.host
                        substitute.application = view.web_app
                    else:
                        for node in (view.forward, view.returned, view.pane, view.document, view.field):
                            node.application = view.root
                with self.assertRaisesRegex(ValueError, '^reader-' + reason + '$'):
                    read_live_view(view, references)

    def test_complete_native_rows_are_stable_across_fresh_observations(self):
        view = reviewed_view()
        first = read_cached_roots(view.root, reviewed_client=view.client)
        second = read_cached_roots(reviewed_view().root, reviewed_client=view.client)
        self.assertEqual(first, second)
        self.assertEqual([item['role'] for item in first],
                         ['application', 'frame', 'document web', 'push button'])
        self.assertEqual(len({item['native'] for item in first}), 4)
        self.assertEqual(first[-1]['rect'], list(view.client))
        self.assertEqual(first[-1]['name'], 'Save both Word files')

    def test_reviewed_bridge_locator_has_one_exact_forward_identity_across_fresh_reads(self):
        view = reviewed_embedded_view()
        first = read_cached_roots(view.root, reviewed_client=view.client)
        second = read_cached_roots(reviewed_embedded_view().root, reviewed_client=view.client)
        self.assertEqual(first, second)
        self.assertEqual([row['role'] for row in first],
                         ['application', 'frame', 'filler', 'filler', 'scroll pane', 'document web', 'push button'])
        self.assertEqual([row['parent'] for row in first], [None, 0, 1, 2, 3, 4, 5])
        self.assertEqual(len({row['native'] for row in first}), 7)
        self.assertEqual(first[-1]['name'], 'Save both Word files')
        self.assertTrue(question.owns_keyboard(first, first[-1]))
        self.assertGreaterEqual(view.returned.refreshes, 2)
        changed = read_cached_roots(reviewed_embedded_view('fixture.other').root, reviewed_client=view.client)
        self.assertNotEqual(first[3]['native'], changed[3]['native'])
        self.assertEqual(first[:3] + first[4:], changed[:3] + changed[4:])
        self.assertEqual(reader.failure_message(ValueError('reader-handle-bus'), reviewed=True),
                         b'reader-fault:handle-bus')

    def test_reviewed_bridge_does_not_admit_an_invalid_or_unproved_locator(self):
        for fault in ('empty', 'non-string', 'overlong', 'whitespace', 'control', 'non-ascii',
                      'invalid path', 'ordinary action', 'strict host required', 'strict pane required',
                      'interactive filler', 'wrong filler position', 'wrong pane position', 'wrong owner',
                      'return on forward traversal', 'different pane', 'changed locator', 'changed path', 'second candidate'):
            with self.subTest(fault=fault):
                view = reviewed_embedded_view()
                if fault in ('empty', 'non-string', 'overlong', 'whitespace', 'control', 'non-ascii'):
                    view.forward.app.bus_name = {'empty': '', 'non-string': object(), 'overlong': 'x' * 65,
                                                'whitespace': 'fixture socket', 'control': 'fixture\x7f',
                                                'non-ascii': 'fixture.é'}[fault]
                elif fault == 'invalid path':
                    view.forward.path = '/invalid-path'
                elif fault in ('ordinary action', 'strict host required', 'strict pane required'):
                    node = {'ordinary action': view.field, 'strict host required': view.host,
                            'strict pane required': view.pane}[fault]
                    node.app.bus_name = 'fixture.other'
                elif fault == 'interactive filler':
                    view.forward.actual_states.add('FOCUSABLE')
                elif fault == 'wrong filler position':
                    view.forward.index = 1
                elif fault == 'wrong pane position':
                    view.pane.index = 1
                elif fault == 'wrong owner':
                    view.forward.pid = 93
                elif fault == 'return on forward traversal':
                    view.host.children.append(view.returned)
                elif fault == 'different pane':
                    view.returned.children = [EmbeddedNode('scroll pane', 84)]
                elif fault == 'second candidate':
                    leaf = EmbeddedNode('filler', 84)
                    leaf.parent, leaf.index = view.document, 1
                    leaf.path, leaf.app = '/org/a11y/atspi/accessible/9', SimpleNamespace(bus_name='fixture.other')
                    view.document.children.append(leaf)
                else:
                    refresh = view.forward.clear_cache

                    def change_after_initial_read():
                        refresh()
                        if view.forward.refreshes == 3:
                            if fault == 'changed locator':
                                view.forward.app.bus_name = 'fixture.changed'
                            else:
                                view.forward.path = '/org/a11y/atspi/accessible/10'

                    view.forward.clear_cache = change_after_initial_read
                with self.assertRaisesRegex(ValueError, '^reader-[a-z-]+$'):
                    read_cached_roots(view.root, reviewed_client=view.client)

    def test_reviewed_wire_bridge_identity_cannot_move_or_borrow_strict_anchors(self):
        for fault in ('moved to action', 'duplicated', 'changed host', 'changed pane', 'interactive filler'):
            with self.subTest(fault=fault):
                view = reviewed_embedded_view()
                rows = read_cached_roots(view.root, reviewed_client=view.client)
                for row in rows:
                    row['states'] = sorted(row['states'])
                if fault == 'moved to action':
                    rows[3]['native'], rows[-1]['native'] = rows[-1]['native'], rows[3]['native']
                elif fault == 'duplicated':
                    rows[-1]['native'] = rows[3]['native']
                elif fault in ('changed host', 'changed pane'):
                    row = rows[2 if fault == 'changed host' else 4]
                    row['native'] = (*row['native'][:3], '/other_anchor')
                elif fault == 'interactive filler':
                    rows[3]['states'] = ['FOCUSABLE', 'VISIBLE']
                with self.assertRaisesRegex(ValueError, '^reader-handle-(?:serialized|repeated)$'):
                    reader.decode_rows(json.dumps(rows).encode(), reviewed=True)

    def test_missing_focus_geometry_ownership_or_accessibility_fails_closed(self):
        for fault in ('duplicate root', 'wrong window', 'second document', 'missing focus', 'foreign focus',
                      'missing geometry', 'broken text', 'missing native id', 'duplicate native id',
                      'changed focus', 'changed geometry', 'changed registration', 'defunct'):
            with self.subTest(fault=fault):
                view = reviewed_view()
                roots = [view.root]
                if fault == 'duplicate root':
                    roots.append(reviewed_view().root)
                elif fault == 'wrong window':
                    view.frame.actual_name = 'An unrelated window'
                elif fault == 'second document':
                    second = reviewed_view().document
                    second.parent = view.frame
                    second.path += 'extra'
                    view.frame.children.append(second)
                elif fault == 'missing focus':
                    view.button.actual_states.discard('FOCUSED')
                elif fault == 'foreign focus':
                    view.frame.actual_states.update({'FOCUSED', 'FOCUSABLE'})
                    view.button.actual_states.discard('FOCUSED')
                elif fault == 'missing geometry':
                    view.button.queryComponent = Mock(side_effect=NotImplementedError)
                elif fault == 'broken text':
                    view.button.queryText = Mock(side_effect=RuntimeError('Private native value'))
                elif fault == 'missing native id':
                    view.button.path = None
                elif fault == 'duplicate native id':
                    view.button.path = view.document.path
                elif fault == 'changed focus':
                    states = set(view.button.actual_states)
                    view.button.getState = Mock(side_effect=[
                        SimpleNamespace(contains=states.__contains__),
                        SimpleNamespace(contains=lambda state: state != 'FOCUSED' and state in states)])
                elif fault == 'changed geometry':
                    view.button.queryComponent = Mock(side_effect=[
                        view.button.queryComponent(),
                        SimpleNamespace(getExtents=lambda _: SimpleNamespace(x=11, y=12, width=120, height=20))])
                elif fault == 'changed registration':
                    clear = view.button.clear_cache

                    def change_bus():
                        clear()
                        if view.button.refreshes == 2:
                            view.button.app = SimpleNamespace(bus_name=':1.999')

                    view.button.clear_cache = change_bus
                elif fault == 'defunct':
                    view.button.actual_states.add('DEFUNCT')
                with self.assertRaises((ValueError, RuntimeError)):
                    read_cached_roots(*roots, reviewed_client=view.client)

    def test_wrapper_requires_the_original_active_x11_client_before_and_after_the_child(self):
        class Failure(Exception):
            pass

        def check(condition, reason):
            if not condition:
                raise Failure(reason)

        for fault in (None, 'foreign focus', 'other owned window', 'changed client', 'child failure'):
            with self.subTest(fault=fault):
                view = reviewed_view()
                window = Mock(window='0x12', process=SimpleNamespace(pid=42), generation='42')
                window.client.side_effect = [view.client, (10, 12, 123, 20) if fault == 'changed client' else view.client]
                rows = [{'native': (42, '42', ':1.42', '/org/a11y/atspi/accessible/1')}]

                def command(tool, *_args, **_):
                    if tool == 'xdotool':
                        return '25' if fault == 'foreign focus' else '18'
                    listing = '0x12 0 42 synthetic Kareero'
                    return listing + '\n0x19 0 42 synthetic Another Window' if fault == 'other owned window' else listing

                modules = {'installed_desktop_window': SimpleNamespace(input_command=command),
                           'installed_inbox_check': SimpleNamespace(CheckFailure=Failure, require=check)}
                with patch.dict(sys.modules, modules), patch.object(reader, 'read_once', return_value=rows) as live:
                    if fault == 'child failure':
                        live.side_effect = Failure('Native data must stay private')
                    stage = 'reviewed-word-pre-tab'
                    reason = {None: None, 'foreign focus': 'keyboard', 'other owned window': 'inventory',
                              'changed client': 'client', 'child failure': 'reader-unclassified'}[fault]
                    if reason is None:
                        self.assertEqual(reader.reviewed_word_snapshot(window, stage), (rows, view.client))
                    else:
                        with self.assertRaisesRegex(Failure, '^' + stage + '-' + reason + '$'):
                            reader.reviewed_word_snapshot(window, stage)
                    if fault in ('foreign focus', 'other owned window'):
                        live.assert_not_called()
                    else:
                        live.assert_called_once()
                        self.assertEqual(live.call_args.args, (window, check, stage))
                        self.assertEqual(live.call_args.kwargs['reviewed_client'], view.client)

    def test_reviewed_snapshot_settles_only_one_positive_local_parent_refusal(self):
        class Failure(Exception):
            pass

        def check(condition, reason):
            if not condition:
                raise Failure(reason)

        client = (0, 0, 960, 700)
        complete = [{'native': (42, '42', ':1.42', '/org/a11y/atspi/accessible/1'), 'text': 'original'}]
        stage = 'reviewed-word-pre-tab'
        for replies, refusal in (
            ([complete], None),
            ([None, complete, complete], None),
            ([None, None], 'reader-local-parent'),
            ([None, complete, [{**complete[0], 'text': 'changed'}]], 'disagreement'),
            ([Failure(stage + '-reader-parent-other')], 'reader-parent-other'),
            ([Failure('private diagnostic')], 'reader-unclassified'),
        ):
            with self.subTest(refusal=refusal, count=len(replies)):
                window = Mock(window='0x12', process=SimpleNamespace(pid=42), generation='42')
                window.client.return_value = client
                commands = lambda tool, *_args, **_kwargs: '18' if tool == 'xdotool' else '0x12 0 42 synthetic Kareero'
                modules = {'installed_desktop_window': SimpleNamespace(input_command=commands),
                           'installed_inbox_check': SimpleNamespace(CheckFailure=Failure, require=check)}
                with (patch.dict(sys.modules, modules),
                      patch.object(reader, 'read_once', side_effect=replies) as observe,
                      patch.object(reader.time, 'sleep')):
                    if refusal:
                        with self.assertRaisesRegex(Failure, '^' + stage + '-' + refusal + '$'):
                            reader.reviewed_word_snapshot(window, stage)
                    else:
                        self.assertEqual(reader.reviewed_word_snapshot(window, stage), (complete, client))
                self.assertEqual(observe.call_count, len(replies))
                deadlines = {call.kwargs['deadline'] for call in observe.call_args_list}
                self.assertEqual(len(deadlines), 1)
                self.assertEqual([call.kwargs['defer'] for call in observe.call_args_list],
                                 [True] + [False] * (len(replies) - 1))
                self.assertTrue(all(call.kwargs['reviewed_client'] == client for call in observe.call_args_list))
                window.key.assert_not_called()

    def test_reader_refuses_native_fields_in_the_ordinary_reply(self):
        row = dict(choice(states=['VISIBLE']), native=[84, '42', ':1.84', '/org/a11y/atspi/accessible/4'])
        raw = json.dumps([row]).encode()
        with self.assertRaisesRegex(ValueError, 'reader-row'):
            reader.decode_rows(raw)
        self.assertEqual(reader.decode_rows(raw, reviewed=True)[0]['native'], tuple(row['native']))


class FormReaderTests(unittest.TestCase):
    def test_one_owned_webkit_view_with_two_filler_handles_keeps_the_forward_chain(self):
        view = embedded_view()
        rows = read_cached_roots(view.root)
        self.assertEqual([r['role'] for r in rows], [
            'application', 'frame', 'filler', 'filler', 'scroll pane', 'document web', 'check box'])
        self.assertEqual([r['parent'] for r in rows], [None, 0, 1, 2, 3, 4, 5])
        self.assertTrue(question.owns_keyboard(rows, rows[-1]))
        self.assertGreaterEqual(view.returned.refreshes, 2)

    def test_an_unrelated_or_active_return_handle_never_explains_a_broken_parent_link(self):
        changes = (
            ('foreign view', lambda v: setattr(v.returned, 'pid', 85)),
            ('foreign host', lambda v: setattr(v.host, 'pid', 43)),
            ('different application', lambda v: setattr(v.returned, 'application', 85)),
            ('different host', lambda v: setattr(v.returned, 'parent', EmbeddedNode('filler', 42))),
            ('missing handle', lambda v: setattr(v.pane, 'parent', None)),
            ('wrong pane', lambda v: setattr(v.returned, 'children', [EmbeddedNode('scroll pane', 84)])),
            ('sibling', lambda v: v.returned.children.append(v.document)),
            ('second child', lambda v: v.host.children.append(EmbeddedNode('filler', 84))),
            ('return role', lambda v: setattr(v.returned, 'role', 'panel')),
            ('pane role', lambda v: setattr(v.pane, 'role', 'document web')),
            ('cycle', lambda v: setattr(v.returned, 'parent', v.returned)),
            ('index', lambda v: setattr(v.pane, 'index', 1)),
            ('index on second handle', lambda v: setattr(v.returned, 'index', 1)),
            ('active', lambda v: v.returned.actual_states.add('FOCUSABLE')),
            ('editable', lambda v: v.forward.actual_states.add('EDITABLE')),
            ('defunct', lambda v: v.returned.actual_states.add('DEFUNCT')),
        )
        for label, change in changes:
            with self.subTest(label=label):
                view = embedded_view()
                change(view)
                with self.assertRaises(ValueError):
                    read_cached_roots(view.root)
        with self.assertRaises(ValueError):
            read_cached_roots(embedded_view().root, embedded_view().root)

    def test_second_check_requires_the_same_noninteractive_handle_and_exact_pane(self):
        for changed in ('identity', 'state', 'owner', 'position', 'child', 'application'):
            with self.subTest(changed=changed):
                view = embedded_view()
                refresh = view.returned.clear_cache

                def during_read():
                    refresh()
                    if view.returned.refreshes != 2:
                        return
                    if changed == 'identity':
                        replacement = EmbeddedNode('filler', 84, children=[view.pane])
                        replacement.parent = view.host
                    if changed == 'state':
                        view.returned.actual_states.add('FOCUSED')
                    if changed == 'owner':
                        view.returned.pid = 93
                    if changed == 'position':
                        view.forward.index = 1
                    if changed == 'child':
                        view.returned.children = [EmbeddedNode('scroll pane', 84)]
                    if changed == 'application':
                        view.returned.application = 85

                view.returned.clear_cache = during_read
                with self.assertRaises(ValueError):
                    read_cached_roots(view.root)

    def test_fresh_form_observer_refreshes_owned_roles_and_each_relation_label_node(self):
        expected = 'Include a confirmed fact'
        states = choice()['states']
        leaf = CachedNode('label', expected, previous='stale child label')
        label = CachedNode('label', children=[leaf], stale_children=True, previous='stale relation target')
        checkbox = CachedNode('check box', expected, previous='Include a different contribution', states=states, labels=[label])
        entry_label = CachedNode('label', question.QUESTION, previous='previous question')
        entry = CachedNode('entry', question.QUESTION, previous='old field', states=states | {'EDITABLE'},
                           text='Current answer', old_text='Old answer', labels=[entry_label])
        wording_label = CachedNode('label', 'CV wording', previous='Previous wording')
        wording = CachedNode('text', 'CV wording', previous='old text field', states=states | {'EDITABLE'},
                             text='Current wording', old_text='Old wording', labels=[wording_label])
        heading = CachedNode('heading', name='current heading', previous='unchanged heading')
        rows = read_cached_fields(checkbox, entry, wording, heading)
        self.assertEqual([(row['name'], row['labelled_by'], row['text']) for row in rows[1:4]], [
            (expected, expected, ''), (question.QUESTION, question.QUESTION, 'Current answer'),
            ('CV wording', 'CV wording', 'Current wording')])
        self.assertEqual(rows[1]['states'], states)
        self.assertEqual(rows[2]['states'], states | {'EDITABLE'})
        self.assertEqual(question.field_choices(rows, expected, ('check box',)), [rows[1]])
        self.assertEqual(question.field_choices(rows, question.QUESTION, ('entry', 'text')), [rows[2]])
        for node in (checkbox, entry, wording, label, leaf, entry_label, wording_label):
            self.assertGreater(node.refreshes, 0)
        self.assertGreater(heading.refreshes, 0)

    def test_refreshed_missing_duplicate_or_conflicting_relation_still_refuses_exact_choice(self):
        expected = 'Include a confirmed fact'
        states = choice()['states']
        for labels, detail in (([], 'relation'), ([expected, expected], 'relation'),
                               (['A conflicting label'], 'relation')):
            with self.subTest(labels=labels):
                relations = [CachedNode('label', label, previous=expected) for label in labels]
                checkbox = CachedNode('check box', expected, previous=expected, states=states, labels=relations)
                rows = read_cached_fields(checkbox)
                self.assertEqual(rows[1]['name'], expected)
                self.assertEqual(rows[1]['labelled_by'], labels[0] if len(labels) == 1 else '')
                self.assertFalse(question.field_choices(rows, expected, ('check box',)))
                window = Mock()
                window.snapshot.return_value = rows
                with self.assertRaisesRegex(ValueError, '^packet-fact-' + detail + '$'):
                    question.reach_field(window, expected, ('check box',), 'packet-fact', require)
                window.key.assert_not_called()
                window.focused_in_view.assert_not_called()
        two = [CachedNode('check box', expected, states=states, labels=[CachedNode('label', expected)]) for _ in range(2)]
        window = Mock()
        window.snapshot.return_value = read_cached_fields(*two)
        with self.assertRaisesRegex(ValueError, '^packet-fact-duplicate$'):
            question.reach_field(window, expected, ('check box',), 'packet-fact', require)
        window.focused_in_view.assert_not_called()

    def test_one_target_exposes_its_caption_once_without_erasing_repeated_real_words(self):
        expected = 'Include a confirmed fact'
        states = choice()['states']
        label = CachedNode('label', expected, text=expected,
                           children=[CachedNode('label', 'Include'), CachedNode('label', 'a confirmed fact')])
        field = CachedNode('check box', expected, states=states, labels=[label])
        rows = read_cached_fields(field)
        self.assertEqual(rows[1]['labelled_by'], expected)
        self.assertEqual(question.field_choices(rows, expected, ('check box',)), [rows[1]])

        doubled = expected + ' ' + expected
        label = CachedNode('label', doubled, text=doubled,
                           children=[CachedNode('label', expected), CachedNode('label', expected)])
        field.labels = [label]
        rows = read_cached_fields(field)
        self.assertEqual(rows[1]['labelled_by'], doubled)
        self.assertFalse(question.field_choices(rows, expected, ('check box',)))

    def test_conflicting_embedded_stale_or_repeated_target_refuses_the_choice(self):
        expected = 'Include a confirmed fact'
        states = choice()['states']
        good = CachedNode('label', expected, text=expected)
        other = CachedNode('entry', expected, states=states | {'EDITABLE'}, text='Current answer')
        for targets, in_tree in (
                ([CachedNode('label', expected, text='Changed caption')], True),
                ([CachedNode('label', expected, children=[CachedNode('label', 'Changed caption')])], True),
                ([CachedNode('label', expected, children=[other])], True),
                ([good, good], True),
                ([good], False)):
            with self.subTest(targets=targets, in_tree=in_tree):
                field = CachedNode('check box', expected, states=states, labels=targets)
                rows = read_cached_fields(field, include_targets=in_tree)
                self.assertEqual(rows[1]['labelled_by'], '')
                self.assertFalse(question.field_choices(rows, expected, ('check box',)))

    def test_typed_value_does_not_change_the_question_or_its_exact_association(self):
        expected = question.QUESTION
        label = CachedNode('label', expected, text=expected)
        field = CachedNode('entry', expected, states=choice()['states'] | {'EDITABLE'},
                           text='First answer', labels=[label])
        for answer in ('First answer', 'Revised answer that mentions ' + expected):
            field.actual_text = answer
            rows = read_cached_fields(field)
            self.assertEqual(rows[1]['text'], answer)
            self.assertEqual(rows[1]['labelled_by'], expected)
            self.assertEqual(question.field_choices(rows, expected, ('entry', 'text')), [rows[1]])
        field.actual_name = expected + ' ' + expected
        rows = read_cached_fields(field)
        self.assertFalse(question.field_choices(rows, expected, ('entry', 'text')))

    def test_empty_profile_source_is_not_confused_with_whitespace_or_normalized_answers(self):
        expected = 'Source reference'
        label = CachedNode('label', expected, text=expected)
        field = CachedNode('entry', expected, states=choice()['states'] | {'EDITABLE'}, labels=[label])
        for answer in ('', ' ', '  Practice contact  ', 'two  words'):
            with self.subTest(answer=answer):
                field.actual_text = answer
                rows = read_cached_fields(field)
                self.assertEqual(rows[1]['text'], answer)
                self.assertEqual(rows[1]['labelled_by'], expected)

    def test_partial_profile_return_requires_one_resume_action_and_no_new_fact_action(self):
        import installed_first_fact as visit
        approval = choice('I approve this motivation for the letter')
        approval['states'] = (approval['states'] - {'FOCUSED'}) | {'CHECKED'}
        resume = choice('Resume career fact', role='push button')
        add = choice('Add a career fact', role='push button')
        with patch.object(visit, 'form_observation'):
            for returned, expected, wrong in ((False, add, resume), (True, resume, add)):
                with self.subTest(returned=returned):
                    window = Mock()
                    window.snapshot.return_value = [approval, expected]
                    visit.empty_application(window, require, returned=returned)
                    window.expect.assert_called_once_with(expected['name'], reason='first-fact-empty')
                    for actions in ([], [wrong], [expected, wrong], [expected, expected]):
                        window.snapshot.return_value = [approval, *actions]
                        with self.assertRaises(ValueError):
                            visit.empty_application(window, require, returned=returned)

    def test_initial_linked_application_requires_blank_answers_no_approval_and_no_prior_version(self):
        import installed_first_fact as visit
        approval = choice(visit.APPROVAL)
        add = choice(visit.ADD, role='push button')
        fields = [choice(label, role='entry', text='') for label in (
            visit.NAME_QUESTION, visit.CONTACT_QUESTION, visit.MOTIVATION_QUESTION)]
        for field in fields:
            field['states'] = (field['states'] - {'FOCUSED'}) | {'EDITABLE'}
        driver = Mock()
        original = [approval, add, *fields]
        with patch.object(visit, 'form_observation'):
            driver.snapshot.return_value = original
            visit.empty_application(driver, require, check_answers=True, reason='linked-original-editor')
            for broken in ([dict(approval, states=approval['states'] | {'CHECKED'}), *original[1:]],
                           [*original[:-1], dict(fields[-1], text='a previous answer')],
                           [*original, choice('Open saved version 1', role='push button')],
                           [*original, choice('Saved versions', role='heading')],
                           [*original, choice('Include an unrelated fact')],
                           [*original, fields[0]], original[:-1]):
                driver.snapshot.return_value = broken
                with self.assertRaisesRegex(ValueError, 'linked-original-editor'):
                    visit.empty_application(driver, require, check_answers=True, reason='linked-original-editor')
            driver.click.assert_not_called()
            driver.type.assert_not_called()
            driver.toggle.assert_not_called()

    def test_first_fact_return_requires_original_live_fields_checked_approval_and_unchecked_initial_focus(self):
        from installed_first_fact import require_initial_include, verify_application_values
        include = choice('Include synthetic contribution')
        approval = choice('I approve this motivation for the letter')
        approval['states'] = (approval['states'] - {'FOCUSED'}) | {'CHECKED'}
        fields = []
        for name, value in (('Name (optional)', 'Synthetic Applicant'),
                            ('Contact details (optional)', 'Practice contact'), ('Why are you applying?', 'Motivation')):
            row = choice(name, role='entry', text=value)
            row['states'] = (row['states'] - {'FOCUSED'}) | {'EDITABLE'}
            fields.append(row)
        rows = [include, approval, *fields]
        verify_application_values(rows, 'Motivation', require)
        self.assertIs(require_initial_include(rows, 'synthetic contribution', (0, 0, 960, 700), require), include)
        for field in fields:
            with self.subTest(field=field['name']):
                original = field['text']
                field['text'] = ''
                with self.assertRaises(ValueError):
                    verify_application_values(rows, 'Motivation', require)
                field['text'] = original
        approval['states'].remove('CHECKED')
        with self.assertRaises(ValueError):
            verify_application_values(rows, 'Motivation', require)
        approval['states'].add('CHECKED')
        include['states'].add('CHECKED')
        with self.assertRaises(ValueError):
            require_initial_include(rows, 'synthetic contribution', (0, 0, 960, 700), require)
        include['states'].remove('CHECKED')
        include['states'].remove('FOCUSED')
        with self.assertRaises(ValueError):
            require_initial_include(rows, 'synthetic contribution', (0, 0, 960, 700), require)

    def test_cache_refresh_failure_refuses_the_snapshot(self):
        field = CachedNode('check box', 'Include a confirmed fact')
        with patch.object(field, 'clear_cache', side_effect=RuntimeError('cache unavailable')), self.assertRaises(RuntimeError):
            read_cached_fields(field)

    def test_native_focused_scroll_pane_document_and_field_have_a_verified_chain(self):
        selected = CachedNode('check box', 'Include a confirmed fact', states=choice()['states'])
        document = CachedNode('document web', states={'FOCUSED', 'FOCUSABLE'}, children=[selected])
        scroll = CachedNode('scroll pane', states={'FOCUSED', 'FOCUSABLE'}, children=[document])
        root = CachedNode('application', children=[scroll])
        separate = CachedNode('application')
        rows = read_cached_roots(root, separate)
        self.assertEqual([(row['role'], row['depth']) for row in rows],
                         [('application', 0), ('scroll pane', 1), ('document web', 2), ('check box', 3), ('application', 0)])
        self.assertEqual([row['parent'] for row in rows], [None, rows[0]['id'], rows[1]['id'], rows[2]['id'], None])
        self.assertEqual(len({row['id'] for row in rows}), len(rows))
        self.assertTrue(question.owns_keyboard(rows, rows[3]))
        for node in (root, scroll, document, selected, separate):
            self.assertGreaterEqual(node.refreshes, 2)

    def test_native_repeated_node_and_wrong_parent_are_not_valid_tree_observations(self):
        field = CachedNode('check box', 'Include a confirmed fact')
        duplicate = CachedNode('application', children=[field, field])
        with self.assertRaises((RuntimeError, ValueError)):
            read_cached_roots(duplicate)
        field = CachedNode('check box', 'Include a confirmed fact')
        root = CachedNode('application', children=[field])
        field.parent = CachedNode('application')
        with self.assertRaises((RuntimeError, ValueError)):
            read_cached_roots(root)

    def test_focus_role_parent_or_child_identity_drift_after_refresh_refuses_snapshot(self):
        for changed in ('focus', 'role', 'parent', 'children'):
            with self.subTest(changed=changed):
                selected = CachedNode('check box', 'Include a confirmed fact', states=choice()['states'])
                document = CachedNode('document web', states={'FOCUSED', 'FOCUSABLE'}, children=[selected])
                root = CachedNode('application', children=[document])
                initial_refresh = document.clear_cache

                def refresh():
                    initial_refresh()
                    if document.refreshes == 2:
                        if changed == 'focus':
                            document.actual_states.discard('FOCUSED')
                        elif changed == 'role':
                            document.role = 'panel'
                        elif changed == 'parent':
                            document.parent = CachedNode('application')
                        else:
                            document.children = [CachedNode('check box', 'Include a confirmed fact')]

                with patch.object(document, 'clear_cache', side_effect=refresh), self.assertRaises((RuntimeError, ValueError)):
                    read_cached_roots(root)

    def test_previously_unfocused_field_cannot_acquire_the_keyboard_during_observation(self):
        selected = CachedNode('check box', 'Include a confirmed fact', states=choice()['states'])
        other = CachedNode('entry', 'Other answer', states={'EDITABLE', 'FOCUSABLE'})
        root = CachedNode('application', children=[selected, other])
        initial_refresh = other.clear_cache

        def refresh():
            initial_refresh()
            if other.refreshes == 2:
                other.actual_states.add('FOCUSED')

        with patch.object(other, 'clear_cache', side_effect=refresh), self.assertRaises((RuntimeError, ValueError)):
            read_cached_roots(root)

    def test_bounds_and_closed_private_reply(self):
        row = choice(states=["VISIBLE", "FOCUSED"])
        data = json.dumps([row]).encode()
        self.assertEqual(reader.decode_rows(data)[0]["states"], {"VISIBLE", "FOCUSED"})
        for invalid in (b"", b"[]", b"{?}", b"x" * (reader.MAX_REPLY + 1),
                        json.dumps([dict(row, extra=True)]).encode(),
                        json.dumps([dict(row, states=["unknown"])]).encode()):
            with self.assertRaises((ValueError, TypeError)):
                reader.decode_rows(invalid)

    def test_private_reply_rejects_duplicate_missing_cyclic_and_impossible_parent_links(self):
        root = choice(states=['VISIBLE'], id=0, role='application')
        child = choice(states=['FOCUSED', 'FOCUSABLE'], id=1, parent=0, depth=1)
        separate = choice(states=['VISIBLE'], id=2, role='application')
        result = reader.decode_rows(json.dumps([child, separate, root]).encode())
        self.assertEqual(result[0]['parent'], 0)
        for invalid in ([root, {**child, 'id': 0}], [root, {**child, 'parent': 99}],
                        [root, {**child, 'parent': 1}], [{**root, 'parent': 1, 'depth': 2}, child],
                        [root, {**child, 'depth': 3}], [root, {**child, 'parent': None}],
                        [root, {**child, 'id': True}], [root, {**child, 'depth': True}],
                        [root, {key: value for key, value in child.items() if key != 'parent'}]):
            with self.subTest(invalid=invalid), self.assertRaises((ValueError, TypeError)):
                reader.decode_rows(json.dumps(invalid).encode())

    def test_child_receives_only_native_identity_and_is_reaped_on_success(self):
        window = Mock()
        window.process.pid = 123
        window.generation = "42"
        row = choice(states=["VISIBLE"])
        child = Mock(pid=456)
        child.wait.return_value = 0
        child.poll.return_value = 0

        def start(args, **kwargs):
            self.assertEqual(args[:2], ["/usr/bin/python3", "-EsB"])
            self.assertEqual(Path(args[2]).name, "installed_form_reader.py")
            self.assertEqual(args[3:], ["123", "42"])
            self.assertIsNotNone(kwargs["stdout"])
            self.assertTrue(kwargs["start_new_session"])
            kwargs["stdout"].write(json.dumps([row]).encode())
            return child

        with patch.object(reader.subprocess, "Popen", side_effect=start), \
                patch.object(reader, "group_gone", return_value=True):
            self.assertEqual(reader.fresh_snapshot(window, require)[0]["name"], row["name"])
        self.assertEqual(window.active.call_count, 2)
        self.assertEqual(child.wait.call_count, 1)

    def test_reader_timeout_terminates_and_reaps_the_child_without_using_output(self):
        window = Mock()
        window.process.pid = 123
        window.generation = "42"
        child = Mock(pid=456)
        child.poll.return_value = None
        child.wait.side_effect = [subprocess.TimeoutExpired("reader", 8), -9]
        with patch.object(reader.subprocess, "Popen", return_value=child), \
                patch.object(reader.os, "killpg") as kill, \
                patch.object(reader, "group_gone", return_value=True):
            with self.assertRaisesRegex(ValueError, "form-reader-unavailable"):
                reader.fresh_snapshot(window, require)
        kill.assert_called_once_with(child.pid, reader.signal.SIGKILL)
        self.assertEqual(child.wait.call_count, 2)
        self.assertEqual(window.active.call_count, 2)

    def test_first_fact_return_child_failure_reports_only_fixed_diagnostics_after_retirement(self):
        for payload, reason in (
                (b'reader-fault:bridge-final', 'first-fact-return-empty-reader-bridge-final'),
                (b'reader-fault:tree-final', 'first-fact-return-empty-reader-tree-final'),
                (b'reader-fault:private applicant text', 'first-fact-return-empty-reader-unclassified'),
                (b'reader-fault:bridge-final\nextra', 'first-fact-return-empty-reader-unclassified')):
            with self.subTest(payload=payload):
                window = Mock()
                window.process.pid = 123
                window.generation = '42'
                child = Mock(pid=456)
                child.wait.return_value = 1
                child.poll.return_value = 1

                def start(args, **kwargs):
                    kwargs['stdout'].write(payload)
                    return child

                with reader.form_observation(window, diagnostic='first-fact-return-empty-reader'), \
                        patch.object(reader.subprocess, 'Popen', side_effect=start), \
                        patch.object(reader, 'group_gone', return_value=True) as retired, \
                        self.assertRaisesRegex(ValueError, '^' + reason + '$'):
                    reader.fresh_snapshot(window, require)
                retired.assert_called()
                self.assertEqual(window.active.call_count, 2)

    def test_diagnostic_child_message_contains_no_exception_text_or_native_data(self):
        self.assertEqual(reader.failure_message(ValueError('reader-tree-final')), b'reader-fault:tree-final')
        self.assertEqual(reader.failure_message(RuntimeError('Applicant name and source')), b'reader-fault:unclassified')
        self.assertEqual(reader.failure_message(ValueError('reader-tree-final', 'Applicant name')), b'reader-fault:unclassified')

    def test_reviewed_live_handle_has_closed_faults_in_validation_order(self):
        for handle, fault in (
            ((False, None, None, None), 'handle-process'),
            ((17, '١', None, None), 'handle-generation'),
            ((17, '29', ':1.private', None), 'handle-bus'),
            ((17, '29', ':1.2', '/private-value'), 'handle-path'),
        ):
            with self.subTest(fault=fault):
                self.assertEqual(reader.native_handle_fault(handle), fault)
                error = ValueError('reader-' + fault)
                self.assertEqual(reader.failure_message(error, reviewed=True), ('reader-fault:' + fault).encode())
                self.assertEqual(reader.failure_message(error), b'reader-fault:unclassified')
        self.assertIsNone(reader.native_handle_fault((17, '29', ':1.2', '/valid_path')))

    def test_reviewed_serialized_handle_refusal_is_distinct(self):
        row = dict(name='', labelled_by='', role='entry', text='', states=[], rect=None,
                   id=0, parent=None, depth=0, native=[17, '29', ':1.2', '/hostile-value'])
        with self.assertRaisesRegex(ValueError, '^reader-handle-serialized$'):
            reader.decode_rows(json.dumps([row]).encode(), reviewed=True)
        row['native'] = [17, '29', ':1.2', '/valid_path']
        with self.assertRaisesRegex(ValueError, '^reader-handle-repeated$'):
            reader.decode_rows(json.dumps([row, dict(row, id=1)]).encode(), reviewed=True)

    def test_only_a_proved_local_parent_difference_can_defer_the_first_empty_read(self):
        for kind, expected in (("local", "local-parent"), ("missing", "parent-absent"),
                               ("foreign", "parent-other"), ("application", "parent-other"),
                               ("defunct", "parent-unavailable"), ("cycle", "parent-unavailable"),
                               ("pane", "bridge-forward")):
            with self.subTest(kind=kind):
                view = embedded_view()
                alternate = EmbeddedNode('section', 84)
                view.field.parent = alternate
                if kind == "missing":
                    view.field.parent = None
                if kind == "foreign":
                    alternate.pid = 89
                if kind == "application":
                    alternate.application = 86
                if kind == "defunct":
                    alternate.actual_states.add("DEFUNCT")
                if kind == "cycle":
                    view.field.parent = view.field
                if kind == "pane":
                    view.returned.actual_states.add("FOCUSABLE")
                with self.assertRaisesRegex(ValueError, "^reader-" + expected + "$"):
                    read_cached_roots(view.root)
                view_nodes = (view.root, view.root.children[0], view.host, view.forward, view.pane,
                              view.document, view.field)
                for index, node in enumerate(view_nodes):
                    node.path = f'/org/a11y/atspi/accessible/{index}'
                    node.app = SimpleNamespace(bus_name=f':1.{node.pid}')
                with self.assertRaisesRegex(ValueError, "^reader-" + expected + "$"):
                    read_cached_roots(view.root, reviewed_client=(10, 12, 120, 20))
                if kind == "foreign":
                    self.assertEqual(alternate.refreshes, 0)

    def test_two_successive_empty_return_reads_match_after_at_most_one_initial_discrepancy(self):
        valid = choice(states=["VISIBLE", "FOCUSED"])
        different = {**valid, "states": ["VISIBLE"]}
        marker = "first-fact-return-empty-reader"
        def run(sequence, outcome, expected, *, stage=marker, change_window=False):
            calls = []
            window = SimpleNamespace(process=SimpleNamespace(pid=123), generation="42", window="main", active=Mock())

            def start(args, **options):
                index = len(calls)
                if index:
                    self.assertTrue(calls[-1].poll.called)
                self.assertEqual(args[3:], ["123", "42", "--first-fact-reader"])
                item = sequence[index]
                child = Mock(pid=456 + index)
                calls.append(child)
                if change_window:
                    window.window = "changed"
                child.wait.return_value = child.poll.return_value = int(isinstance(item, str))
                options["stdout"].write((("reader-fault:" + item) if isinstance(item, str) else json.dumps([item])).encode())
                return child

            with reader.form_observation(window, diagnostic=stage), \
                    patch.object(reader.subprocess, "Popen", side_effect=start), \
                    patch.object(reader, "group_gone", return_value=True), \
                    patch.object(reader, "retire", wraps=reader.retire) as retired:
                if outcome:
                    with self.assertRaisesRegex(ValueError, "^" + stage + "-" + outcome + "$"):
                        reader.fresh_snapshot(window, require)
                else:
                    self.assertEqual(reader.fresh_snapshot(window, require), reader.decode_rows(json.dumps([valid]).encode()))
                self.assertEqual(len(calls), expected)
                self.assertEqual(retired.call_args_list, [call(child) for child in calls])
                self.assertTrue(all(child.poll.called for child in calls))
                self.assertGreaterEqual(window.active.call_count, 2 * expected)

        run([valid, valid], None, 2)
        run(["local-parent", valid, valid], None, 3)
        run(["local-parent", "local-parent"], "local-parent", 2)
        run([valid, "local-parent"], "local-parent", 2)
        run([valid, different], "return-changed", 2)
        run(["local-parent", valid, {**valid, "text": "later answer"}], "return-changed", 3)
        run([valid], "identity", 1, change_window=True)
        for refusal in ("owner", "bridge-forward", "bridge-final", "tree-final", "parent-other", "parent-absent",
                        "parent-unavailable", "session", "timeout", "transport"):
            run([refusal], refusal, 1)
        run(["local-parent"], "local-parent", 1, stage="first-fact-return-answers-reader")

    def test_first_fact_diagnostic_context_restores_the_original_reader_scope(self):
        window = SimpleNamespace(_form_observation=False)
        with reader.form_observation(window, diagnostic='first-fact-return-answers-reader'):
            self.assertTrue(window._form_observation)
            with reader.form_observation(window):
                self.assertEqual(window._form_diagnostic, 'first-fact-return-answers-reader')
        self.assertFalse(window._form_observation)
        self.assertIsNone(getattr(window, '_form_diagnostic', None))

    def test_history_child_diagnoses_only_the_first_failed_held_operation(self):
        from io import BytesIO
        from unittest.mock import PropertyMock

        for fault in ("final-parent", "final-child-count", "final-reciprocal", "forward-parent-opportunities"):
            for scoped in (False, True):
                with self.subTest(fault=fault, scoped=scoped):
                    class Leaf(CachedNode):
                        pass

                    leaf = Leaf("paragraph", name="private native name")
                    cue = CachedNode("heading", name="Opportunities", states={"VISIBLE"})
                    root = CachedNode("application", children=(cue, leaf))
                    original_parent = leaf.parent
                    parent = Mock(side_effect=[None] if fault.startswith("forward") else
                                  [original_parent, None if fault == "final-parent" else original_parent])
                    leaf.get_parent = parent
                    original_child = root.getChildAtIndex

                    def child(index):
                        if fault == "final-reciprocal" and index == 1 and len(root.getChildAtIndex.mock_calls) == 4:
                            return cue
                        return original_child(index)

                    root.getChildAtIndex = Mock(side_effect=child)
                    counts = [0, AssertionError("count read after refused parent")] if fault == "final-parent" else (
                        [0, 1] if fault == "final-child-count" else [0, 0])
                    output = BytesIO()
                    with (patch.object(Leaf, "childCount", new_callable=PropertyMock, side_effect=counts) as count,
                          patch.object(reader.sys, "argv",
                                       ["reader", "42", "42", *(["--manual-history"] if scoped else [])]),
                          patch.object(reader.sys, "stdout", SimpleNamespace(buffer=output)),
                          patch.object(reader.resource, "setrlimit")):
                        with patch.object(reader, "read_form",
                                          side_effect=lambda *args, **options: read_cached_roots(root, args=args, options=options)):
                            self.assertEqual(reader.main(), 1)
                    self.assertEqual(output.getvalue(), b"reader-fault:" + fault.encode() if scoped else b"")
                    self.assertEqual(count.call_count, 0 if fault.startswith("forward") else 1 if fault == "final-parent" else 2)

    def test_history_parent_requires_matching_status_output_scope_and_retirement(self):
        exact = b"reader-fault:final-child-count"
        diagnostic = "packet-form-reader-final-child-count"
        generic = "packet-form-reader-unavailable"
        for scoped, status, payload, retired, loses_window, reason in (
            (True, 1, exact, True, False, diagnostic),
            (True, 1, b"reader-fault:forward-parent-packet", True, False, "packet-form-reader-forward-parent-packet"),
            (True, 1, exact + b"\n", True, False, generic),
            (True, 1, exact + b" " * reader.MAX_REPLY, True, False, generic),
            (True, 1, b"reader-fault:arbitrary-private-name", True, False, generic),
            (True, 2, exact, True, False, generic),
            (True, 0, exact, True, False, generic),
            (True, 0, b"{", True, False, "packet-form-reader-decode"),
            (False, 1, exact, True, False, generic),
            (True, 1, exact, False, False, "packet-form-reader-retirement"),
            (True, 1, exact, False, True, "window-identity"),
            (True, None, exact, True, False, "packet-form-reader-timeout"),
        ):
            with self.subTest(scoped=scoped, status=status, reason=reason):
                window = Mock()
                window.process.pid, window.generation = 123, "42"
                window._form_diagnostic = "manual-history" if scoped else None
                if loses_window:
                    window.active.side_effect = [None, ValueError("window-identity")]
                child = Mock(pid=456)
                if status is None:
                    child.wait.side_effect = subprocess.TimeoutExpired("private", 8)
                else:
                    child.wait.return_value = status

                def start(argv, **kwargs):
                    self.assertEqual(argv[-3:] if scoped else argv[-2:],
                                     ["123", "42", "--manual-history"] if scoped else ["123", "42"])
                    kwargs["stdout"].write(payload)
                    return child

                with (patch.object(reader.subprocess, "Popen", side_effect=start) as spawn,
                      patch.object(reader, "retire", return_value=retired) as retire,
                      self.assertRaisesRegex(ValueError, "^" + reason + "$")):
                    reader.fresh_snapshot(window, require, "packet-form-reader")
                spawn.assert_called_once()
                child.wait.assert_called_once_with(timeout=8)
                retire.assert_called_once_with(child)
                self.assertEqual(window.active.call_count, 2)

    def test_history_zero_status_still_requires_a_complete_original_row_reply(self):
        window = Mock()
        window.process.pid, window.generation = 123, "42"
        window._form_diagnostic = "manual-history"
        child = Mock(pid=456)
        child.wait.return_value = 0

        def start(argv, **kwargs):
            self.assertEqual(argv[-3:], ["123", "42", "--manual-history"])
            kwargs["stdout"].write(json.dumps([choice(states=["VISIBLE"])]).encode())
            return child

        with (patch.object(reader.subprocess, "Popen", side_effect=start) as spawn,
              patch.object(reader, "retire", return_value=True) as retire):
            self.assertEqual(len(reader.fresh_snapshot(window, require, "packet-form-reader")), 1)
        spawn.assert_called_once()
        retire.assert_called_once_with(child)
        self.assertEqual(window.active.call_count, 2)

    def test_history_transport_failure_is_closed_without_retry(self):
        window = Mock()
        window.process.pid, window.generation = 123, "42"
        window._form_diagnostic = "manual-history"
        with (patch.object(reader.subprocess, "Popen", side_effect=OSError("private path")) as spawn,
              self.assertRaisesRegex(ValueError, "^packet-form-reader-transport$")):
            reader.fresh_snapshot(window, require, "packet-form-reader")
        spawn.assert_called_once()
        self.assertEqual(window.active.call_count, 2)

    def test_exact_choice_with_missing_state_wins_over_a_different_focused_checkbox(self):
        window = Mock()
        heard = choice("I approve this motivation for the letter")
        target = choice(states={"FOCUSABLE", "ENABLED", "SENSITIVE"})
        window.snapshot.return_value = [heard, target]
        with patch.object(question.time, "sleep"), self.assertRaisesRegex(ValueError, "^packet-fact-state$"):
            question.reach_field(window, target["name"], ("check box",), "packet-fact", require)
        window.focused_in_view.assert_not_called()

    def test_identify_the_observed_stop_without_accepting_any_other_choice(self):
        approval = choice("I approve this motivation for the letter")
        empty = ("Which project or job supports this application? Add and confirm it in Career profile, "
                 "then return to this listing.")
        for rows, expected in (
                ([choice(empty, role="paragraph", states={"VISIBLE"})], "empty-list"),
                ([choice(role="label", states={"VISIBLE"})], "caption-only"),
                ([choice("Include a different contribution")], "include-replacement"),
                ([choice("")], "next-unnamed"),
                ([choice("Review CV and cover letter", role="push button")], "next-review"),
                ([choice("Unrelated private fact")], "next-choice"),
                ([choice("Unrelated private control", role="entry")], "next-other"),
                ([choice("Static unrelated content", role="paragraph", states={"VISIBLE"})], "next-unfocused")):
            for reason in ("packet-fact", "capture-fact"):
                window = Mock()
                window.snapshot.side_effect = [[approval]] + [rows] * 24
                with self.subTest(expected=expected, reason=reason), patch.object(question.time, "sleep"), \
                        self.assertRaisesRegex(ValueError, "^" + reason + "-" + expected + "$"):
                    question.reach_field(window, choice()["name"], ("check box",), reason, require)
                window.focused_in_view.assert_not_called()
                self.assertEqual([call.args[0] for call in window.key.call_args_list], ["Tab"] * 24)

    def test_contribution_diagnostics_never_confuse_unrelated_include_choices_or_changed_wording_with_the_target(self):
        target = choice()['name']
        note = 'Include the saved session note'
        vacancy = 'Include the selected saved vacancy'
        changed = 'Include a different contribution'
        cases = (([choice(note)], 'include-session-note'), ([choice(vacancy)], 'include-saved-vacancy'),
                 ([choice(note), choice(vacancy)], 'include-unrelated-both'),
                 ([choice(target + ' ' + target)], 'include-duplicate-wording'),
                 ([choice(target + ' ' + target.removeprefix('Include '))], 'include-duplicate-wording'),
                 ([choice('Earlier ' + target)], 'include-extra-prefix'),
                 ([choice(target + ' later')], 'include-extra-suffix'),
                 ([choice('Earlier ' + target + ' later')], 'include-extra-around'),
                 ([choice(target.removeprefix('Include '))], 'include-replacement'),
                 ([choice(changed), choice(note)], 'include-replacement'),
                 ([choice('', labelled_by=changed)], 'include-empty-name'),
                 ([choice(note), choice('', labelled_by=changed)], 'include-empty-name'))
        for rows, detail in cases:
            for other in rows[1:]:
                other['states'].discard('FOCUSED')
            for reason in ('packet-fact', 'capture-fact'):
                with self.subTest(detail=detail, reason=reason):
                    window = Mock()
                    window.snapshot.return_value = rows
                    with patch.object(question.time, 'sleep'), self.assertRaisesRegex(ValueError, '^' + reason + '-' + detail + '$'):
                        question.reach_field(window, target, ('check box',), reason, require)
                    window.focused_in_view.assert_not_called()
                    self.assertTrue(all(call.args[0] == 'Tab' for call in window.key.call_args_list))

    def test_report_the_traversal_deadline_independently_of_an_unknown_checkbox(self):
        window = Mock()
        window.snapshot.return_value = [choice("Private choice")]
        with patch.object(question.time, "monotonic", side_effect=[0, 29]), \
                self.assertRaisesRegex(ValueError, "^capture-fact-deadline$"):
            question.reach_field(window, choice()["name"], ("check box",), "capture-fact", require)
        window.key.assert_not_called()
        window.focused_in_view.assert_not_called()

    def test_offscreen_contribution_is_reached_before_visibility_is_required(self):
        window = Mock()
        target = choice()
        other = choice("Other choice")
        window.snapshot.side_effect = [[other], [target]]
        window.focused_in_view.return_value = target
        with patch.object(question.time, "sleep"):
            self.assertIs(question.reach_field(window, target["name"], ("check box",), "packet-fact", require), target)
        window.key.assert_called_once_with("Tab", "packet-fact-focus")
        window.focused_in_view.assert_called_once_with(target["name"], ("check box",), "packet-fact-clipped")

    def test_refuse_missing_conflicting_names_roles_states_and_duplicate_fields(self):
        for rows, reason in (
                ([choice(labelled_by="")], "relation"),
                ([choice(name="", labelled_by="Include a confirmed fact")], "relation"),
                ([choice(labelled_by="Another label")], "relation"),
                ([choice(role="entry")], "role"),
                ([choice(states={"FOCUSED", "VISIBLE"})], "state"),
                ([choice(), choice()], "duplicate")):
            window = Mock()
            window.snapshot.return_value = rows
            with patch.object(question.time, "sleep"), self.assertRaisesRegex(ValueError, "packet-fact-" + reason):
                question.reach_field(window, "Include a confirmed fact", ("check box",), "packet-fact", require)
            window.focused_in_view.assert_not_called()

    def test_require_the_named_answer_itself_to_own_the_keyboard(self):
        target = choice(question.QUESTION, role="entry")
        target["states"].add("EDITABLE")
        target["states"].remove("FOCUSABLE")
        window = Mock()
        window.snapshot.return_value = [target, choice("Another control")]
        with self.assertRaisesRegex(ValueError, "packet-motivation-focus"):
            question.reach_answer(window, ("entry", "text"), "packet-motivation", require)
        window.key.assert_not_called()
        window.focused_in_view.assert_not_called()

    def test_recheck_the_same_focused_field_before_entering_any_answer(self):
        target = choice(question.QUESTION, role="entry")
        target["states"].add("EDITABLE")
        stale = {**target, "states": target["states"] - {"FOCUSABLE"}}

        def wait(ready, reason, seconds):
            self.assertFalse(ready([stale, choice("Another control")]))
            self.assertFalse(ready([target, choice("Another control")]))
            self.assertTrue(ready([target]))
            scroll = choice('Native scroll', role='scroll pane')
            document = choice('Native document', role='document web', parent=scroll['id'], depth=1)
            target.update(parent=document['id'], depth=2)
            current = [scroll, document, target]
            self.assertTrue(ready(current))
            self.assertFalse(ready(current + [choice('Sibling', role='scroll pane', parent=scroll['id'], depth=1)]))
            return current

        for driver, prefix in ((entered_window(), "packet"), (captured_window(), "capture-packet")):
            with self.subTest(driver=driver.__name__):
                window = Mock()
                target.update(parent=None, depth=0)
                stale.update(parent=None, depth=0)
                window.client.return_value = (0, 0, 480, 300)
                window.wait.side_effect = wait
                self.assertIs(driver.Window.focused_in_view(
                    window, target["name"], ("entry", "text"), prefix + "-motivation-clipped"), target)
                window.key.assert_not_called()

    def test_both_window_drivers_check_the_ancestry_again_during_confirmation_readback(self):
        for driver, fact_reason, text_reason in (
                (entered_window(), 'packet-fact-readback', 'packet-motivation-readback'),
                (captured_window(), 'capture-fact-readback', 'capture-packet-motivation-readback')):
            for role, name, reason, options in (
                    ('check box', 'Include a confirmed fact', fact_reason, {'checked': True}),
                    ('entry', question.QUESTION, text_reason, {'value': 'The current answer'})):
                with self.subTest(driver=driver.__name__, role=role):
                    scroll = choice('Scroll', role='scroll pane')
                    document = choice('Document', role='document web', parent=scroll['id'], depth=1)
                    states = choice()['states'] | ({'CHECKED'} if role == 'check box' else {'EDITABLE'})
                    target = choice(name, role=role, parent=document['id'], depth=2, states=states,
                                    text=options.get('value', ''))
                    rows = [scroll, document, target]
                    window = Mock()
                    window.client.return_value = (0, 0, 480, 300)

                    def wait(ready, _reason, _seconds=None, **_options):
                        self.assertTrue(ready(rows))
                        self.assertFalse(ready(rows + [choice('Sibling', role='scroll pane')]))
                        target_changed = {**target, 'parent': scroll['id'], 'depth': 1}
                        self.assertFalse(ready([scroll, document, target_changed]))
                        return rows

                    window.wait.side_effect = wait
                    roles = ('check box',) if role == 'check box' else ('entry', 'text')
                    self.assertIs(driver.Window.focused_in_view(window, name, roles, reason, **options), target)
                    window.key.assert_not_called()
