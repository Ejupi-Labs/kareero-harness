"""Observe the installed desktop service's host pressure and cgroup v2 limits."""

from contextlib import contextmanager
from pathlib import Path
import os
import re
import stat
import threading


RESOURCE_FAILURES = {
    'resource-accounting', 'resource-host-pressure', 'resource-scope-pressure',
    'resource-limit', 'resource-oom', 'resource-swap',
}
SAMPLE_INTERVAL = 0.5
WORKER_NAME = 'installed-desktop-resource-observer'
MEMORY_MAX = 4 * 1024 * 1024 * 1024
TASKS_MAX = 256
PRESSURE_MAX = 4.0
SCOPE_FILES = (
    'memory.pressure', 'memory.max', 'memory.current', 'memory.peak', 'memory.events',
    'memory.swap.max', 'memory.swap.current', 'memory.swap.events',
    'pids.max', 'pids.current', 'pids.events', 'cgroup.events', 'cgroup.type',
)
MAX_READ = 32768


class ResourceFailure(Exception):
    def __init__(self, reason):
        super().__init__(reason)
        self.reason = reason


def require(condition, reason='resource-accounting'):
    if not condition:
        raise ResourceFailure(reason)


def integer(raw):
    text = raw.strip()
    require(re.fullmatch(r'[0-9]{1,20}', text) is not None)
    value = int(text)
    require(value <= 2**64 - 1)
    return value


def counters(raw, required):
    found = {}
    for line in raw.splitlines():
        parts = line.split()
        require(len(parts) == 2 and re.fullmatch(r'[a-zA-Z0-9_.-]+', parts[0]) is not None
                and parts[0] not in found)
        found[parts[0]] = integer(parts[1])
    require(set(required) <= found.keys())
    return found


def pressure(raw):
    lines = raw.splitlines()
    require(len(lines) == 2)
    totals = []
    for kind, line in zip(('some', 'full'), lines):
        match = re.fullmatch(rf'{kind} avg10=([0-9]+\.[0-9]{{2}}) avg60=([0-9]+\.[0-9]{{2}}) '
                             r'avg300=([0-9]+\.[0-9]{2}) total=([0-9]{1,20})', line)
        require(match is not None)
        averages = tuple(float(value) for value in match.groups()[:3])
        require(all(0 <= value <= 100 for value in averages))
        totals.append(integer(match.group(4)))
        if kind == 'full':
            full_avg10 = averages[0]
    return full_avg10, tuple(totals)


def evaluate(readings, previous=None):
    """Evaluate one complete observation; PSI totals detect counter loss only."""
    require(readings.keys() == set(SCOPE_FILES) | {'host.pressure'})
    host, host_totals = pressure(readings['host.pressure'])
    scope, scope_totals = pressure(readings['memory.pressure'])
    totals = host_totals + scope_totals
    if previous is not None:
        require(len(previous) == len(totals) and all(now >= before for now, before in zip(totals, previous)))
    require(host <= PRESSURE_MAX, 'resource-host-pressure')
    require(scope <= PRESSURE_MAX, 'resource-scope-pressure')

    require(integer(readings['memory.max']) == MEMORY_MAX and integer(readings['memory.swap.max']) == 0
            and integer(readings['pids.max']) == TASKS_MAX and readings['cgroup.type'].strip() == 'domain')
    active = counters(readings['cgroup.events'], ('populated', 'frozen'))
    require(active['populated'] == 1 and active['frozen'] == 0)

    memory = counters(readings['memory.events'], ('low', 'high', 'max', 'oom', 'oom_kill'))
    require(not any(value for name, value in memory.items() if name.startswith('oom')), 'resource-oom')
    require(not any(memory.values()), 'resource-limit')
    swap = counters(readings['memory.swap.events'], ('high', 'max', 'fail'))
    require(not any(swap.values()) and integer(readings['memory.swap.current']) == 0, 'resource-swap')
    pids = counters(readings['pids.events'], ('max',))
    require(not any(pids.values()), 'resource-limit')
    current, peak = integer(readings['memory.current']), integer(readings['memory.peak'])
    tasks = integer(readings['pids.current'])
    require(max(current, peak) < MEMORY_MAX and tasks < TASKS_MAX, 'resource-limit')
    require(0 < current <= peak and tasks > 0)
    return totals


def membership(raw):
    lines = raw.splitlines()
    require(len(lines) == 1 and lines[0].startswith('0::/system.slice/'))
    path = lines[0][3:]
    parts = path.split('/')[1:]
    require(all(re.fullmatch(r'[a-zA-Z0-9_.@:-]+', part) is not None and part not in ('.', '..')
                for part in parts) and parts[-1].endswith('.service'))
    return path


def read_text(path):
    try:
        with os.fdopen(os.open(path, os.O_RDONLY | os.O_NONBLOCK | os.O_NOFOLLOW), 'rb') as stream:
            require(stat.S_ISREG(os.fstat(stream.fileno()).st_mode))
            data = stream.read(MAX_READ + 1)
            require(0 < len(data) <= MAX_READ)
            return data.decode('ascii')
    except (OSError, UnicodeError):
        raise ResourceFailure('resource-accounting') from None


def directory_identity(path):
    info = path.lstat()
    require(path.resolve(strict=True) == path and stat.S_ISDIR(info.st_mode)
            and info.st_uid == 0 and not info.st_mode & 0o022)
    return info.st_dev, info.st_ino, info.st_mode, info.st_uid


class ScopeResources:
    def __init__(self):
        try:
            self.member = membership(read_text(Path('/proc/self/cgroup')))
            self.directory = Path('/sys/fs/cgroup') / self.member.lstrip('/')
            self.identity = directory_identity(self.directory)
            require({'memory', 'pids'} <= set(read_text(Path('/sys/fs/cgroup/cgroup.controllers')).split()))
            self.pid = os.getpid()
            self.previous = None
        except (OSError, ValueError, RuntimeError):
            raise ResourceFailure('resource-accounting') from None

    def attached(self):
        require(membership(read_text(Path('/proc/self/cgroup'))) == self.member
                and directory_identity(self.directory) == self.identity)
        pids = [integer(line) for line in read_text(self.directory / 'cgroup.procs').splitlines()]
        require(self.pid in pids and all(pid > 0 for pid in pids))

    def sample(self):
        try:
            self.attached()
            readings = {'host.pressure': read_text(Path('/proc/pressure/memory'))}
            readings.update({name: read_text(self.directory / name) for name in SCOPE_FILES})
            self.attached()
            self.previous = evaluate(readings, self.previous)
        except (OSError, ValueError, RuntimeError):
            raise ResourceFailure('resource-accounting') from None


class Supervisor:
    """Latch asynchronous vetoes, and raise them at safe synchronous checkpoints."""

    def __init__(self):
        self.scope = ScopeResources()
        self.stop = threading.Event()
        self.lock = threading.Lock()
        self.failure = None

    def sample(self):
        with self.lock:
            if self.failure is not None:
                raise ResourceFailure(self.failure)
            try:
                self.scope.sample()
            except ResourceFailure as failure:
                self.failure = failure.reason
                self.stop.set()
                raise
            except Exception:
                # A monitor that can no longer account for the active service
                # must never stop silently and leave an apparent successful run.
                self.failure = 'resource-accounting'
                self.stop.set()
                raise ResourceFailure(self.failure) from None

    def monitor(self):
        while not self.stop.wait(SAMPLE_INTERVAL):
            try:
                self.sample()
            except ResourceFailure:
                return


@contextmanager
def observe_resources():
    """Check before launch, periodically, on every requested mark and after success."""
    observer = Supervisor()
    observer.sample()
    worker = threading.Thread(target=observer.monitor, name=WORKER_NAME)
    try:
        worker.start()
    except RuntimeError:
        raise ResourceFailure('resource-accounting') from None
    success = False
    try:
        yield observer.sample
        success = True
    finally:
        # Stop and join even on control failures or process cleanup. Never inject
        # a resource exception while the caller is unwinding another failure.
        observer.stop.set()
        worker.join()
        if success:
            observer.sample()
