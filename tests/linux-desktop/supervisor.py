"""Outer Actions supervisor. No product process runs with setup privilege."""
import hashlib
import ipaddress
import json
import math
import os
import re
from pathlib import Path
import shutil
import socket
import stat
import subprocess
import sys
import tempfile
import time
import uuid
import struct
import zlib
from fractions import Fraction
import baseline

class ScopeError(Exception):
    pass

def sha(path):
    h=hashlib.sha256()
    with path.open('rb') as f:
        for b in iter(lambda:f.read(65536),b''):
            h.update(b)
    return h.hexdigest()

def verify_animated_asset(path):
    if path.is_symlink() or not path.is_file() or path.stat().st_size>4*1024*1024 or sha(path)!='ba8861e982324c7c5d2bde8c4a10d7dee36da909b778016f1b29cf69008ce02d':
        raise ScopeError('ANIMATED_ART_IDENTITY_MISMATCH')
    data=path.read_bytes()
    if data[:8]!=b'\x89PNG\r\n\x1a\n':raise ScopeError('ANIMATED_ART_METADATA_INVALID')
    at=8;header=False;animation=None;durations=[];ended=False
    while at+12<=len(data):
        size=struct.unpack_from('>I',data,at)[0];end=at+size+12
        if end>len(data):raise ScopeError('ANIMATED_ART_METADATA_INVALID')
        kind=data[at+4:at+8];value=data[at+8:at+8+size]
        if zlib.crc32(kind+value)&0xffffffff!=struct.unpack_from('>I',data,at+8+size)[0]:raise ScopeError('ANIMATED_ART_METADATA_INVALID')
        if kind==b'IHDR':
            if header or at!=8 or len(value)!=13 or struct.unpack_from('>II',value)!=(640,640):raise ScopeError('ANIMATED_ART_METADATA_INVALID')
            header=True
        elif kind==b'acTL':
            if animation is not None or len(value)!=8:raise ScopeError('ANIMATED_ART_METADATA_INVALID')
            animation=struct.unpack('>II',value)
        elif kind==b'fcTL':
            if len(value)!=26:raise ScopeError('ANIMATED_ART_METADATA_INVALID')
            num,den=struct.unpack_from('>HH',value,20);durations.append(Fraction(num,den or 100))
        elif kind==b'IEND':
            if size or end!=len(data):raise ScopeError('ANIMATED_ART_METADATA_INVALID')
            ended=True
        at=end
        if ended:break
    if not header or not ended or animation!=(171,1) or len(durations)!=171 or sum(durations,Fraction())!=Fraction(9,2):raise ScopeError('ANIMATED_ART_METADATA_INVALID')

def owned_copy(source,destination):
    if source.is_symlink() or not source.is_file():
        raise ScopeError('INPUT_UNSAFE')
    with source.open('rb') as inp, destination.open('xb') as out:
        shutil.copyfileobj(inp,out)
    if sha(source)!=sha(destination):
        raise ScopeError('COPY_MISMATCH')
    destination.chmod(0o700)

def command(args):
    p=subprocess.run(args,stdout=subprocess.PIPE,stderr=subprocess.PIPE,check=False)
    if p.returncode:
        raise ScopeError('SCOPE_SETUP_EXIT_'+str(abs(p.returncode)))
    return p.stdout

def online(ip):
    try:
        with socket.create_connection((ip,443),timeout=5): return True
    except OSError: return False

def outside_after_due(target,scope_exit,timed_out):
    return target is not None and scope_exit is not None and not timed_out

def validate_offline_control(loopback,control,owned):
    if (loopback is not None and loopback is not True) or control not in ('NOT_RUN','NO_ROUTE','REACHABLE','UNKNOWN') or owned not in ('not-launched','closed','unknown') or (control!='NOT_RUN' and loopback is not True):
        raise ScopeError('OFFLINE_RECEIPT_INVALID')

def validate_protocol_trace(trace):
    required={'phase','focusReady','actionReturned','validationObserved'};optional={'guardStage','protocol','primaryProtocol','primaryCode','operationReturned'}
    phases={'FOCUS_OBSERVE','FOCUS_READY','FOCUS_TAB','SUBMIT_ACTION','SUBMIT_RETURNED','VALIDATION_OBSERVE','VALIDATION_CONFIRMED','POST_SAVE_CONTROL','STORE_READ'}
    if not isinstance(trace,dict) or not required<=set(trace) or set(trace)-(required|optional) or trace['phase'] not in phases or any(type(trace[k]) is not bool for k in ('focusReady','actionReturned','validationObserved')) or (trace['actionReturned'] and not trace['focusReady']) or (trace['validationObserved'] and not trace['actionReturned']):raise ScopeError('OFFLINE_RECEIPT_INVALID')
    if 'guardStage' in trace and trace['guardStage'] not in ('BEFORE_BIND','REQUEST','AFTER_BIND'):raise ScopeError('OFFLINE_RECEIPT_INVALID')
    if 'operationReturned' in trace and (trace['operationReturned'] is not True or trace.get('guardStage')!='AFTER_BIND'):raise ScopeError('OFFLINE_RECEIPT_INVALID')
    if 'primaryCode' in trace and trace['primaryCode'] not in ('DRIVER_RESPONSE_INVALID','DRIVER_RESPONSE_INCOMPLETE','DRIVER_RESPONSE_TIMEOUT','DRIVER_TRANSPORT_FAILED'):raise ScopeError('OFFLINE_RECEIPT_INVALID')
    if 'primaryProtocol' in trace and ('primaryCode' not in trace or trace.get('guardStage')!='AFTER_BIND'):raise ScopeError('OFFLINE_RECEIPT_INVALID')
    errors={'NONE','OTHER','INVALID_ARGUMENT','INVALID_SESSION_ID','JAVASCRIPT_ERROR','NO_SUCH_WINDOW','NO_SUCH_ELEMENT','STALE_ELEMENT_REFERENCE','ELEMENT_NOT_INTERACTABLE','MOVE_TARGET_OUT_OF_BOUNDS','SCRIPT_TIMEOUT','TIMEOUT','UNKNOWN_COMMAND','UNKNOWN_ERROR','UNSUPPORTED_OPERATION'}
    for key in ('protocol','primaryProtocol'):
        if key not in trace:continue
        p=trace[key];fields={'client','operation','classification','status','webdriverError','requestFinished','responseReceived','responseComplete'}
        if not isinstance(p,dict) or set(p)!=fields or p['client'] not in ('DRIVER','OWNER') or p['operation'] not in ('EXECUTE_SYNC','ACTIONS','STATUS','SESSION_CREATE','WINDOW','SESSION_DELETE','OTHER') or p['classification'] not in ('HTTP_ERROR','MALFORMED_JSON','INVALID_ENVELOPE','INVALID_STATUS','OVERSIZE','INCOMPLETE','TIMEOUT','TRANSPORT') or p['webdriverError'] not in errors or any(type(p[k]) is not bool for k in ('requestFinished','responseReceived','responseComplete')) or (p['status'] is not None and (type(p['status']) is not int or not 100<=p['status']<=599)) or (p['responseComplete'] and not p['responseReceived']) or (p['responseReceived'] and p['status'] is None):raise ScopeError('OFFLINE_RECEIPT_INVALID')

def validate_close_traces(traces):
    fields={'case','appAbsent','sessionDelete','deleteClass','deleteStatus','signal','driverExitObserved','driverExitCode','driverExitSignal','driverClose','stdoutEof','stderrEof','native','recovery','familyZero','postflight','settlement'}
    if not isinstance(traces,list) or len(traces)>5:raise ScopeError('OFFLINE_RECEIPT_INVALID')
    qualified=[]
    for t in traces:
        if not isinstance(t,dict) or set(t)!=fields or t['case'] not in ('capability','inputValidation','goalSaving','coldReopen','lockedSaveRetry') or any(type(t[k]) is not bool for k in ('appAbsent','driverExitObserved','driverClose','stdoutEof','stderrEof','familyZero')):raise ScopeError('OFFLINE_RECEIPT_INVALID')
        if t['sessionDelete'] not in ('NOT_ATTEMPTED','RETURNED','REJECTED','UNKNOWN') or t['deleteClass'] not in ('NOT_OBSERVED','HTTP_ERROR','MALFORMED_JSON','INVALID_ENVELOPE','INVALID_STATUS','OVERSIZE','INCOMPLETE','TIMEOUT','TRANSPORT') or (t['deleteStatus'] is not None and (type(t['deleteStatus']) is not int or not 100<=t['deleteStatus']<=599)) or t['signal'] not in ('NOT_ATTEMPTED','SENT','NOT_SENT','ALREADY_EXITED','UNKNOWN') or t['native'] not in ('UNKNOWN','PRESENT','ABSENT') or t['recovery'] not in ('NOT_NEEDED','ALREADY_ABSENT','ALREADY_EXITED','SIGNALED_EXITED','SIGNALED_PENDING','UNKNOWN') or t['postflight'] not in ('NOT_RUN','PASS') or t['settlement'] not in ('UNKNOWN','NORMAL','DRIVER_RECOVERY'):raise ScopeError('OFFLINE_RECEIPT_INVALID')
        if (t['driverExitCode'] is not None and (type(t['driverExitCode']) is not int or not 0<=t['driverExitCode']<=255)) or t['driverExitSignal'] not in (None,'SIGTERM','SIGKILL','SIGINT','SIGQUIT','SIGABRT','SIGSEGV','SIGPIPE','SIGHUP','OTHER'):raise ScopeError('OFFLINE_RECEIPT_INVALID')
        if not t['driverExitObserved'] and (t['driverExitCode'] is not None or t['driverExitSignal'] is not None or t['driverClose']):raise ScopeError('OFFLINE_RECEIPT_INVALID')
        terminal=t['driverExitObserved'] and ((t['driverExitCode'] is not None) != (t['driverExitSignal'] is not None))
        ok=t['appAbsent'] and t['signal'] in ('SENT','ALREADY_EXITED','NOT_SENT') and terminal and t['driverClose'] and t['stdoutEof'] and t['stderrEof'] and t['native']=='ABSENT' and t['recovery']!='UNKNOWN' and t['familyZero'] and t['postflight']=='PASS' and t['settlement'] in ('NORMAL','DRIVER_RECOVERY')
        if t['settlement']=='NORMAL' and (t['sessionDelete']!='RETURNED' or t['recovery']!='NOT_NEEDED' or t['driverExitCode']!=0 or t['signal']=='NOT_SENT'):raise ScopeError('OFFLINE_RECEIPT_INVALID')
        if t['postflight']!='PASS' and t['settlement']!='UNKNOWN':raise ScopeError('OFFLINE_RECEIPT_INVALID')
        if t['postflight']=='PASS' and not ok:raise ScopeError('OFFLINE_RECEIPT_INVALID')
        qualified.append(ok)
    return qualified

def validate_ordinary_close(trace):
    keys={'stage','identity','gesture','normalAppState','finalAppState','appRecovery','normalClose','fixtureSettlement','settingsRestore','driver'}
    states={'ABSENT','EXITED','ZOMBIE','RUNNING','UNKNOWN'}
    if not isinstance(trace,dict) or set(trace)!=keys or trace['stage'] not in ('PREVALIDATE','GESTURE','APP_WAIT','SESSION_DELETE','DRIVER_SIGNAL','DRIVER_TERMINAL','FAMILY_BASELINE','CUSTODY_POSTFLIGHT','SETTINGS_RESTORE','COMPLETE') or trace['identity'] not in ('VERIFIED','UNKNOWN') or trace['gesture'] not in ('NOT_ATTEMPTED','ATTEMPTED','RETURNED','FAILED','UNKNOWN') or trace['normalAppState'] not in states or trace['finalAppState'] not in states or trace['appRecovery'] not in ('NOT_ATTEMPTED','ALREADY_ABSENT','ALREADY_EXITED','SIGNALED_EXITED','SIGNALED_PENDING','UNKNOWN') or trace['normalClose'] not in ('PROVED','UNKNOWN') or trace['fixtureSettlement'] not in ('CLOSED','UNKNOWN') or trace['settingsRestore'] not in ('NOT_REQUIRED','RESTORED','UNKNOWN') or not isinstance(trace['driver'],dict):raise ScopeError('SCOPE_RECEIPT_INVALID')
    if trace['identity']!='VERIFIED' and trace['gesture']!='NOT_ATTEMPTED':raise ScopeError('SCOPE_RECEIPT_INVALID')
    if trace['normalClose']=='PROVED' and (trace['identity']!='VERIFIED' or trace['gesture']!='RETURNED' or trace['normalAppState']!='ABSENT' or trace['appRecovery']!='NOT_ATTEMPTED'):raise ScopeError('SCOPE_RECEIPT_INVALID')
    if 'case' in trace['driver']:raise ScopeError('SCOPE_RECEIPT_INVALID')
    closed=validate_close_traces([{'case':'capability',**trace['driver']}])[0]
    if trace['fixtureSettlement']=='CLOSED' and (not closed or trace['finalAppState']!='ABSENT' or trace['settingsRestore']=='UNKNOWN'):raise ScopeError('SCOPE_RECEIPT_INVALID')
    return closed

def validate_ordinary_evidence(cases,evidence,first_scenario='create-during-entrance'):
    if first_scenario not in ('create-during-entrance','reduce-during-entrance','narrow-keyboard-layout'):raise ScopeError('SCOPE_RECEIPT_INVALID')
    if first_scenario in ('reduce-during-entrance','narrow-keyboard-layout') and cases.get('create-during-entrance')!='NOT_RUN':raise ScopeError('SCOPE_RECEIPT_INVALID')
    if not isinstance(evidence,dict) or set(evidence)-{'capability','capabilityStartup','ordinaryCloseTraces','coldReopen','lockedSaveRetry'}:raise ScopeError('SCOPE_RECEIPT_INVALID')
    traces=evidence.get('ordinaryCloseTraces',{});scenarios={'create-during-entrance','reduced-startup','reduce-during-entrance','minimum-keyboard-layout','narrow-keyboard-layout'}
    if not isinstance(traces,dict) or set(traces)-scenarios:raise ScopeError('SCOPE_RECEIPT_INVALID')
    if first_scenario=='reduce-during-entrance' and 'create-during-entrance' in traces:raise ScopeError('SCOPE_RECEIPT_INVALID')
    if first_scenario=='narrow-keyboard-layout' and set(traces)-{'narrow-keyboard-layout'}:raise ScopeError('SCOPE_RECEIPT_INVALID')
    for trace in traces.values():validate_ordinary_close(trace)
    startup=evidence.get('capabilityStartup');cap=evidence.get('capability')
    if startup not in (None,'VERIFIED'):raise ScopeError('SCOPE_RECEIPT_INVALID')
    if cap is not None:
        required={'liveBinding','loopbackListenersOwned','rendererSandboxObserved'};keys=required|{'normalCloseAndFamilyZero'}
        if not isinstance(cap,dict) or not required<=set(cap) or set(cap)-keys or any(v is not True for v in cap.values()) or startup!='VERIFIED':raise ScopeError('SCOPE_RECEIPT_INVALID')
    elif startup is not None:raise ScopeError('SCOPE_RECEIPT_INVALID')
    if cases.get('capability')=='PASS':
        t=traces.get(first_scenario)
        if startup!='VERIFIED' or cap!={'liveBinding':True,'loopbackListenersOwned':True,'rendererSandboxObserved':True,'normalCloseAndFamilyZero':True} or not t or t['identity']!='VERIFIED' or t['gesture']!='RETURNED' or t['normalAppState']!='ABSENT' or t['normalClose']!='PROVED' or t['appRecovery']!='NOT_ATTEMPTED' or t['fixtureSettlement']!='CLOSED' or not validate_ordinary_close(t):raise ScopeError('SCOPE_RECEIPT_INVALID')
    elif cap and 'normalCloseAndFamilyZero' in cap:raise ScopeError('SCOPE_RECEIPT_INVALID')
    return evidence

def validate_acceptance_receipt(isolated):
    names=('capability','inputValidation','goalSaving','coldReopen','lockedSaveRetry');cases=isolated.get('caseStatus');evidence=isolated.get('caseEvidence')
    if not isinstance(cases,dict) or set(cases)!=set(names) or any(v not in ('PASS','FAIL','BLOCKED','NOT_RUN') for v in cases.values()) or not isinstance(evidence,dict) or set(evidence)-{'offlineChecks','coldReopen','lockedSaveRetry','validationTrace','closeTraces'}:raise ScopeError('OFFLINE_RECEIPT_INVALID')
    traces=evidence.get('closeTraces',[]);closed=validate_close_traces(traces)
    if 'validationTrace' in evidence:
        if cases['inputValidation'] in ('PASS','NOT_RUN'):raise ScopeError('OFFLINE_RECEIPT_INVALID')
        validate_protocol_trace(evidence['validationTrace'])
    if ('coldReopen' in evidence)!=(cases['coldReopen']=='PASS') or ('lockedSaveRetry' in evidence)!=(cases['lockedSaveRetry']=='PASS'):raise ScopeError('OFFLINE_RECEIPT_INVALID')
    checks=evidence.get('offlineChecks',{})
    expected={'capabilityLaunch','initialLaunch','validationSaveBefore','validationSaveAfter','titleSaveBefore','titleSaveAfter','titleReopenLaunch','titleReopenConfirmed','multilineSaveBefore','multilineSaveAfter','multilineReopenLaunch','multilineReopenConfirmed','retryLaunch','lockedSaveBefore','lockedSaveAfter','retryBefore','retryAfter'}
    fixed={'inside':'NO_ROUTE','routes':'LOOPBACK_IPV4_IPV6','proxy':'NONE_OBSERVED','inet':'NO_NONLOOPBACK_OBSERVED','localIpc':'UNKNOWN','hostIpcRelay':'NOT_MEASURED'}
    if not isinstance(checks,dict) or set(checks)-expected or any(value!=fixed for value in checks.values()):raise ScopeError('OFFLINE_RECEIPT_INVALID')
    validation={'capabilityLaunch','initialLaunch','validationSaveBefore','validationSaveAfter'}
    saving=validation|{'titleSaveBefore','titleSaveAfter','multilineSaveBefore','multilineSaveAfter'}
    coldReopen=saving|{'titleReopenLaunch','titleReopenConfirmed','multilineReopenLaunch','multilineReopenConfirmed'}
    if cases['inputValidation']=='PASS' and (cases['capability']!='PASS' or not validation<=set(checks)):raise ScopeError('OFFLINE_RECEIPT_INVALID')
    if cases['goalSaving']=='PASS' and (cases['inputValidation']!='PASS' or not saving<=set(checks)):raise ScopeError('OFFLINE_RECEIPT_INVALID')
    if cases['coldReopen']=='PASS':
        row=evidence.get('coldReopen');keys={'sameStore','stableIdsAndFields','coldExits','rowCounts','titleOnlyMostRecent','multilineMostRecent'}
        if cases['goalSaving']!='PASS' or not coldReopen<=set(checks) or len(traces)<4 or [t['case'] for t in traces[:4]]!=['capability','coldReopen','coldReopen','coldReopen'] or not all(closed[:4]) or not isinstance(row,dict) or set(row)!=keys or any(row[k] is not True for k in ('sameStore','stableIdsAndFields','titleOnlyMostRecent','multilineMostRecent')) or type(row['coldExits']) is not int or row['coldExits']!=2 or not isinstance(row['rowCounts'],list) or len(row['rowCounts'])!=3 or any(type(n) is not int for n in row['rowCounts']) or row['rowCounts']!=[0,1,2]:raise ScopeError('OFFLINE_RECEIPT_INVALID')
    if cases['lockedSaveRetry']=='PASS':
        row=evidence.get('lockedSaveRetry')
        if cases['coldReopen']!='PASS' or not expected<=set(checks) or len(traces)!=5 or traces[4]['case']!='lockedSaveRetry' or not closed[4] or not isinstance(row,dict) or set(row)!={'holdMs','lockLiveThroughReadback','unchangedWhileLocked','oneRetryRow','existingRowsPreserved','unchangedFormRetry','beforeRows','afterRows'} or not finite_number(row['holdMs']) or row['holdMs']<500 or any(row[k] is not True for k in ('lockLiveThroughReadback','unchangedWhileLocked','oneRetryRow','existingRowsPreserved','unchangedFormRetry')) or type(row['beforeRows']) is not int or row['beforeRows']!=2 or type(row['afterRows']) is not int or row['afterRows']!=3:raise ScopeError('OFFLINE_RECEIPT_INVALID')
    limit=isolated.get('caseLimit')
    if limit is not None and (not isinstance(limit,str) or not re.fullmatch('[A-Z0-9_]{1,64}',limit)):raise ScopeError('OFFLINE_RECEIPT_INVALID')
    return cases,evidence,limit

def cold_reopen_accepted(cases,limit):
    if cases['coldReopen']=='NOT_RUN':return 'NOT_RUN'
    if cases['coldReopen']!='PASS':return 'INCOMPLETE'
    product_failures={'LOCKED_STORE_ROWS_MISMATCH','LOCKED_SAVE_ROWS_MISMATCH','RETRY_ROWS_MISMATCH'}
    if cases['lockedSaveRetry']=='PASS' and limit is None:return 'PASS'
    if cases['lockedSaveRetry']=='FAIL' and limit in product_failures:return 'PASS'
    return 'INCOMPLETE'

def read_progress(directory):
    fixed={'shell-enter','namespaces-verified','mounts-ready','drop-attempt','drop-ready','display-ready','display-stop-attempt','display-wm-closed','display-closed',
           'node-start','scope-verified','control-complete','cases-start','cases-complete','display-checks-start','display-checks-complete','result-ready',
           'case-capability-pass','case-input-validation-start','case-input-validation-pass','case-goal-saving-start','case-goal-saving-pass','case-cold-reopen-first-close','case-cold-reopen-first-reopen',
           'case-cold-reopen-second-close','case-cold-reopen-pass','case-locked-save-retry-start','case-locked-save-retry-lock-held','case-locked-save-retry-save-attempt','case-locked-save-retry-failure-observed',
           'case-locked-save-retry-lock-released','case-locked-save-retry-retry','case-locked-save-retry-pass'}
    owner=re.compile(r'owner-(?:0[1-9]|1[0-6])-(?:capability|core|create-during-entrance|reduced-startup|reduce-during-entrance|minimum-keyboard-layout|narrow-keyboard-layout)-(?:start|baseline-ready|driver-spawned|driver-ready|session-request|session-created|audit-passed|window-ready|close-start|close-done|startup-delete-attempt|startup-delete-returned|startup-driver-signaled|startup-driver-closed|startup-scope-zero)')
    names=sorted(p.name for p in directory.iterdir())
    if len(names)>160 or any(n not in fixed and not owner.fullmatch(n) for n in names): raise ScopeError('PROGRESS_INVALID')
    valid=[]
    for name in names:
        try:
            fd=os.open(directory/name,os.O_RDONLY|os.O_NOFOLLOW|os.O_NONBLOCK)
            try:
                st=os.fstat(fd)
                if not stat.S_ISREG(st.st_mode) or st.st_uid!=os.getuid() or st.st_size!=2: continue
                if os.read(fd,3)==b'1\n': valid.append(name)
            finally: os.close(fd)
        except FileNotFoundError: continue
    return valid

def validate_nonimage_create(rows,cases,evidence):
    forbidden={'artworkFramesRetained','artwork','diagnosticFramesRetained','diagnostic','diagnosticSameDocument',
               'logoReviewRetained','logoReview','createReviewRetained','createReview'}
    if not isinstance(rows,list) or len(rows)!=1 or not isinstance(rows[0],dict) or forbidden.intersection(rows[0]):
        raise ScopeError('NONIMAGE_RECEIPT_INVALID')
    row=rows[0]; data=row.get('evidence',{})
    if set(row)-{'scenario','status','cleanup','artifactSha256','nativeBindingVerified','evidence','reason'} or ('nativeBindingVerified' in row and type(row['nativeBindingVerified']) is not bool):
        raise ScopeError('NONIMAGE_RECEIPT_INVALID')
    if not isinstance(data,dict) or set(data)-{'checkpoints','ownerTiming','preCloseObservation'}:
        raise ScopeError('NONIMAGE_RECEIPT_INVALID')
    if 'ownerTiming' in data and (not isinstance(data['ownerTiming'],dict) or data['ownerTiming'].get('captureMs')!=0):
        raise ScopeError('NONIMAGE_RECEIPT_INVALID')
    pre=data.get('preCloseObservation')
    if pre is not None and (not isinstance(pre,dict) or set(pre)!={'qualification','checkpoints'}
        or pre['qualification']!='LIVE_BOUND_CLOSE_UNCONFIRMED' or not isinstance(pre['checkpoints'],dict)
        or set(pre['checkpoints'])-{'effectiveViewport','textScale'}):
        raise ScopeError('NONIMAGE_RECEIPT_INVALID')
    checks=data.get('checkpoints',{})
    if not isinstance(checks,dict) or set(checks)-{'textScale','effectiveViewport','createKeyboardFocus','createKeyboardScroll','focusObservations'}:
        raise ScopeError('NONIMAGE_RECEIPT_INVALID')
    focus=checks.get('focusObservations')
    if focus is not None:
        if (not isinstance(focus,dict) or set(focus)!={'create'} or not isinstance(focus['create'],dict)
            or set(focus['create'])!={'asTabbed'} or checks.get('createKeyboardFocus') is not True
            or checks.get('effectiveViewport')!={'width':300,'height':240}
            or row.get('status')!='pass' or row.get('cleanup')!='closed' or row.get('nativeBindingVerified') is not True
            or not isinstance(cases,dict) or cases.get('capability')!='PASS'):
            raise ScopeError('NONIMAGE_RECEIPT_INVALID')
        scale=checks.get('textScale'); observation=focus['create']['asTabbed']
        if (not isinstance(scale,dict) or scale.get('source')!='gtk-xsettings' or scale.get('setting')!='Xft/DPI'
            or scale.get('requested')!=196608 or scale.get('observed')!=196608 or scale.get('units')!='dpi-times-1024'
            or scale.get('nativeClient')!={'width':600,'height':480} or scale.get('qualification') not in ('TEXT_200','NARROWER_CSS')
            or not isinstance(scale.get('after'),dict) or any(scale['after'].get(k)!=v for k,v in {'width':300,'height':240,'dpr':2}.items())
            or not isinstance(observation,dict) or set(observation)!={'geometry','registration','paint'}
            or observation['geometry'] not in ('FULLY_VISIBLE','CLIPPED','OUTSIDE')
            or observation['registration']!='UNAVAILABLE' or observation['paint']!='UNAVAILABLE'):
            raise ScopeError('NONIMAGE_RECEIPT_INVALID')
        validate_ordinary_evidence(cases,evidence,'narrow-keyboard-layout')
        if evidence['ordinaryCloseTraces']['narrow-keyboard-layout']['settingsRestore']!='RESTORED':raise ScopeError('NONIMAGE_RECEIPT_INVALID')
    if row.get('status')=='pass' and focus is None:
        raise ScopeError('NONIMAGE_RECEIPT_INVALID')
    return rows


def validate_nonimage_terminal(cases,isolated,facts,timed_out):
    outcome=isolated.get('outcome');status=cases.get('narrow-keyboard-layout')
    if 'caseLimit' in isolated or isolated.get('reason') not in ('NONE','SCENARIOS_INCOMPLETE','DISPLAY_RECEIPT_INCOMPLETE','OWNED_LIFECYCLE_UNKNOWN','XSETTINGS_LIFECYCLE_UNKNOWN','ISOLATED_CAPABILITY_UNAVAILABLE'):
        raise ScopeError('NONIMAGE_TERMINAL_UNAVAILABLE')
    if outcome=='PASS':
        if (status!='PASS' or cases.get('capability')!='PASS' or isolated.get('reason')!='NONE'
            or isolated.get('xsettings')!='CLOSED' or timed_out is not False
            or facts.get('scopeExit')!=0 or facts.get('displayHandback')!='CLOSED'):
            raise ScopeError('NONIMAGE_TERMINAL_UNAVAILABLE')
    elif isolated.get('reason')=='NONE' or status=='PASS' or (timed_out is False and facts.get('scopeExit')==0):
        raise ScopeError('NONIMAGE_TERMINAL_UNAVAILABLE')


def export_artwork(source, temp, statuses, display_rows):
    expected={name for name in ('create-during-entrance','reduce-during-entrance') if statuses.get(name)=='PASS'}
    if source.is_symlink(): raise ScopeError('ARTWORK_CUSTODY_UNKNOWN')
    if not source.is_dir():
        if expected or source.exists(): raise ScopeError('ARTWORK_CUSTODY_UNKNOWN')
        return None
    leaves=sorted(p.name for p in source.iterdir())
    if set(leaves)!=expected: raise ScopeError('ARTWORK_CUSTODY_UNKNOWN')
    if not leaves: return None
    out=Path(tempfile.mkdtemp(prefix='kareero-desktop-artwork-',dir=temp));out.chmod(0o700)
    for name in leaves:
        src=source/name;dst=out/name
        if src.is_symlink() or not src.is_dir():raise ScopeError('ARTWORK_CUSTODY_UNKNOWN')
        meta_path=src/'entrance-artwork.json'
        if meta_path.is_symlink() or meta_path.stat().st_size>4096: raise ScopeError('ARTWORK_CUSTODY_UNKNOWN')
        meta=json.loads(meta_path.read_text(encoding='utf8'))
        if not isinstance(meta,dict):raise ScopeError('ARTWORK_CUSTODY_UNKNOWN')
        kind=meta.get('kind');count=1 if kind=='asset-matched-intermediate' else 2 if kind=='distinct-pair' else 0
        expected_keys={'schema','scenario','kind','frames'}|({'reference'} if count==1 else set())
        expected_names=sorted([f'entrance-artwork-{i}.png' for i in range(count)]+['entrance-artwork.json'])
        if not count or sorted(x.name for x in src.iterdir())!=expected_names or set(meta)!=expected_keys or meta['schema']!='desktop-artwork-proof-v2' or meta['scenario']!=name or not isinstance(meta['frames'],list) or len(meta['frames'])!=count:
            raise ScopeError('ARTWORK_CUSTODY_UNKNOWN')
        row=next((x for x in display_rows if x['scenario']==name),None)
        if not row or row.get('artworkFramesRetained') is not True or row.get('artwork')!=meta['frames']:
            raise ScopeError('ARTWORK_CUSTODY_UNKNOWN')
        composite=row.get('evidence',{}).get('composite' if name=='create-during-entrance' else 'motionComposite',{})
        if composite.get('kind')!=kind or (count==1 and composite.get('reference')!=meta.get('reference')):raise ScopeError('ARTWORK_CUSTODY_UNKNOWN')
        dst.mkdir(mode=0o700)
        for i in range(count):
            f=meta['frames'][i];p=src/f'entrance-artwork-{i}.png'
            if set(f)!= {'frameIndex','sha256','parentSha256','before','after','timeOrigin'} or f['frameIndex']!=i or not all(re.fullmatch('[0-9a-f]{64}',f[k]) for k in ('sha256','parentSha256')):
                raise ScopeError('ARTWORK_CUSTODY_UNKNOWN')
            if any(not isinstance(f[k],(int,float)) or isinstance(f[k],bool) or not math.isfinite(f[k]) for k in ('before','after','timeOrigin')) or f['before']>f['after']:
                raise ScopeError('ARTWORK_CUSTODY_UNKNOWN')
            if p.is_symlink() or p.stat().st_size>16384 or sha(p)!=f['sha256']: raise ScopeError('ARTWORK_CUSTODY_UNKNOWN')
            data=p.read_bytes();at=8;chunks=[];header=False;ended=False
            if data[:8]!=b'\x89PNG\r\n\x1a\n': raise ScopeError('ARTWORK_CUSTODY_UNKNOWN')
            while at+12<=len(data):
                size=struct.unpack_from('>I',data,at)[0];end=at+size+12
                if end>len(data): raise ScopeError('ARTWORK_CUSTODY_UNKNOWN')
                typ=data[at+4:at+8];value=data[at+8:at+8+size]
                if zlib.crc32(typ+value)&0xffffffff!=struct.unpack_from('>I',data,at+8+size)[0]: raise ScopeError('ARTWORK_CUSTODY_UNKNOWN')
                if typ==b'IHDR' and not header and not chunks:
                    if value!=struct.pack('>IIBBBBB',128,128,8,2,0,0,0): raise ScopeError('ARTWORK_CUSTODY_UNKNOWN')
                    header=True
                elif typ==b'IDAT' and header and not ended: chunks.append(value)
                elif typ==b'IEND' and header and chunks and not value and end==len(data): ended=True
                else: raise ScopeError('ARTWORK_CUSTODY_UNKNOWN')
                at=end
            if not ended or at!=len(data): raise ScopeError('ARTWORK_CUSTODY_UNKNOWN')
            decoder=zlib.decompressobj();raw=decoder.decompress(b''.join(chunks),128*(128*3+1)+1)
            if len(raw)!=128*(128*3+1) or not decoder.eof or decoder.unused_data: raise ScopeError('ARTWORK_CUSTODY_UNKNOWN')
            colors=set()
            for y in range(128):
                row=raw[y*385:(y+1)*385]
                if row[0]!=0: raise ScopeError('ARTWORK_CUSTODY_UNKNOWN')
                colors.update(row[j:j+3] for j in range(1,385,3))
            if colors!={bytes((255,225,203)),bytes((212,92,47))}: raise ScopeError('ARTWORK_CUSTODY_UNKNOWN')
            owned_copy(p,dst/p.name)
        if count==2 and (meta['frames'][0]['timeOrigin']!=meta['frames'][1]['timeOrigin'] or meta['frames'][0]['after']>meta['frames'][1]['before']):
            raise ScopeError('ARTWORK_CUSTODY_UNKNOWN')
        owned_copy(meta_path,dst/meta_path.name)
    return out

def finite_number(value):
    return isinstance(value,(int,float)) and not isinstance(value,bool) and math.isfinite(value)

def validate_motion(row):
    evidence=row.get('evidence');scenario=row['scenario']
    if not isinstance(evidence,dict):raise ScopeError('DISPLAY_RECEIPT_INVALID')
    composite=evidence.get('composite' if scenario=='create-during-entrance' else 'motionComposite')
    if not isinstance(composite,dict):raise ScopeError('DISPLAY_RECEIPT_INVALID')
    kind=composite.get('kind');count=1 if kind=='asset-matched-intermediate' else 2 if kind=='distinct-pair' else 0
    frames=composite.get('frames');start=composite.get('start')
    if not count or not isinstance(frames,list) or len(frames)!=count or not finite_number(start) or start<0:raise ScopeError('DISPLAY_RECEIPT_INVALID')
    if count==1:
        r=composite.get('reference');keys={'assetSha256','staticSha256','referenceFirst','referenceLast','matchDistance','exclusionDistance','foregroundSupport','backgroundSupport'}
        if not isinstance(r,dict) or set(r)!=keys or r['assetSha256']!='ba8861e982324c7c5d2bde8c4a10d7dee36da909b778016f1b29cf69008ce02d' or r['staticSha256']!='ee9d35ab4f01d9f27343c6e225657431e66125d1dd1b48540f354246dddcba20':raise ScopeError('DISPLAY_RECEIPT_INVALID')
        if type(r['referenceFirst']) is not int or type(r['referenceLast']) is not int or not 1<=r['referenceFirst']<=r['referenceLast']<=169:raise ScopeError('DISPLAY_RECEIPT_INVALID')
        if not finite_number(r['matchDistance']) or not finite_number(r['exclusionDistance']) or not 0<=r['matchDistance']<=0.10 or not 0.25<=r['exclusionDistance']<=1 or r['matchDistance']>=r['exclusionDistance']:raise ScopeError('DISPLAY_RECEIPT_INVALID')
        if type(r['foregroundSupport']) is not int or not 32<=r['foregroundSupport']<=16384 or type(r['backgroundSupport']) is not int or not 1024<=r['backgroundSupport']<=16384:raise ScopeError('DISPLAY_RECEIPT_INVALID')
        if not 14746<=r['foregroundSupport']+r['backgroundSupport']<=16384:raise ScopeError('DISPLAY_RECEIPT_INVALID')
    elif 'reference' in composite:raise ScopeError('DISPLAY_RECEIPT_INVALID')
    for frame in frames:
        if not isinstance(frame,dict) or any(not finite_number(frame.get(k)) for k in ('before','after','timeOrigin')) or frame['timeOrigin']<0 or not start<=frame['before']<=frame['after'] or frame['after']-start>=4500 or not isinstance(frame.get('sha256'),str) or not re.fullmatch('[0-9a-f]{64}',frame['sha256']):raise ScopeError('DISPLAY_RECEIPT_INVALID')
        g=frame.get('geometry');v=frame.get('viewport')
        if frame.get('source')!='approved-animated-artwork' or not isinstance(g,dict) or not isinstance(v,dict) or any(not finite_number(g.get(k)) for k in ('x','y','width','height')) or any(not finite_number(v.get(k)) for k in ('width','height')) or g['x']<0 or g['y']<0 or g['width']<=0 or g['height']<=0 or not 0<v['width']<=10000 or not 0<v['height']<=10000 or g['x']+g['width']>v['width'] or g['y']+g['height']>v['height']:raise ScopeError('DISPLAY_RECEIPT_INVALID')
    if count==2 and (frames[0]['timeOrigin']!=frames[1]['timeOrigin'] or frames[0]['after']>frames[1]['before']):raise ScopeError('DISPLAY_RECEIPT_INVALID')
    if scenario=='create-during-entrance':
        c=evidence.get('clock');keys=('start','timeOrigin','beforeInput','pointerEvent','pointerListener','clickEvent','clickListener','afterInput')
        if not isinstance(c,dict) or any(not finite_number(c.get(k)) for k in keys) or c['start']!=start or c['timeOrigin']!=frames[-1]['timeOrigin'] or frames[-1]['after']>c['beforeInput'] or not c['beforeInput']<=c['pointerEvent']<=c['clickEvent']<=c['clickListener']<=c['afterInput'] or not c['pointerEvent']<=c['pointerListener']<=c['clickListener'] or c['clickListener']-start>=4500:raise ScopeError('DISPLAY_RECEIPT_INVALID')
    else:
        elapsed=evidence.get('elapsedMs')
        observed=composite.get('preferenceObservedAt');origin=composite.get('preferenceTimeOrigin')
        if not finite_number(elapsed) or not 0<=elapsed<4500 or not finite_number(observed) or not finite_number(origin) or origin!=frames[-1]['timeOrigin'] or frames[-1]['after']>observed or abs(observed-start-elapsed)>0.000001:raise ScopeError('DISPLAY_RECEIPT_INVALID')
    artwork=row.get('artwork')
    if not isinstance(artwork,list) or len(artwork)!=count:raise ScopeError('DISPLAY_RECEIPT_INVALID')
    for i,(meta,frame) in enumerate(zip(artwork,frames)):
        if not isinstance(meta,dict) or set(meta)!={'frameIndex','sha256','parentSha256','before','after','timeOrigin'} or type(meta['frameIndex']) is not int or meta['frameIndex']!=i or meta['parentSha256']!=frame['sha256'] or any(not finite_number(meta[k]) or meta[k]!=frame[k] for k in ('before','after','timeOrigin')) or not isinstance(meta['sha256'],str) or not re.fullmatch('[0-9a-f]{64}',meta['sha256']):raise ScopeError('DISPLAY_RECEIPT_INVALID')

def validate_optional_display_checks(evidence,scenario):
    if not isinstance(evidence,dict):raise ScopeError('DISPLAY_RECEIPT_INVALID')
    if 'visualFailures' in evidence:
        failures=evidence['visualFailures'];allowed={'OWNER_WINDOW','NATIVE_VISIBILITY','CLIENT_ALIGNMENT','INTERMEDIATE_MATCH','MOTION_PAIR','ARTWORK_DERIVATIVE','STATIC_MATCH','PAINTED_FOCUS'}
        if not isinstance(failures,list) or len(failures)>8 or any(not isinstance(v,str) or v not in allowed for v in failures) or len(set(failures))!=len(failures):raise ScopeError('DISPLAY_RECEIPT_INVALID')
    if 'timing' in evidence:
        t=evidence['timing'];keys={'source','phase','initialElapsedMs','witnessElapsedMs','sampleIndex','capturesCompleted','sampleBeforeElapsedMs','sampleAfterElapsedMs','beforeInputElapsedMs','afterInputElapsedMs'}
        if not isinstance(t,dict) or set(t)-keys or ('source' in t and t['source'] not in ('resource-start','navigation-start')) or ('phase' in t and t['phase'] not in ('initial','witness','sample-before','sample-capture','sample-after','pre-input','trusted-input','post-input','compare')):raise ScopeError('DISPLAY_RECEIPT_INVALID')
        for k,v in t.items():
            if k in ('source','phase'):continue
            if not finite_number(v) or not 0<=v<=120000 or (k=='sampleIndex' and (type(v) is not int or v>8)) or (k=='capturesCompleted' and (type(v) is not int or v>9)):raise ScopeError('DISPLAY_RECEIPT_INVALID')
        if 'sampleBeforeElapsedMs' in t and 'sampleAfterElapsedMs' in t and t['sampleBeforeElapsedMs']>t['sampleAfterElapsedMs']:raise ScopeError('DISPLAY_RECEIPT_INVALID')
    if 'ownerTiming' in evidence:
        t=evidence['ownerTiming'];keys={'bindCount','bindTotalMs','bindMaxMs','captureMs','inputMs'}
        optional={'startSessionMs','sessionRequestMs','initialAuditMs'}
        if not isinstance(t,dict) or not keys<=set(t) or set(t)-(keys|optional) or type(t['bindCount']) is not int or not 0<=t['bindCount']<=1000 or any(not finite_number(t[k]) or not 0<=t[k]<=120000 for k in set(t)-{'bindCount'}) or t['bindMaxMs']>t['bindTotalMs']:raise ScopeError('DISPLAY_RECEIPT_INVALID')
    if 'x11Diagnostic' in evidence:
        x=evidence['x11Diagnostic']
        if not isinstance(x,dict) or set(x)!={'stage','phase','topology'} or x['stage'] not in ('foreground-before','geometry','proof-before','capture','proof-after','proof-changed','foreground-after') or x['phase'] not in ('UNAVAILABLE','OWNERSHIP','GEOMETRY','STACKING','CONTENT_CHILD'):raise ScopeError('DISPLAY_RECEIPT_INVALID')
        t=x['topology'];keys={'inspected','intersecting','full','partial','sameClient','otherClient','ownershipUnknown','complete'}
        if t is not None and (not isinstance(t,dict) or set(t)!=keys or type(t['complete']) is not bool or any(type(t[k]) is not int or not 0<=t[k]<=256 for k in keys-{'complete'}) or t['intersecting']>t['inspected'] or t['full']+t['partial']!=t['intersecting'] or t['sameClient']+t['otherClient']+t['ownershipUnknown']>t['full']):raise ScopeError('DISPLAY_RECEIPT_INVALID')
    if 'checkpoints' in evidence:
        c=evidence['checkpoints'];motion={'trustedCreateWithinLimit'};layout={'effectiveViewport','trustedKeyboard','wrapping','verticalScroll','noHorizontalScroll','domFocus','createInitial','createPointerAfterScroll','createKeyboardFocus','createKeyboardScroll','createFocusPainted','createTrustedEnter','saveFocusPair','focusObservations'};extra={'effectiveReducedMotion','startupMotionSetup','startupRendererReduced','staticPaint','restoredNoRestart','rootCaptureBound','textScale','editorTitleFocus','restoreObservation','startupVisibleSample','startupLogoCoverage'}
        if not isinstance(c,dict) or set(c)-(motion|layout|extra) or (set(c)&motion and scenario!='create-during-entrance') or (set(c)&layout and scenario not in ('minimum-keyboard-layout','narrow-keyboard-layout') and not (scenario=='reduced-startup' and set(c)&layout=={'trustedKeyboard'})):raise ScopeError('DISPLAY_RECEIPT_INVALID')
        for k,v in c.items():
            if k=='effectiveReducedMotion':
                t=evidence.get('timing',{})
                if scenario!='reduce-during-entrance' or not isinstance(v,dict) or set(v)!={'source','observedElapsedMs','animatedElementAbsent','staticElementVisible'} or v['source']!='gtk-xsettings' or v['animatedElementAbsent'] is not True or v['staticElementVisible'] is not True or not finite_number(v['observedElapsedMs']) or not 0<=v['observedElapsedMs']<4500 or v['observedElapsedMs']!=t.get('afterInputElapsedMs') or not finite_number(t.get('sampleAfterElapsedMs')) or t['sampleAfterElapsedMs']>v['observedElapsedMs']:raise ScopeError('DISPLAY_RECEIPT_INVALID')
                continue
            if k=='startupMotionSetup':
                if scenario!='reduced-startup' or v!={'source':'gtk-xsettings','readbackBeforeLaunch':True}:raise ScopeError('DISPLAY_RECEIPT_INVALID')
                continue
            if k=='textScale':continue
            if k=='startupVisibleSample':
                if scenario!='reduced-startup' or not isinstance(v,dict) or set(v)!={'source','armedBeforeLaunch','sampleCount','samplePhase','elapsedFromSessionRequestMs','staticPainted'} or v['source']!='x11-root-prelaunch-sampled' or v['armedBeforeLaunch'] is not True or v['staticPainted'] is not True or type(v['sampleCount']) is not int or not 1<=v['sampleCount']<=8 or not finite_number(v['elapsedFromSessionRequestMs']) or not 0<=v['elapsedFromSessionRequestMs']<=30000 or v['samplePhase'] not in ('BEFORE_SESSION_RETURN','AFTER_SESSION_RETURN_BEFORE_OWNER_BIND'):raise ScopeError('DISPLAY_RECEIPT_INVALID')
                continue
            if k=='startupLogoCoverage':
                keys={'source','armedBeforeLaunch','attempts','counts','earlier'};count_keys={'APP_UNAVAILABLE','WINDOW_UNAVAILABLE','VISIBILITY_UNAVAILABLE','IDENTITY_UNAVAILABLE','UNAVAILABLE','ELIGIBLE','POST_IDENTITY_MISMATCH','POST_GEOMETRY_MISMATCH'}
                if scenario!='reduced-startup' or not isinstance(v,dict) or not keys<=set(v) or set(v)-(keys|{'selected'}) or v['source']!='x11-root-prelaunch-sampled' or v['armedBeforeLaunch'] is not True or type(v['attempts']) is not int or not 1<=v['attempts']<=120 or not isinstance(v['counts'],dict) or set(v['counts'])!=count_keys or any(type(v['counts'][key]) is not int or v['counts'][key]<0 for key in count_keys) or sum(v['counts'].values())!=v['attempts'] or v['counts']['ELIGIBLE']>3 or not isinstance(v['earlier'],list) or len(v['earlier'])>v['counts']['ELIGIBLE'] or any(item not in ('BLANK','UNKNOWN') for item in v['earlier']):raise ScopeError('DISPLAY_RECEIPT_INVALID')
                if 'selected' in v:
                    s=v['selected']
                    if not isinstance(s,dict) or set(s)!={'selectedIndex','elapsedStartMs','elapsedEndMs','samplePhase'} or type(s['selectedIndex']) is not int or s['selectedIndex']!=len(v['earlier']) or s['selectedIndex']>2 or s['selectedIndex']>=v['counts']['ELIGIBLE'] or not finite_number(s['elapsedStartMs']) or not finite_number(s['elapsedEndMs']) or not 0<=s['elapsedStartMs']<=s['elapsedEndMs']<=30000 or s['samplePhase'] not in ('BEFORE_SESSION_RETURN','AFTER_SESSION_RETURN_BEFORE_OWNER_BIND'):raise ScopeError('DISPLAY_RECEIPT_INVALID')
                continue
            if k=='focusObservations':
                if scenario!='narrow-keyboard-layout' or not isinstance(v,dict) or set(v)-{'create','save'}:raise ScopeError('DISPLAY_RECEIPT_INVALID')
                for role in v.values():
                    if not isinstance(role,dict) or 'asTabbed' not in role or set(role)-{'asTabbed','afterScroll'}:raise ScopeError('DISPLAY_RECEIPT_INVALID')
                    for state in role.values():
                        if not isinstance(state,dict) or set(state)!={'geometry','registration','paint'} or state['geometry'] not in ('FULLY_VISIBLE','CLIPPED','OUTSIDE','UNKNOWN') or state['registration'] not in ('VERIFIED','UNAVAILABLE') or state['paint'] not in ('VISIBLE','EXPECTED_OUTLINE_NOT_CONFIRMED','UNAVAILABLE') or (state['registration']=='VERIFIED' and state['geometry']!='FULLY_VISIBLE') or (state['paint']!='UNAVAILABLE' and (state['registration']!='VERIFIED' or state['geometry']!='FULLY_VISIBLE')):raise ScopeError('DISPLAY_RECEIPT_INVALID')
                continue
            if k=='editorTitleFocus' and scenario not in ('create-during-entrance','minimum-keyboard-layout','narrow-keyboard-layout'):raise ScopeError('DISPLAY_RECEIPT_INVALID')
            if k in ('createInitial','createPointerAfterScroll'):
                if v not in ('BELOW_FOLD','ABOVE_FOLD','CLIPPED','VISIBLE_HIT','VISIBLE_OBSTRUCTED','UNKNOWN'):raise ScopeError('DISPLAY_RECEIPT_INVALID')
                continue
            if k=='restoreObservation':
                if scenario!='reduce-during-entrance' or not isinstance(v,dict) or set(v)!={'source','elapsedMs','preference','motion'} or v['source']!='gtk-xsettings' or not finite_number(v['elapsedMs']) or not 0<=v['elapsedMs']<=120000 or v['preference'] not in ('NO_PREFERENCE','NOT_OBSERVED') or v['motion'] not in ('STATIC_NO_RESTART','RESTARTED','NOT_OBSERVED') or (v['preference']=='NO_PREFERENCE' and v['elapsedMs']>1500) or (v['motion']!='NOT_OBSERVED' and v['preference']!='NO_PREFERENCE'):raise ScopeError('DISPLAY_RECEIPT_INVALID')
                continue
            if (k=='startupRendererReduced' and scenario!='reduced-startup') or (k=='staticPaint' and scenario not in ('reduced-startup','reduce-during-entrance')) or (k=='restoredNoRestart' and scenario!='reduce-during-entrance') or (k=='rootCaptureBound' and scenario not in ('minimum-keyboard-layout','narrow-keyboard-layout')):raise ScopeError('DISPLAY_RECEIPT_INVALID')
            if k=='effectiveViewport':
                if not isinstance(v,dict) or set(v)!={'width','height'} or any(type(v[x]) is not int or not 1<=v[x]<=4096 for x in ('width','height')):raise ScopeError('DISPLAY_RECEIPT_INVALID')
            elif v is not True:raise ScopeError('DISPLAY_RECEIPT_INVALID')
    if 'textScale' in evidence.get('checkpoints',{}):
        s=evidence['checkpoints']['textScale'];keys={'source','setting','requested','observed','units','nativeClient','before','after','qualification'};metrics={'width','height','dpr','rootFontPx','controlFontPx','glyphWidthPx','glyphHeightPx'}
        if scenario!='narrow-keyboard-layout' or not isinstance(s,dict) or set(s)!=keys or s['source']!='gtk-xsettings' or s['setting']!='Xft/DPI' or type(s['requested']) is not int or s['requested']!=196608 or type(s['observed']) is not int or s['observed']!=196608 or s['units']!='dpi-times-1024' or s['nativeClient']!={'width':600,'height':480} or s['qualification'] not in ('TEXT_200','NARROWER_CSS','NOT_EFFECTIVE'):raise ScopeError('DISPLAY_RECEIPT_INVALID')
        for point in (s['before'],s['after']):
            if not isinstance(point,dict) or set(point)!=metrics or any(not finite_number(point[k]) or not 0<point[k]<=10000 for k in metrics):raise ScopeError('DISPLAY_RECEIPT_INVALID')
        if s['qualification']=='TEXT_200' and any(s['after'][k]<2*s['before'][k] for k in ('rootFontPx','controlFontPx','glyphWidthPx','glyphHeightPx')):raise ScopeError('DISPLAY_RECEIPT_INVALID')
        if s['qualification']=='NARROWER_CSS' and not (s['after']['width']<600 and s['after']['width']<s['before']['width']):raise ScopeError('DISPLAY_RECEIPT_INVALID')

def validate_display_checks(rows, cases, artifact_sha, close_traces=None, selection='all'):
    if selection not in ('all','remainder','narrow-focus','motion-review','create-review','create-observe'):raise ScopeError('DISPLAY_RECEIPT_INVALID')
    if selection=='remainder' and cases.get('create-during-entrance')!='NOT_RUN':raise ScopeError('DISPLAY_RECEIPT_INVALID')
    if selection in ('narrow-focus','create-review','create-observe') and any(cases.get(k)!='NOT_RUN' for k in ('create-during-entrance','reduce-during-entrance','reduced-startup','minimum-keyboard-layout')):raise ScopeError('DISPLAY_RECEIPT_INVALID')
    if selection=='motion-review' and any(cases.get(k)!='NOT_RUN' for k in ('create-during-entrance','minimum-keyboard-layout','narrow-keyboard-layout')):raise ScopeError('DISPLAY_RECEIPT_INVALID')
    scenarios={'narrow-keyboard-layout'} if selection in ('narrow-focus','create-review','create-observe') else {'reduce-during-entrance','reduced-startup'} if selection=='motion-review' else {'reduced-startup','reduce-during-entrance','minimum-keyboard-layout','narrow-keyboard-layout'}|({'create-during-entrance'} if selection=='all' else set())
    fields={'clock','source','start','witnessInstalled','beforeInput','pointerEvent','pointerListener','clickEvent','clickListener','afterInput','timeOrigin','elapsedMs','composite','motionComposite','staticComposite','frames','before','after','sha256','geometry','viewport','width','height','x','y','crop','left','right','top','bottom','changed','orangeA','orangeB','paleA','paleB','preferenceSource','preferenceObservedAt','preferenceTimeOrigin','kind','method','nativeClient','baseline','visualWidth','visualHeight','clientWidth','scrollWidth','scrollBefore','scrollAfter','focusPixels','captureSha256','foreground','foregroundMatch','background','backgroundMatch','frameIndex','parentSha256','devicePixelRatio','timing','phase','initialElapsedMs','witnessElapsedMs','sampleIndex','capturesCompleted','sampleBeforeElapsedMs','sampleAfterElapsedMs','beforeInputElapsedMs','afterInputElapsedMs','ownerTiming','bindCount','bindTotalMs','bindMaxMs','captureMs','inputMs','startSessionMs','sessionRequestMs','initialAuditMs','reference','assetSha256','staticSha256','referenceFirst','referenceLast','matchDistance','exclusionDistance','foregroundSupport','backgroundSupport','x11Diagnostic','stage','topology','inspected','intersecting','full','partial','sameClient','otherClient','ownershipUnknown','complete','checkpoints','trustedCreateWithinLimit','editorTitleFocus','effectiveViewport','trustedKeyboard','wrapping','verticalScroll','noHorizontalScroll','domFocus'}
    fields.update({'visualFailures','effectiveReducedMotion','observedElapsedMs','animatedElementAbsent','staticElementVisible','startupMotionSetup','readbackBeforeLaunch','startupRendererReduced','staticPaint','restoredNoRestart','rootCaptureBound','textScale','setting','requested','observed','units','dpr','rootFontPx','controlFontPx','glyphWidthPx','glyphHeightPx','qualification','viewportWidth','viewportHeight','maskWidth','maskHeight','bracketDurationMs','preCloseObservation'})
    fields.update({'createInitial','createPointerAfterScroll','createKeyboardFocus','createKeyboardScroll','createFocusPainted','createTrustedEnter','saveFocusPair','restoreObservation','preference','motion'})
    fields.update({'startupVisibleSample','armedBeforeLaunch','sampleCount','samplePhase','elapsedFromSessionRequestMs','staticPainted'})
    fields.update({'focusObservations','create','save','asTabbed','afterScroll','registration','paint','role'})
    fields.update({'startupLogoCoverage','attempts','counts','earlier','selected','selectedIndex','elapsedStartMs','elapsedEndMs','APP_UNAVAILABLE','WINDOW_UNAVAILABLE','VISIBILITY_UNAVAILABLE','IDENTITY_UNAVAILABLE','UNAVAILABLE','ELIGIBLE','POST_IDENTITY_MISMATCH','POST_GEOMETRY_MISMATCH','sample','cropWidth','cropHeight'})
    fields.update({'clippedEdges','tabAtMs','beforeMs','afterMs','naturalScroll'})
    def value(v,depth=0):
        if depth>9: raise ScopeError('DISPLAY_RECEIPT_INVALID')
        if v is None or isinstance(v,bool): return
        if isinstance(v,(int,float)):
            if not math.isfinite(v): raise ScopeError('DISPLAY_RECEIPT_INVALID')
            return
        if isinstance(v,str):
            if len(v)>160 or (v!='Xft/DPI' and not re.fullmatch(r"[A-Za-z0-9 _.,:'-]+",v)): raise ScopeError('DISPLAY_RECEIPT_INVALID')
            return
        if isinstance(v,list):
            if len(v)>8: raise ScopeError('DISPLAY_RECEIPT_INVALID')
            for x in v: value(x,depth+1)
            return
        if not isinstance(v,dict) or set(v)-fields: raise ScopeError('DISPLAY_RECEIPT_INVALID')
        for x in v.values(): value(x,depth+1)
    if not isinstance(rows,list) or len(rows)!=len(scenarios): raise ScopeError('DISPLAY_RECEIPT_INVALID')
    if selection=='remainder' and [row.get('scenario') if isinstance(row,dict) else None for row in rows]!=['reduce-during-entrance','reduced-startup','minimum-keyboard-layout','narrow-keyboard-layout']:raise ScopeError('DISPLAY_RECEIPT_INVALID')
    if selection=='motion-review' and [row.get('scenario') if isinstance(row,dict) else None for row in rows]!=['reduce-during-entrance','reduced-startup']:raise ScopeError('DISPLAY_RECEIPT_INVALID')
    for row in rows:
        if not isinstance(row,dict) or set(row)-{'scenario','status','cleanup','artifactSha256','reason','evidence','artworkFramesRetained','artwork','nativeBindingVerified','diagnosticFramesRetained','diagnostic','diagnosticSameDocument','diagnosticUnavailable','logoReviewRetained','logoReview','logoReviewUnavailable','createReviewRetained','createReview','createReviewUnavailable'}:
            raise ScopeError('DISPLAY_RECEIPT_INVALID')
        scenario=row.get('scenario');status=row.get('status')
        if scenario not in scenarios or status not in ('pass','fail','blocked') or cases.get(scenario)!=status.upper(): raise ScopeError('DISPLAY_RECEIPT_INVALID')
        if selection=='create-review' and status=='pass':raise ScopeError('DISPLAY_RECEIPT_INVALID')
        scenarios.remove(scenario)
        if row.get('artifactSha256')!=artifact_sha or row.get('cleanup') not in ('closed','not-opened','closed-during-start','unconfirmed','withheld','unknown'): raise ScopeError('DISPLAY_RECEIPT_INVALID')
        if status=='pass' and row.get('nativeBindingVerified') is not True: raise ScopeError('DISPLAY_RECEIPT_INVALID')
        if 'diagnosticUnavailable' in row and (row['diagnosticUnavailable'] is not True or 'diagnosticFramesRetained' in row or 'diagnostic' in row or 'diagnosticSameDocument' in row):raise ScopeError('DISPLAY_RECEIPT_INVALID')
        for k in ('reason','evidence','artwork','diagnostic','logoReview','createReview'):
            if k in row: value(row[k])
        if 'evidence' in row:validate_optional_display_checks(row['evidence'],scenario)
        if row.get('logoReviewUnavailable') is not None and (row['logoReviewUnavailable'] is not True or 'logoReviewRetained' in row or 'logoReview' in row):raise ScopeError('LOGO_CUSTODY_UNKNOWN')
        if 'logoReviewRetained' in row or 'logoReview' in row:validate_logo_metadata(row)
        if any(k in row for k in ('createReviewRetained','createReview','createReviewUnavailable')):
            if selection!='create-review':raise ScopeError('CREATE_CUSTODY_UNKNOWN')
            if 'createReviewUnavailable' in row and (row['createReviewUnavailable'] is not True or 'createReviewRetained' in row or 'createReview' in row):raise ScopeError('CREATE_CUSTODY_UNKNOWN')
            if 'createReviewRetained' in row or 'createReview' in row:validate_create_metadata(row)
        if 'selected' in row.get('evidence',{}).get('checkpoints',{}).get('startupLogoCoverage',{}) and row.get('logoReviewRetained') is not True:raise ScopeError('STARTUP_LOGO_CUSTODY_UNAVAILABLE')
        p=row.get('evidence',{}).get('preCloseObservation')
        if 'preCloseObservation' in row.get('evidence',{}):
            if row.get('status')!='blocked' or row.get('cleanup')!='unconfirmed' or row.get('nativeBindingVerified') is True or not isinstance(p,dict) or set(p)-{'qualification','checkpoints','focusPixels'} or p.get('qualification')!='LIVE_BOUND_CLOSE_UNCONFIRMED' or not isinstance(p.get('checkpoints'),dict) or (not p['checkpoints'] and 'focusPixels' not in p) or 'checkpoints' in row['evidence'] or 'focusPixels' in row['evidence'] or any(k in row for k in ('artworkFramesRetained','artwork','diagnosticFramesRetained','diagnostic','diagnosticSameDocument')) or not isinstance(close_traces,dict) or close_traces.get(scenario,{}).get('identity')!='VERIFIED':raise ScopeError('DISPLAY_RECEIPT_INVALID')
            validate_optional_display_checks({'checkpoints':p['checkpoints'],**({'timing':row['evidence']['timing']} if 'timing' in row['evidence'] else {})},scenario)
            pre={'create-during-entrance':{'trustedCreateWithinLimit','editorTitleFocus'},'reduced-startup':{'startupMotionSetup','startupRendererReduced','staticPaint','trustedKeyboard'},'reduce-during-entrance':{'effectiveReducedMotion','staticPaint','restoredNoRestart'},'minimum-keyboard-layout':{'effectiveViewport','trustedKeyboard','wrapping','verticalScroll','noHorizontalScroll','domFocus','rootCaptureBound'},'narrow-keyboard-layout':{'effectiveViewport','trustedKeyboard','wrapping','verticalScroll','noHorizontalScroll','domFocus','rootCaptureBound','textScale'}}
            if set(p['checkpoints'])-pre[scenario]:raise ScopeError('DISPLAY_RECEIPT_INVALID')
            if 'focusPixels' in p and (scenario not in ('minimum-keyboard-layout','narrow-keyboard-layout') or type(p['focusPixels']) is not int or not 1<=p['focusPixels']<=16777216):raise ScopeError('DISPLAY_RECEIPT_INVALID')
        if row.get('evidence',{}).get('checkpoints') and (row.get('cleanup')!='closed' or row.get('nativeBindingVerified') is not True):raise ScopeError('DISPLAY_RECEIPT_INVALID')
        if any(k in row for k in ('diagnosticFramesRetained','diagnostic','diagnosticSameDocument')):validate_diagnostic_metadata(row)
        if scenario in ('create-during-entrance','reduce-during-entrance') and status=='pass' and row.get('artworkFramesRetained') is not True: raise ScopeError('DISPLAY_RECEIPT_INVALID')
        if scenario in ('create-during-entrance','reduce-during-entrance') and status=='pass':validate_motion(row)
        if selection=='narrow-focus' and status=='pass':
            c=row.get('evidence',{}).get('checkpoints',{});scale=c.get('textScale',{});focus=c.get('focusObservations',{})
            required=('createKeyboardFocus','createFocusPainted','createTrustedEnter','editorTitleFocus','trustedKeyboard','wrapping','verticalScroll','noHorizontalScroll','domFocus')
            if any(c.get(k) is not True for k in required) or c.get('effectiveViewport')!={'width':300,'height':240} or scale.get('nativeClient')!={'width':600,'height':480} or scale.get('before',{}).get('width')!=600 or scale.get('before',{}).get('height')!=480 or scale.get('after',{}).get('width')!=300 or scale.get('after',{}).get('height')!=240 or scale.get('qualification') not in ('TEXT_200','NARROWER_CSS') or any(focus.get(k,{}).get('asTabbed',{}).get('paint')!='VISIBLE' for k in ('create','save')):raise ScopeError('DISPLAY_RECEIPT_INVALID')
    return rows

LOGO_NAMES={'MOTION_BEFORE_1':'motion-before-1.png','MOTION_BEFORE_2':'motion-before-2.png','STATIC_AFTER_REDUCE':'static-after-reduce.png','PRESET_VISIBLE_SAMPLE':'preset-visible-sample.png'}

def validate_create_metadata(row):
    frames=row.get('createReview');c=row.get('evidence',{}).get('checkpoints',{});scale=c.get('textScale',{})
    if row.get('scenario')!='narrow-keyboard-layout' or row.get('status')!='blocked' or row.get('cleanup')!='closed' or row.get('nativeBindingVerified') is not True or row.get('createReviewRetained') is not True or not isinstance(frames,list) or len(frames)!=1 or c.get('createKeyboardFocus') is not True or c.get('effectiveViewport')!={'width':300,'height':240} or scale.get('nativeClient')!={'width':600,'height':480} or scale.get('after',{}).get('width')!=300 or scale.get('after',{}).get('height')!=240 or scale.get('after',{}).get('dpr')!=2 or scale.get('qualification') not in ('NARROWER_CSS','TEXT_200'):raise ScopeError('CREATE_CUSTODY_UNKNOWN')
    f=frames[0]
    if not isinstance(f,dict) or set(f)!={'role','sha256','parentSha256','geometry','timing','naturalScroll'} or f['role']!='CREATE_AS_TABBED' or type(f['naturalScroll']) is not bool or f['naturalScroll']!=(c.get('createKeyboardScroll') is True) or any(not isinstance(f[k],str) or not re.fullmatch('[a-f0-9]{64}',f[k]) for k in ('sha256','parentSha256')):raise ScopeError('CREATE_CUSTODY_UNKNOWN')
    g=f['geometry'];edges=['TOP','RIGHT','BOTTOM','LEFT']
    if not isinstance(g,dict) or set(g)!={'viewportWidth','viewportHeight','dpr','cropWidth','cropHeight','clippedEdges'} or g['viewportWidth']!=300 or g['viewportHeight']!=240 or g['dpr']!=2 or type(g['cropWidth']) is not int or not 1<=g['cropWidth']<=512 or type(g['cropHeight']) is not int or not 1<=g['cropHeight']<=256 or not isinstance(g['clippedEdges'],list) or any(x not in edges for x in g['clippedEdges']) or g['clippedEdges']!=sorted(set(g['clippedEdges']),key=edges.index):raise ScopeError('CREATE_CUSTODY_UNKNOWN')
    t=f['timing']
    if not isinstance(t,dict) or set(t)!={'tabAtMs','beforeMs','afterMs'} or any(not finite_number(t[k]) for k in t) or not 0<=t['tabAtMs']<=t['beforeMs']<=t['afterMs']<=120000:raise ScopeError('CREATE_CUSTODY_UNKNOWN')
    return f

def validate_create_png(data,width,height):
    if not isinstance(data,bytes) or not 45<=len(data)<=410000 or data[:8]!=b'\x89PNG\r\n\x1a\n' or type(width) is not int or not 1<=width<=512 or type(height) is not int or not 1<=height<=256:raise ScopeError('CREATE_CUSTODY_UNKNOWN')
    at=8;phase=0;chunks=[]
    while at+12<=len(data):
        n=struct.unpack_from('>I',data,at)[0];end=at+12+n
        if end>len(data):raise ScopeError('CREATE_CUSTODY_UNKNOWN')
        kind=data[at+4:at+8];payload=data[at+8:at+8+n]
        if zlib.crc32(kind+payload)&0xffffffff!=struct.unpack_from('>I',data,at+8+n)[0]:raise ScopeError('CREATE_CUSTODY_UNKNOWN')
        if kind==b'IHDR' and phase==0 and n==13 and payload==struct.pack('>IIBBBBB',width,height,8,2,0,0,0):phase=1
        elif kind==b'IDAT' and phase==1 and n>0 and len(chunks)<64:chunks.append(payload)
        elif kind==b'IEND' and phase==1 and n==0 and chunks and end==len(data):phase=2;at=end;break
        else:raise ScopeError('CREATE_CUSTODY_UNKNOWN')
        at=end
    if phase!=2 or at!=len(data):raise ScopeError('CREATE_CUSTODY_UNKNOWN')
    row=width*3+1;decoder=zlib.decompressobj();raw=decoder.decompress(b''.join(chunks),row*height+1)
    if len(raw)!=row*height or not decoder.eof or decoder.unused_data or decoder.unconsumed_tail or any(raw[y*row]!=0 for y in range(height)):raise ScopeError('CREATE_CUSTODY_UNKNOWN')

def export_create_review(source,temp,rows):
    retained=[row for row in rows if row.get('createReviewRetained') is True]
    if not retained:return False
    if len(retained)!=1:raise ScopeError('CREATE_CUSTODY_UNKNOWN')
    frame=validate_create_metadata(retained[0]);names=['create-as-tabbed.png','manifest.json']
    def directory(path,base=None):
        fd=os.open(path,os.O_RDONLY|os.O_NOFOLLOW|os.O_DIRECTORY,dir_fd=base);s=os.fstat(fd)
        if not stat.S_ISDIR(s.st_mode) or s.st_uid!=os.getuid() or stat.S_IMODE(s.st_mode)!=0o700:os.close(fd);raise ScopeError('CREATE_CUSTODY_UNKNOWN')
        return fd
    def leaf(fd,name,limit):
        handle=os.open(name,os.O_RDONLY|os.O_NOFOLLOW|os.O_NONBLOCK,dir_fd=fd)
        try:
            s=os.fstat(handle)
            if not stat.S_ISREG(s.st_mode) or s.st_uid!=os.getuid() or stat.S_IMODE(s.st_mode)!=0o600 or s.st_nlink!=1 or s.st_size>limit:raise ScopeError('CREATE_CUSTODY_UNKNOWN')
            with os.fdopen(handle,'rb',closefd=False) as f:data=f.read(limit+1)
            if len(data)!=s.st_size:raise ScopeError('CREATE_CUSTODY_UNKNOWN')
            return data,(s.st_dev,s.st_ino,s.st_size,s.st_mtime_ns,s.st_ctime_ns)
        finally:os.close(handle)
    root=directory(source)
    try:
        if set(os.listdir(root))!={'narrow-keyboard-layout'}:raise ScopeError('CREATE_CUSTODY_UNKNOWN')
        child=directory('narrow-keyboard-layout',root)
        try:
            if set(os.listdir(child))!=set(names):raise ScopeError('CREATE_CUSTODY_UNKNOWN')
            png,png_id=leaf(child,names[0],410000);manifest,manifest_id=leaf(child,names[1],16384)
            if json.loads(manifest)!={'schema':'desktop-create-focus-review-v1','scenario':'narrow-keyboard-layout','frames':[frame]}:raise ScopeError('CREATE_CUSTODY_UNKNOWN')
            g=frame['geometry'];validate_create_png(png,g['cropWidth'],g['cropHeight'])
            if hashlib.sha256(png).hexdigest()!=frame['sha256']:raise ScopeError('CREATE_CUSTODY_UNKNOWN')
            dest=temp/'kareero-desktop-create-review-source';os.mkdir(dest,0o700);out=directory(dest);created=[]
            try:
                final_manifest=json.dumps({'schema':'desktop-create-focus-review-v1','frames':[frame]},sort_keys=True,separators=(',',':')).encode()
                for name,data in ((names[0],png),(names[1],final_manifest)):
                    fd=os.open(name,os.O_WRONLY|os.O_CREAT|os.O_EXCL|os.O_NOFOLLOW,0o600,dir_fd=out);s=os.fstat(fd);created.append((name,s.st_dev,s.st_ino))
                    with os.fdopen(fd,'wb') as f:f.write(data);f.flush();os.fsync(f.fileno())
                    reread,_=leaf(out,name,410000 if name==names[0] else 16384)
                    if reread!=data:raise ScopeError('CREATE_CUSTODY_UNKNOWN')
                if set(os.listdir(out))!=set(names):raise ScopeError('CREATE_CUSTODY_UNKNOWN')
                for name,identity in ((names[0],png_id),(names[1],manifest_id)):
                    _,current=leaf(child,name,410000 if name==names[0] else 16384)
                    if current!=identity:raise ScopeError('CREATE_CUSTODY_UNKNOWN')
                    os.unlink(name,dir_fd=child)
                os.rmdir('narrow-keyboard-layout',dir_fd=root);return True
            except Exception:
                try:
                    for name,dev,ino in created:
                        s=os.stat(name,dir_fd=out,follow_symlinks=False)
                        if not stat.S_ISREG(s.st_mode) or s.st_dev!=dev or s.st_ino!=ino:raise ScopeError('CREATE_CUSTODY_UNKNOWN')
                        os.unlink(name,dir_fd=out)
                    if os.listdir(out):raise ScopeError('CREATE_CUSTODY_UNKNOWN')
                    os.rmdir(dest)
                except (OSError,ScopeError):pass
                raise
            finally:os.close(out)
        finally:os.close(child)
    finally:os.close(root)

def validate_logo_metadata(row):
    scenario=row.get('scenario');frames=row.get('logoReview');live=scenario=='reduce-during-entrance'
    roles=['MOTION_BEFORE_1','MOTION_BEFORE_2','STATIC_AFTER_REDUCE'] if live else ['PRESET_VISIBLE_SAMPLE']
    if scenario not in ('reduce-during-entrance','reduced-startup') or row.get('status') not in (('blocked','fail') if live else ('blocked',)) or row.get('cleanup')!='closed' or row.get('nativeBindingVerified') is not True or row.get('logoReviewRetained') is not True or not isinstance(frames,list) or not 1<=len(frames)<=len(roles):raise ScopeError('LOGO_CUSTODY_UNKNOWN')
    prev=-1;previous_geometry=None
    for frame in frames:
        if not isinstance(frame,dict) or set(frame)!=({'role','sha256','parentSha256','geometry'} if live else {'role','sha256','parentSha256','geometry','sample'}) or frame['role'] not in roles or roles.index(frame['role'])<=prev or any(not isinstance(frame[k],str) or not re.fullmatch('[a-f0-9]{64}',frame[k]) for k in ('sha256','parentSha256')):raise ScopeError('LOGO_CUSTODY_UNKNOWN')
        prev=roles.index(frame['role']);g=frame['geometry']
        if not isinstance(g,dict) or set(g)!={'viewportWidth','viewportHeight','cropWidth','cropHeight','dpr'} or any(not finite_number(g[k]) or not 0<g[k]<=4096 for k in ('viewportWidth','viewportHeight','dpr')) or type(g['cropWidth']) is not int or not 1<=g['cropWidth']<=256 or g['cropHeight']!=g['cropWidth']:raise ScopeError('LOGO_CUSTODY_UNKNOWN')
        if live and previous_geometry is not None and g!=previous_geometry:raise ScopeError('LOGO_CUSTODY_UNKNOWN')
        previous_geometry=g
        if live and frame['role']=='STATIC_AFTER_REDUCE' and row.get('evidence',{}).get('checkpoints',{}).get('staticPaint') is not True:raise ScopeError('LOGO_CUSTODY_UNKNOWN')
        if not live:
            s=frame['sample'];c=row.get('evidence',{}).get('checkpoints',{}).get('startupLogoCoverage',{});selected=c.get('selected',{})
            if not isinstance(s,dict) or set(s)!={'elapsedStartMs','elapsedEndMs','samplePhase'} or any(s[k]!=selected.get(k) for k in s):raise ScopeError('LOGO_CUSTODY_UNKNOWN')
    if live and row.get('evidence',{}).get('checkpoints',{}).get('effectiveReducedMotion',{}).get('animatedElementAbsent') is not True:raise ScopeError('LOGO_CUSTODY_UNKNOWN')
    return frames

def validate_logo_png(data,width,height):
    if not isinstance(data,bytes) or not 45<=len(data)<=262144 or data[:8]!=b'\x89PNG\r\n\x1a\n' or type(width) is not int or not 1<=width<=256 or height!=width:raise ScopeError('LOGO_CUSTODY_UNKNOWN')
    at=8;phase=0;chunks=[]
    while at+12<=len(data):
        n=struct.unpack_from('>I',data,at)[0];end=at+12+n
        if end>len(data):raise ScopeError('LOGO_CUSTODY_UNKNOWN')
        kind=data[at+4:at+8];payload=data[at+8:at+8+n]
        if zlib.crc32(kind+payload)&0xffffffff!=struct.unpack_from('>I',data,at+8+n)[0]:raise ScopeError('LOGO_CUSTODY_UNKNOWN')
        if kind==b'IHDR' and phase==0 and n==13 and payload==struct.pack('>IIBBBBB',width,height,8,2,0,0,0):phase=1
        elif kind==b'IDAT' and phase==1:chunks.append(payload)
        elif kind==b'IEND' and phase==1 and n==0 and chunks and end==len(data):phase=2;at=end;break
        else:raise ScopeError('LOGO_CUSTODY_UNKNOWN')
        at=end
    if phase!=2 or at!=len(data):raise ScopeError('LOGO_CUSTODY_UNKNOWN')
    row=width*3+1;decoder=zlib.decompressobj();raw=decoder.decompress(b''.join(chunks),row*height+1)
    if len(raw)!=row*height or not decoder.eof or decoder.unused_data or decoder.unconsumed_tail or any(raw[y*row]!=0 for y in range(height)):raise ScopeError('LOGO_CUSTODY_UNKNOWN')

def validate_logo_private_manifest(scenario,frames,private):
    if not isinstance(private,dict) or set(private)!={'schema','scenario','frames'} or private['schema']!='desktop-entrance-logo-review-v1' or private['scenario']!=scenario or not isinstance(private['frames'],list) or len(private['frames'])!=len(frames):raise ScopeError('LOGO_CUSTODY_UNKNOWN')
    timing={'rendererBeforeMs','rendererAfterMs','nativeBeforeFromApplyMs','nativeAfterFromApplyMs'};previous_renderer=-1
    for actual,public in zip(private['frames'],frames):
        extra=timing if scenario=='reduce-during-entrance' else set()
        if not isinstance(actual,dict) or set(actual)!=set(public)|extra or {k:actual[k] for k in public}!=public:raise ScopeError('LOGO_CUSTODY_UNKNOWN')
        if extra:
            if any(not finite_number(actual[k]) for k in timing) or not 0<=actual['rendererBeforeMs']<=actual['rendererAfterMs']<=120000 or actual['rendererBeforeMs']<previous_renderer or not -120000<=actual['nativeBeforeFromApplyMs']<=actual['nativeAfterFromApplyMs']<=120000 or (actual['role'].startswith('MOTION') and actual['nativeAfterFromApplyMs']>0) or (actual['role']=='STATIC_AFTER_REDUCE' and actual['nativeBeforeFromApplyMs']<0):raise ScopeError('LOGO_CUSTODY_UNKNOWN')
            previous_renderer=actual['rendererAfterMs']
    return private['frames']

def export_logo_review(source,temp,rows):
    expected={row['scenario']:validate_logo_metadata(row) for row in rows if row.get('logoReviewRetained') is True}
    if not expected:return False
    if set(expected)-{'reduce-during-entrance','reduced-startup'}:raise ScopeError('LOGO_CUSTODY_UNKNOWN')
    def directory(path,base=None):
        fd=os.open(path,os.O_RDONLY|os.O_NOFOLLOW|os.O_DIRECTORY,dir_fd=base);s=os.fstat(fd)
        if not stat.S_ISDIR(s.st_mode) or s.st_uid!=os.getuid() or stat.S_IMODE(s.st_mode)!=0o700:os.close(fd);raise ScopeError('LOGO_CUSTODY_UNKNOWN')
        return fd
    def leaf(fd,name,limit):
        handle=os.open(name,os.O_RDONLY|os.O_NOFOLLOW|os.O_NONBLOCK,dir_fd=fd)
        try:
            s=os.fstat(handle)
            if not stat.S_ISREG(s.st_mode) or s.st_uid!=os.getuid() or stat.S_IMODE(s.st_mode)!=0o600 or s.st_nlink!=1 or s.st_size>limit:raise ScopeError('LOGO_CUSTODY_UNKNOWN')
            with os.fdopen(handle,'rb',closefd=False) as f:data=f.read(limit+1)
            if len(data)!=s.st_size:raise ScopeError('LOGO_CUSTODY_UNKNOWN')
            return data,(s.st_dev,s.st_ino,s.st_size,s.st_mtime_ns,s.st_ctime_ns)
        finally:os.close(handle)
    root=directory(source);entries=[];source_files=[]
    try:
        if set(os.listdir(root))!=set(expected):raise ScopeError('LOGO_CUSTODY_UNKNOWN')
        for scenario in ('reduce-during-entrance','reduced-startup'):
            if scenario not in expected:continue
            child=directory(scenario,root)
            try:
                frames=expected[scenario];names=[LOGO_NAMES[f['role']] for f in frames]
                if set(os.listdir(child))!=set(names)|{'manifest.json'}:raise ScopeError('LOGO_CUSTODY_UNKNOWN')
                manifest,identity=leaf(child,'manifest.json',16384);private_frames=validate_logo_private_manifest(scenario,frames,json.loads(manifest))
                source_files.append((scenario,'manifest.json',identity))
                for frame,name in zip(private_frames,names):
                    data,identity=leaf(child,name,262144);g=frame['geometry'];validate_logo_png(data,g['cropWidth'],g['cropHeight'])
                    if hashlib.sha256(data).hexdigest()!=frame['sha256']:raise ScopeError('LOGO_CUSTODY_UNKNOWN')
                    entries.append((name,data,frame));source_files.append((scenario,name,identity))
            finally:os.close(child)
        if not 1<=len(entries)<=4 or len({name for name,_,_ in entries})!=len(entries):raise ScopeError('LOGO_CUSTODY_UNKNOWN')
        dest=temp/'kareero-desktop-logo-review-source';os.mkdir(dest,0o700);out=directory(dest);created=[]
        try:
            public_manifest=json.dumps({'schema':'desktop-entrance-logo-review-v1','frames':[frame for _,_,frame in entries]},sort_keys=True,separators=(',',':')).encode()
            for name,data in [(n,d) for n,d,_ in entries]+[('manifest.json',public_manifest)]:
                fd=os.open(name,os.O_WRONLY|os.O_CREAT|os.O_EXCL|os.O_NOFOLLOW,0o600,dir_fd=out)
                identity=os.fstat(fd);created.append((name,identity.st_dev,identity.st_ino))
                with os.fdopen(fd,'wb') as f:f.write(data);f.flush();os.fsync(f.fileno())
                reread,_=leaf(out,name,262144 if name!='manifest.json' else 16384)
                if reread!=data:raise ScopeError('LOGO_CUSTODY_UNKNOWN')
            if set(os.listdir(out))!={n for n,_,_ in entries}|{'manifest.json'}:raise ScopeError('LOGO_CUSTODY_UNKNOWN')
            for scenario,name,identity in source_files:
                child=directory(scenario,root)
                try:
                    _,current=leaf(child,name,262144 if name!='manifest.json' else 16384)
                    if current!=identity:raise ScopeError('LOGO_CUSTODY_UNKNOWN')
                    os.unlink(name,dir_fd=child)
                finally:os.close(child)
            for scenario in expected:os.rmdir(scenario,dir_fd=root)
            return True
        except Exception:
            try:
                for name,dev,ino in created:
                    s=os.stat(name,dir_fd=out,follow_symlinks=False)
                    if not stat.S_ISREG(s.st_mode) or s.st_dev!=dev or s.st_ino!=ino:raise ScopeError('LOGO_CUSTODY_UNKNOWN')
                    os.unlink(name,dir_fd=out)
                if os.listdir(out):raise ScopeError('LOGO_CUSTODY_UNKNOWN')
                os.rmdir(dest)
            except (OSError,ScopeError):pass
            raise
        finally:os.close(out)
    finally:os.close(root)

def validate_diagnostic_metadata(row):
    rules={'FOCUS_BANDS':({'minimum-keyboard-layout','narrow-keyboard-layout'},{'CLIENT_ALIGNMENT','PAINTED_FOCUS','PAIRED_FOCUS','NARROW_FOCUS'})}
    failures=row.get('evidence',{}).get('visualFailures');frames=row.get('diagnostic')
    if row.get('diagnosticFramesRetained') is not True or row.get('status') not in ('pass','blocked','fail') or row.get('cleanup')!='closed' or row.get('nativeBindingVerified') is not True or (failures is not None and not isinstance(failures,list)) or 'OWNER_WINDOW' in (failures or []) or not isinstance(frames,list) or len(frames) not in (1,2):raise ScopeError('DIAGNOSTIC_CUSTODY_UNKNOWN')
    paired=len(frames)==2;narrow_focus=all(isinstance(f,dict) and f.get('stage')=='NARROW_FOCUS' for f in frames)
    if not narrow_focus and 'NATIVE_VISIBILITY' in (failures or []):raise ScopeError('DIAGNOSTIC_CUSTODY_UNKNOWN')
    if narrow_focus:
        evidence=row.get('evidence');checkpoints=evidence.get('checkpoints') if isinstance(evidence,dict) else None
        focus=checkpoints.get('focusObservations') if isinstance(checkpoints,dict) else None
        if row.get('scenario')!='narrow-keyboard-layout' or not isinstance(focus,dict) or len({f.get('role') for f in frames})!=len(frames) or (paired and row.get('diagnosticSameDocument') is not True) or (not paired and 'diagnosticSameDocument' in row):raise ScopeError('DIAGNOSTIC_CUSTODY_UNKNOWN')
    elif paired:
        if row.get('diagnosticSameDocument') is not True or row.get('evidence',{}).get('checkpoints',{}).get('saveFocusPair') is not True or type(row.get('evidence',{}).get('focusPixels')) is not int or not 1<=row['evidence']['focusPixels']<=16777216:raise ScopeError('DIAGNOSTIC_CUSTODY_UNKNOWN')
    elif 'diagnosticSameDocument' in row or row['status']=='pass' or not isinstance(failures,list):raise ScopeError('DIAGNOSTIC_CUSTODY_UNKNOWN')
    for i,f in enumerate(frames):
        expected={'kind','stage','frameIndex','sha256','parentSha256','geometry','before','after'}|({'role','phase'} if narrow_focus else set())
        if not isinstance(f,dict) or set(f)!=expected or f['kind'] not in rules or row['scenario'] not in rules[f['kind']][0] or f['stage'] not in rules[f['kind']][1] or (not narrow_focus and paired and f['stage']!='PAIRED_FOCUS') or (not narrow_focus and not paired and f['stage'] not in failures) or type(f['frameIndex']) is not int or f['frameIndex']!=i or any(not isinstance(f[k],str) or not re.fullmatch('[0-9a-f]{64}',f[k]) for k in ('sha256','parentSha256')) or not finite_number(f['before']) or not finite_number(f['after']) or not 0<=f['before']<=f['after']<=120000:raise ScopeError('DIAGNOSTIC_CUSTODY_UNKNOWN')
        if narrow_focus:
            if f['role'] not in ('CREATE','SAVE') or f['phase'] not in ('AS_TABBED','AFTER_SCROLL'):raise ScopeError('DIAGNOSTIC_CUSTODY_UNKNOWN')
            role=focus.get(f['role'].lower());observation=role.get('asTabbed' if f['phase']=='AS_TABBED' else 'afterScroll') if isinstance(role,dict) else None
            if not isinstance(observation,dict) or observation.get('geometry')!='FULLY_VISIBLE' or observation.get('registration')!='VERIFIED' or observation.get('paint') not in ('VISIBLE','EXPECTED_OUTLINE_NOT_CONFIRMED'):raise ScopeError('DIAGNOSTIC_CUSTODY_UNKNOWN')
        g=f['geometry'];keys={'viewportWidth','viewportHeight','maskWidth','maskHeight'}
        if not isinstance(g,dict) or set(g)!=keys or any(not finite_number(g[k]) or not 0<g[k]<=4096 for k in keys) or g['maskWidth']>g['viewportWidth'] or g['maskHeight']>g['viewportHeight']:raise ScopeError('DIAGNOSTIC_CUSTODY_UNKNOWN')
    if paired and (frames[0]['after']>=frames[1]['before'] or frames[0]['geometry']!=frames[1]['geometry'] or (not narrow_focus and frames[0]['sha256']==frames[1]['sha256']) or frames[0]['parentSha256']==frames[1]['parentSha256']):raise ScopeError('DIAGNOSTIC_CUSTODY_UNKNOWN')

def validate_diagnostic_png(data,kind):
    if kind!='FOCUS_BANDS':raise ScopeError('DIAGNOSTIC_CUSTODY_UNKNOWN')
    if len(data)>16384 or data[:8]!=b'\x89PNG\r\n\x1a\n':raise ScopeError('DIAGNOSTIC_CUSTODY_UNKNOWN')
    at=8;header=False;ended=False;chunks=[]
    while at+12<=len(data):
        size=struct.unpack_from('>I',data,at)[0];end=at+size+12
        if end>len(data):raise ScopeError('DIAGNOSTIC_CUSTODY_UNKNOWN')
        typ=data[at+4:at+8];value=data[at+8:at+8+size]
        if zlib.crc32(typ+value)&0xffffffff!=struct.unpack_from('>I',data,at+8+size)[0]:raise ScopeError('DIAGNOSTIC_CUSTODY_UNKNOWN')
        if typ==b'IHDR' and not header and not chunks:
            if value!=struct.pack('>IIBBBBB',128,128,8,2,0,0,0):raise ScopeError('DIAGNOSTIC_CUSTODY_UNKNOWN')
            header=True
        elif typ==b'IDAT' and header and not ended:chunks.append(value)
        elif typ==b'IEND' and header and chunks and not value and end==len(data):ended=True
        else:raise ScopeError('DIAGNOSTIC_CUSTODY_UNKNOWN')
        at=end
    decoder=zlib.decompressobj();raw=decoder.decompress(b''.join(chunks),128*385+1)
    if not ended or at!=len(data) or len(raw)!=128*385 or not decoder.eof or decoder.unused_data:raise ScopeError('DIAGNOSTIC_CUSTODY_UNKNOWN')
    neutral=bytes((96,96,96));blue=bytes((21,78,117));palette={neutral,blue}
    tiles=[(28,12),(56,12),(84,12),(28,100),(56,100),(84,100),(12,28),(12,56),(12,84),(100,28),(100,56),(100,84)];tile_colors={}
    for y in range(128):
        line=raw[y*385:(y+1)*385]
        if line[0]!=0:raise ScopeError('DIAGNOSTIC_CUSTODY_UNKNOWN')
        for x in range(128):
            color=line[1+x*3:4+x*3]
            if color not in palette:raise ScopeError('DIAGNOSTIC_CUSTODY_UNKNOWN')
            if kind=='FOCUS_BANDS':
                tile=next((i for i,(tx,ty) in enumerate(tiles) if tx<=x<tx+16 and ty<=y<ty+16),None)
                if tile is None and color!=neutral:raise ScopeError('DIAGNOSTIC_CUSTODY_UNKNOWN')
                if tile is not None:
                    if tile in tile_colors and tile_colors[tile]!=color:raise ScopeError('DIAGNOSTIC_CUSTODY_UNKNOWN')
                    tile_colors[tile]=color

def export_diagnostics(source,temp,rows):
    expected={r['scenario'] for r in rows if r.get('diagnosticFramesRetained') is True}
    if source.is_symlink() or not source.is_dir():raise ScopeError('DIAGNOSTIC_CUSTODY_UNKNOWN')
    if {p.name for p in source.iterdir()}!=expected:raise ScopeError('DIAGNOSTIC_CUSTODY_UNKNOWN')
    if not expected:return None
    out=Path(tempfile.mkdtemp(prefix='kareero-desktop-review-only-',dir=temp));out.chmod(0o700)
    for name in sorted(expected):
        row=next(r for r in rows if r['scenario']==name);validate_diagnostic_metadata(row);src=source/name
        if src.is_symlink() or not src.is_dir():raise ScopeError('DIAGNOSTIC_CUSTODY_UNKNOWN')
        names={f'diagnostic-{i}.png' for i in range(len(row['diagnostic']))}|{'diagnostic.json'}
        if {p.name for p in src.iterdir()}!=names:raise ScopeError('DIAGNOSTIC_CUSTODY_UNKNOWN')
        meta=src/'diagnostic.json'
        if meta.is_symlink() or not meta.is_file() or meta.stat().st_size>4096:raise ScopeError('DIAGNOSTIC_CUSTODY_UNKNOWN')
        expected_meta={'schema':'desktop-focus-diagnostic-v1','scenario':name,'frames':row['diagnostic']}
        if len(row['diagnostic'])==2:expected_meta['sameDocument']=True
        if json.loads(meta.read_text(encoding='utf8'))!=expected_meta:raise ScopeError('DIAGNOSTIC_CUSTODY_UNKNOWN')
        dst=out/name;dst.mkdir(mode=0o700)
        for i,f in enumerate(row['diagnostic']):
            path=src/f'diagnostic-{i}.png'
            if path.is_symlink() or not path.is_file() or path.stat().st_size>16384 or sha(path)!=f['sha256']:raise ScopeError('DIAGNOSTIC_CUSTODY_UNKNOWN')
            validate_diagnostic_png(path.read_bytes(),f['kind']);owned_copy(path,dst/path.name)
        owned_copy(meta,dst/meta.name)
    return out

def sanitize_diagnostic_rows(rows):
    if not isinstance(rows,list):return rows,False
    output=[];invalid=False
    for row in rows:
        if not isinstance(row,dict):output.append(row);continue
        clean=dict(row)
        if isinstance(row.get('evidence'),dict) and 'preCloseObservation' in row['evidence'] and any(k in row for k in ('artworkFramesRetained','artwork','diagnosticFramesRetained','diagnostic','diagnosticSameDocument')):
            output.append(clean);continue
        if any(k in row for k in ('diagnosticFramesRetained','diagnostic','diagnosticSameDocument')):
            try:validate_diagnostic_metadata(row)
            except (ScopeError,TypeError,KeyError,ValueError):
                clean.pop('diagnosticFramesRetained',None);clean.pop('diagnostic',None);clean.pop('diagnosticSameDocument',None);invalid=True
        output.append(clean)
    return output,invalid

def optional_diagnostic_export(source,temp,rows,invalid):
    try:
        if invalid:raise ScopeError('DIAGNOSTIC_CUSTODY_UNKNOWN')
        value=export_diagnostics(source,temp,rows)
        return value,'READY' if value else 'NONE'
    except (ScopeError,OSError,ValueError,TypeError,KeyError,zlib.error,struct.error):return None,'UNAVAILABLE'

def artwork_publication_eligible(scope_exit, display_handback, isolated, cases, rows,selection='all'):
    # Only these terminal pairs are produced by a completed ordinary scenario run.
    terminal=(scope_exit,isolated.get('outcome'),isolated.get('reason'))
    if terminal not in ((0,'PASS','NONE'),(1,'INCOMPLETE','SCENARIOS_INCOMPLETE')):
        return False
    if display_handback!='CLOSED' or cases.get('capability')!='PASS' or isolated.get('caseLimit') is not None:
        return False
    if selection not in ('all','remainder','narrow-focus','motion-review','create-review') or (selection=='remainder' and cases.get('create-during-entrance')!='NOT_RUN') or (selection in ('narrow-focus','create-review','create-observe') and any(cases.get(k)!='NOT_RUN' for k in ('create-during-entrance','reduce-during-entrance','reduced-startup','minimum-keyboard-layout'))) or (selection=='motion-review' and any(cases.get(k)!='NOT_RUN' for k in ('create-during-entrance','minimum-keyboard-layout','narrow-keyboard-layout'))) or isolated.get('xsettings') not in ('CLOSED','UNAVAILABLE') or not isinstance(rows,list) or len(rows)!=(1 if selection in ('narrow-focus','create-review','create-observe') else 2 if selection=='motion-review' else 4 if selection=='remainder' else 5):
        return False
    if any(row.get('cleanup') not in ('closed','not-opened','closed-during-start') or
           (row.get('status')=='pass' and row.get('cleanup')!='closed') for row in rows):
        return False
    if terminal[0]==1 and not any(row.get('status') in ('blocked','fail') for row in rows):
        return False
    return True

def main():
    facts={'schema':'linux-desktop-scope-v2','mode':'ordinary','outcome':'INCOMPLETE','phase':'initial',
           'connectivity':'NOT_MEASURED','offlineColdReopen':'NOT_RUN','scopeExit':None,'cases':'NOT_RUN'}
    namespace=None;proc=None;work=None;created=False;target_ip=None;timed_out=False;timeout_reason=None
    try:
        scope_mode=os.environ.get('KAREERO_DESKTOP_SCOPE_MODE')
        if scope_mode not in ('ordinary-display-checks','ordinary-remaining-display-checks','ordinary-narrow-focus','ordinary-entrance-preferences','ordinary-create-focus-review','ordinary-create-observe','offline-diagnostic','offline-acceptance'):raise ScopeError('SCOPE_MODE_UNAVAILABLE')
        acceptance=scope_mode=='offline-acceptance';offline=scope_mode in ('offline-diagnostic','offline-acceptance');remainder=scope_mode=='ordinary-remaining-display-checks';narrow_focus=scope_mode=='ordinary-narrow-focus';motion=scope_mode=='ordinary-entrance-preferences';create_observe=scope_mode=='ordinary-create-observe';create_review=scope_mode in ('ordinary-create-focus-review','ordinary-create-observe');facts['mode']=scope_mode if offline or remainder or narrow_focus or motion or create_review else 'ordinary'
        if remainder or narrow_focus or motion or create_review:facts['createDuringEntrance']='SEPARATE_PREVIOUS_RUN'
        if acceptance:facts.pop('offlineColdReopen',None)
        if offline:facts['outsideAfter']='NOT_RUN'
        if os.getuid()==0: raise ScopeError('RUNNER_IS_ROOT')
        artifact=Path(os.environ['KAREERO_DESKTOP_BINARY']).resolve(strict=True)
        driver=Path(os.environ['KAREERO_DESKTOP_DRIVER']).resolve(strict=True)
        node=Path(shutil.which('node') or '').resolve(strict=True)
        repo=Path.cwd();fixture=repo/'tests/linux-desktop'
        baseline.guard_checkout(repo);baseline.guard_verification(repo)
        temp=Path(os.environ['RUNNER_TEMP']).resolve(strict=True)
        candidate_source=Path(os.environ['KAREERO_DESKTOP_SOURCE']).resolve(strict=True)
        if not candidate_source.is_relative_to(temp) or candidate_source.name!='source' or artifact!=candidate_source.parent/'target/x86_64-unknown-linux-gnu/release/kareero' or driver!=candidate_source.parent/'driver/bin/tauri-driver':
            raise ScopeError('BUILD_PROVENANCE_MISMATCH')
        baseline.verify(candidate_source,baseline.candidate_entries(repo),False)
        if any(str(x).startswith(('/tmp/','/run/')) for x in (temp,repo,artifact,driver,node)):
            raise ScopeError('MASKED_INPUT_LOCATION')
        work=Path(tempfile.mkdtemp(prefix='kareero-desktop-scope-',dir=temp));work.chmod(0o700)
        (work/'progress').mkdir(mode=0o700)
        expected_artifact=os.environ['KAREERO_DESKTOP_BINARY_SHA256']
        expected_driver=os.environ['KAREERO_DESKTOP_DRIVER_SHA256']
        native_driver_sha=os.environ['KAREERO_WEBKIT_DRIVER_SHA256']
        if expected_artifact!='0f724ff930ffd6a65260e8c5a188a51fa72ac6faf2f0379328576309c1401390' or artifact.stat().st_size!=13756224 or not re.fullmatch('[0-9a-f]{64}',native_driver_sha) or len(expected_driver)!=64 or sha(artifact)!=expected_artifact or sha(driver)!=expected_driver or sha(Path('/usr/bin/WebKitWebDriver'))!=native_driver_sha:
            raise ScopeError('BUILD_PROVENANCE_MISMATCH')
        static=candidate_source/'src/assets/vortex-static.png'
        if sha(static)!='ee9d35ab4f01d9f27343c6e225657431e66125d1dd1b48540f354246dddcba20': raise ScopeError('STATIC_ART_IDENTITY_MISMATCH')
        animated=candidate_source/'src/assets/vortex.png';verify_animated_asset(animated)
        for source,name in [(artifact,'kareero'),(driver,'tauri-driver'),(node,'node'),(static,'vortex-static.png'),(animated,'vortex.png')]:
            owned_copy(source,work/name)
        verify_animated_asset(work/'vortex.png')
        target=work/'fixture';target.mkdir(mode=0o700)
        for source in fixture.rglob('*'):
            relative=source.relative_to(fixture)
            if source.is_symlink(): raise ScopeError('FIXTURE_SYMLINK')
            if source.is_dir(): (target/relative).mkdir(mode=0o700,exist_ok=True)
            elif source.is_file():
                (target/relative).parent.mkdir(mode=0o700,parents=True,exist_ok=True)
                owned_copy(source,target/relative)
            else: raise ScopeError('FIXTURE_ENTRY_UNSAFE')
        scope=target/'scope.sh'
        if not scope.is_file(): raise ScopeError('SCOPE_SOURCE_MISSING')
        facts['artifactSha256']=sha(work/'kareero');facts['driverSha256']=sha(work/'tauri-driver')
        net=os.readlink('/proc/self/ns/net');host_pid=os.readlink('/proc/self/ns/pid');host_mnt=os.readlink('/proc/self/ns/mnt')
        if not net.startswith('net:['): raise ScopeError('NAMESPACE_IDENTITY_INVALID')
        if offline:
            candidates=[]
            resolved=subprocess.run(['/usr/bin/getent','ahostsv4','github.com'],stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,timeout=5,check=False)
            if resolved.returncode or len(resolved.stdout)>8192:raise ScopeError('OUTSIDE_CONTROL_UNAVAILABLE')
            for line in resolved.stdout.decode('ascii').splitlines():
                fields=line.split()
                if not fields:continue
                ip=fields[0]
                if ip not in candidates and ipaddress.ip_address(ip).is_global:candidates.append(ip)
            for ip in candidates[:3]:
                if online(ip):target_ip=ip;break
            if target_ip is None:raise ScopeError('OUTSIDE_CONTROL_UNAVAILABLE')
            facts['outsideBefore']='REACHABLE'
        facts['phase']='isolated-scope'
        args=['sudo','-n','unshare','--mount','--pid','--fork']+(['--net'] if offline else [])+[
              '/bin/sh',str(scope),str(os.getuid()),str(os.getgid()),str(work),target_ip if offline else '0.0.0.0',net,host_pid,host_mnt,expected_artifact,expected_driver,scope_mode if offline or remainder or narrow_focus or motion or create_review else 'ordinary',native_driver_sha]
        with (work/'scope.stdout').open('xb') as out,(work/'scope.stderr').open('xb') as err:
            proc=subprocess.Popen(args,stdout=out,stderr=err)
            started=time.monotonic();heartbeat=started;last_progress=started;result_seen=None;seen=set()
            while True:
                returned=proc.poll()
                if returned is not None: facts['scopeExit']=returned;break
                current=read_progress(work/'progress');new=sorted(set(current)-seen)
                now=time.monotonic()
                if new or now-heartbeat>=30:
                    print(json.dumps({'schema':'linux-desktop-progress-v2','elapsedSeconds':int(now-started),'new':new},sort_keys=True),flush=True)
                    if new:last_progress=now
                    seen.update(new);heartbeat=now
                if 'result-ready' in seen and result_seen is None: result_seen=now
                if result_seen is not None and now-result_seen>=15:
                    returned=proc.poll()
                    if returned is not None: facts['scopeExit']=returned;break
                    timed_out=True;timeout_reason='RESULT_TERMINAL_TIMEOUT';break
                if not ({'owner-01-capability-window-ready','owner-01-create-during-entrance-window-ready','owner-01-reduce-during-entrance-window-ready','owner-01-narrow-keyboard-layout-window-ready','cases-complete','result-ready'} & seen) and now-last_progress>=75:
                    returned=proc.poll()
                    if returned is not None: facts['scopeExit']=returned;break
                    timed_out=True;timeout_reason='CAPABILITY_NO_PROGRESS_TIMEOUT';break
                remaining=600-(now-started)
                if remaining<=0:
                    returned=proc.poll()
                    if returned is not None: facts['scopeExit']=returned;break
                    timed_out=True;timeout_reason='SCOPE_TERMINAL_TIMEOUT';break
                try: facts['scopeExit']=proc.wait(timeout=min(2,remaining));break
                except subprocess.TimeoutExpired: pass
        facts['scopeTimedOut']=timed_out
        if timed_out: facts['cases']='UNKNOWN'
        if offline and outside_after_due(target_ip,facts['scopeExit'],timed_out):
            facts['outsideAfter']='REACHABLE' if online(target_ip) else 'UNAVAILABLE'
        facts['progress']=read_progress(work/'progress')
        facts['progressQualification']='LIVE_SCOPE_SNAPSHOT' if timed_out else 'POST_TERMINAL_SNAPSHOT'
        facts['displayHandback']='CLOSED' if not timed_out and {'display-wm-closed','display-closed'}.issubset(facts['progress']) else 'UNKNOWN'
        facts['profiles']='NO_SCOPE_PROCESSES_RETAINED_IF_CREATED' if facts['displayHandback']=='CLOSED' else 'UNKNOWN'
        result=work/'result.json'
        isolated=None
        if 'result-ready' in facts['progress']:
            fd=os.open(result,os.O_RDONLY|os.O_NOFOLLOW|os.O_NONBLOCK)
            with os.fdopen(fd,'rb') as f:
                before=os.fstat(f.fileno());data=f.read(32769);after=os.fstat(f.fileno())
            if (stat.S_ISREG(before.st_mode) and before.st_uid==os.getuid() and before.st_nlink==1 and before.st_size<=32768 and len(data)<=32768 and
                (before.st_dev,before.st_ino,before.st_size,before.st_mtime_ns)==(after.st_dev,after.st_ino,after.st_size,after.st_mtime_ns)):
                isolated=json.loads(data.decode('utf8'))
        if not isinstance(isolated,dict) or isolated.get('schema')!='linux-desktop-isolated-v2':
            if timed_out: raise ScopeError(timeout_reason)
            raise ScopeError('SCOPE_EXIT_'+str(facts['scopeExit'])+'_RECEIPT_MISSING')
        if offline:
            cases=isolated.get('caseStatus');observation=isolated.get('socketObservation')
            control=isolated.get('restrictedControl');owned=isolated.get('ownedLaunchState','unknown');loopback=isolated.get('loopbackOnly')
            if isolated.get('mode')!=scope_mode or isolated.get('outcome') not in (('PASS','INCOMPLETE') if acceptance else ('INCOMPLETE',)):
                raise ScopeError('OFFLINE_RECEIPT_INVALID')
            if acceptance:
                cases,evidence,limit=validate_acceptance_receipt(isolated)
                facts['caseEvidence']=evidence
                if limit is not None:facts['caseLimit']=limit
            elif not isinstance(cases,dict) or cases!={k:'NOT_RUN' for k in ('capability','inputValidation','goalSaving','coldReopen','lockedSaveRetry')}:raise ScopeError('OFFLINE_RECEIPT_INVALID')
            validate_offline_control(loopback,control,owned)
            facts['cases']=cases;facts['restrictedControl']=control;facts['ownedLaunchState']=owned;facts['loopbackOnly']=loopback
            diagnostic_reason=isolated.get('reason')
            if not isinstance(diagnostic_reason,str) or not re.fullmatch('[A-Z0-9_]{1,64}',diagnostic_reason):raise ScopeError('OFFLINE_RECEIPT_INVALID')
            facts['diagnosticReason']=diagnostic_reason
            if observation is not None:
                roles=('driver','app','network','renderer','other');keys={'processes','routeRestricted','routeNonloopback','sameNet','differentNet','currentUnix','outerUnix','currentInet','outerInet','currentNetlink','outerNetlink','unmatched','peerOwned','peerUnknown'}
                if not isinstance(observation,dict) or set(observation)!={'schema','peerDiagnostic','roles'} or observation['schema']!='offline-route-observer-v1' or observation['peerDiagnostic'] not in ('AVAILABLE','UNAVAILABLE') or not isinstance(observation['roles'],dict) or set(observation['roles'])!=set(roles):raise ScopeError('OFFLINE_RECEIPT_INVALID')
                for role in roles:
                    counts=observation['roles'][role]
                    if not isinstance(counts,dict) or set(counts)!=keys or any(type(x) is not int or not 0<=x<=4096 for x in counts.values()):raise ScopeError('OFFLINE_RECEIPT_INVALID')
                    if counts['processes']!=counts['routeRestricted']+counts['routeNonloopback'] or counts['processes']!=counts['sameNet']+counts['differentNet'] or counts['routeNonloopback'] or counts['peerOwned']+counts['peerUnknown']!=counts['currentUnix']+counts['outerUnix']:raise ScopeError('OFFLINE_RECEIPT_INVALID')
                if any(observation['roles'][role]['processes']<1 for role in ('driver','app','network','renderer')):raise ScopeError('OFFLINE_RECEIPT_INVALID')
                facts['socketObservation']=observation
            if timed_out:raise ScopeError(timeout_reason)
            baseline.verify(candidate_source,baseline.candidate_entries(repo),False);baseline.guard_checkout(repo);baseline.guard_verification(repo)
            if sha(artifact)!=expected_artifact or artifact.stat().st_size!=13756224 or sha(driver)!=expected_driver or sha(Path('/usr/bin/WebKitWebDriver'))!=native_driver_sha:raise ScopeError('BUILD_PROVENANCE_MISMATCH')
            if acceptance:
                if facts['scopeExit'] not in (0,1) or facts['displayHandback']!='CLOSED' or facts.get('outsideBefore')!='REACHABLE' or facts['outsideAfter']!='REACHABLE' or facts['loopbackOnly'] is not True or facts['restrictedControl']!='NO_ROUTE' or facts['ownedLaunchState']!='closed' or isolated.get('ownership')!='known':raise ScopeError('OFFLINE_ACCEPTANCE_INCOMPLETE')
                if (facts['scopeExit']==0)!=(isolated.get('outcome')=='PASS') or (isolated.get('outcome')=='PASS' and (limit is not None or any(x!='PASS' for x in cases.values()))):raise ScopeError('OFFLINE_RECEIPT_INVALID')
                coldReopen=cold_reopen_accepted(cases,limit)
                with Path(os.environ['GITHUB_OUTPUT']).open('a',encoding='utf8') as output:output.write(f'coldReopen={coldReopen}\n')
                facts['coldReopen']=coldReopen;facts['phase']='scope-complete'
                if facts['scopeExit']!=0 or isolated.get('outcome')!='PASS' or any(x!='PASS' for x in cases.values()):raise ScopeError('SCENARIOS_INCOMPLETE')
                facts['outcome']='PASS';return 0
            if facts['scopeExit']!=1 or facts['displayHandback']!='CLOSED' or facts['outsideAfter']!='REACHABLE' or facts['loopbackOnly'] is not True or facts['restrictedControl']!='NO_ROUTE' or facts['ownedLaunchState']!='closed' or isolated.get('reason')!='OFFLINE_SOCKET_PROOF_HELD' or observation is None:raise ScopeError('OFFLINE_DIAGNOSTIC_INCOMPLETE')
            facts['diagnosticCollection']='COLLECTED';facts['reason']='OFFLINE_SOCKET_PROOF_HELD';facts['phase']='scope-complete'
            return_code=0
        else:
            return_code=None
        if offline:
            return return_code
        allowed={'capability','inputValidation','goalSaving','coldReopen','lockedSaveRetry','create-during-entrance','reduced-startup','reduce-during-entrance','minimum-keyboard-layout','narrow-keyboard-layout'}
        cases=isolated.get('caseStatus')
        if not isinstance(cases,dict) or any(k not in allowed or v not in ('PASS','FAIL','BLOCKED','NOT_RUN') for k,v in cases.items()):
            raise ScopeError('SCOPE_RECEIPT_INVALID')
        if any(cases.get(k)!='NOT_RUN' for k in ('inputValidation','goalSaving','coldReopen','lockedSaveRetry')) or (remainder and cases.get('create-during-entrance')!='NOT_RUN') or ((narrow_focus or create_review) and any(cases.get(k)!='NOT_RUN' for k in ('create-during-entrance','reduce-during-entrance','reduced-startup','minimum-keyboard-layout'))) or (motion and any(cases.get(k)!='NOT_RUN' for k in ('create-during-entrance','minimum-keyboard-layout','narrow-keyboard-layout'))):raise ScopeError('SCOPE_RECEIPT_INVALID')
        reason=isolated.get('reason')
        if not isinstance(reason,str) or not re.fullmatch('[A-Z0-9_]{1,64}',reason): raise ScopeError('SCOPE_RECEIPT_INVALID')
        if isolated.get('mode')!=(scope_mode if create_review else 'ordinary-narrow-focus' if narrow_focus else 'ordinary-entrance-preferences' if motion else 'ordinary-remaining-display-checks' if remainder else 'ordinary') or isolated.get('outcome') not in ('PASS','INCOMPLETE') or isolated.get('loopbackOnly') is not False or isolated.get('restrictedControl')!='NOT_RUN':
            raise ScopeError('SCOPE_RECEIPT_INVALID')
        evidence=isolated.get('caseEvidence',{})
        validate_ordinary_evidence(cases,evidence,'narrow-keyboard-layout' if narrow_focus or create_review else 'reduce-during-entrance' if remainder or motion else 'create-during-entrance')
        if create_observe and set(evidence)-{'capability','capabilityStartup','ordinaryCloseTraces'}:raise ScopeError('NONIMAGE_RECEIPT_INVALID')
        if 'coldReopen' in evidence and evidence['coldReopen']!={'sameStore':True,'stableIdsAndFields':True,'coldExits':2}: raise ScopeError('SCOPE_RECEIPT_INVALID')
        if 'lockedSaveRetry' in evidence:
            e=evidence['lockedSaveRetry']
            if not isinstance(e,dict) or set(e)!={'holdMs','lockLiveThroughReadback','unchangedWhileLocked','oneRetryRow'} or any(e[k] is not True for k in ('lockLiveThroughReadback','unchangedWhileLocked','oneRetryRow')) or not isinstance(e['holdMs'],(int,float)) or isinstance(e['holdMs'],bool) or not math.isfinite(e['holdMs']) or e['holdMs']<500:
                raise ScopeError('SCOPE_RECEIPT_INVALID')
        if (cases.get('coldReopen')=='PASS' and 'coldReopen' not in evidence) or (cases.get('lockedSaveRetry')=='PASS' and 'lockedSaveRetry' not in evidence): raise ScopeError('SCOPE_RECEIPT_INVALID')
        limit=isolated.get('caseLimit')
        if limit is not None and (not isinstance(limit,str) or not re.fullmatch('[A-Z0-9_]{1,64}',limit)): raise ScopeError('SCOPE_RECEIPT_INVALID')
        if create_observe:validate_nonimage_terminal(cases,isolated,facts,timed_out)
        isolated_projection={k:isolated.get(k) for k in ('schema','mode','outcome','reason','loopbackOnly','restrictedControl','caseStatus')}
        if not create_observe:facts['isolated']=isolated_projection
        if 'xsettings' in isolated:
            if isolated['xsettings'] not in ('UNAVAILABLE','CLOSED','UNKNOWN') or (isolated['xsettings']=='UNKNOWN' and isolated.get('outcome')=='PASS'): raise ScopeError('XSETTINGS_LIFECYCLE_UNKNOWN')
            isolated_projection['xsettings']=isolated['xsettings']
        isolated_projection['caseEvidence']=evidence
        if limit: isolated_projection['caseLimit']=limit
        diagnostic=isolated.get('socketDiagnostic')
        if diagnostic is not None:
            keys={'currentUnix','currentInet','currentNetlink','outerUnix','outerInet','outerNetlink','unmatched'}
            if not isinstance(diagnostic,dict) or set(diagnostic)!={'phase','role','counts'} or diagnostic['phase']!='family-audit' or diagnostic['role'] not in ('driver','app','network','renderer','other','lock-helper') or not isinstance(diagnostic['counts'],dict) or set(diagnostic['counts'])!=keys or any(type(v) is not int or not 0<=v<=4096 for v in diagnostic['counts'].values()):
                raise ScopeError('SOCKET_DIAGNOSTIC_INVALID')
            isolated_projection['socketDiagnostic']=diagnostic
        if create_observe:validate_nonimage_create(isolated.get('displayRows'),cases,evidence)
        display_rows,diagnostic_invalid=sanitize_diagnostic_rows(isolated.get('displayRows'))
        if display_rows is not None:
            display_rows=validate_display_checks(display_rows,cases,expected_artifact,evidence.get('ordinaryCloseTraces',{}),'create-observe' if create_observe else 'create-review' if create_review else 'narrow-focus' if narrow_focus else 'motion-review' if motion else 'remainder' if remainder else 'all')
            isolated_projection['displayRows']=[{k:v for k,v in row.items() if k!='reason'} for row in display_rows] if create_observe else display_rows
        if not create_observe:
            facts['cases']='SEE_ISOLATED_RECEIPT'
            facts['receiptQualification']='PROVISIONAL_SCOPE_LIFECYCLE_UNKNOWN' if timed_out else 'INNER_RECEIPT_ONLY'
        if timed_out: raise ScopeError(timeout_reason)
        baseline.verify(candidate_source,baseline.candidate_entries(repo),False);baseline.guard_checkout(repo);baseline.guard_verification(repo)
        if sha(artifact)!=expected_artifact or artifact.stat().st_size!=13756224 or sha(driver)!=expected_driver or sha(Path('/usr/bin/WebKitWebDriver'))!=native_driver_sha:raise ScopeError('BUILD_PROVENANCE_MISMATCH')
        facts['phase']='scope-complete'
        if create_observe:
            validate_nonimage_create(display_rows,cases,evidence)
            if (isolated.get('outcome')=='PASS') != (cases.get('narrow-keyboard-layout')=='PASS'):raise ScopeError('NONIMAGE_RECEIPT_INVALID')
            facts['isolated']=isolated_projection
            facts['cases']='SEE_ISOLATED_RECEIPT'
            facts['receiptQualification']='INNER_RECEIPT_ONLY'
            facts['imageTransfer']='DISABLED'
        else:
            artwork_eligible=artwork_publication_eligible(facts['scopeExit'],facts['displayHandback'],isolated,cases,display_rows,'create-observe' if create_observe else 'create-review' if create_review else 'narrow-focus' if narrow_focus else 'motion-review' if motion else 'remainder' if remainder else 'all')
            if artwork_eligible:
                artwork=export_artwork(work/'artwork',temp,cases,display_rows)
                if artwork:
                    with Path(os.environ['GITHUB_OUTPUT']).open('a',encoding='utf8') as output: output.write(f'artwork={artwork}\n')
                    facts['artworkReady']=True
                diagnostics,diagnostic_status=optional_diagnostic_export(work/'diagnostics',temp,display_rows,diagnostic_invalid)
                if diagnostics:
                    try:
                        with Path(os.environ['GITHUB_OUTPUT']).open('a',encoding='utf8') as output: output.write(f'diagnostic_artwork={diagnostics}\n')
                        facts['diagnosticArtworkReady']=True
                    except OSError:diagnostic_status='UNAVAILABLE'
                if diagnostic_status=='UNAVAILABLE':facts['diagnosticArtwork']='UNAVAILABLE'
                if motion:
                    try:
                        if export_logo_review(work/'logo-review',temp,display_rows):
                            with Path(os.environ['GITHUB_OUTPUT']).open('a',encoding='utf8') as output:output.write('logo_review=ready\n')
                            facts['logoReview']='READY'
                    except (ScopeError,OSError,ValueError,TypeError,KeyError,zlib.error,struct.error):facts['logoReview']='UNAVAILABLE'
                if create_review:
                    try:
                        if export_create_review(work/'create-review',temp,display_rows):
                            with Path(os.environ['GITHUB_OUTPUT']).open('a',encoding='utf8') as output:output.write('create_review=ready\n')
                            facts['createReview']='READY'
                    except (ScopeError,OSError,ValueError,TypeError,KeyError,zlib.error,struct.error):facts['createReview']='UNAVAILABLE'
            elif isolated.get('outcome')=='PASS':
                raise ScopeError('ARTWORK_CUSTODY_UNKNOWN')
        if facts['scopeExit'] != 0 or facts['displayHandback']!='CLOSED' or isolated.get('outcome')!='PASS':
            raise ScopeError('SCOPE_OR_CONTROL_INCOMPLETE')
        facts['outcome']='PASS'
    except (ScopeError,baseline.GuardError,OSError,KeyError,ValueError,TypeError,OverflowError,UnicodeError,zlib.error,struct.error,subprocess.SubprocessError) as error:
        if timed_out:
            facts['reason']=timeout_reason;facts['scopeLifecycle']='UNKNOWN'
            if not isinstance(error,ScopeError) or str(error)!=timeout_reason: facts['receiptRead']='INVALID_OR_UNAVAILABLE'
        else:
            facts['reason']=str(error) if isinstance(error,(ScopeError,baseline.GuardError)) else 'SCOPE_IO_OR_PROCESS_ERROR'
    finally:
        if facts.get('outsideAfter')=='NOT_RUN' and outside_after_due(target_ip,facts['scopeExit'],timed_out):
            facts['outsideAfter']='REACHABLE' if online(target_ip) else 'UNAVAILABLE'
        if proc is not None and facts['scopeExit'] is None:
            facts['scopeLifecycle']='UNKNOWN'
            if facts['cases']=='NOT_RUN': facts['cases']='UNKNOWN'
        if created and proc is not None and facts['scopeExit'] is not None:
            p=subprocess.run(['sudo','-n','ip','netns','pids',namespace],stdout=subprocess.PIPE,stderr=subprocess.PIPE,check=False)
            facts['networkNamespaceMembersZero']=(p.returncode==0 and not p.stdout.strip())
            if facts['networkNamespaceMembersZero']:
                p=subprocess.run(['sudo','-n','ip','netns','delete',namespace],stdout=subprocess.PIPE,stderr=subprocess.PIPE,check=False)
                facts['namespaceRemoved']=(p.returncode==0)
        elif created and proc is None:
            p=subprocess.run(['sudo','-n','ip','netns','pids',namespace],stdout=subprocess.PIPE,stderr=subprocess.PIPE,check=False)
            facts['networkNamespaceMembersZero']=(p.returncode==0 and not p.stdout.strip())
            if facts['networkNamespaceMembersZero']:
                p=subprocess.run(['sudo','-n','ip','netns','delete',namespace],stdout=subprocess.PIPE,stderr=subprocess.PIPE,check=False)
                facts['namespaceRemoved']=(p.returncode==0)
        if created and not (facts['networkNamespaceMembersZero'] and facts['namespaceRemoved']):
            facts['outcome']='INCOMPLETE';facts['cleanupReason']='NAMESPACE_CLEANUP_UNKNOWN'
            if 'reason' not in facts: facts['reason']='NAMESPACE_CLEANUP_UNKNOWN'
        print(json.dumps(facts,sort_keys=True))
    return 0 if facts['outcome']=='PASS' else 1

if __name__=='__main__':
    sys.exit(main())
