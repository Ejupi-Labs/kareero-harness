"""Measure retained synthetic CV rendering on an ordinary Windows ARM64 session."""

import argparse
from collections import Counter
from contextlib import ExitStack, contextmanager, nullcontext
import ctypes as C
from ctypes import wintypes as W
from dataclasses import dataclass
from datetime import datetime, timezone
import hashlib
import io
import json
import math
import os
from pathlib import Path
from queue import Empty, SimpleQueue
import re
import stat
import struct
import subprocess
import sys
import threading
from threading import Event, Thread
import time
import unicodedata
import uuid
import xml.etree.ElementTree as ET
import zipfile
import zlib


HERE = Path(__file__).resolve().parent
REPO = HERE.parents[1]
SPECIFICATION = "38e62fb0cd179f3e83aabd4d2c87f437fa3b0f98"
WRITER_MSI = "8ee2ef81ca4103d3eeb06ca9f4ef0b5cbb83357d21d14a449f767bfb29183158"
PDFIUM_WHEEL = "a20398367f188eb817be156bfd00077dcb5f8ad06c093849f3fa70b8087b4a87"
WRITER_VERSION = (26, 8, 3)
DECODER_VERSION = "5.15.2"
PDFIUM_MEMBER = "pypdfium2_raw/pdfium.dll"
APPROVAL_FIELDS = ("specification", "revision", "tree", "package", "manifest", "productVersion", "fixture")
APPROVAL_ROLES = ("lead-one", "lead-two", "architecture")
SPECIMENS = ("short", "flowing", "replacement")
FILENAME = "CV variant.docx"
PDF_NAME = "CV variant.pdf"
WRITER_TEST = "campaign::tests::generated_letter_uses_confirmed_sources_and_joins_the_original_cv_for_two_occupations"
READER_TEST = "campaign::tests::reopen_synthetic_retained_cv_by_saved_version"
# These are the SQLite leaves used by Reviews and DocumentStore in the cold fixture.
NATIVE_DATABASES = ("campaign-reviewed-materials.sqlite3", "career-documents.sqlite3")
PAGE_SIZE = (595.30, 841.90)
FRAME_INSET = 72.0
SCALE = 2
DEADLINE = 60
JOB_POLL_MS = 25
JOB_CLEANUP_SECONDS = 4
CONVERSION_TERMINATION_CODE = 124
FILETIME_EPOCH = 116444736000000000
MAX_PDF = 16 * 1024 * 1024
JOURNAL_LEAF = re.compile(r"([0-9]{3,})-([a-z-]+)\.json")
STAGES = (
    "candidate", "desktop", "source", "tools", "ready", "conversion", "fresh_pdf",
    "decoded", "page_checks", "fonts", "repeat", "review",
)
PAGE_CONTROLS = {
    "clip": ("short", 1, "accent"),
    "blank": ("flowing", 2, "page-two-start"),
    "extra": ("flowing", 3, "unexpected-page"),
    "missing-tail": ("flowing", 2, "final"),
    "reordered-tail": ("flowing", 2, "preceding"),
}
STAGE_CONTROLS = {
    "writer-unavailable": ("tools", "writer_unavailable"),
    "output-occupied": ("ready", "output_occupied"),
    "conversion-failed": ("conversion", "conversion_nonzero"),
    "conversion-timeout": ("conversion", "conversion_timeout"),
    "wrong-version": ("source", "requested_version_mismatch"),
}
SCORED_CASES = (
    ("short-1", "short", None), ("flowing-1", "flowing", None),
    ("wrong-version", "short", "wrong-version"), ("replacement-1", "replacement", None),
    ("replacement-2", "replacement", None), ("short-2", "short", None), ("flowing-2", "flowing", None),
    *((case, data[0], case) for case, data in PAGE_CONTROLS.items()),
    *((case, "short", case) for case in STAGE_CONTROLS if case != "wrong-version"),
)


class Hold(Exception):
    def __init__(self, reason, outcome="incomplete"):
        super().__init__(reason)
        self.reason = reason
        self.outcome = outcome


class NoConversionLaunch(Hold):
    """The launcher refused before reaching process creation."""

    def __init__(self, reason, *, reader_not_acquired=False, reader_release=None):
        super().__init__(reason)
        self.reader_not_acquired = reader_not_acquired
        self.reader_release = reader_release


def require(condition, reason, outcome="incomplete"):
    if not condition:
        raise Hold(reason, outcome)


def sha(data):
    return hashlib.sha256(data).hexdigest()


def json_bytes(data):
    return (json.dumps(data, ensure_ascii=False, sort_keys=True, indent=2, allow_nan=False) + "\n").encode()


def key(data):
    return sha(json_bytes(data))


def write_new(path, data):
    with path.open("xb") as file:
        sync_file(file, data)


def sync_file(file, data):
    if file.write(data) != len(data):
        raise OSError("short evidence write")
    file.flush()
    os.fsync(file.fileno())


def save_json(path, data):
    write_new(path, json_bytes(data))


def strict_json(data):
    def pairs(items):
        result = dict(items)
        require(len(result) == len(items), "duplicate_json_field")
        return result

    def invalid(_value):
        raise Hold("invalid_json_number")

    return json.loads(data, object_pairs_hook=pairs, parse_constant=invalid)


def hex_digest(value, length=64):
    require(isinstance(value, str) and re.fullmatch(r"[a-f0-9]{%d}" % length, value), "invalid_digest")
    return value


def normalized(data):
    return " ".join(unicodedata.normalize("NFC", data).split())


def boundary_lines(data):
    lines = [normalized(line) for line in data.splitlines() if normalized(line)]
    return [lines[0], lines[-1]] if lines else []


def regular_path(path):
    path = Path(path)
    require(path.is_absolute() and ".." not in path.parts, "absolute_local_path_required")
    require(os.name != "nt" or (len(path.drive) == 2 and path.drive[1] == ":" and
                               all(":" not in part for part in path.parts[1:])), "local_volume_required")
    for item in reversed((path, *path.parents)):
        info = item.lstat()
        require(not stat.S_ISLNK(info.st_mode) and not getattr(info, "st_file_attributes", 0) & 0x400,
                "reparse_or_symlink")
        require(item == path or stat.S_ISDIR(info.st_mode), "non_directory_parent")
    return path


def win_file_identity(handle):
    class FileId(C.Structure):
        _fields_ = [("volume", C.c_uint64), ("id", C.c_ubyte * 16)]

    identity = FileId()
    kernel = C.WinDLL("kernel32", use_last_error=True)
    api(kernel, "GetFileInformationByHandleEx", W.BOOL, W.HANDLE, C.c_int, C.c_void_p, W.DWORD)(
        handle, 18, C.byref(identity), C.sizeof(identity)
    ) or win_error()
    return [identity.volume, bytes(identity.id).hex()]


def file_identity(file):
    info = os.fstat(file.fileno())
    require(stat.S_ISREG(info.st_mode), "non_regular_file")
    if os.name == "nt":
        import msvcrt
        return win_file_identity(msvcrt.get_osfhandle(file.fileno()))
    return [info.st_dev, info.st_ino]


def win_error():
    raise C.WinError(C.get_last_error())


def api(dll, name, result, *arguments):
    function = getattr(dll, name)
    function.restype = result
    function.argtypes = arguments
    return function


def win_opened_path(kernel, handle, path):
    final = C.create_unicode_buffer(32768)
    count = api(kernel, "GetFinalPathNameByHandleW", W.DWORD, W.HANDLE, W.LPWSTR, W.DWORD, W.DWORD)(
        handle, final, len(final), 0)
    require(0 < count < len(final) and Path(final.value.removeprefix("\\\\?\\")) == path,
            "opened_file_path_mismatch", "failed")


@contextmanager
def win_path_handle(path, access, sharing, directory=False):
    kernel = C.WinDLL("kernel32", use_last_error=True)
    # Open the entry itself. Reject reparse points from the opened handle as well as by pathname.
    flags = 0x00200000 | (0x02000000 if directory else 0)
    handle = api(kernel, "CreateFileW", W.HANDLE, W.LPCWSTR, W.DWORD, W.DWORD, C.c_void_p,
                 W.DWORD, W.DWORD, W.HANDLE)(str(path), access, sharing, None, 3, flags, None)
    if handle in (None, C.c_void_p(-1).value):
        win_error()
    try:
        attributes = (W.DWORD * 2)()
        api(kernel, "GetFileInformationByHandleEx", W.BOOL, W.HANDLE, C.c_int, C.c_void_p, W.DWORD)(
            handle, 9, C.byref(attributes), C.sizeof(attributes)) or win_error()
        require(not attributes[0] & 0x400 and bool(attributes[0] & 0x10) == directory,
                "guarded_path_type_mismatch")
        win_opened_path(kernel, handle, path)
        yield handle
    finally:
        api(kernel, "CloseHandle", W.BOOL, W.HANDLE)(handle)


def directory_identity(path):
    regular_path(path)
    if os.name == "nt":
        with win_path_handle(path, 1, 3, directory=True) as handle:
            return win_file_identity(handle)
    info = path.stat()
    require(stat.S_ISDIR(info.st_mode), "native_store_directory_missing")
    return [info.st_dev, info.st_ino]


@dataclass
class Snapshot:
    data: bytes | None
    facts: dict

    @property
    def public(self):
        return {name: self.facts[name] for name in ("bytes", "sha256")}


def snapshot(path, limit, retain=True, opened=None, *, allow_empty=False):
    path = regular_path(path)
    with (path.open("rb") if opened is None else nullcontext(opened)) as file:
        file.seek(0)
        if os.name == "nt":
            import msvcrt

            kernel = C.WinDLL("kernel32", use_last_error=True)
            win_opened_path(kernel, msvcrt.get_osfhandle(file.fileno()), path)
        identity = file_identity(file)
        before = os.fstat(file.fileno())
        require((0 if allow_empty else 1) <= before.st_size <= limit, "file_size_out_of_bounds")
        digest = hashlib.sha256()
        buffer = bytearray() if retain else None
        remaining = before.st_size
        while remaining:
            chunk = file.read(min(remaining, 1024 * 1024))
            require(chunk, "file_short_read", "failed")
            digest.update(chunk)
            if buffer is not None:
                buffer.extend(chunk)
            remaining -= len(chunk)
        after = os.fstat(file.fileno())
        require(not file.read(1) and before.st_mtime_ns == after.st_mtime_ns and
                before.st_size == after.st_size, "file_changed_while_reading", "failed")
        regular_path(path)
        with path.open("rb") as reopened:
            require(file_identity(reopened) == identity, "file_identity_changed", "failed")
    return Snapshot(bytes(buffer) if buffer is not None else None, {
        "identity": identity, "bytes": before.st_size, "sha256": digest.hexdigest(),
        "createdNs": getattr(before, "st_birthtime_ns", before.st_ctime_ns),
        "modifiedNs": before.st_mtime_ns,
    })


@contextmanager
def writer_path_handles(path):
    with ExitStack() as owners:
        # Directory handles deny delete/rename; the file handle also denies writers.
        for parent in reversed(path.parents[:-1]):
            owners.enter_context(win_path_handle(parent, 1, 3, directory=True))
        yield owners.enter_context(win_path_handle(path, 0x80000000, 1))


@contextmanager
def writer_input_guard(path):
    require(os.name == "nt", "writer_input_guard_unavailable")
    import msvcrt

    with writer_path_handles(path) as handle:
        kernel = C.WinDLL("kernel32", use_last_error=True)
        current = api(kernel, "GetCurrentProcess", W.HANDLE)()
        duplicate = W.HANDLE()
        api(kernel, "DuplicateHandle", W.BOOL, W.HANDLE, W.HANDLE, W.HANDLE, C.POINTER(W.HANDLE),
            W.DWORD, W.BOOL, W.DWORD)(current, handle, current, C.byref(duplicate), 0, False, 2) or win_error()
        try:
            fd = msvcrt.open_osfhandle(duplicate.value, os.O_RDONLY | os.O_BINARY)
        except OSError:
            api(kernel, "CloseHandle", W.BOOL, W.HANDLE)(duplicate)
            raise
        with os.fdopen(fd, "rb") as file:
            yield file


def read_json(path):
    return strict_json(snapshot(path, 8 * 1024 * 1024).data)


def artifact(root, path, *, allow_empty=False):
    return {"path": path.relative_to(root).as_posix(),
            **snapshot(path, 1024**3, False, allow_empty=allow_empty).public}


def artifact_read(root, entry, limit=MAX_PDF, *, allow_empty=False):
    name = entry["path"]
    require(isinstance(name, str) and not name.startswith("/") and "\\" not in name
            and all(part not in ("", ".", "..") and ":" not in part for part in name.split("/")),
            "unsafe_artifact_reference")
    found = snapshot(root / name, limit, allow_empty=allow_empty)
    require(found.public == {"bytes": entry["bytes"], "sha256": entry["sha256"]},
            "artifact_digest_mismatch", "failed")
    return found.data


def write_journal_leaf(path, payload):
    # Publish a numbered leaf or an attempt receipt only after its complete bytes have been synced.
    pending = path.with_name(".pending-" + path.name)
    write_new(pending, payload)
    os.link(pending, path)
    pending.unlink()


class ScoreLeaf:
    """Track exclusive creation and confirmed sync of one score publication leaf."""

    def __init__(self, path, payload, conflict):
        self.path = path
        self.payload = payload
        self.conflict = conflict
        self.identity = None
        self.synced = False
        self.anchor = None

    def write(self):
        with self.path.open("xb") as file:
            # Keep the created object alive through recovery even if its directory entry is removed.
            self.anchor = os.dup(file.fileno())
            self.identity = file_identity(file)
            sync_file(file, self.payload)
            self.synced = True

    def confirm(self, *, append_partial=False):
        existing = snapshot(self.path, len(self.payload), allow_empty=True)
        require(self.anchor is not None and self.identity == existing.facts["identity"] and
                self.payload.startswith(existing.data) and (append_partial or existing.data == self.payload),
                self.conflict, "failed")
        if not self.synced:
            # Retry a refused sync on the same file. Only a result prefix can be extended.
            with self.path.open("r+b") as file:
                require(file_identity(file) == self.identity and
                        file.read(len(self.payload) + 1) == existing.data, self.conflict, "failed")
                sync_file(file, self.payload[len(existing.data):])
                self.synced = True
            confirmed = snapshot(self.path, len(self.payload))
            require(confirmed.facts["identity"] == self.identity and confirmed.data == self.payload,
                    self.conflict, "failed")
        else:
            require(existing.data == self.payload, self.conflict, "failed")

    def confirm_publication(self, path):
        found = snapshot(path, len(self.payload))
        require(found.facts["identity"] == self.identity and found.data == self.payload,
                self.conflict, "failed")

    def close(self):
        if self.anchor is not None:
            os.close(self.anchor)


class Journal:
    def __init__(self, root, binding):
        self.root = root
        self.phase = binding.get("phase")
        self.attempt_receipt = "attempt" in binding
        root.mkdir()
        (root / "restricted").mkdir()
        self.records = []
        self.progress = {}
        self.failed_reason = None
        self.session_blocked = False
        self.interrupted = False
        self.score_publication = None
        self.score_result_leaf = None
        self.journal_write_unproved = False
        self.record("opened", binding)

    @property
    def observations(self):
        return [observation for _, observation in self.records]

    @property
    def stages(self):
        return completed_events(self.observations)

    @property
    def stage(self):
        return next((row["facts"]["stage"] for _, row in reversed(self.records)
                     if row["event"] in ("began", "completed")), None)

    def record(self, name, data=None, restricted=None):
        require(not self.journal_write_unproved, "journal_write_unproved")
        count = len(self.records) + 1
        leaf = f"{count:03}-{name}.json"
        private = None
        if restricted is not None:
            private_path = self.root / "restricted" / leaf
            private_payload = json_bytes(restricted)
            write_journal_leaf(private_path, private_payload)
            private = artifact(self.root, private_path)
            require(private["bytes"] == len(private_payload) and private["sha256"] == sha(private_payload),
                    "restricted_journal_write_changed", "failed")
        path = self.root / leaf
        observation = {"event": name, "facts": data or {}}
        payload = json_bytes(observation)
        entry = {"path": leaf, "bytes": len(payload), "sha256": sha(payload)}
        if private is not None:
            entry["restrictedSha256"] = private["sha256"]
        expected = {field: entry[field] for field in ("path", "bytes", "sha256")}
        terminal = ScoreLeaf(path, payload, "score_close_unproved") if name == "score-closed" else None
        written = False
        try:
            if terminal:
                terminal.write()
            else:
                write_journal_leaf(path, payload)
            written = True
            require(artifact(self.root, path) == expected, "journal_event_write_changed", "failed")
            if terminal:
                terminal.confirm()
            self.records.append((entry, observation))
        except (Hold, OSError, KeyboardInterrupt) as error:
            if len(self.records) < count:
                # Fallback can only write at this ordinal if the original leaf is proved absent.
                self.journal_write_unproved = True
                regular_path(self.root)
                try:
                    mode = path.lstat().st_mode
                except FileNotFoundError:
                    if (not written and not (terminal and terminal.anchor is not None) and
                            not isinstance(error, FileExistsError)):
                        self.journal_write_unproved = False
                else:
                    if terminal:
                        terminal.confirm()
                    if (stat.S_ISREG(mode) and not isinstance(error, FileExistsError) and
                            (terminal or snapshot(path, len(payload), allow_empty=True).data == payload)):
                        self.records.append((entry, observation))
                        self.journal_write_unproved = False
            raise
        finally:
            if terminal:
                terminal.close()

    def begin(self, name):
        self.record("began", {"stage": name})

    def complete(self, name, data=None, restricted=None):
        self.record("completed", {"stage": name, "observation": data or {}}, restricted)

    def finish(self, outcome, reason, **facts):
        if self.phase == "score":
            require(not self.journal_write_unproved, "journal_write_unproved")
            completed = {row["stage"]: row["observation"] for row in event_facts(self.observations, "completed")}
            if "tools" in completed:
                facts.setdefault("fontConfiguration", completed["tools"]["fontConfiguration"])
            bound = event_facts(self.observations, "run-bound")
            if bound:
                facts.setdefault("run", bound[0]["id"])
            progress = score_progress(self.root, self.observations, facts.get("fontConfiguration"), self.stage)
            if "attempts" not in facts and not progress["attempts"]:
                del progress["attempts"]
            facts.update(progress)
            if progress["failed"]:
                outcome = "failed"
        stages = self.stages
        report = {"outcome": outcome, "reason": reason, "stoppedStage": self.stage,
                  "lastCompletedStage": stages[-1] if stages else None,
                  "completed": stages, "unobserved": [s for s in STAGES if s not in stages],
                  "unqualifiedScope": [] if outcome == "qualified" else
                  ["Windows ARM64 retained CV rendering"], **facts}
        if self.phase in ("freeze", "review"):
            self.record("review-closed", {"resultSha256": key(report),
                                          "historySha256": key([entry for entry, _ in self.records])})
        if self.phase == "score":
            closing = {"result": score_close_facts(report), "resultSha256": key(report),
                       "historySha256": key([entry for entry, _ in self.records])}
            self.score_publication = report, closing
            try:
                self.record("score-closed", closing)
                return self.publish_score_result()
            except (Hold, OSError, KeyboardInterrupt):
                if self.observations[-1]["event"] != "score-closed":
                    raise
                return self.publish_score_result(recovering=True)
            finally:
                if self.score_result_leaf is not None:
                    self.score_result_leaf.close()
        report["journal"] = [entry for entry, _ in self.records]
        path = self.root / "result.json"
        if self.attempt_receipt:
            write_journal_leaf(path, json_bytes(report))
        else:
            save_json(path, report)
        return report

    def publish_score_result(self, *, recovering=False):
        report, closing = self.score_publication
        require(not self.journal_write_unproved and
                self.observations[-1] == {"event": "score-closed", "facts": closing},
                "score_close_unproved")
        report = report | {"journal": [entry for entry, _ in self.records]}
        path = self.root / "result.json"
        if recovering:
            read_numbered_journal(self.root, report["journal"])
        if self.score_result_leaf is None:
            self.score_result_leaf = ScoreLeaf(path.with_name(".pending-" + path.name), json_bytes(report),
                                              "score_result_publication_conflict")
        leaf = self.score_result_leaf
        # Retain the exclusive file's anchor through both publication attempts.
        try:
            leaf.confirm_publication(path)
        except FileNotFoundError:
            regular_path(path.parent)
            if leaf.anchor is None:
                require(not os.path.lexists(leaf.path), leaf.conflict, "failed")
                leaf.write()
            leaf.confirm(append_partial=True)
            try:
                os.link(leaf.path, path)
            except FileExistsError:
                raise Hold(leaf.conflict, "failed") from None
            leaf.confirm_publication(path)
        require(leaf.synced, leaf.conflict, "failed")
        try:
            leaf.confirm()
        except FileNotFoundError:
            # Only the pending name may be absent after a proved final readback.
            regular_path(path.parent)
        else:
            leaf.path.unlink()
        return report


def docx_source(data):
    ns = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"
    with zipfile.ZipFile(io.BytesIO(data)) as archive:
        require(set(archive.namelist()) == {
            "[Content_Types].xml", "_rels/.rels", "word/document.xml",
            "word/styles.xml", "word/_rels/document.xml.rels",
        } and len(archive.infolist()) == 5, "unexpected_docx_members", "failed")
        require(all(item.file_size <= 512 * 1024 for item in archive.infolist()),
                "unexpected_docx_member_size", "failed")
        body = ET.fromstring(archive.read("word/document.xml")).find(ns + "body")
        require(body is not None and all(item.tag in (ns + "p", ns + "sectPr") for item in body),
                "unexpected_docx_structure", "failed")
        paragraphs = ["".join(node.text or "" for node in p.iter(ns + "t"))
                      for p in body.findall(ns + "p")]
        require(not any(node.tag in {ns + name for name in ("drawing", "object", "br", "pageBreakBefore")}
                        for node in body.iter()), "unsupported_docx_content", "failed")
        section = body.find(ns + "sectPr")
        size = section.find(ns + "pgSz")
        margin = section.find(ns + "pgMar")
        require(tuple(int(size.attrib[ns + a]) / 20 for a in ("w", "h")) == PAGE_SIZE and
                all(int(margin.attrib[ns + a]) / 20 == FRAME_INSET for a in ("top", "left", "bottom", "right")),
                "docx_frame_mismatch", "failed")
    return paragraphs


def witness_binding(row, name, fixture, expected, goal):
    require(set(row) == {"specimen", "goal", "operation", "fileVersionId", "filename", "format",
                         "byteCount", "sha256", "paragraphs"}, "invalid_native_receipt")
    require(row["specimen"] == name and row["goal"] == goal and row["filename"] == FILENAME and
            row["format"] == "docx" and type(row["byteCount"]) is int and
            0 < row["byteCount"] <= 512 * 1024 and row["paragraphs"] == expected,
            "native_receipt_mismatch", "failed")
    for value in (goal, row["fileVersionId"], row["operation"]["operationId"]):
        require(str(uuid.UUID(value)) == value and uuid.UUID(value).version == 4, "invalid_native_identity")
    require(set(row["operation"]) == {"operationId", "reviewDigest"}, "invalid_native_operation")
    hex_digest(row["sha256"])
    hex_digest(row["operation"]["reviewDigest"])
    return {**row, "fixture": fixture}


def native_databases(store):
    observed = {}
    for leaf in NATIVE_DATABASES:
        require(not any(os.path.lexists(store / (leaf + suffix)) for suffix in ("-wal", "-shm", "-journal")),
                "native_database_sidecar_present", "failed")
        opened = snapshot(store / leaf, 1024**3, False)
        observed[leaf] = opened.public | {"identity": opened.facts["identity"]}
    return observed


@contextmanager
def native_store_handles(store):
    with ExitStack() as owners:
        for directory in reversed((store, *store.parents[:-1])):
            owners.enter_context(win_path_handle(directory, 1, 3, directory=True))
        # A data-read open participates in share checks. Allow SQLite reads and
        # writes, but deny delete access through the entire cold child read.
        yield {leaf: win_file_identity(owners.enter_context(win_path_handle(store / leaf, 0x80000000, 3)))
               for leaf in NATIVE_DATABASES}


class NativeStore:
    def __init__(self, root, executable, fixture, expectations):
        self.root = root
        self.executable = executable
        self.fixture = fixture
        self.expectations = expectations
        self.bindings = None
        self.saved_path = root / "save.json"
        self.env = {name: value for name, value in os.environ.items()
                    if not name.startswith(("KAREERO_MATERIALS_", "KAREERO_RETAINED_CV_",
                                            "KAREERO_SYNTHETIC_MATERIALS_"))}

    def run_fixture(self, test, log, **settings):
        require(snapshot(self.executable, 1024**3, False).public == self.fixture["executable"],
                "fixture_executable_changed", "failed")
        temp = log.parent / "temporary"
        temp.mkdir()
        with log.open("xb") as output:
            result = subprocess.run([self.executable, "--exact", test, "--nocapture"],
                                    env=self.env | {k: str(v) for k, v in settings.items()} |
                                    {name: str(temp) for name in ("TMP", "TEMP", "TMPDIR")},
                                    cwd=self.root, stdout=output, stderr=subprocess.STDOUT, timeout=60)
        require(result.returncode == 0 and b"1 passed" in snapshot(log, 1024**2).data,
                "native_fixture_failed", "failed")

    def initialize(self, initialize_new):
        if initialize_new:
            self.root.mkdir()
            (self.root / "store").mkdir()
            goal = str(uuid.uuid4())
            self.run_fixture(WRITER_TEST, self.root / "writer.log", KAREERO_MATERIALS_PREP_ROOT=self.root / "store",
                             KAREERO_MATERIALS_PREP_GOAL=goal, KAREERO_RETAINED_CV_SAVE_WITNESS=self.saved_path)
            save_json(self.root / "fixture.json", {"identity": self.fixture, "goal": goal,
                                                   "nativeSave": snapshot(self.saved_path, 65536).public,
                                                   "databases": native_databases(self.root / "store")})
        custody = read_json(self.root / "fixture.json")
        saved = snapshot(self.saved_path, 65536)
        require(custody["identity"] == self.fixture and custody["nativeSave"] == saved.public,
                "native_store_identity_mismatch", "failed")
        self.save_identity = saved.facts
        self.store_identity = directory_identity(self.root / "store")
        self.databases = custody["databases"]
        require(native_databases(self.root / "store") == self.databases, "native_backing_files_changed", "failed")
        rows = strict_json(saved.data)
        require([row["specimen"] for row in rows] == list(SPECIMENS), "native_specimens_missing")
        self.bindings = {name: witness_binding(row, name, self.fixture, self.expectations[name]["ledger"],
                                               custody["goal"])
                         for name, row in zip(SPECIMENS, rows, strict=True)}
        require(len({b["fileVersionId"] for b in self.bindings.values()}) == 3 and
                len({b["sha256"] for b in self.bindings.values()}) == 3, "native_versions_conflict", "failed")

    def reopen(self, name, root):
        require(snapshot(self.saved_path, 65536).facts == self.save_identity, "native_save_changed", "failed")
        root.mkdir()
        binding = self.bindings[name]
        store = self.root / "store"
        with (native_store_handles(store) if os.name == "nt" else nullcontext()) as held:
            require(held is None or held == {leaf: entry["identity"] for leaf, entry in self.databases.items()},
                    "native_backing_files_changed_before_read", "failed")
            require(directory_identity(store) == self.store_identity, "native_store_identity_mismatch", "failed")
            require(native_databases(store) == self.databases, "native_backing_files_changed_before_read", "failed")
            self.run_fixture(READER_TEST, root / "reader.log", KAREERO_RETAINED_CV_READ_ROOT=store,
                             KAREERO_MATERIALS_PREP_GOAL=binding["goal"], KAREERO_RETAINED_CV_SAVE_WITNESS=self.saved_path,
                             KAREERO_RETAINED_CV_READ_OUTPUT=root, KAREERO_RETAINED_CV_READ_SPECIMEN=name)
            require(directory_identity(store) == self.store_identity and
                    snapshot(self.saved_path, 65536).facts == self.save_identity, "native_store_changed", "failed")
            require(native_databases(store) == self.databases, "native_backing_files_changed_after_read", "failed")
        cold = witness_binding(read_json(root / "cold-read.json"), name, self.fixture,
                               self.expectations[name]["ledger"], binding["goal"])
        require(cold == binding, "cold_receipt_mismatch", "failed")
        path = root / FILENAME
        read = snapshot(path, 512 * 1024)
        verify_source(read, binding)
        require(docx_source(read.data) == binding["paragraphs"], "docx_review_mismatch", "failed")
        return path, read


def verify_source(opened, intended):
    require(opened.public == {"bytes": intended["byteCount"], "sha256": intended["sha256"]},
            "requested_version_mismatch", "failed")


def native_readback(root, path):
    return {"readback": artifact(root, path), "receipt": artifact(root, path.parent / "cold-read.json")}


def native_context(original, store, session, readbacks):
    return {"session": session, "storeIdentity": store.store_identity, "saveIdentity": store.save_identity,
            "databases": store.databases, "fixture": artifact(original, store.root / "fixture.json"),
            "readbacks": readbacks}


def read_native_context(original, result, expectations, session=None):
    context = strict_json(artifact_read(original, result["nativeContext"]))
    if session is not None:
        require(session == context["session"], "original_ordinary_logon_changed")
    native = original / "restricted" / "native"
    saved = snapshot(native / "save.json", 65536)
    require(context["storeIdentity"] == directory_identity(native / "store") and
            context["saveIdentity"] == saved.facts, "original_native_store_changed", "failed")
    fixture = strict_json(artifact_read(original, context["fixture"], 65536))
    require(fixture["identity"] == result["candidate"]["fixture"] and fixture["nativeSave"] == saved.public,
            "native_store_identity_mismatch", "failed")
    require(context["databases"] == fixture["databases"] == native_databases(native / "store"),
            "original_native_backing_files_changed", "failed")
    rows = strict_json(saved.data)
    require([row["specimen"] for row in rows] == list(SPECIMENS) and
            set(context["readbacks"]) == set(SPECIMENS), "original_native_versions_incomplete")
    bindings = {}
    for row in rows:
        name = row["specimen"]
        binding = witness_binding(row, name, fixture["identity"], expectations[name]["ledger"], fixture["goal"])
        files = context["readbacks"][name]
        require(strict_json(artifact_read(original, files["receipt"], 65536)) == row,
                "original_native_receipt_changed", "failed")
        data = artifact_read(original, files["readback"], 512 * 1024)
        require(len(data) == binding["byteCount"] and sha(data) == binding["sha256"] and
                docx_source(data) == binding["paragraphs"], "original_native_readback_changed", "failed")
        bindings[name] = binding
    return context, bindings


def bounded_inflate(content, maximum=MAX_PDF):
    decoder = zlib.decompressobj()
    decoded = decoder.decompress(content, maximum + 1)
    require(decoder.eof and not decoder.unused_data and len(decoded) <= maximum, "unsupported_pdf_stream")
    return decoded


class ClassicPdf:
    """Bounded structural edits for the plain, classic-xref Writer specimens."""

    def __init__(self, data):
        require(data.startswith(b"%PDF-"), "pdf_header_missing", "failed")
        end = re.search(rb"startxref\s+(\d+)\s+%%EOF\s*$", data)
        require(end, "pdf_cross_reference_missing", "failed")
        self.data = data
        self.start = int(end[1])
        self.offsets = {}
        self.trailer = None
        seen = set()
        offset = self.start
        while offset is not None:
            require(0 < offset < len(data) and offset not in seen and len(seen) < 8,
                    "invalid_pdf_cross_reference", "failed")
            seen.add(offset)
            listing = io.BytesIO(data[offset:])
            require(listing.readline().strip() == b"xref", "unsupported_pdf_cross_reference")
            line = listing.readline().strip()
            while line != b"trailer":
                if line.startswith(b"trailer"):
                    listing = io.BytesIO(line[len(b"trailer"):] + b"\n" + listing.read())
                    break
                subsection = re.fullmatch(rb"(\d+)\s+(\d+)", line)
                require(subsection, "invalid_pdf_cross_reference", "failed")
                first, count = map(int, subsection.groups())
                require(count <= 20000, "pdf_object_limit")
                for number in range(first, first + count):
                    row = re.fullmatch(rb"(\d{10})\s+(\d{5})\s+([nf])", listing.readline().strip())
                    require(row, "invalid_pdf_cross_reference", "failed")
                    self.offsets.setdefault(number, int(row[1]) if row[3] == b"n" and row[2] == b"00000" else None)
                line = listing.readline().strip()
            trailer = re.match(rb"\s*<<(.*?)>>", listing.read(8192), re.S)
            require(trailer, "unsupported_pdf_trailer")
            require(not re.search(rb"/(?:Encrypt|XRefStm)\b", trailer[1]), "unsupported_pdf_trailer")
            if self.trailer is None:
                self.trailer = trailer[1]
            previous = re.search(rb"/Prev\s+(\d+)", trailer[1])
            offset = int(previous[1]) if previous else None

        self.catalog = self.ref(self.trailer, b"Root")
        self.tree = self.ref(self.object(self.catalog), b"Pages")
        self.pages = []
        self.parents = {}
        self.walk(self.tree, None, set())
        require(0 < len(self.pages) <= 8, "pdf_page_limit", "failed")

    @staticmethod
    def ref(body, name):
        match = re.search(rb"/" + name + rb"\s+(\d+)\s+0\s+R\b", body)
        require(match, "unsupported_pdf_reference")
        return int(match[1])

    def object(self, number, ancestors=()):
        require(number not in ancestors and len(ancestors) < 4, "cyclic_pdf_object")
        offset = self.offsets.get(number)
        require(offset is not None and 0 < offset < len(self.data), "missing_pdf_object")
        head = re.match(rb"%d\s+0\s+obj\s*" % number, self.data[offset:])
        require(head, "pdf_object_identity_mismatch", "failed")
        body = self.data[offset + head.end():]
        # Stream data can contain PDF keywords. Separate by the declared length.
        token = re.search(rb"\b(?:endobj|stream\r?\n)", body)
        require(token, "missing_pdf_object_end")
        if token[0] == b"endobj":
            return body[:token.start()].strip()
        length = re.search(rb"/Length\s+(\d+)(?:\s+0\s+R\b)?", body[:token.start()])
        require(length, "unsupported_pdf_stream_length")
        count = int(length[1])
        if length[0].endswith(b"R"):
            count = int(self.object(count, (*ancestors, number)))
        end = token.end() + count
        require(0 <= count <= MAX_PDF and re.match(rb"\s*endstream\s*endobj\b", body[end:]),
                "invalid_pdf_stream_length")
        return body[:end]

    def walk(self, number, parent, seen):
        require(number not in seen and len(seen) < 24, "invalid_pdf_page_tree")
        seen.add(number)
        body = self.object(number)
        self.parents[number] = parent
        if re.search(rb"/Type\s*/Page\b", body):
            self.pages.append(number)
            return
        array = re.search(rb"/Kids\s*\[([^\]]*)\]", body)
        require(array and re.fullmatch(rb"(?:\s*\d+\s+0\s+R)*\s*", array[1]), "unsupported_pdf_page_tree")
        for child in re.findall(rb"(\d+)\s+0\s+R", array[1]):
            self.walk(int(child), number, seen)

    def user_unit(self, page):
        # UserUnit is a page entry. Reject inherited or ambiguous variants as well.
        units = []
        while page is not None:
            body = self.object(page)
            if re.search(rb"/UserUnit\b", body):
                matches = re.findall(rb"/UserUnit\s+([0-9.]+)(?=\s*(?:/|>>))", body)
                require(len(matches) == 1, "unresolved_pdf_user_unit")
                units.append(float(matches[0]))
            page = self.parents[page]
        require(len(units) <= 1, "ambiguous_pdf_user_unit")
        return units[0] if units else 1.0

    def media_box(self, page):
        while page is not None:
            body = self.object(page)
            box = re.search(rb"/MediaBox\s*\[([^\]]+)\]", body)
            if box:
                coordinates = list(map(float, box[1].split()))
                require(len(coordinates) == 4, "invalid_pdf_media_box", "failed")
                return coordinates
            require(not re.search(rb"/MediaBox\b", body), "unresolved_pdf_media_box")
            page = self.parents[page]
        raise Hold("pdf_media_box_missing", "failed")

    def stream(self, number):
        body = self.object(number)
        head = re.search(rb"\bstream\r?\n", body)
        require(head, "pdf_page_stream_missing")
        header, content = body[:head.start()], body[head.end():]
        if re.search(rb"/Filter\s*/FlateDecode\b", header) and b"/DecodeParms" not in header:
            return bounded_inflate(content)
        require(b"/Filter" not in header, "unsupported_pdf_stream_filter")
        return content

    def update(self, objects):
        size = max((*self.offsets, *objects)) + 1
        data = bytearray(self.data + b"\n")
        offsets = {}
        for number, body in sorted(objects.items()):
            offsets[number] = len(data)
            data.extend(b"%d 0 obj\n" % number + body + b"\nendobj\n")
        start = len(data)
        data.extend(b"xref\n")
        for number, offset in offsets.items():
            data.extend(b"%d 1\n%010d 00000 n \n" % (number, offset))
        data.extend(b"trailer\n<< /Size %d /Root %d 0 R /Prev %d >>\nstartxref\n%d\n%%%%EOF\n"
                    % (size, self.catalog, self.start, start))
        return bytes(data)


def pdf_stream(content):
    return b"<< /Length %d >>\nstream\n" % len(content) + content + b"\nendstream"


def tail_block(content, box, geometry):
    left, top, right, bottom = box
    origin_x, _, _, top_y = geometry["media"]
    matches = []
    for block in re.finditer(rb"(?<!\S)BT\s.*?(?<!\S)ET(?!\S)", content, re.S):
        positions = re.findall(rb"([-\d.]+)\s+([-\d.]+)\s+(?:Td|Tm)\b", block[0])
        if len(positions) == 1:
            x, y = map(float, positions[0])
            if left - 1 <= x - origin_x <= right and top <= top_y - y <= bottom + 1:
                matches.append((block, y))
    require(len(matches) == 1, "unresolved_tail_text_block")
    return matches[0]


def derivative(clean, case, geometry, regions):
    pdf = ClassicPdf(clean)
    new = max(pdf.offsets) + 1
    page = pdf.pages[0 if case == "clip" else 1]
    page_body = pdf.object(page)
    if case == "extra":
        require(pdf.parents[page] == pdf.tree and len(pdf.pages) == 2, "unsupported_extra_page_tree")
        tree = pdf.object(pdf.tree)
        tree, kids = re.subn(rb"(/Kids\s*\[[^\]]*)(\])", rb"\g<1> %d 0 R \2" % new, tree)
        tree, count = re.subn(rb"/Count\s+2\b", b"/Count 3", tree)
        require(kids == count == 1, "unsupported_extra_page_tree")
        return pdf.update({pdf.tree: tree, new: page_body})

    content_id = pdf.ref(page_body, b"Contents")
    content = pdf.stream(content_id)
    if case == "blank":
        replacement = b""
    elif case == "clip":
        left, top, right, bottom = regions["clip-interior"]["rect"]
        x0, y0, x1, y1 = geometry["media"]
        # Subtract the small interior rectangle from the visible page using even-odd clipping.
        replacement = (b"q\n%.6f %.6f %.6f %.6f re\n%.6f %.6f %.6f %.6f re\nW* n\n" %
                       (x0, y0, x1 - x0, y1 - y0, x0 + left, y1 - bottom, right - left, bottom - top)
                       + content + b"\nQ")
    else:
        final, final_y = tail_block(content, regions["final"]["rect"], geometry)
        if case == "missing-tail":
            replacement = content[:final.start()] + content[final.end():]
        else:
            preceding, preceding_y = tail_block(content, regions["preceding"]["rect"], geometry)
            require(preceding.end() < final.start() and preceding_y > final_y, "unresolved_tail_order")

            def translated(block, delta):
                return b"q\n1 0 0 1 0 %.6f cm\n" % delta + block[0] + b"\nQ"

            replacement = (content[:preceding.start()] + translated(final, preceding_y - final_y) +
                           content[preceding.end():final.start()] + translated(preceding, final_y - preceding_y) +
                           content[final.end():])
    # Other pages may share a stream. Allocate a new one and replace only this page's reference.
    page_body, replaced = re.subn(rb"(/Contents\s+)\d+\s+0\s+R\b", rb"\g<1>%d 0 R" % new, page_body)
    require(replaced == 1, "unsupported_page_contents")
    return pdf.update({page: page_body, new: pdf_stream(replacement)})


@dataclass
class Page:
    geometry: dict
    text: str
    rgb: bytes
    fonts: list

    @property
    def extent(self):
        return tuple(self.geometry["raster"])

    @property
    def pixel_digest(self):
        return sha(self.rgb)


def page_geometry(media, crop, rotate, unit):
    x0, y0, x1, y1 = media
    width, height = x1 - x0, y1 - y0
    require(all(math.isfinite(a) for a in (*media, *crop, unit)) and 0 < width <= 900 and 0 < height <= 1100,
            "unusable_page_geometry", "failed")
    return {"media": list(media), "crop": list(crop), "rotation": rotate, "userUnit": unit,
            "points": [width, height], "raster": [math.ceil(width * SCALE), math.ceil(height * SCALE)],
            "dpi": 72 * SCALE, "background": "ffffff", "rasterOptions": ["no-native-text"],
            "transform": [SCALE, 0, 0, -SCALE, -x0 * SCALE, y1 * SCALE],
            "frame": [FRAME_INSET, FRAME_INSET, width - FRAME_INSET, height - FRAME_INSET]}


def geometry_matches(geometry):
    width, height = geometry["points"]
    return (geometry["rotation"] == 0 and geometry["userUnit"] == 1 and width < height
            and all(abs(got - target) <= 1 for got, target in zip((width, height), PAGE_SIZE))
            and all(abs(a - b) <= 0.5 for a, b in zip(geometry["media"], geometry["crop"])))


def png(rgb, width, height):
    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data))

    stride = width * 3
    rows = b"".join(b"\0" + rgb[offset:offset + stride] for offset in range(0, len(rgb), stride))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0)) +
            chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))


def read_png(data, width, height):
    require(data.startswith(b"\x89PNG\r\n\x1a\n"), "invalid_reference_png")
    chunks = []
    pos = 8
    for expected in (b"IHDR", b"IDAT", b"IEND"):
        require(pos + 12 <= len(data), "invalid_reference_png")
        size = struct.unpack_from(">I", data, pos)[0]
        chunk = data[pos + 4:pos + 8 + size]
        pos += size + 8
        require(pos + 4 <= len(data) and chunk[:4] == expected and
                zlib.crc32(chunk) == struct.unpack_from(">I", data, pos)[0], "invalid_reference_png")
        chunks.append(chunk[4:])
        pos += 4
    require(pos == len(data) and not chunks[2] and
            chunks[0] == struct.pack(">IIBBBBB", width, height, 8, 2, 0, 0, 0), "invalid_reference_png")
    stride = width * 3 + 1
    pixels = bounded_inflate(chunks[1], stride * height)
    require(len(pixels) == stride * height and not any(pixels[::stride]), "invalid_reference_pixels")
    return b"".join(pixels[i + 1:i + stride] for i in range(0, len(pixels), stride))


def ink_mask(page):
    width, height = page.extent
    require(len(page.rgb) == width * height * 3, "invalid_raster_size", "failed")
    # Most of the page is white. Check the white span cheaply before the fixed luminance rule.
    mask = bytearray(width * height)
    for match in re.finditer(rb"(?:[^\xff]..|\xff[^\xff].|\xff\xff[^\xff])|(?:\xff\xff\xff)+", page.rgb, re.S):
        if match[0][0:3] != b"\xff\xff\xff":
            r, g, b = match[0]
            mask[match.start() // 3] = 2126 * r + 7152 * g + 722 * b < 2240000
    return bytes(mask)


def centers(rect, width, height):
    left, top, right, bottom = rect
    x0, x1 = (max(0, min(width, math.ceil(edge * SCALE - 0.5))) for edge in (left, right))
    y0, y1 = (max(0, min(height, math.ceil(edge * SCALE - 0.5))) for edge in (top, bottom))
    return x0, y0, x1, y1


def mask_stats(mask, width, height, rect=None):
    if rect is None:
        rect = (0, 0, width / SCALE, height / SCALE)
    x0, y0, x1, y1 = centers(rect, width, height)
    bounds = [width, height, -1, -1]
    count = 0
    rows = []
    for y in range(y0, y1):
        row = mask[y * width + x0:y * width + x1]
        rows.append(row)
        nonzero = row.count(1)
        if nonzero:
            bounds[0] = min(bounds[0], x0 + row.index(1))
            bounds[1] = min(bounds[1], y)
            bounds[2] = max(bounds[2], x0 + row.rindex(1))
            bounds[3] = y
            count += nonzero
    return {"pixels": count, "inkCenters": [(p + .5) / SCALE for p in bounds] if count else None,
            "rasterCrop": [x0, y0, x1, y1]}, b"".join(rows)


def frame_stats(mask, page):
    width, height = page.extent
    left, top, right, bottom = page.geometry["frame"]
    w, h = (n / SCALE for n in page.extent)
    outer = {"left": (0, 0, left, h), "top": (0, 0, w, top),
             "right": (right, 0, w, h), "bottom": (0, bottom, w, h)}
    ink, _ = mask_stats(mask, width, height)
    bands = {}
    for i, (name, rect) in enumerate(outer.items()):
        stats, _ = mask_stats(mask, width, height, rect)
        extent = stats["inkCenters"]
        stats["intrusion"] = 0 if extent is None else abs(page.geometry["frame"][i] - extent[i])
        bands[name] = stats
    strips = {"left-edge": (left - 12, 0, left + 12, h), "top-edge": (0, top - 12, w, top + 12),
              "right-edge": (right - 12, 0, right + 12, h), "bottom-edge": (0, bottom - 12, w, bottom + 12)}
    return {"ink": ink, "outerBands": bands, "matches": all(v["intrusion"] <= .50 for v in bands.values())}, strips


def compare_pages(pages, expected, regions, references=None):
    evidence, failures = [], []
    if len(pages) < len(expected):
        failures.append({"page": len(pages) + 1, "check": "missing-page"})
    for index, page in enumerate(pages):
        width, height = page.extent
        number = index + 1
        mask = ink_mask(page)
        frame, strips = frame_stats(mask, page)
        text, lines = normalized(page.text), boundary_lines(page.text)
        row = {"page": number, "geometry": page.geometry, "frame": frame, "text": text,
               "boundaryLines": lines, "pixelSha256": page.pixel_digest, "regions": {}}

        def check(ok, name, **details):
            if not ok:
                failures.append({"page": number, "check": name, **details})

        check(geometry_matches(page.geometry), "geometry")
        check(frame["matches"], "frame")
        check(bool(frame["ink"]["pixels"] and text), "blank-page", ink=frame["ink"]["pixels"], text=text)
        if index < len(expected):
            target = expected[index]
            check(text == target["text"], "ordered-text", expected=target["text"], observed=text)
            check(lines == target["lines"], "boundary-lines", expected=target["lines"], observed=lines)
        else:
            check(False, "unexpected-page")

        reference = references[index] if references is not None and index < len(references) else None
        ref_mask = ink_mask(reference) if reference else None
        if reference:
            check(reference.geometry == page.geometry, "reference-geometry")
        for name, rect in (strips | {n: v["rect"] for n, v in regions.get(number, {}).items()}).items():
            stats, bits = mask_stats(mask, width, height, rect)
            row["regions"][name] = {"rect": list(rect), "observed": stats}
            if name not in strips:
                check(stats["pixels"] > 0, "empty-landmark", landmark=name, rect=list(rect))
            if reference:
                ref_stats, ref_bits = mask_stats(ref_mask, *reference.extent, rect)
                changed = (sum(a != b for a, b in zip(bits, ref_bits, strict=True))
                           if stats["rasterCrop"] == ref_stats["rasterCrop"] else None)
                row["regions"][name].update(expected=ref_stats, changedPixels=changed)
                check(changed == 0, "region-mask", landmark=name, rect=list(rect), changedPixels=changed)
        evidence.append(row)
    return {"pages": evidence, "wholeText": "\f".join(row["text"] for row in evidence),
            "failures": failures}


def compare_repeat(first, second):
    fields = ("geometry", "text", "boundaryLines", "frame", "regions", "pixelSha256")
    changes = []
    for index, (left, right) in enumerate(zip(first["pages"], second["pages"]), 1):
        changes.extend({"page": index, "check": field} for field in fields if left[field] != right[field])
    if not first["pages"] or len(first["pages"]) != len(second["pages"]):
        changes.append({"check": "page-count"})
    return {"matches": not changes, "differences": changes}


def sfnt_faces(data):
    if data.startswith(b"ttcf"):
        count = struct.unpack_from(">I", data, 8)[0]
        require(0 < count <= 64, "unsupported_font_collection")
        positions = struct.unpack_from(f">{count}I", data, 12)
    else:
        positions = (0,)
    for index, position in enumerate(positions):
        yield FontFace(data, index, position)


class FontFace:
    """Compare embedded TrueType subsets with installed outlines and horizontal metrics."""

    def __init__(self, data, index, position):
        self.index = index
        require(data[position:position + 4] in (b"\x00\x01\x00\x00", b"true", b"OTTO"),
                "unsupported_font_format")
        count = struct.unpack_from(">H", data, position + 4)[0]
        require(0 < count <= 128, "invalid_font_table_count")
        self.tables = {}
        for i in range(count):
            tag, _, offset, size = struct.unpack_from(">4sIII", data, position + 12 + i * 16)
            require(offset + size <= len(data) and tag not in self.tables, "invalid_font_table")
            self.tables[tag] = data[offset:offset + size]

    def names(self):
        names = {}
        table = self.tables[b"name"]
        _, count, offset = struct.unpack_from(">HHH", table)
        for i in range(count):
            platform, _, lang, name, size, pos = struct.unpack_from(">6H", table, 6 + i * 12)
            if platform == 3 and lang == 0x409 and name in (1, 2, 5, 6):
                names[name] = table[offset + pos:offset + pos + size].decode("utf-16-be")
        require(set(names) == {1, 2, 5, 6}, "font_names_unavailable")
        return {"family": names[1], "style": names[2], "version": names[5], "postscript": names[6],
                "faceIndex": self.index}

    def signatures(self):
        t = self.tables
        require(all(name in t for name in (b"head", b"hhea", b"maxp", b"glyf", b"loca", b"hmtx")),
                "font_outline_tables_unavailable")
        unit = struct.unpack_from(">H", t[b"head"], 18)[0]
        loc_format = struct.unpack_from(">h", t[b"head"], 50)[0]
        glyphs = struct.unpack_from(">H", t[b"maxp"], 4)[0]
        metrics = struct.unpack_from(">H", t[b"hhea"], 34)[0]
        require(loc_format in (0, 1) and 0 < metrics <= glyphs, "invalid_font_metrics")
        offsets = struct.unpack_from(f">{glyphs + 1}{'I' if loc_format else 'H'}", t[b"loca"])
        if not loc_format:
            offsets = tuple(pos * 2 for pos in offsets)
        require(tuple(sorted(offsets)) == offsets and offsets[-1] <= len(t[b"glyf"]), "invalid_font_offsets")
        advance = [struct.unpack_from(">Hh", t[b"hmtx"], i * 4) for i in range(metrics)]
        advance.extend((advance[-1][0], struct.unpack_from(">h", t[b"hmtx"], metrics * 4 + i * 2)[0])
                       for i in range(glyphs - metrics))
        cache = {}

        def outline(i, chain):
            require(i < glyphs and i not in chain and len(chain) < 16, "invalid_composite_glyph")
            if i in cache:
                return cache[i]
            raw = t[b"glyf"][offsets[i]:offsets[i + 1]]
            if not raw:
                return b""
            contours = struct.unpack_from(">h", raw)[0]
            if contours >= 0:
                end_points = 10 + 2 * contours
                hint_len = struct.unpack_from(">H", raw, end_points)[0]
                pos = end_points + 2 + hint_len
                points = struct.unpack_from(">H", raw, end_points - 2)[0] + 1 if contours else 0
                flags = []
                while len(flags) < points:
                    flag = raw[pos]
                    pos += 1
                    repeat = raw[pos] if flag & 8 else 0
                    pos += bool(flag & 8)
                    flags.extend([flag] * (1 + repeat))
                require(len(flags) == points, "invalid_glyph_flags")
                axes = []
                for short, same in ((2, 16), (4, 32)):
                    axis = []
                    for flag in flags:
                        if flag & short:
                            delta = raw[pos] * (1 if flag & same else -1)
                            pos += 1
                        elif flag & same:
                            delta = 0
                        else:
                            delta = struct.unpack_from(">h", raw, pos)[0]
                            pos += 2
                        axis.append(delta)
                    axes.append(axis)
                fingerprint = raw[:end_points] + bytes(flag & 1 for flag in flags)
                for axis in axes:
                    fingerprint += struct.pack(f">{points}h", *axis)
            else:
                require(contours == -1, "invalid_composite_glyph")
                fingerprint = raw[:10]
                pos = 10
                while True:
                    flags, child = struct.unpack_from(">HH", raw, pos)
                    pos += 4
                    size = (4 if flags & 1 else 2) + (2 if flags & 8 else 4 if flags & 64 else 8 if flags & 128 else 0)
                    require(pos + size <= len(raw), "invalid_composite_glyph")
                    fingerprint += struct.pack(">H", flags & ~256) + raw[pos:pos + size]
                    fingerprint += hashlib.sha256(outline(child, (*chain, i))).digest()
                    pos += size
                    if not flags & 32:
                        break
            cache[i] = hashlib.sha256(fingerprint).digest()
            return cache[i]

        signatures = Counter((outline(i, ()), advance[i]) for i in range(1, glyphs) if offsets[i] != offsets[i + 1])
        return unit, signatures


def font_face_identity(face):
    return tuple(face[field] for field in ("sha256", "faceIndex", "postscript"))


def reconcile_fonts(pages, inventory, declared, runs):
    require(set(declared) >= {"regular", "bold"}, "font_roles_missing")
    roles = {font_face_identity(face): role for role, face in declared.items()}
    require(len(roles) == len(declared), "ambiguous_font_roles")
    measured = {}
    for page_index, page in enumerate(pages, 1):
        for run in page.fonts:
            embedded = run["embedded"]
            require(embedded, "rendered_run_has_no_embedded_font")
            digest = sha(embedded)
            if digest not in measured:
                (face,) = sfnt_faces(embedded)
                unit, outlines = face.signatures()
                require(outlines, "embedded_glyph_outlines_unavailable")
                matches = [item for item in inventory if item["unit"] == unit and outlines <= item["outlines"]]
                require(len(matches) == 1 and matches[0]["enabled"] and not matches[0]["public"].get("namesUnavailable"),
                        "effective_font_attribution_unresolved")
                file = matches[0]["public"]
                measured[digest] = roles.get(font_face_identity(file)), file, len(outlines)
            role, file, outline_count = measured[digest]
            runs.append({k: v for k, v in run.items() if k != "embedded"} |
                        {"page": page_index, "role": role, "file": file["sha256"],
                         "faceIndex": file["faceIndex"], "postscript": file["postscript"],
                         "embeddedSha256": digest, "matchedOutlines": outline_count})
    require(all(run["role"] is not None for run in runs), "effective_font_configuration_mismatch", "failed")
    require({run["role"] for run in runs} >= {"regular", "bold"}, "configured_font_roles_unobserved")
    require(runs and runs[0]["role"] == "bold" and
            all(r["role"] != "bold" or (r["page"] == 1 and r["rect"][3] <= runs[0]["rect"][3] + 1)
                for r in runs), "title_font_role_mismatch", "failed")
    return {role: file for role, file, _ in measured.values()}


class Pdfium:
    def __init__(self, raw):
        self.raw = raw

    def validate(self, data):
        document = self.raw.FPDF_LoadMemDocument64(data, len(data), None)
        require(document, "pdfium_parse_failed", "failed")
        try:
            require(self.raw.FPDF_GetPageCount(document) > 0, "pdfium_document_has_no_pages", "failed")
        finally:
            self.raw.FPDF_CloseDocument(document)

    def pages(self, data):
        raw = self.raw
        structure = ClassicPdf(data)
        document = raw.FPDF_LoadMemDocument64(data, len(data), None)
        require(document, "pdfium_parse_failed", "failed")
        try:
            count = raw.FPDF_GetPageCount(document)
            require(count == len(structure.pages) and count > 0, "pdfium_page_count_mismatch", "failed")
            for index in range(count):
                handle = raw.FPDF_LoadPage(document, index)
                require(handle, "pdfium_page_load_failed", "failed")
                try:
                    media = [C.c_float(v).value for v in structure.media_box(structure.pages[index])]
                    bounds = raw.FS_RECTF()
                    require(raw.FPDF_GetPageBoundingBox(handle, C.byref(bounds)), "pdfium_effective_crop_unavailable")
                    crop = [bounds.left, bounds.bottom, bounds.right, bounds.top]
                    rotation = raw.FPDFPage_GetRotation(handle)
                    geometry = page_geometry(media, crop, rotation * 90, structure.user_unit(structure.pages[index]))
                    text, fonts = self.read_text(handle, geometry)
                    if rotation:
                        raw.FPDFPage_SetRotation(handle, 0)
                    raw.FPDFPage_SetCropBox(handle, *media)
                    require(abs(raw.FPDF_GetPageWidthF(handle) - geometry["points"][0]) < .02 and
                            abs(raw.FPDF_GetPageHeightF(handle) - geometry["points"][1]) < .02,
                            "pdfium_full_media_unconfirmed")
                    yield Page(geometry, text, self.raster(handle, geometry), fonts)
                finally:
                    raw.FPDF_ClosePage(handle)
        finally:
            raw.FPDF_CloseDocument(document)

    def raster(self, handle, geometry):
        raw = self.raw
        width, height = geometry["raster"]
        bitmap = raw.FPDFBitmap_CreateEx(width, height, 2, None, 0)  # 24-bit BGR.
        require(bitmap, "pdfium_bitmap_failed")
        try:
            require(raw.FPDFBitmap_FillRect(bitmap, 0, 0, width, height, 0xffffffff), "pdfium_bitmap_fill_failed")
            # PDFium already translates the unrotated MediaBox and flips Y for display.
            matrix = raw.FS_MATRIX(SCALE, 0, 0, SCALE, 0, 0)
            clip = raw.FS_RECTF(0, 0, width, height)
            raw.FPDF_RenderPageBitmapWithMatrix(bitmap, handle, C.byref(matrix), C.byref(clip), raw.FPDF_NO_NATIVETEXT)
            stride = raw.FPDFBitmap_GetStride(bitmap)
            require(stride >= width * 3 and stride <= width * 3 + 4, "pdfium_stride_invalid")
            buffer = C.string_at(raw.FPDFBitmap_GetBuffer(bitmap), stride * height)
            bgr = b"".join(buffer[y * stride:y * stride + width * 3] for y in range(height))
            rgb = bytearray(len(bgr))
            rgb[0::3], rgb[1::3], rgb[2::3] = bgr[2::3], bgr[1::3], bgr[0::3]
            return bytes(rgb)
        finally:
            raw.FPDFBitmap_Destroy(bitmap)

    def read_text(self, handle, geometry):
        raw = self.raw
        text = raw.FPDFText_LoadPage(handle)
        require(text, "pdfium_text_page_failed", "failed")
        try:
            count = raw.FPDFText_CountChars(text)
            require(0 <= count <= 16000, "pdfium_text_length")
            buffer = (C.c_ushort * (count + 1))()
            length = raw.FPDFText_GetText(text, 0, count, buffer) if count else 0
            require(0 <= length <= count + 1, "pdfium_text_length")
            exact = bytes(buffer)[:2 * max(length - 1, 0)].decode("utf-16-le")
            # PDFium can wrap the same native handle in a new ctypes pointer on each call.
            # Use addresses only in these page-local maps and pass the live pointers to PDFium.
            fonts, groups = {}, {}
            for i in range(count):
                code = raw.FPDFText_GetUnicode(text, i)
                if code and chr(code).isspace() and raw.FPDFText_IsGenerated(text, i) == 1:
                    continue
                require(code and raw.FPDFText_HasUnicodeMapError(text, i) == 0, "unresolved_pdf_character")
                obj = raw.FPDFText_GetTextObject(text, i)
                require(obj, "text_object_unobserved")
                obj_address = C.cast(obj, C.c_void_p).value
                if obj_address not in groups:
                    font = raw.FPDFTextObj_GetFont(obj)
                    require(font, "font_object_unobserved")
                    font_address = C.cast(font, C.c_void_p).value
                    if font_address not in fonts:
                        size = C.c_size_t()
                        if raw.FPDFFont_GetIsEmbedded(font) == 1:
                            require(raw.FPDFFont_GetFontData(font, None, 0, C.byref(size)) and
                                    0 < size.value <= MAX_PDF, "embedded_font_unavailable")
                            content = (C.c_ubyte * size.value)()
                            require(raw.FPDFFont_GetFontData(font, content, len(content), C.byref(size)) and
                                    len(content) == size.value, "embedded_font_unavailable")
                            fonts[font_address] = bytes(content)
                        else:
                            fonts[font_address] = None
                    bounds = [C.c_float() for _ in range(4)]
                    require(raw.FPDFPageObj_GetBounds(obj, *(C.byref(v) for v in bounds)), "text_bounds_unavailable")
                    left, bottom, right, top = [v.value for v in bounds]
                    x0, _, _, y1 = geometry["media"]
                    groups[obj_address] = {"firstCharacter": i, "text": "", "embedded": fonts[font_address],
                                           "rect": [left - x0, y1 - top, right - x0, y1 - bottom]}
                groups[obj_address]["text"] += chr(code)
            return exact, list(groups.values())
        finally:
            raw.FPDFText_ClosePage(text)


def pe_machine(data):
    require(data[:2] == b"MZ" and len(data) >= 64, "invalid_pe_header")
    offset = struct.unpack_from("<I", data, 60)[0]
    require(data[offset:offset + 4] == b"PE\0\0" and offset + 26 <= len(data), "invalid_pe_header")
    machine = struct.unpack_from("<H", data, offset + 4)[0]
    require(machine == 0xAA64 and struct.unpack_from("<H", data, offset + 24)[0] == 0x20B,
            "non_native_arm64_image")
    return "ARM64"


def binary(path, with_version=True):
    observed = snapshot(path, 1024**3, False)
    with path.open("rb") as file:
        require(file_identity(file) == observed.facts["identity"], "binary_identity_changed", "failed")
        machine = pe_machine(file.read(1024 * 1024))
    versions = file_versions(path) if with_version else None
    require(snapshot(path, 1024**3, False).facts == observed.facts, "binary_identity_changed", "failed")
    return {**observed.facts, "machine": machine, "versions": versions, "path": str(path)}


def public_binary(row):
    return {k: row[k] for k in ("bytes", "sha256", "machine", "versions")}


def file_versions(path):
    dll = C.WinDLL("version", use_last_error=True)
    unused = W.DWORD()
    args = (W.LPCWSTR, W.DWORD, W.DWORD, C.c_void_p)
    count = api(dll, "GetFileVersionInfoSizeW", W.DWORD, W.LPCWSTR, C.POINTER(W.DWORD))(str(path), C.byref(unused))
    if not count and C.get_last_error() in (1812, 1813, 1814, 1815):
        return None
    require(0 < count <= 1024 * 1024, "binary_version_missing")
    data = C.create_string_buffer(count)
    api(dll, "GetFileVersionInfoW", W.BOOL, *args)(str(path), 0, count, data) or win_error()
    value, size = C.c_void_p(), W.UINT()
    api(dll, "VerQueryValueW", W.BOOL, C.c_void_p, W.LPCWSTR, C.POINTER(C.c_void_p), C.POINTER(W.UINT))(
        data, "\\", C.byref(value), C.byref(size)) or win_error()
    require(size.value >= 52, "binary_version_missing")
    signature, _, file_ms, file_ls, product_ms, product_ls = struct.unpack("<6I", C.string_at(value, 24))
    require(signature == 0xFEEF04BD, "binary_version_missing")
    return [list((ms >> 16, ms & 65535, ls >> 16, ls & 65535))
            for ms, ls in ((file_ms, file_ls), (product_ms, product_ls))]


def installed_binary(path, pin, version):
    observed = binary(path)
    require(all(observed[field] == pin[field] for field in ("sha256", "bytes")), "installed_binary_mismatch")
    # The package has three components. Its PE equivalent has a zero revision.
    expected = (*map(int, version.split(".")), 0)
    versions = observed["versions"]
    require(versions is None or (len(versions) == 2 and all(tuple(value) == expected for value in versions)),
            "installed_binary_version_mismatch", "failed")
    return observed


def filetime_ticks(value):
    return (value.dwHighDateTime << 32) + value.dwLowDateTime


class ProcessEntry(C.Structure):
    _fields_ = [("size", W.DWORD), ("usage", W.DWORD), ("pid", W.DWORD), ("heap", C.c_size_t),
                ("module", W.DWORD), ("threads", W.DWORD), ("parent", W.DWORD), ("priority", W.LONG),
                ("flags", W.DWORD), ("image", W.WCHAR * 260)]


class TokenGroup(C.Structure):
    _fields_ = [("sid", C.c_void_p), ("attributes", W.DWORD)]


class TokenGroups(C.Structure):
    _fields_ = [("count", W.DWORD), ("first", TokenGroup)]


class JobBasicLimits(C.Structure):
    _fields_ = [("processTime", C.c_int64), ("jobTime", C.c_int64), ("flags", W.DWORD),
                ("minWorking", C.c_size_t), ("maxWorking", C.c_size_t), ("activeLimit", W.DWORD),
                ("affinity", C.c_size_t), ("priority", W.DWORD), ("scheduling", W.DWORD)]


class JobLimits(C.Structure):
    _fields_ = [("basic", JobBasicLimits), ("io", C.c_uint64 * 6), ("processMemory", C.c_size_t),
                ("jobMemory", C.c_size_t), ("peakProcess", C.c_size_t), ("peakJob", C.c_size_t)]


class JobAccounting(C.Structure):
    _fields_ = [("times", C.c_int64 * 4), ("faults", W.DWORD), ("total", W.DWORD),
                ("active", W.DWORD), ("terminated", W.DWORD)]


class JobPort(C.Structure):
    _fields_ = [("key", C.c_void_p), ("port", W.HANDLE)]


class StartupInfo(C.Structure):
    _fields_ = [
        ("size", W.DWORD), ("reserved", W.LPWSTR), ("desktop", W.LPWSTR), ("title", W.LPWSTR),
        ("coordinates", W.DWORD * 8), ("show", W.WORD), ("reservedLength", W.WORD),
        ("reservedData", C.c_void_p), ("input", W.HANDLE), ("output", W.HANDLE), ("error", W.HANDLE),
    ]


class StartupInfoEx(C.Structure):
    _fields_ = [("base", StartupInfo), ("attributes", C.c_void_p)]


class ProcessInfo(C.Structure):
    _fields_ = [("process", W.HANDLE), ("thread", W.HANDLE), ("pid", W.DWORD), ("tid", W.DWORD)]


class Luid(C.Structure):
    _fields_ = [("low", W.DWORD), ("high", W.LONG)]


class LsaString(C.Structure):
    _fields_ = [("length", W.USHORT), ("maximum", W.USHORT), ("buffer", C.c_void_p)]


class LogonSession(C.Structure):
    _fields_ = [("size", W.DWORD), ("id", Luid), ("user", LsaString), ("domain", LsaString),
                ("authentication", LsaString), ("type", W.DWORD), ("session", W.DWORD),
                ("sid", C.c_void_p), ("time", C.c_int64)]


class JobAccountingReader:
    """Keep native accounting off the deadlines that govern termination and cleanup."""

    def __init__(self, windows, job):
        self.windows = windows
        self.job = job
        self.handle = W.HANDLE()
        self.requests = SimpleQueue()
        self.closed = Event()
        self.ownership_lock = threading.Lock()
        self.worker_owns_handle = False
        self.wakeup_sent = False
        self.not_acquired = True
        self.caller_release = None
        self.worker_release = None
        self.worker_close_finished = Event()

    def start(self):
        windows = self.windows
        current = windows.call("GetCurrentProcess", W.HANDLE)()
        query = windows.call("QueryInformationJobObject", W.BOOL, W.HANDLE, C.c_int, C.c_void_p,
                             W.DWORD, C.c_void_p)

        def observe():
            with self.ownership_lock:
                if self.closed.is_set():
                    return
                self.worker_owns_handle = True
            try:
                while (reply := self.requests.get()) is not None and not self.closed.is_set():
                    state = JobAccounting()
                    try:
                        query(self.handle.value, 1, C.byref(state), C.sizeof(state), None) or win_error()
                        reply.put((state, time.monotonic_ns(), time.time_ns()))
                    except (Hold, OSError) as error:
                        reply.put(error)
            finally:
                self.worker_release = {"handle": self.handle.value, "released": None}
                try:
                    self.worker_release["released"] = bool(windows.close(self.handle.value))
                except (Hold, OSError, KeyboardInterrupt):
                    pass
                finally:
                    self.worker_close_finished.set()

        try:
            duplicate = windows.call("DuplicateHandle", W.BOOL, W.HANDLE, W.HANDLE, W.HANDLE,
                                     C.POINTER(W.HANDLE), W.DWORD, W.BOOL, W.DWORD)
            self.not_acquired = False
            duplicated = duplicate(current, self.job, current, C.byref(self.handle), 0, False, 2)
            if not duplicated and not self.handle.value:
                self.not_acquired = True
            (duplicated and self.handle.value) or win_error()
            try:
                Thread(target=observe, daemon=True).start()
            except (RuntimeError, OSError):
                raise Hold("conversion_accounting_unavailable") from None
        except BaseException:
            # A start interrupted in the caller can still have scheduled the worker.
            self.close()
            raise

    def sample(self, seconds):
        reply = SimpleQueue()
        self.requests.put(reply)
        try:
            observation = reply.get(timeout=max(0, seconds))
        except Empty:
            raise Hold("conversion_accounting_unavailable") from None
        if isinstance(observation, Exception):
            raise observation
        return observation

    def close(self):
        # A stuck call keeps its own handle. The controller still requests termination and closes its handle.
        with self.ownership_lock:
            self.closed.set()
            if self.worker_owns_handle:
                if not self.wakeup_sent:
                    self.requests.put(None)
                    self.wakeup_sent = True
            elif self.handle.value and self.caller_release is None:
                # CloseHandle may take effect without returning to Python. Never retry
                # that numeric handle once the native outcome is uncertain.
                self.caller_release = {"handle": self.handle.value, "released": None}
                self.caller_release["released"] = bool(self.windows.close(self.handle.value))
                if self.caller_release["released"]:
                    self.handle.value = None

    def release_evidence(self, *, prelaunch=False):
        if self.worker_owns_handle:
            if not prelaunch:
                return None
            # No query starts before launch. Give the worker a bounded chance to acknowledge its close.
            if self.worker_close_finished.wait(JOB_POLL_MS / 1000):
                return self.worker_release
        elif self.caller_release is not None:
            return self.caller_release
        if self.handle.value:
            return {"handle": self.handle.value, "released": None}
        return None


class SessionConversion:
    def __init__(self, directory, identity):
        regular_path(directory)
        self.marker = directory / (key(identity) + ".pending")

    def require_released(self):
        require(self.marker_absent(), "conversion_session_cleanup_unconfirmed")

    def marker_absent(self):
        try:
            self.marker.lstat()
        except FileNotFoundError:
            regular_path(self.marker.parent)
            return True
        return False

    def claim(self):
        try:
            write_new(self.marker, b"Owned conversion cleanup pending\n")
        except FileExistsError:
            raise Hold("conversion_session_cleanup_unconfirmed") from None

    def release(self, journal):
        interrupted = False
        try:
            self.marker.unlink()
        except KeyboardInterrupt:
            interrupted = True
        except OSError:
            pass
        try:
            journal.session_blocked = not self.marker_absent()
        except (Hold, OSError):
            pass
        except KeyboardInterrupt:
            interrupted = True
        journal.record("conversion-session-release-observed",
                       {"markerAbsent": not journal.session_blocked, "interrupted": interrupted})
        if journal.session_blocked:
            journal.record("conversion-session-release-failed", {"reason": "session_marker_removal_failed"})
        if interrupted:
            record_interruption(journal)


def ordinary_process(row, expected):
    return (row["sid"] == expected["sid"] and type(row["session"]) is int and
            row["session"] == expected["session"] and row["session"] > 0 and
            row["integrity"] == 8192 and row["elevated"] is False and row["activeAdmin"] is False and
            ("logon" not in expected or row["logon"] == expected["logon"]))


def windows_invocation(arguments, cwd):
    arguments = [str(argument) for argument in arguments]
    return {"executable": arguments[0], "commandLine": subprocess.list2cmdline(arguments), "cwd": str(cwd)}


class Windows:
    def __init__(self):
        require(os.name == "nt" and sys.version_info >= (3, 11), "windows_arm64_python_required")
        self.kernel = C.WinDLL("kernel32", use_last_error=True)
        self.advapi = C.WinDLL("advapi32", use_last_error=True)
        self.user = C.WinDLL("user32", use_last_error=True)
        self.close = api(self.kernel, "CloseHandle", W.BOOL, W.HANDLE)
        self.open = api(self.kernel, "OpenProcess", W.HANDLE, W.DWORD, W.BOOL, W.DWORD)

    def call(self, name, result, *arguments):
        return api(self.kernel, name, result, *arguments)

    def processes(self):
        handle = self.call("CreateToolhelp32Snapshot", W.HANDLE, W.DWORD, W.DWORD)(2, 0)
        require(handle not in (None, C.c_void_p(-1).value), "process_inventory_unavailable")
        entry = ProcessEntry()
        entry.size = C.sizeof(entry)
        first = self.call("Process32FirstW", W.BOOL, W.HANDLE, C.POINTER(ProcessEntry))
        next_entry = self.call("Process32NextW", W.BOOL, W.HANDLE, C.POINTER(ProcessEntry))
        try:
            first(handle, C.byref(entry)) or win_error()
            rows = {}
            while True:
                rows[entry.pid] = {"parent": entry.parent, "image": entry.image}
                if not next_entry(handle, C.byref(entry)):
                    require(C.get_last_error() == 18, "process_inventory_unavailable")
                    return rows
        finally:
            self.close(handle)

    def tokens(self, process):
        token = W.HANDLE()
        api(self.advapi, "OpenProcessToken", W.BOOL, W.HANDLE, W.DWORD, C.POINTER(W.HANDLE))(
            process, 8, C.byref(token)) or win_error()

        def read(number):
            get = api(self.advapi, "GetTokenInformation", W.BOOL, W.HANDLE, C.c_int, C.c_void_p, W.DWORD,
                      C.POINTER(W.DWORD))
            size = W.DWORD()
            get(token, number, None, 0, C.byref(size))
            require(0 < size.value < 65536, "token_information_unavailable")
            data = C.create_string_buffer(size.value)
            get(token, number, data, size, C.byref(size)) or win_error()
            return data

        def sid_string(sid):
            output = W.LPWSTR()
            api(self.advapi, "ConvertSidToStringSidW", W.BOOL, C.c_void_p, C.POINTER(W.LPWSTR))(
                sid, C.byref(output)) or win_error()
            try:
                return output.value
            finally:
                self.call("LocalFree", W.HANDLE, W.HANDLE)(C.cast(output, C.c_void_p))

        try:
            owner = read(1)
            integrity = read(25)
            groups = read(2)
            count = TokenGroups.from_buffer(groups).count
            require(TokenGroups.first.offset + C.sizeof(TokenGroup) * count <= len(groups),
                    "invalid_token_groups")
            values = (TokenGroup * count).from_buffer(groups, TokenGroups.first.offset)
            admin = any(g.attributes & 4 and not g.attributes & 16 and sid_string(g.sid) == "S-1-5-32-544"
                        for g in values)
            logon = Luid.from_buffer(read(10), C.sizeof(Luid))  # TOKEN_STATISTICS.AuthenticationId
            return {"sid": sid_string(TokenGroup.from_buffer(owner).sid),
                    "integrity": int(sid_string(TokenGroup.from_buffer(integrity).sid).split("-")[-1]),
                    "elevated": bool(W.DWORD.from_buffer(read(20)).value), "activeAdmin": admin,
                    "session": W.DWORD.from_buffer(read(12)).value, "logon": [logon.low, logon.high]}
        finally:
            self.close(token)

    def inspect(self, pid, handle, parent):
        process_machine, native_machine = W.USHORT(), W.USHORT()
        self.call("IsWow64Process2", W.BOOL, W.HANDLE, C.POINTER(W.USHORT), C.POINTER(W.USHORT))(
            handle, C.byref(process_machine), C.byref(native_machine)) or win_error()
        require(process_machine.value == 0 and native_machine.value == 0xAA64, "process_not_native_arm64")
        image, size = C.create_unicode_buffer(32768), W.DWORD(32768)
        self.call("QueryFullProcessImageNameW", W.BOOL, W.HANDLE, W.DWORD, W.LPWSTR, C.POINTER(W.DWORD))(
            handle, 0, image, C.byref(size)) or win_error()
        start, _ = self.process_times(handle)
        return {"pid": pid, "parent": parent, "started": start, "image": image.value, **self.tokens(handle)}

    def process_times(self, handle):
        started, exited, kernel, user = (W.FILETIME() for _ in range(4))
        self.call("GetProcessTimes", W.BOOL, W.HANDLE, *([C.POINTER(W.FILETIME)] * 4))(
            handle, C.byref(started), C.byref(exited), C.byref(kernel), C.byref(user)) or win_error()
        return filetime_ticks(started), filetime_ticks(exited)

    def observe(self, pid):
        process = self.open(0x101000, False, pid)
        require(process, "live_process_unavailable")
        try:
            inventory = self.processes()
            require(pid in inventory, "live_process_unavailable")
            data = self.inspect(pid, process, inventory[pid]["parent"])
            require(self.call("WaitForSingleObject", W.DWORD, W.HANDLE, W.DWORD)(process, 0) == 258,
                    "live_process_exited")
            return data
        finally:
            self.close(process)

    def ordinary(self, row, expected):
        require(ordinary_process(row, {field: expected[field] for field in ("sid", "session")}),
                "ordinary_process_identity_mismatch")
        if "logon" in expected:
            require(row["logon"] == expected["logon"], "ordinary_logon_mismatch")

    def session_identity(self, seat):
        secur32 = C.WinDLL("secur32", use_last_error=True)
        data = C.POINTER(LogonSession)()
        logon = Luid(*seat["logon"])
        status = api(secur32, "LsaGetLogonSessionData", W.LONG, C.POINTER(Luid), C.POINTER(type(data)))(
            C.byref(logon), C.byref(data))
        require(status == 0 and data, "ordinary_logon_unavailable")
        try:
            entry = data.contents
            require(entry.size >= C.sizeof(LogonSession) and entry.session == seat["session"] and
                    entry.time > 0, "ordinary_logon_unavailable")
            return {field: seat[field] for field in ("sid", "session", "logon")} | {"logonTime": entry.time}
        finally:
            api(secur32, "LsaFreeReturnBuffer", W.LONG, C.c_void_p)(data)

    def conversion_session(self, identity):
        # Resolve the current user's default LocalAppData through the shell, independent of evidence inputs.
        shell = C.WinDLL("shell32", use_last_error=True)
        ole = C.WinDLL("ole32", use_last_error=True)
        folder_id = (C.c_uint32 * 4).from_buffer_copy(
            uuid.UUID("f1b32785-6fba-4fcf-9d55-7b8e7f157091").bytes_le)
        output = W.LPWSTR()
        status = api(shell, "SHGetKnownFolderPath", W.LONG, C.c_void_p, W.DWORD, W.HANDLE, C.POINTER(W.LPWSTR))(
            C.byref(folder_id), 0x400, None, C.byref(output))
        require(status == 0 and output, "conversion_session_directory_unavailable")
        try:
            parent = regular_path(Path(output.value))
        finally:
            api(ole, "CoTaskMemFree", None, C.c_void_p)(C.cast(output, C.c_void_p))
        directory = parent / "Kareero Retained CV Qualification"
        directory.mkdir(exist_ok=True)
        return SessionConversion(directory, identity)

    def create_job_process(self, job, arguments, cwd, info, starting):
        initialize = self.call("InitializeProcThreadAttributeList", W.BOOL, C.c_void_p, W.DWORD, W.DWORD,
                               C.POINTER(C.c_size_t))
        size = C.c_size_t()
        initialize(None, 1, 0, C.byref(size))
        require(0 < size.value <= 65536, "conversion_job_launch_attributes_unavailable")
        attributes = C.create_string_buffer(size.value)
        initialize(attributes, 1, 0, C.byref(size)) or win_error()
        try:
            jobs = (W.HANDLE * 1)(job)
            # PROC_THREAD_ATTRIBUTE_JOB_LIST binds the child before CreateProcessW can return.
            self.call("UpdateProcThreadAttribute", W.BOOL, C.c_void_p, W.DWORD, C.c_size_t, C.c_void_p,
                      C.c_size_t, C.c_void_p, C.c_void_p)(
                attributes, 0, 0x0002000D, C.byref(jobs), C.sizeof(jobs), None, None) or win_error()
            startup = StartupInfoEx()
            startup.base.size = C.sizeof(startup)
            startup.attributes = C.addressof(attributes)
            invocation = windows_invocation(arguments, cwd)
            command = C.create_unicode_buffer(invocation["commandLine"])
            create = self.call("CreateProcessW", W.BOOL, W.LPCWSTR, W.LPWSTR, C.c_void_p, C.c_void_p, W.BOOL,
                               W.DWORD, C.c_void_p, W.LPCWSTR, C.POINTER(StartupInfoEx), C.POINTER(ProcessInfo))
            # Keep the original text because CreateProcessW may modify its command-line buffer.
            starting(invocation)
            create(invocation["executable"], command, None, None, False, 4 | 0x08000000 | 0x00080000,
                   None, invocation["cwd"],
                   C.byref(startup), C.byref(info)) or win_error()
        finally:
            self.call("DeleteProcThreadAttributeList", None, C.c_void_p)(attributes)

    def window_owned(self, pid):
        callback_type = C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)
        visible = api(self.user, "IsWindowVisible", W.BOOL, W.HWND)
        minimized = api(self.user, "IsIconic", W.BOOL, W.HWND)
        owner = api(self.user, "GetWindowThreadProcessId", W.DWORD, W.HWND, C.POINTER(W.DWORD))
        matches = []

        @callback_type
        def enumerate_window(window, _):
            process = W.DWORD()
            owner(window, C.byref(process))
            if process.value == pid and visible(window) and not minimized(window):
                matches.append(window)
            return True

        api(self.user, "EnumWindows", W.BOOL, callback_type, W.LPARAM)(enumerate_window, 0) or win_error()
        return bool(matches)

    def module_path(self, address):
        module = W.HMODULE()
        self.call("GetModuleHandleExW", W.BOOL, W.DWORD, C.c_void_p, C.POINTER(W.HMODULE))(
            6, address, C.byref(module)) or win_error()
        path = C.create_unicode_buffer(32768)
        length = self.call("GetModuleFileNameW", W.DWORD, W.HMODULE, W.LPWSTR, W.DWORD)(
            module, path, len(path))
        require(0 < length < len(path), "loaded_module_path_missing")
        return Path(path.value)

    def run_job(self, arguments, cwd, deadline, observe, is_writer):
        try:
            if is_writer:
                self.no_existing_writer()
            job = self.call("CreateJobObjectW", W.HANDLE, C.c_void_p, W.LPCWSTR)(None, None)
            require(job, "conversion_job_unavailable")
        except (Hold, OSError, KeyboardInterrupt) as error:
            reason = error.reason if isinstance(error, Hold) else (
                "conversion_interrupted" if isinstance(error, KeyboardInterrupt) else "conversion_job_unavailable")
            raise NoConversionLaunch(reason, reader_not_acquired=True) from None
        port = None
        info = ProcessInfo()
        handles, rows = {}, {}
        issue = None
        interrupted = False
        creation_attempted = False
        clean = False
        forced = False
        exits = {}
        exit_times = {}
        stopped = threading.Event()
        termination_lock = threading.Lock()
        termination_finished = Event()
        watchdog_error = threading.Event()
        watchdog = None
        accounting_reader = None
        deadline_proof = None
        deadline_observation = None
        termination = None
        termination_inflight = primary_detached = False
        reached_cutoff = False
        inactive_observed = False
        final_accounting = None
        cleanup_observed = None
        cleanup_order = zero_active_order = None
        invocation = launch_wall = launch_order = None
        cutoff = armed = None
        observation_interval = JOB_POLL_MS / 1000
        configure = self.call("SetInformationJobObject", W.BOOL, W.HANDLE, C.c_int, C.c_void_p, W.DWORD)
        wait = self.call("WaitForSingleObject", W.DWORD, W.HANDLE, W.DWORD)

        def bind(pid, handle, parent):
            tree_member = W.BOOL()
            self.call("IsProcessInJob", W.BOOL, W.HANDLE, W.HANDLE, C.POINTER(W.BOOL))(
                handle, job, C.byref(tree_member)) or win_error()
            require(tree_member.value, "unknown_conversion_process")
            handles[pid] = handle
            rows[pid] = observe(self.inspect(pid, handle, parent))

        def terminate_owned_tree(observation=None, *, at_deadline=False):
            nonlocal termination, deadline_proof, termination_inflight
            state, live_order, live = observation or (None, None, None)
            with termination_lock:
                if primary_detached or termination is not None or (at_deadline and stopped.is_set()):
                    return
                request = {"origin": "watchdog" if at_deadline else "coordinator",
                           "active": state.active if state else None, "total": state.total if state else None,
                           "terminationAccepted": None, "terminationCode": CONVERSION_TERMINATION_CODE,
                           "secondsAfterCutoff": (live_order - cutoff) / 10**9 if live_order and cutoff else None,
                           "armedMonotonicNs": armed, "liveObservedMonotonicNs": live_order,
                           "liveObservedNs": live, "requestedNs": time.time_ns(),
                           "requestedMonotonicNs": time.monotonic_ns(), "returnedNs": None,
                           "returnedMonotonicNs": None, "acceptedMonotonicNs": None, "acceptedNs": None}
                termination = request
                termination_inflight = True
            try:
                accepted = bool(self.call("TerminateJobObject", W.BOOL, W.HANDLE, W.UINT)(
                    job, CONVERSION_TERMINATION_CODE))
                returned_order, returned = time.monotonic_ns(), time.time_ns()
                response = request | {"terminationAccepted": accepted, "returnedMonotonicNs": returned_order,
                                      "returnedNs": returned, "acceptedMonotonicNs": returned_order if accepted else None,
                                      "acceptedNs": returned if accepted else None}
                with termination_lock:
                    termination = response
                    if at_deadline and state and state.active and timeout_request_at_cutoff(launch_order, cutoff, response):
                        deadline_proof = {field: response[field] for field in
                                          ("active", "total", "terminationAccepted", "secondsAfterCutoff",
                                           "terminationCode")}
                if at_deadline and not accepted:
                    watchdog_error.set()
            except (Hold, OSError):
                if at_deadline:
                    watchdog_error.set()
            finally:
                with termination_lock:
                    termination_inflight = False
                    close_primary = primary_detached
                termination_finished.set()
                if close_primary:
                    self.close(job)

        def terminate_at_deadline():
            nonlocal armed, deadline_observation
            armed = time.monotonic_ns()
            if stopped.wait(max(0, cutoff - armed) / 10**9):
                return
            try:
                deadline_observation = accounting_reader.sample(observation_interval)
                if not deadline_observation[0].active:
                    return
            except (Hold, OSError):
                pass
            terminate_owned_tree(deadline_observation, at_deadline=True)

        def mark_process_creation(actual):
            nonlocal creation_attempted, invocation, launch_wall, launch_order
            invocation = actual
            launch_order = time.monotonic_ns()
            launch_wall = time.time_ns()
            creation_attempted = True

        try:
            limits = JobLimits()
            limits.basic.flags = 0x2000  # JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE. No breakaway.
            configure(job, 9, C.byref(limits), C.sizeof(limits)) or win_error()
            port = self.call("CreateIoCompletionPort", W.HANDLE, W.HANDLE, W.HANDLE, C.c_size_t, W.DWORD)(
                C.c_void_p(-1), None, 0, 1)
            require(port, "conversion_job_port_unavailable")
            association = JobPort(1, port)
            configure(job, 7, C.byref(association), C.sizeof(association)) or win_error()
            accounting_reader = JobAccountingReader(self, job)
            accounting_reader.start()
            self.create_job_process(job, arguments, cwd, info, mark_process_creation)
            cutoff = launch_order + round(deadline * 10**9)
            try:
                watchdog = threading.Thread(target=terminate_at_deadline, daemon=True)
                watchdog.start()
            except (RuntimeError, OSError):
                raise Hold("conversion_watchdog_unavailable") from None
            bind(info.pid, info.process, os.getpid())
            require(time.monotonic_ns() < cutoff, "conversion_observation_budget_exhausted")
            require(self.call("ResumeThread", W.DWORD, W.HANDLE)(info.thread) == 1, "conversion_resume_failed")
            event = self.call("GetQueuedCompletionStatus", W.BOOL, W.HANDLE, C.POINTER(W.DWORD),
                              C.POINTER(C.c_size_t), C.POINTER(C.c_void_p), W.DWORD)

            while True:
                remaining = (cutoff - time.monotonic_ns()) / 10**9
                if remaining <= 0:
                    reached_cutoff = True
                    break
                try:
                    state, observation_order, _ = accounting_reader.sample(remaining)
                except Hold:
                    if time.monotonic_ns() < cutoff:
                        raise
                    reached_cutoff = True
                    break
                inactive_observed = state.active == 0
                remaining = (cutoff - observation_order) / 10**9
                if remaining <= 0:
                    reached_cutoff = True
                    break
                if inactive_observed:
                    zero_active_order = observation_order
                    break
                code, completion, value = W.DWORD(), C.c_size_t(), C.c_void_p()
                delivered = event(port, C.byref(code), C.byref(completion), C.byref(value),
                                  max(1, min(JOB_POLL_MS, int(remaining * 1000))))
                if not delivered:
                    require(C.get_last_error() == 258, "conversion_job_observation_unavailable")
                    continue
                pid = value.value
                if code.value != 6 or pid in handles:
                    continue
                inventory = self.processes()
                require(pid in inventory and inventory[pid]["parent"] in handles, "conversion_parentage_unobserved")
                process = self.open(0x101000, False, pid)
                require(process, "conversion_child_observation_missing")
                try:
                    bind(pid, process, inventory[pid]["parent"])
                finally:
                    if pid not in handles:
                        self.close(process)
        except (Hold, OSError, KeyboardInterrupt) as error:
            interrupted = isinstance(error, KeyboardInterrupt)
            issue = error if isinstance(error, Hold) else Hold(
                "conversion_interrupted" if isinstance(error, KeyboardInterrupt) else "conversion_observation_unavailable")
        finally:
            try:
                if reached_cutoff and watchdog:
                    try:
                        watchdog.join(max(0, min(observation_interval, (cutoff - time.monotonic_ns()) / 10**9
                                                + observation_interval)))
                    except KeyboardInterrupt:
                        interrupted = True
                        issue = issue or Hold("conversion_interrupted")
                stopped.set()
                if creation_attempted:
                    end = time.monotonic() + JOB_CLEANUP_SECONDS
                    with termination_lock:
                        already_requested = termination is not None
                    needs_termination = not inactive_observed and not (
                        deadline_observation and not deadline_observation[0].active)
                    if needs_termination and not already_requested:
                        try:
                            Thread(target=terminate_owned_tree, daemon=True).start()
                        except (RuntimeError, OSError):
                            raise Hold("conversion_termination_unavailable") from None
                    if already_requested or needs_termination:
                        require(termination_finished.wait(max(0, end - time.monotonic())),
                                "conversion_termination_unresolved")
                    state, _, _ = accounting_reader.sample(min(observation_interval, end - time.monotonic()))
                    while state.active and time.monotonic() < end:
                        time.sleep(.01)
                        state, _, _ = accounting_reader.sample(min(observation_interval, end - time.monotonic()))
                    final_accounting = {"active": state.active, "total": state.total}
                    # The root must be proved exited even if creation was interrupted before bind().
                    if info.process:
                        handles[info.pid] = info.process
                    clean = (bool(info.process) and state.active == 0 and state.total == len(handles)
                             and all(wait(handle, max(0, int((end - time.monotonic()) * 1000))) == 0
                                     for handle in handles.values()))
                    if clean:
                        for pid, handle in handles.items():
                            exit_code = W.DWORD()
                            self.call("GetExitCodeProcess", W.BOOL, W.HANDLE, C.POINTER(W.DWORD))(
                                handle, C.byref(exit_code)) or win_error()
                            started, exited = self.process_times(handle)
                            require(FILETIME_EPOCH < started <= exited and
                                    (pid not in rows or rows[pid]["started"] == started),
                                    "conversion_exit_time_unobserved")
                            exits[pid] = exit_code.value
                            exit_times[pid] = (exited - FILETIME_EPOCH) * 100
                        cleanup_observed = time.time_ns()
                        cleanup_order = time.monotonic_ns()
            except (Hold, OSError, KeyboardInterrupt) as error:
                interrupted |= isinstance(error, KeyboardInterrupt)
                clean = False
            finally:
                stopped.set()
                with termination_lock:
                    final_termination, final_proof = termination, deadline_proof
                    if issue and issue.reason == "conversion_watchdog_unavailable":
                        final_proof = None
                    forced = bool(termination and termination["terminationAccepted"])
                    # The requesting worker closes the primary if native termination still holds it.
                    primary_detached = True
                    close_primary = not termination_inflight
                def close_reader():
                    nonlocal interrupted, issue
                    try:
                        accounting_reader.close()
                    except KeyboardInterrupt:
                        interrupted = True
                        issue = issue or Hold("conversion_interrupted")
                        # A queued wakeup can be repeated. An attempted native close cannot.
                        accounting_reader.close()

                try:
                    with ExitStack() as owners:
                        for handle in (port, info.process, info.thread,
                                       *(handle for pid, handle in handles.items() if pid != info.pid)):
                            if handle:
                                owners.callback(self.close, handle)
                        if accounting_reader:
                            owners.callback(close_reader)
                        if close_primary:
                            owners.callback(self.close, job)
                except (Hold, OSError, KeyboardInterrupt) as error:
                    interrupted |= isinstance(error, KeyboardInterrupt)
                    issue = issue or Hold("conversion_interrupted" if interrupted else "conversion_cleanup_unconfirmed")
        if not creation_attempted and issue:
            reader_release = None
            if accounting_reader is not None:
                try:
                    reader_release = accounting_reader.release_evidence(prelaunch=True)
                except KeyboardInterrupt:
                    interrupted = True
                    if accounting_reader.handle.value:
                        reader_release = {"handle": accounting_reader.handle.value, "released": None}
            reader_not_acquired = accounting_reader is None or accounting_reader.not_acquired
            raise NoConversionLaunch("conversion_interrupted" if interrupted else issue.reason,
                                     reader_not_acquired=reader_not_acquired, reader_release=reader_release)
        reader_release = accounting_reader.release_evidence() if accounting_reader is not None else None
        if not issue and creation_attempted and (
                watchdog_error.is_set() or (zero_active_order is None and not final_proof)):
            issue = Hold("conversion_cutoff_unobserved")
        if not issue and final_accounting and final_accounting["total"] != len(rows):
            issue = Hold("conversion_tree_observation_incomplete")
        return {"launched": bool(info.process), "timeout": bool(final_proof),
                "cleanup": clean, "terminatedOwnedTree": forced, "deadlineProof": final_proof,
                "finalAccounting": final_accounting,
                "issue": issue, "interrupted": interrupted, "exit": exits.get(info.pid), "processes": list(rows.values()),
                "treeExitCodes": list(exits.values()), "processExitCodes": exits,
                "rootPid": info.pid, "controllerPid": os.getpid(), "launchNs": launch_wall,
                "exitNs": max(exit_times.values()) if clean and exit_times else None, "processExitNs": exit_times,
                "observedNs": time.time_ns(), "observedMonotonicNs": time.monotonic_ns(),
                "invocation": invocation, "launchMonotonicNs": launch_order, "zeroActiveMonotonicNs": zero_active_order,
                "termination": final_termination, "cleanupObservedNs": cleanup_observed,
                "cleanupObservedMonotonicNs": cleanup_order,
                "deadlineSeconds": deadline, "readerRelease": reader_release}

    def no_existing_writer(self):
        require(not any(row["image"].casefold() in {"soffice.exe", "soffice.com", "soffice.bin"}
                        for row in self.processes().values()), "existing_writer_process")


def decision(value, role, subject, required_checks=(), after_ns=0):
    require(isinstance(value, dict) and {"role", "subject", "outcome", "witness", "at", "findings",
                                        "checks", "evidenceSha256"} <= value.keys(),
            "independent_review_missing")
    require(value["role"] == role and value["subject"] == subject and
            value["outcome"] in ("met", "failed", "unobserved"), "review_binding_mismatch")
    require(isinstance(value["witness"], str) and 0 < len(value["witness"]) <= 200 and
            isinstance(value["at"], str) and
            re.fullmatch(r"\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}Z", value["at"]) and
            isinstance(value["findings"], list) and isinstance(value["checks"], dict), "review_attribution_missing")
    hex_digest(value["evidenceSha256"])
    try:
        timestamp = datetime.fromisoformat(value["at"].replace("Z", "+00:00"))
    except ValueError:
        raise Hold("review_attribution_missing") from None
    require(after_ns // 10**9 <= int(timestamp.timestamp()) <= int(datetime.now(timezone.utc).timestamp()),
            "review_timestamp_outside_evidence_interval")
    require((required_checks is None or set(value["checks"]) == set(required_checks)) and
            all(check in ("met", "failed", "unobserved") for check in value["checks"].values()),
            "review_check_coverage_missing")
    if value["outcome"] == "failed" or "failed" in value["checks"].values():
        require(value["findings"], "review_disposition_missing")
        raise Hold("independent_review_failed", "failed")
    if value["outcome"] == "unobserved" or "unobserved" in value["checks"].values():
        require(value["findings"], "review_disposition_missing")
        raise Hold("independent_review_unobserved")
    require(not value["findings"] and set(value["checks"].values()) <= {"met"},
            "unresolved_review_finding")
    return {"role": role, "sha256": key(value), "evidenceSha256": value["evidenceSha256"]}


def independent(values, distinct_from=()):
    require(all(isinstance(value, dict) and isinstance(value.get("witness"), str) for value in values),
            "reviewer_attribution_missing")
    names = [value["witness"].strip().casefold() for value in values]
    require(all(names) and len(set(names)) == len(names) and not set(names) & set(distinct_from),
            "reviewer_independence_unresolved")


def prerequisite_review(journal, value, role, subject, path):
    review = decision(value, role, subject)
    evidence = review_evidence(path, review["evidenceSha256"])
    copy = journal.root / prerequisite_copy(review)
    write_new(copy, evidence.data)
    journal.record("prerequisite-evidence-retained", review,
                   {"decision": value, "subject": subject, "original": path, "artifact": artifact(journal.root, copy)})
    return review


def prerequisite_copy(review):
    return f"restricted/{review['role']}-{review['sha256']}-prerequisite.evidence"


def zip_entry(archive, name, limit):
    entry = archive.getinfo(name)
    require(0 < entry.file_size <= limit, "archive_member_size_unexpected")
    return archive.read(entry)


def verify_checkout(candidate):
    def git(*args):
        return subprocess.check_output(["git", "--no-optional-locks", "-C", str(REPO), *args],
                                       timeout=15, stderr=subprocess.DEVNULL).decode().splitlines()

    require(git("rev-parse", "HEAD", "HEAD^{tree}") == [candidate["revision"], candidate["tree"]] and
            not git("status", "--porcelain", "--untracked-files=all"), "candidate_checkout_mismatch")


def runner_review_subject(approval, image, seat):
    return key({"candidate": approval, "image": image, "ordinary": {field: seat[field] for field in ("sid", "session")}})


def desktop_review_subject(approval, process, launcher, payload, seat):
    return key({"candidate": approval, "desktop": {field: process[field] for field in ("pid", "started")},
                "launcher": launcher["sha256"], "payload": payload["sha256"],
                "ordinary": {field: seat[field] for field in ("sid", "session")}})


def observe_candidate(candidate, fixture_path, windows, journal):
    journal.begin("candidate")
    for field in ("revision", "tree"):
        hex_digest(candidate[field], 40)
    require(candidate["specification"] == SPECIFICATION, "specification_revision_mismatch")
    verify_checkout(candidate)
    archive = snapshot(Path(candidate["package"]), 512 * 1024**2)
    manifest = snapshot(Path(candidate["manifest"]), 65536)
    receipt = read_json(Path(candidate["packageReceipt"]))
    require(receipt["schema"] == "hosted-windows-package-v1" and receipt["sourceRevision"] == candidate["revision"]
            and receipt["sha256"] == archive.facts["sha256"] and receipt["manifestSha256"] == manifest.facts["sha256"],
            "candidate_package_receipt_mismatch")
    release = strict_json(manifest.data)
    version = release["productVersion"]
    require(re.fullmatch(r"\d+\.\d+\.\d+", version) and release["format"] == 1 and
            release["revision"] == candidate["revision"] and release["platform"] == "windows-arm64",
            "candidate_package_manifest_mismatch")
    with zipfile.ZipFile(io.BytesIO(archive.data)) as package:
        require(len(package.namelist()) == len(set(package.namelist())) and
                zip_entry(package, "release.json", 65536) == manifest.data, "candidate_package_manifest_mismatch")
        for path, pin in (("Kareero Setup.exe", receipt["setup"]), ("payload/kareero.exe", release["desktop"])):
            member = zip_entry(package, path, 512 * 1024**2)
            pe_machine(member)
            require(pin["sha256"] == sha(member) and pin["bytes"] == len(member), "candidate_package_member_mismatch")

    fixture = binary(fixture_path, False)
    fixture_identity = {"source": candidate["revision"], "tree": candidate["tree"],
                        "executable": {"sha256": fixture["sha256"], "bytes": fixture["bytes"]}}
    facts = {"specification": SPECIFICATION, "revision": candidate["revision"], "tree": candidate["tree"],
             "package": archive.public, "manifest": manifest.public, "productVersion": version,
             "fixture": fixture_identity}
    approval_subject = key(facts)
    reviewers = candidate["decisions"]
    evidence = candidate.get("decisionEvidence", {})
    author = candidate["implementationAuthor"].strip().casefold()
    require(author, "implementation_author_missing")
    spec = prerequisite_review(journal, reviewers["specification"], "independent-qa", SPECIFICATION,
                               evidence.get("specification"))
    independent([reviewers[role] for role in APPROVAL_ROLES], (author,))
    approvals = [prerequisite_review(journal, reviewers[role], role, approval_subject, evidence.get(role))
                 for role in APPROVAL_ROLES]

    import winreg
    with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion") as reg:
        build = int(winreg.QueryValueEx(reg, "CurrentBuildNumber")[0])
        ubr = winreg.QueryValueEx(reg, "UBR")[0]
    image = candidate["image"]
    current = sys.getwindowsversion()
    require(build == current.build and build >= 22000 and ubr == image["ubr"] and image["build"] == build and
            image["label"] == "windows-11-arm" and re.fullmatch(r"[0-9][0-9.]+", image["version"]),
            "windows_image_mismatch")
    require(not os.environ.get("ImageVersion") or os.environ["ImageVersion"] == image["version"],
            "windows_image_version_mismatch")
    seat = windows.observe(os.getpid())
    windows.ordinary(seat, candidate["ordinary"])
    image = {field: image[field] for field in ("label", "version", "build", "ubr")}
    runner_subject = runner_review_subject(approval_subject, image, seat)
    observed_runner = prerequisite_review(journal, reviewers["runner"], "runner-observer", runner_subject,
                                          evidence.get("runner"))
    journal.complete("candidate", facts | {"image": image, "architecture": "ARM64", "specApproval": spec,
                                           "decisions": approvals, "runnerWitness": observed_runner},
                     {"driver": seat, "fixture": fixture, "implementationAuthor": author,
                      "package": archive.facts, "manifest": manifest.facts,
                      "installedPins": {"launcher": file_bytes(receipt["setup"]), "payload": file_bytes(release["desktop"])}})
    journal.begin("desktop")
    install = Path(candidate["installedRoot"])
    launcher = installed_binary(install / "Kareero.exe", receipt["setup"], version)
    desktop = installed_binary(install / "releases" / candidate["revision"] / "kareero.exe", release["desktop"], version)
    pid = candidate["desktop"]["pid"]
    process = windows.observe(pid)
    windows.ordinary(process, seat)
    require(type(pid) is int and pid > 0 and process["started"] == candidate["desktop"]["started"] and
            windows.window_owned(pid) and binary(Path(process["image"])) == desktop | {"path": process["image"]},
            "live_installed_desktop_mismatch")
    launch_subject = desktop_review_subject(approval_subject, process, launcher, desktop, seat)
    launch = prerequisite_review(journal, reviewers["desktop"], "desktop-observer", launch_subject,
                                  evidence.get("desktop"))
    desktop_facts = {"launcher": public_binary(launcher) | {"packageVersion": version},
                     "payload": public_binary(desktop) | {"packageVersion": version},
                     "nativeSameUserSession": True, "nonElevatedMedium": True, "visibleOwnedWindow": True}
    journal.complete("desktop", desktop_facts | {"normalLaunchWitness": launch},
                     {"process": process, "launcher": launcher, "payload": desktop})
    identity = facts | {"image": image, "desktop": desktop_facts, "architecture": "ARM64"}
    return identity, seat, [author, *(reviewers[role]["witness"].strip().casefold() for role in
                                    APPROVAL_ROLES)]


def com_call(instance, index, result, *arguments):
    table = C.cast(instance, C.POINTER(C.POINTER(C.c_void_p))).contents
    method = C.WINFUNCTYPE(result, C.c_void_p, *arguments)(table[index])
    return lambda *values: method(instance, *values)


@contextmanager
def com_object(open_object, *arguments):
    obj = C.c_void_p()
    status = open_object(*arguments, C.byref(obj))
    require(status >= 0 and obj, "enabled_font_catalog_unavailable")
    try:
        yield obj
    finally:
        com_call(obj, 2, C.c_uint32)()  # IUnknown::Release


def enabled_font_files():
    """Resolve enabled physical faces in the ordinary user's DirectWrite catalog."""
    dwrite = C.WinDLL("dwrite", use_last_error=True)
    factory_id = uuid.UUID("b859ee5a-d838-4b5b-a2e8-1adc7d93db48").bytes_le  # IDWriteFactory
    loader_id = uuid.UUID("b2d9f3ec-c9fe-4a11-a2ec-d86208f7c0a2").bytes_le  # IDWriteLocalFontFileLoader
    ref = C.POINTER(C.c_void_p)
    status = C.c_int32
    create = api(dwrite, "DWriteCreateFactory", status, C.c_uint32, C.c_void_p, ref)
    enabled = set()
    streams = {}
    with com_object(create, 1, factory_id) as factory:  # DWRITE_FACTORY_TYPE_ISOLATED
        get_collection = com_call(factory, 3, status, ref, W.BOOL)  # GetSystemFontCollection
        with com_object(lambda out: get_collection(out, True)) as collection:
            count_families = com_call(collection, 3, C.c_uint32)
            get_family = com_call(collection, 4, status, C.c_uint32, ref)
            for number in range(count_families()):
                with com_object(get_family, number) as group:
                    count = com_call(group, 4, C.c_uint32)()  # IDWriteFontList::GetFontCount
                    get_font = com_call(group, 5, status, C.c_uint32, ref)
                    for index in range(count):
                        with com_object(get_font, index) as font:
                            if com_call(font, 10, C.c_uint32)():  # IDWriteFont::GetSimulations
                                continue
                            with com_object(com_call(font, 13, status, ref)) as face:  # CreateFontFace
                                get_files = com_call(face, 4, status, C.POINTER(C.c_uint32), ref)
                                files = C.c_uint32()
                                require(get_files(C.byref(files), None) >= 0, "enabled_font_catalog_unavailable")
                                require(files.value == 1, "enabled_font_file_count_unresolved")
                                with com_object(get_files, C.byref(files)) as file:
                                    require(files.value == 1, "enabled_font_file_count_unresolved")
                                    path, digest = local_font_reference(file, loader_id, streams)
                                    enabled.add((path, com_call(face, 5, C.c_uint32)(), digest))  # GetIndex
    return enabled


def local_font_reference(file, loader_id, streams):
    ref = C.POINTER(C.c_void_p)
    status = C.c_int32
    key_ptr, size = C.c_void_p(), C.c_uint32()
    get_key = com_call(file, 3, status, ref, C.POINTER(C.c_uint32))  # GetReferenceKey
    require(get_key(C.byref(key_ptr), C.byref(size)) >= 0 and key_ptr and 0 < size.value <= 65536,
            "enabled_font_reference_unavailable")
    with com_object(com_call(file, 4, status, ref)) as loader:  # GetLoader
        with com_object(com_call(loader, 0, status, C.c_void_p, ref), loader_id) as local:
            length = C.c_uint32()
            get_length = com_call(local, 4, status, C.c_void_p, C.c_uint32, C.POINTER(C.c_uint32))
            require(get_length(key_ptr, size, C.byref(length)) >= 0 and 0 < length.value < 32768,
                    "enabled_font_path_unavailable")
            path = C.create_unicode_buffer(length.value + 1)
            get_path = com_call(local, 5, status, C.c_void_p, C.c_uint32, W.LPWSTR, C.c_uint32)
            require(get_path(key_ptr, size, path, len(path)) >= 0 and path.value, "enabled_font_path_unavailable")
        path = Path(path.value)
        cache_key = (path, C.string_at(key_ptr, size.value))
        if cache_key not in streams:
            open_stream = com_call(loader, 3, status, C.c_void_p, C.c_uint32, ref)  # CreateStreamFromKey
            with com_object(open_stream, key_ptr, size) as stream:
                streams[cache_key] = font_stream_digest(stream)
        return path, streams[cache_key]


def font_stream_digest(stream):
    length = C.c_uint64()
    size = com_call(stream, 5, C.c_int32, C.POINTER(C.c_uint64))  # GetFileSize
    require(size(C.byref(length)) >= 0 and 0 < length.value <= 64 * 1024**2, "enabled_font_stream_unavailable")
    ref = C.POINTER(C.c_void_p)
    read = com_call(stream, 3, C.c_int32, ref, C.c_uint64, C.c_uint64, ref)  # ReadFileFragment
    release = com_call(stream, 4, None, C.c_void_p)  # ReleaseFileFragment
    digest = hashlib.sha256()
    for offset in range(0, length.value, 1024 * 1024):
        count = min(1024 * 1024, length.value - offset)
        fragment, context = C.c_void_p(), C.c_void_p()
        require(read(C.byref(fragment), offset, count, C.byref(context)) >= 0, "enabled_font_stream_unavailable")
        try:
            require(fragment, "enabled_font_stream_unavailable")
            digest.update(C.string_at(fragment, count))
        finally:
            release(context)
    return digest.hexdigest()


def measured_font_faces(fonts):
    faces = []
    for face in fonts:
        if b"glyf" not in face.tables:
            continue
        unit, outlines = face.signatures()
        try:
            names = face.names()
        except (Hold, KeyError, UnicodeError):
            # An unnamed match must still prevent a false unique attribution.
            names = {"faceIndex": face.index, "namesUnavailable": True}
        faces.append((unit, outlines, names))
    return faces


def font_inventory(face_cache):
    import winreg

    fonts = None
    registrations = []
    for scope, hive in (("machine", winreg.HKEY_LOCAL_MACHINE), ("user", winreg.HKEY_CURRENT_USER)):
        try:
            reg = winreg.OpenKey(hive, r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts")
        except FileNotFoundError:
            require(scope == "user", "windows_fonts_registry_unavailable")
            continue
        with reg:
            for index in range(winreg.QueryInfoKey(reg)[1]):
                name, data, kind = winreg.EnumValue(reg, index)
                if kind not in (winreg.REG_SZ, winreg.REG_EXPAND_SZ):
                    continue
                path = Path(os.path.expandvars(data))
                if not path.is_absolute():
                    if fonts is None:
                        directory = C.create_unicode_buffer(32768)
                        size = api(C.WinDLL("kernel32"), "GetWindowsDirectoryW", W.UINT, W.LPWSTR, W.UINT)(
                            directory, len(directory))
                        require(0 < size < len(directory), "windows_font_directory_missing")
                        fonts = Path(directory.value) / "Fonts"
                    path = fonts / path
                if path.suffix.casefold() in (".ttf", ".ttc", ".otf", ".otc"):
                    registrations.append((scope, name, kind, data, str(path)))
    enabled = enabled_font_files()
    catalog = {}
    for path, index, digest in enabled:
        catalog.setdefault(path, set()).add((index, digest))
    by_id, files = {}, []
    for path in sorted({Path(row[-1]) for row in registrations} | catalog.keys()):
        try:
            entry = snapshot(path, 64 * 1024**2)
            identity = tuple(entry.facts["identity"])
            digest = entry.public["sha256"]
            require(all(measured == digest for _, measured in catalog.get(path, ())), "enabled_font_file_changed")
            if digest not in face_cache:
                fonts = list(sfnt_faces(entry.data))
                face_cache[digest] = (len(fonts), measured_font_faces(fonts))
            count, measurements = face_cache[digest]
            require(all(0 <= index < count for index, _ in catalog.get(path, ())), "enabled_font_face_index_changed")
            faces = by_id.setdefault(identity, [])
            if not faces:
                faces.extend({"unit": unit, "outlines": outlines, "public": entry.public | names,
                              "identity": entry.facts["identity"], "enabled": False}
                             for unit, outlines, names in measurements)
            require(all(face["public"]["sha256"] == digest for face in faces), "enabled_font_file_changed")
            for face in faces:
                face["enabled"] |= (face["public"]["faceIndex"], digest) in catalog.get(path, ())
            files.append({"path": str(path), **entry.facts})
        except (OSError, Hold, IndexError, struct.error, KeyError) as error:
            if isinstance(error, FileNotFoundError) and path not in catalog:
                continue  # Registration points to no existing file in this account.
            raise Hold("enabled_font_inventory_unresolved") from error
    inventory = [face for faces in by_id.values() for face in faces]
    require(inventory, "enabled_font_inventory_missing")
    return inventory, {"registered": sorted(registrations), "files": files,
                       "enabled": [(str(path), index, digest) for path, index, digest in sorted(enabled)]}


def font_file_binding(face, identity):
    return key({"face": face, "identity": identity})


class Tools:
    def __init__(self, record, candidate, seat, windows, journal):
        self.windows = windows
        self.seat = seat
        self.candidate = candidate
        journal.begin("tools")
        windows.no_existing_writer()
        self.writer = writer_path(Path(record["soffice"]))
        msi = snapshot(Path(record["msi"]), 1024**3, False)
        require(msi.facts["sha256"] == WRITER_MSI, "writer_msi_digest_mismatch")
        self.allowed = {}
        for file in [self.writer, *map(Path, record["renderers"])]:
            observed = binary(file)
            require(observed["versions"] and all(tuple(version[:3]) == WRITER_VERSION for version in observed["versions"]),
                    "writer_binary_version_mismatch")
            require(file == self.writer or (file.parent == self.writer.parent and
                                             file.name.casefold() in {"soffice.bin", "soffice.exe"}),
                    "writer_installation_path_mismatch")
            require(file.name.casefold() not in self.allowed, "ambiguous_writer_image")
            self.allowed[file.name.casefold()] = observed
        writer_facts = {name: public_binary(row) for name, row in self.allowed.items()}
        prepared_images = {"msi": msi.public, "images": writer_facts}
        journal.record("writer-identities-measured", prepared_images, {"msi": msi.facts, "images": self.allowed})
        evidence = record.get("decisionEvidence", {})
        preparation = prerequisite_review(journal, record.get("preparation"), "writer-preparer",
                                          key(prepared_images), evidence.get("preparation"))
        self.decoder, decoder_facts, raw_decoder = self.load_decoder(record)
        self.declared = record["fontRoles"]
        self.parsed_fonts = {}
        inventory, raw_fonts = self.observe_fonts()
        resolved, font_files = self.font_roles(inventory)
        normal = (resolved["regular"]["family"], resolved["regular"]["style"],
                  resolved["bold"]["family"], resolved["bold"]["style"]) == (
                      "Times New Roman", "Regular", "Times New Roman", "Bold") and len(resolved) == 2
        config = "times-new-roman" if normal else "substitution"
        witnesses = {"preparationWitness": preparation}
        if not normal:
            substitution = {"candidate": key(candidate), "enabledFonts": resolved, "fontConfiguration": config}
            journal.record("font-substitution-measured", substitution)
            witnesses["substitutionWitness"] = prerequisite_review(
                journal, record.get("substitution"), "independent-qa", key(substitution), evidence.get("substitution"))
        self.preflight = {"candidate": key(candidate), "msi": msi.public, "writer": writer_facts,
                          "decoder": decoder_facts, "fontConfiguration": config, "enabledFonts": resolved,
                          "fontFiles": font_files}
        journal.complete("tools", self.preflight | witnesses,
                         {"writer": self.allowed, "decoder": raw_decoder, "fontInventory": raw_fonts})

    def load_decoder(self, record):
        import importlib
        python_path = Path(sys.executable)
        python = binary(python_path)
        observed = self.windows.observe(os.getpid())
        self.windows.ordinary(observed, self.seat)
        require(binary(Path(observed["image"])) == python | {"path": observed["image"]}, "native_python_image_mismatch")
        wheel = snapshot(Path(record["wheel"]), 64 * 1024**2)
        require(wheel.facts["sha256"] == PDFIUM_WHEEL, "pdfium_wheel_digest_mismatch")
        root = Path(record["decoderRoot"])
        packages = ("pypdfium2", "pypdfium2_raw")
        require(not any(name in sys.modules for name in packages), "decoder_preloaded")
        with zipfile.ZipFile(io.BytesIO(wheel.data)) as archive:
            require(len(archive.namelist()) == len(set(archive.namelist())), "decoder_wheel_members_ambiguous")
            members = {n for n in archive.namelist() if n.split("/")[0] in packages and not n.endswith("/")}
            require(PDFIUM_MEMBER in members, "native_pdfium_wheel_member_missing")
            for package in packages:
                regular_path(root / package)
                present = {p.relative_to(root).as_posix() for p in (root / package).rglob("*") if not p.is_dir()}
                require(present == {n for n in members if n.startswith(package + "/")}, "decoder_stage_members_mismatch")
            for name in members:
                require(snapshot(root / name, 64 * 1024**2).data == zip_entry(archive, name, 64 * 1024**2),
                        "decoder_stage_wheel_mismatch")
            member_data = zip_entry(archive, PDFIUM_MEMBER, 64 * 1024**2)
            member_pin = {"bytes": len(member_data), "sha256": sha(member_data)}
        sys.path.insert(0, str(root))
        try:
            pdfium = importlib.import_module("pypdfium2")
            raw = pdfium.raw
        finally:
            sys.path.pop(0)
        wrapper = pdfium.PYPDFIUM_INFO
        require(wrapper.tag == DECODER_VERSION and not wrapper.n_commits and not wrapper.dirty,
                "pdfium_wrapper_version_mismatch")
        self.module_symbol = C.cast(raw.FPDF_LoadMemDocument64, C.c_void_p)
        dll = binary(self.windows.module_path(self.module_symbol), False)
        require(file_bytes(dll) == member_pin and
                snapshot(root / PDFIUM_MEMBER, 64 * 1024**2, False).facts["identity"] == dll["identity"],
                "loaded_pdfium_dll_mismatch")
        self.decoder_identity = {"process": observed, "python": python | {"path": observed["image"]}, "module": dll,
                                 "moduleAddress": self.module_symbol.value}
        build = pdfium.PDFIUM_INFO.tag
        require(re.fullmatch(r"\d+\.\d+\.\d+\.\d+", build),
                "pdfium_build_identity_missing")
        return Pdfium(raw), {"python": public_binary(python), "version": sys.version.split()[0],
                            "wrapper": DECODER_VERSION, "wheel": wheel.public, "wheelMember": PDFIUM_MEMBER,
                            "dll": public_binary(dll), "pdfiumBuild": build}, self.decoder_identity | {
                                "wheel": wheel.facts | {"path": record["wheel"]}, "wheelMember": member_pin}

    def verify_decoder(self):
        process = self.windows.observe(os.getpid())
        self.windows.ordinary(process, self.seat)
        measured = {"process": process, "python": binary(Path(process["image"])),
                    "module": binary(self.windows.module_path(self.module_symbol), False),
                    "moduleAddress": self.module_symbol.value}
        require(measured == self.decoder_identity,
                "loaded_pdfium_dll_changed", "failed")
        return measured

    def observe_fonts(self):
        return font_inventory(self.parsed_fonts)

    def font_roles(self, inventory):
        resolved, files = {}, {}
        for role, pin in self.declared.items():
            require(role in ("regular", "bold") or re.fullmatch(r"fallback-[a-z][a-z0-9-]{0,30}", role),
                    "invalid_font_role")
            found = [face for face in inventory if not face["public"].get("namesUnavailable") and
                     font_face_identity(face["public"]) == font_face_identity(pin)]
            require(len(found) == 1 and found[0]["enabled"], "configured_enabled_font_missing")
            resolved[role] = found[0]["public"]
            files[role] = font_file_binding(resolved[role], found[0]["identity"])
        require(set(resolved) >= {"regular", "bold"}, "font_roles_missing")
        require(len({font_face_identity(face) for face in resolved.values()}) == len(resolved), "ambiguous_font_roles")
        return resolved, files

    def render(self, path, profile, output, timeout):
        def observe(process):
            self.windows.ordinary(process, self.seat)
            image = Path(process["image"])
            expected = self.allowed.get(image.name.casefold())
            require(expected and binary(image) == expected | {"path": str(image)}, "live_writer_image_mismatch")
            return process | {"binary": expected}

        args = writer_arguments(self.writer, path, profile, output)
        result = self.windows.run_job(args, profile.parent, timeout, observe, is_writer=True)
        if result["launched"] and not result["timeout"] and not result["issue"] and result["exit"] == 0:
            images = {Path(p["image"]).name.casefold() for p in result["processes"]}
            if images != set(self.allowed):
                result["issue"] = Hold("writer_rendering_process_unobserved")
        return result

    def effective(self, pages, inventory, runs):
        effective = reconcile_fonts(pages, inventory, self.declared, runs)
        return key(self.preflight | {"selectedFonts": effective})


def load_expectations():
    document = (HERE / "expectations.md").read_text(encoding="utf-8")
    blocks = re.findall(r"^<!-- (short|flowing|replacement) page (\d+) -->\n```text\n(.*?)\n```", document, re.M | re.S)
    model = {name: {"ledger": [], "pages": []} for name in SPECIMENS}
    for name, number, block in blocks:
        pages = model[name]["pages"]
        require(int(number) == len(pages) + 1 and block == block.strip(), "invalid_expectation_pagination")
        model[name]["ledger"].extend(block.splitlines())
        pages.append({"text": normalized(block), "lines": boundary_lines(block)})
    require([len(model[name]["pages"]) for name in SPECIMENS] == [1, 2, 1], "reviewed_expectations_missing")
    return model


def writer_path(path):
    require(path.name.casefold() == "soffice.com" and path.is_file(), "writer_unavailable")
    return regular_path(path)


def landmarks(name, ledger):
    if name == "flowing":
        return {1: {"title": ledger[0], "label": ledger[1], "label-content": ledger[2],
                    "page-one-end": "I logged the last batch for the morning shift."},
                2: {"page-two-start": "I checked the first crate for the afternoon shift.",
                    "preceding": "I marked the crates ready for the next shift.", "final": ledger[-1]}}
    regions = {"title": ledger[0], "label": ledger[1], "accent": ledger[2], "final": ledger[-1]}
    if name == "short":
        regions["clip-interior"] = "café"
    return {1: regions}


def validate_regions(name, expected, regions, pages):
    required = landmarks(name, expected["ledger"])
    require(set(regions) == {str(number) for number in required}, "reference_page_regions_missing")
    accepted = {}
    for number, locators in required.items():
        page = pages[number - 1]
        width, height = page.geometry["points"]
        items = regions[str(number)]
        require(set(items) == set(locators), "reference_landmarks_missing")
        for label, text in locators.items():
            rect = items[label]["rect"]
            require(set(items[label]) == {"text", "rect"} and items[label]["text"] == text and
                    len(rect) == 4 and all(type(v) in (float, int) and math.isfinite(v) for v in rect) and
                    0 <= rect[0] < rect[2] <= width and 0 <= rect[1] < rect[3] <= height,
                    "invalid_reference_landmark")
        if "clip-interior" in items:
            left, top, right, bottom = items["accent"]["rect"]
            x0, y0, x1, y1 = items["clip-interior"]["rect"]
            require(left < x0 < x1 < right and top < y0 < y1 < bottom and x1 - x0 <= 8 and y1 - y0 <= 10,
                    "clip_is_not_localized")
        accepted[number] = items
    return accepted


def inspect_pages(decoder, pdf, root):
    root.mkdir()
    pages, artifacts = [], []
    for number, page in enumerate(decoder.pages(pdf), 1):
        files = {name: root / f"page-{number}.{extension}" for name, extension in
                 (("image", "png"), ("text", "txt"), ("geometry", "json"), ("runs", "runs.json"))}
        write_new(files["image"], png(page.rgb, *page.extent))
        write_new(files["text"], page.text.encode())
        save_json(files["geometry"], page.geometry)
        save_json(files["runs"], [{k: v for k, v in run.items() if k != "embedded"} |
                                 {"embeddedSha256": sha(run["embedded"]) if run["embedded"] else None}
                                 for run in page.fonts])
        if page.geometry["crop"] != page.geometry["media"]:
            # Supplement the untouched full raster with a full-size crop outline.
            outline = bytearray(page.rgb)
            x0, _, _, y1 = page.geometry["media"]
            left, bottom, right, top = page.geometry["crop"]
            w, h = page.extent
            a, b, c, d = centers((left - x0, y1 - top, right - x0, y1 - bottom), w, h)
            for x in range(a, c):
                for y in (b, d - 1):
                    offset = (y * w + x) * 3
                    outline[offset:offset + 3] = b"\xe0\0\0"
            for y in range(b, d):
                for x in (a, c - 1):
                    offset = (y * w + x) * 3
                    outline[offset:offset + 3] = b"\xe0\0\0"
            files["cropOutline"] = root / f"page-{number}.crop.png"
            write_new(files["cropOutline"], png(outline, w, h))
        artifacts.append({name: artifact(root.parent.parent, path, allow_empty=name == "text")
                          for name, path in files.items()})
        pages.append(page)
    return pages, artifacts


def read_pages(root, records, observations):
    require(len(records) == len(observations) and records, "reference_pages_missing")
    pages = []
    for index, (files, facts) in enumerate(zip(records, observations, strict=True), 1):
        require({"geometry", "text", "image", "runs"} <= files.keys(), "reference_page_artifacts_missing")
        geometry = strict_json(artifact_read(root, files["geometry"]))
        raw_text = artifact_read(root, files["text"], allow_empty=True).decode()
        image = artifact_read(root, files["image"])
        page = Page(geometry, raw_text, read_png(image, *geometry["raster"]), [])
        require(facts["page"] == index and facts["pixelSha256"] == page.pixel_digest and
                facts["geometry"] == geometry and facts["text"] == normalized(raw_text) and
                facts["boundaryLines"] == boundary_lines(raw_text), "reference_page_identity_mismatch", "failed")
        for label in files.keys() - {"geometry", "text", "image"}:
            artifact_read(root, files[label])
        pages.append(page)
    return pages


def writer_arguments(executable, staged, profile, output):
    return [executable, "-env:UserInstallation=" + profile.as_uri(), "--headless", "--convert-to",
            "pdf:writer_pdf_Export", "--outdir", output, staged]


def conversion_fault_arguments(case, python):
    return [python, "-I", "-B", "-c",
            "raise SystemExit(19)" if case == "conversion-failed" else "import time; time.sleep(1200)"]


def stage_output(journal, case, source, source_path, binding, launch, stale=None, deadline=DEADLINE,
                 reopen=None, parse=None, session=None, guard=None, verify_decoder=None, custody=None):
    journal.begin("ready")
    out = journal.root / "restricted" / "output"
    profile = journal.root / "restricted" / "profile"
    stage = journal.root / "restricted" / "staged"
    for directory in (out, profile, stage):
        directory.mkdir()
        regular_path(directory)
    staged = stage / FILENAME
    write_new(staged, source.data)
    staged.chmod(stat.S_IREAD if os.name == "nt" else 0o400)
    with (guard or writer_input_guard)(staged) as opened:
        return convert_staged(journal, case, source, source_path, binding, launch, stale, deadline,
                              reopen, parse, session, opened, staged, profile, out, verify_decoder, custody)


def record_interruption(journal):
    if not journal.interrupted:
        journal.interrupted = True
        journal.record("operator-stop-observed", {"stage": journal.stage})


def verify_pdf_write_interval(facts, launch, exit_ns):
    require(type(launch) is int and type(exit_ns) is int and 0 < launch <= exit_ns,
            "conversion_exit_time_unobserved")
    require(launch <= facts["createdNs"] <= exit_ns, "pdf_creation_outside_owned_conversion", "failed")
    require(launch <= facts["modifiedNs"] <= exit_ns, "pdf_write_outside_owned_conversion", "failed")


def recheck_stale_output(journal, path, injected):
    try:
        opened = snapshot(path, MAX_PDF, False)
    except KeyboardInterrupt:
        journal.record("stale-output-rechecked", {"disposition": "interrupted"})
        record_interruption(journal)
        return "interrupted"
    except FileNotFoundError:
        journal.record("stale-output-rechecked", {"disposition": "missing"})
        return "missing"
    except (OSError, Hold) as error:
        issue = log_issue(journal, error)
        journal.record("stale-output-rechecked", {"disposition": "unavailable", "reason": issue.reason})
        return "unavailable"
    disposition = "retained" if opened.facts == injected.facts else "changed"
    journal.record("stale-output-rechecked", {"disposition": disposition, "stale": opened.public}, opened.facts)
    return disposition


def reaped_nonzero(conversion):
    return (conversion["cleanup"] is True and conversion["launched"] is True and
            (conversion["exit"] or any(conversion["treeExitCodes"])))


def convert_staged(journal, case, source, source_path, binding, launch, stale, deadline, reopen, parse,
                   session, opened, staged, profile, out, verify_decoder, custody):
    staged_identity = snapshot(staged, 512 * 1024, opened=opened)
    verify_source(staged_identity, binding)
    proof = profile / "write-check"
    write_new(proof, b"writable\n")
    proof.unlink()
    old = out / PDF_NAME
    prior_failure = None
    try:
        if case == "output-occupied":
            write_new(old, stale)
        if list(out.iterdir()):
            recorded = snapshot(old, MAX_PDF)
            journal.record("occupied-output", {"stale": recorded.public, "launch": False},
                           {"file": recorded.facts, "staged": staged_identity.facts})
            raise Hold("output_occupied", "failed")
        empty_checked = time.monotonic_ns()
        journal.complete("ready", {"profileFreshWritable": True, "outputEmpty": True,
                                   "stagedGuardHeld": True, "staged": staged_identity.public},
                         {"staged": staged_identity.facts, "emptyCheckedMonotonicNs": empty_checked})
        journal.begin("conversion")
        injected = None
        if case in ("conversion-failed", "conversion-timeout"):
            write_new(old, stale)
            injected = snapshot(old, MAX_PDF)
            journal.record("stale-injected", {"stale": injected.public, "afterEmptyCheck": True},
                           {"file": injected.facts, "injectedMonotonicNs": time.monotonic_ns()})
        journal.session_blocked = True
        if session is not None:
            session.claim()
        try:
            result = launch(staged, profile, out, deadline)
        except NoConversionLaunch as refusal:
            evidence = {"reason": refusal.reason, "processCreationReached": False}
            reader_release = refusal.reader_release
            restricted = None
            reader_clear = False
            if reader_release is not None:
                reader_clear = reader_release["released"] is True
                evidence["readerCleanup"] = "released" if reader_clear else "unresolved"
                restricted = {"readerRelease": reader_release}
            elif refusal.reader_not_acquired:
                reader_clear = True
                evidence["readerCleanup"] = "not-acquired"
                restricted = {"readerAcquisition": "not-acquired"}
            journal.record("conversion-not-launched", evidence, restricted)
            if refusal.reason == "conversion_interrupted":
                record_interruption(journal)
            if not reader_clear:
                raise
            if session is None:
                journal.session_blocked = False
            else:
                session.release(journal)
            require(not journal.interrupted or refusal.reason == "conversion_interrupted", "conversion_interrupted")
            raise
        public = {k: result[k] for k in ("launched", "timeout", "cleanup", "terminatedOwnedTree", "exit",
                                         "treeExitCodes", "deadlineSeconds")}
        public["deadlineProof"] = result.get("deadlineProof")
        public["finalAccounting"] = result.get("finalAccounting")
        public["issue"] = result["issue"].reason if result["issue"] else None
        public["processes"] = [public_binary(p["binary"]) | {"nativeSameUserSession": True, "nonElevatedMedium": True}
                               for p in result["processes"]]
        raw = {k: result.get(k) for k in ("launchNs", "exitNs", "processExitNs", "processExitCodes", "observedNs",
               "rootPid", "controllerPid", "processes", "invocation", "launchMonotonicNs", "termination",
               "cleanupObservedNs", "finalAccounting", "zeroActiveMonotonicNs", "cleanupObservedMonotonicNs",
               "observedMonotonicNs")}
        if (reader_release := result.get("readerRelease")) is not None:
            public["readerCleanup"] = "released" if reader_release["released"] is True else "unresolved"
            raw["readerRelease"] = reader_release
        if raw["processExitCodes"] is not None:
            raw["processExitCodes"] = {str(pid): code for pid, code in raw["processExitCodes"].items()}
        if raw["processExitNs"] is not None:
            raw["processExitNs"] = {str(pid): exited for pid, exited in raw["processExitNs"].items()}
        disposition = None
        unproved = None
        try:
            disposition = conversion_disposition(public, raw, case, deadline, custody)
        except Hold as error:
            unproved = "timeout_control_unobserved" if case == "conversion-timeout" else error.reason
        if disposition:
            public["failureDisposition"] = disposition
        if result["issue"] and result["issue"].outcome == "failed":
            prior_failure = result["issue"]
        journal.record("conversion-observed", public, raw)
        if prior_failure is None and disposition:
            prior_failure = Hold(disposition, "failed")
        if result["cleanup"]:
            if session is None:
                journal.session_blocked = False
            else:
                session.release(journal)
        if result.get("interrupted") or (result["issue"] and result["issue"].reason == "conversion_interrupted"):
            record_interruption(journal)
        require(result["cleanup"], "conversion_cleanup_unconfirmed")
        stale_disposition = recheck_stale_output(journal, old, injected) if injected else None
        if result["issue"]:
            raise prior_failure if prior_failure and result["issue"].outcome != "failed" else result["issue"]
        if unproved:
            raise Hold(unproved)
        if case == "conversion-timeout":
            require(disposition == "conversion_timeout", "timeout_control_unobserved")
        if disposition == "conversion_timeout":
            require(stale_disposition not in ("changed", "missing"), "stale_control_identity_changed", "failed")
            raise prior_failure
        if not result["launched"] or result["exit"] is None:
            raise Hold("conversion_launch_unconfirmed")
        if result["exit"] or any(result["treeExitCodes"]):
            require(disposition == "conversion_nonzero", "writer_nonzero_exit_unproved" if case is None else
                    "conversion_control_nonzero_exit_unproved")
            require(case != "conversion-failed" or
                    (stale_disposition not in ("changed", "missing") and result["exit"] == 19),
                    "stale_control_unexpected_exit", "failed")
            raise prior_failure
        require(not journal.interrupted, "conversion_interrupted")
        require(not journal.session_blocked, "session_marker_removal_failed")
        journal.complete("conversion", public)
        journal.begin("fresh_pdf")
        require([entry.name for entry in out.iterdir()] == [PDF_NAME], "fresh_pdf_missing_or_extra_output", "failed")
        converted = snapshot(old, MAX_PDF)
        try:
            verify_pdf_write_interval(converted.facts, result["launchNs"], result["exitNs"])
        except Hold as issue:
            journal.record("pdf-freshness-rejected", {"reason": issue.reason}, converted.facts)
            raise
        stable = journal.root / "inspection.pdf"
        write_new(stable, converted.data)
        frozen = snapshot(stable, MAX_PDF)
        require(snapshot(old, MAX_PDF).facts == converted.facts and frozen.public == converted.public,
                "pdf_snapshot_mismatch", "failed")
        journal.record("pdf-snapshot-opened", frozen.public, {"output": converted.facts, "snapshot": frozen.facts})
        if verify_decoder:
            measured = verify_decoder()
            journal.record("pdf-parse-decoder-observed", {"pdf": frozen.public, "decoderSha256": key(measured)}, measured)
        if parse:
            try:
                parse(frozen.data)
            except Hold as issue:
                if issue.outcome == "failed":
                    prior_failure = issue
                    journal.record("pdf-parse-failed", {"reason": issue.reason, "pdf": frozen.public})
                raise
        journal.complete("fresh_pdf", frozen.public, {"output": converted.facts, "snapshot": frozen.facts})
        return stable, frozen
    except Hold as issue:
        if issue.outcome == "failed":
            prior_failure = issue
        raise
    except (OSError, KeyboardInterrupt) as error:
        if isinstance(error, KeyboardInterrupt):
            record_interruption(journal)
        if prior_failure is None:
            observed = event_facts(journal.observations, "conversion-observed")
            if observed and observed[-1].get("failureDisposition"):
                prior_failure = Hold(observed[-1]["failureDisposition"], "failed")
        if prior_failure:
            if isinstance(error, OSError):
                log_issue(journal, error)
            raise prior_failure from error
        raise
    finally:
        try:
            after_source = snapshot(source_path, 512 * 1024)
            after_staged = snapshot(staged, 512 * 1024, opened=opened)
            if after_source.facts != source.facts or after_staged.facts != staged_identity.facts:
                journal.record("source-change-observed",
                               {"retainedChanged": after_source.facts != source.facts,
                                "stagedChanged": after_staged.facts != staged_identity.facts},
                               {"retained": after_source.facts, "staged": after_staged.facts})
                raise Hold("source_changed_after_attempt", "failed")
            if reopen:
                fresh_path, verified = reopen()
                require(verified.public == after_source.public, "native_source_changed_after_attempt", "failed")
                journal.record("source-reopened-after", verified.public,
                               native_readback(journal.root, fresh_path))
            journal.record("source-rechecked", after_source.public | {"stagedGuardHeld": True},
                           {"retained": after_source.facts, "staged": after_staged.facts})
        except (Exception, KeyboardInterrupt) as error:
            if isinstance(error, KeyboardInterrupt):
                record_interruption(journal)
            issue = error if isinstance(error, Hold) else Hold(
                "conversion_interrupted" if isinstance(error, KeyboardInterrupt) else "evidence_unavailable")
            journal.record("source-recheck-failed", {"reason": issue.reason, "outcome": issue.outcome})
            expected_refusal = (prior_failure and case not in ("conversion-failed", "conversion-timeout") and
                                STAGE_CONTROLS.get(case) == (journal.stage, prior_failure.reason))
            if prior_failure and not expected_refusal and issue.outcome != "failed":
                raise prior_failure from error
            raise


def control_detected(case, evaluation, expected, clean_evaluation):
    _, number, target = PAGE_CONTROLS[case]
    rows = evaluation["pages"]
    failures = evaluation["failures"]
    row = rows[number - 1] if len(rows) >= number else None
    if row is None:
        return False
    for i, (actual, original) in enumerate(zip(rows, clean_evaluation["pages"]), 1):
        if i != number and any(actual[field] != original[field] for field in
                              ("geometry", "text", "boundaryLines", "pixelSha256")):
            return False
    if case == "extra":
        return (len(rows) == 3 and row["text"] and row["frame"]["ink"]["pixels"] and
                all(a["text"] == b["text"] for a, b in zip(rows[:2], clean_evaluation["pages"], strict=True)) and
                failures == [{"page": 3, "check": target}])
    if len(rows) != len(expected) or not failures or any(f["page"] != number for f in failures):
        return False
    if row["geometry"] != clean_evaluation["pages"][number - 1]["geometry"]:
        return False
    if case == "clip":
        return (evaluation["wholeText"] == clean_evaluation["wholeText"] and
                row["boundaryLines"] == expected[0]["lines"] and
                {f.get("landmark") for f in failures} <= {"accent", "clip-interior"} and
                any(f.get("landmark") == target and f["check"] == "region-mask" and f["changedPixels"] > 0
                    for f in failures) and
                0 <= row["regions"]["clip-interior"]["observed"]["pixels"] <
                row["regions"]["clip-interior"]["expected"]["pixels"])
    if case == "blank":
        return (not row["text"] and not row["frame"]["ink"]["pixels"] and
                any(f["check"] == "blank-page" for f in failures))
    expected_text = expected[number - 1]["text"]
    preceding = row["regions"]["preceding"]
    final = row["regions"]["final"]
    if case == "missing-tail":
        tail = expected[number - 1]["lines"][-1]
        return (row["text"] == expected_text.removesuffix(tail).rstrip() and row["frame"]["ink"]["pixels"] > 0
                and final["changedPixels"] and not final["observed"]["pixels"])
    a = "I marked the crates ready for the next shift."
    b = "I reconciled the final stock count with the handover notes."
    return (expected_text.endswith(a + " " + b) and
            row["text"] == expected_text.removesuffix(a + " " + b) + b + " " + a and
            preceding["changedPixels"] > 0 and final["changedPixels"] > 0)


def make_fault_launcher(tools, case, python):
    def launch(_path, profile, _out, deadline):
        def observe(process):
            tools.windows.ordinary(process, tools.seat)
            found = binary(Path(process["image"]))
            require(found == python, "control_python_changed")
            return process | {"binary": found}

        return tools.windows.run_job(conversion_fault_arguments(case, python["path"]), profile.parent, deadline,
                                     observe, is_writer=False)
    return launch


def event_facts(events, name):
    return [event["facts"] for event in events if event["event"] == name]


def event_steps(events):
    return [f"{entry['event']}:{entry['facts']['stage']}" if entry["event"] in ("began", "completed")
            else entry["event"] for entry in events]


def stage_control_proof(case, events, link, replacement):
    parent = link["cleanParent"]
    steps = event_steps(events)
    source_steps = ["opened", "completed:candidate", "completed:desktop", "began:source",
                    "requested-and-opened", "native-readback-before"]
    # The stage helper also supports a portable source double without a native receipt.
    if "native-readback-before" not in steps:
        source_steps.remove("native-readback-before")
    if case == "wrong-version":
        original = link["specimen"]
        return (steps == source_steps + ["replacement-original-tuple-refused"] and
                replacement["filename"] == original["filename"] and
                all(replacement[field] != original[field] for field in ("fileVersionId", "sha256")) and
                event_facts(events, "replacement-original-tuple-refused") == [
                    {"requested": original, "opened": replacement,
                     "bytes": {"bytes": replacement["byteCount"], "sha256": replacement["sha256"]}}])
    if case == "writer-unavailable":
        return (steps == source_steps + ["completed:source", "began:tools", "writer-unavailable"] and
                event_facts(events, "writer-unavailable") == [{"launch": False}])
    if case == "output-occupied":
        return bool(steps == source_steps + ["completed:source", "began:tools", "completed:tools",
                    "began:ready", "occupied-output", "source-reopened-after", "source-rechecked"] and
                    parent and event_facts(events, "occupied-output") == [
            {"stale": {k: parent[k] for k in ("sha256", "bytes")}, "launch": False}])
    conversions = event_facts(events, "conversion-observed")
    if len(conversions) != 1 or not parent or len(event_facts(events, "source-rechecked")) != 1:
        return False
    stale = file_bytes(parent)
    if (event_facts(events, "stale-injected") != [{"stale": stale, "afterEmptyCheck": True}] or
            event_facts(events, "stale-output-rechecked") != [{"disposition": "retained", "stale": stale}]):
        return False
    observed, = conversions
    exit_code = observed["exit"]
    if not (observed["launched"] and observed["cleanup"] and
            observed["finalAccounting"] == {"active": 0, "total": 1} and observed["treeExitCodes"] == [exit_code]):
        return False
    if case == "conversion-failed":
        return exit_code == 19 and not observed["timeout"] and not observed["terminatedOwnedTree"]
    proof = observed["deadlineProof"]
    return bool(observed["timeout"] and observed["terminatedOwnedTree"] and proof and
                proof["active"] == proof["total"] == 1 and proof["terminationAccepted"] and
                proof["secondsAfterCutoff"] >= 0 and exit_code == proof["terminationCode"] != 0)


def attempt(run, label, name, store, tools, expectations, reference=None, control=None, clean=None):
    intended = store.bindings[name]
    observed_name = "replacement" if control == "wrong-version" else name
    root = run.root / label
    link = {"run": run.run_id, "attempt": label, "case": control or name, "specimen": intended,
            "configurationPreflight": key(tools.preflight), "candidate": tools.preflight["candidate"],
            "reference": reference["key"] if reference else None, "cleanParent": clean["pdf"] if clean else None}
    journal = Journal(root, link)
    for check in ("candidate", "desktop"):
        journal.complete(check, {"run": run.run_id, "candidate": tools.preflight["candidate"]})
    stale = clean["data"] if clean else None
    pdf_file = None
    report_fields = {"attempt": link, "expectedControl": control, "controlDetected": False,
                     "inspection": "unobserved"}
    if control in PAGE_CONTROLS:
        _, page, landmark = PAGE_CONTROLS[control]
        report_fields["controlExpectation"] = {"page": page, "landmark": landmark}
    elif control in STAGE_CONTROLS:
        stage, reason = STAGE_CONTROLS[control]
        report_fields["controlExpectation"] = {"stage": stage, "reason": reason}
    try:
        journal.begin("source")
        path, native = store.reopen(observed_name, journal.root / "restricted" / "before")
        journal.record("requested-and-opened", {"requested": intended, "opened": store.bindings[observed_name],
                                                "bytes": native.public}, {"file": native.facts})
        if isinstance(store, NativeStore):
            journal.record("native-readback-before", native.public, native_readback(root, path))
        if control == "wrong-version":
            replacement = store.bindings[observed_name]
            verify_source(native, replacement)
            try:
                verify_source(native, intended)
            except Hold as error:
                if error.reason == STAGE_CONTROLS[control][1]:
                    journal.record("replacement-original-tuple-refused", {"requested": intended,
                                   "opened": replacement, "bytes": native.public})
                raise
        else:
            verify_source(native, intended)
        journal.complete("source", native.public)
        journal.begin("tools")
        if control == "writer-unavailable":
            try:
                writer_path(journal.root / "absent-writer" / "soffice.com")
            except Hold as error:
                if error.reason == STAGE_CONTROLS[control][1]:
                    journal.record("writer-unavailable", {"launch": False})
                raise
        decoder_identity = tools.verify_decoder()
        journal.complete("tools", {"configurationPreflight": key(tools.preflight)})
        if control in PAGE_CONTROLS:
            require(sha(stale) == clean["pdf"]["sha256"], "control_parent_mismatch", "failed")
            data = derivative(stale, control, clean["pages"][PAGE_CONTROLS[control][1] - 1 if control != "extra" else 1].geometry,
                              reference["regions"].get(PAGE_CONTROLS[control][1], {}))
            pdf_file = journal.root / "inspection.pdf"
            write_new(pdf_file, data)
            require(snapshot(path, 512 * 1024).facts == native.facts, "control_source_changed", "failed")
            fresh_path, confirmed = store.reopen(name, journal.root / "restricted" / "after")
            require(confirmed.public == native.public, "control_native_source_changed", "failed")
            journal.record("controlled-derivative", {"parent": clean["pdf"], "derivative": sha(data),
                                                     "retained": confirmed.public}, native_readback(root, fresh_path))
        else:
            if control is None:
                inventory, before_fonts = tools.observe_fonts()
                journal.record("font-inventory-before", {"sha256": key(before_fonts)}, before_fonts)
                require(tools.font_roles(inventory) == (tools.preflight["enabledFonts"], tools.preflight["fontFiles"]),
                        "attempt_font_files_changed")
            launch = (make_fault_launcher(tools, control, decoder_identity["python"])
                      if control in ("conversion-failed", "conversion-timeout") else tools.render)
            pdf_file, frozen = stage_output(journal, control, native, path, intended, launch, stale,
                                            reopen=lambda: store.reopen(name, journal.root / "restricted" / "after"),
                                            parse=tools.decoder.validate, session=tools.conversion_session,
                                            verify_decoder=tools.verify_decoder,
                                            custody=(tools.allowed, decoder_identity, tools.seat))
            if control is None:
                _, after_fonts = tools.observe_fonts()
                journal.record("font-inventory-after", {"sha256": key(after_fonts)}, after_fonts)
                require(before_fonts == after_fonts, "font_inventory_changed_during_conversion")
            data = frozen.data
        require(control not in STAGE_CONTROLS, "stage_control_expected_refusal_missing", "failed")
        pdf = artifact(run.root, pdf_file)
        report_fields["pdf"] = pdf
        journal.begin("decoded")
        before_decode = tools.verify_decoder()
        pages, images = inspect_pages(tools.decoder, data, journal.root / "pages")
        require(snapshot(pdf_file, MAX_PDF).public == {"sha256": sha(data), "bytes": len(data)},
                "pdf_snapshot_changed", "failed")
        decoder_proof = {"before": before_decode, "after": tools.verify_decoder()}
        require(before_decode and decoder_proof["after"] == before_decode, "decoder_observation_missing")
        report_fields["pageArtifacts"] = images
        journal.complete("decoded", {"attemptSha256": key(link), "pdf": pdf, "pages": images,
                                     "decoderProofSha256": key(decoder_proof)}, decoder_proof)
        journal.begin("page_checks")
        expected = expectations[name]["pages"]
        evaluation = compare_pages(pages, expected, reference["regions"] if reference else {},
                                   reference["pages"] if reference else None)
        report_fields["evaluation"] = evaluation
        journal.complete("page_checks", evaluation)
        if control in PAGE_CONTROLS:
            detected = bool(control_detected(control, evaluation, expected, clean["evaluation"]))
            report_fields.update(controlDetected=detected, inspection="failed" if evaluation["failures"] else "observed")
            require(detected, "page_control_did_not_demonstrate_expected_defect", "failed")
        else:
            if evaluation["failures"]:
                report_fields["inspection"] = "failed"
                raise Hold("positive_page_comparison_failed", "failed")
            journal.begin("fonts")
            runs = []
            try:
                configuration = tools.effective(pages, inventory, runs)
            finally:
                journal.record("font-runs-measured", {"runs": runs})
                if any(run["role"] is None for run in runs):
                    report_fields["fontSubstitutionObserved"] = True
            journal.complete("fonts", {"configuration": configuration, "runs": runs})
            if reference:
                require(configuration == reference["configuration"], "scored_configuration_changed", "failed")
            report_fields.update(configuration=configuration, inspection="automated-checks-met")
    except (Hold, OSError, KeyError, ValueError, TypeError, IndexError, struct.error,
            ET.ParseError, zipfile.BadZipFile, zlib.error, subprocess.SubprocessError, KeyboardInterrupt) as error:
        if isinstance(error, KeyboardInterrupt):
            record_interruption(journal)
        issue = log_issue(journal, error)
        detected = (control in STAGE_CONTROLS and STAGE_CONTROLS[control] == (journal.stage, issue.reason) and
                    stage_control_proof(control, journal.observations, link, store.bindings.get("replacement")))
        if detected:
            report_fields.update(controlDetected=True, inspection="withheld")
        elif issue.outcome == "failed":
            journal.record("attempt-failed", {"reason": issue.reason})
        return journal.finish("control-detected" if detected else issue.outcome, issue.reason,
                              sessionBlocked=journal.session_blocked, operatorStopped=journal.interrupted,
                              **report_fields), None
    # A stop during receipt creation belongs to the parent. The child's journal is final here.
    if control in PAGE_CONTROLS:
        return journal.finish("control-detected", "expected_page_defect", **report_fields), None
    result = journal.finish("automated-checks-met", "independent_review_pending", **report_fields)
    return result, {"data": data, "pdf": pdf, "pages": pages, "evaluation": evaluation}


def log_issue(journal, error):
    if isinstance(error, Hold):
        return error
    journal.record("restricted-error", {"category": type(error).__name__}, {"detail": str(error)[:2000]})
    return Hold("interrupted" if isinstance(error, KeyboardInterrupt) else "evidence_unavailable")


def bound_input(root, leaf, digest):
    data = snapshot(root / leaf, MAX_PDF)
    require(data.facts["sha256"] == hex_digest(digest), "previous_manifest_digest_mismatch", "failed")
    return strict_json(data.data), data.public


def reviewed_input(root, leaf, digest):
    result, public = bound_input(root, leaf, digest)
    check_journal(root, result)
    return result, public


def read_numbered_journal(root, entries):
    require(entries, "previous_journal_missing")
    events = []
    previous = 0
    for event in entries:
        observation = strict_json(artifact_read(root, event))
        number = JOURNAL_LEAF.fullmatch(event["path"])
        require(number and int(number[1]) == previous + 1 and number[2] == observation["event"],
                "journal_event_order_changed", "failed")
        previous = int(number[1])
        if observation["event"] in ("font-inventory-before", "font-inventory-after"):
            require(observation["facts"]["sha256"] == event.get("restrictedSha256"), "font_inventory_proof_missing")
        if "restrictedSha256" in event:
            local = snapshot(root / "restricted" / Path(event["path"]).name, MAX_PDF)
            require(local.facts["sha256"] == event["restrictedSha256"], "restricted_journal_changed", "failed")
            observation["restricted"] = strict_json(local.data)
        events.append(observation)
    require({path.name for path in root.iterdir() if JOURNAL_LEAF.fullmatch(path.name)} ==
            {event["path"] for event in entries}, "journal_event_order_changed", "failed")
    if events[0] == {"event": "opened", "facts": {"phase": "score"}}:
        require([i for i, observation in enumerate(events) if observation["event"] == "score-closed"] ==
                [len(events) - 1], "journal_event_order_changed", "failed")
    return events


def check_journal(root, result, *, reopen_failed_source=False):
    events = read_numbered_journal(root, result["journal"])
    for event in events:
        if event["event"] == "prerequisite-evidence-retained":
            private = event.get("restricted")
            require(private, "prerequisite_review_evidence_missing")
            facts = event["facts"]
            require(decision(private["decision"], facts["role"], private["subject"]) == facts and
                    private["artifact"]["path"] == prerequisite_copy(facts),
                    "prerequisite_review_binding_changed", "failed")
            raw = review_evidence(private["original"], facts["evidenceSha256"])
            require(artifact_read(root, private["artifact"]) == raw.data,
                    "prerequisite_review_evidence_changed", "failed")
    failed_source = False
    if reopen_failed_source and result["outcome"] == "failed" and result["reason"] == "source_changed_after_attempt":
        change = single_observation(events, "source-change-observed", restricted=True)
        initial = single_observation(events, "requested-and-opened", restricted=True)
        failure = single_observation(events, "source-recheck-failed")
        failed_source = change["restricted"]["retained"] != initial["restricted"]["file"]
        require(change["facts"]["retainedChanged"] is failed_source and
                (failed_source or change["facts"]["stagedChanged"] is True) and
                failure["facts"] == {"reason": "source_changed_after_attempt", "outcome": "failed"} and
                events.index(initial) < events.index(change) < events.index(failure),
                "source_failure_observation_changed", "failed")
    for event in events:
        if event["event"] in ("native-readback-before", "source-reopened-after", "controlled-derivative") and "restricted" in event:
            if event["event"] == "native-readback-before" and failed_source:
                # The changed source is the measured failure. Retain its original receipt and pinned observation.
                artifact_read(root, event["restricted"]["receipt"], 512 * 1024)
            else:
                event["readback"] = {name: artifact_read(root, entry, 512 * 1024)
                                     for name, entry in event["restricted"].items()}
    if event_facts(events, "opened") in ([{"phase": "reference"}], [{"phase": "score"}]):
        verify_run_prerequisites(events, result)
    return events


def verify_run_prerequisites(events, result):
    prerequisites = [event for event in events if event["event"] == "prerequisite-evidence-retained"]

    def verified(summary, role, subject, checkpoint):
        matching = [event for event in prerequisites if event["facts"] == summary]
        require(len(matching) == 1, "prerequisite_review_evidence_missing")
        evidence = matching[0]
        require(evidence["facts"]["role"] == role and evidence["restricted"]["subject"] == subject and
                events.index(evidence) < events.index(checkpoint), "prerequisite_review_subject_changed", "failed")
        return evidence["restricted"]["decision"]

    stages = completed_events(events)
    if "candidate" not in stages:
        return
    checkpoint = single_observation(events, "completed", "candidate", restricted=True)
    observed, private = checkpoint["facts"]["observation"], checkpoint["restricted"]
    facts = {field: observed[field] for field in APPROVAL_FIELDS}
    driver, fixture = private["driver"], private["fixture"]
    approval, image = key(facts), observed["image"]
    require(facts["specification"] == SPECIFICATION and observed["architecture"] == fixture["machine"] == "ARM64" and
            all(facts[field] == file_bytes(private[field]) for field in ("package", "manifest")) and
            facts["fixture"] == {"source": facts["revision"], "tree": facts["tree"], "executable": file_bytes(fixture)} and
            image["label"] == "windows-11-arm" and re.fullmatch(r"[0-9][0-9.]+", image["version"]) and
            type(image["build"]) is int and image["build"] >= 22000 and type(image["ubr"]) is int and image["ubr"] >= 0 and
            process_identity_observed(driver) and ordinary_process(driver, driver) and private["implementationAuthor"],
            "candidate_prerequisite_observation_changed", "failed")
    verified(observed["specApproval"], "independent-qa", SPECIFICATION, checkpoint)
    approvals = [verified(summary, role, approval, checkpoint)
                 for summary, role in zip(observed["decisions"], APPROVAL_ROLES, strict=True)]
    independent(approvals, [private["implementationAuthor"]])
    verified(observed["runnerWitness"], "runner-observer", runner_review_subject(approval, image, driver), checkpoint)
    if "desktop" not in stages:
        return
    desktop = single_observation(events, "completed", "desktop", restricted=True)
    desktop_facts = desktop["facts"]["observation"]
    process, launcher, payload = (desktop["restricted"][field] for field in ("process", "launcher", "payload"))
    version = facts["productVersion"]
    expected_version = [*map(int, version.split(".")), 0]
    require(process_identity_observed(process) and ordinary_process(process, driver) and
            Path(process["image"]) == Path(payload["path"]) and launcher["machine"] == payload["machine"] == "ARM64" and
            private["installedPins"] == {"launcher": file_bytes(launcher), "payload": file_bytes(payload)} and
            all(image["versions"] is None or image["versions"] == [expected_version] * 2 for image in (launcher, payload)) and
            desktop_facts == {"launcher": public_binary(launcher) | {"packageVersion": version},
                              "payload": public_binary(payload) | {"packageVersion": version},
                              "nativeSameUserSession": True, "nonElevatedMedium": True, "visibleOwnedWindow": True,
                              "normalLaunchWitness": desktop_facts["normalLaunchWitness"]},
            "desktop_prerequisite_observation_changed", "failed")
    verified(desktop_facts["normalLaunchWitness"], "desktop-observer",
             desktop_review_subject(approval, process, launcher, payload, driver), desktop)
    candidate = facts | {"image": image, "architecture": "ARM64",
                         "desktop": {k: v for k, v in desktop_facts.items() if k != "normalLaunchWitness"}}
    require(result.get("candidate") == candidate or
            result.get("candidate") is None and result["outcome"] == "incomplete" and not event_facts(events, "run-bound"),
            "candidate_prerequisite_observation_changed", "failed")
    if "tools" not in stages:
        return
    tools = single_observation(events, "completed", "tools", restricted=True)
    config = tools["facts"]["observation"]
    measured = single_observation(events, "writer-identities-measured", restricted=True)
    writer = measured["restricted"]["images"]
    images = {"msi": file_bytes(measured["restricted"]["msi"]),
              "images": {name: public_binary(image) for name, image in writer.items()}}
    require(config["candidate"] == key(candidate) and images["msi"]["sha256"] == WRITER_MSI and
            measured["facts"] == images == {"msi": config["msi"], "images": config["writer"]} and
            writer == tools["restricted"]["writer"] and "soffice.com" in writer and
            all(Path(image["path"]).name.casefold() == name and image["machine"] == "ARM64" and
                image["versions"] and all(tuple(version[:3]) == WRITER_VERSION for version in image["versions"])
                for name, image in writer.items()) and
            events.index(measured) < events.index(tools), "writer_prerequisite_observation_changed", "failed")
    verified(config["preparationWitness"], "writer-preparer", key(images), tools)
    if config["fontConfiguration"] == "substitution":
        substitution = {field: config[field] for field in ("candidate", "enabledFonts", "fontConfiguration")}
        require(event_facts(events, "font-substitution-measured") == [substitution], "font_substitution_review_missing")
        verified(config["substitutionWitness"], "independent-qa", key(substitution), tools)


def read_attempt(run_root, entry, *, reopen_failed_source=False):
    result = strict_json(artifact_read(run_root, entry))
    events = check_journal(run_root / Path(entry["path"]).parent, result, reopen_failed_source=reopen_failed_source)
    reopen_attempt_artifacts(run_root, result)
    return result, events


def reopen_attempt_artifacts(run_root, result):
    if "pdf" in result:
        artifact_read(run_root, result["pdf"])
    for page in result.get("pageArtifacts", []):
        for kind, file in page.items():
            artifact_read(run_root, file, allow_empty=kind == "text")


REFERENCE_QA = ("native-custody", "tool-configuration", "ordered-text-and-breaks", "landmark-rectangles")
REFERENCE_DESIGN = ("page-fit", "native-raster", "accents-and-punctuation", "no-clip-overlap-or-overflow",
                    "title-and-label-adjacency", "page-break-continuity", "readable-text-alternative")
FINAL_QA = ("candidate-and-authority", "native-custody", "ordinary-processes-and-tools", "effective-fonts",
            "fresh-conversion", "page-geometry-and-frame", "ordered-text-and-landmarks", "repeats-and-version-isolation",
            "evidence-closure", "applicable-ux-test-and-security-evidence")


def reference_proposal(journal, cases, expectations):
    run_root = Path(cases["referenceRun"])
    seed, _ = bound_input(run_root, "result.json", cases["referenceRunSha256"])
    require(seed["outcome"] == "reference-captured" and seed["procedure"] == procedure_identity(),
            "reference_run_not_eligible")
    events = check_journal(run_root, seed)
    context = strict_json(artifact_read(run_root, seed["nativeContext"]))
    session = context["session"]
    preflight, writer, decoder, closed = reference_capture_tools(seed, events, session)
    require(set(seed["attempts"]) == set(SPECIMENS) and set(cases["regions"]) == set(SPECIMENS),
            "reference_version_set_incomplete")
    proposals = {}
    for name, closing in zip(SPECIMENS, closed, strict=True):
        entry = seed["attempts"][name]
        result, attempt_events = read_attempt(run_root, entry)
        link = result["attempt"]
        require(result["outcome"] == "automated-checks-met" and link["candidate"] == key(seed["candidate"]) and
                entry["path"] == f"{name}/result.json" and link["run"] == seed["run"] and
                link["attempt"] == link["case"] == name and
                link["configurationPreflight"] == key(preflight) and
                link["reference"] is None and link["cleanParent"] is None and
                result["configuration"] == seed["configuration"][name] and
                closing == {"attempt": name, "result": entry, "outcome": "automated-checks-met",
                            "lastCompletedStage": "fonts"} and
                event_facts(attempt_events, "opened") == [link],
                "reference_attempt_not_eligible")
        pages = verified_clean_attempt(run_root, result, attempt_events, preflight, writer, decoder, session,
                                       expectations[name]["pages"], {})
        regions = validate_regions(name, expectations[name], cases["regions"][name], pages)
        compared = compare_pages(pages, expectations[name]["pages"], regions)
        require(not compared["failures"], "reference_landmark_or_page_invalid", "failed")
        proposals[name] = {"specimen": result["attempt"]["specimen"], "attempt": result["attempt"],
                           "attemptResult": seed["attempts"][name], "expected": expectations[name],
                           "regions": cases["regions"][name], "pdf": result["pdf"], "pages": result["pageArtifacts"],
                           "measurements": compared["pages"], "configuration": result["configuration"]}
    verified_context, bindings = read_native_context(run_root, seed, expectations)
    require(verified_context == context and all(proposals[name]["specimen"] == bindings[name] for name in SPECIMENS),
            "reference_capture_binding_changed", "failed")
    journal.finish("reference-proposed", "reference_reviews_pending", candidate=seed["candidate"], createdAtNs=time.time_ns(),
                   procedure=seed["procedure"], sourceRunSha256=cases["referenceRunSha256"], references=proposals,
                   requiredQa=list(REFERENCE_QA), requiredProductDesign=list(REFERENCE_DESIGN))


REVIEW_ROLES = ("independent-qa", "product-design")
REFERENCE_CHECKS = dict(zip(REVIEW_ROLES, (REFERENCE_QA, REFERENCE_DESIGN)))
REFERENCE_SUBJECT_FIELDS = ("candidate", "candidateSha256", "sourceRunSha256", "proposalSha256",
                            "reviewSubject", "referenceInputs")
SCORE_SUBJECT_FIELDS = ("candidate", "scoredRun", "reviewSubject", "frozenReference", "scoreOutcome", "evidenceRoot")


def open_review_subject(journal, subject, checks):
    journal.progress.update(subject)
    journal.begin("review")
    journal.record("review-subject-opened", {"subject": subject, "checks": checks})


def review_status(value, role, subject, checks, created):
    progress = {}
    if isinstance(value, dict):
        progress["decisionSha256"] = key(value)
        if value.get("outcome") in ("met", "failed", "unobserved"):
            progress["submittedOutcome"] = value["outcome"]
        if isinstance(value.get("findings"), list):
            progress["findingCount"] = len(value["findings"])
    try:
        review = decision(value, role, subject, checks, created)
    except Hold as issue:
        outcome = "unobserved" if issue.reason == "independent_review_unobserved" else issue.outcome
        return progress | {"outcome": outcome, "reason": issue.reason}, None, issue
    return progress | {"outcome": "incomplete", "reason": "review_decision_unconfirmed"}, review, None


ADVERSE_REVIEW_REASONS = ("independent_review_failed", "independent_review_unobserved")
UNCONFIRMED_REVIEW_EVIDENCE = ("review_evidence_unavailable", "review_evidence_digest_mismatch",
                               "review_evidence_interrupted")


def review_subject_evidence(journal, read_subject, *args):
    try:
        source = read_subject(journal.root, journal.progress, *args)
    except (Hold, OSError, KeyError, ValueError, TypeError, IndexError, AttributeError, KeyboardInterrupt) as error:
        issue = log_issue(journal, error)
        if isinstance(error, KeyboardInterrupt):
            record_interruption(journal)
        if issue.outcome == "failed":
            journal.failed_reason = journal.failed_reason or issue.reason
        journal.record("review-subject-unverified", {"reason": issue.reason, "outcome": issue.outcome})
        return None, issue
    journal.record("review-subject-verified", {"reviewSubject": journal.progress["reviewSubject"]})
    return source, None


def keep_review(journal, cases, leaf, checks, created, subject_verified):
    reviewers = cases.get("decisions", {})
    paths = cases.get("decisionEvidence", {})
    private = journal.root / "restricted" / leaf
    sources = private.with_name(f"{private.stem}-sources.json")
    save_json(private, reviewers)
    save_json(sources, paths)
    submission = {"reviewSubject": journal.progress["reviewSubject"], "decisionRecord": artifact(journal.root, private),
                  "decisionSources": artifact(journal.root, sources)}
    journal.record("review-submission-retained", submission)
    bound, dispositions, evidence, issues = [], {}, {}, []
    journal.progress.update(submission, decisions=bound, reviewDispositions=dispositions, reviewEvidence=evidence)
    observations = {role: review_status(reviewers.get(role), role, submission["reviewSubject"], checks[role], created)
                    for role in REVIEW_ROLES}
    for _, _, issue in observations.values():
        if issue and issue.outcome == "failed":
            journal.failed_reason = journal.failed_reason or issue.reason
    interrupted = journal.interrupted
    for role, (progress, review, issue) in observations.items():
        proof = None
        if review or progress["reason"] in ADVERSE_REVIEW_REASONS:
            try:
                if interrupted:
                    raise KeyboardInterrupt
                raw = review_evidence(paths.get(role), reviewers[role]["evidenceSha256"])
                destination = private.with_name(f"{private.stem}-{role}.evidence")
                write_new(destination, raw.data)
                entry = artifact(journal.root, destination)
                require(artifact_read(journal.root, entry) == raw.data, "review_evidence_digest_mismatch", "failed")
                proof = {"role": role, "artifact": entry}
                journal.record("review-evidence-retained", proof)
            except (Hold, OSError, TypeError, KeyboardInterrupt) as error:
                interrupted = interrupted or isinstance(error, KeyboardInterrupt)
                reason = "review_evidence_interrupted" if interrupted else "review_evidence_unavailable"
                evidence_issue = (error if isinstance(error, Hold) and error.reason == "review_evidence_digest_mismatch"
                                  else Hold(reason))
                progress["evidence"] = evidence_issue.reason
                issue = issue or evidence_issue
                if evidence_issue.outcome == "failed":
                    journal.failed_reason = journal.failed_reason or evidence_issue.reason
        confirmed = progress
        if proof and proof in event_facts(journal.observations, "review-evidence-retained"):
            evidence[role] = proof["artifact"]
            if review and not interrupted:
                confirmed = (progress | {"outcome": "met", "reason": "review_decision_bound"} if subject_verified else
                             progress | {"evidence": "review_subject_unverified"})
        observed = {"role": role, **confirmed}
        try:
            journal.record("review-decision-observed", observed)
        except KeyboardInterrupt:
            interrupted = True
            if observed not in event_facts(journal.observations, "review-decision-observed"):
                confirmed = progress | {"evidence": "review_evidence_interrupted"} if role in evidence else progress
                journal.record("review-decision-interrupted", {"role": role, **confirmed})
        dispositions[role] = confirmed
        if confirmed["outcome"] == "met":
            bound.append(review)
        if issue:
            issues.append(issue)
    if interrupted:
        record_interruption(journal)
    return bound, issues


def review_evidence(path, digest):
    require(isinstance(path, str) and path, "review_evidence_unavailable")
    data = snapshot(Path(path), MAX_PDF)
    require(data.public["sha256"] == hex_digest(digest), "review_evidence_digest_mismatch", "failed")
    return data


def opened_review_subject(events, report, phase, fields):
    require(event_facts(events, "opened") == [{"phase": phase}], "review_phase_changed", "failed")
    opened = single_observation(events, "review-subject-opened")
    require(opened["facts"]["subject"] == {field: report[field] for field in fields} and
            events.index(opened) > events.index(single_observation(events, "began", "review")),
            "review_subject_journal_binding_changed", "failed")
    return opened


def reopen_review_intake(root, report, events, opened, checks, created):
    require(key(opened["facts"]["checks"]) == key(checks), "review_subject_checks_changed", "failed")
    submissions = event_facts(events, "review-submission-retained")
    decision_events = [event for event in events
                       if event["event"] in ("review-decision-observed", "review-decision-interrupted")]
    kept = event_facts(events, "review-evidence-retained")
    if not submissions:
        require(not decision_events and not kept and not any(field in report for field in
                    ("decisionRecord", "decisionSources", "reviewDispositions", "reviewEvidence", "decisions")),
                "review_submission_binding_changed", "failed")
        return [], {}
    submission = single_observation(events, "review-submission-retained")
    validations = [event for event in events
                   if event["event"] in ("review-subject-verified", "review-subject-unverified")]
    require(checks is not None and submissions == [{field: report[field] for field in
            ("reviewSubject", "decisionRecord", "decisionSources")}] and
            len(validations) == 1 and events.index(opened) < events.index(validations[0]) < events.index(submission),
            "review_submission_binding_changed", "failed")
    verified = validations[0]["event"] == "review-subject-verified"
    if verified:
        require(validations[0]["facts"] == {"reviewSubject": report["reviewSubject"]},
                "review_submission_binding_changed", "failed")
    reviews = strict_json(artifact_read(root, report["decisionRecord"]))
    paths = strict_json(artifact_read(root, report["decisionSources"]))
    dispositions, retained, bound = {}, {}, []
    previous = submission
    for event in decision_events:
        observed = event["facts"]
        role = observed["role"]
        require(role in REVIEW_ROLES and role not in dispositions and events.index(previous) < events.index(event),
                "review_disposition_binding_changed", "failed")
        value = reviews.get(role)
        progress, review, _ = review_status(value, role, report["reviewSubject"], checks[role], created)
        proofs = [item for item in events if item["event"] == "review-evidence-retained" and
                  item["facts"]["role"] == role]
        can_retain = review or progress["reason"] in ADVERSE_REVIEW_REASONS
        if proofs:
            require(can_retain and len(proofs) == 1 and
                    events.index(previous) < events.index(proofs[0]) < events.index(event),
                    "retained_review_evidence_binding_changed", "failed")
            entry = proofs[0]["facts"]["artifact"]
            raw = review_evidence(paths.get(role), value["evidenceSha256"])
            require(artifact_read(root, entry) == raw.data, "retained_review_evidence_changed", "failed")
            retained[role] = entry
            if observed.get("evidence") == "review_evidence_interrupted":
                require(event_facts(events, "operator-stop-observed") == [{"stage": "review"}],
                        "review_disposition_binding_changed", "failed")
                progress["evidence"] = "review_evidence_interrupted"
            elif review and verified and event["event"] == "review-decision-observed":
                bound.append(review)
                progress.update(outcome="met", reason="review_decision_bound")
            elif review:
                require(not verified, "review_disposition_binding_changed", "failed")
                progress["evidence"] = "review_subject_unverified"
        elif can_retain:
            require(observed.get("evidence") in UNCONFIRMED_REVIEW_EVIDENCE,
                    "review_evidence_disposition_missing", "failed")
            progress["evidence"] = observed["evidence"]
        require(observed == {"role": role, **progress}, "review_disposition_binding_changed", "failed")
        dispositions[role] = progress
        previous = event
    require(len(kept) == len(retained) and tuple(dispositions) == REVIEW_ROLES and
            dispositions == report["reviewDispositions"] and retained == report["reviewEvidence"] and
            bound == report["decisions"], "review_disposition_binding_changed", "failed")
    return bound, reviews


def verify_review_result(report, events):
    closing = single_observation(events, "review-closed")
    require(closing == events[-1] and closing["facts"] == {
        "resultSha256": key({field: value for field, value in report.items() if field != "journal"}),
        "historySha256": key(report["journal"][:-1])}, "review_result_journal_binding_changed", "failed")
    verify_observed_stages(report, events, "review_result_journal_binding_changed")
    failed = report.get("scoreOutcome") == "failed" or any(
        row["outcome"] == "failed" or row.get("evidence") == "review_evidence_digest_mismatch"
        for row in report.get("reviewDispositions", {}).values())
    require(not failed or report["outcome"] == "failed", "review_result_journal_binding_changed", "failed")


def review_open(journal, reason):
    journal.finish("failed" if journal.failed_reason else "incomplete", reason, **journal.progress)


def freeze_reference(journal, cases, expectations):
    proposal_root = Path(cases["proposal"])
    proposal, _ = bound_input(proposal_root, "result.json", cases["proposalSha256"])
    require(proposal["outcome"] == "reference-proposed" and proposal["procedure"] == procedure_identity(),
            "reference_proposal_not_eligible")
    original_root = Path(cases["referenceRun"])
    subject = {"candidate": proposal["candidate"], "candidateSha256": key(proposal["candidate"]),
               "sourceRunSha256": proposal["sourceRunSha256"],
               "proposalSha256": cases["proposalSha256"], "reviewSubject": cases["proposalSha256"]}
    path = journal.root / "restricted" / "reference-inputs.json"
    save_json(path, {"proposal": str(proposal_root), "referenceRun": str(original_root),
                     "proposalSha256": subject["proposalSha256"], "sourceRunSha256": subject["sourceRunSha256"]})
    subject["referenceInputs"] = artifact(journal.root, path)
    open_review_subject(journal, subject, REFERENCE_CHECKS)
    verified, subject_issue = review_subject_evidence(journal, read_reference_subject, expectations)
    decisions, issues = keep_review(journal, cases, "reference-decisions.json", REFERENCE_CHECKS,
                                    proposal["createdAtNs"], verified is not None)
    if subject_issue:
        raise subject_issue
    if journal.interrupted:
        raise KeyboardInterrupt
    if issues:
        review_open(journal, "independent_reference_review_open")
        return
    _, context, proposal, source, _ = verified
    frozen = journal.progress | {"procedure": proposal["procedure"], "nativeContext": source["nativeContext"],
                                 "proposedAtNs": proposal["createdAtNs"], "frozenAtNs": time.time_ns(),
                                 "references": {name: entry | {"key": reference_key(subject, name, decisions, context)}
                                                for name, entry in proposal["references"].items()}}
    independent([cases["decisions"][role] for role in REVIEW_ROLES], source_exclusions(original_root, source))
    journal.complete("review", {"referenceDecisions": decisions})
    journal.finish("reference-frozen", "eligible_for_scoring", **frozen)


def procedure_identity():
    return {"driver": snapshot(Path(__file__).absolute(), MAX_PDF).facts["sha256"],
            "expectations": snapshot(HERE / "expectations.md", MAX_PDF).facts["sha256"], "specification": SPECIFICATION}


def source_exclusions(root, result):
    data = snapshot(root / "restricted" / "reviewer-exclusions.json", 65536)
    require(data.facts["sha256"] == result["reviewerExclusionsSha256"], "reviewer_exclusions_changed", "failed")
    exclusions = strict_json(data.data)
    events = check_journal(root, result)
    candidate = single_observation(events, "completed", "candidate", restricted=True)
    approved = {event["facts"]["role"]: event["restricted"]["decision"]["witness"].strip().casefold()
                for event in events if event["event"] == "prerequisite-evidence-retained" and
                event["facts"] in candidate["facts"]["observation"]["decisions"]}
    require(exclusions == [candidate["restricted"]["implementationAuthor"], *(approved[role] for role in APPROVAL_ROLES)],
            "reviewer_exclusions_changed", "failed")
    return exclusions


def reference_key(frozen, name, decisions, context):
    return key({"proposal": frozen["proposalSha256"], "specimen": name, "decisions": decisions,
                "nativeContext": key(context), "procedure": procedure_identity()})


def reference_capture_tools(source, events, session):
    preflight, writer, decoder = run_tools_observation(events, session)
    closed = event_facts(events, "attempt-closed")
    require(event_facts(events, "opened") == [{"phase": "reference"}] and
            event_facts(events, "run-bound") == [{"id": source["run"], "procedure": source["procedure"]}] and
            preflight["candidate"] == key(source["candidate"]) and
            preflight["fontConfiguration"] == source["fontConfiguration"] and len(closed) == len(SPECIMENS),
            "reference_capture_binding_changed", "failed")
    return preflight, writer, decoder, closed


def consume_reference(original, source, proposal, entries, bindings, expectations, events, session):
    require(set(entries) == set(proposal["references"]) == set(source["attempts"]) == set(SPECIMENS),
            "reference_version_set_incomplete")
    preflight, writer, decoder, closed = reference_capture_tools(source, events, session)
    refs = {}
    for name, closing in zip(SPECIMENS, closed, strict=True):
        entry = entries[name]
        result, attempt_events = read_attempt(original, entry["attemptResult"])
        require({k: v for k, v in entry.items() if k != "key"} == proposal["references"][name] and
                entry["attemptResult"]["path"] == f"{name}/result.json" and
                closing == {"attempt": name, "result": entry["attemptResult"],
                            "outcome": "automated-checks-met", "lastCompletedStage": "fonts"} and
                source["attempts"][name] == entry["attemptResult"] and result["attempt"] == entry["attempt"] and
                result["outcome"] == "automated-checks-met" and result["attempt"]["candidate"] == key(source["candidate"]) and
                result["attempt"]["run"] == source["run"] and result["attempt"]["attempt"] == name and
                result["attempt"]["case"] == name and result["attempt"]["reference"] is None and
                result["attempt"]["cleanParent"] is None and
                entry["specimen"] == result["attempt"]["specimen"] == bindings[name] and
                entry["expected"] == expectations[name] and result["pageArtifacts"] == entry["pages"] and
                result["pdf"] == entry["pdf"] and
                result["configuration"] == entry["configuration"] == source["configuration"][name],
                "frozen_reference_binding_changed", "failed")
        pages = verified_clean_attempt(original, result, attempt_events, preflight, writer, decoder, session,
                                       expectations[name]["pages"], {})
        regions = validate_regions(name, expectations[name], entry["regions"], pages)
        measurements = compare_pages(pages, expectations[name]["pages"], regions)
        require(not measurements["failures"] and measurements["pages"] == entry["measurements"],
                "frozen_reference_measurements_changed", "failed")
        refs[name] = entry | {"pages": pages, "regions": regions}
    return refs


def read_reference_subject(root, report, expectations, session=None):
    inputs = strict_json(artifact_read(root, report["referenceInputs"]))
    require(inputs["proposalSha256"] == report["proposalSha256"] == report["reviewSubject"] and
            inputs["sourceRunSha256"] == report["sourceRunSha256"], "reference_review_locator_changed", "failed")
    original = Path(inputs["referenceRun"])
    proposal, _ = reviewed_input(Path(inputs["proposal"]), "result.json", inputs["proposalSha256"])
    source, _ = bound_input(original, "result.json", inputs["sourceRunSha256"])
    events = check_journal(original, source)
    require(source["outcome"] == "reference-captured" and proposal["outcome"] == "reference-proposed" and
            source["candidate"] == proposal["candidate"] == report["candidate"] and
            report["candidateSha256"] == key(source["candidate"]) and
            source["procedure"] == proposal["procedure"] == procedure_identity() and
            proposal["sourceRunSha256"] == inputs["sourceRunSha256"], "reference_proposal_source_conflict", "failed")
    context, bindings = read_native_context(original, source, expectations, session)
    refs = consume_reference(original, source, proposal, report.get("references", proposal["references"]),
                             bindings, expectations, events, context["session"])
    source_exclusions(original, source)
    return original, context, proposal, source, refs


def reopen_reference_subject(root, report, expectations, session=None):
    """Reopen the original review subject, including from a stopped reference review."""
    review_events = check_journal(root, report)
    opened = opened_review_subject(review_events, report, "freeze", REFERENCE_SUBJECT_FIELDS)
    original, context, proposal, source, refs = read_reference_subject(root, report, expectations, session)
    bound, reviews = reopen_review_intake(root, report, review_events, opened, REFERENCE_CHECKS, proposal["createdAtNs"])
    verify_review_result(report, review_events)
    verified = [event["observation"] for event in event_facts(review_events, "completed") if event["stage"] == "review"]
    if report.get("outcome") == "reference-frozen":
        require(len(bound) == len(REVIEW_ROLES) and verified == [{"referenceDecisions": bound}] and
                source["nativeContext"] == report["nativeContext"] and proposal["createdAtNs"] == report["proposedAtNs"] and
                all(report["references"][name]["key"] == reference_key(report, name, bound, context) for name in SPECIMENS),
                "frozen_reference_review_changed", "failed")
        independent([reviews[role] for role in REVIEW_ROLES], source_exclusions(original, source))
    else:
        require("references" not in report and (not verified or
                len(bound) == len(REVIEW_ROLES) and verified == [{"referenceDecisions": bound}]),
                "stopped_reference_review_changed", "failed")
    return original, context, proposal, source, refs


def frozen_references(cases, candidate, expectations, session=None):
    freeze_root, original = Path(cases["frozen"]), Path(cases["referenceRun"])
    frozen, _ = reviewed_input(freeze_root, "result.json", cases["frozenSha256"])
    require(frozen["outcome"] == "reference-frozen" and frozen["procedure"] == procedure_identity() and
            frozen["candidate"] == candidate and 0 < frozen["frozenAtNs"] < time.time_ns(),
            "frozen_reference_ineligible")
    located, context, _, _, refs = reopen_reference_subject(freeze_root, frozen, expectations, session)
    require(located == original, "frozen_original_path_changed", "failed")
    return original, context, refs


def matrix_summary(results, repeats, substitutions, *, held=False):
    failed = [label for label, item in results.items()
              if item["outcome"] == "failed" or item["inspection"] == "failed" and not item["controlDetected"]]
    failed.extend(name for name, item in repeats.items() if not item["matches"])
    missing = [label for label, item in results.items()
               if item["outcome"] == "incomplete" or item.get("sessionBlocked") or item.get("operatorStopped")]
    finals = {name: "unqualified" for name in SPECIMENS}
    for name in SPECIMENS:
        if name in failed or any(item["attempt"]["specimen"]["specimen"] == name for label, item in results.items()
                                 if label in failed):
            finals[name] = "failed"
        elif not failed and not missing and not held and name in repeats:
            finals[name] = "independent-review-pending"
        else:
            finals[name] = "incomplete"
    return {"versions": finals, "failed": failed, "incomplete": missing,
            "timesNewRoman": "open" if substitutions else "pending"}


def score_close_facts(report):
    fields = ("outcome", "reason", "stoppedStage", "lastCompletedStage", "completed", "unobserved",
              "unqualifiedScope", "candidate", "procedure", "run", "frozenReference", "referenceInputs",
              "nativeContext", "fontConfiguration", "configuration", "versions", "timesNewRoman",
              "failed", "incomplete", "withheldAttempts", "stoppedCase", "stoppedAttempt",
              "stoppedAttemptJournal", "priorFailure")
    return {field: report[field] for field in fields if field in report}


def stopped_score_case(events, withheld, stage, child=None):
    closed = event_facts(events, "attempt-closed")
    started = event_facts(events, "case-started")
    if started and started[-1]["attempt"] in withheld:
        if child is not None:
            return {"attempt": started[-1]["attempt"], "stage": child["stoppedStage"],
                    "lastCompletedStage": child["lastCompletedStage"], "held": True,
                    "sessionBlocked": child.get("sessionBlocked", False)}
        return {"attempt": started[-1]["attempt"], "stage": stage, "held": True}
    for row in reversed(closed):
        if row["sessionBlocked"] or row["operatorStopped"] or row["outcome"] == "incomplete":
            return {"attempt": row["attempt"], "stage": row["stoppedStage"],
                    "lastCompletedStage": row["lastCompletedStage"], "held": True,
                    "sessionBlocked": row["sessionBlocked"]}
    if withheld:
        return {"attempt": withheld[0], "stage": stage, "held": True}
    return None


def stopped_child_receipt(root, events, withheld):
    started = event_facts(events, "case-started")
    if not started or started[-1]["attempt"] not in withheld:
        return None, None
    label = started[-1]["attempt"]
    path = f"{label}/result.json"
    try:
        opened = snapshot(root / path, MAX_PDF)
        pending = root / label / ".pending-result.json"
        try:
            staged = snapshot(pending, MAX_PDF, allow_empty=True)
        except FileNotFoundError:
            pass
        else:
            require(staged.facts["identity"] == opened.facts["identity"], "stopped_attempt_receipt_conflict", "failed")
        result = strict_json(opened.data)
        run = single_observation(events, "run-bound")["facts"]["id"]
        if (result["attempt"]["run"] == run and result["attempt"]["attempt"] == label and
                all(field in result for field in ("outcome", "stoppedStage", "lastCompletedStage", "journal"))):
            return {"path": path, **opened.public}, result
    except (Hold, OSError, KeyError, TypeError, ValueError):
        # A stop during receipt creation may leave no complete receipt to pin.
        pass
    return None, None


def stopped_attempt_from_journal(root, label, entries, *, reporting=False):
    child_root = root / label
    require(entries and all(JOURNAL_LEAF.fullmatch(entry["path"]) for entry in entries),
            "stopped_attempt_journal_unproved", "failed")
    events = read_numbered_journal(child_root, entries)
    link = single_observation(events, "opened")["facts"]
    control = next(control for attempt_label, _, control in SCORED_CASES if attempt_label == label)
    stages = completed_events(events)
    visited = [event["facts"]["stage"] for event in events if event["event"] in ("began", "completed")]
    failure = event_facts(events, "attempt-failed")
    source_failure = [row for row in event_facts(events, "source-recheck-failed") if row["outcome"] == "failed"]
    parse_failure = event_facts(events, "pdf-parse-failed")
    conversion_failures = [{"reason": row["failureDisposition"]} for row in
                           event_facts(events, "conversion-observed") if row.get("failureDisposition")]
    failures = failure or source_failure or parse_failure or conversion_failures
    try:
        blocked = prelaunch_session_blocked(events)
    except Hold as issue:
        if not reporting or issue.reason != "conversion_reader_release_unproved":
            raise
        # Retain the torn evidence even when its release observation cannot be verified.
        blocked = True
    if blocked is None:
        release = event_facts(events, "conversion-session-release-observed")
        blocked = not release[-1]["markerAbsent"] if release else "conversion" in visited
    result = {"attempt": link, "expectedControl": control, "journal": entries,
              "outcome": "failed" if failures else "incomplete",
              "reason": failures[-1]["reason"] if failures else "attempt_receipt_unpublished",
              "stoppedStage": visited[-1] if visited else None,
              "lastCompletedStage": stages[-1] if stages else None, "completed": stages,
              "unobserved": [stage for stage in STAGES if stage not in stages],
              "inspection": "withheld", "controlDetected": False,
              "operatorStopped": bool(event_facts(events, "operator-stop-observed")),
              "sessionBlocked": blocked}
    if "decoded" in stages:
        decoded = single_observation(events, "completed", "decoded")["facts"]["observation"]
        result.update(pdf=decoded["pdf"], pageArtifacts=decoded["pages"])
    if "page_checks" in stages:
        result["evaluation"] = single_observation(events, "completed", "page_checks")["facts"]["observation"]
    if "fonts" in stages:
        result["configuration"] = single_observation(events, "completed", "fonts")["facts"]["observation"]["configuration"]
    if any(run["role"] is None for row in event_facts(events, "font-runs-measured") for run in row["runs"]):
        result["fontSubstitutionObserved"] = True
    return result


def score_progress(root, events, font_configuration, stage):
    entries = {item["attempt"]: item["result"] for item in event_facts(events, "attempt-closed")}
    repeat_entries = {item["observation"]["version"]: item["observation"]["comparison"]
                      for item in event_facts(events, "completed") if item["stage"] == "repeat"}
    results = {label: strict_json(artifact_read(root, entry)) for label, entry in entries.items()}
    repeats = {name: strict_json(artifact_read(root, entry)) for name, entry in repeat_entries.items()}
    withheld = [label for label, *_ in SCORED_CASES if label not in entries]
    pending_entry, pending = stopped_child_receipt(root, events, withheld)
    pending_journal = None
    started = event_facts(events, "case-started")
    if pending is None and started and (label := started[-1]["attempt"]) in withheld:
        child = root / label
        if child.exists():
            paths = sorted((path for path in regular_path(child).iterdir() if JOURNAL_LEAF.fullmatch(path.name)),
                           key=lambda path: int(path.name.split("-", 1)[0]))
            if paths:
                pending_journal = []
                for path in paths:
                    entry = artifact(child, path)
                    restricted = child / "restricted" / path.name
                    if restricted.exists():
                        entry["restrictedSha256"] = artifact(child, restricted)["sha256"]
                    pending_journal.append(entry)
                pending = stopped_attempt_from_journal(root, label, pending_journal, reporting=True)
    summary = stopped_score_summary(results, repeats, font_configuration, withheld, pending)
    summary.update(attempts=entries, repeats=repeat_entries, withheldAttempts=withheld,
                   stoppedCase=stopped_score_case(events, withheld, stage, pending))
    if pending_entry:
        summary["stoppedAttempt"] = pending_entry
    if pending_journal:
        summary["stoppedAttemptJournal"] = pending_journal
    return summary


def stopped_score_summary(results, repeats, font_configuration, withheld, pending):
    measured = results
    if pending and pending["outcome"] == "failed":
        measured = results | {pending["attempt"]["attempt"]: pending}
    substitutions = (font_configuration not in (None, "times-new-roman") or
                     any(result.get("fontSubstitutionObserved") for result in measured.values()) or
                     bool(pending and pending.get("fontSubstitutionObserved")))
    return matrix_summary(measured, repeats, substitutions, held=bool(withheld))


def case_ready(result, control, expected):
    if result["expectedControl"] != control or result.get("sessionBlocked") or result.get("operatorStopped"):
        return False
    if control in STAGE_CONTROLS:
        stage, reason = STAGE_CONTROLS[control]
        return (result["outcome"] == "control-detected" and result["inspection"] == "withheld" and
                result["controlDetected"] and (result["stoppedStage"], result["reason"]) == (stage, reason) and
                result["controlExpectation"] == {"stage": stage, "reason": reason} and
                not {"pdf", "pageArtifacts", "evaluation", "configuration"} & result.keys())
    if control in PAGE_CONTROLS:
        _, page, landmark = PAGE_CONTROLS[control]
        return (result["outcome"] == "control-detected" and result["inspection"] == "failed" and
                result["controlDetected"] and result["reason"] == "expected_page_defect" and
                result["controlExpectation"] == {"page": page, "landmark": landmark} and
                result["stoppedStage"] == "page_checks")
    page_set = list(range(1, len(expected) + 1))
    return (result["outcome"] == result["inspection"] == "automated-checks-met" and
            not result["controlDetected"] and result["stoppedStage"] == "fonts" and
            bool(page_set) and len(result["pageArtifacts"]) == len(page_set) and
            [page["page"] for page in result["evaluation"]["pages"]] == page_set and
            not result["evaluation"]["failures"])


def scored_review_checks(results):
    design = [f"{name}-{number}/page-{row['page']}/{check}"
              for name in SPECIMENS for number in (1, 2)
              for row in results[f"{name}-{number}"]["evaluation"]["pages"] for check in REFERENCE_DESIGN]
    design += ["clip/full-clean-and-controlled-page", "clip/visible-interior-defect", "clip/readable-text-alternative"]
    return {"independent-qa": [*FINAL_QA, *(f"control/{case}" for case in PAGE_CONTROLS | STAGE_CONTROLS)],
            "product-design": design}


def verified_readback(events, kind, expected):
    records = [event.get("readback") for event in events if event["event"] == kind]
    require(len(records) == 1 and records[0], "scored_native_readback_missing")
    data = records[0]
    receipt = witness_binding(strict_json(data["receipt"]), expected["specimen"], expected["fixture"],
                              expected["paragraphs"], expected["goal"])
    require(receipt == expected and len(data["readback"]) == expected["byteCount"] and
            sha(data["readback"]) == expected["sha256"] and docx_source(data["readback"]) == expected["paragraphs"],
            "scored_native_readback_changed", "failed")


def completed_events(events):
    return [event["facts"]["stage"] for event in events if event["event"] == "completed"]


def single_observation(events, name, stage=None, *, restricted=False):
    observed = [event for event in events if event["event"] == name and
                (stage is None or event["facts"]["stage"] == stage)]
    require(len(observed) == 1 and (not restricted or "restricted" in observed[0]),
            "clean_attempt_observation_missing")
    return observed[0]


def file_bytes(facts):
    return {field: facts[field] for field in ("bytes", "sha256")}


def verify_opened_file(path, facts, limit, *, pdf=False):
    opened = snapshot(path, limit, False)
    require(opened.public == file_bytes(facts) and opened.facts["identity"] == facts["identity"] and
            (not pdf or (opened.facts["modifiedNs"] == facts["modifiedNs"] and
                         (os.name != "nt" or opened.facts["createdNs"] == facts["createdNs"]))),
            "clean_attempt_file_changed", "failed")


def process_identity_observed(row):
    return (type(row["pid"]) is int and row["pid"] > 0 and type(row["parent"]) is int and row["parent"] >= 0 and
            type(row["started"]) is int and row["started"] > FILETIME_EPOCH and
            isinstance(row["sid"], str) and bool(row["sid"]) and
            isinstance(row["logon"], list) and len(row["logon"]) == 2 and
            all(type(value) is int for value in row["logon"]) and Path(row["image"]).is_absolute())


def run_tools_observation(events, session):
    tools = single_observation(events, "completed", "tools", restricted=True)
    preflight = {k: v for k, v in tools["facts"]["observation"].items()
                 if k not in ("preparationWitness", "substitutionWitness")}
    writer = tools["restricted"]["writer"]
    require(preflight["writer"] == {name: public_binary(row) for name, row in writer.items()} and
            "soffice.com" in writer, "writer_preflight_evidence_changed", "failed")
    require("decoder" in tools["restricted"], "decoder_observation_missing")
    observed = tools["restricted"]["decoder"]
    config = preflight["decoder"]
    process, python, module = (observed[field] for field in ("process", "python", "module"))
    driver = single_observation(events, "completed", "candidate", restricted=True)["restricted"]["driver"]
    require(process == driver and process_identity_observed(process) and ordinary_process(process, session) and
            Path(process["image"]) == Path(python["path"]) and python["machine"] == module["machine"] == "ARM64" and
            public_binary(python) == config["python"] and public_binary(module) == config["dll"] and
            Path(module["path"]).parts[-2:] == tuple(PDFIUM_MEMBER.split("/")) and
            type(observed["moduleAddress"]) is int and observed["moduleAddress"] > 0 and
            config["wrapper"] == DECODER_VERSION and config["wheelMember"] == PDFIUM_MEMBER and
            re.fullmatch(r"\d+\.\d+\.\d+", config["version"]) and
            re.fullmatch(r"\d+\.\d+\.\d+\.\d+", config["pdfiumBuild"]) and
            config["wheel"]["sha256"] == PDFIUM_WHEEL and observed["wheelMember"] == file_bytes(module),
            "decoder_preflight_evidence_changed", "failed")
    wheel = snapshot(Path(observed["wheel"]["path"]), 64 * 1024**2)
    require(wheel.public == config["wheel"] and
            wheel.facts == {k: v for k, v in observed["wheel"].items() if k != "path"},
            "decoder_wheel_evidence_changed", "failed")
    with zipfile.ZipFile(io.BytesIO(wheel.data)) as archive:
        require(archive.namelist().count(PDFIUM_MEMBER) == 1, "decoder_wheel_evidence_changed", "failed")
        member = zip_entry(archive, PDFIUM_MEMBER, 64 * 1024**2)
        require({"bytes": len(member), "sha256": sha(member)} == observed["wheelMember"],
                "decoder_wheel_evidence_changed", "failed")
    for image in (python, module):
        verify_opened_file(Path(image["path"]), image, 1024**3)
    return preflight, writer, {field: observed[field] for field in ("process", "python", "module", "moduleAddress")}


def verify_decoded_attempt(result, events, preflight, decoder):
    checkpoint = single_observation(events, "completed", "decoded")
    proof = checkpoint.get("restricted")
    require(proof, "decoder_observation_missing")
    link = result["attempt"]
    require(proof == {"before": decoder, "after": decoder} and
            link["configurationPreflight"] == key(preflight) and
            checkpoint["facts"]["observation"] == {
                "attemptSha256": key(link), "pdf": result["pdf"], "pages": result["pageArtifacts"],
                "decoderProofSha256": key(proof)} and
            all(file["path"].startswith(f"{link['attempt']}/pages/") for page in result["pageArtifacts"]
                for file in page.values()), "decoded_evidence_binding_changed", "failed")


def verify_clean_writer(public, raw, writer, decoder, session):
    processes = raw.get("processes")
    require(processes and public["launched"] is True and public["timeout"] is False and
            public["terminatedOwnedTree"] is False and public["issue"] is None and public["deadlineProof"] is None and
            public["exit"] == 0 and public["treeExitCodes"] == [0] * len(processes)
            and "termination" in raw and raw["termination"] is None,
            "clean_conversion_exit_unproved", "failed")
    verify_conversion_cleanup(public, raw, len(processes), "clean_conversion_exit_unproved")
    verify_exit_before_cutoff(raw, "clean_conversion_exit_unproved")
    require(raw.get("controllerPid") == decoder["process"]["pid"],
            "writer_decoder_session_binding_changed", "failed")
    verify_owned_conversion_processes(public, raw, writer, "soffice.com", decoder["process"], session,
                                      "clean_writer_process_unproved")


def conversion_disposition(public, raw, control, deadline, custody):
    """Attribute a stopped conversion only to corroborated process and timing observations."""
    timeout = public["timeout"] is True
    if not timeout and not reaped_nonzero(public):
        return None
    fault = control in ("conversion-failed", "conversion-timeout")
    reason = ("conversion_control_termination_unproved" if fault else "writer_timeout_unproved") if timeout else (
        "conversion_control_nonzero_exit_unproved" if fault else "writer_nonzero_exit_unproved")
    if timeout:
        if fault:
            require(isinstance(raw.get("termination"), dict), "conversion_control_termination_missing")
        require(public["launched"] is True and public["terminatedOwnedTree"] is True and
                public["issue"] != "conversion_watchdog_unavailable", reason, "failed")
        verify_timeout_request(public, raw, deadline, reason, fault=fault)
        if custody is not None:
            require(public["deadlineProof"]["terminationCode"] == CONVERSION_TERMINATION_CODE, reason, "failed")
    if not public["cleanup"]:
        return None

    accounting = public["finalAccounting"]
    cleanup_reason = "conversion_control_cleanup_unproved" if fault else reason
    require(isinstance(accounting, dict) and type(accounting.get("total")) is int and accounting["total"] > 0,
            cleanup_reason, "failed")
    verify_conversion_cleanup(public, raw, 1 if fault else accounting["total"], cleanup_reason, deadline=deadline)
    if custody is not None:
        writer, decoder, session = custody
        launcher = Path(decoder["python"]["path"]).name.casefold() if fault else "soffice.com"
        binaries = {launcher: decoder["python"]} if fault else writer
        process_reason = "conversion_control_process_unproved" if fault else reason
        verify_owned_conversion_processes(public, raw, binaries, launcher, decoder["process"], session, process_reason,
                                          require_all_images=fault)

    if timeout:
        verify_timeout_lifecycle(public, raw, deadline, reason, fault=fault)
        return "conversion_timeout"
    if (control == "conversion-timeout" or public["terminatedOwnedTree"] is not False or
            public["deadlineProof"] is not None or "termination" not in raw or raw["termination"] is not None or
            public["issue"] == "conversion_watchdog_unavailable"):
        return None
    if exit_before_cutoff(raw, deadline):
        return "conversion_nonzero"
    return None


def verify_conversion_disposition(result, conversion, control, writer, decoder, session):
    public, raw = conversion["facts"], conversion["restricted"]
    disposition = conversion_disposition(public, raw, control, DEADLINE, (writer, decoder, session))
    require(public.get("failureDisposition") == disposition and
            (result["reason"] not in ("conversion_nonzero", "conversion_timeout") or result["reason"] == disposition),
            "conversion_disposition_unproved", "failed")
    return disposition


def ordered_times(*values):
    return all(type(value) is int and value > 0 for value in values) and list(values) == sorted(values)


def verify_conversion_cleanup(public, raw, total, reason, *, deadline=DEADLINE):
    accounting = {"active": 0, "total": total}
    require(public["cleanup"] is True and public["deadlineSeconds"] == deadline and
            raw.get("finalAccounting") == public["finalAccounting"] == accounting and
            all(type(value) is int for count in (raw["finalAccounting"], public["finalAccounting"])
                for value in count.values()) and
            ordered_times(*(raw.get(field) for field in ("launchNs", "exitNs", "cleanupObservedNs", "observedNs"))) and
            ordered_times(*(raw.get(field) for field in
                            ("launchMonotonicNs", "cleanupObservedMonotonicNs", "observedMonotonicNs"))),
            reason, "failed")


def exit_before_cutoff(raw, deadline):
    launch, zero_active, cleaned = (raw.get(field) for field in
                                    ("launchMonotonicNs", "zeroActiveMonotonicNs", "cleanupObservedMonotonicNs"))
    return (ordered_times(launch, zero_active, cleaned) and zero_active < launch + round(deadline * 10**9) and
            ordered_times(raw.get("launchNs"), raw.get("exitNs")) and
            raw["exitNs"] - raw["launchNs"] <= round(deadline * 10**9))


def verify_exit_before_cutoff(raw, reason):
    require(exit_before_cutoff(raw, DEADLINE), reason, "failed")


def timeout_request_at_cutoff(start, cutoff, termination):
    armed, live, requested, returned, accepted = (termination.get(field) for field in
        ("armedMonotonicNs", "liveObservedMonotonicNs", "requestedMonotonicNs",
         "returnedMonotonicNs", "acceptedMonotonicNs"))
    # Allow one job observation interval to sample and dispatch at expiry. A normal conversion
    # still requires observed exit before the cutoff, and cleanup can finish separately.
    return (termination.get("origin") == "watchdog" and ordered_times(start, armed, cutoff, live, requested, returned,
                                                                     accepted) and
            returned == accepted <= cutoff + JOB_POLL_MS * 10**6)


def verify_timeout_request(public, raw, deadline, reason, outcome="failed", *, fault=True):
    termination, start, proof = raw.get("termination"), raw.get("launchMonotonicNs"), public["deadlineProof"]
    require(isinstance(termination, dict) and type(start) is int and isinstance(proof, dict), reason, outcome)
    cutoff = start + round(deadline * 10**9)
    active, total = proof.get("active"), proof.get("total")
    code = proof.get("terminationCode")
    live_order = termination.get("liveObservedMonotonicNs")
    live, requested, returned, accepted = (termination.get(field) for field in
                                           ("liveObservedNs", "requestedNs", "returnedNs", "acceptedNs"))
    require(public["deadlineSeconds"] == deadline and timeout_request_at_cutoff(start, cutoff, termination) and
            raw.get("zeroActiveMonotonicNs") is None and
            ordered_times(raw.get("launchNs"), live, requested, returned, accepted, raw.get("observedNs")) and
            ordered_times(termination.get("acceptedMonotonicNs"), raw.get("observedMonotonicNs")) and
            returned == accepted and
            type(active) is int and type(total) is int and 0 < active <= total and type(code) is int and code != 0 and
            (not fault or active == total == 1) and
            proof == {"active": active, "total": total, "terminationAccepted": True,
                      "secondsAfterCutoff": (live_order - cutoff) / 10**9, "terminationCode": code} and
            proof["terminationAccepted"] is True and type(proof["secondsAfterCutoff"]) in (int, float) and
            termination.get("terminationAccepted") is True and
            all(termination.get(field) == value for field, value in proof.items()), reason, outcome)
    return termination


def verify_timeout_lifecycle(public, raw, deadline, reason, outcome="failed", *, fault=True):
    termination = verify_timeout_request(public, raw, deadline, reason, outcome, fault=fault)
    code = termination["terminationCode"]
    require(ordered_times(termination["acceptedMonotonicNs"], raw.get("cleanupObservedMonotonicNs"),
                          raw.get("observedMonotonicNs")) and
            ordered_times(termination["requestedNs"], raw.get("exitNs"), raw.get("cleanupObservedNs"),
                          raw.get("observedNs")) and termination["acceptedNs"] <= raw["cleanupObservedNs"] and
            (not fault or public["exit"] == code), reason, outcome)
    # The standalone timing check also supports a receipt with no process accounting.
    if "treeExitCodes" in public:
        require(public["launched"] is True and public["terminatedOwnedTree"] is True and
                (public["treeExitCodes"] == [code] and public["finalAccounting"]["total"] == 1 if fault else
                 code in public["treeExitCodes"] and termination["total"] <= public["finalAccounting"]["total"]),
                reason, outcome)


def verify_owned_conversion_processes(public, raw, binaries, launcher, controller, session, reason,
                                      *, require_all_images=True):
    processes, root, exits, codes = (raw.get(field) for field in
                                     ("processes", "rootPid", "processExitNs", "processExitCodes"))
    require(isinstance(processes, list) and processes and isinstance(exits, dict) and isinstance(codes, dict) and
            len(processes) == public["finalAccounting"]["total"] and
            type(root) is int and root > 0 and type(raw.get("controllerPid")) is int and
            raw["controllerPid"] == controller["pid"] and type(public["exit"]) is int and
            codes.get(str(root)) == public["exit"], reason, "failed")
    launch, exit_ns = raw["launchNs"], raw["exitNs"]
    seen, images, observed_processes, observed_codes = {}, set(), [], []
    for row in processes:
        require(process_identity_observed(row) and ordinary_process(row, session), reason, "failed")
        pid, parent = row["pid"], row["parent"]
        image = Path(row["image"])
        name = image.name.casefold()
        start = (row["started"] - FILETIME_EPOCH) * 100
        exited, code = exits.get(str(pid)), codes.get(str(pid))
        require(pid != controller["pid"] and pid not in seen and name in binaries and
                row["binary"] == binaries[name] and image == Path(binaries[name]["path"]) and
                type(exited) is int and launch // 100 * 100 <= start <= exited <= exit_ns and
                type(code) is int and
                (parent in seen and seen[parent] <= start <= exits[str(parent)] if seen else
                 pid == root and name == launcher and parent == controller["pid"] and
                 row["started"] >= controller["started"]), reason, "failed")
        seen[pid] = start
        images.add(name)
        observed_codes.append(code)
        observed_processes.append(public_binary(row["binary"]) |
                                  {"nativeSameUserSession": True, "nonElevatedMedium": True})
    require(set(exits) == set(codes) == {str(pid) for pid in seen} and max(exits.values()) == exit_ns and
            (not require_all_images or images == set(binaries)) and observed_processes == public["processes"] and
            observed_codes == public["treeExitCodes"] and all(type(code) is int for code in public["treeExitCodes"]),
            reason, "failed")


def verify_clean_fonts(root, result, events, preflight):
    before, after = (single_observation(events, "font-inventory-" + boundary, restricted=True)
                     for boundary in ("before", "after"))
    inventory = before["restricted"]
    require(before["facts"] == after["facts"] and inventory == after["restricted"],
            "clean_font_inventory_changed", "failed")
    declared = preflight["enabledFonts"]
    for role, pin in declared.items():
        enabled = {path for path, index, digest in inventory["enabled"]
                   if index == pin["faceIndex"] and digest == pin["sha256"]}
        identities = {font_file_binding(pin, file["identity"]) for file in inventory["files"]
                      if file["path"] in enabled and file_bytes(file) == file_bytes(pin)}
        require(identities == {preflight["fontFiles"][role]}, "clean_font_file_binding_changed", "failed")
    fonts = single_observation(events, "completed", "fonts")["facts"]["observation"]
    runs = single_observation(events, "font-runs-measured")["facts"]["runs"]
    page_runs = [row | {"page": number} for number, page in enumerate(result["pageArtifacts"], 1)
                 for row in strict_json(artifact_read(root, page["runs"]))]
    selected = {role: declared[role] for role in {row["role"] for row in runs} if role in declared}
    require(set(selected) >= {"regular", "bold"} and all(row["role"] in selected for row in runs) and
            all((row["file"], row["faceIndex"], row["postscript"]) == font_face_identity(selected[row["role"]])
                and row["matchedOutlines"] > 0 for row in runs) and
            [{k: v for k, v in row.items() if k not in ("role", "file", "faceIndex", "postscript", "matchedOutlines")}
             for row in runs] == page_runs and
            fonts == {"runs": runs, "configuration": result["configuration"]} and
            result["configuration"] == key(preflight | {"selectedFonts": selected}),
            "clean_font_attribution_changed", "failed")


def verify_initial_source(attempt_root, events, requested, opened, *, stopped=False, source_failed=False):
    source = {"bytes": opened["byteCount"], "sha256": opened["sha256"]}
    observation = single_observation(events, "requested-and-opened", restricted=True)
    retained = observation["restricted"]["file"]
    require(observation["facts"] == {"requested": requested, "opened": opened, "bytes": source} and
            file_bytes(retained) == source, "clean_retained_source_changed", "failed")
    changes = event_facts(events, "source-change-observed") if source_failed else []
    retained_changed = changes and changes[0]["retainedChanged"]
    if not retained_changed:
        if not stopped or event_facts(events, "native-readback-before"):
            verify_native_observation(attempt_root, events, "native-readback-before", "before", opened, source)
        verify_opened_file(attempt_root / "restricted" / "before" / FILENAME, retained, 512 * 1024)
    return source, retained


def verify_native_observation(attempt_root, events, name, directory, specimen, source):
    reading = single_observation(events, name, restricted=True)
    verified_readback(events, name, specimen)
    require(reading["facts"] == source and reading["restricted"] ==
            native_readback(attempt_root, attempt_root / "restricted" / directory / FILENAME),
            "clean_native_readback_binding_changed", "failed")


def verify_guarded_input(attempt_root, events, specimen, *, occupied=False):
    source, retained = verify_initial_source(attempt_root, events, specimen, specimen)
    verify_native_observation(attempt_root, events, "source-reopened-after", "after", specimen, source)
    ready, staged = verify_staged_input(attempt_root, events, source, retained, occupied=occupied)
    rechecked = single_observation(events, "source-rechecked", restricted=True)
    require(rechecked["facts"] == source | {"stagedGuardHeld": True} and
            rechecked["restricted"] == {"retained": retained, "staged": staged},
            "clean_guarded_input_changed", "failed")
    return ready, rechecked


def verify_staged_input(attempt_root, events, source, retained, *, occupied=False, source_failed=False):
    ready = (single_observation(events, "occupied-output", restricted=True) if occupied else
             single_observation(events, "completed", "ready", restricted=True))
    staged = ready["restricted"]["staged"]
    require((occupied or ready["facts"]["observation"] == {"profileFreshWritable": True, "outputEmpty": True,
                                                           "stagedGuardHeld": True, "staged": source})
            and file_bytes(staged) == source and retained["identity"] != staged["identity"],
            "clean_guarded_input_changed", "failed")
    changes = event_facts(events, "source-change-observed") if source_failed else []
    if not changes or not changes[0]["stagedChanged"]:
        verify_opened_file(attempt_root / "restricted" / "staged" / FILENAME, staged, 512 * 1024)
    else:
        change = single_observation(events, "source-change-observed", restricted=True)
        require(change["restricted"]["staged"] != staged, "source_failure_observation_changed", "failed")
    return ready, staged


def verify_session_release(events, conversion, rechecked, *, blocked=False, interrupted=False):
    release = single_observation(events, "conversion-session-release-observed")
    require(release["facts"] == {"markerAbsent": not blocked, "interrupted": interrupted} and
            events.index(conversion) < events.index(release) and
            (rechecked is None or events.index(release) < events.index(rechecked)),
            "conversion_session_release_unproved", "failed")
    return release


def prelaunch_session_blocked(events):
    refusals = [event for event in events if event["event"] == "conversion-not-launched"]
    if not refusals:
        return None
    no_launch = "conversion_no_launch_unproved"
    require(len(refusals) == 1 and not event_facts(events, "conversion-observed") and
            "conversion" not in completed_events(events), no_launch, "failed")
    refusal = refusals[0]
    public = refusal["facts"]
    began = single_observation(events, "began", "conversion")
    require(public.get("processCreationReached") is False and isinstance(public.get("reason"), str) and
            public["reason"] and events.index(began) < events.index(refusal), no_launch, "failed")

    reader_clear = False
    raw = refusal.get("restricted")
    reader_reason = "conversion_reader_release_unproved"
    if public.get("readerCleanup") == "not-acquired":
        require(raw == {"readerAcquisition": "not-acquired"}, reader_reason, "failed")
        reader_clear = True
    elif "readerCleanup" in public or "restricted" in refusal:
        reader = raw.get("readerRelease") if isinstance(raw, dict) else None
        require(isinstance(reader, dict) and raw.keys() == {"readerRelease"} and
                reader.keys() == {"handle", "released"} and
                type(reader["handle"]) is int and reader["handle"] > 0 and
                (reader["released"] is None or type(reader["released"]) is bool), reader_reason, "failed")
        reader_clear = reader["released"] is True
        require(public.get("readerCleanup") == ("released" if reader_clear else "unresolved"),
                reader_reason, "failed")

    releases = [event for event in events if event["event"] == "conversion-session-release-observed"]
    failures = [event for event in events if event["event"] == "conversion-session-release-failed"]
    reason = "conversion_session_release_unproved"
    if not releases:
        require(not failures, reason, "failed")
        return True
    require("readerCleanup" in public, reader_reason, "failed")
    require(reader_clear and len(releases) == 1, reason, "failed")
    release = releases[0]
    facts = release["facts"]
    require(facts.keys() == {"markerAbsent", "interrupted"} and all(type(value) is bool for value in facts.values()) and
            events.index(refusal) < events.index(release) and
            all(events.index(release) < index for index, event in enumerate(events)
                if event["event"] in ("source-reopened-after", "source-rechecked")), reason, "failed")
    blocked = not facts["markerAbsent"]
    if failures:
        require(blocked and len(failures) == 1 and failures[0]["facts"] == {"reason": "session_marker_removal_failed"} and
                events.index(release) < events.index(failures[0]), reason, "failed")
    return blocked


def verify_process_invocation(actual, arguments, cwd, role):
    expected = windows_invocation(arguments, cwd)
    require(isinstance(actual, dict) and all(isinstance(actual.get(field), str) and actual[field]
                                            for field in expected), role + "_invocation_missing")
    require(actual["cwd"] == expected["cwd"], role + "_working_directory_changed", "failed")
    require(actual == expected, role + "_invocation_changed", "failed")


def verify_writer_conversion(attempt_root, result, events, writer, decoder, session):
    ready, rechecked = verify_guarded_input(attempt_root, events, result["attempt"]["specimen"])
    return verify_writer_lifecycle(attempt_root, events, writer, decoder, session, ready, rechecked)


def verify_writer_lifecycle(attempt_root, events, writer, decoder, session, ready, rechecked=None):
    conversion = single_observation(events, "conversion-observed", restricted=True)
    completed = single_observation(events, "completed", "conversion")
    require(completed["facts"]["observation"] == conversion["facts"],
            "clean_conversion_checkpoint_changed", "failed")
    raw = conversion["restricted"]
    verify_clean_writer(conversion["facts"], raw, writer, decoder, session)
    release = verify_session_release(events, conversion, completed)
    verify_writer_launch(attempt_root, events, writer, ready, conversion)
    require(events.index(conversion) < events.index(release) and
            (rechecked is None or events.index(completed) < events.index(rechecked)),
            "clean_conversion_observation_order_changed", "failed")
    return raw


def verify_writer_launch(attempt_root, events, writer, ready, conversion):
    raw = conversion["restricted"]
    cwd = attempt_root / "restricted"
    verify_process_invocation(raw.get("invocation"), writer_arguments(
        writer["soffice.com"]["path"], cwd / "staged" / FILENAME, cwd / "profile", cwd / "output"), cwd, "writer")
    empty_checked = ready["restricted"].get("emptyCheckedMonotonicNs")
    launched = raw.get("launchMonotonicNs")
    began = single_observation(events, "began", "conversion")
    require(type(empty_checked) is int and type(launched) is int and 0 < empty_checked < launched and
            events.index(ready) < events.index(began) < events.index(conversion),
            "clean_conversion_observation_order_changed", "failed")


def verify_fault_launch(attempt_root, events, control, decoder, ready):
    stale = single_observation(events, "stale-injected")
    conversion = single_observation(events, "conversion-observed")
    raw, stale_proof = conversion.get("restricted"), stale.get("restricted")
    require(isinstance(raw, dict) and isinstance(stale_proof, dict) and
            {"launchNs", "exitNs", "observedNs", "cleanupObservedNs", "finalAccounting", "termination",
             "launchMonotonicNs", "rootPid", "controllerPid", "processes", "processExitNs", "processExitCodes"}
            <= raw.keys() and "file" in stale_proof, "conversion_control_evidence_missing")
    began = single_observation(events, "began", "conversion")
    order = [ready["restricted"].get("emptyCheckedMonotonicNs"), stale_proof.get("injectedMonotonicNs"),
             raw.get("launchMonotonicNs")]
    require(all(type(value) is int for value in order) and 0 < order[0] < order[1] < order[2] and
            events.index(ready) < events.index(began) < events.index(stale) < events.index(conversion),
            "conversion_control_observation_order_changed", "failed")
    cwd = attempt_root / "restricted"
    verify_process_invocation(raw.get("invocation"), conversion_fault_arguments(control, decoder["python"]["path"]),
                              cwd, "conversion_control")
    require(file_bytes(stale_proof["file"]) == stale["facts"]["stale"], "scored_stale_control_changed", "failed")
    return conversion, stale


def verify_conversion_control(attempt_root, result, events, control, decoder, session):
    ready, rechecked = verify_guarded_input(attempt_root, events, result["attempt"]["specimen"])
    conversion, stale = verify_fault_launch(attempt_root, events, control, decoder, ready)
    require(events.index(conversion) < events.index(rechecked), "conversion_control_observation_order_changed", "failed")
    public = conversion["facts"]
    blocked, interrupted = result.get("sessionBlocked", False), result.get("operatorStopped", False)
    disposition = verify_conversion_disposition(result, conversion, control, None, decoder, session)
    release = single_observation(events, "conversion-session-release-observed")
    release_interrupted = release["facts"]["interrupted"]
    require(not release_interrupted or interrupted, "conversion_session_release_unproved", "failed")
    verify_session_release(events, conversion, rechecked, blocked=blocked, interrupted=release_interrupted)
    require(public["issue"] is None and event_facts(events, "conversion-session-release-failed") ==
            ([{"reason": "session_marker_removal_failed"}] if blocked else []),
            "conversion_control_cleanup_unproved", "failed")
    require((disposition, public["exit"]) == (STAGE_CONTROLS[control][1],
            CONVERSION_TERMINATION_CODE if control == "conversion-timeout" else 19),
            "conversion_control_disposition_unproved", "failed")
    output = attempt_root / "restricted" / "output"
    reread = single_observation(events, "stale-output-rechecked")
    stale_file = stale["restricted"]["file"]
    if result["controlDetected"]:
        require([entry.name for entry in output.iterdir()] == [PDF_NAME] and
                reread["facts"] == {"disposition": "retained", "stale": stale["facts"]["stale"]} and
                reread.get("restricted") == stale_file, "scored_stale_control_changed", "failed")
        verify_opened_file(output / PDF_NAME, stale_file, MAX_PDF, pdf=True)
    else:
        require(reread["facts"]["disposition"] in ("interrupted", "unavailable") and
                (reread["facts"]["disposition"] != "interrupted" or interrupted),
                "scored_stale_control_changed", "failed")
    expected_steps = [
        "opened", "completed:candidate", "completed:desktop", "began:source", "requested-and-opened",
        "native-readback-before", "completed:source", "began:tools", "completed:tools",
        "began:ready", "completed:ready", "began:conversion", "stale-injected", "conversion-observed",
        "conversion-session-release-observed"]
    if blocked:
        expected_steps.append("conversion-session-release-failed")
    if release_interrupted:
        expected_steps.append("operator-stop-observed")
    if reread["facts"]["disposition"] == "unavailable" and "restricted-error" in event_steps(events):
        expected_steps.append("restricted-error")
    expected_steps.append("stale-output-rechecked")
    if interrupted and not release_interrupted:
        expected_steps.append("operator-stop-observed")
    expected_steps += ["source-reopened-after", "source-rechecked"]
    if not result["controlDetected"]:
        expected_steps.append("attempt-failed")
    require(event_steps(events) == expected_steps,
        "conversion_control_observation_order_changed", "failed")


def verified_clean_attempt(root, result, events, preflight, writer, decoder, session, expected, regions, references=None):
    link = result["attempt"]
    specimen, label = link["specimen"], link["attempt"]
    attempt_root = root / label
    require(event_facts(events, "opened") == [link] and link["configurationPreflight"] == key(preflight) and
            result["completed"] == completed_events(events) == list(STAGES[:STAGES.index("repeat")]) and
            result["lastCompletedStage"] == "fonts" and case_ready(result, None, expected) and
            not result.get("operatorStopped") and not result.get("sessionBlocked"),
            "clean_attempt_binding_changed", "failed")
    source = {"bytes": specimen["byteCount"], "sha256": specimen["sha256"]}
    checkpoints = {stage: single_observation(events, "completed", stage)["facts"]["observation"]
                   for stage in ("candidate", "desktop", "source", "tools")}
    candidate = {"run": link["run"], "candidate": link["candidate"]}
    require(checkpoints == {"candidate": candidate, "desktop": candidate, "source": source,
                            "tools": {"configurationPreflight": key(preflight)}},
            "clean_attempt_checkpoint_changed", "failed")
    conversion = verify_writer_conversion(attempt_root, result, events, writer, decoder, session)
    verify_fresh_attempt_pdf(root, result, events, decoder, conversion)
    verify_decoded_attempt(result, events, preflight, decoder)
    pages = read_pages(root, result["pageArtifacts"], result["evaluation"]["pages"])
    measured = compare_pages(pages, expected, regions, references)
    require(measured == result["evaluation"] ==
            single_observation(events, "completed", "page_checks")["facts"]["observation"],
            "clean_page_evidence_changed", "failed")
    verify_clean_fonts(root, result, events, preflight)
    require(event_steps(events) == [
        "opened", "completed:candidate", "completed:desktop", "began:source", "requested-and-opened",
        "native-readback-before", "completed:source", "began:tools", "completed:tools", "font-inventory-before",
        "began:ready", "completed:ready", "began:conversion", "conversion-observed",
        "conversion-session-release-observed", "completed:conversion", "began:fresh_pdf", "pdf-snapshot-opened",
        "pdf-parse-decoder-observed", "completed:fresh_pdf", "source-reopened-after", "source-rechecked",
        "font-inventory-after", "began:decoded", "completed:decoded", "began:page_checks", "completed:page_checks",
        "began:fonts", "font-runs-measured", "completed:fonts"], "clean_attempt_observation_order_changed", "failed")
    return pages


def verify_fresh_attempt_pdf(root, result, events, decoder, conversion):
    label = result["attempt"]["attempt"]
    output = root / label / "restricted" / "output"
    pdf_path = f"{label}/inspection.pdf"
    pdf_snapshot = single_observation(events, "pdf-snapshot-opened", restricted=True)
    pdf_facts = pdf_snapshot["facts"]
    native_pdf, retained_pdf = (pdf_snapshot["restricted"][field] for field in ("output", "snapshot"))
    began = single_observation(events, "began", "fresh_pdf")
    converted = single_observation(events, "completed", "conversion")
    require(("pdf" not in result or result["pdf"] == {"path": pdf_path, **pdf_facts}) and
            [entry.name for entry in output.iterdir()] == [PDF_NAME] and
            file_bytes(native_pdf) == file_bytes(retained_pdf) == pdf_facts and
            native_pdf["identity"] != retained_pdf["identity"] and
            events.index(converted) < events.index(began) < events.index(pdf_snapshot),
            "clean_fresh_pdf_binding_changed", "failed")
    verify_pdf_write_interval(native_pdf, conversion["launchNs"], conversion["exitNs"])
    verify_opened_file(output / PDF_NAME, native_pdf, MAX_PDF, pdf=True)
    verify_opened_file(root / pdf_path, retained_pdf, MAX_PDF, pdf=True)
    before_parse = None
    if event_facts(events, "pdf-parse-decoder-observed"):
        before_parse = single_observation(events, "pdf-parse-decoder-observed", restricted=True)
        require(before_parse["restricted"] == decoder and
                before_parse["facts"] == {"pdf": pdf_facts, "decoderSha256": key(decoder)} and
                events.index(pdf_snapshot) < events.index(before_parse), "fresh_pdf_decoder_binding_changed", "failed")
    parsed = "fresh_pdf" in completed_events(events)
    parse_failures = event_facts(events, "pdf-parse-failed")
    attributed_failure = not parsed and result["reason"] in ("pdfium_parse_failed", "pdfium_document_has_no_pages")
    if parse_failures or attributed_failure:
        failure = single_observation(events, "pdf-parse-failed")
        require(before_parse and failure["facts"]["pdf"] == pdf_facts and
                events.index(before_parse) < events.index(failure) and not parsed and
                (not attributed_failure or failure["facts"]["reason"] == result["reason"]),
                "fresh_pdf_decoder_binding_changed", "failed")
    if parsed:
        fresh = single_observation(events, "completed", "fresh_pdf", restricted=True)
        require(fresh["facts"]["observation"] == pdf_facts and fresh["restricted"] == pdf_snapshot["restricted"],
                "clean_fresh_pdf_binding_changed", "failed")
        require(before_parse and events.index(before_parse) < events.index(fresh),
                "fresh_pdf_decoder_binding_changed", "failed")
    else:
        require("pdf" not in result and "decoded" not in completed_events(events),
                "clean_fresh_pdf_binding_changed", "failed")


def verify_ready_scored_attempt(root, result, attempt_events, ref, expected, clean, replacement,
                                preflight, writer, decoder, session):
    label = result["attempt"]["attempt"]
    link = result["attempt"]
    control = result["expectedControl"]
    require(case_ready(result, control, expected), "scored_attempt_ineligible")
    opened = replacement if control == "wrong-version" else ref["specimen"]
    if control is not None and control not in ("output-occupied", "conversion-failed", "conversion-timeout"):
        verify_initial_source(root / label, attempt_events, ref["specimen"], opened)
    expected_stages = ["candidate", "desktop"]
    if control != "wrong-version":
        expected_stages += ["source"]
    if control not in ("wrong-version", "writer-unavailable"):
        expected_stages += ["tools"]
    if control not in PAGE_CONTROLS and control not in ("wrong-version", "writer-unavailable", "output-occupied"):
        expected_stages += ["ready"]
    if control in STAGE_CONTROLS:
        require(stage_control_proof(control, attempt_events, link, replacement),
                "scored_stage_control_unproved")
        if control in ("conversion-failed", "conversion-timeout"):
            verify_conversion_control(root / label, result, attempt_events, control, decoder, session)
        elif control == "output-occupied":
            verify_guarded_input(root / label, attempt_events, ref["specimen"], occupied=True)
            occupied = single_observation(attempt_events, "occupied-output", restricted=True)
            output = root / label / "restricted" / "output"
            stale = occupied["restricted"]["file"]
            require([path.name for path in output.iterdir()] == [PDF_NAME] and
                    file_bytes(stale) == file_bytes(clean["pdf"]), "scored_stale_control_changed", "failed")
            verify_opened_file(output / PDF_NAME, stale, MAX_PDF, pdf=True)
    elif control in PAGE_CONTROLS:
        require(result["pdf"]["path"] == f"{label}/inspection.pdf" and
                all(file["path"].startswith(f"{label}/pages/") for page in result["pageArtifacts"]
                    for file in page.values()), "scored_page_artifact_path_changed", "failed")
        pages = read_pages(root, result["pageArtifacts"], result["evaluation"]["pages"])
        comparison = compare_pages(pages, expected, ref["regions"], ref["pages"])
        measured = {item["stage"]: item["observation"] for item in event_facts(attempt_events, "completed")}
        verify_decoded_attempt(result, attempt_events, preflight, decoder)
        require(comparison == result["evaluation"] == measured.get("page_checks"),
                "scored_page_evidence_changed", "failed")
        expected_stages += ["decoded", "page_checks"]
        verified_readback(attempt_events, "controlled-derivative", ref["specimen"])
        require(event_facts(attempt_events, "controlled-derivative") == [
                {"parent": clean["pdf"], "derivative": result["pdf"]["sha256"],
                 "retained": {"bytes": opened["byteCount"], "sha256": opened["sha256"]}}] and
                control_detected(control, comparison, expected, clean["evaluation"]),
                "scored_page_control_unproved")
    else:
        expected_stages += ["conversion", "fresh_pdf", "decoded", "page_checks", "fonts"]
        require(result["configuration"] == ref["configuration"],
                "scored_configuration_changed", "failed")
        verified_clean_attempt(root, result, attempt_events, preflight, writer, decoder, session,
                               expected, ref["regions"], ref["pages"])
    require(completed_events(attempt_events) == expected_stages, "scored_attempt_stages_incomplete")


def score_case_history(events, scored):
    order = [label for label, *_ in SCORED_CASES]
    position = 0
    active = None
    closed = []
    held = False
    for event in events:
        name, facts = event["event"], event["facts"]
        if name in ("case-started", "case-withheld"):
            require(not held and active is None and position < len(order) and facts["attempt"] == order[position],
                    "stopped_score_binding_changed", "failed")
            position += 1
            if name == "case-started":
                require(facts == {"attempt": facts["attempt"]}, "stopped_score_binding_changed", "failed")
                active = facts["attempt"]
            else:
                require(facts["reason"] == "exact_clean_parent_unavailable", "stopped_score_binding_changed", "failed")
        elif name == "attempt-closed":
            require(active is not None and facts["attempt"] == active, "stopped_score_binding_changed", "failed")
            closed.append(facts)
            held = facts["sessionBlocked"] or facts["operatorStopped"]
            active = None
    attempts = scored.get("attempts", {})
    require(attempts == {row["attempt"]: row["result"] for row in closed} and
            scored["withheldAttempts"] == [label for label in order if label not in attempts],
            "stopped_score_binding_changed", "failed")
    return closed, active


def verify_observed_stages(result, events, reason):
    stages = completed_events(events)
    visited = [event["facts"]["stage"] for event in events if event["event"] in ("began", "completed")]
    require(result["completed"] == stages and result["lastCompletedStage"] == (stages[-1] if stages else None) and
            result["stoppedStage"] == (visited[-1] if visited else None) and
            result["unobserved"] == [stage for stage in STAGES if stage not in stages], reason, "failed")


def verified_score_matrix(root, scored, events, refs, expectations, session):
    ready = scored["outcome"] == "review-ready"
    closures, active = score_case_history(events, scored)
    coverage = set(completed_events(events))
    results = {}
    pending = None
    if "tools" in coverage:
        require(refs and session, "stopped_score_binding_changed", "failed")
        preflight, writer, decoder = verify_score_preflight(scored, events, refs, session)
    else:
        require(not closures and not scored["repeats"] and not event_facts(events, "case-started") and not ready and
                scored["outcome"] in ("incomplete", "failed"), "stopped_score_binding_changed", "failed")
    cases = {label: (name, control) for label, name, control in SCORED_CASES}
    readbacks = [(closing["attempt"], closing["result"], closing) for closing in closures]
    partial_journal = scored.get("stoppedAttemptJournal")
    if "stoppedAttempt" in scored or partial_journal is not None:
        require(not ready and active in scored["withheldAttempts"], "stopped_score_binding_changed", "failed")
        require("stoppedAttempt" not in scored or partial_journal is None, "stopped_score_binding_changed", "failed")
        readbacks.append((active, scored.get("stoppedAttempt"), None))
    for label, entry, closing in readbacks:
        if entry is None:
            result = stopped_attempt_from_journal(root, label, partial_journal)
            attempt_events = check_journal(root / label, result, reopen_failed_source=True)
            reopen_attempt_artifacts(root, result)
        else:
            require(entry["path"] == f"{label}/result.json", "scored_attempt_path_changed" if ready else
                    "stopped_score_binding_changed", "failed")
            result, attempt_events = read_attempt(root, entry, reopen_failed_source=not ready)
        name, control = cases[label]
        ref, expected = refs[name], expectations[name]["pages"]
        clean = results.get(f"{name}-1")
        if clean and not case_ready(clean, None, expected):
            clean = None
        link = {"run": scored["run"], "attempt": label, "case": control or name, "specimen": ref["specimen"],
                "configurationPreflight": key(preflight), "candidate": key(scored["candidate"]), "reference": ref["key"],
                "cleanParent": None if control == "wrong-version" or clean is None else clean["pdf"]}
        stages = completed_events(attempt_events)
        require(result["attempt"] == link and result["expectedControl"] == control and
                event_facts(attempt_events, "opened") == [link] and
                ref["attempt"]["configurationPreflight"] == link["configurationPreflight"] and
                (closing is None or closing == {"attempt": label, "result": entry, "outcome": result["outcome"],
                            "lastCompletedStage": result["lastCompletedStage"], "stoppedStage": result["stoppedStage"],
                            "sessionBlocked": result.get("sessionBlocked", False),
                            "operatorStopped": result.get("operatorStopped", False)}),
                "scored_attempt_binding_changed" if ready else "stopped_score_binding_changed", "failed")
        require(bool(event_facts(attempt_events, "operator-stop-observed")) == result.get("operatorStopped", False) and
                (not event_facts(attempt_events, "conversion-session-release-failed") or result.get("sessionBlocked")),
                "stopped_score_binding_changed", "failed")
        if closing is None and event_facts(attempt_events, "conversion-not-launched"):
            require((scored["stoppedCase"] or {}).get("sessionBlocked") is result["sessionBlocked"],
                    "conversion_session_release_unproved", "failed")
        eligible = case_ready(result, control, expected)
        if eligible:
            verify_ready_scored_attempt(root, result, attempt_events, ref, expected, clean,
                                        refs["replacement"]["specimen"], preflight, writer, decoder, session)
        else:
            require(not ready, "scored_attempt_ineligible")
            if result["controlDetected"] and control in ("conversion-failed", "conversion-timeout"):
                require(stage_control_proof(control, attempt_events, link, refs["replacement"]["specimen"]),
                        "scored_stage_control_unproved")
                verify_conversion_control(root / label, result, attempt_events, control, decoder, session)
            elif (control in ("conversion-failed", "conversion-timeout") and
                    result["reason"] == STAGE_CONTROLS[control][1] and event_facts(attempt_events, "source-rechecked") and
                    event_facts(attempt_events, "stale-output-rechecked") and
                    event_facts(attempt_events, "conversion-session-release-observed")):
                verify_conversion_control(root / label, result, attempt_events, control, decoder, session)
            verify_stopped_attempt_evidence(root, result, attempt_events, ref, expected, preflight, writer, decoder,
                                            session, refs["replacement"]["specimen"])
        verify_observed_stages(result, attempt_events, "scored_attempt_binding_changed")
        if closing is None:
            pending = result
        else:
            results[label] = result
            coverage.update(stages)
    repeats = verified_score_repeats(root, scored, events, refs, results)
    withheld = scored["withheldAttempts"]
    summary = stopped_score_summary(results, repeats, scored.get("fontConfiguration"), withheld, pending)
    require(all(scored[field] == summary[field] for field in summary), "scored_matrix_summary_changed", "failed")
    require(scored["stoppedCase"] == stopped_score_case(events, withheld, scored["stoppedStage"], pending),
            "stopped_score_binding_changed", "failed")
    if ready:
        require(not scored["withheldAttempts"] and set(repeats) == set(SPECIMENS) and not summary["incomplete"] and
                not summary["failed"] and event_facts(events, "case-withheld") == [], "scored_matrix_incomplete")
        configuration = {name: refs[name]["configuration"] for name in SPECIMENS}
        require(configuration == scored["configuration"], "scored_configuration_changed", "failed")
        require(coverage == set(STAGES[:-1]), "scored_stage_coverage_incomplete")
    elif summary["failed"]:
        require(scored["outcome"] == "failed", "stopped_score_failure_unproved", "failed")
    if pending is not None:
        results[active] = pending
    return results, [stage for stage in STAGES[:-1] if ready and stage in coverage]


def verify_score_preflight(scored, events, refs, session):
    observations = {item["stage"]: item["observation"] for item in event_facts(events, "completed")
                    if item["stage"] != "repeat"}
    preflight, writer, decoder = run_tools_observation(events, session)
    require(all(observations.get("candidate", {}).get(k) == v for k, v in scored["candidate"].items()
                if k != "desktop") and all(observations.get("desktop", {}).get(k) == v
                                           for k, v in scored["candidate"]["desktop"].items()) and
            preflight.get("candidate") == key(scored["candidate"]) and
            preflight.get("fontConfiguration") == scored["fontConfiguration"] and
            observations.get("source", {}).get("bindings") == {name: refs[name]["specimen"] for name in SPECIMENS} and
            observations["source"].get("frozen") == scored["frozenReference"] and
            observations["source"].get("sameOrdinaryLogon") is True and
            observations["source"].get("sameNativeStore") is True, "scored_run_configuration_changed", "failed")
    return preflight, writer, decoder


def verify_stopped_attempt_evidence(root, result, events, ref, expected, preflight, writer, decoder, session, replacement):
    attempt_root = root / result["attempt"]["attempt"]
    control, stages = result["expectedControl"], result["completed"]
    ready = rechecked = None
    occupied = bool(event_facts(events, "occupied-output"))
    source_failed = (result["outcome"], result["reason"]) == ("failed", "source_changed_after_attempt")
    if "ready" in stages or occupied:
        if event_facts(events, "source-rechecked"):
            ready, rechecked = verify_guarded_input(attempt_root, events, ref["specimen"], occupied=occupied)
        else:
            source, retained = verify_initial_source(attempt_root, events, ref["specimen"], ref["specimen"],
                                                     stopped=True, source_failed=source_failed)
            ready, _ = verify_staged_input(attempt_root, events, source, retained, occupied=occupied,
                                           source_failed=source_failed)
            if event_facts(events, "source-reopened-after"):
                verify_native_observation(attempt_root, events, "source-reopened-after", "after", ref["specimen"], source)
    elif event_facts(events, "requested-and-opened"):
        opened = replacement if control == "wrong-version" else ref["specimen"]
        verify_initial_source(attempt_root, events, ref["specimen"], opened, stopped=True, source_failed=source_failed)

    blocked = prelaunch_session_blocked(events)
    if blocked is not None:
        require(result.get("sessionBlocked") is blocked, "conversion_session_release_unproved", "failed")

    observed = None
    if event_facts(events, "conversion-observed"):
        if control in ("conversion-failed", "conversion-timeout"):
            observed, stale = verify_fault_launch(attempt_root, events, control, decoder, ready)
            if event_facts(events, "stale-output-rechecked"):
                reread = single_observation(events, "stale-output-rechecked")
                release = single_observation(events, "conversion-session-release-observed")
                require(events.index(release) < events.index(reread) and
                        (rechecked is None or events.index(reread) < events.index(rechecked)),
                        "conversion_control_observation_order_changed", "failed")
                if reread["facts"]["disposition"] == "retained":
                    require(reread["facts"]["stale"] == stale["facts"]["stale"] and
                            reread.get("restricted") == stale["restricted"]["file"],
                            "scored_stale_control_changed", "failed")
                    verify_opened_file(attempt_root / "restricted" / "output" / PDF_NAME,
                                       reread["restricted"], MAX_PDF, pdf=True)
        elif control is None:
            observed = single_observation(events, "conversion-observed", restricted=True)
            verify_writer_launch(attempt_root, events, writer, ready, observed)
    if not observed:
        require(result["reason"] not in ("conversion_nonzero", "conversion_timeout"),
                "conversion_disposition_unproved", "failed")
    elif "conversion" not in stages:
        public, raw = observed["facts"], observed["restricted"]
        verify_conversion_disposition(result, observed, control, writer, decoder, session)
        if event_facts(events, "conversion-session-release-observed"):
            release = single_observation(events, "conversion-session-release-observed")
            require(public["cleanup"] is True and (not release["facts"]["interrupted"] or result["operatorStopped"]),
                    "conversion_session_release_unproved", "failed")
            verify_session_release(events, observed, rechecked, blocked=result["sessionBlocked"],
                                   interrupted=release["facts"]["interrupted"])
        else:
            require(result["sessionBlocked"], "conversion_session_release_unproved", "failed")
        if (control is None and public["cleanup"] and public["exit"] == 0 and not public["terminatedOwnedTree"] and
                raw["zeroActiveMonotonicNs"] is not None and exit_before_cutoff(raw, DEADLINE)):
            verify_clean_writer(public | {"issue": None}, raw, writer, decoder, session)

    if control is None:
        conversion = None
        if "conversion" in stages:
            conversion = verify_writer_lifecycle(attempt_root, events, writer, decoder, session, ready, rechecked)
        if ("pdf" in result or "fresh_pdf" in stages or event_facts(events, "pdf-snapshot-opened") or
                event_facts(events, "pdf-parse-decoder-observed") or event_facts(events, "pdf-parse-failed")):
            require(conversion is not None, "clean_conversion_checkpoint_changed", "failed")
            verify_fresh_attempt_pdf(root, result, events, decoder, conversion)
    if "decoded" in stages:
        verify_decoded_attempt(result, events, preflight, decoder)
    if "page_checks" in stages:
        pages = read_pages(root, result["pageArtifacts"], result["evaluation"]["pages"])
        measurement = compare_pages(pages, expected, ref["regions"], ref["pages"])
        require(measurement == result["evaluation"] ==
                single_observation(events, "completed", "page_checks")["facts"]["observation"],
                "scored_page_evidence_changed", "failed")
    if "fonts" in stages and "configuration" in result:
        verify_clean_fonts(root, result, events, preflight)


def verified_score_repeats(root, scored, events, refs, results):
    observations = [item["observation"] for item in event_facts(events, "completed") if item["stage"] == "repeat"]
    require(len(observations) == len(scored["repeats"]) and
            scored["repeats"] == {item["version"]: item["comparison"] for item in observations},
            "scored_repeat_conflict", "failed")
    repeats = {}
    for name, entry in scored["repeats"].items():
        require(name in refs and entry["path"] == f"{name}-repeat.json", "scored_repeat_conflict", "failed")
        repeat = strict_json(artifact_read(root, entry))
        first, second = (results[f"{name}-{number}"] for number in (1, 2))
        comparison = compare_repeat(first["evaluation"], second["evaluation"])
        ref = refs[name]
        require(repeat == repeat_record(comparison, first["pdf"], second["pdf"], ref["specimen"], ref["key"],
                                        ref["configuration"]), "scored_repeat_conflict", "failed")
        repeats[name] = repeat
    return repeats


def repeat_record(comparison, first, second, binding, reference, configuration):
    repeat = comparison | {"first": first, "second": second, "binding": binding, "reference": reference,
                           "configuration": configuration, "containerDigestChanged": first["sha256"] != second["sha256"]}
    if repeat["containerDigestChanged"] and repeat["matches"]:
        repeat["containerDifference"] = "page pixels, geometry, masks and ordered text reproduce"
    return repeat


def read_scored_subject(root, report, expectations):
    locator = strict_json(artifact_read(root, report["evidenceRoot"]))
    require(locator["manifest"] == (report["scoredRun"] | {"path": "result.json"}) and
            report["reviewSubject"] == report["scoredRun"]["sha256"], "scored_review_locator_changed", "failed")
    scored_root = Path(locator["root"])
    scored, public = bound_input(scored_root, "result.json", locator["manifest"]["sha256"])
    require(public == report["scoredRun"] and scored["candidate"] == report["candidate"] and
            scored["outcome"] == report["scoreOutcome"] and scored["procedure"] == procedure_identity() and
            scored.get("frozenReference") == report["frozenReference"], "scored_review_subject_changed", "failed")
    events = check_journal(scored_root, scored)
    require(event_facts(events, "opened") == [{"phase": "score"}] and
            event_facts(events, "run-bound") == ([{"id": scored["run"], "procedure": scored["procedure"]}]
                                               if "run" in scored else []),
            "scored_run_binding_changed", "failed")
    require(scored["outcome"] in ("failed", "incomplete", "review-ready"), "scored_matrix_not_eligible")
    verify_observed_stages(scored, events, "stopped_score_binding_changed")
    refs, session = {}, None
    if "referenceInputs" in scored:
        inputs = strict_json(artifact_read(scored_root, scored["referenceInputs"]))
        _, original_context, refs = frozen_references(inputs | {"frozenSha256": scored["frozenReference"]},
                                                       scored["candidate"], expectations)
        if "nativeContext" in scored:
            scored_context = strict_json(artifact_read(scored_root, scored["nativeContext"]))
            compare_context(scored_context, original_context)
            session = scored_context["session"]
    results, coverage = verified_score_matrix(scored_root, scored, events, refs, expectations, session)
    checks = None
    if scored["outcome"] == "failed":
        require(report["failed"] == scored["failed"], "stopped_score_failure_unproved", "failed")
    elif scored["outcome"] == "review-ready":
        source_exclusions(scored_root, scored)
        checks = scored_review_checks(results)
        require(checks == scored["reviewChecks"], "scored_review_checks_changed", "failed")
    closing = single_observation(events, "score-closed")
    require(closing == events[-1] and closing["facts"] == {
            "result": score_close_facts(scored),
            "resultSha256": key({field: value for field, value in scored.items() if field != "journal"}),
            "historySha256": key(scored["journal"][:-1])},
            "stopped_score_binding_changed", "failed")
    return scored_root, scored, results, coverage, checks


def reopen_scored_subject(root, report, expectations):
    """Read the exact scored evidence from a final review bundle without advancing the review."""
    review_events = check_journal(root, report)
    opened = opened_review_subject(review_events, report, "review", SCORE_SUBJECT_FIELDS)
    scored_root, scored, results, coverage, checks = read_scored_subject(root, report, expectations)
    public = report["scoredRun"]
    bound, reviews = reopen_review_intake(root, report, review_events, opened, checks, scored.get("createdAtNs", 0))
    verify_review_result(report, review_events)
    completed = event_facts(review_events, "completed")
    expected = [{"stage": stage, "observation": {"verifiedScoredEvidence": report["evidenceRoot"]}}
                for stage in coverage]
    if len(bound) == len(REVIEW_ROLES):
        expected.append({"stage": "review", "observation": {"decisions": bound, "scoredRun": public}})
    if report.get("outcome") == "qualified":
        require(len(bound) == len(REVIEW_ROLES) and completed == expected and
                all(report[field] == scored[field] for field in ("attempts", "repeats", "configuration")) and
                report["scope"] == scored["fontConfiguration"] and
                report["versions"] == dict.fromkeys(SPECIMENS, "qualified") and
                report["timesNewRoman"] == ("qualified" if scored["fontConfiguration"] == "times-new-roman" else "open"),
                "candidate_review_changed", "failed")
        independent([reviews[role] for role in REVIEW_ROLES], source_exclusions(scored_root, scored))
    else:
        require(completed == expected[:len(completed)], "stopped_candidate_review_changed", "failed")
    return scored_root, scored, results, coverage


def reviewed_score(journal, cases, expectations):
    root = Path(cases["scoredRun"])
    scored, public = bound_input(root, "result.json", cases["scoredRunSha256"])
    failed = scored["outcome"] == "failed"
    if failed:
        journal.failed_reason = "scored_matrix_failed"
        journal.progress["failed"] = scored["failed"]
    path = journal.root / "restricted" / "scored-evidence-root.json"
    save_json(path, {"root": str(root), "manifest": public | {"path": "result.json"}})
    evidence_root = artifact(journal.root, path)
    subject = {"candidate": scored.get("candidate"), "scoredRun": public, "reviewSubject": public["sha256"],
               "frozenReference": scored.get("frozenReference"), "scoreOutcome": scored["outcome"], "evidenceRoot": evidence_root}
    checks = scored.get("reviewChecks") if scored["outcome"] == "review-ready" else None
    open_review_subject(journal, subject, checks)
    if failed:
        _, subject_issue = review_subject_evidence(journal, read_scored_subject, expectations)
        if subject_issue and subject_issue.outcome == "failed":
            raise subject_issue
        raise Hold(journal.failed_reason, "failed")
    if scored["outcome"] == "incomplete":
        _, subject_issue = review_subject_evidence(journal, read_scored_subject, expectations)
        if subject_issue:
            raise subject_issue
        raise Hold("scored_matrix_not_eligible")
    require(scored["outcome"] == "review-ready" and scored["procedure"] == procedure_identity() and checks,
            "scored_matrix_not_eligible")
    verified, subject_issue = review_subject_evidence(journal, read_scored_subject, expectations)
    bound, issues = keep_review(journal, cases, "candidate-decisions.json", checks, scored["createdAtNs"],
                                verified is not None)
    if subject_issue:
        raise subject_issue
    if journal.interrupted:
        raise KeyboardInterrupt
    if issues:
        review_open(journal, "independent_candidate_review_open")
        return
    _, _, _, coverage, _ = verified
    independent([cases["decisions"][role] for role in REVIEW_ROLES], source_exclusions(root, scored))
    journal.record("original-context-matched", {"sameOrdinaryLogon": True, "sameNativeStore": True})
    for stage in coverage:
        journal.complete(stage, {"verifiedScoredEvidence": evidence_root})
    journal.complete("review", {"decisions": bound, "scoredRun": public})
    journal.finish("qualified", "independent_candidate_review_met", **journal.progress,
                   scope=scored["fontConfiguration"], configuration=scored["configuration"],
                   repeats=scored["repeats"], attempts=scored["attempts"],
                   versions={name: "qualified" for name in SPECIMENS},
                   timesNewRoman="qualified" if scored["fontConfiguration"] == "times-new-roman" else "open")


def compare_context(observed, original):
    require(observed["session"] == original["session"], "original_ordinary_logon_changed")
    require(observed == original, "original_native_store_changed", "failed")


def qualification_run(args, journal, cases, expectations):
    journal.begin("candidate")
    record = read_json(args.candidate)
    intended = {field: value for field in ("specification", "revision", "tree")
                if isinstance(value := record.get(field), str) and re.fullmatch(r"[a-f0-9]{40}", value)}
    journal.record("candidate-requested", intended)
    windows = Windows()
    procedure = procedure_identity()
    candidate, seat, excluded = observe_candidate(record, args.fixture_executable, windows, journal)
    if args.phase == "score":
        journal.progress["candidate"] = candidate
    session = windows.session_identity(seat)
    conversion_session = windows.conversion_session(session)
    conversion_session.require_released()
    excluded_path = journal.root / "restricted" / "reviewer-exclusions.json"
    save_json(excluded_path, excluded)
    journal.run_id = str(uuid.uuid4())
    journal.record("run-bound", {"id": journal.run_id, "procedure": procedure})
    if args.phase == "score":
        journal.progress["run"] = journal.run_id
    if args.phase == "reference":
        store = NativeStore(journal.root / "restricted" / "native", args.fixture_executable, candidate["fixture"],
                            expectations)
        journal.begin("source")
        store.initialize(initialize_new=True)
        readbacks = {}
        for name in SPECIMENS:
            path, opened = store.reopen(name, journal.root / "restricted" / (name + "-custody"))
            readbacks[name] = native_readback(journal.root, path)
            journal.record("native-version-reopened", {"binding": store.bindings[name], "opened": opened.public})
        context = native_context(journal.root, store, session, readbacks)
        journal.complete("source", {"bindings": store.bindings})
        refs = {}
        order = [(name, name, None) for name in SPECIMENS]
    else:
        original, original_context, refs = frozen_references(cases, candidate, expectations, session)
        store = NativeStore(original / "restricted" / "native", args.fixture_executable, candidate["fixture"],
                            expectations)
        journal.begin("source")
        store.initialize(initialize_new=False)
        context = native_context(original, store, session, original_context["readbacks"])
        compare_context(context, original_context)
        require(all(store.bindings[name] == refs[name]["specimen"] for name in SPECIMENS),
                "frozen_native_version_mismatch", "failed")
        journal.complete("source", {"bindings": store.bindings, "frozen": cases["frozenSha256"],
                                    "sameOrdinaryLogon": True, "sameNativeStore": True})
        path = journal.root / "restricted" / "reference-inputs.json"
        save_json(path, {field: cases[field] for field in ("referenceRun", "frozen")})
        journal.progress.update(referenceInputs=artifact(journal.root, path), frozenReference=cases["frozenSha256"])
        order = SCORED_CASES

    results, clean, entries, repeats, repeat_entries = {}, {}, {}, {}, {}
    context_path = journal.root / "restricted" / "native-context.json"
    save_json(context_path, context)
    failures = []
    journal.progress.update(candidate=candidate, nativeContext=artifact(journal.root, context_path),
                            attempts=entries, failed=failures)
    tools = Tools(read_json(args.toolchain), candidate, seat, windows, journal)
    if args.phase == "score":
        journal.progress["fontConfiguration"] = tools.preflight["fontConfiguration"]
    tools.conversion_session = conversion_session
    require(all(ref["attempt"]["configurationPreflight"] == key(tools.preflight) for ref in refs.values()),
            "frozen_tool_configuration_changed")
    for label, name, control in order:
        parent = clean.get(f"{name}-1") if control != "wrong-version" else None
        if control and control != "wrong-version" and parent is None:
            journal.record("case-withheld", {"attempt": label, "reason": "exact_clean_parent_unavailable"})
            continue
        if args.phase == "score":
            journal.record("case-started", {"attempt": label})
        result, retained = attempt(journal, label, name, store, tools, expectations, refs.get(name), control, parent)
        results[label] = result
        if result["outcome"] == "failed":
            journal.failed_reason = result["reason"]
            failures.append(label)
        entries[label] = artifact(journal.root, journal.root / label / "result.json")
        closure = {"attempt": label, "result": entries[label],
                   "outcome": result["outcome"], "lastCompletedStage": result["lastCompletedStage"]}
        if args.phase == "score":
            closure.update(stoppedStage=result["stoppedStage"], sessionBlocked=result.get("sessionBlocked", False),
                           operatorStopped=result.get("operatorStopped", False))
        journal.record("attempt-closed", closure)
        if retained:
            clean[label] = retained
            if label.endswith("-2"):
                first = clean.get(f"{name}-1")
                if first:
                    journal.begin("repeat")
                    repeat = repeat_record(compare_repeat(first["evaluation"], retained["evaluation"]),
                                           first["pdf"], retained["pdf"], store.bindings[name],
                                           refs[name]["key"], result["configuration"])
                    if not repeat["matches"]:
                        journal.failed_reason = "repeat_comparison_failed"
                        failures.append(name)
                    path = journal.root / f"{name}-repeat.json"
                    save_json(path, repeat)
                    repeats[name] = repeat
                    repeat_entries[name] = artifact(journal.root, path)
                    journal.complete("repeat", {"version": name, "comparison": repeat_entries[name]})
        if result.get("sessionBlocked") or result.get("operatorStopped"):
            break

    ready = all(label in results and case_ready(results[label], control, expectations[name]["pages"])
                for label, name, control in order)
    if args.phase == "score":
        ready = ready and set(repeats) == set(SPECIMENS) and all(v["matches"] for v in repeats.values())
    if ready:
        conversion_session.require_released()
    summary = matrix_summary(results, repeats, tools.preflight["fontConfiguration"] != "times-new-roman" or
                             any(r.get("fontSubstitutionObserved") for r in results.values()))
    outcome = ("reference-captured" if args.phase == "reference" else "review-ready") if ready else (
        "failed" if summary["failed"] else "incomplete")
    configuration = {name: next((r["configuration"] for r in results.values()
                                if r["attempt"]["specimen"]["specimen"] == name and "configuration" in r), None)
                     for name in SPECIMENS}
    require(procedure == procedure_identity(), "procedure_changed_during_run", "failed")
    verify_checkout(candidate)
    final = journal.progress | {"procedure": procedure, "run": journal.run_id,
             "createdAtNs": time.time_ns(), "reviewerExclusionsSha256": snapshot(excluded_path, 65536).facts["sha256"],
             "attempts": entries, "withheldAttempts": [label for label, *_ in order if label not in entries],
             "fontConfiguration": tools.preflight["fontConfiguration"], "configuration": configuration,
             "repeats": repeat_entries, **summary}
    if args.phase == "score" and ready:
        final["reviewChecks"] = scored_review_checks(results)
    journal.finish(outcome, "independent_review_pending" if ready else "qualification_checks_open", **final)


def parse_args(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--phase", choices=("reference", "propose", "freeze", "score", "review"), required=True)
    for name in ("candidate", "toolchain", "fixture-executable", "cases", "evidence"):
        parser.add_argument("--" + name, type=Path, required=name in ("cases", "evidence"))
    args = parser.parse_args(argv)
    if args.phase in ("reference", "score") and not all((args.candidate, args.toolchain, args.fixture_executable)):
        parser.error("reference and score require the candidate, toolchain and fixture executable")
    return args


def main(argv=None):
    args = parse_args(argv)
    try:
        regular_path(args.evidence.parent)
        require(args.evidence.is_absolute() and not args.evidence.is_relative_to(REPO) and
                not args.evidence.exists(), "fresh_external_evidence_root_required")
        journal = Journal(args.evidence, {"phase": args.phase})
    except (Hold, OSError):
        print("Evidence directory must be new, local and outside the checkout.", file=sys.stderr)
        return 2
    try:
        if args.phase == "score":
            journal.progress.update(candidate=None, frozenReference=None, procedure=procedure_identity())
        cases = read_json(args.cases)
        expected = load_expectations()
        if args.phase == "propose":
            reference_proposal(journal, cases, expected)
        elif args.phase == "freeze":
            freeze_reference(journal, cases, expected)
        elif args.phase == "review":
            reviewed_score(journal, cases, expected)
        else:
            qualification_run(args, journal, cases, expected)
    except (Hold, OSError, KeyError, ValueError, TypeError, IndexError, AttributeError, ImportError,
            struct.error, ET.ParseError, zipfile.BadZipFile, zlib.error, subprocess.SubprocessError,
            KeyboardInterrupt) as error:
        try:
            require(not journal.journal_write_unproved, "journal_write_unproved")
            if journal.phase == "score" and journal.observations[-1]["event"] == "score-closed":
                # The terminal publication already recovered or exhausted its owned retry.
                raise
            issue = log_issue(journal, error)
            journal.finish("failed" if journal.failed_reason else issue.outcome, issue.reason,
                           **journal.progress,
                           **({"priorFailure": journal.failed_reason} if journal.failed_reason else {}))
        except (Hold, OSError, KeyboardInterrupt):
            print("failed" if journal.failed_reason else "incomplete")
            return 2
    try:
        outcome = read_json(journal.root / "result.json")["outcome"]
    except (Hold, OSError, ValueError, KeyError, KeyboardInterrupt):
        print("failed" if journal.failed_reason else "incomplete")
        return 2
    print(outcome)
    return 2 if outcome in ("failed", "incomplete") else 0


if __name__ == "__main__":
    sys.exit(main())
