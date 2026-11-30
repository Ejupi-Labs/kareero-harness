"""Write one fixed, nonsecret, exclusively-created scope checkpoint."""
import os
from pathlib import Path
import json
import stat
import sys
import time

ALLOWED={'shell-enter','namespaces-verified','mounts-ready','drop-attempt','drop-ready','display-ready','display-stop-attempt','display-wm-closed','display-closed'}

if len(sys.argv)!=3 or sys.argv[2] not in ALLOWED|{'display-bind'}:
    sys.exit(2)
work=Path(sys.argv[1]);directory=work/'progress'
def proc_fields(pid):
    text=Path(f'/proc/{pid}/stat').read_text(encoding='ascii')
    fields=text[text.rfind(')')+2:].split()
    return int(fields[1]),fields[19]
if sys.argv[2]=='display-bind':
    inner=os.getppid();parent,_=proc_fields(inner)
    children=Path(f'/proc/{parent}/task/{parent}/children').read_text(encoding='ascii').split()
    candidates=[]
    for item in children:
        pid=int(item)
        try:
            if os.readlink(f'/proc/{pid}/exe')==os.path.realpath('/usr/bin/Xvfb') and Path(f'/proc/{pid}').stat().st_uid==os.getuid():
                _,start=proc_fields(pid);candidates.append((pid,start))
        except FileNotFoundError: pass
    if len(candidates)!=1: sys.exit(3)
    fd=os.open(work/'display-identity.json',os.O_WRONLY|os.O_CREAT|os.O_EXCL|os.O_NOFOLLOW,0o600)
    try:
        data=json.dumps({'pid':candidates[0][0],'start':candidates[0][1]}).encode('ascii')
        if os.write(fd,data)!=len(data): raise OSError('short write')
        os.fsync(fd)
    finally: os.close(fd)
    sys.exit(0)
if sys.argv[2]=='display-closed':
    fd=os.open(work/'display-identity.json',os.O_RDONLY|os.O_NOFOLLOW|os.O_NONBLOCK)
    try:
        st=os.fstat(fd)
        if not stat.S_ISREG(st.st_mode) or st.st_uid!=os.getuid() or st.st_size>256 or st.st_nlink!=1: sys.exit(4)
        identity=json.loads(os.read(fd,257).decode('ascii'))
    finally: os.close(fd)
    if set(identity)!={'pid','start'} or type(identity['pid']) is not int or identity['pid']<=0 or not str(identity['start']).isdigit(): sys.exit(4)
    deadline=time.monotonic()+5
    while True:
        try: proc_fields(identity['pid'])
        except FileNotFoundError: break
        if time.monotonic()>=deadline: sys.exit(5)
        time.sleep(.1)
    # After dbus-run-session and xvfb-run return, only the namespace init,
    # its direct shell and this verifier may remain. No helper is inferred
    # closed from an exit code or from an eventual PID-namespace teardown.
    expected={1,os.getppid(),os.getpid()}
    deadline=time.monotonic()+5
    while True:
        actual={int(name) for name in os.listdir('/proc') if name.isdigit()}
        if actual==expected: break
        if time.monotonic()>=deadline: sys.exit(6)
        time.sleep(.1)
fd=os.open(directory/sys.argv[2],os.O_WRONLY|os.O_CREAT|os.O_EXCL|os.O_NOFOLLOW,0o600)
try:
    if os.geteuid()==0:
        owner=directory.stat()
        os.fchown(fd,owner.st_uid,owner.st_gid)
    if os.write(fd,b'1\n')!=2: raise OSError('short write')
    os.fsync(fd)
finally:
    os.close(fd)
dirfd=os.open(directory,os.O_RDONLY|os.O_DIRECTORY)
try: os.fsync(dirfd)
finally: os.close(dirfd)
