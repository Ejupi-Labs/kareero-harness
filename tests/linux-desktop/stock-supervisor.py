"""Stock-runner diagnostic; raw child output stays in bounded private memory."""
import ctypes
import errno
import fcntl
import hashlib
import json
import os
from pathlib import Path
import random
import re
import resource
import selectors
import signal
import stat
import subprocess
import sys
import tempfile
import time
import baseline

LIMIT=16384
class Incomplete(Exception): pass
def fail(code): raise Incomplete(code)
def digest(path): return hashlib.sha256(Path(path).read_bytes()).hexdigest()
def set_zero_core_limit():
    resource.setrlimit(resource.RLIMIT_CORE,(0,0))
    if resource.getrlimit(resource.RLIMIT_CORE)!=(0,0): os._exit(125)
def unprivileged_executable(path):
    p=Path(path).resolve(strict=True)
    if p.stat().st_mode & (stat.S_ISUID|stat.S_ISGID):fail('EXECUTABLE_PRIVILEGE_UNAVAILABLE')
    try:cap=os.getxattr(p,'security.capability')
    except OSError as error:
        if error.errno!=errno.ENODATA:fail('EXECUTABLE_CAPABILITY_UNKNOWN')
    else:
        if cap:fail('EXECUTABLE_PRIVILEGE_UNAVAILABLE')
def protect_supervisor():
    # This affects the diagnostic supervisor only; exec restores the normal
    # dumpable policy for its unprivileged children. Child resource limits
    # are separately imposed before exec; handler outcomes are not observed.
    libc=ctypes.CDLL(None,use_errno=True)
    if libc.prctl(4,0,0,0,0)!=0 or libc.prctl(3,0,0,0,0)!=0:fail('SUPERVISOR_DUMP_GUARD_UNKNOWN')
    resource.setrlimit(resource.RLIMIT_CORE,(0,0))
    if resource.getrlimit(resource.RLIMIT_CORE)!=(0,0):fail('SUPERVISOR_CORE_LIMIT_UNKNOWN')
def subreaper():
    libc=ctypes.CDLL(None,use_errno=True);value=ctypes.c_int()
    if libc.prctl(36,1,0,0,0)!=0 or libc.prctl(37,ctypes.byref(value),0,0,0)!=0 or value.value!=1:
        fail('SUBREAPER_UNAVAILABLE')
def info(pid):
    text=Path(f'/proc/{pid}/stat').read_text(encoding='ascii')
    fields=text[text.rfind(')')+2:].split()
    if len(fields)<20 or not fields[19].isdigit(): fail('PROCESS_IDENTITY_UNAVAILABLE')
    return {'pid':pid,'start':fields[19],'ppid':int(fields[1]),'state':fields[0]}
def children(pid):
    # Children may be created by any thread, not only the thread-group leader.
    task=Path(f'/proc/{pid}/task'); tids=sorted(p.name for p in task.iterdir() if p.name.isdigit())
    result=set()
    for tid in tids:
        text=(task/tid/'children').read_text(encoding='ascii')
        result.update(int(x) for x in text.split())
    if tids!=sorted(p.name for p in task.iterdir() if p.name.isdigit()): fail('PROCESS_TREE_RACE')
    return result
def family(root):
    todo=[root];found={}
    while todo:
        pid=todo.pop()
        if pid in found: continue
        before=info(pid);found[pid]=before;todo.extend(children(pid))
        if info(pid)['start']!=before['start']: fail('PROCESS_TREE_RACE')
        if len(found)>128: fail('PROCESS_TREE_LIMIT')
    return found

def privilege_decision(role,same_uid,cap_zero,child_is_app,parent_is_app):
    if same_uid and cap_zero:return 'ACCEPT'
    if role=='BWRAP' and same_uid and not cap_zero and child_is_app is False and parent_is_app is True:return 'WAIT'
    return 'REJECT'

def direct_inventory(root,root_start,keep):
    if root in keep:fail('OWNED_DIRECT_INVENTORY_UNKNOWN')
    expected={**keep,root:root_start}
    if children(os.getpid())!=set(expected):fail('OWNED_DIRECT_INVENTORY_UNKNOWN')
    for pid,start in expected.items():
        current=info(pid)
        if current['start']!=start or current['state']=='Z':fail('OWNED_DIRECT_INVENTORY_UNKNOWN')
    if children(os.getpid())!=set(expected):fail('OWNED_DIRECT_INVENTORY_UNKNOWN')

def userns_parent_matches(root,root_start,pid,pid_start):
    appfd=childfd=parentfd=None
    try:
        appfd=os.open(f'/proc/{root}/ns/user',os.O_RDONLY|os.O_CLOEXEC)
        childfd=os.open(f'/proc/{pid}/ns/user',os.O_RDONLY|os.O_CLOEXEC)
        # Linux nsfs.h: NS_GET_PARENT is _IO(0xb7, 0x2).
        parentfd=fcntl.ioctl(childfd,0xb702)
        appstat=os.fstat(appfd);childstat=os.fstat(childfd);parentstat=os.fstat(parentfd)
        selfstat=os.stat('/proc/self/ns/user');appnow=os.stat(f'/proc/{root}/ns/user');childnow=os.stat(f'/proc/{pid}/ns/user')
        key=lambda s:(s.st_dev,s.st_ino)
        if info(root)['start']!=root_start or info(pid)['start']!=pid_start or key(appstat)!=key(appnow) or key(childstat)!=key(childnow):return None
        return key(appstat)==key(selfstat) and key(childstat)!=key(appstat) and key(parentstat)==key(appstat)
    except (OSError,ValueError,Incomplete):return None
    finally:
        for fd in (parentfd,childfd,appfd):
            if fd is not None:os.close(fd)

def audit_family_privilege(root,root_start,keep,bwrap_path,bwrap_hash,env,row,phase):
    try:
        direct_inventory(root,root_start,keep)
        members=family(root)
        if root not in members or members[root]['start']!=root_start:fail('APP_IDENTITY_UNKNOWN')
        app_user=os.readlink(f'/proc/{root}/ns/user');self_user=os.readlink('/proc/self/ns/user')
        if app_user!=self_user:fail('APP_USER_NAMESPACE_UNKNOWN')
        waiting=False
        for pid,p in members.items():
            status=Path(f'/proc/{pid}/status').read_text(encoding='ascii')
            uid=re.search(r'^Uid:\s*(\d+)\s+(\d+)\s+',status,re.M)
            cap=re.search(r'^CapEff:\s*([0-9a-fA-F]+)\s*$',status,re.M)
            if not uid or not cap:fail('FAMILY_PRIVILEGE_UNKNOWN')
            if not re.search(r'^Max core file size\s+0\s+0\s+',Path(f'/proc/{pid}/limits').read_text(encoding='ascii'),re.M):fail('FAMILY_CORE_LIMIT_UNKNOWN')
            same_uid=[uid.group(1),uid.group(2)]==[str(os.getuid()),str(os.geteuid())]
            cap_zero=int(cap.group(1),16)==0
            if same_uid and cap_zero:
                if info(pid)['start']!=p['start']:fail('PROCESS_TREE_RACE')
                continue
            child_user=os.readlink(f'/proc/{pid}/ns/user')
            executable=os.readlink(f'/proc/{pid}/exe')
            role='APP' if pid==root else 'OTHER'
            if pid!=root and executable==str(bwrap_path) and digest(f'/proc/{pid}/exe')==bwrap_hash and digest(bwrap_path)==bwrap_hash:
                role='BWRAP'
            elif pid!=root and Path(executable).name=='WebKitWebProcess':
                try:package_owns(Path(executable),'libwebkit2gtk-4.1-0',env);role='WEBKIT_RENDERER'
                except (Incomplete,OSError,UnicodeError,subprocess.SubprocessError):role='OTHER'
            if info(pid)['start']!=p['start']:fail('PROCESS_TREE_RACE')
            parent_is_app=userns_parent_matches(root,root_start,pid,p['start']) if role=='BWRAP' and same_uid and not cap_zero else None
            decision=privilege_decision(role,same_uid,cap_zero,child_user==app_user,parent_is_app)
            if row['firstPrivilegeObservation'] is None:
                row['firstPrivilegeObservation']={'phase':phase,'role':role,'sameUid':same_uid,'capEff':'ZERO' if cap_zero else 'NONZERO',
                    'childUserIsApp':child_user==app_user,'childUserParentIsApp':'UNKNOWN' if parent_is_app is None else parent_is_app,
                    'decision':decision}
            if decision=='REJECT':fail('FAMILY_PRIVILEGE_UNAVAILABLE')
            if decision=='WAIT':waiting=True
        direct_inventory(root,root_start,keep)
        return members,waiting
    except Incomplete:
        if row['firstPrivilegeObservation'] is None:
            row['firstPrivilegeObservation']={'phase':phase,'role':'UNKNOWN','sameUid':'UNKNOWN','capEff':'UNKNOWN',
                'childUserIsApp':'UNKNOWN','childUserParentIsApp':'UNKNOWN','decision':'UNAVAILABLE'}
        raise
    except (OSError,UnicodeError,ValueError):
        if row['firstPrivilegeObservation'] is None:
            row['firstPrivilegeObservation']={'phase':phase,'role':'UNKNOWN','sameUid':'UNKNOWN','capEff':'UNKNOWN',
                'childUserIsApp':'UNKNOWN','childUserParentIsApp':'UNKNOWN','decision':'UNAVAILABLE'}
        fail('FAMILY_PRIVILEGE_UNKNOWN')
def command(argv,env,timeout=5,input_bytes=None,observation=None,phase=None):
    entry=None
    if observation is not None:
        if phase not in ('ACTIVATE','ACTIVE_WINDOW','FOCUS','PROOF_BEFORE','CAPTURE','PROOF_AFTER','CLOSE'):fail('HELPER_PHASE_INVALID')
        entry={'phase':phase,'terminal':'UNKNOWN'};observation.append(entry)
    try:
        p=subprocess.run(argv,env=env,input=input_bytes,stdout=subprocess.PIPE,stderr=subprocess.PIPE,
                         timeout=timeout,check=False,preexec_fn=set_zero_core_limit,close_fds=True)
    except subprocess.TimeoutExpired:
        if entry is not None:entry['terminal']='TIMEOUT'
        raise
    except (OSError,subprocess.SubprocessError):
        if entry is not None:entry['terminal']='UNAVAILABLE'
        raise
    if entry is not None:
        if p.returncode>=0:entry.update(terminal='EXIT',code=p.returncode)
        else:
            names={int(signal.SIGTERM):'SIGTERM',int(signal.SIGKILL):'SIGKILL',int(signal.SIGABRT):'SIGABRT',int(signal.SIGSEGV):'SIGSEGV',int(signal.SIGPIPE):'SIGPIPE'}
            entry.update(terminal='SIGNAL',signal=names.get(-p.returncode,'OTHER_SIGNAL'))
        if phase in ('PROOF_BEFORE','PROOF_AFTER') and p.returncode!=0:
            allowed={b'X11_DIAGNOSTIC='+x.encode()+b'\n':x for x in ('OWNERSHIP','GEOMETRY','STACKING','CONTENT_CHILD','UNAVAILABLE')}
            entry['x11Reason']=allowed.get(p.stderr,'UNAVAILABLE')
    if len(p.stdout)>16384 or len(p.stderr)>16384:
        if entry is not None:entry['output']='LIMIT'
        fail('HELPER_OUTPUT_LIMIT')
    if p.returncode!=0: fail('HELPER_FAILED')
    return p.stdout

def package_version(name,env):
    value=command(['/usr/bin/dpkg-query','-W','-f=${Version}|${Architecture}|${db:Status-Status}\n',name],env).decode('ascii','strict').strip()
    if not re.fullmatch(r'[A-Za-z0-9.+:~_-]{1,80}\|(amd64|all)\|installed',value):fail('PACKAGE_IDENTITY_UNKNOWN')
    return value

def package_owns(path,name,env):
    value=command(['/usr/bin/dpkg-query','-S',str(path)],env).decode('utf8','strict').strip()
    if value not in (f'{name}: {path}',f'{name}:amd64: {path}'):fail('PACKAGE_OWNER_UNKNOWN')

def has_mapped_library(data,path):
    if len(data)>2097152:fail('WEBKIT_MAPS_UNAVAILABLE')
    target=os.fsencode(str(path))
    return any(line.split(None,5)[-1]==target for line in data.splitlines() if len(line.split(None,5))==6)

def parse_bwrap_modes(data):
    if len(data)>1048576:raise ValueError('profile list too large')
    text=data.decode('utf8','strict');seen={}
    for line in text.splitlines():
        match=re.fullmatch(r'(bwrap|unpriv_bwrap) \(([^()]{1,32})\)',line)
        if match:seen.setdefault(match.group(1),[]).append(match.group(2))
        else:
            for name in ('bwrap','unpriv_bwrap'):
                if line==name or line.startswith(name+' '):seen.setdefault(name,[]).append('INVALID')
    result={}
    for name in ('bwrap','unpriv_bwrap'):
        values=seen.get(name,[])
        result[name]=('AMBIGUOUS' if len(values)>1 else 'NOT_LISTED' if not values else
                      values[0].upper() if values[0] in ('enforce','complain','unconfined','kill','prompt') else 'UNKNOWN_MODE')
    return result

def bwrap_profile(env):
    result={'file':'UNAVAILABLE','bwrap':'UNAVAILABLE','unpriv_bwrap':'UNAVAILABLE'}
    profile=Path('/etc/apparmor.d/bwrap-userns-restrict')
    try:
        mode=profile.lstat().st_mode
        if stat.S_ISREG(mode):
            try:package_owns(profile,'apparmor',env);result['file']='PRESENT_OWNED'
            except (Incomplete,OSError,UnicodeError,subprocess.SubprocessError):result['file']='PRESENT_OWNER_UNAVAILABLE'
        else:result['file']='NONREGULAR'
    except FileNotFoundError:result['file']='NOT_PRESENT'
    except OSError:pass
    try:
        with open('/sys/kernel/security/apparmor/profiles','rb') as source:data=source.read(1048577)
        result.update(parse_bwrap_modes(data))
    except (OSError,UnicodeError,ValueError):pass
    return result
def stderr_classes(data,truncated):
    if truncated:return ['TRUNCATED']
    if not data:return ['EMPTY']
    try: lines=data.decode('utf8','strict').splitlines()
    except UnicodeError:return ['INVALID_UTF8']
    result=set()
    for line in lines:
        if line=='bwrap: Creating new namespace failed: Operation not permitted': result.add('BWRAP_NAMESPACE_EPERM_TEXT')
        elif line=='bwrap: Creating new namespace failed: nesting depth or /proc/sys/user/max_*_namespaces exceeded (ENOSPC)': result.add('BWRAP_NAMESPACE_ENOSPC_TEXT')
        elif re.fullmatch(r'bwrap: No permissions to creating new namespace, likely because the kernel does not allow non-privileged user namespaces\..*',line): result.add('BWRAP_NAMESPACE_PERMISSION_TEXT')
        elif re.fullmatch(r'.{0,256}Failed to read pid from child process',line): result.add('WEBKIT_CHILD_PID_READ_TEXT')
        elif re.fullmatch(r'.{0,256}Unable to spawn a new child process: .{1,512}',line): result.add('WEBKIT_CHILD_SPAWN_TEXT')
        elif re.fullmatch(r'.{0,256}Failed to fully launch dbus-proxy: .{1,512}',line): result.add('WEBKIT_DBUS_PROXY_LAUNCH_TEXT')
        elif re.fullmatch(r'.{0,256}Failed to make syncfds for dbus-proxy: .{1,512}',line): result.add('WEBKIT_DBUS_PROXY_SYNC_TEXT')
        elif re.fullmatch(r'.{0,256}Failed to start dbus proxy: .{1,512}',line): result.add('WEBKIT_DBUS_PROXY_START_TEXT')
        elif re.fullmatch(r'bwrap: setting up uid map: (?:Operation not permitted|Permission denied)',line): result.add('BWRAP_UID_MAP_PERMISSION_TEXT')
        elif re.fullmatch(r'bwrap: setting up gid map: (?:Operation not permitted|Permission denied)',line): result.add('BWRAP_GID_MAP_PERMISSION_TEXT')
        elif re.fullmatch(r'bwrap: error writing to setgroups: (?:Operation not permitted|Permission denied)',line): result.add('BWRAP_SETGROUPS_PERMISSION_TEXT')
        else: result.add('UNCLASSIFIED')
    return sorted(result) if result else ['UNCLASSIFIED']

def append_control_events(events,chunk,event_invalid):
    if event_invalid or len(events)+len(chunk)>4096:return True
    events.extend(chunk)
    return False

def parse_control_events(events,event_eof,event_invalid):
    valid={b'CONTROL_SANDBOX_ENABLED',b'CONTROL_LOAD_FINISHED',b'CONTROL_RENDER_READY',b'CONTROL_RENDER_UNAVAILABLE',b'CONTROL_GTK_UNAVAILABLE',b'CONTROL_SANDBOX_UNAVAILABLE',b'SITE=WEBKIT_PROCESS_LAUNCHER_PID_READ',b'SITE=WEBKIT_DBUS_PROXY_LAUNCH',b'SITE=WEBKIT_DBUS_PROXY_SYNC',b'SITE=WEBKIT_DBUS_PROXY_START'}
    if event_invalid or not event_eof or not isinstance(events,(bytes,bytearray)) or len(events)>4096:fail('CONTROL_EVENT_INVALID')
    data=bytes(events)
    if data and not data.endswith(b'\n'):fail('CONTROL_EVENT_INVALID')
    entries=data[:-1].split(b'\n') if data else []
    if any(x not in valid for x in entries):fail('CONTROL_EVENT_INVALID')
    return {'sandboxReadback':'ENABLED' if b'CONTROL_SANDBOX_ENABLED' in entries else 'UNKNOWN',
            'load':'FINISHED' if b'CONTROL_LOAD_FINISHED' in entries else 'UNKNOWN',
            'renderReady':('CONFLICT' if b'CONTROL_RENDER_READY' in entries and b'CONTROL_RENDER_UNAVAILABLE' in entries else 'READY' if b'CONTROL_RENDER_READY' in entries else 'UNAVAILABLE' if b'CONTROL_RENDER_UNAVAILABLE' in entries else 'NOT_REPORTED'),
            'glibSites':sorted(x.decode('ascii')[5:] for x in set(entries) if x.startswith(b'SITE='))}

class Owned:
    def __init__(self,argv,env,cwd,sel,event_fd=None):
        self.proc=subprocess.Popen(argv,env=env,cwd=cwd,stdin=subprocess.DEVNULL,stdout=subprocess.PIPE,
                                   stderr=subprocess.PIPE,close_fds=True,pass_fds=(() if event_fd is None else (event_fd,)),preexec_fn=set_zero_core_limit)
        self.start=None;self.setup_ok=True
        try:self.start=info(self.proc.pid)['start']
        except (OSError,ValueError,Incomplete):self.setup_ok=False
        self.buffers={'stdout':bytearray(),'stderr':bytearray()};self.truncated={'stdout':False,'stderr':False};self.eof=set()
        for name in ('stdout','stderr'):
            stream=getattr(self.proc,name)
            try:os.set_blocking(stream.fileno(),False);sel.register(stream,selectors.EVENT_READ,(self,name))
            except (OSError,ValueError,KeyError):self.setup_ok=False
    def closed(self): return self.proc.poll() is not None and self.eof=={'stdout','stderr'}
    def signal_owned(self,sig):
        if self.proc.poll() is not None:return
        if info(self.proc.pid)['start']!=self.start: fail('HELPER_IDENTITY_UNKNOWN')
        os.kill(self.proc.pid,sig)

def pump(sel,timeout=.1):
    for key,_ in sel.select(timeout):
        owner,name=key.data
        try:data=os.read(key.fileobj.fileno(),4096)
        except BlockingIOError:continue
        if not data:
            sel.unregister(key.fileobj);key.fileobj.close();owner.eof.add(name);continue
        room=LIMIT-len(owner.buffers[name]);owner.buffers[name].extend(data[:room])
        if len(data)>room:owner.truncated[name]=True
def wait_for(sel,predicate,seconds):
    end=time.monotonic()+seconds
    while time.monotonic()<end:
        pump(sel)
        if predicate():return True
    return False
def terminal(p):
    value=p.proc.poll()
    if value is None:return {'kind':'UNKNOWN','value':None}
    if value>=0:return {'kind':'EXIT','value':value}
    try:return {'kind':'SIGNAL','value':signal.Signals(-value).name}
    except ValueError:return {'kind':'UNKNOWN','value':None}
def assert_display_owner(xvfb,number):
    if xvfb.proc.poll() is not None or not xvfb.start or info(xvfb.proc.pid)['start']!=xvfb.start:fail('DISPLAY_IDENTITY_UNKNOWN')
    if Path(f'/tmp/.X{number}-lock').read_text(encoding='ascii').strip()!=str(xvfb.proc.pid):fail('DISPLAY_IDENTITY_UNKNOWN')
def finish_foreign(sel,keep,seconds=8):
    def done():
        direct=children(os.getpid())
        for pid,start in keep.items():
            if pid not in direct or info(pid)['start']!=start:fail('HELPER_IDENTITY_UNKNOWN')
        for pid in direct-set(keep):
            try:os.waitpid(pid,os.WNOHANG)
            except ChildProcessError:fail('CHILD_REAP_UNKNOWN')
        return children(os.getpid())==set(keep)
    return wait_for(sel,done,seconds)

def recover_owned(row,sel,app,helpers,env,display_number,launch_attempted):
    """Bounded graceful cleanup; only direct owned handles may be signalled."""
    errors=[]
    def attempt(label,fn):
        try:fn()
        except (Incomplete,OSError,ValueError,subprocess.SubprocessError):errors.append(label)
    if app is not None:
        if app.proc.poll() is None:
            def close_app():
                app.signal_owned(signal.SIGTERM);row['closeMethod']='SIGTERM_RECOVERY'
            attempt('APP_SIGNAL',close_app)
        if wait_for(sel,app.closed,8):
            row['terminal']=terminal(app);row['streamsClosed']=True
            row['stderrClasses']=stderr_classes(bytes(app.buffers['stderr']),app.truncated['stderr'])
        else:errors.append('APP_TERMINAL')
    elif launch_attempted:
        errors.append('APP_HANDLE')
    # Signal only the exact retained WM process, never an unbound X server.
    wm=helpers.get('wm')
    if wm is not None and wm.proc.poll() is None:
        attempt('WM_SIGNAL',lambda:wm.signal_owned(signal.SIGTERM))
    for name in ('bus','xvfb'):
        helper=helpers.get(name)
        if helper is not None and helper.proc.poll() is None:attempt(name.upper()+'_SIGNAL',lambda h=helper:h.signal_owned(signal.SIGTERM))
    for helper in helpers.values():
        if not wait_for(sel,helper.closed,5):errors.append('HELPER_TERMINAL')
    # A lost app handle can never be repaired into a positive root receipt.
    if app is None and launch_attempted:errors.append('APP_LIFECYCLE')
    if app is not None and not app.closed():errors.append('APP_LIFECYCLE')
    zero=False
    direct_closed=(app is None and not launch_attempted or app is not None and app.closed()) and all(h.closed() for h in helpers.values())
    if direct_closed:
        try:zero=finish_foreign(sel,{})
        except (Incomplete,OSError,ValueError):errors.append('FAMILY')
    if not zero:errors.append('FAMILY')
    if app is None and not launch_attempted and zero:row['familyZero']=True
    elif app is not None and app.closed() and zero:row['familyZero']=True
    display_gone=not Path(f'/tmp/.X11-unix/X{display_number}').exists() and not Path(f'/tmp/.X{display_number}-lock').exists()
    if not display_gone:errors.append('DISPLAY')
    if 'xvfb' in helpers and all(h.closed() for h in helpers.values()) and zero and display_gone:row['displayClosed']=True
    row['recoveryNotes']=sorted(set(errors))
    row['recovery']='CLOSED' if row['familyZero'] and row['displayClosed'] else 'UNKNOWN'

def create_case_workspace(root,name,row):
    if name!='normal':fail('CASE_NAME_INVALID')
    row['setupStage']='CASE_ROOT'
    case_root=root/name;case_root.mkdir(mode=0o700)
    row['setupStage']='PROFILE_DIRECTORIES'
    for item in ('home','data','config','cache','runtime'): (case_root/item).mkdir(mode=0o700)
    return case_root

def case(name,exe,exe_hash,root,control,library,library_hash,bwrap_path,bwrap_hash):
    if name!='normal' or control is not False:fail('PRODUCT_ONLY_SCOPE')
    row={'case':name,'status':'INCOMPLETE','reason':'INITIAL','sandboxRequested':'PRODUCT_NORMAL',
         'sandboxReadback':'UNKNOWN','launchEnv':'UNKNOWN','stockContext':'UNKNOWN','windowObserved':False,'load':'UNKNOWN','visible':'UNKNOWN','renderers':[],
         'webkitLibrary':'UNKNOWN',
         'rendererPredicates':'UNKNOWN','productRender':'NOT_MEASURED','recovery':'NOT_NEEDED','recoveryNotes':[],'eventEOF':False if control else None,
         'appCoreLimit':'UNKNOWN','observedFamilyCoreLimits':'UNKNOWN',
         'stderrClasses':[],'glibSites':[],'terminal':{'kind':'UNKNOWN','value':None},
         'renderReady':'UNKNOWN','helperPhases':[],'geometryCheck':'NOT_REACHED','geometryStability':'NOT_REACHED','pixelCheck':'NOT_REACHED','rendererStability':'NOT_REACHED',
         'closeMethod':'NONE','streamsClosed':False,'familyZero':False,'displayClosed':False,'setupStage':'INITIAL','appLaunched':False,
         'callerSandboxEnv':'ABSENT','preExecObserved':False,'transitionEnvEmptyObserved':False,
         'argv':'UNKNOWN','firstPrivilegeObservation':None,'familyPrivilege':'UNKNOWN','directInventory':'UNKNOWN','familyStability':'NOT_REACHED'}
    try:
        case_root=create_case_workspace(root,name,row)
        row['setupStage']='DISPLAY_SELECTION'
        display_number=random.SystemRandom().randrange(100,10000);display=f':{display_number}'
        if Path(f'/tmp/.X11-unix/X{display_number}').exists() or Path(f'/tmp/.X{display_number}-lock').exists(): fail('DISPLAY_ALREADY_PRESENT')
        row['setupStage']='AUTHORITY_CREATE'
        auth=case_root/'xauth';fd=os.open(auth,os.O_CREAT|os.O_EXCL|os.O_WRONLY|os.O_NOFOLLOW,0o600);os.close(fd)
        env={'PATH':'/usr/bin:/bin','LC_ALL':'C','HOME':str(case_root/'home'),'XDG_DATA_HOME':str(case_root/'data'),
             'XDG_CONFIG_HOME':str(case_root/'config'),'XDG_CACHE_HOME':str(case_root/'cache'),
             'XDG_RUNTIME_DIR':str(case_root/'runtime'),'DISPLAY':display,'XAUTHORITY':str(auth)}
        row['setupStage']='XAUTH'
        cookie=os.urandom(16).hex();command(['/usr/bin/xauth','-f',str(auth),'-'],env,input_bytes=f'add {display} . {cookie}\n'.encode('ascii'))
        row['setupStage']='READY'
    except (Incomplete,OSError,ValueError,UnicodeError,subprocess.SubprocessError) as error:
        row['reason']=str(error) if isinstance(error,Incomplete) else 'CASE_SETUP_UNAVAILABLE'
        return row
    sel=selectors.DefaultSelector();owned=[];helpers={};app=None;event_read=None;event_write=None;window=None;launch_attempted=False;events=bytearray();event_eof=not control;event_invalid=False
    try:
        xvfb=Owned(['/usr/bin/Xvfb',display,'-auth',str(auth),'-screen','0','1280x800x24','-nolisten','tcp'],env,case_root,sel);owned.append(xvfb);helpers['xvfb']=xvfb
        if not xvfb.setup_ok:fail('XVFB_HANDLE_UNKNOWN')
        def display_ready():
            if xvfb.proc.poll() is not None: fail('XVFB_EXITED')
            try:
                lock=Path(f'/tmp/.X{display_number}-lock').read_text(encoding='ascii').strip()
                if int(lock)!=xvfb.proc.pid:return False
                command(['/usr/bin/xwininfo','-root'],env,timeout=2);return True
            except (OSError,ValueError,Incomplete,subprocess.TimeoutExpired):return False
        if not wait_for(sel,display_ready,8):fail('DISPLAY_UNAVAILABLE')
        bus_path=case_root/'runtime'/'bus';bus=Owned(['/usr/bin/dbus-daemon','--session','--nofork','--nopidfile','--print-address=1','--address=unix:path='+str(bus_path)],env,case_root,sel);owned.append(bus);helpers['bus']=bus
        if not bus.setup_ok:fail('BUS_HANDLE_UNKNOWN')
        def bus_ready():
            if bus.proc.poll() is not None:fail('BUS_EXITED')
            return b'\n' in bus.buffers['stdout'] and bus_path.exists() and stat.S_ISSOCK(bus_path.stat().st_mode)
        if not wait_for(sel,bus_ready,8):fail('BUS_UNAVAILABLE')
        bus_address=bytes(bus.buffers['stdout']).split(b'\n',1)[0].decode('ascii','strict')
        if not re.fullmatch(re.escape('unix:path='+str(bus_path))+r'(?:,guid=[0-9a-f]+)?',bus_address):fail('BUS_ADDRESS_UNKNOWN')
        env['DBUS_SESSION_BUS_ADDRESS']=bus_address
        wm=Owned(['/usr/bin/openbox'],env,case_root,sel);owned.append(wm);helpers['wm']=wm
        if not wm.setup_ok:fail('WM_HANDLE_UNKNOWN')
        def wm_ready():
            if wm.proc.poll() is not None:fail('WINDOW_MANAGER_EXITED')
            try:return bool(command(['/usr/bin/xdotool','get_desktop'],env,timeout=2))
            except (Incomplete,subprocess.TimeoutExpired):return False
        if not wait_for(sel,wm_ready,5):fail('WINDOW_MANAGER_UNAVAILABLE')
        # Prove all already-owned infrastructure before the direct launch.
        keep={p.proc.pid:p.start for p in owned}
        if children(os.getpid())!=set(keep):fail('PRELAUNCH_OWNERSHIP_UNKNOWN')
        if digest(exe)!=exe_hash:fail('INPUT_CHANGED')
        app_env=dict(env)
        if 'WEBKIT_FORCE_SANDBOX' in app_env or 'WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS' in app_env:fail('CALLER_ENV_UNKNOWN')
        launch_attempted=True;app=Owned([str(exe)],app_env,case_root,sel);owned.append(app);row['appLaunched']=True
        if not app.setup_ok:fail('APP_HANDLE_UNKNOWN')
        if event_write is not None:os.close(event_write);event_write=None
        deadline=time.monotonic()+18;renderer_ids={}
        while time.monotonic()<deadline and app.proc.poll() is None:
            pump(sel)
            if control:
                try:
                    chunk=os.read(event_read,4096)
                    if not chunk:event_eof=True
                    else:
                        event_invalid=append_control_events(events,chunk,event_invalid)
                        if event_invalid:fail('CONTROL_EVENT_LIMIT')
                except BlockingIOError:pass
            try:
                appinfo=info(app.proc.pid)
                if appinfo['start']!=app.start or os.readlink(f'/proc/{app.proc.pid}/exe')!=str(exe) or digest(f'/proc/{app.proc.pid}/exe')!=exe_hash:fail('APP_IDENTITY_UNKNOWN')
                procenv=Path(f'/proc/{app.proc.pid}/environ').read_bytes().split(b'\0')
                caller_env={k.encode()+b'='+v.encode() for k,v in app_env.items()}
                expected_env=caller_env|{b'WEBKIT_FORCE_SANDBOX=1'}
                actual_env=[x for x in procenv if x]
                if not actual_env:
                    row['transitionEnvEmptyObserved']=True;continue
                if set(actual_env)==caller_env and len(actual_env)==len(caller_env):
                    row['preExecObserved']=True;continue
                if set(actual_env)!=expected_env or len(actual_env)!=len(expected_env):fail('APP_ENV_UNKNOWN')
                row['launchEnv']='MATCHED'
                with open(f'/proc/{app.proc.pid}/cmdline','rb') as f:cmdline=f.read(4097)
                if cmdline!=os.fsencode(str(exe))+b'\0':fail('APP_ARGV_UNKNOWN')
                if info(app.proc.pid)['start']!=app.start:fail('APP_IDENTITY_UNKNOWN')
                row['argv']='MATCHED'
                status=Path(f'/proc/{app.proc.pid}/status').read_text(encoding='ascii')
                ownstatus=Path('/proc/self/status').read_text(encoding='ascii')
                def field(text,key):
                    match=re.search(r'^'+key+r':\s*(.+)$',text,re.M)
                    if not match:fail('APP_CONTEXT_UNKNOWN')
                    return match.group(1).strip()
                app_same_uid=field(status,'Uid').split()[:2]==[str(os.getuid()),str(os.geteuid())]
                app_cap=field(status,'CapEff');app_cap_zero=bool(re.fullmatch('0+',app_cap))
                if not app_same_uid or not app_cap_zero:
                    if row['firstPrivilegeObservation'] is None:
                        row['firstPrivilegeObservation']={'phase':'APP_CONTEXT','role':'APP','sameUid':app_same_uid,
                            'capEff':'ZERO' if app_cap_zero else 'NONZERO' if re.fullmatch('[0-9a-fA-F]+',app_cap) else 'UNKNOWN',
                            'childUserIsApp':True,'childUserParentIsApp':'UNKNOWN','decision':'REJECT'}
                    fail('APP_CONTEXT_UNKNOWN')
                if field(status,'NoNewPrivs')!=field(ownstatus,'NoNewPrivs'):
                    fail('APP_CONTEXT_UNKNOWN')
                if any(os.readlink(f'/proc/{app.proc.pid}/ns/{n}')!=os.readlink(f'/proc/self/ns/{n}') for n in ('pid','mnt','net')):fail('APP_CONTEXT_UNKNOWN')
                row['appCoreLimit']='UNKNOWN';row['observedFamilyCoreLimits']='UNKNOWN'
                limits=Path(f'/proc/{app.proc.pid}/limits').read_text(encoding='ascii')
                if not re.search(r'^Max core file size\s+0\s+0\s+',limits,re.M):fail('APP_CORE_LIMIT_UNKNOWN')
                row['appCoreLimit']='SOFT_HARD_ZERO'
                row['stockContext']='MATCHED'
                row['webkitLibrary']='UNKNOWN'
                with open(f'/proc/{app.proc.pid}/maps','rb') as mapping:maps=mapping.read(2097153)
                mapped=has_mapped_library(maps,library)
                if not mapped or digest(library)!=library_hash:fail('WEBKIT_LIBRARY_UNAVAILABLE')
                if info(app.proc.pid)['start']!=app.start:fail('APP_IDENTITY_UNKNOWN')
                row['webkitLibrary']='MATCHED'
                row['familyPrivilege']='UNKNOWN';row['directInventory']='UNKNOWN';row['renderers']=[];row['rendererPredicates']='UNKNOWN';renderer_ids={};window=None
                members,waiting=audit_family_privilege(app.proc.pid,app.start,keep,bwrap_path,bwrap_hash,env,row,'STARTUP')
                row['directInventory']='MATCHED'
                if waiting:
                    row['familyPrivilege']='BWRAP_SETTLING';row['renderers']=[];row['rendererPredicates']='UNKNOWN';renderer_ids={};window=None
                    continue
                row['familyPrivilege']='SETTLED';family_ids={pid:p['start'] for pid,p in members.items()}
                current=[];current_ids={}
                for pid,p in members.items():
                    memberstatus=Path(f'/proc/{pid}/status').read_text(encoding='ascii')
                    if not re.search(r'^Max core file size\s+0\s+0\s+',Path(f'/proc/{pid}/limits').read_text(encoding='ascii'),re.M):fail('FAMILY_CORE_LIMIT_UNKNOWN')
                    executable=os.readlink(f'/proc/{pid}/exe')
                    if Path(executable).name!='WebKitWebProcess':continue
                    status=Path(f'/proc/{pid}/status').read_text(encoding='ascii')
                    sec=re.search(r'^Seccomp:\s*([012])$',status,re.M)
                    if not sec:fail('RENDERER_STATUS_UNKNOWN')
                    owner=command(['/usr/bin/dpkg-query','-S',executable],env).decode('utf8','strict')
                    if not re.match(r'^libwebkit2gtk-4\.1-0(?::amd64)?: ',owner):fail('RENDERER_PACKAGE_UNKNOWN')
                    before=info(pid)
                    relation=os.readlink(f'/proc/{pid}/ns/mnt')!=os.readlink(f'/proc/{app.proc.pid}/ns/mnt')
                    renderer_hash=digest(f'/proc/{pid}/exe')
                    with open(f'/proc/{pid}/environ','rb') as f:child_env=f.read(65537)
                    if len(child_env)>65536:fail('RENDERER_ENV_UNKNOWN')
                    flags=[x for x in child_env.split(b'\0') if x.startswith(b'WEBKIT_FORCE_SANDBOX=')]
                    renderer_env='ABSENT' if not flags else 'SET_1' if flags==[b'WEBKIT_FORCE_SANDBOX=1'] else 'OTHER_OR_DUPLICATE'
                    disable=[x for x in child_env.split(b'\0') if x.startswith(b'WEBKIT_DISABLE_SANDBOX_THIS_IS_DANGEROUS=')]
                    if before['start']!=p['start'] or info(pid)['start']!=p['start']:fail('RENDERER_CHANGED')
                    current.append({'seccomp':int(sec.group(1)),'mountDifferent':relation,'sha256':renderer_hash,'sandboxEnv':renderer_env,'disableEnv':'PRESENT' if disable else 'ABSENT'})
                    current_ids[pid]=(p['start'],int(sec.group(1)),os.readlink(f'/proc/{pid}/ns/mnt'),renderer_hash)
                row['observedFamilyCoreLimits']='SOFT_HARD_ZERO'
                row['renderers']=current;renderer_ids=current_ids
                row['rendererPredicates']=('ALL_MATCH' if all(x['seccomp']==2 and x['mountDifferent'] for x in current) else 'MISMATCH') if current else 'UNKNOWN'
                text=command(['/usr/bin/xdotool','search','--onlyvisible','--pid',str(app.proc.pid)],env,timeout=2).decode('ascii').split()
                if len(text)==1 and text[0].isdigit():window=text[0];row['windowObserved']=True
            except Incomplete as error:
                if str(error) in ('APP_IDENTITY_UNKNOWN','APP_ENV_UNKNOWN','APP_ARGV_UNKNOWN','APP_CONTEXT_UNKNOWN','APP_USER_NAMESPACE_UNKNOWN','APP_CORE_LIMIT_UNKNOWN','OWNED_DIRECT_INVENTORY_UNKNOWN','FAMILY_PRIVILEGE_UNAVAILABLE','FAMILY_PRIVILEGE_UNKNOWN','FAMILY_CORE_LIMIT_UNKNOWN'):
                    raise
            except (FileNotFoundError,ProcessLookupError,subprocess.TimeoutExpired,UnicodeError):pass
            if control and b'CONTROL_SANDBOX_ENABLED\n' in events:row['sandboxReadback']='ENABLED'
            if control and b'CONTROL_LOAD_FINISHED\n' in events:row['load']='FINISHED'
            if window and row['renderers'] and (not control or b'CONTROL_RENDER_READY\n' in events):break
        if row['launchEnv']!='MATCHED':fail('APP_REEXEC_ENV_UNOBSERVED')
        if row['familyPrivilege']!='SETTLED':fail('FAMILY_PRIVILEGE_UNSETTLED')
        if window and app.proc.poll() is None:
            assert_display_owner(xvfb,display_number)
            command(['/usr/bin/xdotool','windowactivate','--sync',window],env,observation=row['helperPhases'],phase='ACTIVATE')
            if command(['/usr/bin/xdotool','getactivewindow'],env,observation=row['helperPhases'],phase='ACTIVE_WINDOW').decode('ascii').strip()!=window or command(['/usr/bin/xdotool','getwindowfocus'],env,observation=row['helperPhases'],phase='FOCUS').decode('ascii').strip()!=window:fail('WINDOW_FOCUS_UNKNOWN')
            if renderer_ids:
                pump(sel,.25)
                if app.proc.poll() is not None or info(app.proc.pid)['start']!=app.start or digest(f'/proc/{app.proc.pid}/exe')!=exe_hash:fail('APP_IDENTITY_UNKNOWN')
                row['directInventory']='UNKNOWN'
                live,waiting=audit_family_privilege(app.proc.pid,app.start,keep,bwrap_path,bwrap_hash,env,row,'RECHECK')
                row['directInventory']='MATCHED'
                if waiting:fail('FAMILY_PRIVILEGE_UNSETTLED')
                row['familyStability']='MATCHED' if {pid:p['start'] for pid,p in live.items()}==family_ids else 'MISMATCH'
                if row['familyStability']!='MATCHED':fail('FAMILY_CHANGED')
                actual={pid:p['start'] for pid,p in live.items() if Path(os.readlink(f'/proc/{pid}/exe')).name=='WebKitWebProcess'}
                def unchanged_renderer(pid,identity):
                    if pid not in live or live[pid]['start']!=identity[0] or os.readlink(f'/proc/{pid}/ns/mnt')!=identity[2] or digest(f'/proc/{pid}/exe')!=identity[3]:return False
                    state=Path(f'/proc/{pid}/status').read_text(encoding='ascii')
                    return re.search(r'^Seccomp:\s*'+str(identity[1])+r'$',state,re.M) is not None
                stable=actual=={pid:identity[0] for pid,identity in renderer_ids.items()} and all(unchanged_renderer(pid,identity) for pid,identity in renderer_ids.items())
                row['rendererStability']='MATCHED' if stable else 'MISMATCH'
            if control and b'CONTROL_RENDER_READY\n' in events:
                proof=['/usr/bin/python3',str(Path(__file__).with_name('x11-proof.py')),window,str(app.proc.pid),'--diagnostic']
                before=command(proof,env,observation=row['helperPhases'],phase='PROOF_BEFORE');geometry=json.loads(before)
                row['geometryCheck']='MATCHED' if all(type(geometry.get(k)) is int for k in ('x','y','width','height')) and geometry['width']>=240 and geometry['height']>=160 else 'UNAVAILABLE'
                if all(type(geometry.get(k)) is int for k in ('x','y','width','height')) and geometry['width']>=240 and geometry['height']>=160:
                    crop=f"1x1+{geometry['x']+80}+{geometry['y']+80}"
                    pixel=command(['/usr/bin/import','-window','root','-crop',crop,'-depth','8','rgb:-'],env,observation=row['helperPhases'],phase='CAPTURE')
                    row['pixelCheck']='MATCHED' if pixel==bytes((17,43,91)) else 'MISMATCH'
                    after=command(proof,env,observation=row['helperPhases'],phase='PROOF_AFTER')
                    row['geometryStability']='MATCHED' if before==after else 'MISMATCH'
                    live=family(app.proc.pid)
                    actual_renderers={pid:p['start'] for pid,p in live.items() if Path(os.readlink(f'/proc/{pid}/exe')).name=='WebKitWebProcess'}
                    def stable_renderer(pid,identity):
                        if pid not in live or live[pid]['start']!=identity[0] or os.readlink(f'/proc/{pid}/ns/mnt')!=identity[2]:return False
                        state=Path(f'/proc/{pid}/status').read_text(encoding='ascii')
                        return re.search(r'^Seccomp:\s*'+str(identity[1])+r'$',state,re.M) is not None
                    stable=actual_renderers=={pid:identity[0] for pid,identity in renderer_ids.items()} and all(stable_renderer(pid,identity) for pid,identity in renderer_ids.items())
                    row['rendererStability']='MATCHED' if stable and renderer_ids else 'MISMATCH'
                    if pixel==bytes((17,43,91)) and before==after and stable and renderer_ids:row['visible']='OBSERVED'
            assert_display_owner(xvfb,display_number);command(['/usr/bin/xdotool','key','Alt+F4'],env,observation=row['helperPhases'],phase='CLOSE')
            row['closeMethod']='ALT_F4'
        elif app.proc.poll() is None:
            # Only the exact owned root, after PID/start validation; never a
            # process-name search or a forced stop of the family.
            app.signal_owned(signal.SIGTERM);row['closeMethod']='SIGTERM_NO_WINDOW'
        if not wait_for(sel,app.closed,12):fail('APP_TERMINAL_UNKNOWN')
        row['terminal']=terminal(app);row['streamsClosed']=True
        if control:
            while not event_eof:
                try:
                    chunk=os.read(event_read,4096)
                    if not chunk:event_eof=True;break
                    event_invalid=append_control_events(events,chunk,event_invalid)
                    if event_invalid:fail('CONTROL_EVENT_LIMIT')
                except BlockingIOError:fail('CONTROL_EVENT_EOF_UNKNOWN')
            try:row.update(parse_control_events(events,event_eof,event_invalid))
            except Incomplete:event_invalid=True;raise
            row['eventEOF']=event_eof
        row['stderrClasses']=stderr_classes(bytes(app.buffers['stderr']),app.truncated['stderr'])
        if not finish_foreign(sel,keep):fail('APP_FAMILY_UNKNOWN')
        row['familyZero']=True
        wm.signal_owned(signal.SIGTERM)
        if not wait_for(sel,wm.closed,5):fail('WM_CLOSE_UNKNOWN')
        bus.signal_owned(signal.SIGTERM);xvfb.signal_owned(signal.SIGTERM)
        if not wait_for(sel,lambda:bus.closed() and xvfb.closed(),8):fail('DISPLAY_CLOSE_UNKNOWN')
        if not wait_for(sel,lambda:not Path(f'/tmp/.X11-unix/X{display_number}').exists() and not Path(f'/tmp/.X{display_number}-lock').exists(),5):fail('DISPLAY_CLOSE_UNKNOWN')
        if not finish_foreign(sel,{}):fail('HELPER_FAMILY_UNKNOWN')
        row['displayClosed']=True
        if row['launchEnv']!='MATCHED' or row['argv']!='MATCHED' or row['stockContext']!='MATCHED' or row['webkitLibrary']!='MATCHED' or row['directInventory']!='MATCHED' or row['familyPrivilege']!='SETTLED' or row['familyStability']!='MATCHED' or not row['windowObserved'] or not row['renderers'] or row['rendererStability']!='MATCHED' or row['terminal']!={'kind':'EXIT','value':0}:fail('PRODUCT_OBSERVATION_INCOMPLETE')
        if row['rendererPredicates']!='ALL_MATCH' or any(x['sandboxEnv']!='SET_1' or x['disableEnv']!='ABSENT' for x in row['renderers']):fail('SANDBOX_UNQUALIFIED')
        row['status']='OBSERVED';row['reason']='NONE'
    except (Incomplete,OSError,ValueError,UnicodeError,subprocess.SubprocessError) as error:
        row['reason']=str(error) if isinstance(error,Incomplete) else 'CASE_OPERATION_UNAVAILABLE'
    finally:
        if event_write is not None:os.close(event_write)
        if not row['displayClosed'] or (launch_attempted and not row['familyZero']):
            try:recover_owned(row,sel,app,helpers,env,display_number,launch_attempted)
            except (Incomplete,OSError,ValueError,subprocess.SubprocessError):row['recovery']='UNKNOWN'
        if event_read is not None:
            try:
                while not event_eof:
                    chunk=os.read(event_read,4096)
                    if not chunk:event_eof=True;break
                    event_invalid=append_control_events(events,chunk,event_invalid)
                row.update(parse_control_events(events,event_eof,event_invalid))
                row['eventEOF']=event_eof
            except (Incomplete,OSError,ValueError,UnicodeError):
                event_invalid=True
                row['eventEOF']=False;row['sandboxReadback']='UNKNOWN';row['load']='UNKNOWN';row['renderReady']='UNKNOWN';row['glibSites']=[]
                if row['status']=='OBSERVED':row['status']='INCOMPLETE';row['reason']='CONTROL_EVENT_INVALID'
            if not row['eventEOF'] and row['recovery']=='CLOSED':row['recovery']='UNKNOWN'
            os.close(event_read)
        sel.close()
    return row

def main():
    facts={'schema':'ubuntu-desktop-product-v1','mode':'ubuntu-26.04-direct-product','outcome':'INCOMPLETE','vendorReference':'SEPARATE',
           'productPaint':'NOT_MEASURED','productInput':'NOT_MEASURED','appAcceptance':'NOT_EVALUATED','coldReopen':'NOT_RUN','displayChecks':'NOT_RUN',
           'childCoreLimitRequested':'SOFT_HARD_ZERO','osCrashHandlerOutcome':'NOT_OBSERVED','stage':'INITIAL','cases':[]}
    try:
        facts['stage']='SUPERVISOR_SETUP'
        if os.getuid()==0:fail('RUNNER_IS_ROOT')
        protect_supervisor()
        facts['kernel']=os.uname().release if re.fullmatch(r'[A-Za-z0-9._+~-]{1,128}',os.uname().release) else 'UNKNOWN'
        image=os.environ.get('ImageVersion','');facts['runnerImageVersion']=image if re.fullmatch(r'[A-Za-z0-9._+-]{1,80}',image) else 'UNAVAILABLE'
        facts['stage']='BASELINE_CHECK';repo=Path.cwd();baseline.guard_checkout(repo);baseline.guard_verification(repo)
        os_release=Path('/etc/os-release').read_text(encoding='utf8')
        if os.uname().machine!='x86_64' or not re.search(r'^ID=ubuntu$',os_release,re.M) or not re.search(r'^VERSION_ID=(?:"26\.04"|\x2726\.04\x27|26\.04)$',os_release,re.M):fail('OS_IDENTITY_UNKNOWN')
        facts['os']='ubuntu-26.04-x86_64'
        for executable in (Path('/usr/bin/bwrap'),Path('/usr/bin/xdg-dbus-proxy')):unprivileged_executable(executable)
        facts['stage']='WORKSPACE_CREATE'
        root=Path(tempfile.mkdtemp(prefix='kareero-desktop-stock-',dir=Path(os.environ['RUNNER_TEMP']).resolve(strict=True)));root.chmod(0o700)
        env={'PATH':'/usr/bin:/bin','LC_ALL':'C','HOME':str(root)}
        facts['stage']='VENDOR_IDENTITY'
        facts['packages']={name:package_version(name,env) for name in ('libwebkit2gtk-4.1-0','libwebkit2gtk-4.1-dev','bubblewrap','xdg-dbus-proxy','xvfb')}
        if any(value.split('|')[1]!='amd64' for value in facts['packages'].values()):fail('PACKAGE_ARCH_UNKNOWN')
        try:facts['packages']['apparmor']=package_version('apparmor',env)
        except (Incomplete,OSError,UnicodeError,subprocess.SubprocessError):facts['packages']['apparmor']='UNAVAILABLE'
        for path,name in ((Path('/usr/bin/bwrap'),'bubblewrap'),(Path('/usr/bin/xdg-dbus-proxy'),'xdg-dbus-proxy'),(Path('/usr/bin/Xvfb'),'xvfb')):
            if not path.is_file():fail('PACKAGE_FILE_UNKNOWN')
            package_owns(path,name,env)
        bwrap_path=Path('/usr/bin/bwrap').resolve(strict=True);bwrap_hash=digest(bwrap_path)
        library=Path('/usr/lib/x86_64-linux-gnu/libwebkit2gtk-4.1.so.0').resolve(strict=True)
        if not library.is_file():fail('PACKAGE_FILE_UNKNOWN')
        package_owns(library,'libwebkit2gtk-4.1-0',env)
        library_hash=digest(library);facts['webkitLibrarySha256']=library_hash
        facts['packageOwnership']='MATCHED';facts['apparmorProfile']=bwrap_profile(env)
        facts['stage']='PRODUCT_BINDING'
        temp=Path(os.environ['RUNNER_TEMP']).resolve(strict=True)
        artifact=Path(os.environ['KAREERO_DESKTOP_BINARY']);source=Path(os.environ['KAREERO_DESKTOP_SOURCE'])
        expected_hash=os.environ['KAREERO_DESKTOP_BINARY_SHA256'];expected_bytes=os.environ['KAREERO_DESKTOP_BINARY_BYTES']
        if expected_hash!='0f724ff930ffd6a65260e8c5a188a51fa72ac6faf2f0379328576309c1401390' or expected_bytes!='13756224':fail('ARTIFACT_BINDING_UNKNOWN')
        if not artifact.is_absolute() or artifact.is_symlink() or not artifact.is_file() or not source.is_absolute() or source.is_symlink() or not source.is_dir():fail('ARTIFACT_BINDING_UNKNOWN')
        artifact=artifact.resolve(strict=True);source=source.resolve(strict=True)
        if not artifact.is_relative_to(temp) or not source.is_relative_to(temp) or source.name!='source' or artifact!=source.parent/'target/x86_64-unknown-linux-gnu/release/kareero':fail('ARTIFACT_BINDING_UNKNOWN')
        def verify_inputs():
            baseline.verify(source,baseline.candidate_entries(repo),False);baseline.guard_checkout(repo);baseline.guard_verification(repo)
            if artifact.is_symlink() or not artifact.is_file() or artifact.stat().st_size!=int(expected_bytes) or digest(artifact)!=expected_hash:fail('ARTIFACT_CHANGED')
            with artifact.open('rb') as f:header=f.read(20)
            if len(header)<20 or header[:6]!=b'\x7fELF\x02\x01' or int.from_bytes(header[18:20],'little')!=62:fail('ARTIFACT_NOT_ELF_X86_64')
        unprivileged_executable(artifact);verify_inputs()
        facts['artifactSha256']=expected_hash;facts['artifactBytes']=int(expected_bytes);facts['elfMachine']='x86_64'
        subreaper()
        if children(os.getpid()):fail('PREEXISTING_CHILDREN_UNKNOWN')
        facts['stage']='NORMAL_CASE';first=case('normal',artifact,expected_hash,root,False,library,library_hash,bwrap_path,bwrap_hash);facts['cases'].append(first)
        facts['stage']='POSTCHECK'
        verify_inputs()
        if first['status']=='OBSERVED' and first['familyZero'] and first['displayClosed'] and first['streamsClosed']:
            facts['outcome']='COLLECTED'
        facts['stage']='RESULT'
    except (Incomplete,baseline.GuardError,OSError,ValueError,UnicodeError,subprocess.SubprocessError,KeyError) as error:
        facts['reason']=str(error) if isinstance(error,(Incomplete,baseline.GuardError)) else 'SETUP_UNAVAILABLE'
    print(json.dumps(facts,sort_keys=True))
    return 0 if facts['outcome']=='COLLECTED' else 1
if __name__=='__main__':sys.exit(main())
