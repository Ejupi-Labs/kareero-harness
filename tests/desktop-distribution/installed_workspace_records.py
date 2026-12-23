"""Independently observe a fresh installed choice until the first desktop exits."""

import os
from pathlib import Path
import sys


# The sealed service stages only these readers beside the driver. Source tests
# run against the same five files in the adjacent native qualification suite.
_sources = Path(__file__).resolve().parent
if _sources.name in ("desktop-distribution", "driver"):
    sys.path.insert(0, str(_sources.parent / "linux-saved-cv"))
try:
    import native_scope as native
    import observe
    import ordinary_publication as publication
    import ordinary_publication_records as records
finally:
    if _sources.name in ("desktop-distribution", "driver"):
        sys.path.pop(0)


NAME = publication.FINAL.encode()
CREATE = publication.IN_CREATE | publication.IN_ISDIR
GOALS = "goals.sqlite3"


def require(condition):
    observe.require(condition, "FIRST_WORKSPACE")


def publication_move(events, parent, operation):
    require(len(events) == 3 and observe.canonical_uuid(operation))
    cookie = events[1][2]
    sibling = f".kareero-cv-{operation}.pending".encode()
    require(cookie > 0 and events == [
        (parent, CREATE, 0, sibling),
        (parent, publication.IN_MOVED_FROM | publication.IN_ISDIR, cookie, sibling),
        (parent, publication.IN_MOVED_TO | publication.IN_ISDIR, cookie, NAME),
    ])


def location(path):
    native.private_directory(path, os.getuid(), os.getgid())
    device, inode, kind, value = publication.native_identity(path)
    meta = path.lstat()
    require((device, inode) == (meta.st_dev, meta.st_ino))
    return observe.Entry(True, device, inode, 0o700, meta.st_nlink, 0, "", (kind, value))


def verify_original(config, data, settings, workspace, uid):
    def relative(name):
        return str(Path(name).relative_to(publication.CONFIG))

    roles = {"control": publication.CONTROL, "chain": publication.CHAIN, "terminal": publication.TERMINAL,
             "origin": publication.ORIGIN, "materials_control": publication.MATERIALS,
             "materials_reserved": publication.RESERVED, "materials_settled": publication.SETTLED}
    require(set(settings) == {""} | {relative(path) for path in roles.values()})
    require(set(workspace) == {"", GOALS, publication.DATABASE})
    witnesses = {role: settings[relative(path)] for role, path in roles.items()}
    witnesses.update(config=settings[""], data=location(data), workspace=workspace[""],
                     store=workspace[publication.DATABASE])

    def read(name, limit):
        raw = observe.read_private(config / relative(name), uid, limit)
        require(observe.digest(raw) == settings[relative(name)].sha256)
        return raw

    return records.verify_records(
        uid, str(data / publication.FINAL), witnesses,
        read(publication.CHAIN, records.MAX_LOG), read(publication.TERMINAL, records.MAX_LOG),
        read(publication.ORIGIN, records.MAX_PAYLOAD),
        [read(publication.RESERVED, records.MAX_MATERIAL_RECORD),
         read(publication.SETTLED, records.MAX_MATERIAL_RECORD)], (3, 3))


class FirstWorkspace:
    """Observe the two actual desktop parents, independent of the installed image."""

    def __init__(self, home):
        self.home = home
        self.uid, self.gid = os.getuid(), os.getgid()
        self.data = home / ".local/share"
        self.config = home / "config"
        self.workspace = self.data / publication.FINAL
        self.settings = self.config / publication.FINAL
        self.parents = (home, home / ".local", self.data, self.config)
        self.initial = self.principal()
        self.phase = "new"

    def principal(self):
        require((os.getuid(), os.geteuid(), os.getgid(), os.getegid()) ==
                (self.uid, self.uid, self.gid, self.gid))
        result = tuple(publication.identity(location(path)) for path in self.parents)
        require(len(set(result)) == len(self.parents))
        return result

    def __enter__(self):
        require(self.phase == "new")
        self.moves = publication.Movement(self.data)
        try:
            self.configuration = self.moves.add(self.config)
            require(self.configuration != self.moves.parent)
            self.absent()
            self.phase = "watching"
            return self
        except BaseException:
            self.moves.__exit__()
            raise

    def __exit__(self, *exc):
        self.phase = "closed"
        self.moves.__exit__(*exc)

    def changes(self):
        data, config = [], []
        for event in self.moves.drain():
            parent, mask, _, name = event
            # Lost watches and queue overflow have no leaf. Toolkit preferences
            # are unrelated to either Kareero parent or its staging siblings.
            require(parent in (self.moves.parent, self.configuration) and name
                    and not mask & ~(publication.WATCH_MASK | publication.IN_ISDIR))
            if name.startswith((NAME, b".kareero-", b"kareero-programs", b"applications")):
                (data if parent == self.moves.parent else config).append(event)
        return data, config

    def stable(self):
        require(self.principal() == self.initial)
        for directory in (self.config, self.data):
            with os.scandir(directory) as children:
                for index, leaf in enumerate(children):
                    require(index < 64 and not leaf.name.startswith(".kareero-"))

    def absent(self):
        self.stable()
        require(not os.path.lexists(self.workspace) and not os.path.lexists(self.settings))
        require(self.changes() == ([], []))

    def before_activation(self):
        require(self.phase == "watching")
        self.absent()
        self.phase = "chosen"

    def after_exit(self, create):
        require(self.phase == "chosen" and type(create) is bool)
        self.phase = "reading"
        self.stable()
        data, config = self.changes()
        require(data and os.path.lexists(self.workspace))
        workspace = observe.snapshot(self.workspace, self.uid, physical=True)
        require(GOALS in workspace and not workspace[GOALS].directory)
        if create:
            require(config == [(self.configuration, CREATE, 0, NAME)])
            settings = observe.snapshot(self.settings, self.uid, physical=True)
            operation = verify_original(self.settings, self.data, settings, workspace, self.uid)
            publication_move(data, self.moves.parent, operation)
            publication.closed_catalogue(self.workspace / publication.DATABASE)
            require(settings == observe.snapshot(self.settings, self.uid, physical=True))
        else:
            require(data == [(self.moves.parent, CREATE, 0, NAME)] and not config)
            require(not os.path.lexists(self.settings) and set(workspace) == {"", GOALS})
        require(workspace == observe.snapshot(self.workspace, self.uid, physical=True))
        self.stable()
        require(self.changes() == ([], []))
        self.phase = "verified"
