"""Register an earlier *complete* retained client against a positively verified later one.

Private, in-memory only. Frame bytes must be immutable full-root snapshots of the
owned display. The owner separately proves app, WM, topology, XRes, renderer and
sample-time logo classification before presenting the observations.
"""
from dataclasses import dataclass

from capture_order import Acquisition, Unavailable


@dataclass(frozen=True)
class Rect:
    x: int
    y: int
    width: int
    height: int

    def contains(self, rect):
        return (all(type(v) is int for v in (self.x, self.y, self.width, self.height,
                                              rect.x, rect.y, rect.width, rect.height))
                and self.width > 0 and self.height > 0
                and rect.width > 0 and rect.height > 0
                and self.x <= rect.x and self.y <= rect.y
                and rect.x + rect.width <= self.x + self.width
                and rect.y + rect.height <= self.y + self.height)


@dataclass(frozen=True)
class WindowOwner:
    display: int
    root: int
    client: int
    frame: int
    app_pid: int
    app_start: int
    wm_pid: int
    wm_start: int
    session: str

    def valid(self):
        return (all(type(v) is int and v > 0 for v in (self.display, self.root, self.client,
                    self.frame, self.app_pid, self.app_start, self.wm_pid, self.wm_start))
                and len({self.root, self.client, self.frame}) == 3 and self.app_pid != self.wm_pid
                and type(self.session) is str and bool(self.session))


@dataclass(frozen=True)
class Scope:
    # Private owner identity includes the process start, display generation,
    # client and WM lifetime. XIDs or PIDs by themselves may be reused.
    owner: WindowOwner
    client: Rect
    root: Rect
    start: int
    end: int


@dataclass(frozen=True)
class Surface:
    acquisition: Acquisition
    before: Scope
    after: Scope
    stride: int
    format: str
    root_bytes: bytes

    def require_sample_scope(self, owner):
        acq = self.acquisition
        pre, post, view = acq.before_scope, acq.after_scope, acq.viewability
        if (view is None or view.client != owner.client or view.following != acq.serial
                or pre is None or post is None or pre.value is not self.before or post.value is not self.after
                or not isinstance(self.before, Scope) or not isinstance(self.after, Scope)
                or not isinstance(self.before.client, Rect)
                or self.before.owner != owner or self.after.owner != owner
                or view.size != (self.before.client.width, self.before.client.height)
                or not 0 <= view.start < view.end <= pre.start <= self.before.start <= self.before.end
                <= pre.end <= acq.start < acq.end <= post.start <= self.after.start <= self.after.end <= post.end):
            raise Unavailable('CAPTURE_SCOPE_UNBOUND')

    def client_rows(self):
        before, after = self.before, self.after
        if (not isinstance(before.owner, WindowOwner) or not before.owner.valid() or before.owner != after.owner or before.root != after.root
                or before.client != after.client or before.root.x != 0 or before.root.y != 0
                or before.root.width > 4096 or before.root.height > 4096
                or not before.root.contains(before.client)
                or not 0 <= before.start <= before.end <= self.acquisition.start
                < self.acquisition.end <= after.start <= after.end):
            raise Unavailable('CAPTURE_SCOPE_UNBOUND')
        saved = self.acquisition.storage
        if (saved is None or self.root_bytes is not saved.pixels
                or (before.root.width, before.root.height, self.stride) != (saved.width, saved.height, saved.stride)):
            raise Unavailable('ROOT_BUFFER_UNBOUND')
        if (self.format != 'BGRX8888_LE' or type(self.stride) is not int
                or not 4 * before.root.width <= self.stride <= 4 * before.root.width + 64
                or type(self.root_bytes) is not bytes
                or len(self.root_bytes) != self.stride * before.root.height):
            raise Unavailable('ROOT_BUFFER_UNBOUND')
        # Compare every byte, including the unused X byte. Differing unused
        # bytes can withhold an answer but cannot produce a false match.
        client = before.client
        raw = memoryview(self.root_bytes)
        for row in range(client.y, client.y + client.height):
            start = self.stride * row + 4 * client.x
            yield raw[start:start + 4 * client.width]


@dataclass(frozen=True)
class RendererReference:
    acquisition: Acquisition
    owner: WindowOwner
    logo_on_root: Rect


def register_verified_logo(first, early, later, reference, classify_reference):
    """Register a full static logo only when the entire sampled client agrees.

    'first' is the exact value returned by the recorder's ordered native map
    join; no later matching sample may be selected in its place. The independent
    renderer + physical classifier must actually qualify the reference sample.
    """
    if (early.acquisition is not first or first.recorder is not later.acquisition.recorder
            or first.index >= later.acquisition.index
            or first.serial >= later.acquisition.serial
            or early.after.end > later.before.start):
        raise Unavailable('SAMPLES_UNORDERED')
    if (early.before.owner != later.before.owner or early.before.root != later.before.root
            or early.before.client != later.before.client or early.format != later.format):
        raise Unavailable('CLIENT_REGISTRATION_CHANGED')
    logo = reference.logo_on_root
    if (reference.acquisition is not later.acquisition or reference.owner != later.before.owner
            or not later.before.client.contains(logo) or logo.width != logo.height
            or not 128 <= logo.width <= 1024):
        raise Unavailable('COMPLETE_STATIC_REFERENCE_UNAVAILABLE')
    for earlier_row, reference_row in zip(early.client_rows(), later.client_rows(), strict=True):
        if earlier_row != reference_row:
            raise Unavailable('EARLY_CLIENT_DIFFERS')
    # Supply the classifier only the complete indicated region from the very
    # bytes just compared, so a verdict about another sample cannot be reused.
    raw = memoryview(later.root_bytes)
    left = 4 * logo.x
    rows = tuple(raw[y * later.stride + left:y * later.stride + left + logo.width * 4]
                 for y in range(logo.y, logo.y + logo.height))
    if classify_reference(rows, later.format) != 'STATIC':
        raise Unavailable('COMPLETE_STATIC_REFERENCE_UNAVAILABLE')
    return 'EARLIEST_SAMPLED_CLIENT_MATCHES_REFERENCE'


def observe_sampled_startup(history, owner, retained, scoped_surfaces, reference, classify_reference, inspect_logo=None):
    """Connect the native queue, retained buffers and same-frame classifier."""
    if (not isinstance(owner, WindowOwner) or not owner.valid() or owner.display != history.display
            or owner.root != history.order.root or reference.owner != owner):
        raise Unavailable('WINDOW_CHAIN_UNBOUND')
    if not retained or any(acq.storage is None for acq in retained):
        raise Unavailable('CAPTURE_HISTORY_INCOMPLETE')
    first = history.first_possible_view(owner.client, owner.frame, retained)
    by_index = {}
    for surface in scoped_surfaces:
        i = surface.acquisition.index
        if not 0 <= i < len(retained) or retained[i] is not surface.acquisition or i in by_index:
            raise Unavailable('CAPTURE_HISTORY_INCOMPLETE')
        by_index[i] = surface
    if first.index not in by_index or reference.acquisition.index not in by_index:
        raise Unavailable('CAPTURE_SCOPE_UNBOUND')
    early, later = by_index[first.index], by_index[reference.acquisition.index]
    early.require_sample_scope(owner)
    later.require_sample_scope(owner)
    if inspect_logo is not None:
        inspect_logo(first,later,reference)
    result = register_verified_logo(first, early, later, reference, classify_reference)
    return {'observation': result, 'firstSampleIndex': first.index,
            'maximumObservationGapNs': max((b.end - a.start for a, b in zip(retained, retained[1:])), default=0),
            'firstVisiblePresentation': 'UNMEASURED'}
