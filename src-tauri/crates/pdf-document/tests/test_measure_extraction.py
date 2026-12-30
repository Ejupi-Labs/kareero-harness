"""The measurement notices what it has to notice, and the samples are whole.

Run from this folder: python3 -B -m unittest -v test_measure_extraction
No PDF reader is needed for these tests.
"""

import json
import unittest
from pathlib import Path

from measure_extraction import RULES, expected_lines, score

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


class Samples(unittest.TestCase):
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
