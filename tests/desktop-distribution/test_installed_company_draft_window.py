"""Controls for the installed company draft driver's exact visible selection."""

import importlib.util
import sys
import tempfile
from pathlib import Path
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, PropertyMock, patch

import installed_applicant_check as applicant
import installed_company_draft_window as driver
from installed_applicant_check import CheckFailure


def row(path, role, name='', text='', *, showing=True):
    return {'path': path, 'role': role, 'name': name, 'text': text, 'states': {'VISIBLE', 'ENABLED', 'SENSITIVE'}
            | ({'SHOWING'} if showing else set())}


def document(end):
    return {'filename': 'CV.pdf', 'fileVersionId': f'123e4567-e89b-42d3-a456-{end:012d}', 'contentDigest': str(end) * 64}


def stock_applicant_window(accessibility):
    """Use the installed reader with only its native dependencies replaced."""
    location = Path(__file__).with_name('installed_applicant_window.py')
    spec = importlib.util.spec_from_file_location('_company_stock_applicant_window', location)
    stock = importlib.util.module_from_spec(spec)
    glib = SimpleNamespace(Error=RuntimeError)
    repository = SimpleNamespace(GLib=glib)
    with patch.dict(sys.modules, {'pyatspi': accessibility, 'gi': SimpleNamespace(repository=repository),
                                  'gi.repository': repository}):
        spec.loader.exec_module(stock)
    stock.belongs = lambda observed, expected: observed == expected
    return stock


class CompanyDraftWindowTests(unittest.TestCase):
    def test_editor_return_waits_only_for_the_exact_previous_private_note_view(self):
        for entry in ('Edit note', 'Keep editing'):
            for fault in ('immediate', 'settling', 'stuck', 'changed previous', 'wrong text', 'rival', 'blurred',
                          'wrong employer', 'rebound field', 'regressed', 'missing Save', 'changed privacy'):
                with self.subTest(entry=entry, fault=fault):
                    self.check_return_to_editor(entry, fault)

    def check_return_to_editor(self, entry, fault):
        app = Mock()
        app._word_draft_exact_inventory = False
        company = driver.company_heading(driver.ORIGINAL)
        panel = company, driver.NOTE_REGION
        note = (0, 1)
        keys = []
        app.key.side_effect = keys.append

        def part(slot, role, name, identity):
            return {**row((*note, slot), role, name), 'identity': identity}

        def stable():
            return [{**row((0,), 'landmark', driver.COMPANY_REGION), 'identity': 'company'},
                    {**row((0, 0), 'heading', company), 'identity': 'title'},
                    {**row(note, 'landmark', panel[1]), 'identity': 'note'},
                    part(0, 'heading', panel[1], 'note-title'), part(1, 'paragraph', company, 'employer'),
                    part(2, 'paragraph', driver.NOTE_PRIVACY, 'privacy')]

        editing = entry == 'Edit note'
        prior = driver.NOTE if editing else 'Discard your unsaved note changes?'
        expected = driver.NOTE if editing else driver.UNSAVED
        labels = (entry, 'Remove note', 'Close private note') if editing else (entry, 'Discard changes')

        def previous():
            controls = [part(i + 4, 'push button', label, label) for i, label in enumerate(labels)]
            controls[0]['states'].add('FOCUSED')
            return [*stable(), {**part(3, 'paragraph', prior, 'prompt'), 'raw_note': prior}, *controls]

        def editor():
            field = part(3, 'entry', 'Your private note', 'new')
            field.update(raw_note=expected, description=company + ' ' + driver.NOTE_PRIVACY,
                         note_description_targets=('employer', 'privacy'))
            field['states'].update(('EDITABLE', 'FOCUSED'))
            return [*stable(), field, part(4, 'push button', 'Save note', 'save'),
                    part(5, 'push button', 'Cancel', 'cancel')]

        after = [editor(), editor()]
        if fault == 'settling':
            after.insert(0, previous())
        elif fault == 'changed previous':
            after.insert(0, previous())
            after[0][6]['identity'] = 'another'
        elif fault == 'regressed':
            after[1] = previous()
        elif fault == 'wrong text':
            after[0][6]['raw_note'] += ' changed'
        elif fault == 'rival':
            after[0].append(part(6, 'entry', 'Your private note', 'other'))
        elif fault == 'blurred':
            after[0][6]['states'].discard('FOCUSED')
        elif fault == 'wrong employer':
            after[0][4]['name'] = 'Another employer'
        elif fault == 'changed privacy':
            after[0][5]['identity'] = 'other-privacy'
        elif fault == 'rebound field':
            after[1][6]['identity'] = 'replacement'
        elif fault == 'missing Save':
            del after[0][7]

        def snapshot(*_args, **_kwargs):
            self.assertTrue(app._word_draft_exact_inventory)
            if not keys or fault == 'stuck':
                return previous()
            return after.pop(0)

        clock = [1.0]

        def advance(_):
            clock[0] += 8

        before = previous()
        anchors = driver.private_note_editor_anchors(before, panel)[2]
        with (patch.object(driver, 'snapshot', side_effect=snapshot), patch.object(driver, 'keyboard'),
              patch.object(driver.time, 'monotonic', side_effect=lambda: clock[0]),
              patch.object(driver.time, 'sleep', side_effect=advance)):
            def activate():
                return driver.resume_note_editor(app, panel, entry, expected, anchors)
            if fault in ('immediate', 'settling'):
                field = activate()
                self.assertEqual(field['identity'], 'new')
                self.assertEqual(field['raw_note'], expected)
                self.assertFalse(after)
            else:
                with self.assertRaises(CheckFailure):
                    activate()
                if fault == 'stuck':
                    self.assertGreaterEqual(clock[0], 16)
                elif fault not in ('regressed', 'rebound field'):
                    self.assertGreaterEqual(len(after), 1)
        self.assertEqual(keys, ['Return'])
        self.assertFalse(app._word_draft_exact_inventory)

    def test_discard_preserves_the_saved_note_on_the_same_employer(self):
        for fault in ('none', 'other text', 'another employer', 'new privacy', 'ambiguous decision', 'missing body',
                      'incomplete question', 'lost unsaved words', 'changed decision', 'status question',
                      'status note', 'changed whitespace', 'contradictory body', 'status child', 'absent raw',
                      'replaced prepare', 'hidden editor', 'wrong application branch', 'wrong decision focus',
                      'pending original', 'changed pending', 'structural', 'structural showing loss',
                      'busy application', 'application started', 'disabled prepare at decision',
                      'rebound idle status'):
            with self.subTest(fault=fault):
                self.exercise_discard(fault)

    def exercise_discard(self, fault):
        app = Mock()
        app._word_draft_exact_inventory = False
        company = driver.company_heading(driver.ORIGINAL)
        step, written = 0, False
        keys = []
        decision_reads = 0
        stages = (0, 1, 2, 2, 2, 2, 2, 3, 4, 5, 6, 7, 8, 9)
        focus = ('Edit note', 'Your private note', 'Your private note', 'Save note', 'Cancel',
                 'Original invitation', 'Read saved source', 'Prepare an open application',
                 'Keep editing', 'Your private note', 'Cancel', 'Keep editing', 'Discard changes', 'Edit note')
        actions = ('Return', 'ctrl+a', 'Tab', 'Tab', 'Tab', 'Tab', 'Tab',
                   'Return', 'Return', 'Tab', 'Return', 'Tab', 'Return')

        def key(value):
            nonlocal step
            self.assertEqual(value, actions[step])
            step += 1
            keys.append(value)

        def write(owner, value):
            nonlocal written
            self.assertIs(owner, app)
            self.assertEqual((step, value, written), (2, driver.UNSAVED, False))
            written = True

        app.key.side_effect = key
        note = (0, 1)

        def item(path, role, name, identity):
            result = {**row(path, role, name), 'identity': identity}
            target = focus[step]
            if step == 8 and fault == 'wrong decision focus':
                target = 'Discard changes'
            if step == 8 and decision_reads == 1 and fault in ('pending original', 'changed pending'):
                target = 'Prepare an open application'
            if name == target:
                result['states'].add('FOCUSED')
            return result

        def snapshot(*_args, **_kwargs):
            nonlocal decision_reads
            phase = stages[step]
            if step == 8:
                decision_reads += 1
                if decision_reads == 1 and fault in ('pending original', 'changed pending'):
                    phase = 3
            result = [item((0,), 'landmark', driver.COMPANY_REGION, 'company'),
                      item((0, 0), 'heading', company, 'title'),
                      item(note, 'landmark', driver.NOTE_REGION, 'note'),
                      item((*note, 0), 'heading', driver.NOTE_REGION, 'note-title'),
                      item((*note, 1), 'paragraph', company, 'employer'),
                      item((*note, 2), 'paragraph', driver.NOTE_PRIVACY, 'privacy')]
            if phase in (0, 9):
                value = driver.UNSAVED if phase == 9 and fault == 'other text' else driver.NOTE
                if phase == 9 and fault in ('status note', 'status child'):
                    result.append(item((*note, 3), 'status', driver.NOTE, 'message'))
                    if fault == 'status child':
                        result.append({**item((*note, 3, 0), 'text', driver.NOTE, 'child'), 'raw_note': driver.NOTE})
                    else:
                        result.append({**item((*note, 9), 'paragraph', driver.UNSAVED, 'other'), 'raw_note': driver.UNSAVED})
                elif phase != 9 or fault != 'missing body':
                    body = item((*note, 3), 'paragraph', value, 'body')
                    if phase != 9 or fault != 'absent raw':
                        body['raw_note'] = value.replace(' ', '\n', 1) if phase == 9 and fault == 'changed whitespace' else value
                    result.append(body)
                    if phase == 9 and fault == 'contradictory body':
                        result.append({**item((*note, 9), 'paragraph', driver.UNSAVED, 'other'), 'raw_note': driver.UNSAVED})
                if phase == 9 and fault == 'another employer':
                    result[0]['identity'] = 'another'
                if phase == 9 and fault == 'new privacy':
                    result[5]['identity'] = 'replacement'
                names = ('Edit note', 'Remove note', 'Close private note')
            elif phase in (4, 7, 8):
                if phase != 8 or fault != 'incomplete question':
                    role = 'status' if phase == 8 and fault == 'status question' else 'paragraph'
                    result.append(item((*note, 3), role, 'Discard your unsaved note changes?', 'prompt'))
                names = ('Keep editing', 'Discard changes')
                if phase == 8 and fault == 'ambiguous decision':
                    names += ('Leave without checking',)
                if phase == 8 and fault == 'changed decision':
                    result[4]['identity'] = 'other employer'
            else:
                structural = fault in ('structural', 'structural showing loss')
                path = (*note, 3, 1) if structural else (*note, 3)
                field = item(path, 'entry', 'Your private note', 'field' if phase < 4 else 'return')
                value = driver.UNSAVED if written else driver.NOTE
                if (phase == 6 and fault == 'lost unsaved words'
                        or step == 8 and phase == 3 and fault == 'changed pending'):
                    value = driver.NOTE
                field.update(raw_note=value, description=company + ' ' + driver.NOTE_PRIVACY,
                             note_description_targets=('employer', 'privacy'))
                field['states'].add('EDITABLE')
                if step == 5 and fault == 'hidden editor':
                    field['states'].discard('VISIBLE')
                if structural:
                    context = company + ' ' + driver.NOTE_PRIVACY
                    field.update(note_description_present=False, note_native_description=context,
                                 note_native_name='Your private note', note_label_targets=('label',))
                    form = item((*note, 3), 'form', context, 'form')
                    form.update(note_form_name=context, note_form_relation_count=0)
                    label_row = item((*note, 3, 0), 'label', '', 'label')
                    label_row['note_label_text'] = 'Your private note'
                    if step == 5 and fault == 'structural showing loss':
                        label_row['states'].discard('SHOWING')
                    result.extend([form, label_row, field])
                else:
                    result.append(field)
                names = ('Save note', 'Cancel')
            form_actions = names == ('Save note', 'Cancel') and fault in ('structural', 'structural showing loss')
            result.extend(item((*note, 3, i + 2) if form_actions else (*note, i + 4), 'push button', name, name)
                          for i, name in enumerate(names))
            application = (0, 3)
            result.extend([
                item((0, 2), 'landmark', 'Original source', 'source'),
                item((0, 2, 0), 'link', 'Original invitation', 'invitation'),
                item((0, 2, 1), 'push button', 'Read saved source', 'read-source'),
                item(application, 'landmark', driver.APPLICATION_HEADING, 'application'),
                item((*application, 0), 'heading', driver.APPLICATION_HEADING, 'application-title'),
            ])
            status = driver.PREPARING if step == 8 and fault == 'application started' else ''
            status_identity = 'different-status' if step == 5 and fault == 'rebound idle status' else 'application-status'
            result.append(item((*application, 1), 'status', status, status_identity))
            if step == 5 and fault == 'busy application':
                result[-3]['states'].add('BUSY')
            path = (0, 2, 2) if step == 5 and fault == 'wrong application branch' else (*application, 2)
            identity = 'replacement' if step == 5 and fault == 'replaced prepare' else 'prepare'
            prepare = item(path, 'push button', 'Prepare an open application', identity)
            if step == 8 and fault == 'disabled prepare at decision':
                prepare['states'].discard('ENABLED')
            result.append(prepare)
            return result

        with (patch.object(driver, 'snapshot', side_effect=snapshot), patch.object(driver, 'keyboard'),
              patch.object(driver, 'write_note_text', side_effect=write),
              patch.object(driver, 'await_destination', return_value=('note', note)),
              patch.object(driver.time, 'sleep')):
            with driver.exact_inventory(app):
                if fault in ('none', 'pending original', 'structural'):
                    driver.discard_private_edit(app, company)
                else:
                    stage = {'replaced prepare': 'leave-traversal-identity', 'hidden editor': 'leave-traversal-visibility',
                             'wrong application branch': 'leave-traversal-identity', 'wrong decision focus': 'leave-decision-focus', 'changed pending': 'leave-decision-ownership',
                             'structural showing loss': 'leave-traversal-visibility', 'busy application': 'leave-traversal-control',
                             'application started': 'leave-decision-ownership', 'disabled prepare at decision': 'leave-decision-ownership',
                             'rebound idle status': 'leave-traversal-identity',
                             'lost unsaved words': 'cancel', 'ambiguous decision': 'discard',
                             'changed decision': 'discard', 'incomplete question': 'discard', 'status question': 'discard'}.get(fault, 'original')
                    with self.assertRaisesRegex(CheckFailure, '^company-draft-private-edit-' + stage + '$'):
                        driver.discard_private_edit(app, company)
        self.assertTrue(written)
        length = {'replaced prepare': 5, 'hidden editor': 5, 'wrong application branch': 5,
                  'wrong decision focus': 8, 'changed pending': 8, 'lost unsaved words': 10,
                  'structural showing loss': 5, 'busy application': 5, 'application started': 8,
                  'disabled prepare at decision': 8, 'rebound idle status': 5, 'changed decision': 12,
                  'ambiguous decision': 12, 'incomplete question': 12, 'status question': 12}.get(fault, len(actions))
        self.assertEqual(keys, list(actions[:length]))

    def native_tree(self):
        def node(*children, owner=7):
            item = Mock()
            item.get_process_id.return_value = owner
            item.childCount = len(children)
            item.getChildAtIndex.side_effect = children.__getitem__
            return item

        leaf = node()
        root = node(leaf)
        display = node(root)
        desktop = SimpleNamespace(
            pyatspi=SimpleNamespace(Registry=SimpleNamespace(getDesktop=Mock(return_value=display))),
            belongs=lambda observed, expected: observed == expected,
            describe=Mock(side_effect=lambda item, *, strict=False, defer_relations_for=None: row((), 'section')),
            ACCESS_ERRORS=(RuntimeError,),
        )
        app = Mock()
        app.process.pid = 7
        app.client.return_value = (0, 0, 960, 700)
        app._word_draft_company = None
        return app, desktop, display, root, leaf, node

    def test_refresh_reads_the_owned_heading_without_visiting_the_retiring_native_detail(self):
        for fault in (None, 'wrong region identity', 'wrong heading identity', 'foreign heading owner',
                      'heading never focused', 'focus observed after deadline'):
            with self.subTest(fault=fault):
                app, desktop, display, _, _, node = self.native_tree()
                title = driver.company_heading(driver.ORIGINAL)
                phase = 'waiting'
                clock = 100
                roles = {}
                visited_children = []
                desktop.pyatspi.STATE_VISIBLE = 'visible'
                desktop.pyatspi.STATE_BUSY = 'busy'
                desktop.pyatspi.STATE_FOCUSED = 'focused'
                desktop.normalize = lambda value: ' '.join(value.split())
                desktop.get_text = lambda item, **_kwargs: item.name

                def accessible(role, name='', *children, owner=7):
                    item = node(*children, owner=owner)
                    item.name = name
                    item.getRoleName.return_value = role
                    item.getState.return_value.contains.side_effect = lambda state: state == 'visible'
                    roles[item] = role
                    return item

                heading = accessible('heading', title)
                prepare = accessible('push button', 'Prepare an open application')
                application_title = accessible('heading', driver.APPLICATION_HEADING)
                application = accessible('landmark', driver.APPLICATION_HEADING, application_title, prepare)
                reason = accessible('paragraph', driver.REASON)
                source = accessible('paragraph', driver.ORIGINAL_SOURCE_CONFIRMED)
                outcome = accessible('status', f'Saved company evidence refreshed for {title}.')
                ready = (heading, application, reason, source, outcome)
                region = accessible('landmark', driver.COMPANY_REGION, *ready)
                observed_heading = (accessible('heading', title, owner=8 if fault == 'foreign heading owner' else 7)
                                    if fault in ('wrong heading identity', 'foreign heading owner') else heading)
                observed_region = (accessible('landmark', driver.COMPANY_REGION, *ready)
                                   if fault == 'wrong region identity' else region)
                root = accessible('application', '', observed_region)

                def native_focus(state):
                    nonlocal clock
                    if state == 'focused' and fault == 'focus observed after deadline':
                        clock = 115
                        return True
                    return state == 'visible' or state == 'focused' and phase != 'waiting'

                observed_heading.getState.return_value.contains.side_effect = native_focus

                def child_at(index):
                    visited_children.append((phase, index))
                    if phase != 'full':
                        self.assertEqual(index, 0, 'read of a retiring company detail')
                        return observed_heading
                    return ready[index]

                observed_region.getChildAtIndex.side_effect = child_at

                def describe(item, **_kwargs):
                    observed = row((), roles[item], item.name)
                    if item is heading:
                        observed['states'].add('FOCUSED')
                    return observed

                desktop.describe.side_effect = describe
                opener = dict(row((0, 0, 3), 'push button', 'Read saved company evidence'), identity=node())
                opener['states'].add('FOCUSED')
                before = [
                    dict(row((0, 0), 'landmark', driver.COMPANY_REGION), identity=region),
                    dict(row((0, 0, 0), 'heading', title), identity=heading),
                    dict(row((0, 0, 1), 'landmark', driver.APPLICATION_HEADING), identity=application),
                    dict(row((0, 0, 1, 0), 'heading', driver.APPLICATION_HEADING), identity=application_title),
                    opener,
                ]
                snapshot = driver.snapshot

                def full_inventory(window):
                    nonlocal phase
                    phase = 'full'
                    return snapshot(window)

                def wait(seconds):
                    nonlocal phase, clock
                    self.assertEqual(seconds, .10)
                    phase = 'focused'
                    if fault == 'heading never focused':
                        clock = 115

                # Registry returns the same application at every fresh inventory.
                display.getChildAtIndex.side_effect = (root,).__getitem__
                with (patch.dict(sys.modules, {'installed_applicant_window': desktop}),
                      patch.object(driver, 'focus', return_value=(opener, before)),
                      patch.object(driver, 'destination_tree', wraps=driver.destination_tree) as passive,
                      patch.object(driver, 'snapshot', side_effect=full_inventory) as full,
                      patch.object(driver, 'keyboard') as keyboard,
                      patch.object(driver.time, 'monotonic', side_effect=lambda: clock),
                      patch.object(driver.time, 'sleep', side_effect=wait) as sleep):
                    if fault is None:
                        driver.refresh_company_after_draft(app, title)
                        sleep.assert_called_once_with(.10)
                        full.assert_called_once_with(app)
                        keyboard.assert_called_once_with(app, stage='company')
                        self.assertEqual(passive.call_count, 2)
                        self.assertIn(('full', 1), visited_children)
                        self.assertIn(('full', 4), visited_children)
                    else:
                        expected = 'tree' if fault == 'foreign heading owner' else 'company'
                        with self.assertRaisesRegex(CheckFailure, '^company-draft-' + expected + '$') as failure:
                            driver.refresh_company_after_draft(app, title)
                        if fault == 'foreign heading owner':
                            self.assertEqual(failure.exception.invariant, 'owner')
                        full.assert_not_called()
                        keyboard.assert_not_called()
                        passive.assert_called_once()
                        self.assertEqual(visited_children, [('waiting', 0)])
                        self.assertEqual(sleep.call_count, int(fault == 'heading never focused'))
                    self.assertTrue(all(call.kwargs['deadline'] == 115 for call in passive.call_args_list))
                app.key.assert_called_once_with('Return')

    def test_editable_note_text_has_one_authoritative_raw_read_per_inventory(self):
        for role in ('text', 'paragraph'):
            with self.subTest(role=role):
                app, desktop, _, note, field, node = self.native_tree()
                app._word_draft_note_result = None
                desktop.pyatspi.STATE_BUSY = 88
                desktop.pyatspi.RELATION_DESCRIBED_BY = 77
                note.getState.return_value.contains.return_value = False
                field.queryText.return_value.characterCount = len(driver.NOTE)
                field.description = ''
                relation = Mock()
                relation.getRelationType.return_value = desktop.pyatspi.RELATION_DESCRIBED_BY
                relation.getNTargets.return_value = 2
                relation.getTarget.side_effect = (node(), node()).__getitem__
                field.getRelationSet.return_value = [relation]
                desktop.get_text = lambda *_a, **_kw: 'Context'
                desktop.normalize = lambda text: ' '.join(text.split())
                desktop._writing_value = Mock(side_effect=[None, driver.NOTE])

                def describe(item, **_kwargs):
                    if item is note:
                        return row((), 'landmark', driver.NOTE_REGION)
                    record = row((), role, 'Your private note', driver.NOTE)
                    record['states'].update(('EDITABLE', 'FOCUSED'))
                    return record

                desktop.describe.side_effect = describe
                with (patch.dict(sys.modules, {'installed_applicant_window': desktop}), driver.exact_inventory(app)):
                    tree = driver.snapshot(app)
                actual = next(item for item in tree if item['identity'] is field)
                self.assertIsNone(actual['raw_note'])
                desktop._writing_value.assert_called_once_with(field)
                field.getRelationSet.assert_called_once_with()
                app.key.assert_not_called()

    def test_private_note_description_targets_are_not_children_of_the_editable_field(self):
        company = driver.company_heading(driver.ORIGINAL)
        for arrangement in ('leaf', 'one child', 'unrelated child', 'foreign target', 'inventory change'):
            with self.subTest(arrangement=arrangement):
                app, desktop, display, _, _, node = self.native_tree()
                desktop.pyatspi.RELATION_DESCRIBED_BY = 77
                desktop.pyatspi.STATE_BUSY = 88
                title, heading, employer, privacy = node(), node(), node(), node()
                child = node(owner=8 if arrangement == 'unrelated child' else 7)
                field = node(child) if arrangement in ('one child', 'unrelated child') else node()
                field.queryText.return_value.characterCount = len(driver.NOTE)
                note = node(heading, employer, privacy, field)
                root = node(title, note)
                root.getState.return_value.contains.return_value = False
                display.getChildAtIndex.side_effect = [root]
                names = {
                    root: ('landmark', driver.COMPANY_REGION), title: ('heading', company),
                    note: ('landmark', driver.NOTE_REGION), heading: ('heading', 'Private note'),
                    employer: ('paragraph', company), privacy: ('paragraph', driver.NOTE_PRIVACY),
                    field: ('entry', 'Your private note'), child: ('section', ''),
                }

                def describe(item, *, strict=False, defer_relations_for=None):
                    record = row((), *names[item])
                    if item is field:
                        record['states'].add('EDITABLE')
                        if arrangement == 'inventory change':
                            field.childCount = 1
                    return record

                desktop.describe.side_effect = describe
                desktop.get_text = lambda item, *, writing: names[item][1]
                desktop._writing_value = lambda item: driver.NOTE
                relation = Mock()
                relation.getRelationType.return_value = desktop.pyatspi.RELATION_DESCRIBED_BY
                relation.getNTargets.return_value = 2
                targets = (employer, node(owner=9) if arrangement == 'foreign target' else privacy)
                relation.getTarget.side_effect = targets.__getitem__
                field.getRelationSet.return_value = [relation]
                with patch.dict(sys.modules, {'installed_applicant_window': desktop}):
                    if arrangement in ('leaf', 'one child'):
                        tree = driver.snapshot(app)
                        actual = driver.scoped_control(tree, (company, 'Private note'),
                                                       'Your private note', driver.ENTRIES)
                        self.assertIs(actual['identity'], field)
                        self.assertEqual(actual['note_description_targets'], [employer, privacy])
                        self.assertEqual(actual['raw_note'], driver.NOTE)
                        self.assertEqual([item['identity'] for item in tree if item['identity'] is child],
                                         [child] if arrangement == 'one child' else [])
                    else:
                        with self.assertRaisesRegex(CheckFailure, '^company-draft-tree$'):
                            driver.snapshot(app)
                app.key.assert_not_called()

    def test_editor_description_refuses_each_native_relationship_on_the_first_read_or_recheck(self):
        company = driver.company_heading(driver.ORIGINAL)
        for stage in ("first", "recheck"):
            for fault, reason in (
                ("exact", None), ("absent", "absent"), ("singleton", "singleton"),
                ("duplicate", "duplicate"), ("reversed", "reversed"),
                ("same-text replacement", "foreign-or-replaced"), ("foreign local row", "foreign-or-replaced"),
                ("different relation text", "text-mismatch"),
                ("too many targets", "control"), ("unavailable target", "tree-node"),
                ("foreign process", "tree-owner"),
                ("changed privacy anchor", "privacy"),
            ):
                with self.subTest(stage=stage, fault=fault):
                    app, desktop, display, _, _, node = self.native_tree()
                    desktop.pyatspi.RELATION_DESCRIBED_BY = 77
                    desktop.pyatspi.STATE_BUSY = 88
                    desktop.input_command = Mock(return_value="41")
                    desktop.normalize = lambda text: " ".join(text.split())
                    app.window = "0x29"
                    app._word_draft_note_result = None
                    app._word_draft_exact_inventory = False

                    title, heading, employer, privacy, add, empty, field, save, cancel = (node() for _ in range(9))
                    names = {
                        title: ("heading", company), heading: ("heading", "Private note"),
                        employer: ("paragraph", company), privacy: ("paragraph", driver.NOTE_PRIVACY),
                        add: ("push button", "Add note"), empty: ("paragraph", "No private note saved."),
                        field: ("entry", "Your private note"), save: ("push button", "Save note"),
                        cancel: ("push button", "Cancel"),
                    }
                    replacement, unrelated, outsider = node(), node(), node(owner=8)
                    names[replacement] = names[privacy]
                    names[unrelated] = ("paragraph", "Other control")
                    names[outsider] = names[privacy]
                    note = node(heading, employer, privacy, empty, add)
                    root = node(title, note)
                    names[note] = ("landmark", driver.NOTE_REGION)
                    names[root] = ("landmark", driver.COMPANY_REGION)
                    for container in (root, note):
                        container.getState.return_value.contains.return_value = False
                    display.getChildAtIndex.side_effect = lambda _: root

                    def describe(item, *, strict=False, defer_relations_for=None):
                        projected = row((), *names[item])
                        if item in (add, field):
                            projected["states"].update({"FOCUSED", "FOCUSABLE"})
                        if item is field:
                            projected["states"].add("EDITABLE")
                        return projected

                    desktop.describe.side_effect = describe
                    desktop._writing_value = lambda _: ""
                    field.queryText.return_value.characterCount = 0
                    relation = Mock()
                    relation.getRelationType.return_value = desktop.pyatspi.RELATION_DESCRIBED_BY
                    read_number = 0
                    returns = []
                    capture = driver.snapshot

                    def snapshot(*args, **kwargs):
                        nonlocal read_number
                        if returns:
                            read_number += 1
                            damaged = read_number == (1 if stage == "first" else 2) and fault != "exact"
                            targets = {
                                "absent": (), "singleton": (employer,), "duplicate": (employer, employer),
                                "reversed": (privacy, employer), "same-text replacement": (employer, replacement),
                                "foreign local row": (employer, unrelated), "foreign process": (employer, outsider),
                                "too many targets": (employer, privacy, replacement),
                                "unavailable target": (employer, None),
                            }.get(fault, (employer, privacy)) if damaged else (employer, privacy)
                            shown_privacy = replacement if damaged and fault == "changed privacy anchor" else privacy
                            children = (heading, employer, shown_privacy, field, save, cancel)
                            if damaged and fault == "foreign local row":
                                children += (unrelated,)
                            note.childCount = len(children)
                            note.getChildAtIndex.side_effect = children.__getitem__
                            relation.getNTargets.return_value = len(targets)
                            relation.getTarget.side_effect = targets.__getitem__
                            # The direct route treats a present empty relation as authoritative.
                            field.getRelationSet.return_value = [relation]
                            desktop.get_text = lambda item, *, writing: (
                                "Mismatching relation text" if damaged and fault == "different relation text"
                                and item is privacy else names[item][1])
                        return capture(*args, **kwargs)

                    app.key.side_effect = lambda key: returns.append(key)
                    with (patch.dict(sys.modules, {"installed_applicant_window": desktop}),
                          patch.object(driver, "snapshot", side_effect=snapshot),
                          patch.object(driver, "press"), patch.object(driver, "opened_note_evidence"),
                          patch.object(driver, "write_note_text") as write,
                          patch.object(driver, "checked_note_text"),
                          patch.object(driver, "save_verified_note", return_value=(None, 115)) as save_note,
                          patch.object(driver, "await_note_save"),
                          patch.object(driver.time, "monotonic", return_value=100)):
                        if reason is None:
                            driver.private_save(app, company)
                            write.assert_called_once()
                            save_note.assert_called_once()
                        else:
                            suffix = reason if fault in (
                                "too many targets", "unavailable target", "foreign process", "changed privacy anchor",
                            ) else (
                                f"description-{stage}-{reason}")
                            expected = "company-draft-private-note-editing-" + suffix
                            with self.assertRaisesRegex(CheckFailure, "^" + expected + "$"):
                                driver.private_save(app, company)
                            write.assert_not_called()
                            save_note.assert_not_called()
                    self.assertEqual(returns, ["Return"])
                    attempted = 2 if stage == "recheck" or reason is None else 1
                    self.assertEqual(read_number, attempted)
                    self.assertEqual(field.getRelationSet.call_count, attempted)

    def native_form_refusal(self, stage, faults, expected_reason, *, structural=False):
        company = driver.company_heading(driver.ORIGINAL)
        privacy_text = driver.NOTE_PRIVACY
        context = company + " " + privacy_text
        field_label = "Your private note"
        route = applicant.DRAFT_ROUTE
        pins = {key: "b" * length for key, length in applicant.PIN_LENGTHS.items()} | {"fixtureSha256": "e" * 64}
        prefix = applicant.required_observations(route)
        last = prefix.index("company-identified")
        failed_read = {"first": 1, "recheck": 2}[stage]

        app, desktop, display, _, _, node = self.native_tree()
        desktop.pyatspi.RELATION_DESCRIBED_BY = described = 77
        desktop.pyatspi.RELATION_LABELLED_BY = labelled = 78
        desktop.pyatspi.STATE_BUSY = 88
        desktop.input_command = Mock(return_value="41")
        desktop.normalize = lambda value: " ".join(value.split())
        app.window = "0x29"
        app._word_draft_note_result = None
        app._word_draft_exact_inventory = False

        def native(role, name="", text="", owner=7):
            item = node(owner=owner)
            item.role, item.name, item.text = role, name, text
            item.description = ""
            item.getRoleName.return_value = role
            item.getState.return_value.contains.return_value = False
            item.getRelationSet.return_value = []
            return item

        def children(parent, *items):
            parent.childCount = len(items)
            parent.getChildAtIndex.side_effect = items.__getitem__

        def relation(kind, *targets):
            rel = Mock()
            rel.getRelationType.return_value = kind
            rel.getNTargets.return_value = len(targets)
            rel.getTarget.side_effect = targets.__getitem__
            return rel

        def marked(value):
            first, rest = value.split(" ", 1)
            return first + chr(0xFFFC) + " " + rest

        root, note = native("landmark", driver.COMPANY_REGION), native("landmark", driver.NOTE_REGION)
        title, heading = native("heading", company), native("heading", driver.NOTE_REGION)
        employer, privacy = native("paragraph", company, company), native("paragraph", privacy_text, privacy_text)
        replacement = native("paragraph", privacy_text, privacy_text)
        foreign = native("paragraph", privacy_text, privacy_text, owner=8)
        form, alternate_form = native("form", context), native("form", context)
        label, alternate_label = native("label", "", field_label), native("label", "", field_label)
        panel_slot, extra = native("section"), native("paragraph", "Another visible paragraph")
        field = native("entry", field_label)
        save, cancel = native("push button", "Save note"), native("push button", "Cancel")
        add, empty = native("push button", "Add note"), native("paragraph", "No private note saved.")
        children(root, title, note)
        children(note, heading, employer, privacy, empty, add)
        display.getChildAtIndex.side_effect = lambda _: root
        keys = []
        app.key.side_effect = keys.append
        number = 0

        def has(damage):
            return number == failed_read and damage in faults

        def describe(item, **_):
            hidden = has("no label") and item is label
            clipped = any(has(damage) and item is target for damage, target in (
                ("form not showing", form), ("employer not showing", employer),
                ("privacy not showing", privacy), ("field not showing", field),
                ("label not showing", label), ("save not showing", save), ("cancel not showing", cancel),
            ))
            name = item.name or (field_label if item is field else "")
            projected = row((), item.role, name, item.text, showing=not (hidden or clipped))
            if hidden:
                projected["states"].remove("VISIBLE")
            if item is (field if keys else add):
                projected["states"].update({"FOCUSED", "FOCUSABLE"})
            if item is field:
                projected["states"].add("EDITABLE")
            return projected

        desktop.describe.side_effect = describe
        desktop.get_text = lambda item, **_: item.text or item.name
        desktop._writing_value = lambda _: ""
        field.queryText.return_value.characterCount = 0
        stock_snapshot = driver.snapshot

        def snapshot(*args, **kwargs):
            nonlocal number
            if keys:
                number += 1
                form.role = "section" if has("no form") else "form"
                form.name = ("Another native form" if has("wrong form name") else
                             marked(context) if has("marked form name") else context)
                field.description = ("Another native description" if has("wrong field description") else
                                     marked(context) if has("marked field description") else context)
                field.name = ("" if has("missing native field name") else
                              marked(field_label) if has("marked native field name") else field_label)
                label.text = ("Unrelated label" if has("wrong label text") else
                              marked(field_label) if has("marked label text") else field_label)
                privacy.name = privacy.text = marked(privacy_text) if has("marked original privacy") else privacy_text

                targets = (employer, privacy)
                if has("reversed form targets"):
                    targets = (privacy, employer)
                if has("duplicate form target"):
                    targets = (employer, employer)
                if has("same text replacement target"):
                    targets = (employer, replacement)
                if has("foreign form target"):
                    targets = (employer, foreign)
                if has("excess form targets"):
                    targets = (employer, privacy, replacement)
                form_targets = () if has("empty form relation") else targets[:1] if has("one form target") else targets
                form_relations = [] if structural else [relation(labelled, *form_targets)]
                if has("empty form relation") or has("one form target") or has("bad form relation count"):
                    form_relations = [relation(labelled, *form_targets)]
                if has("split form targets"):
                    form_relations = [relation(labelled, employer), relation(labelled, privacy)]
                if has("multiple form relations"):
                    form_relations.append(relation(labelled, *targets))
                if has("bad form relation count"):
                    form_relations[0].getNTargets.return_value = True
                if has("missing label relation API"):
                    del desktop.pyatspi.RELATION_LABELLED_BY
                if has("late form relation read failure"):
                    unread = relation(99)
                    unread.getRelationType.side_effect = RuntimeError("private-form-value")
                    form_relations = [relation(99), unread]
                form.getRelationSet.return_value = form_relations
                form.getRelationSet.side_effect = RuntimeError("private-form-value") if has("form relation read failure") else None
                field.getRelationSet.return_value = [] if has("missing label relation") else [
                    relation(labelled, alternate_label if has("foreign label identity") else label)]
                if has("multiple label relations"):
                    field.getRelationSet.return_value.append(relation(labelled, label))
                if has("empty present description"):
                    field.getRelationSet.return_value.insert(0, relation(described))
                if has("reversed present description"):
                    field.getRelationSet.return_value.insert(0, relation(described, privacy, employer))
                if has("split present description"):
                    field.getRelationSet.return_value.extend([relation(described, employer), relation(described, privacy)])
                if has("bad description relation count"):
                    malformed = relation(described, employer, privacy)
                    malformed.getNTargets.return_value = "2"
                    field.getRelationSet.return_value.append(malformed)
                if has("late field relation read failure"):
                    unread = relation(99)
                    unread.getRelationType.side_effect = RuntimeError("private-field-value")
                    field.getRelationSet.return_value.append(unread)
                field.getRelationSet.side_effect = RuntimeError("private-field-value") if has("field relation read failure") else None

                members = [label, field, save, cancel]
                if has("implicit label substitute"):
                    members.remove(field)
                    children(label, field)
                outside = []
                if has("disconnected sibling label"):
                    children(panel_slot, label)
                    members[members.index(label)] = panel_slot
                if has("two labels"):
                    members.insert(1, alternate_label)
                if has("missing save"):
                    members.remove(save)
                for damage, control in (("outside field", field), ("outside save", save), ("outside cancel", cancel)):
                    if has(damage):
                        members.remove(control)
                        outside.append(control)
                children(form, *members)
                if has("two forms"):
                    outside.append(alternate_form)
                if has("native alias"):
                    outside.append(save)
                anchors = [heading, employer, privacy]
                if has("shifted original employer"):
                    anchors.insert(1, extra)
                if has("reordered original anchors"):
                    anchors[1], anchors[2] = anchors[2], anchors[1]
                if has("form in later slot"):
                    anchors.append(extra)
                if has("form outside note"):
                    children(root, title, note, form)
                    children(note, *anchors)
                elif has("competing form in slot"):
                    children(panel_slot, form, alternate_form)
                    children(note, *anchors, panel_slot)
                else:
                    children(note, *anchors, form, *outside)

            captured = stock_snapshot(*args, **kwargs)
            if has("captured alias"):
                # The native inventory ordinarily rejects aliases during traversal. Exercise the
                # form verifier's independent identity check on already captured evidence.
                control = next(item for item in captured if item.get("identity") is save)
                captured.append({**control, "role": "paragraph", "name": "", "path": (0, 50)})
            return captured

        def prove(args, supplied_pins, receipt):
            self.assertEqual((args.route, supplied_pins), (route, pins))
            receipt.update(observations=list(prefix[:last]), viewports=[{"width": 960, "height": 700}] * 2,
                           evidence={key: "a" * 64 for key in ("enrollment", "genesis", "originals")})
            driver.write_drafts(app, [document(1), document(2)], receipt["observations"].append)

        argv = ["installed_applicant_check.py",
                *(part for key, value in pins.items() for part in ("--" + key, value)),
                "run", route, "unused-archive", "unused-package-receipt"]
        with tempfile.TemporaryDirectory() as temporary:
            home = Path(temporary)
            with (patch.dict(sys.modules, {"installed_applicant_window": desktop}),
                  patch.object(sys, "argv", argv),
                  patch.object(applicant, "registered_home", return_value=home),
                  patch.object(applicant, "prove_route", side_effect=prove),
                  patch.object(driver, "snapshot", side_effect=snapshot),
                  patch.object(driver, "open_goal", return_value=company),
                  patch.object(driver, "evidence"),
                  patch.object(driver, "press") as press,
                  patch.object(driver, "opened_note_evidence"),
                  patch.object(driver, "write_note_text") as write,
                  patch.object(driver, "save_verified_note") as publish,
                  patch.object(driver, "await_note_save") as saved,
                  patch.object(driver.time, "monotonic", return_value=100)):
                self.assertEqual(applicant.main(), 0)
                press.assert_called_once_with(app, (company, driver.NOTE_REGION), "Open private note")
                write.assert_not_called()
                publish.assert_not_called()
                saved.assert_not_called()
            self.assertEqual(keys, ["Return"])
            self.assertEqual(number, failed_read)
            # Only the owned, exactly named field receives the dedicated native read.
            skipped_field = "marked native field name" in faults or "form outside note" in faults
            self.assertEqual(field.getRelationSet.call_count, failed_read - int(skipped_field))
            if "form outside note" in faults:
                self.assertEqual(form.getRelationSet.call_count, failed_read - 1)
            if any(fault.endswith("present description") for fault in faults):
                self.assertEqual(form.getRelationSet.call_count, failed_read - 1)
            self.assertLessEqual(form.getRelationSet.call_count, failed_read)
            privacy.getRelationSet.assert_not_called()
            employer.getRelationSet.assert_not_called()
            label.getRelationSet.assert_not_called()
            raw = (home / applicant.RESULT_NAME).read_bytes()
            self.assertNotIn(company.encode(), raw)
            self.assertNotIn(privacy_text.encode(), raw)
            self.assertNotIn(field_label.encode(), raw)
            self.assertNotIn(driver.NOTE.encode(), raw)
            self.assertNotIn(b"ufffc", raw)
            self.assertNotIn(b"Mock", raw)
            self.assertNotIn(b"private-form-value", raw)
            self.assertNotIn(b"private-field-value", raw)
            receipt = applicant.read_private_result(home)
            if isinstance(expected_reason, tuple):
                self.assertIn(receipt["reason"], expected_reason)
                expected_reason = receipt["reason"]
            wrong_route_pins = {key: pins[key] for key in applicant.PIN_LENGTHS}
            wrong_route = applicant.new_receipt("first-launch", wrong_route_pins)
            wrong_route.update(outcome="FAIL", reason=expected_reason)
            self.assertIsNone(applicant.valid_receipt(wrong_route, "first-launch", wrong_route_pins, 0))
            expected = applicant.new_receipt(route, pins)
            expected.update(outcome="FAIL", reason=expected_reason, observations=list(prefix[:last + 1]),
                            viewports=[{"width": 960, "height": 700}] * 2,
                            evidence={key: "a" * 64 for key in ("enrollment", "genesis", "originals")})
            self.assertEqual(receipt, expected)
            self.assertEqual(applicant.read_route(home / applicant.RESULT_NAME, 0, route, pins), expected)

            for changes in ({"outcome": "PASS"}, {"outcome": "INCOMPLETE"},
                            {"observations": list(prefix[:last])}, {"observations": list(prefix[:last + 2])},
                            {"reason": expected_reason + "-native-value"},
                            {"evidence": expected["evidence"] | {"nativeId": "a" * 64}}):
                with self.subTest(wrong_boundary=changes):
                    self.assertIsNone(applicant.valid_receipt(receipt | changes, route, pins, 0))

    def test_native_form_refusals_cross_the_private_result_boundary_on_both_add_reads(self):
        cases = (
            (("no form",), "form-inventory"),
            (("two forms", "wrong form name"), "form-inventory"),
            (("form not showing",), "form-visibility"),
            (("outside field",), "form-ancestry"),
            (("wrong form name", "reversed form targets"), "form-name"),
            (("marked form name",), "form-name-object-marker"),
            (("empty form relation",), "form-targets"),
            (("multiple form relations",), "form-targets"),
            (("duplicate form target",), "form-targets"),
            (("same text replacement target",), "form-targets"),
            (("reversed form targets", "wrong field description"), "form-targets"),
            (("employer not showing",), "anchor-visibility"),
            (("privacy not showing",), "anchor-visibility"),
            (("privacy not showing", "wrong field description"), "field-description"),
            (("wrong field description", "missing native field name"), "field-description"),
            (("marked field description",), "field-description-object-marker"),
            (("missing native field name",), "field-name"),
            (("field not showing",), "field-visibility"),
            (("no label",), "label-inventory"),
            (("two labels",), "label-inventory"),
            (("label not showing",), "label-visibility"),
            (("wrong label text",), "label-text"),
            (("marked label text",), "label-text-object-marker"),
            (("foreign label identity",), "label-relation"),
            (("multiple label relations",), "label-relation"),
            (("missing label relation", "missing save"), "label-relation"),
            (("missing save",), "action-membership"),
            (("outside save",), "action-membership"),
            (("outside cancel",), "action-membership"),
            (("outside save", "save not showing"), "action-visibility"),
            (("cancel not showing",), "action-visibility"),
            (("captured alias",), "identity"),
        )
        for stage in ("first", "recheck"):
            for faults, token in cases:
                with self.subTest(stage=stage, faults=faults):
                    self.native_form_refusal(stage, faults, f"company-draft-private-note-editing-form-{stage}-{token}")

    def test_native_form_diagnostics_leave_authoritative_and_earlier_refusals_in_place(self):
        for stage in ("first", "recheck"):
            for faults, suffix in (
                (("empty present description",), f"description-{stage}-absent"),
                (("reversed present description",), f"description-{stage}-reversed"),
                (("foreign form target", "wrong form name"), "tree-owner"),
                (("excess form targets", "wrong form name"), "control"),
                (("native alias", "wrong form name"), "tree-inventory"),
                (("marked original privacy", "wrong form name"), "privacy"),
                (("marked native field name", "wrong form name"), "control"),
            ):
                with self.subTest(stage=stage, faults=faults):
                    self.native_form_refusal(stage, faults, "company-draft-private-note-editing-" + suffix)

    def test_structural_note_cannot_replace_a_present_or_unavailable_relation_in_the_result(self):
        for stage in ("first", "recheck"):
            base = "company-draft-private-note-editing-"
            form_targets = f"form-{stage}-form-targets"
            for fault, tokens in (
                ("empty form relation", (form_targets,)),
                ("one form target", (form_targets,)),
                ("split form targets", (form_targets, "control")),
                ("bad form relation count", (form_targets, "control")),
                ("split present description", (f"description-{stage}-unclassified", "control")),
                ("bad description relation count", (f"description-{stage}-unclassified", "control")),
                ("field relation read failure", ("tree-read", "control")),
                ("late field relation read failure", ("tree-read", "control")),
                ("form relation read failure", ("tree-read", "control")),
                ("late form relation read failure", ("tree-read", "control")),
                ("missing label relation", (f"form-{stage}-label-relation",)),
                ("missing label relation API", (f"form-{stage}-label-relation", "control")),
                ("implicit label substitute", (f"form-{stage}-label-relation", f"form-{stage}-form-ancestry", "control")),
                ("disconnected sibling label", (f"form-{stage}-label-relation", f"form-{stage}-form-ancestry", "control")),
                ("two labels", (f"form-{stage}-label-inventory",)),
                ("outside save", (f"form-{stage}-action-membership",)),
                ("form in later slot", (f"form-{stage}-form-ancestry", "control")),
                ("form outside note", ("control", f"form-{stage}-form-inventory")),
                ("competing form in slot", (f"form-{stage}-form-inventory", "control")),
                ("shifted original employer", ("employer", f"form-{stage}-form-ancestry", "control")),
                ("reordered original anchors", ("employer", "privacy", f"form-{stage}-form-ancestry", "control")),
            ):
                with self.subTest(stage=stage, fault=fault):
                    self.native_form_refusal(stage, (fault,), tuple(base + token for token in tokens), structural=True)

    def test_split_description_cannot_be_joined_even_with_a_proven_named_form(self):
        for stage in ("first", "recheck"):
            with self.subTest(stage=stage):
                base = "company-draft-private-note-editing-"
                self.native_form_refusal(stage, ("split present description",),
                                         (base + f"description-{stage}-unclassified", base + "control"))

    def test_named_private_form_is_verified_natively_through_save(self):
        cases = {
            "first": ("exact", "empty authoritative relation", "wrong description", "wrong form name",
                      "reversed form targets", "empty form relation", "wrong label", "foreign label",
                      "duplicate form", "outside actions", "replaced privacy", "hidden label"),
            "recheck": ("exact", "empty authoritative relation", "changed route", "replaced form",
                        "replaced label", "wrong description", "wrong form name"),
            "readback": ("changed route", "replaced form", "replaced label", "outside actions",
                         "rebound privacy anchor"),
            "edit": ("rebound privacy anchor",),
            "save": ("changed route", "replaced form", "replaced label", "wrong description",
                     "wrong form name", "outside actions", "empty authoritative relation", "rebound privacy anchor"),
        }
        for stage, faults in cases.items():
            for fault in faults:
                with self.subTest(stage=stage, fault=fault):
                    self.native_note_visit(stage, fault)

    def test_each_native_note_proof_survives_the_existing_typing_and_save_traversal(self):
        for route, wrapped in (("direct", False), ("form", False), ("structural", False), ("structural", True)):
            with self.subTest(route=route, wrapped_form=wrapped):
                self.native_note_visit("first", "exact", route=route, traverse=True, wrapped=wrapped)

    def test_structural_note_refuses_replacement_or_route_switch_before_the_next_input(self):
        for stage, fault, route in (
            ("first", "nonstandard original slots", "structural"),
            ("recheck", "named route appeared", "structural"),
            ("recheck", "named route disappeared", "form"),
            ("recheck", "replaced form", "structural"),
            ("recheck", "replaced slot wrapper", "structural"),
            ("readback", "direct route appeared", "structural"),
            ("readback", "rebound privacy anchor", "structural"),
            ("traversal", "replaced label", "structural"),
            ("traversal", "replaced slot wrapper", "structural"),
            ("save", "named route appeared", "structural"),
            ("save", "direct route appeared", "structural"),
            ("save", "field no longer owned", "structural"),
        ):
            with self.subTest(stage=stage, fault=fault, initial_route=route):
                self.native_note_visit(stage, fault, route=route, traverse=True, wrapped=True)

    def test_stock_description_takes_one_field_relation_inventory_at_each_edit_snapshot(self):
        self.native_note_visit("first", "exact", route="structural", traverse=True, wrapped=True,
                               stock_describe=True)

    def test_stock_description_cannot_erase_the_first_relation_failure_with_a_second_read(self):
        for stage in ("first", "recheck", "save"):
            for fault in ("reversed first field relation", "split first field relation", "unavailable first field relation"):
                with self.subTest(stage=stage, fault=fault):
                    self.native_note_visit(stage, fault, route="structural", traverse=True, wrapped=True,
                                           stock_describe=True)

    def test_stock_description_refuses_a_second_editable_with_the_same_native_note_label(self):
        for stage in ("first", "recheck", "save"):
            with self.subTest(stage=stage):
                self.native_note_visit(stage, "second editable with the note label", route="structural",
                                       traverse=True, wrapped=True, stock_describe=True)

    def test_stock_description_refuses_a_competing_editable_in_the_same_note_form(self):
        for stage in ("first", "recheck", "save"):
            with self.subTest(stage=stage):
                self.native_note_visit(stage, "second named editable", route="structural",
                                       traverse=True, wrapped=True, stock_describe=True)

    def test_stock_description_allows_a_named_unrelated_editable_outside_the_note(self):
        self.native_note_visit("first", "exact", route="structural", traverse=True, wrapped=True,
                               stock_describe=True, unrelated_editor=True)

    def native_note_visit(self, stage, fault, *, route="form", traverse=False, wrapped=False, stock_describe=False,
                          unrelated_editor=False):
        company = driver.company_heading(driver.ORIGINAL)
        privacy_text = driver.NOTE_PRIVACY
        context = company + " " + privacy_text
        app, desktop, display, _, _, node = self.native_tree()
        desktop.pyatspi.RELATION_DESCRIBED_BY = 77
        desktop.pyatspi.RELATION_LABELLED_BY = 78
        desktop.pyatspi.STATE_BUSY = 88
        if stock_describe:
            desktop = stock_applicant_window(desktop.pyatspi)
            for state in desktop.STATES:
                setattr(desktop.pyatspi, "STATE_" + state, state)
            desktop.pyatspi.DESKTOP_COORDS = 0
        else:
            desktop.normalize = lambda text: " ".join(text.split())
        app.window = "0x29"
        app._word_draft_note_result = None
        app._word_draft_exact_inventory = False
        roles = {}

        def native(role, name="", text="", owner=7):
            item = node(owner=owner)
            item.name = name
            item.description = ""
            item.getRoleName.return_value = role
            item.getState.return_value.contains.return_value = False
            item.getRelationSet.return_value = []
            roles[item] = (role, name, text)
            if stock_describe:
                item.getState.return_value.contains.side_effect = lambda state: state in describe(item)["states"]
                item.queryText.return_value.characterCount = len(text)
                item.queryText.return_value.getText.side_effect = lambda start, end: native_text(item)[start:end]
                item.queryComponent.return_value.getExtents.return_value = SimpleNamespace(x=20, y=20, width=600, height=28)
            return item

        def children(parent, *items):
            parent.childCount = len(items)
            parent.getChildAtIndex.side_effect = items.__getitem__

        def link(kind, *targets):
            rel = Mock()
            rel.getRelationType.return_value = kind
            rel.getNTargets.return_value = len(targets)
            rel.getTarget.side_effect = targets.__getitem__
            return rel

        root, note = native("landmark", driver.COMPANY_REGION), native("landmark", driver.NOTE_REGION)
        title, heading = native("heading", company), native("heading", driver.NOTE_REGION)
        employer = native("paragraph", company, company)
        privacy = native("paragraph", privacy_text, privacy_text)
        other_privacy = native("paragraph", privacy_text, privacy_text)
        form, other_form = native("form", context), native("form", context)
        form_slot, other_slot = native("grouping", "Note content"), native("grouping", "Note content")
        intervening = native("paragraph", "Another visible paragraph")
        label = native("label", "", "Your private note")
        other_label = native("label", "", "Your private note")
        foreign_label = native("label", "", "Your private note", owner=8)
        field = native("entry", "Your private note")
        sibling = native("entry", "Unrelated reference" if unrelated_editor or fault == "second named editable" else "")
        if fault == "second editable with the note label":
            sibling.getRelationSet.return_value = [link(78, label)]
        save, cancel = native("push button", "Save note"), native("push button", "Cancel")
        edit = stage == "edit"
        add = native("push button", "Edit note" if edit else "Add note")
        empty = native("paragraph", driver.NOTE if edit else "No private note saved.")
        if edit:
            empty.queryText.return_value.characterCount = len(driver.NOTE)
        saved_actions = (native("push button", "Remove note"), native("push button", "Close private note")) if edit else ()
        children(root, title, note, *((sibling,) if unrelated_editor else ()))
        children(form_slot, empty, add, *saved_actions)
        children(note, heading, employer, privacy, form_slot)
        if fault == "nonstandard original slots":
            children(note, heading, intervening, employer, privacy, form_slot)
        display.getChildAtIndex.side_effect = lambda _: root
        keys = []
        app.key.side_effect = keys.append
        text = driver.NOTE if edit else ""
        focused = add
        hidden = None
        number = 0
        field_reads = []
        stage_number = {"first": 1, "recheck": 2, "readback": 3, "traversal": 5,
                        "save": 6 if traverse else 4, "edit": 3}[stage]

        def describe(item, **_):
            projected = row((), *roles[item], showing=item is not hidden)
            if isinstance(item.name, str):
                projected["observed_name"] = " ".join(item.name.split())
            if item is hidden:
                projected["states"].discard("VISIBLE")
            if item is focused:
                projected["states"].update({"FOCUSED", "FOCUSABLE"})
            if item in (field, sibling):
                projected["states"].add("EDITABLE")
                projected["description"] = item.description
            if item in (form, other_form):
                projected["name"] = item.name
            return projected

        def native_text(item):
            return text if item is field else roles[item][2]

        if not stock_describe:
            desktop.describe.side_effect = describe
            desktop.get_text = lambda item, **_: roles[item][2] or roles[item][1]
            desktop._writing_value = lambda _: text
        stock_snapshot = driver.snapshot

        def snapshot(*args, **kwargs):
            nonlocal number, focused, hidden
            if keys:
                number += 1
                damage = fault if ("ctrl+a" in keys if edit else number >= stage_number) else ""
                focused = field if edit or number <= 3 or traverse and "Tab" not in keys else save
                field.queryText.return_value.characterCount = len(text)
                field.description = "Wrong description" if damage == "wrong description" else context
                form.name = "Wrong form name" if damage == "wrong form name" else context
                active_label = other_label if damage == "replaced label" else label
                if damage == "wrong label":
                    roles[label] = ("label", "", "Introduction")
                hidden = label if damage == "hidden label" else None
                active_form = other_form if damage == "replaced form" else form
                shown_privacy = other_privacy if damage == "rebound privacy anchor" else privacy
                targets = (privacy, employer) if damage == "reversed form targets" else (
                    employer, other_privacy if damage == "replaced privacy" else shown_privacy)
                observed_route = {"named route appeared": "form", "direct route appeared": "direct",
                                  "named route disappeared": "structural"}.get(damage, route)
                active_form.getRelationSet.return_value = [] if observed_route == "structural" else [link(78, *targets)]
                if observed_route == "structural" and wrapped:
                    active_form.getRelationSet.return_value = [link(99)]
                if damage == "empty form relation":
                    active_form.getRelationSet.return_value = [link(78)]
                field.getRelationSet.return_value = [link(78, foreign_label if damage == "foreign label"
                                                           else active_label)]
                if damage == "empty authoritative relation":
                    field.getRelationSet.return_value.insert(0, link(77))
                if damage == "changed route" or observed_route == "direct":
                    field.getRelationSet.return_value.insert(0, link(77, employer, privacy))
                if damage == "outside actions":
                    children(active_form, active_label, field)
                    children(note, heading, employer, shown_privacy, active_form, save, cancel)
                else:
                    extra_editors = (sibling,) if damage in (
                        "second editable with the note label", "second named editable") else ()
                    children(active_form, active_label, field, save, cancel, *extra_editors)
                    extra = (other_form,) if damage == "duplicate form" else ()
                    children(note, heading, employer, shown_privacy, active_form, *extra)
                if damage != "outside actions":
                    slot = other_slot if damage == "replaced slot wrapper" else form_slot
                    children(slot, active_form)
                    children(note, heading, employer, shown_privacy, slot, *extra)
                if fault == "nonstandard original slots":
                    children(note, heading, intervening, employer, shown_privacy, form_slot)
                if damage == "field no longer owned":
                    field.get_process_id.return_value = 8
                if stock_describe:
                    field_reads.append(0)

                    def field_relations():
                        field_reads[-1] += 1
                        current = field.getRelationSet.return_value
                        if field_reads[-1] != 1:
                            return current
                        if damage == "reversed first field relation":
                            return [link(77, privacy, employer), *current]
                        if damage == "split first field relation":
                            return [link(77, employer), link(77, privacy), *current]
                        if damage == "unavailable first field relation":
                            raise RuntimeError("synthetic native reader failure")
                        return current

                    field.getRelationSet.side_effect = field_relations
            return stock_snapshot(*args, **kwargs)

        def physical_input(tool, action, *arguments, **_):
            nonlocal text
            self.assertEqual(tool, "xdotool")
            if action == "type":
                self.assertEqual(arguments[:-1], ("--clearmodifiers", "--delay", "12"))
                text = arguments[-1]
                return ""
            self.assertEqual(action, "getwindowfocus")
            return "41"

        desktop.input_command = Mock(side_effect=physical_input)
        opened = []
        original_open = driver.open_empty_note_editor

        def observe_open(*args):
            selected = original_open(*args)
            opened.append(selected)
            return selected

        def activate_save(window, binding, _save, _deadline):
            window.key('Return')
            return other_form, binding.form_route[-1][1]

        with (patch.dict(sys.modules, {"installed_applicant_window": desktop}),
              patch.object(driver, "snapshot", side_effect=snapshot),
              patch.object(driver, "press"), patch.object(driver, "opened_note_evidence"),
              patch.object(driver, "write_note_text", wraps=driver.write_note_text) as write,
              patch.object(driver, "open_empty_note_editor", side_effect=observe_open),
              patch.object(driver.time, "sleep"),
              patch.object(driver, "await_note_save") as saved,
              patch.object(driver, 'activate_note_save', side_effect=activate_save),
              patch.object(driver.time, "monotonic", return_value=100)):
            if fault == "exact":
                driver.private_save(app, company)
                self.assertEqual(keys, ["Return", "Tab", "Return"] if traverse else ["Return", "Return"])
                write.assert_called_once_with(app, driver.NOTE)
                saved.assert_called_once()
                if traverse:
                    self.assertEqual(number, 6)
                    self.assertEqual(field.getRelationSet.call_count, number)
                    self.assertEqual(form.getRelationSet.call_count, 0 if route == "direct" else number)
                if route == "structural":
                    self.assertEqual(len(opened), 1)
                    self.assertFalse(opened[0].get("note_description_targets"))
                    self.assertFalse(opened[0].get("note_form_targets"))
                    self.assertEqual(saved.call_args.args[2].description_paths, ((0, 1, 1), (0, 1, 2)))
            else:
                expected = {"readback": "private-note-readback-control", "save": "private-note-save-control",
                            "edit": "private-edit-selection"}.get(stage) if fault == "rebound privacy anchor" else None
                with self.assertRaises(CheckFailure) as refused:
                    action = driver.discard_private_edit if edit else driver.private_save
                    action(app, company)
                if expected is not None:
                    self.assertEqual(str(refused.exception), "company-draft-" + expected)
                if fault == "nonstandard original slots":
                    self.assertIn(keys, ([], ["Return"]))
                else:
                    expected_keys = ["Return", "ctrl+a"] if edit else ["Return"]
                    if traverse and stage == "save":
                        expected_keys.append("Tab")
                    self.assertEqual(keys, expected_keys)
                    if traverse:
                        self.assertEqual(number, stage_number)
                    else:
                        self.assertGreaterEqual(number, stage_number)
                written = int(stage in ("readback", "traversal", "save"))
                self.assertEqual(write.call_count, written)
                self.assertEqual(sum(call.args[1] == "type" for call in desktop.input_command.call_args_list), written)
                saved.assert_not_called()
            if stock_describe:
                self.assertEqual(field_reads, [1] * number)
                if fault == "exact":
                    self.assertEqual(form.getRelationSet.call_count, number)
                    self.assertLessEqual(label.getRelationSet.call_count, number)
                else:
                    self.assertIn(str(refused.exception), (
                        f"company-draft-private-note-editing-description-{stage}-reversed",
                        "company-draft-private-note-editing-control", "company-draft-private-note-editing-tree-read",
                        "company-draft-private-note-save-control", "company-draft-private-note-save-tree-read",
                    ))

    def test_editor_description_defensively_classifies_captured_local_mismatch_and_unavailable_evidence(self):
        employer, privacy = object(), object()
        expected = ("Verified employer", "Existing privacy notice")
        originals = (employer, privacy)
        with self.subTest("local mismatch"):
            self.assertEqual(driver.private_note_description_fault(
                originals, [{"Other employer"}, {expected[1]}], originals, " ".join(expected), expected,
            ), "local-mismatch")
        with self.subTest("missing acquired evidence"):
            self.assertEqual(driver.private_note_description_fault(
                None, None, originals, None, expected,
            ), "unclassified")

    def test_goal_observation_requires_a_complete_owned_tree(self):
        cases = {
            'desktop': 'desktop', 'missing root child': 'node', 'multiple owned roots': 'roots',
            'no owned root': 'roots', 'missing descendant': 'node', 'foreign descendant': 'owner',
            'over node budget': 'nodes', 'over depth budget': 'depth', 'negative inventory': 'inventory',
            'changed root count': 'inventory', 'changed child at same count': 'inventory',
            'changed desktop child at same count': 'inventory',
            'repeated child': 'inventory', 'read error in child': 'read',
        }
        for fault in ('none', *cases):
            with self.subTest(fault=fault):
                app, desktop, display, root, leaf, node = self.native_tree()
                if fault == 'desktop':
                    desktop.pyatspi.Registry.getDesktop.return_value = None
                elif fault == 'missing root child':
                    display.getChildAtIndex.side_effect = [None]
                elif fault == 'multiple owned roots':
                    display.childCount = 2
                    display.getChildAtIndex.side_effect = [root, node()]
                elif fault == 'no owned root':
                    root.get_process_id.return_value = 8
                elif fault == 'missing descendant':
                    root.getChildAtIndex.side_effect = [None]
                elif fault == 'foreign descendant':
                    leaf.get_process_id.return_value = 8
                elif fault == 'over node budget':
                    root.childCount = 1600
                elif fault == 'over depth budget':
                    branch = leaf
                    for _ in range(48):
                        branch = node(branch)
                    root.getChildAtIndex.side_effect = [branch]
                elif fault == 'negative inventory':
                    root.childCount = -1
                elif fault == 'changed root count':
                    def change_count():
                        root.childCount = 0
                    leaf.clear_cache.side_effect = change_count
                elif fault == 'changed child at same count':
                    root.getChildAtIndex.side_effect = [leaf, node()]
                elif fault == 'changed desktop child at same count':
                    display.getChildAtIndex.side_effect = [root, node()]
                elif fault == 'repeated child':
                    root.childCount = 2
                    root.getChildAtIndex.side_effect = [leaf, leaf]
                elif fault == 'read error in child':
                    leaf.get_process_id.side_effect = RuntimeError('private native diagnostic')
                with patch.dict(sys.modules, {'installed_applicant_window': desktop}):
                    if fault == 'none':
                        tree = driver.snapshot(app, visit='writer', surface='today')
                        self.assertEqual([item['identity'] for item in tree], [root, leaf])
                    else:
                        reason = f'^company-draft-tree-writer-today-{cases[fault]}$'
                        with self.assertRaisesRegex(CheckFailure, reason):
                            driver.open_goal(app, visit='writer')
                        desktop.pyatspi.Registry.getDesktop.assert_called_once_with(0)
                app.key.assert_not_called()

    def test_goal_detail_attributes_only_the_failed_native_operation(self):
        for visit in ('writer', 'reader'):
            for stage, operation in (
                ('settle', 'desktop'), ('settle', 'role'), ('settle', 'state'), ('settle', 'children'),
                ('settle', 'inventory'), ('traverse', 'cache-owner'), ('traverse', 'label'),
                ('traverse', 'content'), ('traverse', 'geometry'), ('traverse', 'inventory'),
                ('traverse', 'unattributed'),
            ):
                with self.subTest(visit=visit, stage=stage, operation=operation):
                    app, desktop, display, root, leaf, _ = self.native_tree()
                    desktop = stock_applicant_window(desktop.pyatspi)
                    hints = ('BUSY', *desktop.STATES)
                    for index, name in enumerate(hints):
                        setattr(desktop.pyatspi, 'STATE_' + name, index + 1)
                    desktop.pyatspi.DESKTOP_COORDS = 0
                    root.getRoleName.return_value = 'application'
                    leaf.getRoleName.return_value = 'heading'
                    root.name = ''
                    leaf.name = driver.GOAL
                    leaf.description = ''
                    leaf.getRelationSet.return_value = []
                    desktop.pyatspi.RELATION_DESCRIBED_BY = 90
                    for item in (root, leaf):
                        item.getState.return_value.contains.side_effect = lambda state: state == desktop.pyatspi.STATE_VISIBLE
                        item.queryText.return_value.characterCount = 0
                        item.queryText.return_value.getText.return_value = ''
                    leaf.queryComponent.return_value.getExtents.return_value = SimpleNamespace(x=1, y=2, width=3, height=4)
                    error = RuntimeError('private native diagnostic')
                    if operation == 'desktop':
                        desktop.pyatspi.Registry.getDesktop.side_effect = error
                    elif operation == 'role':
                        leaf.getRoleName.side_effect = error
                    elif operation == 'state':
                        leaf.getState.side_effect = error
                    elif operation == 'children':
                        root.getChildAtIndex.side_effect = error
                    elif operation == 'cache-owner':
                        leaf.clear_cache.side_effect = error
                    elif operation == 'inventory':
                        display.getChildAtIndex.side_effect = [root, error]
                    elif operation == 'label':
                        type(leaf).name = PropertyMock(side_effect=error)
                    elif operation == 'content':
                        leaf.queryText.side_effect = error
                    elif operation == 'geometry':
                        leaf.queryComponent.side_effect = error
                    elif operation == 'unattributed':
                        desktop.describe = Mock(side_effect=error)
                    reason = f'^company-draft-tree-{visit}-goal-detail-{stage}-read-{operation}$'
                    with patch.dict(sys.modules, {'installed_applicant_window': desktop}), \
                            self.assertRaisesRegex(CheckFailure, reason):
                        if stage == 'settle':
                            driver.await_destination(app, driver.GOAL, visit=visit, surface='goal-detail')
                        else:
                            driver.focus(app, driver.GOAL, 'Followed companies', visit=visit, surface='goal-detail')
                    desktop.pyatspi.Registry.getDesktop.assert_called_once_with(0)
                    app.key.assert_not_called()
                    if operation == 'inventory':
                        self.assertEqual(display.getChildAtIndex.call_count, 2)

    def test_goal_detail_keeps_exact_owner_and_repeat_inventory_reads(self):
        app, desktop, display, root, leaf, _ = self.native_tree()
        desktop.describe.side_effect = lambda item, *, strict, observe_read: row((), 'section')
        with patch.dict(sys.modules, {'installed_applicant_window': desktop}):
            tree = driver.snapshot(app, visit='reader', surface='goal-detail')
        self.assertEqual([item['identity'] for item in tree], [root, leaf])
        self.assertEqual(root.get_process_id.call_count, 3)
        self.assertEqual(leaf.get_process_id.call_count, 2)
        self.assertEqual(root.getChildAtIndex.call_count, 2)
        self.assertEqual(display.getChildAtIndex.call_count, 2)
        app.key.assert_not_called()

    def test_initial_note_reports_only_the_first_tree_failure_and_stops(self):
        for fault in ('desktop', 'roots', 'node', 'owner', 'nodes', 'depth', 'inventory', 'read'):
            with self.subTest(fault=fault):
                app, desktop, display, root, leaf, node = self.native_tree()
                if fault == 'desktop':
                    desktop.pyatspi.Registry.getDesktop.return_value = None
                elif fault == 'roots':
                    display.childCount = 0
                elif fault == 'node':
                    root.getChildAtIndex.side_effect = [None]
                elif fault == 'owner':
                    leaf.get_process_id.return_value = 8
                elif fault == 'nodes':
                    root.childCount = 1600
                elif fault == 'depth':
                    branch = leaf
                    for _ in range(48):
                        branch = node(branch)
                    root.getChildAtIndex.side_effect = [branch]
                elif fault == 'inventory':
                    leaf.clear_cache.side_effect = lambda: setattr(root, 'childCount', 0)
                else:
                    leaf.get_process_id.side_effect = RuntimeError('private native diagnostic')
                with patch.dict(sys.modules, {'installed_applicant_window': desktop}):
                    with self.assertRaisesRegex(CheckFailure, f'^company-draft-private-note-open-tree-{fault}$'):
                        driver.private_save(app, driver.company_heading(driver.ORIGINAL))
                app.key.assert_not_called()
                desktop.pyatspi.Registry.getDesktop.assert_called_once_with(0)

    def test_note_maps_unscoped_tree_failure_only_for_the_fixed_initial_steps(self):
        app, desktop, _, _, leaf, _ = self.native_tree()
        leaf.get_process_id.side_effect = RuntimeError('private native diagnostic')
        with patch.dict(sys.modules, {'installed_applicant_window': desktop}):
            for step in ('open', 'add', 'editing', 'text-input', 'readback', 'save'):
                with self.subTest(step=step):
                    with self.assertRaisesRegex(CheckFailure, f'^company-draft-private-note-{step}-tree-read$'):
                        driver.note_step(step, lambda: driver.snapshot(app))
            for action in (lambda: driver.snapshot(app), lambda: driver.note_step('discard', lambda: driver.snapshot(app))):
                with self.assertRaisesRegex(CheckFailure, '^company-draft-tree$'):
                    action()
        app.key.assert_not_called()

    def test_successful_initial_note_observes_save_receipt(self):
        app = Mock()
        field = {'raw_note': ''}
        with (patch.object(driver, 'press') as press,
              patch.object(driver, 'opened_note_evidence') as evidence,
              patch.object(driver, 'open_empty_note_editor', return_value=field, create=True) as open_editor,
              patch.object(driver, 'write_note_text') as write,
              patch.object(driver, 'checked_note_text') as readback,
              patch.object(driver, 'save_verified_note', return_value=(field, 14.0)) as save,
              patch.object(driver, 'await_note_save') as result):
            driver.private_save(app, driver.company_heading(driver.ORIGINAL))
        write.assert_called_once_with(app, driver.NOTE)
        readback.assert_called_once()
        save.assert_called_once()
        panel = (driver.company_heading(driver.ORIGINAL), 'Private note')
        press.assert_called_once_with(app, panel, 'Open private note')
        evidence.assert_called_once_with(app, panel, 'control', 'No private note saved.')
        open_editor.assert_called_once_with(app, panel)
        save.assert_called_once_with(app, panel, field, driver.NOTE)
        result.assert_called_once_with(app, panel, field, 14.0, driver.NOTE)

    def test_reader_goal_failure_is_bound_to_the_surface_being_observed(self):
        app, desktop, display, _, _, _ = self.native_tree()
        display.getChildAtIndex.side_effect = [None]
        with patch.dict(sys.modules, {'installed_applicant_window': desktop}):
            with self.assertRaisesRegex(CheckFailure, '^company-draft-tree-reader-today-node$'):
                driver.read_drafts(app, [document(1), document(2)], Mock())
        app.key.assert_not_called()

    def test_namesake_refusals_are_bound_to_the_four_existing_checks(self):
        original, peer = map(driver.company_heading, (driver.ORIGINAL, driver.PEER))
        history = (peer, 'Saved drafts')
        note = (peer, 'Private note')
        controls = [('none', ''), ('peer-channel', ''), ('peer-history', ''), ('peer-note', '')]
        controls.extend(('peer-content', text) for text in (driver.NOTE, *driver.INTRODUCTIONS))
        for fault, leaked in controls:
            with self.subTest(fault=fault, content=bool(leaked)):
                app, observe = Mock(), Mock()
                steps = []

                def evidence(_app, scope, stage, *words, **_kwargs):
                    if scope == peer:
                        steps.append('peer-channel')
                        self.assertEqual(words, ('Application channel unknown',))
                        if fault == 'peer-channel':
                            raise CheckFailure('company-draft-' + stage)
                    if scope == history:
                        steps.append('peer-history')
                        self.assertEqual(words, ('No drafts saved for this company and goal.',))
                        if fault == 'peer-history':
                            raise CheckFailure('company-draft-' + stage)
                        return [{'states': {'VISIBLE'}, 'name': '', 'text': leaked}]
                    return []

                def note_evidence(_app, panel, stage, *words):
                    if panel == note:
                        steps.append('peer-note')
                        self.assertEqual(words, ('No private note saved.',))
                        if fault == 'peer-note':
                            raise CheckFailure('company-draft-' + stage)

                with (patch.object(driver, 'open_goal', return_value=original),
                      patch.object(driver, 'open_company', return_value=peer) as open_peer,
                      patch.object(driver, 'evidence', side_effect=evidence),
                      patch.object(driver, 'inspect_history'), patch.object(driver, 'press') as press,
                      patch.object(driver, 'opened_note_evidence', side_effect=note_evidence)):
                    if fault == 'none':
                        driver.read_drafts(app, [document(1), document(2)], observe)
                    else:
                        with self.assertRaisesRegex(CheckFailure, f'^company-draft-{fault}$'):
                            driver.read_drafts(app, [document(1), document(2)], observe)
                open_peer.assert_called_once_with(app, driver.PEER)
                expected_marks = driver.READ_STEPS if fault == 'none' else driver.READ_STEPS[:-1]
                self.assertEqual([args[0] for args, _ in observe.call_args_list], list(expected_marks))
                self.assertEqual(steps, {
                    'peer-channel': ['peer-channel'], 'peer-history': ['peer-channel', 'peer-history'],
                    'peer-content': ['peer-channel', 'peer-history'],
                }.get(fault, ['peer-channel', 'peer-history', 'peer-note']))
                expected_actions = [
                    ((original, 'Private note'), 'Open private note'), ((original, 'Private note'), 'Close private note'),
                    (original, 'Go back to the list'), (peer, 'Saved drafts'), (history, 'Back to company'),
                    (note, 'Open private note'),
                ]
                limit = {'peer-channel': 3, 'peer-history': 4, 'peer-content': 4}.get(fault, 6)
                self.assertEqual([args[1:] for args, _ in press.call_args_list], expected_actions[:limit])

    def test_goal_action_requires_the_exact_named_scope_in_both_projections(self):
        for nesting in ((), (0, 0)):
            for fault in ('none', 'outside', 'wrong region', 'duplicate region', 'duplicate heading'):
                with self.subTest(nesting=nesting, fault=fault):
                    tree = [
                        row((0,), 'landmark', driver.GOAL),
                        row((0, *nesting, 1), 'heading', driver.GOAL),
                        row((1,), 'landmark', 'Another goal'),
                        row((1, 0), 'push button', 'Followed companies'),
                    ]
                    if fault != 'outside':
                        tree.append(row((0, 2), 'push button', 'Followed companies'))
                    if fault == 'wrong region':
                        tree[0]['name'] = 'A similar goal'
                    if fault == 'duplicate region':
                        tree.append(row((2,), 'landmark', driver.GOAL))
                    if fault == 'duplicate heading':
                        tree.append(row((1, 1), 'heading', driver.GOAL))
                    if fault == 'none':
                        self.assertEqual(driver.scoped_control(tree, driver.GOAL, 'Followed companies')['path'], (0, 2))
                    else:
                        with self.assertRaises(CheckFailure):
                            driver.scoped_control(tree, driver.GOAL, 'Followed companies')

    def test_shelf_position_can_change_only_after_the_original_verified_opener_retires(self):
        for fault in ('none', 'new shelf', 'wrong opener', 'unrelated deletion', 'opener remains', 'replaced parent'):
            with self.subTest(fault=fault):
                app = Mock()
                opener = dict(row((0, 0), 'landmark', driver.GOAL), identity='original opener')
                button = dict(row((0, 0, 0), 'push button', 'Followed companies'), identity='original button')
                shelf = dict(row((0, 1), 'landmark', driver.SHELF_HEADING), identity='same shelf')
                parent = dict(row((0,), 'section'), identity='shelf parent')
                pending = [parent, opener, button, dict(shelf, states=shelf['states'] | {'BUSY'}),
                           row((0, 1, 0), 'heading', driver.SHELF_HEADING)]
                if fault == 'wrong opener':
                    button['identity'] = 'another button'
                final = [dict(shelf, path=(0, 0)), row((0, 0, 0), 'heading', driver.SHELF_HEADING),
                         row((0, 0, 1), 'paragraph', driver.GOAL), row((0, 0, 2), 'paragraph', driver.SHELF_READY),
                         dict(parent, identity='replacement parent') if fault == 'replaced parent' else parent]
                if fault == 'new shelf':
                    final[0]['identity'] = 'replacement shelf'
                if fault == 'unrelated deletion':
                    pending.append(dict(row((0, 2), 'section'), identity='unrelated sibling'))
                if fault == 'opener remains':
                    final.append(dict(opener, path=(0, 2)))
                with (patch.object(driver, 'destination_tree', side_effect=[pending, final]),
                      patch.object(driver.time, 'sleep')):
                    if fault == 'none':
                        self.assertEqual(driver.await_destination(app, driver.SHELF_HEADING, visit='writer',
                            surface='followed-companies', opener=('original opener', 'original button')),
                            ('same shelf', (0, 0)))
                    else:
                        with self.assertRaises(CheckFailure):
                            driver.await_destination(app, driver.SHELF_HEADING, visit='writer',
                                surface='followed-companies', opener=('original opener', 'original button'))
                app.key.assert_not_called()

    def test_unscoped_exact_note_and_peer_reads_refuse_same_count_substitution(self):
        for owner in (7, 8):
            with self.subTest(replacement_owner=owner):
                app, desktop, _, root, leaf, node = self.native_tree()
                replacement = node(owner=owner)
                root.getChildAtIndex.side_effect = [leaf, replacement]
                with (patch.dict(sys.modules, {'installed_applicant_window': desktop}),
                      driver.exact_inventory(app),
                      self.assertRaisesRegex(CheckFailure, '^company-draft-tree$')):
                    driver.snapshot(app)
                self.assertIs(app._word_draft_exact_inventory, False)
                app.key.assert_not_called()

    def test_shelf_readiness_precedes_the_first_full_inventory_and_a_failure_is_terminal(self):
        for visit in ('writer', 'reader'):
            with self.subTest(visit=visit):
                app = Mock()
                region = row((0,), 'landmark', 'Followed companies')
                region['identity'] = 'original shelf'
                anchor = row((0, 0), 'heading', 'Followed companies')
                goal = row((0, 1), 'paragraph', driver.GOAL)
                busy = [dict(region, states=region['states'] | {'BUSY'}), anchor, goal]
                ready = [region, anchor, goal,
                         row((0, 2), 'paragraph', 'Choose a company to view its saved evidence.')]
                refusal = CheckFailure(f'company-draft-tree-{visit}-followed-companies-inventory')
                with (patch.object(driver, 'destination_tree', side_effect=[busy, ready]) as probe,
                      patch.object(driver, 'snapshot', side_effect=refusal) as full,
                      patch.object(driver.time, 'sleep'),
                      self.assertRaisesRegex(CheckFailure, '^' + str(refusal) + '$')):
                    driver.open_company(app, driver.ORIGINAL, visit=visit)
                self.assertEqual(probe.call_count, 2)
                self.assertTrue(all(call.kwargs['surface'] == 'followed-companies' for call in probe.call_args_list))
                self.assertEqual(probe.call_args_list[0].kwargs['deadline'], probe.call_args_list[1].kwargs['deadline'])
                full.assert_called_once_with(app, visit=visit, surface='followed-companies')
                app.key.assert_not_called()

    def test_one_today_press_waits_passively_before_full_goal_capture(self):
        for visit in ('writer', 'reader'):
            for fault in ('none', 'wrong region', 'ambiguous', 'lost window', 'changed inventory'):
                with self.subTest(visit=visit, fault=fault):
                    app = Mock()
                    today = [row((0, 0), 'heading', 'Today'),
                             row((0, 1), 'push button', f'Open goal, {driver.GOAL}, Most recent goal')]
                    goal = [row((0,), 'landmark', driver.GOAL),
                            row((0, 0, 0), 'heading', driver.GOAL),
                            row((0, 1), 'push button', 'Followed companies'),
                            row((1, 0), 'push button', 'Followed companies')]
                    pending = [row((0,), 'landmark', 'Opening goal'), row((0, 0), 'heading', 'Opening goal')]
                    pending[0]['states'].add('BUSY')
                    today[-1].update(identity='today-action')
                    today[-1]['states'].add('FOCUSED')
                    goal[2].update(identity='company-shelf-action')
                    goal[0]['identity'] = 'original goal'
                    goal[2]['identity'] = 'original companies action'
                    goal[2]['states'].add('FOCUSED')
                    captures = iter((today, today, goal, goal))
                    destination = [pending, goal]
                    if fault == 'wrong region':
                        destination[1] = [row((0,), 'landmark', 'Different goal'), goal[1]]
                    if fault == 'ambiguous':
                        destination[1] = [*goal, row((2,), 'landmark', driver.GOAL)]
                    probes = iter(destination)

                    def probe(*args, **kwargs):
                        self.assertEqual([call.args for call in app.key.call_args_list], [('Return',)])
                        sample = next(probes)
                        if fault == 'lost window' and sample is goal:
                            raise CheckFailure('company-draft-window')
                        return sample

                    def capture(app, *, visit, surface):
                        next_tree = next(captures)
                        if fault == 'changed inventory' and surface == 'goal-detail':
                            raise CheckFailure(f'company-draft-tree-{visit}-goal-detail-inventory')
                        return next_tree

                    with (patch.object(driver, 'destination_tree', side_effect=probe, create=True) as readiness,
                          patch.object(driver, 'snapshot', side_effect=capture),
                          patch.object(driver, 'keyboard'),
                          patch.object(driver, 'open_company', return_value='verified company') as company):
                        if fault == 'none':
                            self.assertEqual(driver.open_goal(app, visit=visit), 'verified company')
                            company.assert_called_once_with(app, driver.ORIGINAL, visit=visit,
                                                            opener=('original goal', 'original companies action'))
                        else:
                            with self.assertRaises(CheckFailure):
                                driver.open_goal(app, visit=visit)
                            company.assert_not_called()
                        self.assertEqual(readiness.call_count, 2)
                    presses = [('Return',)] * (2 if fault == 'none' else 1)
                    self.assertEqual([call.args for call in app.key.call_args_list], presses)

    def test_company_wait_keeps_both_same_name_choices_and_the_original_reason(self):
        for visit in ('writer', 'reader'):
            for fault in ('none', 'namesake readiness', 'missing reason'):
                with self.subTest(visit=visit, fault=fault):
                    app = Mock()
                    heading = driver.company_heading(driver.ORIGINAL)
                    peer = driver.company_heading(driver.PEER)
                    shelf = [row((0, 0), 'heading', 'Followed companies'),
                             row((0, 1), 'paragraph', driver.GOAL),
                             row((0, 2), 'push button', heading),
                             row((0, 3), 'push button', peer),
                             row((0, 4), 'paragraph', driver.SHELF_READY),
                             row((0,), 'landmark', driver.SHELF_HEADING)]
                    shelf[2]['states'].add('FOCUSED')
                    shelf[2]['identity'] = 'original'
                    pending = [row((0,), 'landmark', driver.COMPANY_REGION), row((0, 0), 'heading', heading)]
                    pending[0]['states'].add('BUSY')
                    ready = [row((0,), 'landmark', driver.COMPANY_REGION), row((0, 0), 'heading', heading),
                             row((0, 1), 'paragraph', driver.identity_label(driver.ORIGINAL)),
                             row((0, 2), 'paragraph', 'Original source confirmed.'),
                             row((0, 3), 'paragraph', driver.REASON)]
                    if fault == 'namesake readiness':
                        ready[1]['name'] = peer
                    probes = iter((pending, ready))

                    def probe(*args, **kwargs):
                        if kwargs['surface'] == 'followed-companies':
                            app.key.assert_not_called()
                            return shelf
                        self.assertEqual([call.args for call in app.key.call_args_list], [('Return',)])
                        return next(probes)

                    if fault == 'missing reason':
                        ready.pop()
                    captures = iter((shelf, shelf, shelf, ready))

                    def capture(app, *, visit, surface):
                        candidate = next(captures)
                        if fault == 'missing reason' and surface == 'company-detail':
                            self.assertFalse(driver.present(candidate, driver.REASON))
                        return candidate

                    with (patch.object(driver, 'destination_tree', side_effect=probe, create=True),
                          patch.object(driver, 'snapshot', side_effect=capture),
                          patch.object(driver, 'keyboard')):
                        if fault == 'none':
                            self.assertEqual(driver.open_company(app, driver.ORIGINAL, visit=visit), heading)
                        elif fault == 'namesake readiness':
                            with self.assertRaises(CheckFailure):
                                driver.open_company(app, driver.ORIGINAL, visit=visit)
                        else:
                            self.assertEqual(driver.open_company(app, driver.ORIGINAL, visit=visit), heading)
                            with patch.object(driver, 'snapshot', return_value=ready), patch.object(
                                driver.time, 'monotonic', side_effect=(0, 0, 16)
                            ):
                                with self.assertRaises(CheckFailure):
                                    driver.evidence(app, heading, 'company', driver.REASON,
                                                    visit=visit, surface='private-reason')
                    app.key.assert_called_once_with('Return')

    def test_note_controls_are_bound_to_the_exact_nested_company_region(self):
        company = driver.company_heading(driver.ORIGINAL)
        scope = (company, 'Private note')
        for fault in ('none', 'foreign', 'duplicate', 'disabled', 'readonly', 'wrong description', 'wrong target', 'detached target'):
            with self.subTest(fault=fault):
                tree = [
                    row((0,), 'landmark', driver.COMPANY_REGION), row((0, 0), 'heading', company),
                    row((0, 1), 'landmark', driver.NOTE_REGION),
                    row((0, 1, 0), 'heading', 'Private note'),
                    row((0, 1, 1), 'entry', 'Your private note'),
                    row((1, 0), 'push button', 'Save note'),
                ]
                tree += [row((0, 1, 2), 'paragraph', company), row((0, 1, 3), 'paragraph', driver.NOTE_PRIVACY)]
                for index, item in enumerate(tree):
                    item['identity'] = index
                field = tree[4]
                field.update(note_description_targets=[6, 7], raw_note='')
                field['states'].add('EDITABLE')
                field['description'] = company + ' Only you see this note. Saving it has no effect on searches.'
                if fault == 'foreign':
                    tree[2]['path'] = (1, 1)
                elif fault == 'duplicate':
                    tree.append(dict(tree[2], path=(0, 2)))
                elif fault == 'disabled':
                    field['states'].remove('ENABLED')
                elif fault == 'readonly':
                    field['states'].remove('EDITABLE')
                elif fault == 'wrong description':
                    field['description'] = driver.company_heading(driver.PEER)
                elif fault == 'wrong target':
                    field['note_description_targets'] = [7, 6]
                elif fault == 'detached target':
                    tree[7]['path'] = (1, 4)
                if fault == 'none':
                    self.assertIs(driver.scoped_control(tree, scope, 'Your private note', driver.ENTRIES), field)
                else:
                    with self.assertRaises(CheckFailure):
                        driver.scoped_control(tree, scope, 'Your private note', driver.ENTRIES)
                with self.assertRaises(CheckFailure):
                    driver.scoped_control(tree, scope, 'Save note')

    def test_save_waits_on_the_original_indexed_form_without_reading_the_old_object(self):
        for route, wrapped in (('described', True), ('labelled', True), ('structural', True)):
            for fault in ('prompt', 'idle delay', 'busy delay', 'replacement while busy', 'missing slot',
                          'changed owner', 'hidden note', 'hidden owner', 'defunct replacement', 'foreign replacement',
                          'lost foreground', 'lost focus', 'read error', 'stuck', 'changed before Return', 'rival form',
                          'visibility delay', 'invisible', 'changed successor', 'returned form', 'renewed busy', 'busy before'):
                with self.subTest(route=route, fault=fault):
                    self.check_original_save_slot(route, wrapped, fault)

    def test_pre_save_wrapper_uses_observed_name_and_reports_only_the_failed_binding(self):
        for fault in ('aggregate text', 'object marker', 'named wrapper', 'missing name', 'invalid name',
                      'wrapper role', 'wrapper hidden', 'form hidden', 'focusable wrapper', 'editable wrapper',
                      'focused wrapper', 'outside membership', 'changed proof', 'wrong depth',
                      'missing ancestry', 'crossed identity', 'missing context'):
            with self.subTest(fault=fault):
                self.check_original_save_slot('labelled', True, fault)

    def test_unsupported_save_slot_roles_refuse_with_bounded_same_row_name(self):
        for route in ('described', 'labelled', 'structural'):
            for role, bucket in (('panel', 'panel'), ('section', 'section'),
                                 ('filler', 'filler'), ('paragraph', 'other')):
                for observed, resolved, name_bucket in (
                    ('Note content', 'Note content', 'named'),
                    ('', 'Note content', 'unnamed'),
                    ('Note content', '', 'unnamed'),
                    ('Other', 'Note content', 'unnamed'),
                    ('Note content', 'Other', 'unnamed'),
                    (None, 'Note content', 'unnamed'),
                ):
                    with self.subTest(route=route, role=role, observed=observed, resolved=resolved):
                        if role == 'panel' and name_bucket == 'named':
                            continue
                        self.check_original_save_slot(route, True, 'unsupported slot',
                                                      (role, observed, resolved, bucket, name_bucket))

    def test_named_panel_and_both_group_roles_hold_the_exact_native_save_slot(self):
        for role in ('panel', 'group', 'grouping'):
            for fault in ('prompt', 'visibility delay', 'role before', 'role after',
                          'name before', 'name after', 'wrapper hidden', 'editable wrapper',
                          'duplicate group', 'changed owner'):
                with self.subTest(role=role, fault=fault):
                    self.check_original_save_slot('described', True, fault, content_role=role)

    def test_note_save_rejects_missing_anonymous_duplicate_foreign_or_replaced_content_groups(self):
        for fault, wrapped in (('no group', False), ('anonymous group', True), ('duplicate group', True),
                               ('wrong group membership', True), ('foreign group', True), ('swapped group before', True),
                               ('changed owner', True), ('read group state before', True), ('read group state after', True),
                               ('collapsed ancestor', True), ('hidden company', True)):
            with self.subTest(fault=fault):
                self.check_original_save_slot('described', wrapped, fault)

    def test_exact_note_inventory_refuses_a_broken_bridge_but_permits_no_text_interface(self):
        for fault in ('unsupported', 'query', 'content'):
            with self.subTest(fault=fault):
                app, api, _, note, panel, _ = self.native_tree()
                app._word_draft_note_result = None
                stock = stock_applicant_window(api.pyatspi)
                for state in (*stock.STATES, 'BUSY'):
                    setattr(api.pyatspi, 'STATE_' + state, state)
                for native, role, name in ((note, 'landmark', driver.NOTE_REGION), (panel, 'panel', '')):
                    native.name = name
                    native.getRoleName.return_value = role
                    native.getState.return_value.contains.side_effect = lambda state: state in ('VISIBLE', 'SHOWING')
                    native.queryText.side_effect = NotImplementedError
                    native.getRelationSet.return_value = []
                if fault == 'query':
                    panel.queryText.side_effect = RuntimeError('bridge')
                elif fault == 'content':
                    panel.queryText.side_effect = None
                    panel.queryText.return_value.characterCount = 1
                    panel.queryText.return_value.getText.side_effect = RuntimeError('bridge')
                with (patch.dict(sys.modules, {'installed_applicant_window': stock}), driver.exact_inventory(app)):
                    if fault == 'unsupported':
                        tree = driver.snapshot(app)
                        self.assertEqual(tree[-1]['observed_name'], '')
                    else:
                        with self.assertRaisesRegex(CheckFailure, '^company-draft-tree$') as refusal:
                            driver.snapshot(app)
                        self.assertEqual(refusal.exception.invariant, 'read')
                panel.queryText.assert_called_once_with()
                app.key.assert_not_called()

    def test_stock_note_capture_distinguishes_missing_name_without_rereading_it(self):
        app, desktop, _, _, _, node = self.native_tree()
        stock = stock_applicant_window(desktop.pyatspi)
        for state in stock.STATES:
            setattr(desktop.pyatspi, 'STATE_' + state, state)
        for raw, observed in (('', ''), (' 	 ', ''), ('Named wrapper', 'Named wrapper'), (None, None), (0, None)):
            with self.subTest(raw=raw):
                panel = node()
                panel.getRoleName.return_value = 'panel'
                panel.getState.return_value.contains.return_value = False
                panel.queryText.return_value.characterCount = 1
                panel.queryText.return_value.getText.return_value = '\ufffc'
                with patch.object(type(panel), 'name', new_callable=PropertyMock, create=True) as name:
                    name.return_value = raw
                    record = stock.describe(panel, strict=True, defer_relations_for=lambda _: False)
                    name.assert_called_once_with()
                self.assertEqual(record['text'], '\ufffc')
                self.assertEqual(record.get('observed_name'), observed)
                self.assertEqual('observed_name' in record, isinstance(raw, str))

    def test_save_uses_current_equal_handles_for_original_owners_descriptions_and_controls(self):
        for route in ('described', 'labelled', 'structural'):
            with self.subTest(route=route):
                self.check_original_save_slot(route, True, 'equal proxies', content_role='panel')

    def test_save_reports_the_first_fresh_ancestor_refusal_without_another_key(self):
        for phase in ('before', 'after'):
            for boundary in ('outer', 'inner'):
                for defect in ('missing', 'defunct', 'collapsed', 'visibility', 'read', 'replaced', 'skipped'):
                    if defect == 'visibility' and boundary == 'outer':
                        continue
                    with self.subTest(phase=phase, boundary=boundary, defect=defect):
                        self.check_original_save_slot(
                            'structural', True, 'ancestor observation', (phase, boundary, defect),
                            content_role='panel')

    def check_original_save_slot(self, route, wrapped, fault, slot_case=None, *, content_role='grouping'):
        app, desktop, display, _, _, node = self.native_tree()
        app.window = '0x29'
        keys, waits, after_save_slot_reads = [], [], []
        now = [100]
        desktop.input_command = lambda *_args, **_kwargs: '42' if keys and fault == 'lost foreground' else '41'
        desktop.normalize = lambda value: ' '.join(value.split())
        native_states = ('VISIBLE', 'SHOWING', 'ENABLED', 'SENSITIVE', 'FOCUSED', 'BUSY', 'DEFUNCT', 'COLLAPSED')
        for state in native_states:
            setattr(desktop.pyatspi, f'STATE_{state}', state)
        title = driver.company_heading(driver.ORIGINAL)
        panel = (title, driver.NOTE_REGION)
        inner_fault = fault == 'ancestor observation' and slot_case[1] == 'inner'
        company_path = (0, 0, 0) if fault in ('ancestor observation', 'equal proxies') else (0, 0)
        note_path = (*company_path, 1, 0) if inner_fault else (*company_path, 1)
        slot_path = (*note_path, 3)
        form_path = (*slot_path, 0) if wrapped else slot_path
        rows = []

        def native(path, role, name='', *, editable=False, owner=7):
            item = node(owner=owner)
            item.name = name
            item.getRoleName.return_value = role
            item.getState.return_value.contains.side_effect = lambda state: state in (
                {'VISIBLE', 'SHOWING', 'ENABLED', 'SENSITIVE'} | ({'FOCUSED'} if name == 'Save note' else set()))
            record = dict(row(path, role, name), identity=item)
            if name == 'Save note':
                record['states'].add('FOCUSED')
            if editable:
                record['states'].add('EDITABLE')
                record['raw_note'] = driver.NOTE
            rows.append(record)
            return item, record

        def children(parent, *items):
            parent.childCount = len(items)
            parent.getChildAtIndex.side_effect = items.__getitem__
            for index, child in enumerate(items):
                child.getParent.return_value = parent
                child.getIndexInParent.return_value = index

        root, _ = native((0,), 'application')
        frame = native((0, 0), 'frame')[0] if len(company_path) == 3 else None
        company, _ = native(company_path, 'landmark', driver.COMPANY_REGION)
        heading, _ = native((*company_path, 0), 'heading', title)
        intermediate = native(note_path[:-1], 'panel')[0] if inner_fault else None
        note, _ = native(note_path, 'landmark', driver.NOTE_REGION)
        note_heading, _ = native((*note_path, 0), 'heading', driver.NOTE_REGION)
        employer, _ = native((*note_path, 1), 'paragraph', title)
        privacy, _ = native((*note_path, 2), 'paragraph', driver.NOTE_PRIVACY)
        holder, holder_row = native(slot_path, content_role, 'Note content',
                                    owner=8 if fault == 'foreign group' else 7) if wrapped else (note, None)
        if holder_row is not None:
            holder_row['observed_name'] = 'Note content'
        form, form_row = native(form_path, 'form', title + ' ' + driver.NOTE_PRIVACY)
        label, _ = native((*form_path, 0), 'label', 'Your private note')
        field, current = native((*form_path, 1), 'entry', 'Your private note', editable=True)
        save, save_row = native((*form_path, 2), 'push button', 'Save note')
        cancel, _ = native((*form_path, 3), 'push button', 'Cancel')
        progress, _ = native((*company_path, 2), 'status')
        targets = ((employer, (*note_path, 1)), (privacy, (*note_path, 2)))
        if route == 'described':
            current['note_description_targets'] = tuple(identity for identity, _ in targets)
        else:
            chain = ((holder, slot_path), (form, form_path)) if route == 'structural' else ()
            current['note_form_proof'] = driver.NoteFormProof(route, (
                (form, form_path), (label, (*form_path, 0)), (field, (*form_path, 1)),
                (save, (*form_path, 2)), (cancel, (*form_path, 3)),
            ), chain, targets if route == 'structural' else ())
            if route == 'labelled':
                current['note_form_targets'] = tuple(identity for identity, _ in targets)

        children(form, label, field, save, cancel)
        children(note, note_heading, employer, privacy, holder if wrapped else form)
        if wrapped:
            children(holder, form)
        if intermediate is not None:
            children(intermediate, note, progress)
            children(company, heading, intermediate)
            rows[-1]['path'] = (*note_path[:-1], 1)
        else:
            children(company, heading, note, progress)
        if frame is None:
            children(root, company)
        else:
            children(root, frame)
            children(frame, company)
        children(display, root)
        replacement = node(owner=8 if fault == 'foreign replacement' else 7)
        replacement.name = ''
        replacement.getRoleName.return_value = 'panel'
        replacement.getState.return_value.contains.side_effect = lambda state: state in (
            ({'VISIBLE', 'SHOWING'} if fault != 'invisible' and (
                fault not in ('visibility delay', 'changed successor', 'returned form', 'renewed busy') or waits
            ) else set()) | ({'DEFUNCT'} if fault == 'defunct replacement' else set()))
        replacement.getParent.return_value = holder
        replacement.getIndexInParent.return_value = form_path[-1]
        if fault == 'rival form':
            rival, _ = native((*note_path, 4), 'form', 'Rival')
            children(note, note_heading, employer, privacy, holder if wrapped else form, rival)

        route_faults = {
            'rival form': 'form-inventory',
            'named wrapper': 'wrapper-name',
            'missing name': 'wrapper-name',
            'invalid name': 'wrapper-name',
            'wrapper role': 'wrapper-other-named',
            'wrapper hidden': 'visibility',
            'form hidden': 'visibility',
            'focusable wrapper': 'wrapper-state',
            'editable wrapper': 'wrapper-state',
            'focused wrapper': 'wrapper-state',
            'outside membership': 'membership',
            'changed proof': 'proof',
            'wrong depth': 'depth',
            'missing ancestry': 'ancestry',
            'crossed identity': 'identity',
            'missing context': 'context',
            'no group': 'group-inventory',
            'anonymous group': 'wrapper-name',
            'duplicate group': 'group-inventory',
            'wrong group membership': 'membership',
        }
        if fault == 'unsupported slot':
            role, observed, resolved, bucket, name_bucket = slot_case
            holder_row.update(role=role, name=resolved)
            if observed is None:
                del holder_row['observed_name']
            else:
                holder_row['observed_name'] = observed
            route_faults[fault] = 'wrapper-name' if role == 'panel' else f'wrapper-{bucket}-{name_bucket}'
        elif fault == 'anonymous group':
            holder.name = ''
            holder_row.update(name='', observed_name='')
        elif fault == 'duplicate group':
            extra_group, extra_row = native((*note_path, 4), 'grouping', 'Note content')
            extra_row['observed_name'] = 'Note content'
            children(note, note_heading, employer, privacy, holder, extra_group)
        elif fault == 'wrong group membership':
            form_row['path'] = (*note_path, 4)
        elif fault == 'aggregate text':
            holder_row['text'] = 'Your private note Save note Cancel'
        elif fault == 'object marker':
            holder_row['text'] = '\ufffc'
        elif fault == 'named wrapper':
            holder_row.update(name='Named container', observed_name='Named container')
        elif fault == 'missing name':
            del holder_row['observed_name']
        elif fault == 'invalid name':
            holder_row['observed_name'] = None
        elif fault == 'wrapper role':
            holder_row['role'] = 'paragraph'
        elif fault in ('wrapper hidden', 'form hidden'):
            (holder_row if fault == 'wrapper hidden' else form_row)['states'].discard('SHOWING')
        elif fault in ('focusable wrapper', 'editable wrapper', 'focused wrapper'):
            holder_row['states'].add(fault.split()[0].upper())
        elif fault == 'outside membership':
            save_row['path'] = (*note_path, 5)
        elif fault in ('changed proof', 'wrong depth'):
            proof = current['note_form_proof']
            if fault == 'wrong depth':
                for record in rows:
                    if driver.inside(record, form_path):
                        record['path'] = (*form_path, 0, *record['path'][len(form_path):])
            identity = replacement if fault == 'changed proof' else form
            current['note_form_proof'] = proof._replace(controls=((identity, form_row['path']), *proof.controls[1:]))
        elif fault == 'missing ancestry':
            rows.remove(holder_row)
        elif fault == 'crossed identity':
            holder_row['identity'] = company
        elif fault == 'missing context':
            rows = [record for record in rows if record['identity'] is not privacy]

        def note_state(state):
            visible = not (keys and (fault == 'hidden note' or fault == 'hidden owner' and not wrapped))
            busy = bool(keys) and not waits and fault in ('busy delay', 'replacement while busy')
            busy = busy or (not keys and fault == 'busy before') or (bool(waits) and fault == 'renewed busy')
            return state == 'BUSY' and busy or state in ('VISIBLE', 'SHOWING') and visible

        note.getState.return_value.contains.side_effect = note_state
        if wrapped:
            holder.getState.return_value.contains.side_effect = lambda state: (
                state in ('VISIBLE', 'SHOWING') and not (keys and fault == 'hidden owner'))
        save.getState.return_value.contains.side_effect = lambda state: (
            state in ('VISIBLE', 'SHOWING', 'ENABLED', 'SENSITIVE')
            or state == 'FOCUSED' and fault != 'lost focus')
        original_child = holder.getChildAtIndex.side_effect
        if fault in ('changed owner', 'swapped group before'):
            ancestor, branch_index = (note, 3) if wrapped else (company, 1)
            original_branch = ancestor.getChildAtIndex.side_effect
            ancestor.getChildAtIndex.side_effect = lambda index: (
                replacement if bool(keys) == (fault == 'changed owner') and index == branch_index
                else original_branch(index))
        if fault in ('role before', 'role after'):
            substituted = 'grouping' if content_role != 'grouping' else 'panel'
            holder.getRoleName.side_effect = lambda: (
                substituted if bool(keys) == (fault == 'role after') else content_role)
        elif fault == 'name before':
            holder.name = ''
        if fault in ('read group state before', 'read group state after'):
            current_state = holder.getState.return_value

            def read_group_state():
                if bool(keys) == (fault == 'read group state after'):
                    raise RuntimeError('private native access detail')
                return current_state

            holder.getState.side_effect = read_group_state
        if fault == 'collapsed ancestor':
            root.getState.return_value.contains.side_effect = lambda state: bool(keys) and state == 'COLLAPSED'
        if fault == 'hidden company':
            company.getState.return_value.contains.side_effect = lambda state: (
                not keys and state in ('VISIBLE', 'SHOWING'))

        def at_slot(index):
            if index != form_path[-1]:
                return original_child(index)
            if not keys:
                return replacement if fault == 'changed before Return' else form
            after_save_slot_reads.append(index)
            if fault == 'read error':
                raise RuntimeError('private native access detail')
            if fault == 'missing slot':
                return None
            if waits and fault == 'changed successor':
                return save
            if waits and fault == 'returned form':
                return form
            if fault == 'stuck' or fault in ('idle delay', 'busy delay') and not waits:
                return form
            return replacement

        holder.getChildAtIndex.side_effect = at_slot

        def press(key):
            keys.append(key)
            if fault == 'name after':
                holder.name = ''
            for accessor in (form.clear_cache, form.get_process_id, form.getRoleName,
                             form.getState, form.getChildAtIndex):
                accessor.side_effect = AssertionError('the displaced or still-held form must never be dereferenced')

        def tick(seconds):
            waits.append(seconds)
            now[0] += 1

        app.key.side_effect = press
        positive = fault in ('prompt', 'idle delay', 'busy delay', 'replacement while busy',
                             'aggregate text', 'object marker', 'visibility delay')
        slot_faults = {
            'busy before': 'state-before-return-note', 'hidden note': 'state-after-return-note',
            'hidden owner': 'state-after-return-group', 'defunct replacement': 'state-after-return-successor',
            'renewed busy': 'state-after-return-note', 'invisible': 'deadline',
            'changed successor': 'owner', 'returned form': 'owner',
            'role before': 'owner', 'role after': 'owner', 'name before': 'owner', 'name after': 'owner',
            'foreign group': 'owner', 'swapped group before': 'owner',
            'read group state before': 'state-before-return-group',
            'read group state after': 'state-after-return-group',
            'collapsed ancestor': 'state-after-return-outer-ancestor-collapsed', 'hidden company': 'state-after-return-company',
        }

        if fault == 'ancestor observation':
            phase, boundary, defect = slot_case
            target = intermediate if inner_fault else frame

            def at_boundary():
                return bool(keys) == (phase == 'after')

            if defect in ('replaced', 'skipped'):
                parent, index = (company, 1) if inner_fault else (root, 0)
                original = parent.getChildAtIndex.side_effect
                parent.getChildAtIndex.side_effect = lambda position: (
                    replacement if defect == 'replaced' else None
                ) if position == index and at_boundary() else original(position)
                slot_faults[fault] = 'owner' if defect == 'replaced' else 'missing'
            else:
                original_state = target.getState.return_value
                original_state.contains.side_effect = lambda state: (
                    state == defect.upper() if at_boundary() and defect in ('collapsed', 'defunct')
                    else state in ('VISIBLE', 'SHOWING') and not (at_boundary() and defect == 'visibility')
                )

                def read_state():
                    if at_boundary():
                        if defect == 'missing':
                            return None
                        if defect == 'read':
                            raise RuntimeError('private native access detail')
                    return original_state

                target.getState.side_effect = read_state
                slot_faults[fault] = f'state-{phase}-return-{boundary}-ancestor-{defect}'

        if fault == 'equal proxies':
            class Captured:
                def __init__(self, physical):
                    self.physical = physical

                def __eq__(self, other):
                    return self.physical is (other.physical if isinstance(other, Captured) else other)

                def __hash__(self):
                    return hash(self.physical)

                def __getattr__(self, name):
                    raise AssertionError(f'cached handle was dereferenced for {name}')

            # Start with the captured application. Each descendant must come from its live parent.
            aliases = {record['identity']: Captured(record['identity']) for record in rows}
            aliases[root] = root
            for record in rows:
                record['identity'] = aliases[record['identity']]
            for field_name in ('note_description_targets', 'note_form_targets'):
                if field_name in current:
                    current[field_name] = tuple(aliases[identity] for identity in current[field_name])
            if 'note_form_proof' in current:
                proof = current['note_form_proof']
                remap = lambda bindings: tuple((aliases[identity], path) for identity, path in bindings)
                current['note_form_proof'] = driver.NoteFormProof(route, remap(proof[1]),
                                                                 remap(proof[2]), remap(proof[3]))
            positive = True

        def activate():
            binding = driver.note_save_route(rows, panel, current, driver.NOTE)
            return driver.activate_note_save(app, binding, save_row, 115)

        with (patch.dict(sys.modules, {'installed_applicant_window': desktop}),
              patch.object(driver.time, 'monotonic', side_effect=lambda: now[0]),
              patch.object(driver.time, 'sleep', side_effect=tick)):
            if positive:
                self.assertEqual(driver.note_step('save', activate), (replacement, form_path))
            else:
                known = route_faults | slot_faults
                reason = (f'^company-draft-private-note-save-slot-{known[fault]}$' if fault in known
                          else r'^company-draft-private-note-save-[a-z-]+$')
                with self.assertRaisesRegex(CheckFailure, reason) as error:
                    driver.note_step('save', activate)
                self.assertIn(str(error.exception), driver.NOTE_REFUSALS)
        before_input = fault in route_faults or fault in (
            'lost focus', 'changed before Return', 'busy before', 'foreign group', 'swapped group before',
            'read group state before', 'role before', 'name before')
        before_input |= fault == 'ancestor observation' and slot_case[0] == 'before'
        self.assertEqual(keys, [] if before_input else ['Return'])
        desktop.pyatspi.Registry.getDesktop.assert_not_called()
        display.getChildAtIndex.assert_not_called()
        if fault in ('ancestor observation', 'equal proxies'):
            inspections = 1 + len(keys)
            self.assertEqual(root.getChildAtIndex.call_count, inspections)
            stopped_at_frame = fault == 'ancestor observation' and boundary == 'outer'
            self.assertEqual(frame.getChildAtIndex.call_count, inspections - int(stopped_at_frame))
        if fault == 'ancestor observation':
            self.assertEqual(waits, [])
            self.assertEqual(target.getState.call_count,
                             int(phase == 'after') + int(defect not in ('replaced', 'skipped')))
        if positive:
            self.assertEqual(bool(waits), fault in ('idle delay', 'busy delay', 'replacement while busy', 'visibility delay'))
        if fault == 'read error':
            self.assertEqual(len(after_save_slot_reads), 1)
        if fault in ('stuck', 'invisible'):
            self.assertEqual(now[0], 115)

    def test_save_note_refuses_a_replaced_or_changed_field_before_return(self):
        for fault in ('replaced', 'changed', 'whitespace', 'unreadable'):
            with self.subTest(fault=fault):
                app = Mock()
                original = {'identity': 'field', 'text': driver.NOTE, 'raw_note': driver.NOTE}
                current = dict(original)
                if fault == 'replaced':
                    current['identity'] = 'another field'
                elif fault == 'changed':
                    current.update(text='changed', raw_note='changed')
                else:
                    current['raw_note'] = driver.NOTE + ' ' if fault == 'whitespace' else None
                with (patch.object(driver, 'focus', return_value=({}, [])),
                      patch.object(driver, 'scoped_control', return_value=current)):
                    with self.assertRaises(CheckFailure):
                        driver.save_verified_note(app, (driver.company_heading(driver.ORIGINAL), 'Private note'),
                                                  original, driver.NOTE)
                app.key.assert_not_called()

    def test_private_note_save_requires_one_positive_bound_observation_and_one_complete_read(self):
        company = driver.company_heading(driver.ORIGINAL)
        saved_text = 'Private note saved.'
        saving_text = 'Saving private note…'
        for fault in ('immediate', 'panel immediate', 'group immediate', 'passive role', 'final role',
                      'passive direct name', 'final direct name', 'reverted editor', 'changed editor', 'substituted editor', 'replacement company',
                      'moved note', 'same-name peer', 'competing status', 'lost reply', 'misleading note text',
                      'unsettled', 'wrong passive text', 'missing passive Edit', 'disabled passive Edit',
                      'changed passive slot', 'same-name replacement group', 'peer Edit outside group',
                      'passive inventory failure', 'full read failure', 'replaced final slot', 'replaced final group',
                      'replaced final status',
                      'replaced final text element', 'replaced final Edit', 'different final text', 'missing Edit'):
            with self.subTest(fault=fault):
                app = Mock()
                app._word_draft_exact_inventory = False

                def tree(state):
                    group_role = {'panel immediate': 'panel', 'group immediate': 'group'}.get(fault, 'grouping')
                    records = [
                        row((0,), 'landmark', driver.COMPANY_REGION),
                        row((0, 0), 'heading', company),
                        row((0, 1), 'landmark', driver.NOTE_REGION),
                        row((0, 1, 0), 'heading', driver.NOTE_REGION),
                        row((0, 1, 1), 'paragraph', company),
                        row((0, 1, 2), 'paragraph', driver.NOTE_PRIVACY),
                        dict(row((0, 1, 3), group_role, 'Note content'), observed_name='Note content'),
                    ]
                    if state == 'editing':
                        field = row((0, 1, 3, 0, 0), 'entry', 'Your private note')
                        field.update(raw_note=driver.NOTE, description=company + ' ' + driver.NOTE_PRIVACY,
                                     note_description_targets=((0, 1, 1), (0, 1, 2)))
                        field['states'].add('EDITABLE')
                        save = row((0, 1, 3, 0, 1), 'push button', 'Save note')
                        save['states'].add('FOCUSED')
                        records.extend((row((0, 1, 3, 0), 'form'), row((0, 1, 3, 0, 2), 'push button', 'Cancel'), field, save))
                    elif state == 'busy':
                        records[2]['states'].add('BUSY')
                    elif state == 'confirmed':
                        saved_note = row((0, 1, 3, 0), 'paragraph', text=driver.NOTE)
                        saved_note['raw_note'] = driver.NOTE
                        records.extend((saved_note, row((0, 1, 3, 1), 'push button', 'Edit note')))
                    status = row((0, 1, 4), 'status', text=saved_text if state == 'confirmed' else '')
                    records.append(status)
                    records.append(row((0, 2), 'status', text=saving_text if state == 'busy' else ''))
                    for item in records:
                        item['identity'] = item['path'] if item['path'] != (0, 1, 3, 0) else (state, (0, 1, 3, 0))
                    return records

                before, pending, settled, final = (tree(state) for state in ('editing', 'editing', 'confirmed', 'confirmed'))
                saved_slot = (('confirmed', (0, 1, 3, 0)), (0, 1, 3, 0))
                pending[-3]['states'].discard('FOCUSED')
                if fault == 'changed editor':
                    pending[-4]['raw_note'] += ' changed'
                elif fault == 'substituted editor':
                    pending[-4]['identity'] = 'substitute'
                elif fault == 'replacement company':
                    settled[0]['identity'] = 'substitute'
                elif fault == 'moved note':
                    for item in settled[2:]:
                        item['path'] = (0, 2, *item['path'][2:])
                elif fault == 'same-name peer':
                    settled[1]['name'] = driver.company_heading(driver.PEER)
                elif fault == 'competing status':
                    settled.append(dict(settled[-2], text=saving_text, identity='competitor', path=(0, 1, 5)))
                elif fault == 'lost reply':
                    settled[-2]['text'] = 'The change is not confirmed. Check the current note.'
                elif fault == 'misleading note text':
                    settled[-2]['text'] = ''
                    settled[-4]['text'] = saved_text
                elif fault == 'wrong passive text':
                    settled[-4]['raw_note'] += ' '
                elif fault == 'missing passive Edit':
                    settled.pop(-3)
                elif fault == 'disabled passive Edit':
                    settled[-3]['states'].discard('ENABLED')
                elif fault == 'changed passive slot':
                    settled[-4]['identity'] = 'substitute successor'
                elif fault == 'passive role':
                    settled[-5]['role'] = 'group'
                elif fault == 'final role':
                    final[-5]['role'] = 'group'
                elif fault == 'passive direct name':
                    settled[-5]['observed_name'] = ''
                elif fault == 'final direct name':
                    final[-5]['observed_name'] = ''
                elif fault == 'same-name replacement group':
                    settled[-5]['identity'] = 'substitute group'
                elif fault == 'peer Edit outside group':
                    settled[-3]['path'] = (0, 1, 5)
                elif fault == 'replaced final slot':
                    final[-4]['identity'] = 'substitute successor'
                elif fault == 'replaced final group':
                    final[-5]['identity'] = 'substitute group'
                elif fault == 'replaced final text element':
                    final[-4]['identity'] = 'substitute'
                elif fault == 'replaced final Edit':
                    final[-3]['identity'] = 'substitute'
                elif fault == 'replaced final status':
                    final[-2]['identity'] = 'substitute'
                elif fault == 'different final text':
                    final[-4].update(text=driver.NOTE + ' changed', raw_note=driver.NOTE + ' changed')
                elif fault == 'missing Edit':
                    final.pop(-3)

                probes = [pending] if fault in ('reverted editor', 'changed editor', 'substituted editor', 'unsettled') else [settled]
                inspected = iter(probes)
                current_time = 100

                def passive(_, *, visit, surface, deadline, note_route):
                    nonlocal current_time
                    app.key.assert_called_once_with('Return')
                    self.assertEqual(deadline, 115)
                    self.assertEqual(note_route.progress, (0, 2))
                    observed = next(inspected)
                    if fault == 'passive inventory failure':
                        raise driver._UnscopedTreeFailure('inventory')
                    if fault == 'unsettled':
                        current_time = 115
                    return observed

                def complete(_):
                    app.key.assert_called_once_with('Return')
                    self.assertIs(app._word_draft_exact_inventory, True)
                    if fault == 'full read failure':
                        raise driver._UnscopedTreeFailure('read')
                    return final

                def activate(window, *_):
                    window.key('Return')
                    return saved_slot

                full_faults = {
                    'full read failure': 'tree-read',
                    'replaced final slot': 'tree-inventory',
                    'replaced final group': 'tree-inventory',
                    'final role': 'tree-inventory',
                    'final direct name': 'tree-inventory',
                    'replaced final status': 'tree-inventory',
                    'replaced final text element': 'tree-inventory',
                    'replaced final Edit': 'tree-inventory',
                    'different final text': 'tree-inventory',
                    'missing Edit': 'tree-inventory',
                }
                with (patch.object(driver, 'press'), patch.object(driver, 'opened_note_evidence') as opened,
                      patch.object(driver, 'open_empty_note_editor',
                                   return_value={**before[-4], 'raw_note': ''}) as open_editor,
                      patch.object(driver, 'focus', return_value=(before[-3], before)) as focus_save,
                      patch.object(driver, 'activate_note_save', side_effect=activate),
                      patch.object(driver, 'write_note_text'), patch.object(driver, 'checked_note_text'),
                      patch.object(driver, 'destination_tree', side_effect=passive) as observe,
                      patch.object(driver, 'snapshot', side_effect=complete) as inventory,
                      patch.object(driver.time, 'monotonic', side_effect=lambda: current_time),
                      patch.object(driver.time, 'sleep')):
                    if fault in ('immediate', 'panel immediate', 'group immediate'):
                        driver.private_save(app, company)
                    else:
                        reason = ('passive-tree-inventory' if fault == 'passive inventory failure'
                                  else full_faults.get(fault, 'unconfirmed'))
                        with self.assertRaisesRegex(CheckFailure, f'^company-draft-private-note-save-result-{reason}$'):
                            driver.private_save(app, company)
                app.key.assert_called_once_with('Return')
                opened.assert_called_once()
                panel = (company, driver.NOTE_REGION)
                open_editor.assert_called_once_with(app, panel)
                focus_save.assert_called_once_with(app, panel, 'Save note')
                self.assertEqual(observe.call_count, len(probes))
                if fault in ('immediate', 'panel immediate', 'group immediate') or fault in full_faults:
                    inventory.assert_called_once_with(app)
                else:
                    inventory.assert_not_called()
                self.assertIs(app._word_draft_exact_inventory, False)

    def test_save_reads_only_required_counts_before_one_full_inventory(self):
        for condition in ('busy count', 'leaf counts', 'settled count', 'first full count'):
            with self.subTest(condition=condition):
                app, desktop, display, _, _, new_node = self.native_tree()

                def accessible(role, name='', *children):
                    item = new_node(*children)
                    item.getRoleName.return_value = role
                    item.name = name
                    item.getState.return_value.contains.side_effect = lambda state: state in ('visible', 'enabled', 'sensitive')
                    return item

                company_name = driver.company_heading(driver.ORIGINAL)
                raw_text = 'First line  \n  second line'
                reading = accessible('static')
                reading.queryText.return_value.characterCount = len(raw_text)
                reading.queryText.return_value.getText.return_value = raw_text
                edit = accessible('push button', 'Edit note')
                confirmation_text = accessible('static', driver.NOTE_SAVED)
                confirmation = accessible('status', '', confirmation_text)
                note_title = accessible('heading', driver.NOTE_REGION)
                note = accessible('landmark', driver.NOTE_REGION, note_title,
                                  accessible('paragraph', company_name), accessible('paragraph', driver.NOTE_PRIVACY),
                                  reading, edit, confirmation)
                progress = accessible('status')
                introduction = accessible('section', '', accessible('paragraph', 'Changing text'))
                introduction.getChildAtIndex.side_effect = RuntimeError('unrelated introduction changed')
                company = accessible('landmark', driver.COMPANY_REGION, accessible('heading', company_name),
                                     introduction, note, progress)
                root = accessible('application', '', company)
                display.getChildAtIndex.side_effect = lambda _: root
                desktop.pyatspi.STATE_VISIBLE = 'visible'
                desktop.pyatspi.STATE_BUSY = 'busy'
                desktop.pyatspi.STATE_EDITABLE = 'editable'
                desktop.pyatspi.STATE_ENABLED = 'enabled'
                desktop.pyatspi.STATE_SENSITIVE = 'sensitive'
                desktop.normalize = lambda value: ' '.join(value.split())
                desktop.get_text = lambda item, **kwargs: desktop.normalize(raw_text if item is reading else item.name)
                desktop._writing_value = lambda item: item.queryText().getText(0, -1)
                field = accessible('entry', 'Your private note')
                pinned = {(0,): root, (0, 0): company, (0, 0, 0): company.getChildAtIndex(0),
                          (0, 0, 2): note, (0, 0, 2, 0): note_title, (0, 0, 3): progress}
                binding = driver.NoteSaveRoute((company, (0, 0)), (note, (0, 0, 2)), (field, (0, 0, 2, 3)),
                                               pinned, (0, 0, 3), ((0, 0, 2, 1), (0, 0, 2, 2)), raw_text)
                def describe(item, *, strict=False, defer_relations_for=None):
                    self.assertTrue(strict)
                    return row((), item.getRoleName(), item.name, desktop.get_text(item))

                desktop.describe.side_effect = describe
                settled_children = note.childCount
                note_child = note.getChildAtIndex.side_effect
                if condition == 'busy count':
                    note.childCount = -1
                    note.getState.return_value.contains.side_effect = lambda state: state in ('visible', 'busy')

                    def busy_child(index):
                        self.assertEqual(index, 0)
                        return note_title

                    note.getChildAtIndex.side_effect = busy_child
                elif condition == 'leaf counts':
                    for leaf in (reading, edit, confirmation_text):
                        leaf.childCount = -1
                elif condition == 'settled count':
                    note.childCount = -1

                def settle(_):
                    note.childCount = settled_children
                    note.getChildAtIndex.side_effect = note_child
                    note.getState.return_value.contains.side_effect = lambda state: state == 'visible'

                snapshot = driver.snapshot

                def complete(app):
                    introduction.getChildAtIndex.assert_not_called()
                    for leaf in (reading, edit, confirmation_text):
                        leaf.childCount = 0
                    if condition == 'first full count':
                        reading.childCount = -1
                    # The full inventory must read even the unrelated introduction.
                    introduction.getChildAtIndex.side_effect = (accessible('paragraph', 'Stable text'),) * 2
                    return snapshot(app)

                reason = {'settled count': 'passive-tree-child-count', 'first full count': 'tree-inventory'}.get(condition)
                with (patch.dict(sys.modules, {'installed_applicant_window': desktop}),
                      patch.object(driver, 'snapshot', side_effect=complete) as full,
                      patch.object(driver.time, 'monotonic', return_value=100),
                      patch.object(driver.time, 'sleep', side_effect=settle) as sleep):
                    app.key('Return')

                    def observe():
                        driver.note_step('save-result', lambda: driver.await_note_save(
                            app, (company_name, driver.NOTE_REGION), binding, 115, raw_text))

                    if reason:
                        with self.assertRaisesRegex(CheckFailure, f'^company-draft-private-note-save-result-{reason}$'):
                            observe()
                    else:
                        observe()
                if condition == 'settled count':
                    full.assert_not_called()
                    introduction.getChildAtIndex.assert_not_called()
                else:
                    full.assert_called_once_with(app)
                self.assertEqual(sleep.call_count, int(condition == 'busy count'))
                app.key.assert_called_once_with('Return')

    def test_save_probe_distinguishes_the_first_passive_inventory_refusal_without_input(self):
        for fault in ('pinned-object', 'child-count', 'busy-heading', 'substituted busy heading', 'pinned-slot'):
            with self.subTest(fault=fault):
                app, desktop, display, _, _, new_node = self.native_tree()

                def accessible(role, name='', *children):
                    item = new_node(*children)
                    item.getRoleName.return_value = role
                    item.name = name
                    item.getState.return_value.contains.side_effect = lambda state: state == 'visible'
                    return item

                company_name = driver.company_heading(driver.ORIGINAL)
                title = accessible('heading', company_name)
                note_title = accessible('heading', driver.NOTE_REGION)
                note = accessible('landmark', driver.NOTE_REGION, note_title)
                progress = accessible('status')
                company = accessible('landmark', driver.COMPANY_REGION, title, note, progress)
                root = accessible('application', '', company)
                display.getChildAtIndex.side_effect = [root]
                desktop.pyatspi.STATE_VISIBLE = 'visible'
                desktop.pyatspi.STATE_BUSY = 'busy'
                desktop.normalize = lambda value: ' '.join(value.split())
                desktop.get_text = lambda item, **kwargs: item.name
                pinned = {(0,): root, (0, 0): company, (0, 0, 0): title, (0, 0, 1): note,
                          (0, 0, 1, 0): note_title, (0, 0, 2): progress}
                if fault == 'pinned-object':
                    company.getChildAtIndex.side_effect = [title, note, accessible('status')]
                elif fault == 'child-count':
                    note.childCount = -1
                elif fault == 'busy-heading':
                    note.getState.return_value.contains.side_effect = lambda state: state in ('visible', 'busy')
                    note_title.getRoleName.return_value = 'paragraph'
                elif fault == 'substituted busy heading':
                    note.getState.return_value.contains.side_effect = lambda state: state in ('visible', 'busy')
                    note.getChildAtIndex.side_effect = [accessible('heading', driver.NOTE_REGION)]
                elif fault == 'pinned-slot':
                    company.childCount = 2
                route = driver.NoteSaveRoute((company, (0, 0)), (note, (0, 0, 1)), ('editor', (0, 0, 1, 1)),
                                             pinned, (0, 0, 2), (), driver.NOTE)
                invariant = 'pinned-object' if fault == 'substituted busy heading' else fault
                reason = 'company-draft-private-note-save-result-passive-tree-' + invariant
                with (patch.dict(sys.modules, {'installed_applicant_window': desktop}),
                      patch.object(driver, 'snapshot') as full,
                      patch.object(driver.time, 'monotonic', return_value=100),
                      patch.object(driver.time, 'sleep') as sleep,
                      self.assertRaisesRegex(CheckFailure, '^' + reason + '$')):
                    driver.note_step('save-result', lambda: driver.await_note_save(
                        app, (company_name, driver.NOTE_REGION), route, 115, driver.NOTE))
                full.assert_not_called()
                sleep.assert_not_called()
                app.key.assert_not_called()

    def test_passive_note_native_exceptions_report_only_the_first_fixed_phase(self):
        class BridgeError(Exception):
            pass

        phases = (
            'desktop-root', 'retained-route', 'adjacent-status', 'retained-busy-heading',
            'local-status', 'local-note-body',
        )
        operations = (
            ('cache', BridgeError, 'bridge'), ('owner', NotImplementedError, 'capability'),
            ('identity', RuntimeError, 'local'), ('role', AttributeError, 'local'),
            ('state', ValueError, 'local'), ('name', RuntimeError, 'local'),
            ('heading-text', NotImplementedError, 'capability'), ('count', OSError, 'other'),
            ('child', BridgeError, 'bridge'),
        )
        for phase, operation, error, family in (
            *((phase, None, RuntimeError, None) for phase in phases),
            *(('retained-route', operation, error, family) for operation, error, family in operations),
        ):
            with self.subTest(phase=phase, operation=operation):
                app, desktop, display, _, _, new_node = self.native_tree()

                def accessible(role, name='', *children):
                    item = new_node(*children)
                    item.getRoleName.return_value = role
                    item.name = name
                    item.getState.return_value.contains.side_effect = lambda state: state == 'visible'
                    return item

                company_name = driver.company_heading(driver.ORIGINAL)
                title = accessible('heading', company_name)
                note_title = accessible('heading', driver.NOTE_REGION)
                status = accessible('status', driver.NOTE_SAVED)
                note = accessible('landmark', driver.NOTE_REGION, note_title, status)
                progress = accessible('status')
                company = accessible('landmark', driver.COMPANY_REGION, title, note, progress)
                root = accessible('application', '', company)
                display.getChildAtIndex.side_effect = [root]
                desktop.pyatspi.STATE_VISIBLE = 'visible'
                desktop.pyatspi.STATE_BUSY = 'busy'
                desktop.normalize = lambda value: ' '.join(value.split())
                desktop.get_text = Mock(side_effect=lambda item, **kwargs: item.name)
                pinned = {(0,): root, (0, 0): company, (0, 0, 0): title, (0, 0, 1): note,
                          (0, 0, 1, 0): note_title}
                desktop.GLib = SimpleNamespace(Error=BridgeError)
                desktop.ACCESS_ERRORS = (BridgeError, RuntimeError, AttributeError, NotImplementedError,
                                         ValueError, OSError)
                diagnostic = error('private exception payload')
                clock = Mock(return_value=100)
                if operation == 'cache':
                    root.clear_cache.side_effect = diagnostic
                elif operation == 'owner':
                    company.get_process_id.side_effect = diagnostic
                elif operation == 'identity':
                    root.__eq__ = Mock(side_effect=diagnostic)
                elif operation == 'role':
                    root.getRoleName.side_effect = diagnostic
                elif operation == 'state':
                    root.getState.return_value.contains.side_effect = diagnostic
                elif operation == 'name':
                    desktop.normalize = Mock(side_effect=diagnostic)
                elif operation == 'heading-text':
                    desktop.get_text.side_effect = diagnostic
                elif operation == 'count':
                    type(root).childCount = PropertyMock(side_effect=diagnostic)
                elif operation == 'child':
                    root.getChildAtIndex.side_effect = diagnostic
                elif phase == 'desktop-root':
                    desktop.pyatspi.Registry.getDesktop.side_effect = diagnostic
                elif phase == 'retained-route':
                    clock.side_effect = (100, diagnostic)
                elif phase == 'adjacent-status':
                    progress.getRoleName.side_effect = diagnostic
                elif phase == 'retained-busy-heading':
                    note.getState.return_value.contains.side_effect = lambda state: state in ('visible', 'busy')
                    note.getChildAtIndex.side_effect = diagnostic
                elif phase == 'local-status':
                    def get_text(item, **kwargs):
                        if item is status:
                            raise diagnostic
                        return item.name
                    desktop.get_text.side_effect = get_text
                elif phase == 'local-note-body':
                    note.getChildAtIndex.side_effect = diagnostic
                route = driver.NoteSaveRoute((company, (0, 0)), (note, (0, 0, 1)), ('editor', (0, 0, 1, 1)),
                                             pinned, (0, 0, 2), (), driver.NOTE)
                expected = 'company-draft-private-note-save-result-passive-tree-read-' + phase
                if operation is not None:
                    expected += f'-{operation}-{family}'
                with (patch.dict(sys.modules, {'installed_applicant_window': desktop}),
                      patch.object(driver, 'destination_tree', wraps=driver.destination_tree) as passive,
                      patch.object(driver, 'snapshot') as full,
                      patch.object(driver.time, 'monotonic', clock),
                      patch.object(driver.time, 'sleep') as sleep,
                      self.assertRaisesRegex(CheckFailure, '^' + expected + '$')):
                    driver.note_step('save-result', lambda: driver.await_note_save(
                        app, (company_name, driver.NOTE_REGION), route, 115, driver.NOTE))
                if operation == 'cache':
                    root.clear_cache.assert_called_once_with()
                    root.getRoleName.assert_not_called()
                    root.getChildAtIndex.assert_not_called()
                passive.assert_called_once()
                full.assert_not_called()
                sleep.assert_not_called()
                app.key.assert_not_called()

    def test_add_note_requires_the_original_owned_edit_inventory_before_typing(self):
        company = driver.company_heading(driver.ORIGINAL)
        panel = (company, driver.NOTE_REGION)

        def inventory(state):
            tree = [
                row((0,), "landmark", driver.COMPANY_REGION),
                row((0, 0), "heading", company),
                row((0, 1), "landmark", driver.NOTE_REGION),
                row((0, 1, 0), "heading", driver.NOTE_REGION),
                row((0, 1, 1), "paragraph", company),
                row((0, 1, 2), "paragraph", driver.NOTE_PRIVACY),
            ]
            if state == "reading":
                tree += [row((0, 1, 3), "paragraph", "No private note saved."),
                         row((0, 1, 4), "push button", "Add note"),
                         row((0, 1, 5), "push button", "Close private note")]
                tree[-2]["states"].update({"FOCUSED", "FOCUSABLE"})
            elif state == "busy":
                tree[2]["states"].add("BUSY")
            else:
                field = row((0, 1, 3, 0), "entry", "Your private note")
                field.update(raw_note="", description=company + " " + driver.NOTE_PRIVACY,
                             note_description_targets=((0, 1, 1), (0, 1, 2)))
                field["states"].update({"EDITABLE", "FOCUSED", "FOCUSABLE"})
                tree += [field, row((0, 1, 3, 1), "push button", "Save note"),
                         row((0, 1, 3, 2), "push button", "Cancel")]
            tree.append(row((0, 1, 6), "status"))
            for entry in tree:
                entry.update(identity=entry["path"], rect=(20, 40, 100, 30))
            return tree

        self.assertIn("company-draft-private-note-add-focus-identity", driver.NOTE_REFUSALS)
        self.assertNotIn("company-draft-private-note-editing-focus-identity", driver.NOTE_REFUSALS)

        for stage, fault, expected in (
            ("add", "stable", None), ("add", "moved", None),
            ("add", "replaced", "focus-identity"), ("add", "window", "focus-keyboard-window"),
            ("add", "expired", "focus-deadline"), ("add", "hidden", "focus-target"),
            ("add", "ancestor", "focus-ancestor"), ("add", "mixed", "focus-rival"),
            ("add", "unrelated", "focus-rival"), ("add", "traversal-rivals", "focus-rival"),
            ("pending", "missing", None),
            ("pending", "rival", "focus-rival"), ("first", "missing", "focus-target"),
            ("first", "ancestor", "focus-ancestor"), ("last", "unrelated", "focus-rival"),
            ("last", "window", "focus-keyboard-window"),
        ):
            with self.subTest(stage=stage, fault=fault):
                app = Mock(window="0x29", _word_draft_exact_inventory=False)
                initial, add = inventory("reading"), inventory("reading")
                pending, first, last = inventory("reading"), inventory("editing"), inventory("editing")
                target, sample = {"add": (add[7], add), "pending": (pending[7], pending),
                                  "first": (first[6], first), "last": (last[6], last)}[stage]
                later = []
                if fault == "moved":
                    later = [inventory("reading")]
                    target["states"].remove("FOCUSED")
                elif fault == "replaced":
                    target["identity"] = "replacement"
                elif fault == "hidden":
                    target["states"].remove("SHOWING")
                elif fault == "missing":
                    target["states"].remove("FOCUSED")
                    if stage == "pending":
                        pending[2]["states"].add("BUSY")
                if fault in ("ancestor", "mixed"):
                    sample.append(row((0, 1, 3) if stage == "first" else (), "document"))
                    sample[-1].update(identity="structural-ancestor")
                    sample[-1]["states"].add("FOCUSED")
                if fault in ("unrelated", "mixed", "rival"):
                    sample.append(row((2,), "frame" if fault == "unrelated" else "push button"))
                    sample[-1].update(identity="outside-company")
                    sample[-1]["states"].add("FOCUSED")
                    if stage == "pending":
                        pending[2]["states"].add("BUSY")
                if fault == "traversal-rivals":
                    target["states"].remove("FOCUSED")
                    sample[-2]["states"].add("FOCUSED")
                    outside = row((2,), "entry", "Outside company")
                    outside.update(identity="outside-company")
                    outside["states"].add("FOCUSED")
                    sample.append(outside)
                samples = [initial, add, *later]
                if stage == "pending":
                    samples.append(pending)
                samples.extend((first, last))
                windows = 0

                def input_command(*args, **kwargs):
                    nonlocal windows
                    self.assertEqual(args, ("xdotool", "getwindowfocus"))
                    windows += 1
                    return "42" if fault == "window" and windows == (1 if stage == "add" else 4) else "41"

                desktop = SimpleNamespace(input_command=input_command)
                clock = [100, 100, 100, 100, 124] if fault == "expired" else None
                with (patch.dict(sys.modules, {"installed_applicant_window": desktop}),
                      patch.object(driver, "snapshot", side_effect=samples),
                      patch.object(driver.time, "monotonic", side_effect=clock,
                                   return_value=100),
                      patch.object(driver.time, "sleep")):
                    if expected is None:
                        self.assertIs(driver.open_empty_note_editor(app, panel), last[6])
                    else:
                        step = "add" if stage == "add" else "editing"
                        with self.assertRaisesRegex(CheckFailure, f"^company-draft-private-note-{step}-{expected}$"):
                            driver.open_empty_note_editor(app, panel)
                keys = [("Tab",)] if fault == "moved" else []
                if expected is None or stage != "add":
                    keys.append(("Return",))
                self.assertEqual([call.args for call in app.key.call_args_list], keys)

        structural_roles = ("application", "frame", "document", "document frame", "document web", "scroll pane")
        base = (0,) * len(structural_roles)

        def rooted_inventory(state):
            ancestors = [dict(row(base[:index + 1], role), identity=("container", index))
                         for index, role in enumerate(structural_roles)]
            content = inventory("editing" if state == "editing" else "reading")
            for item in content:
                item["path"] = base + item["path"]
            if state == "pending":
                content[2]["states"].add("BUSY")
            if state == "editing":
                parent = content[6]["path"][:-1]
                content.insert(6, dict(row(parent, "section"), identity=("form parent", parent)))
            control = next(item for item in content if item["name"] in ("Add note", "Your private note"))
            return ancestors + content, control

        cases = [(stage, role, None) for stage in ("add", "pending", "first", "last")
                 for role in (*structural_roles, "all structural roles")]
        cases += [
            ("add", "solitary structural owner", "focus-rival"),
            ("add", "multiple owners without target", "focus-rival"),
            ("add", "offscreen target", "control-unavailable"),
            ("first", "offscreen target", "control-unavailable"),
            ("add", "focusable competing input", "focus-rival"),
            ("pending", "nonfocusable competing input", "focus-rival"),
            ("first", "editable ancestor", "focus-rival"),
            ("last", "unrelated container", "focus-rival"),
            ("last", "missing parent", "focus-ancestor"),
            ("first", "ancestor path duplicated", "focus-ancestor"),
            ("first", "ancestor identity aliased", "focus-ancestor"),
            ("add", "root identity missing", "focus-ancestor"),
            ("add", "landmark root", "focus-ancestor"),
            ("pending", "empty path", "focus-ancestor"),
        ]
        for stage, fault, expected in cases:
            with self.subTest(rooted_stage=stage, focus_shape=fault):
                app = Mock(window="0x29", _word_draft_exact_inventory=False)
                initial, _ = rooted_inventory("reading")
                add, add_target = rooted_inventory("reading")
                pending, pending_target = rooted_inventory("pending")
                first, first_target = rooted_inventory("editing")
                last, last_target = rooted_inventory("editing")
                sample, target = {"add": (add, add_target), "pending": (pending, pending_target),
                                  "first": (first, first_target), "last": (last, last_target)}[stage]
                if fault in structural_roles:
                    sample[structural_roles.index(fault)]["states"].add("FOCUSED")
                elif fault == "all structural roles":
                    for ancestor in sample[:len(structural_roles)]:
                        ancestor["states"].add("FOCUSED")
                else:
                    root = sample[0]
                    root["states"].add("FOCUSED")
                    if fault in ("solitary structural owner", "multiple owners without target"):
                        target["states"].remove("FOCUSED")
                        if fault == "multiple owners without target":
                            sample[1]["states"].add("FOCUSED")
                    if fault == "offscreen target":
                        target["rect"] = (20, 900, 100, 30)
                    if fault.endswith("competing input"):
                        outside = row((0, 9), "entry", "Outside employer")
                        outside.update(identity="other input", rect=(20, 900, 100, 30))
                        outside["states"].update({"FOCUSED", "EDITABLE"})
                        if fault == "focusable competing input":
                            outside["states"].add("FOCUSABLE")
                        sample.append(outside)
                    if fault == "editable ancestor":
                        root["states"].add("EDITABLE")
                    if fault == "unrelated container":
                        sample.append(dict(row((0, 9), "frame"), identity="unrelated frame"))
                        sample[-1]["states"].add("FOCUSED")
                    if fault == "missing parent":
                        del sample[2]
                    if fault == "ancestor path duplicated":
                        sample.append(dict(sample[1], identity="other native row at same path"))
                    if fault == "ancestor identity aliased":
                        sample.append(dict(sample[1], path=(0, 9)))
                    if fault == "root identity missing":
                        root["identity"] = None
                    if fault == "landmark root":
                        root["role"] = "landmark"
                    if fault == "empty path":
                        root["path"] = ()

                def visible(candidate):
                    if candidate["rect"][1] >= 700:
                        raise CheckFailure("control-unavailable")

                app.visible.side_effect = visible
                desktop = SimpleNamespace(input_command=Mock(return_value="41"))
                with (patch.dict(sys.modules, {"installed_applicant_window": desktop}),
                      patch.object(driver, "snapshot", side_effect=[initial, add, pending, first, last]) as reads,
                      patch.object(driver.time, "monotonic", return_value=100),
                      patch.object(driver.time, "sleep")):
                    if expected is None:
                        self.assertIs(driver.open_empty_note_editor(app, panel), last_target)
                    else:
                        step = "add" if stage == "add" else "editing"
                        reason = expected if expected == "control-unavailable" else f"company-draft-private-note-{step}-{expected}"
                        with self.assertRaisesRegex(CheckFailure, f"^{reason}$"):
                            driver.open_empty_note_editor(app, panel)
                keys = [] if expected and stage == "add" else [("Return",)]
                self.assertEqual([call.args for call in app.key.call_args_list], keys)
                self.assertEqual(reads.call_count, 5 if expected is None else ("add", "pending", "first", "last").index(stage) + 2)
                for call in desktop.input_command.call_args_list:
                    self.assertEqual(call.args, ("xdotool", "getwindowfocus"))

        for fault in ("immediate", "pending", "expired", "changed waiting view", "tree failure",
                      "foreign company", "replaced company heading", "moved note", "replaced note heading",
                      "missing target", "duplicated target", "foreign target", "replaced target",
                      "reordered targets", "wrong privacy text", "disabled target", "wrong target role",
                      "competing focus", "not focused", "offscreen", "readonly", "disabled Save",
                      "missing Cancel", "duplicate Save", "stale Add", "duplicate editor", "unavailable raw",
                      "nonempty raw", "replaced final field"):
            with self.subTest(fault=fault):
                app = Mock()
                app.client.return_value = (0, 0, 960, 700)
                app._word_draft_exact_inventory = False
                before, ready, final = inventory("reading"), inventory("editing"), inventory("editing")
                field = ready[6]
                if fault == "foreign company":
                    ready[1]["name"] = driver.company_heading(driver.PEER)
                elif fault == "replaced company heading":
                    ready[1]["identity"] = "replacement company heading"
                elif fault == "moved note":
                    ready[2]["identity"] = "replacement region"
                elif fault == "replaced note heading":
                    ready[3]["identity"] = "replacement note heading"
                elif fault == "missing target":
                    ready.remove(ready[5])
                elif fault == "duplicated target":
                    ready.append(dict(ready[5], path=(0, 1, 9)))
                elif fault == "foreign target":
                    ready[5]["path"] = (1, 2)
                elif fault == "replaced target":
                    ready[5]["identity"] = "same-text replacement"
                    field["note_description_targets"] = (ready[4]["identity"], ready[5]["identity"])
                elif fault == "reordered targets":
                    field["note_description_targets"] = tuple(reversed(field["note_description_targets"]))
                elif fault == "wrong privacy text":
                    ready[5]["name"] = "Private value outside the closed vocabulary."
                elif fault == "disabled target":
                    ready[5]["states"].remove("ENABLED")
                elif fault == "wrong target role":
                    ready[5]["role"] = "heading"
                elif fault == "competing focus":
                    ready[7]["states"].add("FOCUSED")
                elif fault == "not focused":
                    field["states"].remove("FOCUSED")
                elif fault == "offscreen":
                    field["rect"] = (20, 900, 100, 30)
                    def visible(candidate):
                        _, top, _, height = candidate["rect"]
                        driver.need(top + height <= app.client.return_value[3], "focus")

                    app.visible.side_effect = visible
                elif fault == "readonly":
                    field["states"].remove("EDITABLE")
                elif fault == "disabled Save":
                    ready[7]["states"].remove("ENABLED")
                elif fault == "missing Cancel":
                    ready.remove(ready[8])
                elif fault == "duplicate Save":
                    ready.append(dict(ready[7], path=(0, 1, 7), identity="other Save"))
                elif fault == "stale Add":
                    ready.append(dict(before[7], states=before[7]["states"] - {"FOCUSED"}))
                elif fault == "duplicate editor":
                    ready.append(dict(field, path=(0, 1, 7), identity="other editor"))
                elif fault in ("unavailable raw", "nonempty raw"):
                    field["raw_note"] = None if fault == "unavailable raw" else " "
                elif fault == "replaced final field":
                    final[6]["identity"] = "replacement editor"

                elapsed = 100
                def sleep(duration):
                    nonlocal elapsed
                    elapsed += 15 if fault == "expired" else duration

                if fault == "pending":
                    samples = [inventory("reading"), inventory("busy"), ready, final]
                elif fault == "expired":
                    samples = [inventory("reading")]
                elif fault == "tree failure":
                    samples = [CheckFailure("company-draft-private-note-editing-tree-read")]
                elif fault == "changed waiting view":
                    altered = inventory("reading")
                    altered[7]["identity"] = "replacement Add"
                    samples = [altered]
                else:
                    samples = [ready, final]

                with (patch.object(driver, "press") as press,
                      patch.object(driver, "opened_note_evidence"),
                      patch.object(driver, "focus", return_value=(before[7], before)) as focus,
                      patch.object(driver, "snapshot", side_effect=samples) as observe,
                      patch.object(driver, "keyboard"),
                      patch.object(driver.time, "monotonic", side_effect=lambda: elapsed),
                      patch.object(driver.time, "sleep", side_effect=sleep) as wait,
                      patch.object(driver, "write_note_text") as write,
                      patch.object(driver, "checked_note_text"),
                      patch.object(driver, "save_verified_note", return_value=(None, 115)) as save,
                      patch.object(driver, "await_note_save")):
                    if fault in ("immediate", "pending"):
                        driver.private_save(app, company)
                        write.assert_called_once_with(app, driver.NOTE)
                        save.assert_called_once()
                        self.assertEqual(observe.call_count, len(samples))
                        self.assertEqual(wait.call_count, 2 if fault == "pending" else 0)
                    else:
                        with self.assertRaisesRegex(CheckFailure, r"^company-draft-private-note-(?:add|editing)-[a-z-]+$"):
                            driver.private_save(app, company)
                        self.assertEqual(observe.call_count, 2 if fault == "replaced final field" else 1)
                        self.assertEqual(wait.call_count, 1 if fault == "expired" else 0)
                        write.assert_not_called()
                        save.assert_not_called()
                press.assert_called_once_with(app, panel, "Open private note")
                focus.assert_called_once_with(app, panel, "Add note")
                app.key.assert_called_once_with("Return")
                self.assertFalse(app._word_draft_exact_inventory)

        def company_caption():
            return dict(row((0, 1), "paragraph", text=driver.identity_label(driver.ORIGINAL)),
                        identity="company-caption")

        def pane(state, projection):
            tree = inventory(state)
            heading = tree[1]
            heading["identity"] = "company-title"
            if projection == "split":
                heading["text"] = driver.COMPANY
            elif projection.startswith("combined"):
                heading["text"] = company
            for node in tree:
                if node["path"][:2] == (0, 1):
                    node["path"] = node["identity"] = (0, 2, *node["path"][2:])
                if "note_description_targets" in node:
                    node["note_description_targets"] = ((0, 2, 1), (0, 2, 2))
            if projection == "split" or projection.endswith("caption"):
                tree.append(company_caption())
            else:
                tree.append(dict(row((0, 1), "status", text="Original source confirmed."), identity="company-status"))
            return sorted(tree, key=lambda node: node["path"])

        cases = (
            ("add", "wrong accessible name", "company-heading"),
            ("add", "wrong name and qualifier", "company-heading"),
            ("add", "wrong short heading", "company-heading"),
            ("add", "short name alone", "company-heading"),
            ("add", "wrong qualifier", "company-caption"),
            ("add", "namesake caption", "company-caption"),
            ("add", "missing caption", "company-caption"),
            ("add", "duplicate caption", "company-caption"),
            ("add", "moved caption", "company-caption"),
            ("add", "wrong note heading", "note-heading"),
            ("add", "wrong employer", "employer"),
            ("add", "wrong privacy", "privacy"),
            ("editing", "wrong accessible name", "company-heading"),
            ("editing", "wrong qualifier", "company-caption"),
            ("editing", "replaced caption", "company-caption"),
            ("editing", "changed note owner", "control"),
            ("editing", "crossed descriptions", "description-first-reversed"),
            ("editing", "wrong description text", "description-first-text-mismatch"),
            ("final", "replaced caption", "company-caption"),
        )
        combined_cases = tuple(
            (stage, fault, code, projection)
            for projection in ("combined caption", "name only caption")
            for stage, fault, code in (
                (None, "exact caption", None),
                ("add", "wrong qualifier", "company-caption"),
                ("add", "namesake caption", "company-caption"),
                ("add", "nested caption", "company-caption"),
                ("add", "nested heading", "company-heading"),
                ("add", "wrong employer", "employer"),
                ("editing", "namesake caption", "company-caption"),
                ("editing", "missing caption", "company-caption"),
                ("editing", "replaced caption", "company-caption"),
                ("final", "replaced caption", "company-caption"),
            )
        )
        projections = (
            *(case + ("split",) for case in cases),
            *((None, "exact heading", None, value) for value in ("split", "combined", "name only")),
            *combined_cases,
            ("editing", "appearing caption", "company-caption", "combined"),
            ("final", "appearing caption", "company-caption", "name only"),
        )
        for stage, fault, code, projection in projections:
            with self.subTest(stage=stage, fault=fault, projection=projection):
                app = Mock()
                app._word_draft_exact_inventory = False
                before, ready, final = (pane(state, projection) for state in ("reading", "editing", "editing"))
                damaged = {"add": before, "editing": ready, "final": final}.get(stage)
                if damaged is not None:
                    heading = next(node for node in damaged if node["identity"] == "company-title")
                    caption = next((node for node in damaged if node["identity"] == "company-caption"), None)
                    if fault == "wrong accessible name":
                        heading["name"] = driver.company_heading(driver.PEER)
                    elif fault == "wrong name and qualifier":
                        heading["name"] = driver.company_heading(driver.PEER)
                        caption["text"] = driver.ORIGINAL + " · /different"
                    elif fault == "wrong short heading":
                        heading["text"] = "Other company name"
                    elif fault == "short name alone":
                        heading["name"] = driver.COMPANY
                    elif fault == "wrong qualifier":
                        caption["text"] = driver.ORIGINAL + " · /different"
                    elif fault == "namesake caption":
                        caption["text"] = driver.identity_label(driver.PEER)
                    elif fault == "missing caption":
                        damaged.remove(caption)
                    elif fault == "duplicate caption":
                        damaged.append(dict(caption, path=(0, 3), identity="second caption"))
                    elif fault == "moved caption":
                        caption["path"] = (0, 3)
                    elif fault == "nested caption":
                        caption["path"] = (0, 1, 0)
                        damaged.append(dict(row((0, 1), "section"), identity="caption-wrapper"))
                    elif fault == "nested heading":
                        heading["path"] = (0, 0, 0)
                        damaged.append(dict(row((0, 0), "section"), identity="heading-wrapper"))
                    elif fault == "appearing caption":
                        damaged.remove(next(node for node in damaged if node["identity"] == "company-status"))
                        damaged.append(company_caption())
                    elif fault == "replaced caption":
                        caption["identity"] = "same-text caption replacement"
                    elif fault == "wrong note heading":
                        next(node for node in damaged if node["path"] == (0, 2, 0))["name"] = "Other note"
                    elif fault == "wrong employer":
                        next(node for node in damaged if node["path"] == (0, 2, 1))["name"] = driver.company_heading(driver.PEER)
                    elif fault == "wrong privacy":
                        next(node for node in damaged if node["path"] == (0, 2, 2))["name"] = "Other privacy"
                    elif fault == "changed note owner":
                        next(node for node in damaged if node["path"] == (0, 2))["identity"] = "replacement note region"
                    else:
                        field = next(node for node in damaged if node["name"] == "Your private note")
                        if fault == "crossed descriptions":
                            field["note_description_targets"] = tuple(reversed(field["note_description_targets"]))
                        else:
                            field["description"] = driver.company_heading(driver.PEER) + " " + driver.NOTE_PRIVACY

                add = next(node for node in before if node["name"] == "Add note")
                with (patch.object(driver, "press"), patch.object(driver, "opened_note_evidence"),
                      patch.object(driver, "focus", return_value=(add, before)),
                      patch.object(driver, "snapshot", side_effect=[ready, final]) as observe,
                      patch.object(driver, "keyboard"),
                      patch.object(driver.time, "monotonic", return_value=100),
                      patch.object(driver.time, "sleep") as pause,
                      patch.object(driver, "write_note_text") as write,
                      patch.object(driver, "checked_note_text"),
                      patch.object(driver, "save_verified_note", return_value=(None, 115)) as save,
                      patch.object(driver, "await_note_save")):
                    if code is None:
                        driver.private_save(app, company)
                        write.assert_called_once_with(app, driver.NOTE)
                        save.assert_called_once()
                    else:
                        phase = "add" if stage == "add" else "editing"
                        with self.assertRaisesRegex(CheckFailure, f"^company-draft-private-note-{phase}-{code}$"):
                            driver.private_save(app, company)
                        write.assert_not_called()
                        save.assert_not_called()
                    pause.assert_not_called()
                    self.assertEqual(observe.call_count, 0 if stage == "add" else 1 if stage == "editing" else 2)
                if stage == "add":
                    app.key.assert_not_called()
                else:
                    app.key.assert_called_once_with("Return")

    def test_both_company_cues_include_the_verified_path(self):
        for domain in ("alder.example", "other-alder.example"):
            self.assertEqual(driver.identity_label(domain), domain + " · /works")
            self.assertEqual(driver.company_heading(domain), "Alder Works · " + domain + " · /works")

    def test_selects_an_exact_version_from_namesakes_and_refuses_substitutes(self):
        target, peer = document(1), document(2)
        options = [row((0, 0), 'menu item', 'Choose a CV version'),
                   row((0, 1), 'menu item', driver.document_label(peer)),
                   row((0, 2), 'menu item', driver.document_label(target))]
        self.assertEqual(driver.option_distance(options, target, 'Choose a CV version'), 2)
        with self.assertRaises(CheckFailure):
            driver.option_distance(options[:2], target, 'Choose a CV version')
        with self.assertRaises(CheckFailure):
            driver.option_distance(options + [options[-1]], target, 'Choose a CV version')

    def test_scope_holds_duplicate_or_wrong_company_buttons(self):
        base = [row((0,), 'section'),
                row((0, 0), 'heading', 'Alder Works · alder.example'),
                row((0, 1), 'push button', 'Open private note')]
        peer = [row((1,), 'section'),
                row((1, 0), 'heading', 'Alder Works · other-alder.example'),
                row((1, 1), 'push button', 'Open private note')]
        self.assertEqual(driver.scoped_control(base + peer, 'Alder Works · alder.example',
                                               'Open private note')['path'], (0, 1))
        for tree in (peer, base[:2] + peer, base + [row((0, 2), 'push button', 'Open private note')]):
            with self.assertRaises(CheckFailure):
                driver.scoped_control(tree, 'Alder Works · alder.example', 'Open private note')

    def test_open_application_stage_stays_inside_the_exact_company_and_excludes_private_reason(self):
        company = driver.company_heading(driver.ORIGINAL)
        peer = driver.company_heading(driver.PEER)
        for stage in ('Write your introduction', 'Review your draft', 'Draft result', 'Saved drafts'):
            for fault in (None, 'wrong company', 'unnamed stage', 'duplicate stage', 'duplicate company'):
                with self.subTest(stage=stage, fault=fault):
                    path = (1, 1) if fault == 'wrong company' else (0, 2)
                    tree = [
                        row((0,), 'landmark', driver.COMPANY_REGION),
                        row((0, 0), 'heading', company),
                        row((0, 1), 'paragraph', driver.REASON),
                        row(path, 'section' if fault == 'unnamed stage' else 'landmark',
                            '' if fault == 'unnamed stage' else stage),
                        row((*path, 0), 'heading', stage),
                        row((*path, 1), 'paragraph', driver.DESTINATION),
                    ]
                    if fault in ('wrong company', 'duplicate company'):
                        label = driver.COMPANY_REGION if fault == 'duplicate company' else 'Other company'
                        tree[3:3] = [row((1,), 'landmark', label), row((1, 0), 'heading', peer)]
                    if fault == 'duplicate stage':
                        tree.extend((row((0, 3), 'landmark', stage), row((0, 3, 0), 'heading', stage)))
                    if fault:
                        with self.assertRaises(CheckFailure):
                            driver.scope(tree, (company, stage), 'prepare')
                    else:
                        self.assertEqual(driver.scope(tree, (company, stage), 'prepare'), tree[-3:])

    def test_prepare_proves_the_complete_editor_before_navigating(self):
        company = driver.company_heading(driver.ORIGINAL)
        stage = 'Write your introduction'
        status = 'Checking the official invitation and your CVs…'
        docs = document(1), document(2)
        labels = ['Choose a CV version', *(driver.document_label(doc) for doc in docs)]
        competing_stages = ('Review your draft', 'Draft result', 'Saved drafts')
        contradictions = tuple(f'{inventory} {name}' for inventory in ('passive', 'complete')
                               for name in competing_stages)
        for fault in (None, 'immediate', 'foreign status', 'lost heading', 'contradictory',
                      'broken full read', 'substituted editor', 'missing raw text',
                      'private raw text', 'wrong selection', 'foreign option',
                      'complete Prepare', 'complete Leave this draft?', 'adjacent note', 'duplicate local',
                      'substituted application', 'substituted status', 'namesake application',
                      'relocated sibling status', 'nested status', 'wrong slot',
                      'initial omission', 'settled omission', 'complete injected status',
                      'complete missing status', *contradictions):
            with self.subTest(fault=fault):
                app = Mock()
                retained = [
                    row((0,), 'landmark', driver.COMPANY_REGION),
                    row((0, 0), 'heading', company),
                    row((0, 1), 'landmark', 'Open application'),
                    row((0, 1, 0), 'heading', 'Open application'),
                    row((0, 1, 1), 'status bar'),
                    row((0, 1, 2, 0), 'paragraph', f'{driver.GOAL} · {company}'),
                    row((0, 1, 2, 1), 'push button', 'Prepare an open application'),
                ]
                retained[-1]['states'].add('FOCUSED')
                status_slot = (0, 1, 1)
                progress = row(status_slot, 'status bar', text=status)
                binding = retained[:4]
                pending = binding + [progress] + retained[5:]
                ready = binding + [
                    row(status_slot, 'status bar'),
                    row((0, 1, 2), 'landmark', stage),
                    row((0, 1, 2, 0), 'heading', stage),
                    row((0, 1, 2, 1), 'paragraph', f'{driver.GOAL} · {company}'),
                ]
                panel = (0, 1, 2)
                source = (*panel, 2)
                chooser = row((*panel, 3), 'list box', 'Your CV')
                chooser['selected'] = {labels[1] if fault == 'wrong selection' else labels[0]}
                field = row((*panel, 4), 'text', 'Your introduction')
                field['states'].add('EDITABLE')
                if fault != 'missing raw text':
                    field['raw_introduction'] = driver.NOTE if fault == 'private raw text' else ''
                options = [row((*chooser['path'], index), 'list item', label)
                           for index, label in enumerate(labels)]
                if fault == 'foreign option':
                    options[-1]['name'] = driver.document_label(document(3))
                full = ready + [
                    row(source, 'landmark', 'Official application instructions'),
                    row((*source, 0), 'heading', 'Official application instructions'),
                    *(row((*source, i), 'paragraph', text=word) for i, word in enumerate(
                        ('Observed', 'Nov 14, 2023', driver.INSTRUCTIONS, driver.DESTINATION), 1)),
                    chooser, *options, field,
                ]
                for node in retained + pending + full:
                    node['identity'] = node['path']
                if fault == 'initial omission':
                    retained = [node for node in retained if node['path'] != status_slot]
                if fault in ('settled omission', 'complete injected status'):
                    ready = [node for node in ready if node['path'] != status_slot]
                if fault in ('settled omission', 'complete missing status'):
                    full = [node for node in full if node['path'] != status_slot]
                if fault in ('nested status', 'wrong slot'):
                    wrong_path = (0, 1, 2, 2) if fault == 'nested status' else (0, 1, 4)
                    pending = [dict(node, path=wrong_path) if node is progress else node
                               for node in pending]
                if fault in ('adjacent note', 'relocated sibling status'):
                    note_path = (0, 2)
                    note_status = row((*note_path, 1), 'status bar', text=status)
                    note_status['identity'] = 'note-announcement'
                    note_rows = [row(note_path, 'landmark', driver.NOTE_REGION), note_status]
                    retained[1:1] = note_rows
                    pending += note_rows
                    ready += note_rows
                    full += note_rows
                    if fault == 'relocated sibling status':
                        full = [dict(node, identity=note_status['identity']) if node['path'] == status_slot
                                else node for node in full if node is not note_status]
                if fault == 'duplicate local':
                    pending += [dict(progress, path=(0, 1, 1, 3), identity='extra application status')]
                if fault == 'substituted application':
                    pending = [dict(node, identity='wrong application') if node is binding[2] else node
                               for node in pending]
                if fault == 'substituted status':
                    ready = [dict(node, identity='substitute-status') if node['path'] == status_slot
                             else node for node in ready]
                    full = [dict(node, identity='substitute-status') if node['path'] == status_slot
                            else node for node in full]
                if fault == 'namesake application':
                    peer = driver.company_heading(driver.PEER)
                    ready = binding + [row((1,), 'landmark', driver.COMPANY_REGION),
                                       row((1, 0), 'heading', peer),
                                       row((1, 1), 'landmark', 'Open application'),
                                       row((1, 1, 0), 'heading', 'Open application'),
                                       row((1, 1, 1), 'landmark', stage),
                                       row((1, 1, 1, 0), 'heading', stage)]
                    for node in ready:
                        node.setdefault('identity', node['path'])
                if fault == 'foreign status':
                    pending = [dict(node, path=(1, 2)) if node is progress else node for node in pending]
                if fault == 'lost heading':
                    pending = [node for node in pending if node is not binding[-1]]
                if fault == 'contradictory':
                    ready = ready + [progress]
                for name in (*competing_stages, 'Leave this draft?'):
                    other = (0, 1, 3)
                    competing = [row(other, 'landmark', name), row((*other, 0), 'heading', name)]
                    if fault == f'passive {name}':
                        # Keep the hypothetical complete read healthy so it cannot hide a bad passive read.
                        ready = ready + competing
                    if fault == f'complete {name}':
                        full = sorted(full + competing, key=lambda node: node['path'])
                if fault == 'complete Prepare':
                    full = sorted(full + retained[-2:], key=lambda node: node['path'])
                if fault == 'substituted editor':
                    full = [dict(node, identity='replacement') if node['path'] == panel else node
                            for node in full]

                probes = [ready] if fault == 'immediate' else [pending, ready]
                deadlines = []
                reads = []

                def passive(_, *, deadline, **kwargs):
                    deadlines.append(deadline)
                    return probes.pop(0)

                def complete(*args, **kwargs):
                    if not app.key.called:
                        return retained
                    reads.append(len(deadlines))
                    if fault == 'broken full read':
                        raise CheckFailure('broken first full read')
                    return full

                def navigate(_, heading, label, *args, **kwargs):
                    if label == 'Prepare an open application':
                        return retained[-1], retained
                    app.key('Tab')
                    raise CheckFailure('first editing Tab')

                with (patch.object(driver, 'destination_tree', side_effect=passive),
                      patch.object(driver, 'snapshot', side_effect=complete),
                      patch.object(driver, 'focus', side_effect=navigate),
                      patch.object(driver.time, 'sleep')):
                    with self.assertRaises(CheckFailure):
                        driver.save_introduction(app, company, docs, docs[1], 'Synthetic words', 1)

                good = fault in (None, 'immediate', 'adjacent note', 'initial omission', 'settled omission')
                passive_refusal = fault in ('foreign status', 'lost heading', 'contradictory', 'duplicate local',
                                            'substituted application', 'substituted status', 'namesake application',
                                            'nested status', 'wrong slot', *(f'passive {name}' for name in competing_stages))
                self.assertEqual([call.args for call in app.key.call_args_list],
                                 [('Return',), ('Tab',)] if good else [('Return',)])
                self.assertEqual(reads, [] if passive_refusal else [1 if fault == 'immediate' else 2])
                self.assertEqual(len(set(deadlines)), 1)

    def test_save_joins_the_original_status_and_exact_revision_in_one_inventory(self):
        company = driver.company_heading(driver.ORIGINAL)
        docs = document(1), document(2)
        words = 'Synthetic introduction'
        application = (0, 1)
        status_slot = (*application, 1)
        result = (*application, 2)
        note = (0, 2)
        confirmation = 'Saved on this device. Nothing sent.'
        for revision, fault in (
            (1, None), (2, None), (2, 'initial status omitted'), (2, 'adjacent note matches'),
            (2, 'note only'), (2, 'wrong revision'), (2, 'missing revision'), (2, 'invalid UTC time'),
            (2, 'nested status'), (2, 'wrong status slot'), (2, 'duplicate status'),
            (2, 'substituted status'), (2, 'substituted application'), (2, 'foreign result'),
            (2, 'split confirmation'), (2, 'full read refusal'),
            (2, 'substituted status before Save'), (2, 'before Save omitted then original'),
            (2, 'before Save omitted then substitute'), (2, 'substituted application before Save'),
        ):
            with self.subTest(revision=revision, fault=fault):
                app = Mock()
                retained = [
                    row((0,), 'landmark', driver.COMPANY_REGION),
                    row((0, 0), 'heading', company),
                    row(application, 'landmark', 'Open application'),
                    row((*application, 0), 'heading', 'Open application'),
                ]
                initial_status = row(status_slot, 'status bar')
                before = retained + ([] if fault in ('initial status omitted', 'before Save omitted then original',
                                             'before Save omitted then substitute') else [initial_status]) + [
                    row(result, 'landmark', 'Review your draft'),
                    row((*result, 0), 'heading', 'Review your draft'),
                    row((*result, 1), 'push button', 'Save draft'),
                ]
                before[-1]['states'].add('FOCUSED')
                confirmed = row(status_slot, 'status bar', text=confirmation)
                visible_revision = revision - 1 if fault == 'wrong revision' else revision
                stamp = 'Nov 14, 2023, 10:30 AM UTC' if fault != 'invalid UTC time' else 'unknown UTC'
                full = retained + [
                    confirmed, row(result, 'landmark', 'Draft result'),
                    row((*result, 0), 'heading', 'Draft result'),
                    row((*result, 1), 'paragraph', text=f'Revision {visible_revision} · {stamp}'),
                    row((*result, 2), 'push button', 'Back to company'),
                    row(note, 'landmark', driver.NOTE_REGION),
                    row((*note, 0), 'heading', 'Private note'),
                    row((*note, 1), 'paragraph', text=driver.NOTE),
                ]
                if fault in ('note only', 'adjacent note matches'):
                    full += [row((*note, 2), 'status bar', text=confirmation)]
                if fault == 'note only':
                    confirmed['text'] = ''
                if fault in ('missing revision', 'split confirmation'):
                    full = [item for item in full if item['path'] != (*result, 1)]
                if fault == 'duplicate status':
                    full += [row((*application, 3), 'status bar', text=confirmation)]
                if fault == 'foreign result':
                    full = [item for item in full if not driver.inside(item, result)] + [
                        row((1,), 'landmark', 'Draft result'),
                        row((1, 0), 'heading', 'Draft result'),
                        row((1, 1), 'paragraph', text=f'Revision {revision} · {stamp}'),
                    ]
                for node in before + full:
                    node['identity'] = node['path']
                prepare_binding = (
                    tuple((node['identity'], node['path']) for node in retained),
                    None if fault == 'initial status omitted' else (status_slot, status_slot),
                )
                if fault in ('substituted status', 'before Save omitted then substitute'):
                    confirmed['identity'] = 'another status'
                if fault == 'substituted status before Save':
                    initial_status['identity'] = confirmed['identity'] = 'another status'
                if fault == 'substituted application before Save':
                    before = [dict(node, identity='another application') if node['path'] == application else node
                              for node in before]
                    full = [dict(node, identity='another application') if node['path'] == application else node
                            for node in full]
                if fault in ('nested status', 'wrong status slot'):
                    confirmed['path'] = (*result, 3) if fault == 'nested status' else (*application, 4)
                if fault == 'substituted application':
                    full = [dict(node, identity='another application') if node['path'] == application else node
                            for node in full]
                reads = []
                activations = []
                focused = None

                def focus(_, heading, label, *args, **kwargs):
                    nonlocal focused
                    focused = label
                    return (before[-1], before) if label == 'Save draft' else ({'raw_introduction': words}, before)

                def key(keypress):
                    activations.append((focused, keypress))

                def snapshot(*args, **kwargs):
                    self.assertIn(('Save draft', 'Return'), activations)
                    reads.append(None)
                    if fault == 'split confirmation' and len(reads) == 2:
                        return [dict(item, text='') if item is confirmed else item for item in full] + [
                            dict(row((*result, 1), 'paragraph', text=f'Revision {revision} · {stamp}'),
                                 identity=(*result, 1)),
                        ]
                    if fault == 'full read refusal' or len(reads) > 1:
                        raise CheckFailure('company-draft-save')
                    return full

                app.key.side_effect = key
                with (patch.object(driver, 'prepare_introduction', return_value=prepare_binding),
                      patch.object(driver, 'choose_cv'),
                      patch.object(driver, 'type_into'), patch.object(driver, 'focus', side_effect=focus),
                      patch.object(driver, 'evidence', return_value=[]),
                      patch.object(driver, 'snapshot', side_effect=snapshot)):
                    if fault in (None, 'initial status omitted', 'adjacent note matches',
                                 'before Save omitted then original'):
                        driver.save_introduction(app, company, docs, docs[1], words, revision)
                        self.assertIn(('Back to company', 'Return'), activations)
                    else:
                        with self.assertRaises(CheckFailure):
                            driver.save_introduction(app, company, docs, docs[1], words, revision)
                        self.assertNotIn(('Back to company', 'Return'), activations)
                refused_before_save = fault in ('substituted status before Save',
                                                'substituted application before Save')
                self.assertEqual(activations.count(('Save draft', 'Return')), 0 if refused_before_save else 1)
                self.assertEqual(len(reads), 0 if refused_before_save else 1)

    def test_save_follows_only_the_same_application_after_retiring_its_preceding_note(self):
        company = driver.company_heading(driver.ORIGINAL)
        review = (company, "Review your draft")

        def frame(prefix, *, wrapped=False, before=False, pending=False, revision=1):
            application = (0, prefix)
            result = (*application, 2)
            result_name = "Review your draft" if before or pending else "Draft result"
            words = "" if before else "Saving this private draft…" if pending else "Saved on this device. Nothing sent."
            nodes = [
                ("company", row((0,), "landmark", driver.COMPANY_REGION)),
                ("company-heading", row((0, 0), "heading", company)),
                ("app", row(application, "landmark", driver.APPLICATION_HEADING)),
                ("heading", row((*application, 0), "heading", driver.APPLICATION_HEADING)),
                ("status", row((*application, 1), "status bar", text=words)),
                ("review" if before or pending else "result", row(result, "landmark", result_name)),
                ("stage-heading", row((*result, 0), "heading", result_name)),
            ]
            if before:
                if wrapped:
                    nodes += [
                        ("wrapper", row((0, 1), "section")),
                        ("note", row((0, 1, 0), "landmark", driver.NOTE_REGION)),
                        ("note-heading", row((0, 1, 0, 0), "heading", driver.NOTE_REGION)),
                        ("progress", row((0, 1, 1), "status bar")),
                    ]
                else:
                    nodes += [
                        ("note", row((0, 1), "landmark", driver.NOTE_REGION)),
                        ("note-heading", row((0, 1, 0), "heading", driver.NOTE_REGION)),
                        ("progress", row((0, 2), "status bar")),
                    ]
                nodes += [("save", row((*result, 1), "push button", "Save draft"))]
            elif not pending:
                nodes += [("revision", row((*result, 1), "paragraph",
                                           text=f"Revision {revision} · Nov 14, 2023, 10:30 AM UTC"))]
            return [dict(node, identity=identity) for identity, node in nodes]

        for revision, wrapped, fault in (
            (1, False, None), (2, True, None), (1, False, "app"), (2, True, "status"),
            (1, False, "reversal"), (2, True, "surviving-note"), (1, False, "other-loss"),
            (1, True, "parent-replaced"), (1, True, "inserted-sibling"),
        ):
            with self.subTest(revision=revision, wrapped=wrapped, fault=fault):
                app = Mock()
                previous = 2 if wrapped else 3
                before = frame(previous, wrapped=wrapped, before=True)
                unchanged_index = fault in ("reversal", "parent-replaced", "inserted-sibling")
                final = frame(previous if unchanged_index else 1, revision=revision)
                pending = frame(1, pending=True)
                if fault in ("app", "status"):
                    for node in final:
                        if node["identity"] == fault:
                            node["identity"] = "substitute"
                if fault == "surviving-note":
                    final.append(dict(row((0, 2), "landmark", driver.NOTE_REGION), identity="note"))
                if fault == "other-loss":
                    before = [dict(row((0, 2), "section"), identity="unrelated")
                              if node["identity"] == "progress" else node for node in before]
                status_path = (0, previous, 1)
                if fault == "parent-replaced":
                    def nest(tree, parent_identity):
                        return [
                            node if node["identity"] in ("company", "company-heading")
                            else dict(node, path=(0, 1, *node["path"][1:]))
                            for node in tree
                        ] + [
                            dict(row((0, 1), "section"), identity=parent_identity),
                            dict(row((0, 1, 0), "paragraph", text="Original reason"), identity="reason"),
                        ]

                    # Keep both the note and the application paths fixed.
                    final.extend(node for node in before if node["identity"] in
                                 ("wrapper", "note", "note-heading", "progress"))
                    before = nest(before, "original-parent")
                    final = nest(final, "replacement-parent")
                    status_path = (0, 1, previous, 1)
                if fault == "inserted-sibling":
                    # The unrelated sibling fills the one slot vacated by the wrapped note.
                    final.append(dict(row((0, 1), "paragraph", text="Unrelated evidence"),
                                      identity="inserted-sibling"))
                proof = (driver.anchor_bindings(driver.application_anchors(before, company, "save"), "save"),
                         ("status", status_path))
                frames = [pending, final] if revision == 2 or fault == "reversal" else [final]
                with (patch.object(driver, "focus", return_value=(next(node for node in before if node["identity"] == "save"), before)),
                      patch.object(driver, "snapshot", side_effect=frames),
                      patch.object(driver.time, "sleep")):
                    if fault:
                        with self.assertRaises(CheckFailure) as failure:
                            driver.save_verified_draft(app, company, review, revision, proof)
                        if fault in ("parent-replaced", "inserted-sibling"):
                            self.assertEqual(failure.exception.reason, "company-draft-save-binding")
                    else:
                        driver.save_verified_draft(app, company, review, revision, proof)
                if fault == "other-loss":
                    app.key.assert_not_called()
                else:
                    app.key.assert_called_once_with("Return")

    def test_cv_uses_the_owned_native_list_and_verifies_each_exact_keyboard_choice(self):
        one, two = document(1), document(2)
        placeholder = 'Choose a CV version'
        options = [placeholder, driver.document_label(one), driver.document_label(two)]
        for fault in (None, 'hidden option', 'wrong initial choice', 'foreign file', 'replaced after key'):
            with self.subTest(fault=fault):
                app = Mock()
                selection = 1 if fault == 'wrong initial choice' else 0
                company = driver.company_heading(driver.ORIGINAL)

                def current_tree():
                    scope = [
                        row((0,), 'landmark', driver.COMPANY_REGION),
                        row((0, 0), 'heading', company),
                        row((0, 1), 'landmark', 'Write your introduction'),
                        row((0, 1, 0), 'heading', 'Write your introduction'),
                        row((0, 1, 1), 'list box', 'Your CV'),
                    ]
                    control = scope[-1]
                    control['states'].update(('FOCUSED', 'FOCUSABLE'))
                    control['selected'] = {options[selection]}
                    items = [row((0, 1, 1, index), 'list item', label) for index, label in enumerate(options)]
                    for item in scope + items:
                        item['identity'] = item['path']
                    if fault == 'hidden option':
                        items[-1]['states'].clear()
                    elif fault == 'foreign file':
                        items[-1]['name'] = driver.document_label(document(3))
                    elif fault == 'replaced after key' and selection:
                        items[-1]['identity'] = 'substitute'
                    return control, scope + items

                def press(key):
                    nonlocal selection
                    self.assertEqual(key, 'Down')
                    selection += 1

                app.key.side_effect = press
                with (patch.object(driver, 'focus', side_effect=lambda *args: current_tree()) as focus,
                      patch.object(driver, 'snapshot', side_effect=lambda _, *, visit, surface: current_tree()[1]),
                      patch.object(driver.time, 'sleep')):
                    if fault:
                        with self.assertRaises(CheckFailure):
                            driver.choose_cv(app, (one, two), two, initial=placeholder)
                    else:
                        driver.choose_cv(app, (one, two), two, initial=placeholder)
                        self.assertEqual(selection, 2)
                        self.assertIn('list box', focus.call_args.args[3])
                self.assertEqual([entry.args for entry in app.key.call_args_list],
                                 [('Down',)] * (1 if fault == 'replaced after key' else 0 if fault else 2))

    def test_history_binds_exact_id_digest_and_literal_words_within_each_revision(self):
        one, two = document(1), document(2)
        tree = [row((0,), 'section'), row((0, 0), 'heading', 'Saved drafts')]
        for offset, revision, doc, words in ((1, 2, two, driver.INTRODUCTIONS[1]), (2, 1, one, driver.INTRODUCTIONS[0])):
            branch = (0, offset)
            tree.extend([row(branch, 'list item'), row((*branch, 0), 'heading', f'Revision {revision} · 7 UTC'),
                         row((*branch, 1), 'paragraph', driver.history_label(doc)),
                         row((*branch, 2), 'paragraph', words),
                         row((*branch, 3), 'paragraph', driver.DESTINATION)])
        self.assertTrue(driver.history_matches(tree, (one, two)))
        for index, value in ((3, 'Revision 1 · 7 UTC'), (4, driver.history_label(one)), (5, driver.INTRODUCTIONS[0])):
            changed = [dict(node) for node in tree]
            changed[index]['name'] = value
            with self.assertRaises(CheckFailure):
                driver.history_matches(changed, (one, two))

    def test_refuses_a_repeated_document_before_opening_a_window_control(self):
        app = Mock()
        item = document(1)
        with self.assertRaises(CheckFailure):
            driver.write_drafts(app, [item, item], Mock())
        self.assertEqual(app.mock_calls, [])


class RefreshSavedCompanyControls(unittest.TestCase):
    def test_requires_the_focused_original_heading_and_complete_replacement_after_one_return(self):
        company = driver.company_heading(driver.ORIGINAL)

        def item(path, role, name, identity, *, focused=False):
            result = dict(row(path, role, name), identity=identity)
            if focused:
                result['states'].add('FOCUSED')
            return result

        for fault in (None, 'unfocused opener', 'prior heading', 'wrong company', 'stale action', 'offscreen heading',
                      'missing evidence', 'duplicate prepare', 'weak prepare', 'wrong application', 'history open'):
            with self.subTest(fault=fault):
                app = Mock()
                opened = item((0, 3), 'push button', 'Read saved company evidence', 'opener',
                              focused=fault != 'unfocused opener')
                before = [
                    item((0,), 'landmark', driver.COMPANY_REGION, 'company'),
                    item((0, 0), 'heading', company, 'heading', focused=fault == 'prior heading'),
                    item((0, 1), 'landmark', driver.APPLICATION_HEADING, 'application'),
                    item((0, 1, 0), 'heading', driver.APPLICATION_HEADING, 'application-heading'),
                    opened,
                ]
                cues = [
                    item((0,), 'landmark', driver.COMPANY_REGION, 'peer' if fault == 'wrong company' else 'company'),
                    item((0, 0), 'heading', company, 'heading', focused=True),
                ]
                ready = cues + [
                    item((0, 1), 'landmark', driver.APPLICATION_HEADING, 'updated application'),
                    item((0, 1, 0), 'heading', driver.APPLICATION_HEADING, 'updated application heading'),
                    item((0, 1, 1), 'push button', 'Prepare an open application', 'prepare'),
                    item((0, 2), 'paragraph', driver.REASON, 'reason'),
                    item((0, 4), 'paragraph', driver.ORIGINAL_SOURCE_CONFIRMED, 'source'),
                    item((0, 5), 'status', f'Saved company evidence refreshed for {company}.', 'status'),
                ]
                if fault == 'offscreen heading':
                    ready[1]['states'].discard('SHOWING')
                if fault == 'stale action':
                    ready.append(opened)
                if fault == 'missing evidence':
                    ready = [node for node in ready if node['identity'] != 'reason']
                if fault == 'duplicate prepare':
                    ready.append(item((0, 1, 2), 'push button', 'Prepare an open application', 'another'))
                if fault == 'weak prepare':
                    next(node for node in ready if node['identity'] == 'prepare')['states'].discard('ENABLED')
                if fault == 'wrong application':
                    next(node for node in ready if node['identity'] == 'prepare')['path'] = (0, 6)
                if fault == 'history open':
                    ready.append(item((0, 7), 'landmark', 'Saved drafts', 'history'))
                with (patch.object(driver, 'focus', return_value=(opened, before)),
                      patch.object(driver, 'destination_tree', return_value=cues) as observe,
                      patch.object(driver, 'snapshot', return_value=ready) as final,
                      patch.object(driver, 'keyboard'),
                      patch.object(driver.time, 'monotonic', return_value=100)):
                    if fault:
                        with self.assertRaisesRegex(CheckFailure, '^company-draft-company$'):
                            driver.refresh_company_after_draft(app, company)
                    else:
                        driver.refresh_company_after_draft(app, company)
                        observe.assert_called_once()
                        self.assertEqual(observe.call_args.kwargs['deadline'], 115)
                        final.assert_called_once()
                if fault in ('unfocused opener', 'prior heading'):
                    app.key.assert_not_called()
                    observe.assert_not_called()
                    final.assert_not_called()
                else:
                    app.key.assert_called_once_with('Return')
