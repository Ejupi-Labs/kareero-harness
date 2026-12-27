"""Read the closed viewer outputs after independent process-tree retirement.

The viewer owns the in-window input, geometry and content observations. This
reader checks the exact report and image bytes. The caller owns source pins,
isolation, retirement and publication.
"""
import json
import os
from pathlib import Path
import re
import stat

import frames
import visit
import window


CASE_FIELDS = frozenset({'schema', 'product', 'size', 'method', 'reply', 'outcome', 'viewport', 'dark',
                         'zoomPercent', 'versions', 'frames', 'keyCount', 'pointerCount', 'pointerPaths', 'bridge'})
FRAME_FIELDS = frozenset({'name', 'focus', 'focusWithin', 'focusUnobscured', 'scrollX', 'scrollY'})
FOCUS = {
    'direct': ('draft-heading', 'save-file', 'save-file', 'file-check'),
    'agent': ('draft-heading', 'draft-heading', 'file-check', 'file-saved'),
}
PASSIVE = frozenset({'list_goal_campaign_shortlist', 'get_goal_browser_listings', 'list_goal_manual_listings',
                     'list_goal_vacancies', 'get_goal_search', 'return_to_goal_search', 'plugin:event|listen'})
IDENTITY = {'goalId': '00000000-0000-4000-8000-000000000203',
            'campaignId': '00000000-0000-4000-8000-000000000201',
            'assessmentId': '00000000-0000-4000-8000-000000000202',
            'draftId': '00000000-0000-4000-8000-000000000209', 'revision': 2,
            'operationId': '00000000-0000-4000-8000-000000000242',
            'reviewDigest': 'a' * 64, 'fileVersionId': '00000000-0000-4000-8000-000000000851'}
BRIDGE_FIELDS = frozenset({'phase', 'failed', 'firstRefusal', 'calls', 'draftReads', 'reviews', 'saves',
                           'checks', 'outcome', 'identity'})


def files_for(reply):
    insist(type(reply) is str and reply in visit.FRAMES)
    return frozenset({'status', 'result.json', *(name + '.png' for name in visit.FRAMES[reply])})


def valid_bridge(bridge, reply):
    if type(bridge) is not dict or bridge.keys() != BRIDGE_FIELDS or reply not in FOCUS:
        return False
    if (bridge['phase'] != reply or bridge['failed'] is not False or bridge['firstRefusal'] is not None
            or type(bridge['identity']) is not dict or bridge['identity'] != IDENTITY
            or type(bridge['identity'].get('revision')) is not int or bridge['outcome'] != visit.OUTCOMES[reply]):
        return False
    expected_counts = (2, 1, 1, 0) if reply == 'direct' else (2, 0, 0, 1)
    values = tuple(bridge[name] for name in ('draftReads', 'reviews', 'saves', 'checks'))
    if any(type(value) is not int for value in values) or values != expected_counts:
        return False
    calls = bridge['calls']
    if (type(calls) is not list or any(type(item) is not str for item in calls)
            or calls[:2] != ['get_today', 'open_saved_goal_entry'] or
            len(calls) != (20 if reply == 'direct' else 22) or frozenset(calls[2:9]) != PASSIVE
            or len(set(calls[2:9])) != len(PASSIVE)):
        return False
    tail = calls[9:]
    if reply == 'agent':
        entry = tail[:3]
        if (len(entry) != 3 or set(entry) != {'get_goal_agent_session', 'get_goal_agent_choices', 'plugin:event|unlisten'}
                or entry.index('get_goal_agent_session') >= entry.index('get_goal_agent_choices')):
            return False
        tail = tail[3:]
    expected = ['manage_goal_packet_candidate', 'manage_goal_packet_candidate', 'list_career_documents',
             'list_campaign_document_packets', 'list_profile_facts', 'list_career_documents',
             'list_campaign_materials', 'read_campaign_cv_draft', 'read_campaign_cv_draft']
    expected += (['present_campaign_cv_draft_export', 'save_campaign_cv_draft_export'] if reply == 'direct'
                 else ['check_campaign_cv_draft_export'])
    return tail == expected


VIEWER_REFUSAL = 41
VIEWER_EXIT = {51: 'viewer-abort', 52: 'viewer-trap', 53: 'viewer-segmentation', 54: 'viewer-killed',
               55: 'viewer-terminated', 56: 'viewer-other-signal', 57: 'viewer-unknown-exit'}


class ReceiptError(ValueError):
    """The viewer's bounded proof is incomplete."""


def insist(condition):
    if not condition:
        raise ReceiptError('unconfirmed')


def open_directory(directory):
    insist(isinstance(directory, Path) and directory.is_absolute()
           and directory.resolve(strict=True) == directory)
    return os.open(directory, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW | os.O_CLOEXEC)


def read_file(root, name, maximum):
    fd = os.open(name, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK | os.O_CLOEXEC, dir_fd=root)
    with os.fdopen(fd, 'rb') as leaf:
        first = os.fstat(leaf.fileno())
        insist(stat.S_ISREG(first.st_mode) and first.st_nlink == 1 and 0 < first.st_size <= maximum)
        value = leaf.read(maximum + 1)
        final = os.fstat(leaf.fileno())
    at_name = os.stat(name, dir_fd=root, follow_symlinks=False)
    insist(same_file(first, final) and same_file(final, at_name))
    insist(len(value) == first.st_size)
    return value


def same_file(a, b):
    # Reading may update atime.
    return (a.st_dev, a.st_ino, a.st_mode, a.st_nlink, a.st_size, a.st_mtime_ns, a.st_ctime_ns) == (
        b.st_dev, b.st_ino, b.st_mode, b.st_nlink, b.st_size, b.st_mtime_ns, b.st_ctime_ns)


def object_pairs(pairs):
    result = {}
    for key, value in pairs:
        insist(key not in result)
        result[key] = value
    return result


def refuse_value(_):
    raise ReceiptError('unconfirmed')


def report(data):
    insist(data.endswith(b'\n') and data.count(b'\n') == 1)
    value = json.loads(data.decode('ascii'), object_pairs_hook=object_pairs,
                       parse_float=refuse_value, parse_constant=refuse_value)
    insist(type(value) is dict and window.json_line(value) == data)
    return value


def status(root):
    value = report(read_file(root, 'status', 256))
    insist(value.keys() == {'phase', 'reason'})
    phase, reason = value['phase'], value['reason']
    insist(type(phase) is str and phase in window.PHASES
           and type(reason) is str and reason in window.REASONS
           and (phase == 'finished') == (reason == 'success')
           and (reason not in window.REASON_PHASES or phase in window.REASON_PHASES[reason]))
    return phase, reason


def read_status(directory):
    try:
        root = open_directory(directory)
        try:
            return status(root)
        finally:
            os.close(root)
    except (OSError, ValueError, RecursionError, RuntimeError):
        return None


def stop_label(directory):
    """Give the viewer's bounded phase and reason without returning read bytes."""
    record = read_status(directory)
    return '-'.join(record) if record is not None else 'unconfirmed'


def viewer_stop(directory, code):
    """Consume only a supervisor exit in the closed viewer range."""
    if type(code) is not int or code != VIEWER_REFUSAL and code not in VIEWER_EXIT:
        return None
    record = read_status(directory)
    if code == VIEWER_REFUSAL:
        return '-'.join(record) if record and record[1] not in ('pending', 'success') else 'unconfirmed'
    phase = record[0] if record is not None else 'unconfirmed'
    return phase + '-' + VIEWER_EXIT[code]


def checked_report(value, product, size, method, reply):
    insist(value.keys() == CASE_FIELDS and value['schema'] == 'word-file-return-v1'
           and (value['product'], value['size'], value['method'], value['reply']) == (product, size, method, reply))
    insist(product == 'campaign' and reply in FOCUS and method in ('keyboard', 'pointer') and size in window.VIEWPORTS)
    outcome = visit.OUTCOMES[reply]
    width, height = window.VIEWPORTS[size]
    dark = size == 'compact'
    insist(value['outcome'] == outcome and value['dark'] is dark
           and type(value['zoomPercent']) is int and value['zoomPercent'] == (200 if dark else 100))
    viewport = value['viewport']
    insist(type(viewport) is dict and viewport.keys() == {'width', 'height'}
           and type(viewport['width']) is int and viewport['width'] == width
           and type(viewport['height']) is int and viewport['height'] == height)
    versions = value['versions']
    insist(type(versions) is dict and versions.keys() == {'gtk', 'webkit'})
    for field, major in (('gtk', '3'), ('webkit', '2')):
        insist(type(versions[field]) is str
               and re.fullmatch(major + r'\.(?:0|[1-9][0-9]{0,2})\.(?:0|[1-9][0-9]{0,2})', versions[field]) is not None)
    keys, pointers = value['keyCount'], value['pointerCount']
    insist(type(keys) is int and type(pointers) is int and pointers == (visit.POINTERS[reply] if method == 'pointer' else 0)
           and (13 if pointers else 15) <= keys <= window.MAX_INPUT - pointers)
    paths = value['pointerPaths']
    insist(type(paths) is list and len(paths) == pointers
           and all(type(path) is str and path in ('no-focus', 'opener-transfer') for path in paths))
    rows = value['frames']
    insist(valid_bridge(value['bridge'], reply))
    names = visit.FRAMES[reply]
    focus = FOCUS[reply]
    insist(type(rows) is list and len(rows) == len(names))
    for row, name, focused in zip(rows, names, focus, strict=True):
        insist(type(row) is dict and row.keys() == FRAME_FIELDS and row['name'] == name and row['focus'] == focused
               and row['focusWithin'] is True and row['focusUnobscured'] is True
               and type(row['scrollX']) is int and row['scrollX'] == 0
               and type(row['scrollY']) is int and 0 <= row['scrollY'] <= 100_000)
    return width, height


def read_case(directory, product, size, method, reply):
    """Return a strictly validated viewer report and the canonical release images."""
    insist(all(type(label) is str for label in (product, size, method, reply))
           and product == 'campaign' and reply in FOCUS and size in window.VIEWPORTS and method in ('keyboard', 'pointer'))
    try:
        root = open_directory(directory)
        try:
            original = os.fstat(root)
            insist(frozenset(os.listdir(root)) == files_for(reply) and status(root) == ('finished', 'success'))
            value = report(read_file(root, 'result.json', 8192))
            width, height = checked_report(value, product, size, method, reply)
            images = {}
            for name in visit.FRAMES[reply]:
                filename = name + '.png'
                data = read_file(root, filename, frames.MAX_FILE)
                clean = frames.clean(data, width, height)
                insist(clean == data)
                images[filename] = clean
            insist(frozenset(os.listdir(root)) == files_for(reply) and status(root) == ('finished', 'success')
                   and same_file(original, os.fstat(root))
                   and same_file(original, directory.stat(follow_symlinks=False)))
            return value, images
        finally:
            os.close(root)
    except (OSError, ValueError, RecursionError, RuntimeError):
        raise ReceiptError('unconfirmed') from None
