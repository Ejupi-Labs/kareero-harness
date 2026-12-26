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


def read_cached_roots(*roots, read=reader.read_form, args=(42, 'generation'), options=None):
    desktop = SimpleNamespace(childCount=len(roots), getChildAtIndex=lambda index: roots[index], clear_cache=lambda: None)
    for root in roots:
        root.parent = desktop
    at = SimpleNamespace(Registry=SimpleNamespace(getDesktop=lambda _: desktop), RELATION_LABELLED_BY='labelled-by',
                         DESKTOP_COORDS='desktop', **{'STATE_' + flag: flag for flag in reader.STATES | {'ACTIVE', 'DEFUNCT'}})
    gi = SimpleNamespace(GLib=SimpleNamespace(Error=RuntimeError))
    with patch.dict(sys.modules, {'pyatspi': at, 'gi': SimpleNamespace(repository=gi), 'gi.repository': gi}), \
            patch.object(reader, 'original_process') as original, \
            patch.object(reader, 'owned', return_value=True), \
            patch.object(reader, 'proc_identity', return_value=(1000, 1, 'generation')):
        result = read(*args, **(options or {}))
        original.assert_has_calls([call(*args[:2]), call(*args[:2])])
    return reader.decode_rows(json.dumps(result).encode())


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
