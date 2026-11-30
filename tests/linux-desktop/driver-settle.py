"""Bounded same-UID retirement of the previously anchored native test driver."""
import hashlib
import json
import os
import select
import signal
import sys

def process(pid):
    with open(f'/proc/{pid}/stat',encoding='ascii') as f:text=f.read(8192)
    fields=text[text.rfind(')')+2:].split()
    return fields[19],int(fields[1])

def digest(path):
    h=hashlib.sha256();size=0
    with open(path,'rb') as f:
        while True:
            data=f.read(65536)
            if not data:break
            size+=len(data)
            if size>134217728:raise ValueError()
            h.update(data)
    return h.hexdigest()

def retire(pid,expected_start,expected_inode,driver_pid,driver_start,driver_exited,expected_sha):
    if not hasattr(os,'pidfd_open') or not hasattr(signal,'pidfd_send_signal'):return 'UNAVAILABLE'
    if pid<=1 or driver_pid<=1 or pid==driver_pid:return 'IDENTITY_UNKNOWN'
    try:
        before,parent=process(pid)
    except FileNotFoundError:return 'ALREADY_ABSENT'
    if before!=expected_start or (parent!=driver_pid and not (driver_exited and parent==1)):return 'IDENTITY_UNKNOWN'
    try:fd=os.pidfd_open(pid,0)
    except ProcessLookupError:return 'ALREADY_ABSENT'
    try:
        observed,after_parent=process(pid)
        directory=os.stat(f'/proc/{pid}')
        if observed!=expected_start or after_parent!=parent or directory.st_ino!=expected_inode or directory.st_uid!=os.getuid() or os.readlink(f'/proc/{pid}/ns/pid')!=os.readlink('/proc/self/ns/pid') or os.readlink(f'/proc/{pid}/exe')!=os.path.realpath('/usr/bin/WebKitWebDriver') or digest(f'/proc/{pid}/exe')!=expected_sha:return 'IDENTITY_UNKNOWN'
        if parent==driver_pid and process(driver_pid)[0]!=driver_start:return 'IDENTITY_UNKNOWN'
        poll=select.poll();poll.register(fd,select.POLLIN)
        ready=poll.poll(0)
        if ready:return 'ALREADY_EXITED' if ready[0][1]&(select.POLLIN|select.POLLHUP) else 'UNAVAILABLE'
        signal.pidfd_send_signal(fd,signal.SIGTERM,None,0)
        ready=poll.poll(5000)
        return 'SIGNALED_EXITED' if ready and ready[0][1]&(select.POLLIN|select.POLLHUP) else 'SIGNALED_PENDING'
    except ProcessLookupError:return 'ALREADY_EXITED'
    finally:os.close(fd)

def signal_wrapper(pid,expected_start,expected_inode,owner_pid,expected_path,expected_sha):
    if not hasattr(os,'pidfd_open') or not hasattr(signal,'pidfd_send_signal'):return 'UNAVAILABLE'
    if pid<=1 or owner_pid<=1 or pid==owner_pid or pid==os.getpid():return 'IDENTITY_UNKNOWN'
    try:fd=os.pidfd_open(pid,0)
    except ProcessLookupError:return 'ALREADY_ABSENT'
    try:
        observed,parent=process(pid)
        directory=os.stat(f'/proc/{pid}')
        if observed!=expected_start or parent!=owner_pid or directory.st_ino!=expected_inode or directory.st_uid!=os.getuid() or os.readlink(f'/proc/{pid}/ns/pid')!=os.readlink('/proc/self/ns/pid') or os.readlink(f'/proc/{pid}/exe')!=expected_path or digest(f'/proc/{pid}/exe')!=expected_sha:return 'IDENTITY_UNKNOWN'
        poll=select.poll();poll.register(fd,select.POLLIN)
        ready=poll.poll(0)
        if ready:return 'ALREADY_EXITED' if ready[0][1]&(select.POLLIN|select.POLLHUP) else 'UNAVAILABLE'
        signal.pidfd_send_signal(fd,signal.SIGTERM,None,0)
        ready=poll.poll(3000)
        return 'SIGNALED_EXITED' if ready and ready[0][1]&(select.POLLIN|select.POLLHUP) else 'SIGNALED_PENDING'
    except ProcessLookupError:return 'ALREADY_EXITED'
    finally:os.close(fd)

if __name__=='__main__':
    try:
        if len(sys.argv)==8 and sys.argv[1]=='--wrapper':
            if not all(x.isdigit() for x in sys.argv[2:6]) or not os.path.isabs(sys.argv[6]) or len(sys.argv[7])!=64 or any(c not in '0123456789abcdef' for c in sys.argv[7]):raise ValueError()
            result=signal_wrapper(int(sys.argv[2]),sys.argv[3],int(sys.argv[4]),int(sys.argv[5]),sys.argv[6],sys.argv[7])
        else:
            if len(sys.argv)!=8 or not all(x.isdigit() for x in sys.argv[1:6]) or sys.argv[6] not in ('0','1') or len(sys.argv[7])!=64 or any(c not in '0123456789abcdef' for c in sys.argv[7]):raise ValueError()
            result=retire(int(sys.argv[1]),sys.argv[2],int(sys.argv[3]),int(sys.argv[4]),sys.argv[5],sys.argv[6]=='1',sys.argv[7])
        print(json.dumps({'result':result},separators=(',',':')))
    except (OSError,ValueError,IndexError):print('{"result":"UNAVAILABLE"}')
