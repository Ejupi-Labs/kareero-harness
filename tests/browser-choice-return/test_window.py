"""Inert validation of the isolated window adapter's transport bounds."""
import subprocess
import unittest

from window import ARM_POINTER, FINISH_POINTER, Refused, asset_path, configure_view, json_line, valid_frame, valid_point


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
    isConnected:true, disabled:false, textContent:'Settings', closest:() => null,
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
  ['incomplete','pointer-incomplete'], ['extra','pointer-extra-activation']
]) check(fault, expected);
"""
        source = stub.replace('(ARM)', '(' + ARM_POINTER + ')').replace('(FINISH)', '(' + FINISH_POINTER + ')')
        subprocess.run(['node', '-'], input=source, text=True, capture_output=True, check=True, timeout=5)

    def test_first_and_second_open_controls_have_distinct_focus_projections(self):
        from window import FOCUS_FACTS
        stub = r"""
const assert = require('node:assert/strict');
let title = 'Open saved version 1', attached = true, focused = true;
let selector = '.packet-history button';
const active = { matches: value => value === selector,
  get textContent() { return title; }, closest: () => attached ? null : {},
  getBoundingClientRect: () => ({left:10, top:10, right:110, bottom:50, width:100, height:40}),
  contains: value => value === active };
const document = { activeElement: active, hasFocus: () => focused,
  querySelector: () => ({contains: value => value === active}), elementFromPoint: () => active };
const innerWidth = 600, innerHeight = 480, scrollX = 0, scrollY = 0;
const matchMedia = () => ({matches:true});
const observe = () => { FACTS };
assert.equal(observe().focus, 'saved-version-one');
title = 'Open saved version 2'; assert.equal(observe().focus, 'saved-version-two');
title = 'Open saved version 3'; assert.equal(observe(), null);
title = 'CV'; assert.equal(observe(), null);
selector = '.packet-document-heading';
assert.equal(observe().focus, 'cv-heading');
title = 'Cover letter'; assert.equal(observe().focus, 'cover-letter-heading');
selector = '.packet-history button';
title = 'Open saved version 1'; focused = false; assert.equal(observe(), null);
focused = true; attached = false; assert.equal(observe(), null);
""".replace('FACTS', FOCUS_FACTS)
        subprocess.run(['node', '-'], input=stub, text=True, capture_output=True, check=True, timeout=5)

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
        expected = {'width': 600, 'height': 480, 'dark': True, 'focus': 'workspace-settings',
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
        from visit import FRAMES
        viewer.expected_frames = FRAMES
        viewer.frames, viewer.width, viewer.height = [], 600, 480
        viewer.output = Mock()
        viewer.webkit = SimpleNamespace(SnapshotRegion=SimpleNamespace(VISIBLE=0),
                                       SnapshotOptions=SimpleNamespace(NONE=0))
        surface = Mock()
        surface.get_width.return_value, surface.get_height.return_value = 600, 480
        viewer.async_result = Mock(return_value=surface)
        ready = {'state': 'ready', 'identity': 19, 'facts': {}, 'edges': [0, 0, 0, 0, 0, 40],
                 'details': None}
        for name, drift in (
            ('agent-original', {'edges': [0, 0, 0, 0, 0, 45]}),
            ('cv-version-one', {'details': {'state': 'ready', 'box': [40, 20, 540, 61]}}),
            ('version-two', {'details': {'state': 'ready', 'box': [40, 20, 540, 61]}}),
        ):
            with self.subTest(name=name), patch('window.time.monotonic', return_value=0), patch('window.time.sleep'):
                viewer.frames = [{} for _ in range(FRAMES.index(name))]
                viewer.async_result.reset_mock()
                if name != 'agent-original':
                    ready['details'] = {'state': 'ready', 'box': [40, 20, 540, 60]}
                viewer.frame_facts = Mock(side_effect=[
                    dict(ready, displayFrame=1), dict(ready, displayFrame=2),
                    dict(ready, displayFrame=3, **drift),
                ])
                with self.assertRaisesRegex(Refused, '^snapshot-viewport-changed$'):
                    viewer.frame(name, 'true')
                self.assertEqual(viewer.frame_facts.call_args.kwargs['version_frame'], name != 'agent-original')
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
