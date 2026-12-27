"""Inert checks of the journey's input guards and closed sequence."""
import unittest
import json
import subprocess

from visit import (FRAMES, VERSION_STEPS, OUTCOMES, MOTIVATIONS, WARNING, WARNING_SELECTOR,
                   absent, activate, control_probe, described_copy, enter_settings, exact, expression, result_context, result_probe, reveal_result,
                   saved_version_context, visit)


class Refused(Exception):
    pass


class RecordingWindow:
    def __init__(self, *, stop=None, focus_state='ready'):
        self.stop = stop
        self.focus_state = focus_state
        self.calls = []
        self.keys = []
        self.frames = []
        self.phases = []
        self.clicks = []

    def require(self, value, label):
        if not value:
            raise Refused(label)

    def read(self, expression):
        self.calls.append(expression)
        if 'const identity = identify(button), owner' in expression:
            state = self.focus_state
            if '!!active?.closest' in expression and 'if (false && owner' in expression:
                state = 'traverse'
            return {'state': state, 'identity': 19, 'owner': 17, 'selection': [None, 0, None, 0], 'box': [10, 20, 200, 60],
                    'savedRow': [23, 24, 25, 26], 'viewport': [600, 480, 0, 0]}
        if 'resultId:originalResult' in expression:
            return {'state': 'ready', 'resultId': 31}
        if ' ? identify(' in expression:
            return 19
        return True

    def settle(self, expression, *, after=None, direction=None):
        self.calls.append(expression)
        return {'state': 'ready', 'identity': 21, 'owner': 19, 'arrow': None}

    def wait(self, expression, label):
        self.calls.append(expression)
        if label == self.stop:
            raise Refused(label)

    def wait_control(self, expression):
        return self.read(expression)

    def key(self, key, *, pinned=None):
        if pinned is not None:
            self.calls.append(pinned)
        self.keys.append(key)

    def phase(self, phase):
        self.phases.append(phase)

    def click(self, expression, pinned, before):
        self.clicks.append(expression)

    def frame(self, name, expression, *, layout=None):
        self.frames.append(name)
        self.calls.append(expression)


class NavigationTests(unittest.TestCase):
    def test_actual_javascript_predicates_reject_missing_and_duplicate_matches(self):
        # Node parses only this test's fixed stub and the imported checked-in expressions.
        # It never evaluates user, page, or network text.
        predicates = [exact(WARNING_SELECTOR, WARNING), absent(WARNING_SELECTOR, WARNING),
                      exact('p', MOTIVATIONS[1]), absent('p', MOTIVATIONS[1])]
        stub = '''
let n = 0;
const app = { contains: () => true, querySelectorAll: selector => Array.from({length: n}, () => ({
  isConnected: true, closest: () => null, getClientRects: () => [1],
  textContent: selector === 'p' ? TEXT : WARNING
})) };
const document = { querySelector: () => app, hasFocus: () => true, activeElement: {}, body: {} };
const window = { choiceVisit: { inspect: () => ({failed:false}) } };
const getComputedStyle = () => ({visibility:'visible',display:'block'});
'''.replace('TEXT', json.dumps(MOTIVATIONS[1])).replace('WARNING', json.dumps(WARNING))
        calculations = ','.join(expression(predicate) for predicate in predicates)
        source = stub + '\nconst rows=[]; for (n of [0,1,2]) rows.push([' + calculations + ']);\n' \
                 + 'process.stdout.write(JSON.stringify(rows));\n'
        result = subprocess.run(['node'], input=source, capture_output=True, text=True, timeout=5, check=True)
        self.assertEqual(json.loads(result.stdout), [[False, True, False, True],
                                                    [True, False, True, False],
                                                    [False, False, False, False]])

    def test_focused_document_names_one_visible_version_in_the_same_section(self):
        stub = """
const base = {isConnected:true, closest:() => null, getClientRects:() => [1],
  contains(e) { return e === this; },
  getBoundingClientRect:() => ({left:0,top:0,right:12,bottom:12,width:12,height:12})};
const tag = {...base, id:'current-copy', textContent:'Version 2 · Latest saved'};
let entries = [tag];
const title = {...base, previousElementSibling:tag,
  parentElement:{querySelectorAll:() => entries},
  getAttribute:k => k === 'aria-describedby' ? tag.id : null,
  getBoundingClientRect:() => ({left:0,top:14,right:12,bottom:26,width:12,height:12})};
const root = {contains:() => true};
const document = {querySelector:() => root, hasFocus:() => true, activeElement:title, body:{},
  elementFromPoint:(x,y) => y < 14 ? tag : title, getElementById:() => tag,
  querySelectorAll:() => entries};
const getComputedStyle = () => ({visibility:'visible',display:'block'});
const window = {choiceVisit:{inspect:() => ({failed:false})}};
const innerWidth = 100;
let innerHeight = 100;
"""
        source = stub + 'const check = () => ' + expression(described_copy('title', 2)) + ';' + """
const rows = [check()];
tag.textContent = 'Version 1 · Earlier copy';
rows.push(check());
tag.textContent = 'Version 2 · Latest saved';
entries = [tag, {...tag}];
rows.push(check());
entries = [tag];
const original = title.getAttribute;
title.getAttribute = () => 'previous-copy';
rows.push(check());
title.getAttribute = original;
const hit = document.elementFromPoint;
document.elementFromPoint = () => title;
rows.push(check());
document.elementFromPoint = hit;
title.previousElementSibling = {...tag};
rows.push(check());
title.previousElementSibling = tag;
document.activeElement = tag;
rows.push(check());
document.activeElement = title;
rows.push(check());
process.stdout.write(JSON.stringify(rows));
"""
        result = subprocess.run(['node'], input=source, capture_output=True, text=True, timeout=5, check=True)
        self.assertEqual(json.loads(result.stdout), [True, False, False, False, False, False, False, True])

    def test_only_the_revised_renderer_requires_described_copies(self):
        for original in (False, True):
            ui = RecordingWindow()
            visit(ui, False, False, original)
            checks = [line for line in ui.calls if 'title.previousElementSibling' in line]
            self.assertEqual(bool(checks), not original)
            if not original:
                for version in ('Version 1 · Earlier copy', 'Version 2 · Latest saved'):
                    for name in ('CV', 'Cover letter'):
                        self.assertTrue(any(json.dumps(version) in line and json.dumps(name) in line
                                            for line in checks))

    def test_recorded_journey_uses_zero_count_for_absence_and_single_warning_for_refusal(self):
        for changed in (False, True):
            ui = RecordingWindow()
            visit(ui, changed, False, False)
            calls = '\n'.join(ui.calls)
            self.assertIn(f'matches("p", {json.dumps(MOTIVATIONS[1])},', calls)
            self.assertIn(f'matches("p", {json.dumps(MOTIVATIONS[2])},', calls)
            self.assertIn(absent(WARNING_SELECTOR, WARNING), calls)
            if changed:
                self.assertIn(exact(WARNING_SELECTOR, WARNING), calls)

    def test_comparison_outcomes_and_exact_single_release_order(self):
        for changed, original, expected in (
            (True, False, OUTCOMES[0]), (False, False, OUTCOMES[1]),
            (True, True, OUTCOMES[2]), (False, True, OUTCOMES[3]),
        ):
            with self.subTest(changed=changed, original=original):
                ui = RecordingWindow()
                self.assertEqual(visit(ui, changed, False, original), expected)
                self.assertEqual(tuple(ui.frames), FRAMES)
                self.assertEqual(tuple(ui.phases), (
                    'today', 'agent-original',
                    *(f'version-{number}-{step}' for number in ('one', 'two') for step in VERSION_STEPS),
                    'pending-handback', 'settings-first', 'returned-pending', 'current-reply',
                    'earlier-reply', 'settings-second', 'second-return',
                ))
                releases = [call for call in ui.calls if 'window.choiceVisit.release' in call]
                self.assertEqual(len(releases), 2)
                self.assertIn('window.choiceVisit.releaseCurrent()', releases[0])
                self.assertIn('peer.updateCount === 0', releases[0])
                self.assertIn('window.choiceVisit.releaseEarlier()', releases[1])
                self.assertIn('identify(', releases[1])
                self.assertFalse(ui.clicks)

    def test_pointer_requires_own_unobscured_settings_before_click(self):
        ui = RecordingWindow()
        enter_settings(ui, pointer=True, waiting=True)
        self.assertEqual(len(ui.clicks), 1)
        self.assertIn('!focused(', ui.clicks[0])
        self.assertIn('unobscured(', ui.clicks[0])
        self.assertIn('.agent-session', ui.clicks[0])
        self.assertEqual(ui.keys, ['Return'])

    def test_unsettled_current_reply_refuses_before_releasing_earlier(self):
        ui = RecordingWindow(stop='current-reply-result')
        with self.assertRaisesRegex(Refused, '^current-reply-result$'):
            visit(ui, True, False, False)
        self.assertTrue(any('window.choiceVisit.releaseCurrent()' in call for call in ui.calls))
        self.assertFalse(any('window.choiceVisit.releaseEarlier()' in call for call in ui.calls))
        self.assertNotIn('current-result', ui.frames)
        self.assertNotIn('settings-second', ui.phases)

    def test_focus_loss_and_exhaustion_never_send_return(self):
        for state, keys, reason in (('settle-focus-lost', [], 'settle-focus-lost'),
                                    ('traverse', ['Tab', 'Tab'], 'settle-tab-exhausted')):
            with self.subTest(state=state):
                ui = RecordingWindow(focus_state=state)
                with self.assertRaisesRegex(Refused, '^' + reason + '$'):
                    activate(ui, 'someControl', 'guarded-action', limit=2)
                self.assertEqual(ui.keys, keys)

    def test_invalid_case_refuses_before_visiting_today(self):
        ui = RecordingWindow()
        with self.assertRaisesRegex(Refused, '^invalid-visit-case$'):
            visit(ui, 1, False, False)
        self.assertFalse(ui.calls or ui.keys or ui.phases)


    def test_a_focused_seed_that_loses_focus_never_spends_another_key(self):
        class FocusLost(RecordingWindow):
            def wait_control(self, expression):
                return {'state': 'settle-bottom-edge', 'identity': 19, 'owner': 19}

            def read(self, expression):
                # If traversal runs after the seed, the original is now unfocused.
                return {'state': 'traverse', 'identity': 19, 'owner': 20}

            def settle(self, expression, **kwargs):
                self.calls.append(expression)
                raise Refused('settle-focus-lost')

        ui = FocusLost()
        with self.assertRaisesRegex(Refused, '^settle-focus-lost$'):
            activate(ui, 'someControl', 'bound-action', exact_edges=True, limit=1)
        self.assertEqual(ui.keys, [])
        self.assertEqual(len(ui.calls), 1)
        self.assertIn('if (true && !isFocused)', ui.calls[0])
        self.assertIn('identity !== 19', ui.calls[0])

    def test_exact_focused_node_remains_required_during_tab_settlement(self):
        class Replaced(RecordingWindow):
            def settle(self, expression, **kwargs):
                self.calls.append(expression)
                self.assert_pinned = 'identity !== 19' in expression
                raise Refused('settle-target-changed')

        ui = Replaced(focus_state='settle-hidden-edge')
        with self.assertRaisesRegex(Refused, '^settle-target-changed$'):
            activate(ui, 'someControl', 'bound-action')
        self.assertTrue(ui.assert_pinned)
        self.assertEqual(ui.keys, [])

    def test_result_arrows_stop_on_unreachable_direction_or_a_changed_reply(self):
        class Scroll(RecordingWindow):
            def settle(self, expression, *, after=None, direction=None):
                self.calls.append(expression)
                if after is not None:
                    raise Refused(self.stop)
                return {'identity': 31, 'arrow': 'Down'}

        for reason in ('settle-result-unreachable', 'settle-session-changed', 'settle-focus-lost'):
            with self.subTest(reason=reason):
                ui = Scroll(stop=reason)
                with self.assertRaisesRegex(Refused, '^' + reason + '$'):
                    reveal_result(ui, 'control', 'result', 'peer.updateCount === 0 && peer.earlierReleased', 19)
                self.assertEqual(ui.keys, ['Down'])
                self.assertIn('originalResult !== 31', ui.calls[-1])
                self.assertIn('peer.updateCount === 0 && peer.earlierReleased', ui.calls[-1])

    def test_live_probe_distinguishes_replaced_control_prior_focus_and_state(self):
        probe = control_probe('target', 'peer.earlierPending', identity=4, owner=5)
        stub = '''
const bound = {isConnected:true, disabled:false, closest:() => null, getAttribute:() => null,
  getClientRects:() => [1], getBoundingClientRect:() => ({left:10,top:10,right:80,bottom:40,width:70,height:30}),
  contains: e => e === bound};
const substitute = {...bound};
const original = {...bound};
let target = bound;
let activeElement = original;
let pending = true;
const document = { querySelector:() => ({contains:() => true}), get activeElement() { return activeElement; },
  body:{}, hasFocus:() => true, elementFromPoint:() => bound};
const window = {choiceVisit:{inspect:() => ({failed:false,earlierPending:pending})},
  choiceNodes:node => node === bound ? 4 : node === original ? 5 : 6};
const getComputedStyle = () => ({visibility:'visible',display:'block'});
const innerWidth=600, innerHeight=480, scrollX=0, scrollY=0;
const observe=() => EXPRESSION;
const results = [observe().state];
target = substitute; results.push(observe().state);
target = bound; activeElement = substitute; results.push(observe().state);
activeElement = original; pending = false; results.push(observe().state);
process.stdout.write(JSON.stringify(results));
'''.replace('EXPRESSION', probe)
        outcome = subprocess.run(['node'], input=stub, capture_output=True, text=True, timeout=5, check=True)
        self.assertEqual(json.loads(outcome.stdout),
                         ['ready', 'settle-target-changed', 'pointer-owner-lost', 'settle-session-changed'])


    def test_saved_control_distinguishes_top_bottom_horizontal_and_hit_refusals(self):
        probe = control_probe('target', 'true', identity=4, focused_only=True, exact_edges=True)
        stub = """
let box, obscured = false;
const root = {scrollWidth:600};
const target = {isConnected:true, disabled:false, closest:() => null, getAttribute:() => null,
  getClientRects:() => [box], getBoundingClientRect:() => box, contains:e => e === target};
const document = {querySelector:() => ({contains:() => true}), activeElement:target, body:{},
  scrollingElement:root, hasFocus:() => true, elementFromPoint:() => obscured ? {} : target};
const window = {choiceVisit:{inspect:() => ({failed:false})}, choiceNodes:() => 4};
const getComputedStyle = () => ({visibility:'visible',display:'block'});
const innerWidth=600, innerHeight=480, scrollX=0, scrollY=0;
const observe=() => EXPRESSION;
const results = [];
for (const [left, top, right, bottom] of [[10,-1,90,35],[10,450,90,490],[-1,20,90,49],
                                          [10,-1,90,490],[10,20,90,49]]) {
  box = {left,top,right,bottom,width:right-left,height:bottom-top};
  results.push(observe().state);
}
obscured = true; results.push(observe().state);
root.scrollWidth = 601; results.push(observe().state);
process.stdout.write(JSON.stringify(results));
""".replace('EXPRESSION', probe)
        outcome = subprocess.run(['node'], input=stub, capture_output=True, text=True, timeout=5, check=True)
        self.assertEqual(json.loads(outcome.stdout), [
            'settle-top-edge', 'settle-bottom-edge', 'settle-horizontal-edge', 'settle-vertical-edges',
            'ready', 'settle-obscured-center', 'settle-page-overflow',
        ])

    def test_second_saved_choice_refusal_occurs_before_any_rescue_or_frame(self):
        class Clipped(RecordingWindow):
            def settle(self, expression, **kwargs):
                if 'Open saved version 2' in expression:
                    raise Refused('settle-bottom-edge')
                return super().settle(expression, **kwargs)

        ui = Clipped()
        with self.assertRaisesRegex(Refused, '^settle-bottom-edge$'):
            visit(ui, True, False, False)
        self.assertEqual(ui.phases[-1], 'version-two-choose')
        self.assertNotIn('version-two', ui.frames)
        self.assertEqual(ui.keys, ['Return'] * 6)

    def test_second_choice_frame_precedes_the_same_pinned_return(self):
        ui = RecordingWindow()
        visit(ui, False, False, False)
        self.assertEqual(ui.frames[2], 'focused-version-two')
        witnesses = [call for call in ui.calls if '2026-12-02T11:01:00.000Z' in call]
        self.assertGreaterEqual(len(witnesses), 2)
        self.assertTrue(any('selectionProof()' in call and 'outlineWidth' in call
                            and 'peer.openedVersions.join' in call for call in witnesses))
        self.assertTrue(any('if (true && identity' in call and 'selectionProof()' in call
                            and 'geometry(' in call for call in witnesses))

    def test_exact_row_time_marker_and_ring_are_bound_even_when_a_copy_looks_identical(self):
        probe = expression(saved_version_context('savedButton', [23, 24, 25, 26]))
        self.assertNotIn('const button = button;', probe)
        stub = """
const time = '2026-12-02T11:01:00.000Z';
const node = (id, text) => ({id, textContent:text, isConnected:true, disabled:false, closest:() => null,
  getAttribute:() => null, getClientRects:() => [1], contains:() => false, matches:t => t === 'li',
  getBoundingClientRect:() => ({left:12,right:280,top:50,bottom:200,width:268,height:150})});
const history=node(23,''), row=node(24,''), date=node(25,time), marker=node(26,'Selected in Agent · Version 1');
const button=node(19, 'Open saved version 2'), earlier=node(27, 'Open saved version 1'), previous=node(28, '');
button.closest = t => t === '.packet-history' ? history : null;
button.parentElement=row;
marker.closest=t => t === 'li' ? previous : null;
date.dateTime=time;
row.querySelectorAll=t => t === 'time' ? [date] : [button];
history.querySelectorAll=() => [marker];
history.contains=() => true;
previous.querySelectorAll=() => [earlier];
const document={querySelector:() => ({contains:() => true}),activeElement:button,hasFocus:()=>true};
const window={choiceVisit:{inspect:()=>({failed:false})},choiceNodes:x => x.id};
const innerWidth=600,innerHeight=480;
const getComputedStyle=()=>({display:'block',visibility:'visible',outlineStyle:'solid',outlineWidth:'3px',outlineOffset:'3px'});
const savedButton=button;
const read=()=>EXPRESSION;
const results=[read()];
for (const part of [history,row,date,marker]) { part.id+=100; results.push(read()); part.id-=100; }
date.textContent='wrong'; results.push(read()); date.textContent=time;
marker.textContent='Selected in Agent · Version 2'; results.push(read()); marker.textContent='Selected in Agent · Version 1';
row.getBoundingClientRect=()=>({left:12,right:280,top:44,bottom:485,width:268,height:441});
results.push(read());
row.getBoundingClientRect=()=>({left:12,right:280,top:44,bottom:550,width:268,height:506});
results.push(read());
button.getBoundingClientRect=()=>({left:12,right:280,top:5,bottom:120,width:268,height:115});
results.push(read());
process.stdout.write(JSON.stringify(results));
""".replace('EXPRESSION', probe)
        outcome = subprocess.run(['node'], input=stub, capture_output=True, text=True, timeout=5, check=True)
        self.assertEqual(json.loads(outcome.stdout), [True, *([False] * 7), True, False])

    def test_failed_focused_choice_capture_never_sends_second_open(self):
        class BadFrame(RecordingWindow):
            def frame(self, name, expression, *, layout=None):
                if name == 'focused-version-two':
                    raise Refused('snapshot-viewport-changed')
                super().frame(name, expression, layout=layout)
        ui = BadFrame()
        with self.assertRaisesRegex(Refused, '^snapshot-viewport-changed$'):
            visit(ui, False, False, False)
        self.assertEqual(ui.keys, ['Return'] * 6)
        self.assertNotIn('version-two', ui.frames)

    def test_replaced_result_before_stable_geometry_sends_no_arrow_or_result_capture(self):
        class ReplacedResult(RecordingWindow):
            def settle(self, expression, **kwargs):
                if 'const originalResult' not in expression:
                    return super().settle(expression, **kwargs)
                self.calls.append(expression)
                self.observed_pinned_seed = 'originalResult !== 31' in expression
                if self.observed_pinned_seed:
                    raise Refused('settle-result-changed')
                return {'identity': 32, 'arrow': 'Down'}

        ui = ReplacedResult()
        with self.assertRaisesRegex(Refused, '^settle-result-changed$'):
            visit(ui, True, False, False)
        self.assertTrue(ui.observed_pinned_seed)
        self.assertFalse(any(key in ('Up', 'Down') for key in ui.keys))
        self.assertNotIn('current-result', ui.frames)
        self.assertNotIn('settings-second', ui.phases)

    def test_live_result_probe_refuses_same_rectangle_replacement_while_geometry_is_pending(self):
        probe = result_probe(result_context('reader', 'target', 'true', 19), 31)
        stub = '''
function element(top, bottom) {
  const box = {left:20,top,right:200,bottom,width:180,height:bottom-top};
  return {isConnected:true, disabled:false, closest:() => null, getAttribute:() => null,
    getClientRects:() => [box], getBoundingClientRect:() => box, contains:e => e === reader};
}
const reader = element(450, 490);
const original = element(410, 440), replacement = element(410, 440);
let target = original;
const document = {querySelector:() => ({contains:() => true}), activeElement:reader,
  body:{}, hasFocus:() => true, elementFromPoint:() => reader};
const window = {choiceVisit:{inspect:() => ({failed:false})},
  choiceNodes:node => node === original ? 31 : node === replacement ? 32 : 19};
const getComputedStyle = () => ({visibility:'visible',display:'block'});
const innerWidth=600, innerHeight=480, scrollX=0, scrollY=0;
const observe=() => EXPRESSION;
const results = [observe().state];
target = replacement; results.push(observe().state, observe().state);
process.stdout.write(JSON.stringify(results));
'''.replace('EXPRESSION', probe)
        outcome = subprocess.run(['node'], input=stub, capture_output=True, text=True, timeout=5, check=True)
        self.assertEqual(json.loads(outcome.stdout),
                         ['settle-hidden-edge', 'settle-result-changed', 'settle-result-changed'])
