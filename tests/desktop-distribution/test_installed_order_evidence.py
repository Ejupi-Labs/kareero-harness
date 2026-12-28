"""Only complete post-retirement measurements from the two installations can be paired."""

import base64
import os
from pathlib import Path
import tempfile
import types
import unittest
from unittest.mock import patch

from installed_desktop_package import CheckFailure, require
import installed_order_evidence as custody
import installed_sourced_cv_check as check


class EvidenceTests(unittest.TestCase):
    def setUp(self):
        work = tempfile.TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.root = Path(work.name).resolve()
        self.home = self.root / 'home'
        self.home.mkdir(mode=0o700)
        self.frames = self.home / 'order-focus'
        self.frames.mkdir(mode=0o700)
        self.results = self.root / 'results'
        self.results.mkdir(mode=0o700)
        self.pins = {name: 'b' * length for name, length in check.PIN_LENGTHS.items()}

        def validate(report, folder, scale):
            require(report == {'scale': scale, 'hash': custody.digest(b'client')})
            require(custody.get(folder / 'pending.png', 100) == b'client')

        def compare(regular, doubled):
            require(regular['scale'] == 1 and doubled['scale'] == 2)

        sampler = types.SimpleNamespace(FRAMES=('pending.png',), validate=validate, compare_scales=compare)
        mock = patch.dict('sys.modules', installed_order_focus=sampler)
        mock.start()
        self.addCleanup(mock.stop)
        custody.put(self.frames / 'pending.png', b'client')

    def complete(self, scale=1):
        report = {'scale': scale, 'hash': custody.digest(b'client')}
        summary = self.home / custody.REPORT
        if summary.exists():
            summary.unlink()
        value = custody.bind(self.home, types.SimpleNamespace(report=report), scale)
        receipt = check.new_receipt(self.pins, scale)
        receipt.update(outcome='PASS', reason='complete', observations=list(check.STEPS),
                       viewports=[check.DESKTOP, check.DESKTOP], focusSha256=value,
                       seedSha256='1' * 64, directSha256='2' * 64, coldSha256='2' * 64)
        return receipt

    def unpack(self, data, name='regular', scale=1):
        return custody.unpack(data, self.results / name,
                              lambda value: check.checked_result(value, self.pins, 0, scale))

    def test_require_the_second_account_and_exact_cold_frames_after_retirement(self):
        first = self.complete()
        self.assertEqual(self.unpack(custody.transfer(self.home, first)), first)
        with self.assertRaises(CheckFailure):
            check.compare(self.results, self.pins)
        doubled = self.complete(2)
        data = custody.transfer(self.home, doubled)
        with self.assertRaises(CheckFailure):
            self.unpack(data, 'doubled', 1)
        self.assertEqual(self.unpack(data, 'doubled', 2), doubled)
        check.compare(self.results, self.pins)
        (self.results / 'regular' / 'order-focus' / 'pending.png').write_bytes(b'other')
        with self.assertRaises(CheckFailure):
            check.compare(self.results, self.pins)

    def test_reject_substitution_unknown_data_and_an_extra_desktop_capture(self):
        value = custody.read_json(custody.transfer(self.home, self.complete()))
        for update in ({'report': {}}, {'other': 1}, {'images': {'../outside.png': 'YQ=='}},
                       {'images': {'pending.png': base64.b64encode(b'wrong').decode()}}):
            with self.subTest(update=update), self.assertRaises(CheckFailure):
                self.unpack(custody.encode({**value, **update}))
        self.assertFalse((self.root / 'outside.png').exists())

    def test_reject_shared_files_extra_files_and_symlinks(self):
        receipt = self.complete()
        extra = self.frames / 'other.png'
        extra.write_bytes(b'client')
        with self.assertRaises(CheckFailure):
            custody.transfer(self.home, receipt)
        extra.unlink()
        source = self.frames / 'pending.png'
        target = self.root / 'linked'
        os.link(source, target)
        with self.assertRaises(CheckFailure):
            custody.transfer(self.home, receipt)
        source.unlink()
        source.symlink_to(target)
        with self.assertRaises(CheckFailure):
            custody.transfer(self.home, receipt)

    def test_no_images_or_paths_survive_an_incomplete_visit(self):
        receipt = check.new_receipt(self.pins, 1)
        data = custody.transfer(self.home, receipt)
        self.assertEqual(self.unpack(data), receipt)
        self.assertEqual(list(self.results.iterdir()), [])
        altered = custody.read_json(data)
        altered['images']['pending.png'] = 'YQ=='
        with self.assertRaises(CheckFailure):
            self.unpack(custody.encode(altered))
