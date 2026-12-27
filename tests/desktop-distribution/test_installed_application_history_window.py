"""Bounded controls for installed personal-history ownership and review."""

import unittest
from contextlib import nullcontext
from unittest.mock import Mock, patch

import installed_application_history_window as history


def row(path, role, name='', *, identity=None, states=None):
    return {'path': path, 'role': role, 'name': name, 'text': '',
            'identity': identity if identity is not None else object(),
            'states': set(states if states is not None else {'VISIBLE', 'SHOWING', 'ENABLED', 'SENSITIVE'})}


def items():
    return [row((1, 0), 'list item'), row((1, 0, 0), 'push button', history.opener(2)),
            row((1, 1), 'list item'), row((1, 1, 0), 'push button', history.opener(1))]


def events(count):
    rows = [row((0, 0), 'paragraph', history.PRIVACY)]
    if count == 0:
        return rows + [row((0, 1), 'heading', history.EMPTY), row((0, 2), 'push button', history.APPLY)]
    rows += [row((0, 1), 'heading', history.REPORTED), row((0, 2), 'list')]
    for index, value in enumerate(history.EVENTS[:count]):
        rows += [row((0, 2, index), 'list item'), row((0, 2, index, 0), 'paragraph', value)]
    if count == 1:
        rows.append(row((0, 3), 'push button', history.INTERVIEW))
    return rows


def review(action):
    return [row((0, index), 'paragraph', value) for index, value in enumerate((
        action + ' · Report 1', 'Original destination · ' + history.draft.DESTINATION,
        'Event date · ' + history.UNKNOWN, 'Saving adds your account to this draft on this device. Nothing is sent.',
        'Older versions of Kareero may be unable to open the updated company records.'))] + [
            row((0, 8), 'push button', history.SAVE)]


class FreshReportCompany(unittest.TestCase):
    def follow(self, *, failure=None, malformed=None):
        draft = history.draft
        app = Mock()
        observations = []
        steps = []
        dispatched = []
        focused = None
        clock = [0]
        original = draft.company_heading(draft.ORIGINAL)
        goal = row((0, 0), 'landmark', draft.GOAL)
        goal_tree = [goal, row((0, 0, 0), 'heading', draft.GOAL)]
        shelf = row((0, 1), 'landmark', draft.SHELF_HEADING)
        namesakes = [
            row((0, 1, index), 'push button', draft.company_heading(domain))
            for index, domain in enumerate((draft.ORIGINAL, draft.PEER), 3)
        ]
        shelf_tree = [
            shelf, row((0, 1, 0), 'heading', draft.SHELF_HEADING),
            row((0, 1, 1), 'paragraph', draft.GOAL),
            row((0, 1, 2), 'paragraph', draft.SHELF_READY), *namesakes,
        ]
        company = row((0, 2), 'landmark', draft.COMPANY_REGION)
        company_tree = [
            company, row((0, 2, 0), 'heading', original),
            row((0, 2, 1), 'paragraph', draft.identity_label(draft.ORIGINAL)),
            row((0, 2, 2), 'paragraph', draft.ORIGINAL_SOURCE_CONFIRMED),
        ]
        if malformed == 'peer-missing':
            shelf_tree.remove(namesakes[1])
        elif malformed == 'namesake-duplicate':
            shelf_tree.append(dict(namesakes[0], path=(0, 1, 5), identity=object()))
        elif malformed == 'source-missing':
            company_tree.pop()

        def reach(edge):
            steps.append(edge)
            if edge == failure:
                raise history.CheckFailure('untrusted diagnostic detail')

        def focus(_app, heading, label, *, visit=None, surface=None, inspect_tree=None):
            nonlocal focused
            if heading == 'Today':
                reach('document')
                self.assertIsNotNone(inspect_tree)
                inspect_tree(goal_tree)
                edge = 'open-goal'
                self.assertEqual((visit, surface), ('reader', 'today'))
            else:
                edge = {'Followed companies': 'followed-companies-focus',
                        original: 'original-select', 'Saved drafts': 'saved-drafts-focus'}[label]
            reach(edge)
            focused = label
            button = row((0, 0, 1), 'push button', label)
            return button, [*goal_tree, button]

        def key(symbol):
            self.assertEqual(symbol, 'Return')
            edge = {'Followed companies': 'followed-companies-activate',
                    'Saved drafts': 'saved-drafts-activate'}.get(focused)
            if edge:
                reach(edge)
            dispatched.append(focused)

        def destination(_app, heading, *, visit, surface, deadline=None, opener=None):
            self.assertEqual(visit, 'reader')
            if surface == 'goal-detail':
                reach('goal-heading')
                self.assertEqual(heading, draft.GOAL)
            if surface == 'followed-companies':
                reach('namesakes')
                self.assertEqual((heading, opener[0]), (draft.SHELF_HEADING, goal['identity']))
                self.assertIsNotNone(opener[1])
                if malformed == 'shelf-late':
                    clock[0] = deadline
                return (object() if malformed == 'shelf-replaced' else shelf['identity']), shelf['path']
            if surface == 'company-detail':
                reach('company-source')
                self.assertEqual(heading, original)
                if malformed == 'company-late':
                    clock[0] = deadline
                return company['identity'], company['path']
            return None

        def evidence(_app, heading, stage, reason, *, visit, surface):
            self.assertEqual((heading, stage, reason, visit, surface),
                             (original, 'company', draft.REASON, 'reader', 'private-reason'))
            reach('private-reason')

        app.key.side_effect = key
        expected_fault = failure or {
            'peer-missing': 'namesakes', 'namesake-duplicate': 'namesakes',
            'shelf-replaced': 'namesakes', 'shelf-late': 'namesakes',
            'source-missing': 'company-source', 'company-late': 'company-source',
        }.get(malformed)
        with (patch.object(draft.time, 'monotonic', side_effect=lambda: clock[0]),
              patch.object(draft, 'focus', side_effect=focus),
              patch.object(draft, 'await_destination', side_effect=destination),
              patch.object(draft, 'snapshot', side_effect=lambda _app, **args:
                           shelf_tree if args['surface'] == 'followed-companies' else company_tree),
              patch.object(draft, 'evidence', side_effect=evidence)):
            if expected_fault:
                with self.assertRaises(history.CheckFailure) as refused:
                    with history.stage(history.REPORT_COMPANY, observations.append):
                        history.open_report_company(app)
                self.assertEqual(refused.exception.reason,
                                 'application-history-report-company-opened-' + expected_fault)
            else:
                with history.stage(history.REPORT_COMPANY, observations.append):
                    self.assertEqual(history.open_report_company(app), original)
        return steps, dispatched, observations

    def test_exact_fresh_reader_order_and_first_failure_precede_any_later_key(self):
        edges = history.COMPANY_OPEN_EDGES
        inputs = [
            f'Open goal, {history.draft.GOAL}, Most recent goal',
            'Followed companies', history.draft.company_heading(history.draft.ORIGINAL), 'Saved drafts',
        ]
        steps, keys, observations = self.follow()
        self.assertEqual(steps, list(edges))
        self.assertEqual(keys, inputs)
        self.assertEqual(observations, [history.REPORT_COMPANY])
        key_edges = ('open-goal', 'followed-companies-activate', 'original-select', 'saved-drafts-activate')
        for index, edge in enumerate(edges):
            with self.subTest(edge=edge):
                steps, keys, observations = self.follow(failure=edge)
                self.assertEqual(steps, list(edges[:index + 1]))
                self.assertEqual(keys, [label for at, label in zip(key_edges, inputs, strict=True)
                                        if edges.index(at) < index])
                self.assertFalse(observations)

    def test_an_invalid_original_projection_ends_before_next_input(self):
        for fault, count in (('peer-missing', 2), ('namesake-duplicate', 2), ('shelf-replaced', 2),
                             ('shelf-late', 2), ('source-missing', 3), ('company-late', 3)):
            with self.subTest(fault=fault):
                _, actions, observations = self.follow(malformed=fault)
                self.assertEqual(len(actions), count)
                self.assertFalse(observations)


class ApplicationHistoryWindow(unittest.TestCase):
    def test_both_original_paths_and_wrong_item_are_distinct(self):
        branch = items()
        with (patch.object(history.draft, 'history_matches', return_value=True),
              patch.object(history.draft, 'scope', return_value=branch),
              patch.object(history.draft, 'has_private_material', return_value=False)):
            self.assertEqual(history.original_item(branch, 'company', [], 2),
                             (history.binding(branch[0]), history.binding(branch[1])))
            self.assertEqual(history.original_item(branch, 'company', [], 1),
                             (history.binding(branch[2]), history.binding(branch[3])))
            misplaced = [*branch[:3], dict(branch[3], path=(1, 0, 1))]
            with patch.object(history.draft, 'scope', return_value=misplaced), self.assertRaises(history.CheckFailure):
                history.original_item(misplaced, 'company', [], 1)

    def test_event_order_unknown_dates_and_privacy_are_required(self):
        for count in (0, 1, 2):
            history.event_rows(events(count), count)
        two = events(2)
        for damaged in ([row for row in two if row['name'] != history.PRIVACY],
                        [dict(row, name='Application · 2025-01-01') if row['name'] == history.EVENTS[0] else row for row in two],
                        [dict(row, name=history.EVENTS[1] if row['name'] == history.EVENTS[0] else history.EVENTS[0])
                         if row['name'] in history.EVENTS else row for row in two],
                        [*two, row((0, 2, 2), 'list item')]):
            with self.subTest(damaged=damaged), self.assertRaises(history.CheckFailure):
                history.event_rows(damaged, 2)

    def test_review_requires_unknown_date_destination_and_no_send_notice(self):
        for action in (history.APPLY, history.INTERVIEW):
            rows = review(action)
            history.review(rows, action)
            for index in range(5):
                with self.subTest(action=action, missing=index), self.assertRaises(history.CheckFailure):
                    history.review([entry for n, entry in enumerate(rows) if n != index], action)
            with self.assertRaises(history.CheckFailure):
                history.review([dict(entry, name='Event date · 2025-01-01') if entry['name'].startswith('Event date') else entry
                                for entry in rows], action)

    def test_replaced_history_owner_is_refused_before_any_action(self):
        app = Mock()
        report = history.Report(app, 'company', [{'filename': 'one'}, {'filename': 'two'}], 1)
        anchor = row((0, 0), 'heading', history.TITLE)
        active = row((0, 1), 'heading', history.EMPTY)
        owner = row((0,), 'region', history.TITLE)
        report.owner = (history.binding(owner), history.binding(anchor))
        replaced = dict(owner, identity=object())
        with (patch.object(history.draft, 'scope', return_value=[replaced, anchor, active]),
              patch.object(history.draft, 'named_region', return_value=replaced),
              patch.object(history, 'check_screen')):
            with self.assertRaises(history.CheckFailure):
                report.verify([], history.EMPTY, lambda _: None)
        app.key.assert_not_called()

    def test_target_change_or_lost_focus_never_activates(self):
        app = Mock()
        target = row((1, 0), 'push button', history.APPLY,
                     states={'VISIBLE', 'SHOWING', 'ENABLED', 'SENSITIVE', 'FOCUSABLE', 'FOCUSED'})
        report = history.Report(app, 'company', [], 1)
        for changed in ('identity', 'focus'):
            app.reset_mock()
            replacement = dict(target, identity=object()) if changed == 'identity' else dict(target, states=target['states'] - {'FOCUSED'})
            with (patch.object(report, 'verify'), patch.object(history.draft, 'focus', return_value=(target, [])),
                  patch.object(history.draft, 'snapshot', return_value=[replacement]),
                  patch.object(history.draft, 'scope', return_value=[replacement]),
                  patch.object(history.draft, 'keyboard')):
                with self.assertRaises(history.CheckFailure):
                    report.activate(history.EMPTY, lambda _: None, history.APPLY)
            app.key.assert_not_called()

    def test_failed_stage_has_exact_reason_and_no_later_action(self):
        for index, failed in enumerate(history.WRITE_STEPS):
            observations, actions = [], []
            with self.subTest(failed=failed):
                with self.assertRaises(history.CheckFailure) as error:
                    for step in history.WRITE_STEPS:
                        with history.stage(step, observations.append):
                            actions.append(step)
                            if step == failed:
                                raise history.CheckFailure('private synthetic details')
                self.assertEqual(error.exception.reason, 'application-history-' + failed)
                self.assertEqual(actions, list(history.WRITE_STEPS[:index + 1]))
                self.assertEqual(observations, list(history.WRITE_STEPS[:index]))

    def test_original_empty_open_classifies_the_first_failed_boundary_without_replaying(self):
        for fault in ('bind', 'focus', 'activate', 'read', None):
            with self.subTest(fault=fault):
                rows = items()
                target = rows[-1]
                target['states'].update(('FOCUSABLE', 'FOCUSED'))
                app = Mock()
                observations, edges = [], []
                report = history.Report(app, 'company', [], 1)

                def visit(edge, result=None):
                    edges.append(edge)
                    if fault == edge:
                        raise history.CheckFailure('unreported private fixture details')
                    return result

                app.key.side_effect = lambda key: visit('activate') if key == 'Return' else self.fail(key)
                with (patch.object(history.draft, 'wait', side_effect=lambda _app, available, _stage:
                                   visit('bind', available(rows))),
                      patch.object(history.draft, 'present', return_value=True),
                      patch.object(history.draft, 'history_matches', return_value=True),
                      patch.object(history.draft, 'scope', return_value=rows),
                      patch.object(history.draft, 'has_private_material', return_value=False),
                      patch.object(history.draft, 'focus', side_effect=lambda *_args, **_kwargs:
                                   visit('focus', (target, rows))),
                      patch.object(history.draft, 'snapshot', return_value=rows),
                      patch.object(history.draft, 'keyboard'),
                      patch.object(report, 'confirm', side_effect=lambda count: visit('read', count))):
                    stage = history.stage('original-draft-empty', observations.append)
                    if fault is None:
                        with stage:
                            report.open(0, diagnose_original=True)
                    else:
                        with self.assertRaisesRegex(history.CheckFailure, (
                            '^application-history-original-draft-empty-' + fault + '$'
                        )), stage:
                            report.open(0, diagnose_original=True)

                order = ['bind', 'focus', 'activate', 'read']
                expected = order if fault is None else order[:order.index(fault) + 1]
                self.assertEqual(edges, expected)
                self.assertEqual(app.key.call_count, int('activate' in expected))
                self.assertEqual(observations, ['original-draft-empty'] if fault is None else [])

    def test_original_empty_diagnostics_do_not_qualify_the_newer_or_read_only_open(self):
        app = Mock()
        fault = history.CheckFailure('unreported private fixture details')
        for revision, step, count in ((2, 'newer-draft-empty', 0), (1, 'original-report-reopened', 2)):
            with self.subTest(step=step):
                report = history.Report(app, 'company', [], revision)
                observed = Mock()
                with (patch.object(history.draft, 'wait', side_effect=fault),
                      self.assertRaisesRegex(history.CheckFailure, '^application-history-' + step + '$'),
                      history.stage(step, observed)):
                    report.open(count)
                app.key.assert_not_called()
                observed.assert_not_called()

    def test_read_only_reopen_uses_original_then_newer_once_and_stops_on_failure(self):
        app = Mock(); calls, observed = [], []
        class FakeReport:
            def __init__(self, _app, _company, _docs, revision): self.revision = revision
            def open(self, count): calls.append(('open', self.revision, count))
            def back(self, count): calls.append(('back', self.revision, count))
        with patch.object(history.draft, 'exact_inventory', return_value=nullcontext()), patch.object(history, 'Report', FakeReport):
            history.read_history(app, 'company', [], observed.append)
        self.assertEqual(calls, [('open', 1, 2), ('back', 1, 2), ('open', 2, 0), ('back', 2, 0)])
        self.assertEqual(observed, list(history.READ_STEPS))


class OriginalEmptyReadDiagnostics(unittest.TestCase):
    def test_existing_panel_revision_and_report_guards_keep_first_failure(self):
        panel = [row((0,), 'region', history.TITLE), row((0, 0), 'heading', history.TITLE),
                 row((0, 1), 'heading', history.EMPTY)]
        fault = history.CheckFailure('private details')
        for boundary in ('panel', 'revision', 'report', None):
            with self.subTest(boundary=boundary):
                report = history.Report(Mock(), 'company', [{'filename': 'one'}, {'filename': 'two'}], 1)
                report.original_read_diagnostic = True
                def prove(_):
                    if boundary == 'report':
                        raise fault
                with (patch.object(history.draft, 'scope', side_effect=fault if boundary == 'panel' else None,
                                   return_value=panel),
                      patch.object(history.draft, 'named_region', return_value=panel[0]),
                      patch.object(history, 'check_screen', side_effect=fault if boundary == 'revision' else None)):
                    if boundary is None:
                        self.assertIs(report.verify([], history.EMPTY, prove), panel[2])
                    else:
                        with self.assertRaises(history.CheckFailure) as error:
                            report.verify([], history.EMPTY, prove)
                        self.assertEqual(error.exception.reason, 'application-history-original-draft-empty-read-' + boundary)

    def test_acquisition_focus_visibility_and_stability_do_not_retry(self):
        target = row((0, 1), 'heading', history.EMPTY,
                     states={'VISIBLE', 'SHOWING', 'ENABLED', 'SENSITIVE', 'FOCUSABLE', 'FOCUSED'})
        next_target = dict(target, identity=object())
        tree = [target]
        for boundary in ('acquisition', 'focus', 'visibility', 'stability', 'keyboard', None):
            with self.subTest(boundary=boundary):
                app = Mock()
                if boundary == 'visibility':
                    app.visible.side_effect = history.CheckFailure('private detail')
                report = history.Report(app, 'company', [{'filename': 'one'}, {'filename': 'two'}], 1)
                report.original_read_diagnostic = True
                fault = history.CheckFailure('private detail')
                wait = Mock(side_effect=(fault if boundary == 'acquisition'
                                         else lambda _app, ready, _stage: ready(tree)))
                verify = Mock(side_effect=[target, next_target] if boundary == 'stability' else None,
                              return_value=target)
                focus = Mock(side_effect=fault if boundary == 'focus' else None)
                keyboard = Mock(side_effect=fault if boundary == 'keyboard' else None)
                snapshot = Mock(return_value=tree)
                with (patch.object(history.draft, 'wait', wait), patch.object(report, 'verify', verify),
                      patch.object(history.draft, 'require_note_focus', focus),
                      patch.object(history.draft, 'keyboard', keyboard), patch.object(history.draft, 'snapshot', snapshot)):
                    if boundary is None:
                        report.see(history.EMPTY, lambda _: None)
                    else:
                        with self.assertRaises(history.CheckFailure) as error:
                            report.see(history.EMPTY, lambda _: None)
                        expected = 'read' if boundary == 'keyboard' else 'read-' + boundary
                        self.assertEqual(error.exception.reason, 'application-history-original-draft-empty-' + expected)
                wait.assert_called_once()
                self.assertEqual(snapshot.call_count, int(boundary in ('stability', None)))
                app.key.assert_not_called()

    def test_newer_revision_or_later_read_never_receives_detail(self):
        fault = history.CheckFailure('private detail')
        for revision, step, count in ((2, 'newer-draft-empty', 0), (1, 'original-report-reopened', 2)):
            with self.subTest(revision=revision, count=count):
                report = history.Report(Mock(), 'company', [{'filename': 'one'}, {'filename': 'two'}], revision)
                observed = Mock()
                with (patch.object(history.draft, 'wait', side_effect=fault),
                      self.assertRaises(history.CheckFailure) as error,
                      history.stage(step, observed)):
                    report.see(history.EMPTY, lambda _: None)
                self.assertEqual(error.exception.reason, 'application-history-' + step)
                observed.assert_not_called()
