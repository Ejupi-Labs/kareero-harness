"""The measurement notices what it has to notice, and the samples are whole.

Run from this folder: python3 -B -m unittest -v test_measure_extraction
The tests of the tag tree need pypdf and say so when it is absent. No other PDF
reader is needed.
"""

import importlib.util
import json
import sys
import tempfile
import unittest
from pathlib import Path

from measure_extraction import (
    DIRECTION_CONTROLS,
    RULES,
    check_ua,
    expected_lines,
    read_back,
    score,
    tables,
)
from tag_tree import tag_texts
from write_with_libreoffice import check_fonts

SAMPLES = Path(__file__).resolve().parent / "samples"
# A sample line with a joiner: Persian, zero width non-joiner.
LINES = [("The first line.", False), ("می\u200cکنم and office", False), ("The last line.", False)]
AS_WRITTEN = "".join(f"{line}\n" for line, _ in LINES)


def back(reader, text, expected=LINES, without_space=False, column="rule"):
    missing, _ = score(reader, expected, text, without_space, column)
    return len(expected) - len(missing)


class MeasurementNotices(unittest.TestCase):
    def assert_noticed(self, text, readers=tuple(RULES)):
        for reader in readers:
            with self.subTest(reader=reader):
                self.assertLess(back(reader, text), len(LINES))

    def test_the_lines_as_written_all_come_back(self):
        for reader in RULES:
            for column in ("exact", "rule", "marks", "letters"):
                self.assertEqual(back(reader, AS_WRITTEN, column=column), 3, (reader, column))

    def test_a_changed_letter(self):
        self.assert_noticed(AS_WRITTEN.replace("first", "firSt"))

    def test_a_lost_space(self):
        self.assert_noticed(AS_WRITTEN.replace("The last", "Thelast"))

    def test_an_added_space(self):
        self.assert_noticed(AS_WRITTEN.replace("office", "of fice"))

    def test_two_swapped_lines(self):
        first, second, third = AS_WRITTEN.splitlines(keepends=True)
        self.assert_noticed(second + first + third)

    def test_a_missing_joiner_except_for_the_reader_which_never_copies_them(self):
        without = AS_WRITTEN.replace("\u200c", "")
        self.assert_noticed(without, ("poppler", "pdfium", "pypdf"))
        self.assertEqual(back("pdf.js", without), 3)
        self.assertEqual(back("pdf.js", without, column="exact"), 2)

    def test_a_split_line_counts_only_where_the_line_may_wrap(self):
        text = "one two\nthree\n"
        self.assertEqual(back("poppler", text, [("one two three", False)]), 0)
        self.assertEqual(back("poppler", text, [("one two three", True)]), 1)
        self.assertEqual(back("poppler", "one two \nthree\n", [("one two three", True)]), 1)

    def test_a_wrapped_line_still_shows_a_lost_space_or_word(self):
        self.assertEqual(back("poppler", "onetwo\nthree\n", [("one two three", True)]), 0)
        self.assertEqual(back("poppler", "one\nthree\n", [("one two three", True)]), 0)
        self.assertEqual(back("poppler", "onet\nwo three\n", [("one two three", True)]), 0)
        self.assertEqual(back("poppler", "仕事\nです\n", [("仕事です", True)], without_space=True), 1)

    def test_an_accent_composed_differently_counts_only_under_the_rule(self):
        expected = [("r\u00e9sum\u00e9", False)]
        decomposed = "re\u0301sume\u0301\n"
        self.assertEqual(back("poppler", decomposed, expected), 1)
        self.assertEqual(back("poppler", decomposed, expected, column="exact"), 0)


class SaraAm(unittest.TestCase):
    """A tone mark before or after the round part of sara am is the same text."""

    THAI = [("\u0e19\u0e49\u0e33", False)]
    LAO = [("\u0e99\u0ec9\u0eb3", False)]

    def test_both_orders_are_equal_for_the_readers_of_the_character_map(self):
        for expected, drawn in ((self.THAI, "\u0e19\u0e4d\u0e49\u0e32"), (self.LAO, "\u0e99\u0ecd\u0ec9\u0eb2")):
            for reader in ("pdf.js", "pypdf"):
                with self.subTest(reader=reader, expected=expected):
                    self.assertEqual(back(reader, drawn + "\n", expected), 1)
                    self.assertEqual(back(reader, drawn + "\n", expected, column="exact"), 0)

    def test_the_other_readers_keep_the_order(self):
        for reader in ("poppler", "pdfium"):
            self.assertEqual(back(reader, "\u0e19\u0e4d\u0e49\u0e32\n", self.THAI), 0)

    def test_nothing_else_is_looser(self):
        for reader in RULES:
            for text in ("\u0e19\u0e49\u0e32\u0e4d", "\u0e19\u0e4d\u0e32", "\u0e19\u0e49\u0e32"):
                self.assertEqual(back(reader, text + "\n", self.THAI), 0, (reader, text))
            # Without the tail there is no sara am, and the order stays.
            self.assertEqual(back(reader, "\u0e19\u0e4d\u0e49\n", [("\u0e19\u0e49\u0e4d", False)]), 0)


class DirectionControls(unittest.TestCase):
    def test_controls_added_by_poppler_and_chrome_do_not_decide(self):
        text = "".join(f"\u202b{line}\u202c\n" for line, _ in LINES)
        for reader, judged in (("poppler", 3), ("pdfium", 3), ("pdf.js", 0), ("pypdf", 0)):
            result = read_back(reader, LINES, text, False)
            self.assertEqual((result["judged"], result["rule"], result["marks"]), (judged, 0, 3), reader)

    def test_extra_text_is_counted(self):
        for reader in RULES:
            result = read_back(reader, LINES, AS_WRITTEN + "The first line.\n", False)
            self.assertEqual((result["judged"], result["extra"]), (3, 1), reader)


class Report(unittest.TestCase):
    def test_extra_text_and_both_numbers_stand_in_the_table(self):
        reader = {"exact": 1, "rule": 0, "marks": 1, "letters": 1, "judged": 1, "extra": 2}
        document = {
            "name": "one-cv", "lines": 1, "bytes": 9, "same_bytes_twice": True, "ua1": None,
            "tags": {"found": 1, "extra": 7}, "readers": {name: reader for name in RULES},
        }
        table = tables({"documents": [document]})
        self.assertIn("| one | 1 | 1 (0) | 1 (0) | 1 (0) | 1 (0) | 1 | 2 / 2 / 2 / 2 / 7 |", table)

    @unittest.skipUnless(sys.platform.startswith("linux"), "the stand-in program is a script")
    def test_a_verdict_belongs_to_the_complete_path(self):
        with tempfile.TemporaryDirectory() as folder:
            folder = Path(folder).resolve()
            program = folder / "verapdf"
            program.write_text(
                f"#!{sys.executable}\n"
                "import json, sys\n"
                "jobs = [{'itemDetails': {'name': name}, 'validationResult': [{'compliant': '/good/' in name,\n"
                "         'details': {'ruleSummaries': []}}]} for name in sys.argv[5:]]\n"
                "print(json.dumps({'report': {'jobs': jobs}}))\n"
            )
            program.chmod(0o755)
            paths = [folder / "bad" / "cv.pdf", folder / "good" / "cv.pdf"]
            verdicts = check_ua(paths, program)
            self.assertEqual([verdicts[path]["compliant"] for path in paths], [False, True])


def write_pdf(path, content, tree):
    """A one page PDF whose font F maps the bytes of ASCII to themselves.

    Font G maps the small letters to capitals. The form X shows "ab" with the
    font it inherits. tree is the children of the Document element, written as PDF syntax."""
    mapping = b"1 beginbfrange <20> <7e> <0020> endbfrange"
    capitals = b"1 beginbfrange <61> <7a> <0041> endbfrange"
    stream = lambda data, more=b"": b"<< /Length %d%s >>\nstream\n%s\nendstream" % (len(data), more, data)
    font = b"<< /Type /Font /Subtype /TrueType /BaseFont /X /ToUnicode %d 0 R >>"
    objects = [
        b"<< /Type /Catalog /Pages 2 0 R /StructTreeRoot 7 0 R >>",
        b"<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Contents 4 0 R"
        b" /Resources << /Font << /F 5 0 R /G 8 0 R >> /XObject << /X 10 0 R >> >> >>",
        stream(content),
        font % 6,
        stream(mapping),
        b"<< /Type /StructTreeRoot /K << /S /Document /Pg 3 0 R /K [" + tree + b"] >> >>",
        font % 9,
        stream(capitals),
        stream(b"BT (ab) Tj ET", b" /Type /XObject /Subtype /Form /BBox [0 0 9 9]"),
    ]
    data, offsets = b"%PDF-1.7\n", []
    for number, body in enumerate(objects, 1):
        offsets.append(len(data))
        data += b"%d 0 obj\n%s\nendobj\n" % (number, body)
    table = b"".join(b"%010d 00000 n \n" % offset for offset in offsets)
    data += b"xref\n0 %d\n0000000000 65535 f \n%s" % (len(objects) + 1, table)
    data += b"trailer\n<< /Size %d /Root 1 0 R >>\nstartxref\n%d\n%%%%EOF\n" % (
        len(objects) + 1, data.index(b"xref\n"))
    path.write_bytes(data)


@unittest.skipUnless(importlib.util.find_spec("pypdf"), "pypdf is not importable")
class TagTree(unittest.TestCase):
    def blocks(self, content, tree):
        with tempfile.TemporaryDirectory() as folder:
            path = Path(folder) / "one.pdf"
            write_pdf(path, b"BT /F 10 Tf " + content + b" ET", tree)
            return tag_texts(path)

    def test_nested_replacement_text_does_not_end_the_paragraph(self):
        content = b"/P <</MCID 0>> BDC (My r) Tj /Span <</ActualText (\\351)>> BDC (xx) Tj EMC (sum) Tj EMC"
        self.assertEqual(self.blocks(content, b"<< /S /P /K 0 >>"), ["My r\u00e9sum"])

    def test_nested_pieces_and_replacement_text_of_an_element(self):
        content = b"/P <</MCID 0>> BDC (one ) Tj EMC /Span <</MCID 1>> BDC (??) Tj EMC /P <</MCID 2>> BDC ( three) Tj EMC"
        tree = b"<< /S /P /K [0 << /S /Span /ActualText (two) /K 1 >> 2] >>"
        self.assertEqual(self.blocks(content, tree), ["one two three"])

    def test_the_order_is_that_of_the_tree_not_of_the_page(self):
        content = b"/P <</MCID 0>> BDC (second) Tj EMC /P <</MCID 1>> BDC (first ) Tj EMC"
        tree = b"<< /S /P /K [<< /S /Span /K 1 >> << /S /Span /K 0 >>] >>"
        self.assertEqual(self.blocks(content, tree), ["first second"])

    def test_reversed_characters_are_turned_round_only_where_marked(self):
        content = b"/P <</MCID 0>> BDC /ReversedChars BMC [(c) 5 (ba)] TJ EMC EMC /P <</MCID 1>> BDC (cba) Tj EMC"
        self.assertEqual(self.blocks(content, b"<< /S /P /K 0 >> << /S /P /K 1 >>"), ["abc", "cba"])

    def test_replacement_text_outside_every_piece_reaches_none(self):
        piece = b" /P <</MCID 0>> BDC (llo) Tj EMC"
        for before in (
            b"/Artifact <</ActualText (He)>> BDC (xx) Tj EMC",
            b"/Span <</ActualText (He)>> BDC (xx) Tj EMC",
            b"/Span <</ActualText (H)>> BDC (x) Tj EMC /Span <</ActualText (e)>> BDC (x) Tj EMC",
        ):
            with self.subTest(before=before):
                self.assertEqual(self.blocks(before + piece, b"<< /S /P /K 0 >>"), ["llo"])

    def test_replacement_text_around_a_piece_belongs_to_it(self):
        content = b"/Span <</ActualText (He)>> BDC /P <</MCID 0>> BDC (xx) Tj EMC EMC /P <</MCID 1>> BDC (llo) Tj EMC"
        self.assertEqual(self.blocks(content, b"<< /S /P /K [0 1] >>"), ["Hello"])

    def test_the_font_is_restored_with_the_graphics_state(self):
        content = b"/P <</MCID 0>> BDC (a) Tj q /G 10 Tf (b) Tj Q (c) Tj EMC"
        self.assertEqual(self.blocks(content, b"<< /S /P /K 0 >>"), ["aBc"])

    def test_a_form_shows_text_with_the_font_it_inherits(self):
        content = b"/G 10 Tf /P <</MCID 0>> BDC /X Do EMC"
        self.assertEqual(self.blocks(content, b"<< /S /P /K 0 >>"), ["AB"])

    def test_text_beside_the_paragraphs_stays_to_be_counted(self):
        content = b"/P <</MCID 0>> BDC (line) Tj EMC /P <</MCID 1>> BDC (stray) Tj EMC /Artifact BMC (7) Tj EMC"
        self.assertEqual(self.blocks(content, b"<< /S /P /K 0 >> 1"), ["line", "stray"])


class Fonts(unittest.TestCase):
    def test_a_folder_with_other_files_is_refused(self):
        with tempfile.TemporaryDirectory() as folder:
            (Path(folder) / "NotoSans-Regular.ttf").write_bytes(b"not the font")
            with self.assertRaises(SystemExit) as refused:
                check_fonts(Path(folder))
            self.assertIn("NotoSans-Regular.ttf", str(refused.exception))


# The difficult sequences each sample must keep, so that none can leave a sample
# together with its declaration. An empty entry has none.
REQUIRED_HARD_CASES = {
    "arabic": (
        ("cv", "U+0644 U+0627"),
        ("cv", "U+0645 U+064F U+062D U+064E U+0645 U+064E U+0651 U+062F"),
    ),
    "armenian": (("cv", "U+0587"),),
    "bengali": (("cv", "U+09B0 U+200D U+09CD U+09AF"),),
    "bulgarian": (),
    "burmese": (("cv", "U+1019 U+1039 U+1015"),),
    "chinese-hong-kong": (),
    "chinese-simplified": (),
    "chinese-taiwan": (),
    "emoji-sequence": (("cv", "U+1F469 U+200D U+1F4BB"),),
    "ethiopic": (),
    "georgian": (),
    "greek": (),
    "gujarati": (("cv", "U+0A91"),),
    "gurmukhi": (("cv", "U+0A71 U+0A15"),),
    "hebrew": (("cv", "U+0045 U+0078 U+0063 U+0065 U+006C U+0020 U+05DB U+05D1 U+05E8 U+0020 U+0035"),),
    "hindi": (("cv", "U+0926 U+094D U+200C U+092D"),),
    "japanese-variant-name": (("cv", "U+845B U+E0100"),),
    "japanese": (),
    "kannada": (
        ("cv", "U+0CB0 U+200D U+0CCD U+0CAF"),
        ("cv", "U+0CCD U+200C"),
    ),
    "khmer": (("cv", "U+1796 U+17D2 U+179A"),),
    "korean": (),
    "lao": (
        ("cv", "U+0EB3"),
        ("cv", "U+0EC9"),
    ),
    "latin": (
        ("cv", "U+00E9"),
        ("cv", "U+0065 U+0301"),
        ("cv", "U+006F U+0066 U+0066 U+0069 U+0063 U+0065"),
    ),
    "malayalam": (("cv", "U+0D4D U+200C U+0D35"),),
    "marathi": (("cv", "U+0930 U+094D U+200D U+092F"),),
    "oriya": (("cv", "U+0B4D"),),
    "persian": (("cv", "U+06CC U+200C"),),
    "russian": (),
    "serbian": (("cv", "U+0408"),),
    "sindhi": (("cv", "U+062C U+0647 U+0631 U+06BB"),),
    "sinhala": (("cv", "U+0DCA U+200D U+0DBB"),),
    "tamil": (("cv", "U+0BCB"),),
    "telugu": (("cv", "U+0C4D U+200C U+0C35"),),
    "thaana": (("cv", "U+0787 U+07A6"),),
    "thai": (
        ("cv", "U+0E33"),
        ("cv", "U+0E49 U+0E33"),
        ("cv", "U+0E31 U+0E48"),
    ),
    "tibetan": (("cv", "U+0F51 U+0FA8"),),
    "urdu": (
        ("cv", "U+06C1"),
        ("cv", "U+06BA"),
    ),
    "vietnamese": (
        ("cv", "U+1ECB"),
        ("cv", "U+01B0"),
    ),
}


class Samples(unittest.TestCase):
    def test_every_sample_declares_and_holds_its_required_hard_cases(self):
        self.assertEqual(sorted(REQUIRED_HARD_CASES), sorted(path.stem for path in SAMPLES.glob("*.json")))
        for name, required in REQUIRED_HARD_CASES.items():
            sample = json.loads((SAMPLES / f"{name}.json").read_text(encoding="utf-8"))
            declared = {(c["document"], c["code_points"]): c["line"] for c in sample["hard_cases"]}
            for document, code_points in required:
                with self.subTest(sample=name, case=code_points):
                    self.assertIn((document, code_points), declared)
                    characters = "".join(chr(int(point[2:], 16)) for point in code_points.split())
                    self.assertIn(characters, sample[document][declared[document, code_points]]["text"])

    def test_no_sample_holds_a_direction_control(self):
        for path in SAMPLES.glob("*.json"):
            sample = json.loads(path.read_text(encoding="utf-8"))
            for document in ("cv", "letter"):
                for line, _ in expected_lines(sample, document):
                    self.assertFalse(set(line) & set(DIRECTION_CONTROLS), (path.stem, line))

    def test_every_sample_has_both_documents_and_its_hard_cases(self):
        paths = sorted(SAMPLES.glob("*.json"))
        self.assertGreater(len(paths), 30)
        for path in paths:
            sample = json.loads(path.read_text(encoding="utf-8"))
            with self.subTest(sample=path.stem):
                self.assertEqual(sample["sample"], path.stem)
                for document in ("cv", "letter"):
                    lines = expected_lines(sample, document)
                    self.assertGreater(len(lines), 5)
                    self.assertEqual(lines[0], (sample[document][0]["text"], False))
                    for line in sample[document]:
                        self.assertIn(line["style"], ("title", "heading", "body"))
                        self.assertEqual(line["text"], line["text"].strip())
                        self.assertNotIn("  ", line["text"])
                for case in sample["hard_cases"]:
                    characters = "".join(chr(int(point[2:], 16)) for point in case["code_points"].split())
                    self.assertIn(characters, sample[case["document"]][case["line"]]["text"], case["name"])


if __name__ == "__main__":
    unittest.main()
