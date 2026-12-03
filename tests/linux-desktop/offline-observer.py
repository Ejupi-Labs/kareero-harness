"""Bounded read-only socket/route observations, never an offline acceptance proof."""
import json
import errno
import fcntl
import ipaddress
import os
import re
import socket
import struct
import sys

class Unavailable(Exception):
    pass

def read(path, limit=1048576):
    with open(path,'rb') as f:
        data=f.read(limit+1)
    if len(data)>limit: raise Unavailable()
    return data.decode('utf8')

def start(pid):
    value=read(f'/proc/{pid}/stat',8192).rsplit(')',1)[1].strip().split()[19]
    if not value.isdigit(): raise Unavailable()
    return value

def parse_unix_message(body):
    if len(body)<16:raise Unavailable()
    family,_,_,_,inode,_,_=struct.unpack_from('=BBBBIII',body)
    if family!=socket.AF_UNIX:raise Unavailable()
    pos=16;peer=None
    while pos+4<=len(body):
        size,attr=struct.unpack_from('=HH',body,pos)
        if size<4 or pos+size>len(body):raise Unavailable()
        if attr==2:
            if size!=8 or peer is not None:raise Unavailable()
            peer=struct.unpack_from('=I',body,pos+4)[0]
        pos+=(size+3)&~3
    if pos!=len(body):raise Unavailable()
    return str(inode),str(peer) if peer else None

def unix_peers(net):
    # Linux SOCK_DIAG_BY_FAMILY/UDIAG_SHOW_PEER in this process's own netns.
    # An absent peer is UNKNOWN; do not infer that a pathname is a safe peer.
    if os.readlink('/proc/self/ns/net')!=net:raise Unavailable()
    peers={};s=socket.socket(socket.AF_NETLINK,socket.SOCK_RAW,4)
    try:
        s.settimeout(2);s.bind((0,0))
        req=struct.pack('=BBHIIIII',socket.AF_UNIX,0,0,0xffffffff,0,4,0,0)
        s.sendto(struct.pack('=IHHII',16+len(req),20,0x301,1,0)+req,(0,0))
        total=0
        while True:
            data,_,flags,address=s.recvmsg(1048576);total+=len(data)
            if flags&(socket.MSG_TRUNC|socket.MSG_CTRUNC) or not address or address[0]!=0:raise Unavailable()
            if total>4194304: raise Unavailable()
            at=0
            while at+16<=len(data):
                length,kind,nlflags,sequence,_=struct.unpack_from('=IHHII',data,at)
                if length<16 or at+length>len(data) or sequence!=1: raise Unavailable()
                body=data[at+16:at+length]
                if nlflags&0x10:raise Unavailable()
                if kind==3:
                    if len(body) not in (0,4) or (body and struct.unpack('=i',body)[0]!=0) or os.readlink('/proc/self/ns/net')!=net:raise Unavailable()
                    return peers
                if kind==2 or kind!=20: raise Unavailable()
                inode,peer=parse_unix_message(body);peers[inode]=peer
                at+=(length+3)&~3
            if at!=len(data): raise Unavailable()
    finally: s.close()

def tables(pid):
    unix={}
    for line in read(f'/proc/{pid}/net/unix').splitlines()[1:]:
        parts=line.split()
        if len(parts)>=7: unix[parts[6]]=True
    inet=set()
    for name in ('tcp','tcp6','udp','udp6'):
        for line in read(f'/proc/{pid}/net/{name}').splitlines()[1:]:
            parts=line.split()
            if len(parts)>9: inet.add(parts[9])
    lines=read(f'/proc/{pid}/net/netlink').splitlines();header=lines[0].split();index=header.index('Inode')
    netlink={p[index] for line in lines[1:] if len(p:=line.split())>index}
    return unix,inet,netlink

def nonlocal_address(value,family):
    address=value.split(':',1)[0]
    expected=8 if family==4 else 32
    if len(address)!=expected or not re.fullmatch('[0-9A-Fa-f]+',address):raise Unavailable()
    raw=bytes.fromhex(address);raw=b''.join(raw[i:i+4][::-1] for i in range(0,len(raw),4))
    if not any(raw):return False
    if family==4:return raw[0]!=127
    if raw==b'\0'*15+b'\1':return False
    if raw[:12]==b'\0'*10+b'\xff\xff' and raw[12]==127:return False
    return True

def inet_endpoints(pid):
    result={}
    for name,family in (('tcp',4),('tcp6',6),('udp',4),('udp6',6)):
        for line in read(f'/proc/{pid}/net/{name}').splitlines()[1:]:
            fields=line.split()
            if len(fields)<=9 or not fields[9].isdigit():raise Unavailable()
            result[fields[9]]=nonlocal_address(fields[1],family) or nonlocal_address(fields[2],family)
    return result

def restricted(pid):
    dev=read(f'/proc/{pid}/net/dev').splitlines()[2:]
    v4=read(f'/proc/{pid}/net/route').splitlines()[1:]
    v6=read(f'/proc/{pid}/net/ipv6_route').splitlines()
    interfaces=[line.split(':',1)[0].strip() for line in dev if line.strip()]
    return interfaces==['lo'] and all(line.split()[0]=='lo' for line in v4 if line.strip()) and all(line.split()[-1]=='lo' for line in v6 if line.strip())

def fd_links(pid):
    names=os.listdir(f'/proc/{pid}/fd')
    if len(names)>4096 or any(not re.fullmatch(r'\d+',n) for n in names):raise Unavailable()
    # A vanished/unreadable enumerated descriptor is unknown, not absence.
    return {n:os.readlink(f'/proc/{pid}/fd/{n}') for n in names}

def observe(items,outer,acceptance=False):
    if not isinstance(items,list) or not 1<=len(items)<=128 or not isinstance(outer,int) or outer<=0: raise Unavailable()
    net=os.readlink(f'/proc/{outer}/ns/net');outer_start=start(outer)
    owned=set();entries=[];seen=set()
    for item in items:
        if not isinstance(item,dict) or set(item)!={'pid','start','role'} or item['role'] not in ('driver','app','network','renderer','other') or type(item['pid']) is not int or item['pid']<=0 or not isinstance(item['start'],str):raise Unavailable()
        pid=item['pid'];expected=item['start']
        if pid in seen:raise Unavailable()
        seen.add(pid)
        if start(pid)!=expected:raise Unavailable()
        ns=os.readlink(f'/proc/{pid}/ns/net');links=fd_links(pid)
        sockets=[]
        for value in links.values():
            m=re.fullmatch(r'socket:\[(\d+)\]',value)
            if m:sockets.append(m.group(1));owned.add(m.group(1))
        if start(pid)!=expected or os.readlink(f'/proc/{pid}/ns/net')!=ns:raise Unavailable()
        entries.append((item,sockets,links,ns))
    try: peers=unix_peers(net);peer_diag='AVAILABLE'
    except (OSError,Unavailable,struct.error): peers={};peer_diag='UNAVAILABLE'
    outer_tables=tables(outer);outer_inet=inet_endpoints(outer) if acceptance else {}
    external=False;unclassified=False
    counts={role:{'processes':0,'routeRestricted':0,'routeNonloopback':0,'sameNet':0,'differentNet':0,'currentUnix':0,'outerUnix':0,'currentInet':0,'outerInet':0,'currentNetlink':0,'outerNetlink':0,'unmatched':0,'peerOwned':0,'peerUnknown':0} for role in ('driver','app','network','renderer','other')}
    for item,sockets,links,ns in entries:
        current=tables(item['pid']);route=restricted(item['pid']);current_inet=inet_endpoints(item['pid']) if acceptance else {}
        c=counts[item['role']];c['processes']+=1;c['routeRestricted' if route else 'routeNonloopback']+=1;c['sameNet' if ns==net else 'differentNet']+=1
        for inode in sockets:
            where=None
            for label,table in [('current',current),('outer',outer_tables)]:
                for i,kind in enumerate(('Unix','Inet','Netlink')):
                    if inode in table[i]:where=(label,kind);break
                if where:break
            if not where:c['unmatched']+=1;unclassified=True;continue
            label,kind=where;c[label+kind]+=1
            if acceptance and kind=='Inet':
                endpoints=current_inet if label=='current' else outer_inet
                if inode not in endpoints:unclassified=True
                elif endpoints[inode]:external=True
            if kind=='Unix':
                peer=peers.get(inode) if ns==net or label=='outer' else None
                c['peerOwned' if peer and peer in owned else 'peerUnknown']+=1
    # All sampled endpoints and possible owned peers bracket the table and
    # peer readbacks; a changed or unreadable FD makes the sample unknown.
    for item,_,links,ns in entries:
        if start(item['pid'])!=item['start'] or os.readlink(f"/proc/{item['pid']}/ns/net")!=ns or fd_links(item['pid'])!=links or start(item['pid'])!=item['start']:raise Unavailable()
    if start(outer)!=outer_start or os.readlink(f'/proc/{outer}/ns/net')!=net:raise Unavailable()
    result={'schema':'offline-route-observer-v1','peerDiagnostic':peer_diag,'roles':counts}
    if acceptance:result['inetExposure']='NONLOOPBACK_OBSERVED' if external else 'UNKNOWN' if unclassified else 'NONE_OBSERVED'
    return result

def control(target):
    address=ipaddress.ip_address(target)
    if address.version!=4 or not address.is_global or not restricted(os.getpid()):raise Unavailable()
    s=socket.socket(socket.AF_INET,socket.SOCK_STREAM);s.settimeout(3)
    try:
        flags=struct.unpack_from('=H',fcntl.ioctl(s.fileno(),0x8913,struct.pack('16sH14x',b'lo',0)),16)[0]
        if not flags&1:raise Unavailable()
        error=s.connect_ex((str(address),443))
    finally:s.close()
    status='REACHABLE' if error==0 else 'NO_ROUTE' if error in (errno.ENETUNREACH,errno.EHOSTUNREACH) else 'UNKNOWN'
    return {'schema':'offline-route-control-v1','loopbackOnly':True,'result':status}

if __name__=='__main__':
    try:
        if len(sys.argv) not in (3,4) or len(sys.argv[1])>32768 or (len(sys.argv)==4 and sys.argv[3]!='--acceptance'):raise Unavailable()
        value=control(sys.argv[2]) if sys.argv[1]=='--control' and len(sys.argv)==3 else observe(json.loads(sys.argv[1]),int(sys.argv[2]),len(sys.argv)==4)
        print(json.dumps(value,separators=(',',':')))
    except (OSError,ValueError,IndexError,KeyError,TypeError,UnicodeError,Unavailable):
        print(json.dumps({'schema':'offline-route-observer-v1','status':'UNAVAILABLE'}));sys.exit(1)
