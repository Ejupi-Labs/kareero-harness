//! The UI owns one socket to the bounded process. The process owns the
//! installation and a second socket to the private supervisor. Closing the
//! write side is cancellation, including when a parent disappears.
use super::{Status, WORK, descriptors, install, limits};
use std::{
    env, fs,
    io::{self, Read, Write},
    net::Shutdown,
    os::{
        fd::{AsFd, AsRawFd, OwnedFd},
        unix::{ffi::OsStrExt, fs::MetadataExt, net::UnixStream},
    },
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

mod private;
#[cfg(test)]
mod tests;

const LIMITED: &str = "--test-foreground-letter-installation";
const PRIVATE: &str = "--inspect-isolated-letter-installation";
const RESPONSE_TIME: Duration = Duration::from_secs(3);
const TICK: Duration = Duration::from_millis(50);
const SHUTDOWN: Duration = Duration::from_secs(10);
const CHANNEL: &[Status] = &[
    Status::Loading,
    Status::Verifying,
    Status::Stopping,
    Status::Passed,
    Status::Missing,
    Status::Unrecognized,
    Status::Memory,
    Status::Isolation,
    Status::Startup,
    Status::Incompatible,
    Status::Cancelled,
    Status::Timeout,
    Status::Unconfirmed,
];

type Result<T> = std::result::Result<T, Status>;
type Progress<'a> = dyn Fn(Option<Status>) -> bool + 'a;

fn checked<T>(value: io::Result<T>) -> Result<T> {
    value.map_err(|_| Status::Isolation)
}

fn write_word(mut socket: &UnixStream, value: Status) -> Result<()> {
    let code = CHANNEL
        .iter()
        .position(|v| *v == value)
        .ok_or(Status::Isolation)?;
    checked(socket.write_all(&[code as u8]))
}

fn closed(socket: &UnixStream) -> bool {
    let mut marker = [0u8; 1];
    // SAFETY: the live stream owns this file descriptor and the one-byte
    // buffer is writable. After admission the parent sends no more bytes.
    let count = unsafe {
        libc::recv(
            socket.as_raw_fd(),
            marker.as_mut_ptr().cast(),
            1,
            libc::MSG_PEEK | libc::MSG_DONTWAIT,
        )
    };
    count >= 0 || io::Error::last_os_error().kind() != io::ErrorKind::WouldBlock
}

fn pair() -> Result<(UnixStream, Stdio)> {
    let (parent, child) = checked(UnixStream::pair())?;
    checked(parent.set_write_timeout(Some(RESPONSE_TIME)))?;
    checked(parent.set_read_timeout(Some(TICK)))?;
    Ok((parent, Stdio::from(OwnedFd::from(child))))
}

fn peer(socket: &UnixStream) -> Result<libc::ucred> {
    let mut owner = libc::ucred {
        pid: 0,
        uid: 0,
        gid: 0,
    };
    let mut size = size_of::<libc::ucred>() as libc::socklen_t;
    // SAFETY: SO_PEERCRED writes at most size bytes into aligned ucred storage.
    let status = unsafe {
        libc::getsockopt(
            socket.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            (&mut owner as *mut libc::ucred).cast(),
            &mut size,
        )
    };
    // SAFETY: these getters have no pointer arguments or preconditions.
    let (uid, euid) = unsafe { (libc::getuid(), libc::geteuid()) };
    if status != 0
        || size as usize != size_of::<libc::ucred>()
        || owner.uid != uid
        || uid == 0
        || euid != uid
    {
        return Err(Status::Isolation);
    }
    Ok(owner)
}

fn same_program(pid: u32) -> Result<()> {
    let reference = checked(fs::metadata("/proc/self/exe"))?;
    let actual = checked(fs::metadata(format!("/proc/{pid}/exe")))?;
    if !actual.is_file() || (actual.dev(), actual.ino()) != (reference.dev(), reference.ino()) {
        return Err(Status::Isolation);
    }
    Ok(())
}

fn stream(fd: &OwnedFd) -> Result<()> {
    for (field, expected) in [
        (libc::SO_TYPE, libc::SOCK_STREAM),
        (libc::SO_DOMAIN, libc::AF_UNIX),
    ] {
        let mut value = 0i32;
        let mut size = size_of::<i32>() as libc::socklen_t;
        // SAFETY: the held fd outlives both calls and the destination is one
        // aligned c_int, initialized to a value that does not match.
        let status = unsafe {
            libc::getsockopt(
                fd.as_raw_fd(),
                libc::SOL_SOCKET,
                field,
                (&mut value as *mut i32).cast(),
                &mut size,
            )
        };
        if status != 0 || size as usize != size_of::<i32>() || value != expected {
            return Err(Status::Isolation);
        }
    }
    Ok(())
}

fn socket_for_helper(private: bool) -> Result<UnixStream> {
    let input = checked(io::stdin().as_fd().try_clone_to_owned())?;
    stream(&input)?;
    let socket = UnixStream::from(input);
    checked(socket.set_read_timeout(Some(RESPONSE_TIME)))?;
    checked(socket.set_write_timeout(Some(RESPONSE_TIME)))?;
    let parent = peer(&socket)?;
    if private {
        // The outside parent must be invisible from the private PID namespace.
        if parent.pid != 0 {
            return Err(Status::Isolation);
        }
    } else {
        if parent.pid <= 1 || parent.pid as u32 == std::process::id() {
            return Err(Status::Isolation);
        }
        same_program(parent.pid as u32)?;
    }
    Ok(socket)
}

struct Owned(Child);

impl Owned {
    fn wait(&mut self, until: Instant) -> bool {
        loop {
            match self.0.try_wait() {
                Ok(Some(outcome)) => return outcome.success(),
                Ok(None) if Instant::now() < until => thread::sleep(TICK),
                _ => return false,
            }
        }
    }

    fn terminate(&mut self, until: Instant) -> bool {
        if matches!(self.0.try_wait(), Ok(Some(_))) {
            return true;
        }
        let _ = self.0.kill();
        loop {
            match self.0.try_wait() {
                Ok(Some(_)) => return true,
                Ok(None) if Instant::now() < until => thread::sleep(TICK),
                _ => return false,
            }
        }
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        if matches!(self.0.try_wait(), Ok(None)) {
            self.terminate(Instant::now() + Duration::from_secs(1));
        }
    }
}

fn receive(mut socket: &UnixStream, deadline: Instant, progress: &Progress<'_>) -> Result<Status> {
    let mut phase = Status::Checking;
    let mut verified = false;
    let mut stop = None;
    loop {
        let now = Instant::now();
        if stop.is_none() && (now >= deadline || !progress(None)) {
            let _ = socket.shutdown(Shutdown::Write);
            stop = Some((
                now + Duration::from_secs(6),
                if now >= deadline {
                    Status::Timeout
                } else {
                    Status::Cancelled
                },
            ));
        }
        if stop.is_some_and(|(until, _)| now >= until) {
            return Err(Status::Unconfirmed);
        }
        let mut data = [0u8; 1];
        match socket.read(&mut data) {
            Ok(1) => {}
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::Interrupted
                ) =>
            {
                continue;
            }
            _ => return Err(Status::Unconfirmed),
        }
        let status = *CHANNEL.get(data[0] as usize).ok_or(Status::Unconfirmed)?;
        if status.active() {
            if !status.follows(phase) {
                return Err(Status::Unconfirmed);
            }
            verified |= status == Status::Verifying;
            phase = status;
            if stop.is_none() && !progress(Some(status)) {
                let _ = socket.shutdown(Shutdown::Write);
                stop = Some((Instant::now() + Duration::from_secs(6), Status::Cancelled));
            }
        } else {
            if status == Status::Unconfirmed
                || (status == Status::Passed && (!verified || phase != Status::Stopping))
            {
                return Err(Status::Unconfirmed);
            }
            return Ok(stop.map_or(status, |(_, reason)| reason));
        }
    }
}

pub(super) fn foreground(
    root: &Path,
    deadline: Instant,
    progress: impl Fn(Option<Status>) -> bool,
) -> Status {
    begin(root, deadline, &progress).unwrap_or_else(|status| status)
}

fn begin(root: &Path, deadline: Instant, progress: &Progress<'_>) -> Result<Status> {
    if !cfg!(target_arch = "aarch64") || !root.is_absolute() || root.as_os_str().len() > 4096 {
        return Err(Status::Isolation);
    }
    if !progress(None) {
        return Err(Status::Cancelled);
    }
    limits::available()?;
    let (mut link, control) = pair()?;
    let mut command = Command::new("/usr/bin/systemd-run");
    let runtime = env::var_os("XDG_RUNTIME_DIR").ok_or(Status::Isolation)?;
    // SAFETY: getuid has no preconditions.
    let expected = format!("/run/user/{}", unsafe { libc::getuid() });
    if Path::new(&runtime) != Path::new(&expected) {
        return Err(Status::Isolation);
    }
    command
        .env_clear()
        .env("XDG_RUNTIME_DIR", runtime)
        .env(
            "DBUS_SESSION_BUS_ADDRESS",
            format!("unix:path={expected}/bus"),
        )
        .env("LANG", "C")
        .env("PATH", "/usr/bin")
        .args([
            "--user",
            "--scope",
            "--quiet",
            "--collect",
            "--slice=app.slice",
            "--unit=kareero-letter-model-test.scope",
            "--property=MemoryMax=5368709120",
            "--property=MemorySwapMax=0",
            "--property=TasksMax=64",
            "--property=CPUQuota=600%",
            "--property=RuntimeMaxSec=235s",
            "--property=TimeoutStopSec=5s",
            "--",
        ])
        .arg(format!("/proc/{}/exe", std::process::id()))
        .arg(LIMITED)
        .stdin(control)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .current_dir("/");
    let mut child = Owned(checked(command.spawn())?);
    drop(command);
    // No installation is disclosed before this child and its enforced scope
    // have been confirmed. A refusal here cannot leave a model behind.
    let mut identity = [0u8; 4];
    checked(link.set_read_timeout(Some(RESPONSE_TIME)))?;
    if link.read_exact(&mut identity).is_err() {
        let _ = link.shutdown(Shutdown::Both);
        // No root or inputs have crossed the channel. A failed systemd-run
        // can mean another instance owns the fixed unit. Never adopt it.
        if !child.terminate(Instant::now() + Duration::from_secs(1)) {
            return Err(Status::Unconfirmed);
        }
        return Err(if limits::occupied() {
            Status::Busy
        } else {
            Status::Isolation
        });
    }
    let pid = u32::from_be_bytes(identity);
    if pid == 0 {
        return Err(Status::Memory);
    }
    same_program(pid)?;
    let scope = limits::Scope::observe(pid)?;
    let result = (|| {
        checked(link.set_read_timeout(Some(TICK)))?;
        if !progress(None) {
            return Err(Status::Cancelled);
        }
        let name = root.as_os_str().as_bytes();
        checked(link.write_all(&(name.len() as u16).to_be_bytes()))?;
        checked(link.write_all(name))?;
        receive(&link, deadline, progress)
    })();
    let _ = link.shutdown(Shutdown::Both);
    let until = (Instant::now() + SHUTDOWN).min(deadline + SHUTDOWN);
    let exited = child.wait(until.min(Instant::now() + Duration::from_secs(3)));
    if !exited && !child.terminate(until) {
        return Err(Status::Unconfirmed);
    }
    while !scope.retired() {
        if Instant::now() >= until {
            return Err(Status::Unconfirmed);
        }
        thread::sleep(TICK);
    }
    if !exited && !matches!(result, Err(Status::Cancelled | Status::Isolation)) {
        return Err(Status::Unconfirmed);
    }
    result
}

// Distinct from a phase or terminal result. A broken launcher must not
// receive the immutable descriptors, nor look like an uncertain model stop.
const PRIVATE_READY: u8 = 0xC3;
fn ready(mut receiver: &UnixStream, deadline: Instant, cancelled: impl Fn() -> bool) -> Result<()> {
    let mut tag = [0u8; 1];
    let end = deadline.min(Instant::now() + RESPONSE_TIME);
    while Instant::now() < end {
        if cancelled() {
            return Err(Status::Cancelled);
        }
        match receiver.read(&mut tag) {
            Ok(1) if tag[0] == PRIVATE_READY && !closed(receiver) => return Ok(()),
            Err(error)
                if matches!(
                    error.kind(),
                    io::ErrorKind::WouldBlock
                        | io::ErrorKind::TimedOut
                        | io::ErrorKind::Interrupted
                ) =>
            {
                continue;
            }
            _ => return Err(Status::Isolation),
        }
    }
    Err(if Instant::now() >= deadline {
        Status::Timeout
    } else {
        Status::Isolation
    })
}

fn limited(mut socket: &UnixStream) -> Result<Status> {
    let start = Instant::now();
    if let Err(reason) = limits::enter() {
        if reason == Status::Memory {
            let _ = socket.write_all(&0u32.to_be_bytes());
        }
        return Err(reason);
    }
    checked(socket.write_all(&std::process::id().to_be_bytes()))?;
    let mut length = [0; 2];
    checked(socket.read_exact(&mut length))?;
    let length = usize::from(u16::from_be_bytes(length));
    if !(1..=4096).contains(&length) {
        return Err(Status::Isolation);
    }
    let mut path = vec![0; length];
    checked(socket.read_exact(&mut path))?;
    let root = PathBuf::from(std::ffi::OsStr::from_bytes(&path));
    let cancelled = || closed(socket) || start.elapsed() >= WORK;
    let files = install::prepare(&root, &cancelled)?;
    if cancelled() {
        return Err(Status::Cancelled);
    }
    let (inner, control) = pair()?;
    let mut command = private::isolate()?;
    let mut child = Owned(checked(command.stdin(control).spawn())?);
    drop(command);
    if let Err(reason) = ready(&inner, start + WORK, cancelled) {
        let _ = inner.shutdown(Shutdown::Both);
        if !child.terminate(Instant::now() + Duration::from_secs(1)) {
            return Err(Status::Unconfirmed);
        }
        return Err(reason);
    }
    let result = (|| {
        descriptors::send(&inner, &files)?;
        receive(&inner, start + WORK, &|next| {
            !cancelled() && next.is_none_or(|phase| write_word(socket, phase).is_ok())
        })
    })();
    let _ = inner.shutdown(Shutdown::Both);
    let until = Instant::now() + Duration::from_secs(3);
    if !child.wait(until) {
        child.terminate(until + Duration::from_secs(1));
        return Err(Status::Unconfirmed);
    }
    result
}

pub(super) fn helper() -> Option<u8> {
    let mut argv = env::args_os().skip(1);
    let stage = argv.next()?;
    let private = if stage == PRIVATE {
        true
    } else if stage == LIMITED {
        false
    } else {
        return None;
    };
    if argv.next().is_some() || !cfg!(target_arch = "aarch64") {
        return Some(2);
    }
    let Ok(link) = socket_for_helper(private) else {
        return Some(2);
    };
    let result = if private {
        private::load(&link)
    } else {
        limited(&link)
    };
    let final_status = result.unwrap_or_else(|status| status);
    Some(
        if !final_status.active() && write_word(&link, final_status).is_ok() {
            0
        } else {
            2
        },
    )
}
