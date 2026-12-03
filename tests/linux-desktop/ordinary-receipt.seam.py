"""Synthetic tests of the exact supervisor projection, without a hosted scope."""
import copy
import hashlib
import json
import struct
import tempfile
import unittest
import zlib
from pathlib import Path
import supervisor as subject

SHA='a'*64
NAMES=('create-during-entrance','reduced-startup','reduce-during-entrance','minimum-keyboard-layout','narrow-keyboard-layout')

def driver():
    return {'appAbsent':True,'sessionDelete':'RETURNED','deleteClass':'NOT_OBSERVED','deleteStatus':None,'signal':'SENT','driverExitObserved':True,'driverExitCode':0,'driverExitSignal':None,'driverClose':True,'stdoutEof':True,'stderrEof':True,'native':'ABSENT','recovery':'NOT_NEEDED','familyZero':True,'postflight':'PASS','settlement':'NORMAL'}

def close_trace():
    return {'stage':'COMPLETE','identity':'VERIFIED','gesture':'RETURNED','normalAppState':'ABSENT','finalAppState':'ABSENT','appRecovery':'NOT_ATTEMPTED','normalClose':'PROVED','fixtureSettlement':'CLOSED','settingsRestore':'NOT_REQUIRED','driver':driver()}

class OrdinaryProjection(unittest.TestCase):
    def test_capability_and_each_close_are_checked_by_actual_projection(self):
        evidence={'capabilityStartup':'VERIFIED','capability':{'liveBinding':True,'loopbackListenersOwned':True,'rendererSandboxObserved':True,'normalCloseAndFamilyZero':True},'ordinaryCloseTraces':{'create-during-entrance':close_trace()}}
        self.assertIs(subject.validate_ordinary_evidence({'capability':'PASS'},evidence),evidence)
        invalid=copy.deepcopy(evidence);invalid['ordinaryCloseTraces']['create-during-entrance']['normalClose']='UNKNOWN'
        with self.assertRaises(subject.ScopeError):subject.validate_ordinary_evidence({'capability':'PASS'},invalid)
        invalid=copy.deepcopy(evidence);invalid['capability'].pop('rendererSandboxObserved')
        with self.assertRaises(subject.ScopeError):subject.validate_ordinary_evidence({'capability':'PASS'},invalid)

    def test_unconfirmed_preclose_observation_requires_matching_close_identity(self):
        cases={n:'BLOCKED' for n in NAMES}
        rows=[{'scenario':n,'status':'blocked','cleanup':'unconfirmed','artifactSha256':SHA} for n in NAMES]
        rows[0]['evidence']={'preCloseObservation':{'qualification':'LIVE_BOUND_CLOSE_UNCONFIRMED','checkpoints':{'trustedCreateWithinLimit':True}}}
        trace=close_trace();trace.update(stage='APP_WAIT',normalClose='UNKNOWN',fixtureSettlement='UNKNOWN')
        subject.validate_display_checks(rows,cases,SHA,{'create-during-entrance':trace})
        trace['identity']='UNKNOWN'
        with self.assertRaises(subject.ScopeError):subject.validate_display_checks(rows,cases,SHA,{'create-during-entrance':trace})
        trace['identity']='VERIFIED';rows[0]['diagnosticFramesRetained']=True;rows[0]['diagnostic']=[{'invalid':'private'}]
        sanitized,_=subject.sanitize_diagnostic_rows(rows)
        with self.assertRaises(subject.ScopeError):subject.validate_display_checks(sanitized,cases,SHA,{'create-during-entrance':trace})
        rows[0].pop('diagnosticFramesRetained');rows[0].pop('diagnostic');rows[0]['artworkFramesRetained']=True
        with self.assertRaises(subject.ScopeError):subject.validate_display_checks(rows,cases,SHA,{'create-during-entrance':trace})
        rows[0].pop('artworkFramesRetained');rows[0]['evidence']['preCloseObservation']=None
        with self.assertRaises(subject.ScopeError):subject.validate_display_checks(rows,cases,SHA,{'create-during-entrance':trace})

    def test_artwork_gate_requires_independent_capability(self):
        rows=[{'scenario':n,'status':'blocked','cleanup':'closed','artifactSha256':SHA} for n in NAMES]
        cases={n:'BLOCKED' for n in NAMES};cases['capability']='BLOCKED'
        isolated={'outcome':'INCOMPLETE','reason':'SCENARIOS_INCOMPLETE','xsettings':'CLOSED'}
        self.assertFalse(subject.artwork_publication_eligible(1,'CLOSED',isolated,cases,rows))
        cases['capability']='PASS'
        self.assertTrue(subject.artwork_publication_eligible(1,'CLOSED',isolated,cases,rows))

    def test_remainder_has_four_ordered_rows_and_inflight_capability(self):
        names=('reduce-during-entrance','reduced-startup','minimum-keyboard-layout','narrow-keyboard-layout')
        rows=[{'scenario':n,'status':'blocked','cleanup':'closed','artifactSha256':SHA} for n in names]
        cases={n:'BLOCKED' for n in names};cases.update({'capability':'PASS','create-during-entrance':'NOT_RUN'})
        evidence={'capabilityStartup':'VERIFIED','capability':{'liveBinding':True,'loopbackListenersOwned':True,'rendererSandboxObserved':True,'normalCloseAndFamilyZero':True},'ordinaryCloseTraces':{'reduce-during-entrance':close_trace()}}
        subject.validate_ordinary_evidence(cases,evidence,'reduce-during-entrance')
        subject.validate_display_checks(rows,cases,SHA,{},'remainder')
        isolated={'outcome':'INCOMPLETE','reason':'SCENARIOS_INCOMPLETE','xsettings':'CLOSED'}
        self.assertTrue(subject.artwork_publication_eligible(1,'CLOSED',isolated,cases,rows,'remainder'))
        with self.assertRaises(subject.ScopeError):subject.validate_display_checks(list(reversed(rows)),cases,SHA,{},'remainder')
        with self.assertRaises(subject.ScopeError):subject.validate_ordinary_evidence(cases,evidence,'create-during-entrance')
        with self.assertRaises(subject.ScopeError):subject.validate_display_checks(rows+[{'scenario':'create-during-entrance'}],cases,SHA,{},'remainder')
        replay=dict(cases,**{'create-during-entrance':'PASS'})
        self.assertFalse(subject.artwork_publication_eligible(1,'CLOSED',isolated,replay,rows,'remainder'))
        with self.assertRaises(subject.ScopeError):subject.validate_display_checks(rows,replay,SHA,{},'remainder')

    def test_motion_has_only_two_ordered_rows_and_untouched_other_cases(self):
        names=('reduce-during-entrance','reduced-startup')
        rows=[{'scenario':n,'status':'blocked','cleanup':'closed','artifactSha256':SHA} for n in names]
        cases={n:'BLOCKED' for n in names};cases.update({'capability':'PASS','create-during-entrance':'NOT_RUN','minimum-keyboard-layout':'NOT_RUN','narrow-keyboard-layout':'NOT_RUN'})
        evidence={'capabilityStartup':'VERIFIED','capability':{'liveBinding':True,'loopbackListenersOwned':True,'rendererSandboxObserved':True,'normalCloseAndFamilyZero':True},'ordinaryCloseTraces':{'reduce-during-entrance':close_trace()}}
        subject.validate_ordinary_evidence(cases,evidence,'reduce-during-entrance')
        subject.validate_display_checks(rows,cases,SHA,{},'motion-review')
        isolated={'outcome':'INCOMPLETE','reason':'SCENARIOS_INCOMPLETE','xsettings':'CLOSED'}
        self.assertTrue(subject.artwork_publication_eligible(1,'CLOSED',isolated,cases,rows,'motion-review'))
        with self.assertRaises(subject.ScopeError):subject.validate_display_checks(list(reversed(rows)),cases,SHA,{},'motion-review')
        for name in ('create-during-entrance','minimum-keyboard-layout','narrow-keyboard-layout'):
            replay=dict(cases);replay[name]='PASS'
            with self.assertRaises(subject.ScopeError):subject.validate_display_checks(rows,replay,SHA,{},'motion-review')
            self.assertFalse(subject.artwork_publication_eligible(1,'CLOSED',isolated,replay,rows,'motion-review'))
        with self.assertRaises(subject.ScopeError):subject.validate_display_checks(rows+[{'scenario':'narrow-keyboard-layout'}],cases,SHA,{},'motion-review')

    def test_nonimage_create_projection_preserves_only_bound_geometry(self):
        import textwrap
        cases={'capability':'PASS','create-during-entrance':'NOT_RUN','reduce-during-entrance':'NOT_RUN','reduced-startup':'NOT_RUN','minimum-keyboard-layout':'NOT_RUN','narrow-keyboard-layout':'PASS'}
        trace=close_trace();trace['settingsRestore']='RESTORED'
        evidence={'capabilityStartup':'VERIFIED','capability':{'liveBinding':True,'loopbackListenersOwned':True,'rendererSandboxObserved':True,'normalCloseAndFamilyZero':True},'ordinaryCloseTraces':{'narrow-keyboard-layout':trace}}
        before={'width':600,'height':480,'dpr':1,'rootFontPx':16,'controlFontPx':16,'glyphWidthPx':200,'glyphHeightPx':12}
        after={**before,'width':300,'height':240,'dpr':2}
        scale={'source':'gtk-xsettings','setting':'Xft/DPI','requested':196608,'observed':196608,'units':'dpi-times-1024','nativeClient':{'width':600,'height':480},'before':before,'after':after,'qualification':'NARROWER_CSS'}
        checks={'textScale':scale,'effectiveViewport':{'width':300,'height':240},'createKeyboardFocus':True,'focusObservations':{'create':{'asTabbed':{'geometry':'CLIPPED','registration':'UNAVAILABLE','paint':'UNAVAILABLE'}}}}
        row={'scenario':'narrow-keyboard-layout','status':'pass','cleanup':'closed','nativeBindingVerified':True,'artifactSha256':SHA,'evidence':{'checkpoints':checks}}
        rows=[row]
        subject.validate_ordinary_evidence(cases,evidence,'narrow-keyboard-layout')
        subject.validate_display_checks(rows,cases,SHA,{'narrow-keyboard-layout':trace},'create-observe');subject.validate_nonimage_create(rows,cases,evidence)
        for geometry in ('FULLY_VISIBLE','OUTSIDE'):
            changed=copy.deepcopy(rows);changed[0]['evidence']['checkpoints']['focusObservations']['create']['asTabbed']['geometry']=geometry
            subject.validate_display_checks(changed,cases,SHA,{'narrow-keyboard-layout':trace},'create-observe');subject.validate_nonimage_create(changed,cases,evidence)
        partial=copy.deepcopy(rows);partial[0]['status']='blocked';del partial[0]['evidence']['checkpoints']['focusObservations']
        partial_cases=dict(cases,**{'narrow-keyboard-layout':'BLOCKED'})
        subject.validate_display_checks(partial,partial_cases,SHA,{'narrow-keyboard-layout':trace},'create-observe');subject.validate_nonimage_create(partial,partial_cases,evidence)
        for edit in (lambda x:x[0].update(createReviewRetained=True),lambda x:x[0].update(diagnosticFramesRetained=True),lambda x:x[0]['evidence']['checkpoints']['focusObservations']['create']['asTabbed'].update(paint='VISIBLE'),lambda x:x[0]['evidence']['checkpoints']['focusObservations']['create']['asTabbed'].update(geometry='UNKNOWN'),lambda x:x[0]['evidence']['checkpoints'].pop('effectiveViewport'),lambda x:x[0]['evidence']['checkpoints'].update(effectiveViewport={'width':960,'height':700}),lambda x:x[0]['evidence']['checkpoints'].pop('textScale'),lambda x:x[0]['evidence']['checkpoints'].update(rootCaptureBound=True),lambda x:x[0]['evidence'].update(preCloseObservation={'qualification':'LIVE_BOUND_CLOSE_UNCONFIRMED','checkpoints':{},'focusPixels':123})):
            changed=copy.deepcopy(rows);edit(changed)
            with self.assertRaises(subject.ScopeError):subject.validate_nonimage_create(changed,cases,evidence)
        for edit in (lambda x:x[0]['evidence']['checkpoints'].pop('textScale'),
                     lambda x:x[0]['evidence']['checkpoints']['textScale']['after'].update(dpr=1),
                     lambda x:x[0]['evidence']['checkpoints'].update(rootCaptureBound=True),
                     lambda x:x[0]['evidence'].update(preCloseObservation={'qualification':'LIVE_BOUND_CLOSE_UNCONFIRMED','checkpoints':{},'focusPixels':123}),
                     lambda x:x[0]['evidence'].update(focusPixels=123),
                     lambda x:x[0]['evidence'].update(x11Diagnostic={'stage':'capture','phase':'OWNERSHIP','topology':None}),
                     lambda x:x[0]['evidence'].update(visualFailures=['OWNER_WINDOW'])):
            changed=copy.deepcopy(rows);edit(changed)
            with self.assertRaises(subject.ScopeError):subject.validate_nonimage_create(changed,cases,evidence)
        bad=copy.deepcopy(evidence);bad['ordinaryCloseTraces']['narrow-keyboard-layout']['normalClose']='UNKNOWN'
        with self.assertRaises(subject.ScopeError):subject.validate_nonimage_create(rows,cases,bad)
        with self.assertRaises(subject.ScopeError):subject.validate_nonimage_create(rows,dict(cases,capability='BLOCKED'),{})
        bad=copy.deepcopy(evidence);bad['ordinaryCloseTraces']['narrow-keyboard-layout']['settingsRestore']='NOT_REQUIRED'
        with self.assertRaises(subject.ScopeError):subject.validate_nonimage_create(rows,cases,bad)
        bad=copy.deepcopy(rows);bad[0]['cleanup']='unconfirmed'
        with self.assertRaises(subject.ScopeError):subject.validate_nonimage_create(bad,cases,evidence)
        # Execute the actual supervisor receive, source postflight and final publication statements together.
        import math,re,textwrap
        source=Path(subject.__file__).read_text(encoding='utf8')
        start=source.index("        allowed={'capability','inputValidation'")
        end=source.index('    except (ScopeError,baseline.GuardError',start)
        block=textwrap.dedent(source[start:end])
        full_cases=dict(cases,inputValidation='NOT_RUN',goalSaving='NOT_RUN',coldReopen='NOT_RUN',lockedSaveRetry='NOT_RUN')
        inner={'schema':'linux-desktop-isolated-v2','mode':'ordinary-create-observe','outcome':'PASS','reason':'NONE',
               'loopbackOnly':False,'restrictedControl':'NOT_RUN','caseStatus':full_cases,'caseEvidence':evidence,'xsettings':'CLOSED','displayRows':rows}
        def forbidden(*args,**kwargs):raise AssertionError('image export must never be reached')
        class Baseline:
            def __init__(self,fail):self.fail=fail
            def verify(self,*args):
                if self.fail:raise subject.ScopeError('SOURCE_BLOB_MISMATCH')
            def candidate_entries(self,*args):return []
            def guard_checkout(self,*args):pass
            def guard_verification(self,*args):pass
        class Artifact:
            def stat(self):return type('Stat',(),{'st_size':13756224})()
        def run(value,scope_exit=0,display='CLOSED',timeout=False,postflight_fail=False):
            facts={'scopeExit':scope_exit,'displayHandback':display,'cases':'NOT_RUN'}
            env={'isolated':value,'facts':facts,'scope_mode':'ordinary-create-observe','remainder':False,'narrow_focus':False,
                 'motion':False,'create_review':True,'create_observe':True,'timed_out':timeout,'timeout_reason':'TIMEOUT',
                 're':re,'math':math,'Path':Path,'ScopeError':subject.ScopeError,
                 'validate_ordinary_evidence':subject.validate_ordinary_evidence,'validate_nonimage_terminal':subject.validate_nonimage_terminal,
                 'validate_nonimage_create':subject.validate_nonimage_create,'sanitize_diagnostic_rows':subject.sanitize_diagnostic_rows,
                 'validate_display_checks':subject.validate_display_checks,'baseline':Baseline(postflight_fail),'candidate_source':None,'repo':None,
                 'sha':lambda _:SHA,'artifact':Artifact(),'driver':object(),'expected_artifact':SHA,'expected_driver':SHA,'native_driver_sha':SHA,
                 'artwork_publication_eligible':forbidden,'export_artwork':forbidden,'optional_diagnostic_export':forbidden,
                 'export_logo_review':forbidden,'export_create_review':forbidden}
            try:exec(block,env)
            except subject.ScopeError as error:return facts,str(error)
            return facts,None
        facts,error=run(copy.deepcopy(inner))
        self.assertIsNone(error);self.assertEqual(facts['outcome'],'PASS')
        self.assertEqual(facts['isolated']['displayRows'][0]['evidence']['checkpoints']['focusObservations']['create']['asTabbed']['geometry'],'CLIPPED')
        self.assertEqual(facts['imageTransfer'],'DISABLED')
        for edit in (lambda x:x['displayRows'][0]['evidence']['checkpoints'].pop('effectiveViewport'),
                     lambda x:x['displayRows'][0]['evidence']['checkpoints'].update(effectiveViewport={'width':960,'height':700}),
                     lambda x:x['displayRows'][0]['evidence']['checkpoints'].pop('textScale'),
                     lambda x:x['displayRows'][0]['evidence']['checkpoints'].update(rootCaptureBound=True),
                     lambda x:x['displayRows'][0]['evidence'].update(x11Diagnostic={'stage':'capture','phase':'OWNERSHIP','topology':None}),
                     lambda x:x['displayRows'][0].update(diagnosticUnavailable=True),
                     lambda x:x['displayRows'][0].update(logoReviewUnavailable=True),
                     lambda x:x['displayRows'][0].update(createReviewUnavailable=True),
                     lambda x:x['displayRows'][0].update(diagnosticUnavailable=False),
                     lambda x:x['caseEvidence']['ordinaryCloseTraces']['narrow-keyboard-layout'].update(settingsRestore='NOT_REQUIRED'),
                     lambda x:x.update(caseLimit='SYNTHETIC_LIMIT'),
                     lambda x:x['caseEvidence'].update(coldReopen={'sameStore':True,'stableIdsAndFields':True,'coldExits':2}),
                     lambda x:x['caseEvidence'].update(lockedSaveRetry={'holdMs':500,'lockLiveThroughReadback':True,'unchangedWhileLocked':True,'oneRetryRow':True}),
                     lambda x:x.update(reason='SCENARIOS_INCOMPLETE'),
                     lambda x:x.update(xsettings='UNAVAILABLE'),lambda x:x.pop('xsettings')):
            bad=copy.deepcopy(inner);edit(bad);facts,error=run(bad)
            self.assertIsNotNone(error);self.assertNotIn('isolated',facts)
        for scope,display,timeout,postflight in ((1,'CLOSED',False,False),(0,'UNKNOWN',False,False),(None,'UNKNOWN',True,False),(0,'CLOSED',False,True)):
            facts,error=run(copy.deepcopy(inner),scope,display,timeout,postflight)
            self.assertIsNotNone(error);self.assertNotIn('isolated',facts)
        for reason in ({'sha256':'SYNTHETIC'},'synthetic free text'):
            changed=copy.deepcopy(inner);changed['displayRows'][0]['reason']=reason
            facts,error=run(changed);self.assertIsNone(error);self.assertNotIn('reason',facts['isolated']['displayRows'][0])
        partial_inner=copy.deepcopy(inner);partial_inner.update(outcome='INCOMPLETE',reason='SCENARIOS_INCOMPLETE')
        partial_inner['caseStatus']['narrow-keyboard-layout']='BLOCKED';partial_inner['displayRows']=partial
        contradictory=copy.deepcopy(partial_inner);contradictory['displayRows'][0]['nativeBindingVerified']={'note':'SYNTHETIC ONLY'}
        facts,error=run(contradictory,scope_exit=1);self.assertIsNotNone(error);self.assertNotIn('isolated',facts)
        contradictory=copy.deepcopy(partial_inner);contradictory['reason']='NONE'
        facts,error=run(contradictory,scope_exit=1);self.assertIsNotNone(error);self.assertNotIn('isolated',facts)
        unknown=copy.deepcopy(partial_inner);unknown['displayRows'][0].pop('nativeBindingVerified');unknown['displayRows'][0].pop('evidence')
        facts,error=run(unknown,scope_exit=1);self.assertEqual(error,'SCOPE_OR_CONTROL_INCOMPLETE');self.assertNotIn('nativeBindingVerified',facts['isolated']['displayRows'][0])
        partial_inner['displayRows'][0]['reason']={'sha256':'SYNTHETIC'}
        facts,error=run(partial_inner,scope_exit=1)
        self.assertEqual(error,'SCOPE_OR_CONTROL_INCOMPLETE');self.assertNotIn('reason',facts['isolated']['displayRows'][0])
        self.assertNotEqual(facts['isolated']['displayRows'][0]['status'],'pass')
        self.assertFalse(subject.artwork_publication_eligible(0,'CLOSED',inner,full_cases,rows,'create-observe'))

    def test_create_review_only_allows_narrow_blocked_row(self):
        cases={'capability':'PASS','create-during-entrance':'NOT_RUN','reduce-during-entrance':'NOT_RUN','reduced-startup':'NOT_RUN','minimum-keyboard-layout':'NOT_RUN','narrow-keyboard-layout':'BLOCKED'}
        rows=[{'scenario':'narrow-keyboard-layout','status':'blocked','cleanup':'closed','nativeBindingVerified':True,'artifactSha256':SHA}]
        subject.validate_display_checks(rows,cases,SHA,{},'create-review')
        isolated={'outcome':'INCOMPLETE','reason':'SCENARIOS_INCOMPLETE','xsettings':'CLOSED'}
        self.assertTrue(subject.artwork_publication_eligible(1,'CLOSED',isolated,cases,rows,'create-review'))
        bad=dict(cases,**{'create-during-entrance':'PASS'})
        with self.assertRaises(subject.ScopeError):subject.validate_display_checks(rows,bad,SHA,{},'create-review')
        self.assertFalse(subject.artwork_publication_eligible(1,'CLOSED',isolated,bad,rows,'create-review'))
        passed=[dict(rows[0],status='pass')];cases['narrow-keyboard-layout']='PASS'
        with self.assertRaises(subject.ScopeError):subject.validate_display_checks(passed,cases,SHA,{},'create-review')

    def test_create_review_metadata_and_png_are_bounded(self):
        def chunk(kind,data):return struct.pack('>I',len(data))+kind+data+struct.pack('>I',zlib.crc32(kind+data)&0xffffffff)
        raw=bytes((512*3+1)*200);png=b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('>IIBBBBB',512,200,8,2,0,0,0))+chunk(b'IDAT',zlib.compress(raw))+chunk(b'IEND',b'')
        subject.validate_create_png(png,512,200)
        with self.assertRaises(subject.ScopeError):subject.validate_create_png(png+b'extra',512,200)
        with self.assertRaises(subject.ScopeError):subject.validate_create_png(png,513,200)
        header=chunk(b'IHDR',struct.pack('>IIBBBBB',512,200,8,2,0,0,0));compressed=zlib.compress(raw)
        for pieces in ([compressed+b'trailing'],[compressed+compressed],[b'',compressed],[compressed]*65):
            invalid=b'\x89PNG\r\n\x1a\n'+header+b''.join(chunk(b'IDAT',part) for part in pieces)+chunk(b'IEND',b'')
            with self.assertRaises(subject.ScopeError):subject.validate_create_png(invalid,512,200)
        frame={'role':'CREATE_AS_TABBED','sha256':hashlib.sha256(png).hexdigest(),'parentSha256':'b'*64,'geometry':{'viewportWidth':300,'viewportHeight':240,'dpr':2,'cropWidth':512,'cropHeight':200,'clippedEdges':['TOP','LEFT']},'timing':{'tabAtMs':1,'beforeMs':2,'afterMs':3},'naturalScroll':True}
        checks={'createKeyboardFocus':True,'createKeyboardScroll':True,'effectiveViewport':{'width':300,'height':240},'textScale':{'nativeClient':{'width':600,'height':480},'after':{'width':300,'height':240,'dpr':2},'qualification':'NARROWER_CSS'}}
        row={'scenario':'narrow-keyboard-layout','status':'blocked','cleanup':'closed','nativeBindingVerified':True,'evidence':{'checkpoints':checks},'createReviewRetained':True,'createReview':[frame]}
        subject.validate_create_metadata(row)
        for edit in (lambda x:x['createReview'][0]['geometry'].update(clippedEdges=['LEFT','TOP']),lambda x:x['createReview'][0]['timing'].update(tabAtMs=4),lambda x:x['createReview'][0].update(naturalScroll=False),lambda x:x['createReview'][0].update(naturalScroll='unknown'),lambda x:x.update(cleanup='unconfirmed')):
            bad=copy.deepcopy(row);edit(bad)
            with self.assertRaises(subject.ScopeError):subject.validate_create_metadata(bad)
        before={'width':600,'height':480,'dpr':1,'rootFontPx':16,'controlFontPx':16,'glyphWidthPx':20,'glyphHeightPx':20};after=dict(before,width=300,height=240,dpr=2)
        row['artifactSha256']=SHA;row['evidence']['checkpoints']['textScale']={'source':'gtk-xsettings','setting':'Xft/DPI','requested':196608,'observed':196608,'units':'dpi-times-1024','nativeClient':{'width':600,'height':480},'before':before,'after':after,'qualification':'NARROWER_CSS'}
        cases={'create-during-entrance':'NOT_RUN','reduce-during-entrance':'NOT_RUN','reduced-startup':'NOT_RUN','minimum-keyboard-layout':'NOT_RUN','narrow-keyboard-layout':'BLOCKED'}
        subject.validate_display_checks([row],cases,SHA,{},'create-review')
        with self.assertRaises(subject.ScopeError):subject.validate_display_checks([row],cases,SHA,{},'narrow-focus')

    def test_paired_focus_requires_closed_same_document_ordered_distinct_receipt(self):
        g={'viewportWidth':600,'viewportHeight':480,'maskWidth':128,'maskHeight':128}
        frames=[{'kind':'FOCUS_BANDS','stage':'PAIRED_FOCUS','frameIndex':0,'sha256':'a'*64,'parentSha256':'b'*64,'geometry':g,'before':10,'after':20},{'kind':'FOCUS_BANDS','stage':'PAIRED_FOCUS','frameIndex':1,'sha256':'c'*64,'parentSha256':'d'*64,'geometry':dict(g),'before':21,'after':30}]
        row={'scenario':'minimum-keyboard-layout','status':'pass','cleanup':'closed','nativeBindingVerified':True,'evidence':{'checkpoints':{'saveFocusPair':True},'focusPixels':12},'diagnosticFramesRetained':True,'diagnosticSameDocument':True,'diagnostic':frames}
        subject.validate_diagnostic_metadata(row)
        for edit in (lambda x:x.pop('diagnosticSameDocument'),lambda x:x['diagnostic'][1].update(before=20),lambda x:x['diagnostic'][1].update(parentSha256='b'*64),lambda x:x.update(cleanup='unconfirmed')):
            bad=copy.deepcopy(row);edit(bad)
            with self.assertRaises(subject.ScopeError):subject.validate_diagnostic_metadata(bad)

    def test_narrow_focus_allows_one_per_role_with_matching_qualified_observation(self):
        g={'viewportWidth':300,'viewportHeight':240,'maskWidth':128,'maskHeight':128};state={'geometry':'FULLY_VISIBLE','registration':'VERIFIED','paint':'VISIBLE'}
        frames=[{'kind':'FOCUS_BANDS','stage':'NARROW_FOCUS','role':'CREATE','phase':'AS_TABBED','frameIndex':0,'sha256':'a'*64,'parentSha256':'b'*64,'geometry':g,'before':10,'after':20},{'kind':'FOCUS_BANDS','stage':'NARROW_FOCUS','role':'SAVE','phase':'AS_TABBED','frameIndex':1,'sha256':'a'*64,'parentSha256':'d'*64,'geometry':dict(g),'before':21,'after':30}]
        row={'scenario':'narrow-keyboard-layout','status':'pass','cleanup':'closed','nativeBindingVerified':True,'evidence':{'checkpoints':{'focusObservations':{'create':{'asTabbed':state},'save':{'asTabbed':dict(state)}}}},'diagnosticFramesRetained':True,'diagnosticSameDocument':True,'diagnostic':frames}
        subject.validate_diagnostic_metadata(row)
        partial=copy.deepcopy(row);partial.update(status='blocked');partial['evidence']['visualFailures']=['NATIVE_VISIBILITY'];partial.pop('diagnosticSameDocument');partial['diagnostic']=partial['diagnostic'][:1];subject.validate_diagnostic_metadata(partial)
        for edit in (lambda x:x['diagnostic'][1].update(role='CREATE'),lambda x:x['evidence']['checkpoints']['focusObservations']['save']['asTabbed'].update(registration='UNAVAILABLE'),lambda x:x['diagnostic'][1].update(parentSha256='b'*64),lambda x:x.pop('diagnosticSameDocument')):
            bad=copy.deepcopy(row);edit(bad)
            with self.assertRaises(subject.ScopeError):subject.validate_diagnostic_metadata(bad)

    def test_outer_diagnostic_export_checks_both_schematic_files(self):
        def chunk(kind,data):return struct.pack('>I',len(data))+kind+data+struct.pack('>I',zlib.crc32(kind+data)&0xffffffff)
        def image(blue):
            rows=[]
            for y in range(128):
                row=bytearray([0])
                for x in range(128):row.extend((21,78,117) if blue and 28<=x<44 and 12<=y<28 else (96,96,96))
                rows.append(row)
            return b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('>IIBBBBB',128,128,8,2,0,0,0))+chunk(b'IDAT',zlib.compress(b''.join(rows)))+chunk(b'IEND',b'')
        with tempfile.TemporaryDirectory(prefix='kareero-desktop-receipt-seam-') as temporary:
            temp=Path(temporary).resolve();self.assertEqual(temp.parent,Path(tempfile.gettempdir()).resolve());self.assertTrue(temp.name.startswith('kareero-desktop-receipt-seam-'))
            source=temp/'diagnostics';leaf=source/'minimum-keyboard-layout';leaf.mkdir(parents=True)
            g={'viewportWidth':600,'viewportHeight':480,'maskWidth':128,'maskHeight':128};frames=[]
            for i in range(2):
                data=image(bool(i));(leaf/f'diagnostic-{i}.png').write_bytes(data)
                frames.append({'kind':'FOCUS_BANDS','stage':'PAIRED_FOCUS','frameIndex':i,'sha256':hashlib.sha256(data).hexdigest(),'parentSha256':('b' if i==0 else 'd')*64,'geometry':g,'before':10+i*20,'after':20+i*20})
            row={'scenario':'minimum-keyboard-layout','status':'pass','cleanup':'closed','nativeBindingVerified':True,'evidence':{'checkpoints':{'saveFocusPair':True},'focusPixels':12},'diagnosticFramesRetained':True,'diagnosticSameDocument':True,'diagnostic':frames}
            (leaf/'diagnostic.json').write_text(json.dumps({'schema':'desktop-focus-diagnostic-v1','scenario':row['scenario'],'frames':frames,'sameDocument':True}),encoding='utf8')
            result=subject.export_diagnostics(source,temp,[row]);self.assertTrue((result/row['scenario']/'diagnostic-1.png').is_file())
            (leaf/'diagnostic-1.png').write_bytes(b'bad')
            with self.assertRaises(subject.ScopeError):subject.export_diagnostics(source,temp,[row])

    def test_narrow_focus_outer_export_accepts_identical_schematics_for_distinct_roles(self):
        def chunk(kind,data):return struct.pack('>I',len(data))+kind+data+struct.pack('>I',zlib.crc32(kind+data)&0xffffffff)
        pixels=[]
        for y in range(128):
            row=bytearray([0])
            for x in range(128):row.extend((21,78,117) if 28<=x<44 and 12<=y<28 else (96,96,96))
            pixels.append(row)
        image=b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('>IIBBBBB',128,128,8,2,0,0,0))+chunk(b'IDAT',zlib.compress(b''.join(pixels)))+chunk(b'IEND',b'')
        with tempfile.TemporaryDirectory(prefix='kareero-desktop-receipt-seam-') as temporary:
            temp=Path(temporary).resolve();self.assertEqual(temp.parent,Path(tempfile.gettempdir()).resolve());self.assertTrue(temp.name.startswith('kareero-desktop-receipt-seam-'))
            source=temp/'diagnostics';leaf=source/'narrow-keyboard-layout';leaf.mkdir(parents=True)
            g={'viewportWidth':300,'viewportHeight':240,'maskWidth':128,'maskHeight':128};frames=[]
            for i,role in enumerate(('CREATE','SAVE')):
                (leaf/f'diagnostic-{i}.png').write_bytes(image)
                frames.append({'kind':'FOCUS_BANDS','stage':'NARROW_FOCUS','role':role,'phase':'AS_TABBED','frameIndex':i,'sha256':hashlib.sha256(image).hexdigest(),'parentSha256':('b' if i==0 else 'd')*64,'geometry':g,'before':10+i*20,'after':20+i*20})
            state={'geometry':'FULLY_VISIBLE','registration':'VERIFIED','paint':'VISIBLE'}
            row={'scenario':'narrow-keyboard-layout','status':'pass','cleanup':'closed','nativeBindingVerified':True,'evidence':{'checkpoints':{'focusObservations':{'create':{'asTabbed':state},'save':{'asTabbed':dict(state)}}}},'diagnosticFramesRetained':True,'diagnosticSameDocument':True,'diagnostic':frames}
            (leaf/'diagnostic.json').write_text(json.dumps({'schema':'desktop-focus-diagnostic-v1','scenario':row['scenario'],'frames':frames,'sameDocument':True}),encoding='utf8')
            result=subject.export_diagnostics(source,temp,[row]);self.assertEqual((result/row['scenario']/'diagnostic-0.png').read_bytes(),(result/row['scenario']/'diagnostic-1.png').read_bytes())
            (leaf/'diagnostic-1.png').write_bytes(b'bad')
            with self.assertRaises(subject.ScopeError):subject.export_diagnostics(source,temp,[row])

    def test_logo_metadata_and_rgb_png_reject_mismatch(self):
        def chunk(kind,data):return struct.pack('>I',len(data))+kind+data+struct.pack('>I',zlib.crc32(kind+data)&0xffffffff)
        raw=bytes((128*3+1)*128);png=b'\x89PNG\r\n\x1a\n'+chunk(b'IHDR',struct.pack('>IIBBBBB',128,128,8,2,0,0,0))+chunk(b'IDAT',zlib.compress(raw))+chunk(b'IEND',b'')
        subject.validate_logo_png(png,128,128)
        with self.assertRaises(subject.ScopeError):subject.validate_logo_png(png+b'extra',128,128)
        with self.assertRaises(subject.ScopeError):subject.validate_logo_png(png,128,127)
        geometry={'viewportWidth':1280,'viewportHeight':800,'cropWidth':128,'cropHeight':128,'dpr':1}
        frames=[{'role':'MOTION_BEFORE_1','sha256':hashlib.sha256(png).hexdigest(),'parentSha256':'b'*64,'geometry':geometry},{'role':'STATIC_AFTER_REDUCE','sha256':hashlib.sha256(png).hexdigest(),'parentSha256':'c'*64,'geometry':dict(geometry)}]
        row={'scenario':'reduce-during-entrance','status':'blocked','cleanup':'closed','nativeBindingVerified':True,'logoReviewRetained':True,'logoReview':frames,'evidence':{'checkpoints':{'effectiveReducedMotion':{'animatedElementAbsent':True},'staticPaint':True}}}
        subject.validate_logo_metadata(row)
        private=[dict(frames[0],rendererBeforeMs=10,rendererAfterMs=20,nativeBeforeFromApplyMs=-30,nativeAfterFromApplyMs=-20),dict(frames[1],rendererBeforeMs=40,rendererAfterMs=50,nativeBeforeFromApplyMs=10,nativeAfterFromApplyMs=20)]
        manifest={'schema':'desktop-entrance-logo-review-v1','scenario':'reduce-during-entrance','frames':private};subject.validate_logo_private_manifest('reduce-during-entrance',frames,manifest)
        for edit in (lambda x:x['frames'][0].update(nativeAfterFromApplyMs=1),lambda x:x['frames'][1].update(rendererBeforeMs=9),lambda x:x['frames'][1].update(nativeBeforeFromApplyMs=-1),lambda x:x['frames'][0].update(sha256='f'*64)):
            bad=copy.deepcopy(manifest);edit(bad)
            with self.assertRaises(subject.ScopeError):subject.validate_logo_private_manifest('reduce-during-entrance',frames,bad)
        bad=copy.deepcopy(row);bad['logoReview'][1]['geometry']['dpr']=2
        with self.assertRaises(subject.ScopeError):subject.validate_logo_metadata(bad)
        bad=copy.deepcopy(row);bad['cleanup']='unconfirmed'
        with self.assertRaises(subject.ScopeError):subject.validate_logo_metadata(bad)

    def test_startup_logo_coverage_requires_bounded_counts_and_selected_custody(self):
        counts={'APP_UNAVAILABLE':1,'WINDOW_UNAVAILABLE':0,'VISIBILITY_UNAVAILABLE':0,'IDENTITY_UNAVAILABLE':0,'UNAVAILABLE':0,'ELIGIBLE':1,'POST_IDENTITY_MISMATCH':1,'POST_GEOMETRY_MISMATCH':0}
        coverage={'source':'x11-root-prelaunch-sampled','armedBeforeLaunch':True,'attempts':3,'counts':counts,'earlier':['UNKNOWN']}
        subject.validate_optional_display_checks({'checkpoints':{'startupLogoCoverage':coverage}},'reduced-startup')
        bad=copy.deepcopy(coverage);bad['attempts']=4
        with self.assertRaises(subject.ScopeError):subject.validate_optional_display_checks({'checkpoints':{'startupLogoCoverage':bad}},'reduced-startup')
        selected=dict(coverage,earlier=[],selected={'selectedIndex':0,'elapsedStartMs':50,'elapsedEndMs':100,'samplePhase':'AFTER_SESSION_RETURN_BEFORE_OWNER_BIND'})
        subject.validate_optional_display_checks({'checkpoints':{'startupLogoCoverage':selected}},'reduced-startup')
        rows=[{'scenario':'reduce-during-entrance','status':'blocked','cleanup':'closed','artifactSha256':SHA},{'scenario':'reduced-startup','status':'blocked','cleanup':'closed','nativeBindingVerified':True,'artifactSha256':SHA,'evidence':{'checkpoints':{'startupLogoCoverage':selected}}}]
        cases={'reduce-during-entrance':'BLOCKED','reduced-startup':'BLOCKED','create-during-entrance':'NOT_RUN','minimum-keyboard-layout':'NOT_RUN','narrow-keyboard-layout':'NOT_RUN'}
        with self.assertRaises(subject.ScopeError):subject.validate_display_checks(rows,cases,SHA,{},'motion-review')

    def test_startup_visible_sample_and_restore_are_bounded(self):
        sample={'source':'x11-root-prelaunch-sampled','armedBeforeLaunch':True,'sampleCount':1,'samplePhase':'AFTER_SESSION_RETURN_BEFORE_OWNER_BIND','elapsedFromSessionRequestMs':400,'staticPainted':True}
        subject.validate_optional_display_checks({'checkpoints':{'startupVisibleSample':sample}},'reduced-startup')
        invalid=copy.deepcopy(sample);invalid['elapsedFromSessionRequestMs']=30001
        with self.assertRaises(subject.ScopeError):subject.validate_optional_display_checks({'checkpoints':{'startupVisibleSample':invalid}},'reduced-startup')
        restore={'source':'gtk-xsettings','elapsedMs':500,'preference':'NO_PREFERENCE','motion':'STATIC_NO_RESTART'}
        subject.validate_optional_display_checks({'checkpoints':{'restoreObservation':restore}},'reduce-during-entrance')
        restore['elapsedMs']=1501
        with self.assertRaises(subject.ScopeError):subject.validate_optional_display_checks({'checkpoints':{'restoreObservation':restore}},'reduce-during-entrance')

    def test_layout_checkpoints_are_scoped_and_true_only(self):
        checkpoints={'createInitial':'BELOW_FOLD','createPointerAfterScroll':'VISIBLE_HIT','createKeyboardFocus':True,'createKeyboardScroll':True,'createFocusPainted':True,'createTrustedEnter':True,'editorTitleFocus':True,'saveFocusPair':True}
        subject.validate_optional_display_checks({'checkpoints':checkpoints},'narrow-keyboard-layout')
        with self.assertRaises(subject.ScopeError):subject.validate_optional_display_checks({'checkpoints':checkpoints},'reduce-during-entrance')
        invalid=dict(checkpoints,createKeyboardFocus=False)
        with self.assertRaises(subject.ScopeError):subject.validate_optional_display_checks({'checkpoints':invalid},'narrow-keyboard-layout')

    def test_narrow_focus_only_requires_selected_row_and_both_initial_visible_controls(self):
        names=('create-during-entrance','reduce-during-entrance','reduced-startup','minimum-keyboard-layout');cases={n:'NOT_RUN' for n in names};cases.update({'capability':'PASS','narrow-keyboard-layout':'PASS'})
        before={'width':600,'height':480,'dpr':1,'rootFontPx':16,'controlFontPx':16,'glyphWidthPx':20,'glyphHeightPx':20};after=dict(before,width=300,height=240)
        scale={'source':'gtk-xsettings','setting':'Xft/DPI','requested':196608,'observed':196608,'units':'dpi-times-1024','nativeClient':{'width':600,'height':480},'before':before,'after':after,'qualification':'NARROWER_CSS'}
        view={'geometry':'FULLY_VISIBLE','registration':'VERIFIED','paint':'VISIBLE'};checkpoints={'textScale':scale,'effectiveViewport':{'width':300,'height':240},'focusObservations':{'create':{'asTabbed':view},'save':{'asTabbed':dict(view)}}}
        checkpoints.update({k:True for k in ('createKeyboardFocus','createFocusPainted','createTrustedEnter','editorTitleFocus','trustedKeyboard','wrapping','verticalScroll','noHorizontalScroll','domFocus')})
        row={'scenario':'narrow-keyboard-layout','status':'pass','cleanup':'closed','artifactSha256':SHA,'nativeBindingVerified':True,'evidence':{'checkpoints':checkpoints}}
        evidence={'capabilityStartup':'VERIFIED','capability':{'liveBinding':True,'loopbackListenersOwned':True,'rendererSandboxObserved':True,'normalCloseAndFamilyZero':True},'ordinaryCloseTraces':{'narrow-keyboard-layout':close_trace()}}
        subject.validate_ordinary_evidence(cases,evidence,'narrow-keyboard-layout');subject.validate_display_checks([row],cases,SHA,{},'narrow-focus')
        for change in (lambda x:x['evidence']['checkpoints']['focusObservations']['save']['asTabbed'].update(paint='UNAVAILABLE'),lambda x:x['evidence']['checkpoints']['textScale']['after'].update(width=301),lambda x:x['evidence']['checkpoints'].pop('trustedKeyboard')):
            bad=copy.deepcopy(row);change(bad)
            with self.assertRaises(subject.ScopeError):subject.validate_display_checks([bad],cases,SHA,{},'narrow-focus')
        wrong=dict(cases,**{'reduce-during-entrance':'PASS'})
        with self.assertRaises(subject.ScopeError):subject.validate_display_checks([row],wrong,SHA,{},'narrow-focus')

if __name__=='__main__':unittest.main()
