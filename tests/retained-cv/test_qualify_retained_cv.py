"""Portable tests of the retained CV driver using synthetic bytes and real PDFs."""

import ctypes as C
import json
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile
import time
from types import SimpleNamespace
import unittest
from unittest.mock import Mock

import qualify_retained_cv as cv


EXPECTATIONS = cv.load_expectations()
FLOWING_PAGE_ONE_LINES = 29
MEDIA = [0, 0, *cv.PAGE_SIZE]
GEOMETRY = cv.page_geometry(MEDIA, MEDIA, 0, 1)


def text_stream(lines):
    pieces = []
    for line, baseline in lines:
        pdf_string = b"".join(b"\\%03o" % c for c in line.encode("cp1252"))
        pieces.append(b"BT\n72 %d Td /F1 12 Tf (%s) Tj\nET\n" % (baseline, pdf_string))
    return b"".join(pieces)


def synthetic_pdf(pages):
    objects = {
        1: b"<< /Type /Catalog /Pages 2 0 R >>",
        2: b"<< /Type /Pages /Count %d /Kids [%s] >>" % (
            len(pages), b" ".join(b"%d 0 R" % (4 + 2 * i) for i in range(len(pages)))),
        3: b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>",
    }
    for i, lines in enumerate(pages):
        page, stream = 4 + 2 * i, 5 + 2 * i
        objects[page] = (b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595.30 841.90]"
                         b" /Resources << /Font << /F1 3 0 R >> >> /Contents %d 0 R >>" % stream)
        objects[stream] = cv.pdf_stream(text_stream(lines))
    data = b"%PDF-1.4\n"
    offsets = []
    for number, body in sorted(objects.items()):
        offsets.append(len(data))
        data += b"%d 0 obj\n" % number + body + b"\nendobj\n"
    end = len(data)
    return (data + b"xref\n0 %d\n0000000000 65535 f \n" % (len(offsets) + 1) +
            b"".join(b"%010d 00000 n \n" % offset for offset in offsets) +
            b"trailer << /Root 1 0 R /Size %d >>\nstartxref\n%d\n%%%%EOF\n" % (len(offsets) + 1, end))


def lines_at_top(lines):
    return [(line, 750 - 20 * i) for i, line in enumerate(lines)]


def regions(name):
    result = {}
    for number, locators in cv.landmarks(name, EXPECTATIONS[name]["ledger"]).items():
        block = EXPECTATIONS[name]["ledger"]
        if name == "flowing":
            block = block[:FLOWING_PAGE_ONE_LINES] if number == 1 else block[FLOWING_PAGE_ONE_LINES:]
        page = {}
        for label, text in locators.items():
            pos = block.index(text) if label != "clip-interior" else 2
            top = 80 + 20 * pos
            rect = [71, top, 460, top + 14]
            if label == "clip-interior":
                rect = [223, top + 3, 227, top + 9]
            page[label] = {"text": text, "rect": rect}
        result[number] = page
    return result


class Poppler:
    """Independent portable renderer used only by the tests."""

    def pages(self, data):
        with tempfile.TemporaryDirectory() as root:
            pdf = Path(root) / "synthetic.pdf"
            pdf.write_bytes(data)
            for i, _ in enumerate(cv.ClassicPdf(data).pages, 1):
                indices = ["-f", str(i), "-l", str(i)]
                raw = subprocess.check_output(["pdftotext", *indices, "-raw", "-nopgbrk", str(pdf), "-"], timeout=10)
                ppm = subprocess.check_output(["pdftoppm", *indices, "-singlefile", "-r", "144", str(pdf)], timeout=10)
                magic, extent, levels, pixels = ppm.split(b"\n", 3)
                assert magic == b"P6" and levels == b"255"
                meta = GEOMETRY | {"raster": [int(v) for v in extent.split()]}
                yield cv.Page(meta, raw.decode(), pixels, [])


class PdfiumTextTests(unittest.TestCase):
    def test_ctypes_handles_group_text_objects_and_shared_fonts_by_address(self):
        source = "CV\r\nAB\r\nCD"
        objects = [C.c_int(i) for i in range(3)]
        fonts = [C.c_int(i) for i in range(2)]
        # Return a fresh ctypes wrapper for each character, as PDFium does.
        handles = [C.pointer(objects[group]) if group is not None else None
                   for group in (0, 0, None, None, 1, 1, None, None, 2, 2)]

        def get_text(_page, _start, _count, buffer):
            data = (source + "\0").encode("utf-16-le")
            C.memmove(buffer, data, len(data))
            return len(source) + 1

        def get_font_data(font, buffer, length, size):
            data = (b"bold face", b"regular face")[font.contents.value]
            C.cast(size, C.POINTER(C.c_size_t))[0] = len(data)
            if buffer is not None:
                buffer[:length] = data
            return 1

        def get_bounds(obj, *bounds):
            bottom = 700 - 20 * obj.contents.value
            for bound, value in zip(bounds, (72, bottom, 110, bottom + 10)):
                C.cast(bound, C.POINTER(C.c_float))[0] = value
            return 1

        raw = SimpleNamespace(
            FPDFText_LoadPage=lambda page: page, FPDFText_ClosePage=Mock(),
            FPDFText_CountChars=lambda _page: len(source), FPDFText_GetText=get_text,
            FPDFText_GetUnicode=lambda _page, i: ord(source[i]),
            FPDFText_IsGenerated=lambda _page, i: handles[i] is None,
            FPDFText_HasUnicodeMapError=lambda _page, _i: 0,
            FPDFText_GetTextObject=lambda _page, i: handles[i],
            FPDFTextObj_GetFont=Mock(side_effect=lambda obj: C.pointer(fonts[int(obj.contents.value > 0)])),
            FPDFFont_GetIsEmbedded=lambda _font: 1, FPDFFont_GetFontData=Mock(side_effect=get_font_data),
            FPDFPageObj_GetBounds=get_bounds,
        )
        page = C.pointer(C.c_int())
        text, runs = cv.Pdfium(raw).read_text(page, {"media": [0, 0, 595, 840]})
        self.assertEqual(text, source)
        self.assertEqual(runs, [
            {"firstCharacter": 0, "text": "CV", "embedded": b"bold face", "rect": [72, 130, 110, 140]},
            {"firstCharacter": 4, "text": "AB", "embedded": b"regular face", "rect": [72, 150, 110, 160]},
            {"firstCharacter": 8, "text": "CD", "embedded": b"regular face", "rect": [72, 170, 110, 180]},
        ])
        self.assertEqual(raw.FPDFTextObj_GetFont.call_count, 3)
        self.assertEqual(raw.FPDFFont_GetFontData.call_count, 4)
        raw.FPDFText_ClosePage.assert_called_once_with(page)


@unittest.skipUnless(shutil.which("pdftotext") and shutil.which("pdftoppm"), "portable Poppler tools unavailable")
class ControlledPdfTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.decoder = Poppler()
        short = EXPECTATIONS["short"]["ledger"]
        flowing = EXPECTATIONS["flowing"]["ledger"]
        flowing_pages = (flowing[:FLOWING_PAGE_ONE_LINES], flowing[FLOWING_PAGE_ONE_LINES:])
        cls.samples = {"short": synthetic_pdf([lines_at_top(short)]),
                       "flowing": synthetic_pdf([lines_at_top(lines) for lines in flowing_pages])}
        cls.references = {name: list(cls.decoder.pages(data)) for name, data in cls.samples.items()}

    def control(self, case):
        name, page, _ = cv.PAGE_CONTROLS[case]
        locations = regions(name)
        expected = EXPECTATIONS[name]["pages"]
        clean = self.references[name]
        output = cv.derivative(self.samples[name], case, GEOMETRY, locations.get(page, {}))
        self.assertNotEqual(cv.sha(output), cv.sha(self.samples[name]))
        actual = list(self.decoder.pages(output))
        positive = cv.compare_pages(clean, expected, locations)
        self.assertEqual(positive["failures"], [])
        compared = cv.compare_pages(actual, expected, locations, clean)
        self.assertTrue(cv.control_detected(case, compared, expected, positive), compared["failures"])
        return compared

    def test_interior_paint_clip_fails_landmark_with_full_ordered_text(self):
        compared = self.control("clip")
        self.assertEqual(compared["pages"][0]["text"], EXPECTATIONS["short"]["pages"][0]["text"])
        self.assertGreater(compared["pages"][0]["regions"]["accent"]["changedPixels"], 0)

    def test_blank_page_keeps_page_count_and_fails_page_two(self):
        compared = self.control("blank")
        self.assertEqual(len(compared["pages"]), 2)
        self.assertFalse(compared["pages"][1]["text"])
        self.assertEqual(compared["pages"][1]["frame"]["ink"]["pixels"], 0)

    def test_extra_nonblank_page_preserves_first_two_pages(self):
        compared = self.control("extra")
        self.assertEqual(compared["failures"], [{"page": 3, "check": "unexpected-page"}])

    def test_missing_tail_leaves_nonblank_page_two(self):
        compared = self.control("missing-tail")
        self.assertNotIn("reconciled", compared["pages"][1]["text"])
        self.assertGreater(compared["pages"][1]["frame"]["ink"]["pixels"], 0)

    def test_reordered_tail_keeps_both_paragraphs_and_changes_first_tail_landmark(self):
        compared = self.control("reordered-tail")
        text = compared["pages"][1]["text"]
        self.assertLess(text.index("reconciled"), text.index("marked"))
        self.assertGreater(compared["pages"][1]["regions"]["preceding"]["changedPixels"], 0)

    def test_unchanged_control_cannot_pass_detection(self):
        name = "short"
        pages = self.references[name]
        expected = EXPECTATIONS[name]["pages"]
        positive = cv.compare_pages(pages, expected, regions(name), pages)
        self.assertFalse(cv.control_detected("clip", positive, expected, positive))

    def test_repeat_uses_pixels_and_lines_and_keeps_distinct_pdf_digests(self):
        name = "short"
        raw = self.samples[name]
        edited_container = cv.ClassicPdf(raw).update({3: cv.ClassicPdf(raw).object(3)})
        self.assertNotEqual(cv.sha(raw), cv.sha(edited_container))
        reference = self.references[name]
        expected = EXPECTATIONS[name]["pages"]
        first = cv.compare_pages(reference, expected, regions(name), reference)
        second = cv.compare_pages(list(self.decoder.pages(edited_container)), expected, regions(name), reference)
        self.assertTrue(cv.compare_repeat(first, second)["matches"])
        clipped = self.control("clip")
        self.assertFalse(cv.compare_repeat(first, clipped)["matches"])
        self.assertNotEqual(first["pages"][0]["pixelSha256"], clipped["pages"][0]["pixelSha256"])

    def test_reference_proposal_binds_every_complete_page_before_any_review(self):
        with tempfile.TemporaryDirectory() as root:
            root = Path(root).resolve()
            capture = cv.Journal(root / "capture", {})
            candidate = {"synthetic": "portable comparison"}
            files, all_regions = {}, {}
            for name in cv.SPECIMENS:
                scope = {"specimen": {"specimen": name}, "candidate": cv.key(candidate)}
                run = cv.Journal(capture.root / name, scope)
                data = self.samples.get(name) or synthetic_pdf([lines_at_top(EXPECTATIONS[name]["ledger"])])
                pdf = run.root / "inspection.pdf"
                cv.write_new(pdf, data)
                pages, images = cv.inspect_pages(self.decoder, data, run.root / "pages")
                evaluation = cv.compare_pages(pages, EXPECTATIONS[name]["pages"], {})
                self.assertEqual(evaluation["failures"], [])
                run.finish("automated-checks-met", "independent_review_pending", attempt=scope,
                           configuration=cv.sha(b"portable"), pdf=cv.artifact(capture.root, pdf),
                           pageArtifacts=images, evaluation=evaluation)
                files[name] = cv.artifact(capture.root, run.root / "result.json")
                all_regions[name] = {str(number): labels for number, labels in regions(name).items()}
            capture.finish("reference-captured", "independent_review_pending", candidate=candidate,
                           procedure=cv.procedure_identity(), attempts=files)
            proposal = cv.Journal(root / "proposal", {})
            digest = cv.artifact(root, capture.root / "result.json")["sha256"]
            cv.reference_proposal(proposal, {"referenceRun": str(capture.root), "referenceRunSha256": digest,
                                             "regions": all_regions}, EXPECTATIONS)
            result = cv.read_json(proposal.root / "result.json")
            self.assertEqual(result["outcome"], "reference-proposed")
            self.assertEqual([len(result["references"][name]["pages"]) for name in cv.SPECIMENS], [1, 2, 1])
            self.assertEqual(result["references"]["flowing"]["expected"], EXPECTATIONS["flowing"])
            self.assertNotIn("decisions", result)


class ConversionBoundaryTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name).resolve()
        self.source = self.root / cv.FILENAME
        cv.write_new(self.source, b"synthetic retained input")
        self.opened = cv.snapshot(self.source, 65536)
        self.binding = {"byteCount": len(self.opened.data), "sha256": cv.sha(self.opened.data)}
        self.stale = synthetic_pdf([[("Known old page", 750)]])
        self.journal = cv.Journal(self.root / "attempt", {"binding": self.binding})
        self.journal.complete("source")
        self.journal.complete("tools")

    def launch_fault(self, case):
        def launch(_path, _profile, out, deadline):
            self.assertEqual((out / cv.PDF_NAME).read_bytes(), self.stale)
            self.assertTrue(list(self.journal.root.glob("*-stale-injected.json")))
            start = time.time_ns()
            with subprocess.Popen(cv.portable_fault_arguments(case)) as process:
                try:
                    code = process.wait(deadline)
                    timeout = False
                except subprocess.TimeoutExpired:
                    process.terminate()
                    code = process.wait(2)
                    timeout = True
                self.assertIsNotNone(process.poll())
            return {"launched": True, "timeout": timeout, "cleanup": True, "terminatedOwnedTree": timeout,
                    "exit": code, "treeExitCodes": [code], "deadlineSeconds": deadline,
                    "issue": None, "launchNs": start, "exitNs": time.time_ns(), "processes": []}
        return launch

    def stage(self, case, launch, **options):
        return cv.stage_output(self.journal, case, self.opened, self.source, self.binding, launch, self.stale, **options)

    def assert_no_pdf_admission(self, reason, stage):
        self.assertEqual(self.journal.stage, stage)
        self.assertFalse((self.journal.root / "inspection.pdf").is_file())
        self.assertTrue(list(self.journal.root.glob("*-source-rechecked.json")))
        finished = self.journal.finish("failed", reason)
        self.assertNotIn("decoded", finished["completed"])
        self.assertNotIn("review", finished["completed"])
        self.assertEqual(finished["lastCompletedStage"], "ready" if stage == "conversion" else "tools")

    def test_occupied_expected_leaf_refuses_without_launch(self):
        with self.assertRaisesRegex(cv.Hold, "^output_occupied$"):
            self.stage("output-occupied", lambda *_: self.fail("launched with occupied output"))
        self.assert_no_pdf_admission("output_occupied", "ready")
        stale = self.journal.root / "restricted" / "output" / cv.PDF_NAME
        self.assertEqual(cv.sha(stale.read_bytes()), cv.sha(self.stale))

    def test_nonzero_exit_excludes_valid_stale_pdf_after_empty_check(self):
        with self.assertRaisesRegex(cv.Hold, "^conversion_nonzero$"):
            self.stage("conversion-failed", self.launch_fault("conversion-failed"))
        self.assert_no_pdf_admission("conversion_nonzero", "conversion")

    def test_timeout_excludes_valid_stale_pdf_after_owned_child_is_reaped(self):
        with self.assertRaisesRegex(cv.Hold, "^conversion_timeout$"):
            self.stage("conversion-timeout", self.launch_fault("conversion-timeout"), deadline=.1)
        self.assert_no_pdf_admission("conversion_timeout", "conversion")
        receipt = cv.read_json(next(self.journal.root.glob("*-conversion-observed.json")))["facts"]
        self.assertTrue(receipt["timeout"] and receipt["cleanup"] and receipt["terminatedOwnedTree"])

    def test_interruption_preserves_last_stage_and_rechecks_retained_and_staged_bytes(self):
        def interrupt(*_):
            raise KeyboardInterrupt

        with self.assertRaises(KeyboardInterrupt):
            self.stage(None, interrupt)
        self.assert_no_pdf_admission("interrupted", "conversion")

    def test_source_file_replacement_with_identical_bytes_is_detected(self):
        def replace(*_):
            replacement = self.source.with_suffix(".temporary")
            replacement.write_bytes(self.opened.data)
            replacement.replace(self.source)
            raise KeyboardInterrupt

        with self.assertRaisesRegex(cv.Hold, "^source_changed_after_attempt$"):
            self.stage(None, replace)

    def test_fresh_valid_pdf_snapshot_is_bound_to_opened_bytes(self):
        def convert(_path, _profile, out, deadline):
            start = time.time_ns()
            (out / cv.PDF_NAME).write_bytes(self.stale)
            return {"launched": True, "timeout": False, "cleanup": True, "terminatedOwnedTree": False,
                    "exit": 0, "treeExitCodes": [0], "deadlineSeconds": deadline, "issue": None,
                    "launchNs": start, "exitNs": time.time_ns(), "processes": []}
        # Use the independent classic structure check in this portable test. Windows also calls native PDFium.
        path, frozen = self.stage(None, convert, parse=cv.ClassicPdf)
        self.assertEqual(path.read_bytes(), self.stale)
        self.assertEqual(frozen.public["sha256"], cv.sha(self.stale))
        self.assertEqual(self.journal.stages[-1], "fresh_pdf")

    def test_success_without_output_cannot_advance_past_conversion(self):
        def no_output(*_):
            return {"launched": True, "timeout": False, "cleanup": True, "terminatedOwnedTree": False,
                    "exit": 0, "treeExitCodes": [0], "deadlineSeconds": 60, "issue": None,
                    "launchNs": 1, "exitNs": 2, "processes": []}
        with self.assertRaisesRegex(cv.Hold, "^fresh_pdf_missing_or_extra_output$"):
            self.stage(None, no_output)
        self.assertEqual(self.journal.stages[-1], "conversion")
        self.assertFalse(list(self.journal.root.glob("*-decoded.json")))

    def test_unparseable_fresh_file_never_completes_fresh_pdf_stage(self):
        def malformed(_path, _profile, out, deadline):
            start = time.time_ns()
            (out / cv.PDF_NAME).write_bytes(b"not a PDF")
            return {"launched": True, "timeout": False, "cleanup": True, "terminatedOwnedTree": False,
                    "exit": 0, "treeExitCodes": [0], "deadlineSeconds": deadline, "issue": None,
                    "launchNs": start, "exitNs": time.time_ns(), "processes": []}

        with self.assertRaisesRegex(cv.Hold, "^pdf_header_missing$"):
            self.stage(None, malformed, parse=cv.ClassicPdf)
        self.assertEqual(self.journal.stages[-1], "conversion")

    def test_failed_cleanup_blocks_session_even_when_source_recheck_fails(self):
        def failed_cleanup(*_):
            self.source.write_bytes(b"changed")
            return {"launched": True, "timeout": True, "cleanup": False, "terminatedOwnedTree": True,
                    "exit": None, "treeExitCodes": [], "deadlineSeconds": 60, "issue": None,
                    "launchNs": 1, "exitNs": 2, "processes": []}

        with self.assertRaisesRegex(cv.Hold, "^source_changed_after_attempt$"):
            self.stage(None, failed_cleanup)
        self.assertTrue(self.journal.session_blocked)


class StageControlTests(unittest.TestCase):
    def test_unavailable_writer_and_wrong_version_withhold_conversion(self):
        with tempfile.TemporaryDirectory() as root:
            root = Path(root).resolve()
            run = SimpleNamespace(root=root, run_id="synthetic-stage-control")
            bindings = {}
            for name in ("short", "replacement"):
                version = root / name
                version.mkdir()
                path = version / cv.FILENAME
                path.write_bytes(name.encode())
                bindings[name] = {"filename": cv.FILENAME, "fileVersionId": name, "byteCount": len(name),
                                  "sha256": cv.sha(name.encode())}

            def reopen(name, _output):
                path = root / name / cv.FILENAME
                return path, cv.snapshot(path, 1024)

            store = SimpleNamespace(bindings=bindings, reopen=reopen)
            tools = SimpleNamespace(preflight={"candidate": "unit-test"},
                                    verify_decoder=lambda: self.fail("decoder ran after a refusal"))
            for case, last in (("writer-unavailable", "source"), ("wrong-version", "desktop")):
                report, retained = cv.attempt(run, case, "short", store, tools, EXPECTATIONS, control=case)
                self.assertIsNone(retained)
                self.assertEqual(report["outcome"], "control-detected")
                self.assertEqual(report["inspection"], "withheld")
                self.assertEqual(report["lastCompletedStage"], last)
                self.assertIn("conversion", report["unobserved"])


def small_truetype(shapes):
    glyphs = []
    for advance, x in shapes:
        # A triangle with distinct sides and a known horizontal advance.
        glyph = struct.pack(">hhhhhhh", 1, 0, 0, x, 20, 2, 0)
        glyph += b"\x01" * 3 + struct.pack(">6h", 0, x, -x, 0, 0, 20)
        glyphs.append((advance, glyph + b"\0"))
    offsets = [0, 0]
    for _, glyph in glyphs:
        offsets.append(offsets[-1] + len(glyph))
    count = len(shapes) + 1
    head, hhea, maxp = bytearray(54), bytearray(36), bytearray(6)
    struct.pack_into(">H", head, 18, 1000)
    struct.pack_into(">h", head, 50, 1)
    struct.pack_into(">H", hhea, 34, count)
    struct.pack_into(">H", maxp, 4, count)
    tables = {b"head": head, b"hhea": hhea, b"maxp": maxp,
              b"loca": struct.pack(f">{len(offsets)}I", *offsets),
              b"hmtx": b"\0" * 4 + b"".join(struct.pack(">Hh", a, 0) for a, _ in glyphs),
              b"glyf": b"".join(glyph for _, glyph in glyphs)}
    fields = bytearray(struct.pack(">4sHHHH", b"\0\x01\0\0", len(tables), 0, 0, 0))
    data = bytearray()
    start = len(fields) + len(tables) * 16
    for tag, table in tables.items():
        fields.extend(struct.pack(">4sIII", tag, 0, start + len(data), len(table)))
        data.extend(table)
    return bytes(fields + data)


class EffectiveFontTests(unittest.TestCase):
    def test_selected_fonts_are_matched_by_outlines_and_metrics_for_actual_runs(self):
        regular = [(500, 60), (501, 70), (502, 80)]
        bold = [(600, 60), (601, 70), (602, 80)]
        inventory = []
        declared = {}
        for role, shapes in (("regular", regular), ("bold", bold)):
            full = small_truetype([*shapes, (800, 70)])
            (font,) = cv.sfnt_faces(full)
            unit, outlines = font.signatures()
            described = {"sha256": cv.sha(full), "postscript": "Synthetic-" + role, "faceIndex": 0}
            inventory.append({"unit": unit, "outlines": outlines, "public": described})
            declared[role] = described
        runs = [{"text": "Title", "rect": [72, 80, 120, 100], "embedded": small_truetype(bold)},
                {"text": "Body", "rect": [72, 120, 120, 140], "embedded": small_truetype(regular)}]
        selected, evidence = cv.reconcile_fonts([cv.Page(GEOMETRY, "", b"", runs)], inventory, declared)
        self.assertEqual(selected, declared)
        self.assertEqual([r["role"] for r in evidence], ["bold", "regular"])
        self.assertTrue(all(r["matchedOutlines"] == 3 for r in evidence))
        with self.assertRaisesRegex(cv.Hold, "^effective_font_attribution_unresolved$"):
            cv.reconcile_fonts([cv.Page(GEOMETRY, "", b"", runs)], [*inventory, inventory[1]], declared)


class EvidenceTests(unittest.TestCase):
    def test_same_name_bytes_refused_under_original_identity(self):
        with tempfile.TemporaryDirectory() as root:
            path = Path(root).resolve() / cv.FILENAME
            path.write_bytes(b"replacement")
            readback = cv.snapshot(path, 4096)
            with self.assertRaisesRegex(cv.Hold, "^requested_version_mismatch$"):
                cv.verify_source(readback, {"byteCount": 11, "sha256": cv.sha(b"old-version")})
            cv.verify_source(readback, {"byteCount": 11, "sha256": cv.sha(b"replacement")})

    def test_append_only_attempts_keep_old_receipt_when_retry_fails(self):
        with tempfile.TemporaryDirectory() as root:
            root = Path(root).resolve()
            first = cv.Journal(root / "original", {})
            first.complete("source")
            first.finish("automated-checks-met", "review_pending")
            retained = cv.artifact(root, first.root / "result.json")
            retry = cv.Journal(root / "retry", {})
            retry.begin("source")
            retry.finish("failed", "requested_version_mismatch")
            with self.assertRaises(FileExistsError):
                first.finish("failed", "late_write")
            self.assertEqual(cv.strict_json(cv.artifact_read(root, retained))["outcome"], "automated-checks-met")

    def test_changed_reference_artifact_and_escape_are_refused(self):
        with tempfile.TemporaryDirectory() as root:
            root = Path(root).resolve()
            file = root / "reference.txt"
            file.write_bytes(b"original")
            entry = cv.artifact(root, file)
            self.assertEqual(cv.artifact_read(root, entry), b"original")
            file.write_bytes(b"modified")
            with self.assertRaisesRegex(cv.Hold, "^artifact_digest_mismatch$"):
                cv.artifact_read(root, entry)
            with self.assertRaisesRegex(cv.Hold, "^unsafe_artifact_reference$"):
                cv.artifact_read(root, entry | {"path": "../reference.txt"})

    def test_reference_rectangles_cover_fixed_landmarks_and_hold_bad_clip(self):
        good = {"1": regions("short")[1]}
        page = cv.Page(GEOMETRY, "", b"", [])
        self.assertEqual(cv.validate_regions("short", EXPECTATIONS["short"], good, [page]), regions("short"))
        bad = {"1": good["1"] | {"clip-interior": {"text": "café", "rect": [10, 10, 30, 30]}}}
        with self.assertRaisesRegex(cv.Hold, "^clip_is_not_localized$"):
            cv.validate_regions("short", EXPECTATIONS["short"], bad, [page])

    def test_review_with_missing_or_conflicting_proposal_cannot_freeze(self):
        with tempfile.TemporaryDirectory() as root:
            root = Path(root).resolve()
            proposal = cv.Journal(root / "proposal", {})
            proposal.finish("reference-proposed", "reference_reviews_pending", procedure=cv.procedure_identity(),
                            sourceRunSha256=cv.sha(b"expected"))
            pending = cv.Journal(root / "freeze", {})
            cases = {"proposal": str(proposal.root), "proposalSha256": cv.sha(b"wrong")}
            with self.assertRaisesRegex(cv.Hold, "^previous_manifest_digest_mismatch$"):
                cv.freeze_reference(pending, cases)
            self.assertFalse((pending.root / "result.json").exists())

    def test_png_canonical_rgb_round_trip_and_checksum(self):
        rgb = bytes([255, 255, 255, 0, 1, 2, 255, 1, 70, 50, 90, 100])
        encoded = cv.png(rgb, 2, 2)
        self.assertEqual(cv.read_png(encoded, 2, 2), rgb)
        with self.assertRaises(cv.Hold):
            cv.read_png(encoded[:-5] + b"\0" * 5, 2, 2)

    def test_frame_uses_half_pixel_centers_and_luminance(self):
        width, height = GEOMETRY["raster"]
        rgb = bytearray(b"\xff" * width * height * 3)
        for x, color in ((142, (224, 224, 224)), (143, (223, 223, 223)), (144, (100, 255, 0))):
            i = (200 * width + x) * 3
            rgb[i:i + 3] = bytes(color)
        page = cv.Page(GEOMETRY, "", bytes(rgb), [])
        measured, _ = cv.frame_stats(cv.ink_mask(page), page)
        self.assertEqual(measured["ink"]["pixels"], 2)
        self.assertEqual(measured["outerBands"]["left"]["intrusion"], .25)
        self.assertTrue(measured["matches"])
        i = (200 * width + 142) * 3
        rgb[i:i + 3] = b"\0\0\0"
        page.rgb = bytes(rgb)
        self.assertFalse(cv.frame_stats(cv.ink_mask(page), page)[0]["matches"])

    def test_text_normalization_keeps_accents_order_and_original_line_boundaries(self):
        self.assertEqual(cv.normalized("cafe\u0301\u00a0&\n stock"), "café & stock")
        self.assertNotEqual(cv.normalized("Cafe & stock"), "café & stock")
        self.assertEqual(cv.boundary_lines("\n café  &\r\n\r\nstock"), ["café &", "stock"])

    def test_empty_platform_scope_is_incomplete_and_manifest_has_no_local_paths(self):
        if sys.platform == "win32":
            self.skipTest("portable platform refusal applies outside Windows")
        with tempfile.TemporaryDirectory() as root:
            root = Path(root).resolve()
            cases = root / "cases.json"
            cases.write_text("{}", encoding="utf-8")
            evidence = root / "evidence"
            status = cv.main(["--phase", "reference", "--cases", str(cases), "--evidence", str(evidence),
                              "--candidate", str(cases), "--toolchain", str(cases), "--fixture-executable", str(cases)])
            self.assertEqual(status, 2)
            result = cv.read_json(evidence / "result.json")
            self.assertEqual(result["outcome"], "incomplete")
            self.assertIsNone(result["lastCompletedStage"])
            self.assertEqual(result["unobserved"], list(cv.STAGES))
            self.assertNotIn(str(root), json.dumps(result))


if __name__ == "__main__":
    unittest.main()
