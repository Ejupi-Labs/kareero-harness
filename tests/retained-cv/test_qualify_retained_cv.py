"""Portable tests of the retained CV driver using synthetic bytes and real PDFs."""

import ctypes as C
from contextlib import contextmanager, nullcontext, redirect_stdout
from datetime import datetime, timezone
import io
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
from unittest.mock import Mock, patch
import uuid
import xml.etree.ElementTree as ET
import zipfile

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


def portable_fault(case, deadline):
    wall = time.time_ns()
    start = time.monotonic()
    proof = None
    with subprocess.Popen(cv.portable_fault_arguments(case)) as process:
        try:
            code = process.wait(deadline)
        except subprocess.TimeoutExpired:
            assert process.poll() is None
            elapsed = time.monotonic() - start
            process.terminate()
            code = process.wait(2)
            proof = {"active": 1, "total": 1, "terminationAccepted": True,
                     "secondsAfterCutoff": elapsed - deadline, "terminationCode": code}
        assert process.poll() == code
    return {"launched": True, "timeout": bool(proof), "cleanup": True, "terminatedOwnedTree": bool(proof),
            "exit": code, "treeExitCodes": [code], "deadlineSeconds": deadline, "deadlineProof": proof,
            "finalAccounting": {"active": 0, "total": 1}, "issue": None,
            "launchNs": wall, "exitNs": time.time_ns(), "processes": []}


def portable_guard(path):
    return path.open("rb")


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

    def test_repeat_rejects_two_empty_page_evaluations(self):
        empty = {"pages": [], "failures": [], "wholeText": ""}
        self.assertEqual(cv.compare_repeat(empty, empty), {"matches": False, "differences": [{"check": "page-count"}]})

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
            return portable_fault(case, deadline)
        return launch

    def stage(self, case, launch, **options):
        options.setdefault("guard", portable_guard)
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
        self.assertEqual(receipt["deadlineProof"]["active"], 1)
        self.assertEqual(receipt["finalAccounting"]["active"], 0)
        self.assertEqual(receipt["treeExitCodes"], [receipt["deadlineProof"]["terminationCode"]])

    def test_timeout_with_no_live_job_at_cutoff_cannot_detect_control(self):
        with self.assertRaisesRegex(cv.Hold, "^timeout_control_unobserved$") as held:
            self.stage("conversion-timeout", lambda *args: portable_fault("conversion-failed", args[-1]))
        self.assertEqual(held.exception.outcome, "incomplete")
        self.assert_no_pdf_admission("timeout_control_unobserved", "conversion")

    def test_live_cutoff_with_unaccounted_exit_cannot_detect_control(self):
        def unaccounted(*args):
            return portable_fault("conversion-timeout", args[-1]) | {"treeExitCodes": []}

        with self.assertRaisesRegex(cv.Hold, "^timeout_control_unobserved$"):
            self.stage("conversion-timeout", unaccounted, deadline=.1)
        self.assert_no_pdf_admission("timeout_control_unobserved", "conversion")

    def test_unavailable_staged_guard_withholds_launch(self):
        def unavailable(_path):
            raise cv.Hold("writer_input_guard_unavailable")

        with self.assertRaisesRegex(cv.Hold, "^writer_input_guard_unavailable$"):
            self.stage(None, lambda *_: self.fail("conversion launched"), guard=unavailable)
        self.assertEqual(self.journal.stage, "ready")

    def test_verified_staged_handle_stays_open_during_launch_and_native_reopen(self):
        held = None

        @contextmanager
        def lifecycle(path):
            nonlocal held
            with path.open("rb") as held:
                yield held

        cold = self.journal.root / "cold"
        cold.mkdir()
        cv.write_new(cold / "cold-read.json", b"{}")
        cv.write_new(cold / cv.FILENAME, self.opened.data)

        def launch(path, *_):
            self.assertFalse(held.closed)
            self.assertEqual(cv.file_identity(held), cv.snapshot(path, 65536).facts["identity"])
            raise KeyboardInterrupt

        def reopen():
            self.assertFalse(held.closed)
            return cold / cv.FILENAME, self.opened

        with self.assertRaises(KeyboardInterrupt):
            self.stage(None, launch, guard=lifecycle, reopen=reopen)
        self.assertTrue(held.closed)
        self.assertTrue(cv.read_json(next(self.journal.root.glob("*-source-rechecked.json")))["facts"]["stagedGuardHeld"])

    def test_staged_path_guard_allows_read_sharing_and_denies_writers_and_renames(self):
        path = self.root / "owning-stage" / cv.FILENAME
        held = {}

        @contextmanager
        def share(entry, access, sharing, directory=False):
            held[entry] = (access, sharing, directory)
            try:
                yield entry
            finally:
                held.pop(entry)

        with patch.object(cv, "win_path_handle", share), cv.writer_path_handles(path) as opened:
            self.assertEqual(opened, path)
            # A Writer read can share this object. A transient replacement needs delete access.
            self.assertEqual(held[path], (0x80000000, 1, False))
            self.assertEqual(set(held) - {path}, set(path.parents[:-1]))
            self.assertTrue(all(access and directory and not sharing & 4
                                for entry, (access, sharing, directory) in held.items() if entry != path))
        self.assertFalse(held)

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

    def test_pdf_created_after_owned_exit_and_before_cleanup_observation_is_rejected(self):
        def late_pdf(_path, _profile, out, deadline):
            path = out / cv.PDF_NAME
            path.write_bytes(self.stale)
            created = cv.snapshot(path, cv.MAX_PDF).facts["createdNs"]
            return {"launched": True, "timeout": False, "cleanup": True, "terminatedOwnedTree": False,
                    "exit": 0, "treeExitCodes": [0], "deadlineSeconds": deadline, "issue": None,
                    "launchNs": created - 10_000, "exitNs": created - 100, "observedNs": created + 100,
                    "processExitNs": {1: created - 100}, "processes": []}

        with self.assertRaisesRegex(cv.Hold, "^pdf_creation_outside_owned_conversion$"):
            self.stage(None, late_pdf, parse=cv.ClassicPdf)
        self.assertEqual(self.journal.stage, "fresh_pdf")
        self.assertFalse((self.journal.root / "inspection.pdf").exists())
        recorded = cv.read_json(next((self.journal.root / "restricted").glob("*-conversion-observed.json")))
        self.assertLess(recorded["exitNs"], recorded["observedNs"])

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

    def test_cleanup_hold_survives_conversion_journal_failure_and_new_evidence(self):
        state = self.root / "sessions"
        state.mkdir()
        identity = {"syntheticLogon": 1}
        session = cv.SessionConversion(state, identity)
        record = self.journal.record

        def fail_observation(name, *args):
            if name == "conversion-observed":
                raise OSError("synthetic journal interruption")
            return record(name, *args)

        def unresolved(*args):
            self.assertTrue(session.marker.is_file())
            return portable_fault("conversion-failed", args[-1]) | {"cleanup": False}

        with patch.object(self.journal, "record", fail_observation), self.assertRaises(OSError):
            self.stage("conversion-failed", unresolved, session=session)
        self.assertTrue(self.journal.session_blocked)
        restarted = cv.SessionConversion(state, identity)
        with self.assertRaisesRegex(cv.Hold, "^conversion_session_cleanup_unconfirmed$"):
            restarted.require_released()
        with self.assertRaisesRegex(cv.Hold, "^conversion_session_cleanup_unconfirmed$"):
            restarted.run(lambda: self.fail("started a second conversion"))
        cv.SessionConversion(state, {"syntheticLogon": 2}).require_released()

    def test_confirmed_owned_exit_releases_the_same_session(self):
        session = cv.SessionConversion(self.root, {"syntheticLogon": 1})
        with self.assertRaisesRegex(cv.Hold, "^conversion_nonzero$"):
            self.stage("conversion-failed", self.launch_fault("conversion-failed"), session=session)
        cv.SessionConversion(self.root, {"syntheticLogon": 1}).require_released()


class SimulatedWindowsJob(cv.Windows):
    """Portable Win32 boundary double. The driver's creation and cleanup code runs unchanged."""

    started = 116444736000000100

    def __init__(self, *, interrupt_creation=False, confirmed_exit=True, exit_before_cutoff=False, owned_child=False):
        self.interrupt_creation = interrupt_creation
        self.confirmed_exit = confirmed_exit
        self.exit_before_cutoff = exit_before_cutoff
        self.owned_child = owned_child
        self.log = []
        self.clock = 1.0
        self.active = self.total = self.exit = 0
        self.attached = False

    def call(self, name, *_signature):
        def invoke(*args):
            self.log.append(name)
            if name == "CreateJobObjectW":
                return 11
            if name == "CreateIoCompletionPort":
                return 12
            if name == "SetInformationJobObject":
                if args[1] == 9:
                    assert args[2]._obj.basic.flags == 0x2000
                return True
            if name == "InitializeProcThreadAttributeList":
                args[3]._obj.value = 128
                return args[0] is not None
            if name == "UpdateProcThreadAttribute":
                assert args[2] == 0x0002000D and args[3]._obj[0] == 11
                self.attached = True
                return True
            if name == "CreateProcessW":
                assert self.attached and args[5] & 4 and args[5] & 0x00080000
                assert args[-2]._obj.attributes
                info = args[-1]._obj
                info.process, info.thread, info.pid = 21, 22, 23
                self.active = self.total = 1
                if self.interrupt_creation:
                    raise KeyboardInterrupt
                return True
            if name == "DeleteProcThreadAttributeList":
                return
            if name == "QueryInformationJobObject":
                args[2]._obj.active, args[2]._obj.total = self.active, self.total
                return True
            if name == "IsProcessInJob":
                args[2]._obj.value = self.attached
                return True
            if name == "ResumeThread":
                return 1
            if name == "GetQueuedCompletionStatus":
                if self.owned_child:
                    if self.total == 1:
                        self.active = self.total = 2
                        args[1]._obj.value, args[3]._obj.value = 6, 24
                    else:
                        self.active = 0
                    return True
                if self.exit_before_cutoff:
                    self.active = 0
                # The observer resumed after cutoff.
                self.clock += 2
                return True
            if name == "TerminateJobObject":
                self.active, self.exit = 0, args[1]
                return True
            if name == "WaitForSingleObject":
                assert args[0] in (21, 31)
                return 0 if self.active == 0 and self.confirmed_exit else 258
            if name == "GetExitCodeProcess":
                args[1]._obj.value = self.exit
                return True
            if name == "GetProcessTimes":
                start = self.started if args[0] == 21 else self.started + 4
                for arg, value in zip(args[1:3], (start, start + 1), strict=True):
                    arg._obj.dwHighDateTime, arg._obj.dwLowDateTime = divmod(value, 2**32)
                return True
            raise AssertionError(name)

        return invoke

    def close(self, handle):
        self.log.append(("close", handle))

    def inspect(self, pid, handle, _parent):
        return {"pid": pid, "started": self.started if handle == 21 else self.started + 4}

    def processes(self):
        return {24: {"parent": 23}}

    def open(self, _access, _inherit, pid):
        assert pid == 24
        return 31


class OwnedJobTests(unittest.TestCase):
    def observe_job(self, job):
        class CutoffThread:
            def __init__(self, target, args, daemon):
                self.target, self.args = target, args
                assert daemon

            def start(self):
                pass

            def join(self):
                self.target(*self.args)

        with patch.object(cv.time, "monotonic", lambda: job.clock), patch.object(cv.threading, "Thread", CutoffThread):
            return job.run_job([Path(sys.executable)], Path.cwd(), 1, lambda row: row, is_writer=False)

    def test_creation_interruption_terminates_atomically_attached_suspended_child_and_waits_for_exit(self):
        job = SimulatedWindowsJob(interrupt_creation=True)
        result = self.observe_job(job)
        self.assertEqual(result["issue"].reason, "conversion_interrupted")
        self.assertTrue(result["launched"] and result["cleanup"])
        self.assertEqual(result["treeExitCodes"], [124])
        self.assertNotIn("ResumeThread", job.log)
        self.assertLess(job.log.index("UpdateProcThreadAttribute"), job.log.index("CreateProcessW"))
        self.assertLess(job.log.index("TerminateJobObject"), job.log.index("WaitForSingleObject"))
        self.assertLess(job.log.index("WaitForSingleObject"), job.log.index(("close", 21)))

    def test_creation_interruption_without_positive_root_exit_cannot_release_session(self):
        job = SimulatedWindowsJob(interrupt_creation=True, confirmed_exit=False)
        with tempfile.TemporaryDirectory() as root:
            session = cv.SessionConversion(Path(root).resolve(), {"syntheticLogon": 1})
            result = session.run(self.observe_job, job)
            self.assertFalse(result["cleanup"])
            self.assertEqual(result["treeExitCodes"], [])
            with self.assertRaisesRegex(cv.Hold, "^conversion_session_cleanup_unconfirmed$"):
                session.require_released()

    def test_late_observer_of_ended_job_has_no_timeout_proof(self):
        result = self.observe_job(SimulatedWindowsJob(exit_before_cutoff=True))
        self.assertEqual(result["issue"].reason, "conversion_cutoff_unobserved")
        self.assertFalse(result["timeout"] or result["terminatedOwnedTree"])
        self.assertTrue(result["cleanup"])
        self.assertIsNone(result["deadlineProof"])

    def test_live_job_at_cutoff_has_accepted_termination_and_accounted_exit(self):
        result = self.observe_job(SimulatedWindowsJob())
        self.assertIsNone(result["issue"])
        self.assertTrue(result["timeout"] and result["cleanup"])
        self.assertEqual(result["deadlineProof"]["active"], 1)
        self.assertTrue(result["deadlineProof"]["terminationAccepted"])
        self.assertEqual(result["finalAccounting"], {"active": 0, "total": 1})
        self.assertEqual(result["treeExitCodes"], [124])
        self.assertEqual(result["processExitNs"], {23: 10_100})
        self.assertEqual(result["exitNs"], 10_100)
        self.assertGreater(result["observedNs"], result["exitNs"])

    def test_owned_tree_freshness_uses_latest_reaped_child_exit(self):
        result = self.observe_job(SimulatedWindowsJob(owned_child=True))
        self.assertIsNone(result["issue"])
        self.assertTrue(result["cleanup"])
        self.assertEqual(result["processExitNs"], {23: 10_100, 24: 10_500})
        self.assertEqual(result["exitNs"], 10_500)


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
    def font_runs(self, collection=False):
        regular = [(500, 60), (501, 70), (502, 80)]
        bold = [(600, 60), (601, 70), (602, 80)]
        standalone = [small_truetype([*shapes, (800, 70)]) for shapes in (regular, bold)]
        if collection:
            data = bytearray(struct.pack(">4s4I", b"ttcf", 0x10000, 2, 20, 20 + len(standalone[0])))
            for sfnt in standalone:
                face = bytearray(sfnt)
                for number in range(struct.unpack_from(">H", face, 4)[0]):
                    offset = 12 + number * 16 + 8
                    struct.pack_into(">I", face, offset, len(data) + struct.unpack_from(">I", face, offset)[0])
                data.extend(face)
            standalone = [bytes(data)]
        inventory = []
        declared = {}
        faces = [(full, font) for full in standalone for font in cv.sfnt_faces(full)]
        for role, (full, font) in zip(("regular", "bold"), faces, strict=True):
            unit, outlines = font.signatures()
            described = {"sha256": cv.sha(full), "postscript": "Synthetic-" + role, "faceIndex": font.index}
            inventory.append({"unit": unit, "outlines": outlines, "public": described, "enabled": True})
            declared[role] = described
        runs = [{"text": "Title", "rect": [72, 80, 120, 100], "embedded": small_truetype(bold)},
                {"text": "Body", "rect": [72, 120, 120, 140], "embedded": small_truetype(regular)}]
        return cv.Page(GEOMETRY, "", b"", runs), inventory, declared

    def test_selected_fonts_are_matched_by_outlines_and_metrics_for_actual_runs(self):
        page, inventory, declared = self.font_runs()
        evidence = []
        selected = cv.reconcile_fonts([page], inventory, declared, evidence)
        self.assertEqual(selected, declared)
        self.assertEqual([r["role"] for r in evidence], ["bold", "regular"])
        self.assertTrue(all(r["matchedOutlines"] == 3 for r in evidence))
        with self.assertRaisesRegex(cv.Hold, "^effective_font_attribution_unresolved$"):
            cv.reconcile_fonts([page], [*inventory, inventory[1]], declared, [])

    def test_regular_and_bold_can_share_a_collection_hash_at_distinct_face_indices(self):
        page, inventory, declared = self.font_runs(collection=True)
        self.assertEqual(declared["regular"]["sha256"], declared["bold"]["sha256"])
        evidence = []
        self.assertEqual(cv.reconcile_fonts([page], inventory, declared, evidence), declared)
        self.assertEqual([record["faceIndex"] for record in evidence], [1, 0])

    def test_enabled_catalog_face_must_match_registered_file_and_collection_index(self):
        with tempfile.TemporaryDirectory() as root:
            root = Path(root).resolve()
            pinned, visible = (root / name for name in ("registered.ttc", "visible.ttc"))
            pinned.write_bytes(b"synthetic pinned collection")
            visible.write_bytes(b"different file with the same face names")
            registry = SimpleNamespace(HKEY_LOCAL_MACHINE=1, HKEY_CURRENT_USER=2, REG_SZ=1, REG_EXPAND_SZ=2,
                                       OpenKey=lambda *_: nullcontext(), QueryInfoKey=lambda _: (0, 1, 0),
                                       EnumValue=lambda *_: ("Synthetic Regular", str(pinned), 1))
            pin = {"sha256": cv.sha(pinned.read_bytes()), "faceIndex": 1, "postscript": "Synthetic-Regular"}
            names = {"family": "Synthetic", "style": "Regular", **{k: pin[k] for k in ("faceIndex", "postscript")}}
            roles = SimpleNamespace(declared={"regular": pin, "bold": pin})
            with (patch.dict(sys.modules, {"winreg": registry}),
                  patch.object(cv, "measured_font_faces", return_value=[(1000, {}, names)]),
                  patch.object(cv, "enabled_font_files", return_value={
                      (visible, 1, pin["sha256"]), (pinned, 0, pin["sha256"]),
                      (pinned, 1, cv.sha(visible.read_bytes()))}) as catalog):
                inventory, _ = cv.font_inventory({})
                self.assertFalse(inventory[0]["enabled"])
                with self.assertRaisesRegex(cv.Hold, "^configured_enabled_font_missing$"):
                    cv.Tools.font_roles(roles, inventory)
                catalog.return_value.add((pinned, 1, pin["sha256"]))
                inventory, _ = cv.font_inventory({})
                self.assertTrue(inventory[0]["enabled"])


class InstalledVersionTests(unittest.TestCase):
    def test_installed_images_reconcile_both_fixed_versions_with_digest_bound_package(self):
        with tempfile.TemporaryDirectory() as root:
            root = Path(root).resolve()
            pe = bytearray(128)
            pe[:2] = b"MZ"
            struct.pack_into("<I", pe, 60, 64)
            struct.pack_into("<4sH", pe, 64, b"PE\0\0", 0xAA64)
            struct.pack_into("<H", pe, 88, 0x20B)
            pin = {"bytes": len(pe), "sha256": cv.sha(pe)}
            launcher, payload = (root / name for name in ("launcher.exe", "payload.exe"))
            for path in (launcher, payload):
                path.write_bytes(pe)
            good = [1, 2, 3, 0]
            with patch.object(cv, "file_versions", side_effect=[None, [good, good]]) as observed:
                self.assertIsNone(cv.installed_binary(launcher, pin, "1.2.3")["versions"])
                self.assertEqual(cv.installed_binary(payload, pin, "1.2.3")["versions"], [good, good])
                self.assertEqual(observed.call_count, 2)
            for path, versions in ((launcher, [[1, 2, 4, 0], good]), (payload, [good, [1, 2, 3, 1]])):
                with (self.subTest(image=path.name), patch.object(cv, "file_versions", return_value=versions),
                      self.assertRaisesRegex(cv.Hold, "^installed_binary_version_mismatch$") as held):
                    cv.installed_binary(path, pin, "1.2.3")
                self.assertEqual(held.exception.outcome, "failed")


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

    def test_prerequisite_review_reopens_external_record_and_restricted_copy(self):
        with tempfile.TemporaryDirectory() as root:
            root = Path(root).resolve()
            journal = cv.Journal(root / "observed", {})
            evidence = root / "synthetic-review.txt"
            original = b"synthetic reviewer evidence"
            cv.write_new(evidence, original)
            subject = cv.sha(b"synthetic subject")
            value = {"role": "writer-preparer", "subject": subject, "outcome": "met",
                     "witness": "synthetic restricted preparer", "checks": {}, "findings": [],
                     "at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
                     "evidenceSha256": cv.sha(original)}
            cv.prerequisite_review(journal, value, value["role"], subject, str(evidence))
            result = journal.finish("reference-captured", "independent_review_pending")
            cv.check_journal(journal.root, result)
            evidence.write_bytes(original + b" altered")
            with self.assertRaisesRegex(cv.Hold, "^review_evidence_digest_mismatch$"):
                cv.check_journal(journal.root, result)
            evidence.write_bytes(original)
            (journal.root / "restricted" / "writer-preparer-prerequisite.evidence").unlink()
            with self.assertRaises(FileNotFoundError):
                cv.check_journal(journal.root, result)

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
                cv.freeze_reference(pending, cases, EXPECTATIONS)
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


def synthetic_docx(paragraphs):
    ns = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"
    document = ET.Element(ns + "document")
    body = ET.SubElement(document, ns + "body")
    for paragraph in paragraphs:
        ET.SubElement(ET.SubElement(ET.SubElement(body, ns + "p"), ns + "r"), ns + "t").text = paragraph
    section = ET.SubElement(body, ns + "sectPr")
    ET.SubElement(section, ns + "pgSz", {ns + k: str(round(v * 20)) for k, v in zip("wh", cv.PAGE_SIZE)})
    ET.SubElement(section, ns + "pgMar", {ns + k: "1440" for k in ("top", "left", "bottom", "right")})
    output = io.BytesIO()
    with zipfile.ZipFile(output, "w") as archive:
        for name in ("[Content_Types].xml", "_rels/.rels", "word/styles.xml", "word/_rels/document.xml.rels"):
            archive.writestr(name, "<synthetic/>")
        archive.writestr("word/document.xml", ET.tostring(document))
    return output.getvalue()


@unittest.skipUnless(shutil.which("pdftotext") and shutil.which("pdftoppm"), "Poppler is required")
class ReviewChainTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        temporary = tempfile.TemporaryDirectory()
        cls.addClassCleanup(temporary.cleanup)
        cls.root = Path(temporary.name).resolve()
        cls.session_state = cls.root / "sessions"
        cls.session_state.mkdir()
        cls.session = {"sid": "synthetic restricted account", "session": 1, "logon": [5, 0], "logonTime": 10}
        cls.candidate = {"revision": "1" * 40, "tree": "2" * 40, "fixture": {"synthetic": True},
                         "desktop": {"synthetic": True}}
        cls.input = cls.root / "input.json"
        cv.save_json(cls.input, cls.candidate)
        cls.docs = {name: synthetic_docx(EXPECTATIONS[name]["ledger"]) for name in cv.SPECIMENS}
        cls.pdfs = {}
        for name in cv.SPECIMENS:
            ledger = EXPECTATIONS[name]["ledger"]
            lines = (ledger[:FLOWING_PAGE_ONE_LINES], ledger[FLOWING_PAGE_ONE_LINES:]) if name == "flowing" else (ledger,)
            cls.pdfs[cv.sha(cls.docs[name])] = synthetic_pdf([lines_at_top(page) for page in lines])

        cls.capture = cls.expect_phase("reference", "capture", {}, "reference-captured", live_double=True)
        region_cases = {"referenceRun": str(cls.capture), "referenceRunSha256": cls.digest(cls.capture),
                        "regions": {name: {str(page): row for page, row in regions(name).items()}
                                    for name in cv.SPECIMENS}}
        cls.proposal = cls.expect_phase("propose", "proposal", region_cases, "reference-proposed")
        proposal = cv.read_json(cls.proposal / "result.json")
        cls.reference_inputs = {"proposal": str(cls.proposal), "proposalSha256": cls.digest(cls.proposal),
                                "referenceRun": str(cls.capture)}
        cls.freeze_inputs = cls.reference_inputs | cls.review_inputs(
            "reference", cls.digest(cls.proposal), cv.REFERENCE_CHECKS, proposal["createdAtNs"])
        cls.freeze = cls.expect_phase("freeze", "freeze", cls.freeze_inputs, "reference-frozen")
        cls.score_inputs = {"referenceRun": str(cls.capture), "frozen": str(cls.freeze),
                            "frozenSha256": cls.digest(cls.freeze)}
        cls.score = cls.expect_phase("score", "score", cls.score_inputs, "review-ready", live_double=True)
        scored = cv.read_json(cls.score / "result.json")
        cls.final_inputs = {"scoredRun": str(cls.score), "scoredRunSha256": cls.digest(cls.score)} | cls.review_inputs(
            "candidate", cls.digest(cls.score), scored["reviewChecks"], scored["createdAtNs"])

    @classmethod
    def phase(cls, phase, label, cases):
        evidence = cls.root / label
        record = evidence.with_suffix(".json")
        cv.save_json(record, cases)
        with redirect_stdout(io.StringIO()):
            status = cv.main(["--phase", phase, "--cases", str(record), "--evidence", str(evidence),
                              "--candidate", str(cls.input), "--toolchain", str(cls.input),
                              "--fixture-executable", sys.executable])
        return evidence, status, cv.read_json(evidence / "result.json")

    @classmethod
    def digest(cls, root):
        return cv.snapshot(root / "result.json", cv.MAX_PDF).public["sha256"]

    @classmethod
    def review_inputs(cls, label, subject, checks, created, outcomes=None):
        external = cls.root / f"{label}-external-evidence"
        external.mkdir()
        decisions, paths = {}, {}
        for role, required in checks.items():
            path = external / f"{role}.json"
            witness = f"synthetic restricted {role} witness"
            outcome = (outcomes or {}).get(role, "met")
            findings = [] if outcome == "met" else [{"page": 1, "finding": f"synthetic restricted {role} finding"}]
            timestamp = datetime.fromtimestamp(created // 10**9, timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
            details = {"role": role, "witness": witness, "subject": subject, "outcome": outcome,
                       "at": timestamp, "findings": findings,
                       "checks": {check: outcome if index == 0 else "met" for index, check in enumerate(required)}}
            cv.save_json(path, details)
            decisions[role] = details | {"evidenceSha256": cv.sha(path.read_bytes())}
            paths[role] = str(path)
        return {"decisions": decisions, "decisionEvidence": paths}

    @classmethod
    def expect_phase(cls, phase, label, cases, outcome, live_double=False):
        if live_double:
            evidence, status, result = cls.synthetic_live_phase(phase, label, cases, cls.session)
        else:
            evidence, status, result = cls.phase(phase, label, cases)
        if status != 0 or result["outcome"] != outcome:
            attempts = {label: cv.read_json(evidence / entry["path"])["reason"]
                        for label, entry in result.get("attempts", {}).items()}
            raise AssertionError((result["outcome"], result["reason"], attempts))
        return evidence

    @classmethod
    def synthetic_live_phase(cls, phase, label, cases, session, observe_fonts=None, effective=None):
        windows = SimpleNamespace(session_identity=lambda _: session,
                                  conversion_session=lambda identity: cv.SessionConversion(cls.session_state, identity))
        decoder = Poppler()
        decoder.validate = cv.ClassicPdf

        def render(path, _profile, out, deadline):
            start = time.time_ns()
            cv.write_new(out / cv.PDF_NAME, cls.pdfs[cv.sha(path.read_bytes())])
            return {"launched": True, "timeout": False, "cleanup": True, "terminatedOwnedTree": False,
                    "exit": 0, "treeExitCodes": [0], "deadlineSeconds": deadline, "issue": None,
                    "launchNs": start, "exitNs": time.time_ns(), "processes": []}

        tools = SimpleNamespace(preflight={"candidate": cv.key(cls.candidate), "fontConfiguration": "times-new-roman",
                                           "enabledFonts": {}},
                                decoder=decoder, verify_decoder=lambda: None, render=render,
                                observe_fonts=observe_fonts or (lambda: ([], {"syntheticCatalog": True})),
                                font_roles=lambda _: {},
                                effective=effective or (lambda *_: cv.sha(b"portable font measurement double")))

        def run_fixture(_store, test, log, **settings):
            cv.write_new(log, b"synthetic native fixture double\n")
            saved = settings["KAREERO_RETAINED_CV_SAVE_WITNESS"]
            goal = settings["KAREERO_MATERIALS_PREP_GOAL"]
            if test == cv.WRITER_TEST:
                store_root = settings["KAREERO_MATERIALS_PREP_ROOT"]
                for name, doc in cls.docs.items():
                    cv.write_new(store_root / f"{name}.docx", doc)
                cv.save_json(saved, [{"specimen": name, "goal": goal, "fileVersionId": str(uuid.uuid4()),
                                      "operation": {"operationId": str(uuid.uuid4()), "reviewDigest": cv.key(name)},
                                      "filename": cv.FILENAME, "format": "docx", "byteCount": len(doc),
                                      "sha256": cv.sha(doc), "paragraphs": EXPECTATIONS[name]["ledger"]}
                                     for name, doc in cls.docs.items()])
            else:
                name = settings["KAREERO_RETAINED_CV_READ_SPECIMEN"]
                row = next(item for item in cv.read_json(saved) if item["specimen"] == name)
                out = settings["KAREERO_RETAINED_CV_READ_OUTPUT"]
                cv.save_json(out / "cold-read.json", row)
                cv.write_new(out / cv.FILENAME, (settings["KAREERO_RETAINED_CV_READ_ROOT"] / f"{name}.docx").read_bytes())

        def candidate(_record, _executable, _windows, journal):
            journal.complete("candidate", cls.candidate)
            journal.complete("desktop", {"synthetic": True})
            return cls.candidate, session, ["synthetic author"]

        def toolchain(_record, _candidate, _seat, _windows, journal):
            journal.complete("tools", tools.preflight)
            return tools

        with (patch.object(cv, "Windows", return_value=windows),
              patch.object(cv, "observe_candidate", side_effect=candidate),
              patch.object(cv, "verify_checkout"),
              patch.object(cv, "Tools", side_effect=toolchain),
              patch.object(cv.NativeStore, "run_fixture", run_fixture),
              patch.object(cv, "writer_input_guard", portable_guard),
              patch.object(cv, "make_fault_launcher",
                           side_effect=lambda _, case: lambda *args: portable_fault(case, min(args[-1], .1)))):
            return cls.phase(phase, label, cases)

    def test_synthetic_capture_freeze_score_and_review_reopen_the_complete_chain(self):
        result_root = self.expect_phase("review", "synthetic-final", self.final_inputs, "qualified")
        result = cv.read_json(result_root / "result.json")
        self.assertEqual(result["lastCompletedStage"], "review")
        self.assertEqual(set(result["versions"].values()), {"qualified"})
        self.assertEqual(set(result["reviewEvidence"]), set(cv.REVIEW_ROLES))
        self.assertEqual(result["frozenReference"], self.digest(self.freeze))
        self.assertEqual(result["completed"], list(cv.STAGES))
        self.assertEqual(result["unobserved"], [])
        linked = cv.strict_json(cv.artifact_read(result_root, result["evidenceRoot"]))
        self.assertEqual(Path(linked["root"]), self.score)
        self.assertEqual(cv.strict_json(cv.artifact_read(self.score, linked["manifest"])),
                         cv.read_json(self.score / "result.json"))
        for entry in [*result["attempts"].values(), *result["repeats"].values()]:
            cv.artifact_read(Path(linked["root"]), entry)
        self.assertNotIn(str(self.root), json.dumps(result))
        self.assertNotIn(self.session["sid"], json.dumps(result))
        score = cv.read_json(self.score / "result.json")
        for case in cv.PAGE_CONTROLS | cv.STAGE_CONTROLS:
            control, _ = cv.read_attempt(self.score, score["attempts"][case])
            self.assertTrue(control["controlDetected"])
            self.assertIn(control["inspection"], ("failed", "withheld"))
        self.assertEqual(score["reviewerExclusionsSha256"],
                         cv.sha((self.score / "restricted" / "reviewer-exclusions.json").read_bytes()))

    def test_blank_page_control_retains_empty_text_through_page_evidence_readback(self):
        score = cv.read_json(self.score / "result.json")
        blank, _ = cv.read_attempt(self.score, score["attempts"]["blank"])
        pages = cv.read_pages(self.score, blank["pageArtifacts"], blank["evaluation"]["pages"])
        self.assertEqual((blank["outcome"], blank["inspection"]), ("control-detected", "failed"))
        self.assertEqual(pages[1].text, "")
        empty_text = blank["pageArtifacts"][1]["text"]
        self.assertEqual(empty_text["sha256"], cv.sha(b""))
        self.assertEqual(cv.artifact_read(self.score, empty_text, allow_empty=True), b"")
        with self.assertRaisesRegex(cv.Hold, "^file_size_out_of_bounds$"):
            cv.artifact_read(self.score, empty_text)
        invalid_page = blank["pageArtifacts"][1] | {"runs": empty_text}
        with self.assertRaisesRegex(cv.Hold, "^file_size_out_of_bounds$"):
            cv.read_pages(self.score, [blank["pageArtifacts"][0], invalid_page], blank["evaluation"]["pages"])

    def test_score_rejects_recomputed_rectangle_outside_approved_proposal_even_with_new_freeze_digest(self):
        _, _, approved = cv.frozen_references(self.score_inputs, self.candidate, EXPECTATIONS)
        self.assertEqual(approved["short"]["regions"][1]["title"]["rect"], [71, 80, 460, 94])
        altered = self.root / "altered-reference"
        shutil.copytree(self.freeze, altered)
        path = altered / "result.json"
        modified = cv.read_json(path)
        entry = modified["references"]["short"]
        entry["regions"]["1"]["title"]["rect"] = [71, 80, 420, 94]
        rectangles = cv.validate_regions("short", EXPECTATIONS["short"], entry["regions"], approved["short"]["pages"])
        comparison = cv.compare_pages(approved["short"]["pages"], EXPECTATIONS["short"]["pages"], rectangles)
        self.assertEqual(comparison["failures"], [])
        self.assertNotEqual(entry["measurements"], comparison["pages"])
        entry["measurements"] = comparison["pages"]
        path.write_bytes(cv.json_bytes(modified))
        cases = self.score_inputs | {"frozen": str(altered)}
        for label, digest, reason in (("original-pin", self.digest(self.freeze), "previous_manifest_digest_mismatch"),
                                      ("new-pin", self.digest(altered), "frozen_reference_binding_changed")):
            with self.subTest(pin=label):
                _, status, result = self.synthetic_live_phase("score", "changed-rectangle-" + label,
                                                              cases | {"frozenSha256": digest}, self.session)
                self.assertEqual((status, result["outcome"], result["reason"]), (2, "failed", reason))
                self.assertNotIn("attempts", result)

    def test_wrong_version_requires_cold_replacement_custody_before_the_original_tuple_refusal(self):
        reopen = cv.NativeStore.reopen

        def fail_initial_reopen(store, name, output):
            if name == "replacement" and output.parents[1].name == "wrong-version":
                raise cv.Hold("requested_version_mismatch", "failed")
            return reopen(store, name, output)

        with patch.object(cv.NativeStore, "reopen", fail_initial_reopen):
            root, status, result = self.synthetic_live_phase("score", "failed-replacement-reopen", self.score_inputs,
                                                            self.session)
        control, events = cv.read_attempt(root, result["attempts"]["wrong-version"])
        self.assertEqual((status, result["outcome"], control["reason"]), (2, "failed", "requested_version_mismatch"))
        self.assertFalse(control["controlDetected"])
        self.assertEqual(control["inspection"], "unobserved")
        self.assertEqual(cv.event_facts(events, "replacement-original-tuple-refused"), [])

    def test_missed_occupied_output_refusal_cannot_earn_passing_inspection_or_score_readiness(self):
        stage_output = cv.stage_output

        def bypass_occupied(journal, case, *args, **kwargs):
            return stage_output(journal, None if case == "output-occupied" else case, *args, **kwargs)

        with patch.object(cv, "stage_output", bypass_occupied):
            root, status, score = self.synthetic_live_phase("score", "missed-occupied-refusal", self.score_inputs,
                                                           self.session)
        control, _ = cv.read_attempt(root, score["attempts"]["output-occupied"])
        self.assertEqual((status, score["outcome"], control["reason"]),
                         (2, "failed", "stage_control_expected_refusal_missing"))
        self.assertFalse(control["controlDetected"])
        self.assertEqual(control["inspection"], "unobserved")
        self.assertIn("fresh_pdf", control["completed"])
        self.assertNotIn("reviewChecks", score)

    def test_font_file_or_registration_drift_across_owned_conversion_withholds_attribution(self):
        initial = {"registered": ["synthetic registration"], "files": [{"sha256": "1" * 64}]}
        followups = {
            "file": initial | {"files": [{"sha256": "2" * 64}]},
            "registration": initial | {"registered": ["changed synthetic registration"]},
        }
        for cause, changed in followups.items():
            with self.subTest(cause=cause):
                observe = Mock(side_effect=[([], initial), ([], changed), *([([], initial)] * 4)])
                root, status, result = self.synthetic_live_phase("reference", "font-drift-" + cause, {}, self.session,
                                                                observe_fonts=observe)
                short, events = cv.read_attempt(root, result["attempts"]["short"])
                self.assertEqual((status, result["outcome"], short["reason"]),
                                 (2, "incomplete", "font_inventory_changed_during_conversion"))
                self.assertEqual(short["lastCompletedStage"], "fresh_pdf")
                self.assertNotIn("configuration", short)
                self.assertEqual(cv.event_facts(events, "font-runs-measured"), [])

    def test_undeclared_fallback_retains_page_run_and_file_evidence_and_withholds_times_new_roman(self):
        face_page, inventory, declared = EffectiveFontTests().font_runs()
        fallback = small_truetype([(700, 60), (701, 70)])
        (face,) = cv.sfnt_faces(fallback)
        unit, outlines = face.signatures()
        inventory.append({"unit": unit, "outlines": outlines, "enabled": True,
                          "public": {"sha256": cv.sha(fallback), "faceIndex": 0, "postscript": "Synthetic-Fallback"}})
        face_page.fonts.append({"text": "café", "rect": [72, 150, 100, 160], "embedded": fallback})

        def effective(pages, _inventory, runs):
            cv.reconcile_fonts([cv.Page(pages[0].geometry, pages[0].text, pages[0].rgb, face_page.fonts)],
                               inventory, declared, runs)

        root, status, result = self.synthetic_live_phase("reference", "undeclared-fallback", {}, self.session,
                                                        effective=effective)
        short, events = cv.read_attempt(root, result["attempts"]["short"])
        self.assertEqual((status, result["outcome"], result["timesNewRoman"]), (2, "failed", "open"))
        self.assertEqual(short["reason"], "effective_font_configuration_mismatch")
        self.assertNotIn("configuration", short)
        measured = cv.event_facts(events, "font-runs-measured")[0]["runs"][-1]
        self.assertEqual(measured, {"page": 1, "text": "café", "rect": [72, 150, 100, 160], "role": None,
                                    "file": cv.sha(fallback), "faceIndex": 0, "postscript": "Synthetic-Fallback",
                                    "embeddedSha256": cv.sha(fallback), "matchedOutlines": 2})

    def altered_score(self, label, mutate):
        root = self.root / (label + "-score")
        shutil.copytree(self.score, root)
        manifest = root / "result.json"
        scored = cv.read_json(manifest)
        mutate(root, scored)
        manifest.write_bytes(cv.json_bytes(scored))
        digest = self.digest(root)
        cases = {"scoredRun": str(root), "scoredRunSha256": digest} | self.review_inputs(
            label, digest, scored["reviewChecks"], scored["createdAtNs"])
        return self.phase("review", label, cases)

    def replace_scored_attempt(self, root, scored, label, mutate):
        attempt_path = root / scored["attempts"][label]["path"]
        attempt = cv.read_json(attempt_path)
        mutate(attempt_path.parent, attempt)
        attempt_path.write_bytes(cv.json_bytes(attempt))
        scored["attempts"][label] = cv.artifact(root, attempt_path)
        for index, entry in enumerate(scored["journal"]):
            path = root / entry["path"]
            record = cv.read_json(path)
            if record["event"] == "attempt-closed" and record["facts"]["attempt"] == label:
                record["facts"]["result"] = scored["attempts"][label]
                path.write_bytes(cv.json_bytes(record))
                scored["journal"][index] = cv.artifact(root, path)
                return
        self.fail(f"missing synthetic closure for {label}")

    def test_final_review_rejects_repeated_attempts_with_two_empty_page_evidence_sets(self):
        def drop_pages(_root, attempt):
            attempt["pageArtifacts"] = []
            attempt["evaluation"] = {"pages": [], "failures": [], "wholeText": ""}

        def edit(root, scored):
            for case in ("short-1", "short-2"):
                self.replace_scored_attempt(root, scored, case, drop_pages)

        _, status, result = self.altered_score("empty-repeat-pages", edit)
        self.assertEqual((status, result["outcome"], result["reason"]), (2, "incomplete", "scored_attempt_ineligible"))

    def test_final_review_rejects_an_attempt_from_another_run_with_identical_pages(self):
        def change_run(root, attempt):
            attempt["attempt"]["run"] = "different-synthetic-run"
            event = root / attempt["journal"][0]["path"]
            event.write_bytes(cv.json_bytes({"event": "opened", "facts": attempt["attempt"]}))
            attempt["journal"][0] = cv.artifact(root, event)

        _, status, result = self.altered_score("different-attempt-run", lambda root, scored:
                                             self.replace_scored_attempt(root, scored, "short-1", change_run))
        self.assertEqual((status, result["outcome"], result["reason"]), (2, "failed", "scored_attempt_binding_changed"))

    def test_final_review_requires_named_stage_proof_in_the_reopened_attempt(self):
        def remove_refusal(root, attempt):
            attempt["journal"] = [entry for entry in attempt["journal"]
                                  if cv.read_json(root / entry["path"])["event"] != "occupied-output"]

        _, status, result = self.altered_score("missing-stage-proof", lambda root, scored:
                                             self.replace_scored_attempt(root, scored, "output-occupied", remove_refusal))
        self.assertEqual((status, result["outcome"], result["reason"]), (2, "incomplete", "scored_stage_control_unproved"))

    def test_final_review_derives_required_checks_from_verified_pages_and_controls(self):
        def remove_checks(_root, scored):
            scored["reviewChecks"]["independent-qa"].remove("control/blank")
            scored["reviewChecks"]["product-design"].remove("flowing-2/page-2/readable-text-alternative")

        _, status, result = self.altered_score("reduced-review-checklist", remove_checks)
        self.assertEqual((status, result["outcome"], result["reason"]), (2, "failed", "scored_review_checks_changed"))

    def test_each_reference_role_preserves_failed_and_unobserved_findings_without_a_freeze(self):
        proposal = cv.read_json(self.proposal / "result.json")
        for role in cv.REVIEW_ROLES:
            for verdict in ("failed", "unobserved"):
                with self.subTest(role=role, verdict=verdict):
                    label = f"{role}-{verdict}"
                    submission = self.review_inputs(label, self.digest(self.proposal), cv.REFERENCE_CHECKS,
                                                    proposal["createdAtNs"], {role: verdict})
                    root, status, result = self.phase("freeze", label, self.reference_inputs | submission)
                    self.assertEqual(status, 2)
                    self.assertEqual(result["outcome"], "failed" if verdict == "failed" else "incomplete")
                    self.assertEqual(result["stoppedStage"], "review")
                    self.assertIn("review", result["unobserved"])
                    self.assertEqual(result["candidateSha256"], cv.key(self.candidate))
                    self.assertEqual(result["sourceRunSha256"], self.digest(self.capture))
                    self.assertEqual(result["proposalSha256"], self.digest(self.proposal))
                    self.assertEqual(result["reviewSubject"], self.digest(self.proposal))
                    self.assertNotIn("references", result)
                    self.assertEqual(set(result["reviewDispositions"]), set(cv.REVIEW_ROLES))
                    self.assertEqual(result["reviewDispositions"][role]["outcome"], verdict)
                    self.assertEqual(result["reviewDispositions"][role]["findingCount"], 1)
                    private = cv.strict_json(cv.artifact_read(root, result["decisionRecord"]))
                    self.assertEqual(private, submission["decisions"])
                    self.assertEqual(result["reviewDispositions"][role]["decisionSha256"], cv.key(private[role]))
                    self.assertNotIn(private[role]["witness"], json.dumps(result))
                    self.assertNotIn(private[role]["findings"][0]["finding"], json.dumps(result))
                    _, score_status, score = self.synthetic_live_phase("score", label + "-score", {
                        "referenceRun": str(self.capture), "frozen": str(root), "frozenSha256": self.digest(root),
                    }, self.session)
                    self.assertEqual(score_status, 2)
                    self.assertEqual(score["reason"], "frozen_reference_ineligible")
                    self.assertNotIn("attempts", score)

    def test_failed_reference_decision_survives_interrupted_evidence_intake(self):
        proposal = cv.read_json(self.proposal / "result.json")
        submission = self.review_inputs("interrupted", self.digest(self.proposal), cv.REFERENCE_CHECKS,
                                        proposal["createdAtNs"], {"independent-qa": "failed"})
        with patch.object(cv, "review_evidence", side_effect=KeyboardInterrupt):
            root, status, result = self.phase("freeze", "interrupted", self.reference_inputs | submission)
        self.assertEqual(status, 2)
        self.assertEqual((result["outcome"], result["priorFailure"]), ("failed", "independent_review_failed"))
        self.assertEqual(result["stoppedStage"], "review")
        self.assertEqual(cv.strict_json(cv.artifact_read(root, result["decisionRecord"])), submission["decisions"])
        self.assertEqual(result["reviewDispositions"]["independent-qa"]["outcome"], "failed")

    def test_same_sid_and_session_number_with_different_logon_cannot_score(self):
        _, status, result = self.synthetic_live_phase("score", "changed-logon", self.score_inputs,
                                                      self.session | {"logon": [6, 0]})
        self.assertEqual(status, 2)
        self.assertEqual((result["outcome"], result["reason"]), ("incomplete", "original_ordinary_logon_changed"))
        self.assertNotIn("attempts", result)

    def test_replaced_native_store_cannot_score_even_when_saved_receipts_match(self):
        store = self.capture / "restricted" / "native" / "store"
        original = store.with_name("original-store")
        store.rename(original)
        try:
            shutil.copytree(original, store)
            _, status, result = self.synthetic_live_phase("score", "changed-store", self.score_inputs, self.session)
        finally:
            shutil.rmtree(store)
            original.rename(store)
        self.assertEqual(status, 2)
        self.assertEqual((result["outcome"], result["reason"]), ("failed", "original_native_store_changed"))
        self.assertNotIn("attempts", result)

    def test_final_review_reopens_reference_proposal_freeze_and_private_artifacts(self):
        frozen = cv.read_json(self.freeze / "result.json")
        original = cv.read_json(self.capture / "result.json")
        native = cv.strict_json(cv.artifact_read(self.capture, original["nativeContext"]))
        cases = {
            "proposal-manifest": self.proposal / "result.json",
            "freeze-manifest": self.freeze / "result.json",
            "original-manifest": self.capture / "result.json",
            "original-cold-read": self.capture / native["readbacks"]["short"]["receipt"]["path"],
            "original-docx": self.capture / native["readbacks"]["flowing"]["readback"]["path"],
            "reference-decisions": self.freeze / frozen["decisionRecord"]["path"],
            "retained-reference-evidence": self.freeze / frozen["reviewEvidence"]["product-design"]["path"],
            "external-reference-evidence": Path(self.freeze_inputs["decisionEvidence"]["independent-qa"]),
            "external-candidate-evidence": Path(self.final_inputs["decisionEvidence"]["product-design"]),
            "scored-native-docx": self.score / "short-1" / "restricted" / "before" / cv.FILENAME,
        }
        for label, path in cases.items():
            with self.subTest(artifact=label):
                old = path.read_bytes()
                try:
                    path.write_bytes(old + b"\n")
                    _, status, result = self.phase("review", "changed-" + label, self.final_inputs)
                    self.assertEqual(status, 2)
                    self.assertEqual(result["outcome"], "failed")
                    self.assertEqual(result["stoppedStage"], "review")
                finally:
                    path.write_bytes(old)

    def test_missing_external_review_record_is_incomplete(self):
        path = Path(self.freeze_inputs["decisionEvidence"]["product-design"])
        backing = path.with_suffix(".saved")
        path.rename(backing)
        try:
            _, status, result = self.phase("review", "missing-review-source", self.final_inputs)
        finally:
            backing.rename(path)
        self.assertEqual(status, 2)
        self.assertEqual(result["outcome"], "incomplete")
        self.assertEqual(result["stoppedStage"], "review")

    def test_review_retains_prior_measured_score_failure_if_evidence_later_goes_missing(self):
        failed = cv.Journal(self.root / "failed-score", {})
        failed.finish("failed", "qualification_checks_open", candidate=self.candidate, failed=["short-1"])
        (failed.root / "001-opened.json").unlink()
        _, status, result = self.phase("review", "failed-score-review", {
            "scoredRun": str(failed.root), "scoredRunSha256": self.digest(failed.root),
        })
        self.assertEqual(status, 2)
        self.assertEqual((result["outcome"], result["reason"]), ("failed", "scored_matrix_failed"))
        self.assertEqual(result["failed"], ["short-1"])


if __name__ == "__main__":
    unittest.main()
