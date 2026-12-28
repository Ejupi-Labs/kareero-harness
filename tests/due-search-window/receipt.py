"""Read the closed viewer outputs after independent process-tree retirement.

The viewer owns the in-window input, geometry and content observations. This
reader checks the exact report and image bytes. The caller owns source pins,
isolation, retirement and publication.
"""
import json
from hashlib import sha256
import os
from pathlib import Path
import re
import stat

import frames
import visit
import window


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


def files_for(scope):
    insist(type(scope) is str and scope in visit.SCOPES)
    return frozenset({'status', 'result.json', *(name + '.png' for name in visit.SCOPES[scope])})


CASE_FIELDS = frozenset({'schema', 'product', 'appearance', 'scope', 'outcome', 'viewport', 'dark', 'defaultFont',
                         'versions', 'inventory', 'served', 'frames', 'keyCount', 'ledger'})
FRAME_FIELDS = frozenset({'name', 'focus', 'measurements', 'layout', 'sha256'})


def required_context(name):
    if name in ('check-action', 'checking', 'checked', 'listing', 'candidate-entry', 'candidate-return', 'listing-return', 'back'):
        context = ('reviewQuery', 'disclosure', 'status', 'localNote', 'check')
        if name in ('check-action', 'checking'):
            return context
        return (*context, 'listing', 'savedListing', *window.candidate_context(name))
    if name in visit.CANDIDATES:
        return ('heading', 'status', *window.candidate_context(name))
    if name in ('authorization', 'destination', 'request-limits', 'decision', 'pending', 'settled'):
        return ('authorization', 'destination', 'requestLimits', 'limits', 'disclosure', 'reviewQuery', 'status')
    if name == 'history-run':
        return ('runOutcome', 'historyTitle')
    return ()


def confirm_local_answer(rows):
    by_name = {row['name']: row for row in rows}
    initial = by_name['check-action']['measurements']
    origin = initial['check']
    for name in ('check-action', 'checking', 'checked'):
        frame = by_name[name]
        data = frame['measurements']
        target = data['check']
        # The result list can make the document longer. Neither its reading
        # position nor the action that received the gesture may change.
        insist(data['scroll'][-2:] == initial['scroll'][-2:]
               and [s[-2:] for s in target['scroll']] == [s[-2:] for s in origin['scroll']]
               and all(target[k] == origin[k] for k in ('box', 'lines', 'clip'))
               and all(frame['layout'][k] for k in ('actionWhole', 'localNoteWhole', 'clearSeparation',
                                                    'noHorizontalOverflow')))
        if name != 'check-action':
            status = data['status']
            insist(frame['layout']['statusWhole'] and status['unobscured'])
            x, y, right, bottom = target['box']
            edge = max(0, sum(target['outline']))
            a, b, c, d = status['box']
            insist(right + edge <= a or c <= x - edge or bottom + edge <= b or d <= y - edge)


def checked_report(value, product, appearance, scope):
    insist(value.keys() == CASE_FIELDS and value['schema'] == 'due-search-window-v1'
           and type(scope) is str and scope == product and scope in visit.SCOPES
           and (value['product'], value['appearance'], value['scope']) == (product, appearance, scope)
           and value['outcome'] == 'observed' and value['dark'] is (appearance == 'doubled-dark')
           and type(value['defaultFont']) is int and value['defaultFont'] == visit.FONTS[appearance])
    width, height = window.SIZES[appearance]
    viewport = value['viewport']
    insist(type(viewport) is dict and viewport.keys() == {'width', 'height'}
           and type(viewport['width']) is int and viewport['width'] == width
           and type(viewport['height']) is int and viewport['height'] == height)
    versions = value['versions']
    insist(type(versions) is dict and versions.keys() == {'gtk', 'webkit'})
    for field, major in (('gtk', '3'), ('webkit', '2')):
        insist(type(versions[field]) is str
               and re.fullmatch(major + r'\.(?:0|[1-9][0-9]{0,2})\.(?:0|[1-9][0-9]{0,2})', versions[field]) is not None)
    expected = window.SUBJECTS[product][2]
    inventory, served = value['inventory'], value['served']
    insist(type(inventory) is dict and inventory == expected
           and type(served) is dict and 'index.html' in served
           and any(name.endswith('.js') for name in served) and any(name.endswith('.css') for name in served)
           and all(name in expected and digest == expected[name] for name, digest in served.items()))
    ledger = value['ledger']
    insist(type(ledger) is dict and ledger.keys() == {'calls', 'keys', 'focusIds'}
           and visit.valid_ledger(ledger, scope, appearance) and type(ledger['keys']) is list
           and type(value['keyCount']) is int and value['keyCount'] == len(ledger['keys'])
           - (1 if scope == 'changed' and appearance == 'doubled-dark' else 0))
    rows = value['frames']
    names = visit.SCOPES[scope]
    insist(type(rows) is list and len(rows) == len(names))
    pending = None
    for row, name in zip(rows, names, strict=True):
        focus = visit.FOCUS[scope][name]
        insist(type(row) is dict and row.keys() == FRAME_FIELDS and row['name'] == name and row['focus'] == focus
               and type(row['sha256']) is str and re.fullmatch('[a-f0-9]{64}', row['sha256']) is not None
               and window.valid_geometry(row['measurements'], appearance)
               and all(row['measurements'][label] is not None for label in required_context(name))
               and type(row['layout']) is dict and all(type(flag) is bool for flag in row['layout'].values())
               and row['layout'] == window.layout(row['measurements'], focus))
        insist(window.candidate_evidence(name, row['measurements'], row['layout'], pending) is None)
        if name == 'candidate-pending':
            pending = row['measurements']
    if scope == 'changed':
        confirm_local_answer(rows)
    return width, height


def read_case(directory, product, appearance, scope):
    """Return one verified observation and the canonical release images."""
    insist(type(product) is str and product in window.SUBJECTS
           and type(appearance) is str and appearance in visit.FONTS
           and type(scope) is str and scope == product and scope in visit.SCOPES)
    files = files_for(scope)
    try:
        root = open_directory(directory)
        try:
            original = os.fstat(root)
            insist(frozenset(os.listdir(root)) == files and status(root) == ('finished', 'success'))
            value = report(read_file(root, 'result.json', 524288))
            width, height = checked_report(value, product, appearance, scope)
            images = {}
            for record in value['frames']:
                filename = record['name'] + '.png'
                data = read_file(root, filename, frames.MAX_FILE)
                clean = frames.clean(data, width, height)
                insist(clean == data and sha256(data).hexdigest() == record['sha256'])
                images[filename] = clean
            insist(frozenset(os.listdir(root)) == files and status(root) == ('finished', 'success')
                   and same_file(original, os.fstat(root))
                   and same_file(original, directory.stat(follow_symlinks=False)))
            return value, images
        finally:
            os.close(root)
    except (OSError, ValueError, RecursionError, RuntimeError, TypeError, KeyError):
        raise ReceiptError('unconfirmed') from None
