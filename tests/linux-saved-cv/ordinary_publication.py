"""Independent observation of the first ordinary Materials catalogue.

Only the admitted synthetic account and exact native test actor are used here.
Direct fixture mutations model directory contenders and corruption; they do not
qualify an earlier product, stock startup, power-loss durability or inspection.
"""

import ctypes
from itertools import combinations
from dataclasses import dataclass
import os
from pathlib import Path
import pwd
import re
import selectors
import signal
import struct
import subprocess
import time
import uuid

import observe
import ordinary_publication_records as records


PREFIX = ".kareero-catalogue-"
FINAL = "com.ejupilabs.kareero"
CONFIG = "configuration/" + FINAL
DATA = "data"
CONTROL = CONFIG + "/saved-cv-inspection-workspace-ownership"
CHAIN = CONTROL + "/workspace-chain.log"
TERMINAL = CONTROL + "/workspace-terminal.log"
ORIGIN = CONTROL + "/workspace-origin.json"
PENDING = CONTROL + "/workspace-origin.pending"
MATERIALS = CONFIG + "/saved-cv-materials"
RESERVED = MATERIALS + "/origin-reserved.json"
SETTLED = MATERIALS + "/origin-settled.json"
DATABASE = "campaign-reviewed-materials.sqlite3"
SELECTOR = ("applicant_enrollment_bootstrap::linux::anchor::workspace_birth::"
            "ordinary_tests::ordinary_publication_actor")
ACTOR_ARGS = ("--ignored", "--exact", SELECTOR, "--nocapture", "--test-threads=1", "--format", "pretty")
READY = "ORDINARY_CV_PUBLICATION_READY"
PAUSED = "ORDINARY_CV_PUBLICATION_PAUSED "
CONFIRMED = "ORDINARY_CV_PUBLICATION_CONFIRMED"
HELD = "ORDINARY_CV_PUBLICATION_HELD"
TEST_PREFIX = f"test {SELECTOR} ... "
TEST_SUMMARY = re.compile(r"test result: ok\. 1 passed; 0 failed; 0 ignored; 0 measured; "
                          r"[0-9]+ filtered out; finished in [0-9]+\.[0-9]+s")
EXPECTED_COUNTS = {"ordinaryCases": 59, "ordinaryActors": 122, "ordinaryColdReads": 59,
                   "ordinaryInterruptions": 42, "ordinaryColdConfirmed": 9,
                   "ordinaryMoves": 21, "ordinarySyncBoundaries": 269}
NATIVE_PREPARED = "native-preparation-reviewed"
NATIVE_CHOICE_COUNTS = {"nativeChoiceCases": 3, "nativeChoiceActors": 4, "nativePreparations": 3,
                        "nativeDeclines": 1, "nativeCompetitionRefusals": 1,
                        "nativePublications": 1, "nativeColdConfirmed": 1}
PUBLISHED_SELECTOR = "campaign_materials::draft_order::tests::original_processes::published_save_actor"
PUBLISHED_ARGS = ("--ignored", "--exact", PUBLISHED_SELECTOR, "--nocapture", "--test-threads=1", "--format", "pretty")
REORDER_SELECTOR = "campaign_materials::draft_order::tests::reorder_actor::reorder_writer_actor"
REORDER_ARGS = ("--ignored", "--exact", REORDER_SELECTOR, "--nocapture", "--test-threads=1", "--format", "pretty")
PUBLISHED_READY = "PUBLISHED_MATERIALS_CASE_READY"
PUBLISHED_COMPLETE = "PUBLISHED_MATERIALS_CASE_COMPLETE"
PUBLISHED_SAVE_COUNTS = {
    "publishedSaveCases": 4, "publishedSaveActors": 16, "publishedSavePreparations": 4,
    "publishedSavePublications": 4, "publishedSavePublicationColdReads": 4,
    "publishedSaveIssues": 4, "publishedSaveColdReads": 4,
    "publishedSaveQualifiedClaims": 12, "publishedSaveOrdinaryClaims": 4,
}

INSPECTION_COUNTS = {
    "inspectionCases": 4, "inspectionActors": 8, "inspectionPreparations": 12,
    "inspectionCancellations": 4, "inspectionWithdrawals": 4, "inspectionStaleRefusals": 8,
    "inspectionGenerations": 4, "inspectionSuppressedReplies": 2, "inspectionReplayRefusals": 2,
    "inspectionSettledPrepareRefusals": 4, "inspectionColdActors": 4,
    "inspectionInitialChecks": 4, "inspectionHistoricalChecks": 12, "inspectionUnwitnessedRefusals": 8,
}

IN_ATTRIB = 0x4
IN_MODIFY = 0x2
IN_CLOSE_WRITE = 0x8
IN_MOVED_FROM = 0x40
IN_MOVED_TO = 0x80
IN_CREATE = 0x100
IN_DELETE = 0x200
IN_DELETE_SELF = 0x400
IN_MOVE_SELF = 0x800
IN_ISDIR = 0x40000000
WATCH_MASK = IN_ATTRIB | IN_MOVE_SELF | IN_DELETE_SELF | IN_MOVED_FROM | IN_MOVED_TO | IN_CREATE | IN_DELETE
EVENT = struct.Struct("=iIII")
LIBC = ctypes.CDLL(None, use_errno=True)
LIBC.inotify_init1.argtypes = [ctypes.c_int]
LIBC.inotify_init1.restype = ctypes.c_int
LIBC.inotify_add_watch.argtypes = [ctypes.c_int, ctypes.c_char_p, ctypes.c_uint32]
LIBC.inotify_add_watch.restype = ctypes.c_int
DATABASE_SCHEMA = ("CREATE TABLE material_reviews(operation TEXT PRIMARY KEY NOT NULL,goal TEXT NOT NULL,"
                   "review_digest TEXT NOT NULL,draft_digest TEXT NOT NULL,token TEXT NOT NULL,record TEXT NOT NULL,"
                   "docx BLOB NOT NULL,content_digest TEXT NOT NULL,save_attempted INTEGER NOT NULL "
                   "CHECK(save_attempted IN (0,1))) STRICT")


def require(condition, category="ORDINARY_STATE"):
    observe.require(condition, category)


@dataclass(frozen=True)
class Stage:
    chain: int
    terminal: int
    origin: str | None = None
    workspace: str | None = None
    materials: int = 0  # 1 reserved, 2 empty file, 3 closed database, 4 settled

    @property
    def published(self):
        return self.chain == self.terminal == 3 and self.workspace == FINAL and self.materials == 4


def stages():
    """Independent milestones from the accepted first-publication contract."""
    result = {}

    def append(label, before, after):
        result[f"before-{label}"] = before
        for suffix in (f"before-{label}-sync", f"after-{label}-sync", f"after-{label}"):
            result[suffix] = after

    reserve = Stage(1, 1)
    origin = Stage(1, 1, ORIGIN)
    sibling = Stage(1, 1, ORIGIN, "sibling")
    prepared = Stage(2, 2, ORIGIN, "sibling")
    settled = Stage(2, 2, ORIGIN, "sibling", 4)
    moved = Stage(2, 2, ORIGIN, FINAL, 4)
    published = Stage(3, 3, ORIGIN, FINAL, 4)
    append("reserved-chain", Stage(0, 0), Stage(1, 0))
    append("reserved-terminal", Stage(1, 0), reserve)
    result["before-origin"] = reserve
    for point in ("before-origin-sync", "after-origin-sync", "after-origin-close"):
        result[point] = Stage(1, 1, PENDING)
    result["after-origin"] = result["before-preparation"] = origin
    result["after-preparation"] = sibling
    append("prepared-chain", sibling, Stage(2, 1, ORIGIN, "sibling"))
    append("prepared-terminal", Stage(2, 1, ORIGIN, "sibling"), prepared)
    result["before-materials-reservation"] = prepared
    for index, name in enumerate(("materials-reserved", "materials-created", "materials-initialized", "materials-settled"), 1):
        result[name] = Stage(2, 2, ORIGIN, "sibling", index)
    result["before-move"] = settled
    for point in ("after-move", "before-parent-sync", "after-parent-sync"):
        result[point] = moved
    append("published-chain", moved, Stage(3, 2, ORIGIN, FINAL, 4))
    append("published-terminal", Stage(3, 2, ORIGIN, FINAL, 4), published)
    result["before-release"] = result["after-release"] = published
    return result


STAGES = stages()
MILESTONES = tuple(STAGES)


def read_marker():
    try:
        descriptor, meta = observe.regular(observe.SCOPE_ROOT / "ordinary-publication-account", 0, 32, 0o444)
        with os.fdopen(descriptor, "rb") as stream:
            raw = stream.read(33)
            require(len(raw) == meta.st_size and os.fstat(stream.fileno()).st_ino == meta.st_ino,
                    "ORDINARY_GATE")
            return raw
    except (OSError, observe.Refusal):
        raise observe.Refusal("ORDINARY_GATE") from None


def require_marker(uid):
    require(uid > 0 and read_marker() == f"{uid}\n".encode("ascii"), "ORDINARY_GATE")


class Activity:
    """Exactly one ready, the prescribed ordered pauses, and one result."""
    def __init__(self, pauses):
        self.expected = [READY, *(PAUSED + phase for phase in pauses)]
        self.position = 0
        self.result = None

    def accept(self, token):
        require(self.result is None, "ORDINARY_SEQUENCE")
        if self.position < len(self.expected):
            require(token == self.expected[self.position], "ORDINARY_SEQUENCE")
            self.position += 1
        else:
            require(token in (CONFIRMED, HELD), "ORDINARY_SEQUENCE")
            self.result = token.removeprefix("ORDINARY_CV_PUBLICATION_")

    def finish(self, expected, retired):
        require(self.position == len(self.expected) and self.result == expected, "ORDINARY_SEQUENCE")
        require(retired, "ORDINARY_RETIREMENT")

    def finish_interrupted(self, retired):
        require(self.position == len(self.expected) and self.result is None, "ORDINARY_SEQUENCE")
        require(retired, "ORDINARY_RETIREMENT")


class PublishedActivity:
    def __init__(self):
        self.position = 0

    def accept(self, token):
        expected = (PUBLISHED_READY, PUBLISHED_COMPLETE)
        require(self.position < len(expected) and token == expected[self.position], "PUBLISHED_SAVE_SEQUENCE")
        self.position += 1

    def finish(self, retired):
        require(self.position == 2, "PUBLISHED_SAVE_SEQUENCE")
        require(retired, "ORDINARY_RETIREMENT")


def require_created(events, parent, sibling):
    require(events == [(parent, IN_CREATE | IN_ISDIR, 0, sibling)], "ORDINARY_MOVE")


def require_restored_edge(events, parent, edge):
    require(events == [(parent, IN_CREATE | IN_ISDIR, 0, edge),
                       (parent, IN_DELETE | IN_ISDIR, 0, edge)], "ORDINARY_MOVE")


def require_move(events, parent, original, sibling):
    require(len(events) == 3, "ORDINARY_MOVE")
    departure, arrival, self_move = events
    require(departure[:2] == (parent, IN_MOVED_FROM | IN_ISDIR) and departure[3] == sibling
            and arrival == (parent, IN_MOVED_TO | IN_ISDIR, departure[2], FINAL.encode())
            and departure[2] != 0 and self_move[0] == original and self_move[2:] == (0, b"")
            and self_move[1] & ~IN_ISDIR == IN_MOVE_SELF, "ORDINARY_MOVE")


class Movement:
    """One independent native queue from absent data leaf through actor retirement."""
    def __init__(self, data):
        self.fd = LIBC.inotify_init1(os.O_NONBLOCK | os.O_CLOEXEC)
        require(self.fd >= 0, "ORDINARY_MOVE")
        try:
            self.parent = self.add(data)
        except BaseException:
            os.close(self.fd)
            raise
        self.original = None
        self.sibling = None
        self.moved = False

    def __enter__(self):
        return self

    def __exit__(self, *exc):
        os.close(self.fd)

    def add(self, path, mask=WATCH_MASK):
        watch = LIBC.inotify_add_watch(self.fd, os.fsencode(path), mask)
        require(watch >= 0, "ORDINARY_MOVE")
        return watch

    def drain(self):
        events = []
        while True:
            try:
                raw = os.read(self.fd, 65536)
            except BlockingIOError:
                break
            require(raw, "ORDINARY_MOVE")
            offset = 0
            while offset < len(raw):
                require(len(raw) - offset >= EVENT.size and len(events) < 128, "ORDINARY_MOVE")
                watch, mask, cookie, length = EVENT.unpack_from(raw, offset)
                offset += EVENT.size
                require(length <= len(raw) - offset and length <= 272, "ORDINARY_MOVE")
                value = raw[offset:offset + length]
                offset += length
                name = value.split(b"\0", 1)[0]
                require(not length or value[len(name):] == b"\0" * (length - len(name)), "ORDINARY_MOVE")
                events.append((watch, mask, cookie, name))
        return events

    def stage(self, point, root, sibling):
        events = self.drain()
        if point == "after-preparation":
            require(self.original is None and sibling is not None, "ORDINARY_MOVE")
            self.sibling = os.fsencode(sibling)
            require_created(events, self.parent, self.sibling)
            self.original = self.add(root / DATA / sibling)
            require(self.original != self.parent and not self.drain(), "ORDINARY_MOVE")
        elif point == "materials-created":
            require(self.original is not None and events[:1] == [(self.original, IN_CREATE, 0, DATABASE.encode())]
                    and all(event == (self.original, IN_ATTRIB, 0, DATABASE.encode()) for event in events[1:]),
                    "ORDINARY_MOVE")
        elif point == "materials-initialized":
            self.material_events(events)
        elif point == "after-move":
            require(not self.moved and self.original is not None, "ORDINARY_MOVE")
            require_move(events, self.parent, self.original, self.sibling)
            self.moved = True
        else:
            require(not events, "ORDINARY_MOVE")

    def material_events(self, events):
        journal = DATABASE.encode() + b"-journal"
        journal_present = False
        for watch, mask, cookie, name in events:
            require(watch == self.original and cookie == 0, "ORDINARY_MOVE")
            if name == journal and mask == IN_CREATE and not journal_present:
                journal_present = True
            elif name == journal and mask == IN_DELETE and journal_present:
                journal_present = False
            else:
                require(mask == IN_ATTRIB and (name == DATABASE.encode() or name == journal and journal_present),
                        "ORDINARY_MOVE")
        require(not journal_present, "ORDINARY_MOVE")

    def challenge(self, challenge):
        events = self.drain()
        final = FINAL.encode()
        creation = (self.parent, IN_CREATE | IN_ISDIR, 0, final)
        if challenge in ("gap-empty", "gap-populated"):
            require(events == [creation], "ORDINARY_MOVE")
        elif challenge == "transient":
            require(events == [creation, (self.parent, IN_DELETE | IN_ISDIR, 0, final)], "ORDINARY_MOVE")
        elif challenge == "sibling-content":
            require(events == [(self.original, IN_CREATE, 0, b"uninvited")], "ORDINARY_MOVE")
        elif challenge == "sibling-substitution":
            require(len(events) == 4, "ORDINARY_MOVE")
            departure, arrival, own_move, replacement = events
            require(departure[:2] == (self.parent, IN_MOVED_FROM | IN_ISDIR) and departure[2] != 0
                    and departure[3] == self.sibling
                    and arrival == (self.parent, IN_MOVED_TO | IN_ISDIR, departure[2], b"retained-sibling")
                    and own_move[0] == self.original and own_move[1] & ~IN_ISDIR == IN_MOVE_SELF
                    and own_move[2:] == (0, b"")
                    and replacement == (self.parent, IN_CREATE | IN_ISDIR, 0, self.sibling), "ORDINARY_MOVE")
        else:
            require(not events, "ORDINARY_MOVE")

    def quiet(self):
        require(not self.drain(), "ORDINARY_MOVE")

    def watch_passive(self, root, inventory):
        """Detect transient writes on every existing owner-private directory."""
        watches = {self.add(root / leaf, WATCH_MASK | IN_MODIFY | IN_CLOSE_WRITE)
                   for leaf, entry in inventory.items() if entry.directory}
        require(len(watches) == sum(entry.directory for entry in inventory.values())
                and self.parent in watches, "ORDINARY_MOVE")
        self.quiet()


def write_fixture(path, raw):
    fd = os.open(path, os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW | os.O_WRONLY | os.O_CLOEXEC, 0o600)
    with os.fdopen(fd, "wb") as stream:
        stream.write(raw)


def identity(entry):
    return entry.directory, entry.device, entry.inode, entry.mode, entry.handle


def native_identity(path):
    fd = os.open(path, os.O_PATH | os.O_NOFOLLOW | os.O_CLOEXEC)
    try:
        return observe.native_handle(fd)
    finally:
        os.close(fd)


def closed_catalogue(path):
    try:
        with observe.reader(path, 0x4B434D54) as db:
            require(db.execute("PRAGMA user_version").fetchone() == (1,), "ORDINARY_CATALOGUE")
            schema = observe.rows(db, "SELECT type,name,tbl_name,sql FROM sqlite_schema ORDER BY name", 2)
            require(schema == [("table", "material_reviews", "material_reviews", DATABASE_SCHEMA),
                               ("index", "sqlite_autoindex_material_reviews_1", "material_reviews", None)],
                    "ORDINARY_CATALOGUE")
            require(db.execute("PRAGMA integrity_check(1)").fetchone() == ("ok",), "ORDINARY_CATALOGUE")
            require(observe.rows(db, "SELECT * FROM material_reviews", 0) == [], "ORDINARY_CATALOGUE")
    except (OSError, ValueError, observe.sqlite3.Error, observe.Refusal):
        raise observe.Refusal("ORDINARY_CATALOGUE") from None


class Case:
    def __init__(self, args):
        self.args = args
        self.root = args.home / (PREFIX + str(uuid.uuid4()))
        self.root.mkdir(mode=0o700)
        for name in ("configuration", CONFIG, DATA, DATA + "/unrelated-installed"):
            (self.root / name).mkdir(mode=0o700)
        for name in ("configuration/unrelated-configuration", CONFIG + "/unrelated-settings",
                     DATA + "/unrelated-installed/entry"):
            write_fixture(self.root / name, b"synthetic unrelated content\n")
        self.base = self.snapshot()
        require(set(self.base) == {"", "configuration", CONFIG, DATA, DATA + "/unrelated-installed",
                                  "configuration/unrelated-configuration", CONFIG + "/unrelated-settings",
                                  DATA + "/unrelated-installed/entry"})
        self.objects = {}
        self.immutable = {}
        self.last = self.base
        self.operation = None
        self.sibling = None
        self.stage_value = None

    def snapshot(self):
        return observe.snapshot(self.root, self.args.uid, physical=True)

    def base_current(self, current):
        for name, old in self.base.items():
            require(name in current)
            if old.directory:
                require(identity(current[name]) == identity(old))
            else:
                require(current[name] == old)

    def locations_current(self):
        for name in ("", "configuration", CONFIG, DATA):
            location = self.root / name
            observe.private_directory(location, self.args.uid)
            require(location.resolve(strict=True) == location, "ORDINARY_ACTOR")

    def workspace(self, stage):
        if stage.workspace is None:
            return None
        if stage.workspace == "sibling":
            require(self.sibling is not None)
            return DATA + "/" + self.sibling
        return DATA + "/" + FINAL

    def read(self, leaf, limit):
        return observe.read_private(self.root / leaf, self.args.uid, limit)

    def expected_leaves(self, stage):
        leaves = {CONTROL, CHAIN, TERMINAL}
        if stage.origin:
            leaves.add(stage.origin)
        workspace = self.workspace(stage)
        if workspace:
            leaves.add(workspace)
        if stage.materials:
            leaves.update((MATERIALS, RESERVED))
        if stage.materials >= 2:
            leaves.add(workspace + "/" + DATABASE)
        if stage.materials >= 4:
            leaves.add(SETTLED)
        return leaves

    def role_leaves(self, stage):
        paths = {"config": CONFIG, "data": DATA, "control": CONTROL, "chain": CHAIN, "terminal": TERMINAL}
        if stage.origin:
            paths["origin"] = stage.origin
        workspace = self.workspace(stage)
        if workspace:
            paths["workspace"] = workspace
        if stage.materials:
            paths.update(materials_control=MATERIALS, materials_reserved=RESERVED)
        if stage.materials >= 2:
            paths["store"] = workspace + "/" + DATABASE
        if stage.materials >= 4:
            paths["materials_settled"] = SETTLED
        return paths

    def check_records(self, current, stage):
        paths = self.role_leaves(stage)
        require(set(paths.values()) <= set(current))
        chain = self.read(CHAIN, records.MAX_LOG)
        terminal = self.read(TERMINAL, records.MAX_LOG)
        origin = self.read(stage.origin, records.MAX_PAYLOAD) if stage.origin else None
        material = []
        if stage.materials:
            material.append(self.read(RESERVED, records.MAX_MATERIAL_RECORD))
        if stage.materials >= 4:
            material.append(self.read(SETTLED, records.MAX_MATERIAL_RECORD))
        operation = records.verify_records(self.args.uid, str(self.root / DATA / FINAL),
                                           {role: current[leaf] for role, leaf in paths.items()},
                                           chain, terminal, origin, material, (stage.chain, stage.terminal))
        if operation is not None:
            require(self.operation is None or self.operation == operation, "ORDINARY_RECORDS")
            self.operation = operation
            self.sibling = ".kareero-cv-" + operation + ".pending"
        return paths

    def check_stage(self, stage):
        current = self.snapshot()
        self.base_current(current)
        require(set(current) == set(self.base) | self.expected_leaves(stage))
        paths = self.check_records(current, stage)
        for role, leaf in paths.items():
            entry = current[leaf]
            original = self.objects.setdefault(role, identity(entry))
            require(identity(entry) == original, "ORDINARY_RECORDS")
            immutable = role in ("origin", "materials_reserved", "materials_settled") or role == "store" and stage.materials >= 3
            if immutable:
                previous = self.immutable.setdefault(role, entry)
                require(previous == entry, "ORDINARY_RECORDS")
        if stage.materials == 2:
            require(current[paths["store"]].size == 0, "ORDINARY_CATALOGUE")
        if stage.materials >= 3:
            require(current[paths["store"]].size > 0, "ORDINARY_CATALOGUE")
            closed_catalogue(self.root / paths["store"])
            observe.unchanged(current, self.snapshot())
        self.stage_value = stage
        self.last = current

    def unchanged(self, expected=None):
        observe.unchanged(self.last if expected is None else expected, self.snapshot())

    def mutate(self, challenge):
        before = self.snapshot()
        self.unchanged()
        final = self.root / DATA / FINAL
        if challenge in ("occupied", "gap-empty", "gap-populated", "transient"):
            final.mkdir(mode=0o700)
            if challenge in ("occupied", "gap-populated"):
                write_fixture(final / "earlier-material", b"synthetic contender bytes\n")
            if challenge == "transient":
                final.rmdir()
                self.unchanged()
        elif challenge == "sibling-content":
            write_fixture(self.root / DATA / self.sibling / "uninvited", b"synthetic sibling content\n")
        elif challenge == "sibling-substitution":
            sibling = self.root / DATA / self.sibling
            sibling.rename(self.root / DATA / "retained-sibling")
            sibling.mkdir(mode=0o700)
        else:
            raise observe.Refusal("ORDINARY_STATE")
        self.last = self.snapshot()
        self.base_current(self.last)
        added = set()
        if challenge == "sibling-substitution":
            original = DATA + "/" + self.sibling
            added.add(DATA + "/retained-sibling")
            require(identity(before[original]) == identity(self.last[DATA + "/retained-sibling"])
                    and identity(before[original]) != identity(self.last[original]), "ORDINARY_MOVE")
        elif challenge in ("occupied", "gap-empty", "gap-populated"):
            added.add(DATA + "/" + FINAL)
            if challenge in ("occupied", "gap-populated"):
                added.add(DATA + "/" + FINAL + "/earlier-material")
        elif challenge == "sibling-content":
            added.add(DATA + "/" + self.sibling + "/uninvited")
        require(added.isdisjoint(before) and set(self.last) == set(before) | added)
        for name, old_entry in before.items():
            if challenge == "sibling-substitution" and name == DATA + "/" + self.sibling:
                continue
            if old_entry.directory:
                require(identity(self.last[name]) == identity(old_entry))
            else:
                require(self.last[name] == old_entry)

    def corrupt(self, kind):
        require(self.stage_value.published)
        self.unchanged()
        original = self.last
        if kind in ("chain-prefix", "terminal-prefix"):
            leaf = CHAIN if kind == "chain-prefix" else TERMINAL
            raw = self.read(leaf, records.MAX_LOG)
            frames = records.split_frames(raw, 3)
            fd = os.open(self.root / leaf, os.O_WRONLY | os.O_NOFOLLOW | os.O_CLOEXEC)
            try:
                os.ftruncate(fd, len(frames[0][1]) + len(frames[1][1]))
            finally:
                os.close(fd)
            self.last = self.snapshot()
            require(set(self.last) == set(original) and identity(self.last[leaf]) == identity(original[leaf])
                    and self.last[leaf].size < original[leaf].size and self.last[leaf].sha256 != original[leaf].sha256)
        elif kind in ("origin-copy", "store-copy"):
            leaf = ORIGIN if kind == "origin-copy" else DATA + "/" + FINAL + "/" + DATABASE
            raw = self.read(leaf, records.MAX_PAYLOAD if kind == "origin-copy" else observe.MAX_INVENTORY_BYTES)
            retired = self.root / "retained-original"
            (self.root / leaf).rename(retired)
            write_fixture(self.root / leaf, raw)
            self.last = self.snapshot()
            require(set(self.last) == set(original) | {"retained-original"}
                    and identity(self.last["retained-original"]) == identity(original[leaf])
                    and identity(self.last[leaf]) != identity(original[leaf])
                    and self.last[leaf].sha256 == original[leaf].sha256 and self.last[leaf].size == original[leaf].size)
        else:
            raise observe.Refusal("ORDINARY_STATE")
        for name, entry in original.items():
            if name != leaf:
                if entry.directory:
                    require(identity(self.last[name]) == identity(entry))
                else:
                    require(self.last[name] == entry)
        try:
            self.check_records(self.last, self.stage_value)
        except observe.Refusal as refusal:
            require(refusal.args == ("ORDINARY_RECORDS",), "ORDINARY_RECORDS")
        else:
            raise observe.Refusal("ORDINARY_RECORDS")


class ChoiceCase(Case):
    """The real account preparation starts with only an original private scope."""
    def __init__(self, args):
        self.args = args
        self.root = args.home / (PREFIX + str(uuid.uuid4()))
        self.root.mkdir(mode=0o700)
        write_fixture(self.root / "unrelated-entry", b"synthetic retained content\n")
        self.base = self.snapshot()
        require(set(self.base) == {"", "unrelated-entry"})
        self.objects = {}
        self.immutable = {}
        self.last = self.base
        self.operation = None
        self.sibling = None
        self.stage_value = None
        self.parent_names = {"configuration", CONFIG, DATA}
        self.parents_complete = False

    def locations_current(self):
        if self.parents_complete:
            super().locations_current()
        else:
            observe.private_directory(self.root, self.args.uid)
            require(self.root.resolve(strict=True) == self.root, "ORDINARY_ACTOR")
            self.unchanged(self.base)

    def complete_parents(self):
        require(not self.parents_complete, "ORDINARY_SEQUENCE")
        current = self.snapshot()
        self.base_current(current)
        require(self.parent_names <= set(current) and all(current[name].directory for name in self.parent_names))
        parents = {identity(current[name]) for name in self.parent_names | {""}}
        require(len(parents) == len(self.parent_names) + 1, "ORDINARY_RECORDS")
        # Only the three reviewed parent paths enter the new baseline. The
        # existing terminal verifier requires the entire remaining inventory.
        self.base = {**self.base, **{name: current[name] for name in self.parent_names}}
        self.parents_complete = True
        self.locations_current()
        self.check_stage(STAGES["after-release"])


class PublishedCase(ChoiceCase):
    """A new native choice consumed only for actual published Save and recovery."""


class Actor:
    def __init__(self, run, case, action, pauses, *, reorder_writer=None):
        require(reorder_writer in (None, "earlier", "current"), "IMAGE")
        self.run = run
        self.case = case
        self.reorder_writer = reorder_writer
        self.activity = Activity(pauses)
        self.process = None
        self.buffer = bytearray()
        self.total = 0
        self.identity = None
        self.prefixed = False
        self.eof = False
        self._process_boundary = "STARTUP"
        self.command = ACTOR_ARGS
        self.test_prefix = TEST_PREFIX
        self.environment = {"PATH": "/usr/bin:/bin", "LANG": "C", "LC_ALL": "C", "RUST_BACKTRACE": "0",
                            "HOME": str(run.args.home), "XDG_CONFIG_HOME": str(case.root / "configuration"),
                            "XDG_DATA_HOME": str(case.root / DATA), "KAREERO_ORDINARY_CV_PUBLICATION_TEST": action,
                            "KAREERO_ORDINARY_CV_PUBLICATION_PAUSE": "all"}

    def _process_refusal(self, failure):
        role = getattr(self, "_reservation_process_role", None)
        report = getattr(self.run, "report", {})
        if (role is not None and report.get("schema") == "linux-saved-cv-v9"
                and report.get("case") == "FIRST_RESERVATION"):
            return f"RESERVATION_PROCESS_{role}_{self._process_boundary}_{failure}"
        return "ORDINARY_ACTOR"

    def execution_image(self):
        if self.reorder_writer is None:
            require(REORDER_SELECTOR not in self.command, "IMAGE")
            return self.run.args.executable, self.run.image
        require(self.command == REORDER_ARGS, "IMAGE")
        images = getattr(self.run.args, "reorder_images", None)
        require(type(images) is dict and set(images) == {"earlier", "current"}, "IMAGE")
        executable, identity, _ = images[self.reorder_writer]
        return executable, identity

    def __enter__(self):
        self.run.principal()
        self.case.locations_current()
        executable, _ = self.execution_image()
        self.process = subprocess.Popen((str(executable), *self.command), stdin=subprocess.PIPE,
                                        stdout=subprocess.PIPE, stderr=subprocess.STDOUT, close_fds=True,
                                        start_new_session=True, cwd=observe.SCOPE_ROOT, env=self.environment)
        self.launched_at = time.monotonic()
        self.deadline = self.launched_at + 120
        os.set_blocking(self.process.stdout.fileno(), False)
        try:
            require(self.nonempty() == "running 1 test", self._process_refusal("HARNESS"))
            token = self.nonempty()
            if token.startswith(self.test_prefix):
                self.prefixed = True
                token = token.removeprefix(self.test_prefix)
            self.activity.accept(token)
            self.attest(fresh=True)
            self._process_boundary = "READY"
            return self
        except BaseException:
            self.cleanup()
            raise

    def __exit__(self, *exc):
        self.cleanup()

    def read_more(self):
        require(not self.eof, self._process_refusal("EOF"))
        require(time.monotonic() < self.deadline, self._process_refusal("DEADLINE"))
        with selectors.DefaultSelector() as selector:
            selector.register(self.process.stdout, selectors.EVENT_READ)
            require(selector.select(timeout=max(0, self.deadline - time.monotonic())),
                    self._process_refusal("DEADLINE"))
        raw = os.read(self.process.stdout.fileno(), 4096)
        if not raw:
            self.eof = True
            return
        self.total += len(raw)
        require(self.total <= 32 * 1024, self._process_refusal("OUTPUT"))
        self.buffer.extend(raw)

    def line(self):
        while b"\n" not in self.buffer:
            if self.eof:
                require(not self.buffer, self._process_refusal("OUTPUT"))
                return None
            self.read_more()
        end = self.buffer.index(b"\n")
        raw = bytes(self.buffer[:end])
        del self.buffer[:end + 1]
        require(len(raw) <= 1024, self._process_refusal("OUTPUT"))
        try:
            return raw.decode("ascii")
        except UnicodeError:
            raise observe.Refusal(self._process_refusal("OUTPUT")) from None

    def nonempty(self):
        line = self.line()
        while line == "":
            line = self.line()
        require(line is not None, self._process_refusal("EOF"))
        return line

    def attest(self, fresh=False):
        args = self.run.args
        self.run.principal()
        self.case.locations_current()
        process = self.process
        refusal = self._process_refusal("IDENTITY")
        require(process.poll() is None, refusal)
        executable, identity = self.execution_image()
        proc = Path("/proc") / str(process.pid)
        try:
            current = observe.process_identity(process.pid, os.getpid(), args.uid, args.gid,
                                               executable, identity, self.run.namespaces, self.command)
            raw = (proc / "environ").read_bytes()
        except (FileNotFoundError, ProcessLookupError, observe.Refusal) as error:
            if refusal != "ORDINARY_ACTOR" and (
                    isinstance(error, (FileNotFoundError, ProcessLookupError)) or error.args == ("ACTOR",)):
                raise observe.Refusal(refusal) from None
            raise
        expected = {os.fsencode(key + "=" + value) for key, value in self.environment.items()}
        fields = raw.split(b"\0")
        require(len(raw) <= 4096 and fields[-1] == b"" and len(fields) == len(expected) + 1
                and set(fields[:-1]) == expected, refusal)
        if fresh:
            require(current not in self.run.identities, refusal)
            self.run.identities.add(current)
            self.identity = current
            require(all(not os.readlink(fd).startswith(str(args.home)) for fd in (proc / "fd").iterdir()),
                    "ORDINARY_ACTOR")
            counter = getattr(self, "actor_counter", None)
            if counter is None:
                counter = ("inspectionActors" if isinstance(self, InspectionActor) else
                           "publishedSaveActors" if isinstance(self.case, PublishedCase) else
                           "nativeChoiceActors" if isinstance(self.case, ChoiceCase) else "ordinaryActors")
            self.run.report[counter] += 1
        else:
            require(self.identity == current, refusal)

    def reply(self, answer="continue"):
        require(answer in ("continue", "withdraw"), "ORDINARY_ACTOR")
        require(self.process.poll() is None, self._process_refusal("IDENTITY"))
        self.process.stdin.write((answer + "\n").encode("ascii"))
        self.process.stdin.flush()

    def pause(self, point):
        self.activity.accept(self.nonempty())
        require(self.activity.expected[self.activity.position - 1] == PAUSED + point, "ORDINARY_SEQUENCE")
        self.attest()

    def _retirement_timeout(self):
        return 5

    def retire(self):
        require(self.process.wait(timeout=self._retirement_timeout()) in (0, -signal.SIGKILL),
                "ORDINARY_RETIREMENT")
        require(observe.exited(self.process.pid), "ORDINARY_RETIREMENT")
        return True

    def completed_process(self):
        self._process_boundary = "COMPLETION"
        refusal = self._process_refusal("HARNESS")
        reply = "ok" if self.prefixed else self.test_prefix + "ok"
        require(self.nonempty() == reply, refusal)
        require(TEST_SUMMARY.fullmatch(self.nonempty()) is not None, refusal)
        while (line := self.line()) is not None:
            require(line == "", refusal)
        retired = self.retire()
        require(self.process.returncode == 0, refusal)
        return retired

    def finish(self, expected):
        self.activity.accept(self.nonempty())
        self.activity.finish(expected, self.completed_process())

    def interrupt(self):
        self.attest()
        os.killpg(self.process.pid, signal.SIGKILL)
        retired = self.retire()
        require(self.process.returncode == -signal.SIGKILL, "ORDINARY_RETIREMENT")
        while (line := self.line()) is not None:
            require(line == "", "ORDINARY_ACTOR")
        self.activity.finish_interrupted(retired)

    def cleanup(self):
        if self.process is None:
            return
        if self.process.poll() is None:
            try:
                os.killpg(self.process.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
        self.process.wait(timeout=5)
        self.process.stdin.close()
        self.process.stdout.close()
        require(observe.exited(self.process.pid), "ORDINARY_RETIREMENT")


PUBLISHED_SAMPLE_ACTIONS = {
    ("campaign", "short"): ("issue-campaign", "recover"),
    ("panta", "short"): ("issue-panta", "recover"),
    ("campaign", "multipage"): ("issue-campaign-multipage", "recover-campaign-multipage"),
}
PUBLISHED_ACTIONS = frozenset(action for pair in PUBLISHED_SAMPLE_ACTIONS.values() for action in pair)


def published_sample_actions(route, sample):
    require(type(route) is str and type(sample) is str and (route, sample) in PUBLISHED_SAMPLE_ACTIONS,
            "PUBLISHED_SAVE_SEQUENCE")
    return PUBLISHED_SAMPLE_ACTIONS[route, sample]


class PublishedActor(Actor):
    def __init__(self, run, case, action):
        require(isinstance(case, PublishedCase) and type(action) is str and action in PUBLISHED_ACTIONS,
                "PUBLISHED_SAVE_ACTOR")
        super().__init__(run, case, action, ())
        self.command = PUBLISHED_ARGS
        self.test_prefix = f"test {PUBLISHED_SELECTOR} ... "
        self.activity = PublishedActivity()
        del self.environment["KAREERO_ORDINARY_CV_PUBLICATION_TEST"]
        del self.environment["KAREERO_ORDINARY_CV_PUBLICATION_PAUSE"]
        self.environment["KAREERO_PUBLISHED_MATERIALS_CASE"] = action

    def finish(self):
        self.activity.accept(self.nonempty())
        self.activity.finish(self.completed_process())


INSPECTION_SELECTOR = ("applicant_enrollment_bootstrap::linux::anchor::workspace_birth::"
                       "ordinary_inspection_actor::inspection_actor")
INSPECTION_CHILD = observe.WORKSPACE + "/saved-cv-inspection"
INSPECTION_PROVISION = INSPECTION_CHILD + "/saved-cv-inspection-provision.json"
INSPECTION_LEDGER = INSPECTION_CHILD + "/saved-cv-inspection-custody.sqlite3"

INSPECTION_CUSTODY_VERSION = 2
INSPECTION_LEDGER_LIMIT = 1024 * 1024
INSPECTION_SCHEMA_V1 = {
    "inspection_profile": "CREATE TABLE inspection_profile(singleton INTEGER PRIMARY KEY CHECK(singleton=1),generation TEXT NOT NULL,reservations INTEGER NOT NULL CHECK(reservations>=0),first_operation TEXT) STRICT",
    "inspection_reservations": "CREATE TABLE inspection_reservations(ordinal INTEGER PRIMARY KEY,operation TEXT NOT NULL UNIQUE,file_version TEXT NOT NULL,attempt TEXT NOT NULL UNIQUE,payload TEXT NOT NULL,digest TEXT NOT NULL,phase INTEGER NOT NULL CHECK(phase IN (0,1,2))) STRICT",
    "inspection_reservations_by_file": "CREATE INDEX inspection_reservations_by_file ON inspection_reservations(file_version,ordinal)",
}
INSPECTION_SCHEMA_V2 = {
    **INSPECTION_SCHEMA_V1,
    "inspection_passage_head": "CREATE TABLE inspection_passage_head(singleton INTEGER PRIMARY KEY CHECK(singleton=1),generation TEXT NOT NULL,confirmations INTEGER NOT NULL CHECK(confirmations BETWEEN 0 AND 256),last_digest TEXT) STRICT",
    "inspection_passages": "CREATE TABLE inspection_passages(ordinal INTEGER PRIMARY KEY,operation TEXT NOT NULL UNIQUE,file_version TEXT NOT NULL,payload TEXT NOT NULL,digest TEXT NOT NULL) STRICT",
}
INSPECTION_SCHEMAS = {1: INSPECTION_SCHEMA_V1, INSPECTION_CUSTODY_VERSION: INSPECTION_SCHEMA_V2}


class InspectionActor(Actor):
    def __init__(self, run, case, action):
        require(isinstance(case, PublishedCase) and action in ("campaign", "panta", "cold"), "INSPECTION_ACTOR")
        super().__init__(run, case, action, ())
        self.command = ("--ignored", "--exact", INSPECTION_SELECTOR, "--nocapture", "--test-threads=1", "--format", "pretty")
        self.test_prefix = f"test {INSPECTION_SELECTOR} ... "
        self.activity = self
        del self.environment["KAREERO_ORDINARY_CV_PUBLICATION_TEST"]
        del self.environment["KAREERO_ORDINARY_CV_PUBLICATION_PAUSE"]
        self.environment["KAREERO_INSPECTION_CASE"] = action

    def accept(self, token):
        require(token == "INSPECTION ready -", "INSPECTION_SEQUENCE")

    def checkpoint(self, point, digest=None):
        self.reply()
        require(self.nonempty() == f"INSPECTION {point} {digest or '-'}", "INSPECTION_SEQUENCE")
        self.attest()

    def finish(self):
        self.reply()
        require(self.nonempty() == "INSPECTION COMPLETE", "INSPECTION_SEQUENCE")
        require(self.completed_process(), "INSPECTION_ACTOR")


def inspection_bindings(case, baseline, journey, route):
    import published_save_records
    documents, _ = observe.documents_on_disk(case.root, baseline)
    with observe.reader(case.root / observe.MATERIALS, 0x4b434d54) as db:
        [(scope_raw,)] = observe.rows(db, 'SELECT scope FROM cv_drafts', 1)
        scope = observe.closed_json(scope_raw)
        revisions = [observe.closed_json(raw) for raw, in observe.rows(db, 'SELECT record FROM cv_draft_revisions ORDER BY ordinal', 4)]
    require(tuple(doc.version for doc in documents) == journey.versions, "INSPECTION_RECORDS")
    return [published_save_records.saved_lineage(scope, journey.draft, revisions, index, documents[index], route)
            for index in range(3)]


def inspection_digests(case, baseline, journey, route):
    result = [observe.digest(records.canonical(binding)) for binding in inspection_bindings(case, baseline, journey, route)]
    require(len(set(result)) == 3, "INSPECTION_RECORDS")
    return result


def require_inspection_events(events, control_watch, workspace_watch):
    require(control_watch != workspace_watch, "INSPECTION_SEQUENCE")
    pair = []
    for leaf in (b"workspace-chain.log", b"workspace-terminal.log"):
        pair.extend([(control_watch, IN_MODIFY, 0, leaf), (control_watch, IN_CLOSE_WRITE, 0, leaf)])
    creation = (workspace_watch, IN_CREATE | IN_ISDIR, 0, b"saved-cv-inspection")
    require(events == pair + [creation] + pair, "INSPECTION_SEQUENCE")


def verify_inspection_provision(case, inventory, generation, custody_version=INSPECTION_CUSTODY_VERSION):
    require(type(custody_version) is int and custody_version in INSPECTION_SCHEMAS
            and observe.canonical_uuid(generation), "INSPECTION_RECORDS")
    parent = inventory[INSPECTION_CHILD]

    def pair(leaf):
        entry = inventory[leaf]
        return [[parent.device, parent.inode], [entry.device, entry.inode]]

    expected = {"version": custody_version, "generation": generation,
                "ledger": pair(INSPECTION_LEDGER), "provision": pair(INSPECTION_PROVISION)}
    require(case.read(INSPECTION_PROVISION, 1024) == records.canonical(expected), "INSPECTION_RECORDS")


def verify_inspection_schema(db, custody_version=INSPECTION_CUSTODY_VERSION):
    require(type(custody_version) is int and custody_version in INSPECTION_SCHEMAS, "INSPECTION_RECORDS")
    expected = INSPECTION_SCHEMAS[custody_version]
    require(db.execute("PRAGMA user_version").fetchone() == (custody_version,), "INSPECTION_RECORDS")
    actual = observe.rows(db, "SELECT name,sql FROM sqlite_schema WHERE sql IS NOT NULL", len(expected))
    require(len(actual) == len(expected) and dict(actual) == expected, "INSPECTION_RECORDS")


def verify_empty_inspection_passages(db, generation, custody_version=INSPECTION_CUSTODY_VERSION):
    if custody_version == INSPECTION_CUSTODY_VERSION:
        head = observe.rows(db, "SELECT singleton,generation,confirmations,last_digest FROM inspection_passage_head", 1)
        require(head == [(1, generation, 0, None)], "INSPECTION_RECORDS")
        require(not observe.rows(db, "SELECT ordinal FROM inspection_passages", 0), "INSPECTION_RECORDS")


def verify_inspection(case, before, current, previous_chain, previous_terminal, binding_digest, *, ledger_path=None,
                      custody_version=INSPECTION_CUSTODY_VERSION):
    require(set(current) == set(before) | {INSPECTION_CHILD, INSPECTION_PROVISION, INSPECTION_LEDGER}, "INSPECTION_RECORDS")
    for leaf, entry in before.items():
        actual = current[leaf]
        require(identity(actual) == identity(entry), "INSPECTION_RECORDS")
        if leaf not in (CHAIN, TERMINAL) and not entry.directory:
            require(actual == entry, "INSPECTION_RECORDS")
    chain = case.read(CHAIN, records.MAX_LOG)
    terminal = case.read(TERMINAL, records.MAX_LOG)
    require(chain.startswith(previous_chain) and terminal.startswith(previous_terminal), "INSPECTION_RECORDS")
    chain_frames, term_frames = records.split_frames(chain, 5), records.split_frames(terminal, 5)
    reserved = chain_frames[3][0]
    operation, generation = reserved.get("setupOperationId"), reserved.get("generation")
    require(observe.canonical_uuid(operation) and observe.canonical_uuid(generation) and operation != generation, "INSPECTION_RECORDS")
    inspection = {"child": records.witness(current[INSPECTION_CHILD], True),
                  "provision": records.witness(current[INSPECTION_PROVISION]),
                  "ledger": records.witness(current[INSPECTION_LEDGER])}
    prefix = previous_chain
    chain_prev, term_prev = chain_frames[2][1], term_frames[2][1]
    for index, phase in [(3, "setup_reserved"), (4, "setup_settled")]:
        extra = {"setupOperationId": operation, "generation": generation, "bindingDigest": binding_digest,
                 "inspection": inspection if index == 4 else None}
        expected = dict(chain_frames[2][0], ordinal=index, previousDigest=observe.digest(chain_prev), phase=phase, **extra)
        chain_prev = records.frame(expected)
        require(chain_frames[index][1] == chain_prev, "INSPECTION_RECORDS")
        prefix += chain_prev
        expected = dict(term_frames[2][0], ordinal=index, previousDigest=observe.digest(term_prev), phase=phase,
                        chainLength=len(prefix), chainDigest=observe.digest(prefix), **extra)
        term_prev = records.frame(expected)
        require(term_frames[index][1] == term_prev, "INSPECTION_RECORDS")
    verify_inspection_provision(case, current, generation, custody_version)
    path = case.root / INSPECTION_LEDGER if ledger_path is None else ledger_path
    require(0 < path.stat().st_size <= INSPECTION_LEDGER_LIMIT, "INSPECTION_RECORDS")
    with observe.reader(path, 0x4b434943) as db:
        verify_inspection_schema(db, custody_version)
        require(observe.rows(db, "SELECT singleton,generation,reservations,first_operation FROM inspection_profile", 1)
                == [(1, generation, 0, None)], "INSPECTION_RECORDS")
        require(not observe.rows(db, "SELECT * FROM inspection_reservations", 0), "INSPECTION_RECORDS")
        verify_empty_inspection_passages(db, generation, custody_version)
    return generation


def require_retired_descriptors(actor, case, point):
    """The observer checks descriptors independent of the creator's phase label."""
    stage = case.stage_value
    watched = {}
    if stage.materials >= 3:
        roles = case.role_leaves(stage)
        watched["store"] = case.last[roles["store"]]
    if point == "after-origin-close":
        watched["origin"] = case.last[PENDING]
    if point == "after-release":
        watched.update({role: case.last[leaf] for role, leaf in case.role_leaves(stage).items()
                        if role in ("chain", "terminal", "origin", "workspace", "control", "materials_control",
                                    "materials_reserved", "materials_settled")})
    if watched:
        originals = {(entry.device, entry.inode) for entry in watched.values()}
        for fd in (Path("/proc") / str(actor.process.pid) / "fd").iterdir():
            info = fd.stat()
            require((info.st_dev, info.st_ino) not in originals, "ORDINARY_RETIREMENT")


class Run:
    def __init__(self, args, image, namespaces, report, progress):
        self.args = args
        self.image = image
        self.namespaces = namespaces
        self.report = report
        self.progress = progress
        self.identities = set()
        self.operations = set()
        self.specimen_identities = set()
        self.retained = {}
        self.home_identity = native_identity(args.home)
        self.principal()

    def principal(self):
        args = self.args
        require_marker(args.uid)
        require(os.getpid() == 1 and os.getresuid() == (args.uid,) * 3 and os.getresgid() == (args.gid,) * 3
                and not os.getgroups(), "ORDINARY_GATE")
        require(args.home == observe.SCOPE_ROOT / "home" and args.executable == observe.SCOPE_ROOT / "test-image"
                and args.gate == observe.SCOPE_ROOT / "observation", "ORDINARY_GATE")
        account = pwd.getpwuid(args.uid)
        require((account.pw_uid, account.pw_gid, account.pw_dir) == (args.uid, args.gid, str(args.home)), "ORDINARY_GATE")
        require(args.home.resolve(strict=True) == args.home and native_identity(args.home) == self.home_identity,
                "ORDINARY_GATE")
        observe.private_directory(args.home, args.uid)
        require(all(os.readlink(Path("/proc/self/ns") / name) == value for name, value in self.namespaces.items()),
                "ORDINARY_GATE")
        require(not list(args.gate.iterdir()), "ORDINARY_GATE")

    def no_actors(self):
        require({entry.name for entry in Path("/proc").iterdir() if entry.name.isdigit()} == {str(os.getpid())},
                "ORDINARY_RETIREMENT")

    def specimen(self, native_choice=False, published_save=False):
        self.no_actors()
        require(not (native_choice and published_save), "ORDINARY_COUNTS")
        if not self.progress.later_started:
            phase, counter = (("published-save", "publishedSaveCases") if published_save else
                              ("native-choice", "nativeChoiceCases") if native_choice else
                              ("ordinary", "ordinaryCases"))
            self.progress.mark(phase, self.report[counter] + 1)
        constructor = PublishedCase if published_save else ChoiceCase if native_choice else Case
        case = constructor(self.args)
        original = identity(case.base[""])
        require(case.root.name not in self.retained and original not in self.specimen_identities)
        self.specimen_identities.add(original)
        return case

    def remember(self, case):
        self.no_actors()
        case.unchanged()
        if case.operation is not None:
            require(case.operation not in self.operations, "ORDINARY_RECORDS")
            self.operations.add(case.operation)
        self.retained[case.root.name] = case.last
        counter = ("publishedSaveCases" if isinstance(case, PublishedCase) else
                   "nativeChoiceCases" if isinstance(case, ChoiceCase) else "ordinaryCases")
        self.report[counter] += 1

    def actor(self, case, action, pauses):
        return Actor(self, case, action, pauses)

    def early(self, case, action):
        with Movement(case.root / DATA) as movement, self.actor(case, action, ()) as actor:
            case.unchanged()
            movement.watch_passive(case.root, case.last)
            actor.reply()
            actor.finish("HELD")
            case.unchanged()
            movement.quiet()
        self.no_actors()

    def cold(self, case, confirmed):
        self.no_actors()
        prior = case.last
        case.unchanged(prior)
        pauses = ("before-release", "after-release") if confirmed else ()
        if confirmed:
            require(case.stage_value is not None and case.stage_value.published)
            case.check_stage(case.stage_value)
        with Movement(case.root / DATA) as movement, self.actor(case, "verify", pauses) as actor:
            case.unchanged(prior)
            movement.watch_passive(case.root, prior)
            actor.reply()
            for point in pauses:
                actor.pause(point)
                case.unchanged(prior)
                if point == "after-release":
                    require_retired_descriptors(actor, case, point)
                movement.quiet()
                actor.reply()
            actor.finish("CONFIRMED" if confirmed else "HELD")
            movement.quiet()
        self.no_actors()
        case.unchanged(prior)
        if isinstance(case, PublishedCase):
            require(confirmed, "PUBLISHED_SAVE_COUNTS")
            self.report["publishedSavePublicationColdReads"] += 1
        elif isinstance(case, ChoiceCase):
            require(confirmed, "ORDINARY_COUNTS")
            self.report["nativeColdConfirmed"] += 1
        else:
            self.report["ordinaryColdReads"] += 1
            self.report["ordinaryColdConfirmed"] += int(confirmed)

    def advance(self, case, movement, actor, pauses, stop=None, disposition=None, competing=None):
        case.unchanged()
        actor.reply()
        for point in pauses:
            actor.pause(point)
            case.check_stage(STAGES[point])
            require_retired_descriptors(actor, case, point)
            movement.stage(point, case.root, case.sibling)
            if point == "after-move":
                self.report["ordinaryMoves"] += 1
            if point.startswith("after-") and point.endswith("-sync"):
                self.report["ordinarySyncBoundaries"] += 1
            if competing is not None and point == MILESTONES[0]:
                # The winner remains stopped while the other actor makes its
                # own attempt. The losing attempt may not make even a temporary
                # change to the already reserved account specimen.
                with Movement(case.root / DATA) as passive:
                    passive.watch_passive(case.root, case.last)
                    competing.reply()
                    competing.finish("HELD")
                    case.unchanged()
                    passive.quiet()
                    movement.quiet()
            if point == stop:
                if disposition == "interrupt":
                    actor.interrupt()
                elif disposition == "withdraw":
                    actor.reply("withdraw")
                    actor.finish("HELD")
                else:
                    case.mutate(disposition)
                    movement.challenge(disposition)
                    actor.reply()
                    actor.finish("HELD")
                break
            actor.reply()
        else:
            require(stop is None, "ORDINARY_SEQUENCE")
            actor.finish("CONFIRMED")
        case.unchanged()
        movement.quiet()

    def publish(self, case, stop=None, disposition=None):
        pauses = MILESTONES if stop is None else MILESTONES[:MILESTONES.index(stop) + 1]
        with Movement(case.root / DATA) as movement, self.actor(case, "publish", pauses) as actor:
            self.advance(case, movement, actor, pauses, stop, disposition)
        self.no_actors()
        if disposition in (None, "interrupt", "withdraw"):
            case.check_stage(case.stage_value)
        return case.stage_value.published

    def race(self, winner_first):
        case = self.specimen()
        with Movement(case.root / DATA) as movement:
            if winner_first:
                with self.actor(case, "publish", MILESTONES) as winner, self.actor(case, "publish", ()) as loser:
                    self.advance(case, movement, winner, MILESTONES, competing=loser)
            else:
                with self.actor(case, "publish", ()) as loser, self.actor(case, "publish", MILESTONES) as winner:
                    self.advance(case, movement, winner, MILESTONES, competing=loser)
        self.no_actors()
        case.check_stage(STAGES["after-release"])
        self.early(case, "publish")
        self.cold(case, True)
        self.remember(case)

    def native_choice(self, challenge, case=None):
        require(challenge in ("decline", "competition", "confirm"), "ORDINARY_SEQUENCE")
        published_save = case is not None
        if published_save:
            require(isinstance(case, PublishedCase) and challenge == "confirm", "PUBLISHED_SAVE_SEQUENCE")
        else:
            case = self.specimen(native_choice=True)
        mode = "native-decline" if challenge == "decline" else "native-confirm"
        with Movement(case.root) as movement, self.actor(case, mode, (NATIVE_PREPARED,)) as actor:
            initial = case.base
            movement.watch_passive(case.root, initial)
            case.unchanged(initial)
            actor.reply()
            actor.pause(NATIVE_PREPARED)
            case.unchanged(initial)
            movement.quiet()
            self.report["publishedSavePreparations" if published_save else "nativePreparations"] += 1
            if challenge == "competition":
                competitor = case.root / "configuration"
                competitor.mkdir(mode=0o700)
                observe.private_directory(competitor, self.args.uid)
                competitor.rmdir()
                require_restored_edge(movement.drain(), movement.parent, b"configuration")
                case.unchanged(initial)
            actor.reply()
            actor.finish("CONFIRMED" if challenge == "confirm" else "HELD")
            if challenge == "confirm":
                require(movement.drain() == [(movement.parent, IN_CREATE | IN_ISDIR, 0, b"configuration"),
                                             (movement.parent, IN_CREATE | IN_ISDIR, 0, b"data")], "ORDINARY_MOVE")
                case.complete_parents()
                self.report["publishedSavePublications" if published_save else "nativePublications"] += 1
            else:
                case.unchanged(initial)
                counter = "nativeDeclines" if challenge == "decline" else "nativeCompetitionRefusals"
                self.report[counter] += 1
            movement.quiet()
        self.no_actors()
        if challenge == "confirm":
            self.cold(case, True)
        if not published_save:
            self.remember(case)

    def published_save(self, route, *, sample="short"):
        issue, recover = published_sample_actions(route, sample)
        import published_save_records

        case = self.specimen(published_save=True)
        self.native_choice("confirm", case)
        baseline = case.last
        self.no_actors()
        with Movement(case.root / DATA) as movement:
            # The live issue may use the Materials and workspace files. It may
            # not move, replace or write the published parent and birth records.
            for name in ("", "configuration", CONFIG, CONTROL):
                movement.add(case.root / name, WATCH_MASK | IN_MODIFY | IN_CLOSE_WRITE)
            movement.quiet()
            with PublishedActor(self, case, issue) as actor:
                case.unchanged(baseline)
                movement.quiet()
                actor.reply()
                actor.finish()
            movement.quiet()
        self.no_actors()
        self.report["publishedSaveIssues"] += 1
        current = case.snapshot()
        journey = published_save_records.verify(case, baseline, current, route, sample=sample)
        case.unchanged(current)
        self.report["publishedSaveQualifiedClaims"] += 3
        self.report["publishedSaveOrdinaryClaims"] += 1
        with Movement(case.root / DATA) as movement, PublishedActor(self, case, recover) as actor:
            case.unchanged(current)
            movement.watch_passive(case.root, current)
            actor.reply()
            actor.finish()
            movement.quiet()
        self.no_actors()
        case.unchanged(current)
        require(published_save_records.verify(case, baseline, current, route, sample=sample) == journey,
                "PUBLISHED_SAVE_RECORDS")
        case.unchanged(current)
        self.report["publishedSaveColdReads"] += 1
        case.last = current
        self.remember(case)
        return case, journey

    def inspection(self, case, route, journey):
        before = case.last
        digests = inspection_digests(case, before, journey, route)
        chain, terminal = case.read(CHAIN, records.MAX_LOG), case.read(TERMINAL, records.MAX_LOG)
        self.no_actors()
        report = self.report
        with InspectionActor(self, case, route) as actor:
            with Movement(case.root / DATA) as movement:
                case.unchanged(before)
                movement.watch_passive(case.root, before)
                def passive(point, counter, digest=None):
                    actor.checkpoint(point, digest)
                    movement.quiet()
                    case.unchanged(before)
                    report[counter] += 1
                passive("initial", "inspectionInitialChecks", digests[2])
                passive("ordinary", "inspectionUnwitnessedRefusals")
                passive("prepare-cancel", "inspectionPreparations", digests[2])
                passive("cancelled", "inspectionCancellations")
                passive("cancelled-refused", "inspectionStaleRefusals")
                passive("prepare-withdraw", "inspectionPreparations", digests[2])
                passive("withdrawn", "inspectionWithdrawals")
                passive("withdrawn-refused", "inspectionStaleRefusals")
                passive("prepare-winner", "inspectionPreparations", digests[2])
                control_watch = movement.add(case.root / CONTROL, WATCH_MASK | IN_MODIFY | IN_CLOSE_WRITE)
                workspace_watch = movement.add(case.root / observe.WORKSPACE, WATCH_MASK | IN_MODIFY | IN_CLOSE_WRITE)
                if route == "campaign":
                    actor.checkpoint("settled-withheld")
                    report["inspectionSuppressedReplies"] += 1
                else:
                    actor.checkpoint("confirmed", digests[2])
                events = movement.drain()
                require_inspection_events(events, control_watch, workspace_watch)
                current = case.snapshot()
                generation = verify_inspection(case, before, current, chain, terminal, digests[2])
                require(generation not in self.inspection_generations, "INSPECTION_RECORDS")
                self.inspection_generations.add(generation)
                report["inspectionGenerations"] += 1
                movement.quiet()
                for fd in (Path("/proc") / str(actor.process.pid) / "fd").iterdir():
                    info = fd.stat()
                    require((info.st_dev, info.st_ino) not in {(current[leaf].device, current[leaf].inode)
                            for leaf in (INSPECTION_LEDGER, INSPECTION_PROVISION)}, "INSPECTION_ACTOR")
            with Movement(case.root / DATA) as movement:
                movement.watch_passive(case.root, current)
                if route == "panta":
                    actor.checkpoint("replay-refused")
                    movement.quiet()
                    case.unchanged(current)
                    report["inspectionReplayRefusals"] += 1
                actor.finish()
                movement.quiet()
                case.unchanged(current)
        self.no_actors()
        with Movement(case.root / DATA) as movement, InspectionActor(self, case, "cold") as actor:
            case.unchanged(current)
            movement.watch_passive(case.root, current)
            for point, index in (("selected", 2), ("peer", 0), ("different", 1)):
                actor.checkpoint(point, digests[index])
                movement.quiet()
                case.unchanged(current)
                report["inspectionHistoricalChecks"] += 1
            actor.checkpoint("ordinary")
            movement.quiet()
            case.unchanged(current)
            report["inspectionUnwitnessedRefusals"] += 1
            actor.checkpoint("settled-preparation-refused")
            movement.quiet()
            case.unchanged(current)
            report["inspectionSettledPrepareRefusals"] += 1
            actor.finish()
            movement.quiet()
        self.no_actors()
        case.unchanged(current)
        require(verify_inspection(case, before, current, chain, terminal, digests[2]) == generation, "INSPECTION_RECORDS")
        case.unchanged(current)
        report["inspectionColdActors"] += 1
        report["inspectionCases"] += 1
        case.last = current
        self.retained[case.root.name] = current

    def prepare_inspection(self, route, earlier_journeys, *, sample="short"):
        published_sample_actions(route, sample)
        self.report["case"] = "PUBLISHED_SAVE"
        if sample == "short":
            case, journey = self.published_save(route)
        else:
            case, journey = self.published_save(route, sample=sample)
        for earlier in earlier_journeys:
            observe.distinct_journeys((earlier, journey))
        earlier_journeys.append(journey)
        self.report["case"] = "INSPECTION"
        self.inspection(case, route, journey)
        return case, journey

    def reorder(self, earlier_journeys):
        import later_word_save
        import reorder_during_inspection

        require(all(self.report[key] == count for key, count in later_word_save.COUNTS.items())
                and len(earlier_journeys) == 12, "RESERVATION_COUNTS")
        require(all(self.report[key] == 0 for key in reorder_during_inspection.COUNTS), "RESERVATION_COUNTS")
        self.no_actors()
        for route in ("campaign", "panta"):
            for writer in ("earlier", "current"):
                for order in ("baseline", "writer-first", "guard-first"):
                    self.progress.mark("reorder", self.report["reorderCases"] + 1)
                    case, journey = self.prepare_inspection(route, earlier_journeys)
                    self.report["case"] = "REORDER"
                    reorder_during_inspection.qualify(self, case, route, writer, order, journey)

    def interrupted_reservations(self, earlier_journeys):
        import interrupted_reservation
        import reorder_during_inspection

        require(len(earlier_journeys) == 24 and all(
            self.report[key] == count for key, count in reorder_during_inspection.COUNTS.items()),
            "RESERVATION_COUNTS")
        require(interrupted_reservation.BOUNDARIES == ("before-commit", "after-commit", "before-reply", "force-loss")
                and all(self.report[key] == 0 for key in interrupted_reservation.COUNTS), "RESERVATION_COUNTS")
        self.no_actors()
        for route in ("campaign", "panta"):
            for cut in interrupted_reservation.BOUNDARIES:
                ordinal = self.report["interruptedReservationCases"] + 1
                self.progress.mark("interrupted-reservation", ordinal)
                case, journey = self.prepare_inspection(route, earlier_journeys)
                self.report["case"] = "INTERRUPTED_RESERVATION"
                interrupted_reservation.qualify(self, case, route, cut, journey)
                require(self.report["interruptedReservationCases"] == ordinal, "RESERVATION_COUNTS")

    def execute(self):
        self.inspection_generations = set()
        require(all(self.report[key] == 0 for key in INSPECTION_COUNTS), "INSPECTION_COUNTS")
        require(len(MILESTONES) == 42 and all(self.report[key] == 0 for key in EXPECTED_COUNTS), "ORDINARY_COUNTS")
        case = self.specimen()
        require(self.publish(case))
        self.cold(case, True)
        self.remember(case)

        for point in MILESTONES:
            case = self.specimen()
            completed = self.publish(case, point, "interrupt")
            self.cold(case, completed)
            self.report["ordinaryInterruptions"] += 1
            self.remember(case)
        for action in ("decline", "expired"):
            case = self.specimen()
            self.early(case, action)
            self.cold(case, False)
            self.remember(case)
        for point in ("before-move", "after-release"):
            case = self.specimen()
            completed = self.publish(case, point, "withdraw")
            self.cold(case, completed)
            self.remember(case)

        case = self.specimen()
        case.mutate("occupied")
        self.early(case, "publish")
        self.cold(case, False)
        self.remember(case)
        for point, challenge in (("materials-settled", "transient"), ("before-move", "gap-empty"),
                                 ("before-move", "gap-populated"), ("after-preparation", "sibling-substitution"),
                                 ("materials-settled", "sibling-content")):
            case = self.specimen()
            require(not self.publish(case, point, challenge))
            self.cold(case, False)
            self.remember(case)
        for winner_first in (True, False):
            self.race(winner_first)
        for kind in ("chain-prefix", "terminal-prefix", "origin-copy", "store-copy"):
            case = self.specimen()
            require(self.publish(case))
            case.corrupt(kind)
            self.cold(case, False)
            self.remember(case)

        require(all(self.report[key] == count for key, count in EXPECTED_COUNTS.items()), "ORDINARY_COUNTS")
        require(all(self.report[key] == 0 for key in NATIVE_CHOICE_COUNTS), "ORDINARY_COUNTS")
        for challenge in ("decline", "competition", "confirm"):
            self.native_choice(challenge)

        require(all(self.report[key] == count for key, count in NATIVE_CHOICE_COUNTS.items()), "ORDINARY_COUNTS")
        require(all(self.report[key] == 0 for key in PUBLISHED_SAVE_COUNTS), "PUBLISHED_SAVE_COUNTS")
        self.report["case"] = "PUBLISHED_SAVE"
        journeys = [(route, writer_first, *self.published_save(route))
                    for route in ("campaign", "panta") for writer_first in (True, False)]
        for pair in combinations([journey for _, _, _, journey in journeys], 2):
            observe.distinct_journeys(pair)
        require(all(self.report[key] == count for key, count in PUBLISHED_SAVE_COUNTS.items()), "PUBLISHED_SAVE_COUNTS")
        self.report["case"] = "INSPECTION"
        for ordinal, (route, _, case, journey) in enumerate(journeys, 1):
            self.progress.mark("inspection", ordinal)
            self.inspection(case, route, journey)
        import first_reservation
        require(all(self.report[key] == count for key, count in INSPECTION_COUNTS.items()), "INSPECTION_COUNTS")
        self.no_actors()
        require(all(self.report[key] == 0 for key in first_reservation.COUNTS), "RESERVATION_COUNTS")
        self.report["case"] = "FIRST_RESERVATION"
        for ordinal, (route, writer_first, case, journey) in enumerate(journeys, 1):
            self.progress.mark("first-reservation", ordinal)
            if writer_first:
                first_reservation.writer_first(self, case, route, journey)
            else:
                with first_reservation.guard_sequence(self.report, route, ordinal):
                    first_reservation.guard_first(self, case, route, journey)
        import later_word_save
        require(all(self.report[key] == count for key, count in first_reservation.COUNTS.items()), "RESERVATION_COUNTS")
        self.no_actors()
        require(all(self.report[key] == 0 for key in later_word_save.COUNTS), "RESERVATION_COUNTS")
        earlier_journeys = [journey for _, _, _, journey in journeys]
        for route in ("campaign", "panta"):
            for writer in ("draft-file", "published-file"):
                for qualify in (later_word_save.writer_first, later_word_save.guard_first):
                    self.progress.mark("later-word-save", self.report["laterSaveCases"] + 1)
                    case, journey = self.prepare_inspection(route, earlier_journeys)
                    self.report["case"] = "LATER_WORD_SAVE"
                    qualify(self, case, route, writer, journey)
        import reorder_during_inspection
        self.reorder(earlier_journeys)
        import interrupted_reservation
        self.interrupted_reservations(earlier_journeys)
        self.progress.mark("final-verification", 1)
        self.no_actors()
        self.principal()
        names = {path.name for path in self.args.home.iterdir() if path.name.startswith(PREFIX)}
        published_groups = 8
        total_cases = (EXPECTED_COUNTS["ordinaryCases"] + NATIVE_CHOICE_COUNTS["nativeChoiceCases"]
                       + published_groups * PUBLISHED_SAVE_COUNTS["publishedSaveCases"])
        require(names == set(self.retained) and len(names) == total_cases, "ORDINARY_COUNTS")
        for name, inventory in self.retained.items():
            require(observe.canonical_uuid(name.removeprefix(PREFIX)), "ORDINARY_COUNTS")
            observe.unchanged(inventory, observe.snapshot(self.args.home / name, self.args.uid, physical=True))
        require(all(self.report[key] == count for key, count in EXPECTED_COUNTS.items()), "ORDINARY_COUNTS")
        require(all(self.report[key] == count for key, count in NATIVE_CHOICE_COUNTS.items()), "ORDINARY_COUNTS")
        require(all(self.report[key] == published_groups * count for key, count in PUBLISHED_SAVE_COUNTS.items()), "PUBLISHED_SAVE_COUNTS")
        require(all(self.report[key] == published_groups * count for key, count in INSPECTION_COUNTS.items()), "INSPECTION_COUNTS")
        total_actors = (EXPECTED_COUNTS["ordinaryActors"] + NATIVE_CHOICE_COUNTS["nativeChoiceActors"] + published_groups
                        * (PUBLISHED_SAVE_COUNTS["publishedSaveActors"] + INSPECTION_COUNTS["inspectionActors"]))
        require(all(self.report[key] == count for key, count in first_reservation.COUNTS.items()), "RESERVATION_COUNTS")
        total_actors += first_reservation.COUNTS["reservationActors"] + first_reservation.COUNTS["reservationWriterActors"]
        require(all(self.report[key] == count for key, count in later_word_save.COUNTS.items()), "RESERVATION_COUNTS")
        total_actors += sum(later_word_save.COUNTS[key] for key in ("laterSaveWriterActors", "laterSaveColdActors", "laterSaveReservationActors"))
        require(all(self.report[key] == count for key, count in reorder_during_inspection.COUNTS.items()), "RESERVATION_COUNTS")
        total_actors += sum(reorder_during_inspection.COUNTS[key] for key in ("reorderWriterActors", "reorderInspectionActors"))
        require(all(self.report[key] == count for key, count in interrupted_reservation.COUNTS.items()),
                "RESERVATION_COUNTS")
        total_actors += interrupted_reservation.COUNTS["interruptedReservationActors"]
        require(len(self.identities) == total_actors and len(self.specimen_identities) == total_cases, "ORDINARY_COUNTS")
        return names


def run(args, identity, namespaces, report, progress):
    """Return exact new home basenames after independent completed observation."""
    return Run(args, identity, namespaces, report, progress).execute()
