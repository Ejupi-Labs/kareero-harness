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


def files_for(product):
    return frozenset({'status', 'result.json', *(name + '.png' for name in visit.frames_for(product))})


FILES = files_for('changed')
CASE_FIELDS = frozenset({'schema', 'product', 'size', 'method', 'reply', 'outcome', 'viewport', 'dark',
                         'zoomPercent', 'versions', 'frames', 'keyCount', 'pointerCount', 'pointerPaths'})
FRAME_FIELDS = frozenset({'name', 'focus', 'focusWithin', 'focusUnobscured', 'scrollX', 'scrollY'})
OUTCOME = {
    ('original', 'same'): 'original-unchanged-selected',
    ('original', 'changed'): 'original-changed-selected',
    ('changed', 'same'): 'unchanged-selected',
    ('changed', 'changed'): 'changed-refused',
}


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
    insist(value.keys() == CASE_FIELDS and value['schema'] == 'browser-choice-return-v1'
           and (value['product'], value['size'], value['method'], value['reply']) == (product, size, method, reply))
    outcome = OUTCOME[product, reply]
    width, height = window.VIEWPORTS[size]
    dark = size == 'compact'
    insist(value['outcome'] == outcome and value['dark'] is dark
           and type(value['zoomPercent']) is int and value['zoomPercent'] == (125 if dark else 100))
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
    insist(type(keys) is int and type(pointers) is int and pointers == (2 if method == 'pointer' else 0)
           and (13 if pointers else 15) <= keys <= window.MAX_INPUT - pointers)
    paths = value['pointerPaths']
    insist(type(paths) is list and len(paths) == pointers
           and all(type(path) is str and path in ('no-focus', 'opener-transfer') for path in paths))
    rows = value['frames']
    return_focus = 'open-connections' if product == 'original' else 'workspace-settings'
    documents = ('cover-letter-heading',) if product == 'original' else ('cv-heading', 'cover-letter-heading')
    focus = ('resume-packet', 'saved-version-one', *documents, 'saved-version-two', *documents, return_focus,
             'check-session' if outcome == 'changed-refused' else 'resume-packet', return_focus)
    insist(type(rows) is list and len(rows) == len(visit.frames_for(product)))
    for row, name, focused in zip(rows, visit.frames_for(product), focus, strict=True):
        insist(type(row) is dict and row.keys() == FRAME_FIELDS and row['name'] == name and row['focus'] == focused
               and row['focusWithin'] is True and row['focusUnobscured'] is True
               and all(type(row[key]) is int and 0 <= row[key] <= 100_000 for key in ('scrollX', 'scrollY')))
    return width, height


def read_case(directory, product, size, method, reply):
    """Return a strictly validated viewer report and the canonical release images."""
    insist(all(type(label) is str for label in (product, size, method, reply))
           and (product, reply) in OUTCOME and size in window.VIEWPORTS and method in ('keyboard', 'pointer'))
    try:
        root = open_directory(directory)
        try:
            original = os.fstat(root)
            insist(frozenset(os.listdir(root)) == files_for(product) and status(root) == ('finished', 'success'))
            value = report(read_file(root, 'result.json', 8192))
            width, height = checked_report(value, product, size, method, reply)
            images = {}
            for name in visit.frames_for(product):
                filename = name + '.png'
                data = read_file(root, filename, frames.MAX_FILE)
                clean = frames.clean(data, width, height)
                insist(clean == data)
                images[filename] = clean
            insist(frozenset(os.listdir(root)) == files_for(product) and status(root) == ('finished', 'success')
                   and same_file(original, os.fstat(root))
                   and same_file(original, directory.stat(follow_symlinks=False)))
            return value, images
        finally:
            os.close(root)
    except (OSError, ValueError, RecursionError, RuntimeError):
        raise ReceiptError('unconfirmed') from None
