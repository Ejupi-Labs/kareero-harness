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


def files_for(product, scope):
    insist(type(product) is str and product in visit.PRODUCTS
           and type(scope) is str and scope in visit.SOURCES)
    return frozenset({'status', 'result.json', *(name + '.png' for name in visit.frame_names(product, scope))})


CASE_FIELDS = frozenset({'schema', 'product', 'appearance', 'scope', 'outcome', 'viewport', 'dark', 'defaultFont',
                         'versions', 'inventory', 'served', 'requests', 'frames', 'keyCount', 'ledger'})
FRAME_FIELDS = frozenset({'name', 'focus', 'measurements', 'layout', 'sha256', 'facts'})


def checked_frames(rows, ledger, product, appearance, scope, *, complete):
    keys = ledger['keys']
    insist(len(ledger['calls']) <= visit.call_limit(keys, scope))
    for key in keys:
        if key['key'] == 'space':
            sample = key['fact']['sample']
            insist(window.valid_measure(sample) and window.consistent_probes(key['before'][0], sample)
                   and sample['box'] == key['fromBox'] and sample['unobscured']
                   and all(window.inside(box, sample['clip']) for box in [sample['box'], *sample['lines']]))
    all_names = visit.frame_names(product, scope)
    insist(type(rows) is list)
    names = all_names if complete else all_names[:len(rows)]
    insist(len(rows) == len(names))
    by_name = {}
    last = -1
    actions = visit.expected_actions(product, scope, appearance)
    first_selection = actions.index(('space', 'first')) + 1
    after_kind = actions.index(('Home', 'kind')) + 1
    milestones = {'today': 0, 'role': after_kind - 3, 'adopted': after_kind - 2,
                  'choices': after_kind, 'unavailable': after_kind, 'fact-required': first_selection - 1,
                  'selected': first_selection, 'action': first_selection, 'checking': first_selection + 1,
                  'adjust': first_selection + 1, 'corrected': first_selection + 3, 'retry-action': first_selection + 3,
                  'retry-checking': first_selection + 4, 'checked': len(actions) - 3,
                  'changed': len(actions) - 1, 'returned': len(actions)}
    for row, name in zip(rows, names, strict=True):
        focus = visit.FRAME_FOCUS[name]
        insist(type(row) is dict and row.keys() == FRAME_FIELDS and row['name'] == name and row['focus'] == focus
               and type(row['sha256']) is str and re.fullmatch('[a-f0-9]{64}', row['sha256']) is not None
               and window.valid_geometry(row['measurements'], appearance)
               and window.valid_measure(row['measurements'][focus])
               and visit.valid_frame_facts(row['facts'], name, product, scope)
               and (not row['facts']['description'] or window.valid_measure(row['measurements']['description']))
               and (row['facts']['status'] in (None, 'ready') or window.valid_measure(row['measurements']['status']))
               and type(row['layout']) is dict and all(type(flag) is bool for flag in row['layout'].values())
               and row['layout'] == window.layout(row['measurements'], focus))
        index = row['facts']['inputCount']
        facts = row['facts']
        measurements = row['measurements']
        insist(last <= index <= len(keys) and facts['callCount'] <= len(ledger['calls'])
               and facts['callCount'] == visit.call_limit(keys[:index], scope)
               and sum(k['key'] not in ('Tab', 'shift+Tab') for k in keys[:index]) == milestones[name]
               and (measurements['check'] is not None) is facts['description']
               and (measurements['description'] is not None) is facts['description']
               and (measurements['status'] is not None) is (facts['status'] not in (None, 'ready')))
        insist(window.check_issue(name, measurements, appearance) is None)
        if name in ('checked', 'adjust'):
            held = by_name['retry-checking' if name == 'checked' and scope == 'panta' else 'checking']
            insist(held['sha256'] != row['sha256'] and visit.mirrored_position(held, row))
        if facts['letter']:
            insist(all(measurements[key] is not None for key in ('language', 'kind', 'first', 'second', 'review', 'back')))
        if name == 'changed':
            insist(index >= 2 and keys[index - 2]['key'] == 'End' and keys[index - 1]['key'] == 'BackSpace'
                   and keys[index - 2]['edit'][1] == keys[index - 1]['edit'][0]
                   and keys[index - 2]['edit'][1][0] == by_name['checked']['facts']['language']
                   and keys[index - 1]['edit'][1][0] == facts['language'])
        if index:
            insist(keys[index - 1]['after'] == [focus, facts['focused']])
        if index < len(keys):
            insist(keys[index]['before'] == [focus, facts['focused']]
                   and keys[index]['fromBox'] == measurements[focus]['box'])
        if name in ('today', 'role', 'adopted', 'action', 'retry-action') and (complete or index < len(keys)):
            insist(index < len(keys) and keys[index]['key'] not in ('Tab', 'shift+Tab'))
        last = index
        by_name[name] = row
    insist(len({row['facts']['main'] for row in by_name.values()}) <= 1)
    if 'returned' in by_name:
        insist(by_name['returned']['facts']['inputCount'] == len(keys))
    if product == 'current':
        sequences = [('action', 'checking', 'adjust' if scope == 'panta' else 'checked')]
        if scope == 'panta':
            sequences.append(('retry-action', 'retry-checking', 'checked'))
        activated = [i for i, key in enumerate(keys) if key['key'] in ('primary', 'Return')
                     and key['before'][0] == 'check']
        for number, (action, held, result) in enumerate(sequences):
            if number >= len(activated):
                insist(held not in by_name and result not in by_name)
                continue
            insist(action in by_name)
            a = by_name[action]
            index = activated[number]
            event = keys[index]
            insist(index == a['facts']['inputCount'] and event['before'] == ['check', a['facts']['focused']])
            if event['key'] == 'primary':
                review = a['facts']['reviewId']
                prior = by_name['selected' if number == 0 else 'corrected']['facts']
                insist(review == prior['reviewId'] and a['facts']['form'] == prior['form'])
                if index + 1 < len(keys):
                    step = keys[index + 1]
                    insist(result in by_name and step['key'] == 'shift+Tab'
                           and step['before'] == event['after'] and step['after'] == ['review', review])
                left, top, right, bottom = a['measurements']['check']['box']
                insist(event['point'] == [(left + right) // 128, (top + bottom) // 128]
                       and all(a['layout'].get(flag) is True for flag in
                               ('actionWhole', 'focusOutline', 'descriptionWhole',
                                'noHorizontalOverflow', 'clearSeparation')))
            # An interrupted activation may have no image yet. No subsequent
            # gesture is legal until the answer has been fully proved.
            if result not in by_name:
                insist(len(keys) == index + 1)
            for name in (held, result):
                if name not in by_name:
                    continue
                row = by_name[name]
                insist(row['facts']['inputCount'] == index + 1
                       and row['facts']['callCount'] == a['facts']['callCount'] + 1
                       and ledger['calls'][a['facts']['callCount']] == visit.REVIEW
                       and all(row['facts'][field] == a['facts'][field] for field in
                               ('focused', 'statusId', 'form', 'descriptionId', 'reviewId', 'selected', 'language'))
                       and event['toBox'] == row['measurements']['check']['box'])
        if 'changed' in by_name:
            insist(by_name['changed']['facts']['statusId'] != by_name['checked']['facts']['statusId'])
    return by_name


def checked_assets(value, product):
    expected = window.SUBJECTS[product][2]
    inventory, served = value['inventory'], value['served']
    insist(type(inventory) is dict and inventory == expected
           and type(served) is dict and 'index.html' in served
           and any(name.endswith('.js') for name in served) and any(name.endswith('.css') for name in served)
           and all(name in expected and digest == expected[name] for name, digest in served.items()))
    requests = value['requests']
    insist(type(requests) is list and 1 <= len(requests) <= 32 and requests[0] == 'index.html'
           and requests.count('index.html') == 1 and all(type(name) is str for name in requests)
           and set(requests) == set(served))


def checked_report(value, product, appearance, scope):
    insist(type(value) is dict and value.keys() == CASE_FIELDS and value['schema'] == 'letter-source-window-v1'
           and type(scope) is str and scope in visit.SOURCES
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
    checked_assets(value, product)
    ledger = value['ledger']
    insist(type(ledger) is dict and ledger.keys() == {'calls', 'keys'}
           and visit.valid_calls(ledger['calls'], product, scope, complete=True)
           and visit.valid_gestures(ledger['keys'], product, scope, appearance)
           and type(value['keyCount']) is int and value['keyCount'] == len(ledger['keys'])
           - visit.pointer_count(product, scope, appearance))
    checked_frames(value['frames'], ledger, product, appearance, scope, complete=True)
    return width, height


def read_case(directory, product, appearance, scope):
    """Return one verified observation and the canonical release images."""
    insist(type(product) is str and product in window.SUBJECTS
           and type(appearance) is str and appearance in visit.FONTS
           and type(scope) is str and scope in visit.SOURCES)
    files = files_for(product, scope)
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


def read_partial(directory, product, appearance, scope):
    """Validate a stopped prefix from a retired observer. Never upgrade it to observed."""
    root = open_directory(directory)
    try:
        original = os.fstat(root)
        phase, reason = status(root)
        insist(reason not in ('success', 'pending'))
        value = report(read_file(root, 'partial.json', 524288))
        insist(type(value) is dict and value.keys() == {'phase', 'reason', 'frames', 'ledger', 'inventory',
                                                       'requests', 'served', 'product', 'appearance', 'scope'}
               and (value['product'], value['appearance'], value['scope']) == (product, appearance, scope)
               and (value['phase'], value['reason']) == (phase, reason) and value['frames'])
        checked_assets(value, product)
        ledger = value['ledger']
        insist(type(ledger) is dict and ledger.keys() == {'calls', 'keys'}
               and visit.valid_calls(ledger['calls'], product, scope, complete=False)
               and visit.valid_gestures(ledger['keys'], product, scope, appearance, complete=False))
        rows = checked_frames(value['frames'], ledger, product, appearance, scope, complete=False)
        files = {'partial.json', 'status', *(name + '.png' for name in rows)}
        insist(frozenset(os.listdir(root)) == files)
        width, height = window.SIZES[appearance]
        images = {}
        for name, row in rows.items():
            filename = name + '.png'
            data = read_file(root, filename, frames.MAX_FILE)
            insist(data == frames.clean(data, width, height) and sha256(data).hexdigest() == row['sha256'])
            images[filename] = data
        insist(frozenset(os.listdir(root)) == files and status(root) == (phase, reason)
               and same_file(original, os.fstat(root)) and same_file(original, directory.stat(follow_symlinks=False)))
        return value, images
    finally:
        os.close(root)
