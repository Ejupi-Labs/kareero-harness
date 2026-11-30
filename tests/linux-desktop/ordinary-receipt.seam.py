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
NAMES=('a6-early','a6-reduced-startup','a6-inflight','a6-600x480','a6-narrow')

def driver():
    return {'appAbsent':True,'sessionDelete':'RETURNED','deleteClass':'NOT_OBSERVED','deleteStatus':None,'signal':'SENT','driverExitObserved':True,'driverExitCode':0,'driverExitSignal':None,'driverClose':True,'stdoutEof':True,'stderrEof':True,'native':'ABSENT','recovery':'NOT_NEEDED','familyZero':True,'postflight':'PASS','settlement':'NORMAL'}

def close_trace():
    return {'stage':'COMPLETE','identity':'VERIFIED','gesture':'RETURNED','normalAppState':'ABSENT','finalAppState':'ABSENT','appRecovery':'NOT_ATTEMPTED','normalClose':'PROVED','fixtureSettlement':'CLOSED','settingsRestore':'NOT_REQUIRED','driver':driver()}

class OrdinaryProjection(unittest.TestCase):
    def test_capability_and_each_close_are_checked_by_actual_projection(self):
        evidence={'capabilityStartup':'VERIFIED','capability':{'liveBinding':True,'loopbackListenersOwned':True,'rendererSandboxObserved':True,'normalCloseAndFamilyZero':True},'ordinaryCloseTraces':{'a6-early':close_trace()}}
        self.assertIs(subject.validate_ordinary_evidence({'capability':'PASS'},evidence),evidence)
        invalid=copy.deepcopy(evidence);invalid['ordinaryCloseTraces']['a6-early']['normalClose']='UNKNOWN'
        with self.assertRaises(subject.ScopeError):subject.validate_ordinary_evidence({'capability':'PASS'},invalid)
        invalid=copy.deepcopy(evidence);invalid['capability'].pop('rendererSandboxObserved')
        with self.assertRaises(subject.ScopeError):subject.validate_ordinary_evidence({'capability':'PASS'},invalid)

    def test_unconfirmed_preclose_observation_requires_matching_close_identity(self):
        cases={n:'BLOCKED' for n in NAMES}
        rows=[{'scenario':n,'status':'blocked','cleanup':'unconfirmed','artifactSha256':SHA} for n in NAMES]
        rows[0]['evidence']={'preCloseObservation':{'qualification':'LIVE_BOUND_CLOSE_UNCONFIRMED','checkpoints':{'trustedCreateWithinLimit':True}}}
        trace=close_trace();trace.update(stage='APP_WAIT',normalClose='UNKNOWN',fixtureSettlement='UNKNOWN')
        subject.validate_a6(rows,cases,SHA,{'a6-early':trace})
        trace['identity']='UNKNOWN'
        with self.assertRaises(subject.ScopeError):subject.validate_a6(rows,cases,SHA,{'a6-early':trace})
        trace['identity']='VERIFIED';rows[0]['diagnosticFramesRetained']=True;rows[0]['diagnostic']=[{'invalid':'private'}]
        sanitized,_=subject.sanitize_diagnostic_rows(rows)
        with self.assertRaises(subject.ScopeError):subject.validate_a6(sanitized,cases,SHA,{'a6-early':trace})
        rows[0].pop('diagnosticFramesRetained');rows[0].pop('diagnostic');rows[0]['artworkFramesRetained']=True
        with self.assertRaises(subject.ScopeError):subject.validate_a6(rows,cases,SHA,{'a6-early':trace})
        rows[0].pop('artworkFramesRetained');rows[0]['evidence']['preCloseObservation']=None
        with self.assertRaises(subject.ScopeError):subject.validate_a6(rows,cases,SHA,{'a6-early':trace})

    def test_artwork_gate_requires_independent_capability(self):
        rows=[{'scenario':n,'status':'blocked','cleanup':'closed','artifactSha256':SHA} for n in NAMES]
        cases={n:'BLOCKED' for n in NAMES};cases['capability']='BLOCKED'
        isolated={'outcome':'INCOMPLETE','reason':'SCENARIOS_INCOMPLETE','xsettings':'CLOSED'}
        self.assertFalse(subject.artwork_publication_eligible(1,'CLOSED',isolated,cases,rows))
        cases['capability']='PASS'
        self.assertTrue(subject.artwork_publication_eligible(1,'CLOSED',isolated,cases,rows))

    def test_remainder_has_four_ordered_rows_and_inflight_capability(self):
        names=('a6-inflight','a6-reduced-startup','a6-600x480','a6-narrow')
        rows=[{'scenario':n,'status':'blocked','cleanup':'closed','artifactSha256':SHA} for n in names]
        cases={n:'BLOCKED' for n in names};cases.update({'capability':'PASS','a6-early':'NOT_RUN'})
        evidence={'capabilityStartup':'VERIFIED','capability':{'liveBinding':True,'loopbackListenersOwned':True,'rendererSandboxObserved':True,'normalCloseAndFamilyZero':True},'ordinaryCloseTraces':{'a6-inflight':close_trace()}}
        subject.validate_ordinary_evidence(cases,evidence,'a6-inflight')
        subject.validate_a6(rows,cases,SHA,{},'remainder')
        isolated={'outcome':'INCOMPLETE','reason':'SCENARIOS_INCOMPLETE','xsettings':'CLOSED'}
        self.assertTrue(subject.artwork_publication_eligible(1,'CLOSED',isolated,cases,rows,'remainder'))
        with self.assertRaises(subject.ScopeError):subject.validate_a6(list(reversed(rows)),cases,SHA,{},'remainder')
        with self.assertRaises(subject.ScopeError):subject.validate_ordinary_evidence(cases,evidence,'a6-early')
        with self.assertRaises(subject.ScopeError):subject.validate_a6(rows+[{'scenario':'a6-early'}],cases,SHA,{},'remainder')
        replay=dict(cases,**{'a6-early':'PASS'})
        self.assertFalse(subject.artwork_publication_eligible(1,'CLOSED',isolated,replay,rows,'remainder'))
        with self.assertRaises(subject.ScopeError):subject.validate_a6(rows,replay,SHA,{},'remainder')

    def test_motion_has_only_two_ordered_rows_and_untouched_other_cases(self):
        names=('a6-inflight','a6-reduced-startup')
        rows=[{'scenario':n,'status':'blocked','cleanup':'closed','artifactSha256':SHA} for n in names]
        cases={n:'BLOCKED' for n in names};cases.update({'capability':'PASS','a6-early':'NOT_RUN','a6-600x480':'NOT_RUN','a6-narrow':'NOT_RUN'})
        evidence={'capabilityStartup':'VERIFIED','capability':{'liveBinding':True,'loopbackListenersOwned':True,'rendererSandboxObserved':True,'normalCloseAndFamilyZero':True},'ordinaryCloseTraces':{'a6-inflight':close_trace()}}
        subject.validate_ordinary_evidence(cases,evidence,'a6-inflight')
        subject.validate_a6(rows,cases,SHA,{},'motion-review')
        isolated={'outcome':'INCOMPLETE','reason':'SCENARIOS_INCOMPLETE','xsettings':'CLOSED'}
        self.assertTrue(subject.artwork_publication_eligible(1,'CLOSED',isolated,cases,rows,'motion-review'))
        with self.assertRaises(subject.ScopeError):subject.validate_a6(list(reversed(rows)),cases,SHA,{},'motion-review')
        for name in ('a6-early','a6-600x480','a6-narrow'):
            replay=dict(cases);replay[name]='PASS'
            with self.assertRaises(subject.ScopeError):subject.validate_a6(rows,replay,SHA,{},'motion-review')
            self.assertFalse(subject.artwork_publication_eligible(1,'CLOSED',isolated,replay,rows,'motion-review'))
        with self.assertRaises(subject.ScopeError):subject.validate_a6(rows+[{'scenario':'a6-narrow'}],cases,SHA,{},'motion-review')

    def test_create_review_only_allows_narrow_blocked_row(self):
        cases={'capability':'PASS','a6-early':'NOT_RUN','a6-inflight':'NOT_RUN','a6-reduced-startup':'NOT_RUN','a6-600x480':'NOT_RUN','a6-narrow':'BLOCKED'}
        rows=[{'scenario':'a6-narrow','status':'blocked','cleanup':'closed','nativeBindingVerified':True,'artifactSha256':SHA}]
        subject.validate_a6(rows,cases,SHA,{},'create-review')
        isolated={'outcome':'INCOMPLETE','reason':'SCENARIOS_INCOMPLETE','xsettings':'CLOSED'}
        self.assertTrue(subject.artwork_publication_eligible(1,'CLOSED',isolated,cases,rows,'create-review'))
        bad=dict(cases,**{'a6-early':'PASS'})
        with self.assertRaises(subject.ScopeError):subject.validate_a6(rows,bad,SHA,{},'create-review')
        self.assertFalse(subject.artwork_publication_eligible(1,'CLOSED',isolated,bad,rows,'create-review'))
        passed=[dict(rows[0],status='pass')];cases['a6-narrow']='PASS'
        with self.assertRaises(subject.ScopeError):subject.validate_a6(passed,cases,SHA,{},'create-review')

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
        row={'scenario':'a6-narrow','status':'blocked','cleanup':'closed','nativeBindingVerified':True,'evidence':{'checkpoints':checks},'createReviewRetained':True,'createReview':[frame]}
        subject.validate_create_metadata(row)
        for edit in (lambda x:x['createReview'][0]['geometry'].update(clippedEdges=['LEFT','TOP']),lambda x:x['createReview'][0]['timing'].update(tabAtMs=4),lambda x:x['createReview'][0].update(naturalScroll=False),lambda x:x['createReview'][0].update(naturalScroll='unknown'),lambda x:x.update(cleanup='unconfirmed')):
            bad=copy.deepcopy(row);edit(bad)
            with self.assertRaises(subject.ScopeError):subject.validate_create_metadata(bad)
        before={'width':600,'height':480,'dpr':1,'rootFontPx':16,'controlFontPx':16,'glyphWidthPx':20,'glyphHeightPx':20};after=dict(before,width=300,height=240,dpr=2)
        row['artifactSha256']=SHA;row['evidence']['checkpoints']['textScale']={'source':'gtk-xsettings','setting':'Xft/DPI','requested':196608,'observed':196608,'units':'dpi-times-1024','nativeClient':{'width':600,'height':480},'before':before,'after':after,'qualification':'NARROWER_CSS'}
        cases={'a6-early':'NOT_RUN','a6-inflight':'NOT_RUN','a6-reduced-startup':'NOT_RUN','a6-600x480':'NOT_RUN','a6-narrow':'BLOCKED'}
        subject.validate_a6([row],cases,SHA,{},'create-review')
        with self.assertRaises(subject.ScopeError):subject.validate_a6([row],cases,SHA,{},'narrow-focus')

    def test_paired_focus_requires_closed_same_document_ordered_distinct_receipt(self):
        g={'viewportWidth':600,'viewportHeight':480,'maskWidth':128,'maskHeight':128}
        frames=[{'kind':'FOCUS_BANDS','stage':'PAIRED_FOCUS','frameIndex':0,'sha256':'a'*64,'parentSha256':'b'*64,'geometry':g,'before':10,'after':20},{'kind':'FOCUS_BANDS','stage':'PAIRED_FOCUS','frameIndex':1,'sha256':'c'*64,'parentSha256':'d'*64,'geometry':dict(g),'before':21,'after':30}]
        row={'scenario':'a6-600x480','status':'pass','cleanup':'closed','nativeBindingVerified':True,'evidence':{'checkpoints':{'saveFocusPair':True},'focusPixels':12},'diagnosticFramesRetained':True,'diagnosticSameDocument':True,'diagnostic':frames}
        subject.validate_diagnostic_metadata(row)
        for edit in (lambda x:x.pop('diagnosticSameDocument'),lambda x:x['diagnostic'][1].update(before=20),lambda x:x['diagnostic'][1].update(parentSha256='b'*64),lambda x:x.update(cleanup='unconfirmed')):
            bad=copy.deepcopy(row);edit(bad)
            with self.assertRaises(subject.ScopeError):subject.validate_diagnostic_metadata(bad)

    def test_narrow_focus_allows_one_per_role_with_matching_qualified_observation(self):
        g={'viewportWidth':300,'viewportHeight':240,'maskWidth':128,'maskHeight':128};state={'geometry':'FULLY_VISIBLE','registration':'VERIFIED','paint':'VISIBLE'}
        frames=[{'kind':'FOCUS_BANDS','stage':'NARROW_FOCUS','role':'CREATE','phase':'AS_TABBED','frameIndex':0,'sha256':'a'*64,'parentSha256':'b'*64,'geometry':g,'before':10,'after':20},{'kind':'FOCUS_BANDS','stage':'NARROW_FOCUS','role':'SAVE','phase':'AS_TABBED','frameIndex':1,'sha256':'a'*64,'parentSha256':'d'*64,'geometry':dict(g),'before':21,'after':30}]
        row={'scenario':'a6-narrow','status':'pass','cleanup':'closed','nativeBindingVerified':True,'evidence':{'checkpoints':{'focusObservations':{'create':{'asTabbed':state},'save':{'asTabbed':dict(state)}}}},'diagnosticFramesRetained':True,'diagnosticSameDocument':True,'diagnostic':frames}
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
        with tempfile.TemporaryDirectory(prefix='kar13-receipt-seam-') as temporary:
            temp=Path(temporary).resolve();self.assertEqual(temp.parent,Path(tempfile.gettempdir()).resolve());self.assertTrue(temp.name.startswith('kar13-receipt-seam-'))
            source=temp/'diagnostics';leaf=source/'a6-600x480';leaf.mkdir(parents=True)
            g={'viewportWidth':600,'viewportHeight':480,'maskWidth':128,'maskHeight':128};frames=[]
            for i in range(2):
                data=image(bool(i));(leaf/f'diagnostic-{i}.png').write_bytes(data)
                frames.append({'kind':'FOCUS_BANDS','stage':'PAIRED_FOCUS','frameIndex':i,'sha256':hashlib.sha256(data).hexdigest(),'parentSha256':('b' if i==0 else 'd')*64,'geometry':g,'before':10+i*20,'after':20+i*20})
            row={'scenario':'a6-600x480','status':'pass','cleanup':'closed','nativeBindingVerified':True,'evidence':{'checkpoints':{'saveFocusPair':True},'focusPixels':12},'diagnosticFramesRetained':True,'diagnosticSameDocument':True,'diagnostic':frames}
            (leaf/'diagnostic.json').write_text(json.dumps({'schema':'kar13-a6-diagnostic-v1','scenario':row['scenario'],'frames':frames,'sameDocument':True}),encoding='utf8')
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
        with tempfile.TemporaryDirectory(prefix='kar13-receipt-seam-') as temporary:
            temp=Path(temporary).resolve();self.assertEqual(temp.parent,Path(tempfile.gettempdir()).resolve());self.assertTrue(temp.name.startswith('kar13-receipt-seam-'))
            source=temp/'diagnostics';leaf=source/'a6-narrow';leaf.mkdir(parents=True)
            g={'viewportWidth':300,'viewportHeight':240,'maskWidth':128,'maskHeight':128};frames=[]
            for i,role in enumerate(('CREATE','SAVE')):
                (leaf/f'diagnostic-{i}.png').write_bytes(image)
                frames.append({'kind':'FOCUS_BANDS','stage':'NARROW_FOCUS','role':role,'phase':'AS_TABBED','frameIndex':i,'sha256':hashlib.sha256(image).hexdigest(),'parentSha256':('b' if i==0 else 'd')*64,'geometry':g,'before':10+i*20,'after':20+i*20})
            state={'geometry':'FULLY_VISIBLE','registration':'VERIFIED','paint':'VISIBLE'}
            row={'scenario':'a6-narrow','status':'pass','cleanup':'closed','nativeBindingVerified':True,'evidence':{'checkpoints':{'focusObservations':{'create':{'asTabbed':state},'save':{'asTabbed':dict(state)}}}},'diagnosticFramesRetained':True,'diagnosticSameDocument':True,'diagnostic':frames}
            (leaf/'diagnostic.json').write_text(json.dumps({'schema':'kar13-a6-diagnostic-v1','scenario':row['scenario'],'frames':frames,'sameDocument':True}),encoding='utf8')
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
        row={'scenario':'a6-inflight','status':'blocked','cleanup':'closed','nativeBindingVerified':True,'logoReviewRetained':True,'logoReview':frames,'evidence':{'checkpoints':{'effectiveReducedMotion':{'animatedElementAbsent':True},'staticPaint':True}}}
        subject.validate_logo_metadata(row)
        private=[dict(frames[0],rendererBeforeMs=10,rendererAfterMs=20,nativeBeforeFromApplyMs=-30,nativeAfterFromApplyMs=-20),dict(frames[1],rendererBeforeMs=40,rendererAfterMs=50,nativeBeforeFromApplyMs=10,nativeAfterFromApplyMs=20)]
        manifest={'schema':'kar13-logo-review-v1','scenario':'a6-inflight','frames':private};subject.validate_logo_private_manifest('a6-inflight',frames,manifest)
        for edit in (lambda x:x['frames'][0].update(nativeAfterFromApplyMs=1),lambda x:x['frames'][1].update(rendererBeforeMs=9),lambda x:x['frames'][1].update(nativeBeforeFromApplyMs=-1),lambda x:x['frames'][0].update(sha256='f'*64)):
            bad=copy.deepcopy(manifest);edit(bad)
            with self.assertRaises(subject.ScopeError):subject.validate_logo_private_manifest('a6-inflight',frames,bad)
        bad=copy.deepcopy(row);bad['logoReview'][1]['geometry']['dpr']=2
        with self.assertRaises(subject.ScopeError):subject.validate_logo_metadata(bad)
        bad=copy.deepcopy(row);bad['cleanup']='unconfirmed'
        with self.assertRaises(subject.ScopeError):subject.validate_logo_metadata(bad)

    def test_startup_logo_coverage_requires_bounded_counts_and_selected_custody(self):
        counts={'APP_UNAVAILABLE':1,'WINDOW_UNAVAILABLE':0,'VISIBILITY_UNAVAILABLE':0,'IDENTITY_UNAVAILABLE':0,'UNAVAILABLE':0,'ELIGIBLE':1,'POST_IDENTITY_MISMATCH':1,'POST_GEOMETRY_MISMATCH':0}
        coverage={'source':'x11-root-prelaunch-sampled','armedBeforeLaunch':True,'attempts':3,'counts':counts,'earlier':['UNKNOWN']}
        subject.validate_optional_a6({'checkpoints':{'startupLogoCoverage':coverage}},'a6-reduced-startup')
        bad=copy.deepcopy(coverage);bad['attempts']=4
        with self.assertRaises(subject.ScopeError):subject.validate_optional_a6({'checkpoints':{'startupLogoCoverage':bad}},'a6-reduced-startup')
        selected=dict(coverage,earlier=[],selected={'selectedIndex':0,'elapsedStartMs':50,'elapsedEndMs':100,'samplePhase':'AFTER_SESSION_RETURN_BEFORE_OWNER_BIND'})
        subject.validate_optional_a6({'checkpoints':{'startupLogoCoverage':selected}},'a6-reduced-startup')
        rows=[{'scenario':'a6-inflight','status':'blocked','cleanup':'closed','artifactSha256':SHA},{'scenario':'a6-reduced-startup','status':'blocked','cleanup':'closed','nativeBindingVerified':True,'artifactSha256':SHA,'evidence':{'checkpoints':{'startupLogoCoverage':selected}}}]
        cases={'a6-inflight':'BLOCKED','a6-reduced-startup':'BLOCKED','a6-early':'NOT_RUN','a6-600x480':'NOT_RUN','a6-narrow':'NOT_RUN'}
        with self.assertRaises(subject.ScopeError):subject.validate_a6(rows,cases,SHA,{},'motion-review')

    def test_startup_visible_sample_and_restore_are_bounded(self):
        sample={'source':'x11-root-prelaunch-sampled','armedBeforeLaunch':True,'sampleCount':1,'samplePhase':'AFTER_SESSION_RETURN_BEFORE_OWNER_BIND','elapsedFromSessionRequestMs':400,'staticPainted':True}
        subject.validate_optional_a6({'checkpoints':{'startupVisibleSample':sample}},'a6-reduced-startup')
        invalid=copy.deepcopy(sample);invalid['elapsedFromSessionRequestMs']=30001
        with self.assertRaises(subject.ScopeError):subject.validate_optional_a6({'checkpoints':{'startupVisibleSample':invalid}},'a6-reduced-startup')
        restore={'source':'gtk-xsettings','elapsedMs':500,'preference':'NO_PREFERENCE','motion':'STATIC_NO_RESTART'}
        subject.validate_optional_a6({'checkpoints':{'restoreObservation':restore}},'a6-inflight')
        restore['elapsedMs']=1501
        with self.assertRaises(subject.ScopeError):subject.validate_optional_a6({'checkpoints':{'restoreObservation':restore}},'a6-inflight')

    def test_layout_checkpoints_are_scoped_and_true_only(self):
        checkpoints={'createInitial':'BELOW_FOLD','createPointerAfterScroll':'VISIBLE_HIT','createKeyboardFocus':True,'createKeyboardScroll':True,'createFocusPainted':True,'createTrustedEnter':True,'editorTitleFocus':True,'saveFocusPair':True}
        subject.validate_optional_a6({'checkpoints':checkpoints},'a6-narrow')
        with self.assertRaises(subject.ScopeError):subject.validate_optional_a6({'checkpoints':checkpoints},'a6-inflight')
        invalid=dict(checkpoints,createKeyboardFocus=False)
        with self.assertRaises(subject.ScopeError):subject.validate_optional_a6({'checkpoints':invalid},'a6-narrow')

    def test_narrow_focus_only_requires_selected_row_and_both_initial_visible_controls(self):
        names=('a6-early','a6-inflight','a6-reduced-startup','a6-600x480');cases={n:'NOT_RUN' for n in names};cases.update({'capability':'PASS','a6-narrow':'PASS'})
        before={'width':600,'height':480,'dpr':1,'rootFontPx':16,'controlFontPx':16,'glyphWidthPx':20,'glyphHeightPx':20};after=dict(before,width=300,height=240)
        scale={'source':'gtk-xsettings','setting':'Xft/DPI','requested':196608,'observed':196608,'units':'dpi-times-1024','nativeClient':{'width':600,'height':480},'before':before,'after':after,'qualification':'NARROWER_CSS'}
        view={'geometry':'FULLY_VISIBLE','registration':'VERIFIED','paint':'VISIBLE'};checkpoints={'textScale':scale,'effectiveViewport':{'width':300,'height':240},'focusObservations':{'create':{'asTabbed':view},'save':{'asTabbed':dict(view)}}}
        checkpoints.update({k:True for k in ('createKeyboardFocus','createFocusPainted','createTrustedEnter','editorTitleFocus','trustedKeyboard','wrapping','verticalScroll','noHorizontalScroll','domFocus')})
        row={'scenario':'a6-narrow','status':'pass','cleanup':'closed','artifactSha256':SHA,'nativeBindingVerified':True,'evidence':{'checkpoints':checkpoints}}
        evidence={'capabilityStartup':'VERIFIED','capability':{'liveBinding':True,'loopbackListenersOwned':True,'rendererSandboxObserved':True,'normalCloseAndFamilyZero':True},'ordinaryCloseTraces':{'a6-narrow':close_trace()}}
        subject.validate_ordinary_evidence(cases,evidence,'a6-narrow');subject.validate_a6([row],cases,SHA,{},'narrow-focus')
        for change in (lambda x:x['evidence']['checkpoints']['focusObservations']['save']['asTabbed'].update(paint='UNAVAILABLE'),lambda x:x['evidence']['checkpoints']['textScale']['after'].update(width=301),lambda x:x['evidence']['checkpoints'].pop('trustedKeyboard')):
            bad=copy.deepcopy(row);change(bad)
            with self.assertRaises(subject.ScopeError):subject.validate_a6([bad],cases,SHA,{},'narrow-focus')
        wrong=dict(cases,**{'a6-inflight':'PASS'})
        with self.assertRaises(subject.ScopeError):subject.validate_a6([row],wrong,SHA,{},'narrow-focus')

if __name__=='__main__':unittest.main()
