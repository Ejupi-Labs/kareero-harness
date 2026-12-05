import unittest
from types import SimpleNamespace

from client_surface import Rect
from logo_samples import PANEL, classify_region, first_visible_index, valid_logo_samples


CANVAS = (246,240,234)
CLIENT, REGION = Rect(0,0,180,180), Rect(26,26,128,128)
ART = (26,26,128)
MARK = (255,225,203)


def fixture(panel=True, mark=True, change=None):
    bytes_ = bytearray(bytes((*CANVAS[::-1],0))*180**2)

    def paint(x,y,color):
        i = 4*(y*180+x)
        bytes_[i:i+4] = bytes((*color[::-1],0))

    if panel:
        for y in range(26,154):
            for x in range(26,154):
                paint(x,y,MARK if mark and 55<=x<113 and 55<=y<113 else PANEL)
    if change:
        paint(*change)
    return SimpleNamespace(before=SimpleNamespace(client=CLIENT),stride=720,root_bytes=bytes(bytes_))


class LogoSampleTests(unittest.TestCase):
    def test_complete_rgb_region_and_perimeter_distinguish_blank_static_and_other_paint(self):
        static = fixture()
        cases = (
            (fixture(False),'BLANK_CLIENT'),
            (fixture(mark=False),'EMPTY_PANEL'),
            (static,'EXACT_STATIC'),
            (fixture(change=(3,3,MARK)),'STATIC_CLIENT_RGB_DIFFERS'),
            (fixture(change=(70,70,(3,6,9))),'DIFFERENT_REGISTERED_REGION'),
            (fixture(False,change=(3,3,MARK)),'FLAT_UNREGISTERED_REGION'),
            (fixture(False,change=(70,70,MARK)),'UNREGISTERED_REGION'),
        )
        for sample, expected in cases:
            with self.subTest(expected=expected):
                self.assertEqual(classify_region(sample,static,REGION,ART,1,CANVAS),expected)

    def test_no_missing_or_ambiguous_retained_sample_can_be_skipped(self):
        valid = {'startIndex':1,'classes':['BLANK_CLIENT','BLANK_CLIENT','EXACT_STATIC']}
        self.assertTrue(valid_logo_samples(valid,4,1))
        self.assertEqual(first_visible_index(valid),3)
        self.assertFalse(valid_logo_samples({'startIndex':1,'classes':['BLANK_CLIENT','EXACT_STATIC']},4,1))
        self.assertFalse(valid_logo_samples({'startIndex':2,'classes':['BLANK_CLIENT','EXACT_STATIC']},4,1))
        for region in ('EMPTY_PANEL','FLAT_UNREGISTERED_REGION','DIFFERENT_REGISTERED_REGION',
                       'UNREGISTERED_REGION','UNAVAILABLE'):
            self.assertIsNone(first_visible_index({'startIndex':1,'classes':['BLANK_CLIENT',region,'EXACT_STATIC']}))
