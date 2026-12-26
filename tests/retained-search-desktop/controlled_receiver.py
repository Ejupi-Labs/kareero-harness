"""Fixed IPv4 receiver for the isolated retained first-page qualification.

The supervisor owns the offline network namespace, the application and the
first-poll counter. A receiver interval is positive only if both finish() and
the receiver's final close() succeed.
"""

from dataclasses import dataclass, field, replace
import select
import socket
import threading
import time


ADDRESS = ("127.0.0.1", 37641)
_REQUEST_LINE = b"GET /api/v1/jobs?q=synthetic+engineer&limit=5&engagement=internship HTTP/1.1"
_REQUIRED_HEADERS = frozenset({b"host", b"accept", b"user-agent"})
_HEADERS = {
    b"host": {b"127.0.0.1:37641"},
    b"accept": {b"application/json"},
    b"user-agent": {b"Kareero/0.1.0 (+https://github.com/Ejupi-Labs/kareero-harness)"},
    b"connection": {b"close", b"keep-alive"},
    b"content-length": {b"0"},
}
_BODY = (
    b'{"count":null,"page_count":2,"limit":5,"offset":0,"has_more":true,"next_offset":18,'
    b'"snapshot_at":"2026-12-01T10:00:00Z","query":"synthetic engineer",'
    b'"interpreted_terms":["synthetic","engineer"],"query_truncated":false,'
    b'"jobs":[{"id":"native-original","title":"Synthetic role","source_enabled":true,'
    b'"location_class":"physical_ch","employment_type":"Internship",'
    b'"job_url":"https://example.invalid/match","source_url":"https://example.invalid/match"},'
    b'{"id":"native-unresolved","title":"Synthetic lead","source_enabled":true,'
    b'"location_class":"physical_ch","job_url":"https://example.invalid/unresolved",'
    b'"source_url":"https://example.invalid/unresolved"}]}'
)
_RESPONSE = (
    b"HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: "
    + str(len(_BODY)).encode("ascii")
    + b"\r\nConnection: close\r\n\r\n"
    + _BODY
)

_MAX_HEADER = 4096
_MAX_CLIENTS = 32
_STEP = 0.02
_QUIET = 0.15
_CONNECTION_TIMEOUT = 2.0
_DRAIN_TIMEOUT = 3.0
_JOIN_TIMEOUT = 1.0


class ReceiverFailure(RuntimeError):
    """The observation cannot support a positive receipt."""


@dataclass
class Counts:
    accepted: int = 0
    arrivals: int = 0
    approved: int = 0
    completed: int = 0
    violations: int = 0

    def since(self, earlier):
        return Counts(
            self.accepted - earlier.accepted,
            self.arrivals - earlier.arrivals,
            self.approved - earlier.approved,
            self.completed - earlier.completed,
            self.violations - earlier.violations,
        )


@dataclass
class _Client:
    authorized: bool
    deadline: float
    request: bytearray = field(default_factory=bytearray)
    arrived: bool = False
    approved: bool = False
    eof: bool = False
    sent: int = 0


def _approved_header(header):
    line, *fields = header.split(b"\r\n")
    if line != _REQUEST_LINE:
        return False
    seen = set()
    for field in fields:
        name, separator, value = field.partition(b":")
        name = name.lower()
        if not separator or name in seen or name not in _HEADERS:
            return False
        if value.strip(b" ") not in _HEADERS[name]:
            return False
        seen.add(name)
    return _REQUIRED_HEADERS <= seen


class ControlledReceiver:
    """One listener, with explicitly opened measurement intervals.

    begin(expected) accepts only zero or one original request. finish() returns
    interval counts after bounded quiet drain. close() drains the boundary
    between intervals too and returns cumulative counts. abort() only cleans up.
    counts() returns a copy and is available even after a refusal.
    """

    def __init__(self):
        self._changed = threading.Condition()
        self._controller = threading.Lock()
        self._counts = Counts()
        self._clients = {}
        self._expected = None
        self._before = None
        self._activity = time.monotonic()
        self._stop = False
        self._worker_failed = False
        self._listener = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        try:
            self._listener.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
            self._listener.bind(ADDRESS)
            self._listener.listen(_MAX_CLIENTS)
            self._listener.setblocking(False)
            self._worker = threading.Thread(target=self._serve, daemon=True)
            self._worker.start()
        except (OSError, RuntimeError):
            self._listener.close()
            raise ReceiverFailure("receiver start refused") from None

    def counts(self):
        with self._changed:
            return replace(self._counts)

    def _active(self):
        self._activity = time.monotonic()
        self._changed.notify_all()

    def _violation(self):
        self._counts.violations += 1
        self._active()

    def _accept(self):
        # Called under the same lock for callbacks and both interval edges.
        # Batch to keep controller and existing client deadlines bounded.
        for _ in range(_MAX_CLIENTS):
            try:
                connection, peer = self._listener.accept()
            except BlockingIOError:
                return
            except OSError:
                self._worker_failed = True
                self._violation()
                return
            self._counts.accepted += 1
            self._active()
            allowed = (
                peer[0] == ADDRESS[0]
                and self._expected is not None
                and self._counts.accepted - self._before.accepted <= self._expected
            )
            if not allowed or len(self._clients) >= _MAX_CLIENTS:
                self._violation()
            if len(self._clients) >= _MAX_CLIENTS:
                connection.close()
                continue
            try:
                connection.setblocking(False)
            except OSError:
                self._violation()
                connection.close()
                continue
            self._clients[connection] = _Client(allowed, time.monotonic() + _CONNECTION_TIMEOUT)

    def _drop(self, connection, refused=False):
        if refused:
            self._violation()
        self._clients.pop(connection)
        connection.close()
        self._active()

    def _read(self, connection, client):
        try:
            incoming = connection.recv(_MAX_HEADER + 1 - len(client.request))
        except BlockingIOError:
            return
        if not incoming:
            if not client.approved:
                self._drop(connection, refused=True)
            else:
                client.eof = True
                self._complete(connection, client)
            return
        if not client.arrived:
            self._counts.arrivals += 1
            client.arrived = True
        self._active()
        if client.approved:
            self._drop(connection, refused=True)
            return
        client.request.extend(incoming)
        cut = client.request.find(b"\r\n\r\n")
        if len(client.request) > _MAX_HEADER:
            self._drop(connection, refused=True)
        elif cut != -1:
            if cut + 4 != len(client.request) or not _approved_header(bytes(client.request[:cut])):
                self._drop(connection, refused=True)
                return
            self._counts.approved += 1
            if not client.authorized:
                self._drop(connection)
                return
            client.approved = True
            client.request.clear()

    def _write(self, connection, client):
        try:
            sent = connection.send(_RESPONSE[client.sent:])
        except BlockingIOError:
            return
        if not sent:
            self._drop(connection, refused=True)
            return
        client.sent += sent
        self._active()
        if client.sent == len(_RESPONSE):
            connection.shutdown(socket.SHUT_WR)
            self._complete(connection, client)

    def _complete(self, connection, client):
        if client.eof and client.sent == len(_RESPONSE):
            self._counts.completed += 1
            self._drop(connection)

    def _serve(self):
        try:
            while True:
                with self._changed:
                    if self._stop or self._worker_failed:
                        return
                    readers = [self._listener]
                    writers = []
                    for connection, client in self._clients.items():
                        if not client.eof:
                            readers.append(connection)
                        if client.approved and client.sent < len(_RESPONSE):
                            writers.append(connection)
                ready, writable, _ = select.select(readers, writers, [], _STEP)
                with self._changed:
                    if self._stop:
                        return
                    if self._listener in ready:
                        self._accept()
                    for connection, client in tuple(self._clients.items()):
                        try:
                            if time.monotonic() >= client.deadline:
                                self._drop(connection, refused=True)
                                continue
                            if connection in ready:
                                self._read(connection, client)
                            if connection in self._clients and connection in writable:
                                self._write(connection, client)
                        except OSError:
                            self._drop(connection, refused=True)
        except Exception:
            with self._changed:
                self._worker_failed = True
                self._violation()

    def begin(self, expected):
        with self._controller, self._changed:
            if type(expected) is not int or expected not in (0, 1):
                raise ReceiverFailure("invalid interval expectation")
            if self._stop or self._expected is not None or self._worker_failed:
                raise ReceiverFailure("receiver interval unavailable")
            self._accept()
            if self._clients or self._counts.violations:
                raise ReceiverFailure("receiver interval refused")
            self._before = replace(self._counts)
            self._expected = expected

    def _drain(self):
        started = time.monotonic()
        until = started + _DRAIN_TIMEOUT
        while not self._worker_failed:
            self._accept()
            now = time.monotonic()
            quiet_at = max(started, self._activity) + _QUIET
            if now >= until:
                self._violation()
                return
            if not self._clients and now >= quiet_at:
                return
            wait = until - now if self._clients else min(until, quiet_at) - now
            self._changed.wait(wait)

    def finish(self):
        with self._controller, self._changed:
            if self._expected is None or self._stop:
                raise ReceiverFailure("no receiver interval to finish")
            self._drain()
            measured = self._counts.since(self._before)
            expected = self._expected
            self._expected = self._before = None
            if self._counts.violations or measured != Counts(expected, expected, expected, expected):
                self._violation()
                for connection in tuple(self._clients):
                    self._drop(connection, refused=True)
                raise ReceiverFailure("receiver interval refused")
            return measured

    def _shutdown(self):
        with self._changed:
            self._stop = True
            self._changed.notify_all()
        self._worker.join(_JOIN_TIMEOUT)
        if self._worker.is_alive():
            raise ReceiverFailure("receiver worker did not retire")
        with self._changed:
            for connection in tuple(self._clients):
                self._drop(connection, refused=True)
            self._listener.close()

    def close(self):
        with self._controller:
            try:
                with self._changed:
                    if self._stop:
                        raise ReceiverFailure("receiver already stopped")
                    if self._expected is not None:
                        self._violation()
                    self._drain()
                    # Keep the transition to stopping under the same lock as
                    # the last accept and the final classification.
                    self._stop = True
            finally:
                self._shutdown()
            observed = self.counts()
            if observed.violations:
                raise ReceiverFailure("receiver observation refused")
            return observed

    def abort(self):
        with self._controller:
            self._shutdown()
