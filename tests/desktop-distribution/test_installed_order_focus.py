"""Small inert adversarial cases. No desktop, native product, seed or account."""

import copy
import os
from pathlib import Path
import sqlite3
import tempfile
import unittest
from unittest.mock import patch

from PIL import Image, ImageDraw

import installed_order_focus as focus
import installed_order_frames as pixels
from installed_desktop_package import CheckFailure


def group(pending, scale=1):
    def row(x, y, enabled):
        return [x, y, 116 * scale, 48 * scale, enabled, enabled]
    result = {'undo': row(20, 100, False), 'save': row(280, 100, False),
              'check': row(700, 240, not pending), 'cue': [20, 62, 900, 30]}
    if not pending:
        result['restore'] = row(540, 100, True)
    return result


def painted(pending, scale=1, shift=0, outline=0):
    image = Image.new('RGB', pixels.SIZE, pixels.SURFACE)
    draw = ImageDraw.Draw(image)
    rows = group(pending, scale)
    for key, row in rows.items():
        if key == 'cue':
            draw.rectangle((38, 71, 140, 81), fill=pixels.INK if pending else pixels.SUCCESS)
            continue
        x, y, w, h, enabled, _ = row
        if key == 'check':
            draw.rectangle((x - 6, y - 6 + outline, x + w + 5, y + h + 5 + outline),
                           outline=pixels.FOCUS, width=3)
        draw.rectangle((x, y, x + w - 1, y + h - 1), fill=pixels.SURFACE if enabled else pixels.SOFT)
        for column in range(10):
            left = x + (20 + column * 8) * scale
            top = y + 16 * scale + (shift if key == 'check' and column == 4 else 0)
            draw.rectangle((left, top, left + 4 * scale - 1, top + 12 * scale - 1),
                           fill=pixels.INK if enabled else pixels.MUTED)
    return image


def sample(folder):
    folder.mkdir(mode=0o700)
    report = {'scale': 1, 'client': [20, 20, 960, 480], 'frames': [], 'paintReads': [['ready', 4, 5]],
              'ready': [4, 5], 'lastRead': [49, 50],
              'keys': [['Return-down', 15, 16], ['Return-up', 17, 18],
                       ['Tab-down', 32, 33], ['Tab-up', 34, 35]],
              'stable': [48, 49], 'events': [[36, None, 'save', False], [37, 819, 'check', True]],
              'trees': [[1, 2], [80, 90], [28 * focus.NS, 29 * focus.NS],
                        [32 * focus.NS, 33 * focus.NS]], 'reservation': [10, 11, 51, 52]}
    def reading(start, name, rows):
        report['paintReads'].append([name, start + 2, start + 3])
        return {'read': [start, start + 1], 'capture': [start + 2, start + 3],
                'confirmed': [start + 4, start + 5], 'group': rows}
    initial = group(True)
    del initial['check']
    report['saving'] = reading(20, 'saving', initial)
    for i, (name, stamp) in enumerate(zip(focus.FRAMES, (40, 60, focus.NS, 6 * focus.NS,
                                                        16 * focus.NS, 27 * focus.NS, 31 * focus.NS), strict=True)):
        image = painted(i == 0)
        row = reading(stamp, name, group(i == 0))
        row['reference'] = pixels.reference(image, row['group'], 1)
        row['sha256'] = pixels.write(folder, name, image)
        report['frames'].append(row)
        if not i:
            report['paintReads'].append(['stable', *report['stable']])
    return report


class Evidence(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.folder = Path(temp.name).resolve() / 'order-focus'
        self.report = sample(self.folder)

    def test_round_trip(self):
        focus.validate(self.report, self.folder, 1)

    def test_no_late_observation_or_reordered_input(self):
        for change in (
                lambda r: r.update(reservation=[10, 11, 47, 52]),
                lambda r: r.update(reservation=[10, 11, 51, 400_000_011]),
                lambda r: r['keys'].reverse(),
                lambda r: r['keys'].append(['Return-down', 36, 37]),
                lambda r: r['frames'][0].update(confirmed=[50, 51]),
                lambda r: r['frames'][5].update(capture=[25 * focus.NS, 26 * focus.NS]),
                lambda r: r['frames'][1].update(read=[40, 60]),
                lambda r: r['events'].clear(),
                lambda r: r['events'].append([64, None, 'check', False]),
                lambda r: r['events'].append([71, 1300, 'other', True]),
                lambda r: r['paintReads'].append(['other', 1300, 1301]),
                lambda r: r['frames'][0]['group']['check'].__setitem__(slice(4, 6), [True, True]),
                lambda r: r['frames'][1]['group']['restore'].__setitem__(4, False),
                lambda r: r['frames'][-1]['group']['check'].__setitem__(0, 701),
                lambda r: r['saving']['group']['save'].__setitem__(0, 20),
                lambda r: r['frames'][0].update(raw='not allowed')):
            candidate = copy.deepcopy(self.report)
            change(candidate)
            with self.assertRaises(CheckFailure):
                focus.validate(candidate, self.folder, 1)

    def test_no_substituted_or_extra_frame(self):
        frame = self.folder / focus.FRAMES[1]
        data = frame.read_bytes()
        frame.write_bytes((self.folder / focus.FRAMES[0]).read_bytes())
        with self.assertRaises(CheckFailure):
            focus.validate(self.report, self.folder, 1)
        frame.write_bytes(data)
        (self.folder / 'extra').touch()
        with self.assertRaises(CheckFailure):
            focus.validate(self.report, self.folder, 1)

    def test_rehashed_letter_shift_at_quiet(self):
        name = 'quiet.png'
        (self.folder / name).unlink()
        self.report['frames'][-2]['sha256'] = pixels.write(self.folder, name, painted(False, shift=1))
        with self.assertRaises(CheckFailure):
            focus.validate(self.report, self.folder, 1)

    def test_substituted_owner_and_clipping(self):
        for parent, offset in ((None, 0), (object(), 0)):
            with self.assertRaises(CheckFailure):
                focus.sibling(Fake(parent), offset)
        rows = group(True)
        rows['check'][1] = 430
        with self.assertRaises(CheckFailure):
            focus.geometry(rows, True)

    def test_exact_absolute_positions_both_scales(self):
        for scale in (1, 2):
            rows = group(False, scale)
            before = painted(True, scale)
            pixels.compare(before, painted(False, scale), rows, scale)
            for changed in (painted(False, scale, shift=1), painted(False, scale, outline=-1)):
                with self.assertRaises(CheckFailure):
                    pixels.compare(before, changed, rows, scale)

    def test_scale_needs_text_and_native_size(self):
        doubled = copy.deepcopy(self.report)
        doubled['scale'] = 2
        with self.assertRaises(CheckFailure):
            focus.compare_scales(self.report, doubled)
        for row in doubled['frames']:
            row['reference'] = pixels.reference(painted(False, 2), group(False, 2), 2)
        focus.compare_scales(self.report, doubled)
        for index in (0, 1, 2, 3):
            changed = copy.deepcopy(doubled)
            changed['frames'][2]['reference'][index] //= 2
            with self.assertRaises(CheckFailure):
                focus.compare_scales(self.report, changed)


class Fake:
    childCount = 1

    def __init__(self, other):
        self.parent = self
        self.other = other

    def getIndexInParent(self):
        return 0

    def getChildAtIndex(self, _):
        return self.other


class Store(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.path = self.root / focus.MATERIALS
        db = sqlite3.connect(self.path)
        try:
            db.execute('CREATE TABLE fixture(value TEXT)')
            db.commit()
        finally:
            db.close()
        self.path.chmod(0o600)
        self.origin = focus.root_identity(self.root)
        self.identity = focus.file_identity(self.path.lstat())
        self.before = self.path.read_bytes()

    def reserve(self, marker):
        read, write = os.pipe()
        receipt, output = os.pipe()
        try:
            if marker:
                os.write(write, marker)
            os.close(write)
            focus.reserve(self.root, self.origin, self.identity, read, output)
            return os.read(receipt, 64)
        finally:
            for fd in (read, receipt, output):
                os.close(fd)

    def assert_released(self):
        self.assertEqual(self.before, self.path.read_bytes())
        self.assertEqual(self.identity, focus.file_identity(self.path.lstat()))
        db = sqlite3.connect(self.path, timeout=0)
        try:
            db.execute('BEGIN IMMEDIATE')
            db.rollback()
        finally:
            db.close()

    def test_write_free_and_early_release(self):
        times = self.reserve(b'R')
        self.assertEqual(len(times), 32)
        focus.ordered(list(focus.EDGE.unpack(times[:16])), list(focus.EDGE.unpack(times[16:])))
        self.assert_released()

    def test_observer_loss_and_independent_timeout(self):
        for marker in (b'', b'?'):
            with self.assertRaises(CheckFailure):
                self.reserve(marker)
            self.assert_released()
        with patch.object(focus.select, 'select', return_value=([], [], [])) as wait:
            with self.assertRaises(CheckFailure):
                self.reserve(b'R')
            self.assertLessEqual(wait.call_args.args[3], .35)
        self.assert_released()

    def test_fails_closed_on_rollback_delay_or_read_failure(self):
        with patch.object(focus, 'now', side_effect=(1, 2, 3, 5, 400_000_002)):
            with self.assertRaises(CheckFailure):
                self.reserve(b'R')
        self.assert_released()
        with patch.object(focus.select, 'select', side_effect=OSError):
            with self.assertRaises(OSError):
                self.reserve(b'R')
        self.assert_released()

    def test_existing_grant_to_file_is_not_transferable(self):
        for index in (0, 1, 3):
            altered = list(self.identity)
            altered[index] += 1
            with self.assertRaises(CheckFailure):
                focus.store(self.root, self.origin, tuple(altered))
        for suffix in ('-wal', '-journal', '-shm'):
            sidecar = self.root / (focus.MATERIALS + suffix)
            sidecar.touch()
            with self.assertRaises(CheckFailure):
                self.reserve(b'R')
            sidecar.unlink()
        self.path.rename(self.root / 'moved')
        self.path.symlink_to(self.root / 'moved')
        with self.assertRaises(CheckFailure):
            self.reserve(b'R')


if __name__ == '__main__':
    unittest.main()
