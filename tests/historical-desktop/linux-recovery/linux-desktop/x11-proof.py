"""Read-only X11 client geometry and complete root-child overlap check."""
import ctypes
import json
import re
import subprocess
import sys

phase='UNAVAILABLE'
topology={'inspected':0,'intersecting':0,'full':0,'partial':0,'sameClient':0,'otherClient':0,'ownershipUnknown':0,'complete':False}

def fail():
    raise ValueError('X11_VISIBILITY_UNAVAILABLE')

def content_mode(content, observed, allow_client):
    if not observed['complete']: fail()
    if content is not None and observed['intersecting']==1 and observed['full']==1 and observed['partial']==0 and observed['sameClient']==1 and observed['otherClient']==0 and observed['ownershipUnknown']==0: return 'owned-content-child'
    if content is None and allow_client and observed['intersecting']==0 and observed['ownershipUnknown']==0: return 'owned-client-composited'
    fail()

def ancestor_contains(client,parent):
    return parent['mapped'] and parent['kind']=='InputOutput' and parent['x']<=client['x'] and parent['y']<=client['y'] and parent['x']+parent['width']>=client['x']+client['width'] and parent['y']+parent['height']>=client['y']+client['height']

def info(window):
    proc=subprocess.run(['/usr/bin/xwininfo','-id',hex(window)],stdout=subprocess.PIPE,stderr=subprocess.DEVNULL,timeout=2,check=False)
    if proc.returncode or len(proc.stdout)>65536: fail()
    text=proc.stdout.decode('utf8',errors='strict')
    def field(name):
        match=re.search(r'^\s*'+re.escape(name)+r':\s*(-?\d+)\s*$',text,re.M)
        if not match: fail()
        return int(match.group(1))
    state=re.search(r'^\s*Map State:\s*(\S+)\s*$',text,re.M)
    kind=re.search(r'^\s*Class:\s*(\S+)\s*$',text,re.M)
    if not state or not kind: fail()
    return {'x':field('Absolute upper-left X'),'y':field('Absolute upper-left Y'),
            'width':field('Width'),'height':field('Height'),'mapped':state.group(1)=='IsViewable','kind':kind.group(1)}

def main():
    global phase
    if len(sys.argv) not in (3,4,5) or (len(sys.argv)>=4 and sys.argv[3] not in ('--diagnostic','--topology-diagnostic','--client-owner')) or (len(sys.argv)==5 and (sys.argv[3]!='--topology-diagnostic' or sys.argv[4]!='--client-painted')) or any(not re.fullmatch(r'[1-9][0-9]{0,12}',arg) for arg in sys.argv[1:3]): fail()
    allow_client=len(sys.argv)==5
    target=int(sys.argv[1]);expected_pid=int(sys.argv[2]);x=ctypes.CDLL('libX11.so.6');res=ctypes.CDLL('libXRes.so.1')
    class IdSpec(ctypes.Structure):
        _fields_=[('client',ctypes.c_ulong),('mask',ctypes.c_uint)]
    class IdValue(ctypes.Structure):
        _fields_=[('spec',IdSpec),('length',ctypes.c_long),('value',ctypes.c_void_p)]
    res.XResQueryClientIds.argtypes=[ctypes.c_void_p,ctypes.c_long,ctypes.POINTER(IdSpec),ctypes.POINTER(ctypes.c_long),ctypes.POINTER(ctypes.POINTER(IdValue))]
    res.XResQueryClientIds.restype=ctypes.c_int
    res.XResGetClientPid.argtypes=[ctypes.POINTER(IdValue)];res.XResGetClientPid.restype=ctypes.c_int
    res.XResClientIdsDestroy.argtypes=[ctypes.c_long,ctypes.POINTER(IdValue)]
    x.XOpenDisplay.argtypes=[ctypes.c_char_p];x.XOpenDisplay.restype=ctypes.c_void_p
    x.XDefaultRootWindow.argtypes=[ctypes.c_void_p];x.XDefaultRootWindow.restype=ctypes.c_ulong
    x.XQueryTree.argtypes=[ctypes.c_void_p,ctypes.c_ulong,ctypes.POINTER(ctypes.c_ulong),ctypes.POINTER(ctypes.c_ulong),ctypes.POINTER(ctypes.POINTER(ctypes.c_ulong)),ctypes.POINTER(ctypes.c_uint)]
    x.XQueryTree.restype=ctypes.c_int;x.XFree.argtypes=[ctypes.c_void_p];x.XCloseDisplay.argtypes=[ctypes.c_void_p]
    display=x.XOpenDisplay(None)
    if not display: fail()
    try:
        root=x.XDefaultRootWindow(display)
        def client_identity(window):
            spec=IdSpec(window,3);count=ctypes.c_long();values=ctypes.POINTER(IdValue)()
            if res.XResQueryClientIds(display,1,ctypes.byref(spec),ctypes.byref(count),ctypes.byref(values))!=0: fail()
            try:
                if count.value!=2 or not values: fail()
                xid=[values[i].spec.client for i in range(count.value) if values[i].spec.mask==1]
                pid_values=[values[i] for i in range(count.value) if values[i].spec.mask==2]
                if len(xid)!=1 or xid[0]==0 or len(pid_values)!=1 or pid_values[0].spec.client!=xid[0] or res.XResGetClientPid(ctypes.byref(pid_values[0]))!=expected_pid: fail()
                return xid[0]
            finally:
                if values:res.XResClientIdsDestroy(count,values)
        phase='OWNERSHIP';target_client=client_identity(target)
        if sys.argv[3:] == ['--client-owner']:
            print(target_client)
            return
        def tree(window):
            found_root=ctypes.c_ulong();parent=ctypes.c_ulong();children=ctypes.POINTER(ctypes.c_ulong)();count=ctypes.c_uint()
            if not x.XQueryTree(display,window,ctypes.byref(found_root),ctypes.byref(parent),ctypes.byref(children),ctypes.byref(count)): fail()
            try:
                if count.value>256: fail()
                return found_root.value,parent.value,[children[i] for i in range(count.value)]
            finally:
                if children: x.XFree(children)
        phase='GEOMETRY';client=info(target);screen=info(root)
        if not client['mapped'] or client['kind']!='InputOutput' or min(client['width'],client['height'])<=0: fail()
        if client['x']<0 or client['y']<0 or client['x']+client['width']>screen['width'] or client['y']+client['height']>screen['height']: fail()
        def reject_overlap(window):
            above=info(window)
            if above['mapped'] and above['kind']=='InputOutput' and client['x']<above['x']+above['width'] and above['x']<client['x']+client['width'] and client['y']<above['y']+above['height'] and above['y']<client['y']+client['height']:
                fail()
        # XQueryTree returns siblings from bottom to top. Check every level,
        # not only the outer frame, for windows above the target's lineage.
        phase='STACKING';current=target;ancestors_contain=True
        for _ in range(16):
            actual_root,parent,_=tree(current)
            if actual_root!=root or not parent: fail()
            _,_,siblings=tree(parent)
            if current not in siblings: fail()
            for window in siblings[siblings.index(current)+1:]: reject_overlap(window)
            if parent==root: break
            if allow_client:
                try:
                    if not ancestor_contains(client,info(parent)):ancestors_contain=False
                except (ValueError,OSError,UnicodeError,subprocess.SubprocessError):ancestors_contain=False
            current=parent
        else: fail()
        # Permit exactly one full-client content child only when XRes binds
        # both its client resource base and its local PID to the app target.
        # Any other overlapping child remains an obstruction.
        phase='CONTENT_CHILD';_,_,children=tree(target);pending=list(children);seen=0
        content=None
        while pending:
            window=pending.pop();seen+=1
            if seen>256: fail()
            topology['inspected']=seen
            child=info(window)
            if child['mapped'] and child['kind']=='InputOutput' and client['x']<child['x']+child['width'] and child['x']<client['x']+client['width'] and client['y']<child['y']+child['height'] and child['y']<client['y']+client['height']:
                topology['intersecting']+=1
                full=not any(child[k]!=client[k] for k in ('x','y','width','height'))
                topology['full' if full else 'partial']+=1
                if content is not None or not full: fail()
                try:child_client=client_identity(window)
                except (ValueError,OSError,UnicodeError,subprocess.SubprocessError):
                    topology['ownershipUnknown']+=1;raise
                if child_client!=target_client:
                    topology['otherClient']+=1;fail()
                topology['sameClient']+=1
                content=window
            _,_,children=tree(window);pending.extend(children)
        topology['complete']=True
        mode=content_mode(content,topology,allow_client)
        if mode=='owned-client-composited' and not ancestors_contain:
            phase='GEOMETRY';fail()
        print(json.dumps({**{k:client[k] for k in ('x','y','width','height')},'content':content,'client':target_client,**({'mode':mode} if allow_client else {})}))
    finally:
        x.XCloseDisplay(display)

if __name__=='__main__':
    try: main()
    except (ValueError,OSError,UnicodeError,subprocess.SubprocessError):
        if len(sys.argv)>=4 and sys.argv[3]=='--diagnostic':
            print('X11_DIAGNOSTIC='+phase,file=sys.stderr)
        elif len(sys.argv)>=4 and sys.argv[3]=='--topology-diagnostic':
            print(json.dumps({'phase':phase,'topology':topology},separators=(',',':')),file=sys.stderr)
        sys.exit(1)
