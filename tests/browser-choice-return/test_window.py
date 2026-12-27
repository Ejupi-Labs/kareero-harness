"""Inert validation of the isolated window adapter's transport bounds."""
import unittest

from window import Refused, asset_path, json_line, valid_frame, valid_point


class WindowProtocolTests(unittest.TestCase):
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
