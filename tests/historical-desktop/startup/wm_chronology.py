"""Join a privately observed client to an owned window-manager frame.

This is a source-only validator, not a native event collector. The owner must
independently establish event completeness, XRes identities, process generation,
and same-window geometry and supply these observations without raw publication.
"""
from chronology import InvalidEvidence, evaluate


def need(condition):
    if not condition:
        raise InvalidEvidence('WM_CHRONOLOGY_UNAVAILABLE')


def evaluate_wm(evidence, *, maximum_gap_ns):
    need(type(evidence) is dict and set(evidence) == {'base', 'client', 'frame', 'ownership', 'events', 'frames'})
    client, frame = evidence['client'], evidence['frame']
    need(type(client) is str and bool(client) and type(frame) is str and bool(frame) and client != frame)
    ownership = evidence['ownership']
    need(type(ownership) is dict and set(ownership) == {'app_xres', 'wm_xres', 'process_generation', 'same_display'})
    need(all(type(v) is bool for v in ownership.values()))
    if not all(ownership.values()):
        return {'result': 'INCONCLUSIVE', 'reason': 'OWNERSHIP_OR_SCOPE_UNKNOWN', 'firstSample': 'UNKNOWN'}
    base = evidence['base']
    need(type(base) is dict and set(base) == {'armed', 'launch', 'capture_end', 'history', 'prelaunch_scopes', 'event_loss', 'frame_overrun', 'geometry_stable', 'source_complete'})
    events = evidence['events']; frames = evidence['frames']
    need(type(events) is list and 0 < len(events) <= 4096 and type(frames) is list and 0 < len(frames) <= 512)
    created = set(); mapped = set(); parented = False; prior = base['armed']; create_client = None; reparent_at = None; map_times = []
    for event in events:
        need(type(event) is dict and set(event) == {'kind', 'at', 'window', 'parent'})
        kind, at, window, parent = (event[k] for k in ('kind', 'at', 'window', 'parent'))
        need(kind in ('CREATE', 'REPARENT', 'CONFIGURE', 'MAP', 'UNMAP', 'DESTROY'))
        need(type(at) is int and prior <= at < base['capture_end'] and window in (client, frame))
        prior = at
        if kind == 'CREATE':
            need(at >= base['launch'] and window not in created and parent == 'ROOT')
            created.add(window)
            if window == client:
                create_client = at
        elif kind == 'REPARENT':
            need(window == client and parent == frame and created == {client, frame} and not parented and not mapped)
            parented = True; reparent_at = at
        elif kind == 'CONFIGURE':
            # Only initial non-destructive configure events are accepted. A
            # later movement requires its own capture/geometry registration.
            need(window in created and not mapped and parent == (frame if window == client and parented else 'ROOT'))
        elif kind == 'MAP':
            need(parented and window in created and window not in mapped)
            need(parent == (frame if window == client else 'ROOT'))
            mapped.add(window); map_times.append(at)
        else:
            return {'result': 'INCONCLUSIVE', 'reason': 'WINDOW_LIFETIME_CHANGED', 'firstSample': 'UNKNOWN'}
    if mapped != {client, frame} or create_client is None:
        return {'result': 'INCONCLUSIVE', 'reason': 'OWNED_MAP_UNAVAILABLE', 'firstSample': 'UNKNOWN'}
    normalized = []
    for item in frames:
        need(type(item) is dict and set(item) == {'sample', 'parent_before', 'parent_after'})
        sample = item['sample']
        need(type(sample) is dict)
        # A pre-reparent unmapped client can still have ROOT as parent. Do not
        # invent the later frame identity in earlier observations, and withhold
        # any native bracket crossing the recorded reparent event.
        if sample.get('after_end', -1) <= create_client:
            expected_parent = 'ABSENT'
            if sample.get('client') != 'ABSENT' or sample.get('absence_bound') is not True:
                return {'result': 'INCONCLUSIVE', 'reason': 'PRECREATE_ABSENCE_UNKNOWN', 'firstSample': 'UNKNOWN'}
        elif sample.get('state_start', -1) < create_client:
            return {'result': 'INCONCLUSIVE', 'reason': 'CLIENT_CREATION_AMBIGUOUS', 'firstSample': 'UNKNOWN'}
        elif sample.get('after_end', -1) <= reparent_at:
            expected_parent = 'ROOT'
        elif sample.get('state_start', -1) >= reparent_at:
            expected_parent = frame
        else:
            return {'result': 'INCONCLUSIVE', 'reason': 'PARENT_CHAIN_UNKNOWN', 'firstSample': 'UNKNOWN'}
        if item['parent_before'] != expected_parent or item['parent_after'] != expected_parent:
            return {'result': 'INCONCLUSIVE', 'reason': 'PARENT_CHAIN_UNKNOWN', 'firstSample': 'UNKNOWN'}
        normalized.append(sample)
    return evaluate({**base, 'binding': True,
                     'events': [{'kind': 'CREATE', 'at': create_client, 'client': client},
                                {'kind': 'MAP', 'at': max(map_times), 'client': client}],
                     'frames': normalized}, maximum_gap_ns=maximum_gap_ns)
