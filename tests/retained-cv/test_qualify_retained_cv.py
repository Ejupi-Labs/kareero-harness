"""Portable tests of the retained CV driver using synthetic bytes and real PDFs."""

import ctypes as C
from contextlib import ExitStack, contextmanager, nullcontext, redirect_stdout
from datetime import datetime, timezone
import io
import json
import os
from pathlib import Path, PureWindowsPath
import shutil
import sqlite3
import struct
import subprocess
import sys
import tempfile
import threading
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
# Only a run which hangs waits this long for something which has to happen.
WAIT_SECONDS = 30
# A stalled double holds until the test lets it go, which is longer than any such wait.
STALL_SECONDS = 2 * WAIT_SECONDS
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


def portable_fault(case, deadline, cwd=None):
    wall = time.time_ns()
    start = time.monotonic_ns()
    proof = None
    termination = None
    with subprocess.Popen(cv.conversion_fault_arguments(case, sys.executable), cwd=cwd) as process:
        armed = time.monotonic_ns()
        try:
            code = process.wait(deadline)
        except subprocess.TimeoutExpired:
            assert process.poll() is None
            live_order = time.monotonic_ns()
            live = time.time_ns()
            requested = time.time_ns()
            requested_order = time.monotonic_ns()
            process.terminate()
            accepted_order = time.monotonic_ns()
            accepted = time.time_ns()
            code = process.wait(WAIT_SECONDS)
            proof = {"active": 1, "total": 1, "terminationAccepted": True,
                     "secondsAfterCutoff": (live_order - start - round(deadline * 10**9)) / 10**9,
                     "terminationCode": code}
            termination = proof | {"origin": "watchdog", "armedMonotonicNs": armed,
                                   "liveObservedMonotonicNs": live_order, "requestedMonotonicNs": requested_order,
                                   "returnedMonotonicNs": accepted_order, "acceptedMonotonicNs": accepted_order,
                                   "liveObservedNs": live, "requestedNs": requested,
                                   "returnedNs": accepted, "acceptedNs": accepted}
        assert process.poll() == code
        exited, exit_order = time.time_ns(), time.monotonic_ns()
    return {"launched": True, "timeout": bool(proof), "cleanup": True, "terminatedOwnedTree": bool(proof),
            "exit": code, "treeExitCodes": [code], "deadlineSeconds": deadline, "deadlineProof": proof,
            "finalAccounting": {"active": 0, "total": 1}, "issue": None,
            "launchNs": wall, "exitNs": exited, "cleanupObservedNs": time.time_ns(), "observedNs": time.time_ns(),
            "launchMonotonicNs": start, "zeroActiveMonotonicNs": None if termination else exit_order,
            "cleanupObservedMonotonicNs": time.monotonic_ns(), "observedMonotonicNs": time.monotonic_ns(),
            "processes": [], "rootPid": process.pid,
            "termination": termination}


def delay_timeout_witness(result, delay):
    nanos = delay * 10**9
    shifted = {field: result[field] + nanos for field in ("exitNs", "cleanupObservedNs", "observedNs",
               "cleanupObservedMonotonicNs", "observedMonotonicNs")}
    proof = result["deadlineProof"] | {"secondsAfterCutoff": result["deadlineProof"]["secondsAfterCutoff"] + delay}
    termination = result["termination"]
    shifted["termination"] = termination | proof | {field: termination[field] + nanos for field in (
        "liveObservedMonotonicNs", "requestedMonotonicNs", "returnedMonotonicNs", "acceptedMonotonicNs",
        "liveObservedNs", "requestedNs", "returnedNs", "acceptedNs")}
    return shifted | {"deadlineProof": proof}


def start_of_pretended_conversion(folder):
    """Return a start time from the stamp of a file written now.

    Linux stamps a file with a coarse clock which can be behind time.time_ns(). A start taken from
    that clock can be later than the stamp of a file written after it.
    """
    with tempfile.TemporaryDirectory(dir=folder) as marker:
        path = Path(marker) / "started"
        cv.write_new(path, b"started")
        return cv.snapshot(path, 16).facts["createdNs"]


def portable_guard(path):
    return path.open("rb")


@contextmanager
def replaced_file(path, data, original=None):
    original = original or path.with_name(path.name + ".original")
    path.rename(original)
    try:
        if data is not None:
            cv.write_new(path, data)
        yield
    finally:
        original.replace(path)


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

    def test_unresolved_caller_reader_close_keeps_the_prelaunch_session_marker(self):
        for effect, released in (("refusal", False), ("before", None), ("after", None)):
            with self.subTest(effect=effect), tempfile.TemporaryDirectory() as temporary:
                job = CallerCloseJob(effect)
                root = Path(temporary)
                journal = cv.Journal(root / "attempt", {"binding": self.binding})
                session = cv.SessionConversion(root, {"syntheticLogon": 1})
                journal.complete("source")
                journal.complete("tools")

                def launch(_path, _profile, _out, deadline):
                    return job.run_job([Path(sys.executable)], root, deadline, lambda row: row, is_writer=False)

                with (patch.object(cv, "Thread", return_value=SimpleNamespace(start=lambda: None)),
                      self.assertRaises(cv.NoConversionLaunch)):
                    cv.stage_output(journal, "conversion-failed", self.opened, self.source, self.binding,
                                    launch, self.stale, guard=portable_guard, session=session)

                self.assertEqual((journal.session_blocked, session.marker.exists()), (True, True))
                events = cv.read_numbered_journal(journal.root, [entry for entry, _ in journal.records])
                refusal = cv.single_observation(events, "conversion-not-launched", restricted=True)
                self.assertIs(refusal["facts"]["processCreationReached"], False)
                self.assertEqual(refusal["restricted"]["readerRelease"], {"handle": 13, "released": released})
                self.assertFalse(cv.event_facts(events, "conversion-session-release-observed"))
                self.assertFalse(cv.event_facts(events, "stale-output-rechecked"))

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

    def test_unconfirmed_cleanup_withholds_postrun_stale_readback(self):
        session = cv.SessionConversion(self.root, {"syntheticLogon": 1})
        launch = self.launch_fault("conversion-failed")
        with patch.object(cv, "recheck_stale_output", wraps=cv.recheck_stale_output) as recheck:
            with self.assertRaisesRegex(cv.Hold, "^conversion_cleanup_unconfirmed$"):
                self.stage("conversion-failed", lambda *args: launch(*args) | {"cleanup": False}, session=session)
        recheck.assert_not_called()
        self.assertTrue(session.marker.is_file())
        self.assert_no_pdf_admission("conversion_cleanup_unconfirmed", "conversion")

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

    def test_timeout_evidence_requires_the_exact_watchdog_return(self):
        deadline = 1
        launch, cutoff = 10**9, 2 * 10**9
        accepted = cutoff + 3_000_000
        proof = {"active": 1, "total": 1, "terminationAccepted": True,
                 "secondsAfterCutoff": .001, "terminationCode": 124}
        public = {"deadlineSeconds": deadline, "deadlineProof": proof, "exit": 124}
        termination = proof | {"origin": "watchdog", "armedMonotonicNs": launch,
                               "liveObservedNs": cutoff + 1_000_000, "liveObservedMonotonicNs": cutoff + 1_000_000,
                               "requestedNs": cutoff + 2_000_000, "requestedMonotonicNs": cutoff + 2_000_000,
                               "acceptedNs": accepted, "acceptedMonotonicNs": accepted,
                               "returnedNs": accepted, "returnedMonotonicNs": accepted}
        raw = {"launchNs": launch, "launchMonotonicNs": launch, "termination": termination,
               "exitNs": accepted + 1_000_000, "cleanupObservedNs": accepted + 10_000_000,
               "observedNs": accepted + 11_000_000, "cleanupObservedMonotonicNs": accepted + 10_000_000,
               "observedMonotonicNs": accepted + 11_000_000}
        cv.verify_timeout_lifecycle(public, raw, deadline, "timeout_return_unproved")
        for field, value in (("origin", "coordinator"), ("returnedNs", None),
                             ("returnedNs", termination["acceptedNs"] + 1),
                             ("returnedMonotonicNs", None),
                             ("returnedMonotonicNs", termination["acceptedMonotonicNs"] + 100_000_000)):
            with self.subTest(field=field, value=value):
                changed = raw | {"termination": termination | {field: value}}
                with self.assertRaisesRegex(cv.Hold, "^timeout_return_unproved$"):
                    cv.verify_timeout_lifecycle(public, changed, deadline, "timeout_return_unproved")

    def check_held_watchdog_return(self, *, code=124, before_wall=0, before_monotonic=0):
        deadline = 1
        launch, cutoff, returned = 10**9, 2 * 10**9, 2 * 10**9 + 1
        proof = {"active": 1, "total": 1, "terminationAccepted": True,
                 "secondsAfterCutoff": 0.0, "terminationCode": code}
        public = {"timeout": True, "cleanup": False, "launched": True, "terminatedOwnedTree": True,
                  "issue": None, "deadlineSeconds": deadline, "deadlineProof": proof}
        raw = {"launchNs": launch, "launchMonotonicNs": launch, "zeroActiveMonotonicNs": None,
               "observedNs": returned - before_wall, "observedMonotonicNs": returned - before_monotonic,
               "termination": proof | {"origin": "watchdog", "armedMonotonicNs": launch,
                   "liveObservedNs": cutoff, "liveObservedMonotonicNs": cutoff,
                   "requestedNs": cutoff, "requestedMonotonicNs": cutoff,
                   "returnedNs": returned, "returnedMonotonicNs": returned,
                   "acceptedNs": returned, "acceptedMonotonicNs": returned}}
        return cv.conversion_disposition(public, raw, "conversion-timeout", deadline, ({}, {}, {}))

    def test_held_timeout_accepts_exact_watchdog_without_cleanup_credit(self):
        self.assertIsNone(self.check_held_watchdog_return())

    def test_held_timeout_refuses_native_return_after_final_observation(self):
        for walls in ((1, 1), (1, 0), (0, 1)):
            with self.subTest(walls=walls), self.assertRaises(cv.Hold):
                self.check_held_watchdog_return(before_wall=walls[0], before_monotonic=walls[1])

    def test_held_timeout_refuses_a_coherent_but_different_native_termination_code(self):
        with self.assertRaises(cv.Hold):
            self.check_held_watchdog_return(code=23)

    def test_conversion_intake_refuses_a_coherently_delayed_timeout_witness(self):
        def delayed(*args):
            result = self.launch_fault("conversion-timeout")(*args)
            return result | delay_timeout_witness(result, 300)

        with self.assertRaisesRegex(cv.Hold, "^timeout_control_unobserved$"):
            self.stage("conversion-timeout", delayed, deadline=.1)
        self.assert_no_pdf_admission("timeout_control_unobserved", "conversion")

    def test_stale_output_readback_stop_preserves_owned_exit_and_removes_marker(self):
        session = cv.SessionConversion(self.root, {"syntheticLogon": 1})
        read = cv.snapshot
        stale = self.journal.root / "restricted" / "output" / cv.PDF_NAME
        launched = False

        def launch(*args):
            nonlocal launched
            result = self.launch_fault("conversion-failed")(*args)
            launched = True
            return result

        def stop_after_exit(path, *args, **kwargs):
            if path == stale and launched:
                raise KeyboardInterrupt
            return read(path, *args, **kwargs)

        with patch.object(cv, "snapshot", stop_after_exit):
            with self.assertRaises((cv.Hold, KeyboardInterrupt)):
                self.stage("conversion-failed", launch, session=session)
        (observed,) = cv.event_facts(self.journal.observations, "conversion-observed")
        self.assertEqual((observed["exit"], observed["cleanup"]), (19, True))
        self.assertEqual(cv.event_facts(self.journal.observations, "conversion-session-release-observed"),
                         [{"markerAbsent": True, "interrupted": False}])
        self.assertEqual(cv.event_facts(self.journal.observations, "stale-output-rechecked"),
                         [{"disposition": "interrupted"}])
        self.assertTrue(self.journal.interrupted)
        self.assert_no_pdf_admission("conversion_nonzero", "conversion")
        session.require_released()

    def test_interrupted_source_recheck_keeps_measured_nonzero_exit(self):
        def stop_cold_read():
            raise KeyboardInterrupt

        with self.assertRaisesRegex(cv.Hold, "^conversion_nonzero$") as failure:
            self.stage("conversion-failed", self.launch_fault("conversion-failed"), reopen=stop_cold_read)
        self.assertEqual(failure.exception.outcome, "failed")
        self.assertTrue(self.journal.interrupted)
        self.assertFalse(cv.event_facts(self.journal.observations, "source-rechecked"))
        self.assertEqual(cv.event_facts(self.journal.observations, "conversion-observed")[0]["exit"], 19)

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
            start = start_of_pretended_conversion(self.root)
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
            start = start_of_pretended_conversion(self.root)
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
            restarted.claim()
        cv.SessionConversion(state, {"syntheticLogon": 2}).require_released()

    def test_confirmed_owned_exit_releases_the_same_session(self):
        session = cv.SessionConversion(self.root, {"syntheticLogon": 1})
        with self.assertRaisesRegex(cv.Hold, "^conversion_nonzero$"):
            self.stage("conversion-failed", self.launch_fault("conversion-failed"), session=session)
        cv.SessionConversion(self.root, {"syntheticLogon": 1}).require_released()

    def test_prelaunch_refusals_are_recorded_and_release_the_session(self):
        for reason in ("existing_writer_process", "conversion_job_unavailable",
                       "conversion_job_launch_attributes_unavailable"):
            with self.subTest(reason=reason):
                self.journal = cv.Journal(self.root / reason, {})
                session = cv.SessionConversion(self.root, {"syntheticLogon": 1})
                job = SimulatedWindowsJob(prelaunch_refusal=reason)

                def launch(_path, profile, _out, deadline):
                    return job.run_job([Path(sys.executable)], profile, deadline, lambda row: row, is_writer=True)

                with self.assertRaisesRegex(cv.NoConversionLaunch, f"^{reason}$"):
                    self.stage(None, launch, session=session)
                self.assertNotIn("CreateProcessW", job.log)
                refusal = cv.single_observation(cv.check_journal(
                    self.journal.root, self.journal.finish("incomplete", reason)),
                    "conversion-not-launched", restricted=True)
                acquired = reason == "conversion_job_launch_attributes_unavailable"
                self.assertEqual(refusal["facts"], {"reason": reason, "processCreationReached": False,
                                                   "readerCleanup": "released" if acquired else "not-acquired"})
                self.assertEqual(refusal["restricted"], {"readerRelease": {"handle": 13, "released": True}}
                                 if acquired else {"readerAcquisition": "not-acquired"})
                self.assertFalse(self.journal.session_blocked)
                session.require_released()

    def test_accounting_start_boundaries_journal_no_launch_and_release_the_session(self):
        reader_type = cv.JobAccountingReader
        start = reader_type.start
        for boundary in ("before-acquisition", "constructor-return", "duplicate-call-interrupted",
                         "worker-handoff", "worker-close-unobserved"):
            with self.subTest(boundary=boundary):
                job = SimulatedWindowsJob()
                session = cv.SessionConversion(self.root, {"syntheticLogon": boundary})
                self.journal = cv.Journal(self.root / boundary, {})
                worker_ready = threading.Event()
                allow_worker_close = threading.Event()
                requests = cv.SimpleQueue()
                workers = []
                handed_off = boundary.startswith("worker-")
                duplicate_interrupted = boundary == "duplicate-call-interrupted"
                held = duplicate_interrupted or boundary == "worker-close-unobserved"
                if duplicate_interrupted:
                    call = job.call
                    job.call = lambda name, *args: (Mock(side_effect=KeyboardInterrupt) if name == "DuplicateHandle"
                                                    else call(name, *args))

                def get():
                    worker_ready.set()
                    if held and not allow_worker_close.wait(STALL_SECONDS):
                        raise RuntimeError("synthetic reader was never unblocked")
                    return requests.get()

                def thread(**kwargs):
                    worker = threading.Thread(**kwargs)
                    workers.append(worker)
                    return worker

                def construct(*args):
                    reader = reader_type(*args)
                    if boundary == "constructor-return":
                        raise KeyboardInterrupt
                    return reader

                def start_reader(reader):
                    if boundary == "before-acquisition":
                        raise KeyboardInterrupt
                    start(reader)
                    self.assertTrue(worker_ready.wait(WAIT_SECONDS))
                    raise KeyboardInterrupt

                def launch(_path, profile, _out, deadline):
                    return job.run_job([Path(sys.executable)], profile, deadline, lambda row: row, is_writer=False)

                try:
                    with (patch.object(cv, "JobAccountingReader", side_effect=construct),
                          patch.object(reader_type, "start", start_reader),
                          patch.object(cv, "SimpleQueue", return_value=SimpleNamespace(get=get, put=requests.put)),
                          patch.object(cv, "Thread", thread),
                          self.assertRaisesRegex(cv.NoConversionLaunch, "^conversion_interrupted$")):
                        self.stage(None, launch, session=session)
                    self.assertIs(session.marker.is_file(), held)
                finally:
                    allow_worker_close.set()
                    requests.put(None)
                    for worker in workers:
                        worker.join(WAIT_SECONDS)
                        self.assertFalse(worker.is_alive())
                self.assertEqual(len(workers), int(handed_off))
                for handle in (11, 12, 13):
                    self.assertEqual(job.log.count(("close", handle)),
                                     int(handle != 13 or handed_off))
                for operation in ("CreateProcessW", "TerminateJobObject", "WaitForSingleObject"):
                    self.assertNotIn(operation, job.log)
                result = self.journal.finish("incomplete", "conversion_interrupted", inspection="withheld",
                                             sessionBlocked=self.journal.session_blocked)
                events = cv.check_journal(self.journal.root, result)
                refusal = cv.single_observation(events, "conversion-not-launched")
                public = {"reason": "conversion_interrupted", "processCreationReached": False}
                if duplicate_interrupted:
                    self.assertNotIn("restricted", refusal)
                elif handed_off:
                    public["readerCleanup"] = "unresolved" if held else "released"
                    self.assertEqual(refusal["restricted"], {"readerRelease": {"handle": 13,
                                                                              "released": None if held else True}})
                else:
                    public["readerCleanup"] = "not-acquired"
                    self.assertEqual(refusal["restricted"], {"readerAcquisition": "not-acquired"})
                self.assertEqual(refusal["facts"], public)
                self.assertFalse(cv.event_facts(events, "conversion-observed"))
                self.assertTrue(cv.event_facts(events, "operator-stop-observed"))
                self.assertEqual((result["lastCompletedStage"], result["sessionBlocked"]), ("ready", held))
                self.assertEqual(cv.event_facts(events, "conversion-session-release-observed"),
                                 [] if held else [{"markerAbsent": True, "interrupted": False}])
                self.assertIs(session.marker.is_file(), held)

    def test_watchdog_start_refusal_journals_only_observed_exit_and_cleanup(self):
        for scope, confirmed, accepted, exit_code in (("confirmed", True, True, 124),
                                                       ("unresolved", False, True, None),
                                                       ("exited-before-fallback", True, False, 19)):
            with self.subTest(scope=scope):
                job = SimulatedWindowsJob(confirmed_exit=confirmed)
                if not accepted:
                    call = job.call

                    def terminate_after_exit(name, *signature):
                        if name != "TerminateJobObject":
                            return call(name, *signature)

                        def terminate(_job, _code):
                            job.log.append(name)
                            job.active, job.exit = 0, exit_code
                            return False

                        return terminate

                    job.call = terminate_after_exit
                session = cv.SessionConversion(self.root, {"syntheticLogon": scope})
                self.journal = cv.Journal(self.root / scope, {})

                def refuse_start():
                    self.assertIn("CreateProcessW", job.log)
                    raise OSError("synthetic watchdog start refusal")

                def launch(_path, profile, _out, deadline):
                    return job.run_job([Path(sys.executable)], profile, deadline, lambda row: row, is_writer=False)

                reason = "conversion_watchdog_unavailable" if confirmed else "conversion_cleanup_unconfirmed"
                with (patch.object(cv, "threading", SimpleNamespace(
                        Thread=lambda **_: SimpleNamespace(start=refuse_start),
                        Event=threading.Event, Lock=threading.Lock)),
                      self.assertRaisesRegex(cv.Hold, "^" + reason + "$") as caught):
                    self.stage("conversion-timeout", launch, session=session)
                result = self.journal.finish(caught.exception.outcome, caught.exception.reason, inspection="withheld",
                                             controlDetected=False, sessionBlocked=self.journal.session_blocked)
                self.assertEqual((result["outcome"], result["lastCompletedStage"], result["sessionBlocked"]),
                                 ("incomplete", "ready", not confirmed))
                self.assertIn("decoded", result["unobserved"])
                self.assertFalse((self.journal.root / "inspection.pdf").exists())
                events = cv.check_journal(self.journal.root, result)
                observed = cv.single_observation(events, "conversion-observed", restricted=True)
                public, restricted = observed["facts"], observed["restricted"]
                self.assertEqual((public["launched"], public["cleanup"], public["exit"], public["treeExitCodes"]),
                                 (True, confirmed, exit_code, [exit_code] if confirmed else []))
                self.assertEqual(public["issue"], "conversion_watchdog_unavailable")
                self.assertEqual(public["finalAccounting"], {"active": 0, "total": 1})
                self.assertFalse(public["timeout"])
                self.assertIsNone(public["deadlineProof"])
                self.assertEqual(restricted["processExitCodes"], {"23": exit_code} if confirmed else {})
                self.assertEqual(restricted["processExitNs"], {"23": 10_100} if confirmed else {})
                self.assertIs(restricted["cleanupObservedMonotonicNs"] is not None, confirmed)
                termination = restricted["termination"]
                self.assertEqual((termination["origin"], termination["terminationAccepted"]),
                                 ("coordinator", accepted))
                for suffix in ("MonotonicNs", "Ns"):
                    returned = termination["returned" + suffix]
                    self.assertIsInstance(returned, int)
                    self.assertEqual(termination["accepted" + suffix], returned if accepted else None)
                self.assertEqual(session.marker.is_file(), not confirmed)
                for event in ("conversion-session-release-observed", "stale-output-rechecked"):
                    self.assertIs(bool(cv.event_facts(events, event)), confirmed)

    def test_uncertain_process_creation_without_a_root_handle_keeps_the_session_blocked(self):
        session = cv.SessionConversion(self.root, {"syntheticLogon": 1})
        job = SimulatedWindowsJob(creation_unobserved=True)

        def launch(_path, profile, _out, deadline):
            return job.run_job([Path(sys.executable)], profile, deadline, lambda row: row, is_writer=False)

        with self.assertRaisesRegex(cv.Hold, "^conversion_cleanup_unconfirmed$"):
            self.stage(None, launch, session=session)
        self.assertIn("CreateProcessW", job.log)
        self.assertEqual(cv.event_facts(self.journal.observations, "conversion-not-launched"), [])
        self.assertTrue(self.journal.session_blocked)
        with self.assertRaisesRegex(cv.Hold, "^conversion_session_cleanup_unconfirmed$"):
            session.require_released()

    def run_controlled_job(self, job, deadline):
        session = cv.SessionConversion(self.root, {"syntheticLogon": self.journal.root.name})
        results, reports, errors, old_reads = [], [], [], []
        controllers = []
        read = cv.snapshot

        def watch_snapshot(path, *args, **kwargs):
            if path.name == cv.PDF_NAME:
                old_reads.append(path)
            return read(path, *args, **kwargs)

        def start_watchdog(**options):
            worker = threading.Thread(**options, name="controlled-watchdog")
            controllers.append(worker)
            return worker

        def launch(_path, profile, _out, deadline):
            result = job.run_job([Path(sys.executable)], profile, deadline, lambda row: row, is_writer=False)
            results.append(result)
            return result

        def run():
            try:
                with (patch.object(cv, "snapshot", watch_snapshot),
                      patch.object(cv, "win_error", side_effect=OSError("synthetic native refusal")),
                      patch.object(cv, "threading", SimpleNamespace(
                          Thread=start_watchdog, Event=threading.Event, Lock=threading.Lock))):
                    try:
                        self.stage("conversion-timeout", launch, deadline=deadline, session=session)
                    except cv.Hold as issue:
                        reports.append(self.journal.finish(
                            issue.outcome, issue.reason, sessionBlocked=self.journal.session_blocked,
                            controlDetected=False, inspection="unobserved"))
            except BaseException as error:
                errors.append(error)

        coordinator = threading.Thread(target=run, daemon=True, name="controlled-coordinator")

        def release_workers():
            job.release_query.set()
            job.release_termination.set()
            coordinator.join(WAIT_SECONDS)
            for worker in controllers:
                worker.join(WAIT_SECONDS)
            if job.termination_worker is not None and job.termination_worker is not coordinator:
                job.termination_worker.join(WAIT_SECONDS)
            self.assertFalse(coordinator.is_alive())
            self.assertTrue(job.primary_closed.wait(WAIT_SECONDS) and job.reader_closed.wait(WAIT_SECONDS))

        coordinator.start()
        self.addCleanup(release_workers)
        return SimpleNamespace(coordinator=coordinator, controllers=controllers, results=results, reports=reports,
                               errors=errors, old_reads=old_reads, session=session, release=release_workers)

    def assert_held_job_record(self, attempt):
        self.assertEqual(attempt.errors, [])
        result, = attempt.results
        report, = attempt.reports
        self.assertEqual((report["outcome"], report["reason"], report["stoppedStage"], report["lastCompletedStage"]),
                         ("incomplete", "conversion_cleanup_unconfirmed", "conversion", "ready"))
        self.assertEqual((report["sessionBlocked"], report["controlDetected"], report["inspection"]),
                         (True, False, "unobserved"))
        self.assertTrue(attempt.session.marker.is_file())
        self.assertFalse((self.journal.root / "inspection.pdf").exists())
        self.assertEqual(len(attempt.old_reads), 1, "only the stale injection may be read")
        for event in ("stale-output-rechecked", "conversion-session-release-observed"):
            self.assertEqual(cv.event_facts(self.journal.observations, event), [])
        observed = cv.single_observation(cv.check_journal(self.journal.root, report),
                                         "conversion-observed", restricted=True)
        for key in ("timeout", "cleanup", "deadlineProof", "exit", "treeExitCodes", "terminatedOwnedTree"):
            self.assertEqual(observed["facts"][key], result[key])
        self.assertEqual(observed["restricted"]["termination"], result["termination"])
        self.assertEqual((result["timeout"], result["cleanup"], result["deadlineProof"], result["exit"],
                          result["exitNs"], result["treeExitCodes"], result["cleanupObservedNs"]),
                         (False, False, None, None, None, [], None))
        terminal = self.journal.root / "result.json"
        self.assertEqual(cv.read_json(terminal), report)
        return result, terminal.read_bytes()

    def assert_late_job_release(self, job, attempt, terminal):
        attempt.release()
        self.assertEqual(job.requests, [(11, 124)])
        self.assertEqual(job.job_handles, set())
        self.assertEqual(job.effects.count(("close", 11)), 1)
        self.assertEqual(job.effects.count(("close", 13)), 1)
        self.assertEqual(job.effects.count(("last-job-close", 11)) + job.effects.count(("last-job-close", 13)), 1)
        self.assertNotIn("WaitForSingleObject", job.log)
        self.assertTrue(attempt.session.marker.is_file())
        self.assertEqual((self.journal.root / "result.json").read_bytes(), terminal)
        self.assertEqual(len(attempt.old_reads), 1)

    def test_stalled_accounting_preserves_duplicate_through_primary_close_and_terminal_hold(self):
        for accepted in (True, False):
            with self.subTest(accepted=accepted):
                self.journal = cv.Journal(self.root / f"stalled-accounting-{accepted}", {})
                self.journal.complete("source")
                self.journal.complete("tools")
                job = ControlledWindowsJob(stall_query=True, accept_termination=accepted)
                attempt = self.run_controlled_job(job, .15)
                self.assertTrue(job.query_entered.wait(WAIT_SECONDS), attempt.errors)
                attempt.coordinator.join(WAIT_SECONDS)
                self.assertFalse(attempt.coordinator.is_alive(), "terminal record waited for blocked accounting")
                result, terminal = self.assert_held_job_record(attempt)
                self.assertEqual(job.effects, [("query-entered", 13), ("termination-entered", 11),
                                               ("termination-returned", 11), ("close", 11)])
                self.assertEqual(job.job_handles, {13})
                self.assertEqual(job.requests, [(11, 124)])
                self.assertIs(result["terminatedOwnedTree"], accepted)
                term = result["termination"]
                self.assertIs(term["terminationAccepted"], accepted)
                self.assertIsInstance(term.get("returnedMonotonicNs"), int, "native return was not retained")
                self.assertLessEqual(term["requestedMonotonicNs"], term["returnedMonotonicNs"])
                self.assertEqual(term["acceptedMonotonicNs"], term["returnedMonotonicNs"] if accepted else None)
                self.assert_late_job_release(job, attempt, terminal)
                self.assertEqual(job.effects[-3:], [("query-returned", 13), ("close", 13), ("last-job-close", 13)])

    def assert_stalled_termination(self, *, watchdog):
        job = ControlledWindowsJob(stall_termination=True, watchdog=watchdog)
        attempt = self.run_controlled_job(job, .10 if watchdog else 10)
        self.assertTrue(job.termination_entered.wait(WAIT_SECONDS), "native termination request was never entered")
        attempt.coordinator.join(WAIT_SECONDS)
        self.assertFalse(attempt.coordinator.is_alive(), "native termination occupied the coordinator past cleanup budget")
        (deadline_worker,) = attempt.controllers
        self.assertIs(job.termination_worker is deadline_worker, watchdog)
        self.assertIsNot(job.termination_worker, attempt.coordinator)
        self.assertFalse(job.termination_returned.is_set())
        self.assertFalse(job.primary_closed.is_set())
        self.assertTrue(job.reader_closed.wait(WAIT_SECONDS))
        self.assertEqual(job.job_handles, {11})
        self.assertEqual(job.requests, [(11, 124)])
        self.assertIn(("close", 13), job.effects)
        self.assertNotIn(("last-job-close", 13), job.effects)
        result, terminal = self.assert_held_job_record(attempt)
        self.assertFalse(result["terminatedOwnedTree"])
        self.assertEqual(result["issue"].reason, "conversion_cutoff_unobserved" if watchdog
                         else "conversion_job_observation_unavailable")
        term = result["termination"]
        self.assertGreater(term["requestedMonotonicNs"], 0)
        self.assertIsNone(term["terminationAccepted"], "a pending call has no observed acceptance or refusal")
        self.assertEqual(term["origin"], "watchdog" if watchdog else "coordinator")
        self.assertEqual((term["terminationAccepted"], term["returnedNs"], term["returnedMonotonicNs"],
                          term["acceptedNs"], term["acceptedMonotonicNs"]), (None, None, None, None, None))
        if watchdog:
            self.assertEqual((term["active"], term["total"]), (1, 1))
            self.assertLessEqual(term["liveObservedMonotonicNs"], term["requestedMonotonicNs"])
        else:
            self.assertEqual((term["active"], term["total"], term["liveObservedMonotonicNs"]), (None, None, None))
        self.assert_late_job_release(job, attempt, terminal)
        self.assertEqual(job.effects[-3:], [("termination-returned", 11), ("close", 11), ("last-job-close", 11)])
        self.assertIsNone(term["terminationAccepted"], "late native return rewrote observed evidence")

    def test_coordinator_fallback_returns_held_while_native_termination_is_stalled(self):
        self.assert_stalled_termination(watchdog=False)

    def test_watchdog_request_returns_held_while_native_termination_is_stalled(self):
        self.assert_stalled_termination(watchdog=True)


class SimulatedWindowsJob(cv.Windows):
    """Portable Win32 boundary double. The driver's creation and cleanup code runs unchanged."""

    started = 116444736000000100

    def __init__(self, *, interrupt_creation=False, confirmed_exit=True, exit_before_cutoff=False, owned_child=False,
                 prelaunch_refusal=None, creation_unobserved=False):
        self.interrupt_creation = interrupt_creation
        self.confirmed_exit = confirmed_exit
        self.exit_before_cutoff = exit_before_cutoff
        self.owned_child = owned_child
        self.prelaunch_refusal = prelaunch_refusal
        self.creation_unobserved = creation_unobserved
        self.log = []
        self.clock = 1.0
        self.active = self.total = self.exit = 0
        self.attached = False

    def call(self, name, *_signature):
        def invoke(*args):
            self.log.append(name)
            if name == "CreateJobObjectW":
                return None if self.prelaunch_refusal == "conversion_job_unavailable" else 11
            if name == "GetCurrentProcess":
                return 10
            if name == "DuplicateHandle":
                assert args[:3] == (10, 11, 10)
                args[3]._obj.value = 13
                return True
            if name == "CreateIoCompletionPort":
                return 12
            if name == "SetInformationJobObject":
                if args[1] == 9:
                    assert args[2]._obj.basic.flags == 0x2000
                return True
            if name == "InitializeProcThreadAttributeList":
                args[3]._obj.value = 0 if self.prelaunch_refusal == "conversion_job_launch_attributes_unavailable" else 128
                return args[0] is not None
            if name == "UpdateProcThreadAttribute":
                assert args[2] == 0x0002000D and args[3]._obj[0] == 11
                self.attached = True
                return True
            if name == "CreateProcessW":
                assert self.attached and args[5] & 4 and args[5] & 0x00080000
                assert args[-2]._obj.attributes
                self.invocation = {"executable": args[0], "commandLine": args[1].value, "cwd": args[7]}
                args[1].value = ""
                if self.creation_unobserved:
                    raise OSError("synthetic process creation uncertainty")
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
                self.clock = self.wake_time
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
        return True

    def inspect(self, pid, handle, _parent):
        return {"pid": pid, "started": self.started if handle == 21 else self.started + 4}

    def processes(self):
        if self.prelaunch_refusal == "existing_writer_process":
            return {24: {"image": "soffice.bin"}}
        return {24: {"parent": 23, "image": "synthetic-child"}}

    def open(self, _access, _inherit, pid):
        assert pid == 24
        return 31


class ControlledWindowsJob(SimulatedWindowsJob):
    """Track native entry, return, and physical job-handle custody independently."""

    def __init__(self, *, stall_query=False, stall_termination=False, accept_termination=True, watchdog=False):
        super().__init__()
        self.stall_query = stall_query
        self.stall_termination = stall_termination
        self.accept_termination = accept_termination
        self.watchdog = watchdog
        self.query_entered = threading.Event()
        self.release_query = threading.Event()
        self.termination_entered = threading.Event()
        self.termination_returned = threading.Event()
        self.release_termination = threading.Event()
        self.primary_closed = threading.Event()
        self.reader_closed = threading.Event()
        self.termination_worker = None
        self.effects = []
        self.requests = []
        self.job_handles = {11, 13}

    def call(self, name, *_signature):
        invoke = super().call(name, *_signature)
        if name == "QueryInformationJobObject":
            def query(handle, *args):
                self.effects.append(("query-entered", handle))
                self.query_entered.set()
                if self.stall_query:
                    assert self.release_query.wait(STALL_SECONDS), "accounting fixture did not release its query"
                assert handle == 13 and handle in self.job_handles
                observation = invoke(handle, *args)
                self.effects.append(("query-returned", handle))
                return observation
            return query
        if name == "GetQueuedCompletionStatus":
            def completion(*_args):
                if self.watchdog:
                    assert self.termination_entered.wait(WAIT_SECONDS), "watchdog never reached native termination"
                    return True
                raise cv.Hold("conversion_job_observation_unavailable")
            return completion
        if name == "TerminateJobObject":
            def terminate(handle, code):
                self.requests.append((handle, code))
                self.effects.append(("termination-entered", handle))
                self.termination_worker = threading.current_thread()
                self.termination_entered.set()
                if self.stall_termination:
                    assert self.release_termination.wait(STALL_SECONDS), "termination fixture did not release its request"
                assert handle == 11 and handle in self.job_handles
                accepted = invoke(handle, code) if self.accept_termination else False
                self.effects.append(("termination-returned", handle))
                self.termination_returned.set()
                return accepted
            return terminate
        return invoke

    def close(self, handle):
        closed = super().close(handle)
        if handle in (11, 13):
            self.job_handles.remove(handle)
            self.effects.append(("close", handle))
            if not self.job_handles:
                self.effects.append(("last-job-close", handle))
            (self.primary_closed if handle == 11 else self.reader_closed).set()
        return closed

    def inspect(self, pid, handle, parent):
        return super().inspect(pid, handle, parent) | {
            "binary": {"bytes": 15, "sha256": "c" * 64, "machine": "ARM64", "versions": {}}}


class CallerCloseJob(SimulatedWindowsJob):
    """Record acquired identities, raw close returns, and native side effects."""

    def __init__(self, effect):
        super().__init__(prelaunch_refusal="conversion_job_launch_attributes_unavailable")
        self.effect = effect
        self.acquired = []
        self.remaining = {}
        self.released = []
        self.close_calls = []
        self.raw_returns = []

    def acquire(self, handle, identity):
        assert handle not in self.remaining
        self.acquired.append(identity)
        self.remaining[handle] = identity

    def call(self, name, *_signature):
        invoke = super().call(name, *_signature)

        def observed(*args):
            if name == "CreateProcessW":
                try:
                    return invoke(*args)
                finally:
                    info = args[-1]._obj
                    if info.process:
                        self.acquire(info.process, "process")
                        self.acquire(info.thread, "thread")
            result = invoke(*args)
            if name == "CreateJobObjectW":
                self.acquire(result, "primary")
            elif name == "CreateIoCompletionPort":
                self.acquire(result, "port")
            elif name == "DuplicateHandle":
                self.acquire(args[3]._obj.value, "reader")
            return result
        return observed

    def close(self, handle):
        self.close_calls.append(handle)
        if self.remaining[handle] == "reader":
            if self.effect == "before":
                raise KeyboardInterrupt
            if self.effect == "refusal":
                self.raw_returns.append((handle, 0))
                return 0
        self.released.append(self.remaining.pop(handle))
        self.raw_returns.append((handle, 1))
        if handle == 13 and self.effect == "after":
            self.acquire(handle, "reused")
            raise KeyboardInterrupt
        return 1


class OwnedJobTests(unittest.TestCase):
    def observe_job(self, job, arguments=None, cwd=None, *, late_watchdog=False, delay=0, deadline=1,
                    interrupt_join=False):
        job.wake_time = job.clock + deadline + delay
        class CutoffEvent:
            flag = False

            def set(self):
                self.flag = True

            def is_set(self):
                return self.flag

            def wait(self, _seconds):
                return self.flag

        class CutoffThread:
            def __init__(self, target, daemon):
                self.target = target
                assert daemon

            def start(self):
                self.armed = job.clock

            def join(self, _timeout):
                if interrupt_join:
                    raise KeyboardInterrupt
                clock = iter((job.clock if late_watchdog else self.armed,))
                with patch.object(cv.time, "monotonic_ns", lambda: int(next(clock, job.clock) * 10**9)):
                    self.target()

        lock = cv.threading.Lock
        with (patch.object(cv.time, "monotonic", lambda: job.clock),
              patch.object(cv.time, "monotonic_ns", lambda: int(job.clock * 10**9)),
              patch.object(cv, "threading", SimpleNamespace(Thread=CutoffThread, Event=CutoffEvent, Lock=lock))):
            return job.run_job(arguments or [Path(sys.executable)], cwd or Path.cwd(), deadline, lambda row: row,
                               is_writer=arguments is not None)

    def test_writer_job_retains_the_exact_windows_creation_inputs(self):
        job = SimulatedWindowsJob(owned_child=True)
        writer = PureWindowsPath(r"C:\Synthetic Tools\soffice.com")
        cwd = PureWindowsPath(r"C:\Synthetic Evidence\Résumé #1\restricted")
        profile = "-env:UserInstallation=file:///C:/Synthetic%20Evidence/R%C3%A9sum%C3%A9%20%231/restricted/profile"
        arguments = [writer, profile, "--headless", "--convert-to", "pdf:writer_pdf_Export",
                     "--outdir", cwd / "output", cwd / "staged" / cv.FILENAME]
        result = self.observe_job(job, arguments, cwd)
        self.assertIsNone(result["issue"])
        self.assertTrue(result["launched"] and result["cleanup"])
        self.assertEqual(result["invocation"], job.invocation)
        self.assertEqual(job.invocation, {"executable": str(writer), "cwd": str(cwd), "commandLine": (
            r'"C:\Synthetic Tools\soffice.com" -env:UserInstallation=file:///C:/Synthetic%20Evidence/'
            r'R%C3%A9sum%C3%A9%20%231/restricted/profile --headless --convert-to pdf:writer_pdf_Export '
            r'--outdir "C:\Synthetic Evidence\Résumé #1\restricted\output" '
            r'"C:\Synthetic Evidence\Résumé #1\restricted\staged\CV variant.docx"')})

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
            root = Path(root).resolve()
            session = cv.SessionConversion(root, {"syntheticLogon": 1})
            path = root / cv.FILENAME
            cv.write_new(path, b"synthetic retained input")
            source = cv.snapshot(path, 65536)
            binding = {"byteCount": len(source.data), "sha256": source.public["sha256"]}
            journal = cv.Journal(root / "attempt", {})
            with self.assertRaisesRegex(cv.Hold, "^conversion_cleanup_unconfirmed$"):
                cv.stage_output(journal, None, source, path, binding, lambda *_: self.observe_job(job),
                                session=session, guard=portable_guard)
            (observed,) = cv.event_facts(journal.observations, "conversion-observed")
            self.assertEqual((observed["launched"], observed["cleanup"], observed["treeExitCodes"]), (True, False, []))
            self.assertEqual(observed["issue"], "conversion_interrupted")
            self.assertFalse(cv.event_facts(journal.observations, "conversion-session-release-observed"))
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

    def test_watchdog_started_after_cutoff_cleans_up_without_confirming_timeout(self):
        result = self.observe_job(SimulatedWindowsJob(), late_watchdog=True, delay=1)
        self.assertEqual(result["issue"].reason, "conversion_cutoff_unobserved")
        self.assertIsNone(result["deadlineProof"])
        self.assertFalse(result["timeout"])
        self.assertTrue(result["cleanup"] and result["terminatedOwnedTree"])

    def test_armed_watchdog_waking_five_minutes_late_terminates_without_timeout_credit(self):
        job = SimulatedWindowsJob()
        result = self.observe_job(job, delay=300, deadline=cv.DEADLINE)
        term = result["termination"]
        cutoff = result["launchMonotonicNs"] + cv.DEADLINE * 10**9
        self.assertLess(term["armedMonotonicNs"], cutoff)
        self.assertEqual(term["liveObservedMonotonicNs"] - cutoff, 300 * 10**9)
        self.assertTrue(term["terminationAccepted"])
        self.assertEqual(job.log.count("TerminateJobObject"), 1)
        self.assertEqual((result["cleanup"], result["terminatedOwnedTree"], result["exit"]), (True, True, 124))
        self.assertEqual((result["timeout"], result["deadlineProof"]), (False, None))
        self.assertEqual(result["issue"].reason, "conversion_cutoff_unobserved")

    def test_stop_while_waiting_for_watchdog_still_requests_owned_cleanup(self):
        job = SimulatedWindowsJob()
        result = self.observe_job(job, interrupt_join=True)
        self.assertTrue(result["interrupted"] and result["cleanup"] and result["terminatedOwnedTree"])
        self.assertEqual(job.log.count("TerminateJobObject"), 1)
        self.assertEqual(result["treeExitCodes"], [124])
        self.assertEqual(result["issue"].reason, "conversion_interrupted")
        self.assertIsNone(result["deadlineProof"])

    def test_owned_tree_freshness_uses_latest_reaped_child_exit(self):
        job = SimulatedWindowsJob(owned_child=True)
        result = self.observe_job(job)
        self.assertIsNone(result["issue"])
        self.assertTrue(result["cleanup"])
        self.assertEqual(result["processExitNs"], {23: 10_100, 24: 10_500})
        self.assertEqual(result["exitNs"], 10_500)
        self.assertIsNone(result["termination"])
        self.assertNotIn("TerminateJobObject", job.log)

    def assert_reader_start_interrupted(self, job):
        with self.assertRaisesRegex(cv.NoConversionLaunch, "^conversion_interrupted$"):
            job.run_job([Path(sys.executable)], Path.cwd(), .1, lambda row: row, is_writer=False)
        self.assertEqual(job.log.count("DuplicateHandle"), 1)
        self.assertEqual(job.log.count(("close", 11)), 1)
        self.assertEqual(job.log.count(("close", 12)), 1)
        self.assertNotIn("CreateProcessW", job.log)
        self.assertNotIn("QueryInformationJobObject", job.log)
        self.assertNotIn("TerminateJobObject", job.log)

    def check_caller_reader_close(self, effect, expected_release, *, startup_stop=False):
        job = CallerCloseJob(effect)
        readers, queued = [], []
        reader_type = cv.JobAccountingReader

        def reader(*args):
            observed = reader_type(*args)
            readers.append(observed)
            return observed

        def start_reader(target, daemon):
            if startup_stop:
                return SimpleNamespace(start=Mock(side_effect=KeyboardInterrupt))
            return SimpleNamespace(start=lambda: queued.append(target))

        with (patch.object(cv, "Thread", start_reader),
              patch.object(cv, "JobAccountingReader", side_effect=reader),
              self.assertRaises(cv.NoConversionLaunch) as raised):
            job.run_job([Path(sys.executable)], Path.cwd(), .1, lambda row: row, is_writer=False)
        self.assertEqual(len(queued), int(not startup_stop))
        for enter in queued:
            enter()
        (reader,) = readers
        stopped = startup_stop or effect in ("before", "after")
        self.assertEqual(raised.exception.reason, "conversion_interrupted" if stopped else
                         "conversion_job_launch_attributes_unavailable")
        self.assertNotIn("CreateProcessW", job.log)
        self.assertNotIn("QueryInformationJobObject", job.log)
        self.assertFalse(reader.worker_owns_handle)
        self.assertEqual(job.acquired, ["primary", "port", "reader"] + (["reused"] if effect == "after" else []))
        self.assertCountEqual(job.released, ["primary", "port"] + (["reader"] if effect in ("success", "after") else []))
        self.assertEqual(dict(job.raw_returns), {11: 1, 12: 1} |
                         ({} if effect == "before" else {13: int(effect != "refusal")}))
        self.assertEqual(job.remaining, {13: "reader"} if effect in ("refusal", "before") else
                         {13: "reused"} if effect == "after" else {})
        self.assertCountEqual(job.close_calls, [11, 12, 13])
        facts = {"handle": 13, "released": expected_release}
        self.assertEqual(getattr(reader, "caller_release", None), facts,
                         (job.acquired, job.released, job.remaining, job.raw_returns, reader.handle.value))
        self.assertEqual(getattr(raised.exception, "reader_release", None), facts)
        self.assertEqual(reader.handle.value, None if expected_release else 13)
        reader.close()
        self.assertCountEqual(job.close_calls, [11, 12, 13])

    def test_caller_reader_close_records_raw_success_before_forgetting_duplicate(self):
        self.check_caller_reader_close("success", True)

    def test_caller_reader_close_refusal_retains_unresolved_duplicate(self):
        self.check_caller_reader_close("refusal", False)

    def test_caller_reader_close_interrupted_before_native_effect_retains_unresolved_duplicate(self):
        self.check_caller_reader_close("before", None)

    def test_caller_reader_close_interrupted_after_effect_keeps_reused_handle_outside_cleanup(self):
        self.check_caller_reader_close("after", None)

    def test_caller_reader_cleanup_after_startup_stop_retains_identity_when_close_is_interrupted(self):
        self.check_caller_reader_close("before", None, startup_stop=True)

    def test_unclaimed_reader_after_process_creation_keeps_unresolved_close_evidence(self):
        job = CallerCloseJob("refusal")
        job.prelaunch_refusal = None
        job.interrupt_creation = True
        queued = []

        def start_reader_or_terminator(target, daemon):
            if not queued:
                return SimpleNamespace(start=lambda: queued.append(target))
            return threading.Thread(target=target, daemon=daemon)

        with patch.object(cv, "Thread", start_reader_or_terminator):
            result = job.run_job([Path(sys.executable)], Path.cwd(), .1, lambda row: row, is_writer=False)
        (enter,) = queued
        enter()
        self.assertTrue(result["launched"] and result["interrupted"])
        self.assertFalse(result["cleanup"])
        self.assertEqual(job.remaining, {13: "reader"})
        self.assertCountEqual(job.acquired, ["primary", "port", "reader", "process", "thread"])
        self.assertCountEqual(job.released, ["primary", "port", "process", "thread"])
        self.assertEqual(job.close_calls.count(13), 1)
        self.assertIn((13, 0), job.raw_returns)
        self.assertEqual(result.get("readerRelease"), {"handle": 13, "released": False})

    def test_reader_start_interruption_before_thread_creation_closes_duplicate_from_caller(self):
        job = SimulatedWindowsJob()
        with patch.object(cv, "Thread", side_effect=KeyboardInterrupt):
            self.assert_reader_start_interrupted(job)
        self.assertEqual(job.log.count(("close", 13)), 1)
        self.assertLess(job.log.index(("close", 13)), job.log.index(("close", 11)))

    def test_reader_start_interruption_before_ownership_cancels_late_worker_without_double_close(self):
        job = SimulatedWindowsJob()
        enter_worker = threading.Event()
        queue = cv.SimpleQueue()
        workers = []

        def interrupted_start(target, daemon):
            def enter():
                if enter_worker.wait(STALL_SECONDS):
                    target()

            def start():
                worker = threading.Thread(target=enter, daemon=daemon)
                workers.append(worker)
                worker.start()
                raise KeyboardInterrupt
            return SimpleNamespace(start=start)

        try:
            with (patch.object(cv, "Thread", interrupted_start),
                  patch.object(cv, "SimpleQueue", return_value=queue)):
                self.assert_reader_start_interrupted(job)
            self.assertEqual(job.log.count(("close", 13)), 1)
        finally:
            queue.put(None)
            enter_worker.set()
            for worker in workers:
                worker.join(WAIT_SECONDS)
                self.assertFalse(worker.is_alive())
        self.assertEqual(job.log.count(("close", 13)), 1)
        self.assertNotIn("QueryInformationJobObject", job.log)

    def test_reader_start_interruption_after_ownership_leaves_close_to_worker(self):
        job = SimulatedWindowsJob()
        query_queue = cv.SimpleQueue()
        worker_ready = threading.Event()
        release_worker = threading.Event()
        workers = []

        def get():
            worker_ready.set()
            self.assertTrue(release_worker.wait(STALL_SECONDS))
            return query_queue.get()

        def interrupted_start(target, daemon):
            def start():
                worker = threading.Thread(target=target, daemon=daemon)
                workers.append(worker)
                worker.start()
                self.assertTrue(worker_ready.wait(WAIT_SECONDS))
                raise KeyboardInterrupt
            return SimpleNamespace(start=start)

        with patch.object(cv, "SimpleQueue", return_value=SimpleNamespace(get=get, put=query_queue.put)):
            try:
                with patch.object(cv, "Thread", interrupted_start):
                    self.assert_reader_start_interrupted(job)
                self.assertNotIn(("close", 13), job.log)
            finally:
                release_worker.set()
                for worker in workers:
                    worker.join(WAIT_SECONDS)
                    closed_after_handoff = not worker.is_alive()
                    if not closed_after_handoff:
                        query_queue.put(None)
                        worker.join(WAIT_SECONDS)
                    self.assertTrue(closed_after_handoff, "the owner did not receive a stop after startup interruption")
        self.assertEqual(job.log.count(("close", 13)), 1)
        self.assertLess(job.log.index(("close", 11)), job.log.index(("close", 13)))

    def test_reader_constructor_handoff_stop_closes_duplicate_without_launch(self):
        job = SimulatedWindowsJob()
        worker_ready = threading.Event()
        requests = cv.SimpleQueue()
        workers = []
        constructor = cv.JobAccountingReader

        def get():
            worker_ready.set()
            return requests.get()

        def tracked_thread(**kwargs):
            worker = threading.Thread(**kwargs)
            workers.append(worker)
            return worker

        def stop_after_construction(*args):
            constructor(*args)
            # The old constructor already owns a live duplicate at this point.
            if workers:
                self.assertTrue(worker_ready.wait(WAIT_SECONDS))
            raise KeyboardInterrupt

        with (patch.object(cv, "JobAccountingReader", side_effect=stop_after_construction),
              patch.object(cv, "Thread", tracked_thread),
              patch.object(cv, "SimpleQueue", return_value=SimpleNamespace(get=get, put=requests.put))):
            try:
                with self.assertRaisesRegex(cv.NoConversionLaunch, "^conversion_interrupted$"):
                    job.run_job([Path(sys.executable)], Path.cwd(), .1, lambda row: row, is_writer=False)
                for worker in workers:
                    worker.join(WAIT_SECONDS)
                    self.assertFalse(worker.is_alive(), "reader still waiting after coordinator returned")
                self.assertEqual(job.log.count(("close", 13)), job.log.count("DuplicateHandle"))
            finally:
                requests.put(None)
                for worker in workers:
                    worker.join(WAIT_SECONDS)
        self.assertEqual(job.log.count(("close", 11)), 1)
        self.assertEqual(job.log.count(("close", 12)), 1)
        self.assertNotIn("CreateProcessW", job.log)
        self.assertNotIn("TerminateJobObject", job.log)

    def test_interrupted_idle_reader_wakeup_resumes_and_closes_the_remaining_job_handles(self):
        for delivered in (False, True):
            with self.subTest(delivered=delivered):
                job = SimulatedWindowsJob(owned_child=True)
                requests = cv.SimpleQueue()
                workers = []
                stops = []

                class ReaderRequests:
                    get = requests.get

                    def put(self, value):
                        if value is None:
                            stops.append(value)
                            if len(stops) == 1:
                                if delivered:
                                    requests.put(value)
                                raise KeyboardInterrupt
                        requests.put(value)

                def track_reader(target, daemon):
                    worker = threading.Thread(target=target, daemon=daemon)
                    workers.append(worker)
                    return worker

                original_queue = cv.SimpleQueue
                queues = iter((ReaderRequests(),))
                try:
                    with (patch.object(cv, "Thread", track_reader),
                          patch.object(cv, "SimpleQueue", side_effect=lambda: next(queues, None) or original_queue())):
                        try:
                            result = self.observe_job(job)
                        except KeyboardInterrupt:
                            self.fail(f"reader shutdown interrupted coordinator cleanup: {job.log}")
                    self.assertTrue(result["interrupted"])
                    self.assertTrue(result["cleanup"])
                    self.assertEqual(result["treeExitCodes"], [0, 0])
                    for worker in workers:
                        worker.join(WAIT_SECONDS)
                        self.assertFalse(worker.is_alive())
                    for owned in (11, 12, 13, 21, 22, 31):
                        self.assertEqual(job.log.count(("close", owned)), 1, job.log)
                finally:
                    requests.put(None)
                    for worker in workers:
                        worker.join(WAIT_SECONDS)

    def test_watchdog_start_refusal_returns_owned_cleanup_without_timeout_credit(self):
        job = SimulatedWindowsJob()
        workers = []

        def thread(**kwargs):
            worker = threading.Thread(**kwargs)
            workers.append(worker)
            return worker

        def refuse_start():
            self.assertIn("CreateProcessW", job.log)
            raise RuntimeError("synthetic watchdog start refusal")

        with (patch.object(cv, "Thread", thread),
              patch.object(cv, "threading", SimpleNamespace(
                  Thread=lambda **_: SimpleNamespace(start=refuse_start), Event=threading.Event, Lock=threading.Lock))):
            result = job.run_job([Path(sys.executable)], Path.cwd(), .1, lambda row: row, is_writer=False)
        for worker in workers:
            worker.join(WAIT_SECONDS)
            self.assertFalse(worker.is_alive())
        self.assertEqual((result["issue"].outcome, result["issue"].reason),
                         ("incomplete", "conversion_watchdog_unavailable"))
        self.assertTrue(result["launched"] and result["cleanup"] and result["terminatedOwnedTree"])
        self.assertEqual((result["exit"], result["processExitCodes"], result["processExitNs"]),
                         (124, {23: 124}, {23: 10_100}))
        self.assertEqual(result["finalAccounting"], {"active": 0, "total": 1})
        self.assertEqual(result["termination"]["origin"], "coordinator")
        self.assertTrue(result["termination"]["terminationAccepted"])
        self.assertIsNotNone(result["cleanupObservedMonotonicNs"])
        self.assertFalse(result["timeout"])
        self.assertIsNone(result["deadlineProof"])
        self.assertNotIn("ResumeThread", job.log)
        self.assertEqual(job.log.count("TerminateJobObject"), 1)
        for handle in (11, 12, 13, 21, 22):
            self.assertEqual(job.log.count(("close", handle)), 1)

    def test_stalled_job_accounting_cannot_delay_cleanup_or_prove_timeout(self):
        class StalledAccountingJob(SimulatedWindowsJob):
            def __init__(self):
                super().__init__()
                self.query_started = threading.Event()
                self.release_query = threading.Event()
                self.termination_requested = threading.Event()

            def call(self, name, *_signature):
                observe = super().call(name, *_signature)
                if name == "QueryInformationJobObject":
                    def blocked_query(*args):
                        self.query_started.set()
                        self.release_query.wait(STALL_SECONDS)
                        return observe(*args)
                    return blocked_query
                if name == "TerminateJobObject":
                    def terminate(*args):
                        self.termination_requested.set()
                        return observe(*args)
                    return terminate
                return observe

        job = StalledAccountingJob()
        results, errors = [], []

        def run():
            try:
                results.append(job.run_job([Path(sys.executable)], Path.cwd(), .05, lambda row: row, is_writer=False))
            except BaseException as error:
                errors.append(error)

        worker = threading.Thread(target=run, daemon=True)
        worker.start()
        try:
            self.assertTrue(job.query_started.wait(WAIT_SECONDS))
            self.assertTrue(job.termination_requested.wait(.5), "cleanup waited for native accounting")
            worker.join(.5)
            self.assertFalse(worker.is_alive(), "handoff waited for native accounting")
        finally:
            job.release_query.set()
            worker.join(WAIT_SECONDS)
        self.assertEqual(errors, [])
        result, = results
        self.assertEqual(job.log.count("TerminateJobObject"), 1)
        self.assertTrue(result["terminatedOwnedTree"] and result["termination"]["terminationAccepted"])
        self.assertFalse(result["timeout"] or result["cleanup"])
        self.assertIsNone(result["deadlineProof"])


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

    def test_catalog_only_same_family_face_can_prevent_unique_attribution(self):
        with tempfile.TemporaryDirectory() as root:
            root = Path(root).resolve()
            pinned, visible = (root / name for name in ("registered.ttf", "catalog-only.ttf"))
            outlines = [(500, 60), (501, 70), (502, 80)]
            pinned.write_bytes(small_truetype([*outlines, (800, 70)]))
            visible.write_bytes(small_truetype([*outlines, (850, 90)]))
            registry = SimpleNamespace(HKEY_LOCAL_MACHINE=1, HKEY_CURRENT_USER=2, REG_SZ=1, REG_EXPAND_SZ=2,
                                       OpenKey=lambda *_: nullcontext(), QueryInfoKey=lambda _: (0, 1, 0),
                                       EnumValue=lambda *_: ("Synthetic Regular", str(pinned), 1))
            listing = {(file, 0, cv.sha(file.read_bytes())) for file in (pinned, visible)}

            def measure(fonts):
                (face,) = fonts
                unit, glyphs = face.signatures()
                return [(unit, glyphs, {"family": "Synthetic", "style": "Regular", "faceIndex": 0,
                                        "postscript": "Synthetic-regular"})]

            page, inventory, declared = self.font_runs()
            with (patch.dict(sys.modules, {"winreg": registry}),
                  patch.object(cv, "measured_font_faces", side_effect=measure),
                  patch.object(cv, "enabled_font_files", return_value=listing) as catalog):
                measured, private = cv.font_inventory({})
                self.assertEqual(len(measured), 2)
                self.assertTrue(all(face["enabled"] for face in measured))
                self.assertNotIn(str(visible), {row[-1] for row in private["registered"]})
                with self.assertRaisesRegex(cv.Hold, "^effective_font_attribution_unresolved$"):
                    cv.reconcile_fonts([page], [inventory[1], *measured], declared, [])
                catalog.return_value = {(file, index, digest) for file, index, digest in listing if file == pinned}
                measured, _ = cv.font_inventory({})
                selected = cv.reconcile_fonts([page], [inventory[1], *measured], declared, [])
                self.assertEqual({role: cv.font_face_identity(pin) for role, pin in selected.items()},
                                 {role: cv.font_face_identity(pin) for role, pin in declared.items()})
                for wrong_index, wrong_digest in ((1, declared["regular"]["sha256"]), (0, "0" * 64)):
                    catalog.return_value = {(pinned, wrong_index, wrong_digest)}
                    with self.assertRaisesRegex(cv.Hold, "^enabled_font_inventory_unresolved$"):
                        cv.font_inventory({})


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
    def test_score_result_recovers_before_opening_the_exclusive_pending_leaf(self):
        with tempfile.TemporaryDirectory() as temporary:
            score = Path(temporary) / "score"
            journal = cv.Journal(score, {"phase": "score"})
            target = score / "result.json"
            pending = score / ".pending-result.json"
            initialize = cv.ScoreLeaf.__init__
            cuts = []

            def interrupted_initialize(leaf, path, *args):
                if path == pending and not cuts:
                    cuts.append((len(list(score.glob("*-score-closed.json"))), target.exists(), pending.exists()))
                    raise KeyboardInterrupt
                initialize(leaf, path, *args)

            with patch.object(cv.ScoreLeaf, "__init__", interrupted_initialize):
                try:
                    result = journal.finish("incomplete", "operator_stop")
                except cv.Hold as error:
                    self.fail((error.reason, cuts, target.exists(), pending.exists()))
            self.assertEqual(cuts, [(1, False, False)])
            self.assertEqual(cv.read_json(target), result)
            self.assertEqual(len(cv.event_facts(cv.check_journal(score, result), "score-closed")), 1)
            self.assertFalse(pending.exists())

    def test_score_result_recovers_the_same_verified_publication_after_interruption(self):
        with tempfile.TemporaryDirectory() as temporary:
            score = Path(temporary) / "score"
            journal = cv.Journal(score, {"phase": "score"})
            target = score / "result.json"
            pending = score / ".pending-result.json"
            verify = cv.ScoreLeaf.confirm_publication
            cuts = []

            def interrupt_confirmed_publication(leaf, path):
                verify(leaf, path)
                if path == target and not cuts and pending.exists():
                    saved = cv.read_json(target)
                    terminals = cv.event_facts(cv.check_journal(score, saved), "score-closed")
                    cuts.append((target.stat().st_ino, target.read_bytes(), len(terminals)))
                    raise KeyboardInterrupt

            with patch.object(cv.ScoreLeaf, "confirm_publication", interrupt_confirmed_publication):
                try:
                    result = journal.finish("incomplete", "operator_stop")
                except cv.Hold as error:
                    self.fail((error.reason, cv.read_json(target)["reason"], cuts[0][2], pending.exists()))
            self.assertEqual(cuts, [(target.stat().st_ino, target.read_bytes(), 1)])
            self.assertEqual(cv.read_json(target), result)
            self.assertEqual(len(cv.event_facts(cv.check_journal(score, result), "score-closed")), 1)
            self.assertFalse(pending.exists())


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
            witness = cv.prerequisite_review(journal, value, value["role"], subject, str(evidence))
            result = journal.finish("reference-captured", "independent_review_pending")
            cv.check_journal(journal.root, result)
            evidence.write_bytes(original + b" altered")
            with self.assertRaisesRegex(cv.Hold, "^review_evidence_digest_mismatch$"):
                cv.check_journal(journal.root, result)
            evidence.write_bytes(original)
            (journal.root / cv.prerequisite_copy(witness)).unlink()
            with self.assertRaises(FileNotFoundError):
                cv.check_journal(journal.root, result)

    def test_native_sqlite_handles_request_data_read_and_deny_delete_while_both_are_held(self):
        with tempfile.TemporaryDirectory() as temporary:
            store = Path(temporary).resolve()
            opened = {}
            for leaf in cv.NATIVE_DATABASES:
                with sqlite3.connect(store / leaf) as db:
                    db.execute("CREATE TABLE fixture (value INTEGER)")
                db.close()

            @contextmanager
            def open_handle(path, access, sharing, directory=False):
                opened[path] = (access, sharing, directory)
                try:
                    if directory:
                        yield None
                    else:
                        with path.open("rb") as file:
                            yield file
                finally:
                    del opened[path]

            with (patch.object(cv, "win_path_handle", open_handle),
                  patch.object(cv, "win_file_identity", cv.file_identity), cv.native_store_handles(store) as identities):
                self.assertEqual(identities, {leaf: item["identity"] for leaf, item in cv.native_databases(store).items()})
                for leaf in cv.NATIVE_DATABASES:
                    self.assertEqual(opened[store / leaf], (0x80000000, 3, False))
                    with sqlite3.connect((store / leaf).as_uri() + "?mode=ro", uri=True) as db:
                        self.assertEqual(db.execute("SELECT COUNT(*) FROM fixture").fetchone(), (0,))
                    db.close()
                self.assertTrue(all(opened[path] == (1, 3, True) for path in (store, *store.parents[:-1])))
            self.assertFalse(opened)

    def test_same_role_prerequisite_subjects_each_require_both_evidence_copies(self):
        with tempfile.TemporaryDirectory() as root:
            root = Path(root).resolve()
            journal = cv.Journal(root / "observed", {})
            copies = {}
            for purpose in ("specification", "substitution"):
                external = root / f"{purpose}.json"
                cv.write_new(external, purpose.encode())
                subject = cv.sha(purpose.encode())
                value = {"role": "independent-qa", "subject": subject, "outcome": "met",
                         "witness": "synthetic restricted witness", "checks": {}, "findings": [],
                         "at": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
                         "evidenceSha256": cv.sha(external.read_bytes())}
                witness = cv.prerequisite_review(journal, value, value["role"], subject, str(external))
                copies[purpose] = (external, journal.root / cv.prerequisite_copy(witness))
            result = journal.finish("reference-captured", "independent_review_pending")
            self.assertEqual(len(cv.event_facts(cv.check_journal(journal.root, result),
                                                "prerequisite-evidence-retained")), 2)
            self.assertNotEqual(copies["specification"][1], copies["substitution"][1])
            for purpose, pair in copies.items():
                for path in pair:
                    other = "substitution" if purpose == "specification" else "specification"
                    with self.subTest(purpose=purpose, leaf=path.name):
                        with replaced_file(path, None), self.assertRaises(FileNotFoundError):
                            cv.check_journal(journal.root, result)
                        with replaced_file(path, copies[other][0].read_bytes()), self.assertRaises(cv.Hold):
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

        def image(path, versions=None):
            path.parent.mkdir(parents=True, exist_ok=True)
            cv.write_new(path, b"synthetic executable " + path.name.encode())
            return cv.snapshot(path, 65536).facts | {"path": str(path), "machine": "ARM64", "versions": versions}

        revision, tree = "1" * 40, "2" * 40
        cls.fixture_pin = image(cls.root / "synthetic-fixture.exe")
        cls.launcher = image(cls.root / "Kareero.exe", [[1, 2, 3, 0]] * 2)
        cls.payload = image(cls.root / "releases" / revision / "kareero.exe", [[1, 2, 3, 0]] * 2)
        cls.python = image(cls.root / "python.exe")
        cls.module = image(cls.root / cv.PDFIUM_MEMBER)
        cls.wheel_path = cls.root / "synthetic-arm64.whl"
        with zipfile.ZipFile(cls.wheel_path, "w") as archive:
            archive.write(cls.module["path"], cv.PDFIUM_MEMBER)
        cls.wheel = cv.snapshot(cls.wheel_path, 65536)
        cls.enterClassContext(patch.object(cv, "PDFIUM_WHEEL", cls.wheel.public["sha256"]))
        cls.package_pin, cls.manifest_pin = (image(cls.root / label) for label in ("package.zip", "release.json"))
        cls.candidate = {"specification": cv.SPECIFICATION, "revision": revision, "tree": tree,
                         "package": cv.file_bytes(cls.package_pin), "manifest": cv.file_bytes(cls.manifest_pin),
                         "productVersion": "1.2.3",
                         "fixture": {"source": revision, "tree": tree, "executable": cv.file_bytes(cls.fixture_pin)},
                         "image": {"label": "windows-11-arm", "version": "1.0", "build": 26100, "ubr": 1},
                         "architecture": "ARM64",
                         "desktop": {"launcher": cv.public_binary(cls.launcher) | {"packageVersion": "1.2.3"},
                                     "payload": cv.public_binary(cls.payload) | {"packageVersion": "1.2.3"},
                                     "nativeSameUserSession": True, "nonElevatedMedium": True, "visibleOwnedWindow": True}}
        cls.input = cls.root / "input.json"
        cv.save_json(cls.input, cls.candidate)
        cls.enterClassContext(patch.object(cv, "WRITER_MSI", cv.snapshot(cls.input, 65536).public["sha256"]))
        cls.font_paths = {}
        for role, advance in (("regular", 500), ("bold", 600)):
            path = cls.root / f"{role}.ttf"
            cv.write_new(path, small_truetype([(advance, 60), (advance + 1, 70), (advance + 2, 80), (800, 70)]))
            cls.font_paths[role] = path
        cls.writer_path = cls.root / "soffice.com"
        cv.write_new(cls.writer_path, b"synthetic Writer executable")
        cls.writer_pin = cv.snapshot(cls.writer_path, 65536).facts | {
            "path": str(cls.writer_path), "machine": "ARM64", "versions": [[26, 8, 3, 0]] * 2}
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
    def synthetic_live_phase(cls, phase, label, cases, session, observe_fonts=None, effective=None,
                             substitute=False, render_override=None, verify_decoder=None):
        windows = SimpleNamespace(session_identity=lambda _: session,
                                  conversion_session=lambda identity: cv.SessionConversion(cls.session_state, identity),
                                  no_existing_writer=lambda: None,
                                  ordinary=lambda row, seat: cv.require(cv.ordinary_process(row, seat),
                                                                        "control_user_changed"))
        font_page, _, pins = EffectiveFontTests().font_runs()

        class Decoder(Poppler):
            validate = cv.ClassicPdf

            def pages(self, data):
                for number, page in enumerate(super().pages(data), 1):
                    fonts = font_page.fonts if number == 1 else font_page.fonts[1:]
                    yield cv.Page(page.geometry, page.text, page.rgb, fonts)

        decoder = Decoder()
        token = session | {"integrity": 8192, "elevated": False, "activeAdmin": False}
        driver = token | {"pid": 20, "parent": 19, "started": cv.FILETIME_EPOCH + 100,
                          "image": cls.python["path"]}
        desktop = token | {"pid": 30, "parent": 29, "started": cv.FILETIME_EPOCH + 200,
                           "image": cls.payload["path"]}
        decoder_identity = {"process": driver, "python": cls.python, "module": cls.module, "moduleAddress": 4096}
        decoder_config = {"python": cv.public_binary(cls.python), "version": "3.11.0", "wrapper": cv.DECODER_VERSION,
                          "wheel": cls.wheel.public, "wheelMember": cv.PDFIUM_MEMBER, "dll": cv.public_binary(cls.module),
                          "pdfiumBuild": "1.2.3.4"}

        def measure_fonts():
            faces, files, catalog = [], [], []
            for role, path in cls.font_paths.items():
                opened = cv.snapshot(path, 65536)
                (face,) = cv.sfnt_faces(opened.data)
                unit, outlines = face.signatures()
                public = opened.public | pins[role] | {
                    "family": "Synthetic Serif" if substitute else "Times New Roman",
                    "style": role.capitalize(), "version": "Synthetic 1"}
                faces.append({"public": public, "identity": opened.facts["identity"], "enabled": True,
                              "unit": unit, "outlines": outlines})
                files.append({"path": str(path), **opened.facts})
                catalog.append([str(path), 0, opened.public["sha256"]])
            return faces, {"registered": [], "files": files, "enabled": catalog}

        def render(path, profile, out, deadline):
            start = start_of_pretended_conversion(out.parent)
            launch_order = time.monotonic_ns()
            cv.write_new(out / cv.PDF_NAME, cls.pdfs[cv.sha(path.read_bytes())])
            exited = time.time_ns()
            exit_order = time.monotonic_ns()
            process = {**session, "pid": 21, "parent": 20, "started": cv.FILETIME_EPOCH + start // 100,
                       "image": str(cls.writer_path), "integrity": 8192, "elevated": False, "activeAdmin": False,
                       "binary": cls.writer_pin}
            return {"launched": True, "timeout": False, "cleanup": True, "terminatedOwnedTree": False,
                    "exit": 0, "treeExitCodes": [0], "deadlineSeconds": deadline, "issue": None,
                    "launchNs": start, "exitNs": exited, "cleanupObservedNs": time.time_ns(),
                    "observedNs": time.time_ns(), "processes": [process], "termination": None,
                    "rootPid": 21, "controllerPid": 20, "processExitNs": {21: exited}, "processExitCodes": {21: 0},
                    "invocation": cv.windows_invocation(cv.writer_arguments(cls.writer_path, path, profile, out),
                                                        profile.parent), "launchMonotonicNs": launch_order,
                    "zeroActiveMonotonicNs": exit_order, "cleanupObservedMonotonicNs": time.monotonic_ns(),
                    "observedMonotonicNs": time.monotonic_ns(),
                    "finalAccounting": {"active": 0, "total": 1}}

        def run_fault(arguments, cwd, deadline, observe, is_writer):
            assert not is_writer and arguments[0] == cls.python["path"]
            case = "conversion-failed" if arguments[-1] == "raise SystemExit(19)" else "conversion-timeout"
            result = portable_fault(case, .25, cwd)
            pid, launched, exited = (result[field] for field in ("rootPid", "launchNs", "exitNs"))
            process = token | {"pid": pid, "parent": driver["pid"], "started": cv.FILETIME_EPOCH + launched // 100,
                               "image": cls.python["path"]}
            with patch.object(cv, "binary", return_value=cls.python):
                process = observe(process)
            # The disposable child exercises the exit or timeout. Model the longer Windows cutoff and job exit code.
            exit_code = result["exit"]
            termination = result["termination"]
            if termination:
                exit_code = 124
                delta = round((deadline - result["deadlineSeconds"]) * 10**9)
                for field in ("exitNs", "cleanupObservedNs", "observedNs",
                              "cleanupObservedMonotonicNs", "observedMonotonicNs"):
                    result[field] += delta
                for field in ("liveObservedMonotonicNs", "requestedMonotonicNs", "returnedMonotonicNs",
                              "acceptedMonotonicNs", "liveObservedNs", "requestedNs", "returnedNs", "acceptedNs"):
                    termination[field] += delta
                proof = result["deadlineProof"] | {"terminationCode": exit_code}
                result["deadlineProof"] = proof
                termination.update(proof)
                exited = result["exitNs"]
            return result | {"deadlineSeconds": deadline, "invocation": cv.windows_invocation(arguments, cwd),
                             "termination": termination, "processes": [process],
                             "controllerPid": driver["pid"], "treeExitCodes": [exit_code], "exit": exit_code,
                             "processExitCodes": {pid: exit_code}, "processExitNs": {pid: exited}}

        windows.run_job = run_fault

        def run_fixture(_store, test, log, **settings):
            cv.write_new(log, b"synthetic native fixture double\n")
            saved = settings["KAREERO_RETAINED_CV_SAVE_WITNESS"]
            goal = settings["KAREERO_MATERIALS_PREP_GOAL"]
            if test == cv.WRITER_TEST:
                store_root = settings["KAREERO_MATERIALS_PREP_ROOT"]
                rows = [{"specimen": name, "goal": goal, "fileVersionId": str(uuid.uuid4()),
                         "operation": {"operationId": str(uuid.uuid4()), "reviewDigest": cv.key(name)},
                         "filename": cv.FILENAME, "format": "docx", "byteCount": len(doc),
                         "sha256": cv.sha(doc), "paragraphs": EXPECTATIONS[name]["ledger"]}
                        for name, doc in cls.docs.items()]
                for leaf, values in ((cv.NATIVE_DATABASES[0], [(row["specimen"], cv.json_bytes(row)) for row in rows]),
                                     (cv.NATIVE_DATABASES[1], list(cls.docs.items()))):
                    with sqlite3.connect(store_root / leaf) as db:
                        db.execute("CREATE TABLE fixture (specimen TEXT PRIMARY KEY, content BLOB)")
                        db.executemany("INSERT INTO fixture VALUES (?, ?)", values)
                    db.close()
                cv.save_json(saved, rows)
            else:
                name = settings["KAREERO_RETAINED_CV_READ_SPECIMEN"]
                store_root = settings["KAREERO_RETAINED_CV_READ_ROOT"]
                data = []
                for leaf in cv.NATIVE_DATABASES:
                    with sqlite3.connect((store_root / leaf).as_uri() + "?mode=ro", uri=True) as db:
                        data.append(db.execute("SELECT content FROM fixture WHERE specimen = ?", (name,)).fetchone()[0])
                    db.close()
                out = settings["KAREERO_RETAINED_CV_READ_OUTPUT"]
                cv.write_new(out / "cold-read.json", data[0])
                cv.write_new(out / cv.FILENAME, data[1])

        def approval(journal, subject, role, purpose):
            stamp = time.time_ns()
            submitted = cls.review_inputs(label + "-" + purpose, subject, {role: ()}, stamp)
            return cv.prerequisite_review(journal, submitted["decisions"][role], role, subject,
                                          submitted["decisionEvidence"][role])

        def candidate(_record, _executable, _windows, journal):
            specification = approval(journal, cv.SPECIFICATION, "independent-qa", "specification")
            facts = {field: cls.candidate[field] for field in cv.APPROVAL_FIELDS}
            subject = cv.key(facts)
            approvals = [approval(journal, subject, role, role) for role in cv.APPROVAL_ROLES]
            image = cls.candidate["image"]
            runner = approval(journal, cv.runner_review_subject(subject, image, driver), "runner-observer", "runner")
            journal.complete("candidate", facts | {"specApproval": specification, "decisions": approvals,
                                                    "runnerWitness": runner, "image": image, "architecture": "ARM64"},
                             {"driver": driver, "fixture": cls.fixture_pin, "implementationAuthor": "synthetic author",
                              "package": cls.package_pin, "manifest": cls.manifest_pin,
                              "installedPins": {"launcher": cv.file_bytes(cls.launcher), "payload": cv.file_bytes(cls.payload)}})
            launch = approval(journal, cv.desktop_review_subject(subject, desktop, cls.launcher, cls.payload, driver),
                              "desktop-observer", "desktop")
            journal.complete("desktop", cls.candidate["desktop"] | {"normalLaunchWitness": launch},
                             {"process": desktop, "launcher": cls.launcher, "payload": cls.payload})
            return cls.candidate, session, ["synthetic author", *(f"synthetic restricted {role} witness"
                                                               for role in cv.APPROVAL_ROLES)]

        tools_class = cv.Tools

        def toolchain(_record, _candidate, _seat, _windows, journal):
            tools = tools_class.__new__(tools_class)
            tools.observe_fonts = measure_fonts
            tools.load_decoder = lambda _: (decoder, decoder_config, decoder_identity | {
                "wheel": cls.wheel.facts | {"path": str(cls.wheel_path)}, "wheelMember": cv.file_bytes(cls.module)})
            faces, _ = measure_fonts()
            enabled = {role: face["public"] for role, face in zip(pins, faces, strict=True)}
            msi = cv.snapshot(cls.input, 65536).public
            writer = {"soffice.com": cv.public_binary(cls.writer_pin)}
            preparation_subject = cv.key({"msi": msi, "images": writer})
            prepared = cls.review_inputs(label + "-writer", preparation_subject, {"writer-preparer": ()}, time.time_ns())
            record = {"soffice": str(cls.writer_path), "msi": str(cls.input), "renderers": [],
                      "fontRoles": pins, "preparation": prepared["decisions"]["writer-preparer"],
                      "decisionEvidence": {"preparation": prepared["decisionEvidence"]["writer-preparer"]}}
            if substitute:
                subject = cv.key({"candidate": cv.key(cls.candidate), "enabledFonts": enabled,
                                  "fontConfiguration": "substitution"})
                approved = cls.review_inputs(label + "-substitute", subject, {"independent-qa": ()}, time.time_ns())
                record["substitution"] = approved["decisions"]["independent-qa"]
                record["decisionEvidence"]["substitution"] = approved["decisionEvidence"]["independent-qa"]
            with patch.object(cv, "WRITER_MSI", msi["sha256"]), patch.object(cv, "binary", return_value=cls.writer_pin):
                tools.__init__(record, cls.candidate, session, windows, journal)
            tools.verify_decoder = lambda: verify_decoder(decoder_identity) if verify_decoder else decoder_identity
            tools.render = (lambda *args: render_override(render, *args)) if render_override else render
            if observe_fonts:
                tools.observe_fonts = lambda: observe_fonts(measure_fonts)
            if effective:
                tools.effective = effective
            return tools

        with (patch.object(cv, "Windows", return_value=windows),
              patch.object(cv, "observe_candidate", side_effect=candidate),
              patch.object(cv, "verify_checkout"),
              patch.object(cv, "Tools", side_effect=toolchain),
              patch.object(cv.NativeStore, "run_fixture", run_fixture),
              patch.object(cv, "writer_input_guard", portable_guard)):
            return cls.phase(phase, label, cases)

    def test_reference_proposal_binds_every_complete_page_before_any_review(self):
        result = cv.read_json(self.proposal / "result.json")
        self.assertEqual(result["outcome"], "reference-proposed")
        self.assertEqual([len(result["references"][name]["pages"]) for name in cv.SPECIMENS], [1, 2, 1])
        self.assertEqual(result["references"]["flowing"]["expected"], EXPECTATIONS["flowing"])
        self.assertNotIn("decisions", result)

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
        source, _, reopened, coverage = cv.reopen_scored_subject(result_root, result, EXPECTATIONS)
        self.assertEqual((source, set(reopened), coverage), (self.score, set(result["attempts"]), list(cv.STAGES[:-1])))
        self.assertNotIn(str(self.root), json.dumps(result))
        self.assertNotIn(self.session["sid"], json.dumps(result))
        score = cv.read_json(self.score / "result.json")
        for case in cv.PAGE_CONTROLS | cv.STAGE_CONTROLS:
            control, _ = cv.read_attempt(self.score, score["attempts"][case])
            self.assertTrue(control["controlDetected"])
            self.assertIn(control["inspection"], ("failed", "withheld"))
        self.assertEqual(score["reviewerExclusionsSha256"],
                         cv.sha((self.score / "restricted" / "reviewer-exclusions.json").read_bytes()))

    def test_approved_substitute_qualifies_without_closing_times_new_roman(self):
        capture, status, result = self.synthetic_live_phase("reference", "substitute-capture", {}, self.session,
                                                          substitute=True)
        self.assertEqual((status, result["outcome"]), (0, "reference-captured"))
        prereqs = [event for event in cv.check_journal(capture, result)
                   if event["event"] == "prerequisite-evidence-retained" and event["facts"]["role"] == "independent-qa"]
        self.assertEqual(len(prereqs), 2)
        self.assertEqual(prereqs[0]["restricted"]["subject"], cv.SPECIFICATION)
        self.assertNotEqual(prereqs[0]["restricted"]["subject"], prereqs[1]["restricted"]["subject"])
        self.assertEqual(len({event["restricted"]["artifact"]["path"] for event in prereqs}), 2)
        proposal = self.expect_phase("propose", "substitute-proposal", self.proposal_input(capture),
                                     "reference-proposed")
        proposed = cv.read_json(proposal / "result.json")
        freeze = self.expect_phase("freeze", "substitute-freeze",
                                   {"proposal": str(proposal), "proposalSha256": self.digest(proposal),
                                    "referenceRun": str(capture)} | self.review_inputs(
                                       "substitute-reference-review", self.digest(proposal), cv.REFERENCE_CHECKS,
                                       proposed["createdAtNs"]), "reference-frozen")
        scored, status, report = self.synthetic_live_phase("score", "substitute-score",
                                                           {"referenceRun": str(capture), "frozen": str(freeze),
                                                            "frozenSha256": self.digest(freeze)}, self.session,
                                                           substitute=True)
        self.assertEqual((status, report["outcome"], report["timesNewRoman"]), (0, "review-ready", "open"))
        final_root, status, final = self.phase("review", "substitute-final",
                                      {"scoredRun": str(scored), "scoredRunSha256": self.digest(scored)} |
                                      self.review_inputs("substitute-candidate-review", self.digest(scored),
                                                         report["reviewChecks"], report["createdAtNs"]))
        self.assertEqual((status, final["outcome"], final["scope"], final["timesNewRoman"]),
                         (0, "qualified", "substitution", "open"))
        cv.reopen_scored_subject(final_root, final, EXPECTATIONS)
        with self.assertRaises(cv.Hold):
            cv.reopen_scored_subject(final_root, final | {"timesNewRoman": "qualified"}, EXPECTATIONS)

    def proposal_input(self, capture):
        return {"referenceRun": str(capture), "referenceRunSha256": self.digest(capture),
                "regions": {name: {str(page): row for page, row in regions(name).items()} for name in cv.SPECIMENS}}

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
        followups = {
            "file": {"files": [{"sha256": "2" * 64}]},
            "registration": {"registered": ["changed synthetic registration"]},
        }
        for cause, changed in followups.items():
            with self.subTest(cause=cause):
                def drift(measure, change):
                    inventory, raw = measure()
                    return inventory, raw | change

                observations = iter([{}, changed, {}, {}, {}, {}])
                observe = lambda measure: drift(measure, next(observations))
                root, status, result = self.synthetic_live_phase("reference", "font-drift-" + cause, {}, self.session,
                                                                observe_fonts=observe)
                short, events = cv.read_attempt(root, result["attempts"]["short"])
                self.assertEqual((status, result["outcome"], short["reason"]),
                                 (2, "incomplete", "font_inventory_changed_during_conversion"))
                self.assertEqual(short["lastCompletedStage"], "fresh_pdf")
                self.assertNotIn("configuration", short)
                self.assertEqual(cv.event_facts(events, "font-runs-measured"), [])

    def test_identical_selected_font_replacement_between_capture_and_score_is_refused(self):
        font = self.font_paths["regular"]
        before = cv.snapshot(font, 65536)
        with replaced_file(font, before.data):
            after = cv.snapshot(font, 65536)
            self.assertEqual(before.public, after.public)
            self.assertNotEqual(before.facts["identity"], after.facts["identity"])
            _, status, result = self.synthetic_live_phase("score", "replaced-font", self.score_inputs, self.session)
        self.assertEqual((status, result["outcome"], result["reason"]),
                         (2, "incomplete", "frozen_tool_configuration_changed"))
        self.assertEqual(result["attempts"], {})
        self.assertNotIn(str(font), json.dumps(result))

    def test_identical_selected_font_replacement_before_repeat_cannot_reuse_preflight(self):
        font = self.font_paths["regular"]
        data = font.read_bytes()
        calls = 0
        swap = None

        def observe(measure):
            nonlocal calls, swap
            calls += 1
            if calls == 9:  # After both replacement renders and before retrying the original short CV.
                swap = replaced_file(font, data)
                swap.__enter__()
            return measure()

        try:
            root, status, result = self.synthetic_live_phase("score", "repeat-replaced-font", self.score_inputs,
                                                            self.session, observe_fonts=observe)
        finally:
            if swap:
                swap.__exit__(None, None, None)
        self.assertEqual((status, result["outcome"]), (2, "incomplete"))
        first, _ = cv.read_attempt(root, result["attempts"]["short-1"])
        repeat, _ = cv.read_attempt(root, result["attempts"]["short-2"])
        self.assertEqual(first["outcome"], "automated-checks-met")
        self.assertEqual(repeat["reason"], "attempt_font_files_changed")
        self.assertNotIn("short", result["repeats"])

    def test_operator_stop_with_clean_exit_and_changed_source_never_starts_another_case(self):
        def interrupt_after_exit(render, path, profile, output, deadline):
            observed = render(path, profile, output, deadline)
            (profile.parent / "before" / cv.FILENAME).write_bytes(b"synthetic source integrity failure")
            return observed | {"issue": cv.Hold("conversion_interrupted"), "interrupted": True}

        root, status, result = self.synthetic_live_phase("reference", "stop-with-changed-source", {}, self.session,
                                                        render_override=interrupt_after_exit)
        self.assertEqual((status, result["outcome"]), (2, "failed"))
        self.assertEqual(list(result["attempts"]), ["short"])
        self.assertEqual(result["withheldAttempts"], ["flowing", "replacement"])
        self.assertFalse((root / "flowing").exists())
        self.assertFalse((root / "replacement").exists())
        stopped = cv.read_json(root / "short" / "result.json")
        self.assertTrue(stopped["operatorStopped"])
        self.assertFalse(stopped["sessionBlocked"])
        observations = [cv.read_json(root / "short" / entry["path"]) for entry in stopped["journal"]]
        self.assertEqual(cv.event_facts(observations, "operator-stop-observed"), [{"stage": "conversion"}])
        self.assertEqual(cv.event_facts(observations, "source-recheck-failed"),
                         [{"outcome": "failed", "reason": "source_changed_after_attempt"}])
        (conversion,) = cv.event_facts(observations, "conversion-observed")
        self.assertTrue(conversion["cleanup"])
        self.assertEqual(conversion["exit"], 0)
        cv.SessionConversion(self.session_state, self.session).require_released()

    def test_marker_removal_failure_retains_proved_interruption_and_blocks_later_attempts(self):
        unlink = Path.unlink
        for disposition in ("no-launch", "clean-exit"):
            for removal_fails in (False, True):
                with self.subTest(disposition=disposition, removal_fails=removal_fails):
                    session = self.session | {"logon": [8 if disposition == "no-launch" else 9, int(removal_fails)]}
                    marker = cv.SessionConversion(self.session_state, session).marker

                    def remove(path, *args, **kwargs):
                        if path == marker and removal_fails:
                            raise PermissionError("synthetic marker removal failure")
                        return unlink(path, *args, **kwargs)

                    def interrupt(render, path, profile, output, deadline):
                        if disposition == "no-launch":
                            raise cv.NoConversionLaunch("conversion_interrupted", reader_not_acquired=True)
                        observed = render(path, profile, output, deadline)
                        if removal_fails:
                            (profile.parent / "before" / cv.FILENAME).write_bytes(b"synthetic source integrity failure")
                        return observed | {"issue": cv.Hold("conversion_interrupted"), "interrupted": True}

                    label = f"stop-{disposition}-marker-{removal_fails}"
                    with patch.object(Path, "unlink", remove):
                        root, status, result = self.synthetic_live_phase(
                            "reference", label, {}, session, render_override=interrupt)
                    integrity_failure = disposition == "clean-exit" and removal_fails
                    self.assertEqual((status, result["outcome"]), (2, "failed" if integrity_failure else "incomplete"))
                    self.assertEqual(list(result["attempts"]), ["short"])
                    self.assertEqual(result["withheldAttempts"], ["flowing", "replacement"])
                    stopped = cv.read_json(root / result["attempts"]["short"]["path"])
                    events = [cv.read_json(root / "short" / entry["path"]) for entry in stopped["journal"]]
                    self.assertEqual((stopped["operatorStopped"], stopped["sessionBlocked"]), (True, removal_fails))
                    self.assertEqual(stopped["reason"], "source_changed_after_attempt" if integrity_failure
                                     else "conversion_interrupted")
                    self.assertEqual(cv.event_facts(events, "operator-stop-observed"), [{"stage": "conversion"}])
                    self.assertEqual(cv.event_facts(events, "conversion-session-release-failed"),
                                     [{"reason": "session_marker_removal_failed"}] if removal_fails else [])
                    if disposition == "no-launch":
                        self.assertEqual(cv.event_facts(events, "conversion-not-launched"),
                                         [{"reason": "conversion_interrupted", "processCreationReached": False,
                                           "readerCleanup": "not-acquired"}])
                    else:
                        (observed,) = cv.event_facts(events, "conversion-observed")
                        self.assertEqual((observed["cleanup"], observed["exit"], observed["treeExitCodes"]), (True, 0, [0]))
                    self.assertEqual(marker.exists(), removal_fails)
                    if removal_fails:
                        session_guard = cv.SessionConversion(self.session_state, session)
                        with self.assertRaisesRegex(cv.Hold, "^conversion_session_cleanup_unconfirmed$"):
                            session_guard.claim()

    def test_live_capture_and_score_reject_a_later_in_place_pdf_write(self):
        snapshot = cv.snapshot
        creations = {}

        def late_write(render, path, profile, output, deadline):
            observed = render(path, profile, output, deadline)
            pdf = output / cv.PDF_NAME
            first = snapshot(pdf, cv.MAX_PDF)
            with pdf.open("ab") as file:
                file.write(b"\n")
            measured_write = observed["exitNs"] + 25_000_000
            os.utime(pdf, ns=(measured_write, measured_write))
            self.assertEqual(snapshot(pdf, cv.MAX_PDF).facts["identity"], first.facts["identity"])
            creations[pdf] = first.facts["createdNs"]
            return observed | {"observedNs": measured_write + 100}

        def stable_creation(path, *args, **kwargs):
            observed = snapshot(path, *args, **kwargs)
            if path in creations:
                observed.facts["createdNs"] = creations[path]
            return observed

        for phase, cases, first_case in (("reference", {}, "short"), ("score", self.score_inputs, "short-1")):
            with self.subTest(phase=phase), patch.object(cv, "snapshot", stable_creation):
                root, status, result = self.synthetic_live_phase(
                    phase, f"{phase}-late-writer-output", cases, self.session, render_override=late_write)
                self.assertEqual((status, result["outcome"]), (2, "failed"))
                attempt, events = cv.read_attempt(root, result["attempts"][first_case])
                self.assertEqual(attempt["reason"], "pdf_write_outside_owned_conversion")
                self.assertEqual(attempt["lastCompletedStage"], "conversion")
                self.assertNotIn("pdf", attempt)
                proof = cv.single_observation(events, "pdf-freshness-rejected", restricted=True)["restricted"]
                conversion = cv.single_observation(events, "conversion-observed", restricted=True)["restricted"]
                self.assertLessEqual(proof["createdNs"], conversion["exitNs"])
                self.assertEqual(proof["modifiedNs"], conversion["exitNs"] + 25_000_000)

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

    @contextmanager
    def editable_evidence_at_recorded_path(self, root, label):
        altered = self.root / (label + "-altered-evidence")
        original = self.root / (label + "-original-evidence")
        shutil.copytree(root, altered, copy_function=self.copy_attempt_evidence)
        root.rename(original)
        try:
            altered.rename(root)
            try:
                yield
            finally:
                root.rename(altered)
        finally:
            original.rename(root)

    def altered_score(self, label, mutate):
        with self.editable_evidence_at_recorded_path(self.score, label):
            manifest = self.score / "result.json"
            scored = cv.read_json(manifest)
            mutate(self.score, scored)
            manifest.write_bytes(cv.json_bytes(scored))
            return self.review_score(label, self.score)

    def review_score(self, label, root):
        manifest = root / "result.json"
        scored = cv.read_json(manifest)
        digest = self.digest(root)
        cases = {"scoredRun": str(root), "scoredRunSha256": digest} | self.review_inputs(
            label, digest, scored["reviewChecks"], scored["createdAtNs"])
        return self.phase("review", label, cases)

    @staticmethod
    def copy_attempt_evidence(source, destination):
        source = Path(source)
        if source.name in (cv.PDF_NAME, cv.FILENAME, "inspection.pdf"):
            return os.link(source, destination)
        return shutil.copy2(source, destination)

    def replace_attempt(self, root, scored, label, mutate):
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

    def remove_observation(self, root, attempt, name):
        matching = [entry for entry in attempt["journal"] if cv.read_json(root / entry["path"])["event"] == name]
        self.assertEqual(len(matching), 1)
        journal = attempt["journal"]
        index = journal.index(matching[0])
        removed = journal.pop(index)
        (root / removed["path"]).unlink()
        if "restrictedSha256" in removed:
            (root / "restricted" / removed["path"]).unlink()
        for offset in range(index, len(journal)):
            entry = journal[offset]
            old = root / entry["path"]
            renamed = root / (f"{offset + 1:03}-" + old.name.split("-", 1)[1])
            old.rename(renamed)
            if "restrictedSha256" in entry:
                (root / "restricted" / old.name).rename(root / "restricted" / renamed.name)
            journal[offset] = entry | {"path": renamed.name}

    def change_observation(self, root, attempt, name, changes, stage=None, restricted=False):
        for index, entry in enumerate(attempt["journal"]):
            event = cv.read_json(root / entry["path"])
            if event["event"] == name and (stage is None or event["facts"]["stage"] == stage):
                if restricted:
                    path = root / "restricted" / Path(entry["path"]).name
                    proof = cv.read_json(path) | changes
                    path.write_bytes(cv.json_bytes(proof))
                    entry["restrictedSha256"] = cv.sha(path.read_bytes())
                else:
                    path = root / entry["path"]
                    event["facts"].update(changes)
                    path.write_bytes(cv.json_bytes(event))
                    attempt["journal"][index] = cv.artifact(root, path) | {
                        field: entry[field] for field in ("restrictedSha256",) if field in entry}
                return
        self.fail(f"missing synthetic observation {name}")

    def recorded_checkpoint(self, root, report, stage):
        return next(entry for entry in report["journal"]
                    if cv.read_json(root / entry["path"])["facts"].get("stage") == stage and
                    entry["path"].endswith("-completed.json"))

    def test_reference_and_final_intake_refuse_altered_writer_invocation_with_valid_pages(self):
        def alter_invocation(root, attempt, field, missing):
            cwd = root / "restricted"
            arguments = cv.writer_arguments(self.writer_path, cwd / "staged" / cv.FILENAME, cwd / "profile",
                                            cwd / "output")
            if field == "cwd":
                invocation = cv.windows_invocation(arguments, cwd)
                if missing:
                    del invocation["cwd"]
                else:
                    invocation["cwd"] = str(cwd.parent)
            else:
                index, wrong = {"input": (7, cwd / "before" / cv.FILENAME),
                                "profile": (1, "-env:UserInstallation=" + (cwd / "staged").as_uri()),
                                "filter": (4, "pdf:draw_pdf_Export"), "output": (6, cwd / "staged")}[field]
                if missing:
                    del arguments[index]
                else:
                    arguments[index] = wrong
                invocation = cv.windows_invocation(arguments, cwd)
            self.change_observation(root, attempt, "conversion-observed", {"invocation": invocation}, restricted=True)

        for field in ("input", "profile", "filter", "output", "cwd"):
            for missing in (True, False):
                change = "missing" if missing else "wrong"
                label = f"writer-{change}-{field}"
                reason = ("writer_invocation_missing" if missing else "writer_working_directory_changed") if (
                    field == "cwd") else "writer_invocation_changed"
                with self.subTest(field=field, change=change):
                    def mutate(root, report, name):
                        self.replace_attempt(root, report, name, lambda path, attempt:
                                             alter_invocation(path, attempt, field, missing))

                    with self.editable_evidence_at_recorded_path(self.capture, label + "-capture"):
                        manifest = self.capture / "result.json"
                        report = cv.read_json(manifest)
                        mutate(self.capture, report, "short")
                        manifest.write_bytes(cv.json_bytes(report))
                        _, status, result = self.phase("propose", label + "-proposal", self.proposal_input(self.capture))
                        self.assertEqual((status, result["reason"]), (2, reason))
                        self.assertNotIn("references", result)
                    _, status, result = self.altered_score(label + "-final", lambda root, report:
                                                           mutate(root, report, "short-1"))
                    self.assertEqual((status, result["reason"]), (2, reason))
                    self.assertNotIn("versions", result)

    def test_moved_writer_evidence_cannot_be_proposed_or_qualify(self):
        moved_capture = self.root / "moved-capture"
        moved_score = self.root / "moved-score"
        shutil.copytree(self.capture, moved_capture, copy_function=self.copy_attempt_evidence)
        shutil.copytree(self.score, moved_score, copy_function=self.copy_attempt_evidence)
        for phase, outcome in (("propose", self.phase("propose", "moved-proposal", self.proposal_input(moved_capture))),
                               ("review", self.review_score("moved-final", moved_score))):
            with self.subTest(phase=phase):
                _, status, result = outcome
                self.assertEqual((status, result["outcome"], result["reason"]),
                                 (2, "failed", "writer_working_directory_changed"))

    def test_final_review_requires_each_negative_controls_restricted_observations(self):
        for control in ("conversion-failed", "conversion-timeout"):
            for missing in ("stale-injected", "conversion-observed"):
                with self.subTest(control=control, missing=missing):
                    def omit(root, attempt):
                        entry = next(entry for entry in attempt["journal"] if entry["path"].endswith(f"-{missing}.json"))
                        del entry["restrictedSha256"]
                        (root / "restricted" / entry["path"]).unlink()

                    _, status, result = self.altered_score(control + "-missing-" + missing, lambda root, report:
                                                           self.replace_attempt(root, report, control, omit))
                    self.assertEqual((status, result["outcome"], result["reason"]),
                                     (2, "incomplete", "conversion_control_evidence_missing"))

    def test_final_review_requires_ready_before_stale_injection_in_each_control(self):
        def reorder(root, attempt):
            journal = attempt["journal"]
            ready = self.recorded_checkpoint(root, attempt, "ready")
            stale = next(entry for entry in journal if entry["path"].endswith("-stale-injected.json"))
            ready_index, stale_index = journal.index(ready), journal.index(stale)

            def renumber(entry, previous_number):
                old = entry["path"]
                leaf = previous_number.split("-", 1)[0] + "-" + old.split("-", 1)[1]
                (root / old).rename(root / leaf)
                (root / "restricted" / old).rename(root / "restricted" / leaf)
                return cv.artifact(root, root / leaf) | {"restrictedSha256": entry["restrictedSha256"]}

            journal[ready_index], journal[stale_index] = renumber(stale, ready["path"]), renumber(ready, stale["path"])
            events = cv.check_journal(root, attempt)
            ready = cv.single_observation(events, "completed", "ready")
            stale = cv.single_observation(events, "stale-injected")
            self.assertLess(events.index(stale), events.index(ready))
            self.assertTrue(stale["facts"]["afterEmptyCheck"])

        for control in ("conversion-failed", "conversion-timeout"):
            with self.subTest(control=control):
                _, status, result = self.altered_score(control + "-stale-before-ready", lambda root, report:
                                                       self.replace_attempt(root, report, control, reorder))
                self.assertEqual((status, result["outcome"], result["reason"]),
                                 (2, "failed", "conversion_control_observation_order_changed"))

    def test_final_review_joins_control_process_exit_and_cleanup_to_the_configured_launch(self):
        def alter(root, attempt, field):
            events = cv.check_journal(root, attempt)
            raw = cv.single_observation(events, "conversion-observed", restricted=True)["restricted"]
            pid = str(raw["rootPid"])
            child, = raw["processes"]
            changes = {
                "parent": {"processes": [child | {"parent": child["parent"] + 1}]},
                "image": {"processes": [child | {"binary": child["binary"] | {"identity": [0, "alternate"]}}]},
                "exit": {"processExitCodes": {pid: 0}},
                "cleanup": {"finalAccounting": {"active": 1, "total": 1}},
                "command": {"invocation": raw["invocation"] | {"commandLine": raw["invocation"]["executable"]}},
                "injection-time": {"launchMonotonicNs": cv.single_observation(events, "stale-injected")[
                    "restricted"]["injectedMonotonicNs"] - 1},
            }
            self.change_observation(root, attempt, "conversion-observed", changes[field], restricted=True)

        for control in ("conversion-failed", "conversion-timeout"):
            for field, reason in (("parent", "process_unproved"), ("image", "process_unproved"),
                                  ("exit", "process_unproved"), ("cleanup", "cleanup_unproved"),
                                  ("command", "invocation_changed"),
                                  ("injection-time", "observation_order_changed")):
                with self.subTest(control=control, changed=field):
                    _, status, result = self.altered_score(control + "-wrong-" + field, lambda root, report:
                                                           self.replace_attempt(root, report, control, lambda path, attempt:
                                                                                alter(path, attempt, field)))
                    self.assertEqual((status, result["outcome"], result["reason"]),
                                     (2, "failed", "conversion_control_" + reason))

    def test_final_review_requires_timeout_termination_at_the_observed_cutoff(self):
        def alter(root, attempt, missing):
            events = cv.check_journal(root, attempt)
            raw = cv.single_observation(events, "conversion-observed", restricted=True)["restricted"]
            termination = None if missing else raw["termination"] | {
                "liveObservedMonotonicNs": raw["launchMonotonicNs"] + cv.DEADLINE * 10**9 - 1}
            self.change_observation(root, attempt, "conversion-observed", {"termination": termination}, restricted=True)

        for missing in (True, False):
            reason = "missing" if missing else "unproved"
            with self.subTest(termination=reason):
                _, status, result = self.altered_score("timeout-termination-" + reason, lambda root, report:
                                                       self.replace_attempt(root, report, "conversion-timeout",
                                                                            lambda path, attempt: alter(path, attempt, missing)))
                self.assertEqual((status, result["reason"]), (2, "conversion_control_termination_" + reason))

    def test_rehashed_fresh_pdf_records_cannot_admit_a_measured_write_after_owned_exit(self):
        def rehash_late_write(root, attempt):
            events = cv.check_journal(root, attempt)
            conversion = cv.single_observation(events, "conversion-observed", restricted=True)["restricted"]
            original = cv.single_observation(events, "pdf-snapshot-opened", restricted=True)["restricted"]["output"]
            path = root / "restricted" / "output" / cv.PDF_NAME
            measured = conversion["exitNs"] + 25_000_000
            path.write_bytes(path.read_bytes())
            os.utime(path, ns=(measured, measured))
            seen = cv.snapshot(path, cv.MAX_PDF).facts
            self.assertEqual(seen["identity"], original["identity"])
            self.assertEqual(cv.file_bytes(seen), cv.file_bytes(original))
            # Keep the original creation observation, as on Windows for an in-place write.
            changes = {"output": original | {"modifiedNs": seen["modifiedNs"]}}
            self.change_observation(root, attempt, "pdf-snapshot-opened", changes, restricted=True)
            self.change_observation(root, attempt, "completed", changes, stage="fresh_pdf", restricted=True)

        capture = self.expect_phase("reference", "capture-rehashed-late-pdf", {}, "reference-captured", live_double=True)
        captured = cv.read_json(capture / "result.json")
        self.replace_attempt(capture, captured, "short", rehash_late_write)
        (capture / "result.json").write_bytes(cv.json_bytes(captured))
        with self.subTest(intake="proposal"):
            _, status, result = self.phase("propose", "proposal-rehashed-late-pdf", self.proposal_input(capture))
            self.assertEqual((status, result["outcome"], result["reason"]),
                             (2, "failed", "pdf_write_outside_owned_conversion"))
        raw_score_pdf = self.score / "short-1" / "restricted" / "output" / cv.PDF_NAME
        times = raw_score_pdf.stat()
        try:
            _, status, result = self.altered_score("final-rehashed-late-pdf", lambda root, score:
                                                   self.replace_attempt(root, score, "short-1", rehash_late_write))
        finally:
            os.utime(raw_score_pdf, ns=(times.st_atime_ns, times.st_mtime_ns))
        self.assertEqual((status, result["outcome"], result["reason"]), (2, "failed", "pdf_write_outside_owned_conversion"))

    def test_clean_writer_requires_restricted_cleanup_and_living_parent(self):
        events = cv.check_journal(self.score, cv.read_json(self.score / "result.json"))
        _, writer, decoder = cv.run_tools_observation(events, self.session)
        _, events = cv.read_attempt(self.score, cv.artifact(self.score, self.score / "short-1" / "result.json"))
        conversion = cv.single_observation(events, "conversion-observed", restricted=True)
        public, raw = conversion["facts"], conversion["restricted"]
        cv.verify_clean_writer(public, raw, writer, decoder, self.session)
        mutations = {f"missing {field}": {key: value for key, value in raw.items() if key != field}
                     for field in ("finalAccounting", "cleanupObservedNs", "termination")}
        mutations.update({
            "active process": raw | {"finalAccounting": {"active": 1, "total": 1}},
            "unmeasured cleanup": raw | {"cleanupObservedNs": None},
            "cleanup before creation": raw | {"cleanupObservedNs": raw["launchNs"] - 1},
            "cleanup after observation": raw | {"cleanupObservedNs": raw["observedNs"] + 1},
            "accepted termination": raw | {"termination": {"terminationAccepted": True}},
        })
        for defect, changed in mutations.items():
            with self.subTest(defect=defect), self.assertRaisesRegex(cv.Hold, "^clean_conversion_exit_unproved$"):
                cv.verify_clean_writer(public, changed, writer, decoder, self.session)
        (parent,) = raw["processes"]
        parent_pid, child_pid = str(parent["pid"]), parent["pid"] + 1
        renderer = self.writer_pin | {"path": str(self.writer_path.with_name("soffice.bin"))}
        child = parent | {"pid": child_pid, "parent": parent["pid"], "image": renderer["path"], "binary": renderer,
                          "started": cv.FILETIME_EPOCH + raw["exitNs"] // 100}
        public = public | {"finalAccounting": {"active": 0, "total": 2}, "treeExitCodes": [0, 0],
                           "processes": [*public["processes"], cv.public_binary(renderer) |
                                         {"nativeSameUserSession": True, "nonElevatedMedium": True}]}
        raw = raw | {"processes": [parent, child], "finalAccounting": public["finalAccounting"],
                     "processExitCodes": {parent_pid: 0, str(child_pid): 0},
                     "processExitNs": {parent_pid: raw["exitNs"], str(child_pid): raw["exitNs"]}}
        writer = writer | {"soffice.bin": renderer}
        cv.verify_clean_writer(public, raw, writer, decoder, self.session)
        exits = raw["processExitNs"] | {parent_pid: (child["started"] - cv.FILETIME_EPOCH) * 100 - 100}
        with self.assertRaisesRegex(cv.Hold, "^clean_writer_process_unproved$"):
            cv.verify_clean_writer(public, raw | {"processExitNs": exits}, writer, decoder, self.session)

    def test_final_intake_refuses_a_late_live_timeout_sample_with_earlier_cleanup(self):
        def late_sample(root, attempt):
            events = cv.check_journal(root, attempt)
            conversion = cv.single_observation(events, "conversion-observed", restricted=True)
            raw, public = conversion["restricted"], conversion["facts"]
            delay = 300
            proof = public["deadlineProof"] | {"secondsAfterCutoff": delay}
            termination = raw["termination"] | proof | {
                "liveObservedMonotonicNs": raw["launchMonotonicNs"] + (cv.DEADLINE + delay) * 10**9}
            self.change_observation(root, attempt, "conversion-observed", {"deadlineProof": proof})
            self.change_observation(root, attempt, "conversion-observed", {"termination": termination}, restricted=True)

        _, status, result = self.altered_score("late-live-timeout", lambda root, score:
                                               self.replace_attempt(root, score, "conversion-timeout", late_sample))
        self.assertEqual((status, result["reason"]), (2, "conversion_control_termination_unproved"))

    def test_prelaunch_refusals_reject_a_contradictory_recorded_launch(self):
        def add_launch(root, attempt):
            witnessed = cv.single_observation(cv.check_journal(self.score / "short-1",
                cv.read_json(self.score / "short-1" / "result.json")), "conversion-observed")
            path = root / f"{len(attempt['journal']) + 1:03}-conversion-observed.json"
            cv.save_json(path, {"event": witnessed["event"], "facts": witnessed["facts"]})
            attempt["journal"].append(cv.artifact(root, path))

        for control in ("writer-unavailable", "output-occupied", "wrong-version"):
            with self.subTest(control=control):
                _, status, result = self.altered_score(f"{control}-with-launch", lambda root, score:
                                                       self.replace_attempt(root, score, control, add_launch))
                self.assertEqual((status, result["reason"]), (2, "scored_stage_control_unproved"))

    def test_occupied_output_reopens_the_guarded_staged_docx(self):
        staged = self.score / "output-occupied" / "restricted" / "staged" / cv.FILENAME
        with replaced_file(staged, staged.read_bytes()):
            _, status, result = self.review_score("occupied-with-replaced-docx", self.score)
        self.assertEqual((status, result["reason"]), (2, "clean_attempt_file_changed"))

    def test_first_pdf_parse_requires_a_current_decoder_observation(self):
        observations = []

        def decoder_check(identity):
            observations.append("verified")
            if len(observations) >= 2:
                raise cv.Hold("loaded_pdfium_dll_changed", "failed")
            return identity

        with patch.object(cv, "ClassicPdf",
                side_effect=AssertionError("parsed before post-Writer decoder verification")) as parse:
            root, status, result = self.synthetic_live_phase(
                "reference", "decoder-changed-before-first-parse", {}, self.session, verify_decoder=decoder_check)
        parse.assert_not_called()
        stopped, events = cv.read_attempt(root, result["attempts"]["short"])
        self.assertEqual((status, stopped["reason"], stopped["stoppedStage"]),
                         (2, "loaded_pdfium_dll_changed", "fresh_pdf"))
        self.assertEqual(len(cv.event_facts(events, "pdf-snapshot-opened")), 1)

    def test_parse_failure_retains_the_exact_current_decoder_and_pdf_observation(self):
        with patch.object(cv, "ClassicPdf", side_effect=cv.Hold("synthetic_pdf_parse_failed", "failed")):
            root, status, report = self.synthetic_live_phase("reference", "first-parse-failure", {}, self.session)
        stopped, events = cv.read_attempt(root, report["attempts"]["short"])
        self.assertEqual((status, stopped["reason"], stopped["stoppedStage"]),
                         (2, "synthetic_pdf_parse_failed", "fresh_pdf"))
        pdf = cv.single_observation(events, "pdf-snapshot-opened")
        observed = next((event for event in events if event["event"] == "pdf-parse-decoder-observed"), None)
        self.assertIsNotNone(observed, "failed parse lost its current decoder observation")
        self.assertEqual(observed["facts"]["pdf"], pdf["facts"])
        self.assertEqual(observed["restricted"]["module"], self.module)

    def test_rehashed_decoder_preflight_must_match_the_actual_session_and_pinned_module(self):
        for change in ("missing", "other-session", "other-module"):
            with self.subTest(change=change):
                def corrupt(root, report):
                    entry = self.recorded_checkpoint(root, report, "tools")
                    path = root / "restricted" / entry["path"]
                    proof = cv.read_json(path)
                    if change == "missing":
                        del proof["decoder"]
                    elif change == "other-session":
                        proof["decoder"]["process"]["session"] += 1
                    else:
                        proof["decoder"]["module"]["sha256"] = cv.sha(b"other synthetic module")
                    path.write_bytes(cv.json_bytes(proof))
                    entry["restrictedSha256"] = cv.sha(path.read_bytes())

                _, status, result = self.altered_score(f"decoder-preflight-{change}", corrupt)
                self.assertEqual((status, result["reason"]), (2, "decoder_observation_missing" if change == "missing"
                                                               else "decoder_preflight_evidence_changed"))

    def test_decoded_page_controls_and_references_require_restricted_decoder_observations(self):
        def without_decoder(root, attempt):
            del self.recorded_checkpoint(root, attempt, "decoded")["restrictedSha256"]

        _, status, result = self.altered_score("clip-missing-decoder", lambda root, score:
                                               self.replace_attempt(root, score, "clip", without_decoder))
        self.assertEqual((status, result["reason"]), (2, "decoder_observation_missing"))
        capture = self.expect_phase("reference", "capture-missing-decoder", {}, "reference-captured", live_double=True)
        proposal = self.expect_phase("propose", "proposal-before-decoder-loss", self.proposal_input(capture),
                                     "reference-proposed")
        captured = cv.read_json(capture / "result.json")
        self.replace_attempt(capture, captured, "short", without_decoder)
        (capture / "result.json").write_bytes(cv.json_bytes(captured))
        _, status, result = self.phase("propose", "proposal-missing-decoder", self.proposal_input(capture))
        self.assertEqual((status, result["reason"]), (2, "decoder_observation_missing"))
        proposed = cv.read_json(proposal / "result.json")
        proposed["references"]["short"]["attemptResult"] = captured["attempts"]["short"]
        (proposal / "result.json").write_bytes(cv.json_bytes(proposed | {"sourceRunSha256": self.digest(capture)}))
        cases = {"referenceRun": str(capture), "proposal": str(proposal), "proposalSha256": self.digest(proposal)}
        submission = self.review_inputs("missing-decoder-review", self.digest(proposal), cv.REFERENCE_CHECKS,
                                        proposed["createdAtNs"])
        _, status, result = self.phase("freeze", "freeze-missing-decoder", cases | submission)
        self.assertEqual((status, result["reason"]), (2, "decoder_observation_missing"))

    def test_valid_prerequisite_proof_for_a_different_subject_cannot_approve_the_score(self):
        for role, stage, field in (("lead-one", "candidate", "decisions"),
                                   ("runner-observer", "candidate", "runnerWitness"),
                                   ("desktop-observer", "desktop", "normalLaunchWitness"),
                                   ("writer-preparer", "tools", "preparationWitness")):
            with self.subTest(role=role):
                def substitute_proof(root, report):
                    current = {name: self.candidate[name] for name in cv.APPROVAL_FIELDS}
                    earlier = current | {"revision": "3" * 40,
                                         "fixture": current["fixture"] | {"source": "3" * 40}}
                    subject = cv.key(earlier) if role == "lead-one" else cv.key({"synthetic": role})
                    proof = self.review_inputs(f"earlier-{role}", subject, {role: ()}, time.time_ns())
                    decision, external = proof["decisions"][role], proof["decisionEvidence"][role]
                    summary = cv.decision(decision, role, subject)
                    copy = root / cv.prerequisite_copy(summary)
                    cv.write_new(copy, Path(external).read_bytes())
                    for index, entry in enumerate(report["journal"]):
                        path = root / entry["path"]
                        event = cv.read_json(path)
                        if event["event"] == "prerequisite-evidence-retained" and event["facts"]["role"] == role:
                            private = root / "restricted" / entry["path"]
                            private.write_bytes(cv.json_bytes({"decision": decision, "subject": subject,
                                                               "original": external, "artifact": cv.artifact(root, copy)}))
                            path.write_bytes(cv.json_bytes({"event": event["event"], "facts": summary}))
                            report["journal"][index] = cv.artifact(root, path) | {"restrictedSha256": cv.sha(private.read_bytes())}
                            break
                    checkpoint = self.recorded_checkpoint(root, report, stage)
                    observed = cv.read_json(root / checkpoint["path"])["facts"]["observation"]
                    observed[field] = [summary, *observed[field][1:]] if field == "decisions" else summary
                    self.change_observation(root, report, "completed", {"observation": observed}, stage=stage)

                _, status, result = self.altered_score(f"wrong-{role}-subject", substitute_proof)
                self.assertEqual((status, result["outcome"], result["reason"]),
                                 (2, "failed", "prerequisite_review_subject_changed"))

    def test_reference_freeze_refuses_missing_owned_process_observation_in_repinned_capture(self):
        capture = self.expect_phase("reference", "capture-missing-process", {}, "reference-captured", live_double=True)
        proposal = self.expect_phase("propose", "proposal-missing-process", self.proposal_input(capture),
                                     "reference-proposed")
        report = cv.read_json(capture / "result.json")
        self.replace_attempt(capture, report, "short", lambda root, attempt:
                             self.remove_observation(root, attempt, "conversion-observed"))
        (capture / "result.json").write_bytes(cv.json_bytes(report))
        short = cv.read_json(capture / report["attempts"]["short"]["path"])
        self.assertIn("conversion", short["completed"])
        self.assertIn("fresh_pdf", short["completed"])
        proposed = cv.read_json(proposal / "result.json")
        proposed["references"]["short"]["attemptResult"] = report["attempts"]["short"]
        (proposal / "result.json").write_bytes(cv.json_bytes(proposed | {"sourceRunSha256": self.digest(capture)}))
        cases = {"referenceRun": str(capture), "proposal": str(proposal), "proposalSha256": self.digest(proposal)}
        submission = self.review_inputs("missing-process-review", self.digest(proposal), cv.REFERENCE_CHECKS,
                                        cv.read_json(proposal / "result.json")["createdAtNs"])
        _, status, result = self.phase("freeze", "freeze-missing-process", cases | submission)
        self.assertEqual((status, result["outcome"], result["reason"]),
                         (2, "incomplete", "clean_attempt_observation_missing"))
        self.assertNotIn("references", result)

    def test_score_and_final_review_reopen_the_fresh_output_in_the_original_capture(self):
        output = self.capture / "short" / "restricted" / "output" / cv.PDF_NAME
        original = output.parent.parent / "held-output.pdf"
        data = output.read_bytes()
        with replaced_file(output, data, original):
            _, status, score = self.synthetic_live_phase("score", "score-replaced-reference-output",
                                                         self.score_inputs, self.session)
            self.assertEqual((status, score["outcome"], score["reason"]),
                             (2, "failed", "clean_attempt_file_changed"))
            self.assertNotIn("attempts", score)
            _, status, final = self.phase("review", "review-replaced-reference-output", self.final_inputs)
            self.assertEqual((status, final["outcome"], final["reason"]),
                             (2, "failed", "clean_attempt_file_changed"))

    def test_final_review_requires_positive_conversion_records_even_with_complete_stage_labels(self):
        def altered_cleanup(root, attempt):
            self.change_observation(root, attempt, "conversion-observed", {"cleanup": False})
            checkpoint = next(entry for entry in attempt["journal"] if entry["path"].endswith("-completed.json")
                              and cv.read_json(root / entry["path"])["facts"]["stage"] == "conversion")
            observation = cv.read_json(root / checkpoint["path"])["facts"]["observation"]
            self.change_observation(root, attempt, "completed", {"observation": observation | {"cleanup": False}},
                                    stage="conversion")

        mutations = (
            ("no-process", lambda root, attempt: self.remove_observation(root, attempt, "conversion-observed"),
             "clean_attempt_observation_missing"),
            ("no-native-reopen", lambda root, attempt: self.remove_observation(root, attempt, "source-reopened-after"),
             "clean_attempt_observation_missing"),
            ("no-pdf-snapshot", lambda root, attempt: self.remove_observation(root, attempt, "pdf-snapshot-opened"),
             "clean_attempt_observation_missing"),
            ("guard-released", lambda root, attempt: self.change_observation(
                root, attempt, "source-rechecked", {"stagedGuardHeld": False}), "clean_guarded_input_changed"),
            ("wrong-exit-time", lambda root, attempt: self.change_observation(
                root, attempt, "conversion-observed", {"exitNs": 1}, restricted=True),
             "clean_conversion_exit_unproved"),
            ("unconfirmed-cleanup", altered_cleanup, "clean_conversion_exit_unproved"),
            ("wrong-fresh-checkpoint", lambda root, attempt: self.change_observation(
                root, attempt, "completed", {"observation": {"bytes": 1, "sha256": "0" * 64}}, stage="fresh_pdf"),
             "clean_fresh_pdf_binding_changed"),
        )
        for label, mutate, reason in mutations:
            with self.subTest(evidence=label):
                _, status, result = self.altered_score(label, lambda root, scored:
                                                       self.replace_attempt(root, scored, "short-1", mutate))
                self.assertEqual((status, result["reason"]), (2, reason))

    def test_final_review_refuses_replaced_fresh_output_with_original_decoded_artifacts(self):
        def change_output(root, _scored):
            output = root / "short-1" / "restricted" / "output" / cv.PDF_NAME
            data = output.read_bytes()
            output.rename(root / "held-output.pdf")
            cv.write_new(output, data)

        _, status, result = self.altered_score("replaced-fresh-output", change_output)
        self.assertEqual((status, result["outcome"], result["reason"]),
                         (2, "failed", "clean_attempt_file_changed"))

    def test_final_review_rejects_repeated_attempts_with_two_empty_page_evidence_sets(self):
        def drop_pages(_root, attempt):
            attempt["pageArtifacts"] = []
            attempt["evaluation"] = {"pages": [], "failures": [], "wholeText": ""}

        def edit(root, scored):
            for case in ("short-1", "short-2"):
                self.replace_attempt(root, scored, case, drop_pages)

        _, status, result = self.altered_score("empty-repeat-pages", edit)
        self.assertEqual((status, result["outcome"], result["reason"]), (2, "incomplete", "scored_attempt_ineligible"))

    def test_final_review_rejects_an_attempt_from_another_run_with_identical_pages(self):
        def change_run(root, attempt):
            attempt["attempt"]["run"] = "different-synthetic-run"
            event = root / attempt["journal"][0]["path"]
            event.write_bytes(cv.json_bytes({"event": "opened", "facts": attempt["attempt"]}))
            attempt["journal"][0] = cv.artifact(root, event)

        _, status, result = self.altered_score("different-attempt-run", lambda root, scored:
                                             self.replace_attempt(root, scored, "short-1", change_run))
        self.assertEqual((status, result["outcome"], result["reason"]), (2, "failed", "scored_attempt_binding_changed"))

    def test_final_review_requires_named_stage_proof_in_the_reopened_attempt(self):
        def remove_refusal(root, attempt):
            self.remove_observation(root, attempt, "occupied-output")

        _, status, result = self.altered_score("missing-stage-proof", lambda root, scored:
                                             self.replace_attempt(root, scored, "output-occupied", remove_refusal))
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
        self.assertIn("referenceInputs", result)

    def test_stopped_reference_reviews_reopen_original_proposal_capture_and_full_pages(self):
        created = cv.read_json(self.proposal / "result.json")["createdAtNs"]
        for verdict in ("failed", "unobserved"):
            with self.subTest(verdict=verdict):
                label = f"stopped-locator-{verdict}"
                submission = self.review_inputs(label, self.digest(self.proposal), cv.REFERENCE_CHECKS, created,
                                                {"independent-qa": verdict})
                root, status, report = self.phase("freeze", label, self.reference_inputs | submission)
                self.assertEqual(status, 2)
                self.assertNotIn(str(self.root), json.dumps(report))
                self.assertNotIn("references", report)
                recorded = cv.read_json(root / "result.json")
                cv.check_journal(root, recorded)
                original, _, proposal, capture, refs = cv.reopen_reference_subject(root, recorded, EXPECTATIONS)
                self.assertEqual(original, self.capture)
                self.assertEqual(proposal, cv.read_json(self.proposal / "result.json"))
                self.assertEqual(capture, cv.read_json(self.capture / "result.json"))
                self.assertEqual([len(refs[name]["pages"]) for name in cv.SPECIMENS], [1, 2, 1])
                self.assertEqual(refs["short"]["pages"][0].pixel_digest, refs["short"]["measurements"][0]["pixelSha256"])
                locator = cv.strict_json(cv.artifact_read(root, report["referenceInputs"]))
                clip_page = proposal["references"]["short"]["pages"][0]
                artifacts = {
                    "locator": (root / report["referenceInputs"]["path"], cv.json_bytes(locator | {"proposal": ""})),
                    "proposal": (Path(locator["proposal"]) / "result.json",
                                 cv.json_bytes(proposal | {"reason": "synthetic unrelated proposal"})),
                    "capture": (Path(locator["referenceRun"]) / "result.json",
                                cv.json_bytes(capture | {"reason": "synthetic unrelated capture"})),
                    "page": (original / clip_page["image"]["path"],
                             cv.artifact_read(original, proposal["references"]["flowing"]["pages"][0]["image"])),
                }
                for kind, (path, substitute) in artifacts.items():
                    with self.subTest(verdict=verdict, artifact=kind):
                        with replaced_file(path, None), self.assertRaises(FileNotFoundError):
                            cv.reopen_reference_subject(root, report, EXPECTATIONS)
                        with replaced_file(path, substitute), self.assertRaises(cv.Hold):
                            cv.reopen_reference_subject(root, report, EXPECTATIONS)
                self.assertEqual(cv.read_json(root / "result.json"), recorded)

    def test_stopped_final_reviews_reopen_all_cases_and_affected_pages_for_either_role(self):
        score = cv.read_json(self.score / "result.json")
        for role in cv.REVIEW_ROLES:
            for verdict in ("failed", "unobserved"):
                with self.subTest(role=role, verdict=verdict):
                    label = f"stopped-final-{role}-{verdict}"
                    submission = self.review_inputs(label, self.digest(self.score), score["reviewChecks"],
                                                    score["createdAtNs"], {role: verdict})
                    root, status, report = self.phase("review", label, self.final_inputs | submission)
                    self.assertEqual((status, report["outcome"]), (2, "failed" if verdict == "failed" else "incomplete"))
                    self.assertEqual(report["reviewDispositions"][role]["outcome"], verdict)
                    self.assertNotIn(str(self.root), json.dumps(report))
                    self.assertNotIn(submission["decisions"][role]["witness"], json.dumps(report))
                    self.assertNotIn(submission["decisions"][role]["findings"][0]["finding"], json.dumps(report))
                    source, reopened, attempts, _ = cv.reopen_scored_subject(root, report, EXPECTATIONS)
                    self.assertEqual((source, reopened), (self.score, score))
                    self.assertEqual(set(attempts), set(score["attempts"]))
                    self.assertTrue(all(attempts[case]["controlDetected"] for case in cv.PAGE_CONTROLS | cv.STAGE_CONTROLS))
                    self.assertEqual((len(attempts["clip"]["pageArtifacts"]), len(attempts["extra"]["pageArtifacts"])), (1, 3))
                    self.assertEqual(attempts["clip"]["attempt"]["cleanParent"], attempts["short-1"]["pdf"])
                    self.assertEqual(cv.read_json(root / "result.json"), report)

    def test_positive_product_design_submission_stays_unconfirmed_until_its_proof_is_retained(self):
        design = "product-design"
        proposal = cv.read_json(self.proposal / "result.json")
        scored = cv.read_json(self.score / "result.json")
        read_evidence = cv.review_evidence
        for phase, base, checks, created, reopen in (
                ("freeze", self.reference_inputs, cv.REFERENCE_CHECKS, proposal["createdAtNs"], cv.reopen_reference_subject),
                ("review", self.final_inputs, scored["reviewChecks"], scored["createdAtNs"], cv.reopen_scored_subject)):
            for issue in ("unavailable", "digest_mismatch", "interrupted"):
                with self.subTest(phase=phase, issue=issue):
                    label = f"{phase}-design-proof-{issue}"
                    subject = base.get("proposalSha256") or base["scoredRunSha256"]
                    submission = self.review_inputs(label, subject, checks, created)
                    proof = submission["decisionEvidence"][design]
                    if issue == "unavailable":
                        Path(proof).unlink()
                    elif issue == "digest_mismatch":
                        Path(proof).write_bytes(b"synthetic changed reviewer proof")

                    def interrupt(path, digest):
                        if issue == "interrupted" and path == proof:
                            raise KeyboardInterrupt
                        return read_evidence(path, digest)

                    with patch.object(cv, "review_evidence", interrupt):
                        root, status, result = self.phase(phase, label, base | submission)
                    self.assertEqual((status, result["outcome"]), (2, "failed" if issue == "digest_mismatch" else "incomplete"))
                    expected = {"submittedOutcome": "met", "outcome": "incomplete", "reason": "review_decision_unconfirmed",
                                "decisionSha256": cv.key(submission["decisions"][design]), "findingCount": 0,
                                "evidence": f"review_evidence_{issue}"}
                    self.assertEqual(result["reviewDispositions"][design], expected)
                    self.assertEqual([row["role"] for row in result["decisions"]], ["independent-qa"])
                    events = cv.check_journal(root, result)
                    self.assertIn({"role": design, **expected}, cv.event_facts(events, "review-decision-observed"))
                    self.assertNotIn(design, result["reviewEvidence"])
                    reopen(root, result, EXPECTATIONS)

    def test_failed_product_design_verdict_survives_interrupted_first_review_proof(self):
        proposal = cv.read_json(self.proposal / "result.json")
        scored = cv.read_json(self.score / "result.json")
        for phase, base, checks, created, reopen in (
                ("freeze", self.reference_inputs, cv.REFERENCE_CHECKS, proposal["createdAtNs"], cv.reopen_reference_subject),
                ("review", self.final_inputs, scored["reviewChecks"], scored["createdAtNs"], cv.reopen_scored_subject)):
            with self.subTest(phase=phase):
                label = f"{phase}-interrupted-before-adverse-design-proof"
                subject = base.get("proposalSha256") or base["scoredRunSha256"]
                submission = self.review_inputs(label, subject, checks, created, {"product-design": "failed"})
                with patch.object(cv, "review_evidence", side_effect=KeyboardInterrupt):
                    root, status, result = self.phase(phase, label, base | submission)
                self.assertEqual((status, result["outcome"], result["priorFailure"]), (2, "failed", "independent_review_failed"))
                self.assertEqual(result["decisions"], [])
                design = result["reviewDispositions"]["product-design"]
                self.assertEqual((design["outcome"], design["submittedOutcome"], design["evidence"]),
                                 ("failed", "failed", "review_evidence_interrupted"))
                self.assertEqual(cv.strict_json(cv.artifact_read(root, result["decisionRecord"])), submission["decisions"])
                reopen(root, result, EXPECTATIONS)

    def test_stopped_review_locators_cannot_be_substituted_by_a_second_valid_subject(self):
        regions_input = self.proposal_input(self.capture)
        regions_input["regions"]["short"]["1"]["title"]["rect"][2] -= 2
        other_proposal = self.expect_phase("propose", "second-layout-proposal", regions_input, "reference-proposed")
        other_proposed = cv.read_json(other_proposal / "result.json")
        other_reference = self.reference_inputs | {"proposal": str(other_proposal), "proposalSha256": self.digest(other_proposal)}
        other_freeze = self.expect_phase("freeze", "second-layout-freeze", other_reference | self.review_inputs(
            "second-layout-freeze", self.digest(other_proposal), cv.REFERENCE_CHECKS, other_proposed["createdAtNs"]),
            "reference-frozen")
        other_score = self.expect_phase("score", "second-layout-score", self.score_inputs | {
            "frozen": str(other_freeze), "frozenSha256": self.digest(other_freeze)}, "review-ready", live_double=True)
        other_scored = cv.read_json(other_score / "result.json")
        original_proposed = cv.read_json(self.proposal / "result.json")
        original_scored = cv.read_json(self.score / "result.json")
        other_final = {"scoredRun": str(other_score), "scoredRunSha256": self.digest(other_score)}
        for phase, original, alternate, submitted, alternate_submitted, checks, locator, reopen in (
                ("freeze", self.reference_inputs, other_reference, original_proposed, other_proposed,
                 cv.REFERENCE_CHECKS, "referenceInputs", cv.reopen_reference_subject),
                ("review", self.final_inputs, other_final, original_scored, other_scored,
                 other_scored["reviewChecks"], "evidenceRoot", cv.reopen_scored_subject)):
            with self.subTest(phase=phase):
                bundles = []
                for edition, base, record in (("original", original, submitted), ("replacement", alternate, alternate_submitted)):
                    label = f"{phase}-{edition}-valid-subject"
                    digest = base.get("proposalSha256") or base["scoredRunSha256"]
                    root, status, report = self.phase(phase, label, base | self.review_inputs(
                        label, digest, checks, record["createdAtNs"], {"independent-qa": "unobserved"}))
                    self.assertEqual(status, 2)
                    reopen(root, report, EXPECTATIONS)
                    bundles.append((root, report))
                (root, original_report), (other_root, replacement_report) = bundles
                self.assertNotEqual(original_report["reviewSubject"], replacement_report["reviewSubject"])
                substituted = replacement_report | {"journal": original_report["journal"]}
                with ExitStack() as edits:
                    references = [replacement_report[field] for field in (locator, "decisionRecord", "decisionSources")]
                    references += list(replacement_report["reviewEvidence"].values())
                    for entry in references:
                        path = root / entry["path"]
                        edits.enter_context(replaced_file(path, cv.artifact_read(other_root, entry)))
                        self.assertEqual(cv.artifact(root, path), entry)
                    with self.assertRaisesRegex(cv.Hold, "^review_subject_journal_binding_changed$"):
                        reopen(root, substituted, EXPECTATIONS)

    def test_scored_subject_event_and_submission_are_unique_and_match_the_stopped_summary(self):
        score = cv.read_json(self.score / "result.json")
        submission = self.review_inputs("unobserved-review-summary", self.digest(self.score), score["reviewChecks"],
                                        score["createdAtNs"], {"independent-qa": "unobserved"})
        root, status, result = self.phase("review", "stopped-review-summary", self.final_inputs | submission)
        self.assertEqual(status, 2)
        opened = next(entry for entry in result["journal"] if entry["path"].endswith("-review-subject-opened.json"))
        with self.assertRaisesRegex(cv.Hold, "^journal_event_order_changed$"):
            cv.reopen_scored_subject(root, result | {"journal": [*result["journal"], opened]}, EXPECTATIONS)
        forged = result["reviewDispositions"] | {"product-design": {"outcome": "met", "reason": "review_decision_bound"}}
        with self.assertRaisesRegex(cv.Hold, "^review_disposition_binding_changed$"):
            cv.reopen_scored_subject(root, result | {"reviewDispositions": forged}, EXPECTATIONS)

    def test_prior_scored_failure_reopens_its_controls_and_keeps_failed_disposition(self):
        def fail_repeat(render, path, profile, output, deadline):
            if profile.parent.parent.name != "short-2":
                return render(path, profile, output, deadline)
            return render(path, profile, output, deadline) | {"issue": cv.Hold("synthetic_conversion_failure", "failed")}

        score, status, scored = self.synthetic_live_phase(
            "score", "prior-measured-score-failure", self.score_inputs, self.session, render_override=fail_repeat)
        self.assertEqual((status, scored["outcome"], scored["failed"]), (2, "failed", ["short-2"]))
        root, status, report = self.phase("review", "stopped-prior-score-failure",
                                          {"scoredRun": str(score), "scoredRunSha256": self.digest(score)})
        self.assertEqual((status, report["outcome"], report["reason"]), (2, "failed", "scored_matrix_failed"))
        source, reopened, attempts, coverage = cv.reopen_scored_subject(root, report, EXPECTATIONS)
        self.assertEqual((source, reopened, coverage), (score, scored, []))
        self.assertEqual(attempts["short-2"]["outcome"], "failed")
        self.assertTrue(attempts["clip"]["controlDetected"])
        self.assertEqual(len(attempts["clip"]["pageArtifacts"]), 1)
        self.assertEqual(cv.read_json(root / "result.json"), report)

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
            _, review_status, final = self.phase("review", "review-changed-store", self.final_inputs)
        finally:
            shutil.rmtree(store)
            original.rename(store)
        self.assertEqual(status, 2)
        self.assertEqual((result["outcome"], result["reason"]), ("failed", "original_native_store_changed"))
        self.assertNotIn("attempts", result)
        self.assertEqual((review_status, final["outcome"], final["reason"]),
                         (2, "failed", "original_native_store_changed"))

    def test_same_directory_identical_database_replacements_are_refused_at_cold_read_boundaries(self):
        native = self.capture / "restricted" / "native"
        store = cv.NativeStore(native, Path(sys.executable), self.candidate["fixture"], EXPECTATIONS)
        store.initialize(initialize_new=False)
        for index, leaf in enumerate(cv.NATIVE_DATABASES):
            db_path = native / "store" / leaf
            data = db_path.read_bytes()
            with self.subTest(database=leaf):
                with (replaced_file(db_path, data), patch.object(store, "run_fixture") as reader,
                      self.assertRaisesRegex(cv.Hold, "^native_backing_files_changed_before_read$")):
                    store.reopen("short", self.root / f"database-{index}-before")
                reader.assert_not_called()

                def read_and_replace(_test, log, **settings):
                    output = settings["KAREERO_RETAINED_CV_READ_OUTPUT"]
                    for db_leaf, name in zip(cv.NATIVE_DATABASES, ("cold-read.json", cv.FILENAME), strict=True):
                        with sqlite3.connect((native / "store" / db_leaf).as_uri() + "?mode=ro", uri=True) as db:
                            content = db.execute("SELECT content FROM fixture WHERE specimen = 'short'").fetchone()[0]
                        db.close()
                        cv.write_new(output / name, content)
                    cv.write_new(log, b"synthetic successful cold read")
                    swap.enter_context(replaced_file(db_path, data))

                with ExitStack() as swap:
                    with (patch.object(store, "run_fixture", side_effect=read_and_replace),
                          self.assertRaisesRegex(cv.Hold, "^native_backing_files_changed_after_read$")):
                        store.reopen("short", self.root / f"database-{index}-after")
                self.assertEqual(db_path.read_bytes(), data)

    def test_score_and_final_review_reject_each_identical_backing_database_replacement(self):
        store = self.capture / "restricted" / "native" / "store"
        original_dir = cv.directory_identity(store)
        for index, leaf in enumerate(cv.NATIVE_DATABASES):
            with self.subTest(database=leaf):
                db_path = store / leaf
                original = cv.snapshot(db_path, 65536)
                with replaced_file(db_path, original.data):
                    self.assertEqual(cv.directory_identity(store), original_dir)
                    self.assertEqual(cv.snapshot(db_path, 65536).public, original.public)
                    _, status, scored = self.synthetic_live_phase("score", f"score-changed-database-{index}",
                                                                 self.score_inputs, self.session)
                    _, final_status, final = self.phase("review", f"review-changed-database-{index}", self.final_inputs)
                    self.assertEqual((status, scored["outcome"], scored["reason"]),
                                     (2, "failed", "original_native_backing_files_changed"))
                    self.assertNotIn("attempts", scored)
                    self.assertEqual((final_status, final["outcome"], final["reason"]),
                                     (2, "failed", "original_native_backing_files_changed"))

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

    def test_marker_unlink_interruption_retains_no_launch_or_exit_and_measures_release(self):
        unlink = Path.unlink
        for disposition in ("no-launch", "exit"):
            for removed in (False, True):
                with self.subTest(disposition=disposition, marker_removed=removed):
                    label = f"unlink-{disposition}-{removed}"
                    session = self.session | {"logon": [17 if disposition == "exit" else 18, int(removed)]}
                    guard = cv.SessionConversion(self.session_state, session)

                    def interrupt_unlink(path, *args, **kwargs):
                        if path != guard.marker or removed:
                            unlink(path, *args, **kwargs)
                        if path == guard.marker:
                            raise KeyboardInterrupt

                    def launch(render, *args):
                        if disposition == "no-launch":
                            raise cv.NoConversionLaunch("synthetic_launch_refusal", reader_not_acquired=True)
                        return render(*args)

                    with patch.object(Path, "unlink", interrupt_unlink):
                        root, status, result = self.synthetic_live_phase(
                            "reference", label, {}, session, render_override=launch)
                    self.assertEqual((status, result["outcome"], list(result["attempts"])),
                                     (2, "incomplete", ["short"]))
                    stopped, events = cv.read_attempt(root, result["attempts"]["short"])
                    event = "conversion-not-launched" if disposition == "no-launch" else "conversion-observed"
                    known = cv.event_facts(events, event)
                    self.assertEqual(len(known), 1, f"unlink interruption lost the proved {disposition}")
                    if disposition == "no-launch":
                        self.assertEqual(known[0], {"reason": "synthetic_launch_refusal", "processCreationReached": False,
                                                    "readerCleanup": "not-acquired"})
                    else:
                        self.assertEqual((known[0]["exit"], known[0]["cleanup"]), (0, True))
                    release = cv.single_observation(events, "conversion-session-release-observed")
                    self.assertEqual(release["facts"], {"markerAbsent": removed, "interrupted": True})
                    self.assertLess(events.index(cv.single_observation(events, event)), events.index(release))
                    self.assertEqual((stopped["operatorStopped"], stopped["sessionBlocked"]), (True, not removed))
                    if removed:
                        guard.require_released()
                    else:
                        with self.assertRaisesRegex(cv.Hold, "^conversion_session_cleanup_unconfirmed$"):
                            guard.require_released()

    def test_held_fault_marker_does_not_mask_source_integrity_failure_or_missing_case(self):
        unlink = Path.unlink
        session = self.session
        marker = cv.SessionConversion(self.session_state, session).marker

        def held_fault(path, *args, **kwargs):
            if path == marker and mutation:
                # The active attempt has created its stale output before reaching marker release.
                active = self.root / label / "conversion-failed" / "restricted"
                if (active / "output" / cv.PDF_NAME).exists():
                    if mutation == "changed":
                        (active / "before" / cv.FILENAME).write_bytes(b"synthetic changed retained source")
                    raise PermissionError("synthetic held marker")
            return unlink(path, *args, **kwargs)

        for mutation in ("held", "changed"):
            with self.subTest(source=mutation):
                label = f"fault-held-source-{mutation}"
                with patch.object(Path, "unlink", held_fault):
                    root, status, scored = self.synthetic_live_phase("score", label, self.score_inputs, session)
                marker.unlink()
                stopped = cv.strict_json(cv.artifact_read(root, scored["attempts"]["conversion-failed"]))
                events = [cv.strict_json(cv.artifact_read(root / "conversion-failed", entry))
                          for entry in stopped["journal"]]
                self.assertEqual((status, stopped["sessionBlocked"]), (2, True))
                self.assertEqual(cv.event_facts(events, "conversion-observed")[0]["exit"], 19)
                self.assertEqual(scored["withheldAttempts"], ["conversion-timeout"])
                if mutation == "changed":
                    self.assertEqual((scored["outcome"], stopped["reason"], stopped["controlDetected"]),
                                     ("failed", "source_changed_after_attempt", False))
                    self.assertEqual(cv.event_facts(events, "source-recheck-failed"),
                                     [{"reason": "source_changed_after_attempt", "outcome": "failed"}])
                else:
                    self.assertEqual((scored["outcome"], stopped["reason"], stopped["controlDetected"]),
                                     ("incomplete", "conversion_nonzero", True))
                self.assertEqual(scored["incomplete"], ["conversion-failed"])
                final_root, status, review = self.phase("review", label + "-review",
                                                       {"scoredRun": str(root), "scoredRunSha256": self.digest(root)})
                original, resumed, attempts, coverage = cv.reopen_scored_subject(final_root, review, EXPECTATIONS)
                self.assertEqual((status, review["outcome"], original, resumed, coverage),
                                 (2, scored["outcome"], root, scored, []))
                self.assertTrue(cv.artifact_read(root, attempts["short-1"]["pageArtifacts"][0]["image"]))
                self.assertTrue(attempts["conversion-failed"]["sessionBlocked"])

    def test_invalid_subject_has_no_positive_role_credit_when_other_role_is_unobserved(self):
        for phase, base, subject_root, checks in (
                ("freeze", self.reference_inputs, self.proposal, cv.REFERENCE_CHECKS),
                ("review", self.final_inputs, self.score, cv.read_json(self.score / "result.json")["reviewChecks"])):
            subject = cv.read_json(subject_root / "result.json")
            source = self.capture if phase == "freeze" else self.score
            attempt = "short" if phase == "freeze" else "short-1"
            path = source / attempt / "restricted" / "output" / cv.PDF_NAME
            for verdict in ("unobserved", "failed", "absent"):
                with self.subTest(phase=phase, other_role=verdict):
                    label = f"{phase}-invalid-subject-{verdict}"
                    submitted = "met" if verdict == "absent" else verdict
                    submission = self.review_inputs(label, self.digest(subject_root), checks, subject["createdAtNs"],
                                                    {"product-design": submitted})
                    if verdict == "absent":
                        del submission["decisions"]["product-design"]
                        del submission["decisionEvidence"]["product-design"]
                    with replaced_file(path, path.read_bytes(), path.parent.parent / "held-output.pdf"):
                        root, status, report = self.phase(phase, label, base | submission)
                    self.assertEqual((status, report["outcome"], report["reason"]),
                                     (2, "failed", "clean_attempt_file_changed"))
                    self.assertEqual(report["decisions"], [])
                    dispositions = report["reviewDispositions"]
                    self.assertEqual(dispositions["independent-qa"]["outcome"], "incomplete")
                    self.assertEqual(dispositions["product-design"]["outcome"],
                                     "incomplete" if verdict == "absent" else verdict)
                    self.assertEqual(cv.strict_json(cv.artifact_read(root, report["decisionRecord"])),
                                     submission["decisions"])
                    self.assertIn("referenceInputs" if phase == "freeze" else "evidenceRoot", report)

    def test_interrupted_decision_event_preserves_retained_proof_and_original_pages(self):
        record = cv.Journal.record
        for phase, base, reopen in (
                ("freeze", self.freeze_inputs, cv.reopen_reference_subject),
                ("review", self.final_inputs, cv.reopen_scored_subject)):
            for role in cv.REVIEW_ROLES:
                for after_event in (False, True):
                    with self.subTest(phase=phase, role=role, after_event=after_event):
                        label = f"{phase}-interrupted-{role}-event-{after_event}"

                        def interrupt(journal, name, data=None, restricted=None):
                            if name == "review-decision-observed" and data["role"] == role and not after_event:
                                raise KeyboardInterrupt
                            record(journal, name, data, restricted)
                            if name == "review-decision-observed" and data["role"] == role and after_event:
                                raise KeyboardInterrupt

                        with patch.object(cv.Journal, "record", interrupt):
                            root, status, report = self.phase(phase, label, base)
                        self.assertEqual((status, report["outcome"]), (2, "incomplete"))
                        events = cv.check_journal(root, report)
                        proof = next(row for row in cv.event_facts(events, "review-evidence-retained")
                                     if row["role"] == role)
                        self.assertTrue(cv.artifact_read(root, proof["artifact"]))
                        self.assertEqual(report["reviewDispositions"][role]["outcome"],
                                         "met" if after_event else "incomplete")
                        result = reopen(root, report, EXPECTATIONS)
                        if phase == "freeze":
                            self.assertEqual((result[0], len(result[-1]["flowing"]["pages"])), (self.capture, 2))
                        else:
                            self.assertEqual((result[0], len(result[2]["extra"]["pageArtifacts"])), (self.score, 3))

    def test_passive_review_refuses_conflicting_terminal_summary_and_missing_later_verdict(self):
        scored = cv.read_json(self.score / "result.json")
        for phase, base, checks, created, reopen in (
                ("freeze", self.reference_inputs, cv.REFERENCE_CHECKS,
                 cv.read_json(self.proposal / "result.json")["createdAtNs"], cv.reopen_reference_subject),
                ("review", self.final_inputs, scored["reviewChecks"], scored["createdAtNs"], cv.reopen_scored_subject)):
            subject = base.get("proposalSha256") or base["scoredRunSha256"]
            unobserved = self.review_inputs(f"{phase}-unobserved-close", subject, checks, created,
                                            {"independent-qa": "unobserved"})
            root, status, report = self.phase(phase, f"{phase}-unobserved-terminal", base | unobserved)
            self.assertEqual((status, report["outcome"]), (2, "incomplete"))
            for changed in ({"outcome": "failed"}, {"reason": "independent_candidate_review_met"},
                            {"unqualifiedScope": []}, {"timesNewRoman": "qualified"},
                            {"versions": dict.fromkeys(cv.SPECIMENS, "qualified")}):
                with self.subTest(phase=phase, summary=changed), self.assertRaises(cv.Hold):
                    reopen(root, report | changed, EXPECTATIONS)

            adverse = self.review_inputs(f"{phase}-adverse-close", subject, checks, created, {"product-design": "failed"})
            root, status, report = self.phase(phase, f"{phase}-adverse-terminal", base | adverse)
            self.assertEqual((status, report["outcome"]), (2, "failed"))
            forged = report | {
                "outcome": "incomplete",
                "reviewDispositions": {"independent-qa": report["reviewDispositions"]["independent-qa"]},
                "reviewEvidence": {"independent-qa": report["reviewEvidence"]["independent-qa"]},
                "journal": [entry for entry in report["journal"]
                            if not (entry["path"].endswith(("-review-evidence-retained.json", "-review-decision-observed.json"))
                                    and cv.read_json(root / entry["path"])["facts"]["role"] == "product-design")],
            }
            with self.subTest(phase=phase, omitted="later adverse decision"), self.assertRaises(cv.Hold):
                reopen(root, forged, EXPECTATIONS)

    def test_incomplete_score_reopens_prior_pages_and_exact_interrupted_control(self):
        convert = cv.stage_output

        def interrupt(journal, case, *args, **kwargs):
            if case == "output-occupied":
                journal.begin("ready")
                raise KeyboardInterrupt
            return convert(journal, case, *args, **kwargs)

        with patch.object(cv, "stage_output", interrupt):
            score, status, scored = self.synthetic_live_phase("score", "partial-score", self.score_inputs, self.session)
        self.assertEqual((status, scored["outcome"], scored["incomplete"]), (2, "incomplete", ["output-occupied"]))
        cases = {"scoredRun": str(score), "scoredRunSha256": self.digest(score)}
        root, status, report = self.phase("review", "partial-score-intake", self.final_inputs | cases)
        self.assertEqual((status, report["outcome"], report["scoreOutcome"]), (2, "incomplete", "incomplete"))
        source, readback, attempts, coverage = cv.reopen_scored_subject(root, report, EXPECTATIONS)
        self.assertEqual((source, readback, coverage), (score, scored, []))
        page = attempts["short-1"]["pageArtifacts"][0]["image"]
        self.assertTrue(cv.artifact_read(source, page))
        self.assertEqual((attempts["output-occupied"]["stoppedStage"], attempts["output-occupied"]["lastCompletedStage"]),
                         ("ready", "tools"))
        self.assertEqual(readback["withheldAttempts"], ["conversion-failed", "conversion-timeout"])
        self.assertEqual(readback["stoppedCase"], {"attempt": "output-occupied", "stage": "ready", "held": True,
                                                   "lastCompletedStage": "tools", "sessionBlocked": False})
        self.assertFalse(report.get("decisions"))
        swapped = scored | {"attempts": scored["attempts"] | {"short-1": scored["attempts"]["short-2"]}}
        self.assertEqual(attempts["short-1"]["evaluation"], attempts["short-2"]["evaluation"])
        path = score / "result.json"
        with replaced_file(path, cv.json_bytes(swapped)):
            repinned = cases | {"scoredRunSha256": self.digest(score)}
            other, _, other_report = self.phase("review", "partial-score-with-substituted-attempt", repinned)
            with self.assertRaisesRegex(cv.Hold, "^stopped_score_binding_changed$"):
                cv.reopen_scored_subject(other, other_report, EXPECTATIONS)

    def prelaunch_reader_score(self, label, effect, *, torn=False, omit_reader_observation=False,
                               false_marker_absence=False):
        state = self.root / (label + "-sessions")
        state.mkdir()
        guard = cv.SessionConversion(state, self.session)
        no_reader = effect in ("no-reader", "interrupted-before-acquisition")
        job = (SimulatedWindowsJob(prelaunch_refusal="conversion_job_unavailable")
               if no_reader else CallerCloseJob(effect))
        if effect == "interrupted-before-acquisition":
            job.no_existing_writer = Mock(side_effect=KeyboardInterrupt)
        publish, record = cv.write_journal_leaf, cv.Journal.record
        withheld_reader = effect in ("before", "refusal")

        def refuse(render, path, profile, output, deadline):
            if profile.parent.parent.name != "flowing-1":
                return render(path, profile, output, deadline)
            self.assertTrue(guard.marker.is_file())
            with patch.object(cv, "Thread", return_value=SimpleNamespace(start=lambda: None)):
                return job.run_job([self.writer_path], profile.parent, deadline, lambda row: row, is_writer=True)

        def write_leaf(path, data):
            if torn and path.parent.name == "flowing-1" and path.name == "result.json":
                raise KeyboardInterrupt
            return publish(path, data)

        def stop_after_refusal(journal, name, data=None, restricted=None):
            if omit_reader_observation and journal.root.name == "flowing-1" and name == "conversion-not-launched":
                self.assertEqual(data["readerCleanup"], "unresolved" if withheld_reader else "released")
                self.assertEqual(restricted, {"readerRelease": {"handle": 13,
                                                                "released": None if withheld_reader else True}})
                data = {field: value for field, value in data.items() if field != "readerCleanup"}
                record(journal, name, data)
                if false_marker_absence:
                    self.assertTrue(guard.marker.is_file())
                    record(journal, "conversion-session-release-observed",
                           {"markerAbsent": True, "interrupted": False})
                    journal.session_blocked = False
                return
            record(journal, name, data, restricted)
            if (effect in ("success", "no-reader") and journal.phase == "score" and
                    name == "attempt-closed" and data["attempt"] == "flowing-1"):
                raise KeyboardInterrupt

        with (patch.object(type(self), "session_state", state), patch.object(cv, "write_journal_leaf", write_leaf),
              patch.object(cv.Journal, "record", stop_after_refusal)):
            score, status, scored = self.synthetic_live_phase(
                "score", label, self.score_inputs, self.session, render_override=refuse)
        self.assertEqual((status, scored["outcome"]), (2, "incomplete"))
        if not omit_reader_observation:
            self.assertIs(scored["stoppedCase"]["sessionBlocked"], withheld_reader)
        self.assertIs(guard.marker.is_file(), withheld_reader)
        self.assertFalse((score / "flowing-1" / "restricted" / "output" / cv.PDF_NAME).exists())
        self.assertNotIn("CreateProcessW", job.log)
        if no_reader:
            self.assertNotIn("DuplicateHandle", job.log)
        else:
            self.assertNotIn("process", job.acquired)
            self.assertEqual(job.close_calls.count(13), 1)
            self.assertEqual([result for handle, result in job.raw_returns if handle == 13],
                             {"success": [1], "refusal": [0], "before": []}[effect])
        attempt = score / "flowing-1"
        entries = (scored["stoppedAttemptJournal"] if torn else cv.read_json(attempt / "result.json")["journal"])
        events = cv.read_numbered_journal(attempt, entries)
        refusal = cv.single_observation(events, "conversion-not-launched")
        self.assertIs(refusal["facts"]["processCreationReached"], False)
        self.assertFalse(cv.event_facts(events, "conversion-observed"))
        self.assertNotIn("decoded", cv.completed_events(events))
        self.assertEqual(cv.event_facts(events, "conversion-session-release-observed"),
                         [] if withheld_reader and not false_marker_absence else
                         [{"markerAbsent": True, "interrupted": False}])
        if omit_reader_observation:
            self.assertNotIn("readerCleanup", refusal["facts"])
            self.assertNotIn("restricted", refusal)
        elif no_reader:
            self.assertEqual(refusal["facts"]["readerCleanup"], "not-acquired")
            self.assertEqual(refusal["restricted"], {"readerAcquisition": "not-acquired"})
            reason = ("conversion_interrupted" if effect == "interrupted-before-acquisition"
                      else "conversion_job_unavailable")
            self.assertEqual(refusal["facts"]["reason"], reason)
        else:
            self.assertEqual(refusal["restricted"], {"readerRelease": {"handle": 13, "released":
                             {"success": True, "refusal": False, "before": None}[effect]}})
        return score, scored, guard.marker

    def assert_omitted_reader_observation_withholds_verification(self, label, *, torn=False, false_marker_absence=False):
        effect = "before" if false_marker_absence else "success"
        score, scored, marker = self.prelaunch_reader_score(label, effect, torn=torn, omit_reader_observation=True,
                                                            false_marker_absence=false_marker_absence)
        marker_before = cv.snapshot(marker, 1024).facts if false_marker_absence else None
        prior, _ = cv.read_attempt(score, scored["attempts"]["short-1"])
        page = prior["pageArtifacts"][0]
        retained = [prior["pdf"], page["image"], page["text"]]
        contents = [cv.artifact_read(score, entry) for entry in retained]
        self.assertTrue(all(contents))
        self.assertIs("flowing-1" in scored["withheldAttempts"], torn)
        self.assertEqual((scored["stoppedCase"]["attempt"], scored["stoppedCase"]["stage"]),
                         ("flowing-1", "conversion"))
        self.assert_prelaunch_reader_subject(score, label + "-review", issue="conversion_reader_release_unproved")
        self.assertIs(marker.exists(), false_marker_absence)
        if marker_before is not None:
            self.assertEqual(cv.snapshot(marker, 1024).facts, marker_before)
        self.assertEqual(cv.read_json(score / "result.json"), scored)
        self.assertEqual([cv.artifact_read(score, entry) for entry in retained], contents)

    def test_completed_receipt_withholds_release_when_both_reader_observations_are_omitted(self):
        self.assert_omitted_reader_observation_withholds_verification("completed-reader-observation-omitted")

    def test_torn_readback_withholds_release_when_both_reader_observations_are_omitted(self):
        self.assert_omitted_reader_observation_withholds_verification("torn-reader-observation-omitted", torn=True)

    def test_held_reader_refuses_uncorroborated_marker_absence(self):
        for torn in (False, True):
            with self.subTest(torn=torn):
                self.assert_omitted_reader_observation_withholds_verification(
                    f"held-reader-observation-omitted-{torn}", torn=torn, false_marker_absence=True)

    def assert_prelaunch_reader_subject(self, score, label, *, issue=None):
        inputs = {"scoredRun": str(score), "scoredRunSha256": self.digest(score)}
        root, status, report = self.phase("review", label, inputs)
        events = cv.check_journal(root, report)
        self.assertEqual(status, 2)
        self.assertFalse(report.get("decisions"))
        for read in (cv.read_scored_subject, cv.reopen_scored_subject):
            with self.subTest(read=read.__name__):
                if issue:
                    with self.assertRaisesRegex(cv.Hold, "^" + issue + "$"):
                        read(root, report, EXPECTATIONS)
                    continue
                source, _, attempts, coverage = read(root, report, EXPECTATIONS)[:4]
                self.assertEqual((source, coverage), (score, []))
                self.assertEqual(set(attempts), {"short-1", "flowing-1"})
                self.assertTrue(cv.artifact_read(source, attempts["short-1"]["pdf"]))
                previous = attempts["short-1"]["pageArtifacts"][0]
                self.assertTrue(cv.artifact_read(source, previous["image"]))
                self.assertTrue(cv.artifact_read(source, previous["text"]))
                stopped = attempts["flowing-1"]
                self.assertEqual((stopped["lastCompletedStage"], stopped["stoppedStage"]), ("ready", "conversion"))
                self.assertFalse(stopped["controlDetected"])
                self.assertNotIn("pageArtifacts", stopped)
        self.assertEqual((report["outcome"], report["reason"]),
                         ("failed", issue) if issue else ("incomplete", "scored_matrix_not_eligible"))
        self.assertIs(bool(cv.event_facts(events, "review-subject-verified")), issue is None)
        self.assertEqual(cv.event_facts(events, "review-subject-unverified"),
                         [{"outcome": "failed", "reason": issue}] if issue else [])

    def alter_prelaunch_reader_subject(self, score, scored, change, *, torn=False):
        def alter(root, attempt):
            refusal = "conversion-not-launched"
            if change == "public-released":
                self.change_observation(root, attempt, refusal, {"readerCleanup": "released"})
            elif change == "public-unresolved":
                self.change_observation(root, attempt, refusal, {"readerCleanup": "unresolved"})
            elif change in ("missing-raw", "missing-public"):
                entry = next(entry for entry in attempt["journal"] if entry["path"].endswith(f"-{refusal}.json"))
                if change == "missing-raw":
                    del entry["restrictedSha256"]
                    (root / "restricted" / entry["path"]).unlink()
                else:
                    event = cv.read_json(root / entry["path"])
                    del event["facts"]["readerCleanup"]
                    (root / entry["path"]).write_bytes(cv.json_bytes(event))
                    entry.update(cv.artifact(root, root / entry["path"]))
            elif change == "raw-released":
                self.change_observation(root, attempt, refusal, {"readerRelease": {"handle": 13, "released": True}},
                                        restricted=True)
            elif change == "process-creation":
                self.change_observation(root, attempt, refusal, {"processCreationReached": True})
            elif change == "competing-launch":
                path = root / f"{len(attempt['journal']) + 1:03}-conversion-observed.json"
                cv.save_json(path, {"event": "conversion-observed", "facts": {"launched": True}})
                attempt["journal"].append(cv.artifact(root, path))
            else:
                attempt["sessionBlocked"] = False
                if change == "unblocked-with-release":
                    path = root / f"{len(attempt['journal']) + 1:03}-conversion-session-release-observed.json"
                    cv.save_json(path, {"event": "conversion-session-release-observed",
                                        "facts": {"markerAbsent": True, "interrupted": False}})
                    attempt["journal"].append(cv.artifact(root, path))

        if torn:
            alter(score / "flowing-1", {"journal": scored["stoppedAttemptJournal"]})
        else:
            self.replace_attempt(score, scored, "flowing-1", alter)
        if change in ("unblocked", "unblocked-with-release"):
            scored["stoppedCase"]["sessionBlocked"] = False
            if not torn:
                index, entry = next((index, entry) for index, entry in enumerate(scored["journal"])
                                    if entry["path"].endswith("-attempt-closed.json") and
                                    cv.read_json(score / entry["path"])["facts"]["attempt"] == "flowing-1")
                path = score / entry["path"]
                event = cv.read_json(path)
                event["facts"]["sessionBlocked"] = False
                path.write_bytes(cv.json_bytes(event))
                scored["journal"][index] = cv.artifact(score, path)
        terminal = score / scored["journal"][-1]["path"]
        event = cv.read_json(terminal)
        event["facts"] = {"result": cv.score_close_facts(scored), "historySha256": cv.key(scored["journal"][:-1]),
                          "resultSha256": cv.key({field: value for field, value in scored.items() if field != "journal"})}
        terminal.write_bytes(cv.json_bytes(event))
        scored["journal"][-1] = cv.artifact(score, terminal)
        (score / "result.json").write_bytes(cv.json_bytes(scored))

    def check_prelaunch_reader_changes(self, label, effect, changes, *, torn=False):
        score, scored, marker = self.prelaunch_reader_score(label, effect, torn=torn)
        held = marker.is_file()
        physical = cv.snapshot(marker, 1024).facts if held else None
        self.assert_prelaunch_reader_subject(score, label + "-matched")
        for change, issue in changes:
            with self.subTest(change=change), self.editable_evidence_at_recorded_path(score, label + "-" + change):
                altered = cv.read_json(score / "result.json")
                self.alter_prelaunch_reader_subject(score, altered, change, torn=torn)
                self.assert_prelaunch_reader_subject(score, label + "-" + change, issue=issue)
        self.assertEqual(cv.read_json(score / "result.json"), scored)
        self.assertIs(marker.is_file(), held)
        if held:
            self.assertEqual(cv.snapshot(marker, 1024).facts, physical)

    def test_stopped_intake_and_reopen_require_proven_caller_reader_release(self):
        self.check_prelaunch_reader_changes("reader-unknown", "before", [
            ("public-released", "conversion_reader_release_unproved"),
            ("missing-raw", "conversion_reader_release_unproved"),
            ("missing-public", "conversion_reader_release_unproved"),
            ("raw-released", "conversion_reader_release_unproved"),
            ("process-creation", "conversion_no_launch_unproved"),
            ("competing-launch", "conversion_no_launch_unproved"),
        ])

    def test_refused_caller_reader_close_keeps_completed_receipt_held(self):
        self.check_prelaunch_reader_changes("reader-refused", "refusal", [
            ("public-released", "conversion_reader_release_unproved"),
            ("unblocked", "conversion_session_release_unproved"),
            ("unblocked-with-release", "conversion_session_release_unproved"),
        ])

    def test_unknown_caller_reader_close_keeps_completed_receipt_held(self):
        self.check_prelaunch_reader_changes("reader-held", "before", [
            ("unblocked", "conversion_session_release_unproved"),
            ("unblocked-with-release", "conversion_session_release_unproved"),
        ])

    def test_unknown_caller_reader_close_keeps_torn_journal_held(self):
        self.check_prelaunch_reader_changes("reader-torn", "before", [
            ("public-released", "conversion_reader_release_unproved"),
            ("unblocked-with-release", "conversion_session_release_unproved"),
        ], torn=True)

    def test_matched_caller_release_and_refusal_without_duplicate_reopen(self):
        self.check_prelaunch_reader_changes("reader-released", "success", [
            ("public-unresolved", "conversion_reader_release_unproved"),
            ("missing-raw", "conversion_reader_release_unproved"),
        ])
        self.check_prelaunch_reader_changes("reader-released-torn", "success", [], torn=True)
        self.check_prelaunch_reader_changes("reader-not-acquired", "no-reader", [])
        self.check_prelaunch_reader_changes("reader-not-acquired-torn", "no-reader", [], torn=True)
        self.check_prelaunch_reader_changes("interrupted-before-reader", "interrupted-before-acquisition", [])
        self.check_prelaunch_reader_changes("interrupted-before-reader-torn", "interrupted-before-acquisition", [],
                                            torn=True)

    def test_coherently_delayed_timeout_witness_is_refused_at_review_intake_and_reopen(self):
        def delay_timeout(root, attempt):
            events = cv.check_journal(root, attempt)
            observation = cv.single_observation(events, "conversion-observed", restricted=True)
            raw, public = observation["restricted"], observation["facts"]
            late = delay_timeout_witness(raw | {"deadlineProof": public["deadlineProof"]}, 300)
            proof = late.pop("deadlineProof")
            late["processExitNs"] = {pid: exited + 300 * 10**9 for pid, exited in raw["processExitNs"].items()}
            self.change_observation(root, attempt, "conversion-observed", {"deadlineProof": proof})
            self.change_observation(root, attempt, "conversion-observed", late, restricted=True)

        with self.editable_evidence_at_recorded_path(self.score, "coherently-delayed-timeout"):
            manifest = self.score / "result.json"
            scored = cv.read_json(manifest)
            self.replace_attempt(self.score, scored, "conversion-timeout", delay_timeout)
            closing = scored["journal"][-1]
            self.assertTrue(closing["path"].endswith("-score-closed.json"))
            path = self.score / closing["path"]
            record = cv.read_json(path)
            record["facts"]["historySha256"] = cv.key(scored["journal"][:-1])
            path.write_bytes(cv.json_bytes(record))
            scored["journal"][-1] = cv.artifact(self.score, path)
            manifest.write_bytes(cv.json_bytes(scored))
            root, status, report = self.review_score("coherently-delayed-timeout-intake", self.score)
            self.assertEqual((status, report["reason"]), (2, "conversion_control_termination_unproved"))
            self.assertFalse(report.get("decisions"))
            with self.assertRaisesRegex(cv.Hold, "^conversion_control_termination_unproved$"):
                cv.reopen_scored_subject(root, report, EXPECTATIONS)

    def test_timeout_watchdog_return_and_origin_are_required_at_review_intake_and_reopen(self):
        for field in ("returnedNs", "returnedMonotonicNs", "origin"):
            with self.subTest(field=field):
                def change_timeout(root, attempt):
                    observed = cv.single_observation(cv.check_journal(root, attempt),
                                                     "conversion-observed", restricted=True)
                    termination = observed["restricted"]["termination"].copy()
                    if field == "returnedNs":
                        del termination[field]
                    elif field == "returnedMonotonicNs":
                        termination[field] += 100_000_000
                    else:
                        termination[field] = "coordinator"
                    self.change_observation(root, attempt, "conversion-observed", {"termination": termination},
                                            restricted=True)

                label = "timeout-reopen-" + field
                with self.editable_evidence_at_recorded_path(self.score, label):
                    manifest = self.score / "result.json"
                    scored = cv.read_json(manifest)
                    self.replace_attempt(self.score, scored, "conversion-timeout", change_timeout)
                    terminal = self.score / scored["journal"][-1]["path"]
                    closing = cv.read_json(terminal)
                    closing["facts"]["historySha256"] = cv.key(scored["journal"][:-1])
                    closing["facts"]["resultSha256"] = cv.key(
                        {name: value for name, value in scored.items() if name != "journal"})
                    terminal.write_bytes(cv.json_bytes(closing))
                    scored["journal"][-1] = cv.artifact(self.score, terminal)
                    manifest.write_bytes(cv.json_bytes(scored))
                    root, status, report = self.review_score(label, self.score)
                    self.assertEqual((status, report["reason"]), (2, "conversion_control_termination_unproved"))
                    self.assertFalse(report.get("decisions"))
                    for read in (cv.read_scored_subject, cv.reopen_scored_subject):
                        with self.assertRaisesRegex(cv.Hold, "^conversion_control_termination_unproved$"):
                            read(root, report, EXPECTATIONS)

    def test_stopped_first_parse_and_completed_fresh_snapshot_reopen_only_the_exact_pdf(self):
        convert = cv.stage_output
        for boundary in ("parse-interrupted", "parse-failed", "after-fresh-checkpoint"):
            with self.subTest(boundary=boundary):
                postflight_fonts = False

                def stop_at_boundary(journal, case, *args, **kwargs):
                    nonlocal postflight_fonts
                    if journal.root.name != "short-2":
                        return convert(journal, case, *args, **kwargs)
                    if boundary != "after-fresh-checkpoint":
                        def stop_parse(_data):
                            if boundary == "parse-failed":
                                raise cv.Hold("synthetic_first_parse_failed", "failed")
                            raise KeyboardInterrupt
                        return convert(journal, case, *args, **(kwargs | {"parse": stop_parse}))
                    result = convert(journal, case, *args, **kwargs)
                    postflight_fonts = True
                    return result

                def stop_at_font_sample(measure):
                    if postflight_fonts:
                        raise KeyboardInterrupt
                    return measure()

                with patch.object(cv, "stage_output", stop_at_boundary):
                    score, status, scored = self.synthetic_live_phase(
                        "score", boundary, self.score_inputs, self.session, observe_fonts=stop_at_font_sample)
                outcome = "failed" if boundary == "parse-failed" else "incomplete"
                self.assertEqual((status, scored["outcome"]), (2, outcome))
                inputs = {"scoredRun": str(score), "scoredRunSha256": self.digest(score)}
                root, status, review = self.phase("review", boundary + "-intact", inputs)
                self.assertEqual((status, review["outcome"]), (2, outcome))
                _, _, attempts, coverage = cv.reopen_scored_subject(root, review, EXPECTATIONS)
                stopped = attempts["short-2"]
                self.assertEqual(stopped["lastCompletedStage"],
                                 "fresh_pdf" if boundary == "after-fresh-checkpoint" else "conversion")
                self.assertNotIn("pageArtifacts", stopped)
                self.assertEqual(coverage, [])
                self.assertTrue(cv.artifact_read(score, attempts["short-1"]["pageArtifacts"][0]["image"]))
                if outcome == "failed":
                    self.assertEqual(stopped["reason"], "synthetic_first_parse_failed")
                pdf = score / "short-2" / "inspection.pdf"
                original_pdf = pdf.read_bytes()
                other_pdf = original_pdf.replace(b"\nstartxref", b"\n% other PDF container\nstartxref", 1)
                self.assertNotEqual(other_pdf, original_pdf)
                self.assertEqual(cv.ClassicPdf(other_pdf).pages, cv.ClassicPdf(original_pdf).pages)
                for change, content in (("removed", None), ("same-pages", other_pdf), ("same-bytes", original_pdf)):
                    with self.subTest(change=change), replaced_file(pdf, content):
                        with self.assertRaises((cv.Hold, OSError)):
                            cv.reopen_scored_subject(root, review, EXPECTATIONS)
                        other, status, refused = self.phase("review", f"{boundary}-{change}", inputs)
                        self.assertEqual(status, 2)
                        events = cv.check_journal(other, refused)
                        self.assertTrue(cv.event_facts(events, "review-subject-unverified"))
                        self.assertFalse(refused.get("decisions"))
                        if outcome == "failed":
                            self.assertEqual((refused["outcome"], refused["failed"]), ("failed", ["short-2"]))
                _, events = cv.read_attempt(score, scored["attempts"]["short-2"])
                self.assertEqual(cv.single_observation(events, "pdf-parse-decoder-observed", restricted=True)[
                    "restricted"]["module"], self.module)
                decoder_entry = next(item for item in stopped["journal"] if "pdf-parse-decoder-observed" in item["path"])
                decoder_path = pdf.parent / "restricted" / decoder_entry["path"]
                with replaced_file(decoder_path, None):
                    with self.assertRaises((cv.Hold, OSError)):
                        cv.reopen_scored_subject(root, review, EXPECTATIONS)

    def test_stopped_score_reopens_child_receipt_and_pages_without_parent_closure(self):
        record = cv.Journal.record

        def stop_before_closure(journal, name, data=None, restricted=None):
            if journal.phase == "score" and name == "attempt-closed" and data["attempt"] == "flowing-1":
                raise KeyboardInterrupt
            return record(journal, name, data, restricted)

        with patch.object(cv.Journal, "record", stop_before_closure):
            score, status, scored = self.synthetic_live_phase("score", "child-closed", self.score_inputs, self.session)
        receipt = score / "flowing-1" / "result.json"
        inputs = {"scoredRun": str(score), "scoredRunSha256": self.digest(score)}
        root, review_status, report = self.phase("review", "child-closed-intake", inputs)
        _, _, attempts, coverage = cv.reopen_scored_subject(root, report, EXPECTATIONS)
        self.assertEqual((status, review_status, scored["outcome"], coverage), (2, 2, "incomplete", []))
        self.assertEqual(set(scored["attempts"]), {"short-1"})
        self.assertEqual(scored["withheldAttempts"][0], "flowing-1")
        self.assertEqual(scored["stoppedCase"], {"attempt": "flowing-1", "stage": "fonts", "held": True,
                                                "lastCompletedStage": "fonts", "sessionBlocked": False})
        self.assertEqual(attempts["flowing-1"], cv.read_json(receipt))
        self.assertEqual(len(attempts["flowing-1"]["pageArtifacts"]), 2)
        self.assertFalse(report.get("decisions"))
        prior = attempts["short-1"]["pageArtifacts"][0]["image"]
        self.assertTrue(cv.artifact_read(score, prior))
        page = score / attempts["flowing-1"]["pageArtifacts"][0]["image"]["path"]
        width, height = attempts["flowing-1"]["evaluation"]["pages"][0]["geometry"]["raster"]
        pixels = cv.read_png(page.read_bytes(), width, height)
        compress = cv.zlib.compress
        with patch.object(cv.zlib, "compress", lambda data: compress(data, 1)):
            same_pixels = cv.png(pixels, width, height)
        self.assertNotEqual(page.read_bytes(), same_pixels)
        self.assertEqual(cv.read_png(same_pixels, width, height), pixels)
        other_receipt = self.score / "flowing-1" / "result.json"
        self.assertEqual(cv.read_json(other_receipt)["evaluation"], attempts["flowing-1"]["evaluation"])
        for path, content in ((receipt, None), (receipt, other_receipt.read_bytes()), (page, None), (page, same_pixels)):
            with self.subTest(artifact=path.name, removed=content is None), replaced_file(path, content):
                with self.assertRaises((cv.Hold, OSError)):
                    cv.reopen_scored_subject(root, report, EXPECTATIONS)

    def test_score_stop_on_either_side_of_child_receipt_write_preserves_only_durable_proof(self):
        publish = cv.write_journal_leaf
        for boundary in ("before-child-write", "after-child-write", "after-parent-close"):
            with self.subTest(boundary=boundary):
                def stop_at_receipt(path, data):
                    if boundary != "after-parent-close" and path.parent.name == "flowing-1" and path.name == "result.json":
                        if boundary == "after-child-write":
                            publish(path, data)
                        raise KeyboardInterrupt
                    return publish(path, data)

                record = cv.Journal.record

                def stop_at_parent_close(journal, name, data=None, restricted=None):
                    record(journal, name, data, restricted)
                    if (boundary == "after-parent-close" and journal.phase == "score" and
                            name == "attempt-closed" and data["attempt"] == "flowing-1"):
                        raise KeyboardInterrupt

                label = f"child-receipt-{boundary}"
                with (patch.object(cv, "write_journal_leaf", stop_at_receipt),
                      patch.object(cv.Journal, "record", stop_at_parent_close)):
                    score, status, scored = self.synthetic_live_phase("score", label, self.score_inputs, self.session)
                inputs = {"scoredRun": str(score), "scoredRunSha256": self.digest(score)}
                root, _, report = self.phase("review", label + "-review", inputs)
                _, _, attempts, coverage = cv.reopen_scored_subject(root, report, EXPECTATIONS)
                self.assertEqual((status, scored["outcome"], coverage), (2, "incomplete", []))
                self.assertEqual(set(attempts), {"short-1", "flowing-1"})
                child = attempts["flowing-1"]
                self.assertEqual(child["lastCompletedStage"], "fonts")
                self.assertEqual(len(child["pageArtifacts"]), 2)
                self.assertEqual(scored["stoppedCase"]["stage"], "tools" if boundary == "after-parent-close" else "fonts")
                self.assertEqual(set(scored["attempts"]), {"short-1", "flowing-1"} if boundary == "after-parent-close"
                                 else {"short-1"})
                self.assertFalse(report.get("decisions"))
                if boundary == "before-child-write":
                    self.assertFalse((score / "flowing-1" / "result.json").exists())
                    self.assertEqual((child["outcome"], child["controlDetected"]), ("incomplete", False))
                    page = score / child["pageArtifacts"][0]["image"]["path"]
                    width, height = child["evaluation"]["pages"][0]["geometry"]["raster"]
                    pixels = cv.read_png(page.read_bytes(), width, height)
                    compress = cv.zlib.compress
                    with patch.object(cv.zlib, "compress", lambda data: compress(data, 1)):
                        alternate = cv.png(pixels, width, height)
                    self.assertNotEqual(alternate, page.read_bytes())
                    self.assertEqual(cv.read_png(alternate, width, height), pixels)
                    event = score / "flowing-1" / child["journal"][-1]["path"]
                    for path, content in ((page, None), (page, alternate), (event, None), (event, b"{}")):
                        with self.subTest(deleted=content is None, leaf=path.suffix), replaced_file(path, content):
                            with self.assertRaises((cv.Hold, OSError)):
                                cv.reopen_scored_subject(root, report, EXPECTATIONS)

    def test_terminal_score_publication_reuses_one_close_and_exact_result_across_interruptions(self):
        record, link, sync = cv.Journal.record, cv.os.link, cv.sync_file

        def fail_flowing(render, path, profile, output, deadline):
            result = render(path, profile, output, deadline)
            if profile.parent.parent.name == "flowing-1":
                return result | {"issue": cv.Hold("synthetic_conversion_failure", "failed")}
            return result

        for boundary in ("after-close", "during-result-write", "after-result-write"):
            with self.subTest(boundary=boundary):
                label = "terminal-score-" + boundary
                destination = self.root / label / "result.json"
                stopped = False
                published = []

                def stop_at_close(journal, name, data=None, restricted=None):
                    nonlocal stopped
                    record(journal, name, data, restricted)
                    if journal.phase == "score" and name == "score-closed" and boundary == "after-close" and not stopped:
                        stopped = True
                        raise KeyboardInterrupt

                def stop_after_link(source, path):
                    nonlocal stopped
                    link(source, path)
                    if path == destination and boundary == "after-result-write":
                        stopped = True
                        published.append(destination.read_bytes())
                        raise KeyboardInterrupt

                def tear_result(file, data):
                    nonlocal stopped
                    if boundary == "during-result-write" and not stopped and Path(file.name) == destination.with_name(".pending-result.json"):
                        stopped = True
                        sync(file, data[:31])
                        published.append(Path(file.name).stat().st_ino)
                        raise KeyboardInterrupt
                    sync(file, data)

                with (patch.object(cv.Journal, "record", stop_at_close),
                      patch.object(cv.os, "link", stop_after_link),
                      patch.object(cv, "sync_file", tear_result)):
                    score, status, scored = self.synthetic_live_phase(
                        "score", label, self.score_inputs, self.session, render_override=fail_flowing)
                self.assertEqual((status, scored["outcome"], scored["failed"]), (2, "failed", ["flowing-1"]))
                self.assertTrue(stopped)
                if boundary == "after-result-write":
                    self.assertEqual(destination.read_bytes(), published[0])
                elif boundary == "during-result-write":
                    self.assertEqual(destination.stat().st_ino, published[0])
                terminal = cv.event_facts(cv.check_journal(score, scored), "score-closed")
                self.assertEqual(len(terminal), 1)
                inputs = {"scoredRun": str(score), "scoredRunSha256": self.digest(score)}
                root, status, report = self.phase("review", label + "-review", inputs)
                _, _, attempts, coverage = cv.reopen_scored_subject(root, report, EXPECTATIONS)
                self.assertEqual((status, report["outcome"], coverage), (2, "failed", []))
                self.assertEqual(attempts["flowing-1"]["reason"], "synthetic_conversion_failure")
                self.assertTrue(cv.artifact_read(score, attempts["short-1"]["pageArtifacts"][0]["image"]))
                self.assertFalse(report.get("decisions"))

    def test_torn_fonts_event_preserves_preceding_verified_pages(self):
        write = cv.write_new
        label = "torn-fonts-journal"
        score_root = self.root / label
        torn = []

        def tear_fonts_event(path, data):
            if (path.parent == score_root / "flowing-1" and path.name.endswith("-began.json") and
                    cv.strict_json(data)["facts"]["stage"] == "fonts"):
                torn.append(path)
                write(path, b"{")
                raise OSError("synthetic tear after writing a partial fonts event")
            return write(path, data)

        with patch.object(cv, "write_new", tear_fonts_event):
            score, status, scored = self.synthetic_live_phase("score", label, self.score_inputs, self.session)
        self.assertEqual((status, scored["outcome"]), (2, "incomplete"))
        (torn_path,) = torn
        self.assertTrue(torn_path.name.startswith(".pending-"))
        self.assertEqual(torn_path.read_bytes(), b"{")
        inputs = {"scoredRun": str(score), "scoredRunSha256": self.digest(score)}
        root, status, report = self.phase("review", label + "-review", inputs)
        self.assertEqual((status, report["outcome"]), (2, "incomplete"))
        for attempts, coverage in (cv.read_scored_subject(root, report, EXPECTATIONS)[2:4],
                                   cv.reopen_scored_subject(root, report, EXPECTATIONS)[2:4]):
            self.assertFalse(coverage)
            child = attempts["flowing-1"]
            self.assertEqual((child["outcome"], child["lastCompletedStage"], child["stoppedStage"]),
                             ("incomplete", "page_checks", "page_checks"))
            self.assertIn("fonts", child["unobserved"])
            self.assertFalse(child["controlDetected"])
            self.assertEqual(len(child["pageArtifacts"]), 2)
            for page in child["pageArtifacts"]:
                self.assertTrue(cv.artifact_read(score, page["image"]))
        self.assertEqual(torn_path.read_bytes(), b"{")

    def test_score_close_write_fault_reconciles_exact_leaf_before_fallback(self):
        write = cv.ScoreLeaf.write
        for boundary in ("first-write", "absent", "persisted"):
            with self.subTest(boundary=boundary):
                label = "terminal-write-error-" + boundary
                score_root = self.root / label
                first = []

                record = cv.Journal.record

                def stop_after_pages(journal, name, data=None, restricted=None):
                    record(journal, name, data, restricted)
                    if (journal.root == score_root / "flowing-1" and name == "completed" and
                            data["stage"] == "page_checks"):
                        raise KeyboardInterrupt

                def fail_close_write(leaf):
                    path, data = leaf.path, leaf.payload
                    if path.parent == score_root and path.name.endswith("-score-closed.json") and not first:
                        first.append((path, data))
                        if boundary in ("first-write", "persisted"):
                            write(leaf)
                        if boundary == "first-write":
                            return
                        raise OSError("synthetic score journal write error")
                    return write(leaf)

                with (patch.object(cv.ScoreLeaf, "write", fail_close_write),
                      patch.object(cv.Journal, "record", stop_after_pages)):
                    score, status, scored = self.synthetic_live_phase(
                        "score", label, self.score_inputs, self.session)
                self.assertEqual((status, scored["outcome"]), (2, "incomplete"))
                [(path, payload)] = first
                closes = list(score.glob("*-score-closed.json"))
                self.assertEqual(len(closes), 1)
                if boundary != "absent":
                    self.assertEqual(closes, [path])
                    self.assertEqual(path.read_bytes(), payload)
                else:
                    self.assertFalse(path.exists())
                events = cv.check_journal(score, scored)
                self.assertEqual([row["event"] for row in events].count("score-closed"), 1)
                self.assertEqual(events[-1]["facts"]["historySha256"], cv.key(scored["journal"][:-1]))
                self.assertEqual(bool(cv.event_facts(events, "restricted-error")), boundary == "absent")
                inputs = {"scoredRun": str(score), "scoredRunSha256": self.digest(score)}
                root, status, report = self.phase("review", label + "-review", inputs)
                self.assertEqual((status, report["outcome"]), (2, "incomplete"))
                for attempts, coverage in (cv.read_scored_subject(root, report, EXPECTATIONS)[2:4],
                                           cv.reopen_scored_subject(root, report, EXPECTATIONS)[2:4]):
                    self.assertEqual(set(attempts), {"short-1", "flowing-1"})
                    self.assertFalse(coverage)
                    for child in attempts.values():
                        for page in child["pageArtifacts"]:
                            self.assertTrue(cv.artifact_read(score, page["image"]))

    def test_synced_terminal_score_event_survives_first_artifact_read_error(self):
        artifact, publish = cv.artifact, cv.write_journal_leaf
        label = "synced-close-read-error"
        score_root = self.root / label
        close_writes = []

        def stop_child_receipt(path, data):
            if path == score_root / "flowing-1" / "result.json":
                raise KeyboardInterrupt
            return publish(path, data)

        def fail_first_close_read(root, path, **kwargs):
            if root == score_root and path.name.endswith("-score-closed.json") and not close_writes:
                close_writes.append((path, path.read_bytes()))
                raise OSError("synthetic terminal readback failure after sync")
            return artifact(root, path, **kwargs)

        with (patch.object(cv, "artifact", fail_first_close_read),
              patch.object(cv, "write_journal_leaf", stop_child_receipt)):
            score, status, scored = self.synthetic_live_phase("score", label, self.score_inputs, self.session)
        self.assertEqual((status, scored["outcome"], scored["reason"]), (2, "incomplete", "interrupted"))
        [(path, payload)] = close_writes
        self.assertEqual(list(score.glob("*-score-closed.json")), [path])
        self.assertEqual(path.read_bytes(), payload)
        events = cv.check_journal(score, scored)
        self.assertEqual(events[-1]["event"], "score-closed")
        inputs = {"scoredRun": str(score), "scoredRunSha256": self.digest(score)}
        root, status, report = self.phase("review", label + "-review", inputs)
        self.assertEqual((status, report["outcome"]), (2, "incomplete"))
        for attempts, coverage in (cv.read_scored_subject(root, report, EXPECTATIONS)[2:4],
                                   cv.reopen_scored_subject(root, report, EXPECTATIONS)[2:4]):
            self.assertEqual(set(attempts), {"short-1", "flowing-1"})
            self.assertFalse(coverage)
            self.assertTrue(cv.artifact_read(score, attempts["short-1"]["pageArtifacts"][0]["image"]))
            self.assertEqual(len(attempts["flowing-1"]["pageArtifacts"]), 2)

    def test_unproved_terminal_write_leaves_original_bytes_without_fallback_publication(self):
        artifact, snapshot = cv.artifact, cv.snapshot
        for boundary in ("missing-after-sync", "changed", "malformed", "unreadable", "prior-event-changed"):
            with self.subTest(boundary=boundary):
                score = self.root / ("unproved-terminal-" + boundary)
                terminal = score / "002-score-closed.json"
                previous = score / "001-opened.json"
                observed = []

                def stop_at_terminal(_args, journal, _cases, _expectations):
                    journal.finish("incomplete", "synthetic_terminal_hold")

                def fail_read(root, path, **kwargs):
                    if path != terminal or observed:
                        return artifact(root, path, **kwargs)
                    payload = path.read_bytes()
                    if boundary == "missing-after-sync":
                        path.unlink()
                        payload = None
                    elif boundary in ("changed", "malformed"):
                        payload = (cv.json_bytes({"event": "score-closed", "facts": {}})
                                   if boundary == "changed" else b"{")
                        path.write_bytes(payload)
                    elif boundary == "prior-event-changed":
                        previous.write_bytes(b"{}")
                    observed.append(payload)
                    raise OSError("synthetic first terminal read failure after sync")

                def read(path, *args, **kwargs):
                    if boundary == "unreadable" and path == terminal and observed:
                        raise PermissionError("synthetic terminal read refusal")
                    return snapshot(path, *args, **kwargs)

                stdout = io.StringIO()
                with (patch.object(cv, "qualification_run", side_effect=stop_at_terminal),
                      patch.object(cv, "artifact", fail_read), patch.object(cv, "snapshot", read),
                      redirect_stdout(stdout)):
                    status = cv.main(["--phase", "score", "--cases", str(self.input), "--evidence", str(score),
                                      "--candidate", str(self.input), "--toolchain", str(self.input),
                                      "--fixture-executable", sys.executable])
                self.assertEqual((status, stdout.getvalue().strip()), (2, "incomplete"))
                (payload,) = observed
                self.assertFalse((score / "result.json").exists())
                self.assertFalse(list(score.glob("*-restricted-error.json")))
                self.assertEqual(list(score.glob("*-score-closed.json")), [terminal] if payload else [])
                if payload is not None:
                    self.assertEqual(terminal.read_bytes(), payload)

    def test_terminal_sync_refusal_never_publishes_only_readable_bytes(self):
        for persistent in (False, True):
            with self.subTest(persistent=persistent):
                score = self.root / ("terminal-sync-persistent" if persistent else "terminal-sync-retry")
                terminal = score / "002-score-closed.json"
                journal = cv.Journal(score, {"phase": "score"})
                sync = cv.os.fsync
                attempts = []

                def sync_terminal(fd):
                    if terminal.exists() and cv.os.path.samestat(cv.os.fstat(fd), terminal.stat()):
                        self.assertFalse((score / "result.json").exists())
                        attempts.append(terminal.read_bytes())
                        if persistent or len(attempts) == 1:
                            raise OSError("synthetic terminal sync refusal")
                    sync(fd)

                with patch.object(cv.os, "fsync", sync_terminal):
                    if persistent:
                        with self.assertRaises((cv.Hold, OSError)):
                            journal.finish("incomplete", "operator_stop")
                    else:
                        result = journal.finish("incomplete", "operator_stop")
                        self.assertEqual(cv.check_journal(score, result)[-1]["event"], "score-closed")
                self.assertGreaterEqual(len(attempts), 2)
                self.assertEqual(set(attempts), {terminal.read_bytes()})
                self.assertIs((score / "result.json").exists(), not persistent)
                self.assertEqual(list(score.glob("*-score-closed.json")), [terminal])

    def test_interrupted_result_write_preserves_distinct_file_with_identical_prefix(self):
        score = self.root / "terminal-result-prefix-owner"
        journal = cv.Journal(score, {"phase": "score"})
        path = score / "result.json"
        pending = score / ".pending-result.json"
        original = score / "interrupted-result"
        open_path = Path.open
        prefix = []

        @contextmanager
        def interrupted_create():
            def short_write(payload):
                prefix.append(payload[:31])
                return file.write(prefix[0])

            try:
                with open_path(pending, "xb") as file:
                    yield SimpleNamespace(write=short_write, flush=file.flush, fileno=file.fileno)
            finally:
                pending.rename(original)
                cv.write_new(pending, prefix[0])
                cv.write_new(path, prefix[0])
                raise KeyboardInterrupt

        def open_file(leaf, mode="r", *args, **kwargs):
            if leaf == pending and mode == "xb" and not prefix:
                return interrupted_create()
            return open_path(leaf, mode, *args, **kwargs)

        with patch.object(Path, "open", open_file):
            with self.assertRaisesRegex(cv.Hold, "^score_result_publication_conflict$"):
                journal.finish("incomplete", "operator_stop")
        self.assertEqual(path.read_bytes(), original.read_bytes())
        self.assertEqual(pending.read_bytes(), original.read_bytes())
        self.assertFalse(cv.os.path.samefile(pending, original))
        self.assertEqual(list(score.glob("*-score-closed.json")), [score / "002-score-closed.json"])

    def test_result_sync_refusal_leaves_an_unpublished_leaf_until_the_owned_bytes_sync(self):
        for persistent in (False, True):
            with self.subTest(persistent=persistent):
                score = self.root / ("result-sync-persistent" if persistent else "result-sync-retry")
                result_path, pending = score / "result.json", score / ".pending-result.json"
                journal = cv.Journal(score, {"phase": "score"})
                sync = cv.os.fsync
                attempts = []

                def sync_result(fd):
                    if pending.exists() and cv.os.path.samestat(cv.os.fstat(fd), pending.stat()):
                        self.assertFalse(result_path.exists())
                        attempts.append(pending.read_bytes())
                        if persistent or len(attempts) == 1:
                            raise OSError("synthetic score result sync refusal")
                    sync(fd)

                with patch.object(cv.os, "fsync", sync_result):
                    if persistent:
                        with self.assertRaises((cv.Hold, OSError)):
                            journal.finish("incomplete", "operator_stop")
                    else:
                        result = journal.finish("incomplete", "operator_stop")
                        self.assertEqual(cv.check_journal(score, result)[-1]["event"], "score-closed")
                self.assertEqual(len(attempts), 2)
                self.assertEqual(attempts[0], attempts[1])
                self.assertIs(result_path.exists(), not persistent)
                self.assertIs(pending.exists(), persistent)
                self.assertEqual((pending if persistent else result_path).read_bytes(), attempts[0])
                self.assertEqual(list(score.glob("*-score-closed.json")), [score / "002-score-closed.json"])

    def test_terminal_score_recovery_preserves_conflicting_result_bytes(self):
        score = self.root / "score-result-conflict"
        journal = cv.Journal(score, {"phase": "score"})
        result = score / "result.json"
        # A conflicting receipt can share an exact prefix without belonging to this writer.
        original = b'{\n  "completed": ['
        cv.write_new(result, original)
        with self.assertRaisesRegex(cv.Hold, "^score_result_publication_conflict$"):
            journal.finish("incomplete", "synthetic_result_conflict")
        self.assertEqual(result.read_bytes(), original)
        self.assertEqual(len(list(score.glob("*-score-closed.json"))), 1)

    def test_score_read_paths_refuse_unproved_terminal_journal_without_mutation(self):
        root, status, report = self.phase("review", "terminal-journal-readback", self.final_inputs)
        self.assertEqual(status, 0)
        scored = cv.read_json(self.score / "result.json")
        terminal = self.score / scored["journal"][-1]["path"]
        original = terminal.read_bytes()
        self.assertEqual(cv.check_journal(self.score, scored)[-1]["event"], "score-closed")
        cv.read_scored_subject(root, report, EXPECTATIONS)
        cv.reopen_scored_subject(root, report, EXPECTATIONS)
        for payload in (None, b"{", cv.json_bytes({"event": "score-closed", "facts": {}})):
            with self.subTest(payload=payload), replaced_file(terminal, payload):
                with self.assertRaises((cv.Hold, OSError)):
                    cv.check_journal(self.score, scored)
                for read in (cv.read_scored_subject, cv.reopen_scored_subject):
                    with self.assertRaises((cv.Hold, OSError)):
                        read(root, report, EXPECTATIONS)
                self.assertEqual(terminal.read_bytes() if terminal.exists() else None, payload)

        snapshot = cv.snapshot

        def unavailable(path, *args, **kwargs):
            if path == terminal:
                raise PermissionError("synthetic terminal read refusal")
            return snapshot(path, *args, **kwargs)

        with patch.object(cv, "snapshot", unavailable):
            for read in (cv.read_scored_subject, cv.reopen_scored_subject):
                with self.assertRaises(PermissionError):
                    read(root, report, EXPECTATIONS)
        duplicate = self.score / f"{len(scored['journal']) + 1:03}-score-closed.json"
        cv.write_new(duplicate, original)
        try:
            with self.assertRaisesRegex(cv.Hold, "^journal_event_order_changed$"):
                cv.check_journal(self.score, scored)
            for read in (cv.read_scored_subject, cv.reopen_scored_subject):
                with self.assertRaisesRegex(cv.Hold, "^journal_event_order_changed$"):
                    read(root, report, EXPECTATIONS)
            self.assertEqual(duplicate.read_bytes(), original)
        finally:
            duplicate.unlink()
        self.assertEqual(terminal.read_bytes(), original)

    def test_nonzero_writer_without_pre_cutoff_exit_or_with_refused_stop_remains_held(self):
        for edge in ("cutoff", "after-cutoff", "missing", "refused-stop"):
            with self.subTest(edge=edge):
                def nonzero_writer(render, path, profile, output, deadline):
                    result = render(path, profile, output, deadline)
                    if profile.parent.parent.name != "flowing-1":
                        return result
                    result.update(exit=19, treeExitCodes=[19], processExitCodes={21: 19})
                    if edge in ("cutoff", "after-cutoff"):
                        cutoff = result["launchMonotonicNs"] + cv.DEADLINE * 10**9
                        observed = cutoff if edge == "cutoff" else cutoff + 1
                        result.update(zeroActiveMonotonicNs=observed, cleanupObservedMonotonicNs=observed + 1,
                                      observedMonotonicNs=observed + 2)
                    elif edge == "missing":
                        result["zeroActiveMonotonicNs"] = None
                    else:
                        result["termination"] = {"origin": "coordinator", "terminationAccepted": False}
                    return result

                label = "ordinary-writer-nonzero-" + edge
                score, status, scored = self.synthetic_live_phase(
                    "score", label, self.score_inputs, self.session, render_override=nonzero_writer)
                child, events = cv.read_attempt(score, scored["attempts"]["flowing-1"])
                observed = cv.single_observation(events, "conversion-observed", restricted=True)
                self.assertEqual((observed["facts"]["exit"], observed["facts"]["cleanup"]), (19, True))
                self.assertEqual((status, child["outcome"], scored["failed"]), (2, "incomplete", []))
                self.assertFalse(child["controlDetected"])
                self.assertFalse(child["sessionBlocked"])
                self.assertIn("conversion", child["unobserved"])
                root, _, report = self.phase(
                    "review", label + "-review", {"scoredRun": str(score), "scoredRunSha256": self.digest(score)})
                self.assertTrue(cv.event_facts(cv.check_journal(root, report), "review-subject-verified"))
                for read in (cv.read_scored_subject, cv.reopen_scored_subject):
                    self.assertEqual(read(root, report, EXPECTATIONS)[2]["flowing-1"], child)

    def test_stopped_timeout_readback_requires_watchdog_and_cleanup_before_later_stages(self):
        record = cv.Journal.record
        for edge in ("origin-missing", "coordinator", "cleanup-contradicts", "wrong-termination-code"):
            with self.subTest(edge=edge):
                def stop_after_conversion(journal, name, data=None, restricted=None):
                    stopping = journal.root.name == "conversion-timeout" and name == "conversion-observed"
                    if stopping:
                        term = restricted["termination"].copy()
                        if edge == "origin-missing":
                            del term["origin"]
                        elif edge == "coordinator":
                            term["origin"] = "coordinator"
                            del term["returnedNs"], term["returnedMonotonicNs"]
                        elif edge == "cleanup-contradicts":
                            restricted = restricted | {"finalAccounting": {"active": 1, "total": 1}}
                        else:
                            term["terminationCode"] = 19
                            data = data | {"exit": 19, "treeExitCodes": [19],
                                           "deadlineProof": data["deadlineProof"] | {"terminationCode": 19}}
                            restricted = restricted | {"processExitCodes": {str(restricted["rootPid"]): 19}}
                        restricted = restricted | {"termination": term}
                    record(journal, name, data, restricted)
                    if stopping:
                        raise KeyboardInterrupt

                label = "interrupted-timeout-" + edge
                with (tempfile.TemporaryDirectory(dir=self.root) as session_root,
                      patch.object(type(self), "session_state", Path(session_root)),
                      patch.object(cv.Journal, "record", stop_after_conversion)):
                    score, _, scored = self.synthetic_live_phase("score", label, self.score_inputs, self.session)
                    self.assertTrue(cv.SessionConversion(Path(session_root), self.session).marker.is_file())
                child, events = cv.read_attempt(score, scored["attempts"]["conversion-timeout"])
                self.assertFalse(child["controlDetected"])
                self.assertTrue(child["operatorStopped"])
                for absent in ("conversion-session-release-observed", "stale-output-rechecked"):
                    self.assertFalse(cv.event_facts(events, absent))
                root, _, report = self.phase(
                    "review", label + "-review", {"scoredRun": str(score), "scoredRunSha256": self.digest(score)})
                self.assertFalse(cv.event_facts(cv.check_journal(root, report), "review-subject-verified"))
                for read in (cv.read_scored_subject, cv.reopen_scored_subject):
                    with self.assertRaises(cv.Hold):
                        read(root, report, EXPECTATIONS)

    def test_stopped_ordinary_writer_timeout_checks_its_own_watchdog_and_process_receipt(self):
        record = cv.Journal.record

        def timeout_writer(render, path, profile, output, deadline):
            result = render(path, profile, output, deadline)
            if profile.parent.parent.name != "flowing-1":
                return result
            launched, start = result["launchNs"], result["launchMonotonicNs"]
            cutoff = start + cv.DEADLINE * 10**9
            wall = launched + cv.DEADLINE * 10**9
            proof = {"active": 1, "total": 1, "terminationAccepted": True,
                     "secondsAfterCutoff": 0.0, "terminationCode": 124}
            termination = proof | {"origin": "watchdog", "armedMonotonicNs": start,
                                   "liveObservedMonotonicNs": cutoff, "requestedMonotonicNs": cutoff,
                                   "returnedMonotonicNs": cutoff, "acceptedMonotonicNs": cutoff,
                                   "liveObservedNs": wall, "requestedNs": wall,
                                   "returnedNs": wall, "acceptedNs": wall}
            return result | {"exit": 124, "timeout": True, "terminatedOwnedTree": True,
                             "treeExitCodes": [124], "processExitCodes": {21: 124}, "deadlineProof": proof,
                             "termination": termination, "exitNs": wall + 100, "processExitNs": {21: wall + 100},
                             "cleanupObservedNs": wall + 200, "observedNs": wall + 300,
                             "zeroActiveMonotonicNs": None, "cleanupObservedMonotonicNs": cutoff + 200,
                             "observedMonotonicNs": cutoff + 300}

        for edge in ("completed", "stopped", "process-conflict"):
            with self.subTest(edge=edge):
                def stop_after_conversion(journal, name, data=None, restricted=None):
                    stopping = (edge != "completed" and journal.root.name == "flowing-1" and
                                name == "conversion-observed")
                    if stopping and edge == "process-conflict":
                        restricted = restricted | {"processExitCodes": {21: 19}}
                    record(journal, name, data, restricted)
                    if stopping:
                        raise KeyboardInterrupt

                label = "ordinary-writer-timeout-" + edge
                with (tempfile.TemporaryDirectory(dir=self.root) as session_root,
                      patch.object(type(self), "session_state", Path(session_root)),
                      patch.object(cv.Journal, "record", stop_after_conversion)):
                    score, _, scored = self.synthetic_live_phase(
                        "score", label, self.score_inputs, self.session, render_override=timeout_writer)
                self.assertIn("attempts", scored, scored["reason"])
                child, events = cv.read_attempt(score, scored["attempts"]["flowing-1"])
                self.assertEqual((child["outcome"], child["reason"]), ("failed", "conversion_timeout"))
                self.assertFalse(child["controlDetected"])
                self.assertIs(bool(cv.event_facts(events, "conversion-session-release-observed")), edge == "completed")
                self.assertFalse(cv.event_facts(events, "stale-output-rechecked"))
                root, _, report = self.phase(
                    "review", label + "-review", {"scoredRun": str(score), "scoredRunSha256": self.digest(score)})
                verified = edge != "process-conflict"
                self.assertIs(bool(cv.event_facts(cv.check_journal(root, report), "review-subject-verified")), verified)
                for read in (cv.read_scored_subject, cv.reopen_scored_subject):
                    if verified:
                        attempts, coverage = read(root, report, EXPECTATIONS)[2:4]
                        self.assertEqual((attempts["flowing-1"], coverage), (child, []))
                    else:
                        with self.assertRaisesRegex(cv.Hold, "^writer_timeout_unproved$"):
                            read(root, report, EXPECTATIONS)

    def test_stopped_timeout_keeps_a_proved_failure_across_child_receipt_publication(self):
        record, sync, link = cv.Journal.record, cv.os.fsync, cv.os.link
        for boundary in ("before-receipt-sync", "after-receipt-link"):
            with self.subTest(boundary=boundary):
                label = "stopped-timeout-" + boundary
                child_root = self.root / label / "conversion-timeout"
                pending, published = (child_root / leaf for leaf in (".pending-result.json", "result.json"))
                faults = []

                def stop_after_conversion(journal, name, data=None, restricted=None):
                    at_child = journal.root == child_root
                    if at_child and name == "source-reopened-after":
                        raise KeyboardInterrupt
                    record(journal, name, data, restricted)
                    if at_child and name == "conversion-observed":
                        raise KeyboardInterrupt

                def stop_sync(fd):
                    if boundary == "before-receipt-sync" and pending.exists() and cv.os.path.samestat(
                            cv.os.fstat(fd), pending.stat()):
                        faults.append(pending.read_bytes())
                        raise KeyboardInterrupt
                    sync(fd)

                def stop_link(source, destination):
                    link(source, destination)
                    if boundary == "after-receipt-link" and destination == published:
                        faults.append(published.read_bytes())
                        raise KeyboardInterrupt

                with (tempfile.TemporaryDirectory(dir=self.root) as session_root,
                      patch.object(type(self), "session_state", Path(session_root)),
                      patch.object(cv.Journal, "record", stop_after_conversion),
                      patch.object(cv.os, "fsync", stop_sync),
                      patch.object(cv.os, "link", stop_link)):
                    score, status, scored = self.synthetic_live_phase("score", label, self.score_inputs, self.session)
                    for _ in range(2):
                        with self.assertRaisesRegex(cv.Hold, "^conversion_session_cleanup_unconfirmed$"):
                            cv.SessionConversion(Path(session_root), self.session).require_released()
                (attempted,) = faults
                self.assertEqual(pending.read_bytes(), attempted)
                self.assertIs(published.exists(), boundary == "after-receipt-link")
                if published.exists():
                    self.assertTrue(cv.os.path.samefile(pending, published))
                self.assertEqual((status, scored["outcome"], scored["failed"]), (2, "failed", ["conversion-timeout"]))
                self.assertEqual(scored["withheldAttempts"], ["conversion-timeout"])
                self.assertIs("stoppedAttempt" in scored, published.exists())
                self.assertIs("stoppedAttemptJournal" in scored, not published.exists())
                inputs = {"scoredRun": str(score), "scoredRunSha256": self.digest(score)}
                original = {p: cv.sha(p.read_bytes()) for p in score.rglob("*") if p.is_file()}
                root, _, report = self.phase("review", label + "-review", inputs)
                self.assertTrue(cv.event_facts(cv.check_journal(root, report), "review-subject-verified"))
                for read in (cv.read_scored_subject, cv.reopen_scored_subject):
                    location, _, attempts, coverage = read(root, report, EXPECTATIONS)[:4]
                    self.assertEqual((location, coverage), (score, []))
                    child = attempts["conversion-timeout"]
                    self.assertEqual((child["outcome"], child["reason"], child["lastCompletedStage"]),
                                     ("failed", "conversion_timeout", "ready"))
                    self.assertTrue(child["sessionBlocked"])
                    self.assertTrue(child["operatorStopped"])
                    self.assertFalse(child["controlDetected"])
                    self.assertIn("conversion", child["unobserved"])
                    self.assertNotIn("pdf", child)
                    events = cv.check_journal(child_root, child)
                    for absent in ("conversion-session-release-observed", "stale-output-rechecked", "source-rechecked"):
                        self.assertFalse(cv.event_facts(events, absent))
                    self.assertTrue(cv.artifact_read(location, attempts["short-1"]["pageArtifacts"][0]["image"]))
                    self.assertEqual(len(attempts["flowing-1"]["pageArtifacts"]), 2)
                self.assertEqual({p: cv.sha(p.read_bytes()) for p in score.rglob("*") if p.is_file()}, original)

    def test_stopped_ordinary_writer_nonzero_requires_restricted_process_corroboration(self):
        record = cv.Journal.record

        def nonzero_writer(render, path, profile, output, deadline):
            result = render(path, profile, output, deadline)
            if profile.parent.parent.name != "flowing-1":
                return result
            return result | {"exit": 19, "treeExitCodes": [19], "processExitCodes": {21: 19}}

        for evidence in ("exact", "ordinary-failure", "unknown", "contradictory"):
            with self.subTest(evidence=evidence):
                def stop_after_writer(journal, name, data=None, restricted=None):
                    stopping = journal.root.name == "flowing-1" and name == "conversion-observed"
                    if stopping and evidence == "contradictory":
                        restricted = restricted | {"processExitCodes": {21: 0}}
                    if stopping and evidence == "unknown":
                        restricted = None
                    record(journal, name, data, restricted)
                    if stopping and evidence != "ordinary-failure":
                        raise KeyboardInterrupt

                label = "nonzero-writer-" + evidence
                stopped = evidence != "ordinary-failure"
                with (tempfile.TemporaryDirectory(dir=self.root) as session_root,
                      patch.object(type(self), "session_state", Path(session_root)),
                      patch.object(cv.Journal, "record", stop_after_writer)):
                    score, status, scored = self.synthetic_live_phase(
                        "score", label, self.score_inputs, self.session, render_override=nonzero_writer)
                    self.assertIs(cv.SessionConversion(Path(session_root), self.session).marker.is_file(), stopped)
                self.assertEqual((status, scored["outcome"], scored["failed"]), (2, "failed", ["flowing-1"]))
                child, events = cv.read_attempt(score, scored["attempts"]["flowing-1"])
                self.assertEqual((child["outcome"], child["lastCompletedStage"], child["sessionBlocked"]),
                                 ("failed", "ready", stopped))
                self.assertEqual(child["reason"], "conversion_nonzero")
                self.assertNotIn("pdf", child)
                self.assertFalse(cv.event_facts(events, "stale-output-rechecked"))
                earlier, _ = cv.read_attempt(score, scored["attempts"]["short-1"])
                page = earlier["pageArtifacts"][0]["image"]
                pixels = cv.artifact_read(score, page)
                originals = {path: cv.sha(path.read_bytes()) for path in score.rglob("*") if path.is_file()}
                inputs = {"scoredRun": str(score), "scoredRunSha256": self.digest(score)}
                root, status, report = self.phase("review", label + "-review", inputs)
                self.assertEqual(status, 2)
                verified = evidence in ("exact", "ordinary-failure")
                for read in (cv.read_scored_subject, cv.reopen_scored_subject):
                    if verified:
                        attempts, coverage = read(root, report, EXPECTATIONS)[2:4]
                        self.assertEqual((attempts["flowing-1"], coverage), (child, []))
                    else:
                        with self.assertRaises(cv.Hold):
                            read(root, report, EXPECTATIONS)
                review_events = cv.check_journal(root, report)
                self.assertIs(bool(cv.event_facts(review_events, "review-subject-verified")), verified)
                self.assertEqual(cv.artifact_read(score, page), pixels)
                self.assertEqual({path: cv.sha(path.read_bytes()) for path in score.rglob("*") if path.is_file()},
                                 originals)
                self.assertFalse(report.get("decisions"))

    def test_stop_after_conversion_observation_preserves_nonzero_exit_with_marker_and_stale_readback_on_hold(self):
        record = cv.Journal.record

        def stop_after_exit(journal, name, data=None, restricted=None):
            record(journal, name, data, restricted)
            if journal.root.name == "conversion-failed" and name == "conversion-observed":
                self.assertEqual((data["exit"], data["cleanup"]), (19, True))
                raise KeyboardInterrupt

        # A held marker is scoped to this disposable session directory.
        with tempfile.TemporaryDirectory(dir=self.root) as session_root:
            with (patch.object(type(self), "session_state", Path(session_root)),
                  patch.object(cv.Journal, "record", stop_after_exit)):
                score, status, scored = self.synthetic_live_phase(
                    "score", "stop-after-conversion-observed", self.score_inputs, self.session)
            self.assertTrue(cv.SessionConversion(Path(session_root), self.session).marker.is_file())
        self.assertEqual((status, scored["outcome"], scored["failed"]), (2, "failed", ["conversion-failed"]))
        inputs = {"scoredRun": str(score), "scoredRunSha256": self.digest(score)}
        root, status, report = self.phase("review", "stop-after-conversion-observed-review", inputs)
        _, _, attempts, coverage = cv.reopen_scored_subject(root, report, EXPECTATIONS)
        self.assertEqual((status, report["outcome"], coverage), (2, "failed", []))
        child, events = cv.read_attempt(score, scored["attempts"]["conversion-failed"])
        self.assertEqual((child["reason"], child["operatorStopped"], child["sessionBlocked"], child["controlDetected"]),
                         ("conversion_nonzero", True, True, False))
        self.assertEqual(cv.event_facts(events, "conversion-observed")[0]["exit"], 19)
        for name in ("conversion-session-release-observed", "stale-output-rechecked"):
            self.assertFalse(cv.event_facts(events, name))
        self.assertTrue(cv.artifact_read(score, attempts["short-1"]["pageArtifacts"][0]["image"]))
        self.assertFalse(report.get("decisions"))

    def test_stopped_source_postflight_reopens_original_staged_docx_by_identity_and_digest(self):
        record = cv.Journal.record

        def stop_before_source_rechecked(journal, name, data=None, restricted=None):
            if journal.root.name == "flowing-1" and name == "source-rechecked":
                raise KeyboardInterrupt
            return record(journal, name, data, restricted)

        with patch.object(cv.Journal, "record", stop_before_source_rechecked):
            score, status, scored = self.synthetic_live_phase(
                "score", "stop-before-source-rechecked", self.score_inputs, self.session)
        self.assertEqual((status, scored["outcome"]), (2, "incomplete"))
        inputs = {"scoredRun": str(score), "scoredRunSha256": self.digest(score)}
        root, status, report = self.phase("review", "stopped-source-with-intact-input", inputs)
        _, _, attempts, coverage = cv.reopen_scored_subject(root, report, EXPECTATIONS)
        child, events = cv.read_attempt(score, scored["attempts"]["flowing-1"])
        self.assertEqual((status, coverage, child["lastCompletedStage"]), (2, [], "fresh_pdf"))
        self.assertFalse(cv.event_facts(events, "source-rechecked"))
        self.assertTrue(cv.event_facts(events, "pdf-parse-decoder-observed"))
        self.assertNotIn("pageArtifacts", attempts["flowing-1"])
        self.assertFalse(report.get("decisions"))
        attempt_root = score / "flowing-1"
        retained = attempt_root / "restricted" / "before" / cv.FILENAME
        staged = attempt_root / "restricted" / "staged" / cv.FILENAME
        original = cv.snapshot(retained, 512 * 1024)
        staged_input = cv.snapshot(staged, 512 * 1024)
        prior_entry = scored["attempts"]["short-1"]
        prior = cv.artifact_read(score, prior_entry)
        self.assertEqual(staged_input.public, original.public)
        self.assertNotEqual(staged_input.facts["identity"], original.facts["identity"])
        for change, content in (("missing", None), ("changed", b"changed synthetic DOCX"),
                                ("same-bytes-new-file", original.data)):
            with self.subTest(change=change), replaced_file(staged, content):
                with self.assertRaises((cv.Hold, OSError)):
                    cv.reopen_scored_subject(root, report, EXPECTATIONS)
                other, status, refused = self.phase("review", f"stopped-source-{change}", inputs)
                self.assertEqual(status, 2)
                self.assertTrue(cv.event_facts(cv.check_journal(other, refused), "review-subject-unverified"))
                self.assertFalse(refused.get("decisions"))
                self.assertEqual(cv.snapshot(retained, 512 * 1024).facts, original.facts)
                self.assertEqual(cv.artifact_read(score, prior_entry), prior)
                self.assertEqual(cv.read_attempt(score, scored["attempts"]["flowing-1"]), (child, events))
        cv.verify_opened_file(staged, staged_input.facts, 512 * 1024)
        self.assertEqual(cv.reopen_scored_subject(root, report, EXPECTATIONS)[2], attempts)

    def test_stopped_writer_lifecycle_is_verified_before_pdf_snapshot(self):
        record = cv.Journal.record
        for altered in (False, True):
            with self.subTest(altered=altered):
                def stop_after_writer(journal, name, data=None, restricted=None):
                    if journal.root.name == "flowing-1":
                        if altered and name == "conversion-observed":
                            invocation = restricted["invocation"] | {"commandLine": "synthetic substituted invocation"}
                            restricted = restricted | {"invocation": invocation}
                        if name == "began" and data["stage"] == "fresh_pdf":
                            raise KeyboardInterrupt
                    return record(journal, name, data, restricted)

                label = "stop-before-pdf-snapshot-" + ("altered" if altered else "exact")
                with patch.object(cv.Journal, "record", stop_after_writer):
                    score, status, scored = self.synthetic_live_phase("score", label, self.score_inputs, self.session)
                self.assertEqual((status, scored["outcome"]), (2, "incomplete"))
                inputs = {"scoredRun": str(score), "scoredRunSha256": self.digest(score)}
                root, status, report = self.phase("review", label + "-review", inputs)
                self.assertEqual(status, 2)
                if altered:
                    with self.assertRaisesRegex(cv.Hold, "^writer_invocation_changed$"):
                        cv.reopen_scored_subject(root, report, EXPECTATIONS)
                else:
                    _, _, attempts, coverage = cv.reopen_scored_subject(root, report, EXPECTATIONS)
                    self.assertEqual((attempts["flowing-1"]["lastCompletedStage"], coverage), ("conversion", []))
                    self.assertNotIn("pdf", attempts["flowing-1"])
                self.assertFalse(report.get("decisions"))

    def test_stopped_first_parse_distinguishes_decoder_entry_from_attributed_pdfium_failure(self):
        record, stage = cv.Journal.record, cv.stage_output
        for boundary in ("before-decoder", "observed-failure", "failure-missing-decoder"):
            with self.subTest(boundary=boundary):
                def stop_or_omit_decoder(journal, name, data=None, restricted=None):
                    if journal.root.name == "flowing-1" and boundary == "failure-missing-decoder":
                        if name == "pdf-parse-decoder-observed":
                            return
                    record(journal, name, data, restricted)
                    if (journal.root.name == "flowing-1" and boundary == "before-decoder" and
                            name == "pdf-snapshot-opened"):
                        raise KeyboardInterrupt

                def fail_pdfium(journal, case, *args, **kwargs):
                    if journal.root.name == "flowing-1":
                        kwargs["parse"] = cv.Pdfium(SimpleNamespace(FPDF_LoadMemDocument64=lambda *_: None)).validate
                    return stage(journal, case, *args, **kwargs)

                label = "first-pdfium-parse-" + boundary
                with (patch.object(cv.Journal, "record", stop_or_omit_decoder),
                      patch.object(cv, "stage_output", fail_pdfium)):
                    score, status, scored = self.synthetic_live_phase("score", label, self.score_inputs, self.session)
                outcome = "incomplete" if boundary == "before-decoder" else "failed"
                self.assertEqual((status, scored["outcome"]), (2, outcome))
                inputs = {"scoredRun": str(score), "scoredRunSha256": self.digest(score)}
                root, status, report = self.phase("review", label + "-review", inputs)
                self.assertEqual((status, report["outcome"]), (2, outcome))
                if boundary == "failure-missing-decoder":
                    with self.assertRaises(cv.Hold):
                        cv.reopen_scored_subject(root, report, EXPECTATIONS)
                else:
                    _, _, attempts, coverage = cv.reopen_scored_subject(root, report, EXPECTATIONS)
                    self.assertEqual((attempts["flowing-1"]["lastCompletedStage"], coverage), ("conversion", []))
                    self.assertNotIn("pageArtifacts", attempts["flowing-1"])
                self.assertFalse(report.get("decisions"))

    def test_interrupted_stale_readback_reopens_failure_and_prior_pages_without_control_credit(self):
        label = "stop-during-stale-readback"
        stale = self.root / label / "conversion-failed" / "restricted" / "output" / cv.PDF_NAME
        read = cv.snapshot
        stale_reads = 0

        def stop_after_fault_exit(path, *args, **kwargs):
            nonlocal stale_reads
            if path == stale:
                stale_reads += 1
                if stale_reads == 2:
                    raise KeyboardInterrupt
            return read(path, *args, **kwargs)

        with patch.object(cv, "snapshot", stop_after_fault_exit):
            score, status, scored = self.synthetic_live_phase("score", label, self.score_inputs, self.session)
        self.assertEqual((status, scored["outcome"], scored["failed"]), (2, "failed", ["conversion-failed"]))
        self.assertEqual(scored["withheldAttempts"], ["conversion-timeout"])
        inputs = {"scoredRun": str(score), "scoredRunSha256": self.digest(score)}
        root, status, report = self.phase("review", label + "-review", inputs)
        _, _, attempts, coverage = cv.reopen_scored_subject(root, report, EXPECTATIONS)
        self.assertEqual((status, report["outcome"], coverage), (2, "failed", []))
        stopped = attempts["conversion-failed"]
        self.assertEqual((stopped["reason"], stopped["operatorStopped"], stopped["sessionBlocked"],
                          stopped["controlDetected"]), ("conversion_nonzero", True, False, False))
        self.assertTrue(cv.artifact_read(score, attempts["short-1"]["pageArtifacts"][0]["image"]))
        self.assertFalse(report.get("decisions"))

    def test_measured_child_failure_remains_failed_when_parent_case_closure_is_interrupted(self):
        record = cv.Journal.record

        def stop_before_closure(journal, name, data=None, restricted=None):
            if journal.phase == "score" and name == "attempt-closed" and data["attempt"] == "flowing-1":
                self.assertEqual(data["outcome"], "failed")
                raise KeyboardInterrupt
            return record(journal, name, data, restricted)

        def fail_flowing(render, path, profile, output, deadline):
            result = render(path, profile, output, deadline)
            if profile.parent.parent.name == "flowing-1":
                return result | {"issue": cv.Hold("synthetic_conversion_failure", "failed")}
            return result

        with patch.object(cv.Journal, "record", stop_before_closure):
            score, status, scored = self.synthetic_live_phase(
                "score", "unclosed-failed-child", self.score_inputs, self.session, render_override=fail_flowing)
        self.assertEqual((status, scored["outcome"], scored["failed"]), (2, "failed", ["flowing-1"]))
        self.assertEqual(scored["withheldAttempts"][0], "flowing-1")
        inputs = {"scoredRun": str(score), "scoredRunSha256": self.digest(score)}
        root, status, report = self.phase("review", "unclosed-failed-child-review", inputs)
        _, _, attempts, coverage = cv.reopen_scored_subject(root, report, EXPECTATIONS)
        self.assertEqual((status, report["outcome"], coverage), (2, "failed", []))
        self.assertEqual(attempts["flowing-1"]["reason"], "synthetic_conversion_failure")
        self.assertTrue(cv.artifact_read(score, attempts["short-1"]["pageArtifacts"][0]["image"]))
        self.assertFalse(report.get("decisions"))

    def test_score_stopped_before_candidate_observation_reopens_as_held(self):
        with patch.object(cv, "Windows", side_effect=cv.Hold("synthetic_candidate_unavailable")):
            score, status, scored = self.phase("score", "score-stopped-before-candidate", self.score_inputs)
        self.assertEqual((status, scored["outcome"], scored["stoppedStage"]), (2, "incomplete", "candidate"))
        root, status, report = self.phase("review", "early-score-intake",
                                          {"scoredRun": str(score), "scoredRunSha256": self.digest(score)})
        self.assertEqual((status, report["outcome"], report.get("scoreOutcome")), (2, "incomplete", "incomplete"))
        source, reopened, attempts, coverage = cv.reopen_scored_subject(root, report, EXPECTATIONS)
        self.assertEqual((source, reopened, attempts, coverage), (score, scored, {}, []))
        self.assertEqual(reopened["lastCompletedStage"], None)
        self.assertEqual(reopened["withheldAttempts"][0], "short-1")
        self.assertEqual(reopened["stoppedCase"], {"attempt": "short-1", "stage": "candidate", "held": True})
        self.assertFalse(report.get("decisions"))


if __name__ == "__main__":
    unittest.main()
