"""Reject forged, mixed or incomplete evidence without a renderer."""
from copy import deepcopy
from hashlib import sha256
import io
from pathlib import Path
import tempfile
import unittest
from unittest.mock import Mock, patch

from PIL import Image

import frames
import receipt
from test_visit import calls, gesture
from test_window import geometry, measurement
import visit
import window


def observation(product='before', source='campaign', appearance='light'):
    inventory = window.SUBJECTS[product][2]
    width, height = window.SIZES[appearance]
    raw = io.BytesIO()
    canvas = Image.new('RGB', (width, height), (42, 84, 126))
    canvas.putpixel((10, 10), (0, 0, 0))
    canvas.save(raw, 'PNG')
    image = frames.clean(raw.getvalue(), width, height)
    images = {}
    canvas.putpixel((50, 165), (255, 255, 255))
    raw = io.BytesIO()
    canvas.save(raw, 'PNG')
    settled = frames.clean(raw.getvalue(), width, height)
    rows, inputs = [], []
    ids = {role: n + 2 for n, role in enumerate(visit.CONTROLS)}
    active = ['other', 1]

    def move(to):
        nonlocal active
        want = [to, ids[to]]
        if active != want:
            inputs.append(gesture('Tab', active, want))
            active = want

    def snapshot(name):
        focus = visit.FRAME_FOCUS[name]
        move(focus)
        expected = visit.expected_frame_facts(name, product, source)
        data = geometry(appearance, focus)
        clip = data[focus]['clip']
        if expected['letter']:
            for key in ('language', 'kind', 'first', 'second', 'review', 'back'):
                data[key] = data[key] or measurement([1800, 5000, 13000, 7000], clip, edge=False)
        if expected['description']:
            data['check'] = data['check'] or measurement([1800, 5000, 13000, 7000], clip, edge=False)
            data['description'] = measurement([1800, 8000, 13000, 9500], clip, edge=False)
        if expected['status'] not in (None, 'ready'):
            data['status'] = measurement([1800, 10000, 13000, 12000], clip, edge=False)
        details = {**expected, 'main': 55, 'focused': ids[focus], 'inputCount': len(inputs),
                   'form': 80 if expected['letter'] else 0,
                   'reviewId': ids['review'] if expected['letter'] else 0,
                   'descriptionId': 92 if expected['description'] else 0,
                   'statusId': (93 if name == 'changed' else 91) if expected['description'] else 0,
                   'check': {'id': ids['check'], 'disabled': False, 'held': name in (
                       'choices', 'unavailable', 'fact-required', 'checking', 'retry-checking', 'changed')}
                   if expected['description'] else None}
        images[name] = settled if name in ('checked', 'adjust') else image
        rows.append({'name': name, 'focus': focus, 'measurements': data, 'facts': details,
                     'layout': window.layout(data, focus), 'sha256': sha256(images[name]).hexdigest()})

    check_count = 0
    selected = 0
    for key, label in visit.expected_actions(product, source, appearance):
        if label == 'goal':
            snapshot('today')
        elif label == 'role':
            snapshot('role')
        elif label == 'prepare':
            snapshot('adopted')
        elif label == 'check':
            if check_count:
                snapshot('corrected')
            snapshot('retry-action' if check_count else 'action')
        move(label)
        successor = ['prepare', ids['prepare']] if label == 'back' else active
        inputs.append(gesture(key, active, successor, source, selected))
        active = successor
        if key == 'Home':
            snapshot('choices')
            if product == 'current':
                snapshot('unavailable')
        if label == 'language' and key == ('shift+h' if source == 'panta' else 't') and product == 'current':
            snapshot('fact-required')
        if key == 'space':
            if selected == 0:
                snapshot('selected')
            selected += 1
        if label == 'check':
            snapshot('retry-checking' if check_count else 'checking')
            check_count += 1
            snapshot('adjust' if check_count == 1 and source == 'panta' else 'checked')
            if key == 'primary':
                review = ['review', ids['review']]
                inputs.append(gesture('shift+Tab', active, review))
                active = review
        if key == 'BackSpace':
            snapshot('changed')
        if label == 'back':
            snapshot('returned')
    return {'schema': 'letter-source-window-v1', 'product': product, 'appearance': appearance, 'scope': source,
            'outcome': 'observed', 'viewport': {'width': width, 'height': height},
            'dark': appearance == 'doubled-dark', 'defaultFont': visit.FONTS[appearance],
            'versions': {'gtk': '3.24.0', 'webkit': '2.48.0'}, 'inventory': inventory,
            'served': inventory, 'requests': ['index.html', *sorted(set(inventory) - {'index.html'})],
            'frames': rows, 'keyCount': sum(row['key'] != 'primary' for row in inputs),
            'ledger': {'calls': calls(product, source), 'keys': inputs}}, images


def write_case(folder, report, image):
    (folder / 'status').write_bytes(window.json_line({'phase': 'finished', 'reason': 'success'}))
    (folder / 'result.json').write_bytes(window.json_line(report))
    for record in report['frames']:
        (folder / (record['name'] + '.png')).write_bytes(image[record['name']])


class ReceiptTests(unittest.TestCase):
    def setUp(self):
        revision, tree, _ = window.SUBJECTS['current']
        fixture = {**window.SUBJECTS['before'][2], 'index.html': sha256(b'fixture').hexdigest()}
        pins = patch.dict(window.SUBJECTS, current=(revision, tree, fixture))
        pins.start()
        self.addCleanup(pins.stop)

    def test_only_initial_today_can_wait_for_paint_under_one_deadline(self):
        report, images = observation('current', 'campaign', 'doubled-dark')
        today, role = report['frames'][:2]
        good = today['measurements']
        moved = deepcopy(good)
        moved['scroll'][5] += 64

        def capture(row, samples, failure=None):
            ui = object.__new__(window.Window)
            ui.product, ui.source, ui.appearance = 'current', 'campaign', 'doubled-dark'
            ui.frame_names = visit.frame_names(ui.product, ui.source)
            ui.frames = [] if row is today else [today]
            ui.width, ui.height = window.SIZES[ui.appearance]
            ui.owner, ui.settings, ui.output, ui.webkit = Mock(), Mock(), Mock(), Mock()
            surface = Mock()
            surface.get_width.return_value, surface.get_height.return_value = ui.width, ui.height
            surface.write_to_png.side_effect = lambda out: out.write(images['today'])
            ui.async_result = Mock(return_value=surface)
            observe = Mock(side_effect=samples)

            def bounded(condition, reason, seconds):
                self.assertEqual((reason, seconds), ('snapshot-viewport-changed', 2))
                for _ in samples:
                    if result := condition():
                        return result
                raise window.Refused(reason)

            ui.until = Mock(side_effect=bounded)
            args = row['name'], row['focus'], observe, row['facts']
            if failure:
                with self.assertRaisesRegex(window.Refused, failure):
                    ui.frame(*args)
                ui.output.put.assert_not_called()
            else:
                ui.frame(*args)
                self.assertEqual(ui.frames[-1]['measurements'], good)
                ui.output.put.assert_called_once()
            ui.until.assert_called_once()
            self.assertEqual(observe.call_count, len(samples))
            return [call.kwargs['after_capture'] for call in observe.call_args_list]

        for start in ([], [[0, good], [0, moved]]):
            self.assertEqual(capture(today, start + [[1, good], [2, good], [2, good]]),
                             [False] * (len(start) + 2) + [True])
        self.assertEqual(capture(today, [[0, good], [1, good], [1, good], [2, moved], [3, good], [4, good], [5, good]]),
                         [False] * 6 + [True])
        for samples in ([[0, good]], [[0, good], [1, good]]):
            self.assertNotIn(True, capture(today, samples, 'snapshot-viewport-changed'))
        for samples in ([[0, None]], [[0, dict(good, goal=None)]], [[False, good]], [[-1, good]],
                        [[1, good], [0, good]], [[2, good], [1, good]], [[1, good], [2, good], [0, good]]):
            capture(today, samples, 'geometry')
        capture(role, [[0, role['measurements']]], 'geometry')
        capture(today, [[0, good], [1, good], [2, good], [3, moved]], 'snapshot-viewport-changed')
        for reason in ('target', 'trace', 'ownership'):
            capture(today, [[0, good], window.Refused(reason)], reason)

    def test_exact_files_geometry_and_receipt_for_all_eight_cases(self):
        for product in visit.PRODUCTS:
            for source in visit.SOURCES:
                for appearance in visit.FONTS:
                    with self.subTest(product=product, source=source, appearance=appearance), tempfile.TemporaryDirectory() as path:
                        report, image = observation(product, source, appearance)
                        folder = Path(path)
                        write_case(folder, report, image)
                        verified, images = receipt.read_case(folder, product, appearance, source)
                        self.assertEqual(verified, report)
                        self.assertEqual(set(images) | {'status', 'result.json'}, receipt.files_for(product, source))

    def test_crossed_source_wrong_count_changed_custody_and_automatic_action_refused(self):
        report, _ = observation('current', 'panta', 'doubled-dark')
        for fault in ('scope', 'inventory', 'count', 'status', 'focus', 'selection', 'old-status', 'reply-moved', 'input'):
            with self.subTest(fault=fault), self.assertRaises(receipt.ReceiptError):
                alternative = deepcopy(report)
                records = {row['name']: row for row in alternative['frames']}
                if fault == 'scope': alternative['scope'] = 'campaign'
                if fault == 'inventory': alternative['inventory'] = window.SUBJECTS['before'][2]
                if fault == 'count': records['checked']['facts']['bytes'] = 69
                if fault == 'status': records['adjust']['facts']['status'] = 'checked-69'
                if fault == 'focus': records['retry-checking']['facts']['focused'] += 1
                if fault == 'selection': records['checked']['facts']['selected'] = [True, False]
                if fault == 'old-status': records['changed']['facts']['statusId'] = records['checked']['facts']['statusId']
                if fault == 'reply-moved': records['checked']['measurements']['scroll'][5] += 1
                if fault == 'input': alternative['ledger']['calls'] += [visit.REVIEW]
                receipt.checked_report(alternative, 'current', 'doubled-dark', 'panta')

    def test_clipped_pending_answer_stops_even_when_other_content_is_exact(self):
        report, _ = observation('current', 'campaign', 'light')
        row = next(frame for frame in report['frames'] if frame['name'] == 'checking')
        row['measurements']['status']['clip'][3] = 100
        row['layout'] = window.layout(row['measurements'], row['focus'])
        self.assertFalse(row['layout']['statusWhole'])
        with self.assertRaises(receipt.ReceiptError):
            receipt.checked_report(report, 'current', 'light', 'campaign')

    def test_require_the_whole_hint_explanation_progress_and_answer_on_each_check(self):
        report, _ = observation('current', 'panta', 'doubled-dark')
        for original in report['frames']:
            if original['focus'] != 'check':
                continue
            name = original['name']
            fields = ['check']
            if name in ('unavailable', 'fact-required', 'action', 'corrected', 'retry-action'):
                fields.append('description')
            if name not in ('action', 'corrected', 'retry-action'):
                fields.append('status')
            for field in fields:
                for fault in ('obstructed', 'line', 'lost-probe', 'clip', 'box', 'viewport'):
                    attempt = deepcopy(report)
                    row = next(r for r in attempt['frames'] if r['name'] == name)
                    item = row['measurements'][field]
                    if fault == 'obstructed':
                        item['rectangleHits'][4] = item['paintedHits'][4] = item['unobscured'] = False
                    if fault == 'line': item['lineHits'][0] = False
                    if fault == 'lost-probe': item['lineHits'] = []
                    if fault == 'clip': item['clip'][3] = item['box'][3] - 1
                    if fault == 'box': item['lines'][0][3] += 1
                    if fault == 'viewport': item['box'][3] = item['clip'][3] = 481 * 64
                    row['layout'] = window.layout(row['measurements'], 'check')
                    with self.subTest(name=name, field=field, fault=fault), self.assertRaises(receipt.ReceiptError):
                        receipt.checked_report(attempt, 'current', 'doubled-dark', 'panta')

    def test_only_activation_can_move_the_view_and_progress_must_change(self):
        for scope, held, result in (('campaign','checking','checked'), ('panta','checking','adjust'),
                                    ('panta','retry-checking','checked')):
            report, _ = observation('current', scope)
            records = {row['name']:row for row in report['frames']}
            for key in (held, result):
                records[key]['measurements']['scroll'][5] = 64
                records[key]['measurements']['description']['lineHits'][0] = False
            self.assertEqual(receipt.checked_report(report, 'current', 'light', scope), (960,700))
            for fault in ('same-image', 'delayed-scroll', 'nested-scroll', 'no-ring', 'changed-notice'):
                attempt = deepcopy(report)
                settled = next(row for row in attempt['frames'] if row['name'] == result)
                data = settled['measurements']
                if fault == 'same-image': settled['sha256'] = records[held]['sha256']
                if fault == 'delayed-scroll': data['scroll'][5] += 1
                if fault == 'nested-scroll': data['status']['scroll'] = [[120,120,100,200,0,10]]
                if fault == 'no-ring': data['check']['outline'] = [0,0]
                if fault == 'changed-notice': settled['facts']['descriptionId'] += 10
                settled['layout'] = window.layout(data,'check')
                with self.subTest(scope=scope, result=result, fault=fault), self.assertRaises(receipt.ReceiptError):
                    receipt.checked_report(attempt, 'current', 'light', scope)

    def test_matching_canonical_images_refused_even_with_a_recomputed_digest(self):
        report, images = observation('current', 'campaign')
        images['checked'] = images['checking']
        next(row for row in report['frames'] if row['name'] == 'checked')['sha256'] = sha256(images['checked']).hexdigest()
        with tempfile.TemporaryDirectory() as path:
            folder = Path(path)
            write_case(folder, report, images)
            with self.assertRaises(receipt.ReceiptError):
                receipt.read_case(folder, 'current', 'light', 'campaign')

    def test_missing_extra_and_altered_frames_are_unconfirmed(self):
        with tempfile.TemporaryDirectory() as path:
            folder = Path(path)
            report, image = observation()
            write_case(folder, report, image)
            image = image['today']
            name = folder / 'today.png'
            name.write_bytes(image + b'altered')
            with self.assertRaises(receipt.ReceiptError):
                receipt.read_case(folder, 'before', 'light', 'campaign')
            name.unlink()
            with self.assertRaises(receipt.ReceiptError):
                receipt.read_case(folder, 'before', 'light', 'campaign')
            name.write_bytes(image)
            (folder / 'extra.png').write_bytes(image)
            with self.assertRaises(receipt.ReceiptError):
                receipt.read_case(folder, 'before', 'light', 'campaign')

    def test_retired_partial_is_bound_to_the_case_and_never_accepted_as_complete(self):
        report, image = observation('current', 'panta', 'doubled-dark')
        with tempfile.TemporaryDirectory() as path:
            folder = Path(path)
            stopped = {'phase': 'checking', 'reason': 'snapshot-image'}
            (folder / 'status').write_bytes(window.json_line(stopped))
            prefix = {key: report[key] for key in ('product', 'appearance', 'scope', 'inventory', 'served', 'requests')}
            rows = report['frames'][:8]
            last = rows[-1]['facts']
            prefix.update(**stopped, frames=rows, ledger={
                'calls': report['ledger']['calls'][:last['callCount']],
                'keys': report['ledger']['keys'][:last['inputCount']]})
            for row in rows:
                (folder / (row['name'] + '.png')).write_bytes(image[row['name']])
            data = folder / 'partial.json'
            data.write_bytes(window.json_line(prefix))
            checked, images = receipt.read_partial(folder, 'current', 'doubled-dark', 'panta')
            self.assertEqual(checked, prefix)
            self.assertEqual(len(images), len(rows))
            with self.assertRaises(receipt.ReceiptError):
                receipt.read_case(folder, 'current', 'doubled-dark', 'panta')
            with self.assertRaises(receipt.ReceiptError):
                receipt.read_partial(folder, 'current', 'doubled-dark', 'campaign')
            for fault in ({'reason': 'unexpected'}, {'phase': 'finished'}, {'extra': 'untrusted'},
                          {'requests': ['index.html']}, {'frames': rows[1:]}):
                data.write_bytes(window.json_line({**prefix, **fault}))
                with self.assertRaises(receipt.ReceiptError):
                    receipt.read_partial(folder, 'current', 'doubled-dark', 'panta')

    def test_first_reverse_step_requires_the_original_review(self):
        for source in visit.SOURCES:
            case, _ = observation('current', source, 'doubled-dark')
            keys = case['ledger']['keys']
            positions = [n + 1 for n, step in enumerate(keys) if step['key'] == 'primary']
            self.assertEqual(len(positions), visit.pointer_count('current', source, 'doubled-dark'))
            for index in positions:
                before, after = keys[index]['before'], keys[index]['after']
                self.assertEqual((keys[index]['key'], after[0]), ('shift+Tab', 'review'))
                for fault in ('stationary', 'skip', 'replacement', 'activate', 'second', 'release', 'forward'):
                    changed = deepcopy(case)
                    rows = changed['ledger']['keys']
                    target = {'stationary': before, 'skip': ['first', 800],
                              'replacement': ['review', 801]}.get(fault, after)
                    key = {'activate': 'Return', 'forward': 'Tab'}.get(fault, 'shift+Tab')
                    rows[index] = gesture(key, before, target)
                    following = rows[index + 1]
                    rows[index + 1] = gesture(following['key'], target, following['after'])
                    if fault == 'release':
                        rows[index]['native'] = False
                    if fault == 'second':
                        rows[index]['events'] += deepcopy(rows[index]['events'])
                    if fault == 'replacement':
                        # A consistent trace with the right label must still match the original frame.
                        self.assertTrue(visit.valid_gestures(rows, 'current', source, 'doubled-dark'))
                    with self.subTest(source=source, index=index, fault=fault), self.assertRaises(receipt.ReceiptError):
                        receipt.checked_report(changed, 'current', 'doubled-dark', source)

    def test_replaced_review_stops_before_a_return_gesture(self):
        from unittest.mock import Mock
        ui = Mock(appearance='doubled-dark', require=window.require)
        journey = visit.Journey(ui, 'current', 'panta')
        owner = ['check', 7]
        journey.gestures = [gesture('primary', owner, owner)]
        state = {'focus': 'check', 'focused': 7, 'controls': {
            'check': {'id': 7, 'disabled': False, 'held': False},
            'review': {'id': 8, 'disabled': False, 'held': False}}}
        changed = deepcopy(state)
        changed['controls']['review']['id'] = 9
        journey.send = Mock()
        for phases in ((changed, state, state), (state, changed, state), (state, state, changed)):
            with self.assertRaises(window.Refused):
                journey.return_from_check(*phases)
        journey.send.assert_not_called()
        journey.return_from_check(state, state, state)
        journey.send.assert_called_once_with('shift+Tab', state, allow=('review',))

    def test_stationary_after_direct_review_is_a_later_stop(self):
        from unittest.mock import Mock
        journey = visit.Journey(Mock(appearance='doubled-dark', require=window.require), 'current', 'campaign')
        check, review = ['check', 7], ['review', 8]
        journey.gestures = [gesture('primary', check, check), gesture('shift+Tab', check, review)]
        with self.assertRaisesRegex(window.Refused, '^later-stationary$'):
            journey.commit(gesture('shift+Tab', review, review), 11, [])
        self.assertEqual(len(journey.gestures), 2)

    def test_rejected_reverse_keeps_the_verified_primary_and_answer_only(self):
        from unittest.mock import Mock
        for scope in visit.SOURCES:
            report, images = observation('current', scope, 'doubled-dark')
            panta = scope == 'panta'
            answer = 'adjust' if panta else 'checked'
            rows = report['frames'][:visit.frame_names('current', scope).index(answer) + 1]
            last = rows[-1]['facts']
            actions = report['ledger']['keys'][:last['inputCount']]
            calls_seen = report['ledger']['calls'][:last['callCount']]
            ui = Mock(appearance='doubled-dark', require=window.require)
            journey = visit.Journey(ui, 'current', scope)
            for step in actions:
                count = visit.call_limit([*journey.gestures, step], scope)
                journey.commit(step, journey.offset + len(step['events']), calls_seen[:count])
            self.assertEqual(journey.gestures[-1]['key'], 'primary')
            saved = deepcopy((journey.gestures, journey.offset, journey.calls))
            owner = actions[-1]['after']
            for fault, reason in [('stationary', 'stationary'), ('crossed', 'continuity'), ('extra-call', 'call'),
                                  ('lost-focus', 'continuity'), ('count', 'trace'), ('changed-call', 'call')]:
                step = gesture('shift+Tab', owner, owner if fault == 'stationary' else ['review', 20])
                proposed = calls_seen.copy()
                if fault == 'crossed': step['before'] = ['check', 999]
                if fault == 'extra-call': proposed.append(visit.REVIEW if panta else 'list_career_documents')
                if fault == 'changed-call': proposed[3], proposed[4] = proposed[4], proposed[3]
                if fault == 'lost-focus': step['events'][1]['focused'] = False
                with self.subTest(fault=fault), self.assertRaisesRegex(window.Refused, reason):
                    journey.commit(step, saved[1] + (3 if fault == 'count' else 4), proposed)
                self.assertEqual((journey.gestures, journey.offset, journey.calls), saved)
            with self.assertRaisesRegex(window.Refused, 'continuity'):
                journey.send('shift+Tab', {'focus': 'check', 'focused': 999})
            ui.key.assert_not_called()
            with tempfile.TemporaryDirectory() as path:
                folder = Path(path)
                stopped = {'phase': 'correction' if panta else 'language',
                           'reason': 'first-stationary-mouse-cancelled-tab-uncancelled-still'}
                (folder / 'status').write_bytes(window.json_line(stopped))
                data = folder / 'partial.json'
                prefix = {key: report[key] for key in ('product', 'appearance', 'scope', 'inventory', 'served', 'requests')}
                prefix.update(**stopped, frames=rows, ledger={'calls': journey.calls, 'keys': journey.gestures})
                for row in rows:
                    (folder / (row['name'] + '.png')).write_bytes(images[row['name']])
                data.write_bytes(window.json_line(prefix))
                verified, kept = receipt.read_partial(folder, 'current', 'doubled-dark', scope)
                self.assertIn(answer + '.png', kept)
                self.assertEqual(verified, prefix)
                with self.assertRaises(receipt.ReceiptError):
                    receipt.read_case(folder, 'current', 'doubled-dark', scope)
                for fault in ('click', 'identity', 'contact', 'moved', 'call', 'focus', 'skipped'):
                    bad = deepcopy(prefix)
                    event = bad['ledger']['keys'][-1]
                    if fault == 'click':
                        event['point'][0] += 1
                        for edge in event['events']:
                            edge['clientX'] += 1
                    if fault == 'identity': bad['frames'][-1]['facts']['statusId'] += 10
                    if fault == 'contact': bad['frames'][-2]['facts']['descriptionId'] += 10
                    if fault == 'moved': event['toBox'][1] += 1
                    if fault == 'call': bad['ledger']['calls'].append(visit.REVIEW if panta else 'list_career_documents')
                    if fault == 'focus': event['events'][-1]['controlFocus'] = False
                    if fault == 'skipped': bad['frames'].pop(-2)
                    data.write_bytes(window.json_line(bad))
                    with self.subTest(fault=fault), self.assertRaises(receipt.ReceiptError):
                        receipt.read_partial(folder, 'current', 'doubled-dark', scope)

    def test_rejects_late_or_crossed_input_automatic_check_and_unobserved_requests(self):
        report, _ = observation('current', 'campaign', 'light')
        for change in ('late', 'main', 'target', 'call', 'review', 'automatic', 'unserved', 'outside', 'extra-frame'):
            alternative = deepcopy(report)
            rows = {row['name']: row for row in alternative['frames']}
            ledger = alternative['ledger']
            index = rows['action']['facts']['inputCount']
            if change == 'late':
                ledger['keys'].append(gesture('Tab', ledger['keys'][-1]['after'], ['other', 999]))
                alternative['keyCount'] += 1
            if change == 'main': rows['selected']['facts']['main'] += 1
            if change == 'target': ledger['keys'][index]['fromBox'][1] += 1
            if change == 'call': rows['action']['facts']['callCount'] += 1
            if change == 'review': rows['selected']['facts']['reviewAvailable'] = False
            if change == 'automatic': rows['checking']['facts']['inputCount'] -= 1
            if change == 'unserved': alternative['requests'].pop()
            if change == 'outside': alternative['requests'].append('other')
            if change == 'extra-frame': alternative['frames'].append(rows['returned'])
            with self.subTest(change=change), self.assertRaises(receipt.ReceiptError):
                receipt.checked_report(alternative, 'current', 'light', 'campaign')

    def test_deletion_requires_native_end_and_the_exact_unchanged_collapsed_language(self):
        for source in visit.SOURCES:
            report, _ = observation('current', source)
            for fault in ('missing', 'wrong-key', 'selected', 'moved', 'changed', 'reselected', 'removed-all'):
                alternative = deepcopy(report)
                keys = alternative['ledger']['keys']
                index = next(i for i, row in enumerate(keys) if row['key'] == 'End')
                end, erase = keys[index:index + 2]
                if fault == 'missing':
                    keys.pop(index)
                    alternative['keyCount'] -= 1
                if fault == 'wrong-key': end['events'][1]['code'] = 'Home'
                if fault == 'selected': end['edit'][1][1][0] = 0
                if fault == 'moved': end['edit'][1][1] = [1, 1]
                if fault == 'changed': end['edit'][1][0] = 'fr'
                if fault == 'reselected': erase['edit'][0][1][0] = 0
                if fault == 'removed-all': erase['edit'][1] = ['', [0, 0]]
                with self.subTest(source=source, fault=fault), self.assertRaises(receipt.ReceiptError):
                    receipt.checked_report(alternative, 'current', 'light', source)

    def test_space_requires_complete_original_hits_and_matching_correction(self):
        original, _ = observation('current', 'panta')
        for position in range(3):
            for fault in ('prior', 'result', 'missing', 'owner', 'corner', 'edge', 'center', 'moved', 'clip', 'text'):
                report = deepcopy(original)
                row = [k for k in report['ledger']['keys'] if k['key'] == 'space'][position]
                fact = row['fact']
                sample = fact['sample']
                if fault in ('prior', 'result'): fact[fault] = [True, True]
                if fault == 'missing': del sample['rectangleHits']
                if fault == 'owner': row['events'][-1]['identity'] += 1
                if fault in ('corner', 'edge', 'center'):
                    sample['paintedHits'][{'corner': 0, 'edge': 1, 'center': 4}[fault]] = False
                    sample['unobscured'] = False
                if fault == 'moved': sample['box'][0] += 1
                if fault == 'clip': sample['clip'][1] = 5001
                if fault == 'text': sample['lines'][0][2] = 20001
                with self.subTest(position=position, fault=fault), self.assertRaises(receipt.ReceiptError):
                    receipt.checked_report(report, 'current', 'light', 'panta')

    def test_closed_refusal_requires_the_correct_phase(self):
        with tempfile.TemporaryDirectory() as path:
            root = Path(path)
            for phase, reason, expected in (('load-first-asset', 'pending', 'unconfirmed'),
                                             ('load-first-asset', 'private', 'unconfirmed'),
                                             ('selection', 'fact-clip', 'selection-fact-clip'),
                                             ('correction', 'fact-events', 'correction-fact-events'),
                                             ('language', 'fact-owner', 'unconfirmed'),
                                             ('checked', 'snapshot-image', 'checked-snapshot-image')):
                (root / 'status').write_bytes(window.json_line({'phase': phase, 'reason': reason}))
                self.assertEqual(receipt.viewer_stop(root, receipt.VIEWER_REFUSAL), expected)
            (root / 'status').write_bytes(window.json_line({'phase': 'load-first-asset', 'reason': 'pending'}))
            self.assertEqual(receipt.viewer_stop(root, 53), 'load-first-asset-viewer-segmentation')


if __name__ == '__main__':
    unittest.main()
