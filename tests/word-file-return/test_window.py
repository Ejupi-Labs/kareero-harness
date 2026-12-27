"""Inert validation of the isolated window adapter's transport bounds."""
import subprocess
import unittest

from window import (FINISH_POINTER, Refused, asset_path, configure_view, json_line,
                    pointer_script, valid_bridge, valid_frame, valid_point)


class WindowProtocolTests(unittest.TestCase):
    def test_require_the_actual_zoom_and_automatic_window_properties(self):
        class Preferences:
            def __init__(self):
                self.values = {'zoom-text-only': False, 'javascript-can-open-windows-automatically': True}

            def set_property(self, key, value):
                if key not in self.values:
                    raise TypeError
                self.values[key] = value

            def get_property(self, key):
                return self.values[key]

        settings = Preferences()
        configure_view(settings)
        self.assertEqual(settings.values, {'zoom-text-only': True, 'javascript-can-open-windows-automatically': False})
        for name in settings.values:
            missing = Preferences()
            del missing.values[name]
            with self.assertRaisesRegex(Refused, '^settings$'):
                configure_view(missing)
            ignored = Preferences()
            ignored.get_property = lambda key: not ignored.values[key] if key == name else ignored.values[key]
            with self.assertRaisesRegex(Refused, '^settings$'):
                configure_view(ignored)

    def test_exact_capture_order_distinguishes_pointer_focus_from_direct_activation(self):
        # The checked-in snippets are the only code evaluated here. Use a new
        # listener table for each inert sequence, including two successful uses.
        stub = """
const assert = require('node:assert/strict');
function check(fault, expected) {
  const handlers = new Map(), button = {
    isConnected:true, disabled:false, textContent:'Review CV file', closest:() => null,
    getAttribute:name => name === 'aria-disabled' && fault === 'aria-disabled' ? 'true' : null,
    contains:e => e === button,
    getBoundingClientRect:() => ({left:10,top:10,right:30,bottom:30})
  };
  const window = {
    addEventListener(name, callback, options) {
      assert.equal(options.capture, true); assert.equal(options.passive, true);
      assert(!handlers.has(name)); handlers.set(name, callback);
    },
    removeEventListener(name, callback, capture) {
      assert.equal(capture, true);
      if (handlers.has(name)) assert.equal(handlers.get(name), callback);
      handlers.delete(name);
    }
  };
  const owner = {isConnected:true, closest:() => owner}, body = {};
  const anchor = {};
  let here = true, selection = anchor, target = button;
  const document = { hasFocus:() => here, querySelectorAll:() => [target], activeElement:owner,
    getSelection:() => ({isCollapsed:true,anchorNode:selection,anchorOffset:0,focusNode:selection,focusOffset:0}),
    elementFromPoint:() => target, body };
  button.ownerDocument = document; owner.ownerDocument = document;
  const arm = () => (ARM);
  const finish = () => (FINISH);
  for (let visit = 0; visit < 2; visit++) {
    target = button; document.activeElement = owner; owner.isConnected = true; here = true; selection = anchor;
    button.ownerDocument = document;
    if (fault === 'aria-disabled') {
      assert.equal(arm(), false); assert.equal(handlers.size, 0); return;
    }
    assert.equal(arm(), true);
    assert.equal(arm(), false);
    const send = type => handlers.get(type)({type, target:fault === 'other' ? {} : button,
      isTrusted:fault !== 'synthetic', pointerType:'mouse', isPrimary:true,
      button:0, detail:1, clientX:20, clientY:20});
    const blur = actual => {
      document.activeElement = actual;
      handlers.get('blur')({type:'blur', target:owner, isTrusted:true});
    };
    if (fault === 'early-blur') blur(body);
    if (fault === 'lost-owner') owner.isConnected = false;
    for (const type of ['pointerdown', 'mousedown', 'pointerup', 'mouseup', 'click']) {
      if (type === 'pointerup') {
        if (fault === 'body-blur') blur(body);
        if (['transfer', 'transfer-leave', 'transfer-leave-twice', 'transfer-reenter',
             'transfer-missing', 'transfer-reversed', 'transfer-repeat',
             'transfer-synthetic', 'transfer-other', 'transfer-selection', 'transfer-document'].includes(fault)) {
          blur(body);
          document.activeElement = button;
          if (fault === 'transfer-selection') selection = {};
          if (fault === 'transfer-document') button.ownerDocument = {};
          const focus = (type, target = button) => handlers.get(type)({type, target,
            isTrusted:fault !== 'transfer-synthetic'});
          if (fault === 'transfer-reversed') focus('focusin');
          else focus('focus');
          if (fault !== 'transfer-missing' && fault !== 'transfer-reversed') focus('focusin');
          if (fault === 'transfer-repeat') focus('focusin');
          if (fault === 'transfer-other') {
            document.activeElement = {};
            focus('focusin', document.activeElement);
          }
        }
        if (fault === 'focus') {
          document.activeElement = button;
          handlers.get('focus')({type:'focus',target:button,isTrusted:true});
        }
        if (fault === 'peer-focus') {
          document.activeElement = {};
          handlers.get('focusin')({type:'focusin',target:document.activeElement,isTrusted:true});
        }
        if (fault === 'new-document') here = false;
        if (fault === 'selection') selection = {};
        if (fault === 'replacement') target = {...button};
      }
      if (type === 'mousedown' && fault === 'missed') continue;
      if (type === 'click' && fault === 'incomplete') break;
      send(type);
    }
    if (['transfer-leave', 'transfer-leave-twice', 'transfer-reenter'].includes(fault)) {
      document.activeElement = body;
      const notify = type => handlers.get(type)({type, target:button, isTrusted:true});
      notify('blur');
      if (fault === 'transfer-leave-twice') notify('blur');
      if (fault === 'transfer-reenter') notify('focus');
    }
    if (fault === 'extra') send('click');
    assert.equal(finish(), expected);
    assert.equal(finish(), 'pointer-incomplete');
    assert.equal(handlers.size, 0);
  }
}
for (const [fault, expected] of [
  ['none','no-focus'], ['body-blur','no-focus'], ['transfer','opener-transfer'],
  ['transfer-leave','opener-transfer'], ['transfer-leave-twice','pointer-opener-focus'],
  ['transfer-reenter','pointer-opener-focus'],
  ['transfer-missing','pointer-opener-focus'], ['transfer-reversed','pointer-opener-focus'],
  ['transfer-repeat','pointer-opener-focus'], ['transfer-synthetic','pointer-opener-focus'],
  ['transfer-other','pointer-other-focus'], ['transfer-selection','pointer-selection'],
  ['transfer-document','pointer-target-changed'], ['early-blur','pointer-body-transition'],
  ['focus','pointer-opener-focus'], ['peer-focus','pointer-other-focus'], ['new-document','pointer-document-focus'],
  ['selection','pointer-selection'], ['lost-owner','pointer-owner-lost'],
  ['missed','pointer-sequence'], ['synthetic','pointer-sequence'],
  ['other','pointer-target-changed'], ['replacement','pointer-target-changed'],
  ['incomplete','pointer-incomplete'], ['extra','pointer-extra-activation'], ['aria-disabled',null]
]) check(fault, expected);
"""
        source = stub.replace('(ARM)', '(' + pointer_script('direct', 'review') + ')').replace('(FINISH)', '(' + FINISH_POINTER + ')')
        subprocess.run(['node', '-'], input=source, text=True, capture_output=True, check=True, timeout=5)

    def test_focus_proof_distinguishes_draft_controls_and_wrong_owners(self):
        from window import FOCUS_FACTS
        stub = r"""
const assert = require('node:assert/strict');
let title = 'Campaign CV draft', key = '[data-cv-focus="heading"]', attached = true, focused = true;
const active = {
  matches: selector => selector === '#main-content .campaign-cv-draft ' + key,
  get textContent() { return title; },
  closest: () => attached ? null : {},
  getBoundingClientRect: () => ({left:10, top:10, right:110, bottom:50, width:100, height:40}),
  contains: value => value === active
};
const document = { activeElement: active, hasFocus: () => focused,
  querySelector: () => ({contains: value => value === active}), elementFromPoint: () => active };
const innerWidth = 600, innerHeight = 480, scrollX = 0, scrollY = 0;
const matchMedia = () => ({matches:true});
const observe = () => { FACTS };
assert.equal(observe().focus, 'draft-heading');
for (const [name, text] of [['present-file', 'Review CV file'], ['save-file', 'Save this document'],
  ['file-check', 'Check this file save']]) {
  key = 'button[data-cv-focus="' + name + '"]'; title = text;
  assert.equal(observe().focus, name === 'present-file' ? 'review-file' : name);
  title += ' elsewhere';
  assert.equal(observe(), null);
}
key = '[data-cv-focus="file-saved"][role="group"]'; title = 'CV variant.docx';
assert.equal(observe().focus, 'file-saved');
focused = false; assert.equal(observe(), null);
focused = true; attached = false; assert.equal(observe(), null);
""".replace('FACTS', FOCUS_FACTS)
        subprocess.run(['node', '-'], input=stub, text=True, capture_output=True, check=True, timeout=5)

    def test_only_current_reply_and_file_decision_admit_a_pointer_observer(self):
        for reply, phase, key in (('direct', 'review', 'present-file'), ('direct', 'save', 'save-file'),
                                  ('agent', 'check', 'file-check')):
            with self.subTest(reply=reply, phase=phase):
                self.assertIn(f'"{key}"', pointer_script(reply, phase))
        for reply, phase in (('direct', 'check'), ('agent', 'save'), ('agent', 'review'), ('direct', 'route')):
            with self.subTest(reply=reply, phase=phase), self.assertRaisesRegex(Refused, '^pointer-arm$'):
                pointer_script(reply, phase)

    def test_final_bridge_requires_the_exact_visit_disposition_and_typed_counts(self):
        from window import BRIDGE_IDENTITY, BRIDGE_PASSIVE, BRIDGE_START, BRIDGE_TAIL
        entry = ['get_goal_agent_session', 'get_goal_agent_choices']
        start = [*BRIDGE_START, *sorted(BRIDGE_PASSIVE)]
        self.assertEqual(len(start), 9)
        calls = [*start, 'plugin:event|unlisten', *entry, *BRIDGE_TAIL['agent']]
        bridge = {'phase': 'agent', 'failed': False, 'firstRefusal': None,
                  'calls': calls, 'draftReads': 2, 'reviews': 0, 'saves': 0, 'checks': 1,
                  'outcome': 'check-confirmed', 'identity': dict(BRIDGE_IDENTITY)}
        self.assertTrue(valid_bridge(bridge, 'agent', 'check-confirmed'))
        self.assertTrue(valid_bridge({**bridge, 'calls': [*start, *entry, 'plugin:event|unlisten',
                                                         *BRIDGE_TAIL['agent']]}, 'agent', 'check-confirmed'))
        self.assertFalse(valid_bridge({**bridge, 'calls': [*start, *reversed(entry), 'plugin:event|unlisten',
                                                          *BRIDGE_TAIL['agent']]}, 'agent', 'check-confirmed'))
        for changed in ({'checks': True}, {'outcome': 'save-unknown'}, {'phase': 'direct'},
                        {'calls': [*calls[:-1], 'raw payload']}, {'failed': True}, {'firstRefusal': 'input'},
                        {'identity': {**BRIDGE_IDENTITY, 'revision': 2.0}}):
            with self.subTest(changed=changed):
                self.assertFalse(valid_bridge({**bridge, **changed}, 'agent', 'check-confirmed'))

    def test_only_exact_scheme_authority_and_ordinary_packaged_asset(self):
        origin = 'kareero-review://application'
        self.assertEqual(asset_path(origin + '/index.html'), 'index.html')
        self.assertEqual(asset_path(origin + '/assets/index-AB_cd.js'), 'assets/index-AB_cd.js')
        for uri in (
            'https://application/index.html', origin + '.invalid/index.html',
            origin + '/index.html?different', origin + '/assets/../index.js',
            origin + '/assets/%2e%2e', origin + '/assets/separate.html',
            origin + '/assets/index.js#later', origin + '/assets/nested/index.js',
        ):
            with self.subTest(uri=uri), self.assertRaises(Refused):
                asset_path(uri)

    def test_frame_refuses_changed_owner_overlap_geometry_and_unbounded_scroll(self):
        expected = {'width': 600, 'height': 480, 'dark': True, 'focus': 'draft-heading',
                    'focusWithin': True, 'focusUnobscured': True, 'scrollX': 0, 'scrollY': 112}
        self.assertTrue(valid_frame(expected, 600, 480, True))
        for key, value in (('width', 960), ('dark', 1), ('focus', 'other'), ('focusWithin', False),
                           ('focusUnobscured', False), ('scrollY', True), ('scrollY', 100_001)):
            with self.subTest(key=key):
                self.assertFalse(valid_frame({**expected, key: value}, 600, 480, True))

    def test_pointer_bounds_and_compact_terminal_json(self):
        self.assertTrue(valid_point([599, 479], 600, 480))
        for point in (None, [-1, 0], [600, 0], [0, 480], [True, 1], [1, 1, 1]):
            self.assertFalse(valid_point(point, 600, 480))
        self.assertEqual(json_line({'phase': 'startup', 'reason': 'pending'}),
                         b'{"phase":"startup","reason":"pending"}\n')


class PrivateRootTests(unittest.TestCase):
    def test_require_the_detached_root_and_only_empty_system_mount(self):
        from window import private_mounts
        root = '4 3 0:20 / / rw,nosuid,nodev - tmpfs tmpfs rw\n'
        tree = '6 4 0:21 / /sys ro,nosuid,nodev,noexec - tmpfs tmpfs ro\n'
        private_mounts(root + tree + '7 4 0:22 / /proc rw,nosuid,nodev,noexec - proc proc rw\n')
        for change in (root, tree, root + tree * 2, root + tree + 'invalid\n',
                       root + tree.replace('tmpfs tmpfs', 'sysfs sysfs'),
                       root + tree.replace('ro,', 'rw,'), root.replace(',nodev', '') + tree,
                       root + tree + tree.replace('/sys ', '/sys/dev '),
                       root + tree + tree.replace('/sys ', '/dev/tty '),
                       root + tree.replace('/ /sys ', '/subtree /sys ')):
            with self.subTest(change=change), self.assertRaises(Refused):
                private_mounts(change)

    def test_no_terminal_session_descriptor_or_usable_node(self):
        import os
        import stat
        from types import SimpleNamespace
        from window import detached_display, sealed_terminal
        task = f'{os.getpid()} (viewer) check) R 1 1 1 0 0'
        detached_display(task, (False, False, False))
        for text, attached in ((task, True), (task[:-3] + '8 0', False), ('', False), ('0 (viewer) R 1 1 1 0', False)):
            with self.assertRaises(Refused):
                detached_display(text, (False, attached))
        expected = dict(st_uid=0, st_gid=0, st_rdev=os.makedev(5, 0), st_mode=stat.S_IFCHR, st_dev=40, st_nlink=1)
        root = SimpleNamespace(st_dev=40)
        sealed_terminal(root, SimpleNamespace(**expected), False)
        with self.assertRaises(Refused):
            sealed_terminal(root, SimpleNamespace(**expected), True)
        for key, value in (('st_uid', 1), ('st_gid', 1), ('st_mode', stat.S_IFREG),
                           ('st_mode', stat.S_IFCHR | 0o400), ('st_rdev', os.makedev(5, 1)),
                           ('st_dev', 41), ('st_nlink', 2)):
            with self.assertRaises(Refused):
                sealed_terminal(root, SimpleNamespace(**(expected | {key: value})), False)

    def test_only_the_five_empty_directories_are_available(self):
        from pathlib import Path
        import stat
        from types import SimpleNamespace
        from unittest.mock import patch
        from window import SYSTEM_LEAVES, empty_system
        system = Path('/sys')
        info = dict(st_dev=2, st_mode=stat.S_IFDIR | 0o555, st_uid=0, st_gid=0)
        with patch.object(Path, 'lstat', return_value=SimpleNamespace(**info)) as inspect, \
                patch('os.listdir') as listing:
            listing.side_effect = lambda path: SYSTEM_LEAVES if path == system else []
            empty_system(system)
            for key, value in (('st_uid', 1), ('st_gid', 2), ('st_mode', stat.S_IFLNK | 0o555),
                               ('st_mode', stat.S_IFDIR | 0o755)):
                inspect.return_value = SimpleNamespace(**(info | {key: value}))
                with self.assertRaises(Refused):
                    empty_system(system)
            inspect.return_value = SimpleNamespace(**info)
            for children, contents in ((SYSTEM_LEAVES[:-1], []), ((*SYSTEM_LEAVES, 'host'), []),
                                       (SYSTEM_LEAVES, ['device'])):
                listing.side_effect = lambda path: children if path == system else contents
                with self.assertRaises(Refused):
                    empty_system(system)

    def test_no_display_after_a_refusal(self):
        from pathlib import Path
        from unittest.mock import patch
        from window import sandbox_probe
        with patch('window.renderer_filesystems', side_effect=Refused('sandbox')), \
                patch('subprocess.run') as run, self.assertRaises(Refused):
            sandbox_probe()
        run.assert_not_called()
        with patch('window.renderer_filesystems') as validate, \
                patch('subprocess.run', side_effect=subprocess.TimeoutExpired('probe', 4)) as run, \
                self.assertRaises(subprocess.TimeoutExpired):
            sandbox_probe()
        validate.assert_called_once_with()
        self.assertEqual(run.call_args.args[0][-2:], ['--', '/usr/bin/true'])
        self.assertEqual(run.call_args.kwargs['timeout'], 4)
        self.assertTrue(run.call_args.kwargs['check'])
        self.assertTrue(run.call_args.kwargs['close_fds'])
        with patch('window.renderer_filesystems') as validate, patch('subprocess.run') as run:
            sandbox_probe()
        self.assertEqual(validate.call_count, 2)
        run.assert_called_once()
        shell = Path(__file__).with_name('display.sh').read_text('ascii')
        self.assertIn("set -Eeuo pipefail", shell)
        self.assertIn("trap 'exit \"$stage\"' ERR", shell)
        self.assertLess(shell.index('sandbox_probe()'), shell.index('Xvfb "$DISPLAY"'))
        self.assertLess(shell.index('sandbox_probe()'), shell.index('/visit/check/window.py'))


class RendererEntryTests(unittest.TestCase):
    def test_records_both_request_and_return_orders_without_regression(self):
        from window import RendererLoad, START
        for first in ('asset', 'return'):
            with self.subTest(first=first):
                load = RendererLoad()
                self.assertEqual(load.enter(), 'load-entered')
                if first == 'asset':
                    self.assertTrue(load.request(START))
                    self.assertEqual(load.accepted(), 'load-first-asset')
                    self.assertEqual(load.returned(), 'load-asset-then-return')
                else:
                    self.assertEqual(load.returned(), 'load-returned')
                    self.assertTrue(load.request(START))
                    self.assertEqual(load.accepted(), 'load-returned-then-asset')
                terminal = load.phase
                self.assertFalse(load.request(START.replace('index.html', 'assets/index.js')))
                with self.assertRaisesRegex(Refused, '^assets$'):
                    load.request(START)
                with self.assertRaisesRegex(Refused, '^load$'):
                    load.returned()
                self.assertEqual(load.phase, terminal)

    def test_unexpected_and_duplicate_first_request_cannot_be_credited(self):
        from window import RendererLoad, START
        load = RendererLoad()
        with self.assertRaisesRegex(Refused, '^assets$'):
            load.request(START)
        self.assertEqual(load.enter(), 'load-entered')
        with self.assertRaisesRegex(Refused, '^assets$'):
            load.request(START.replace('index.html', 'assets/index.js'))
        self.assertFalse(load.requested)
        self.assertEqual(load.phase, 'load-entered')
        self.assertTrue(load.request(START))
        with self.assertRaisesRegex(Refused, '^assets$'):
            load.request(START)
        self.assertEqual(load.phase, 'load-entered')

    def test_web_process_termination_before_load_keeps_exact_stage_and_first_failure(self):
        from unittest.mock import Mock
        from window import Window
        viewer = Window.__new__(Window)
        viewer.step, viewer.failure, viewer.output = 'startup', None, Mock()
        viewer.web_process_terminated()
        viewer.output.status.assert_called_once_with('startup', 'web-process-terminated')
        viewer.load_failed()
        self.assertEqual(viewer.failure, 'web-process-terminated')
        viewer.output.status.reset_mock()
        viewer.failure = 'assets'
        viewer.web_process_terminated()
        viewer.output.status.assert_not_called()
        self.assertEqual(viewer.failure, 'assets')

    def test_display_supervisor_keeps_positive_exit_distinct_from_real_signal(self):
        from pathlib import Path
        import signal
        import subprocess
        import sys
        from unittest.mock import patch
        shell = Path(__file__).with_name('display.sh').read_text(encoding='ascii')
        body = shell.split("<<'PYTHON' || exit $?\n", 1)[1].split('\nPYTHON\n', 1)[0]
        code = compile(body, 'display-viewer-supervisor', 'exec')
        for actual, expected in ((0, 0), (1, 41), (134, 57), (-signal.SIGABRT, 51), (-signal.SIGTRAP, 52),
                                 (-signal.SIGSEGV, 53), (-signal.SIGKILL, 54), (-signal.SIGTERM, 55),
                                 (-signal.SIGBUS, 56)):
            with self.subTest(actual=actual), patch.object(sys, 'argv', ('-', 'original')), \
                    patch.object(subprocess, 'run', return_value=subprocess.CompletedProcess([], actual)) as run:
                with self.assertRaises(SystemExit) as stopped:
                    exec(code, {})
                self.assertEqual(stopped.exception.code, expected)
                self.assertEqual(run.call_args.args[0],
                                 ('/usr/bin/python3', '-Bs', '/visit/check/window.py', 'original'))


class ScrollSettlementTests(unittest.TestCase):
    def test_waits_for_stable_viewport_without_rescuing_with_an_input(self):
        from unittest.mock import Mock, patch
        from window import Window
        viewer = Window.__new__(Window)
        viewer.deadline, viewer.pump, viewer.key = 8, Mock(), Mock()
        ready = {'state': 'ready', 'identity': 4, 'viewport': [600, 480, 0, 40]}
        shifted = dict(ready, viewport=[600, 480, 0, 22])
        observations = Mock(side_effect=[{'state': 'settle-hidden-edge'}, shifted, ready, ready])
        with patch('window.time.monotonic', return_value=0), patch('window.time.sleep'):
            self.assertEqual(viewer.settle_observations(observations), ready)
        self.assertEqual(observations.call_count, 4)
        viewer.key.assert_not_called()

    def test_replaced_or_unowned_control_ends_settlement_without_a_later_read(self):
        from unittest.mock import Mock, patch
        from window import Window
        viewer = Window.__new__(Window)
        viewer.deadline, viewer.pump = 8, Mock()
        for state in ('settle-target-changed', 'settle-focus-lost', 'settle-session-changed'):
            with self.subTest(state=state), patch('window.time.monotonic', return_value=0):
                observations = Mock(side_effect=[{'state': state}, {'state': 'ready'}])
                with self.assertRaisesRegex(Refused, '^' + state + '$'):
                    viewer.settle_observations(observations)
                observations.assert_called_once_with()

    def test_only_exact_small_native_arrow_progress_is_accepted(self):
        from window import arrow_progress
        start = {'viewport': [600, 480, 0, 10], 'box': [40, 100, 200, 150],
                 'resultBox': [40, 440, 500, 530]}
        good = {'viewport': [600, 480, 0, 50], 'box': [40, 60, 200, 110],
                'resultBox': [40, 400, 500, 490]}
        self.assertTrue(arrow_progress(start, good, 'Down'))
        self.assertFalse(arrow_progress(start, start, 'Down'))
        for data, direction, reason in (
            (good, 'Up', 'settle-scroll-reversed'),
            ({**good, 'viewport': [600, 480, 1, 50]}, 'Down', 'settle-viewport-changed'),
            ({**good, 'viewport': [600, 480, 0, 100]}, 'Down', 'settle-scroll-distance'),
            ({**good, 'resultBox': [42, 400, 500, 490]}, 'Down', 'settle-viewport-changed'),
        ):
            with self.subTest(data=data, direction=direction), self.assertRaisesRegex(
                    Refused, '^' + reason + '$'):
                arrow_progress(start, data, direction)

    def test_still_geometry_requires_two_distinct_native_frames(self):
        from unittest.mock import Mock, patch
        from window import Window
        viewer = Window.__new__(Window)
        viewer.deadline, viewer.pump = 8, Mock()
        stable = {'state': 'ready', 'identity': 4, 'viewport': [600, 480, 0, 40]}
        moved = dict(stable, viewport=[600, 480, 0, 50])
        observations = Mock(side_effect=[
            dict(stable, displayFrame=1), dict(stable, displayFrame=1),
            dict(moved, displayFrame=2), dict(moved, displayFrame=3),
        ])
        with patch('window.time.monotonic', return_value=0), patch('window.time.sleep'):
            self.assertEqual(viewer.settle_observations(observations, distinct_frames=True), moved)
        self.assertEqual(observations.call_count, 4)

    def test_motion_during_snapshot_refuses_without_a_second_image_or_output(self):
        from types import SimpleNamespace
        from unittest.mock import Mock, patch
        from window import Window
        viewer = Window.__new__(Window)
        viewer.deadline, viewer.pump, viewer.owner = 8, Mock(), Mock()
        viewer.frames, viewer.width, viewer.height = [], 600, 480
        viewer.reply, viewer.phase = 'direct', Mock()
        viewer.output = Mock()
        viewer.webkit = SimpleNamespace(SnapshotRegion=SimpleNamespace(VISIBLE=0),
                                       SnapshotOptions=SimpleNamespace(NONE=0))
        surface = Mock()
        surface.get_width.return_value, surface.get_height.return_value = 600, 480
        viewer.async_result = Mock(return_value=surface)
        ready = {'state': 'ready', 'identity': 19, 'facts': {}, 'edges': [0, 0, 0, 0, 0, 40],
                 'details': None}
        viewer.frame_facts = Mock(side_effect=[
            dict(ready, displayFrame=1), dict(ready, displayFrame=2),
            dict(ready, displayFrame=3, edges=[0, 0, 0, 0, 0, 45]),
        ])
        with patch('window.time.monotonic', return_value=0), patch('window.time.sleep'):
            with self.assertRaisesRegex(Refused, '^snapshot-viewport-changed$'):
                viewer.frame('editor', 'true')
        viewer.async_result.assert_called_once()
        viewer.output.put.assert_not_called()
        surface.write_to_png.assert_not_called()

    def test_reversed_arrow_stops_even_before_crossing_its_original_position(self):
        from unittest.mock import Mock, patch
        from window import Window
        viewer = Window.__new__(Window)
        viewer.deadline, viewer.pump = 8, Mock()
        start = {'state': 'ready', 'viewport': [600, 480, 0, 10], 'box': [40, 100, 200, 150],
                 'resultBox': [40, 440, 500, 530]}
        moved = dict(start, viewport=[600, 480, 0, 50], box=[40, 60, 200, 110],
                     resultBox=[40, 400, 500, 490])
        reversed_position = dict(start, viewport=[600, 480, 0, 45], box=[40, 65, 200, 115],
                                 resultBox=[40, 405, 500, 495])
        observations = Mock(side_effect=[moved, reversed_position, moved])
        with patch('window.time.monotonic', return_value=0), patch('window.time.sleep'):
            with self.assertRaisesRegex(Refused, '^settle-scroll-reversed$'):
                viewer.settle_observations(observations, after=start, direction='Down')
        self.assertEqual(observations.call_count, 2)

    def test_exact_dom_identity_survives_reobservation_and_refuses_detached_nodes(self):
        from window import NODE_IDENTITIES
        stub = """
const assert = require('node:assert/strict');
const window = {};
class Node { constructor() { this.isConnected = true; } }
IDENTITY
const original = new Node(), replacement = new Node();
assert.equal(window.choiceNodes(original), window.choiceNodes(original));
assert.notEqual(window.choiceNodes(original), window.choiceNodes(replacement));
original.isConnected = false;
assert.equal(window.choiceNodes(original), null);
assert.equal(window.choiceNodes({isConnected:true}), null);
""".replace('IDENTITY', NODE_IDENTITIES)
        subprocess.run(['node', '-'], input=stub, text=True, capture_output=True, check=True, timeout=5)


class CompactCheckApproachTests(unittest.TestCase):
    @staticmethod
    def fact(top=10, *, edge='below', frame=1, key_edges=0, **extra):
        offset = top - 10
        return {'state': 'ready', 'edge': edge, 'identity': 42, 'owner': 17, 'selection': [None, 0, None, 0],
                'viewport': [600, 480, 0, top], 'box': [40, 440 - offset, 200, 509 - offset],
                'resultBox': [40, 400 - offset, 500, 436 - offset],
                'displayFrame': frame, 'keyEdges': key_edges, **extra}

    def viewer(self, observations):
        from unittest.mock import Mock
        from window import CHECK_APPROACH_INPUT, STOP_CHECK_APPROACH, Window
        viewer = Window.__new__(Window)
        viewer.reply, viewer.width, viewer.height, viewer.zoom = 'agent', 600, 480, 200
        viewer.frames, viewer.step = [{'name': 'check-decision'}], 'check'
        viewer.deadline, viewer.pump, viewer.owner = 8, Mock(), Mock()
        viewer.keys, viewer.pointers = 0, 0
        viewer.key, viewer.reverse_check = Mock(), Mock()
        observations = iter(observations)
        def read(probe):
            if probe in (CHECK_APPROACH_INPUT, STOP_CHECK_APPROACH):
                return True
            if '?.begin()' in probe:
                return True
            return next(observations)
        viewer.read = Mock(side_effect=read)
        return viewer

    def test_reverse_chord_observes_four_edges_and_exact_focus_handoff(self):
        from window import CHECK_REVERSE_INPUT
        source = """
const assert = require('node:assert/strict');
const check = {}, wording = {}, other = {};
const expected = {state:'ready', pin:{target:42, owner:17, selection:[null,0,null,0]}};
let active, prior, focused, current, listeners;
const document = {
  get activeElement() { return active; },
  hasFocus: () => focused,
  querySelectorAll: () => prior,
};
const window = {
  choiceNodes: node => node === check ? 42 : node === wording ? 17 : 9,
  addEventListener: (type, seen) => listeners.set(type, seen),
  removeEventListener: type => listeners.delete(type),
};
function start(duplicate = false) {
  active = check; focused = true; listeners = new Map(); current = expected;
  prior = duplicate ? [wording, other] : [wording];
  assert.equal(ARM(() => expected, () => current, expected), !duplicate);
  return window.__wordReverseObservation;
}
function emit(type, target, values = {}) {
  listeners.get(type)({type, target, isTrusted:true, ...values});
}
function key(index, values = {}) {
  const shift = index === 0 || index === 3;
  emit(index < 2 ? 'keydown' : 'keyup', index < 2 ? check : wording, {
    key:shift ? 'Shift' : 'Unidentified', code:shift ? 'ShiftLeft' : 'Tab',
    keyCode:shift ? 16 : 9, shiftKey:index !== 3, ...values,
  });
}
function handoff() {
  active = other;
  emit('blur', check, {relatedTarget:wording});
  emit('focusout', check, {relatedTarget:wording});
  active = wording;
  emit('focus', wording, {relatedTarget:check});
  emit('focusin', wording, {relatedTarget:check});
}
let guard = start();
key(0); key(1); handoff(); key(2);
assert.equal(guard.state(), 'pending');
key(3);
assert.equal(guard.stop(), 'ready');
assert.equal(listeners.size, 0);
guard = start();
assert.equal(guard.admit(), 'ready');
key(0);
assert.equal(guard.admit(), 'check-approach-key-phase');
guard.stop();
guard = start();
key(0, {target:other});
assert.equal(guard.stop(), 'check-approach-check-owner');
guard = start();
key(0); key(1); handoff(); active = other; key(2);
assert.equal(guard.stop(), 'check-approach-wording-owner');
guard = start();
key(0); key(1); active = wording; key(2);
assert.equal(guard.stop(), 'check-approach-wording-owner');
for (const fault of [{repeat:true}, {code:'ShiftRight'}, {keyCode:0},
                      {getModifierState: () => true}, {shiftKey:false}]) {
  guard = start(); key(0, fault);
  assert.equal(guard.stop(), 'check-approach-key-phase');
}
guard = start();
key(0, {isTrusted:false});
assert.equal(guard.stop(), 'check-approach-unrelated-input');
guard = start();
key(0); key(1); handoff(); key(2); key(3); key(3);
assert.equal(guard.stop(), 'check-approach-key-phase');
guard = start();
current = {state:'ready', pin:{...expected.pin, selection:[9,0,9,0]}};
key(0);
assert.equal(guard.stop(), 'check-approach-check-owner');
guard = start();
key(0); key(1); handoff(); key(2); focused = false; key(3);
assert.equal(guard.stop(), 'check-approach-wording-owner');
assert.equal(start(true), undefined);
"""
        source = source.replace('ARM', CHECK_REVERSE_INPUT)
        subprocess.run(['node', '-'], input=source, text=True, capture_output=True, check=True, timeout=5)

    def test_reverse_dispatch_waits_for_fourth_edge_before_arming_down(self):
        from unittest.mock import Mock
        from window import MAX_INPUT, Refused, STOP_CHECK_REVERSE, Window

        for states, reason in ((['pending', 'ready'], None),
                               (['pending'], 'check-approach-finish'),
                               (['check-approach-key-phase'], 'check-approach-key-phase')):
            with self.subTest(states=states):
                ui = self.viewer(())
                ui.reverse_check = Window.reverse_check.__get__(ui)
                ui.keys, ui.xdo = MAX_INPUT - 1, Mock()
                expected = {'state': 'ready', 'pin': {'target': 42, 'owner': 17}}
                sampled = iter(states)
                observations = []

                def read(probe):
                    if probe == 'window.__wordReverseObservation?.admit()':
                        return 'ready'
                    if probe == 'window.__wordReverseObservation?.state()':
                        return next(sampled)
                    if probe == STOP_CHECK_REVERSE:
                        return 'pending'
                    if 'const state = ' + STOP_CHECK_REVERSE in probe:
                        observations.append('down-armed')
                        return 'ready'
                    self.assertIn('window.choiceNodes(check)', probe)
                    return True

                def until(condition, label, seconds):
                    self.assertEqual((label, seconds), ('check-approach-finish', 2))
                    for _ in states:
                        if condition():
                            return True
                    raise Refused(label)

                ui.read, ui.until = Mock(side_effect=read), Mock(side_effect=until)
                if reason:
                    with self.assertRaisesRegex(Refused, reason):
                        ui.approach_check('pinned', reverse=('focused', expected, 'continuity'))
                    self.assertEqual(observations, [])
                    ui.key.assert_not_called()
                else:
                    ui.reverse_check('focused', expected, 'continuity')
                    self.assertEqual(observations, ['down-armed'])
                self.assertEqual(ui.keys, MAX_INPUT)
                ui.xdo.assert_called_once_with('keydown', 'Shift_L', 'keydown', 'Tab', 'keyup', 'Tab',
                                               'keyup', 'Shift_L', reason='check-approach-key-phase')

    def test_only_trusted_stationary_pointer_noise_is_ignored(self):
        from window import CHECK_APPROACH_INPUT
        source = """
const assert = require('node:assert/strict');
let listeners = new Map(), active;
const owner = {matches: () => true};
const document = {get activeElement() { return active; }, hasFocus: () => true};
const window = {addEventListener: (type, seen) => listeners.set(type, seen),
  removeEventListener: type => listeners.delete(type)};
function begin() {
  active = owner;
  assert.equal(ARM, true);
  return window.__wordApproachObservation;
}
let guard = begin();
listeners.get('pointermove')({type:'pointermove', isTrusted:true, movementX:0, movementY:0});
assert.equal(guard.count(), 0);
assert.equal(guard.begin(), true);
for (const type of ['keydown', 'keyup']) listeners.get(type)({
  type, isTrusted:true, target:owner, key:'ArrowDown', code:'ArrowDown', keyCode:40,
});
assert.equal(guard.count(), 2);
assert.equal(guard.stop(), true);
assert.equal(listeners.size, 0);
guard = begin();
listeners.get('pointermove')({type:'pointermove', isTrusted:false, movementX:0, movementY:0});
assert.equal(guard.count(), -1);
assert.equal(guard.begin(), false);
assert.equal(guard.stop(), false);
guard = begin();
active = {};
listeners.get('pointermove')({type:'pointermove', isTrusted:true, movementX:0, movementY:0});
assert.equal(guard.count(), -1);
assert.equal(guard.stop(), false);
assert.equal(listeners.size, 0);
"""
        source = source.replace('ARM', CHECK_APPROACH_INPUT)
        subprocess.run(['node', '-'], input=source, text=True, capture_output=True, check=True, timeout=5)

    def test_already_visible_and_one_deliberate_down_use_stable_complete_frames(self):
        from unittest.mock import patch
        for edge in ('fits', 'below'):
            with self.subTest(edge=edge):
                first = [self.fact(50 if edge == 'fits' else 10, edge=edge, frame=index) for index in (1, 2)]
                after = [self.fact(50, edge='fits', frame=index, key_edges=2) for index in (3, 4)]
                ui = self.viewer(first + after)
                with patch('window.time.monotonic', return_value=0), patch('window.time.sleep'):
                    final = ui.approach_check('exact pinned target and explanation', reverse=())
                self.assertEqual(final['edge'], 'fits')
                if edge == 'fits':
                    ui.key.assert_not_called()
                else:
                    ui.key.assert_called_once()
                    self.assertEqual(ui.key.call_args.args, ('Down',))
                    self.assertEqual(final['viewport'][3], 50)

    def test_refusals_stop_before_more_arrows_or_aiming(self):
        from unittest.mock import patch
        baseline = [self.fact(frame=index) for index in (1, 2)]
        for fault, observed, reason in (
                ('stale', {'state': 'settle-target-changed'}, 'settle-target-changed'),
                ('focus', {'state': 'check-approach-owner'}, 'check-approach-owner'),
                ('selection', {'state': 'check-approach-selection'}, 'check-approach-selection'),
                ('other edge', {'state': 'check-approach-edge'}, 'check-approach-edge'),
                ('occluded', {'state': 'check-approach-occlusion'}, 'check-approach-occlusion'),
                ('unrelated input', self.fact(50, frame=3, key_edges=-1), 'check-approach-input'),
                ('reversal', self.fact(5, frame=3, key_edges=2), 'settle-scroll-reversed'),
                ('distance', self.fact(80, frame=3, key_edges=2), 'settle-scroll-distance'),
                ('unequal movement', self.fact(50, frame=3, key_edges=2, resultBox=[40, 365, 500, 401]),
                 'settle-viewport-changed')):
            with self.subTest(fault=fault):
                ui = self.viewer(baseline + [observed, self.fact(50, edge='fits', frame=4, key_edges=2)])
                with patch('window.time.monotonic', return_value=0), patch('window.time.sleep'):
                    with self.assertRaisesRegex(Refused, '^' + reason + '$'):
                        ui.approach_check('pinned', reverse=())
                ui.key.assert_called_once()

    def test_no_motion_after_a_complete_key_pair_does_not_authorize_another_key(self):
        from itertools import chain, repeat
        from unittest.mock import patch
        initial = [self.fact(frame=index) for index in (1, 2)]
        ui = self.viewer(chain(initial, (self.fact(frame=index, key_edges=2) for index in range(3, 10)),
                               repeat(self.fact(frame=10, key_edges=2))))
        def elapsed():
            elapsed.tick += .1
            return elapsed.tick
        elapsed.tick = 0
        with patch('window.time.monotonic', side_effect=elapsed), patch('window.time.sleep'):
            with self.assertRaisesRegex(Refused, '^settle-arrow-stopped$'):
                ui.approach_check('pinned', reverse=())
        ui.key.assert_called_once()

    def test_down_is_bounded_by_per_approach_and_existing_total_input_limits(self):
        from unittest.mock import patch
        from window import MAX_INPUT
        observations = [self.fact(10 + n, frame=2*n + i, key_edges=2*n)
                        for n in range(25) for i in (1, 2)]
        for spent, allowed, reason in ((0, 24, 'check-approach-limit'), (MAX_INPUT - 1, 0, 'input')):
            with self.subTest(spent=spent), patch('window.time.monotonic', return_value=0), patch('window.time.sleep'):
                ui = self.viewer(observations)
                ui.keys = spent
                with self.assertRaisesRegex(Refused, '^' + reason + '$'):
                    ui.approach_check('pinned', reverse=())
                self.assertEqual(ui.key.call_count, allowed)

    def test_pre_dispatch_key_rechecks_exact_pinned_geometry(self):
        from unittest.mock import Mock
        from window import Window
        ui = Window.__new__(Window)
        ui.keys, ui.pointers, ui.owner, ui.xdo = 0, 0, Mock(), Mock()
        before = self.fact()
        ui.read = Mock(return_value=self.fact(11))
        with self.assertRaisesRegex(Refused, '^settle-viewport-changed$'):
            ui.key('Down', pinned='pinned', expected=before)
        ui.xdo.assert_not_called()
