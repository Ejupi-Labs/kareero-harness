"""Read-only X11 client geometry and complete root-child overlap check."""
import ctypes
import json
import re
import subprocess
import sys

def fail():
    raise ValueError('X11_VISIBILITY_UNAVAILABLE')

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
    if len(sys.argv)!=2 or not re.fullmatch(r'[1-9][0-9]{0,12}',sys.argv[1]): fail()
    target=int(sys.argv[1]);x=ctypes.CDLL('libX11.so.6')
    x.XOpenDisplay.argtypes=[ctypes.c_char_p];x.XOpenDisplay.restype=ctypes.c_void_p
    x.XDefaultRootWindow.argtypes=[ctypes.c_void_p];x.XDefaultRootWindow.restype=ctypes.c_ulong
    x.XQueryTree.argtypes=[ctypes.c_void_p,ctypes.c_ulong,ctypes.POINTER(ctypes.c_ulong),ctypes.POINTER(ctypes.c_ulong),ctypes.POINTER(ctypes.POINTER(ctypes.c_ulong)),ctypes.POINTER(ctypes.c_uint)]
    x.XQueryTree.restype=ctypes.c_int;x.XFree.argtypes=[ctypes.c_void_p];x.XCloseDisplay.argtypes=[ctypes.c_void_p]
    display=x.XOpenDisplay(None)
    if not display: fail()
    try:
        root=x.XDefaultRootWindow(display)
        def tree(window):
            found_root=ctypes.c_ulong();parent=ctypes.c_ulong();children=ctypes.POINTER(ctypes.c_ulong)();count=ctypes.c_uint()
            if not x.XQueryTree(display,window,ctypes.byref(found_root),ctypes.byref(parent),ctypes.byref(children),ctypes.byref(count)): fail()
            try:
                if count.value>256: fail()
                return found_root.value,parent.value,[children[i] for i in range(count.value)]
            finally:
                if children: x.XFree(children)
        client=info(target);screen=info(root)
        if not client['mapped'] or client['kind']!='InputOutput' or min(client['width'],client['height'])<=0: fail()
        if client['x']<0 or client['y']<0 or client['x']+client['width']>screen['width'] or client['y']+client['height']>screen['height']: fail()
        def reject_overlap(window):
            above=info(window)
            if above['mapped'] and above['kind']=='InputOutput' and client['x']<above['x']+above['width'] and above['x']<client['x']+client['width'] and client['y']<above['y']+above['height'] and above['y']<client['y']+client['height']:
                fail()
        # XQueryTree returns siblings from bottom to top. Check every level,
        # not only the outer frame, for windows above the target's lineage.
        current=target
        for _ in range(16):
            actual_root,parent,_=tree(current)
            if actual_root!=root or not parent: fail()
            _,_,siblings=tree(parent)
            if current not in siblings: fail()
            for window in siblings[siblings.index(current)+1:]: reject_overlap(window)
            if parent==root: break
            current=parent
        else: fail()
        # No unclassified viewable InputOutput child may cover client pixels.
        # Some legitimate WebKit hierarchies may therefore be unqualified.
        _,_,children=tree(target);pending=list(children);seen=0
        while pending:
            window=pending.pop();seen+=1
            if seen>256: fail()
            reject_overlap(window)
            _,_,children=tree(window);pending.extend(children)
        print(json.dumps({k:client[k] for k in ('x','y','width','height')}))
    finally:
        x.XCloseDisplay(display)

if __name__=='__main__':
    try: main()
    except (ValueError,OSError,UnicodeError,subprocess.SubprocessError): sys.exit(1)
