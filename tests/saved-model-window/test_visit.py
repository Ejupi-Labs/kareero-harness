"""Inert gesture, identity and retirement constraints for the hosted reader."""
from copy import deepcopy
from itertools import product
import unittest
from hashlib import sha256
import io
from pathlib import Path
import tempfile
from PIL import Image

import frames
from unittest.mock import patch

import compare
import receipt
from test_window import geometry, measurement
import visit
import window


def edge(kind, key, code, number, owner, shift=False):
    item = {'kind': kind, 'trusted': True, 'owner': owner[0], 'identity': owner[1],
            'key': key, 'code': code, 'keyCode': number, 'shift': shift, 'control': False,
            'alt': False, 'meta': False, 'altGraph': False, 'repeat': False, 'composing': False,
            'focused': True, 'observedAt': 10, 'detail': 0}
    if not kind.startswith('key'):
        item.update(controlFocus=True, button=0, buttons=int(kind == 'mousedown'), clientX=115, clientY=93)
    return item


def gesture(key, before, after):
    point = None
    if key == 'primary':
        events = [edge(kind, None, '', None, before) for kind in ('mousedown', 'mouseup', 'click')]
        for item in events:
            item['detail'] = 1
        point = [115, 93]
    elif key == 'shift+Tab':
        events = [edge('keydown', 'shift', 'ShiftLeft', 16, before, True),
                  edge('keydown', 'unidentified', 'Tab', 9, before, True),
                  edge('keyup', 'unidentified', 'Tab', 9, after, True),
                  edge('keyup', 'shift', 'ShiftLeft', 16, after)]
    else:
        logical, code, number = visit.KEYBOARD_EDGES[key]
        shifted = key.startswith('shift+')
        events = [edge('keydown', logical, code, number, before, shifted),
                  edge('keyup', logical, code, number, after, shifted)]
        if shifted:
            events = [edge('keydown', 'shift', 'ShiftLeft', 16, before, True), *events,
                      edge('keyup', 'shift', 'ShiftLeft', 16, after)]
        if key == 'Return':
            events.insert(1, edge('click', None, '', None, before))
    return {'key': key, 'before': before, 'after': after, 'start': 10, 'end': 10,
            'fromBox': [16000,5000,23000,7000] if before[0]=='stop' else [1800,5000,13000,7000],
            'toBox': [16000,5000,23000,7000] if after[0]=='stop' else [1800,5000,13000,7000],
            'point': point, 'native': key.startswith('shift+'), 'events': events}


def observation(subject='current', scope='matched', appearance='light'):
    width,height = window.SIZES[appearance]
    ledger = {'keys':[], 'calls':visit.commands(scope)}
    rows = []
    active = ['other', 1]
    actions = visit.expected_actions(subject,scope,appearance)
    index = 0

    def send(key, target):
        nonlocal active
        ledger['keys'].append(gesture(key,active,target))
        active = target

    for name in visit.frame_names(subject,scope):
        focus = visit.FRAME_FOCUS[name]
        expect = visit.expected_facts(name,scope)
        stage = (0 if name == 'today' else 1 if name == 'settings' else
                 2 if name in ('first-row','second-row','setup') else 3 if expect['setup'] else
                 5 if name == 'returned' else 6 if name in ('reopened',*visit.RETIRE,'final-back') else
                 7 if name == 'finished-back' else 4)
        offset = 100 * (stage + 1)
        controls = dict.fromkeys(visit.CONTROLS)
        required = ['settings','heading']
        if expect['route']=='connections': required += ['back','setup']
        if expect['rows']: required += ['firstDisconnect','secondDisconnect']
        if expect['setup']: required += ['port','find','cancel']
        if expect['proof']: required += ['first','check']
        if expect['route']=='settings': required += ['connections']
        data = geometry(appearance,focus)
        for i,k in enumerate(required):
            controls[k] = {'id': offset+i, 'disabled':False,'held':expect['pending'] and k in ('check','first')}
            data[k] = data[k] or measurement([1800,5000,13000,7000],data[focus]['clip'],edge=False)
        trial = expect['trial']
        trial_ids = []
        if trial != 'none':
            base = 920 if stage == 6 else 900
            trial_ids = list(range(base,base+4))
            clip = data[focus]['clip']
            data['trialHeading'] = measurement([1800,100,23000,1500],clip,edge=False)
            data['trialNotice'] = measurement([1800,1800,23000,4000],clip,edge=False)
            if trial != 'ready':
                data['trialStatus'] = measurement([1800,8000,23000,9900],clip,edge=False)
            for i,key in enumerate(('instructions','start','stop')):
                if key=='stop' and not (name in ('checking',*visit.STOP) or name=='back' and scope=='departure'):
                    continue
                held = (key=='start' and trial not in ('ready','cancelled')
                        or key=='stop' and trial != 'checking')
                controls[key] = {'id':base+4+i,'disabled':False,'held':held}
                box = [16000,5000,23000,7000] if key=='stop' else [1800,5000,13000,7000]
                data[key] = measurement(box,clip,edge=focus==key)
        if expect['proof']:
            for field,endpoint,notice in visit.CONTEXT.values():
                header = data[field] = measurement([1800,500,23000,1500],data[focus]['clip'],edge=False)
                header.update(lines=[[1800,500,10000,1500],[14000,500,22500,1500]],lineHits=[True,True])
                data[endpoint] = measurement([1800,1600,23000,2600],data[focus]['clip'],edge=False)
                data[notice] = measurement([1800,2700,23000,3900],data[focus]['clip'],edge=False)
            if expect['messages'][1]!='empty':
                data['status'] = measurement([1800,10000,13000,13000],data[focus]['clip'],edge=False)
        if name == 'action' and visit.pointer_count(subject, scope, appearance):
            send('Tab', ['firstDisconnect', controls['firstDisconnect']['id']])
        if name == ('instructions' if scope=='matched' else 'back') and visit.pointer_count(subject, scope, appearance):
            send('shift+Tab', ['firstDisconnect', controls['firstDisconnect']['id']])
            ledger['keys'][-1]['returnProof'] = dict(mouse=True, tab=False, path='direct', moved=True)
        target = [focus,controls[focus]['id']]
        if name == 'back' and scope=='matched':
            send('shift+Tab',['start',controls['start']['id']])
        if active != target:
            reverse = name in (*visit.HEADERS,'back') or name=='final-back' and scope=='departure'
            send('shift+Tab' if reverse else 'Tab',target)
        facts = {**expect,'main':55,'focused':target[1],'owners':[offset+20,offset+21] if expect['rows'] else [],
                 'trialIds':trial_ids,
                 'contextIds':list(range(offset+23,offset+29)) if expect['proof'] else [],
                 'statusId':offset+22 if expect['proof'] else 0,'inputCount':len(ledger['keys']),'controls':controls}
        rows.append({'name':name,'measurements':data,'facts':facts,'layout':window.layout(data,focus),
                     'focus':focus,'sha256':'a'*64})
        if name in ('today','settings','setup','cancel','action','start','stop','back','final-back') or (
                name=='returned' and scope in (*visit.ACTIVE,'departure')):
            key,role = actions[index]
            assert role == focus
            index += 1
            if name in ('back','final-back'):
                target = ['connections',offset+102]
            send(key,target)
    inventory = window.SUBJECTS[subject][2]
    return {'schema':'saved-model-window-v1','product':subject,'scope':scope,'appearance':appearance,
            'viewport':{'width':width,'height':height},'dark':appearance!='light','defaultFont':visit.FONTS[appearance],
            'versions':{'gtk':'3.24.0','webkit':'2.52.0'},'outcome':'observed','frames':rows,'ledger':ledger,
            'keyCount':len(ledger['keys'])-visit.pointer_count(subject,scope,appearance),
            'inventory':inventory,'served':inventory,'requests':list(inventory)}


class VisitTests(unittest.TestCase):
    def setUp(self):
        names = ['index.html','assets/index-aaaaaaaa.js','assets/index-bbbbbbbb.css',
                 'assets/kareero-mark-cccccccc.png','assets/vortex-dddddddd.png','assets/vortex-static-eeeeeeee.png']
        inventories = {k:(r,t,dict.fromkeys(names,str(i)*64)) for i,(k,(r,t,_)) in enumerate(window.SUBJECTS.items())}
        mock = patch.dict(window.SUBJECTS,inventories)
        mock.start()
        self.addCleanup(mock.stop)

    def test_exact_matrix_and_closed_observations(self):
        n = 0
        for subject,scope,appearance in product(visit.PRODUCTS,visit.SOURCES,visit.FONTS):
            if visit.allowed(subject,scope,appearance):
                value = observation(subject,scope,appearance)
                self.assertEqual(receipt.checked_report(value,subject,appearance,scope),window.SIZES[appearance])
                n += 1
        self.assertEqual(n,9)

    def test_departure_pairs_the_same_physical_boundaries_or_stops_at_the_first_mismatch(self):
        import time
        from unittest.mock import Mock

        for appearance in visit.FONTS:
            for fault, sent in ((None, 4), ('short', 0), ('order', 0), ('changed', 1), ('lost', 1),
                                ('early-stop', 1), ('bad-trace', 2), ('release', 4), ('post-order', 4),
                                ('post-state', 4), ('post-time', 4), ('final', 4)):
                with self.subTest(appearance=appearance, fault=fault):
                    ui = object.__new__(window.Window)
                    ui.appearance, ui.step, ui.keys = appearance, 'back', 0
                    ui.deadline = time.monotonic() + 42
                    ui.owner, ui.xdo, ui.pump_after_input = Mock(), Mock(), Mock()
                    journey = visit.Journey(ui, 'current', 'departure')
                    proof = observation(scope='departure', appearance=appearance)
                    facts = next(frame['facts'] for frame in proof['frames'] if frame['name'] == 'checking')
                    index = facts['inputCount']
                    journey.gestures = proof['ledger']['keys'][:index]
                    journey.calls = proof['ledger']['calls'][:facts['callCount']]
                    journey.offset = offset = sum(len(row['events']) for row in journey.gestures)
                    row = proof['ledger']['keys'][index]
                    before = {name: facts[name] for name in (*visit.FIELDS, 'controls')}
                    before.update(document=True, failed=False, calls=journey.calls, focus='start', bounds=row['fromBox'])
                    inspect, trace = 'window.modelVisit?.inspect()', f'window.modelVisit.trace({offset})'
                    reads = []

                    def observe(expression):
                        released = len(reads) == 5
                        expected = (trace, inspect) if released else (inspect, trace)
                        self.assertEqual(expression, '[' + ', '.join(expected) + ']')
                        reads.append(expression)
                        n = ui.xdo.call_count
                        state = deepcopy(before)
                        if n >= 2:
                            state['focus'], state['focused'] = row['after']
                        events = {'events': deepcopy(row['events'][:n]), 'count': offset + n,
                                  'observedAt': 10, 'failed': False}
                        if fault == 'short': return [state]
                        if fault == 'order': return [events, state]
                        if fault == 'changed' and n == 1: state['trialIds'][1] += 1
                        if fault == 'lost' and n == 1: state['document'] = False
                        if fault == 'early-stop' and n == 1: state['calls'].append('stop')
                        if fault == 'bad-trace' and n == 2: del events['count']
                        if released:
                            if fault == 'post-order': return [state, events]
                            if fault == 'post-state': state['focused'] += 1
                            if fault == 'post-time': events['observedAt'] = 9
                            return [events, state]
                        if fault == 'final' and len(reads) == 7: state['calls'].append('stop')
                        return [state, events]

                    ui.read = observe
                    with patch.object(visit, 'native_release', return_value='keys' if fault == 'release' else 'released') as release:
                        if fault:
                            with self.assertRaises(window.Refused):
                                journey.send('shift+Tab', before)
                            self.assertEqual(journey.offset, offset)
                            self.assertEqual(len(journey.gestures), index)
                        else:
                            journey.send('shift+Tab', before)
                            self.assertEqual(journey.gestures[-1], row)
                            self.assertEqual(len(reads), 7)
                        self.assertEqual(release.call_count, int(sent == 4))
                    self.assertEqual(ui.xdo.call_count, sent)

    def test_trial_and_retirement_require_the_same_visible_owner_and_one_bounded_reply(self):
        for scope in visit.TRIAL:
            case = observation('current',scope,'doubled-dark')
            for change in ('panel','focus','notice','clipped','early','reply','repeat','remount','revived','unheld'):
                with self.subTest(scope=scope,change=change):
                    attempt = deepcopy(case)
                    rows = {r['name']:r for r in attempt['frames']}
                    reply = rows['cancelled' if scope=='matched' else 'retired']
                    pending = rows['stopping' if scope=='matched' else 'polling']
                    if change=='panel': rows['checking']['facts']['trialIds'][0] += 100
                    if change=='focus': reply['facts']['focused'] += 1
                    if change=='notice': rows['instructions']['measurements']['trialNotice']['lineHits'][0] = False
                    if change=='clipped':
                        pending['measurements']['trialStatus']['clip'] = [0,0,32000,9000]
                        pending['layout'] = window.layout(pending['measurements'],pending['focus'])
                    if change=='early': pending['facts']['callCount'] -= 1
                    if change=='reply': reply['facts']['inputCount'] += 1
                    if change=='repeat': attempt['ledger']['calls'].append('stop')
                    if change=='remount': rows['reopened']['facts']['trialIds'] = rows['start']['facts']['trialIds']
                    if change=='revived': reply['facts']['trial'] = 'checking'
                    if change=='unheld': pending['facts']['controls'][pending['focus']]['held'] = False
                    with self.assertRaises(receipt.ReceiptError):
                        receipt.checked_report(attempt,'current','doubled-dark',scope)

    def test_cancelled_stop_disappears_only_after_reverse_focus_on_the_same_start(self):
        before = next(row['facts'] for row in observation()['frames'] if row['name']=='cancelled')
        before['focus'] = 'stop'
        after = deepcopy(before)
        after.update(focus='start',focused=before['controls']['start']['id'])
        self.assertFalse(visit.shifted_state(before,after,'shift+Tab',2))
        after['controls']['stop'] = None
        self.assertFalse(visit.shifted_state(before,after,'shift+Tab',1))
        self.assertTrue(visit.shifted_state(before,after,'shift+Tab',2))
        after['focused'] += 1
        self.assertFalse(visit.shifted_state(before,after,'shift+Tab',2))

    def test_visit_only_stop_and_one_status_have_separate_input_bounds(self):
        case = observation(scope='departure')
        calls,keys = (case['ledger'][k] for k in ('calls','keys'))
        rows = {r['name']:r['facts']['inputCount'] for r in case['frames']}
        self.assertFalse(visit.calls_match_inputs(calls[:6],keys[:rows['back']]))
        self.assertTrue(visit.calls_match_inputs(calls[:6],keys[:rows['returned']]))
        self.assertFalse(visit.calls_match_inputs(calls,keys[:rows['reopened']]))
        self.assertTrue(visit.calls_match_inputs(calls,keys[:rows['polling']]))
        self.assertFalse(visit.calls_match_inputs([*calls,'status'],keys))

    def test_reject_crossed_incomplete_moved_or_hidden(self):
        value = observation()
        for change in ('owner','generation','crossed','misplaced','early','late','hidden','focus','extra','missing',
                       'movement','reused','keys','reply','identity','lost-focus','mismatch','back','status'):
            with self.subTest(change=change):
                attempt = deepcopy(value)
                rows = {row['name']:row for row in attempt['frames']}
                answer = rows['answer']
                facts = answer['facts']
                actions = attempt['ledger']['keys']
                if change=='owner': facts['owners'].reverse()
                if change=='generation': facts['controls']['check']['id'] += 1
                if change=='crossed': facts['messages'] = ['empty','stale']
                if change=='misplaced': facts['messages'].reverse()
                if change=='early': rows['action']['facts']['callCount'] += 1
                if change=='late': rows['returned']['facts']['messages'] = ['empty','matched']
                if change=='hidden':
                    answer['measurements']['status']['clip'][3] = 9000
                    answer['layout'] = window.layout(answer['measurements'],'check')
                if change=='focus': facts['focused'] = 1
                if change=='extra': attempt['ledger']['calls'].append(visit.COMMAND)
                if change=='missing': attempt['frames'].pop()
                if change=='movement': answer['measurements']['scroll'][5] += 64
                if change=='reused': rows['reopened']['facts']['owners'] = facts['owners']
                if change=='keys': actions.append(actions[-1])
                if change=='reply': facts['pending'] = True
                if change=='identity': attempt['product'] = 'before'
                if change=='lost-focus': actions[0]['events'][0]['focused'] = False
                if change=='mismatch': actions[0]['events'][0]['identity'] += 1
                if change=='back': rows['returned']['facts']['route'] = 'connections'
                if change=='status': facts['statusId'] += 1
                with self.assertRaises(receipt.ReceiptError):
                    receipt.checked_report(attempt,'current','light','matched')

    def test_requires_both_reacquired_headers_and_uncovered_notice(self):
        for appearance in window.SIZES:
            for name,field in {**visit.HEADERS,'action':'description'}.items():
                for change in ('covered','line-covered','clipped','detached','removed-line'):
                    with self.subTest(appearance=appearance,name=name,change=change):
                        case = observation(appearance=appearance)
                        frame = next(row for row in case['frames'] if row['name'] == name)
                        item = frame['measurements'][field]
                        if change == 'covered':
                            item['rectangleHits'][3] = item['paintedHits'][3] = item['unobscured'] = False
                        if change == 'line-covered':
                            item['lineHits'][-1] = False
                        if change == 'clipped':
                            item['lines'][-1][2] = item['clip'][2]+1
                        if change == 'detached':
                            frame['facts']['contextIds'][-1] += 300
                        if change == 'removed-line':
                            item['lines'].pop()
                            item['lineHits'].pop()
                        if item['lines']:
                            frame['layout'] = window.layout(frame['measurements'],frame['focus'])
                        with self.assertRaises(receipt.ReceiptError):
                            receipt.checked_report(case,'current',appearance,'matched')

    def test_reading_key_only_on_anchored_dark_check_before_activation(self):
        case = observation(appearance='doubled-dark')
        keys = case['ledger']['keys']
        frame = next(row for row in case['frames'] if row['name']=='second-header')
        index = frame['facts']['inputCount']
        owner = ['check',frame['facts']['focused']]
        item = frame['measurements']['secondHeader']
        step = gesture('Up',owner,owner)
        step['fromBox'] = keys[index-1]['toBox'] = [1800,28000,13000,30000]
        step['toBox'] = keys[index]['fromBox'] = [1800,30000,13000,32000]
        frame['measurements']['check'] = measurement(step['toBox'],item['clip'])
        frame['layout'] = window.layout(frame['measurements'],'check')
        keys.insert(index,step)
        case['keyCount'] += 1
        for row in case['frames']:
            if row['facts']['inputCount'] >= index:
                row['facts']['inputCount'] += 1
        self.assertEqual(receipt.checked_report(case,'current','doubled-dark','matched'),window.SIZES['doubled-dark'])
        self.assertFalse(visit.valid_gestures(keys[:index+1],'current','matched','light',complete=False))
        for change in ('release','shift','control','owner','click','moved','still','excess','untrusted'):
            with self.subTest(change=change):
                attempt = deepcopy(case)
                key = attempt['ledger']['keys'][index]
                if change == 'release': key['events'].pop()
                if change in ('shift','control'): key['events'][0][change] = True
                if change == 'owner': key['events'][1]['identity'] += 1
                if change == 'click': key['events'].append(edge('click',None,'',None,owner))
                if change == 'moved': key['toBox'][0] += 10
                if change == 'still': key['toBox'] = key['fromBox']
                if change == 'excess': key['toBox'] = [1800,13000,13000,15000]
                if change == 'untrusted': key['events'][0]['trusted'] = False
                with self.assertRaises(receipt.ReceiptError):
                    receipt.checked_report(attempt,'current','doubled-dark','matched')

    def test_inventory_must_be_reviewed_and_distinct(self):
        compare.pinned()
        for inventory in ({},window.SUBJECTS['before'][2],{**window.SUBJECTS['current'][2],'other':'f'*64}):
            with patch.dict(window.SUBJECTS,{'current':('r','t',inventory)}),self.assertRaises(compare.Stopped):
                compare.pinned()

    def test_reverse_gesture_requires_real_release(self):
        event = gesture('shift+Tab',['setup',5],['check',9])
        for kind in ('repeat','control','altGraph','meta','composing'):
            copy = deepcopy(event)
            copy['events'][1][kind] = True
            self.assertFalse(visit.valid_edges(**{k:v for k,v in copy.items() if k not in ('fromBox','toBox')}))

    def test_exact_images_and_closed_partial_refusal(self):
        value = observation('before','original')
        canvas = Image.new('RGB',(960,700),(31,39,47))
        canvas.putpixel((8,8),(100,240,100))
        output = io.BytesIO()
        canvas.save(output,'PNG')
        data = frames.clean(output.getvalue(),960,700)
        with tempfile.TemporaryDirectory() as work:
            folder = Path(work).resolve()
            for row in value['frames']:
                row['sha256'] = sha256(data).hexdigest()
                (folder/(row['name']+'.png')).write_bytes(data)
            result = folder/'result.json'
            status = folder/'status'
            result.write_bytes(window.json_line(value))
            status.write_bytes(window.json_line({'phase':'finished','reason':'success'}))
            self.assertEqual(receipt.read_case(folder,'before','light','original')[0], value)
            (folder/'extra').write_bytes(b'unknown')
            with self.assertRaises(receipt.ReceiptError):
                receipt.read_case(folder,'before','light','original')
            (folder/'extra').unlink()
            (folder/'today.png').write_bytes(b'malformed')
            with self.assertRaises(receipt.ReceiptError):
                receipt.read_case(folder,'before','light','original')
            (folder/'today.png').write_bytes(data)
            for row in value['frames'][1:]:
                (folder/(row['name']+'.png')).unlink()
            result.unlink()
            partial = {k:value[k] for k in ('product','appearance','scope','inventory','requests','served')}
            partial.update(phase='settings',reason='target',frames=value['frames'][:1],
                           ledger={'keys':value['ledger']['keys'][:1],'calls':['get_today']})
            (folder/'partial.json').write_bytes(window.json_line(partial))
            status.write_bytes(window.json_line({'phase':'settings','reason':'target'}))
            self.assertEqual(receipt.read_partial(folder,'before','light','original')[0],partial)
            with self.assertRaises(receipt.ReceiptError):
                receipt.read_case(folder,'before','light','original')
            status.write_bytes(window.json_line({'phase':'finished','reason':'success'}))
            with self.assertRaises(receipt.ReceiptError):
                receipt.read_partial(folder,'before','light','original')

    def test_one_primary_click_requires_the_same_measured_center(self):
        value = observation('current','matched','doubled-dark')
        key = next(item for item in value['ledger']['keys'] if item['key']=='primary')
        key['point'][0] += 1
        for item in key['events']:
            item['clientX'] += 1
        with self.assertRaises(receipt.ReceiptError):
            receipt.checked_report(value,'current','doubled-dark','matched')

    def test_inventory_stage_never_enters_a_visit_or_emits_application_bytes(self):
        revision = 'a'*40
        env = {'MODEL_MODE':'inventory','GITHUB_JOB':'saved-model-inventory','GITHUB_RUN_ID':'1234',
               'GITHUB_WORKFLOW_REF':'workflow'}
        inventory = window.SUBJECTS['current'][2]
        with (patch.dict(compare.os.environ,env,clear=True),
              patch.object(compare,'identity',return_value=revision),
              patch.object(compare,'build',return_value=inventory) as build,
              patch.object(compare,'publish') as publish,
              patch.object(compare,'verify_run') as run,
              patch('builtins.print')):
            self.assertEqual(compare.main(['inventory','current','first']),0)
            self.assertEqual(compare.main(['current','light','matched']),1)
            self.assertEqual(compare.main(['inventory','current','third']),1)
            build.assert_called_once()
            self.assertEqual(build.call_args.kwargs,{'discovery':True})
            publish.assert_called_once()
            files = publish.call_args.args[1]
            self.assertEqual(set(files),{'report.json'})
            report = compare.json.loads(files['report.json'])
            self.assertEqual(report['inventory'],inventory)
            self.assertEqual((report['run'],report['job'],report['verifier'],report['lock']),
                             ('1234','saved-model-inventory',revision,compare.LOCK))
            run.assert_not_called()

    def test_missing_pins_block_build_and_display(self):
        env = {'MODEL_MODE':'visit','GITHUB_JOB':'saved-model-window'}
        with (patch.dict(compare.os.environ,env,clear=True),
              patch.dict(window.SUBJECTS,{'current':('r','t',{})}),
              patch.object(compare,'identity',return_value='a'*40),
              patch.object(compare,'build') as build, patch.object(compare,'verify_run') as run,
              patch('builtins.print')):
            self.assertEqual(compare.main(['current','light','matched']),1)
            self.assertEqual(compare.main(['inventory','current','first']),1)
            self.assertEqual(compare.main(['check']),1)
            build.assert_not_called()
            run.assert_not_called()

    def test_answer_must_already_fit_the_pending_view(self):
        for appearance in visit.FONTS:
            for source in visit.ACTIVE:
                subject = 'before' if source == 'original' else 'current'
                data = observation(subject,source,appearance)
                by_name = {r['name']:r for r in data['frames']}
                held = by_name['pending']
                held['measurements']['status']['box'][3] = 11000
                held['measurements']['status']['lines'][0][3] = 11000
                held['measurements']['status']['clip'] = [0,0,18000,12000]
                held['layout'] = window.layout(held['measurements'],'check')
                self.assertTrue(held['layout']['statusWhole'])
                self.assertTrue(by_name['answer']['layout']['statusWhole'])
                with self.assertRaises(receipt.ReceiptError):
                    receipt.checked_report(data,subject,appearance,source)

    def test_require_the_whole_focused_row_when_it_fits(self):
        for appearance, name, change in product(window.SIZES, visit.HEADERS,
                                               ('covered','notice','port','endpoint','ring','control','crossed')):
            with self.subTest(appearance=appearance,name=name,change=change):
                case = observation(appearance=appearance)
                frame = next(row for row in case['frames'] if row['name'] == name)
                focus = frame['focus']
                data = frame['measurements']
                header, endpoint, notice = visit.CONTEXT[focus]
                if change == 'covered': data[endpoint]['lineHits'][0] = False
                if change == 'notice': data[notice]['lineHits'][0] = False
                if change == 'port': data[header]['lines'][1][2] = data[header]['box'][2]+1
                if change == 'endpoint': data[endpoint]['clip'][1] = data[endpoint]['box'][1]+1
                if change == 'ring': data[focus]['focusVisible'] = False
                if change == 'control': data[focus]['clip'][3] = data[focus]['box'][3]-1
                if change == 'crossed': frame['facts']['contextIds'][2:4] = reversed(frame['facts']['contextIds'][2:4])
                frame['layout'] = window.layout(data,focus)
                with self.assertRaises(receipt.ReceiptError):
                    receipt.checked_report(case,'current',appearance,'matched')

    def test_compact_reading_only_when_header_through_button_exceeds_clearance(self):
        row = next(r for r in observation(appearance='doubled-dark')['frames'] if r['name']=='first-header')
        data = row['measurements']
        self.assertFalse(window.visible_context(data,'first','doubled-dark',reading=True))
        data['first']['box'][3] = data['firstHeader']['box'][1] + 460*64
        self.assertTrue(window.fits_context(data,'first'))
        data['first']['box'][3] += 1
        self.assertFalse(window.fits_context(data,'first'))
        self.assertTrue(window.visible_context(data,'first','doubled-dark',reading=True))
        self.assertFalse(window.visible_context(data,'first','light',reading=True))

    def test_compact_predecessor_and_return_path_are_bound_to_the_restored_controls(self):
        for source in visit.ACTIVE:
            subject = 'before' if source == 'original' else 'current'
            case = observation(subject, source, 'doubled-dark')
            receipt.checked_report(case, subject, 'doubled-dark', source)
            for fault in ('replaced', 'other', 'transient', 'missing', 'invalid'):
                changed = deepcopy(case)
                keys = changed['ledger']['keys']
                index = next(i for i, step in enumerate(keys) if step['key'] == 'primary')
                step = keys[index + 1]
                if fault in ('replaced', 'other'):
                    owner = ['firstDisconnect' if fault == 'replaced' else 'secondDisconnect', 801]
                    keys[index-2] = gesture('Tab', keys[index-2]['before'], owner)
                    keys[index-1] = gesture('Tab', owner, keys[index-1]['after'])
                    self.assertFalse(visit.forward_owner(keys[index-1], next(
                        f['facts']['controls'] for f in case['frames'] if f['name'] == 'restored')))
                elif fault == 'missing':
                    del step['returnProof']
                elif fault == 'invalid':
                    step['returnProof']['tab'] = 0
                else:
                    step['returnProof']['path'] = 'transient'
                with self.subTest(source=source, fault=fault), self.assertRaises(receipt.ReceiptError):
                    receipt.checked_report(changed, subject, 'doubled-dark', source)

    def test_first_reverse_step_requires_the_original_first_disconnect(self):
        for source in visit.ACTIVE:
            subject = 'before' if source == 'original' else 'current'
            case = observation(subject, source, 'doubled-dark')
            keys = case['ledger']['keys']
            positions = [n + 1 for n, step in enumerate(keys) if step['key'] == 'primary']
            self.assertEqual(len(positions), visit.pointer_count(subject, source, 'doubled-dark'))
            for index in positions:
                before, after = keys[index]['before'], keys[index]['after']
                self.assertEqual((keys[index]['key'], after[0]), ('shift+Tab', 'firstDisconnect'))
                for fault in ('stationary', 'skip', 'replacement', 'activate', 'second', 'release', 'forward'):
                    changed = deepcopy(case)
                    rows = changed['ledger']['keys']
                    target = {'stationary': before, 'skip': ['secondDisconnect', 800],
                              'replacement': ['firstDisconnect', 801]}.get(fault, after)
                    key = {'activate': 'Return', 'forward': 'Tab'}.get(fault, 'shift+Tab')
                    rows[index] = gesture(key, before, target)
                    rows[index]['returnProof'] = deepcopy(keys[index]['returnProof'])
                    following = rows[index + 1]
                    rows[index + 1] = gesture(following['key'], target, following['after'])
                    if fault == 'release':
                        rows[index]['native'] = False
                    if fault == 'second':
                        rows[index]['events'] += deepcopy(rows[index]['events'])
                    if fault == 'replacement':
                        # A consistent trace with the right label must still match the original frame.
                        self.assertTrue(visit.valid_gestures(rows, subject, source, 'doubled-dark'))
                    with self.subTest(source=source, index=index, fault=fault), self.assertRaises(receipt.ReceiptError):
                        receipt.checked_report(changed, subject, 'doubled-dark', source)

    def test_replaced_disconnect_stops_before_a_return_gesture(self):
        from unittest.mock import Mock
        ui = Mock(appearance='doubled-dark', require=window.require)
        journey = visit.Journey(ui, 'current', 'matched')
        owner = ['check', 7]
        journey.gestures = [gesture('Tab', ['firstDisconnect', 8], owner), gesture('primary', owner, owner)]
        state = {'focus': 'check', 'focused': 7, 'controls': {
            'check': {'id': 7, 'disabled': False, 'held': False},
            'firstDisconnect': {'id': 8, 'disabled': False, 'held': False}}}
        changed = deepcopy(state)
        changed['controls']['firstDisconnect']['id'] = 9
        journey.send = Mock()
        for phases in ((changed, state, state), (state, changed, state), (state, state, changed)):
            with self.assertRaises(window.Refused):
                journey.return_from_check(*phases)
        journey.send.assert_not_called()
        journey.return_from_check(state, state, state)
        journey.send.assert_called_once_with('shift+Tab', state, allow=('firstDisconnect',))

    def test_back_refusal_retains_only_the_validated_primary_prefix(self):
        case = observation(appearance='doubled-dark')
        keys = case['ledger']['keys']
        primary = next(i for i,row in enumerate(keys) if row['key']=='primary')
        ui = object.__new__(window.Window)
        ui.appearance = 'doubled-dark'
        journey = visit.Journey(ui,'current','matched')
        calls = ['get_today']
        for row in keys[:primary+1]:
            if row['key']=='Return' and row['before'][0]=='connections':
                calls = [*calls,*visit.READS]
            if row['key']=='primary':
                calls = [*calls,visit.COMMAND]
            journey.commit(row,journey.offset+len(row['events']),calls)
        prefix = case['frames'][:visit.FRAMES.index('answer')+1]
        previous = deepcopy((journey.gestures,journey.offset,journey.calls))
        for change in ('owner','partial','offset','call','text','time'):
            with self.subTest(change=change):
                step = deepcopy(keys[primary+1])
                count = journey.offset + len(step['events'])
                proposed = calls
                if change=='owner': step['before'][1] += 1
                if change=='partial': step['events'].pop()
                if change=='offset': count += 1
                if change=='call': proposed = [*calls,visit.READS[0]]
                if change=='text': step['events'][0]['arbitrary'] = 'unreviewed'
                if change=='time': step['start'] -= 1
                with self.assertRaises(window.Refused):
                    journey.commit(step,count,proposed)
                self.assertEqual((journey.gestures,journey.offset,journey.calls),previous)
                ledger = {'keys':journey.gestures,'calls':journey.calls}
                receipt.checked_frames(prefix,ledger,'current','doubled-dark','matched',complete=False)
        self.assertFalse(visit.calls_match_inputs(calls,keys[:primary]))
        prefix[-1]['measurements']['scroll'][5] += 64
        with self.assertRaises(receipt.ReceiptError):
            receipt.checked_frames(prefix,ledger,'current','doubled-dark','matched',complete=False)

    def test_inventory_stage_refuses_substituted_reference(self):
        env = {'MODEL_MODE':'inventory','GITHUB_JOB':'saved-model-inventory','GITHUB_RUN_ID':'1234',
               'GITHUB_WORKFLOW_REF':'workflow'}
        with (patch.dict(compare.os.environ,env,clear=True),
              patch.object(compare,'identity',return_value='a'*40),
              patch.object(compare,'build',return_value=window.SUBJECTS['current'][2]),
              patch.object(compare,'publish') as publish,
              patch.object(compare,'verify_run') as run,
              patch('builtins.print')):
            for replica in ('first','second'):
                self.assertEqual(compare.main(['inventory','before',replica]),1)
            publish.assert_not_called()
            run.assert_not_called()
