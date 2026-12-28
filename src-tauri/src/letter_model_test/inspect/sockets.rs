use super::{PORT, Result, Status, proc_text};
use std::{
    collections::HashSet,
    fs, io,
    net::{Ipv4Addr, SocketAddr},
    os::{fd::AsRawFd, unix::fs::MetadataExt},
};
use tokio::net::TcpStream;

fn descriptors(pid: u32) -> Result<HashSet<u64>> {
    let dir = fs::read_dir(format!("/proc/{pid}/fd")).map_err(|_| Status::Isolation)?;
    let mut sockets = HashSet::new();
    for (index, entry) in dir.enumerate() {
        if index >= 512 {
            return Err(Status::Isolation);
        }
        let path = entry.map_err(|_| Status::Isolation)?.path();
        let link = match fs::read_link(path) {
            Ok(link) => link,
            // A loading worker can close an unrelated input during the scan.
            Err(e) if e.kind() == io::ErrorKind::NotFound => continue,
            Err(_) => return Err(Status::Isolation),
        };
        if let Some(number) = link.to_str().and_then(|s| s.strip_prefix("socket:[")) {
            let inode = number
                .strip_suffix(']')
                .and_then(|s| s.parse().ok())
                .ok_or(Status::Isolation)?;
            sockets.insert(inode);
        }
    }
    Ok(sockets)
}

fn address(port: u16) -> String {
    format!("0100007F:{port:04X}")
}

struct Table {
    listener: Option<u64>,
    established: Vec<(String, String, u64)>,
}

impl Table {
    fn parse(rows: &str) -> Result<Self> {
        let mut table = Table {
            listener: None,
            established: Vec::new(),
        };
        for row in rows.lines().skip(1) {
            let mut columns = row.split_ascii_whitespace();
            let local = columns.nth(1).ok_or(Status::Isolation)?;
            let remote = columns.next().ok_or(Status::Isolation)?;
            let state = columns.next().ok_or(Status::Isolation)?;
            let inode = columns
                .nth(5)
                .and_then(|s| s.parse().ok())
                .ok_or(Status::Isolation)?;
            match state {
                "0A" => {
                    if local != address(PORT)
                        || remote != "00000000:0000"
                        || inode == 0
                        || table.listener.replace(inode).is_some()
                    {
                        return Err(Status::Isolation);
                    }
                }
                "01" => table.established.push((local.into(), remote.into(), inode)),
                _ => (),
            }
        }
        Ok(table)
    }

    fn observe(pid: u32) -> Result<Self> {
        Self::parse(&proc_text(pid, "net/tcp", 128 * 1024)?)
    }

    fn peer(&self, listener: u64, port: u16, client: u64) -> Result<Option<u64>> {
        if self.listener != Some(listener) || self.established.len() > 2 {
            return Err(Status::Isolation);
        }
        let local = address(port);
        let remote = address(PORT);
        let mut own = false;
        let mut peer = None;
        for (src, dst, inode) in &self.established {
            if src == &local && dst == &remote && *inode == client && !own {
                own = true;
            } else if src == &remote && dst == &local && peer.is_none() {
                if *inode == client || *inode == listener {
                    return Err(Status::Isolation);
                }
                peer = Some(*inode);
            } else {
                return Err(Status::Isolation);
            }
        }
        if !own {
            return Err(Status::Isolation);
        }
        // The kernel can publish a connection before accept assigns its inode.
        Ok(peer.filter(|inode| *inode != 0))
    }
}

pub(super) fn listener(pid: u32) -> Result<Option<u64>> {
    let table = Table::observe(pid)?;
    if !table.established.is_empty() {
        return Err(Status::Isolation);
    }
    if let Some(id) = table.listener
        && !descriptors(pid)?.contains(&id)
    {
        return Err(Status::Isolation);
    }
    Ok(table.listener)
}

pub(super) struct Pair {
    pid: u32,
    listener: u64,
    port: u16,
    client: u64,
    fd: i32,
    accepted: u64,
}

fn socket_inode(fd: i32) -> Result<u64> {
    fs::metadata(format!("/proc/self/fd/{fd}"))
        .map(|m| m.ino())
        .map_err(|_| Status::Isolation)
}

impl Pair {
    pub(super) async fn bind(pid: u32, listener: u64, stream: &TcpStream) -> Result<Self> {
        let local = stream.local_addr().map_err(|_| Status::Isolation)?;
        let remote = stream.peer_addr().map_err(|_| Status::Isolation)?;
        if local.ip() != Ipv4Addr::LOCALHOST
            || remote != SocketAddr::from((Ipv4Addr::LOCALHOST, PORT))
        {
            return Err(Status::Isolation);
        }
        let fd = stream.as_raw_fd();
        let client = socket_inode(fd)?;
        let port = local.port();
        loop {
            if let Some(accepted) = Table::observe(pid)?.peer(listener, port, client)? {
                let pair = Self {
                    pid,
                    listener,
                    port,
                    client,
                    fd,
                    accepted,
                };
                pair.check()?;
                return Ok(pair);
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    }

    pub(super) fn check(&self) -> Result<()> {
        let fds = descriptors(self.pid)?;
        if socket_inode(self.fd)? != self.client
            || !fds.contains(&self.listener)
            || !fds.contains(&self.accepted)
            || Table::observe(self.pid)?.peer(self.listener, self.port, self.client)?
                != Some(self.accepted)
        {
            return Err(Status::Isolation);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_directions_and_the_original_listener_are_required() {
        let addr = address(PORT);
        let rows = format!(
            "header\n\
            0: {addr} 00000000:0000 0A 0:0 00:0 0 0 0 51\n\
            1: 0100007F:C001 {addr} 01 0:0 00:0 0 0 0 52\n\
            2: {addr} 0100007F:C001 01 0:0 00:0 0 0 0 53\n"
        );
        let table = Table::parse(&rows).ok().unwrap();
        assert!(matches!(table.peer(51, 0xC001, 52), Ok(Some(53))));
        assert!(table.peer(55, 0xC001, 52).is_err());
        assert!(table.peer(51, 0xC001, 53).is_err());
        assert!(table.peer(51, 0xC002, 52).is_err());
        let waiting = Table::parse(&rows.replace("0 53", "0 0")).ok().unwrap();
        assert!(matches!(waiting.peer(51, 0xC001, 52), Ok(None)));
        let crossed = Table::parse(&rows.replace("C001 01", "C002 01"))
            .ok()
            .unwrap();
        assert!(crossed.peer(51, 0xC001, 52).is_err());
        assert!(Table::parse(&rows.replace("0100007F", "00000000")).is_err());
        assert!(
            Table::parse(&format!(
                "{rows}3: {addr} 00000000:0000 0A 0:0 00:0 0 0 0 54"
            ))
            .is_err()
        );
    }
}
