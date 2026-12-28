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
    all_names = visit.frame_names(product, scope)
    insist(type(rows) is list)
    names = all_names if complete else all_names[:len(rows)]
    insist(len(rows) == len(names))
    by_name = {}
    last = -1
    milestones = {'today':0, 'settings':1, 'first-row':2, 'second-row':2, 'setup':2, 'editor':3,
                  'discovery':3, 'cancel':3, 'restored':4, 'second-header':4, 'first-header':4, 'action':4, 'pending':5, 'answer':5,
                  'back':5 if scope in visit.ACTIVE else 4, 'returned':6 if scope in visit.ACTIVE else 5,
                  'reopened':7, 'final-back':7, 'finished-back':8}
    if scope == 'matched':
        milestones.update(instructions=5,start=5,checking=6,stop=6,stopping=7,cancelled=7,
                          back=7,returned=8,reopened=9,**{'final-back':9,'finished-back':10})
    elif scope == 'departure':
        milestones.update(instructions=2,start=2,checking=3,back=3,returned=4,reopened=5,
                          retiring=5,polling=5,retired=5,**{'final-back':5,'finished-back':6})
    for row, name in zip(rows, names, strict=True):
        focus = visit.FRAME_FOCUS[name]
        insist(type(row) is dict and row.keys() == FRAME_FIELDS and row['name'] == name and row['focus'] == focus
               and type(row['sha256']) is str and re.fullmatch('[a-f0-9]{64}', row['sha256']) is not None
               and window.valid_geometry(row['measurements'], appearance)
               and window.valid_measure(row['measurements'][focus])
               and visit.valid_frame_facts(row['facts'], name, product, scope)
               and (not row['facts']['proof'] or window.valid_measure(row['measurements']['description']))
               and (name not in ('pending','answer') or window.valid_measure(row['measurements']['status']))
               and type(row['layout']) is dict and all(type(flag) is bool for flag in row['layout'].values())
               and row['layout'] == window.layout(row['measurements'], focus))
        index = row['facts']['inputCount']
        facts = row['facts']
        measurements = row['measurements']
        insist(last <= index <= len(keys) and facts['callCount'] <= len(ledger['calls'])
               and sum(k['key'] not in visit.NAVIGATION for k in keys[:index]) == milestones[name]
               and (measurements['check'] is not None) is facts['proof']
               and all((measurements[field] is not None) is facts['proof'] for field in window.ROW_TEXT)
               and (measurements['status'] is not None) is (facts['proof'] and facts['messages'][1] != 'empty')
               and window.trial_evidence(name,measurements,facts,row['layout']))
        for control in visit.CONTROLS:
            insist((measurements[control] is None) is (facts['controls'][control] is None))
        if name in visit.HEADERS or name == 'instructions':
            notice = name == 'instructions'
            if not notice:
                insist(window.visible_context(measurements,focus,appearance,
                                              reading=any(k['key']=='Up' for k in keys[last:index])))
            insist(index > last and keys[index-1]['toBox'] == measurements[focus]['box'])
            reading = False
            header_top = measurements['trialNotice' if notice else visit.HEADERS[name]]['box'][1]
            begin = last
            if notice and scope == 'departure':
                insist(keys[last]['key'] == 'Return')
                begin += 1
            if notice and visit.pointer_count(product,scope,appearance):
                insist(keys[last]['key'] == 'shift+Tab')
                begin += 1
            insist(index > begin)
            for pos in range(begin,index):
                step = keys[pos]
                if step['key'] == 'Up':
                    reading = True
                    insist(pos > begin and step['before'] == [focus,facts['focused']]
                           and step['fromBox'] == keys[pos-1]['toBox']
                           and header_top < measurements[focus]['box'][1] - step['fromBox'][1])
                else:
                    insist(not reading and step['key'] == ('Tab' if notice else 'shift+Tab'))
        if name in ('start','checking','stop','stopping'):
            insist(index == last+1 and keys[last]['key'] == ('Tab' if name in ('start','stop') else 'Return'))
        if name in ('cancelled','polling','retired'):
            prior = by_name[{'cancelled':'stopping','polling':'retiring','retired':'polling'}[name]]
            insist(index == last and measurements[focus]['box'] == prior['measurements'][focus]['box']
                   and measurements['scroll'][4:] == prior['measurements']['scroll'][4:]
                   and [x[4:] for x in measurements[focus]['scroll']] ==
                       [x[4:] for x in prior['measurements'][focus]['scroll']])
        if name == 'retiring':
            insist(index > last and all(step['key']=='Tab' for step in keys[last:index]))
        if (name == 'back' and scope in visit.TRIAL) or (name == 'final-back' and scope == 'departure'):
            insist(index > last and all(step['key']=='shift+Tab' for step in keys[last:index]))
            if scope == 'matched':
                insist(keys[last]['after'] == ['start',facts['controls']['start']['id']])
        if name == 'action':
            insist(index > last and all(step['key'] == 'Tab' for step in keys[last:index]))
            if visit.pointer_count(product, scope, appearance):
                insist(visit.forward_owner(keys[index-1], by_name['restored']['facts']['controls']))
        if name in ('action','pending','answer'):
            insist(all(row['layout'].get(key) is True for key in ('actionWhole','clearSeparation','noHorizontalOverflow')))
            if name == 'action':
                insist(window.readable(measurements,'description') and row['layout'].get('descriptionWhole') and row['layout']['focusOutline'])
            else:
                insist(row['layout'].get('statusWhole') and measurements['status']['unobscured'])
        if index:
            insist(keys[index - 1]['after'] == [focus, facts['focused']])
        if index < len(keys):
            insist(keys[index]['before'] == [focus, facts['focused']]
                   and keys[index]['fromBox'] == measurements[focus]['box'])
        trigger = (name in ('today','settings','setup','cancel','action','start','stop','back','final-back')
                   or name == 'returned' and scope in (*visit.ACTIVE,'departure'))
        if trigger and (complete or index < len(keys)):
            insist(index < len(keys) and keys[index]['key'] not in visit.NAVIGATION)
        last = index
        by_name[name] = row
    insist(len({row['facts']['main'] for row in by_name.values()}) <= 1)
    seen = set()
    for group in (('first-row','second-row','setup'), ('editor','discovery','cancel'),
                  ('restored',*visit.HEADERS,'action','pending','answer',*visit.START,*visit.STOP,'back'),
                  ('reopened',*visit.RETIRE,'final-back')):
        observed = [by_name[k]['facts'] for k in group if k in by_name]
        if observed:
            first = observed[0]
            current = set(first['owners'] + [v['id'] for k,v in first['controls'].items()
                                             if v and k not in ('settings','instructions','start','stop')])
            if first['proof']:
                current.add(first['statusId'])
                current.update(first['contextIds'])
            insist(not current.intersection(seen))
            seen.update(current)
            for item in observed:
                insist(item['owners'] == first['owners'] and item['statusId'] == first['statusId']
                       and item['contextIds'] == first['contextIds']
                       and all((v and v['id']) == (item['controls'][k] and item['controls'][k]['id'])
                               for k,v in first['controls'].items() if k != 'stop'))
    if scope in visit.TRIAL:
        panels = {}
        stop = None
        for name,row in by_name.items():
            facts = row['facts']
            if not facts['trialIds']:
                continue
            remounted = name in ('reopened',*visit.RETIRE,'final-back')
            panel = facts['trialIds']+[facts['controls'][k]['id'] for k in ('instructions','start')]
            if remounted not in panels:
                insist(not seen.intersection(panel))
                seen.update(panel)
                panels[remounted] = panel
            insist(panel == panels[remounted])
            if facts['controls']['stop']:
                if stop is None:
                    stop = facts['controls']['stop']['id']
                    insist(stop not in seen)
                    seen.add(stop)
                insist(facts['controls']['stop']['id'] == stop)
        for index,event in enumerate(keys):
            owner = event['before'][0]
            if event['key'] != 'Return' or owner not in ('start','stop'):
                continue
            insist(owner in by_name and by_name[owner]['facts']['inputCount'] == index)
            if index+1 < len(keys):
                insist(('checking' if owner=='start' else 'cancelled') in by_name)
        if scope == 'departure' and 'status' in ledger['calls']:
            insist('retiring' in by_name and ('retired' in by_name or
                   len(keys) == by_name['retiring']['facts']['inputCount']))
    if all_names[-1] in by_name:
        insist(by_name[all_names[-1]]['facts']['inputCount'] == len(keys))
    # A primary activation can end a stopped prefix. No subsequent gesture
    # can count without a settled answer and the original restored Disconnect.
    for index, event in enumerate(keys):
        if event['key'] != 'primary':
            continue
        insist('action' in by_name and by_name['action']['facts']['inputCount'] == index)
        if index + 1 < len(keys):
            step = keys[index + 1]
            disconnect = by_name['restored']['facts']['controls']['firstDisconnect']
            insist('answer' in by_name and step['key'] == 'shift+Tab'
                   and step['before'] == event['after'] and step['after'] == ['firstDisconnect', disconnect['id']])
    # Apply the same correspondence to a stopped visit, up to its last frame.
    if 'pending' in by_name:
        a, h = by_name['action'], by_name['pending']
        index = a['facts']['inputCount']
        insist(index < len(keys) and h['facts']['inputCount'] == index + 1
               and visit.same_row(a['facts'],h['facts'])
               and keys[index]['before'] == ['check',a['facts']['focused']])
        if 'answer' in by_name:
            r = by_name['answer']
            insist(r['facts']['inputCount'] == index + 1 and visit.same_row(h['facts'],r['facts'])
                   and visit.answer_fits(h,r))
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
    insist(type(value) is dict and value.keys() == CASE_FIELDS and value['schema'] == 'saved-model-window-v1'
           and type(scope) is str and visit.allowed(product, scope, appearance)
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
           and visit.calls_match_inputs(ledger['calls'],ledger['keys'])
           and type(value['keyCount']) is int and value['keyCount'] == len(ledger['keys'])
           - visit.pointer_count(product, scope, appearance))
    by_name = checked_frames(value['frames'], ledger, product, appearance, scope, complete=True)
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
               and visit.valid_gestures(ledger['keys'], product, scope, appearance, complete=False)
               and visit.calls_match_inputs(ledger['calls'],ledger['keys']))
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
