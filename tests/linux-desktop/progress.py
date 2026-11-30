"""Write one fixed, nonsecret, exclusively-created scope checkpoint."""
import os
from pathlib import Path
import sys

ALLOWED={'shell-enter','namespaces-verified','mounts-ready','drop-attempt','drop-ready','display-ready'}

if len(sys.argv)!=3 or sys.argv[2] not in ALLOWED:
    sys.exit(2)
directory=Path(sys.argv[1])/'progress'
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
