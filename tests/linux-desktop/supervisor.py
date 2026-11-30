"""Outer Actions supervisor. No product process runs with setup privilege."""
import hashlib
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
import baseline

class ScopeError(Exception):
    pass

def sha(path):
    h=hashlib.sha256()
    with path.open('rb') as f:
        for b in iter(lambda:f.read(65536),b''):
            h.update(b)
    return h.hexdigest()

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

def read_progress(directory):
    fixed={'shell-enter','namespaces-verified','mounts-ready','drop-attempt','drop-ready','display-ready','display-stop-attempt','display-wm-closed','display-closed',
           'node-start','scope-verified','control-complete','cases-start','cases-complete','a6-start','a6-complete','result-ready',
           'case-capability-pass','case-A1-start','case-A1-pass','case-A2-start','case-A2-pass','case-A3-first-close','case-A3-first-reopen',
           'case-A3-second-close','case-A3-pass','case-A4-start','case-A4-lock-held','case-A4-save-attempt','case-A4-failure-observed',
           'case-A4-lock-released','case-A4-retry','case-A4-pass'}
    owner=re.compile(r'owner-(?:0[1-9]|1[0-6])-(?:capability|core|a6-early|a6-reduced-startup|a6-inflight|a6-600x480|a6-narrow)-(?:start|baseline-ready|driver-spawned|driver-ready|session-request|session-created|audit-passed|window-ready|close-start|close-done|startup-delete-attempt|startup-delete-returned|startup-driver-signaled|startup-driver-closed|startup-scope-zero)')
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

def export_artwork(source, temp, statuses, a6_rows):
    if not source.is_dir() or source.is_symlink(): return None
    leaves=sorted(p.name for p in source.iterdir())
    if not leaves: return None
    if len(leaves)>2 or any(x not in ('a6-early','a6-inflight') or statuses.get(x)!='PASS' for x in leaves):
        raise ScopeError('ARTWORK_CUSTODY_UNKNOWN')
    out=Path(tempfile.mkdtemp(prefix='kar13-artwork-',dir=temp));out.chmod(0o700)
    for name in leaves:
        src=source/name;dst=out/name
        if src.is_symlink() or not src.is_dir() or sorted(x.name for x in src.iterdir())!=['a6-artwork-0.png','a6-artwork-1.png','a6-artwork.json']:
            raise ScopeError('ARTWORK_CUSTODY_UNKNOWN')
        meta_path=src/'a6-artwork.json'
        if meta_path.is_symlink() or meta_path.stat().st_size>4096: raise ScopeError('ARTWORK_CUSTODY_UNKNOWN')
        meta=json.loads(meta_path.read_text(encoding='utf8'))
        if set(meta)!= {'schema','scenario','frames'} or meta['schema']!='kar13-artwork-v1' or meta['scenario']!=name or len(meta['frames'])!=2:
            raise ScopeError('ARTWORK_CUSTODY_UNKNOWN')
        row=next((x for x in a6_rows if x['scenario']==name),None)
        if not row or row.get('artworkFramesRetained') is not True or row.get('artwork')!=meta['frames']:
            raise ScopeError('ARTWORK_CUSTODY_UNKNOWN')
        dst.mkdir(mode=0o700)
        for i in range(2):
            f=meta['frames'][i];p=src/f'a6-artwork-{i}.png'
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
        if meta['frames'][0]['timeOrigin']!=meta['frames'][1]['timeOrigin'] or meta['frames'][0]['after']>meta['frames'][1]['before']:
            raise ScopeError('ARTWORK_CUSTODY_UNKNOWN')
        owned_copy(meta_path,dst/meta_path.name)
    return out

def validate_a6(rows, cases, artifact_sha):
    scenarios={'a6-early','a6-reduced-startup','a6-inflight','a6-600x480','a6-narrow'}
    fields={'clock','source','start','witnessInstalled','beforeInput','pointerEvent','pointerListener','clickEvent','clickListener','afterInput','timeOrigin','elapsedMs','composite','motionComposite','staticComposite','frames','before','after','sha256','geometry','viewport','width','height','x','y','crop','left','right','top','bottom','changed','orangeA','orangeB','paleA','paleB','preferenceSource','kind','method','nativeClient','baseline','visualWidth','visualHeight','clientWidth','scrollWidth','scrollBefore','scrollAfter','focusPixels','captureSha256','foreground','foregroundMatch','background','backgroundMatch','frameIndex','parentSha256','devicePixelRatio'}
    def value(v,depth=0):
        if depth>9: raise ScopeError('A6_RECEIPT_INVALID')
        if v is None or isinstance(v,bool): return
        if isinstance(v,(int,float)):
            if not math.isfinite(v): raise ScopeError('A6_RECEIPT_INVALID')
            return
        if isinstance(v,str):
            if len(v)>160 or not re.fullmatch(r"[A-Za-z0-9 _.,:'-]+",v): raise ScopeError('A6_RECEIPT_INVALID')
            return
        if isinstance(v,list):
            if len(v)>8: raise ScopeError('A6_RECEIPT_INVALID')
            for x in v: value(x,depth+1)
            return
        if not isinstance(v,dict) or set(v)-fields: raise ScopeError('A6_RECEIPT_INVALID')
        for x in v.values(): value(x,depth+1)
    if not isinstance(rows,list) or len(rows)!=5: raise ScopeError('A6_RECEIPT_INVALID')
    for row in rows:
        if not isinstance(row,dict) or set(row)-{'scenario','status','cleanup','artifactSha256','reason','evidence','artworkFramesRetained','artwork','nativeBindingVerified'}:
            raise ScopeError('A6_RECEIPT_INVALID')
        scenario=row.get('scenario');status=row.get('status')
        if scenario not in scenarios or status not in ('pass','fail','blocked') or cases.get(scenario)!=status.upper(): raise ScopeError('A6_RECEIPT_INVALID')
        scenarios.remove(scenario)
        if row.get('artifactSha256')!=artifact_sha or row.get('cleanup') not in ('closed','not-opened','closed-during-start','unconfirmed','withheld','unknown'): raise ScopeError('A6_RECEIPT_INVALID')
        if status=='pass' and row.get('nativeBindingVerified') is not True: raise ScopeError('A6_RECEIPT_INVALID')
        for k in ('reason','evidence','artwork'):
            if k in row: value(row[k])
        if scenario in ('a6-early','a6-inflight') and status=='pass' and row.get('artworkFramesRetained') is not True: raise ScopeError('A6_RECEIPT_INVALID')
    return rows

def artwork_publication_eligible(scope_exit, display_handback, isolated, cases, rows):
    # Only these terminal pairs are produced by a completed ordinary scenario run.
    terminal=(scope_exit,isolated.get('outcome'),isolated.get('reason'))
    if terminal not in ((0,'PASS','NONE'),(1,'INCOMPLETE','SCENARIOS_INCOMPLETE')):
        return False
    if display_handback!='CLOSED' or cases.get('capability')!='PASS' or isolated.get('caseLimit') is not None:
        return False
    if isolated.get('xsettings') not in ('CLOSED','UNAVAILABLE') or not isinstance(rows,list) or len(rows)!=5:
        return False
    if any(row.get('cleanup') not in ('closed','not-opened','closed-during-start') or
           (row.get('status')=='pass' and row.get('cleanup')!='closed') for row in rows):
        return False
    if terminal[0]==1 and not any(row.get('status') in ('blocked','fail') for row in rows):
        return False
    return True

def main():
    facts={'schema':'kar13-linux-scope-v1','mode':'ordinary','outcome':'INCOMPLETE','phase':'initial',
           'connectivity':'NOT_MEASURED','offlineA3':'NOT_RUN','scopeExit':None,'cases':'NOT_RUN'}
    namespace=None;proc=None;work=None;created=False;target_ip=None;timed_out=False;timeout_reason=None
    try:
        if os.getuid()==0: raise ScopeError('RUNNER_IS_ROOT')
        artifact=Path(os.environ['KAR13_ARTIFACT']).resolve(strict=True)
        driver=Path(os.environ['KAR13_DRIVER']).resolve(strict=True)
        node=Path(shutil.which('node') or '').resolve(strict=True)
        repo=Path.cwd();fixture=repo/'tests/linux-desktop'
        baseline.guard_checkout(repo);baseline.guard_verification(repo)
        temp=Path(os.environ['RUNNER_TEMP']).resolve(strict=True)
        candidate_source=Path(os.environ['KAR13_SOURCE']).resolve(strict=True)
        if not candidate_source.is_relative_to(temp) or candidate_source.name!='source' or artifact!=candidate_source.parent/'target/x86_64-unknown-linux-gnu/release/kareero' or driver!=candidate_source.parent/'driver/bin/tauri-driver':
            raise ScopeError('BUILD_PROVENANCE_MISMATCH')
        baseline.verify(candidate_source,baseline.candidate_entries(repo),False)
        if any(str(x).startswith(('/tmp/','/run/')) for x in (temp,repo,artifact,driver,node)):
            raise ScopeError('MASKED_INPUT_LOCATION')
        work=Path(tempfile.mkdtemp(prefix='kar13-scope-',dir=temp));work.chmod(0o700)
        (work/'progress').mkdir(mode=0o700)
        expected_artifact=os.environ['KAR13_ARTIFACT_SHA']
        expected_driver=os.environ['KAR13_DRIVER_SHA']
        native_driver_sha=os.environ['KAR13_NATIVE_DRIVER_SHA']
        if expected_artifact!='0f724ff930ffd6a65260e8c5a188a51fa72ac6faf2f0379328576309c1401390' or artifact.stat().st_size!=13756224 or not re.fullmatch('[0-9a-f]{64}',native_driver_sha) or len(expected_driver)!=64 or sha(artifact)!=expected_artifact or sha(driver)!=expected_driver or sha(Path('/usr/bin/WebKitWebDriver'))!=native_driver_sha:
            raise ScopeError('BUILD_PROVENANCE_MISMATCH')
        static=candidate_source/'src/assets/vortex-static.png'
        if sha(static)!='ee9d35ab4f01d9f27343c6e225657431e66125d1dd1b48540f354246dddcba20': raise ScopeError('STATIC_ART_IDENTITY_MISMATCH')
        for source,name in [(artifact,'kareero'),(driver,'tauri-driver'),(node,'node'),(static,'vortex-static.png')]:
            owned_copy(source,work/name)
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
        facts['phase']='isolated-scope'
        args=['sudo','-n','unshare','--mount','--pid','--fork',
              '/bin/sh',str(scope),str(os.getuid()),str(os.getgid()),str(work),'0.0.0.0',net,host_pid,host_mnt,expected_artifact,expected_driver,'ordinary',native_driver_sha]
        with (work/'scope.stdout').open('xb') as out,(work/'scope.stderr').open('xb') as err:
            proc=subprocess.Popen(args,stdout=out,stderr=err)
            started=time.monotonic();heartbeat=started;last_progress=started;result_seen=None;seen=set()
            while True:
                returned=proc.poll()
                if returned is not None: facts['scopeExit']=returned;break
                current=read_progress(work/'progress');new=sorted(set(current)-seen)
                now=time.monotonic()
                if new or now-heartbeat>=30:
                    print(json.dumps({'schema':'kar13-linux-progress-v1','elapsedSeconds':int(now-started),'new':new},sort_keys=True),flush=True)
                    if new:last_progress=now
                    seen.update(new);heartbeat=now
                if 'result-ready' in seen and result_seen is None: result_seen=now
                if result_seen is not None and now-result_seen>=15:
                    returned=proc.poll()
                    if returned is not None: facts['scopeExit']=returned;break
                    timed_out=True;timeout_reason='RESULT_TERMINAL_TIMEOUT';break
                if not ({'owner-01-capability-window-ready','cases-complete','result-ready'} & seen) and now-last_progress>=75:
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
        if not isinstance(isolated,dict) or isolated.get('schema')!='kar13-linux-isolated-v1':
            if timed_out: raise ScopeError(timeout_reason)
            raise ScopeError('SCOPE_EXIT_'+str(facts['scopeExit'])+'_RECEIPT_MISSING')
        allowed={'capability','A1','A2','A3','A4','a6-early','a6-reduced-startup','a6-inflight','a6-600x480','a6-narrow'}
        cases=isolated.get('caseStatus')
        if not isinstance(cases,dict) or any(k not in allowed or v not in ('PASS','FAIL','BLOCKED','NOT_RUN') for k,v in cases.items()):
            raise ScopeError('SCOPE_RECEIPT_INVALID')
        if any(cases.get(k)!='NOT_RUN' for k in ('A1','A2','A3','A4')):raise ScopeError('SCOPE_RECEIPT_INVALID')
        reason=isolated.get('reason')
        if not isinstance(reason,str) or not re.fullmatch('[A-Z0-9_]{1,64}',reason): raise ScopeError('SCOPE_RECEIPT_INVALID')
        if isolated.get('mode')!='ordinary' or isolated.get('outcome') not in ('PASS','INCOMPLETE') or isolated.get('loopbackOnly') is not False or isolated.get('restrictedControl')!='NOT_RUN':
            raise ScopeError('SCOPE_RECEIPT_INVALID')
        evidence=isolated.get('caseEvidence',{})
        if not isinstance(evidence,dict) or set(evidence)-{'capability','A3','A4'}: raise ScopeError('SCOPE_RECEIPT_INVALID')
        if cases.get('capability')=='PASS' and evidence.get('capability')!={'loopbackListenersOwned':True,'rendererSandboxObserved':True,'normalCloseAndFamilyZero':True}: raise ScopeError('SCOPE_RECEIPT_INVALID')
        if 'A3' in evidence and evidence['A3']!={'sameStore':True,'stableIdsAndFields':True,'coldExits':2}: raise ScopeError('SCOPE_RECEIPT_INVALID')
        if 'A4' in evidence:
            e=evidence['A4']
            if not isinstance(e,dict) or set(e)!={'holdMs','lockLiveThroughReadback','unchangedWhileLocked','oneRetryRow'} or any(e[k] is not True for k in ('lockLiveThroughReadback','unchangedWhileLocked','oneRetryRow')) or not isinstance(e['holdMs'],(int,float)) or isinstance(e['holdMs'],bool) or not math.isfinite(e['holdMs']) or e['holdMs']<500:
                raise ScopeError('SCOPE_RECEIPT_INVALID')
        if (cases.get('A3')=='PASS' and 'A3' not in evidence) or (cases.get('A4')=='PASS' and 'A4' not in evidence): raise ScopeError('SCOPE_RECEIPT_INVALID')
        limit=isolated.get('caseLimit')
        if limit is not None and (not isinstance(limit,str) or not re.fullmatch('[A-Z0-9_]{1,64}',limit)): raise ScopeError('SCOPE_RECEIPT_INVALID')
        facts['isolated']={k:isolated.get(k) for k in ('schema','mode','outcome','reason','loopbackOnly','restrictedControl','caseStatus')}
        if 'xsettings' in isolated:
            if isolated['xsettings'] not in ('UNAVAILABLE','CLOSED','UNKNOWN') or (isolated['xsettings']=='UNKNOWN' and isolated.get('outcome')=='PASS'): raise ScopeError('XSETTINGS_LIFECYCLE_UNKNOWN')
            facts['isolated']['xsettings']=isolated['xsettings']
        facts['isolated']['caseEvidence']=evidence
        if limit: facts['isolated']['caseLimit']=limit
        diagnostic=isolated.get('socketDiagnostic')
        if diagnostic is not None:
            keys={'currentUnix','currentInet','currentNetlink','outerUnix','outerInet','outerNetlink','unmatched'}
            if not isinstance(diagnostic,dict) or set(diagnostic)!={'phase','role','counts'} or diagnostic['phase']!='family-audit' or diagnostic['role'] not in ('driver','app','network','renderer','other','lock-helper') or not isinstance(diagnostic['counts'],dict) or set(diagnostic['counts'])!=keys or any(type(v) is not int or not 0<=v<=4096 for v in diagnostic['counts'].values()):
                raise ScopeError('SOCKET_DIAGNOSTIC_INVALID')
            facts['isolated']['socketDiagnostic']=diagnostic
        a6_rows=isolated.get('a6Rows')
        if a6_rows is not None:
            a6_rows=validate_a6(a6_rows,cases,expected_artifact)
            facts['isolated']['a6Rows']=a6_rows
        facts['cases']='SEE_ISOLATED_RECEIPT'
        facts['receiptQualification']='PROVISIONAL_SCOPE_LIFECYCLE_UNKNOWN' if timed_out else 'INNER_RECEIPT_ONLY'
        if timed_out: raise ScopeError(timeout_reason)
        baseline.verify(candidate_source,baseline.candidate_entries(repo),False);baseline.guard_checkout(repo);baseline.guard_verification(repo)
        if sha(artifact)!=expected_artifact or artifact.stat().st_size!=13756224 or sha(driver)!=expected_driver or sha(Path('/usr/bin/WebKitWebDriver'))!=native_driver_sha:raise ScopeError('BUILD_PROVENANCE_MISMATCH')
        facts['phase']='scope-complete'
        if artwork_publication_eligible(facts['scopeExit'],facts['displayHandback'],isolated,cases,a6_rows):
            artwork=export_artwork(work/'artwork',temp,cases,a6_rows)
            if artwork:
                with Path(os.environ['GITHUB_OUTPUT']).open('a',encoding='utf8') as output: output.write(f'artwork={artwork}\n')
                facts['artworkReady']=True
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
