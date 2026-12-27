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
function check(fault) {
  const handlers = new Map(), button = {
    isConnected:true, disabled:false, textContent:'Settings', closest:() => null,
    contains:e => e === button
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
  const document = { hasFocus:() => true, querySelectorAll:() => [button], activeElement:{} };
  const arm = () => (ARM);
  const finish = () => (FINISH);
  for (let visit = 0; visit < 2; visit++) {
    assert.equal(arm(), true);
    assert.equal(arm(), false);
    for (const type of ['pointerdown', 'mousedown', 'pointerup', 'mouseup', 'click']) {
      if (type === 'pointerup' && fault === 'focus') {
        document.activeElement = button;
        handlers.get('focus')({type:'focus',target:button});
        document.activeElement = {};
      }
      if (type === 'mousedown' && fault === 'missed') continue;
      handlers.get(type)({type, target:fault === 'other' ? {} : button, isTrusted:fault !== 'synthetic',
                          button:0, detail:1});
    }
    assert.equal(finish(), fault === 'none');
    assert.equal(finish(), false);
    assert.equal(handlers.size, 0);
  }
}
for (const fault of ['none', 'focus', 'missed', 'synthetic', 'other']) check(fault);
"""
        source = stub.replace('(ARM)', '(' + ARM_POINTER + ')').replace('(FINISH)', '(' + FINISH_POINTER + ')')
        subprocess.run(['node', '-'], input=source, text=True, capture_output=True, check=True, timeout=5)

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
