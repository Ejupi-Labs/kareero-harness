"""Private request-order join for a single owned, prearmed Xlib recorder.

The caller supplies the existing XShm allocation and later its complete native
event stream. This module never opens a display, launches an app or stores pixels.
"""
import ctypes as C
from dataclasses import dataclass, field
import time


class Unavailable(ValueError):
    """Fixed reason safe to expose without handles, coordinates or content."""


class MapEvent(C.Structure):
    _fields_ = [
        ('type', C.c_int), ('serial', C.c_ulong), ('send_event', C.c_int),
        ('display', C.c_void_p), ('event', C.c_ulong), ('window', C.c_ulong),
        ('override_redirect', C.c_int),
    ]


class XWindowAttributes(C.Structure):
    # Same Xlib layout used by the earlier preset calibration.
    _fields_ = [
        ('x', C.c_int), ('y', C.c_int), ('width', C.c_int), ('height', C.c_int),
        ('border_width', C.c_int), ('depth', C.c_int), ('visual', C.c_void_p),
        ('root', C.c_ulong), ('class_', C.c_int), ('bit_gravity', C.c_int),
        ('win_gravity', C.c_int), ('backing_store', C.c_int),
        ('backing_planes', C.c_ulong), ('backing_pixel', C.c_ulong),
        ('save_under', C.c_int), ('colormap', C.c_ulong), ('map_installed', C.c_int),
        ('map_state', C.c_int), ('all_event_masks', C.c_long), ('your_event_mask', C.c_long),
        ('do_not_propagate_mask', C.c_long), ('override_redirect', C.c_int),
        ('screen', C.c_void_p),
    ]


@dataclass(frozen=True)
class NativeViewability:
    client: int
    request: int
    following: int
    start: int
    end: int
    size: tuple[int, int]


@dataclass(frozen=True)
class ScopeRead:
    start: int
    end: int
    value: object = field(repr=False)


@dataclass(frozen=True)
class FrozenRoot:
    width: int
    height: int
    stride: int
    pixels: bytes = field(repr=False)


@dataclass(frozen=True)
class OwnedSegment:
    # Private mapping returned by the existing authenticated-Xvfb SHM owner.
    address: int
    size: int
    width: int
    height: int

    def freeze(self, image):
        im = image.contents
        if (not self.address or im.data != self.address
                or not 1 <= self.width == im.width <= 4096 or not 1 <= self.height == im.height <= 4096
                or im.xoffset != 0 or im.format != 2 or im.byte_order != 0 or im.depth != 24
                or im.bits_per_pixel != 32 or (im.red_mask, im.green_mask, im.blue_mask) != (0xff0000, 0xff00, 0xff)
                or not self.width * 4 <= im.bytes_per_line <= self.width * 4 + 64
                or im.bytes_per_line * self.height != self.size):
            raise Unavailable('ROOT_BUFFER_UNBOUND')
        return FrozenRoot(im.width, im.height, im.bytes_per_line, C.string_at(self.address, self.size))


@dataclass(frozen=True)
class Acquisition:
    recorder: object
    index: int
    serial: int
    start: int
    end: int
    storage: FrozenRoot | None = field(default=None, repr=False, compare=False)
    viewability: NativeViewability | None = field(default=None, repr=False, compare=False)
    before_scope: ScopeRead | None = field(default=None, repr=False, compare=False)
    after_scope: ScopeRead | None = field(default=None, repr=False, compare=False)


class CaptureOrder:
    def __init__(self, xlib, xext, display, root, image, error_count,
                 clock=time.monotonic_ns, *, segment=None, capacity_bytes=192 * 1024**2):
        if not display or not root or not image:
            raise Unavailable('RECORDER_UNBOUND')
        if (type(capacity_bytes) is not int or not 0 < capacity_bytes <= 2 * 1024**3
                or segment is not None and (not isinstance(segment, OwnedSegment) or segment.size <= 0)):
            raise Unavailable('ROOT_BUFFER_UNBOUND')
        self.segment = segment
        self.capacity_bytes = capacity_bytes
        self.xlib = xlib
        self.xext = xext
        self.display = display
        self.root = root
        self.image = image
        self.error_count = error_count
        self.initial_errors = error_count()
        self.clock = clock
        self.start_serial = xlib.XNextRequest(display)
        self.recorder = object()
        self._frames = []
        self.end_serial = None
        self.active = True

    @property
    def frames(self):
        return tuple(self._frames)

    @staticmethod
    def configure_xlib(xlib):
        # The existing XShm recorder configures XSync and XShmGetImage.
        for name in ('XLockDisplay', 'XUnlockDisplay', 'XNextRequest'):
            fn = getattr(xlib, name)
            fn.argtypes = [C.c_void_p]
            fn.restype = C.c_ulong if name == 'XNextRequest' else None

        xlib.XGetWindowAttributes.argtypes = [C.c_void_p, C.c_ulong, C.POINTER(XWindowAttributes)]
        xlib.XGetWindowAttributes.restype = C.c_int

    def _viewability(self, client):
        attributes = XWindowAttributes()
        self.xlib.XLockDisplay(self.display)
        try:
            request = self.xlib.XNextRequest(self.display)
            start = self.clock()
            ok = self.xlib.XGetWindowAttributes(self.display, client, C.byref(attributes))
            end = self.clock()
            following = self.xlib.XNextRequest(self.display)
        finally:
            self.xlib.XUnlockDisplay(self.display)
        # InputOutput, IsViewable, normal WM ownership, exact screen and size.
        if (not ok or not self.start_serial <= request < following or not 0 <= start < end
                or attributes.root != self.root or attributes.class_ != 1 or attributes.map_state != 2
                or attributes.override_redirect or not 1 <= attributes.width <= 4096
                or not 1 <= attributes.height <= 4096):
            return None
        return NativeViewability(client, request, following, start, end,
                                 (attributes.width, attributes.height))

    def _scope_read(self, observe_scope):
        if observe_scope is None:
            return None
        start = self.clock()
        try:
            value = observe_scope()
        except Unavailable:
            value = None
        end = self.clock()
        return ScopeRead(start, end, value)

    def capture(self, *, client=None, observe_scope=None, deadline_ns=None):
        """Retain one ordered root acquisition, with an optional native witness.

        Scope observation uses a separate connection and the recorder clock.
        Missing scope or viewability leaves the retained acquisition unqualified.
        """
        if (not self.active or len(self._frames) >= 512 or self.segment is not None
                and (len(self._frames) + 1) * self.segment.size > self.capacity_bytes):
            self.active = False
            raise Unavailable('CAPTURE_HISTORY_INCOMPLETE')
        # A failed or interrupted acquisition permanently invalidates this history.
        self.active = False
        if client is not None and (type(client) is not int or client <= 0 or client == self.root):
            raise Unavailable('WINDOW_CHAIN_UNBOUND')
        if observe_scope is not None and (client is None or not callable(observe_scope)):
            raise Unavailable('CAPTURE_SCOPE_UNBOUND')
        viewability = self._viewability(client) if client is not None else None
        before = self._scope_read(observe_scope)
        self.xlib.XLockDisplay(self.display)
        try:
            serial = self.xlib.XNextRequest(self.display)
            start = self.clock()
            if deadline_ns is not None and start >= deadline_ns:
                # The scope probes ran, but no acquisition request was sent.
                self.active = True
                raise Unavailable('REFERENCE_DEADLINE')
            ok = self.xext.XShmGetImage(self.display, self.root, self.image,
                                        0, 0, C.c_ulong(-1).value)
            end = self.clock()
            following = self.xlib.XNextRequest(self.display)
            # Copy under the exclusive connection lock before another capture
            # can overwrite the owner-verified shared allocation.
            storage = self.segment.freeze(self.image) if ok and self.segment is not None else None
        finally:
            self.xlib.XUnlockDisplay(self.display)
        if (not ok or following != serial + 1 or self.error_count() != self.initial_errors
                or end <= start or serial < self.start_serial
                or self._frames and (start < self._frames[-1].end or serial <= self._frames[-1].serial)):
            raise Unavailable('ACQUISITION_ORDER_UNAVAILABLE')
        after = self._scope_read(observe_scope)
        if self.error_count() != self.initial_errors:
            raise Unavailable('ACQUISITION_ORDER_UNAVAILABLE')
        frame = Acquisition(self.recorder, len(self._frames), serial, start, end, storage,
                            viewability, before, after)
        self._frames.append(frame)
        self.active = True
        return frame

    def finish(self):
        """Flush and receive outstanding events/errors, preserving the Xlib queue."""
        if not self.active or not self._frames:
            raise Unavailable('CAPTURE_HISTORY_INCOMPLETE')
        self.active = False
        self.xlib.XSync(self.display, 0)
        end = self.xlib.XNextRequest(self.display) - 1
        # The core wire event has 16 sequence bits. Do not span an epoch
        # boundary or accept values from outside the instrumented interval.
        if (not 0 < self.start_serial <= self._frames[-1].serial < end <= 0xffffffff
                or end >> 16 != self.start_serial >> 16
                or self.error_count() != self.initial_errors):
            raise Unavailable('RECORDER_EPOCH_UNAVAILABLE')
        self.end_serial = end

    def _map_serial(self, event, window, possible_recipients):
        if (type(event) is not MapEvent or event.type != 19 or event.send_event
                or event.override_redirect or event.display != self.display
                or event.window != window or event.event not in possible_recipients
                or not self.start_serial <= event.serial < self.end_serial):
            raise Unavailable('SERVER_MAP_UNBOUND')
        return event.serial

    def _first_possible_view(self, client, frame, client_map, frame_map, retained):
        """Join real native maps to the unskipped retained acquisition history.

        Requires separate evidence for XRes, unique map lifetime, full event
        delivery and unobstructed visibility. Returns an acquisition, never a
        verdict about logo paint, geometry, event delivery or continuous dwell.
        """
        if self.end_serial is None or (len(retained) != len(self._frames) or any(a is not b for a, b in zip(retained, self._frames))):
            raise Unavailable('CAPTURE_HISTORY_INCOMPLETE')
        if not client or not frame or len({client, frame, self.root}) != 3:
            raise Unavailable('WINDOW_CHAIN_UNBOUND')
        mapped = max(self._map_serial(client_map, client, {client, frame}),
                     self._map_serial(frame_map, frame, {frame, self.root}))
        for acquisition in self._frames:
            if acquisition.serial < mapped:
                continue  # At least one required window had yet to map.
            if acquisition.serial == mapped:
                # The event may be generated while this request is in progress.
                raise Unavailable('MAP_AND_ACQUISITION_UNORDERED')
            return acquisition
        raise Unavailable('POST_MAP_ACQUISITION_UNAVAILABLE')
