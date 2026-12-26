"""Count only the fixed first-poll marker from the exact bundled process.

A per-launch anonymous Linux socket preserves the record boundary of the
fixed native write and supplies kernel sender credentials. The caller owns
launch, foreground interaction and retirement of the original application.
"""

import array
import os
import select
import socket
import struct
import threading
import time


_MARKER = b"KAREERO_RETAINED_FIRST_POLL\n"
_CREDS = struct.Struct("=3i")
_PACKET_BYTES = 16 * 1024
_STREAM_BYTES = 512 * 1024
_STREAM_PACKETS = 2048
_BATCH = 32
_STEP = 0.02
_EOF_TIMEOUT = 1.5
_JOIN_TIMEOUT = 1.0


class FirstPollFailure(RuntimeError):
    """Fixed refusal from the first-poll observer."""


class FirstPoll:
    """One direct app launch. A failed or aborted counter produces no count."""

    def __init__(self):
        self._changed = threading.Condition()
        self._control = threading.Lock()
        self._process = None
        self._pid = None
        self._uid = os.getuid()
        self._armed = False
        self._count = 0
        self._packets = 0
        self._bytes = 0
        self._problem = None
        self._eof = False
        self._stopping = False
        try:
            self._reader, self.writer = socket.socketpair(socket.AF_UNIX, socket.SOCK_SEQPACKET)
        except OSError:
            raise FirstPollFailure("first-poll channel unavailable") from None
        try:
            self._reader.setsockopt(socket.SOL_SOCKET, socket.SO_PASSCRED, 1)
            self._reader.setblocking(False)
            self._worker = threading.Thread(target=self._serve, daemon=True)
            self._worker.start()
        except (OSError, RuntimeError):
            self._reader.close()
            self.writer.close()
            raise FirstPollFailure("first-poll channel unavailable") from None

    def _fail(self, reason):
        if self._problem is None:
            self._problem = reason
        self._changed.notify_all()

    def _require_usable(self):
        if self._problem:
            raise FirstPollFailure(self._problem)
        if self._stopping:
            raise FirstPollFailure("first-poll counter stopped")

    def attach(self, process):
        """Bind the directly launched Popen child and close the parent's writer."""
        with self._control, self._changed:
            self._require_usable()
            if self._process is not None or self._eof:
                self._fail("first-poll owner unavailable")
                self._require_usable()
            pid = process.pid
            try:
                owned = (
                    type(pid) is int and pid > 1 and process.poll() is None
                    and os.getsid(pid) == pid and os.getpgid(pid) == pid
                    and process.poll() is None
                )
            except OSError:
                owned = False
            if not owned:
                self._fail("first-poll owner unavailable")
                self._require_usable()
            self._process = process
            self._pid = pid
            self.writer.close()

    def before_confirm(self):
        """Arm once, after draining all packets already queued before Return."""
        with self._control, self._changed:
            self._require_usable()
            if self._process is None or self._process.poll() is not None or self._armed:
                self._fail("first-poll arming refused")
                self._require_usable()
            if not self._drain():
                self._fail("first-poll arming refused")
            self._require_usable()
            if self._eof or self._process.poll() is not None:
                self._fail("first-poll arming refused")
                self._require_usable()
            self._armed = True

    def _drain(self):
        """Return whether the bounded read caught up with the current queue."""
        for _ in range(_BATCH):
            try:
                packet, control, flags, _ = self._reader.recvmsg(
                    _PACKET_BYTES, socket.CMSG_SPACE(_CREDS.size), socket.MSG_CMSG_CLOEXEC
                )
            except BlockingIOError:
                return True
            except OSError:
                self._fail("first-poll read unavailable")
                return False
            if not packet and not control and not flags & (socket.MSG_TRUNC | socket.MSG_CTRUNC):
                self._eof = True
                self._changed.notify_all()
                return True
            self._packet(packet, control, flags)
            if self._problem is not None:
                return False
        return False

    def _packet(self, packet, control, flags):
        self._packets += 1
        self._bytes += len(packet)
        sender = None
        unexpected = False
        for level, kind, value in control:
            if level == socket.SOL_SOCKET and kind == socket.SCM_CREDENTIALS and len(value) == _CREDS.size and sender is None:
                sender = _CREDS.unpack(value)
            else:
                unexpected = True
                if level == socket.SOL_SOCKET and kind == socket.SCM_RIGHTS:
                    # Do not keep any descriptor an unexpected sender attached.
                    fds = array.array("i")
                    fds.frombytes(value[:len(value) - len(value) % fds.itemsize])
                    for fd in fds:
                        os.close(fd)
        if (
            unexpected or sender is None or sender[0] <= 0 or not packet
            or flags & (socket.MSG_TRUNC | socket.MSG_CTRUNC)
        ):
            self._fail("first-poll packet refused")
            return
        if self._packets > _STREAM_PACKETS or self._bytes > _STREAM_BYTES:
            self._fail("first-poll stream limit")
            return
        if packet == _MARKER:
            pid, uid, _ = sender
            if pid != self._pid or uid != self._uid:
                self._fail("first-poll sender refused")
            elif not self._armed:
                self._fail("first-poll marker before confirmation")
            elif self._count:
                self._fail("first-poll duplicate marker")
            else:
                self._count = 1
                self._changed.notify_all()
        elif _MARKER[:-1] in packet or _MARKER.startswith(packet) or any(
            packet.endswith(_MARKER[:length]) for length in range(8, len(_MARKER))
        ):
            self._fail("first-poll marker framing refused")
        # Incidental stderr is discarded without storing or decoding its text.

    def _serve(self):
        try:
            while True:
                ready, _, _ = select.select([self._reader], [], [], _STEP)
                with self._changed:
                    if self._stopping or self._problem:
                        return
                    if ready:
                        self._drain()
                    if self._eof or self._problem:
                        return
        except (OSError, ValueError, RuntimeError):
            with self._changed:
                self._fail("first-poll read unavailable")

    def _retired(self):
        if self._process is None or self._process.poll() != 0:
            return False
        try:
            os.killpg(self._pid, 0)
        except ProcessLookupError:
            return True
        except OSError:
            return False
        return False

    def finish(self):
        """Return the count only after normal retirement and a complete EOF."""
        with self._control:
            try:
                with self._changed:
                    self._require_usable()
                    if not self._retired():
                        raise FirstPollFailure("first-poll owner not retired")
                    if not self._eof:
                        until = time.monotonic() + _EOF_TIMEOUT
                        while True:
                            self._require_usable()
                            remaining = until - time.monotonic()
                            if remaining <= 0:
                                raise FirstPollFailure("first-poll EOF unavailable")
                            if self._eof:
                                break
                            self._changed.wait(remaining)
                    self._require_usable()
                    if self._count != int(self._armed):
                        raise FirstPollFailure("first-poll count refused")
                    count = self._count
            finally:
                self._shutdown()
            return count

    def _shutdown(self):
        with self._changed:
            self._stopping = True
            self.writer.close()
            self._changed.notify_all()
        self._worker.join(_JOIN_TIMEOUT)
        if self._worker.is_alive():
            raise FirstPollFailure("first-poll worker not retired")
        self._reader.close()

    def abort(self):
        """Clean up a failed observation, including a failed Popen."""
        with self._control:
            self._shutdown()
