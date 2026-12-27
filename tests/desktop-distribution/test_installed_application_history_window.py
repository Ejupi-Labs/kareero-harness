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
