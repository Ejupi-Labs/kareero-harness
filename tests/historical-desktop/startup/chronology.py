"""Validate the timing of samples collected from the first observed window.

The caller must independently bind XRes, process generation, the exclusive
display, loss-free events and the window/geometry to its owned recorder. This
module checks the resulting bounded observations; it cannot establish that the
caller actually collected them or prove what was painted between acquisitions.
"""

MAX_EVENTS = 4096
MAX_FRAMES = 512
CLASSES = frozenset({'STATIC', 'ANIMATED', 'AMBIGUOUS', 'UNKNOWN'})


class InvalidEvidence(ValueError):
    pass


def _require(condition):
    if not condition:
        raise InvalidEvidence('CHRONOLOGY_UNAVAILABLE')


def _integer(value):
    return type(value) is int and value >= 0


def evaluate(evidence, *, maximum_gap_ns):
    """Return fixed, non-identifying sampled evidence or raise on bad input.

    Only the direct client MapNotify path is supported here. The exact source
    adapters must prove complete event delivery and original ownership before
    calling this function. A WM-frame-only map cannot qualify this path.
    """
    _require(type(maximum_gap_ns) is int and maximum_gap_ns > 0)
    _require(type(evidence) is dict and set(evidence) == {
        'armed', 'launch', 'capture_end', 'events', 'frames', 'history', 'prelaunch_scopes', 'event_loss',
        'frame_overrun', 'binding', 'geometry_stable', 'source_complete'})
    armed, launch, capture_end = (evidence[k] for k in ('armed', 'launch', 'capture_end'))
    _require(all(_integer(x) for x in (armed, launch, capture_end)))
    _require(armed < launch < capture_end)
    _require(all(type(evidence[k]) is bool for k in (
        'event_loss', 'frame_overrun', 'binding', 'geometry_stable', 'source_complete')))
    events, frames = evidence['events'], evidence['frames']
    _require(type(events) is list and type(frames) is list)
    _require(0 < len(events) <= MAX_EVENTS and 0 < len(frames) <= MAX_FRAMES)
    # Loss and exhaustion remain explicit unknowns, never a partial success.
    if evidence['event_loss'] or evidence['frame_overrun']:
        return {'result': 'INCONCLUSIVE', 'reason': 'COVERAGE_LOST', 'firstSample': 'UNKNOWN'}
    if not all(evidence[k] for k in ('binding', 'geometry_stable', 'source_complete')):
        return {'result': 'INCONCLUSIVE', 'reason': 'OWNERSHIP_OR_SCOPE_UNKNOWN', 'firstSample': 'UNKNOWN'}

    history = evidence['history']
    _require(type(history) is list and 0 < len(history) <= MAX_FRAMES)
    last_end = armed
    for index, acquisition in enumerate(history):
        _require(type(acquisition) is dict and set(acquisition) == {'seq', 'start', 'end'})
        start, end = acquisition['start'], acquisition['end']
        _require(type(acquisition['seq']) is int and acquisition['seq'] == index)
        _require(_integer(start) and _integer(end) and last_end <= start < end <= capture_end)
        last_end = end
    if not any(row['end'] <= launch for row in history):
        return {'result': 'INCONCLUSIVE', 'reason': 'PRELAUNCH_HISTORY_UNAVAILABLE', 'firstSample': 'UNKNOWN'}
    scopes = evidence['prelaunch_scopes']
    _require(type(scopes) is list)
    prelaunch = [row for row in history if row['end'] <= launch]
    if len(scopes) != len(prelaunch):
        return {'result': 'INCONCLUSIVE', 'reason': 'PRELAUNCH_HISTORY_UNAVAILABLE', 'firstSample': 'UNKNOWN'}
    for row, scope in zip(prelaunch, scopes):
        _require(type(scope) is dict and set(scope) == {
            'before_start', 'before_end', 'after_start', 'after_end', 'parent_before', 'parent_after'})
        times = [scope[k] for k in ('before_start', 'before_end', 'after_start', 'after_end')]
        _require(all(_integer(x) for x in times))
        _require(armed <= times[0] <= times[1] <= row['start'] < row['end'] <= times[2] <= times[3] <= launch)
        if scope['parent_before'] != 'ABSENT' or scope['parent_after'] != 'ABSENT':
            return {'result': 'INCONCLUSIVE', 'reason': 'PRELAUNCH_PARENT_UNKNOWN', 'firstSample': 'UNKNOWN'}
    # Every acquired frame touching the post-launch interval must have its own
    # bound scope sample; omission cannot manufacture a later first sample.
    observed_times = [(x['start'], x['end']) for x in frames if type(x) is dict and 'start' in x and 'end' in x]
    retained_times = [(x['start'], x['end']) for x in history if x['end'] > launch]
    if observed_times != retained_times:
        return {'result': 'INCONCLUSIVE', 'reason': 'EARLY_SAMPLE_UNATTRIBUTED', 'firstSample': 'UNKNOWN'}
    max_start_gap = max((b['start'] - a['start'] for a, b in zip(history, history[1:])), default=0)
    max_observation_gap = max((b['end'] - a['start'] for a, b in zip(history, history[1:])), default=0)
    if max_observation_gap >= maximum_gap_ns:
        return {'result': 'INCONCLUSIVE', 'reason': 'CAPTURE_GAP_EXCEEDED', 'firstSample': 'UNKNOWN'}

    # Each event's XID and generation are private, compared only in-process.
    client = None
    state = 'ABSENT'
    map_time = None
    create_time = None
    previous = armed
    for event in events:
        _require(type(event) is dict and set(event) == {'kind', 'at', 'client'})
        kind, at, identity = event['kind'], event['at'], event['client']
        _require(kind in ('CREATE', 'MAP', 'CONFIGURE', 'REPARENT', 'UNMAP', 'DESTROY'))
        _require(_integer(at) and previous <= at < capture_end and type(identity) is str and identity)
        previous = at
        if kind == 'CREATE':
            _require(state == 'ABSENT' and at >= launch)
            client, state, create_time = identity, 'CREATED', at
        else:
            _require(client == identity and state not in ('ABSENT', 'DESTROYED'))
            if kind == 'MAP':
                _require(state == 'CREATED')
                state, map_time = 'MAPPED', at
            elif kind in ('UNMAP', 'DESTROY'):
                # This first-window method does not bridge an XID lifetime or remap.
                return {'result': 'INCONCLUSIVE', 'reason': 'WINDOW_LIFETIME_CHANGED', 'firstSample': 'UNKNOWN'}
            else:
                # Geometry/reparent transitions require their own recorded
                # bracket and ownership join; this first method withholds.
                return {'result': 'INCONCLUSIVE', 'reason': 'WINDOW_TOPOLOGY_CHANGED', 'firstSample': 'UNKNOWN'}
    if state != 'MAPPED':
        return {'result': 'INCONCLUSIVE', 'reason': 'OWNED_MAP_UNAVAILABLE', 'firstSample': 'UNKNOWN'}

    prior_end = armed
    first = None
    for frame in frames:
        _require(type(frame) is dict and set(frame) == {
            'start', 'end', 'state_start', 'state_end', 'after_start', 'after_end',
            'viewable', 'after_viewable', 'client', 'absence_bound', 'class'})
        start, end, state_start, state_end, after_start, after_end = (frame[k] for k in (
            'start', 'end', 'state_start', 'state_end', 'after_start', 'after_end'))
        _require(all(_integer(x) for x in (start, end, state_start, state_end, after_start, after_end)))
        _require(prior_end <= state_start <= state_end <= start < end <= after_start <= after_end <= capture_end)
        _require(type(frame['viewable']) is bool and type(frame['after_viewable']) is bool and
                 type(frame['absence_bound']) is bool and frame['class'] in CLASSES)
        prior_end = after_end
        if after_end <= create_time:
            if (frame['client'] != 'ABSENT' or not frame['absence_bound'] or frame['viewable'] or
                frame['after_viewable'] or frame['class'] != 'UNKNOWN'):
                return {'result': 'INCONCLUSIVE', 'reason': 'PRECREATE_ABSENCE_UNKNOWN', 'firstSample': 'UNKNOWN'}
            continue
        if state_start < create_time:
            return {'result': 'INCONCLUSIVE', 'reason': 'CLIENT_CREATION_AMBIGUOUS', 'firstSample': 'UNKNOWN'}
        _require(type(frame['client']) is str and frame['client'] == client and not frame['absence_bound'])
        if end <= map_time:
            # A broad sample before observed map cannot be relabelled later.
            if frame['viewable'] or frame['after_viewable'] or frame['class'] != 'UNKNOWN':
                return {'result': 'INCONCLUSIVE', 'reason': 'EARLY_SAMPLE_UNATTRIBUTED', 'firstSample': 'UNKNOWN'}
            continue
        if state_start < map_time or not frame['viewable'] or not frame['after_viewable']:
            return {'result': 'INCONCLUSIVE', 'reason': 'MAP_OR_VIEWABILITY_AMBIGUOUS', 'firstSample': 'UNKNOWN'}
        if first is None:
            first = frame['class']
    if first is None:
        return {'result': 'INCONCLUSIVE', 'reason': 'POST_MAP_SAMPLE_UNAVAILABLE', 'firstSample': 'UNKNOWN'}
    if first in ('AMBIGUOUS', 'UNKNOWN'):
        return {'result': 'INCONCLUSIVE', 'reason': 'FIRST_SAMPLE_UNCLASSIFIED', 'firstSample': first}
    # Event receipt does not timestamp presentation. This is deliberately not
    # an absolute first-visible result or a claim about intervening frames.
    return {'result': 'SAMPLED', 'reason': 'ABSOLUTE_FIRST_UNMEASURED', 'firstSample': first,
            'maxStartGapNs': max_start_gap, 'maxObservationGapNs': max_observation_gap}
