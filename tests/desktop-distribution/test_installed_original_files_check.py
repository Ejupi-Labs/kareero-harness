"""Inert provenance checks for the two installed originals."""
from dataclasses import replace
from io import BytesIO
from pathlib import Path
import sys
import unittest
from unittest.mock import call, patch

if sys.platform == 'linux':
    import installed_original_files_check as binding


PRODUCT = 'c2b54c9896f0c54acd1b73a31bb1d56d8251614b'
TREE = 'da41d20e7e05a46dc55e1141277802600283e4c5'
VERIFIER, VERIFIER_TREE = 'a' * 40, 'b' * 40
DRIVER = 'tests/desktop-distribution/'
OBSERVERS = tuple(DRIVER + 'installed_original_files_' + part + '.py'
                  for part in ('records', 'window', 'check', 'visit'))
ADDED = (*OBSERVERS, *(DRIVER + 'test_' + Path(item).name for item in OBSERVERS),
         DRIVER + 'run_installed_original_files.sh')
MODIFIED = ('.github/workflows/linux-desktop.yml',
            'specs/career-campaign-documents/contracts/find-a-saved-file-in-the-packet.md',
            DRIVER + 'linux_package_smoke.py', DRIVER + 'test_linux_package_smoke.py')
CHANGES = ['A\t' + name for name in ADDED] + ['M\t' + name for name in MODIFIED]


@unittest.skipUnless(sys.platform == 'linux', 'The installed verifier runs on Linux.')
class OriginalBindings(unittest.TestCase):
    def setUp(self):
        self.values = (PRODUCT, TREE, *(str(i) * 64 for i in range(1, 10)), VERIFIER, VERIFIER_TREE)
        self.pins = binding.Pins.parse(self.values)

    def test_only_corrected_product_and_distinct_archives_and_observer(self):
        self.assertEqual(self.pins.values(), self.values)
        for values in (self.values[:-1], (*self.values, 'extra')):
            with self.assertRaises(RuntimeError):
                binding.Pins.parse(values)
        for i, bad in ((0, '6270a4aeee28c19e78c0dcd4aa6dd9048fbc5d76'),
                       (1, '86eb92c418291078af1855bde869af3467a1bd3b'), (3, self.pins.first.archive),
                       (9, 'a' * 63), (10, 'Z' * 64), (11, PRODUCT), (12, TREE), (11, 'x' * 40)):
            with self.subTest(index=i), self.assertRaises(RuntimeError):
                binding.Pins.parse((*self.values[:i], bad, *self.values[i+1:]))

    def test_only_the_approved_paths_and_change_types(self):
        binding.exact_changes('\n'.join(reversed(CHANGES)))
        for lines in (CHANGES[1:], CHANGES + CHANGES[:1], CHANGES + ['M\tsrc/main.ts'],
                      ['M' + CHANGES[0][1:], *CHANGES[1:]], [*CHANGES[:-1], 'A' + CHANGES[-1][1:]]):
            with self.assertRaises(RuntimeError):
                binding.exact_changes('\n'.join(lines))

    def test_each_input_comes_from_its_own_checkout_after_ancestry(self):
        product, verifier = Path('/product'), Path('/verifier')
        ancestry = ('merge-base', '--is-ancestor', PRODUCT, VERIFIER)
        status = ('status', '--porcelain', '--untracked-files=all', '--ignored')
        index = ('ls-files', '-v')
        replies = {('rev-parse', '--show-toplevel'): b'/verifier\n', ('rev-parse', 'HEAD'): VERIFIER.encode(),
                   status: b'', index: b'H file\n', ancestry: b'', ('rev-parse', 'HEAD^{tree}'): VERIFIER_TREE.encode(),
                   ('diff', '--name-status', '--no-renames', PRODUCT, VERIFIER): '\n'.join(CHANGES).encode()}

        def git(root, *args):
            self.assertEqual(root, verifier)
            reply = replies[args]
            if reply is None:
                raise RuntimeError('No common product')
            return reply

        def checkout(root=product):
            return binding.checkout(root, verifier, VERIFIER, 'archive', 'ordinary', 'receipt', 'native')

        self.enterContext(patch.object(Path, 'resolve', return_value=verifier / OBSERVERS[2]))
        self.enterContext(patch.object(binding, 'git', side_effect=git))
        base = self.enterContext(patch.object(binding.first, 'checkout_pins', return_value=self.pins.first))
        source = self.enterContext(patch.object(binding.first, 'checkout_source',
                                                 side_effect=lambda root, revision, path: (revision + path).encode()))
        self.enterContext(patch.object(binding.windows, 'file_digest', return_value=self.pins.native))
        pins = checkout()
        base.assert_called_once_with(product, PRODUCT, TREE, 'archive', 'ordinary', 'receipt')
        for path in (*binding.campaign.OUTER_SOURCES, *binding.campaign.WORD_CONTROL_SOURCES, *binding.HELPERS):
            self.assertIn(call(product, PRODUCT, path), source.call_args_list)
        for path in (*ADDED, *MODIFIED):
            self.assertIn(call(verifier, VERIFIER, path), source.call_args_list)
        sources = {Path(path).name: ((VERIFIER if path in OBSERVERS else PRODUCT) + path).encode()
                   for path in (*binding.HELPERS, *OBSERVERS)}
        self.assertEqual(pins, replace(self.pins, campaign=binding.first.source_digest(sources)))
        with self.assertRaises(RuntimeError):
            checkout(verifier)
        for key, bad in ((ancestry, None), (status, b'?? extra'), (index, b'S hidden'),
                         (('rev-parse', 'HEAD'), PRODUCT.encode()), (('rev-parse', '--show-toplevel'), b'/other')):
            with patch.dict(replies, {key: bad}), self.assertRaises(RuntimeError):
                checkout()
        self.assertEqual(base.call_count, 1)

    def test_stage_rechecks_source_binary_architecture_and_private_account(self):
        home = Path('/stage/home')
        contents = {name: name.encode() for name in binding.STAGED}
        pins = replace(self.pins, campaign=binding.first.source_digest(contents))
        native, marker = binding.campaign.NATIVE, binding.campaign.MARKER
        contents[marker] = b'1234\n'
        base = self.enterContext(patch.object(binding.first, 'verify_stage', return_value={'members': {}}))
        modes = self.enterContext(patch.object(binding.campaign, 'staged'))
        self.enterContext(patch.object(binding.first, 'bounded_regular', side_effect=lambda path, limit: contents[path.name]))
        self.enterContext(patch.object(binding.os, 'geteuid', return_value=1234))
        digest = self.enterContext(patch.object(binding.windows, 'file_digest', return_value=pins.native))
        header = b'\x7fELF\x02\x01\x01' + bytes(11) + b'\x3e\x00' + bytes(44)

        def verify(raw=header):
            with patch.object(Path, 'open', autospec=True, return_value=BytesIO(raw)) as opening:
                result = binding.verify_stage(home, 'archive', 'receipt', pins)
                opening.assert_called_once_with(home.parent / native, 'rb')
                return result

        self.assertEqual(verify(), base.return_value)
        base.assert_called_once_with(home, 'archive', 'receipt', pins.first,
                                     extra_inputs=(*binding.STAGED, native, marker))
        self.assertEqual(modes.call_args_list, [*(call(home.parent / name, 0o440) for name in binding.STAGED),
                                               call(home.parent / native, 0o550), call(home.parent / marker, 0o440)])
        digest.assert_called_once_with(home.parent / native)
        for bad in (header[:-1], bytes(64), header[:18] + b'\xb7' + header[19:]):
            with self.assertRaises(RuntimeError):
                verify(bad)
        for key in (marker, Path(OBSERVERS[0]).name):
            with patch.dict(contents, {key: b'other'}), self.assertRaises(RuntimeError):
                verify()
        digest.return_value = '0' * 64
        with self.assertRaises(RuntimeError):
            verify()
