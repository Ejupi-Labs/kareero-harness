//! The server and its observer run in the same private namespace. The outer
//! supervisor holds no listening socket and never connects to a host port.
use super::super::{SERVER_ARGS, inspect};
use super::{
    Owned, PRIVATE, Result, Status, TICK, checked, closed, descriptors, install, write_word,
};
use std::{
    fs::{self, File, Permissions},
    io::{self, Write},
    os::{
        fd::{AsRawFd, FromRawFd, OwnedFd},
        unix::{
            fs::{MetadataExt, PermissionsExt, symlink},
            net::UnixStream,
            process::CommandExt,
        },
    },
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const PROGRAM: &str = "/runtime/llama-server";
const MODEL: &str = "/model/Qwen3-4B-Q4_K_M.gguf";

fn trusted(path: &str, directory: bool) -> Result<()> {
    let identity = checked(fs::symlink_metadata(path))?;
    if identity.uid() != 0
        || identity.mode() & 0o6022 != 0
        || !(if directory {
            identity.is_dir()
        } else {
            identity.is_file()
        })
    {
        return Err(Status::Isolation);
    }
    Ok(())
}

pub(super) fn isolate() -> Result<Command> {
    trusted("/usr/bin/bwrap", false)?;
    let mut command = Command::new("/usr/bin/bwrap");
    command
        .env_clear()
        .current_dir("/")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .args([
            "--unshare-all",
            "--unshare-user",
            "--disable-userns",
            "--assert-userns-disabled",
            "--new-session",
            "--die-with-parent",
            "--cap-drop",
            "ALL",
            "--clearenv",
            "--setenv",
            "HOME",
            "/tmp",
            "--setenv",
            "LANG",
            "C",
            "--ro-bind",
        ])
        .arg(format!("/proc/{}/exe", std::process::id()))
        .arg("/check");
    // Only the system ABI directory and the ARM64 interpreter are exposed.
    // Avoid the host configuration, loader cache, home and installed programs.
    let loader = "/lib/ld-linux-aarch64.so.1";
    let resolved = checked(fs::canonicalize(loader))?;
    let actual = resolved.to_str().ok_or(Status::Isolation)?;
    if !matches!(
        actual,
        "/usr/lib/ld-linux-aarch64.so.1"
            | "/lib/ld-linux-aarch64.so.1"
            | "/usr/lib64/ld-linux-aarch64.so.1"
            | "/usr/lib/aarch64-linux-gnu/ld-linux-aarch64.so.1"
            | "/lib/aarch64-linux-gnu/ld-linux-aarch64.so.1"
    ) {
        return Err(Status::Isolation);
    }
    trusted(actual, false)?;
    command.args(["--ro-bind", actual, loader]);
    if Path::new("/usr/lib/aarch64-linux-gnu").is_dir() {
        trusted("/usr/lib/aarch64-linux-gnu", true)?;
        command.args([
            "--ro-bind",
            "/usr/lib/aarch64-linux-gnu",
            "/lib/aarch64-linux-gnu",
            "--dir",
            "/usr/lib",
            "--symlink",
            "/lib/aarch64-linux-gnu",
            "/usr/lib/aarch64-linux-gnu",
        ]);
    } else {
        trusted("/usr/lib64", true)?;
        command.args([
            "--ro-bind",
            "/usr/lib64",
            "/lib64",
            "--symlink",
            "/lib64",
            "/usr/lib64",
        ]);
    }
    command.args([
        "--proc", "/proc", "--dev", "/dev", "--tmpfs", "/tmp", "--dir", "/runtime", "--dir",
        "/model", "--chdir", "/", "--", "/check", PRIVATE,
    ]);
    Ok(command)
}

fn only_loopback(table: &str) -> bool {
    table
        .lines()
        .skip(2)
        .map(|row| row.split_once(':').map(|(name, _)| name.trim()))
        .eq([Some("lo")])
}

fn expose(path: &str, file: &File) -> Result<()> {
    checked(symlink(format!("/proc/self/fd/{}", file.as_raw_fd()), path))
}

fn expose_installation(files: &install::Installation) -> Result<()> {
    expose(MODEL, &files.model)?;
    for (name, file) in &files.runtime {
        expose(&format!("/runtime/{name}"), file)?;
    }
    for (link, name) in install::ALIASES {
        checked(symlink(name, format!("/runtime/{link}")))?;
    }
    for path in ["/model", "/runtime"] {
        checked(fs::set_permissions(path, Permissions::from_mode(0o500)))?;
    }
    Ok(())
}

pub(super) fn server(files: &install::Installation) -> Command {
    let mut command = Command::new(PROGRAM);
    command
        .args(SERVER_ARGS)
        .current_dir("/runtime")
        .env_clear()
        .env("LD_LIBRARY_PATH", "/runtime")
        .env("LANG", "C")
        .env("HOME", "/tmp")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    let descriptors: Vec<_> = std::iter::once(&files.model)
        .chain(files.runtime.iter().map(|(_, f)| f))
        .map(AsRawFd::as_raw_fd)
        .collect();
    // SAFETY: the single-threaded supervisor keeps these sealed read-only
    // descriptors alive through spawn. No socket is inherited. The child
    // clears CLOEXEC only on these files, using async-signal-safe fcntl.
    unsafe {
        command.pre_exec(move || {
            for &fd in &descriptors {
                if libc::fcntl(fd, libc::F_SETFD, 0) != 0 {
                    return Err(io::Error::last_os_error());
                }
            }
            Ok(())
        });
    }
    command
}

fn process(child: &Owned) -> Result<OwnedFd> {
    // SAFETY: only the newly spawned, unreaped child is addressed. Its pid
    // cannot be recycled until we wait on it.
    let fd = unsafe { libc::syscall(libc::SYS_pidfd_open, child.0.id(), 0) };
    if fd < 0 {
        return Err(Status::Isolation);
    }
    // SAFETY: a successful pidfd_open returns one new descriptor.
    Ok(unsafe { OwnedFd::from_raw_fd(fd as i32) })
}

fn stop(child: &mut Owned, handle: &OwnedFd) -> Result<()> {
    let until = Instant::now() + Duration::from_secs(2);
    if checked(child.0.try_wait())?.is_some() {
        return Err(Status::Startup);
    }
    // SAFETY: the owned process reference is still held. No siginfo is passed.
    let signalled = unsafe {
        libc::syscall(
            libc::SYS_pidfd_send_signal,
            handle.as_raw_fd(),
            libc::SIGTERM,
            std::ptr::null::<libc::siginfo_t>(),
            0,
        )
    } == 0;
    while signalled && Instant::now() < until {
        match child.0.try_wait() {
            Ok(Some(_)) => return Ok(()),
            Ok(None) => thread::sleep(TICK),
            Err(_) => break,
        }
    }
    if child.terminate(until + Duration::from_secs(1)) {
        Ok(())
    } else {
        Err(Status::Unconfirmed)
    }
}

pub(super) fn load(mut socket: &UnixStream) -> Result<Status> {
    if closed(socket) || !only_loopback(&checked(fs::read_to_string("/proc/net/dev"))?) {
        return Err(Status::Isolation);
    }
    checked(socket.write_all(&[super::PRIVATE_READY]))?;
    let files = descriptors::receive(socket)?;
    let cancelled = || closed(socket);
    install::authenticate(&files, &cancelled)?;
    expose_installation(&files)?;
    if cancelled() {
        return Err(Status::Cancelled);
    }
    write_word(socket, Status::Loading)?;
    let mut child = Owned(server(&files).spawn().map_err(|_| Status::Startup)?);
    let handle = match process(&child) {
        Ok(handle) => handle,
        Err(reason) => {
            let _ = write_word(socket, Status::Stopping);
            return Err(
                if child.terminate(Instant::now() + Duration::from_secs(1)) {
                    reason
                } else {
                    Status::Unconfirmed
                },
            );
        }
    };
    let result = inspect::inspect(&mut child.0, &files, &cancelled, &|| {
        !cancelled() && write_word(socket, Status::Verifying).is_ok()
    });
    let sent = write_word(socket, Status::Stopping);
    let stopped = stop(&mut child, &handle);
    if stopped == Err(Status::Unconfirmed) {
        return Err(Status::Unconfirmed);
    }
    result?;
    stopped?;
    sent?;
    Ok(Status::Passed)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_single_loopback_interface_is_admitted() {
        let one = "Inter-| Receive | Transmit\n face |bytes\n  lo: 0 0\n";
        assert!(only_loopback(one));
        assert!(!only_loopback(&format!("{one}  eth0: 0 0\n")));
        assert!(!only_loopback(&one.replace("lo:", "lo1:")));
        assert!(!only_loopback(&one.replace("lo:", "lo")));
        assert!(!only_loopback(""));
    }
}
